//! Appointments and todos. This computer keeps them; the phone has a copy and rings by itself, also when this computer is
//! off. All times are the owner's wall time, "YYYY-MM-DD HH:MM", so a repeated one stays at its hour.
use crate::store::{Db, entry};
use anyhow::{Result, anyhow, bail};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const REPEATS: &[&str] = &["", "daily", "weekdays", "weekly", "monthly", "yearly"];
/// Days the phone gets ahead, and back.
const AHEAD: i64 = 60;
const BACK: i64 = 7;
/// The phone rings first. After this many seconds this computer makes sure of it.
const SECOND: i64 = 20;
/// Later than this a reminder is of no use any more.
const LATE: i64 = 7200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    #[serde(skip)]
    pub id: i64,
    pub rev: i64,
    /// event or todo
    pub kind: String,
    pub title: String,
    pub place: String,
    pub people: String,
    pub note: String,
    /// Empty for a todo without a time.
    pub start: String,
    pub end: String,
    pub all_day: bool,
    /// Minutes before the start.
    pub remind: Vec<i64>,
    pub repeat: String,
    pub until: String,
    /// Days ticked off, and days taken out of a repeated one.
    pub done: Vec<String>,
    pub skip: Vec<String>,
    /// The phone's message that made it.
    pub made: String,
    /// When it got its present time, in seconds. Reminders from before that are not caught up on.
    pub set: i64,
}

/// Days since 1970 of a date in the Gregorian calendar.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719468
}

