//! Slack itself, over the owner's own sign-in: what is written there comes at once, and what is sent goes straight to the
//! right chat or thread, with no window and no keys. How to talk to Slack was learnt from slaq
//! (https://github.com/DangerBlack/slaq, MIT, Copyright (c) 2026 Daniele Baschieri).
//! It says by its name what it is. When it is not connected, notifications and the keyboard do the work as before.
use crate::{
    flow::App,
    log::{brief, note},
    sender::{Pressed, To, plain},
    sessions::now,
};
use anyhow::{Context, Result, anyhow, bail};
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

/// Shown to Slack, and so to whoever runs the workspace.
const NAME: &str = concat!("DeskDive-Assistant/", env!("CARGO_PKG_VERSION"));
/// Slack answers a ping within a second. After this long without a word the line is dead.
const QUIET: Duration = Duration::from_secs(70);
/// Live news a browser can catch up on. Older than this and it reads the chat again.
const NEWS: usize = 600;
/// The largest file that is passed on to a browser, or taken from one.
pub const FILE: usize = 10_000_000;

/// Whoever has this is the owner to Slack. It is never written to the log, the database or the phone.
#[derive(Clone, Serialize, Deserialize)]
pub struct Creds {
    pub token: String,
    pub cookie: String,
    pub url: String,
}

/// Slack said no, in its own word for it.
#[derive(Debug)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let why = match self.0.as_str() {
            "channel_not_found" => "không có cuộc trò chuyện này",
            "not_in_channel" => "bạn không ở trong kênh này",
            "is_archived" => "kênh này đã được lưu trữ",
            "msg_too_long" => "tin quá dài",
            "no_text" => "tin không có chữ nào",
            "restricted_action" | "restricted_action_read_only_channel" | "restricted_action_thread_only_channel" => "kênh này không cho bạn nhắn",
            "cant_update_message" | "edit_window_closed" => "Slack không cho sửa tin này nữa",
            "cant_delete_message" => "Slack không cho xoá tin này",
            "message_not_found" | "thread_not_found" => "tin này không còn trên Slack",
            "ratelimited" => "Slack bảo chậm lại, bạn thử lại sau ít phút",
            x if GONE.contains(&x) => "phiên đăng nhập Slack đã hết hiệu lực",
            x => return write!(f, "Slack không nhận ({x})"),
        };
        f.write_str(why)
    }
}

impl std::error::Error for Refused {}

/// Nothing reached Slack, so the same text may go another way.
#[derive(Debug)]
struct Unreached;

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("không nối được tới Slack")
    }
}

impl std::error::Error for Unreached {}

/// Whether the same text may be tried another way.
pub fn unreached(e: &anyhow::Error) -> bool {
    e.is::<Unreached>()
}

const GONE: [&str; 7] = ["invalid_auth", "not_authed", "account_inactive", "token_revoked", "token_expired", "user_removed_from_team", "team_access_not_granted"];

#[derive(Clone, Default)]
pub struct Person {
    /// What the person is called in mentions, and the full name.
    pub name: String,
    pub real: String,
    pub bot: bool,
    pub gone: bool,
    pub face: String,
}

#[derive(Clone, Default)]
pub struct Chat {
    pub name: String,
    /// dm, group, channel, private
    pub kind: &'static str,
    pub user: String,
    pub topic: String,
    pub read: String,
    pub last: String,
    pub unread: bool,
    pub mentions: i64,
}

#[derive(Default)]
pub struct State {
    pub on: bool,
    pub why: String,
    pub me: String,
    pub team: String,
    pub team_id: String,
    pub people: HashMap<String, Person>,
    pub chats: HashMap<String, Chat>,
    muted: HashSet<String>,
    /// Threads by "chat:time", and whether the owner takes part in them.
    follows: HashMap<String, bool>,
    seq: i64,
    news: VecDeque<(i64, Value)>,
    faces: HashMap<String, String>,
    full: Option<Instant>,
}

pub struct Slack {
    pub read: fn() -> Option<Creds>,
    pub write: fn(Option<&Creds>) -> Result<()>,
    pub creds: Mutex<Option<Creds>>,
    state: Mutex<State>,
    http: reqwest::Client,
    /// Marks of the messages that were sent from here.
    ours: Mutex<VecDeque<String>>,
    pub entering: tokio::sync::Mutex<()>,
    changed: tokio::sync::Notify,
    /// A sign-in that Slack ended. It is not tried again, even when it could not be removed.
    dead: Mutex<String>,
}

impl Default for Slack {
    fn default() -> Self {
        Self::new(|| None, |_| bail!("không có chỗ cất"))
    }
}

