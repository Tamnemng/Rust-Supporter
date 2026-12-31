//! The same assistant in a browser. The page comes from this computer, over the tunnel or on this computer itself, and
//! everything it says is sealed with a key of its own. That key stands behind the # of the link, which browsers do not
//! send, and can be taken back without touching the phone.
use crate::{
    flow::App,
    home::{Answer, answer, same},
    log::{brief, note},
    phone::{Key, age},
    sessions::now,
    store::Db,
};
use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::{BodyExt, Limited};
use hyper::{Method, Request, StatusCode, body::Incoming, header::HeaderValue};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, watch};

pub const UP: &str = "web-up";
pub const DOWN: &str = "web-down";
/// Tried first, so that a bookmark on this computer goes on working.
pub const PORT: u16 = 47615;
/// Cloudflare gives up at 100 seconds.
const HOLD: Duration = Duration::from_secs(25);
/// What the owner may paste into a message, sealed.
const BODY: usize = 400_000;
/// A file saved from the page "Code", sealed.
const SAVE: usize = 6_000_000;
/// What a browser may ask for. The rest belongs to the phone's own housekeeping.
const ORDERS: [&str; 33] = ["action", "halt", "text", "send", "cancel", "prompt", "new_session", "stop_session", "watch", "auto", "auto_thread", "auto_all", "auto_off", "autopilot", "full",
    "status", "event_save", "event_drop", "event_done", "helper_save", "helper_drop", "memory_save", "memory_drop", "memory_keep",
    "repo", "repo_add", "repo_drop", "person_save", "person_drop", "lore_save", "lore_drop", "lore_on", "screen"];

#[cfg(test)]
const TRIAL: &str = "đây là bản xem thử Slack, trợ lý chỉ chạy khi cài bản thật";

pub struct Web {
    /// Looks the key up, and makes one.
    pub read: fn() -> Option<Key>,
    pub make: fn() -> Result<Key>,
    known: Mutex<Option<(Instant, Option<Key>)>>,
    news: watch::Sender<()>,
    polls: Semaphore,
    sessions: tokio::sync::Mutex<Option<(Instant, Value)>>,
}

impl Default for Web {
    fn default() -> Self {
        Self { read: || None, make: || bail!("không có chỗ cất khoá"), known: Default::default(), news: watch::channel(()).0, polls: Semaphore::new(12), sessions: Default::default() }
    }
}

impl Web {
    pub fn new(read: fn() -> Option<Key>, make: fn() -> Result<Key>) -> Self {
        Self { read, make, ..Default::default() }
    }

    pub fn ring(&self) {
        self.news.send_replace(());
    }

    /// Rings with every change. For a computer that passes the page's questions on to the one that works.
    pub fn news(&self) -> watch::Receiver<()> {
        self.news.subscribe()
    }

    /// A new key. Links and codes of the old one stop working at once here.
    pub fn renew(&self) -> Result<Key> {
        let k = (self.make)()?;
        *self.known.lock().unwrap() = None;
        Ok(k)
    }

    /// Looked up again every few seconds, because `deskdive-assistant web off` is another process.
    pub fn key(&self) -> Option<Key> {
        let mut known = self.known.lock().unwrap();
        if known.as_ref().is_none_or(|k| k.0.elapsed() > Duration::from_secs(3)) {
            *known = Some((Instant::now(), (self.read)()));
        }
        known.as_ref().and_then(|k| k.1.clone())
    }

    fn key_or_new(&self) -> Result<Key> {
        if let Some(k) = (self.read)() {
            return Ok(k);
        }
        let k = (self.make)()?;
        *self.known.lock().unwrap() = None;
        Ok(k)
    }
}

pub fn door(key: &Key) -> String {
    key.topic("web")
}

pub fn link(base: &str, key: &Key) -> String {
    format!("{}/{}/#{}", base.trim_end_matches('/'), door(key), key.text())
}

