//! Whether the assistant may work. It opens only after the owner connected Claude Code, or another AI that can read and
//! write messages (brains.rs); before that, or when the owner
//! switched it off, RSP is an ordinary Slack. The state is kept in the store, so each database has its own.
//! Work passes it in two places: what comes in (`App::hear`, and orders in `App::obey`), and every job (`App::kept`).
use crate::{claude, flow::App, log::note, setup, store::Db};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{future::Future, os::windows::process::CommandExt, path::PathBuf, sync::LazyLock, time::Duration};

/// What an order of the assistant hears while it is closed.
pub const NEED: &str = "Kết nối Claude để dùng trợ lý";
pub const LOST: &str = "Claude mất kết nối, trợ lý đang nghỉ";
const OFF: &str = "Bạn đã tắt trợ lý";
const MISSING: &str = "Chưa thấy Claude Code trên máy";
const SIGNED_OUT: &str = "Claude Code chưa đăng nhập";
/// The owner took Claude Code off reading messages, and no other AI can.
const NO_AI: &str = "Chưa có AI nào sẵn sàng đọc tin";
/// Orders that an ordinary Slack client gives too, or that only keep the phone in step. They work in every state.
const PLAIN: [&str; 7] = ["halt", "ping", "watch", "sync", "send", "cancel", "hello"];
/// What the phone asks for to fill a screen of the assistant. Without it there is nothing to show, and nothing to say.
const QUIET: [&str; 6] = ["sessions", "session_log", "usage", "memory", "rights", "helpers"];
/// Claude's own window for signing in.
const NEW_CONSOLE: u32 = 0x0000_0010;

/// One look at a time, or two misses could be counted for one.
static LOOKING: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Never connected on this computer.
    None,
    /// Connected, and switched off by the owner.
    Off,
    Ready,
    /// Was ready, and now Claude Code is gone or signed out. Work waits.
    Lost,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::None => "none",
            State::Off => "off",
            State::Ready => "ready",
            State::Lost => "lost",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [State::None, State::Off, State::Ready, State::Lost].into_iter().find(|s| s.name() == text)
    }
}

/// One look at Claude Code on this computer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// There, and signed in.
    In,
    /// A clear answer that it cannot be used: not there, or signed out.
    Out(&'static str),
    /// No answer: it took too long, or the program was busy. That changes nothing.
    Unknown,
}

fn has_tasks(db: &Db) -> Result<bool> {
    Ok(db.0.query_row("SELECT EXISTS(SELECT 1 FROM tasks)", [], |r| r.get(0))?)
}

fn missed(db: &Db) -> Result<u32> {
    Ok(db.meta("claude_miss")?.and_then(|x| x.parse().ok()).unwrap_or(0))
}

/// What is kept. A store from before the gate that has tasks was in use, so for its owner nothing changes.
fn known(db: &Db) -> Result<State> {
    match db.meta("claude")?.as_deref().and_then(State::parse) {
        Some(s) => Ok(s),
        None if has_tasks(db)? => Ok(State::Ready),
        None => Ok(State::None),
    }
}

/// The state now. A test database that nobody looked at works as it did before the gate.
pub fn state(db: &Db) -> State {
    match db.meta("claude").ok().flatten().as_deref().and_then(State::parse) {
        Some(s) => s,
        None if cfg!(test) => State::Ready,
        None => known(db).unwrap_or(State::None),
    }
}

/// Whether the assistant works right now. Of the owner's computers only the worker does (twins.rs).
pub fn open(db: &Db) -> bool {
    state(db) == State::Ready && crate::twins::works(db)
}

/// Whether what comes in is kept for the assistant. While Claude is only lost nothing is dropped: it waits. On a
/// computer that is not the worker, or not sure yet, it is the worker's business; twins.rs catches up what it may own.
pub fn keeps(db: &Db) -> bool {
    matches!(state(db), State::Ready | State::Lost) && crate::twins::works(db)
}