/// Where a message goes.
#[derive(Debug, PartialEq, Clone)]
pub struct Place {
    pub chat: String,
    /// Somebody the owner never wrote to has no chat yet.
    pub user: String,
    pub thread: String,
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Slack's times are numbers written as text, always with six digits behind the point.
fn later(a: &str, b: &str) -> bool {
    a.len() > b.len() || a.len() == b.len() && a > b
}

fn slack_host(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    url.scheme() == "https" && ["slack.com", "slack-edge.com", "slack-files.com", "slack-imgs.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

impl Slack {
    pub fn new(read: fn() -> Option<Creds>, write: fn(Option<&Creds>) -> Result<()>) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(NAME)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|a| if slack_host(a.url()) && a.previous().len() < 5 { a.follow() } else { a.stop() }))
            .build()
            .expect("plain settings");
        // Numbers go on from the clock, so that a browser from before a restart notices.
        Self { read, write, creds: Default::default(), state: Mutex::new(State { seq: now() as i64, ..Default::default() }), http, ours: Default::default(), entering: Default::default(), changed: Default::default(), dead: Default::default() }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn on(&self) -> bool {
        self.state().on
    }

    fn creds(&self) -> Result<Creds> {
        self.creds.lock().unwrap().clone().context("chưa nối Slack")
    }

    /// Signs in with these from now on, or not at all.
    pub fn enter(&self, c: Option<Creds>) -> Result<()> {
        (self.write)(c.as_ref())?;
        *self.creds.lock().unwrap() = c;
        *self.state() = State { seq: now() as i64, ..Default::default() };
        self.changed.notify_waiters();
        Ok(())
    }

    /// One question to Slack. It is asked again only when Slack said that it did not look at it.
    pub async fn call(&self, method: &str, args: &[(&str, &str)]) -> Result<Value> {
        self.ask(&self.creds()?, method, args).await
    }

    async fn ask(&self, c: &Creds, method: &str, args: &[(&str, &str)]) -> Result<Value> {
        let mut form = vec![("token", c.token.as_str())];
        form.extend(args);
        for turn in 0.. {
            let sent = self.http.post(format!("{}api/{method}", c.url)).header("cookie", format!("d={}", c.cookie)).body(encode(&form))
                .header("content-type", "application/x-www-form-urlencoded; charset=utf-8").send().await;
            let r = match sent {
                Ok(r) => r,
                Err(e) if e.is_connect() => bail!(Unreached),
                Err(_) => bail!("Slack không trả lời"),
            };
            let wait = r.headers().get("retry-after").and_then(|x| x.to_str().ok()?.parse::<u64>().ok());
            let slow = r.status().as_u16() == 429;
            let v: Value = if slow { json!({"error":"ratelimited"}) } else { serde_json::from_str(&r.text().await.map_err(|_| anyhow!("Slack trả lời dở dang"))?).map_err(|_| anyhow!("Slack trả lời không đọc được"))? };
            if v["ok"] == true {
                return Ok(v);
            }
            let why = text(&v, "error").to_string();
            if why == "ratelimited" && turn < 3 {
                tokio::time::sleep(Duration::from_secs(wait.unwrap_or(5).clamp(1, 60))).await;
                continue;
            }
            bail!(Refused(why));
        }
        unreachable!()
    }

    /// Everything of a list that comes in pages.
    async fn pages(&self, c: &Creds, method: &str, args: &[(&str, &str)], list: &str) -> Result<Vec<Value>> {
        let (mut all, mut at) = (vec![], String::new());
        for _ in 0..60 {
            let mut args = args.to_vec();
            if !at.is_empty() {
                args.push(("cursor", &at));
            }
            let mut v = self.ask(c, method, &args).await?;
            if let Value::Array(x) = v[list].take() {
                all.extend(x);
            }
            at = text(&v["response_metadata"], "next_cursor").to_string();
            if at.is_empty() {
                break;
            }
        }
        Ok(all)
    }

    // ---- what is known ----

    async fn load(&self, c: &Creds) -> Result<()> {
        let who = self.ask(c, "auth.test", &[]).await?;
        let people = self.pages(c, "users.list", &[("limit", "500")], "members").await?;
        let chats = self.pages(c, "users.conversations", &[("types", "public_channel,private_channel,im,mpim"), ("limit", "500"), ("exclude_archived", "true")], "channels").await?;
        let prefs = self.ask(c, "users.prefs.get", &[]).await.unwrap_or_default();
        let mut s = self.state();
        (s.me, s.team, s.team_id) = (text(&who, "user_id").into(), text(&who, "team").into(), text(&who, "team_id").into());
        s.people = people.iter().map(|p| (text(p, "id").to_string(), person(p))).collect();
        let old = std::mem::take(&mut s.chats);
        for v in &chats {
            let id = text(v, "id").to_string();
            let mut c = s.chat(v);
            if let Some(o) = old.get(&id) {
                (c.read, c.last, c.unread, c.mentions) = (o.read.clone(), o.last.clone(), o.unread, o.mentions);
            }
            s.chats.insert(id, c);
        }
        s.muted = muted(&prefs["prefs"]);
        s.full = Some(Instant::now());
        Ok(())
    }

    /// What is unread. Slack's own window asks the same.
    async fn count(&self, c: &Creds) -> Result<()> {
        let v = self.ask(c, "client.counts", &[]).await?;
        let mut s = self.state();
        for x in ["channels", "mpims", "ims"].iter().flat_map(|k| v[k].as_array().into_iter().flatten()) {
            let Some(c) = s.chats.get_mut(text(x, "id")) else { continue };
            c.unread = x["has_unreads"] == true;
            c.mentions = x["mention_count"].as_i64().unwrap_or(0);
            (c.read, c.last) = (text(x, "last_read").into(), text(x, "latest").into());
        }
        Ok(())
    }

    /// Adds a chat that was not known, when Slack lets the owner see it.
    async fn learn(&self, id: &str) -> bool {
        if self.state().chats.contains_key(id) {
            return true;
        }
        let Ok(v) = self.call("conversations.info", &[("channel", id)]).await else { return false };
        let mut s = self.state();
        let c = s.chat(&v["channel"]);
        s.chats.insert(id.into(), c);
        true
    }

    async fn know(&self, user: &str) {
        if user.is_empty() || self.state().people.contains_key(user) {
            return;
        }
        if let Ok(v) = self.call("users.info", &[("user", user)]).await {
            self.state().people.insert(user.into(), person(&v["user"]));
        }
    }

    fn tell(&self, v: Value) {
        let mut s = self.state();
        s.seq += 1;
        let n = s.seq;
        s.news.push_back((n, v));
        while s.news.len() > NEWS {
            s.news.pop_front();
        }
    }

    /// What happened after `since`, or None when there is nothing. "again" is for a browser that missed too much.
    pub fn since(&self, since: i64) -> Option<Value> {
        let s = self.state();
        if since == s.seq {
            return None;
        }
        let first = s.news.front().map_or(s.seq + 1, |x| x.0);
        let all = since < first - 1 || since > s.seq;
        Some(json!({"seq":s.seq,"again":all,"news":if all { vec![] } else { s.news.iter().filter(|x| x.0 > since).map(|x| &x.1).collect() }}))
    }

    // ---- sending ----

    /// Where this would go, or None when it is not certain and the keyboard has to find it.
    pub fn place(&self, to: &To) -> Option<Place> {
        let s = self.state();
        if !s.on {
            return None;
        }
        if let Some((link, _)) = &to.thread {
            let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
            return Some(Place { chat: get("id")?.into(), user: String::new(), thread: get("thread_ts")?.into() }).filter(|p| s.chats.contains_key(&p.chat));
        }
        let name = to.name.trim();
        let mut chats = s.chats.iter().filter(|(_, c)| if to.channel { c.kind != "dm" && (c.name == name || format!("#{}", c.name) == name) } else { c.kind == "dm" && s.people.get(&c.user).is_some_and(|p| !p.gone && p.is(name)) });
        if let Some((id, _)) = chats.next() {
            return chats.next().is_none().then(|| Place { chat: id.clone(), user: String::new(), thread: String::new() });
        }
        let mut people = s.people.iter().filter(|(_, p)| !to.channel && !p.gone && !p.bot && p.is(name));
        let (id, _) = people.next()?;
        people.next().is_none().then(|| Place { chat: String::new(), user: id.clone(), thread: String::new() })
    }

    pub async fn open(&self, user: &str) -> Result<String> {
        let v = self.call("conversations.open", &[("users", user)]).await?;
        let id = text(&v["channel"], "id").to_string();
        if id.is_empty() {
            bail!("Slack không mở được chat này");
        }
        self.learn(&id).await;
        Ok(id)
    }

    /// Sends once. An error that is `Pressed` means nobody knows whether Slack took it.
    pub async fn send(&self, to: &Place, words: &str, file: Option<&Path>, mark: &str) -> Result<String> {
        let chat = if to.chat.is_empty() { self.open(&to.user).await? } else { to.chat.clone() };
        if let Some(f) = file {
            let name = f.file_name().and_then(|n| n.to_str()).context("tên file không hợp lệ")?.to_string();
            let data = tokio::fs::read(f).await?;
            self.upload(&chat, &to.thread, &name, data, words).await?;
            return Ok(String::new());
        }
        let words = self.state().written(words);
        {
            let mut ours = self.ours.lock().unwrap();
            ours.push_back(mark.into());
            if ours.len() > 300 {
                ours.pop_front();
            }
        }
        let mut args = vec![("channel", chat.as_str()), ("text", &words), ("client_msg_id", mark), ("unfurl_links", "true"), ("link_names", "false")];
        if !to.thread.is_empty() {
            args.push(("thread_ts", &to.thread));
        }
        match self.call("chat.postMessage", &args).await {
            Ok(v) => Ok(text(&v, "ts").into()),
            Err(e) if e.is::<Refused>() || e.is::<Unreached>() => Err(e),
            Err(_) => bail!(Pressed),
        }
    }

    pub async fn upload(&self, chat: &str, thread: &str, name: &str, data: Vec<u8>, words: &str) -> Result<()> {
        let v = self.call("files.getUploadURLExternal", &[("filename", name), ("length", &data.len().to_string())]).await?;
        let c = self.creds()?;
        let url = reqwest::Url::parse(text(&v, "upload_url"))?;
        if !slack_host(&url) && !url.as_str().starts_with(&c.url) {
            bail!("Slack đưa chỗ tải lên lạ, tôi không gửi file");
        }
        if !self.http.post(url).body(data).timeout(Duration::from_secs(300)).send().await.map_err(|_| anyhow!("file chưa tải lên được"))?.status().is_success() {
            bail!("file chưa tải lên được");
        }
        let (files, words) = (json!([{"id":v["file_id"],"title":name}]).to_string(), self.state().written(words));
        let mut args = vec![("files", files.as_str()), ("channel_id", chat)];
        if !words.trim().is_empty() {
            args.push(("initial_comment", &words));
        }
        if !thread.is_empty() {
            args.push(("thread_ts", thread));
        }
        match self.call("files.completeUploadExternal", &args).await {
            Ok(_) => Ok(()),
            Err(e) if e.is::<Refused>() || e.is::<Unreached>() => Err(e),
            Err(_) => bail!(Pressed),
        }
    }

    /// A picture or file that a message shows. Only Slack's own places are asked, since the address came with a message.
    async fn file(&self, url: &str) -> Result<(String, Vec<u8>)> {
        let c = self.creds()?;
        let at = reqwest::Url::parse(url)?;
        let own = url.starts_with(&c.url);
        if !slack_host(&at) && !own {
            bail!("file này không nằm trên Slack");
        }
        let mut r = self.http.get(at.clone());
        if own || at.host_str().is_some_and(|h| h.ends_with(".slack.com")) {
            r = r.bearer_auth(&c.token).header("cookie", format!("d={}", c.cookie));
        }
        let mut r = r.send().await.map_err(|_| anyhow!("không tải được file"))?;
        let kind = r.headers().get("content-type").and_then(|x| x.to_str().ok()).unwrap_or("").to_string();
        // Slack shows its sign-in page in place of a file it does not give.
        if !r.status().is_success() || kind.starts_with("text/html") {
            bail!("Slack không đưa file này");
        }
        let mut all = vec![];
        while let Some(b) = r.chunk().await.map_err(|_| anyhow!("file tải dở dang"))? {
            all.extend_from_slice(&b);
            if all.len() > FILE {
                bail!("file lớn hơn 10 MB, bạn mở trong Slack nhé");
            }
        }
        Ok((kind, all))
    }

    /// One message, wherever it stands.
    async fn message(&self, chat: &str, ts: &str, thread: &str) -> Result<Value> {
        let v = if thread.is_empty() || thread == ts {
            self.call("conversations.history", &[("channel", chat), ("latest", ts), ("oldest", ts), ("inclusive", "true"), ("limit", "1")]).await?
        } else {
            self.call("conversations.replies", &[("channel", chat), ("ts", thread), ("latest", ts), ("oldest", ts), ("inclusive", "true"), ("limit", "2")]).await?
        };
        v["messages"].as_array().into_iter().flatten().find(|m| m["ts"] == ts).cloned().context("tin này không còn trên Slack")
    }
}

/// Written out by hand, because the HTTP library is built without its form part.
fn encode(form: &[(&str, &str)]) -> String {
    let one = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    form.iter().map(|(k, v)| format!("{}={}", one(k), one(v))).collect::<Vec<_>>().join("&")
}

fn person(v: &Value) -> Person {
    let p = &v["profile"];
    let pick = |all: &[&str]| all.iter().find(|x| !x.trim().is_empty()).unwrap_or(&"").trim().to_string();
    let real = pick(&[text(p, "real_name"), text(v, "real_name"), text(v, "name")]);
    Person { name: pick(&[text(p, "display_name"), &real]), real: real.clone(), bot: v["is_bot"] == true || v["id"] == "USLACKBOT", gone: v["deleted"] == true, face: text(p, "image_48").into() }
}

impl Person {
    fn is(&self, name: &str) -> bool {
        self.name == name || self.real == name
    }
}

/// Chats the owner silenced. Slack keeps them in one of two places.
fn muted(prefs: &Value) -> HashSet<String> {
    let mut all: HashSet<String> = text(prefs, "muted_channels").split(',').filter(|x| !x.is_empty()).map(Into::into).collect();
    if let Ok(v) = serde_json::from_str::<Value>(text(prefs, "all_notifications_prefs")) {
        all.extend(v["channels"].as_object().into_iter().flatten().filter(|x| x.1["muted"] == true).map(|x| x.0.clone()));
    }
    all
}

impl State {
    fn chat(&self, v: &Value) -> Chat {
        let kind = if v["is_im"] == true { "dm" } else if v["is_mpim"] == true { "group" } else if v["is_private"] == true { "private" } else { "channel" };
        let name = match kind {
            "dm" => self.called(text(v, "user")),
            // "mpdm-lan--minh--tam-1"
            "group" if text(v, "name").starts_with("mpdm-") => {
                let me = self.me.as_str();
                let login = |n: &str| self.people.iter().find(|(id, p)| id.as_str() != me && plain(&p.name).contains(&plain(n))).map_or(n.to_string(), |x| x.1.name.clone());
                let all = text(v, "name").trim_start_matches("mpdm-").rsplit_once('-').map_or("", |x| x.0);
                all.split("--").map(login).collect::<Vec<_>>().join(", ")
            }
            _ => text(v, "name").into(),
        };
        Chat { name, kind, user: text(v, "user").into(), topic: self.readable(text(&v["topic"], "value")), read: text(v, "last_read").into(), ..Default::default() }
    }