/// The page, and the rule that nothing but its own script runs in it. Chime's script is the one file it may load, checked
/// by its sum, and Chime's own hosts are the only ones it may talk to besides this computer. "Code" is a page in a frame.
static PAGE: LazyLock<(String, String)> = LazyLock::new(|| {
    let sum = |x: &[u8]| STANDARD.encode(Sha256::digest(x));
    let css = [include_str!("../web/app.css"), include_str!("../web/slack.css"), include_str!("../web/huddle.css"), include_str!("../web/look.css"), include_str!("../web/bubble.css"), include_str!("../web/split.css"), include_str!("../web/news.css"), include_str!("../web/skills.css"), include_str!("../web/brains.css"), include_str!("../web/suggest.css"), include_str!("../web/jobs.css"), include_str!("../web/aide.css"), include_str!("../web/devices.css"), include_str!("../web/twins.css"), include_str!("../web/work.css")].join("\n").replace('\r', "");
    let js = [
        include_str!("../web/slack/data.js"), include_str!("../web/slack/text.js"), include_str!("../web/slack/side.js"), include_str!("../web/slack/talk.js"),
        include_str!("../web/slack/write.js"), include_str!("../web/slack/views.js"), include_str!("../web/slack.js"), include_str!("../web/split.js"), include_str!("../web/huddle.js"), include_str!("../web/look.js"), include_str!("../web/bubble.js"), include_str!("../web/news.js"), include_str!("../web/skills.js"), include_str!("../web/brains.js"), include_str!("../web/suggest.js"), include_str!("../web/jobs.js"), include_str!("../web/work.js"), include_str!("../web/aide.js"), include_str!("../web/devices.js"), include_str!("../web/twins.js"), include_str!("../web/app.js"),
    ].join("\n").replace('\r', "").replace("{{chime}}", &format!("sha256-{}", sum(include_bytes!("../web/vendor/chime.js"))));
    let rule = format!("default-src 'none'; script-src 'sha256-{}' 'self'; style-src 'sha256-{}'; connect-src 'self' wss://*.chime.aws https://*.chime.aws; worker-src blob:; frame-src 'self'; img-src data: blob:; media-src blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'", sum(js.as_bytes()), sum(css.as_bytes()));
    (include_str!("../web/index.html").replace("{{css}}", &css).replace("{{js}}", &js), rule)
});

fn page() -> Answer {
    let mut r = answer(StatusCode::OK, PAGE.0.clone());
    for (k, v) in [("content-type", "text/html; charset=utf-8"), ("content-security-policy", PAGE.1.as_str()), ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"), ("x-robots-tag", "noindex"), ("cross-origin-opener-policy", "same-origin")] {
        r.headers_mut().insert(k, HeaderValue::from_str(v).expect("plain"));
    }
    r
}

/// The page "Code" and its files, with Monaco beside them. Nothing but its own files and Monaco's worker runs there.
/// Monaco puts its styles in place itself, so styles may be inline; scripts may not.
const CODE_RULE: &str = "default-src 'none'; script-src 'self'; worker-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data:; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";
/// Files of other people are shown in a page of its own that can reach nothing: no address, no key, no storage.
const VIEW_RULE: &str = "sandbox allow-scripts; default-src 'none'; script-src 'self'; worker-src blob:; style-src 'self' 'unsafe-inline'; font-src data: blob:; img-src data: blob:; media-src data: blob:; frame-src blob: data:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";
const CODE: [(&str, &str, &[u8]); 17] = [
    ("chime.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/chime.js")),
    ("code", "text/html; charset=utf-8", include_bytes!("../web/code.html")),
    ("code.js", "text/javascript; charset=utf-8", include_bytes!("../web/code.js")),
    ("code.css", "text/css; charset=utf-8", include_bytes!("../web/code.css")),
    ("vendor/monaco.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/monaco.js")),
    ("vendor/monaco.css", "text/css; charset=utf-8", include_bytes!("../web/vendor/monaco.css")),
    ("vendor/editor.worker.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/editor.worker.js")),
    ("git.js", "text/javascript; charset=utf-8", include_bytes!("../web/git.js")),
    ("git.css", "text/css; charset=utf-8", include_bytes!("../web/git.css")),
    ("view", "text/html; charset=utf-8", include_bytes!("../web/view.html")),
    ("view.js", "text/javascript; charset=utf-8", include_bytes!("../web/view.js")),
    // Named "view." so it is served to the sandboxed page like view.js.
    ("view.slides.js", "text/javascript; charset=utf-8", include_bytes!("../web/slides.js")),
    ("view.css", "text/css; charset=utf-8", include_bytes!("../web/view.css")),
    ("vendor/office.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/office.js")),
    ("vendor/three.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/three.js")),
    ("vendor/pdf.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/pdf.js")),
    ("vendor/pdf.worker.js", "text/javascript; charset=utf-8", include_bytes!("../web/vendor/pdf.worker.js")),
];

