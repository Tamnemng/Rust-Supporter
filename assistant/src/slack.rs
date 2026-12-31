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
/// How long what seldom changes is kept: sections, custom emoji, groups, profiles.
pub(crate) const KEEP: Duration = Duration::from_secs(300);
/// The largest file that is passed on to a browser, or taken from one.
pub const FILE: usize = 10_000_000;
/// The largest file fetched for the work of a task (files.rs). Larger than FILE, since it stays on this computer.
pub const LOAD: usize = 50_000_000;

/// What Slack says of a file that is larger than `most` bytes.
pub(crate) fn too_big(most: usize) -> String {
    format!("file lớn hơn {} MB, bạn mở trong Slack nhé", most / 1_000_000)
}

/// Whoever has this is the owner to Slack. It is never written to the log, the database or the phone.
#[derive(Clone, Serialize, Deserialize)]
pub struct Creds {
    pub token: String,
    pub cookie: String,
    pub url: String,
}

/// How Slack is reached. Direct holds a sign-in and is only for the made-up Slack of the tests; Line goes through
/// Slack's own page in RSP (line.rs), and nothing of the sign-in is here.
#[derive(Clone)]
pub(crate) enum Way {
    Direct(Creds),
    Line,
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
            "name_taken" => "tên kênh này đã có rồi",
            "invalid_name" | "invalid_name_specials" | "invalid_name_required" | "invalid_name_maxlength" | "invalid_name_punctuation" => "tên kênh không hợp lệ",
            "already_in_channel" => "người này đã ở trong kênh rồi",
            "user_not_found" | "users_not_found" => "không có người này trên Slack",
            "time_in_past" => "giờ hẹn đã qua rồi",
            "time_too_far" => "giờ hẹn xa quá",
            "cant_archive_general" | "cant_leave_general" => "kênh chung của cả công ty thì không làm vậy được",
            "invalid_cursor" => "danh sách đã đổi, bạn tải lại nhé",
            "unknown_method" | "not_allowed_token_type" | "missing_scope" | "not_allowed" | "method_deprecated" => "Slack không cho làm việc này từ đây",
            x if GONE.contains(&x) => "phiên đăng nhập Slack đã hết hiệu lực",
            x => return write!(f, "Slack không nhận ({x})"),
        };
        f.write_str(why)
    }
}

impl std::error::Error for Refused {}

/// Nothing reached Slack, so the same text may go another way.
#[derive(Debug)]
pub(crate) struct Unreached;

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
    /// The status the person chose.
    pub text: String,
    pub emoji: String,
}

#[derive(Clone, Default)]
pub struct Chat {
    pub name: String,
    /// dm, group, channel, private
    pub kind: &'static str,
    pub user: String,
    pub topic: String,
    pub purpose: String,
    pub members: Option<i64>,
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
    pub(crate) muted: HashSet<String>,
    /// Threads by "chat:time", and whether the owner takes part in them.
    follows: HashMap<String, bool>,
    pub(crate) seq: i64,
    news: VecDeque<(i64, Value)>,
    faces: HashMap<String, String>,
    full: Option<Instant>,
    /// The sidebar as the owner arranged it: sections in order, the section of each chat listed in one, and the
    /// ids of Slack's own sections by their type.
    sections: Vec<Value>,
    placed: HashMap<String, String>,
    kinds: HashMap<String, String>,
    pub(crate) stars: HashSet<String>,
    pub(crate) sections_at: Option<Instant>,
    pub(crate) threads_unread: i64,
    threads_new: bool,
    pub(crate) threads_at: Option<Instant>,
    pub(crate) away: bool,
    pub(crate) snoozed: bool,
    /// When that ends, in seconds; 0 is not known.
    pub(crate) snoozed_until: i64,
    me_at: Option<Instant>,
    icon: Option<String>,
    /// Who is on, of those the page asked about; and who is in quiet hours, with when that was asked.
    pub(crate) presence: HashMap<String, bool>,
    pub(crate) dnd: HashMap<String, (bool, Instant)>,
    /// Whose presence the open line follows. Slack forgets it with every new line.
    pub(crate) subbed: Vec<String>,
    pub(crate) emoji: Option<(Instant, Value)>,
    /// User groups: id, handle, name.
    pub(crate) groups: Option<(Instant, Groups)>,
    pub(crate) profiles: HashMap<String, (Instant, Value)>,
    pub(crate) typed: HashMap<String, Instant>,
    /// What was just sent without an id of its own, so that a second try after a lost answer is refused.
    pub(crate) once: HashMap<u64, Instant>,
    /// Files of messages that Slack had not prepared yet, asked again for a while.
    pub(crate) waiting: HashSet<String>,
    /// Files uploaded from the page and not yet shared in a message, and since when.
    pub(crate) staged: HashMap<String, Instant>,
    /// When the side bar was last written to the cache.
    home_kept: Option<Instant>,
}

pub struct Slack {
    pub read: fn() -> Option<Creds>,
    pub write: fn(Option<&Creds>) -> Result<()>,
    pub creds: Mutex<Option<Creds>>,
    state: Mutex<State>,
    http: reqwest::Client,
    /// Marks of the messages that were sent from here.
    ours: Mutex<VecDeque<String>>,
    changed: tokio::sync::Notify,
    /// A sign-in that Slack ended. It is not tried again, even when it could not be removed.
    dead: Mutex<String>,
    /// Calls going on in the owner's chats, from the line. See huddle.rs.
    pub rooms: Mutex<crate::huddle::Rooms>,
    /// What goes out over the open line besides pings: typing, presence subscriptions.
    line: Mutex<Option<tokio::sync::mpsc::Sender<Value>>>,
    /// Slack's page in RSP, which does all the talking when no sign-in is held here.
    pub(crate) pipe: Arc<crate::line::Line>,
    /// Messages, names and files kept on the disk (slack_cache.rs).
    pub cache: crate::slack_cache::Cache,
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

pub(crate) fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

/// Slack's times are numbers written as text, always with six digits behind the point.
pub(crate) fn later(a: &str, b: &str) -> bool {
    a.len() > b.len() || a.len() == b.len() && a > b
}

/// Whether it is written as a message's time: "1700000000.000100".
fn stamp(x: &str) -> bool {
    x.split_once('.').is_some_and(|(a, b)| (1..=12).contains(&a.len()) && b.len() == 6 && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()))
}