/// For the page and the phone: {"state": ..., "why": words}.
pub fn json(db: &Db) -> Value {
    let s = state(db);
    let why = match s {
        State::Ready => String::new(),
        State::Off => OFF.into(),
        State::Lost => LOST.into(),
        State::None => db.meta("claude_why").ok().flatten().filter(|w| !w.is_empty()).unwrap_or_else(|| MISSING.into()),
    };
    json!({"state":s.name(),"why":why})
}

/// Sets the state as it is, for tests.
#[cfg(test)]
pub fn put(db: &Db, s: State) -> Result<()> {
    if matches!(s, State::Ready | State::Lost | State::Off) {
        db.set_meta("claude_was", "1")?;
    }
    db.set_meta("claude_off", if s == State::Off { "1" } else { "0" })?;
    db.set_meta("claude", s.name())
}

/// Takes in one look. Two clear "no" in a row are a change, one is not. Returns the state before and after.
pub fn settle(db: &Db, look: Look) -> Result<(State, State)> {
    db.whole(|| {
        let before = known(db)?;
        let was = db.on("claude_was")? || matches!(before, State::Ready | State::Lost);
        let off = db.on("claude_off")?;
        let after = match look {
            Look::In => {
                db.set_meta("claude_miss", "0")?;
                db.set_meta("claude_was", "1")?;
                if off { State::Off } else { State::Ready }
            }
            Look::Out(why) => {
                let n = missed(db)? + 1;
                db.set_meta("claude_miss", &n.to_string())?;
                if !was {
                    db.set_meta("claude_why", why)?;
                    State::None
                } else if n < 2 {
                    before
                } else if off {
                    State::Off
                } else {
                    State::Lost
                }
            }
            Look::Unknown => before,
        };
        if was {
            db.set_meta("claude_was", "1")?;
        }
        db.set_meta("claude", after.name())?;
        Ok((before, after))
    })
}

/// The owner switches the assistant on or off. Never connected, it stays as it is.
pub fn use_it(db: &Db, on: bool) -> Result<(State, State)> {
    db.whole(|| {
        let before = known(db)?;
        let was = db.on("claude_was")? || matches!(before, State::Ready | State::Lost);
        db.set_meta("claude_off", if on { "0" } else { "1" })?;
        let after = match (was, on) {
            (false, _) => State::None,
            (true, false) => State::Off,
            (true, true) if missed(db)? >= 2 => State::Lost,
            (true, true) => State::Ready,
        };
        if was {
            db.set_meta("claude_was", "1")?;
        }
        db.set_meta("claude", after.name())?;
        Ok((before, after))
    })
}

/// Whether an order works in every state.
pub fn plain(v: &Value) -> bool {
    let kind = v["type"].as_str().unwrap_or("");
    PLAIN.contains(&kind) && !(kind == "send" && v["task"].as_i64().is_some_and(|n| n > 0))
}

/// Whether a refused order goes without a word.
pub fn quiet(v: &Value) -> bool {
    QUIET.contains(&v["type"].as_str().unwrap_or(""))
}

/// Looks at Claude Code itself: found the usual way, and asked with `claude auth status`. Blocks.
pub fn look_now(path: Option<PathBuf>) -> Look {
    let exe = match path.filter(|p| p.is_file()) {
        Some(p) => p,
        None => match claude::find() {
            Ok(p) => p,
            Err(_) => return Look::Out(MISSING),
        },
    };
    match setup::auth(&exe) {
        Some(true) => Look::In,
        Some(false) => Look::Out(SIGNED_OUT),
        None => Look::Unknown,
    }
}

fn is_open(app: &App) -> bool {
    open(&app.db())
}