    fn called(&self, user: &str) -> String {
        self.people.get(user).map_or_else(|| user.to_string(), |p| p.name.clone())
    }

    /// Who wrote it, for people and for programs.
    fn author(&self, m: &Value) -> String {
        match text(m, "user") {
            u if self.people.contains_key(u) => self.called(u),
            u => [text(m, "username"), text(&m["bot_profile"], "name"), u].iter().find(|x| !x.is_empty()).unwrap_or(&"Slack").to_string(),
        }
    }

    /// Slack's way of writing, as a person reads it.
    pub fn readable(&self, raw: &str) -> String {
        let (mut out, mut rest) = (String::new(), raw);
        while let Some((before, after)) = rest.split_once('<') {
            out += before;
            let Some((inside, left)) = after.split_once('>') else {
                out.push('<');
                rest = after;
                continue;
            };
            let (what, label) = inside.split_once('|').unwrap_or((inside, ""));
            match (what.chars().next(), &what[what.chars().next().map_or(0, char::len_utf8)..]) {
                (Some('@'), id) => out += &format!("@{}", self.people.get(id).map_or(if label.is_empty() { id } else { label }, |p| &p.name)),
                (Some('#'), id) => out += &format!("#{}", if label.is_empty() { self.chats.get(id).map_or(id, |c| &c.name) } else { label }),
                (Some('!'), id) => out += &if label.is_empty() { format!("@{}", id.split('^').next().unwrap_or(id)) } else { label.to_string() },
                _ if label.is_empty() || what.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("mailto:") == label => out += what.trim_start_matches("mailto:"),
                _ => out += &format!("{label} ({what})"),
            }
            rest = left;
        }
        out += rest;
        out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
    }

