//! What Slack said, kept on this computer so that the page opens at once: the newest messages of each chat, the threads
//! that were opened, the names of people, the side bar, and the pictures and files. One owner at a time: another one, or
//! signing out, removes all of it. Nothing that signs in is kept: no token, no cookie, no address of a file.
//! Its lock is its own. It is never held together with App::db or the state of Slack, and never over an await.
use crate::log::{brief, note};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::watch;

/// Newest messages kept of each chat, and threads kept.
pub const MSGS: usize = 200;
pub const THREADS: usize = 100;
/// Pictures and files: all of them together, and one.
pub const ALL: u64 = 500_000_000;
pub const ONE: usize = 50_000_000;

/// What one fetch gave, shared with those who asked for the same at the same time.
type Got = Result<(String, Arc<Vec<u8>>), String>;

#[derive(Default)]
pub struct Cache {
    inner: Mutex<Option<(Connection, PathBuf)>>,
    flights: Mutex<HashMap<String, watch::Receiver<Option<Got>>>>,
    /// Bytes of files kept at most; 0 is ALL. Smaller only in the tests.
    pub(crate) most: std::sync::atomic::AtomicU64,
}

/// The name of a kept file: nothing of the address can be read from it.
pub fn name(team: &str, url: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{team}\n{url}").as_bytes()))
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// A sign-in, or an address that carries one, in a word Slack wrote.
fn secret(s: &str) -> bool {
    let token = s.match_indices("xox").any(|(i, _)| s[i + 3..].chars().next().is_some_and(|c| c.is_ascii_lowercase()) && s[i + 4..].starts_with('-'));
    token || s.contains("pub_secret") || (s.starts_with("http") && (s.contains("?t=") || s.contains("&t=")))
}

/// Takes out what must not be kept: words with a sign-in in them, and public links of files.
pub fn scrub(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.retain(|k, _| !matches!(k.as_str(), "permalink_public" | "pub_secret"));
            for x in m.values_mut() {
                if x.as_str().is_some_and(secret) {
                    *x = json!("");
                } else {
                    scrub(x);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(scrub),
        _ => {}
    }
}

const NEWEST: &str = "ORDER BY length(ts) DESC, ts DESC";

/// Removes it when the fetch ends, also when it failed or was dropped half way.
struct Flight<'a>(&'a Mutex<HashMap<String, watch::Receiver<Option<Got>>>>, String);

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.1);
    }
}

fn remove_all(dir: PathBuf, names: Vec<String>) {
    let work = move || for n in names { let _ = std::fs::remove_file(dir.join(n)); };
    match tokio::runtime::Handle::try_current() {
        Ok(h) => { h.spawn_blocking(work); }
        Err(_) => work(),
    }
}

impl Cache {
    /// Opens it in the data folder, once. Without it everything is asked of Slack as before.
    pub fn open(&self, data: &Path) {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if g.is_some() {
            return;
        }
        let dir = data.join("cache").join("slack");
        let start = || -> anyhow::Result<Connection> {
            std::fs::create_dir_all(&dir)?;
            // Half written when the program stopped.
            for e in std::fs::read_dir(&dir)?.flatten() {
                if e.file_name().to_string_lossy().contains(".part") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let c = Connection::open(data.join("slack-cache.db"))?;
            c.busy_timeout(std::time::Duration::from_secs(2))?;
            c.execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS msgs(chat TEXT NOT NULL, thread TEXT NOT NULL, ts TEXT NOT NULL, v TEXT NOT NULL, PRIMARY KEY(chat, thread, ts));
                 CREATE TABLE IF NOT EXISTS chats(chat TEXT PRIMARY KEY, more INTEGER NOT NULL);
                 CREATE TABLE IF NOT EXISTS threads(chat TEXT NOT NULL, ts TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY(chat, ts));
                 CREATE TABLE IF NOT EXISTS people(id TEXT PRIMARY KEY, v TEXT NOT NULL);
                 CREATE TABLE IF NOT EXISTS files(name TEXT PRIMARY KEY, kind TEXT NOT NULL, size INTEGER NOT NULL, used INTEGER NOT NULL);",
            )?;
            Ok(c)
        };
        match start() {
            Ok(c) => *g = Some((c, dir)),
            Err(e) => note(format!("bộ nhớ đệm Slack: {}", brief(&e))),
        }
    }