fn code_file(what: &str) -> Option<Answer> {
    let (name, kind, body) = CODE.iter().find(|f| f.0 == what)?;
    let mut r = answer(StatusCode::OK, String::new());
    *r.body_mut() = http_body_util::Full::new(hyper::body::Bytes::from_static(body));
    let h = r.headers_mut();
    for (k, v) in [("content-type", *kind), ("referrer-policy", "no-referrer"), ("x-content-type-options", "nosniff"), ("x-robots-tag", "noindex"), ("cross-origin-resource-policy", "same-origin")] {
        h.insert(k, HeaderValue::from_static(v));
    }
    // The page of files stands alone (sandboxed), so to the browser it is a stranger that asks for its own scripts.
    if ["view.", "vendor/office", "vendor/three", "vendor/pdf"].iter().any(|p| name.starts_with(p)) {
        h.insert("cross-origin-resource-policy", HeaderValue::from_static("cross-origin"));
    }
    if *name == "view" {
        h.insert("content-security-policy", HeaderValue::from_static(VIEW_RULE));
    }
    if *name == "code" {
        h.insert("content-security-policy", HeaderValue::from_static(CODE_RULE));
        h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    } else if name.starts_with("vendor/") {
        // Five megabytes that only change with a new version, which comes with a new key and so a new address.
        h.insert("cache-control", HeaderValue::from_static("private, max-age=86400"));
    }
    Some(r)
}

pub async fn handle(app: Arc<App>, take: &(dyn Fn(Value) + Send + Sync), at: &str, what: &str, r: Request<Incoming>) -> Answer {
    let nobody = || answer(StatusCode::NOT_FOUND, String::new());
    let Some(key) = app.web.key().filter(|k| same(at, &door(k))) else { return nobody() };
    let what = what.to_string();
    let here = asked_here(r.headers());
    if r.method() == Method::GET && what.is_empty() {
        return page();
    }
    if r.method() == Method::GET && let Some(file) = code_file(&what) {
        return file;
    }
    if r.method() != Method::POST || !matches!(what.as_str(), "state" | "ask" | "do" | "slack") {
        return nobody();
    }
    let most = match what.as_str() {
        "slack" => crate::slack::FILE * 2,
        "ask" => SAVE,
        _ => BODY,
    };
    let body = tokio::time::timeout(Duration::from_secs(if what == "slack" { 90 } else { 20 }), Limited::new(r.into_body(), most).collect()).await;
    let Some(body) = body.ok().and_then(Result::ok).and_then(|b| String::from_utf8(b.to_bytes().to_vec()).ok()) else {
        return answer(StatusCode::BAD_REQUEST, String::new());
    };
    let Ok(mut v) = key.unlock(&format!("{UP}/{what}"), &body) else { return answer(StatusCode::FORBIDDEN, String::new()) };
    // The assistant may work on another of the owner's computers: its questions go there, Slack's stay here.
    let far = crate::twins::far(&app, &what, &v);
    // Whether the page is the one on this computer is said here, never by the page; what goes elsewhere is not.
    if let Some(o) = v.as_object_mut() {
        o.remove("here");
        if here && !far {
            o.insert("here".into(), json!(true));
        }
    }
    let got = match what.as_str() {
        "state" => match app.web.polls.try_acquire() {
            Ok(_slot) if far => crate::twins::state(&app, &v).await,
            Ok(_slot) => app.web_state(&v).await.map(|s| crate::twins::mark(&app, s)),
            Err(_) => return answer(StatusCode::TOO_MANY_REQUESTS, String::new()),
        },
        _ if far => crate::twins::forward(&app, &what, &v).await,
        "ask" => app.web_ask(&v).await,
        // What Slack said is for the owner to read.
        "slack" => Ok(app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()}))),
        // A copy only to look at has nobody behind it who would do anything.
        #[cfg(test)]
        _ if crate::slack::LOOK.load(std::sync::atomic::Ordering::Relaxed) => Ok(json!({"no":TRIAL})),
        _ => order(v, take),
    };
    match got.and_then(|v| key.lock(&format!("{DOWN}/{what}"), &v)) {
        Ok(sealed) => answer(StatusCode::OK, sealed),
        Err(e) => {
            note(format!("bản web: {}", brief(&e)));
            answer(StatusCode::INTERNAL_SERVER_ERROR, String::new())
        }
    }
}

