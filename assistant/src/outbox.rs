//! What goes to the phone: kept in the database until the relay has taken it, and counted, because the free relay
//! takes only so many messages a day.
use crate::{
    flow::App,
    log::{brief, note},
    phone::{Full, TO_PHONE},
    sessions::Step,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    sync::atomic::Ordering::Relaxed,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedReceiver;

/// Below this many messages left, only what the owner has to know is sent.
pub const LOW: i64 = 40;
/// Messages after the first of a burst travel together.
const GROUP: Duration = Duration::from_secs(2);
const NEAR: Duration = Duration::from_millis(150);
/// Things that belong together, such as a message and its thread, are written within this time.
const GATHER: Duration = Duration::from_millis(40);

/// Nothing the owner has to act on or was waiting for.
fn quiet(v: &Value) -> bool {
    match v["type"].as_str().unwrap_or("") {
        "events" | "usage" | "context" | "session_busy" | "thread" | "chat" | "settings" | "status" => true,
        "card" => v["quiet"] == true || v["again"] == true,
        "msg" => v["how"] == "me",
        _ => false,
    }
}

impl App {
    pub async fn push(&self, v: Value) -> Result<()> {
        crate::web::keep(&self.db(), &v)?;
        self.web.ring();
        match &self.outbox {
            Some(bell) => {
                self.db().queue(&v)?;
                bell.notify_one();
                Ok(())
            }
            None => {
                self.phone.send(TO_PHONE, &v).await?;
                self.left();
                Ok(())
            }
        }
    }

    /// Relay messages left in this 24 hours, as far as this computer can know.
    pub fn left(&self) -> i64 {
        let db = self.db();
        let used = db.relay_used(self.phone.used.swap(0, Relaxed)).unwrap_or(0);
        // The relay itself said it was full less than an hour ago. Other devices on this network count too.
        let full = db.since("relay_full").ok().flatten().is_some_and(|s| s < 3600);
        if full { 0 } else { (self.cfg.relay_per_day - used).max(0) }
    }

    /// Sends the queue in order. The first message after a quiet moment leaves at once.
    pub async fn deliver(&self) -> Result<()> {
        let Some(bell) = &self.outbox else { return Ok(()) };
        let (mut last, mut wait, mut most) = (None::<Instant>, 5, 40);
        loop {
            if self.db().queued(1)?.is_empty() {
                bell.notified().await;
                tokio::time::sleep(GATHER).await;
            }
            // Next to nothing has to be spared while the phone listens here.
            let direct = self.host.direct();
            if let Some(rest) = last.and_then(|l| if direct { NEAR } else { GROUP }.checked_sub(l.elapsed())) {
                tokio::time::sleep(rest).await;
            }
            let up = self.host.up();
            let left = if up { i64::MAX } else { self.left() };
            let (old, rows): (Vec<_>, Vec<_>) = self.db().queued(most)?.into_iter()
                .partition(|(_, v, age)| v["type"] == "events" && (left <= LOW || *age > 300));
            self.db().unqueue(old.iter().map(|r| r.0))?;
            if rows.is_empty() {
                continue;
            }
            // When few are left, quiet things travel with the next one that matters.
            if left <= LOW && rows.iter().all(|r| quiet(&r.1)) && rows[0].2 < 1800 {
                let _ = tokio::time::timeout(Duration::from_secs(60), bell.notified()).await;
                continue;
            }
            let mut items: Vec<Value> = rows.iter().map(|r| r.1.clone()).collect();
            let batch = if items.len() == 1 { items.remove(0) } else { json!({"type":"batch","items":items}) };
            // Kept here in any case, sealed once, so that the phone knows a copy when it sees one.
            let loud = !rows.iter().all(|r| quiet(&r.1));
            let sent = match self.phone.key.seal(TO_PHONE, &batch) {
                Ok(parts) if up => self.db().host(&parts, loud, false),
                Ok(parts) => {
                    let mut sent = Ok(());
                    for p in &parts {
                        sent = sent.and(self.phone.post(TO_PHONE, p).await);
                        if sent.is_err() { break; }
                    }
                    if sent.is_ok() { self.db().host(&parts, loud, true)?; }
                    sent
                }
                Err(e) => Err(e),
            };
            self.host.ring();
            let left = if up { left } else { self.left() };
            let Err(e) = sent else {
                self.db().unqueue(rows.iter().map(|r| r.0))?;
                (last, wait, most) = (Some(Instant::now()), 5, 40);
                if left <= LOW && self.db().every("relay_low", 86400)? {
                    self.tell(&format!("📉 Sắp hết số tin miễn phí trong 24 giờ (còn khoảng {left}). Từ giờ tôi chỉ gửi tin Slack, câu cần bạn quyết và kết quả, không gửi từng bước đang làm nữa.")).await?;
                }
                continue;
            };
            if e.to_string().contains("quá dài") {
                if rows.len() > 1 {
                    most = rows.len() / 2;
                    continue;
                }
                note(format!("bỏ một tin tới điện thoại vì quá dài ({})", rows[0].1["type"]));
                self.db().unqueue(rows.iter().map(|r| r.0))?;
                self.tell("⚠️ Có một nội dung quá dài nên không gửi sang điện thoại được, bạn xem trên máy tính nhé.").await?;
                continue;
            }
            let pause = match e.downcast_ref::<Full>() {
                Some(Full { daily: true }) => {
                    self.db().every("relay_full", 0)?;
                    900
                }
                Some(_) => 30,
                None => {
                    wait = (wait * 2).min(60);
                    wait / 2
                }
            };
            note(format!("tới điện thoại: {}; {} tin đang chờ, giữ nguyên thứ tự, thử lại sau {pause} giây", brief(&e), self.db().queued(1000)?.len()));
            // The way through this computer needs none of the relay's quota, so it ends the pause.
            let until = Instant::now() + Duration::from_secs(pause);
            while Instant::now() < until && (up || !self.host.up()) {
                tokio::time::sleep(Duration::from_secs(1).min(until - Instant::now())).await;
            }
        }
    }

    /// How often the steps of a run are sent now, or None when there are too few messages left for them.
    pub fn pace(&self, sid: &str, task: i64) -> Option<(Duration, bool)> {
        let watched = {
            let mut w = self.watching.lock().unwrap();
            w.retain(|_, until| *until > Instant::now());
            w.contains_key(sid) || w.contains_key(&format!("task:{task}"))
        };
        if self.host.direct() {
            return Some((Duration::from_secs(if watched { 1 } else { 5 }), watched));
        }
        // Nobody is looking, and the free relay is only for what matters.
        if self.host.up() && !watched {
            return Some((Duration::from_secs(300), false));
        }
        let seconds = match (watched, self.left()) {
            (_, ..=LOW) => return None,
            (true, ..=100) => 30,
            (true, _) => 10,
            (false, ..=150) => 300,
            (false, _) => 60,
        };
        Some((Duration::from_secs(seconds), watched))
    }

    /// Waits for a run and lets the phone follow its steps meanwhile.
    pub async fn follow_steps<T>(&self, sid: &str, task: i64, mut steps: UnboundedReceiver<Step>, work: impl Future<Output = T>) -> T {
        tokio::pin!(work);
        let (mut items, mut last, mut first) = (Vec::<Step>::new(), Instant::now(), true);
        let result = loop {
            tokio::select! {
                biased;
                Some(s) = steps.recv() => items.push(s),
                r = &mut work => break r,
                () = tokio::time::sleep(Duration::from_secs(1)), if !items.is_empty() => {}
            }
            // Claude's newest words may be its answer, which comes by itself.
            let ready = items.len() - usize::from(items.last().is_some_and(|x| x.0 == "claude"));
            if ready == 0 || last.elapsed() < Duration::from_secs(1) {
                continue;
            }
            // Someone who just opened it sees the first steps soon.
            if self.pace(sid, task).is_some_and(|(every, watched)| last.elapsed() >= every || first && watched) {
                self.show_steps(sid, task, items.drain(..ready).collect()).await;
                (last, first) = (Instant::now(), false);
            }
        };
        while let Ok(s) = steps.try_recv() {
            items.push(s);
        }
        if items.last().is_some_and(|x| x.0 == "claude") {
            items.pop();
        }
        if !items.is_empty() && self.pace(sid, task).is_some() {
            self.show_steps(sid, task, items).await;
        }
        result
    }

    async fn show_steps(&self, sid: &str, task: i64, steps: Vec<Step>) {
        let from = steps.len().saturating_sub(60);
        let items: Vec<_> = steps[from..].iter().map(|(how, text)| json!({"how":how,"text":text.chars().take(600).collect::<String>()})).collect();
        // A run is worth more than the view of it.
        let _ = self.push(json!({"type":"events","sid":sid,"task":task,"items":items})).await;
    }
}