    pub fn ready(&self) -> bool {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }

    fn with<T>(&self, f: impl FnOnce(&Connection, &Path) -> rusqlite::Result<T>) -> Option<T> {
        let g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let (c, dir) = g.as_ref()?;
        match f(c, dir) {
            Ok(x) => Some(x),
            Err(e) => {
                note(format!("bộ nhớ đệm Slack: {e}"));
                None
            }
        }
    }

    fn meta(&self, k: &str) -> Option<String> {
        self.with(|c, _| c.query_row("SELECT v FROM meta WHERE k=?", [k], |r| r.get(0)).optional()).flatten()
    }

    fn set_meta(&self, k: &str, v: &str) {
        self.with(|c, _| c.execute("INSERT INTO meta(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=?2", [k, v]));
    }

    /// The team and user it is for. Somebody else: everything of the one before goes. Says whether it went.
    pub fn owner(&self, who: &str) -> bool {
        let was = self.meta("who").unwrap_or_default();
        // Also when nobody is written down: an answer still on its way at signing out may have left something.
        let other = was != who;
        if other {
            self.clear();
        }
        if was != who {
            self.set_meta("who", who);
        }
        other && !was.is_empty()
    }

    /// Everything, of everybody. The files go in the background.
    pub fn clear(&self) {
        let gone = self.with(|c, dir| {
            let names: Vec<String> = c.prepare("SELECT name FROM files")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            c.execute_batch("DELETE FROM meta; DELETE FROM msgs; DELETE FROM chats; DELETE FROM threads; DELETE FROM people; DELETE FROM files;")?;
            Ok((dir.to_path_buf(), names))
        });
        if let Some((dir, names)) = gone {
            remove_all(dir, names);
        }
    }

    /// Bytes on the disk: the files and the database.
    pub fn bytes(&self) -> u64 {
        self.with(|c, dir| {
            let files: i64 = c.query_row("SELECT coalesce(sum(size),0) FROM files", [], |r| r.get(0))?;
            let db = dir.parent().and_then(Path::parent).map_or(0, |d| ["slack-cache.db", "slack-cache.db-wal"].iter().filter_map(|n| std::fs::metadata(d.join(n)).ok()).map(|m| m.len()).sum());
            Ok(files.max(0) as u64 + db)
        }).unwrap_or(0)
    }

    // ---- messages ----

    /// Messages as Slack gave them, of the chat (`thread` empty) or of one thread.
    pub fn put(&self, chat: &str, thread: &str, list: &[Value]) {
        if list.is_empty() {
            return;
        }
        self.with(|c, _| {
            let tx = c.unchecked_transaction()?;
            for m in list.iter().filter(|m| !text(m, "ts").is_empty()) {
                let mut m = m.clone();
                scrub(&mut m);
                tx.execute("INSERT INTO msgs(chat,thread,ts,v) VALUES(?1,?2,?3,?4) ON CONFLICT(chat,thread,ts) DO UPDATE SET v=?4", params![chat, thread, text(&m, "ts"), m.to_string()])?;
            }
            if thread.is_empty() {
                tx.execute(&format!("DELETE FROM msgs WHERE chat=?1 AND thread='' AND ts NOT IN (SELECT ts FROM msgs WHERE chat=?1 AND thread='' {NEWEST} LIMIT {MSGS})"), [chat])?;
            }
            tx.commit()
        });
    }