/// Runs work only while the assistant is open, and holds it where it stands while it is not.
pub async fn held<T>(app: &App, work: impl Future<Output = T>) -> T {
    let mut work = std::pin::pin!(work);
    loop {
        while !is_open(app) {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let closed = async {
            while is_open(app) {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        };
        tokio::select! {
            r = &mut work => return r,
            () = closed => {}
        }
    }
}

/// Looks again: every few seconds while the owner signs in, every minute while not ready or after a miss, every ten
/// minutes while ready.
pub async fn watch(app: std::sync::Arc<App>) -> Result<()> {
    let mut waited = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        waited += 5;
        if let Err(e) = app.brains_tick().await {
            note(format!("AI: {}", crate::log::brief(&e)));
        }
        if waited >= app.claude_wait()? {
            waited = 0;
            app.claude_look().await?;
        }
    }
}

impl App {
    /// Whether the assistant works right now.
    pub fn assistant_on(&self) -> bool {
        is_open(self)
    }

    fn claude_wait(&self) -> Result<u64> {
        let db = self.db();
        let s = state(&db);
        let soon = db.since("claude_soon")?.is_some_and(|x| x < 600);
        let miss = missed(&db)? > 0;
        Ok(if soon && s != State::Ready { 5 } else if s == State::Ready && !miss { 600 } else { 60 })
    }

    /// Looks at Claude Code now, away from the async threads, and at the other AIs the owner connected. Answers the state.
    pub async fn claude_look(&self) -> Result<Value> {
        let _one = LOOKING.lock().await;
        let path = self.cfg.claude_path.clone();
        let look = tokio::task::spawn_blocking(move || look_now(path)).await?;
        self.ai_seen(look).await
    }

    /// Takes one look at Claude Code in, together with the other AIs: one that can read and write messages is enough.
    /// The test hook, beside `claude_seen`.
    pub async fn ai_seen(&self, claude: Look) -> Result<Value> {
        self.brains_load()?;
        let hub = &self.claude.seen.brains;
        let mine = claude == Look::In && hub.claude_reads();
        let others = !mine && hub.ready_for_read(&self.claude).await;
        let look = match claude {
            _ if mine || others => Look::In,
            Look::In => Look::Out(NO_AI),
            other => other,
        };
        self.claude_seen(look).await
    }

    /// Takes one look in, and tells the page and the phone when that changed the state.
    pub async fn claude_seen(&self, look: Look) -> Result<Value> {
        let (before, after) = settle(&self.db(), look)?;
        self.claude_changed(before, after).await
    }

    /// The owner switches the assistant on or off.
    pub async fn claude_use(&self, on: bool) -> Result<Value> {
        let (before, after) = use_it(&self.db(), on)?;
        self.claude_changed(before, after).await
    }

    /// Opens Claude Code's own sign-in with the owner's account. The state follows by itself once it is done.
    pub fn claude_signin(&self) -> Result<Value> {
        let exe = match self.cfg.claude_path.clone().filter(|p| p.is_file()) {
            Some(p) => p,
            None => claude::find()?,
        };
        std::process::Command::new(exe).args(["auth", "login"]).creation_flags(NEW_CONSOLE).spawn().context("không mở được Claude Code")?;
        let db = self.db();
        db.every("claude_soon", 0)?;
        Ok(json(&db))
    }

    async fn claude_changed(&self, before: State, after: State) -> Result<Value> {
        let now = json(&self.db());
        if before == after {
            return Ok(now);
        }
        note(format!("Claude: {} -> {}", before.name(), after.name()));
        self.web.ring();
        let mut v = now.clone();
        v["type"] = json!("claude");
        self.push(v).await?;
        let tell = {
            let db = self.db();
            let tell = after == State::Lost && !db.on("claude_told")?;
            if after == State::Lost {
                db.set_meta("claude_told", "1")?;
            } else if after == State::Ready {
                db.set_meta("claude_told", "0")?;
            }
            tell
        };
        if tell {
            self.tell(&format!("⚠️ {LOST}. Việc đang làm và tin mới được giữ lại, kết nối lại là tôi làm tiếp.")).await?;
        }
        Ok(now)
    }
}