/// An order goes the same way as one from the phone, so it counts once and is refused when it is old.
fn order(mut v: Value, take: &(dyn Fn(Value) + Send + Sync)) -> Result<Value> {
    let kind = v["type"].as_str().unwrap_or("").to_string();
    if !(ORDERS.contains(&kind.as_str()) || kind == "learning") || v["id"].as_str().is_none_or(|x| x.len() < 16) {
        return Ok(json!({"no":"lệnh không hợp lệ"}));
    }
    v["age"] = json!(age(v["at"].as_i64(), 0, now() as i64 / 1000));
    take(v);
    Ok(json!({"ok":true}))
}

/// What a browser keeps of the messages to the phone: those that are said once and stand nowhere else.
pub fn keep(db: &Db, v: &Value) -> Result<()> {
    if v["secret"] != true && matches!(v["type"].as_str(), Some("text" | "session_msg" | "fail" | "agenda_fail" | "events")) {
        db.feed(v)?;
    }
    Ok(())
}

/// The owner's own words and choices, from wherever they came, so that phone and browser show the same conversation.
pub fn mine(v: &Value) -> Option<Value> {
    let text = match v["type"].as_str()? {
        "action" => v["action"].as_str()?,
        "text" | "send" | "prompt" | "new_session" => v["text"].as_str()?,
        _ => return None,
    };
    let mut out = json!({"type":"me","cid":v["id"],"text":text});
    for k in ["task", "sid", "chat"] {
        if !v[k].is_null() {
            out[k] = v[k].clone();
        }
    }
    if v["type"] == "action" {
        out["action"] = json!(true);
    }
    Some(out)
}

impl Db {
    pub fn feed(&self, v: &Value) -> Result<()> {
        self.0.execute("INSERT INTO feed(v) VALUES(?)", [v.to_string()])?;
        self.0.execute("DELETE FROM feed WHERE id<=(SELECT max(id)-4000 FROM feed) OR at<unixepoch()-1209600", [])?;
        Ok(())
    }