/// Written as a UUID, as Slack's own marks of messages are.
fn uuid(x: &str) -> bool {
    x.len() == 36 && x.char_indices().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// The name of a file from the page, without any folder in it.
fn clean_name(name: &str) -> String {
    let n: String = name.rsplit(['/', '\\']).next().unwrap_or("").trim().chars().take(150).collect();
    if n.is_empty() { "file".into() } else { n }
}

/// When the pause that holds now ends, in seconds, or 0 when that is not known.
fn quiet_until(d: &Value, at: i64) -> i64 {
    let key = if d["snooze_enabled"] == true { "snooze_endtime" } else { "next_dnd_end_ts" };
    d[key].as_i64().filter(|t| *t > at).unwrap_or(0)
}

/// Whether Slack's "do not disturb" holds at this second.
pub(crate) fn quiet(d: &Value, at: i64) -> bool {
    d["snooze_enabled"] == true && d["snooze_endtime"].as_i64().is_none_or(|t| t == 0 || at < t) || d["dnd_enabled"] == true && d["next_dnd_start_ts"].as_i64().is_some_and(|a| a <= at) && d["next_dnd_end_ts"].as_i64().is_some_and(|b| at < b)
}

/// Puts `to` for every `at` that stands as a word of its own.
fn whole(words: &str, at: &str, to: &str) -> String {
    let (mut done, mut rest) = (String::new(), words);
    while let Some((before, after)) = rest.split_once(at) {
        done += before;
        let alone = !before.ends_with(|c: char| c.is_alphanumeric() || c == '<') && !after.starts_with(|c: char| c.is_alphanumeric() || "->_".contains(c));
        done += if alone { to } else { at };
        rest = after;
    }
    done + rest
}

/// A name without the "[TEAM]" in front of it.
fn bare(name: &str) -> &str {
    let mut n = name.trim();
    while let Some((_, after)) = n.strip_prefix('[').and_then(|x| x.split_once(']')) {
        n = after.trim_start();
    }
    n
}

/// How many bytes of `words` this name takes at their start, when they begin with it as whole words.
fn begins(words: &str, name: &str, accents: bool) -> Option<usize> {
    let fold = |c: char| -> String {
        let low = c.to_lowercase().collect::<String>();
        if c.is_whitespace() { " ".into() } else if accents { low } else { crate::flow::plain(&low) }
    };
    // Written with separate accent marks, a name is compared by its letters alone in the second round.
    let mark = |c: &char| accents || !('\u{300}'..='\u{36f}').contains(c);
    let (want, mut end) = (name.chars().filter(mark), 0);
    let mut have = words.char_indices().filter(|(_, c)| mark(c));
    for w in want {
        let (i, h) = have.next()?;
        if fold(w) != fold(h) {
            return None;
        }
        end = i + h.len_utf8();
        while !accents && words[end..].chars().next().is_some_and(|c| ('\u{300}'..='\u{36f}').contains(&c)) {
            end += words[end..].chars().next().map_or(0, char::len_utf8);
        }
    }
    (end > 0 && !words[end..].starts_with(|c: char| c.is_alphanumeric())).then_some(end)
}

fn slack_host(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    url.scheme() == "https" && ["slack.com", "slack-edge.com", "slack-files.com", "slack-imgs.com"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Slack's store of pictures anyone can open by their address.
fn public_picture(url: &reqwest::Url) -> bool {
    url.scheme() == "https" && url.host_str().is_some_and(|h| h.to_lowercase().ends_with(".slack-edge.com"))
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
        Self { read, write, creds: Default::default(), state: Mutex::new(State { seq: now() as i64, ..Default::default() }), http, ours: Default::default(), changed: Default::default(), dead: Default::default(), line: Default::default(), rooms: Default::default(),
            pipe: Arc::new(crate::line::Line::new(crate::line::name())), cache: Default::default() }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn on(&self) -> bool {
        self.state().on
    }

    /// A sign-in held here means the made-up Slack of the tests; otherwise everything goes through RSP.
    pub(crate) fn way(&self) -> Way {
        self.creds.lock().unwrap().clone().map_or(Way::Line, Way::Direct)
    }

    /// Signs in with these from now on, or not at all.
    pub fn enter(&self, c: Option<Creds>) -> Result<()> {
        (self.write)(c.as_ref())?;
        *self.creds.lock().unwrap() = c;
        *self.state() = State { seq: now() as i64, ..Default::default() };
        *self.rooms() = Default::default();
        // Signed out, or somebody else: nothing of the one before stays on the disk.
        self.cache.clear();
        self.changed.notify_waiters();
        Ok(())
    }

    /// One question to Slack. It is asked again only when Slack said that it did not look at it.
    pub async fn call(&self, method: &str, args: &[(&str, &str)]) -> Result<Value> {
        self.ask(&self.way(), method, args).await
    }

    async fn ask(&self, w: &Way, method: &str, args: &[(&str, &str)]) -> Result<Value> {
        for turn in 0.. {
            let (status, wait, body) = match w {
                Way::Direct(c) => {
                    let mut form = vec![("token", c.token.as_str())];
                    form.extend(args);
                    let sent = self.http.post(format!("{}api/{method}", c.url)).header("cookie", format!("d={}", c.cookie)).body(encode(&form))
                        .header("content-type", "application/x-www-form-urlencoded; charset=utf-8").send().await;
                    let r = match sent {
                        Ok(r) => r,
                        Err(e) if e.is_connect() => bail!(Unreached),
                        Err(_) => bail!("Slack không trả lời"),
                    };
                    let wait = r.headers().get("retry-after").and_then(|x| x.to_str().ok()?.parse::<u64>().ok());
                    let status = r.status().as_u16();
                    let body = if status == 429 { String::new() } else { r.text().await.map_err(|_| anyhow!("Slack trả lời dở dang"))? };
                    (status, wait, body)
                }
                // The page asks with its own sign-in. A lost answer is an error that is neither Refused nor Unreached.
                Way::Line => {
                    let a = self.pipe.api(method, args).await?;
                    (a.status, a.retry_after, a.body)
                }
            };
            let slow = status == 429;
            let v: Value = if slow { json!({"error":"ratelimited"}) } else { serde_json::from_str(&body).map_err(|_| anyhow!("Slack trả lời không đọc được"))? };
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
    async fn pages(&self, c: &Way, method: &str, args: &[(&str, &str)], list: &str) -> Result<Vec<Value>> {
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

    async fn load(&self, c: &Way) -> Result<()> {
        let who = self.ask(c, "auth.test", &[]).await?;
        let people = self.pages(c, "users.list", &[("limit", "500")], "members").await?;
        let chats = self.pages(c, "users.conversations", &[("types", "public_channel,private_channel,im,mpim"), ("limit", "500"), ("exclude_archived", "true")], "channels").await?;
        let prefs = self.ask(c, "users.prefs.get", &[]).await.unwrap_or_default();
        // What is kept belongs to one team and one user.
        self.cache.owner(&format!("{}:{}", text(&who, "team_id"), text(&who, "user_id")));
        let mut s = self.state();
        (s.me, s.team, s.team_id) = (text(&who, "user_id").into(), text(&who, "team").into(), text(&who, "team_id").into());
        s.people = people.iter().map(|p| (text(p, "id").to_string(), person(p))).collect();
        let old = std::mem::take(&mut s.chats);
        for v in &chats {
            let id = text(v, "id").to_string();
            let mut c = s.chat(v);
            if let Some(o) = old.get(&id) {
                (c.read, c.last, c.unread, c.mentions) = (o.read.clone(), o.last.clone(), o.unread, o.mentions);
                c.members = c.members.or(o.members);
            }
            s.chats.insert(id, c);
        }
        s.muted = muted(&prefs["prefs"]);
        s.full = Some(Instant::now());
        Ok(())
    }

    /// What is unread. Slack's own window asks the same.
    async fn count(&self, c: &Way) -> Result<()> {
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
    pub(crate) async fn learn(&self, id: &str) -> bool {
        if self.state().chats.contains_key(id) {
            return true;
        }
        let Ok(v) = self.call("conversations.info", &[("channel", id)]).await else { return false };
        let mut s = self.state();
        let c = s.chat(&v["channel"]);
        s.chats.insert(id.into(), c);
        true
    }

    /// The names of these people, when they are not known yet: from the disk, else from Slack, six at a time.
    async fn know(&self, users: impl IntoIterator<Item = String>) {
        let mut want: Vec<String> = { let x = self.state(); users.into_iter().filter(|u| !u.is_empty() && !x.people.contains_key(u)).collect() };
        want.sort();
        want.dedup();
        if want.is_empty() {
            return;
        }
        let kept: Vec<(String, Person)> = self.cache.people(&want).into_iter().filter_map(|(id, v)| Some((id, kept_person(&v)?))).collect();
        if !kept.is_empty() {
            let mut x = self.state();
            for (id, p) in kept {
                x.people.entry(id).or_insert(p);
            }
            want.retain(|u| !x.people.contains_key(u));
        }
        let got: Vec<(String, Person)> = futures::stream::iter(want).map(|u| async move {
            let v = self.call("users.info", &[("user", u.as_str())]).await.ok()?;
            Some((u, person(&v["user"])))
        }).buffer_unordered(6).filter_map(|x| async move { x }).collect().await;
        for (id, p) in got {
            self.cache.person(&id, &json!([p.name, p.real, p.bot, p.gone, p.face, p.text, p.emoji]));
            self.state().people.insert(id, p);
        }
    }

    pub(crate) fn tell(&self, v: Value) {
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

    /// The chats of Slack by name, newest first, for finding where a message is to go: the conversations the owner is in, and the people
    /// that `words` name. Empty without Slack.
    pub fn names(&self, words: &str) -> Vec<String> {
        let s = self.state();
        if !s.on {
            return vec![];
        }
        let mut chats: Vec<_> = s.chats.values().filter_map(|c| {
            let name = if c.kind == "dm" { s.people.get(&c.user).filter(|p| !p.gone).map(|p| p.name.clone())? } else { c.name.clone() };
            (!name.is_empty()).then_some((c.last.clone(), name))
        }).collect();
        chats.sort_by(|a, b| b.cmp(a));
        let names: Vec<String> = chats.into_iter().map(|c| c.1).collect();
        let mut out: Vec<String> = names.iter().take(400).cloned().collect();
        let said = format!(" {} ", words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
        let last = |p: &Person| p.name.to_lowercase().split(|c: char| !c.is_alphanumeric()).rfind(|w| w.chars().count() > 1).map(|w| format!(" {w} "));
        out.extend(s.people.values().filter(|p| !p.gone && !p.bot && last(p).is_some_and(|w| said.contains(&w))).map(|p| p.name.clone()).take(60));
        // Two chats of one name: nobody could tell which is meant, so neither is offered.
        let twice: HashSet<String> = { let mut seen = HashSet::new(); names.into_iter().filter(|n| !seen.insert(n.clone())).collect() };
        let mut seen = HashSet::new();
        out.retain(|n| !twice.contains(n) && seen.insert(n.clone()));
        out
    }

    /// The one person with exactly this name, whether they ever wrote or not.
    pub fn person_named(&self, name: &str) -> Option<String> {
        let s = self.state();
        let mut hits = s.people.values().filter(|p| s.on && !p.gone && !p.bot && p.is(name.trim()));
        let one = hits.next()?.name.clone();
        hits.next().is_none().then_some(one)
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

    /// The words with every "@Name" as Slack knows that person, before anything is sent. A name that may be several people
    /// is looked for among those in the chat; when it is still not certain the owner is asked, rather than sending bare text.
    pub async fn tagged(&self, to: &Place, words: &str) -> Result<String> {
        let (mut done, mut rest) = (String::new(), words);
        let mut inside: Option<Vec<String>> = None;
        while let Some((before, after)) = rest.split_once('@') {
            done += before;
            done.push('@');
            rest = after;
            if before.ends_with(|c: char| c.is_alphanumeric()) {
                continue;
            }
            let mut who = self.state().unsure(after);
            if who.is_empty() {
                continue;
            }
            if who.len() > 1 && !to.chat.is_empty() {
                if inside.is_none() {
                    let got = self.pages(&self.way(), "conversations.members", &[("channel", &to.chat), ("limit", "500")], "members").await.unwrap_or_default();
                    inside = Some(got.iter().filter_map(|x| x.as_str().map(Into::into)).collect());
                }
                let here: Vec<_> = who.iter().filter(|x| inside.iter().flatten().any(|i| *i == x.0)).cloned().collect();
                if !here.is_empty() {
                    who = here;
                }
            }
            let word: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
            match &who[..] {
                [(id, name)] if self.state().meant(name).is_some_and(|m| m.0 == *id) => {
                    done += name;
                    rest = &after[word.len()..];
                }
                _ => {
                    who.sort_by(|a, b| a.1.cmp(&b.1));
                    let names: Vec<_> = who.iter().take(6).map(|x| x.1.as_str()).collect();
                    bail!("chưa gửi, vì chưa rõ \"@{word}\" là ai: {}. Bạn cho tôi đủ tên nhé", names.join(", "));
                }
            }
        }
        Ok(done + rest)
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
        self.post(&chat, &to.thread, &words, mark, false).await
    }

    /// Posts words already in Slack's way of writing. `also` sends a thread reply to the channel too.
    pub(crate) async fn post(&self, chat: &str, thread: &str, words: &str, mark: &str, also: bool) -> Result<String> {
        {
            let mut ours = self.ours.lock().unwrap();
            ours.push_back(mark.into());
            if ours.len() > 300 {
                ours.pop_front();
            }
        }
        let mut args = vec![("channel", chat), ("text", words), ("client_msg_id", mark), ("unfurl_links", "true"), ("link_names", "false")];
        if !thread.is_empty() {
            args.push(("thread_ts", thread));
            if also {
                args.push(("reply_broadcast", "true"));
            }
        }
        match self.call("chat.postMessage", &args).await {
            Ok(v) => Ok(text(&v, "ts").into()),
            Err(e) if e.is::<Refused>() || e.is::<Unreached>() => Err(e),
            Err(_) => bail!(Pressed),
        }
    }

    /// Hands something to the open line. False when there is none or it is full.
    pub(crate) fn put(&self, v: Value) -> bool {
        self.line.lock().unwrap().as_ref().is_some_and(|q| q.try_send(v).is_ok())
    }

    /// What home shows besides the chats. Each part is asked again only after a while, and one that fails
    /// leaves the others and the chats as they are.
    async fn fresh(&self) {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let c = self.way();
        let old = |t: Option<Instant>, d: Duration| t.is_none_or(|t| t.elapsed() > d);
        let (shelves, threads, me, icon) = {
            let x = self.state();
            (old(x.sections_at, KEEP), old(x.threads_at, Duration::from_secs(60)), old(x.me_at, KEEP), x.icon.is_none())
        };
        let shelves = async {
            if !shelves {
                return;
            }
            match self.ask(&c, "users.channelSections.list", &[]).await {
                Ok(v) => self.state().shelve(v["channel_sections"].as_array().map_or(&[][..], Vec::as_slice)),
                Err(e) => note(format!("Slack, nhóm kênh: {}", brief(&e))),
            }
            self.state().sections_at = Some(Instant::now());
        };
        let threads = async {
            if !threads {
                return;
            }
            // As Slack shows it: the number counts what names the owner, new replies alone only make the line bold.
            let v = self.ask(&c, "client.counts", &[]).await.unwrap_or_default();
            if v["threads"].is_object() {
                let mut x = self.state();
                x.threads_unread = v["threads"]["mention_count"].as_i64().unwrap_or(0);
                x.threads_new = v["threads"]["has_unreads"] == true;
            } else if let Ok(v) = self.ask(&c, "subscriptions.thread.getView", &[("limit", "1")]).await {
                self.state().threads_unread = v["total_unread_replies"].as_i64().unwrap_or(0);
            }
            self.state().threads_at = Some(Instant::now());
        };
        let me = async {
            if !me {
                return;
            }
            let (p, d) = tokio::join!(self.ask(&c, "users.getPresence", &[]), self.ask(&c, "dnd.info", &[]));
            let mut x = self.state();
            if let Ok(p) = p {
                x.away = p["manual_away"].as_bool().unwrap_or(p["presence"] == "away");
            }
            if let Ok(d) = d {
                let at = now() as i64 / 1000;
                (x.snoozed, x.snoozed_until) = (quiet(&d, at), quiet_until(&d, at));
            }
            x.me_at = Some(Instant::now());
        };
        let icon = async {
            if !icon {
                return;
            }
            let v = self.ask(&c, "team.info", &[]).await.unwrap_or_default();
            let i = &v["team"]["icon"];
            let url = if i["image_default"] == true { "" } else { ["image_88", "image_68", "image_44"].iter().map(|k| text(i, k)).find(|x| !x.is_empty()).unwrap_or("") };
            let pic = if url.is_empty() { String::new() } else {
                self.file(url).await.map_or(String::new(), |(kind, data)| if kind.starts_with("image/") { format!("data:{kind};base64,{}", STANDARD.encode(data)) } else { String::new() })
            };
            self.state().icon = Some(pic);
        };
        tokio::join!(shelves, threads, me, icon);
    }

    pub async fn upload(&self, chat: &str, thread: &str, name: &str, data: Vec<u8>, words: &str) -> Result<()> {
        let id = self.stage(name, data).await?;
        self.share(chat, thread, &[(id, name.to_string())], words).await
    }

    /// Puts a file on Slack without showing it anywhere yet. Gives its id.
    pub(crate) async fn stage(&self, name: &str, data: Vec<u8>) -> Result<String> {
        let v = self.call("files.getUploadURLExternal", &[("filename", name), ("length", &data.len().to_string())]).await?;
        let url = reqwest::Url::parse(text(&v, "upload_url"))?;
        match self.way() {
            Way::Direct(c) => {
                if !slack_host(&url) && !url.as_str().starts_with(&c.url) {
                    bail!("Slack đưa chỗ tải lên lạ, tôi không gửi file");
                }
                if !self.http.post(url).body(data).timeout(Duration::from_secs(300)).send().await.map_err(|_| anyhow!("file chưa tải lên được"))?.status().is_success() {
                    bail!("file chưa tải lên được");
                }
            }
            Way::Line => {
                if url.scheme() != "https" || url.host_str() != Some("files.slack.com") {
                    bail!("Slack đưa chỗ tải lên lạ, tôi không gửi file");
                }
                // Nothing is posted in the chat unless the file is there, so a lost answer only loses the file.
                if !(200..300).contains(&self.pipe.put(url.as_str(), &data).await.map_err(|_| anyhow!("file chưa tải lên được"))?) {
                    bail!("file chưa tải lên được");
                }
            }
        }
        let id = text(&v, "file_id").to_string();
        if id.is_empty() {
            bail!("file chưa tải lên được");
        }
        Ok(id)
    }

    /// Shows staged files, (id, title), together in one message. An error that is `Pressed` means nobody knows whether it went.
    pub(crate) async fn share(&self, chat: &str, thread: &str, files: &[(String, String)], words: &str) -> Result<()> {
        let list: Vec<Value> = files.iter().map(|(id, title)| json!({"id":id,"title":title})).collect();
        let (files, words) = (json!(list).to_string(), self.state().written(words));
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

    /// A picture or file that a message shows, for a browser: at most FILE bytes.
    pub(crate) async fn file(&self, url: &str) -> Result<(String, Vec<u8>)> {
        self.file_of(url, FILE).await
    }

    /// A file of a message for the work of a task, which stays on this computer: at most LOAD bytes.
    pub(crate) async fn fetch(&self, url: &str) -> Result<(String, Vec<u8>)> {
        self.file_of(url, LOAD).await
    }

    /// Whether this address is a file of Slack's own that may be fetched with the sign-in: https on slack.com, or the
    /// made-up Slack of the tests. Anything else came from somewhere else and is never asked for.
    pub(crate) fn holds(&self, url: &str) -> bool {
        let Ok(at) = reqwest::Url::parse(url) else { return false };
        let host = at.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
        let slack = at.scheme() == "https" && (host == "slack.com" || host.ends_with(".slack.com"));
        slack || matches!(self.way(), Way::Direct(c) if url.starts_with(&c.url))
    }

    /// From the disk when it is kept there, else from Slack, once for all who ask at the same time, and then kept.
    /// Only Slack's own files and its public pictures are kept.
    async fn file_of(&self, url: &str, most: usize) -> Result<(String, Vec<u8>)> {
        let keep = self.cache.ready() && (self.holds(url) || reqwest::Url::parse(url).is_ok_and(|u| public_picture(&u)));
        if !keep {
            return self.file_raw(url, most).await;
        }
        let team = self.state().team_id.clone();
        let name = crate::slack_cache::name(&team, url);
        if let Some(got) = self.cache.file_get(&name).await.filter(|x| x.1.len() <= most) {
            return Ok(got);
        }
        let key = name.clone();
        let (kind, data) = self.cache.once(&format!("{name}:{most}"), move || async move {
            let (kind, data) = self.file_raw(url, most).await?;
            self.cache.file_put(&key, &kind, &data).await;
            Ok((kind, data))
        }).await?;
        if data.len() > most {
            bail!(too_big(most));
        }
        Ok((kind, Arc::try_unwrap(data).unwrap_or_else(|d| (*d).clone())))
    }

    /// Only Slack's own places are asked, since the address came with a message. At most `most` bytes, never over LOAD.
    async fn file_raw(&self, url: &str, most: usize) -> Result<(String, Vec<u8>)> {
        let most = most.min(LOAD);
        let c = match self.way() {
            Way::Direct(c) => Some(c),
            // Faces and emoji are public, and Slack does not let its page read them: fetched here, with no sign-in along.
            Way::Line if public_picture(&reqwest::Url::parse(url)?) => None,
            Way::Line => {
                let at = reqwest::Url::parse(url)?;
                let host = at.host_str().unwrap_or("").to_lowercase();
                if at.scheme() != "https" || !["slack.com", "slack-edge.com"].iter().any(|d| host.ends_with(&format!(".{d}"))) {
                    bail!("file này không nằm trên Slack");
                }
                let (kind, all) = self.pipe.file(at.as_str(), most).await?;
                if kind.starts_with("text/html") {
                    bail!("Slack không đưa file này");
                }
                return Ok((kind, all));
            }
        };
        let at = reqwest::Url::parse(url)?;
        let own = c.as_ref().is_some_and(|c| url.starts_with(&c.url));
        if !slack_host(&at) && !own {
            bail!("file này không nằm trên Slack");
        }
        // A large file takes longer than the minute an API call may.
        let mut r = self.http.get(at.clone()).timeout(crate::line::FETCH);
        if let Some(c) = c.filter(|_| own || at.host_str().is_some_and(|h| h.ends_with(".slack.com"))) {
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
            if all.len() > most {
                bail!(too_big(most));
            }
        }
        Ok((kind, all))
    }

    /// One message, wherever it stands.
    pub(crate) async fn message(&self, chat: &str, ts: &str, thread: &str) -> Result<Value> {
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

pub(crate) fn person(v: &Value) -> Person {
    let p = &v["profile"];
    let pick = |all: &[&str]| all.iter().find(|x| !x.trim().is_empty()).unwrap_or(&"").trim().to_string();
    let real = pick(&[text(p, "real_name"), text(v, "real_name"), text(v, "name")]);
    Person { name: pick(&[text(p, "display_name"), &real]), real: real.clone(), bot: v["is_bot"] == true || v["id"] == "USLACKBOT", gone: v["deleted"] == true, face: text(p, "image_48").into(),
        text: text(p, "status_text").into(), emoji: text(p, "status_emoji").into() }
}

impl Person {
    fn is(&self, name: &str) -> bool {
        self.name == name || self.real == name
    }
}

/// A person as the cache keeps one: name, full name, bot, gone, picture, status.
fn kept_person(v: &Value) -> Option<Person> {
    let a = v.as_array()?;
    let s = |i: usize| a.get(i).and_then(Value::as_str).unwrap_or("").to_string();
    let b = |i: usize| a.get(i).and_then(Value::as_bool).unwrap_or(false);
    (!s(0).is_empty()).then(|| Person { name: s(0), real: s(1), bot: b(2), gone: b(3), face: s(4), text: s(5), emoji: s(6) })
}

/// Whether Slack has not prepared this file yet: it says to ask again, or it is a picture without any small one.
pub(crate) fn waits(f: &Value) -> bool {
    text(f, "file_access") == "check_file_info"
        || text(f, "mimetype").starts_with("image/") && text(f, "mode") != "tombstone" && ["thumb_64", "thumb_80", "thumb_160", "thumb_360", "thumb_480", "thumb_720"].iter().all(|k| text(f, k).is_empty())
}

/// What a page needs of a file: its id, the size of its picture before it is there, and whether it is still coming.
fn slim_file(f: &Value) -> Value {
    let kind = text(f, "mimetype");
    let pick = ["thumb_720", "thumb_480", "thumb_360"].into_iter().find(|k| !text(f, k).is_empty());
    let dims = |k: &str| (f[format!("{k}_w").as_str()].as_i64(), f[format!("{k}_h").as_str()].as_i64());
    let (w, h) = pick.map(dims).filter(|d| d.0.is_some() && d.1.is_some()).unwrap_or_else(|| dims("original"));
    let mut v = json!({"id":text(f, "id"),"name":if text(f, "name").is_empty() { text(f, "title") } else { text(f, "name") },"type":kind,"size":f["size"],"url":text(f, "url_private"),
        "thumb":pick.map_or("", |k| text(f, k)),"ext":text(f, "filetype"),"pretty":text(f, "pretty_type")});
    if let (Some(w), Some(h)) = (w, h) && w > 0 && h > 0 {
        (v["w"], v["h"]) = (json!(w), json!(h));
    }
    if waits(f) {
        v["wait"] = json!(true);
    }
    if text(f, "thumb_pdf").starts_with("https://") || text(f, "thumb_pdf").starts_with("http://") {
        (v["pdf"], v["pw"], v["ph"]) = (json!(text(f, "thumb_pdf")), f["thumb_pdf_w"].clone(), f["thumb_pdf_h"].clone());
    }
    if kind.starts_with("video/") || kind.starts_with("audio/") || text(f, "subtype") == "slack_audio" {
        let play = [text(f, if kind.starts_with("video/") { "mp4" } else { "aac" }), text(f, "url_private")].into_iter().find(|x| !x.is_empty()).unwrap_or("");
        (v["media"], v["poster"], v["dur"]) = (json!(play), json!(text(f, "thumb_video")), f["duration_ms"].clone());
        if let (Some(w), Some(h)) = (f["thumb_video_w"].as_i64(), f["thumb_video_h"].as_i64()) {
            (v["w"], v["h"]) = (json!(w), json!(h));
        }
    }
    // Only the plain words; the coloured one is HTML.
    if let Some(p) = f["preview"].as_str().filter(|p| !p.trim().is_empty()) {
        v["lines"] = json!(p.lines().take(8).collect::<Vec<_>>().join("\n").chars().take(800).collect::<String>());
    }
    v
}

/// Chats the owner silenced. Slack keeps them in one of two places.
pub(crate) fn muted(prefs: &Value) -> HashSet<String> {
    let mut all: HashSet<String> = text(prefs, "muted_channels").split(',').filter(|x| !x.is_empty()).map(Into::into).collect();
    let new = &prefs["all_notifications_prefs"];
    let new = if new.is_object() { new.clone() } else { serde_json::from_str::<Value>(new.as_str().unwrap_or("")).unwrap_or_default() };
    // What the chat's own entry says counts, also when the older list still names it.
    for (id, x) in new["channels"].as_object().into_iter().flatten() {
        let on = x["muted"] == true || x["muted"] == "true" || x["temp_mute_expiration_ts"].as_i64().is_some_and(|t| t > now() as i64 / 1000);
        if on {
            all.insert(id.clone());
        } else if !x["muted"].is_null() {
            all.remove(id);
        }
    }
    all
}

/// User groups: id, handle, name.
pub(crate) type Groups = Vec<(String, String, String)>;

/// The owner looks at the real Slack through a trial page: nothing is given to the assistant.
#[cfg(test)]
pub static LOOK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
        Chat { name, kind, user: text(v, "user").into(), topic: self.readable(text(&v["topic"], "value")), purpose: self.readable(text(&v["purpose"], "value")), members: v["num_members"].as_i64(), read: text(v, "last_read").into(), ..Default::default() }
    }

    pub(crate) fn called(&self, user: &str) -> String {
        self.people.get(user).map_or_else(|| user.to_string(), |p| p.name.clone())
    }

    /// Who wrote it, for people and for programs.
    pub(crate) fn author(&self, m: &Value) -> String {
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
        // As people write it: "@huy hồ" and "@Huy Ho" are "[DEV] Huy Hồ".
        let (mut done, mut rest) = (String::new(), out.as_str());
        while let Some((before, after)) = rest.split_once('@') {
            done += before;
            let hit = if before.ends_with(|c: char| c.is_alphanumeric() || c == '<') { None } else { self.meant(after) };
            match hit {
                Some((id, n)) => { done += &format!("<@{id}>"); rest = &after[n..]; }
                None => { done.push('@'); rest = after; }
            }
        }
        done + rest
    }

    /// The one person whose full name these words begin with, whatever the case, the accents and the "[TEAM]" in front,
    /// and how many bytes the name takes. The longest name counts; two people with it are nobody.
    fn meant(&self, words: &str) -> Option<(String, usize)> {
        for accents in [true, false] {
            let mut best: Vec<(&str, usize)> = vec![];
            for (id, p) in self.people.iter().filter(|(_, p)| !p.gone) {
                let long = [p.name.as_str(), p.real.as_str()].into_iter().flat_map(|n| [n, bare(n)]).filter(|n| n.chars().count() > 1).filter_map(|n| begins(words, n, accents)).max();
                let Some(n) = long else { continue };
                if best.first().is_some_and(|b| b.1 < n) { best.clear(); }
                if best.first().is_none_or(|b| b.1 == n) { best.push((id, n)); }
            }
            match best[..] {
                [] => {}
                [(id, n)] => return Some((id.into(), n)),
                _ => return None,
            }
        }
        None
    }

    /// The people a single word after "@" may stand for, by a part of their name. None when it needs no question: it is
    /// a full name, a group, everybody, or no name at all.
    fn unsure(&self, after: &str) -> Vec<(String, String)> {
        let word: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        let next = after[word.len()..].chars().next();
        if word.chars().count() < 2 || next.is_some_and(|c| "._-/(".contains(c)) && after[word.len()..].chars().nth(1).is_some_and(char::is_alphanumeric)
            || matches!(word.as_str(), "channel" | "here" | "everyone") || self.meant(after).is_some() {
            return vec![];
        }
        let find = |accents: bool| -> Vec<(String, String)> {
            let same = |w: &str| begins(w, &word, accents) == Some(w.len());
            self.people.iter().filter(|(_, p)| !p.gone && !p.bot && [&p.name, &p.real].iter().any(|n| bare(n).split(|c: char| !c.is_alphanumeric()).any(same)))
                .map(|(id, p)| (id.clone(), p.name.clone())).collect()
        };
        let exact = find(true);
        if exact.is_empty() { find(false) } else { exact }
    }

    /// The owner's words from the page: as `written`, and a user group by its handle. A mention of everyone in the
    /// chat only when the page asked the owner first and says so with `all`.
    pub(crate) fn said(&self, words: &str, all: bool) -> String {
        let mut out = self.written(words);
        if !out.contains('@') {
            return out;
        }
        if let Some((_, groups)) = &self.groups {
            let mut by: Vec<&(String, String, String)> = groups.iter().filter(|g| g.1.chars().count() > 1).collect();
            by.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
            for (id, handle, _) in by {
                out = whole(&out, &format!("@{handle}"), &format!("<!subteam^{id}>"));
            }
        }
        if all {
            for k in ["channel", "here", "everyone"] {
                out = whole(&out, &format!("@{k}"), &format!("<!{k}>"));
            }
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
    pub(crate) fn slim(&self, m: &Value) -> Value {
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
        let files: Vec<Value> = list("files").iter().filter(|f| text(f, "mode") != "tombstone").map(slim_file).collect();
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
        if text(m, "subtype") == "thread_broadcast" {
            v["broadcast"] = json!(true);
            if m["root"].is_object() {
                v["root"] = json!({"who":self.author(&m["root"]),"text":self.readable(text(&m["root"], "text")).chars().take(300).collect::<String>()});
            }
        }
        if m["pinned_to"].as_array().is_some_and(|a| !a.is_empty()) {
            v["pinned"] = json!(true);
        }
        if m["is_starred"] == true || m["saved"]["state"].is_string() {
            v["saved"] = json!(true);
        }
        let blocks = self.blocks(m);
        if !blocks.is_empty() {
            v["blocks"] = json!(blocks);
        }
        v
    }

    /// Slack's blocks and attachments, cut down to what a page can draw. Blocks that only repeat the text of the
    /// message are left out.
    fn blocks(&self, m: &Value) -> Vec<Value> {
        let list = |x: &Value| x.as_array().cloned().unwrap_or_default();
        let mut out = vec![];
        let own = list(&m["blocks"]);
        if !own.iter().all(|b| text(b, "type") == "rich_text") {
            for b in &own {
                self.block(b, &mut out);
            }
        }
        for a in list(&m["attachments"]) {
            for b in list(&a["blocks"]) {
                self.block(&b, &mut out);
            }
            let fields: Vec<String> = list(&a["fields"]).iter().take(20).map(|f| format!("{}: {}", text(f, "title"), self.readable(text(f, "value"))).trim_start_matches(": ").chars().take(500).collect::<String>()).collect();
            if !fields.is_empty() {
                out.push(json!({"t":"fields","items":fields}));
            }
            if text(&a, "image_url").starts_with("https://") {
                out.push(json!({"t":"image","url":text(&a, "image_url"),"alt":text(&a, "fallback").chars().take(200).collect::<String>(),"w":a["image_width"],"h":a["image_height"]}));
            }
            for b in list(&a["actions"]) {
                self.block(&json!({"type":"button","text":{"text":text(&b, "text")},"url":b["url"]}), &mut out);
            }
        }
        out.truncate(50);
        out
    }

    fn block(&self, b: &Value, out: &mut Vec<Value>) {
        let words = |t: &Value| self.readable(text(t, "text")).chars().take(3000).collect::<String>();
        let parts = || b["elements"].as_array().cloned().unwrap_or_default();
        match text(b, "type") {
            "section" => {
                if b["text"].is_object() {
                    out.push(json!({"t":"text","text":words(&b["text"])}));
                }
                let fields: Vec<String> = b["fields"].as_array().into_iter().flatten().take(20).map(words).collect();
                if !fields.is_empty() {
                    out.push(json!({"t":"fields","items":fields}));
                }
                if b["accessory"].is_object() {
                    self.block(&b["accessory"], out);
                }
            }
            "header" => out.push(json!({"t":"text","text":words(&b["text"]),"big":true})),
            "image" => {
                let url = [text(b, "image_url"), text(&b["slack_file"], "url")].into_iter().find(|x| x.starts_with("https://")).unwrap_or("");
                if !url.is_empty() {
                    out.push(json!({"t":"image","url":url,"alt":text(b, "alt_text").chars().take(200).collect::<String>(),"title":words(&b["title"]),"w":b["image_width"],"h":b["image_height"]}));
                }
            }
            "divider" => out.push(json!({"t":"divider"})),
            "context" => {
                let all: Vec<String> = parts().iter().filter(|e| matches!(text(e, "type"), "mrkdwn" | "plain_text")).map(words).collect();
                if !all.is_empty() {
                    out.push(json!({"t":"context","text":all.join(" · ")}));
                }
            }
            "actions" => {
                for e in parts() {
                    self.block(&e, out);
                }
            }
            // Pressing it would act for the owner, so only one that is a plain link is shown.
            "button" => {
                let url = text(b, "url");
                if url.starts_with("https://") || url.starts_with("http://") {
                    out.push(json!({"t":"button","text":words(&b["text"]),"url":url}));
                }
            }
            "rich_text" => {
                for e in parts() {
                    let line = |e: &Value| e["elements"].as_array().into_iter().flatten().map(|x| self.bit(x)).collect::<String>().chars().take(3000).collect::<String>();
                    match text(&e, "type") {
                        "rich_text_section" => {
                            let t = line(&e);
                            if !t.trim().is_empty() {
                                out.push(json!({"t":"text","text":t}));
                            }
                        }
                        "rich_text_preformatted" => out.push(json!({"t":"code","text":line(&e)})),
                        "rich_text_quote" => out.push(json!({"t":"quote","text":line(&e)})),
                        "rich_text_list" => {
                            let items: Vec<String> = e["elements"].as_array().into_iter().flatten().take(100).map(line).collect();
                            out.push(json!({"t":"list","items":items,"ordered":text(&e, "style") == "ordered"}));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// One piece of rich text, as a person reads it.
    fn bit(&self, x: &Value) -> String {
        match text(x, "type") {
            "text" => text(x, "text").into(),
            "link" => match (text(x, "text"), text(x, "url")) {
                (t, u) if t.is_empty() || t == u => u.into(),
                (t, u) => format!("{t} ({u})"),
            },
            "user" => format!("@{}", self.called(text(x, "user_id"))),
            "channel" => format!("#{}", self.chats.get(text(x, "channel_id")).map_or(text(x, "channel_id"), |c| c.name.as_str())),
            "usergroup" => {
                let id = text(x, "usergroup_id");
                format!("@{}", self.groups.as_ref().and_then(|g| g.1.iter().find(|g| g.0 == id)).map_or(id, |g| g.1.as_str()))
            }
            "broadcast" => format!("@{}", text(x, "range")),
            "emoji" => format!(":{}:", text(x, "name")),
            "date" => text(x, "fallback").into(),
            _ => String::new(),
        }
    }

    /// Where the sidebar puts a chat: the owner's own section, or Slack's for its kind.
    fn section(&self, id: &str, c: &Chat, bot: bool) -> String {
        if let Some(x) = self.placed.get(id) {
            return x.clone();
        }
        let kind = if bot { "recent_apps" } else if matches!(c.kind, "dm" | "group") { "direct_messages" } else { "channels" };
        self.kinds.get(kind).cloned().unwrap_or_default()
    }

    /// Slack's sections come as a list that each names the next one.
    fn shelve(&mut self, all: &[Value]) {
        let id = |x: &Value| text(x, "channel_section_id").to_string();
        let by: HashMap<String, &Value> = all.iter().map(|x| (id(x), x)).collect();
        let pointed: HashSet<&str> = all.iter().map(|x| text(x, "next_channel_section_id")).collect();
        let (mut order, mut seen) = (vec![], HashSet::new());
        let mut at = all.iter().find(|x| !pointed.contains(text(x, "channel_section_id")));
        while let Some(x) = at {
            if !seen.insert(id(x)) {
                break;
            }
            order.push(x);
            at = by.get(text(x, "next_channel_section_id")).copied();
        }
        order.extend(all.iter().filter(|x| !seen.contains(&id(x))));
        self.sections.clear();
        self.placed.clear();
        self.kinds.clear();
        self.stars.clear();
        for x in order {
            let (sid, kind) = (id(x), text(x, "type"));
            let name = match (text(x, "name"), kind) {
                (n, _) if !n.is_empty() => n,
                (_, "stars") => "Gắn sao",
                (_, "channels") => "Kênh",
                (_, "direct_messages") => "Tin nhắn riêng",
                (_, "recent_apps") => "Ứng dụng",
                (_, "slack_connect") => "Slack Connect",
                _ => continue,
            };
            if sid.is_empty() || x["is_redacted"] == true {
                continue;
            }
            self.sections.push(json!({"id":sid,"name":name,"emoji":text(x, "emoji"),"open":x["is_collapsed"] != true}));
            for c in x["channel_ids_page"]["channel_ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                self.placed.entry(c.to_string()).or_insert_with(|| sid.clone());
                if kind == "stars" {
                    self.stars.insert(c.to_string());
                }
            }
            if matches!(kind, "channels" | "direct_messages" | "recent_apps" | "stars") {
                self.kinds.insert(kind.to_string(), sid);
            }
        }
    }

    /// Starred or not from here or another device: it moves to the starred section at once.
    pub(crate) fn star(&mut self, chat: &str, on: bool) {
        let shelf = self.kinds.get("stars").cloned();
        if on {
            self.stars.insert(chat.into());
            if let Some(x) = shelf {
                self.placed.insert(chat.into(), x);
            }
        } else {
            self.stars.remove(chat);
            if shelf.is_some() && self.placed.get(chat) == shelf.as_ref() {
                self.placed.remove(chat);
            }
        }
    }

    fn home(&self) -> Value {
        let chats: Vec<Value> = self.chats.iter().map(|(id, c)| {
            let p = self.people.get(&c.user).filter(|_| c.kind == "dm");
            let bot = p.is_some_and(|p| p.bot);
            json!({"id":id,"name":c.name,"kind":c.kind,"user":c.user,"topic":c.topic,"purpose":c.purpose,"read":c.read,"last":c.last,"unread":c.unread,"n":c.mentions,"muted":self.muted.contains(id),
                "bot":bot,"gone":p.is_some_and(|p| p.gone),"section":self.section(id, c, bot),"star":self.stars.contains(id),"members":c.members})
        }).collect();
        let me = self.people.get(&self.me).cloned().unwrap_or_default();
        json!({"on":self.on,"why":self.why,"me":self.me,"team":self.team,"team_id":self.team_id,"seq":self.seq,"chats":chats,
            "people":self.people.iter().map(|(id, p)| json!([id, p.name, p.real, p.bot, p.gone])).collect::<Vec<_>>(),
            "sections":self.sections,"me_status":{"text":me.text,"emoji":me.emoji,"away":self.away,"dnd":self.snoozed && (self.snoozed_until == 0 || self.snoozed_until > now() as i64 / 1000),"dnd_until":self.snoozed_until},"unread_threads":self.threads_unread,"threads_new":self.threads_new,"icon":self.icon.clone().unwrap_or_default()})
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
        s.cache.open(&self.data);
        loop {
            // Only the tests hold a sign-in here. A sign-in kept by an earlier version is not used any more.
            let known = s.creds.lock().unwrap().clone().filter(|c| c.token != *s.dead.lock().unwrap());
            let Some(c) = known else {
                self.slack_by_line().await?;
                continue;
            };
            let ended = tokio::select! {
                r = self.slack_line(&c) => r,
                () = s.changed.notified() => Ok(()),
            };
            *s.line.lock().unwrap() = None;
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
        let w = Way::Direct(c.clone());
        if s.state().full.is_none_or(|x| x.elapsed() > Duration::from_secs(6 * 3600)) {
            s.load(&w).await?;
        }
        // Before looking what was missed, so that nothing falls between the two.
        let mut ws = s.socket(c).await?;
        s.count(&w).await?;
        let (put, mut queue) = tokio::sync::mpsc::channel::<Value>(32);
        *s.line.lock().unwrap() = Some(put);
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
                Some(mut x) = queue.recv() => {
                    n += 1;
                    x["id"] = json!(n);
                    ws.send(Message::text(x.to_string())).await.map_err(|_| anyhow!("mất nối với Slack"))?;
                }
                got = ws.next() => {
                    let Some(Ok(m)) = got else { bail!("mất nối với Slack") };
                    heard = Instant::now();
                    let Message::Text(t) = m else { continue };
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    match text(&v, "type") {
                        "ping" => ws.send(Message::text(r#"{"type":"pong"}"#)).await.map_err(|_| anyhow!("mất nối với Slack"))?,
                        "goodbye" => bail!("Slack đổi máy chủ"),
                        // Slack drops a subscription sent before it said hello, and forgets it with the line.
                        "hello" => {
                            let ids = s.state().subbed.clone();
                            if !ids.is_empty() {
                                n += 1;
                                ws.send(Message::text(json!({"type":"presence_sub","ids":ids,"id":n}).to_string())).await.map_err(|_| anyhow!("mất nối với Slack"))?;
                            }
                        }
                        _ => if let Err(e) = self.slack_news(&v).await { note(format!("tin Slack: {}", brief(&e))); }
                    }
                }
            }
        }
    }

    /// Slack through its own page in RSP, until the line breaks or a sign-in is held here instead.
    async fn slack_by_line(self: &Arc<Self>) -> Result<()> {
        let s = &self.slack;
        let p = &s.pipe;
        // A sign-in that an earlier version kept in Windows' store: the page holds its own now, so no copy stays.
        static OLD: std::sync::Once = std::sync::Once::new();
        OLD.call_once(|| if (s.read)().is_some() {
            match (s.write)(None) {
                Ok(()) => note("đã xoá phiên Slack cũ khỏi máy, Slack giờ đi qua RSP"),
                Err(e) => note(format!("chưa xoá được phiên Slack cũ: {}", brief(&e))),
            }
        });
        if let Err(e) = p.serve() {
            s.state().why = e.to_string();
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(20)) => {}
                () = s.changed.notified() => {}
            }
            return Ok(());
        }
        if !p.ready() {
            s.state().why = crate::line::AWAY.into();
            tokio::select! {
                () = p.changed.notified() => {}
                () = s.changed.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
            return Ok(());
        }
        let ended = tokio::select! {
            r = self.slack_pipe() => r,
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
        let Err(e) = ended else { return Ok(()) };
        if e.downcast_ref::<Refused>().is_some_and(|r| GONE.contains(&r.0.as_str())) {
            // The page signs in again or shows Slack's sign-in, and RSP says so. Until then nothing is asked.
            note("Slack: phiên đăng nhập trong RSP đã hết hiệu lực");
            tokio::select! {
                () = p.changed.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
            return Ok(());
        }
        if e.to_string() != crate::line::AWAY {
            note(format!("Slack qua RSP: {}", brief(&e)));
        }
        tokio::time::sleep(Duration::from_secs(if was { 2 } else { 20 })).await;
        Ok(())
    }

    /// Like `slack_line`, with the frames of the page's own socket. Nothing is sent on that socket.
    async fn slack_pipe(self: &Arc<Self>) -> Result<()> {
        let s = &self.slack;
        let (p, w) = (&s.pipe, Way::Line);
        if p.switched() {
            // Somebody else, or another team: nothing of the old one is kept.
            *s.state() = State { seq: now() as i64, ..Default::default() };
            *s.rooms() = Default::default();
            s.cache.clear();
        }
        let mut events = p.events().await;
        // What came before this point is caught up below, as after any break. What comes from now on is kept.
        while events.try_recv().is_ok() {}
        p.take_lost();
        if s.state().full.is_none_or(|x| x.elapsed() > Duration::from_secs(6 * 3600)) {
            s.load(&w).await?;
        }
        s.count(&w).await?;
        s.state().on = true;
        s.tell(json!({"type":"on","on":true}));
        self.web.ring();
        note("đã nối với Slack qua RSP");
        let missed = self.slack_missed();
        tokio::pin!(missed);
        let mut caught_up = false;
        loop {
            tokio::select! {
                r = &mut missed, if !caught_up => {
                    caught_up = true;
                    if let Err(e) = r { note(format!("Slack, tin lúc mất nối: {}", brief(&e))); }
                }
                () = p.changed.notified() => {
                    if p.take_lost() { bail!("RSP chuyển tin chậm, tôi đọc lại"); }
                    if !p.ready() { bail!(crate::line::AWAY); }
                }
                got = events.recv() => {
                    let Some(crate::line::Ev::Frame(t)) = got else { bail!(crate::line::AWAY) };
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    // The page answers pings and finds a new server by itself.
                    if matches!(text(&v, "type"), "ping" | "pong" | "hello" | "goodbye" | "reconnect_url") || !v["reply_to"].is_null() {
                        continue;
                    }
                    if let Err(e) = self.slack_news(&v).await { note(format!("tin Slack: {}", brief(&e))); }
                }
            }
        }
    }

    /// One thing that happened in Slack.
    pub async fn slack_news(self: &Arc<Self>, v: &Value) -> Result<()> {
        // Calls: who is in and who rings. Nothing of it joins a call.
        if self.huddle_news(v) {
            self.web.ring();
            return Ok(());
        }
        let s = &self.slack;
        // Some name the chat by its number, some send all of it.
        let chat = [text(v, "channel"), text(&v["channel"], "id"), text(&v["item"], "channel")].iter().find(|x| !x.is_empty()).unwrap_or(&"").to_string();
        match text(v, "type") {
            "message" if !chat.is_empty() => return self.slack_message(&chat, v).await,
            kind @ ("reaction_added" | "reaction_removed") => {
                let (who, mine) = { let x = s.state(); (x.called(text(v, "user")), v["user"] == x.me.as_str()) };
                s.cache.react(&chat, text(&v["item"], "ts"), text(v, "reaction"), text(v, "user"), kind == "reaction_added");
                s.tell(json!({"type":"react","chat":chat,"ts":v["item"]["ts"],"name":v["reaction"],"who":who,"mine":mine,"on":kind == "reaction_added"}));
            }
            // A file that Slack has prepared now, or that was shared: its message is shown again with it.
            "file_change" | "file_shared" => {
                let id = [text(v, "file_id"), text(&v["file"], "id")].into_iter().find(|x| !x.is_empty()).unwrap_or("").to_string();
                self.slack_file_news(&id, text(v, "type") == "file_change").await;
                return Ok(());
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
            "user_change" | "team_join" | "user_status_changed" | "user_profile_changed" => {
                let u = &v["user"];
                let id = text(u, "id").to_string();
                if id.is_empty() {
                    return Ok(());
                }
                let mut p = person(u);
                let was = s.state().people.get(&id).cloned();
                if let Some(o) = &was && p.name.is_empty() {
                    // Only the status came.
                    p = Person { text: p.text, emoji: p.emoji, ..o.clone() };
                }
                let (said, emoji) = (p.text.clone(), p.emoji.clone());
                s.state().people.insert(id.clone(), p);
                if was.map_or((String::new(), String::new()), |o| (o.text, o.emoji)) == (said.clone(), emoji.clone()) {
                    return Ok(());
                }
                s.tell(json!({"type":"status","user":id,"text":said,"emoji":emoji}));
            }
            // Batched, since the line was opened with batch_presence_aware.
            "presence_change" => {
                let on = v["presence"] == "active";
                let users: Vec<String> = match v["users"].as_array() {
                    Some(a) => a.iter().filter_map(Value::as_str).map(Into::into).collect(),
                    None => vec![text(v, "user").to_string()],
                };
                let users: Vec<String> = users.into_iter().filter(|u| !u.is_empty()).take(1000).collect();
                {
                    let mut x = s.state();
                    for u in &users {
                        x.presence.insert(u.clone(), on);
                    }
                }
                for u in users {
                    s.tell(json!({"type":"presence","user":u,"on":on}));
                }
            }
            "manual_presence_change" => {
                s.state().away = v["presence"] == "away";
                s.tell(json!({"type":"chats"}));
            }
            "dnd_updated" => {
                let at = now() as i64 / 1000;
                let (on, until) = (quiet(&v["dnd_status"], at), quiet_until(&v["dnd_status"], at));
                {
                    let mut x = s.state();
                    (x.snoozed, x.snoozed_until) = (on, until);
                }
                s.tell(json!({"type":"chats"}));
            }
            "dnd_updated_user" => {
                let q = quiet(&v["dnd_status"], now() as i64 / 1000);
                s.state().dnd.insert(text(v, "user").to_string(), (q, Instant::now()));
                return Ok(());
            }
            "pref_change" if matches!(text(v, "name"), "muted_channels" | "all_notifications_prefs") => {
                let prefs = s.call("users.prefs.get", &[]).await?;
                s.state().muted = muted(&prefs["prefs"]);
                s.tell(json!({"type":"chats"}));
            }
            kind @ ("star_added" | "star_removed") if !chat.is_empty() && text(&v["item"], "type") != "message" && text(&v["item"], "type") != "file" => {
                s.state().star(&chat, kind == "star_added");
                s.tell(json!({"type":"chats"}));
            }
            k if k.starts_with("channel_section") => {
                s.state().sections_at = None;
                s.tell(json!({"type":"chats"}));
            }
            "member_joined_channel" | "member_left_channel" => {
                let up = text(v, "type") == "member_joined_channel";
                if let Some(n) = s.state().chats.get_mut(&chat).and_then(|c| c.members.as_mut()) {
                    *n = if up { *n + 1 } else { (*n - 1).max(0) };
                }
                return Ok(());
            }
            "emoji_changed" => {
                s.state().emoji = None;
                return Ok(());
            }
            k if k.starts_with("subteam_") => {
                s.state().groups = None;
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
        if matches!(sub, "channel_topic" | "group_topic" | "channel_purpose" | "group_purpose") {
            let topic = sub.ends_with("topic");
            {
                let mut x = s.state();
                let said = x.readable(text(v, if topic { "topic" } else { "purpose" }));
                if let Some(c) = x.chats.get_mut(chat) {
                    if topic { c.topic = said } else { c.purpose = said }
                }
            }
            s.tell(json!({"type":"chats"}));
        }
        if sub == "message_deleted" {
            s.cache.gone(chat, text(v, "deleted_ts"));
            s.tell(json!({"type":"gone","chat":chat,"ts":v["deleted_ts"]}));
            self.web.ring();
            return Ok(());
        }
        // An edit, or a first message that got a reply: the message itself is inside.
        if v["message"]["ts"].is_string() {
            s.cache.changed(chat, &v["message"]);
            self.slack_again(chat, &v["message"]);
            self.slack_files_later(chat, std::slice::from_ref(&v["message"]));
            return Ok(());
        }
        if text(v, "ts").is_empty() || sub == "ephemeral" {
            return Ok(());
        }
        s.know([text(v, "user").to_string()]).await;
        s.cache.heard(chat, v);
        self.slack_files_later(chat, std::slice::from_ref(v));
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
    /// twins.rs calls it again for what came while another of the owner's computers was meant to work.
    pub(crate) async fn slack_heard(self: &Arc<Self>, chat: &str, v: &Value) -> Result<()> {
        #[cfg(test)]
        if LOOK.load(std::sync::atomic::Ordering::Relaxed) { return Ok(()); }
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
    pub(crate) fn slack_sign(&self, chat: &str, v: &Value, slim: &mut Value) {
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
        s.cache.open(&self.data);
        let (chat, ts, thread) = (text(v, "chat"), text(v, "ts"), text(v, "thread"));
        let list = |r: &Value| -> Vec<Value> {
            r.as_array().into_iter().flatten().map(|m| {
                let mut one = s.state().slim(m);
                self.slack_sign(chat, m, &mut one);
                one
            }).collect()
        };
        match text(v, "what") {
            "home" => return Ok(self.slack_home().await),
            // Names and pictures from iamcal/emoji-data (MIT).
            "emoji" => return Ok(json!({"text":include_str!("../web/emoji.tsv")})),
            // The sign-in lives in Slack's own page inside the app on the computer.
            "enter" => bail!("mở RSP trên máy tính rồi bấm Đăng nhập Slack ở đó nhé"),
            "leave" => {
                s.enter(None)?;
                self.web.ring();
                return Ok(json!({"ok":true}));
            }
            "cache_info" => return Ok(json!({"bytes":s.cache.bytes()})),
            "cache_clear" => {
                s.cache.clear();
                return Ok(json!({"ok":true}));
            }
            #[cfg(test)]
            "take" | "full" if LOOK.load(std::sync::atomic::Ordering::Relaxed) => bail!("đang xem thử, trợ lý tắt"),
            // What is kept comes at once, also before Slack is there; the page then asks again with "fresh".
            "chat" | "thread" if v["fresh"] != true && text(v, "before").is_empty() && text(v, "after").is_empty() => {
                if let Some(x) = self.slack_kept(v) {
                    return Ok(x);
                }
                if !s.on() {
                    bail!("chưa nối được Slack");
                }
            }
            "file" if !s.on() => {
                let url = text(v, "url");
                let team = s.state().team_id.clone();
                let kept = if s.holds(url) || reqwest::Url::parse(url).is_ok_and(|u| public_picture(&u)) { s.cache.file_get(&crate::slack_cache::name(&team, url)).await } else { None };
                let Some((kind, data)) = kept else { bail!("chưa nối được Slack") };
                return Ok(json!({"type":kind,"data":STANDARD.encode(data)}));
            }
            _ if !s.on() => bail!("chưa nối được Slack"),
            _ => {}
        }
        Ok(match text(v, "what") {
            // The newest messages, those before `before` going up, or those after `after` going down from an old one.
            "chat" => {
                let (before, after) = (text(v, "before"), text(v, "after"));
                if [before, after].iter().any(|t| !t.is_empty() && !stamp(t)) {
                    bail!("mốc thời gian của tin không hợp lệ");
                }
                let mut args = vec![("channel", chat), ("limit", if !after.is_empty() { "50" } else if before.is_empty() { "60" } else { "100" })];
                if !before.is_empty() {
                    args.push(("latest", before));
                }
                if !after.is_empty() {
                    args.push(("oldest", after));
                }
                let mut r = s.call("conversations.history", &args).await?;
                s.know(r["messages"].as_array().into_iter().flatten().filter_map(|m| m["user"].as_str()).map(String::from).collect::<Vec<_>>()).await;
                let raw = r["messages"].take();
                let page = raw.as_array().map_or(&[][..], Vec::as_slice);
                // The newest part is always kept; an older one only when it goes on right from what is kept.
                if before.is_empty() && after.is_empty() {
                    s.cache.seen(chat, page, r["has_more"] == true);
                } else if !before.is_empty() && s.cache.oldest(chat).as_deref() == Some(before) {
                    s.cache.put(chat, "", page);
                }
                self.slack_files_later(chat, page);
                let mut all = list(&raw);
                // Slack gives the newest first. Oldest first, whatever it gave.
                all.sort_by(|a, b| {
                    let (x, y) = (text(a, "ts"), text(b, "ts"));
                    if later(x, y) { std::cmp::Ordering::Greater } else if later(y, x) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }
                });
                if !after.is_empty() {
                    all.retain(|m| later(text(m, "ts"), after));
                    all.truncate(50);
                }
                json!({"items":all,"more":r["has_more"] == true,"names":self.db().chat_of(chat)?})
            }
            "thread" => {
                let r = s.pages(&s.way(), "conversations.replies", &[("channel", chat), ("ts", ts), ("limit", "200")], "messages").await?;
                s.know(r.iter().filter_map(|m| m["user"].as_str()).map(String::from).collect::<Vec<_>>()).await;
                if stamp(ts) {
                    s.cache.thread_put(chat, ts, &r);
                }
                self.slack_files_later(chat, &r);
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
                let sort = match text(v, "sort") {
                    "" | "timestamp" => "timestamp",
                    "score" => "score",
                    _ => bail!("cách xếp không hợp lệ"),
                };
                let page = v["page"].as_u64().or_else(|| text(v, "page").parse().ok()).unwrap_or(1).clamp(1, 100).to_string();
                if text(v, "text").chars().count() > 1000 {
                    bail!("chữ cần tìm dài quá");
                }
                let r = s.call("search.messages", &[("query", text(v, "text")), ("count", "40"), ("sort", sort), ("page", &page)]).await?;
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
                json!({"items":all,"total":r["messages"]["total"].as_i64().or(r["messages"]["paging"]["total"].as_i64()).unwrap_or(0),"pages":r["messages"]["paging"]["pages"].as_i64().unwrap_or(1)})
            }
            "open" => json!({"chat":s.open(text(v, "user")).await?}),
            "post" => {
                // A second try after a lost answer must not send twice.
                let id = text(v, "id");
                if text(v, "text").chars().count() > 40_000 {
                    bail!("tin quá dài");
                }
                if id.len() < 16 || id.len() > 100 || !self.db().first_seen("slack-post", id)? {
                    bail!("tin này đã được nhận rồi, bạn xem trong Slack");
                }
                let to = Place { chat: chat.into(), user: String::new(), thread: thread.into() };
                let also = v["also"] == true && !to.thread.is_empty();
                let words = s.state().said(text(v, "text"), v["mention_all"] == true);
                // The page's own id goes along as Slack's, so that the page knows its message when Slack tells of it.
                let mark = if uuid(id) { id.to_lowercase() } else { crate::sessions::new_id() };
                self.db().sign(&mark, "me")?;
                match s.post(&to.chat, &to.thread, &words, &mark, also).await {
                    Ok(ts) => {
                        let me = s.state().me.clone();
                        let mut m = json!({"user":me,"ts":ts,"thread_ts":if thread.is_empty() { Value::Null } else { json!(thread) },"text":words});
                        if also {
                            m["subtype"] = json!("thread_broadcast");
                        }
                        // The owner's own words. Marked as sent from here, so they are written down now.
                        if let Err(e) = self.slack_own(chat, &m).await { note(format!("đã gửi Slack nhưng chưa ghi lại được: {}", brief(&e))); }
                        m["client_msg_id"] = json!(mark);
                        let mut one = s.state().slim(&m);
                        one["by"] = json!("me");
                        json!({"m":one})
                    }
                    Err(e) if e.is::<Pressed>() => json!({"no":"mất nối giữa chừng, tin CÓ THỂ đã gửi rồi, bạn xem lại trước khi gửi lần nữa","maybe":true}),
                    Err(e) => {
                        // It surely did not go: the same id may try again.
                        let _ = self.db().unsee("slack-post", id);
                        json!({"no":e.to_string()})
                    }
                }
            }
            // Several files as one message, as Slack does: each staged on its own, two at a time, then shared together.
            // A file staged before with "stage" comes by its id.
            "upload" => {
                let id = text(v, "id");
                if !id.is_empty() && (id.len() < 16 || id.len() > 100 || !self.db().first_seen("slack-post", id)?) {
                    bail!("tin này đã được nhận rồi, bạn xem trong Slack");
                }
                let got = self.slack_upload(chat, thread, v).await;
                match got {
                    // Their ids, so that the page knows its message when Slack tells of it.
                    Ok(ids) => json!({"ok":true,"ids":ids}),
                    Err(e) if e.is::<Pressed>() => json!({"no":"mất nối giữa chừng, file CÓ THỂ đã gửi rồi, bạn xem lại trước khi gửi lần nữa","maybe":true}),
                    Err(e) => {
                        if !id.is_empty() { let _ = self.db().unsee("slack-post", id); }
                        json!({"no":e.to_string()})
                    }
                }
            }
            "stage" => {
                let data = STANDARD.decode(text(v, "data")).context("file hỏng")?;
                if data.len() > FILE {
                    bail!(too_big(FILE));
                }
                let id = s.stage(&clean_name(text(v, "name")), data).await?;
                s.state().staged.insert(id.clone(), Instant::now());
                json!({"id":id})
            }
            // Everything that comes from this chat is the assistant's, from beginning to end.
            "full" => {
                let (title, ..) = self.slack_as_heard(chat, &json!({"ts":"1.0"}))?;
                if title.trim().is_empty() {
                    bail!("tôi không thấy chat này");
                }
                let on = v["on"] == true;
                self.db().set_fullchat(&title, on)?;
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
            "file" => { let (kind, data) = s.fetch(text(v, "url")).await?; json!({"type":kind,"data":STANDARD.encode(data)}) }
            "faces" => {
                let want: Vec<(String, String)> = { let x = s.state(); v["users"].as_array().into_iter().flatten().filter_map(|u| u.as_str()).take(40).filter_map(|u| Some((u.to_string(), x.people.get(u)?.face.clone()))).filter(|x| !x.1.is_empty()).collect() };
                let all = futures::stream::iter(want).map(|(u, url)| async move {
                    let kept = s.state().faces.get(&u).cloned();
                    if let Some(x) = kept { return (u, x); }
                    let x = s.file(&url).await.map_or(String::new(), |(kind, data)| if kind.starts_with("image/") { format!("data:{kind};base64,{}", STANDARD.encode(data)) } else { String::new() });
                    // A picture that did not come is asked for again another time.
                    if !x.is_empty() { s.state().faces.insert(u.clone(), x.clone()); }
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
            w @ ("huddle_start" | "huddle_join" | "huddle_leave" | "huddle_state" | "huddle_decline") => self.huddle_ask(w, v).await?,
            what => self.slack_more(what, v).await?,
        })
    }
}

type Line = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Slack {
    async fn socket(&self, c: &Creds) -> Result<Line> {
        let w = Way::Direct(c.clone());
        let v = match self.ask(&w, "client.getWebSocketURL", &[]).await {
            Ok(v) => v,
            Err(e) if e.is::<Refused>() && !e.downcast_ref::<Refused>().is_some_and(|r| GONE.contains(&r.0.as_str())) => self.ask(&w, "rtm.connect", &[]).await?,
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
}

// ---- files that come later, the cache, and several files in one message ----

/// Where Slack says a file was shared: chat, message, thread.
fn shares(f: &Value) -> Vec<(String, String, String)> {
    let mut out = vec![];
    for kind in ["public", "private"] {
        for (chat, list) in f["shares"][kind].as_object().into_iter().flatten() {
            for x in list.as_array().into_iter().flatten() {
                out.push((chat.clone(), text(x, "ts").to_string(), text(x, "thread_ts").to_string()));
            }
        }
    }
    out.retain(|x| stamp(&x.1));
    out
}

impl App {
    /// A message that is there already, shown again as it is now, like an edit.
    fn slack_again(&self, chat: &str, raw: &Value) {
        let mut m = self.slack.state().slim(raw);
        self.slack_sign(chat, raw, &mut m);
        m["old"] = json!(true);
        self.slack.tell(json!({"type":"msg","chat":chat,"m":m}));
        self.web.ring();
    }

    /// Files that Slack had not prepared when it told of their message are asked for once more, a few times, each once.
    pub(crate) fn slack_files_later(self: &Arc<Self>, chat: &str, list: &[Value]) {
        for m in list.iter().take(60) {
            let ids: Vec<String> = m["files"].as_array().into_iter().flatten().filter(|f| waits(f)).map(|f| text(f, "id").to_string()).filter(|id| !id.is_empty()).collect();
            if ids.is_empty() {
                continue;
            }
            let ids: Vec<String> = {
                let mut x = self.slack.state();
                if x.waiting.len() > 5000 {
                    x.waiting.clear();
                }
                ids.into_iter().filter(|id| x.waiting.insert(id.clone())).collect()
            };
            if ids.is_empty() {
                continue;
            }
            let (app, chat, ts, first) = (self.clone(), chat.to_string(), text(m, "ts").to_string(), m.clone());
            tokio::spawn(async move { app.slack_files_wait(&chat, &ts, first, ids).await });
        }
    }

    /// After 1, 2, 4, 8 and 15 seconds, until Slack has them. A message that changed is shown again.
    async fn slack_files_wait(&self, chat: &str, ts: &str, first: Value, mut ids: Vec<String>) {
        let s = &self.slack;
        for secs in [1, 2, 4, 8, 15] {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            let mut got = vec![];
            for id in &ids {
                if let Ok(r) = s.call("files.info", &[("file", id.as_str())]).await && r["file"]["id"] == id.as_str() {
                    got.push(r["file"].clone());
                }
            }
            if got.is_empty() {
                continue;
            }
            let mut m = s.cache.find(chat, ts).unwrap_or_else(|| first.clone());
            let before = s.state().slim(&m)["files"].clone();
            for f in &got {
                if let Some(one) = m["files"].as_array_mut().and_then(|l| l.iter_mut().find(|x| x["id"] == f["id"])) {
                    *one = f.clone();
                }
            }
            if s.state().slim(&m)["files"] != before {
                s.cache.changed(chat, &m);
                self.slack_again(chat, &m);
            }
            ids.retain(|id| !got.iter().any(|f| f["id"] == id.as_str() && !waits(f)));
            if ids.is_empty() {
                break;
            }
        }
    }

    /// Slack says a file changed or was shared. The kept messages that carry it are shown again with it; for a change,
    /// also the places where it was shared, read from Slack.
    async fn slack_file_news(self: &Arc<Self>, id: &str, look: bool) {
        let s = &self.slack;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return;
        }
        let Ok(r) = s.call("files.info", &[("file", id)]).await else { return };
        let f = &r["file"];
        if f["id"] != id {
            return;
        }
        let mut hits = s.cache.file(f);
        if hits.is_empty() && look {
            for (chat, ts, thread) in shares(f).into_iter().take(3) {
                let Ok(mut m) = s.message(&chat, &ts, &thread).await else { continue };
                if let Some(one) = m["files"].as_array_mut().and_then(|l| l.iter_mut().find(|x| x["id"] == id)) {
                    *one = f.clone();
                }
                hits.push((chat, m));
            }
        }
        for (chat, m) in hits {
            self.slack_again(&chat, &m);
        }
    }

    /// A chat or thread as it was kept, for the page to show while it asks Slack again.
    fn slack_kept(&self, v: &Value) -> Option<Value> {
        let s = &self.slack;
        let (chat, ts) = (text(v, "chat"), text(v, "ts"));
        let list = |raw: &[Value]| -> Vec<Value> {
            raw.iter().map(|m| {
                let mut one = s.state().slim(m);
                self.slack_sign(chat, m, &mut one);
                one
            }).collect()
        };
        if text(v, "what") == "thread" {
            let raw = s.cache.thread(chat, ts)?;
            return Some(json!({"items":list(&raw),"cached":true}));
        }
        let (raw, more) = s.cache.chat(chat)?;
        let names = self.db().chat_of(chat).ok().flatten();
        Some(json!({"items":list(&raw),"more":more,"cached":true,"names":names}))
    }

    /// The side bar. Kept on the disk while Slack is there; given from there while it is still coming, marked "cached".
    async fn slack_home(&self) -> Value {
        let s = &self.slack;
        if s.on() {
            s.fresh().await;
        }
        let coming = s.pipe.coming();
        let (mut h, on, due, seq, busy) = {
            let x = s.state();
            // Still opening, or reading the chats: not the same as signed out.
            let busy = !x.on && coming && (x.why.is_empty() || x.why == crate::line::AWAY);
            (x.home(), x.on, x.home_kept.is_none_or(|t| t.elapsed() > Duration::from_secs(60)), x.seq, busy)
        };
        h["busy"] = json!(busy);
        if on {
            if due {
                s.state().home_kept = Some(Instant::now());
                s.cache.set_home(&h);
            }
            return h;
        }
        let Some(mut old) = s.cache.home().filter(|_| busy) else { return h };
        {
            // Names for the kept messages until Slack gives them.
            let mut x = s.state();
            if x.people.is_empty() {
                for p in old["people"].as_array().into_iter().flatten() {
                    let at = |i: usize| p[i].as_str().unwrap_or("").to_string();
                    if !at(0).is_empty() {
                        x.people.insert(at(0), Person { name: at(1), real: at(2), bot: p[3] == true, gone: p[4] == true, ..Default::default() });
                    }
                }
            }
            if x.me.is_empty() {
                (x.me, x.team_id) = (text(&old, "me").into(), text(&old, "team_id").into());
            }
        }
        for (k, x) in [("on", json!(true)), ("busy", json!(true)), ("cached", json!(true)), ("seq", json!(seq)), ("why", json!(""))] {
            old[k] = x;
        }
        old
    }

    /// One message with one or more files.
    async fn slack_upload(&self, chat: &str, thread: &str, v: &Value) -> Result<Vec<String>> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        enum Part {
            Data(String, Vec<u8>),
            Staged(String, String),
        }
        let s = &self.slack;
        let mut parts = vec![];
        match v["files"].as_array() {
            Some(list) => {
                if list.is_empty() || list.len() > 10 {
                    bail!("mỗi lần gửi từ 1 tới 10 file");
                }
                for f in list {
                    let (name, id) = (clean_name(text(f, "name")), text(f, "id"));
                    if id.is_empty() {
                        let data = STANDARD.decode(text(f, "data")).context("file hỏng")?;
                        if data.len() > FILE {
                            bail!(too_big(FILE));
                        }
                        parts.push(Part::Data(name, data));
                        continue;
                    }
                    let known = s.state().staged.remove(id).is_some_and(|t| t.elapsed() < Duration::from_secs(3600));
                    if !known {
                        bail!("file này chưa tải lên xong, bạn gửi lại nhé");
                    }
                    parts.push(Part::Staged(id.to_string(), name));
                }
            }
            None => {
                let data = STANDARD.decode(text(v, "data")).context("file hỏng")?;
                parts.push(Part::Data(clean_name(text(v, "name")), data));
            }
        }
        let staged: Vec<Result<(String, String)>> = futures::stream::iter(parts).map(|p| async move {
            match p {
                Part::Staged(id, name) => Ok((id, name)),
                Part::Data(name, data) => s.stage(&name, data).await.map(|id| (id, name)),
            }
        }).buffered(2).collect().await;
        let files = staged.into_iter().collect::<Result<Vec<_>>>()?;
        s.share(chat, thread, &files, text(v, "text")).await?;
        Ok(files.into_iter().map(|f| f.0).collect())
    }
}
