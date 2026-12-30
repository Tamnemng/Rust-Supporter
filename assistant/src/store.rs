//! Tasks, the log of everything done, and long-term memory.
use anyhow::Result;
use serde_json::Value;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::Path;

/// Channel name of tasks the owner typed on the phone.
pub const OWNER: &str = "phone";

/// A conversation in Slack must never pass for the owner, whatever it is called.
pub fn slack_name(title: &str) -> String {
    let same = title.split_whitespace().collect::<String>().to_lowercase() == OWNER;
    if same { format!("{} (Slack)", title.trim()) } else { title.into() }
}

/// Text that others may have shaped, for use inside a prompt: it cannot open or close one of the prompt's tags.
/// `restore` undoes this in what Claude writes back.
pub fn data(text: &str) -> String {
    text.replace('<', "⟨").replace('>', "⟩")
}

/// The same for text in a list with one entry per line: it cannot start a line of its own either.
pub fn entry(text: &str) -> String {
    data(&one_line(text))
}

fn one_line(text: &str) -> String {
    text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ⏎ ")
}

pub fn restore(text: &str) -> String {
    text.replace('⟨', "<").replace('⟩', ">")
}

#[derive(Clone, Debug, Default)]
pub struct Task {
    pub id: i64,
    pub rev: i64,
    pub channel: String,
    pub sender: String,
    pub context: String,
    /// triaging, waiting, asking, fixing, fixed, closed
    pub status: String,
    /// fix, session, desktop, work, reply, question, fyi
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub plan: String,
    pub repo: String,
    pub draft: String,
    /// Conversation the draft goes to, named as in the notification.
    pub target: String,
    pub question: String,
    pub branch: String,
    pub worktree: String,
    pub committed: bool,
    pub pushed: bool,
    pub report: String,
    /// Slack's own link to the message a channel task came from, and that message's text.
    pub link: String,
    pub quote: String,
    /// When the current run began, in seconds.
    pub started: i64,
    /// Full path of a file that goes along with the draft.
    pub file: String,
    /// Why the last try to send did not work, until the next one.
    pub trouble: String,
    /// An appointment somebody proposed, as JSON, until the owner takes it or not.
    pub event: String,
    /// gấp, cao, thường or thấp, then ": " and why. Empty until somebody judged it.
    pub priority: String,
    /// Name of the assistant in the team that has it, or empty.
    pub helper: String,
}

/// 3 is urgent, 0 can wait for any day.
pub fn rank(priority: &str) -> i64 {
    match priority.split(':').next().unwrap_or("").trim() {
        "gấp" => 3,
        "cao" => 2,
        "thấp" => 0,
        _ => 1,
    }
}

/// Seconds after which a message in the same conversation is a new subject without asking.
pub const SAME_TALK: i64 = 6 * 3600;

/// The same order for the database.
const RANK: &str = "CASE substr(priority,1,3) WHEN 'gấp' THEN 3 WHEN 'cao' THEN 2 WHEN 'thấ' THEN 0 ELSE 1 END";

const COLS: &str = "id,rev,channel,sender,context,status,kind,title,summary,plan,repo,draft,question,branch,worktree,committed,pushed,report,target,link,quote,started,file,trouble,event,priority,helper";

fn task(r: &Row) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        rev: r.get(1)?,
        channel: r.get(2)?,
        sender: r.get(3)?,
        context: r.get(4)?,
        status: r.get(5)?,
        kind: r.get(6)?,
        title: r.get(7)?,
        summary: r.get(8)?,
        plan: r.get(9)?,
        repo: r.get(10)?,
        draft: r.get(11)?,
        question: r.get(12)?,
        branch: r.get(13)?,
        worktree: r.get(14)?,
        committed: r.get(15)?,
        pushed: r.get(16)?,
        report: r.get(17)?,
        target: r.get(18)?,
        link: r.get(19)?,
        quote: r.get(20)?,
        started: r.get(21)?,
        file: r.get(22)?,
        trouble: r.get(23)?,
        event: r.get(24)?,
        priority: r.get(25)?,
        helper: r.get(26)?,
    })
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub id: i64,
    pub chat: String,
    pub text: String,
    pub how: String,
    pub at: i64,
    pub time: String,
    /// Key of the thread it is in, empty for a direct chat or when unknown.
    pub thread: String,
}

/// Names a text on its way to a chat, without keeping the text again.
pub fn typed_key(chat: &str, text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("t{:x}", Sha256::digest(format!("{chat}\n{}", crate::sender::plain(text))))
}

const MSG: &str = "SELECT id,channel,text,how,at,datetime(at,'unixepoch','localtime'),thread FROM messages";

fn msg(r: &Row) -> rusqlite::Result<Msg> {
    Ok(Msg { id: r.get(0)?, chat: r.get(1)?, text: r.get(2)?, how: r.get(3)?, at: r.get(4)?, time: r.get(5)?, thread: r.get(6)? })
}

impl Msg {
    /// One line whatever the message holds, and a name cannot add a column.
    pub fn line(&self) -> String {
        let chat = one_line(&self.chat).replace('|', "/");
        let who = match self.how.as_str() {
            "in" if chat.to_lowercase().starts_with("chủ") => format!("người tên {chat}"),
            "in" => chat,
            "auto" => format!("chủ (trợ lý trả lời thay) gửi {chat}"),
            _ => format!("chủ gửi {chat}"),
        };
        format!("{} | {} | {}", self.time, who, one_line(&self.text))
    }
}

/// A message the owner wrote on the phone, until it is typed into Slack.
pub struct Send {
    pub id: i64,
    pub cid: String,
    pub chat: String,
    pub text: String,
    pub age: i64,
    pub typing: bool,
}

/// key, chat, title, auto, at
pub type Thread = (String, String, String, bool, i64);