    /// (number of the newest, what came after `since`), oldest first.
    fn feed_since(&self, since: i64) -> Result<(i64, Vec<Value>)> {
        let last: i64 = self.0.query_row("SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='feed'),0)", [], |r| r.get(0))?;
        // A number this database never gave out counts from the start.
        let since = if (0..=last).contains(&since) { since } else { 0 };
        let mut s = self.0.prepare("SELECT id,v,at FROM feed WHERE id>? ORDER BY id DESC LIMIT 1500")?;
        let mut rows = s.query_map([since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows.reverse();
        Ok((last, rows.into_iter().map(|(n, v, at)| {
            let mut v: Value = serde_json::from_str(&v).unwrap_or_default();
            v["n"] = json!(n);
            v["at"] = json!(at * 1000);
            v
        }).collect()))
    }

    fn web_chats(&self) -> Result<Vec<Value>> {
        let mut s = self.0.prepare("SELECT channel,id,text,how,at FROM messages WHERE id IN (SELECT max(id) FROM messages GROUP BY channel) ORDER BY id DESC LIMIT 100")?;
        let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|(chat, mid, text, how, at)| {
            let direct = self.is_direct(&chat)?;
            Ok(json!({"chat":chat,"mid":mid,"text":text.chars().take(200).collect::<String>(),"how":how,"at":at * 1000,"direct":direct,"auto":direct && self.auto(&chat)?}))
        }).collect()
    }

    fn web_messages(&self, chat: &str) -> Result<Vec<Value>> {
        let mut s = self.0.prepare("SELECT id,text,how,at,thread,(SELECT who FROM signed WHERE key='m'||messages.id) FROM messages WHERE channel=? ORDER BY id DESC LIMIT 200")?;
        let mut v = s.query_map([chat], |r| Ok(json!({"mid":r.get::<_, i64>(0)?,"text":r.get::<_, String>(1)?,"how":r.get::<_, String>(2)?,"at":r.get::<_, i64>(3)? * 1000,"thread":r.get::<_, String>(4)?,"by":r.get::<_, Option<String>>(5)?})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        v.reverse();
        Ok(v)
    }

    fn web_log(&self, task: i64) -> Result<Vec<Value>> {
        let mut s = self.0.prepare("SELECT at,actor,action,detail FROM log WHERE task=? ORDER BY id DESC LIMIT 200")?;
        let mut v = s.query_map([task], |r| Ok(json!({"at":r.get::<_, String>(0)?,"who":r.get::<_, String>(1)?,"what":r.get::<_, String>(2)?,"text":r.get::<_, String>(3)?.chars().take(6000).collect::<String>()})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        v.reverse();
        Ok(v)
    }
}

impl App {
    /// Tells the owner the way in.
    pub async fn web_link(&self) -> Result<()> {
        let key = self.web.key_or_new()?;
        let Some(url) = self.host.url.lock().unwrap().clone() else {
            return self.tell("⚠️ Đường ra ngoài của máy tính đang chưa nối được nên chưa có link web. Vài phút nữa bạn nhắn \"web\" lại nhé. Trên chính máy tính thì chạy: deskdive-assistant web").await;
        };
        self.push(json!({"type":"text","secret":true,"text":format!("🌐 Bản web, mở bằng trình duyệt nào cũng được:\n{}\n\nAi có link này là điều khiển được trợ lý, đừng gửi cho ai. Trợ lý khởi động lại thì link đổi, khi đó bạn nhắn \"web\" để lấy link mới.", link(&url, &key))})).await
    }

    /// Everything a browser shows, by part, and only the parts it does not have yet. With "wait" it is held until there is one.
    async fn web_state(&self, v: &Value) -> Result<Value> {
        let mut news = self.web.news.subscribe();
        let until = tokio::time::Instant::now() + HOLD;
        let since = v["feed"].as_i64().unwrap_or(0);
        loop {
            news.borrow_and_update();
            let (last, feed) = self.db().feed_since(since)?;
            let mut parts = Map::new();
            for (name, part) in self.web_parts()? {
                let sum = Sha256::digest(part.to_string())[..8].iter().map(|b| format!("{b:02x}")).collect::<String>();
                if v["have"][name].as_str() != Some(&sum) {
                    parts.insert(name.into(), json!({"sum":sum,"v":part}));
                }
            }
            let slack = v["slack"].as_i64().and_then(|n| self.slack.since(n));
            let late = v["wait"] != true || tokio::time::Instant::now() >= until;
            if late || !feed.is_empty() || !parts.is_empty() || slack.is_some() || last < since {
                let claude = crate::gate::json(&self.db());
                return Ok(json!({"now":now(),"feed":feed,"last":last,"parts":parts,"slack":slack,"seq":self.slack.state().seq,"claude":claude}));
            }
            if tokio::time::timeout_at(until, news.changed()).await.is_ok() {
                // What belongs together is written within this time.
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }
    }

    fn web_parts(&self) -> Result<Vec<(&'static str, Value)>> {
        let direct = self.slack.on();
        let db = self.db();
        let mut tasks = vec![];
        for (t, at) in db.recent_tasks(30)? {
            let mut c = self.shown(&t);
            c["at"] = json!(at * 1000);
            c["full"] = json!(db.full(t.id));
            if t.channel == crate::store::OWNER && let Some(chat) = asked_in(&t.context) {
                c["asked_in"] = json!(chat);
            }
            crate::rights::mark(&db, &t, &mut c)?;
            if let Some(place) = db.meta(&format!("waits:{}", t.id))?.filter(|x| !x.is_empty() && t.status != "closed") {
                c["waits_in"] = json!(place.split('|').next());
                c["asked"] = json!(db.meta(&format!("asks:{}", t.id))?.unwrap_or_default());
            }
            if t.status == "closed" {
                // Read when it is opened.
                (c["body"], c["copy"]) = (json!(""), json!(""));
            }
            tasks.push(c);
        }
        let mut agenda = db.agenda("")?;
        // The time it was made would make it new at every look.
        agenda["at"] = json!(0);
        let settings = json!({"autopilot":db.flag("autopilot")?,"auto_all":db.flag("auto_all")?,"full":db.flag("full")?,"full_chats":db.flagged("fullchat:")?,"status":db.meta("status")?.unwrap_or_default(),"version":env!("CARGO_PKG_VERSION"),
            "locked":!direct && crate::sender::locked(),"owner":self.cfg.owner,"folders":self.cfg.scan().into_iter().map(|r| r.name).collect::<Vec<_>>(),"claude":crate::gate::json(&db)});
        Ok(vec![
            ("tasks", json!(tasks)), ("chats", json!(db.web_chats()?)), ("threads", json!(db.threads()?.iter().map(crate::flow::thread_json).collect::<Vec<_>>())),
            ("agenda", agenda), ("helpers", db.helpers_json()?), ("memory", db.memory_json()?), ("settings", settings), ("rights", db.rights_json(&self.cfg.scan())?),
        ])
    }

    /// One thing that is only read when it is looked at.
    async fn web_ask(&self, v: &Value) -> Result<Value> {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        match v["what"].as_str() {
            Some("task") => {
                let db = self.db();
                let id = v["task"].as_i64().context("thiếu số việc")?;
                let Ok(t) = db.get(id) else { return Ok(json!({"gone":true})) };
                Ok(json!({"card":self.shown(&t),"log":db.web_log(id)?}))
            }
            Some("chat") => Ok(json!({"items":self.db().web_messages(&text("chat"))?})),
            Some("sessions") => {
                let mut kept = self.web.sessions.lock().await;
                if let Some((at, v)) = &*kept && at.elapsed() < Duration::from_secs(3) {
                    return Ok(v.clone());
                }
                let v = self.sessions_json().await?;
                *kept = Some((Instant::now(), v.clone()));
                Ok(v)
            }
            Some("session") => Ok(self.session_log(&text("sid"), 40).await?),
            Some("usage") => Ok(self.usage_json().await),
            // The page "Code". Only the owner's page has the key that opens this.
            Some(w) if w.starts_with("desk_") => self.desk(v).await,
            // A file of a repository in VS Code, for the page on this computer only.
            Some("open_with") => Ok(json!({"vscode": v["here"] == true && crate::desk::vscode().is_some()})),
            Some("open_file") => Ok(self.open_file(v).unwrap_or_else(|e| json!({"no": e.to_string()}))),
            Some(w) if w.starts_with("skill_") => self.skill_ask(w, v).await,
            Some(w) if w.starts_with("ai_") => self.brain_ask(w, v).await,
            Some(w) if w.starts_with("suggest") => self.suggest_ask(w, v).await,
            Some(w) if w.starts_with("job_") => self.jobs_ask(w, v).await,
            Some(w) if w.starts_with("device_") => self.device_ask(w, v).await,
            // The owner's computers: which one works, pairing, and the others asking each other.
            Some(w) if w.starts_with("twin_") => self.twin_ask(w, v).await,
            // Another computer checks that this address belongs to the holder of the key.
            Some("code") => self.code_of(v["task"].as_i64().context("thiếu số việc")?).await,
            // The page of a job: what its session does step by step, and what it changed. As 'code', only the owner's
            // page has the key, and a page on another computer asks the one that works.
            Some("trace") => self.trace(v).await,
            Some("changes") => self.changes(v["task"].as_i64().context("thiếu số việc")?).await,
            Some("proof") => Ok(json!({"proof":v["nonce"].as_str().filter(|n| n.len() <= 100)})),
            // Claude Code on this computer: look again, switch the assistant on or off, sign in.
            Some("claude_look") => self.claude_look().await,
            #[cfg(test)]
            Some("claude_use" | "claude_signin") if crate::slack::LOOK.load(std::sync::atomic::Ordering::Relaxed) => Ok(json!({"no":TRIAL})),
            Some("claude_use") => self.claude_use(v["on"] == true).await,
            Some("claude_signin") => Ok(self.claude_signin().unwrap_or_else(|e| json!({"no":e.to_string(),"state":crate::gate::json(&self.db())["state"]}))),
            _ => Ok(json!({})),
        }
    }
}

/// The Slack chat the owner was looking at when these words were written; the page adds it to them.
pub fn asked_in(words: &str) -> Option<&str> {
    words.rsplit_once("(Tôi đang xem cuộc trò chuyện \"")?.1.split_once("\" trên Slack.)").map(|x| x.0)
}

/// Whether a request comes from a browser on this computer itself: addressed to 127.0.0.1 or localhost, and with none of
/// the marks that the tunnel and Cloudflare put on what they bring. Another computer of the owner names "rsp".
pub fn asked_here(h: &hyper::HeaderMap) -> bool {
    let host = h.get("host").and_then(|x| x.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let name = host.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit())).map_or(host.as_str(), |x| x.0);
    let passed = h.keys().any(|k| { let k = k.as_str(); k.starts_with("cf-") || k.starts_with("x-forwarded") || k == "forwarded" || k == "cdn-loop" });
    matches!(name, "127.0.0.1" | "localhost" | "[::1]") && !passed
}