    /// The other way: nothing in the text can become a mention of everyone, and "@Name" calls that person when only one
    /// person has that name.
    fn written(&self, words: &str) -> String {
        let mut out = words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        if !out.contains('@') {
            return out;
        }
        let mut names: Vec<(&str, &str)> = self.people.iter().filter(|(_, p)| !p.gone).flat_map(|(id, p)| [(p.name.as_str(), id.as_str()), (p.real.as_str(), id.as_str())]).filter(|x| x.0.chars().count() > 1).collect();
        names.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
        names.dedup();
        for (i, (name, id)) in names.iter().enumerate() {
            if names.iter().enumerate().any(|(j, x)| j != i && x.0 == *name && x.1 != *id) {
                continue;
            }
            let (at, mut done, mut rest) = (format!("@{name}"), String::new(), out.as_str());
            while let Some((before, after)) = rest.split_once(&at) {
                done += before;
                let whole = !before.ends_with(|c: char| c.is_alphanumeric() || c == '<') && !after.starts_with(|c: char| c.is_alphanumeric() || c == '>');
                done += &if whole { format!("<@{id}>") } else { at.clone() };
                rest = after;
            }
            out = done + rest;
        }
        out
    }

    /// The words of a message, also of one whose words are in its blocks or attachments.
    fn words(&self, m: &Value) -> String {
        let mut all = vec![self.readable(text(m, "text"))];
        if all[0].trim().is_empty() {
            for a in m["attachments"].as_array().into_iter().flatten() {
                all.extend(["pretext", "title", "text"].iter().map(|k| self.readable(text(a, k))));
                if ["pretext", "title", "text"].iter().all(|k| text(a, k).is_empty()) {
                    all.push(self.readable(text(a, "fallback")));
                }
            }
        }
        for f in m["files"].as_array().into_iter().flatten() {
            all.push(format!("[{}: {}]", if text(f, "mimetype").starts_with("image/") { "ảnh" } else { "file" }, if text(f, "name").is_empty() { text(f, "title") } else { text(f, "name") }));
        }
        all.retain(|x| !x.trim().is_empty());
        all.join("\n")
    }

    /// What a browser needs of a message.
    fn slim(&self, m: &Value) -> Value {
        let mut v = json!({"ts":m["ts"],"user":text(m, "user"),"who":self.author(m),"text":text(m, "text"),"mine":!self.me.is_empty() && m["user"] == self.me.as_str()});
        for (k, from) in [("thread", "thread_ts"), ("replies", "reply_count"), ("last", "latest_reply"), ("sub", "subtype"), ("mark", "client_msg_id")] {
            if !m[from].is_null() {
                v[k] = m[from].clone();
            }
        }
        if m["edited"].is_object() {
            v["edited"] = json!(true);
        }
        let list = |k: &str| m[k].as_array().cloned().unwrap_or_default();
        let files: Vec<Value> = list("files").iter().filter(|f| text(f, "mode") != "tombstone").map(|f| {
            let small = ["thumb_720", "thumb_480", "thumb_360"].iter().map(|k| text(f, k)).find(|x| !x.is_empty()).unwrap_or("");
            json!({"name":if text(f, "name").is_empty() { text(f, "title") } else { text(f, "name") },"type":text(f, "mimetype"),"size":f["size"],"url":text(f, "url_private"),"thumb":small})
        }).collect();
        if !files.is_empty() {
            v["files"] = json!(files);
        }
        let marks: Vec<Value> = list("reactions").iter().map(|r| {
            let users = r["users"].as_array().cloned().unwrap_or_default();
            json!({"name":r["name"],"n":r["count"],"me":users.iter().any(|u| *u == self.me.as_str()),"who":users.iter().take(12).map(|u| self.called(u.as_str().unwrap_or(""))).collect::<Vec<_>>()})
        }).collect();
        if !marks.is_empty() {
            v["marks"] = json!(marks);
        }
        let more: Vec<Value> = list("attachments").iter().map(|a| {
            let main = if text(a, "text").is_empty() && text(a, "title").is_empty() { text(a, "fallback") } else { text(a, "text") };
            let words: String = format!("{}\n{main}", text(a, "pretext")).trim().chars().take(3000).collect();
            let from = if text(a, "service_name").is_empty() { text(a, "author_name") } else { text(a, "service_name") };
            json!({"title":text(a, "title"),"link":text(a, "title_link"),"text":words,"from":from})
        }).filter(|a| !text(a, "title").is_empty() || !text(a, "text").is_empty()).collect();
        if !more.is_empty() {
            v["more"] = json!(more);
        }
        v
    }