fn date(day: i64) -> (i64, i64, i64) {
    let z = day + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

fn length(y: i64, m: i64) -> i64 {
    if m == 12 { 31 } else { days(y, m + 1, 1) - days(y, m, 1) }
}

/// Strict: only a day that exists.
pub fn day(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' || !b.iter().enumerate().all(|(i, c)| matches!(i, 4 | 7) || c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (text[..4].parse().ok()?, text[5..7].parse().ok()?, text[8..].parse().ok()?);
    ((2000..2100).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= length(y, m)).then(|| days(y, m, d))
}

pub fn iso(day: i64) -> String {
    let (y, m, d) = date(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// (day, minute of the day)
fn moment(text: &str) -> Option<(i64, i64)> {
    let (d, t) = (text.get(..10)?, text.get(10..)?.as_bytes());
    if t.len() != 6 || t[0] != b' ' || t[3] != b':' || ![1, 2, 4, 5].iter().all(|i| t[*i].is_ascii_digit()) {
        return None;
    }
    let n = |i: usize| i64::from(t[i] - b'0') * 10 + i64::from(t[i + 1] - b'0');
    (n(1) < 24 && n(4) < 60).then_some((day(d)?, n(1) * 60 + n(4)))
}

fn text(day: i64, minute: i64) -> String {
    format!("{} {:02}:{:02}", iso(day + minute.div_euclid(1440)), minute.rem_euclid(1440) / 60, minute.rem_euclid(1440) % 60)
}

/// 0 is Monday.
fn weekday(day: i64) -> i64 {
    (day + 3).rem_euclid(7)
}

/// "Thứ Hai 28/12"
pub fn named(day: i64) -> String {
    let (_, m, d) = date(day);
    format!("{} {d:02}/{m:02}", ["Thứ Hai", "Thứ Ba", "Thứ Tư", "Thứ Năm", "Thứ Sáu", "Thứ Bảy", "Chủ Nhật"][weekday(day) as usize])
}

impl Event {
    /// What the phone or Claude wrote, checked. The reason is for the owner.
    pub fn read(v: &Value) -> Result<Self> {
        let s = |k: &str, most: usize| v[k].as_str().unwrap_or("").trim().chars().take(most).collect::<String>();
        let mut e = Self {
            kind: if v["kind"] == "todo" { "todo" } else { "event" }.into(), title: s("title", 200), place: s("place", 500), people: s("people", 500), note: s("note", 4000),
            start: s("start", 20), end: s("end", 20), all_day: v["all_day"] == true, repeat: s("repeat", 20), until: s("until", 20),
            remind: v["remind"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|n| (0..=40320).contains(n)).collect(),
            ..Default::default()
        };
        e.title = e.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if e.title.is_empty() {
            bail!("thiếu tên");
        }
        if !REPEATS.contains(&e.repeat.as_str()) {
            bail!("kiểu lặp lại không đúng");
        }
        e.remind.sort_unstable_by(|a, b| b.cmp(a));
        e.remind.dedup();
        e.remind.truncate(8);
        if e.start.is_empty() {
            if e.kind != "todo" {
                bail!("lịch hẹn cần có giờ bắt đầu");
            }
            return Ok(Self { end: String::new(), all_day: false, remind: vec![], repeat: String::new(), until: String::new(), ..e });
        }
        // A day alone is enough for a whole day.
        for x in [&mut e.start, &mut e.end] {
            if e.all_day && x.len() >= 10 {
                *x = format!("{} 00:00", x.get(..10).unwrap_or(""));
            }
        }
        let (mut d, m) = moment(&e.start).ok_or_else(|| anyhow!("giờ bắt đầu \"{}\" không đúng", e.start))?;
        let mut span = 0;
        if !e.end.is_empty() {
            let (d2, m2) = moment(&e.end).ok_or_else(|| anyhow!("giờ kết thúc \"{}\" không đúng", e.end))?;
            span = (d2 - d) * 1440 + m2 - m;
            if span < 0 {
                bail!("giờ kết thúc trước giờ bắt đầu");
            }
            if span > 366 * 1440 {
                bail!("dài hơn một năm");
            }
        }
        while e.repeat == "weekdays" && weekday(d) > 4 {
            d += 1;
        }
        e.start = text(d, m);
        if !e.end.is_empty() {
            e.end = text(d, m + span);
        }
        if e.repeat.is_empty() {
            e.until.clear();
        } else if !e.until.is_empty() {
            let last = day(&e.until).ok_or_else(|| anyhow!("ngày thôi lặp \"{}\" không đúng", e.until))?;
            if last < d {
                bail!("ngày thôi lặp trước ngày bắt đầu");
            }
        }
        Ok(e)
    }

    fn at(&self) -> Option<(i64, i64)> {
        moment(&self.start)
    }

    /// Minutes from start to end. A whole day lasts through its last day.
    pub fn span(&self) -> i64 {
        let Some(((d, m), (d2, m2))) = self.at().zip(moment(&self.end)) else { return if self.all_day { 1440 } else { 0 } };
        (d2 - d) * 1440 + m2 - m + if self.all_day { 1440 } else { 0 }
    }

    /// Days on which it starts, from `from` to `to`.
    pub fn starts(&self, from: i64, to: i64) -> Vec<i64> {
        let Some((first, _)) = self.at() else { return vec![] };
        let to = day(&self.until).map_or(to, |u| to.min(u));
        let (y, m, d) = date(first);
        let on = |x: i64| {
            let (y2, m2, d2) = date(x);
            // On the 31st means on the last day of a shorter month.
            let same = d2 == d.min(length(y2, m2));
            match self.repeat.as_str() {
                "" => x == first,
                "daily" => true,
                "weekdays" => weekday(x) < 5,
                "weekly" => (x - first) % 7 == 0,
                "monthly" => same,
                _ => same && m2 == m && y2 >= y,
            }
        };
        (from.max(first)..=if self.repeat.is_empty() { to.min(first) } else { to }).filter(|x| on(*x) && !self.skip.contains(&iso(*x))).collect()
    }

    /// The first day from `from` on which it starts, however far ahead.
    fn next(&self, from: i64) -> Option<i64> {
        let from = from.max(self.at()?.0);
        self.starts(from, from + 40).into_iter().next().or_else(|| self.starts(from, from + 800).into_iter().next())
    }

    pub fn is_done(&self, on: i64) -> bool {
        self.done.contains(&if self.start.is_empty() { String::new() } else { iso(on) })
    }

    /// "15:00–16:00", as the owner reads it.
    fn hours(&self) -> String {
        let Some((_, m)) = self.at() else { return String::new() };
        if self.all_day {
            return if self.span() > 1440 { format!("cả ngày, {} ngày liền", self.span() / 1440) } else { "cả ngày".into() };
        }
        let hour = |m: i64| format!("{:02}:{:02}", m / 60 % 24, m % 60);
        match (self.span(), (m + self.span()).div_euclid(1440)) {
            (0, _) => hour(m),
            (n, 0) => format!("{}–{}", hour(m), hour(m + n)),
            (n, k) => format!("{}–{} (+{k} ngày)", hour(m), hour(m + n)),
        }
    }

    fn details(&self) -> String {
        let one = |x: &str| x.split_whitespace().collect::<Vec<_>>().join(" ");
        [("", &self.place), ("với ", &self.people)].iter().filter(|x| !x.1.is_empty()).map(|(a, b)| format!(" · {a}{}", one(b))).collect()
    }

    /// One line for the owner.
    pub fn line(&self) -> String {
        let Some((d, _)) = self.at() else { return format!("{} (không hẹn giờ){}", self.title, self.details()) };
        let again = match self.repeat.as_str() { "" => "", "daily" => ", hằng ngày", "weekdays" => ", ngày làm việc", "weekly" => ", hằng tuần", "monthly" => ", hằng tháng", _ => ", hằng năm" };
        let until = day(&self.until).map_or(String::new(), |u| format!(" tới hết {:02}/{:02}/{}", date(u).2, date(u).1, date(u).0));
        format!("{} {}{again}{until}: {}{}", named(d), self.hours(), self.title, self.details())
    }

    /// When it rings, for people.
    pub fn rings(&self) -> String {
        let one = |n: &i64| match n {
            0 => "đúng giờ".into(),
            n if n % 1440 == 0 => format!("trước {} ngày", n / 1440),
            n if n % 60 == 0 => format!("trước {} giờ", n / 60),
            n => format!("trước {n} phút"),
        };
        if self.remind.is_empty() { "không nhắc".into() } else { format!("nhắc {}", self.remind.iter().map(one).collect::<Vec<_>>().join(", ")) }
    }
}

/// One occurrence, with its start in seconds.
pub struct Time {
    pub event: Event,
    pub day: i64,
    pub at: i64,
}

/// A reminder this computer has to make sure of.
pub struct Due {
    pub event: Event,
    pub at: i64,
    pub before: i64,
    pub text: String,
}

impl Db {
    pub fn today(&self) -> Result<i64> {
        let t: String = self.0.query_row("SELECT date('now','localtime')", [], |r| r.get(0))?;
        day(&t).ok_or_else(|| anyhow!("đồng hồ máy tính sai ngày"))
    }

    /// Seconds since 1970 of a wall time here.
    fn seconds(&self, wall: &str) -> Result<i64> {
        Ok(self.0.prepare_cached("SELECT unixepoch(?,'utc')")?.query_row([wall], |r| r.get(0))?)
    }

    /// Everything that was not deleted.
    pub fn events(&self) -> Result<Vec<Event>> {
        let mut s = self.0.prepare("SELECT id,v FROM agenda WHERE gone=0 ORDER BY id")?;
        let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter_map(|(id, v)| Some(Event { id, ..serde_json::from_str(&v).ok()? })).collect())
    }

    pub fn event(&self, id: i64) -> Result<Option<Event>> {
        let v: Option<String> = self.0.query_row("SELECT v FROM agenda WHERE id=? AND gone=0", [id], |r| r.get(0)).optional()?;
        Ok(v.map(|v| serde_json::from_str::<Event>(&v)).transpose()?.map(|e| Event { id, ..e }))
    }

    /// Writes a new one (id 0) or the next state of a known one, and returns it as it is now.
    pub fn save_event(&self, e: &Event) -> Result<Event> {
        self.whole(|| {
            let now: i64 = self.0.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
            let old = if e.id > 0 { Some(self.event(e.id)?.ok_or_else(|| anyhow!("lịch này đã bị xoá"))?) } else { None };
            let mut e = e.clone();
            e.rev = old.as_ref().map_or(1, |o| o.rev + 1);
            let moved = |o: &Event| (&o.start, &o.repeat, o.all_day, &o.remind) != (&e.start, &e.repeat, e.all_day, &e.remind);
            if old.as_ref().is_none_or(moved) {
                e.set = now;
            }
            match &old {
                Some(o) => {
                    e.made = o.made.clone();
                    self.0.execute("UPDATE agenda SET v=? WHERE id=?", params![serde_json::to_string(&e)?, e.id])?;
                }
                None => {
                    self.0.execute("INSERT INTO agenda(v) VALUES(?)", [serde_json::to_string(&e)?])?;
                    e.id = self.0.last_insert_rowid();
                }
            }
            Ok(e)
        })
    }

    /// Takes one away, or one day of it. It can be brought back.
    pub fn drop_event(&self, id: i64, on: &str) -> Result<Event> {
        let mut e = self.event(id)?.ok_or_else(|| anyhow!("lịch này đã bị xoá"))?;
        if on.is_empty() || e.repeat.is_empty() {
            self.0.execute("UPDATE agenda SET gone=1 WHERE id=?", [id])?;
            return Ok(e);
        }
        let d = day(on).ok_or_else(|| anyhow!("ngày không đúng"))?;
        if e.starts(d, d).is_empty() {
            bail!("ngày {} không có lịch này", named(d));
        }
        e.skip.push(on.into());
        self.save_event(&e)
    }

    pub fn revive_event(&self, id: i64) -> Result<Option<Event>> {
        self.0.execute("UPDATE agenda SET gone=0 WHERE id=?", [id])?;
        self.event(id)
    }

    pub fn tick_event(&self, id: i64, on: &str, done: bool) -> Result<Event> {
        let mut e = self.event(id)?.ok_or_else(|| anyhow!("lịch này đã bị xoá"))?;
        let key = if e.start.is_empty() { String::new() } else {
            let d = if on.is_empty() && e.repeat.is_empty() { e.at().map(|x| x.0) } else { day(on) }.ok_or_else(|| anyhow!("ngày không đúng"))?;
            if e.starts(d, d).is_empty() {
                bail!("ngày {} không có việc này", named(d));
            }
            iso(d)
        };
        e.done.retain(|x| *x != key);
        if done {
            e.done.push(key);
        }
        self.save_event(&e)
    }

    /// Occurrences that touch the days from `from` to `to`, in the order they begin.
    pub fn times(&self, from: i64, to: i64) -> Result<Vec<Time>> {
        let mut out = vec![];
        for event in self.events()? {
            let Some((_, m)) = event.at() else { continue };
            // One that began earlier and still goes on.
            let back = (m + event.span() - 1).max(0) / 1440;
            for day in event.starts(from - back, to) {
                out.push(Time { at: self.seconds(&text(day, m))?, day, event: event.clone() });
            }
        }
        out.sort_by_key(|t| (t.at, t.event.id));
        Ok(out)
    }

    /// Appointments at the same time as this one, in the next two months.
    pub fn clashes(&self, e: &Event) -> Result<Vec<String>> {
        let today = self.today()?;
        if e.kind != "event" || e.all_day || e.span() == 0 {
            return Ok(vec![]);
        }
        let Some((_, m)) = e.at() else { return Ok(vec![]) };
        let mut mine = vec![];
        for d in e.starts(today - 1, today + AHEAD) {
            mine.push(self.seconds(&text(d, m))?);
        }
        let now = crate::sessions::now() as i64 / 1000;
        let mut out: Vec<String> = vec![];
        for t in self.times(today - 1, today + AHEAD)? {
            let o = &t.event;
            if o.id == e.id || o.kind != "event" || o.all_day || o.span() == 0 {
                continue;
            }
            if mine.iter().any(|a| *a < t.at + o.span() * 60 && t.at < a + e.span() * 60 && t.at.max(*a) + 60 > now) {
                let line = format!("{} {} {}", named(t.day), o.hours(), o.title);
                if !out.contains(&line) {
                    out.push(line);
                }
            }
        }
        out.truncate(3);
        Ok(out)
    }

    /// The whole list as the phone wants it.
    pub fn agenda(&self, cid: &str) -> Result<Value> {
        let today = self.today()?;
        let mut items = vec![];
        for e in self.events()? {
            let mut times = vec![];
            if let Some((_, m)) = e.at() {
                for d in e.starts(today - BACK - (m + e.span()) / 1440, today + AHEAD) {
                    times.push(self.seconds(&text(d, m))? * 1000);
                }
            }
            // Long past, or done long ago.
            let far = e.start.is_empty() || e.next(today).is_some();
            if times.is_empty() && !far || e.start.is_empty() && !e.done.is_empty() && e.set < crate::sessions::now() as i64 / 1000 - 30 * 86400 {
                continue;
            }
            let recent: Vec<_> = e.done.iter().filter(|x| day(x).is_none_or(|d| d >= today - 60)).collect();
            items.push(json!({"event":e.id,"rev":e.rev,"kind":e.kind,"title":e.title,"place":e.place,"people":e.people,"note":e.note,"start":e.start,"end":e.end,"all_day":e.all_day,
                "remind":e.remind,"repeat":e.repeat,"until":e.until,"length":if e.end.is_empty() { 0 } else { e.span() },"done":recent,"times":times,"made":e.made,"set":e.set * 1000}));
        }
        // The nearest ones, should there ever be too many for one message.
        items.sort_by_key(|i| i["times"].as_array().and_then(|t| t.first()?.as_i64()).unwrap_or(if i["start"] == "" { 0 } else { i64::MAX }));
        while items.len() > 1 && json!(items).to_string().len() > 120_000 {
            items.truncate(items.len() * 3 / 4);
        }
        let mut v = json!({"type":"agenda","at":crate::sessions::now(),"items":items});
        if !cid.is_empty() {
            v["cid"] = json!(cid);
        }
        Ok(v)
    }

    /// Reminders whose time has come and that were not given yet, each exactly once.
    pub fn ring(&self) -> Result<Vec<Due>> {
        let (today, now) = (self.today()?, crate::sessions::now() as i64 / 1000);
        let mut out = vec![];
        // The earliest reminder is four weeks ahead.
        for t in self.times(today - 1, today + 29)? {
            if t.event.is_done(t.day) {
                continue;
            }
            for before in &t.event.remind {
                let when = t.at + if t.event.all_day { 8 * 3600 } else { 0 } - before * 60;
                if when + SECOND > now || now - when > LATE || when < t.event.set {
                    continue;
                }
                if self.0.execute("INSERT OR IGNORE INTO rang VALUES(?,?,?)", params![t.event.id, t.at, before])? == 1 {
                    let left = (t.at - now + 59).div_euclid(60);
                    let when = if t.event.all_day { if t.day == today { "Hôm nay".into() } else { named(t.day) } }
                        else if *before == 0 || left <= 0 { t.event.hours() }
                        else if t.day == today { format!("Lúc {}, còn {}", t.event.hours(), if left < 60 { format!("{left} phút") } else { format!("{} giờ {} phút", left / 60, left % 60) }) }
                        else { format!("{} {}", named(t.day), t.event.hours()) };
                    out.push(Due { text: format!("{when}{}", t.event.details()), at: t.at, before: *before, event: t.event.clone() });
                }
            }
        }
        self.0.execute("DELETE FROM rang WHERE time<unixepoch()-5184000", [])?;
        Ok(out)
    }

    /// The days from `from` to `to` for the owner to read, with the todos that have no time.
    pub fn plan(&self, from: i64, to: i64) -> Result<String> {
        let today = self.today()?;
        let times = self.times(from, to)?;
        let mut out = vec![];
        for d in from..=to {
            let of: Vec<_> = times.iter().filter(|t| t.day <= d && d <= t.day + (t.event.at().map_or(0, |x| x.1) + t.event.span() - 1).max(0) / 1440).map(|t| {
                let mark = if t.event.is_done(t.day) { "✔ " } else if t.event.kind == "todo" { "☐ " } else { "" };
                format!("- {mark}{} {}{}", t.event.hours(), t.event.title, t.event.details())
            }).collect();
            if of.is_empty() && from != to {
                continue;
            }
            let name = match d - today { 0 => "Hôm nay, ".into(), 1 => "Mai, ".into(), _ => String::new() };
            out.push(format!("📅 {name}{}\n{}", named(d), if of.is_empty() { "Không có lịch.".into() } else { of.join("\n") }));
        }
        if out.is_empty() {
            out.push(format!("📅 Từ {} tới {} không có lịch.", named(from), named(to)));
        }
        let loose: Vec<_> = self.events()?.into_iter().filter(|e| e.start.is_empty() && !e.is_done(0)).map(|e| format!("- ☐ {}{}", e.title, e.details())).collect();
        if !loose.is_empty() {
            out.push(format!("Cần làm, không hẹn giờ\n{}", loose.join("\n")));
        }
        Ok(out.join("\n\n"))
    }

    /// For Claude, when the owner asks: ids, times and the names of the next days.
    pub fn agenda_lines(&self) -> Result<String> {
        let today = self.today()?;
        let days = (0..14).map(|n| format!("{} = {}", named(today + n), iso(today + n))).collect::<Vec<_>>().join("; ");
        let mut out = vec![format!("Các ngày tới: {days}")];
        for e in self.events()? {
            let next = e.next(today);
            if !e.start.is_empty() && next.is_none() && e.at().is_none_or(|(d, m)| d + (m + e.span()) / 1440 < today - 2) || e.start.is_empty() && e.is_done(0) {
                continue;
            }
            let next = next.filter(|_| !e.repeat.is_empty()).map_or(String::new(), |d| format!(" | lần tới {}{}", iso(d), if e.is_done(d) { " (đã xong)" } else { "" }));
            let done = if e.repeat.is_empty() && !e.done.is_empty() { " | đã xong" } else { "" };
            out.push(format!("#{} | {} | {} → {}{} | {}{next}{done} | lặp: {}{} | nhắc trước (phút): {:?} | nơi: {} | với: {} | ghi chú: {}", e.id, e.kind,
                if e.start.is_empty() { "không hẹn giờ" } else { &e.start }, if e.end.is_empty() { "?" } else { &e.end }, if e.all_day { " cả ngày" } else { "" }, entry(&e.title),
                if e.repeat.is_empty() { "không" } else { &e.repeat }, if e.until.is_empty() { String::new() } else { format!(" tới {}", e.until) }, e.remind, entry(&e.place), entry(&e.people),
                entry(&e.note.chars().take(200).collect::<String>())));
        }
        out.truncate(150);
        Ok(out.join("\n"))
    }

    /// For answers to other people: when the owner is taken, never with what.
    pub fn taken(&self) -> Result<String> {
        let today = self.today()?;
        let all: Vec<_> = self.times(today, today + 7)?.into_iter().filter(|t| t.event.kind == "event").map(|t| format!("{} {}", named(t.day), t.event.hours())).collect();
        Ok(all.join("; "))
    }

    /// Whether any of it is still to come.
    pub fn ahead(&self, e: &Event) -> Result<bool> {
        let (today, now) = (self.today()?, crate::sessions::now() as i64 / 1000);
        let Some((_, m)) = e.at() else { return Ok(true) };
        let Some(d) = e.next(today) else { return Ok(false) };
        // Today's may be over, a later one not.
        Ok(e.all_day || self.seconds(&text(d, m))? > now || e.next(d + 1).is_some())
    }

    /// Reminders from before there was a calendar.
    pub fn move_reminders(&self) -> Result<()> {
        self.whole(|| {
            let mut s = self.0.prepare("SELECT strftime('%Y-%m-%d %H:%M',at,'unixepoch','localtime'),text FROM reminders WHERE done=0")?;
            let old = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            for (start, title) in old {
                if let Ok(e) = Event::read(&json!({"kind":"todo","title":title,"start":start,"remind":[0]})) {
                    self.0.execute("INSERT INTO agenda(v) VALUES(?)", [serde_json::to_string(&Event { rev: 1, ..e })?])?;
                }
            }
            self.0.execute("UPDATE reminders SET done=1 WHERE done=0", [])?;
            Ok(())
        })
    }
}