    /// The newest page of a chat as Slack has it now: what is not in it, within its time, was deleted meanwhile.
    /// Without `more` the page is all of the chat.
    pub fn seen(&self, chat: &str, page: &[Value], more: bool) {
        let mut have: Vec<&str> = page.iter().map(|m| text(m, "ts")).filter(|t| !t.is_empty()).collect();
        let oldest = have.iter().copied().reduce(|a, b| if crate::slack::later(a, b) { b } else { a }).unwrap_or("").to_string();
        have.sort_unstable();
        self.with(|c, _| {
            let all: Vec<String> = c.prepare("SELECT ts FROM msgs WHERE chat=? AND thread=''")?.query_map([chat], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            // Nothing in common with what is kept: there may be a gap between them, so the old part goes.
            let apart = more && !oldest.is_empty() && !all.is_empty() && all.iter().all(|t| crate::slack::later(&oldest, t));
            for ts in all.iter().filter(|t| apart || have.binary_search(&t.as_str()).is_err() && (!more || oldest.is_empty() || !crate::slack::later(&oldest, t))) {
                c.execute("DELETE FROM msgs WHERE chat=? AND thread='' AND ts=?", [chat, ts.as_str()])?;
            }
            c.execute("INSERT INTO chats(chat,more) VALUES(?1,?2) ON CONFLICT(chat) DO UPDATE SET more=?2", params![chat, more])
        });
        self.put(chat, "", page);
    }

    /// The newest kept of a chat, oldest first, and whether Slack has more before them. None when nothing is kept.
    pub fn chat(&self, chat: &str) -> Option<(Vec<Value>, bool)> {
        self.with(|c, _| {
            let mut list: Vec<String> = c.prepare(&format!("SELECT v FROM msgs WHERE chat=? AND thread='' {NEWEST} LIMIT {MSGS}"))?.query_map([chat], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            list.reverse();
            let more: Option<bool> = c.query_row("SELECT more FROM chats WHERE chat=?", [chat], |r| r.get(0)).optional()?;
            Ok((list, more))
        }).filter(|x| !x.0.is_empty()).map(|(l, more)| (l.iter().filter_map(|v| serde_json::from_str(v).ok()).collect(), more.unwrap_or(true)))
    }

    /// The oldest kept of a chat: an older page goes on from there.
    pub fn oldest(&self, chat: &str) -> Option<String> {
        self.with(|c, _| c.query_row("SELECT ts FROM msgs WHERE chat=? AND thread='' ORDER BY length(ts), ts LIMIT 1", [chat], |r| r.get(0)).optional()).flatten()
    }

    /// A thread that was opened, with all of it as Slack gave it now.
    pub fn thread_put(&self, chat: &str, ts: &str, list: &[Value]) {
        self.with(|c, _| {
            c.execute("INSERT INTO threads(chat,ts,at) VALUES(?1,?2,(SELECT coalesce(max(at),0)+1 FROM threads)) ON CONFLICT(chat,ts) DO UPDATE SET at=(SELECT coalesce(max(at),0)+1 FROM threads)", [chat, ts])?;
            c.execute("DELETE FROM msgs WHERE chat=? AND thread=?", [chat, ts])?;
            c.execute(&format!("DELETE FROM threads WHERE chat||':'||ts NOT IN (SELECT chat||':'||ts FROM threads ORDER BY at DESC LIMIT {THREADS})"), [])?;
            c.execute("DELETE FROM msgs WHERE thread<>'' AND chat||':'||thread NOT IN (SELECT chat||':'||ts FROM threads)", [])
        });
        self.put(chat, ts, list);
    }

    pub fn thread(&self, chat: &str, ts: &str) -> Option<Vec<Value>> {
        let list: Vec<String> = self.with(|c, _| c.prepare("SELECT v FROM msgs WHERE chat=? AND thread=? ORDER BY length(ts), ts")?.query_map([chat, ts], |r| r.get(0))?.collect::<rusqlite::Result<_>>())?;
        (!list.is_empty()).then(|| list.iter().filter_map(|v| serde_json::from_str(v).ok()).collect())
    }

    /// A new message from the open line: into its chat when that is kept, and into its thread when that was opened.
    pub fn heard(&self, chat: &str, m: &Value) {
        let (ts, th) = (text(m, "ts"), text(m, "thread_ts"));
        let reply = !th.is_empty() && th != ts;
        let (kept, opened) = self.with(|c, _| {
            let kept = c.query_row("SELECT 1 FROM msgs WHERE chat=? AND thread='' LIMIT 1", [chat], |_| Ok(())).optional()?.is_some();
            let opened = c.query_row("SELECT 1 FROM threads WHERE chat=? AND ts=?", [chat, if reply { th } else { ts }], |_| Ok(())).optional()?.is_some();
            Ok((kept, opened))
        }).unwrap_or((false, false));
        if kept && (!reply || text(m, "subtype") == "thread_broadcast") {
            self.put(chat, "", std::slice::from_ref(m));
        }
        if opened {
            self.put(chat, if reply { th } else { ts }, std::slice::from_ref(m));
        }
    }

    /// The newest of one message, wherever it is kept.
    pub fn find(&self, chat: &str, ts: &str) -> Option<Value> {
        let v: String = self.with(|c, _| c.query_row("SELECT v FROM msgs WHERE chat=? AND ts=? LIMIT 1", [chat, ts], |r| r.get(0)).optional()).flatten()?;
        serde_json::from_str(&v).ok()
    }

    /// An edit: every place that keeps the message gets the new one.
    pub fn changed(&self, chat: &str, m: &Value) {
        let mut m = m.clone();
        scrub(&mut m);
        self.with(|c, _| c.execute("UPDATE msgs SET v=?3 WHERE chat=?1 AND ts=?2", params![chat, text(&m, "ts"), m.to_string()]));
    }

    pub fn gone(&self, chat: &str, ts: &str) {
        self.with(|c, _| {
            c.execute("DELETE FROM msgs WHERE chat=?1 AND thread=?2", [chat, ts])?;
            c.execute("DELETE FROM threads WHERE chat=?1 AND ts=?2", [chat, ts])?;
            c.execute("DELETE FROM msgs WHERE chat=? AND ts=?", [chat, ts])
        });
    }

    /// An emoji given or taken back.
    pub fn react(&self, chat: &str, ts: &str, name: &str, user: &str, on: bool) {
        let Some(mut m) = self.find(chat, ts) else { return };
        let mut all = m["reactions"].as_array().cloned().unwrap_or_default();
        match all.iter().position(|r| r["name"] == name) {
            Some(i) => {
                let mut users: Vec<Value> = all[i]["users"].as_array().cloned().unwrap_or_default();
                let had = users.iter().any(|u| u == user);
                if on && !had {
                    users.push(json!(user));
                } else if !on && had {
                    users.retain(|u| u != user);
                } else {
                    return;
                }
                let n = (all[i]["count"].as_i64().unwrap_or(0) + if on { 1 } else { -1 }).max(users.len() as i64);
                if n <= 0 { all.remove(i); } else { all[i]["count"] = json!(n); all[i]["users"] = json!(users); }
            }
            None if on => all.push(json!({"name":name,"count":1,"users":[user]})),
            None => return,
        }
        m["reactions"] = json!(all);
        self.changed(chat, &m);
    }

    /// A file that Slack has now made ready: the kept messages that carry it, with the new file in them.
    pub fn file(&self, f: &Value) -> Vec<(String, Value)> {
        let id = text(f, "id");
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return vec![];
        }
        let rows: Vec<(String, String)> = self.with(|c, _| c.prepare("SELECT chat,v FROM msgs WHERE v LIKE ?")?.query_map([format!("%\"id\":\"{id}\"%")], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()).unwrap_or_default();
        let mut out: Vec<(String, Value)> = vec![];
        for (chat, v) in rows {
            let Ok(mut m) = serde_json::from_str::<Value>(&v) else { continue };
            let Some(list) = m["files"].as_array_mut() else { continue };
            let Some(one) = list.iter_mut().find(|x| x["id"] == id) else { continue };
            *one = f.clone();
            if !out.iter().any(|o| o.0 == chat && o.1["ts"] == m["ts"]) {
                self.changed(&chat, &m);
                out.push((chat, m));
            }
        }
        out
    }

    // ---- people and the side bar, for the start before Slack is there ----

    pub fn people(&self, ids: &[String]) -> Vec<(String, Value)> {
        self.with(|c, _| {
            let mut s = c.prepare("SELECT v FROM people WHERE id=?")?;
            let mut out = vec![];
            for id in ids {
                if let Some(v) = s.query_row([id], |r| r.get::<_, String>(0)).optional()? && let Ok(v) = serde_json::from_str(&v) {
                    out.push((id.clone(), v));
                }
            }
            Ok(out)
        }).unwrap_or_default()
    }

    pub fn person(&self, id: &str, v: &Value) {
        let mut v = v.clone();
        scrub(&mut v);
        self.with(|c, _| c.execute("INSERT INTO people(id,v) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET v=?2", [id, v.to_string().as_str()]));
    }

    pub fn home(&self) -> Option<Value> {
        serde_json::from_str(&self.meta("home")?).ok()
    }

    pub fn set_home(&self, h: &Value) {
        let mut h = h.clone();
        scrub(&mut h);
        self.set_meta("home", &h.to_string());
    }

    // ---- pictures and files ----

    /// A kept file and its kind, as the index says. One that is not all there is forgotten.
    pub async fn file_get(&self, name: &str) -> Option<(String, Vec<u8>)> {
        let (kind, size, path) = self.with(|c, dir| {
            c.query_row("SELECT kind,size FROM files WHERE name=?", [name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, dir.join(name)))).optional()
        }).flatten()?;
        match tokio::fs::read(&path).await {
            Ok(data) if data.len() as i64 == size => {
                self.with(|c, _| c.execute("UPDATE files SET used=(SELECT coalesce(max(used),0)+1 FROM files) WHERE name=?", [name]));
                Some((kind, data))
            }
            _ => {
                self.with(|c, _| c.execute("DELETE FROM files WHERE name=?", [name]));
                let _ = tokio::fs::remove_file(&path).await;
                None
            }
        }
    }

    /// Keeps a file under a temporary name first, so that a half written one is never taken. The oldest used go when
    /// there is too much.
    pub async fn file_put(&self, name: &str, kind: &str, data: &[u8]) {
        if data.len() > ONE || kind.trim().to_lowercase().starts_with("text/html") || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
            return;
        }
        let Some(dir) = self.with(|_, dir| Ok(dir.to_path_buf())) else { return };
        let most = match self.most.load(std::sync::atomic::Ordering::Relaxed) { 0 => ALL, n => n } as i64;
        let (tmp, path) = (dir.join(format!("{name}.part{}", std::process::id())), dir.join(name));
        if tokio::fs::write(&tmp, data).await.is_err() || tokio::fs::rename(&tmp, &path).await.is_err() {
            let _ = tokio::fs::remove_file(&tmp).await;
            return;
        }
        let old = self.with(|c, _| {
            c.execute("INSERT INTO files(name,kind,size,used) VALUES(?1,?2,?3,(SELECT coalesce(max(used),0)+1 FROM files)) ON CONFLICT(name) DO UPDATE SET kind=?2,size=?3,used=(SELECT coalesce(max(used),0)+1 FROM files)",
                params![name, kind, data.len() as i64])?;
            let mut total: i64 = c.query_row("SELECT coalesce(sum(size),0) FROM files", [], |r| r.get(0))?;
            let mut out = vec![];
            let all: Vec<(String, i64)> = c.prepare("SELECT name,size FROM files ORDER BY used")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            for (n, size) in all {
                if total <= most {
                    break;
                }
                c.execute("DELETE FROM files WHERE name=?", [&n])?;
                total -= size;
                out.push(n);
            }
            Ok(out)
        }).unwrap_or_default();
        if !old.is_empty() {
            remove_all(dir, old);
        }
    }