    fn home(&self) -> Value {
        let chats: Vec<Value> = self.chats.iter().map(|(id, c)| json!({"id":id,"name":c.name,"kind":c.kind,"user":c.user,"topic":c.topic,"read":c.read,"last":c.last,"unread":c.unread,"n":c.mentions,"muted":self.muted.contains(id),
            "bot":c.kind == "dm" && self.people.get(&c.user).is_some_and(|p| p.bot),"gone":c.kind == "dm" && self.people.get(&c.user).is_some_and(|p| p.gone)})).collect();
        json!({"on":self.on,"why":self.why,"me":self.me,"team":self.team,"seq":self.seq,"chats":chats,
            "people":self.people.iter().map(|(id, p)| json!([id, p.name, p.real, p.bot, p.gone])).collect::<Vec<_>>()})
    }

    /// Whether Slack would ring for it. `follows` is about the thread it is in.
    fn rings(&self, chat: &str, m: &Value, follows: bool) -> bool {
        let said = text(m, "text");
        if said.contains(&format!("<@{}", self.me)) {
            return true;
        }
        if self.muted.contains(chat) {
            return false;
        }
        let kind = self.chats.get(chat).map_or("", |c| c.kind);
        matches!(kind, "dm" | "group") || ["<!channel", "<!here", "<!everyone"].iter().any(|x| said.contains(x)) || follows
    }
}

// ---- what comes in ----

impl App {
    /// The life of the connection. Returns when it broke, and is started again.
    pub async fn slack_live(self: &Arc<Self>) -> Result<()> {
        let s = &self.slack;
        loop {
            let known = s.creds.lock().unwrap().clone().or_else(s.read).filter(|c| c.token != *s.dead.lock().unwrap());
            let Some(c) = known else {
                // `deskdive-assistant slack` is another process.
                let _ = tokio::time::timeout(Duration::from_secs(5), s.changed.notified()).await;
                continue;
            };
            *s.creds.lock().unwrap() = Some(c.clone());
            let ended = tokio::select! {
                r = self.slack_line(&c) => r,
                () = s.changed.notified() => Ok(()),
            };
            let was = {
                let mut x = s.state();
                x.why = ended.as_ref().err().map_or(String::new(), ToString::to_string);
                std::mem::take(&mut x.on)
            };
            if was {
                s.tell(json!({"type":"on","on":false}));
                self.web.ring();
            }
            let Err(e) = ended else { continue };
            if e.downcast_ref::<Refused>().is_some_and(|r| GONE.contains(&r.0.as_str())) {
                *s.dead.lock().unwrap() = c.token.clone();
                if let Err(e) = s.enter(None) {
                    note(format!("chưa xoá được phiên Slack cũ: {}", brief(&e)));
                    *s.creds.lock().unwrap() = None;
                }
                s.state().why = e.to_string();
                self.web.ring();
                self.tell("⚠️ Slack đã đăng xuất phiên của trợ lý. Tôi quay lại đọc thông báo Windows và gõ phím như trước. Muốn nối lại thì mở bản web, mục Slack, bấm Nối Slack.").await?;
                continue;
            }
            note(format!("Slack: {}", brief(&e)));
            tokio::time::sleep(Duration::from_secs(if was { 2 } else { 20 })).await;
        }
    }