pub struct Db(pub Connection);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS tasks(
               id INTEGER PRIMARY KEY, rev INTEGER NOT NULL DEFAULT 0,
               channel TEXT NOT NULL, thread TEXT NOT NULL, ts TEXT NOT NULL,
               sender TEXT NOT NULL DEFAULT '', context TEXT NOT NULL DEFAULT '',
               status TEXT NOT NULL DEFAULT 'triaging', kind TEXT NOT NULL DEFAULT '',
               title TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '',
               plan TEXT NOT NULL DEFAULT '', repo TEXT NOT NULL DEFAULT '',
               draft TEXT NOT NULL DEFAULT '', question TEXT NOT NULL DEFAULT '',
               branch TEXT NOT NULL DEFAULT '',
               worktree TEXT NOT NULL DEFAULT '', committed INTEGER NOT NULL DEFAULT 0,
               pushed INTEGER NOT NULL DEFAULT 0, report TEXT NOT NULL DEFAULT '',
               updated INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS log(
               id INTEGER PRIMARY KEY, task INTEGER, at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
               actor TEXT NOT NULL, action TEXT NOT NULL, detail TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS notes(id INTEGER PRIMARY KEY, text TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS seen(channel TEXT, ts TEXT, PRIMARY KEY(channel,ts));
             CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY, channel TEXT NOT NULL,
               text TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS signed(key TEXT PRIMARY KEY, who TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS threads(key TEXT PRIMARY KEY, chat TEXT NOT NULL, title TEXT NOT NULL,
               auto INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS chats(name TEXT PRIMARY KEY, auto INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS sessions(sid TEXT PRIMARY KEY, real TEXT NOT NULL, cwd TEXT NOT NULL,
               name TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS reminders(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, text TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS outbox(id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS relay(hour INTEGER PRIMARY KEY, n INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS agenda(id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT NOT NULL, gone INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS rang(event INTEGER, time INTEGER, before INTEGER, PRIMARY KEY(event,time,before));
             CREATE TABLE IF NOT EXISTS home(id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL, loud INTEGER NOT NULL, copied INTEGER NOT NULL,
               at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE TABLE IF NOT EXISTS feed(id INTEGER PRIMARY KEY AUTOINCREMENT, v TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch()));
             CREATE INDEX IF NOT EXISTS home_waiting ON home(id) WHERE copied=0;
             CREATE TABLE IF NOT EXISTS sends(id INTEGER PRIMARY KEY AUTOINCREMENT, cid TEXT NOT NULL, chat TEXT NOT NULL, text TEXT NOT NULL,
               at INTEGER NOT NULL DEFAULT (unixepoch()), typing INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS memory USING fts5(body, task UNINDEXED);",
        )?;
        // Databases from before replies could be sent lack this column.
        if c.prepare("SELECT target FROM tasks").is_err() {
            c.execute("ALTER TABLE tasks ADD COLUMN target TEXT NOT NULL DEFAULT ''", [])?;
        }
        for column in ["link", "quote", "file", "trouble", "event", "priority", "helper"] {
            if c.prepare(&format!("SELECT {column} FROM tasks")).is_err() {
                c.execute(&format!("ALTER TABLE tasks ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"), [])?;
            }
        }
        if c.prepare("SELECT started FROM tasks").is_err() {
            c.execute("ALTER TABLE tasks ADD COLUMN started INTEGER NOT NULL DEFAULT 0", [])?;
        }
        // in: they wrote it, me: the owner approved or typed it, auto: sent without asking
        if c.prepare("SELECT how FROM messages").is_err() {
            c.execute("ALTER TABLE messages ADD COLUMN how TEXT NOT NULL DEFAULT 'in'", [])?;
        }
        if c.prepare("SELECT thread FROM messages").is_err() {
            c.execute("ALTER TABLE messages ADD COLUMN thread TEXT NOT NULL DEFAULT ''", [])?;
        }
        // Rows of a Slack chat called like the owner's own channel, from before that was ruled out. The owner's tasks
        // always have the sender "bạn", and messages are never the owner's channel.
        for sql in ["UPDATE messages SET channel=?2 WHERE channel=?1", "UPDATE threads SET chat=?2 WHERE chat=?1", "UPDATE OR REPLACE chats SET name=?2 WHERE name=?1",
            "UPDATE tasks SET channel=?2,sender=?2,target='' WHERE channel=?1 AND sender<>'bạn'"] {
            c.execute(sql, [OWNER, &slack_name(OWNER)])?;
        }
        let db = Self(c);
        db.move_reminders()?;
        db.learn_tables()?;
        crate::helpers::seed(&db)?;
        db.hide_old()?;
        db.rights_tables()?;
        db.0.execute("INSERT OR IGNORE INTO meta VALUES('signed_since',unixepoch())", [])?;
        Ok(db)
    }

    /// The owner took this session over, so it answers nobody else any more.
    pub fn end_talk(&self, sid: &str) -> Result<()> {
        self.0.execute("UPDATE meta SET v='' WHERE substr(k,1,5)='talk:' AND v=?", [sid])?;
        Ok(())
    }

    /// Sessions that were started to answer other people.
    pub fn talks(&self) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT v FROM meta WHERE substr(k,1,5)='talk:' UNION SELECT substr(k,9) FROM meta WHERE substr(k,1,8)='consult:'
             UNION SELECT s.real FROM meta m JOIN sessions s ON 'consult:'||s.sid=m.k")?;
        Ok(s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// True the first time a message is seen. Slack redelivers events.
    /// Who wrote what went out under the owner's name: "auto" the assistant alone, "ok" the assistant and the owner approved it, "me" the owner.
    pub fn sign(&self, key: &str, who: &str) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO signed(key,who) VALUES(?,?)", [key, who])?;
        Ok(())
    }

    pub fn signed(&self, key: &str) -> Result<Option<String>> {
        Ok(self.0.query_row("SELECT who FROM signed WHERE key=?", [key], |r| r.get(0)).optional()?)
    }

    /// The same for a message known only by its words and its time in seconds. "via" went through here before that was written
    /// down, and nothing is said about what is older than that and unknown.
    pub fn who_wrote(&self, chat: &str, text: &str, at: i64) -> Result<Option<String>> {
        let same = |x: &str| crate::sender::plain(x) == crate::sender::plain(text);
        let mut s = self.0.prepare("SELECT m.text,m.how,(SELECT who FROM signed WHERE key='m'||m.id) FROM messages m WHERE channel=?1 AND how IN ('me','auto') AND at BETWEEN ?2-180 AND ?2+180 ORDER BY abs(at-?2)")?;
        let near = s.query_map(params![chat, at], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if let Some((_, how, who)) = near.into_iter().find(|x| same(&x.0)) {
            return Ok(Some(who.unwrap_or_else(|| if how == "auto" { how } else { "via".into() })));
        }
        // On its way through the keyboard, and not written down yet.
        let typed: Option<String> = self.0.query_row("SELECT who FROM signed WHERE key=? AND at BETWEEN ?-600 AND ?+60", params![typed_key(chat, text), at, at], |r| r.get(0)).optional()?;
        let since = self.meta("signed_since")?.and_then(|x| x.parse::<i64>().ok()).unwrap_or(i64::MAX);
        Ok(typed.or_else(|| (at >= since).then(|| "me".into())))
    }

    pub fn first_seen(&self, channel: &str, ts: &str) -> Result<bool> {
        Ok(self.0.execute("INSERT OR IGNORE INTO seen VALUES(?,?)", [channel, ts])? == 1)
    }

    /// `sid` is what the phone knows, `real` the Claude session that continues it.
    pub fn save_session(&self, sid: &str, real: &str, cwd: &str, name: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO sessions(sid,real,cwd,name) VALUES(?,?,?,?)",
            [sid, real, cwd, name],
        )?;
        Ok(())
    }

    /// Sessions the assistant opened to get a task done. The owner sees the task, not these.
    pub fn own_sessions(&self) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT substr(k,5) FROM meta WHERE substr(k,1,4)='own:' UNION SELECT substr(k,9) FROM meta WHERE substr(k,1,8)='consult:'")?;
        Ok(s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    /// (sid, real, cwd, name) of the last two weeks, newest first.
    pub fn sessions(&self) -> Result<Vec<[String; 4]>> {
        let mut s = self
            .0
            .prepare("SELECT sid,real,cwd,name FROM sessions WHERE at>unixepoch()-1209600 ORDER BY at DESC LIMIT 30")?;
        let rows = s.query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn now(&self) -> Result<String> {
        Ok(self.0.query_row("SELECT strftime('%H:%M %d/%m/%Y','now','localtime')", [], |r| r.get(0))?)
    }

    pub fn meta(&self, k: &str) -> Result<Option<String>> {
        Ok(self.0.query_row("SELECT v FROM meta WHERE k=?", [k], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO meta VALUES(?,?)", [k, v])?;
        Ok(())
    }

    pub fn unsee(&self, channel: &str, ts: &str) -> Result<()> {
        self.0.execute("DELETE FROM seen WHERE channel=? AND ts=?", [channel, ts])?;
        Ok(())
    }

    /// All of it is written or, when the program dies halfway, none.
    pub fn whole<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        // Part of something larger already.
        if !self.0.is_autocommit() {
            return work();
        }
        let t = self.0.unchecked_transaction()?;
        let got = work()?;
        t.commit()?;
        Ok(got)
    }

    /// Whether a value other than "0" is kept there.
    pub fn on(&self, k: &str) -> Result<bool> {
        Ok(self.meta(k)?.is_some_and(|v| !v.is_empty() && v != "0"))
    }

    /// Ids after `prefix` of the switches that are on, such as 12 for "again:12".
    pub fn flagged(&self, prefix: &str) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT substr(k,length(?1)+1) FROM meta WHERE substr(k,1,length(?1))=?1 AND v NOT IN('','0') ORDER BY k")?;
        Ok(s.query_map([prefix], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn queue(&self, v: &Value) -> Result<()> {
        self.0.execute("INSERT INTO outbox(v) VALUES(?)", [v.to_string()])?;
        Ok(())
    }

    /// (id, message, age in seconds) of what the phone has not been sent yet, oldest first.
    pub fn queued(&self, limit: usize) -> Result<Vec<(i64, Value, i64)>> {
        let mut s = self.0.prepare("SELECT id,v,unixepoch()-at FROM outbox ORDER BY id LIMIT ?")?;
        let rows = s.query_map([limit as i64], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?)))?;
        Ok(rows.map(|r| r.map(|(id, v, age)| (id, serde_json::from_str(&v).unwrap_or_default(), age))).collect::<rusqlite::Result<_>>()?)
    }

    pub fn unqueue(&self, ids: impl Iterator<Item = i64>) -> Result<()> {
        for id in ids {
            self.0.execute("DELETE FROM outbox WHERE id=?", [id])?;
        }
        Ok(())
    }

    /// Keeps a sealed message for the phone to fetch, whole or not at all. `copied`: it has it another way already.
    pub fn host(&self, parts: &[String], loud: bool, copied: bool) -> Result<()> {
        self.whole(|| {
            for p in parts {
                self.0.execute("INSERT INTO home(body,loud,copied) VALUES(?,?,?)", params![p, loud, copied])?;
            }
            // Less than the two days for which the phone knows what it already had.
            self.0.execute("DELETE FROM home WHERE at<unixepoch()-144000", [])?;
            Ok(())
        })
    }

    /// The phone has everything up to `since`. Returns where to go on: a number this database never gave out counts from the start.
    pub fn hosted_until(&self, since: i64) -> Result<i64> {
        let last: i64 = self.0.query_row("SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='home'),0)", [], |r| r.get(0))?;
        let since = if (0..=last).contains(&since) { since } else { 0 };
        self.0.execute("UPDATE home SET copied=1 WHERE id<=? AND copied=0", [since])?;
        Ok(since)
    }

    /// (id, sealed part, seconds) after `since`, oldest first.
    pub fn hosted(&self, since: i64, limit: i64) -> Result<Vec<(i64, String, i64)>> {
        let mut s = self.0.prepare("SELECT id,body,at FROM home WHERE id>? ORDER BY id LIMIT ?")?;
        Ok(s.query_map([since, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    /// What the phone has not fetched for `age` seconds. The free relay keeps nothing longer than half a day.
    pub fn waiting_copies(&self, age: i64, loud: bool) -> Result<Vec<(i64, String)>> {
        let mut s = self.0.prepare("SELECT id,body FROM home WHERE copied=0 AND at<=unixepoch()-?1 AND at>unixepoch()-43200 AND loud>=?2 ORDER BY id LIMIT 40")?;
        Ok(s.query_map(params![age, loud], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    /// What was sealed with an old key is of no use to the new phone.
    pub fn unhost(&self) -> Result<()> {
        self.0.execute("DELETE FROM home", [])?;
        Ok(())
    }

    pub fn copied(&self, id: i64) -> Result<()> {
        self.0.execute("UPDATE home SET copied=1 WHERE id=?", [id])?;
        Ok(())
    }

    /// Adds to the relay messages used and returns those of the last 24 hours, the window ntfy counts in.
    pub fn relay_used(&self, more: i64) -> Result<i64> {
        if more > 0 {
            self.0.execute("INSERT INTO relay VALUES(unixepoch()/3600,?) ON CONFLICT(hour) DO UPDATE SET n=n+excluded.n", [more])?;
            self.0.execute("DELETE FROM relay WHERE hour<unixepoch()/3600-48", [])?;
        }
        Ok(self.0.query_row("SELECT coalesce(sum(n),0) FROM relay WHERE hour>unixepoch()/3600-24", [], |r| r.get(0))?)
    }

    /// Whether `seconds` have passed since this was last true for `k`.
    pub fn every(&self, k: &str, seconds: i64) -> Result<bool> {
        let n = self.0.execute(
            "INSERT INTO meta VALUES(?1,unixepoch()) ON CONFLICT(k) DO UPDATE SET v=excluded.v WHERE CAST(v AS INTEGER)<=unixepoch()-?2",
            params![k, seconds],
        )?;
        Ok(n == 1)
    }

    /// Seconds since `k` was set to a time by `every`.
    pub fn since(&self, k: &str) -> Result<Option<i64>> {
        Ok(self.0.query_row("SELECT unixepoch()-CAST(v AS INTEGER) FROM meta WHERE k=?", [k], |r| r.get(0)).optional()?)
    }

    pub fn add_send(&self, cid: &str, chat: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO sends(cid,chat,text) VALUES(?,?,?)", [cid, chat, text])?;
        Ok(())
    }

    pub fn sends(&self) -> Result<Vec<Send>> {
        let mut s = self.0.prepare("SELECT id,cid,chat,text,unixepoch()-at,typing FROM sends ORDER BY id")?;
        let row = |r: &Row| Ok(Send { id: r.get(0)?, cid: r.get(1)?, chat: r.get(2)?, text: r.get(3)?, age: r.get(4)?, typing: r.get(5)? });
        Ok(s.query_map([], row)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn typing(&self, id: i64, on: bool) -> Result<()> {
        self.0.execute("UPDATE sends SET typing=? WHERE id=?", params![on, id])?;
        Ok(())
    }

    /// False when it was already gone.
    pub fn drop_send(&self, id: i64) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM sends WHERE id=?", [id])? == 1)
    }

    pub fn add_message(&self, chat: &str, text: &str, how: &str) -> Result<Msg> {
        self.0.execute("INSERT INTO messages(channel,text,how) VALUES(?,?,?)", [chat, text, how])?;
        let id = self.0.last_insert_rowid();
        Ok(self.0.query_row(&format!("{MSG} WHERE id=?"), [id], msg)?)
    }

    /// Whether this very text went to this place in the last ten minutes. Short words are said twice on purpose.
    pub fn just_sent(&self, chat: &str, thread: &str, text: &str) -> Result<bool> {
        Ok(text.trim().chars().count() > 20 && self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE channel=? AND thread=? AND trim(text)=trim(?) AND how IN ('me','auto') AND at>unixepoch()-600)",
            [chat, thread, text],
            |r| r.get(0),
        )?)
    }

    /// What the assistant said by itself last for this task, when the owner has not written there since.
    pub fn owed(&self, t: &Task) -> Result<Option<String>> {
        let key = crate::toasts::thread_key(&t.link).unwrap_or_default();
        Ok(self.0.query_row(
            "SELECT detail FROM log l WHERE task=?1 AND actor='trợ lý' AND action='tự trả lời' AND id=(SELECT max(id) FROM log WHERE task=?1 AND actor='trợ lý' AND action='tự trả lời')
             AND NOT EXISTS(SELECT 1 FROM log WHERE task=?1 AND id>l.id AND action='gửi Slack' AND detail='đã gửi')
             AND NOT EXISTS(SELECT 1 FROM messages WHERE channel=?2 AND how='me' AND (?3='' OR thread IN ('',?3)) AND at>=CAST(strftime('%s',l.at,'utc') AS INTEGER))",
            params![t.id, t.channel, key], |r| r.get(0)).optional()?)
    }

    /// Once: takes passwords that others wrote out of what was kept before they were left out.
    fn hide_old(&self) -> Result<()> {
        if self.meta("hid")?.is_some() {
            return Ok(());
        }
        self.0.pragma_update(None, "secure_delete", true)?;
        self.whole(|| {
            let mut s = self.0.prepare("SELECT id,text FROM messages")?;
            let all = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            let mut gone = vec![];
            for (id, text) in all {
                let (now, some) = crate::flow::hide(&text);
                if now != text {
                    self.0.execute("UPDATE messages SET text=? WHERE id=?", params![now, id])?;
                }
                gone.extend(some);
            }
            // A short one such as "123" stands in many places that have nothing to do with it.
            gone.retain(|x| x.len() >= 6 && x.chars().any(|c| !c.is_ascii_alphabetic()));
            gone.sort_by_key(|x| std::cmp::Reverse(x.len()));
            gone.dedup();
            let tasks = ["context", "title", "summary", "plan", "draft", "question", "report", "quote"].map(|c| ("tasks", c));
            for x in &gone {
                for (table, col) in tasks.iter().chain(&[("log", "detail"), ("feed", "v"), ("outbox", "v"), ("memory", "body"), ("threads", "title"), ("notes", "text"), ("meta", "v")]) {
                    self.0.execute(&format!("UPDATE {table} SET {col}=replace({col},?1,'•••') WHERE instr({col},?1)>0"), [x])?;
                }
            }
            self.set_meta("hid", "1")
        })?;
        // Earlier versions of a row stay in unused parts of the file and in the journal until this.
        if let Err(e) = self.0.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);") {
            crate::log::note(format!("không dọn được chỗ trống trong dữ liệu: {e}"));
        }
        Ok(())
    }

    /// The name a Slack chat goes by here, by its number there.
    pub fn chat_of(&self, id: &str) -> Result<Option<String>> {
        Ok(self.0.query_row("SELECT chat FROM threads WHERE key>=?1||':' AND key<?1||';' ORDER BY at DESC LIMIT 1", [id], |r| r.get(0)).optional()?)
    }

    pub fn put_in_thread(&self, message: i64, key: &str) -> Result<()> {
        self.0.execute("UPDATE messages SET thread=? WHERE id=?", params![key, message])?;
        Ok(())
    }

    /// What was said in one thread. Messages whose thread is unknown are kept in, so nothing is hidden.
    pub fn thread_messages(&self, chat: &str, key: &str, limit: i64) -> Result<Vec<Msg>> {
        let mut s = self.0.prepare(&format!(
            "{MSG} WHERE at>unixepoch()-86400 AND channel=? AND thread IN(?,'') ORDER BY id DESC LIMIT ?"
        ))?;
        let mut v = s.query_map(params![chat, key, limit], msg)?.collect::<rusqlite::Result<Vec<_>>>()?;
        v.reverse();
        Ok(v)
    }

    /// Remembers a thread by the first message seen in it.
    pub fn see_thread(&self, key: &str, chat: &str, text: &str) -> Result<()> {
        let title: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect();
        self.0.execute(
            "INSERT INTO threads(key,chat,title) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET at=unixepoch()",
            [key, chat, &title],
        )?;
        Ok(())
    }

    /// (key, chat, title, auto, at) of threads from the last week, and of every one switched on.
    pub fn threads(&self) -> Result<Vec<Thread>> {
        let mut s = self.0.prepare("SELECT key,chat,title,auto,at FROM threads WHERE auto=1 OR at>unixepoch()-604800 ORDER BY auto DESC, at DESC LIMIT 60")?;
        Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn thread_auto(&self, key: &str) -> Result<bool> {
        Ok(self.0.query_row("SELECT auto FROM threads WHERE key=?", [key], |r| r.get(0)).optional()?.unwrap_or(false))
    }

    /// False when that thread is not known.
    pub fn set_thread_auto(&self, key: &str, on: bool) -> Result<bool> {
        Ok(self.0.execute("UPDATE threads SET auto=? WHERE key=?", params![on, key])? == 1)
    }

    pub fn threads_off(&self) -> Result<()> {
        self.0.execute("UPDATE threads SET auto=0", [])?;
        Ok(())
    }

    /// The Claude session that has been answering a conversation, unless it went quiet.
    pub fn talk(&self, key: &str, seconds: i64) -> Result<Option<String>> {
        Ok(self.0.query_row(
            "SELECT s.sid FROM meta m JOIN sessions s ON s.sid=m.v WHERE m.k=? AND s.at>unixepoch()-?",
            params![key, seconds], |r| r.get(0)).optional()?)
    }

    /// Finished session work whose answer was sent and that nobody touched for a while.
    pub fn answered(&self, idle: i64) -> Result<Vec<Task>> {
        let mut s = self.0.prepare(&format!(
            "SELECT {COLS} FROM tasks WHERE status='fixed' AND kind IN('session','work') AND draft='' AND question='' AND event='' AND updated<=unixepoch()-?
             AND report NOT LIKE 'PR CHỜ BẠN DUYỆT CODE%' AND NOT EXISTS(SELECT 1 FROM meta WHERE k='waits:'||tasks.id AND v<>'')
             AND EXISTS(SELECT 1 FROM log WHERE log.task=tasks.id AND action='gửi Slack' AND detail='đã gửi')"))?;
        Ok(s.query_map([idle], task)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Messages of the last day, oldest first, of one conversation or of all.
    pub fn messages(&self, chat: Option<&str>, limit: i64) -> Result<Vec<Msg>> {
        let mut s = self.0.prepare(&format!(
            "{MSG} WHERE at>unixepoch()-86400 AND (?1 IS NULL OR channel=?1) ORDER BY id DESC LIMIT ?2"
        ))?;
        let mut v = s.query_map(params![chat, limit], msg)?.collect::<rusqlite::Result<Vec<_>>>()?;
        v.reverse();
        Ok(v)
    }

    /// Remembers after a new message what kind of chat this is. The link says it for sure (D is a direct chat, C and G
    /// are channels and groups); what the messages look like only helps while there is nothing better.
    pub fn learn_direct(&self, chat: &str, link: &str) -> Result<bool> {
        let key = format!("direct:{chat}");
        let id = link.split_once("&id=").map_or("", |x| x.1);
        if id.starts_with(['C', 'G']) {
            self.set_meta(&key, "channel")?;
        } else if id.starts_with('D') {
            self.set_meta(&key, "yes")?;
        } else if !matches!(self.meta(&key)?.as_deref(), Some("yes" | "channel")) {
            let looks = self.is_direct(chat)?;
            self.set_meta(&key, if looks { "looks" } else { "" })?;
        }
        self.is_direct(chat)
    }

    /// Channels and groups show as "Person: text", or have a channel-like name.
    pub fn is_direct(&self, chat: &str) -> Result<bool> {
        if chat.contains('#') || !chat.contains(char::is_whitespace) && chat.to_lowercase() == chat {
            return Ok(false);
        }
        let known = self.meta(&format!("direct:{chat}"))?.unwrap_or_default();
        if matches!(known.as_str(), "yes" | "channel") {
            return Ok(known == "yes");
        }
        let named = |t: &str| {
            t.split_once(": ").is_some_and(|(who, _)| {
                who.chars().count() <= 50 && !who.contains('\n') && (who.starts_with('[') || who.contains(' '))
            })
        };
        let got: Vec<_> = self.messages(Some(chat), 50)?.into_iter().filter(|m| m.how == "in").collect();
        // A day of silence does not turn a person into a channel.
        Ok(if got.is_empty() { known == "looks" } else { !got.iter().all(|m| named(&m.text)) })
    }

    /// Every chat anything was ever written in, the latest first.
    pub fn chats(&self) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT channel FROM messages GROUP BY channel ORDER BY max(id) DESC LIMIT 200")?;
        Ok(s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn auto(&self, chat: &str) -> Result<bool> {
        // A choice made for one person beats the switch for everyone.
        let own = self.0.query_row("SELECT auto FROM chats WHERE name=?", [chat], |r| r.get(0)).optional()?;
        match own {
            Some(on) => Ok(on),
            None => self.flag("auto_all"),
        }
    }

    /// Something is being read, done or typed right now, and would be cut off by a restart.
    pub fn at_work(&self) -> Result<bool> {
        Ok(self.0.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE status IN ('triaging','fixing')) OR EXISTS(SELECT 1 FROM meta WHERE k LIKE 'sending:%' AND v NOT IN ('','0')) OR EXISTS(SELECT 1 FROM sends WHERE typing)", [], |r| r.get(0))?)
    }

    pub fn flag(&self, name: &str) -> Result<bool> {
        Ok(self.meta(name)?.as_deref() == Some("1"))
    }

    /// The switch for everyone starts from a clean slate, in either direction, and so does everybody's own.
    pub fn set_auto_all(&self, on: bool) -> Result<()> {
        self.0.execute("DELETE FROM chats", [])?;
        self.0.execute("UPDATE people SET talk=?", [on])?;
        self.set_meta("auto_all", if on { "1" } else { "0" })
    }

    /// True once a day, after the given local time. `name` is the kind of summary.
    pub fn digest_due(&self, name: &str, at: &str) -> Result<bool> {
        let (today, late): (String, bool) =
            self.0.query_row("SELECT date('now','localtime'), strftime('%H:%M','now','localtime')>=?", [at], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if at.is_empty() || !late || self.meta(name)?.as_deref() == Some(&today) {
            return Ok(false);
        }
        self.set_meta(name, &today)?;
        Ok(true)
    }

    pub fn digest(&self) -> Result<String> {
        let list = |sql: &str| -> Result<Vec<String>> {
            let mut s = self.0.prepare(sql)?;
            Ok(s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
        };
        // Something came of it: a message went out, or a run ended well.
        const DONE: &str = "(committed=1 OR EXISTS(SELECT 1 FROM log WHERE task=tasks.id AND (action='gửi Slack' AND detail='đã gửi' OR action='xong')))";
        const TODAY: &str = "date(%,'unixepoch','localtime')=date('now','localtime')";
        let parts = [
            ("CHỜ BẠN", "SELECT '#'||id||' '||title||' ('||sender||')' FROM tasks WHERE status IN('waiting','asking','fixed') ORDER BY id".to_string()),
            ("ĐÃ XONG HÔM NAY", format!("SELECT '#'||id||' '||title FROM tasks WHERE status='closed' AND {DONE} AND {} ORDER BY id", TODAY.replace('%', "updated"))),
            ("ĐÃ ĐÓNG, KHÔNG LÀM", format!("SELECT '#'||id||' '||title FROM tasks WHERE status='closed' AND kind IN('fix','desktop','session','work','question') AND NOT {DONE} AND {} ORDER BY id", TODAY.replace('%', "updated"))),
            ("AI NHẮN HÔM NAY", format!("SELECT channel||': '||count(*)||' tin' FROM messages WHERE how='in' AND {} GROUP BY channel ORDER BY count(*) DESC LIMIT 15", TODAY.replace('%', "at"))),
            ("ĐÃ TỰ TRẢ LỜI", format!("SELECT channel||': '||substr(text,1,120) FROM messages WHERE how='auto' AND {} ORDER BY id LIMIT 30", TODAY.replace('%', "at"))),
        ];
        let mut out = vec!["📋 Tóm tắt hôm nay".to_string()];
        for (name, sql) in parts {
            let got = list(&sql)?;
            if !got.is_empty() {
                out.push(format!("\n{name}\n- {}", got.join("\n- ")));
            }
        }
        if out.len() == 1 {
            out.push("Hôm nay chưa có gì.".into());
        }
        let tomorrow = self.today()? + 1;
        out.push(format!("\n{}", self.plan(tomorrow, tomorrow)?));
        Ok(out.join("\n"))
    }

    /// What the day brings. None on a day with nothing at all.
    pub fn brief(&self) -> Result<Option<String>> {
        let today = self.today()?;
        let mut s = self.0.prepare(&format!("SELECT '- #'||id||' '||CASE {RANK} WHEN 3 THEN 'GẤP: ' WHEN 2 THEN 'Ưu tiên cao: ' ELSE '' END||title FROM tasks WHERE status IN('waiting','asking','fixed') ORDER BY {RANK} DESC, id DESC LIMIT 10"))?;
        let waits: Vec<String> = s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let loose = self.events()?.iter().any(|e| e.start.is_empty() && !e.is_done(0));
        if waits.is_empty() && !loose && self.times(today, today)?.is_empty() {
            return Ok(None);
        }
        let waits = if waits.is_empty() { String::new() } else { format!("\n\nĐang chờ bạn quyết\n{}", waits.join("\n")) };
        Ok(Some(format!("🌅 Chào buổi sáng.\n\n{}{waits}", self.plan(today, today)?)))
    }

    /// Work of other people that has waited for the owner for too long, once for each card, most urgent first.
    pub fn nudges(&self) -> Result<Vec<Task>> {
        let mut s = self.0.prepare(&format!(
            "SELECT {COLS} FROM tasks WHERE status IN ('waiting','asking') AND channel<>?1 AND kind<>'fyi' AND {RANK}>0
             AND updated<=unixepoch()-CASE {RANK} WHEN 3 THEN 1800 WHEN 2 THEN 7200 ELSE 14400 END
             AND time('now','localtime') BETWEEN '08:00' AND '21:30'
             AND NOT EXISTS(SELECT 1 FROM meta WHERE k='nudge:'||tasks.id AND v=CAST(tasks.rev AS TEXT)) ORDER BY {RANK} DESC, id DESC LIMIT 10"))?;
        let all = s.query_map([OWNER], task)?.collect::<rusqlite::Result<Vec<_>>>()?;
        for t in &all {
            self.set_meta(&format!("nudge:{}", t.id), &t.rev.to_string())?;
        }
        Ok(all)
    }

    /// Also the person's own switch for answers, which means the same.
    pub fn set_auto(&self, chat: &str, on: bool) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO chats VALUES(?,?)", params![chat, on])?;
        self.0.execute("UPDATE people SET talk=? WHERE name=?", params![on, chat])?;
        Ok(())
    }

    pub fn auto_chats(&self) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT name FROM chats WHERE auto=1")?;
        Ok(s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn auto_today(&self, chat: &str, thread: &str) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT count(*) FROM messages WHERE channel=? AND thread=? AND how='auto' AND date(at,'unixepoch','localtime')=date('now','localtime')",
            [chat, thread],
            |r| r.get(0),
        )?)
    }

    pub fn create(&self, channel: &str, sender: &str) -> Result<i64> {
        self.0.execute(
            "INSERT INTO tasks(channel,thread,ts,sender,started) VALUES(?,'','',?,unixepoch())",
            [channel, sender],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn get(&self, id: i64) -> Result<Task> {
        Ok(self.0.query_row(&format!("SELECT {COLS} FROM tasks WHERE id=?"), [id], task)?)
    }

    /// Unanswered chat task of a conversation. Real work is kept apart. Notifications have no topic boundary, so a task
    /// touched in the last hours (`SAME_TALK`) may be the same topic. Claude tells whether it is.
    pub fn open_for(&self, channel: &str) -> Result<Vec<Task>> {
        let mut s = self.0.prepare(&format!(
                    "SELECT {COLS} FROM tasks WHERE channel=? AND status IN ('triaging','waiting','asking')
                     AND kind NOT IN ('fix','desktop','session','work') AND updated > unixepoch()-{SAME_TALK} ORDER BY id DESC"
        ))?;
        Ok(s.query_map([channel], task)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Tasks of a conversation that were settled with the other side in the last hours: answered or let go, or work
    /// whose result was sent there. What the owner ended stays ended, and code that was not pushed is left alone.
    pub fn settled_for(&self, channel: &str) -> Result<Vec<Task>> {
        let mut s = self.0.prepare(&format!(
            "SELECT {COLS} FROM tasks WHERE channel=?1 AND updated>unixepoch()-{SAME_TALK} AND (committed=0 OR pushed=1) AND (
               status='closed' AND kind IN ('reply','question','fyi')
                 AND NOT EXISTS(SELECT 1 FROM meta WHERE k='into:'||tasks.id AND v<>'')
                 AND NOT EXISTS(SELECT 1 FROM log WHERE id=(SELECT max(id) FROM log WHERE task=tasks.id) AND actor='chủ' AND action='kết thúc')
               OR status='fixed' AND kind IN ('fix','session','work') AND draft='' AND target=?1
                 AND EXISTS(SELECT 1 FROM log WHERE task=tasks.id AND action='gửi Slack' AND detail='đã gửi' AND at>datetime('now','localtime','-{SAME_TALK} seconds'))
             ) ORDER BY updated DESC, id DESC"))?;
        Ok(s.query_map([channel], task)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The tasks a new message of this conversation may belong to, the likeliest first, and whether each is settled.
    pub fn may_join(&self, channel: &str) -> Result<Vec<(Task, bool)>> {
        let mut all: Vec<_> = self.open_for(channel)?.into_iter().map(|t| (t, false)).collect();
        all.extend(self.settled_for(channel)?.into_iter().map(|t| (t, true)));
        let mut at = std::collections::HashMap::new();
        for (t, _) in &all {
            at.insert(t.id, self.0.query_row("SELECT updated FROM tasks WHERE id=?", [t.id], |r| r.get::<_, i64>(0))?);
        }
        // Stable, so of two in the same second the open one comes first.
        all.sort_by_key(|(t, _)| (t.status != "triaging", -at[&t.id]));
        Ok(all)
    }

    /// The threads of a channel this task is about: its own, and those of the messages that were put with it. In a channel
    /// every message that is not an answer starts a thread.
    pub fn keys(&self, t: &Task) -> Result<Vec<String>> {
        let mut all: Vec<_> = crate::toasts::thread_key(&t.link).into_iter().collect();
        let more = self.meta(&format!("keys:{}", t.id))?.unwrap_or_default();
        all.extend(more.split_whitespace().map(String::from));
        all.sort();
        all.dedup();
        Ok(all)
    }

    /// `from` goes on as a part of `into`: whatever is said in its threads later belongs there.
    pub fn put_into(&self, from: &Task, into: &Task) -> Result<()> {
        let mut all = self.keys(into)?;
        all.extend(self.keys(from)?);
        all.sort();
        all.dedup();
        self.set_meta(&format!("keys:{}", into.id), &all.join(" "))?;
        self.set_meta(&format!("into:{}", from.id), &into.id.to_string())
    }

    /// Whether an earlier message of this channel is still being read, so that nobody knows yet what it is about.
    pub fn earlier_unread(&self, t: &Task) -> Result<bool> {
        Ok(self.0.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE channel=? AND id<? AND status='triaging')", params![t.channel, t.id], |r| r.get(0))?)
    }

    /// Short lines that the owner typed to people by hand, those of this chat first. What Claude drafted does not count.
    pub fn own_words(&self, chat: &str) -> Result<Vec<String>> {
        let mut s = self.0.prepare(
            "SELECT text,channel=?1 FROM messages m WHERE how='me' AND length(text) BETWEEN 2 AND 160
             AND NOT EXISTS(SELECT 1 FROM log WHERE action IN('duyệt gửi','gửi theo lời dặn') AND instr(detail,m.text)>0)
             UNION ALL SELECT after,who=?1 FROM signals WHERE kind='sửa câu' AND length(after) BETWEEN 2 AND 160
             ORDER BY 2 DESC LIMIT 60")?;
        let all = s.query_map([chat], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out: Vec<String> = vec![];
        for (x, here) in all {
            // A joke with one friend is no example for everybody else, and neither is what only that chat may know.
            let fits = here || x.split_whitespace().count() > 3 && !x.contains("://") && !x.chars().any(|c| c.is_ascii_digit());
            if fits && !crate::flow::leaks(&x) && !crate::flow::for_the_assistant(&x) && !out.contains(&x) {
                out.push(x);
            }
        }
        out.truncate(12);
        Ok(out)
    }

    /// Remembers how a task was before a new message was put with it, in case that message is about something else.
    pub fn note_state(&self, t: &Task) -> Result<()> {
        let key = |k: &str| self.meta(&format!("{k}:{}", t.id));
        let (updated, started): (i64, i64) = self.0.query_row("SELECT updated,started FROM tasks WHERE id=?", [t.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        // Heard and then considered: the second time the link is already that of the new message.
        let before: serde_json::Value = serde_json::from_str(&key("was")?.unwrap_or_default()).unwrap_or_default();
        let first = |k: &str, now: &str| before[k].as_str().unwrap_or(now).to_string();
        let (link, quote) = (first("link", &t.link), first("quote", &t.quote));
        let was = serde_json::json!({"status":t.status,"kind":t.kind,"link":link,"quote":quote,"updated":updated,"started":started,
            "yes":key("yes")?.unwrap_or_default(),"fresh":key("fresh")?.unwrap_or_default()});
        self.set_meta(&format!("was:{}", t.id), &was.to_string())
    }

    /// The new message is about something else: the task it was put with is again as it was, and the message gets a task
    /// of its own. None when somebody took the task over meanwhile.
    pub fn split(&self, t: &Task) -> Result<Option<(Task, i64)>> {
        let was: serde_json::Value = serde_json::from_str(&self.meta(&format!("was:{}", t.id))?.unwrap_or_default())?;
        let old = |k: &str| was[k].as_str().unwrap_or_default().to_string();
        self.whole(|| {
            if self.advance(t.id, t.rev, &["triaging"], &old("status"))?.is_none() {
                return Ok(None);
            }
            self.0.execute("UPDATE tasks SET kind=?,updated=?,started=? WHERE id=?", params![old("kind"), was["updated"].as_i64(), was["started"].as_i64(), t.id])?;
            if !old("link").is_empty() {
                self.0.execute("UPDATE tasks SET link=?,quote=? WHERE id=?", params![old("link"), old("quote"), t.id])?;
            }
            for (k, v) in [("yes", old("yes")), ("fresh", old("fresh")), ("was", String::new()), ("redo", "0".into())] {
                self.set_meta(&format!("{k}:{}", t.id), &v)?;
            }
            let new = self.create(&t.channel, &t.sender)?;
            self.save(&Task { link: t.link.clone(), quote: t.quote.clone(), ..self.get(new)? })?;
            Ok(Some((self.get(t.id)?, new)))
        })
    }

    /// Takes a settled task up again for a new message. An approval given for what is done says nothing about what comes now.
    pub fn reopen(&self, t: &Task) -> Result<()> {
        self.whole(|| {
            self.set_meta(&format!("yes:{}", t.id), &self.owner_did(t.id, "duyệt plan")?.len().to_string())?;
            if t.status == "fixed" {
                self.set_meta(&format!("fresh:{}", t.id), "1")?;
                self.save(&Task { kind: "question".into(), ..t.clone() })?;
            }
            self.advance(t.id, t.rev, &[&t.status], "triaging")?;
            Ok(())
        })
    }

    /// Whether the owner approved a plan since the task was last taken up.
    #[cfg(test)]
    pub fn approved(&self, task: i64) -> Result<bool> {
        let before = self.meta(&format!("yes:{task}"))?.and_then(|n| n.parse().ok()).unwrap_or(0);
        Ok(self.owner_did(task, "duyệt plan")?.len() > before)
    }

    /// Every open task and the `closed` newest others, newest first, with the time each last changed.
    pub fn recent_tasks(&self, closed: i64) -> Result<Vec<(Task, i64)>> {
        let mut s = self.0.prepare(&format!("SELECT {COLS},updated FROM tasks WHERE status<>'closed' OR id IN (SELECT id FROM tasks WHERE status='closed' ORDER BY updated DESC LIMIT ?) ORDER BY updated DESC"))?;
        Ok(s.query_map([closed], |r| Ok((task(r)?, r.get("updated")?)))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn open_tasks(&self) -> Result<Vec<Task>> {
        let mut s = self
            .0
            .prepare(&format!("SELECT {COLS} FROM tasks WHERE status<>'closed' ORDER BY id"))?;
        Ok(s.query_map([], task)?.collect::<rusqlite::Result<_>>()?)
    }

    /// Moves to `to` only if the caller saw the current revision, and bumps it,
    /// so a stale button or a finished-but-superseded run changes nothing.
    pub fn advance(&self, id: i64, rev: i64, from: &[&str], to: &str) -> Result<Option<Task>> {
        let t = self.get(id)?;
        if t.rev != rev || !from.contains(&t.status.as_str()) {
            return Ok(None);
        }
        self.0.execute(
            "UPDATE tasks SET status=?, rev=rev+1, updated=unixepoch(), started=unixepoch() WHERE id=?",
            params![to, id],
        )?;
        Ok(Some(self.get(id)?))
    }

    /// Saves everything except identity, status and revision.
    pub fn save(&self, t: &Task) -> Result<()> {
        self.0.execute(
            "UPDATE tasks SET context=?,kind=?,title=?,summary=?,plan=?,repo=?,draft=?,question=?,
             branch=?,worktree=?,committed=?,pushed=?,report=?,target=?,sender=?,link=?,quote=?,file=?,trouble=?,event=?,priority=?,helper=?,updated=unixepoch() WHERE id=?",
            params![
                t.context, t.kind, t.title, t.summary, t.plan, t.repo, t.draft, t.question,
                t.branch, t.worktree, t.committed, t.pushed, t.report, t.target, t.sender, t.link, t.quote, t.file, t.trouble, t.event, t.priority, t.helper, t.id
            ],
        )?;
        Ok(())
    }

    pub fn log(&self, task: i64, actor: &str, action: &str, detail: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO log(task,actor,action,detail) VALUES(?,?,?,?)",
            params![task, actor, action, detail],
        )?;
        Ok(())
    }

    /// What the owner did on a task. Asked by column, because the text of `story` also quotes other people.
    pub fn owner_did(&self, task: i64, action: &str) -> Result<Vec<String>> {
        let mut s = self.0.prepare("SELECT detail FROM log WHERE task=? AND actor='chủ' AND action=? ORDER BY id")?;
        Ok(s.query_map(params![task, action], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn triages_today(&self) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT count(*) FROM log WHERE action='triage' AND date(at)=date('now','localtime')",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn remember(&self, t: &Task) -> Result<()> {
        let body = format!(
            "Task {} ({}, repo {}): {}\n{}\nPlan: {}\nKết quả: {}\nDiễn biến:\n{}",
            t.id, t.kind, t.repo, t.title, t.summary, t.plan, t.report.split(crate::flow::CODE).next().unwrap_or_default(), self.story(t.id, &[&t.summary, &t.plan, &t.report], 3000)?
        );
        self.0.execute("DELETE FROM memory WHERE task=?", [t.id])?;
        self.0.execute("INSERT INTO memory(body,task) VALUES(?,?)", params![body, t.id])?;
        Ok(())
    }

    /// The most similar finished tasks among those `allowed`, one per line.
    pub fn recall(&self, text: &str, allowed: impl Fn(&Task) -> bool) -> Result<String> {
        let words = crate::learn::search_words(text);
        if words.is_empty() {
            return Ok(String::new());
        }
        let mut s = self.0.prepare("SELECT rank,body,task FROM memory WHERE memory MATCH ? ORDER BY rank LIMIT 200")?;
        let find = words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" OR ");
        let rows = s.query_map([find], |r| Ok((r.get::<_, f64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let rows = rows.into_iter().filter(|r| self.get(r.2).is_ok_and(|t| allowed(&t))).map(|r| (r.0, r.1)).collect();
        Ok(crate::learn::strong(rows, &words).join("\n---\n"))
    }
}