    /// Fetches once what several ask for at the same time. Whoever comes while it is fetched gets the same answer; when
    /// the fetch fails or is dropped, it is forgotten, and the next one fetches again.
    pub async fn once<F, Fut>(&self, key: &str, work: F) -> anyhow::Result<(String, Arc<Vec<u8>>)>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<(String, Vec<u8>)>>,
    {
        let mut work = Some(work);
        loop {
            let wait = {
                let mut m = self.flights.lock().unwrap_or_else(PoisonError::into_inner);
                match m.get(key) {
                    Some(rx) => Err(rx.clone()),
                    None => {
                        let (tx, rx) = watch::channel(None);
                        m.insert(key.to_string(), rx);
                        Ok(tx)
                    }
                }
            };
            match wait {
                Ok(tx) => {
                    let _flight = Flight(&self.flights, key.to_string());
                    let f = work.take().expect("led once");
                    let got: Got = f().await.map(|(k, d)| (k, Arc::new(d))).map_err(|e| e.to_string());
                    let _ = tx.send(Some(got.clone()));
                    return got.map_err(anyhow::Error::msg);
                }
                Err(mut rx) => loop {
                    let got = rx.borrow_and_update().clone();
                    if let Some(got) = got {
                        return got.map_err(anyhow::Error::msg);
                    }
                    // The one fetching it was dropped: this one fetches.
                    if rx.changed().await.is_err() {
                        break;
                    }
                },
            }
        }
    }

    /// How many fetches are going on, for the tests.
    #[cfg(test)]
    pub fn flying(&self) -> usize {
        self.flights.lock().unwrap().len()
    }
}