    async fn slack_line(self: &Arc<Self>, c: &Creds) -> Result<()> {
        let s = &self.slack;
        if s.state().full.is_none_or(|x| x.elapsed() > Duration::from_secs(6 * 3600)) {
            s.load(c).await?;
        }
        // Before looking what was missed, so that nothing falls between the two.
        let mut ws = s.socket(c).await?;
        s.count(c).await?;
        s.state().on = true;
        s.tell(json!({"type":"on","on":true}));
        self.web.ring();
        note("đã nối thẳng với Slack");
        let missed = self.slack_missed();
        tokio::pin!(missed);
        let (mut caught_up, mut beat, mut heard, mut n) = (false, tokio::time::interval(Duration::from_secs(20)), Instant::now(), 0);
        loop {
            tokio::select! {
                r = &mut missed, if !caught_up => {
                    caught_up = true;
                    if let Err(e) = r { note(format!("Slack, tin lúc mất nối: {}", brief(&e))); }
                }
                _ = beat.tick() => {
                    if heard.elapsed() > QUIET { bail!("Slack im lặng quá lâu"); }
                    n += 1;
                    ws.send(Message::text(json!({"type":"ping","id":n}).to_string())).await.map_err(|_| anyhow!("mất nối với Slack"))?;
                }
                got = ws.next() => {
                    let Some(Ok(m)) = got else { bail!("mất nối với Slack") };
                    heard = Instant::now();
                    let Message::Text(t) = m else { continue };
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    match text(&v, "type") {
                        "ping" => ws.send(Message::text(r#"{"type":"pong"}"#)).await.map_err(|_| anyhow!("mất nối với Slack"))?,
                        "goodbye" => bail!("Slack đổi máy chủ"),
                        _ => if let Err(e) = self.slack_news(&v).await { note(format!("tin Slack: {}", brief(&e))); }
                    }
                }
            }
        }
    }

    /// One thing that happened in Slack.
    pub async fn slack_news(self: &Arc<Self>, v: &Value) -> Result<()> {
        let s = &self.slack;
        // Some name the chat by its number, some send all of it.
        let chat = [text(v, "channel"), text(&v["channel"], "id"), text(&v["item"], "channel")].iter().find(|x| !x.is_empty()).unwrap_or(&"").to_string();
        match text(v, "type") {
            "message" if !chat.is_empty() => return self.slack_message(&chat, v).await,
            kind @ ("reaction_added" | "reaction_removed") => {
                let (who, mine) = { let x = s.state(); (x.called(text(v, "user")), v["user"] == x.me.as_str()) };
                s.tell(json!({"type":"react","chat":chat,"ts":v["item"]["ts"],"name":v["reaction"],"who":who,"mine":mine,"on":kind == "reaction_added"}));
            }
            "channel_marked" | "group_marked" | "im_marked" | "mpim_marked" => {
                if let Some(c) = s.state().chats.get_mut(&chat) {
                    c.read = text(v, "ts").into();
                    c.unread = later(&c.last, &c.read);
                    c.mentions = v["mention_count"].as_i64().unwrap_or(0);
                }
                s.tell(json!({"type":"read","chat":chat,"ts":v["ts"]}));
            }
            "user_typing" => {
                let who = s.state().called(text(v, "user"));
                s.tell(json!({"type":"typing","chat":chat,"thread":v["thread_ts"],"who":who}));
            }
            "channel_joined" | "group_joined" | "im_created" | "mpim_joined" | "mpim_open" | "im_open" | "channel_rename" | "group_rename" => {
                if text(v, "type").ends_with("rename") {
                    s.state().chats.remove(&chat);
                }
                s.learn(&chat).await;
                s.tell(json!({"type":"chats"}));
            }
            "channel_left" | "group_left" | "channel_archive" | "group_archive" | "channel_deleted" => {
                s.state().chats.remove(&chat);
                s.tell(json!({"type":"chats"}));
            }
            "user_change" | "team_join" => {
                let u = &v["user"];
                s.state().people.insert(text(u, "id").into(), person(u));
                return Ok(());
            }
            _ => return Ok(()),
        }
        self.web.ring();
        Ok(())
    }

    async fn slack_message(self: &Arc<Self>, chat: &str, v: &Value) -> Result<()> {
        let s = &self.slack;
        s.learn(chat).await;
        let sub = text(v, "subtype");
        if sub == "message_deleted" {
            s.tell(json!({"type":"gone","chat":chat,"ts":v["deleted_ts"]}));
            self.web.ring();
            return Ok(());
        }
        // An edit, or a first message that got a reply: the message itself is inside.
        if v["message"]["ts"].is_string() {
            let mut m = s.state().slim(&v["message"]);
            self.slack_sign(chat, &v["message"], &mut m);
            m["old"] = json!(true);
            s.tell(json!({"type":"msg","chat":chat,"m":m}));
            self.web.ring();
            return Ok(());
        }
        if text(v, "ts").is_empty() || sub == "ephemeral" {
            return Ok(());
        }
        s.know(text(v, "user")).await;
        let (ts, thread) = (text(v, "ts").to_string(), text(v, "thread_ts").to_string());
        let reply = !thread.is_empty() && thread != ts;
        {
            let mut x = s.state();
            let mut m = x.slim(v);
            let (mine, me) = (m["mine"] == true, format!("<@{}", x.me));
            let named = text(v, "text").contains(&me);
            if let Some(c) = x.chats.get_mut(chat).filter(|_| !reply || sub == "thread_broadcast") {
                if later(&ts, &c.last) { c.last = ts.clone(); }
                if mine {
                    (c.read, c.unread, c.mentions) = (ts.clone(), false, 0);
                } else {
                    c.unread = true;
                    if named || matches!(c.kind, "dm" | "group") { c.mentions += 1; }
                }
            }
            drop(x);
            self.slack_sign(chat, v, &mut m);
            s.tell(json!({"type":"msg","chat":chat,"m":m}));
        }
        self.web.ring();
        self.slack_heard(chat, v).await
    }

    /// Passes a message to the assistant when Slack would ring for it, or writes down that the owner wrote it.
    async fn slack_heard(self: &Arc<Self>, chat: &str, v: &Value) -> Result<()> {
        let s = &self.slack;
        // Joins, topics and the like are not said by anybody.
        if !matches!(text(v, "subtype"), "" | "bot_message" | "file_share" | "thread_broadcast" | "me_message") {
            return Ok(());
        }
        let (ts, thread) = (text(v, "ts"), text(v, "thread_ts"));
        let key = format!("{chat}:{thread}");
        let (mine, me) = { let x = s.state(); (v["user"] == x.me.as_str(), format!("<@{}", x.me)) };
        self.db().set_meta(&format!("slack:{chat}"), ts)?;
        let reply = !thread.is_empty() && thread != ts;
        if reply && (mine || text(v, "text").contains(&me)) {
            s.state().follows.insert(key.clone(), true);
        }
        if mine {
            return self.slack_own(chat, v).await;
        }
        let follows = reply && {
            let known = s.state().follows.get(&key).copied();
            match known {
                Some(x) => x,
                None => {
                    let r = s.call("conversations.replies", &[("channel", chat), ("ts", thread), ("limit", "100")]).await.unwrap_or_default();
                    let me = s.state().me.clone();
                    let x = r["messages"].as_array().is_some_and(|a| a.first().is_some_and(|m| m["subscribed"] == true) || a.iter().any(|m| m["user"] == me.as_str()));
                    s.state().follows.insert(key, x);
                    x
                }
            }
        };
        // One lock at a time, here and everywhere: others take them in the other order.
        let rings = s.state().rings(chat, v, follows);
        if !rings || !self.db().first_seen("slack", &format!("{chat}:{ts}"))? {
            return Ok(());
        }
        let (title, words, link) = self.slack_as_heard(chat, v)?;
        if words.is_empty() {
            return Ok(());
        }
        match self.hear(title, words, link).await {
            Ok(Some(h)) => {
                let app = self.clone();
                tokio::spawn(async move { if let Err(e) = app.consider(h).await { note(format!("tin nhắn: {}", brief(&e))); } });
            }
            Ok(None) => {}
            Err(e) => {
                self.db().unsee("slack", &format!("{chat}:{ts}"))?;
                return Err(e);
            }
        }
        Ok(())
    }

    /// Chat, text and link of a message as its notification has them, so that one conversation stays one conversation.
    fn slack_as_heard(&self, chat: &str, v: &Value) -> Result<(String, String, String)> {
        let (kind, name, names, author, words, team) = {
            let x = self.slack.state();
            let c = x.chats.get(chat).cloned().unwrap_or_default();
            let p = x.people.get(&c.user).cloned().unwrap_or_default();
            (c.kind, c.name, [p.name, p.real], x.author(v), x.words(v), x.team_id.clone())
        };
        let db = self.db();
        let title = if kind == "dm" {
            let known = db.chats()?;
            names.iter().find(|n| known.contains(n)).unwrap_or(&names[0]).clone()
        } else {
            match db.chat_of(chat)? {
                Some(t) => t,
                None if kind == "channel" => format!("#{name}"),
                None => name,
            }
        };
        let (ts, thread) = (text(v, "ts"), text(v, "thread_ts"));
        let link = format!("slack://channel?team={team}&id={chat}&message={ts}&thread_ts={}", if thread.is_empty() { ts } else { thread });
        Ok((title, if kind == "dm" || words.is_empty() { words } else { format!("{author}: {words}") }, link))
    }

    /// Says of a message under the owner's name whether the assistant or the owner wrote it.
    fn slack_sign(&self, chat: &str, v: &Value, slim: &mut Value) {
        if slim["mine"] != true {
            return;
        }
        let who = || -> Result<Option<String>> {
            let mark = text(v, "client_msg_id");
            if let Some(x) = if mark.is_empty() { None } else { self.db().signed(mark)? } {
                return Ok(Some(x));
            }
            let (title, words, _) = self.slack_as_heard(chat, v)?;
            let dm = self.slack.state().chats.get(chat).is_some_and(|c| c.kind == "dm");
            let words = if dm { words.as_str() } else { words.split_once(": ").map_or("", |x| x.1) };
            let at = text(v, "ts").split('.').next().unwrap_or("").parse().unwrap_or(0);
            if words.trim().is_empty() { Ok(None) } else { self.db().who_wrote(&title, words, at) }
        };
        if let Ok(Some(x)) = who() {
            slim["by"] = json!(x);
        }
    }

    /// What the owner wrote in Slack by hand. The assistant knows then that it was answered, and how the owner writes.
    async fn slack_own(&self, chat: &str, v: &Value) -> Result<()> {
        let mark = text(v, "client_msg_id");
        if !mark.is_empty() && self.slack.ours.lock().unwrap().iter().any(|x| x == mark) {
            return Ok(());
        }
        let (title, words, link) = self.slack_as_heard(chat, v)?;
        let words = if text(v, "channel_type") == "im" || self.db().is_direct(&title)? { words } else { words.split_once(": ").map_or(words.clone(), |x| x.1.into()) };
        if words.trim().is_empty() || !self.db().first_seen("slack", &format!("{chat}:{}", text(v, "ts")))? {
            return Ok(());
        }
        self.wrote_there(&title, &words, &link).await
    }

    /// What came while the line was down, from the chats the assistant already heard something of.
    async fn slack_missed(self: &Arc<Self>) -> Result<()> {
        let s = &self.slack;
        let unread: Vec<(String, String)> = s.state().chats.iter().filter(|(_, c)| c.unread).map(|(id, c)| (id.clone(), c.last.clone())).collect();
        let chats: Vec<(String, String)> = {
            let db = self.db();
            unread.into_iter().filter_map(|(id, last)| {
                let from = db.meta(&format!("slack:{id}")).ok()??;
                let age = now() as f64 / 1000.0 - from.parse::<f64>().ok()?;
                (later(&last, &from) && age < 43_200.0).then_some((id, from))
            }).collect()
        };
        for (id, from) in chats {
            let v = s.call("conversations.history", &[("channel", &id), ("oldest", &from), ("limit", "30")]).await?;
            for m in v["messages"].as_array().into_iter().flatten().rev() {
                self.slack_heard(&id, m).await?;
            }
        }
        Ok(())
    }

    /// A notification of a message that came straight from Slack already, or the other way round.
    pub fn slack_twice(&self, link: &str) -> Result<bool> {
        let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
        let (Some(chat), Some(ts)) = (get("id"), get("message")) else { return Ok(false) };
        Ok(!self.db().first_seen("slack", &format!("{chat}:{ts}"))?)
    }

    /// The notification could not be written down, so it counts as not heard.
    pub fn slack_unheard(&self, link: &str) -> Result<()> {
        let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
        match (get("id"), get("message")) {
            (Some(chat), Some(ts)) => self.db().unsee("slack", &format!("{chat}:{ts}")),
            _ => Ok(()),
        }
    }

    // ---- what a browser asks for ----

    pub async fn slack_ask(self: &Arc<Self>, v: &Value) -> Result<Value> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let s = &self.slack;
        let (chat, ts, thread) = (text(v, "chat"), text(v, "ts"), text(v, "thread"));
        let list = |r: &Value| -> Vec<Value> {
            r.as_array().into_iter().flatten().map(|m| {
                let mut one = s.state().slim(m);
                self.slack_sign(chat, m, &mut one);
                one
            }).collect()
        };
        match text(v, "what") {
            "home" => return Ok(s.state().home()),
            // Names and pictures from iamcal/emoji-data (MIT).
            "emoji" => return Ok(json!({"text":include_str!("../web/emoji.tsv")})),
            "enter" => {
                let app = self.clone();
                tokio::spawn(async move {
                    let said = match crate::enter::sign_in(&app.slack, &app.data).await {
                        Ok(who) => format!("✅ Đã nối thẳng với Slack bằng tài khoản {who}. Từ giờ tin tới ngay và tôi gửi thẳng, không cần gõ phím trên máy."),
                        Err(e) => format!("⚠️ Chưa nối được Slack: {e}"),
                    };
                    let _ = app.tell(&said).await;
                    app.web.ring();
                });
                return Ok(json!({"ok":true}));
            }
            "leave" => {
                s.enter(None)?;
                self.web.ring();
                return Ok(json!({"ok":true}));
            }
            _ if !s.on() => bail!("chưa nối được Slack"),
            _ => {}
        }
        Ok(match text(v, "what") {
            "chat" => {
                let mut args = vec![("channel", chat), ("limit", "60")];
                if !text(v, "before").is_empty() {
                    args.push(("latest", text(v, "before")));
                }
                let mut r = s.call("conversations.history", &args).await?;
                for u in r["messages"].as_array().into_iter().flatten().filter_map(|m| m["user"].as_str()).collect::<HashSet<_>>() {
                    s.know(u).await;
                }
                let mut all = list(&r["messages"].take());
                all.reverse();
                json!({"items":all,"more":r["has_more"],"names":self.db().chat_of(chat)?})
            }
            "thread" => {
                let r = s.pages(&s.creds()?, "conversations.replies", &[("channel", chat), ("ts", ts), ("limit", "200")], "messages").await?;
                for u in r.iter().filter_map(|m| m["user"].as_str()).collect::<HashSet<_>>() {
                    s.know(u).await;
                }
                json!({"items":list(&json!(r))})
            }
            "threads" => {
                let r = s.call("subscriptions.thread.getView", &[("limit", "25")]).await?;
                let x = s.state();
                let all: Vec<Value> = r["threads"].as_array().into_iter().flatten().map(|t| {
                    let last = t["latest_replies"].as_array().and_then(|a| a.last());
                    json!({"chat":t["root_msg"]["channel"],"root":x.slim(&t["root_msg"]),"last":last.map(|m| x.slim(m)),"unread":t["unread_replies"].as_array().map_or(0, Vec::len)})
                }).collect();
                json!({"items":all})
            }
            "search" => {
                let r = s.call("search.messages", &[("query", text(v, "text")), ("count", "40"), ("sort", "timestamp")]).await?;
                let x = s.state();
                let all: Vec<Value> = r["messages"]["matches"].as_array().into_iter().flatten().map(|m| {
                    let mut one = x.slim(m);
                    one["chat"] = m["channel"]["id"].clone();
                    // Only the address says which thread it is in.
                    if let Some(t) = text(m, "permalink").split_once("thread_ts=").map(|p| p.1.split('&').next().unwrap_or("")).filter(|t| !t.is_empty()) {
                        one["thread"] = json!(t);
                    }
                    one
                }).collect();
                json!({"items":all})
            }
            "open" => json!({"chat":s.open(text(v, "user")).await?}),
            "post" => {
                // A second try after a lost answer must not send twice.
                let id = text(v, "id");
                if id.len() < 16 || !self.db().first_seen("slack-post", id)? {
                    bail!("tin này đã được nhận rồi, bạn xem trong Slack");
                }
                let to = Place { chat: chat.into(), user: String::new(), thread: thread.into() };
                let mark = crate::sessions::new_id();
                self.db().sign(&mark, "me")?;
                match s.send(&to, text(v, "text"), None, &mark).await {
                    Ok(ts) => {
                        let (me, words) = { let x = s.state(); (x.me.clone(), x.written(text(v, "text"))) };
                        let m = json!({"user":me,"ts":ts,"thread_ts":if thread.is_empty() { Value::Null } else { json!(thread) },"text":words});
                        // The owner's own words. Marked as sent from here, so they are written down now.
                        if let Err(e) = self.slack_own(chat, &m).await { note(format!("đã gửi Slack nhưng chưa ghi lại được: {}", brief(&e))); }
                        let mut one = s.state().slim(&m);
                        one["by"] = json!("me");
                        json!({"m":one})
                    }
                    Err(e) => json!({"no":if e.is::<Pressed>() { "mất nối giữa chừng, tin CÓ THỂ đã gửi rồi, bạn xem lại trước khi gửi lần nữa".to_string() } else { e.to_string() }}),
                }
            }
            "upload" => {
                let data = STANDARD.decode(text(v, "data")).context("file hỏng")?;
                let name: String = text(v, "name").rsplit(['/', '\\']).next().unwrap_or("file").chars().take(150).collect();
                s.upload(chat, thread, &name, data, text(v, "text")).await?;
                json!({"ok":true})
            }
            // Everything that comes from this chat is the assistant's, from beginning to end.
            "full" => {
                let (title, ..) = self.slack_as_heard(chat, &json!({"ts":"1.0"}))?;
                if title.trim().is_empty() {
                    bail!("tôi không thấy chat này");
                }
                let on = v["on"] == true;
                self.db().set_meta(&format!("fullchat:{title}"), if on { "1" } else { "" })?;
                self.tell(&if on { format!("🤝 Đã nhận lo 100% việc mới từ {title}. Merge, deploy, ghi database tôi vẫn hỏi bạn.") } else { format!("Đã thôi giao 100% cho {title}. Việc mới từ đó lại hỏi bạn như trước.") }).await?;
                self.web.ring();
                json!({"ok":true})
            }
            "edit" => { let words = s.state().written(text(v, "text")); s.call("chat.update", &[("channel", chat), ("ts", ts), ("text", &words)]).await?; json!({"ok":true}) }
            "delete" => { s.call("chat.delete", &[("channel", chat), ("ts", ts)]).await?; json!({"ok":true}) }
            "react" => {
                let how = if v["on"] == true { "reactions.add" } else { "reactions.remove" };
                match s.call(how, &[("channel", chat), ("timestamp", ts), ("name", text(v, "name"))]).await {
                    Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| matches!(r.0.as_str(), "already_reacted" | "no_reaction")) => {}
                    r => { r?; }
                }
                json!({"ok":true})
            }
            "mark" => { s.call("conversations.mark", &[("channel", chat), ("ts", ts)]).await?; json!({"ok":true}) }
            "file" => { let (kind, data) = s.file(text(v, "url")).await?; json!({"type":kind,"data":STANDARD.encode(data)}) }
            "faces" => {
                let want: Vec<(String, String)> = { let x = s.state(); v["users"].as_array().into_iter().flatten().filter_map(|u| u.as_str()).take(40).filter_map(|u| Some((u.to_string(), x.people.get(u)?.face.clone()))).filter(|x| !x.1.is_empty()).collect() };
                let all = futures::stream::iter(want).map(|(u, url)| async move {
                    let kept = s.state().faces.get(&u).cloned();
                    if let Some(x) = kept { return (u, x); }
                    let x = s.file(&url).await.map_or(String::new(), |(kind, data)| if kind.starts_with("image/") { format!("data:{kind};base64,{}", STANDARD.encode(data)) } else { String::new() });
                    s.state().faces.insert(u.clone(), x.clone());
                    (u, x)
                }).buffer_unordered(6).collect::<HashMap<_, _>>().await;
                json!({"items":all})
            }
            // The owner points at a message and says what to do with it.
            "take" => {
                let m = s.message(chat, ts, thread).await?;
                let (title, said, link) = self.slack_as_heard(chat, &m)?;
                self.db().first_seen("slack", &format!("{chat}:{ts}"))?;
                let id = self.hand_in(title, said, link, text(v, "text"), v["full"] == true).await?;
                json!({"task":id})
            }
            _ => bail!("không có lệnh này"),
        })
    }
}

type Line = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Slack {
    async fn socket(&self, c: &Creds) -> Result<Line> {
        let v = match self.ask(c, "client.getWebSocketURL", &[]).await {
            Ok(v) => v,
            Err(e) if e.is::<Refused>() && !e.downcast_ref::<Refused>().is_some_and(|r| GONE.contains(&r.0.as_str())) => self.ask(c, "rtm.connect", &[]).await?,
            Err(e) => return Err(e),
        };
        let base = [text(&v, "primary_websocket_url"), text(&v, "url")].into_iter().find(|x| !x.is_empty()).context("Slack không đưa đường nhận tin")?;
        let host = reqwest::Url::parse(base)?.host_str().unwrap_or("").to_string();
        if !(base.starts_with("wss://") && host.ends_with(".slack.com") || c.url.starts_with("http://127.0.0.1:") && host == "127.0.0.1") {
            bail!("Slack đưa đường nhận tin lạ, tôi không nối");
        }
        let start = "?agent=client&org_wide_aware=true&eac_cache_ts=true&cache_ts=0&name_tagging=true&only_self_subteams=true&connect_only=true&ms_latest=true";
        let ask = encode(&[("token", &c.token), ("sync_desync", "1"), ("start_args", start), ("no_query_on_subscribe", "1"), ("flannel", "3"), ("lazy_channels", "1"), ("gateway_server", text(&v, "routing_context")), ("batch_presence_aware", "1")]);
        let mut r = format!("{base}{}{ask}", if base.contains('?') { "&" } else { "?" }).into_client_request().map_err(|_| anyhow!("đường nhận tin không hợp lệ"))?;
        r.headers_mut().insert("cookie", format!("d={}", c.cookie).parse().map_err(|_| anyhow!("phiên đăng nhập hỏng"))?);
        r.headers_mut().insert("user-agent", NAME.parse()?);
        r.headers_mut().insert("origin", "https://app.slack.com".parse()?);
        // The address holds the token, so nothing of this error is passed on.
        let (ws, _) = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(r)).await.map_err(|_| anyhow!("Slack không trả lời"))?.map_err(|_| anyhow!("Slack không cho nối"))?;
        Ok(ws)
    }

    /// Who this sign-in belongs to: "Tâm ở Công ty".
    pub async fn who(&self, c: &Creds) -> Result<String> {
        let v = self.ask(c, "auth.test", &[]).await?;
        Ok(format!("{} ở {}", text(&v, "user"), text(&v, "team")))
    }
}
