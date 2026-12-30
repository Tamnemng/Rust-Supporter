//! Several computers of one owner, signed in to the same Slack, of which exactly one works: the worker. They find
//! each other on the relay under a topic made of the Slack team, the owner's Slack id and the relay. Those ids are not
//! secret, so whatever comes on that topic is a stranger's word: small, checked, and never trusted. Two computers trust
//! each other only after the owner saw the same six digits on both and said so on both. After that they speak under a
//! key of their own pair, and reach each other's pages with the web key and the proof of remote.rs.
//! Which one works is a small record {worker, epoch}: the highest epoch wins, ties by device id. A computer that is not
//! sure of it takes in nothing for the assistant (gate.rs asks `works`), and catches up afterwards what it let pass.
use crate::{
    direct::{self, Direct, Fail},
    flow::App,
    log::{brief, note},
    phone::{Key, Phone},
    remote::{self, Allow, Code},
    sessions::now,
    store::Db,
    web::{DOWN, UP, door},
};
use anyhow::{Result, anyhow, bail};
use ring::{agreement, hkdf, rand::SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};

/// Ways of the messages: on the topic where computers find each other, between two that are paired, and the box of a
/// pairing.
const HI: &str = "twins-hi";
const WAY: &str = "twins";
const BOX: &str = "twins-ok";
/// A computer that read no record for this long is not sure any more.
pub const OFFLINE: i64 = 10 * 60_000;
/// Taking the work without the old worker's yes starts this much later, so that the old one has surely stopped.
pub const FORCE_WAIT: i64 = 11 * 60_000;
/// A pairing that is not finished in this time ends.
pub const PAIR_TIME: i64 = 5 * 60_000;
/// Told again after this long even when nothing changed, because the relay forgets after 12 hours.
const AGAIN: i64 = 6 * 3_600_000;
const MOST_STRANGERS: usize = 8;
const MOST_MESSAGE: usize = 4096;
const MOST_PEERS: usize = 8;
/// Feed numbers of the worker shown on another computer: the epoch above, the worker's own number below.
const SPAN: i64 = 1 << 32;
/// How long a page's question for news is held here while the worker cannot be reached. The page gives up at 45 s.
const HOLD: Duration = Duration::from_secs(8);

fn ms() -> i64 {
    now() as i64
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A device id: 32 small hex digits.
fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// A name a person gave a computer, as it may be shown: one line, short, no control characters.
pub fn clean_name(s: &str) -> String {
    let one: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    one.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect()
}

fn clean_version(s: &str) -> Option<String> {
    (!s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit() || c == b'.')).then(|| s.to_string())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- what is kept ----

/// A paired computer. `code` is its web key and relay as remote::Code writes them, `pair` the key of the two.
/// No Debug, so that it cannot slip into a log.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub code: String,
    pub pair: String,
    /// When its code was last changed, by its own clock, and since when it is paired, by this one.
    #[serde(default)]
    pub code_at: i64,
    #[serde(default)]
    pub since: i64,
}

/// What lies in the Credential Manager under "twins". Nothing of it goes to a log or the page.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Kept {
    pub peers: Vec<Peer>,
}

/// Who works. `from` is when a worker that took over without the old one's yes may begin.
#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq, Eq)]
pub struct Rec {
    pub w: String,
    pub e: u64,
    #[serde(default)]
    pub from: i64,
}

impl Rec {
    pub fn beats(&self, o: &Rec) -> bool {
        (self.e, &self.w) > (o.e, &o.w)
    }
}

pub fn rec(db: &Db) -> Option<Rec> {
    serde_json::from_str(&db.meta("twin_rec").ok()??).ok()
}

fn put_rec(db: &Db, r: &Rec) -> Result<()> {
    db.set_meta("twin_rec", &serde_json::to_string(r)?)
}

/// Whether this computer takes in work for the assistant. Without other computers it always does. With them, only
/// until it last read the record plus ten minutes: a computer that slept stops by itself before it wakes up wrong.
pub fn works(db: &Db) -> bool {
    let on = db.meta("twin_works").ok().flatten().as_deref() != Some("0");
    on && until(db).is_none_or(|u| ms() < u)
}

fn until(db: &Db) -> Option<i64> {
    db.meta("twin_until").ok()??.parse().ok()
}

/// Every chat that moved after `at`, from `at` on: for when nobody knows exactly where work stopped.
fn after_marks(db: &Db, at: i64) -> Result<Map<String, Value>> {
    let stamp = format!("{}.000000", at / 1000);
    Ok(marks(db)?.into_iter().filter(|(_, t)| t.as_str().is_some_and(|t| crate::slack::later(t, &stamp))).map(|(c, _)| (c, json!(stamp))).collect())
}

/// Where this computer stopped working, to catch up from when it begins again.
fn stopped_at(db: &Db) -> Result<()> {
    if kept_marks(db).is_some() {
        return Ok(());
    }
    match until(db).filter(|u| ms() >= *u) {
        Some(u) => db.set_meta("twin_after", &u.to_string()),
        None => db.set_meta("twin_marks", &Value::Object(marks(db)?).to_string()),
    }
}

fn forget_stop(db: &Db) -> Result<()> {
    db.set_meta("twin_marks", "")?;
    db.set_meta("twin_after", "")
}

/// Where Slack stood in each chat: the newest message seen there.
fn marks(db: &Db) -> Result<Map<String, Value>> {
    let mut s = db.0.prepare("SELECT substr(k,7),v FROM meta WHERE substr(k,1,6)='slack:'")?;
    let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().filter(|(c, t)| !c.is_empty() && c.bytes().all(|b| b.is_ascii_alphanumeric()) && t.contains('.') && t.len() <= 20).map(|(c, t)| (c, json!(t))).collect())
}

fn kept_marks(db: &Db) -> Option<Map<String, Value>> {
    let text = db.meta("twin_marks").ok()??;
    serde_json::from_str::<Value>(&text).ok()?.as_object().cloned()
}

type Read = Box<dyn Fn() -> Option<String> + Send + Sync>;
type Write = Box<dyn Fn(Option<&str>) -> Result<()> + Send + Sync>;
/// For each chat the time of a message in it.
type Marks = Map<String, Value>;

/// Kept secrets, in Windows' store for real and in memory for tests.
pub struct Vault {
    pub read: Read,
    pub write: Write,
}

fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("deskdive-assistant", "twins")?)
}

impl Vault {
    pub fn windows() -> Self {
        Self {
            read: Box::new(|| entry().ok()?.get_password().ok()),
            write: Box::new(|v| {
                match v {
                    Some(v) => entry()?.set_password(v)?,
                    None => match entry()?.delete_credential() {
                        Ok(()) | Err(keyring::Error::NoEntry) => {}
                        Err(e) => return Err(e.into()),
                    },
                }
                Ok(())
            }),
        }
    }

    /// In memory, for tests. The same `keep` again is the same store after a restart.
    #[cfg(test)]
    pub fn memory(keep: Arc<Mutex<Option<String>>>) -> Self {
        let one = keep.clone();
        Self { read: Box::new(move || lock(&one).clone()), write: Box::new(move |v| { *lock(&keep) = v.map(str::to_string); Ok(()) }) }
    }
}

pub struct Setup {
    pub vault: Vault,
    pub allow: Allow,
    /// The name this computer has until the owner gives it another.
    pub name: String,
}

impl Setup {
    pub fn real() -> Self {
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        Self { vault: Vault::windows(), allow: remote::REAL, name: if name.trim().is_empty() { "Máy tính".into() } else { name } }
    }
}

// ---- what is known while running ----

struct Stranger {
    name: String,
    v: String,
    c: String,
    at: i64,
}

#[derive(Default)]
struct Attempt {
    peer: String,
    name: String,
    /// The other's commitment, as it was before anything of this computer's key was out.
    c: String,
    mine: [u8; 32],
    theirs: Option<[u8; 32]>,
    pair: Option<[u8; 32]>,
    digits: String,
    began: i64,
    pressed: bool,
    /// The other's box, opened, waiting for the owner here.
    got: Option<Value>,
    /// What went out in this computer's box: its record and whether its assistant was ready.
    sent: Option<Value>,
}

#[derive(Default, Clone)]
struct Live {
    home: Option<String>,
    tried: i64,
    pinged: i64,
    seen: i64,
    lost: i64,
    ms: Option<u64>,
    v: String,
    /// How the last answer came: "direct", "relay" or "cloud".
    way: &'static str,
    /// Why it was not found, for the page.
    why: String,
}

#[derive(Default)]
struct Inner {
    kept: Kept,
    me: String,
    name: String,
    key: Option<(agreement::EphemeralPrivateKey, [u8; 32])>,
    told: Option<(i64, String)>,
    strangers: HashMap<String, Stranger>,
    attempt: Option<Attempt>,
    heard: HashSet<[u8; 16]>,
    since: String,
    topics: String,
    live: HashMap<String, Live>,
    polled: i64,
    sure: i64,
    round: bool,
    reposted: i64,
    claude: Value,
    looking: i64,
    word: String,
}

pub struct Twins {
    app: Weak<App>,
    vault: Vault,
    allow: Allow,
    http: reqwest::Client,
    finding: tokio::sync::Mutex<()>,
    direct: Arc<Direct>,
    inner: Mutex<Inner>,
}

type Registry = Mutex<Vec<(Weak<App>, Arc<Twins>)>>;
/// One for each App. The weak link keeps its place in memory, so no other App can come to stand there.
static ALL: LazyLock<Registry> = LazyLock::new(Default::default);

pub fn of(app: &App) -> Option<Arc<Twins>> {
    let all = lock(&ALL);
    all.iter().find(|(w, _)| std::ptr::eq(w.as_ptr(), app) && w.strong_count() > 0).map(|x| x.1.clone())
}

fn both(app: &App) -> Option<(Arc<App>, Arc<Twins>)> {
    let t = of(app)?;
    Some((t.app.upgrade()?, t))
}

pub fn commit(pk: &[u8; 32], id: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"rsp-twins-commit");
    h.update(pk);
    h.update(id.as_bytes());
    hex(&h.finalize())
}

/// The two keys and ids in one order, the same on both computers.
fn transcript(a: (&str, &[u8; 32]), b: (&str, &[u8; 32])) -> Vec<u8> {
    let (lo, hi) = if a.0 < b.0 { (a, b) } else { (b, a) };
    [lo.0.as_bytes(), lo.1.as_slice(), hi.0.as_bytes(), hi.1.as_slice()].concat()
}

pub fn digits(a: (&str, &[u8; 32]), b: (&str, &[u8; 32])) -> String {
    let mut h = Sha256::new();
    h.update(b"rsp-twins-digits");
    h.update(transcript(a, b));
    let d = h.finalize();
    format!("{:06}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000)
}

fn new_key() -> Result<(agreement::EphemeralPrivateKey, [u8; 32])> {
    let private = agreement::EphemeralPrivateKey::generate(&agreement::X25519, &SystemRandom::new()).map_err(|_| anyhow!("không tạo được khoá"))?;
    let public = private.compute_public_key().map_err(|_| anyhow!("không tạo được khoá"))?;
    let pk: [u8; 32] = public.as_ref().try_into().map_err(|_| anyhow!("khoá sai độ dài"))?;
    Ok((private, pk))
}

/// The key of a pair: X25519, then HKDF over both keys and ids.
fn agree(private: agreement::EphemeralPrivateKey, theirs: &[u8; 32], salt: &[u8]) -> Result<[u8; 32]> {
    let peer = agreement::UnparsedPublicKey::new(&agreement::X25519, theirs);
    agreement::agree_ephemeral(private, &peer, |shared| {
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(shared);
        let info: [&[u8]; 1] = [b"rsp-twins-pair"];
        let okm = prk.expand(&info, hkdf::HKDF_SHA256).map_err(|_| anyhow!("không tạo được khoá chung"))?;
        let mut out = [0; 32];
        okm.fill(&mut out).map_err(|_| anyhow!("không tạo được khoá chung"))?;
        Ok(out)
    })
    .map_err(|_| anyhow!("khoá của máy kia không dùng được"))?
}

/// The topic key where computers of this Slack account find each other. Not a secret.
pub fn hello(app: &App) -> Option<Key> {
    let (team, me) = {
        let s = app.slack.state();
        (s.team_id.clone(), s.me.clone())
    };
    if team.is_empty() || me.is_empty() {
        return None;
    }
    let mut h = Sha256::new();
    h.update(format!("rsp-twins|{team}|{me}|{}", app.phone.relay));
    Some(Key(h.finalize().into()))
}


// ---- starting ----

/// Before Slack starts: a computer that has others is not sure who works until it read the record again.
pub fn start(app: &Arc<App>, s: Setup) -> Result<Arc<Twins>> {
    let kept: Kept = (s.vault.read)().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let (me, name) = {
        let db = app.db();
        let me = match db.meta("twin_id")?.filter(|x| is_id(x)) {
            Some(x) => x,
            None => {
                let id = hex(&Key::generate().0[..16]);
                db.set_meta("twin_id", &id)?;
                id
            }
        };
        let name = db.meta("twin_name")?.map(|x| clean_name(&x)).filter(|x| !x.is_empty()).unwrap_or_else(|| clean_name(&s.name));
        db.whole(|| {
            if kept.peers.is_empty() && !db.on("twin_left")? {
                db.set_meta("twin_until", "")?;
                return db.set_meta("twin_works", "1");
            }
            // What comes until the record was read is caught up then, when this computer still works.
            let was = db.meta("twin_works")?.as_deref() != Some("0");
            if was && rec(&db).is_some_and(|r| r.w == me) {
                stopped_at(&db)?;
            }
            db.set_meta("twin_works", "0")
        })?;
        (me, name)
    };
    let t = Arc::new(Twins {
        app: Arc::downgrade(app),
        vault: s.vault,
        allow: s.allow,
        http: reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none()).build()?,
        finding: Default::default(),
        direct: Arc::new(Direct::new(s.allow.direct)),
        inner: Mutex::new(Inner { kept, me, name, since: "12h".into(), ..Default::default() }),
    });
    let mut all = lock(&ALL);
    // Started again, as a test does for a restart: the new one counts.
    all.retain(|(w, _)| w.strong_count() > 0 && !std::ptr::eq(w.as_ptr(), Arc::as_ptr(app)));
    all.push((Arc::downgrade(app), t.clone()));
    Ok(t)
}

/// Looks every few seconds; asks the relay every minute, or every five seconds while something is going on.
pub async fn run(app: Arc<App>) -> Result<()> {
    loop {
        if let Err(e) = tick(&app, false).await {
            note(format!("máy của bạn: {}", brief(&e)));
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

impl Twins {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    fn save(&self, kept: &Kept) -> Result<()> {
        // A computer that was let go is cut off at once on the direct way.
        self.direct.gate(&ids(kept, self.allow));
        (self.vault.write)(Some(&serde_json::to_string(kept)?))
    }

    fn peer(&self, id: &str) -> Option<Peer> {
        self.inner().kept.peers.iter().find(|p| p.id == id).cloned()
    }

    fn name_of(&self, id: &str) -> String {
        let i = self.inner();
        if id == i.me { i.name.clone() } else { i.kept.peers.iter().find(|p| p.id == id).map_or_else(|| "máy khác".into(), |p| p.name.clone()) }
    }

    /// The proven address of a paired computer. Looked up again after it failed, at most twice a minute.
    async fn reach(&self, id: &str) -> Result<(Key, String)> {
        let p = self.peer(id).ok_or_else(|| anyhow!(Gone("máy này không còn trong nhóm".into())))?;
        let code = Code::parse(&p.code, self.allow)?;
        let known = || self.inner().live.get(id).map_or((None, 0), |l| (l.home.clone(), l.tried));
        if let (Some(h), _) = known() {
            return Ok((code.key, h));
        }
        // One look at a time: the others wait for its answer.
        let _one = self.finding.lock().await;
        let (home, tried) = known();
        if let Some(h) = home {
            return Ok((code.key, h));
        }
        if ms() - tried < 30_000 {
            let why = self.inner().live.get(id).map(|l| l.why.clone()).filter(|w| !w.is_empty());
            bail!(Gone(why.unwrap_or_else(|| format!("chưa tìm thấy máy {}", p.name))));
        }
        self.inner().live.entry(id.into()).or_default().tried = ms();
        let got = remote::reach(&code, self.allow).await;
        let mut i = self.inner();
        let l = i.live.entry(id.into()).or_default();
        let h = match got {
            Ok(h) => h,
            Err(e) => {
                l.why = e.to_string();
                bail!(Gone(l.why.clone()));
            }
        };
        (l.home, l.why) = (Some(h.clone()), String::new());
        Ok((code.key, h))
    }

    /// One sealed question to a paired computer's page. Never sent twice: the tunnel is tried only when the direct
    /// way surely did not get there.
    async fn ask(&self, id: &str, what: &str, v: &Value, wait: Duration) -> Result<Value> {
        let began = Instant::now();
        let p = self.peer(id).ok_or_else(|| anyhow!(Gone("máy này không còn trong nhóm".into())))?;
        let code = Code::parse(&p.code, self.allow)?;
        let body = code.key.lock(&format!("{UP}/{what}"), v)?;
        let path = format!("/{}/{what}", door(&code.key));
        match self.direct.post(id, direct::id_of(&code.key), &path, body, wait).await {
            Ok((status, got, way)) => {
                let r = reply(&code.key, what, status, &got);
                if r.is_ok() {
                    self.inner().live.entry(id.into()).or_default().way = way;
                }
                return r;
            }
            Err(Fail::After(e)) => return Err(e),
            Err(Fail::Before) => {}
        }
        let (key, home) = self.reach(id).await?;
        let r = call(&self.http, &home, &key, what, v, wait.saturating_sub(began.elapsed())).await;
        if r.is_ok() {
            self.inner().live.entry(id.into()).or_default().way = "cloud";
        }
        if r.as_ref().is_err_and(|e| e.downcast_ref::<Gone>().is_some())
            && let Some(l) = self.inner().live.get_mut(id)
        {
            l.home = None;
        }
        r
    }
}

/// The direct-way identity of each paired computer, from its code.
fn ids(kept: &Kept, allow: Allow) -> Vec<(String, iroh::EndpointId)> {
    kept.peers.iter().filter_map(|p| Some((p.id.clone(), direct::id_of(&Code::parse(&p.code, allow).ok()?.key)))).collect()
}

/// Keeps the direct way in step with the paired computers and the web key.
pub async fn keep_direct(app: &Arc<App>) {
    let Some(t) = of(app) else { return };
    let peers = ids(&t.inner().kept, t.allow);
    t.direct.keep(app, &peers).await;
}

#[cfg(test)]
pub fn direct_of(app: &App) -> Option<Arc<Direct>> {
    of(app).map(|t| t.direct.clone())
}

// ---- the relay and the other pages ----

/// It did not get there: no address, or one that is gone. A second try is safe.
#[derive(Debug)]
pub struct Gone(pub String);

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Gone {}

/// Something to hand the relay once the locks are let go.
struct Post {
    key: Key,
    way: &'static str,
    body: String,
}

fn sealed(i: &Inner, p: &Peer, mut v: Value) -> Option<Post> {
    let key = Key::parse(&p.pair).ok()?;
    v["from"] = json!(i.me);
    v["at"] = json!(ms());
    let body = key.lock(WAY, &v).ok()?;
    // ntfy makes a file of anything longer.
    (body.len() <= 3900).then_some(Post { key, way: WAY, body })
}

/// The record to every paired computer, with the marks of a handover when they fit.
fn rec_posts(i: &Inner, r: &Rec, marks: Option<&Value>) -> Vec<Post> {
    i.kept.peers.iter().filter_map(|p| {
        let plain = json!({"t":"rec","rec":r});
        match marks {
            Some(m) => sealed(i, p, json!({"t":"rec","rec":r,"marks":m})).or_else(|| sealed(i, p, plain)),
            None => sealed(i, p, plain),
        }
    }).collect()
}

async fn post(app: &App, p: Post) -> Result<()> {
    let one = Phone { http: app.phone.http.clone(), relay: app.phone.relay.clone(), key: p.key, used: Default::default() };
    let r = one.post(p.way, &p.body).await;
    // The same relay and the same daily limit as the phone's messages.
    app.phone.used.fetch_add(one.used.load(Relaxed), Relaxed);
    r
}

async fn post_all(app: &App, posts: Vec<Post>) -> bool {
    let mut ok = true;
    for p in posts {
        if let Err(e) = post(app, p).await {
            note(format!("máy của bạn, chưa gửi được qua máy trung chuyển: {}", brief(&e)));
            ok = false;
        }
    }
    ok
}

/// Reads up to `most` bytes, because the other end is not trusted yet.
async fn read(mut r: reqwest::Response, most: usize) -> Result<Vec<u8>> {
    let mut out = vec![];
    while let Some(c) = r.chunk().await.map_err(|e| e.without_url())? {
        out.extend_from_slice(&c);
        if out.len() > most {
            bail!("trả lời quá dài");
        }
    }
    Ok(out)
}

/// (topic, relay id, message) of what the relay holds on these topics after `since`.
async fn poll(app: &App, topics: &[String], since: &str) -> Result<Vec<(String, String, String)>> {
    let url = format!("{}/{}/json", app.phone.relay, topics.join(","));
    let r = app.phone.http.get(url).query(&[("poll", "1"), ("since", since)]).timeout(Duration::from_secs(30)).send().await;
    let r = r.and_then(|r| r.error_for_status()).map_err(|e| anyhow!("không hỏi được máy trung chuyển: {}", e.without_url()))?;
    let body = read(r, 4_000_000).await?;
    Ok(body.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(|v| v["event"] == "message")
        .map(|v| (v["topic"].as_str().unwrap_or("").to_string(), v["id"].as_str().unwrap_or("").to_string(), v["message"].as_str().unwrap_or("").to_string()))
        .collect())
}

async fn call(http: &reqwest::Client, home: &str, key: &Key, what: &str, v: &Value, wait: Duration) -> Result<Value> {
    let body = key.lock(&format!("{UP}/{what}"), v)?;
    let r = http.post(format!("{home}/{}/{what}", door(key))).body(body).timeout(wait).send().await;
    let r = match r {
        Ok(r) => r,
        Err(e) if e.is_connect() => bail!(Gone("không nối được".into())),
        Err(e) if e.is_timeout() => bail!("trả lời chậm quá"),
        Err(_) => bail!("mất nối giữa chừng"),
    };
    let status = r.status().as_u16();
    let got = if r.status().is_success() { read(r, 16_000_000).await? } else { vec![] };
    reply(key, what, status, &got)
}

/// The other page's answer, by either way. 403, 404 and 530: the page is not there or the key is not the one any more,
/// so nothing was done there.
fn reply(key: &Key, what: &str, status: u16, body: &[u8]) -> Result<Value> {
    if matches!(status, 403 | 404 | 530) {
        bail!(Gone("địa chỉ cũ không còn dùng được".into()));
    }
    if !(200..300).contains(&status) {
        bail!("báo lỗi {status}");
    }
    let text = std::str::from_utf8(body).map_err(|_| anyhow!("trả lời không đọc được"))?;
    key.unlock(&format!("{DOWN}/{what}"), text)
}

// ---- the record ----

/// Takes a record that beats the one kept. A handover brings the old worker's marks, from where this one catches up.
fn adopt(app: &App, i: &Inner, r: &Rec, handed: Option<&Value>) -> Result<bool> {
    if r.w != i.me && !i.kept.peers.iter().any(|p| p.id == r.w) {
        return Ok(false);
    }
    let changed = {
        let db = app.db();
        db.whole(|| {
            if rec(&db).is_some_and(|c| !r.beats(&c)) {
                return Ok(false);
            }
            put_rec(&db, r)?;
            forget_stop(&db)?;
            match handed.and_then(Value::as_object) {
                // What this computer let pass while another worked is that one's business.
                _ if r.w != i.me => {}
                Some(m) if r.from == 0 => db.set_meta("twin_marks", &Value::Object(m.clone()).to_string())?,
                // Taken without the old one's yes: from the moment the old one has surely stopped, so nothing twice.
                _ if r.from > 0 => db.set_meta("twin_after", &(r.from - FORCE_WAIT + OFFLINE).to_string())?,
                _ => {}
            }
            Ok(true)
        })?
    };
    if changed {
        note(format!("máy làm việc: {} (lần {})", if r.w == i.me { "máy này" } else { "máy khác" }, r.e));
        app.web.ring();
    }
    Ok(changed)
}

/// Writes down whether this computer works now. Returns where to catch up from and to, when it begins again.
pub fn settle(app: &App, at: i64) -> Result<Option<(Marks, Marks)>> {
    let Some(t) = of(app) else { return Ok(None) };
    let i = t.inner();
    let db = app.db();
    let left = db.on("twin_left")?;
    let r = rec(&db);
    let mine = r.as_ref().is_some_and(|r| r.w == i.me);
    let alone = i.kept.peers.is_empty();
    let sure = i.round && i.sure > 0 && at - i.sure < OFFLINE;
    let want = !left && (alone || (mine && sure && r.as_ref().is_some_and(|r| at >= r.from)));
    let (changed, out) = db.whole(|| {
        let mut on = db.meta("twin_works")?.as_deref() != Some("0");
        if on && until(&db).is_some_and(|u| at >= u) {
            // It stopped by itself when it could not be sure any more.
            on = false;
            db.set_meta("twin_works", "0")?;
            if mine && !left {
                stopped_at(&db)?;
            }
        }
        let deadline = if want && !alone { (i.sure + OFFLINE).to_string() } else { String::new() };
        let kept = db.meta("twin_until")?.unwrap_or_default();
        // Written again only when it moved by a while, not at every look.
        let far = deadline.parse::<i64>().ok().zip(kept.parse::<i64>().ok()).is_none_or(|(a, b)| (a - b).abs() >= 30_000);
        if deadline != kept && far {
            db.set_meta("twin_until", &deadline)?;
        }
        if on == want {
            return Ok((false, None));
        }
        db.set_meta("twin_works", if want { "1" } else { "0" })?;
        if !want {
            if !mine || left {
                forget_stop(&db)?;
            } else {
                stopped_at(&db)?;
            }
            return Ok((true, None));
        }
        let after = db.meta("twin_after")?.and_then(|x| x.parse::<i64>().ok());
        let from = match kept_marks(&db) {
            Some(m) => Some(m),
            None => after.map(|a| after_marks(&db, a)).transpose()?,
        };
        forget_stop(&db)?;
        Ok((true, from.map(|m| marks(&db).map(|to| (m, to))).transpose()?))
    })?;
    drop(db);
    drop(i);
    if changed {
        note(if want { "máy này nhận việc của trợ lý" } else { "máy này tạm không nhận việc của trợ lý" });
        app.web.ring();
    }
    Ok(out)
}

/// Gives the assistant what came after `from` and up to `to` in each chat, as if it came just now. `to` was written
/// down when this computer began, so what came later is the live line's, and nothing is taken by both.
pub async fn catch_up(app: &Arc<App>, from: Map<String, Value>, to: Map<String, Value>, at: i64) -> Result<usize> {
    // A message on its way through the gate as it opened gets there first.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let mut n = 0;
    for (chat, m) in from {
        let (Some(m), Some(u)) = (m.as_str(), to.get(&chat).and_then(Value::as_str)) else { continue };
        let secs = |t: &str| t.split('.').next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        if !crate::slack::later(u, m) || secs(m) < at / 1000 - 43_200 {
            continue;
        }
        let r = app.slack.call("conversations.history", &[("channel", chat.as_str()), ("oldest", m), ("latest", u), ("inclusive", "true"), ("limit", "50")]).await?;
        for msg in r["messages"].as_array().into_iter().flatten().rev() {
            let ts = msg["ts"].as_str().unwrap_or("");
            if !crate::slack::later(ts, m) || crate::slack::later(ts, u) {
                continue;
            }
            // Seen here while another computer was meant to work: not taken in, so not done.
            app.db().unsee("slack", &format!("{chat}:{ts}"))?;
            match app.slack_heard(&chat, msg).await {
                Ok(()) => n += 1,
                Err(e) => note(format!("máy của bạn, tin bỏ lỡ: {}", brief(&e))),
            }
        }
    }
    Ok(n)
}

// ---- what comes over the relay ----

fn hi_of(v: &Value, at: i64) -> Option<(String, Stranger)> {
    let id = v["id"].as_str().filter(|x| is_id(x))?.to_string();
    let name = clean_name(v["name"].as_str()?);
    let ver = clean_version(v["v"].as_str()?)?;
    let c = v["c"].as_str().filter(|c| unhex32(c).is_some())?.to_string();
    let when = v["at"].as_i64()?;
    (!name.is_empty() && at - when < 13 * 3_600_000 && when - at < 600_000).then_some((id, Stranger { name, v: ver, c, at: when }))
}

/// Ends a pairing. Its key was out, so a new one is made and told.
fn end(i: &mut Inner, word: &str) {
    i.attempt = None;
    i.key = None;
    i.word = word.into();
}

/// Both keys are known: the key of the two and the digits.
fn agree_now(i: &mut Inner) -> Result<()> {
    let me = i.me.clone();
    let Some(a) = i.attempt.as_mut() else { return Ok(()) };
    let Some(theirs) = a.theirs else { return Ok(()) };
    let Some((private, pk)) = i.key.take() else { bail!("khoá đã dùng rồi") };
    if pk != a.mine {
        bail!("khoá đã đổi giữa chừng");
    }
    let salt = transcript((me.as_str(), &pk), (a.peer.as_str(), &theirs));
    a.pair = Some(agree(private, &theirs, &salt)?);
    a.digits = digits((me.as_str(), &pk), (a.peer.as_str(), &theirs));
    Ok(())
}

fn key_msg(i: &Inner, to: &str, pk: &[u8; 32]) -> String {
    json!({"t":"key","from":i.me,"to":to,"pk":hex(pk),"at":ms()}).to_string()
}

/// Everything here may come from anybody who knows the ids.
fn on_hello(app: &App, t: &Twins, i: &mut Inner, hk: &Key, msg: &str) -> Vec<Post> {
    let at = ms();
    let Ok(v) = serde_json::from_str::<Value>(msg) else { return vec![] };
    let from = v["from"].as_str().unwrap_or("").to_string();
    let to_me = v["to"].as_str() == Some(i.me.as_str());
    match v["t"].as_str() {
        Some("hi") => {
            let Some((id, s)) = hi_of(&v, at) else { return vec![] };
            // A paired computer is known by the key of the two, never by what is said here.
            if id == i.me || i.kept.peers.iter().any(|p| p.id == id) || i.strangers.get(&id).is_some_and(|o| o.at >= s.at) {
                return vec![];
            }
            i.strangers.insert(id, s);
            while i.strangers.len() > MOST_STRANGERS {
                let Some(old) = i.strangers.iter().min_by_key(|x| x.1.at).map(|x| x.0.clone()) else { break };
                i.strangers.remove(&old);
            }
            vec![]
        }
        Some("key") if to_me => {
            let Some(pk) = v["pk"].as_str().and_then(unhex32) else { return vec![] };
            let fresh = (at - v["at"].as_i64().unwrap_or(0)).abs() <= PAIR_TIME;
            let mut out = vec![];
            // Only the key promised before this computer showed its own: the promise kept when the pairing began.
            let ongoing = i.attempt.as_ref().filter(|a| a.peer == from).map(|a| (a.c.clone(), a.theirs.is_some()));
            if let Some((c, had)) = ongoing {
                if had || !fresh || commit(&pk, &from) != c {
                    end(i, "Có tin lạ chen vào nên đã dừng việc nối. Bạn thử lại nhé.");
                    app.web.ring();
                    return vec![];
                }
                if let Some(a) = i.attempt.as_mut() {
                    a.theirs = Some(pk);
                }
            } else {
                if i.attempt.is_some() || i.kept.peers.len() >= MOST_PEERS || !fresh {
                    return vec![];
                }
                let Some(s) = i.strangers.get(&from).filter(|s| commit(&pk, &from) == s.c) else { return vec![] };
                let (name, c) = (s.name.clone(), s.c.clone());
                let Some(mine) = i.key.as_ref().map(|k| k.1) else { return vec![] };
                out.push(Post { key: hk.clone(), way: HI, body: key_msg(i, &from, &mine) });
                i.attempt = Some(Attempt { peer: from, name, c, mine, theirs: Some(pk), began: at, ..Default::default() });
            }
            if let Err(e) = agree_now(i) {
                end(i, &format!("Chưa nối được: {e}"));
                return vec![];
            }
            app.web.ring();
            out
        }
        Some("ok") if to_me => {
            let Some(a) = i.attempt.as_mut().filter(|a| a.peer == from) else { return vec![] };
            let Some(pair) = a.pair else { return vec![] };
            let Ok(got) = Key(pair).unlock(BOX, v["box"].as_str().unwrap_or("")) else { return vec![] };
            if got["from"] != json!(from) || got["to"] != json!(i.me) {
                return vec![];
            }
            if a.got.is_some() {
                end(i, "Máy kia trả lời hai lần nên đã dừng việc nối. Bạn thử lại nhé.");
                return vec![];
            }
            a.got = Some(got);
            app.web.ring();
            if a.pressed { finish(app, t, i) } else { vec![] }
        }
        Some("no") if to_me && i.attempt.as_ref().is_some_and(|a| a.peer == from) => {
            end(i, "Máy kia đã dừng việc nối.");
            app.web.ring();
            vec![]
        }
        _ => vec![],
    }
}

/// Both owners said the digits are the same: the other becomes a paired computer.
fn finish(app: &App, t: &Twins, i: &mut Inner) -> Vec<Post> {
    let Some(a) = i.attempt.take() else { return vec![] };
    i.key = None;
    let (Some(got), Some(sent), Some(pair)) = (a.got, a.sent, a.pair) else { return vec![] };
    let code = got["code"].as_str().unwrap_or("");
    if Code::parse(code, t.allow).is_err() {
        i.word = "Máy kia gửi mã không dùng được nên chưa nối.".into();
        return vec![];
    }
    let name = clean_name(got["name"].as_str().unwrap_or(""));
    let new = Peer { id: a.peer.clone(), name: if name.is_empty() { a.name.clone() } else { name }, code: code.into(), pair: Key(pair).text(), code_at: got["at"].as_i64().unwrap_or(0), since: ms() };
    // Each one already paired here meets the new one, with a key of their own.
    let mut out = vec![];
    for p in i.kept.peers.clone() {
        let k = Key::generate().text();
        out.extend(sealed(i, &p, json!({"t":"intro","peer":{"id":new.id,"name":new.name,"code":new.code,"pair":k}})));
        out.extend(sealed(i, &new, json!({"t":"intro","peer":{"id":p.id,"name":p.name,"code":p.code,"pair":k}})));
    }
    i.kept.peers.retain(|p| p.id != new.id);
    i.kept.peers.push(new.clone());
    i.strangers.remove(&new.id);
    if let Err(e) = t.save(&i.kept) {
        i.kept.peers.retain(|p| p.id != new.id);
        i.word = format!("Chưa cất được khoá: {e}");
        return vec![];
    }
    // The same choice on both: a record that is there already, else the one whose assistant is ready, else the higher id.
    let parse = |v: &Value| serde_json::from_value::<Rec>(v["rec"].clone()).ok().filter(|r| r.e >= 1);
    let best = [parse(&sent), parse(&got)].into_iter().flatten().reduce(|a, b| if b.beats(&a) { b } else { a });
    let first = best.unwrap_or_else(|| {
        let (mine, theirs) = (sent["ready"] == true, got["ready"] == true);
        let w = if mine != theirs { if mine { i.me.clone() } else { new.id.clone() } } else { i.me.clone().max(new.id.clone()) };
        Rec { w, e: 1, from: 0 }
    });
    if let Err(e) = adopt(app, i, &first, None) {
        note(format!("máy của bạn: {}", brief(&e)));
    }
    let marked = {
        let db = app.db();
        db.set_meta("others", "1").and_then(|()| db.set_meta(&format!("twin_gone:{}", new.id), ""))
    };
    if let Err(e) = marked {
        note(format!("máy của bạn: {}", brief(&e)));
    }
    i.word = format!("Đã nối với {}.", new.name);
    app.web.ring();
    out
}

/// This computer's web key and relay, for the others. Made when there is none yet.
fn my_code(app: &App) -> Result<String> {
    let key = match app.web.key() {
        Some(k) => k,
        None => app.web.renew()?,
    };
    app.db().set_meta("others", "1")?;
    Ok(Code { key, relay: app.phone.relay.clone() }.text())
}

/// A new web key, so that a computer that was let go opens nothing here any more. The others get it at once.
fn renew(app: &App, i: &Inner) -> Vec<Post> {
    let made = app.web.renew().and_then(|key| {
        app.db().set_meta("others", "1")?;
        Ok(Code { key, relay: app.phone.relay.clone() }.text())
    });
    match made {
        Ok(code) => i.kept.peers.iter().filter_map(|p| sealed(i, p, json!({"t":"code","code":code}))).collect(),
        Err(e) => {
            note(format!("máy của bạn, chưa đổi được khoá web: {}", brief(&e)));
            vec![]
        }
    }
}

/// Said by the other one of a pair, sealed with their key.
fn on_pair(app: &App, t: &Twins, i: &mut Inner, p: &Peer, v: &Value) -> Vec<Post> {
    if v["from"] != json!(p.id) {
        return vec![];
    }
    let at = v["at"].as_i64().unwrap_or(0);
    let saved = |t: &Twins, k: &Kept| if let Err(e) = t.save(k) { note(format!("máy của bạn, chưa cất được: {}", brief(&e))) };
    match v["t"].as_str() {
        Some("rec") => {
            if let Ok(r) = serde_json::from_value::<Rec>(v["rec"].clone())
                && let Err(e) = adopt(app, i, &r, v.get("marks"))
            {
                note(format!("máy của bạn: {}", brief(&e)));
            }
            vec![]
        }
        Some("code") => {
            let code = v["code"].as_str().unwrap_or("");
            // An older one, sent again, would close the way to it.
            if at <= p.code_at || Code::parse(code, t.allow).is_err() {
                return vec![];
            }
            if let Some(x) = i.kept.peers.iter_mut().find(|x| x.id == p.id) {
                (x.code, x.code_at) = (code.into(), at);
            }
            i.live.entry(p.id.clone()).or_default().home = None;
            saved(t, &i.kept);
            vec![]
        }
        Some("drop") => {
            let id = v["id"].as_str().unwrap_or("");
            // Said before the two were paired, and read again from the relay: it does not count.
            if at + 120_000 < p.since {
                return vec![];
            }
            if let Err(e) = app.db().set_meta(&format!("twin_gone:{id}"), &at.to_string()) {
                note(format!("máy của bạn: {}", brief(&e)));
            }
            if id == i.me {
                // Out of the group: no keys of the others, and no work until the owner says so here.
                i.kept.peers.clear();
                i.live.clear();
                saved(t, &i.kept);
                if let Err(e) = app.db().set_meta("twin_left", "1") {
                    note(format!("máy của bạn: {}", brief(&e)));
                }
                i.word = "Máy này đã được bỏ khỏi nhóm.".into();
                app.web.ring();
                return vec![];
            }
            // Only one paired before it was let go, not one paired again since.
            if !i.kept.peers.iter().any(|x| x.id == id && x.since < at + 120_000) {
                return vec![];
            }
            i.kept.peers.retain(|x| x.id != id);
            i.live.remove(id);
            saved(t, &i.kept);
            app.web.ring();
            renew(app, i)
        }
        Some("intro") => {
            let n = &v["peer"];
            let (Some(id), Some(code), Some(pair)) = (n["id"].as_str().filter(|x| is_id(x)), n["code"].as_str(), n["pair"].as_str()) else { return vec![] };
            let known = id == i.me || i.kept.peers.iter().any(|x| x.id == id);
            // An old introduction of a computer that was let go since, read again from the relay.
            let gone = app.db().meta(&format!("twin_gone:{id}")).ok().flatten().and_then(|x| x.parse::<i64>().ok()).is_some_and(|g| g + 120_000 > at);
            if known || gone || i.kept.peers.len() >= MOST_PEERS || (ms() - at).abs() > 86_400_000 || Code::parse(code, t.allow).is_err() || Key::parse(pair).is_err() {
                return vec![];
            }
            let name = clean_name(n["name"].as_str().unwrap_or(""));
            i.kept.peers.push(Peer { id: id.into(), name: if name.is_empty() { "Máy tính".into() } else { name }, code: code.into(), pair: pair.into(), code_at: 0, since: ms() });
            i.strangers.remove(id);
            saved(t, &i.kept);
            app.web.ring();
            vec![]
        }
        _ => vec![],
    }
}

async fn announce(app: &App, t: &Twins) -> Result<()> {
    let Some(hk) = hello(app) else { return Ok(()) };
    let at = ms();
    let (body, what) = {
        let mut i = t.inner();
        if i.key.is_none() && i.attempt.is_none() {
            i.key = Some(new_key()?);
        }
        let Some(pk) = i.key.as_ref().map(|k| k.1) else { return Ok(()) };
        let c = commit(&pk, &i.me);
        let what = format!("{}|{c}", i.name);
        // At start, when something changed, and rarely after: the relay has a daily limit.
        let due = match &i.told {
            None => true,
            Some((when, w)) => (*w != what || at - when > AGAIN) && at - when >= 60_000,
        };
        if !due {
            return Ok(());
        }
        (json!({"t":"hi","id":i.me,"name":i.name,"v":env!("CARGO_PKG_VERSION"),"c":c,"at":at}).to_string(), what)
    };
    let sent = post(app, Post { key: hk, way: HI, body }).await;
    t.inner().told = Some((at, if sent.is_ok() { what } else { String::new() }));
    sent
}

async fn listen(app: &App, t: &Twins) -> Result<()> {
    let hk = hello(app);
    let (topics, since) = {
        let mut i = t.inner();
        let mut topics: Vec<String> = i.kept.peers.iter().filter_map(|p| Key::parse(&p.pair).ok()).map(|k| k.topic(WAY)).collect();
        if let Some(k) = &hk {
            topics.push(k.topic(HI));
        }
        let joined = topics.join(",");
        if joined != i.topics {
            i.topics = joined;
            i.since = "12h".into();
        }
        i.polled = ms();
        (topics, i.since.clone())
    };
    if topics.is_empty() {
        return Ok(());
    }
    let got = poll(app, &topics, &since).await?;
    let hello_topic = hk.as_ref().map(|k| k.topic(HI));
    let posts = {
        let mut i = t.inner();
        let mut posts = vec![];
        for (topic, id, msg) in got {
            if !id.is_empty() && id.len() <= 64 {
                i.since = id;
            }
            let sum: [u8; 16] = Sha256::digest(format!("{topic}\n{msg}"))[..16].try_into().unwrap_or_default();
            if msg.len() > MOST_MESSAGE || !i.heard.insert(sum) {
                continue;
            }
            if let (Some(h), Some(k)) = (&hello_topic, &hk)
                && *h == topic
            {
                posts.extend(on_hello(app, t, &mut i, k, &msg));
                continue;
            }
            let Some(p) = i.kept.peers.iter().find(|p| Key::parse(&p.pair).is_ok_and(|k| k.topic(WAY) == topic)).cloned() else { continue };
            // Changed on the way, or sealed by somebody else: it does not open.
            let Ok(v) = Key::parse(&p.pair).and_then(|k| k.unlock(WAY, &msg)) else { continue };
            posts.extend(on_pair(app, t, &mut i, &p, &v));
        }
        if i.heard.len() > 4000 {
            i.heard.clear();
        }
        i.sure = ms();
        posts
    };
    post_all(app, posts).await;
    Ok(())
}

/// Asks the worker every half minute and the others every two minutes how they are, and what record they hold.
async fn pings(app: &App, t: &Twins, force: bool) {
    let at = ms();
    let (me, name, peers) = {
        let i = t.inner();
        (i.me.clone(), i.name.clone(), i.kept.peers.clone())
    };
    let worker = rec(&app.db()).map(|r| r.w);
    for p in peers {
        let every = if worker.as_deref() == Some(p.id.as_str()) { 30_000 } else { 120_000 };
        let last = t.inner().live.get(&p.id).map_or(0, |l| l.pinged);
        if !force && at - last < every {
            continue;
        }
        t.inner().live.entry(p.id.clone()).or_default().pinged = at;
        let began = Instant::now();
        let v = json!({"what":"twin_ping","from":me,"name":name,"v":env!("CARGO_PKG_VERSION"),"rec":rec(&app.db())});
        let got = t.ask(&p.id, "ask", &v, Duration::from_secs(15)).await;
        let mut i = t.inner();
        match got {
            Ok(x) if x["id"] == json!(p.id) => {
                // The record came along, so this computer knows it now.
                i.sure = ms();
                let l = i.live.entry(p.id.clone()).or_default();
                (l.seen, l.lost, l.ms) = (ms(), 0, Some(began.elapsed().as_millis() as u64));
                l.v = clean_version(x["v"].as_str().unwrap_or("")).unwrap_or_default();
                let name = clean_name(x["name"].as_str().unwrap_or(""));
                if !name.is_empty() && name != p.name {
                    if let Some(k) = i.kept.peers.iter_mut().find(|k| k.id == p.id) {
                        k.name = name;
                    }
                    if let Err(e) = t.save(&i.kept) {
                        note(format!("máy của bạn, chưa cất được: {}", brief(&e)));
                    }
                }
                if let Ok(r) = serde_json::from_value::<Rec>(x["rec"].clone())
                    && let Err(e) = adopt(app, &i, &r, None)
                {
                    note(format!("máy của bạn: {}", brief(&e)));
                }
            }
            _ => {
                let l = i.live.entry(p.id.clone()).or_default();
                if l.lost == 0 {
                    l.lost = ms();
                }
            }
        }
    }
    t.inner().round = true;
}

/// One round: announce, read the relay, ask the others, and settle whether this computer works.
pub async fn tick(app: &Arc<App>, force: bool) -> Result<()> {
    let Some(t) = of(app) else { return Ok(()) };
    if force {
        t.direct.retry_now();
    }
    keep_direct(app).await;
    let at = ms();
    {
        let mut i = t.inner();
        if i.attempt.as_ref().is_some_and(|a| at - a.began > PAIR_TIME) {
            end(&mut i, "Hết 5 phút mà chưa nối xong nên đã dừng. Bạn thử lại nhé.");
            app.web.ring();
        }
    }
    if let Err(e) = announce(app, &t).await {
        note(format!("máy của bạn, chưa báo được máy này: {}", brief(&e)));
    }
    let (fast, polled) = {
        let i = t.inner();
        (i.attempt.is_some() || i.looking > at, i.polled)
    };
    let every = if fast { 5_000 } else { 60_000 };
    if (force || at - polled >= every)
        && let Err(e) = listen(app, &t).await
    {
        note(format!("máy của bạn: {}", brief(&e)));
    }
    pings(app, &t, force).await;
    // The relay forgets after 12 hours, so the record is told again now and then.
    let due = {
        let i = t.inner();
        !i.kept.peers.is_empty() && at - i.reposted > AGAIN
    };
    let r = if due { rec(&app.db()) } else { None };
    if let Some(r) = r {
        let posts = {
            let mut i = t.inner();
            i.reposted = at;
            rec_posts(&i, &r, None)
        };
        post_all(app, posts).await;
    }
    begin(app)
}

/// Settles whether this computer works, and when it begins again, gives the assistant what it let pass.
fn begin(app: &Arc<App>) -> Result<()> {
    if let Some((from, to)) = settle(app, ms())? {
        // Only chat ids and message times: what the catch-up covered, for a look afterwards.
        app.db().set_meta("twin_caught", &json!({"from":from,"to":to}).to_string())?;
        let a = app.clone();
        tokio::spawn(async move {
            match catch_up(&a, from, to, ms()).await {
                Ok(0) => {}
                Ok(n) => note(format!("máy của bạn: đã đưa trợ lý {n} tin tới lúc chưa nhận việc")),
                Err(e) => note(format!("máy của bạn, chưa đọc lại được tin bỏ lỡ: {}", brief(&e))),
            }
        });
    }
    Ok(())
}

// ---- the questions of the page, and of the other computers ----

fn no(words: impl Into<String>) -> Value {
    json!({"no": words.into()})
}

/// What the page "Máy của bạn" shows. No key, no code.
fn view(app: &App, t: &Twins) -> Value {
    let at = ms();
    let known = hello(app).is_some();
    let i = t.inner();
    let db = app.db();
    let r = rec(&db);
    let worker = r.as_ref().map(|r| r.w.clone());
    let peers: Vec<Value> = i.kept.peers.iter().map(|p| {
        let l = i.live.get(&p.id).cloned().unwrap_or_default();
        let on = l.seen > 0 && at - l.seen < 180_000;
        json!({"id":p.id,"name":p.name,"v":l.v,"on":on,"ms":if on { l.ms } else { None },"way":(on && !l.way.is_empty()).then_some(l.way),"seen":(l.seen > 0).then_some(l.seen),"lost":(l.lost > 0).then_some(l.lost),"worker":worker.as_deref() == Some(p.id.as_str())})
    }).collect();
    let mut strangers: Vec<(&String, &Stranger)> = i.strangers.iter().collect();
    strangers.sort_by_key(|x| -x.1.at);
    let strangers: Vec<Value> = strangers.into_iter().map(|(id, s)| json!({"id":id,"name":s.name,"v":s.v,"at":s.at})).collect();
    let pair = i.attempt.as_ref().map(|a| json!({"id":a.peer,"name":a.name,"digits":(!a.digits.is_empty()).then(|| a.digits.clone()),"pressed":a.pressed,"ends":a.began + PAIR_TIME}));
    json!({
        "me":{"id":i.me,"name":i.name,"v":env!("CARGO_PKG_VERSION"),"worker":worker.as_deref() == Some(i.me.as_str())},
        "works":works(&db),"peers":peers,"strangers":strangers,"pair":pair,"slack":known,
        "worker":worker,"epoch":r.as_ref().map_or(0, |r| r.e),"from":r.as_ref().map_or(0, |r| r.from),
        "sure":i.round && at - i.sure < OFFLINE,"left":db.on("twin_left").unwrap_or(false),"word":i.word,
        "open":app.host.up() || t.direct.online(),
    })
}

impl App {
    pub async fn twin_ask(&self, what: &str, v: &Value) -> Result<Value> {
        let Some((app, t)) = both(self) else { return Ok(no("Phần này chưa chạy trên máy này.")) };
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        match what {
            "twin_state" => {
                t.inner().looking = ms() + 120_000;
                Ok(view(&app, &t))
            }
            "twin_name" => {
                let name = clean_name(&text("name"));
                if name.is_empty() {
                    return Ok(no("Tên máy không được để trống."));
                }
                app.db().set_meta("twin_name", &name)?;
                t.inner().name = name;
                Ok(view(&app, &t))
            }
            "twin_pair" => pair(&app, &t, &text("id")).await,
            "twin_same" => same(&app, &t).await,
            "twin_differ" => differ(&app, &t).await,
            "twin_take" => {
                let id = text("id");
                let me = t.inner().me.clone();
                if id.is_empty() || id == me {
                    return take(&app, &t, v["force"] == true).await;
                }
                // Chosen here for another computer: that one takes it, as if the owner pressed there.
                if t.peer(&id).is_none() {
                    return Ok(no("Máy này không còn trong nhóm."));
                }
                let name = t.name_of(&id);
                match t.ask(&id, "ask", &json!({"what":"twin_take","force":v["force"] == true}), Duration::from_secs(90)).await {
                    Ok(r) if r.get("no").is_some() => Ok(r),
                    Ok(r) => {
                        // Its answer holds the record it has now.
                        let got = Rec { w: r["worker"].as_str().unwrap_or("").into(), e: r["epoch"].as_u64().unwrap_or(0), from: r["from"].as_i64().unwrap_or(0) };
                        adopt(&app, &t.inner(), &got, None)?;
                        Ok(view(&app, &t))
                    }
                    Err(e) => Ok(no(format!("Chưa tới được máy {name}: {}. Chưa đổi gì.", brief(&e)))),
                }
            }
            "twin_drop" => let_go(&app, &t, &text("id")).await,
            "twin_alone" => alone(&app, &t),
            "twin_ping" => Ok(pinged(&app, &t, v)),
            "twin_stop" => stop(&app, &t, v).await,
            _ => Ok(json!({})),
        }
    }
}

/// The owner wants to pair with a computer seen on the relay. This one shows its key, which it promised before.
async fn pair(app: &App, t: &Twins, id: &str) -> Result<Value> {
    let Some(hk) = hello(app) else { return Ok(no("Cần nối Slack trên máy này trước.")) };
    let one = {
        let mut i = t.inner();
        if i.attempt.is_some() {
            return Ok(no("Đang nối với một máy khác, chờ xong đã."));
        }
        if i.kept.peers.len() >= MOST_PEERS {
            return Ok(no("Đã nối đủ số máy."));
        }
        let Some(s) = i.strangers.get(id) else { return Ok(no("Không còn thấy máy này. Một phút nữa thử lại nhé.")) };
        let (name, c) = (s.name.clone(), s.c.clone());
        let Some(pk) = i.key.as_ref().map(|k| k.1) else { return Ok(no("Đang chuẩn bị, vài giây nữa thử lại nhé.")) };
        // The other must have seen the promise first.
        if !i.told.as_ref().is_some_and(|(_, w)| w.ends_with(&commit(&pk, &i.me))) {
            return Ok(no("Máy này chưa báo được mình lên máy trung chuyển. Một phút nữa thử lại nhé."));
        }
        i.attempt = Some(Attempt { peer: id.into(), name, c, mine: pk, began: ms(), ..Default::default() });
        i.word = String::new();
        Post { key: hk, way: HI, body: key_msg(&i, id, &pk) }
    };
    if let Err(e) = post(app, one).await {
        end(&mut t.inner(), "Chưa gửi được tới máy trung chuyển.");
        return Ok(no(format!("Chưa gửi được: {}", brief(&e))));
    }
    Ok(view(app, t))
}

/// "Giống nhau": this computer's code goes to the other, sealed with the key of the two.
async fn same(app: &App, t: &Twins) -> Result<Value> {
    let Some(hk) = hello(app) else { return Ok(no("Cần nối Slack trên máy này trước.")) };
    let code = my_code(app)?;
    let (ready, r) = {
        let db = app.db();
        (crate::gate::state(&db) == crate::gate::State::Ready, rec(&db))
    };
    let (first, more) = {
        let mut i = t.inner();
        let (me, name) = (i.me.clone(), i.name.clone());
        let Some(a) = i.attempt.as_mut() else { return Ok(no("Không có máy nào đang chờ nối.")) };
        let Some(pair) = a.pair else { return Ok(no("Chưa có số để so.")) };
        if a.pressed {
            return Ok(json!({"ok":true}));
        }
        let content = json!({"from":me,"to":a.peer,"code":code,"name":name,"v":env!("CARGO_PKG_VERSION"),"rec":r,"ready":ready,"at":ms()});
        let body = json!({"t":"ok","from":me,"to":a.peer,"box":Key(pair).lock(BOX, &content)?}).to_string();
        a.pressed = true;
        a.sent = Some(content);
        let more = if a.got.is_some() { finish(app, t, &mut i) } else { vec![] };
        (Post { key: hk, way: HI, body }, more)
    };
    if let Err(e) = post(app, first).await {
        end(&mut t.inner(), "Chưa gửi được tới máy trung chuyển nên đã dừng việc nối.");
        return Ok(no(format!("Chưa gửi được: {}", brief(&e))));
    }
    post_all(app, more).await;
    Ok(view(app, t))
}

async fn differ(app: &App, t: &Twins) -> Result<Value> {
    let hk = hello(app);
    let one = {
        let mut i = t.inner();
        let to = i.attempt.as_ref().map(|a| a.peer.clone());
        let body = to.map(|to| json!({"t":"no","from":i.me,"to":to,"at":ms()}).to_string());
        end(&mut i, "Số khác nhau thì có thể có máy lạ chen vào, nên đã dừng. Bạn thử nối lại nhé.");
        body.zip(hk).map(|(body, key)| Post { key, way: HI, body })
    };
    if let Some(p) = one {
        post_all(app, vec![p]).await;
    }
    Ok(view(app, t))
}

/// "Chuyển việc sang máy này". The old worker stops first and says so; then this one begins. When it cannot be
/// reached and the owner wants it anyway, this one begins only when the old one has surely stopped.
async fn take(app: &Arc<App>, t: &Twins, force: bool) -> Result<Value> {
    let me = t.inner().me.clone();
    let Some(cur) = rec(&app.db()) else { return Ok(no("Chưa có máy nào khác để chuyển.")) };
    if cur.w == me {
        return Ok(view(app, t));
    }
    let (e, name) = (cur.e + 1, t.name_of(&cur.w));
    if !force {
        let asked = t.ask(&cur.w, "ask", &json!({"what":"twin_stop","from":me,"e":e}), Duration::from_secs(60)).await;
        let r = match asked {
            Ok(r) if r["ok"] == true => r,
            Ok(r) => return Ok(no(r["no"].as_str().unwrap_or("Máy kia chưa đồng ý.").to_string())),
            Err(err) => return Ok(json!({"no":format!("Máy {name} chưa trả lời ({}). Nếu máy đó đang tắt, bạn có thể chuyển mà không chờ nó.", brief(&err)),"off":true})),
        };
        let new = Rec { w: me, e, from: 0 };
        let posts = {
            let mut i = t.inner();
            adopt(app, &i, &new, r.get("marks"))?;
            i.word = "Đã chuyển việc sang máy này. Việc đang dở ở máy cũ vẫn ở máy đó.".into();
            rec_posts(&i, &new, None)
        };
        post_all(app, posts).await;
    } else {
        let new = Rec { w: me, e, from: ms() + FORCE_WAIT };
        let posts = rec_posts(&t.inner(), &new, None);
        // The old one must be able to read it before anything begins here.
        if !post_all(app, posts).await {
            return Ok(no("Chưa báo được cho các máy khác qua máy trung chuyển nên chưa chuyển. Thử lại sau nhé."));
        }
        let mut i = t.inner();
        adopt(app, &i, &new, None)?;
        i.word = format!("Máy này nhận việc sau {} phút, khi chắc chắn {name} đã dừng. Việc đang dở ở máy cũ vẫn ở máy đó.", FORCE_WAIT / 60_000);
    }
    begin(app)?;
    Ok(view(app, t))
}

/// The worker is asked to stop: it takes nothing more in, its work stops where it stands, and it says where Slack was.
async fn stop(app: &App, t: &Twins, v: &Value) -> Result<Value> {
    let from = v["from"].as_str().unwrap_or("").to_string();
    let e = v["e"].as_u64().unwrap_or(0);
    let me = t.inner().me.clone();
    if t.peer(&from).is_none() {
        return Ok(no("Máy hỏi không nối với máy này."));
    }
    let given = {
        let db = app.db();
        db.whole(|| {
            let cur = rec(&db).unwrap_or_default();
            // Asked again after a lost answer: the same answer.
            if cur.w == from && cur.e == e {
                return Ok(Some(db.meta("twin_gave")?.and_then(|m| serde_json::from_str::<Value>(&m).ok()).unwrap_or_else(|| json!({}))));
            }
            if cur.w != me || e != cur.e + 1 {
                return Ok(None);
            }
            let m = Value::Object(marks(&db)?);
            db.set_meta("twin_works", "0")?;
            forget_stop(&db)?;
            db.set_meta("twin_gave", &m.to_string())?;
            put_rec(&db, &Rec { w: from.clone(), e, from: 0 })?;
            Ok(Some(m))
        })?
    };
    let Some(m) = given else { return Ok(no("Máy làm việc vừa đổi. Bạn xem lại trang Máy của bạn nhé.")) };
    note("máy này thôi nhận việc, máy khác nhận");
    app.web.ring();
    // Work here stops at its next step (gate.rs) before the other one begins.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let posts = rec_posts(&t.inner(), &Rec { w: from, e, from: 0 }, Some(&m));
    post_all(app, posts).await;
    Ok(json!({"ok":true,"marks":m}))
}

fn pinged(app: &App, t: &Twins, v: &Value) -> Value {
    let from = v["from"].as_str().unwrap_or("");
    let mut i = t.inner();
    if !i.kept.peers.iter().any(|p| p.id == from) {
        return no("Máy hỏi không nối với máy này.");
    }
    let l = i.live.entry(from.into()).or_default();
    (l.seen, l.lost) = (ms(), 0);
    if let Some(ver) = clean_version(v["v"].as_str().unwrap_or("")) {
        l.v = ver;
    }
    if let Ok(r) = serde_json::from_value::<Rec>(v["rec"].clone())
        && let Err(e) = adopt(app, &i, &r, None)
    {
        note(format!("máy của bạn: {}", brief(&e)));
    }
    json!({"id":i.me,"name":i.name,"v":env!("CARGO_PKG_VERSION"),"rec":rec(&app.db())})
}

/// Lets a computer go, or this one. The worker cannot go before another works. Everyone left changes its web key.
async fn let_go(app: &App, t: &Twins, id: &str) -> Result<Value> {
    let r = rec(&app.db());
    if r.as_ref().is_some_and(|r| r.w == id) {
        return Ok(no("Máy này đang là máy làm việc. Chọn máy làm việc khác trước, rồi mới bỏ nó."));
    }
    let posts = {
        let mut i = t.inner();
        if id == i.me {
            let all: Vec<Post> = i.kept.peers.iter().filter_map(|p| sealed(&i, p, json!({"t":"drop","id":i.me}))).collect();
            i.kept.peers.clear();
            i.live.clear();
            t.save(&i.kept)?;
            app.db().set_meta("twin_left", "1")?;
            i.word = "Máy này đã ra khỏi nhóm.".into();
            all
        } else {
            if !i.kept.peers.iter().any(|p| p.id == id) {
                return Ok(no("Máy này không còn trong nhóm."));
            }
            // It hears that it is out too, and then nothing more of the others.
            let mut all: Vec<Post> = i.kept.peers.iter().filter_map(|p| sealed(&i, p, json!({"t":"drop","id":id}))).collect();
            app.db().set_meta(&format!("twin_gone:{id}"), &ms().to_string())?;
            i.kept.peers.retain(|p| p.id != id);
            i.live.remove(id);
            t.save(&i.kept)?;
            all.extend(renew(app, &i));
            i.word = "Đã bỏ máy đó. Máy này đã đổi khoá web, máy đó không vào được nữa.".into();
            all
        }
    };
    app.web.ring();
    post_all(app, posts).await;
    Ok(view(app, t))
}

/// A computer that was let go works by itself only when the owner says so here.
fn alone(app: &App, t: &Twins) -> Result<Value> {
    if !t.inner().kept.peers.is_empty() {
        return Ok(no("Máy này còn trong nhóm."));
    }
    {
        let db = app.db();
        db.whole(|| {
            for k in ["twin_left", "twin_rec", "twin_marks"] {
                db.set_meta(k, "")?;
            }
            Ok(())
        })?;
    }
    t.inner().word = "Trợ lý chạy riêng trên máy này.".into();
    settle(app, ms())?;
    Ok(view(app, t))
}

// ---- the page on a computer that does not work: the assistant's part comes from the worker ----

/// The worker of the record, when that is another computer and this one is still in the group.
fn elsewhere(app: &App) -> Option<(Arc<Twins>, Rec)> {
    let t = of(app)?;
    let me = {
        let i = t.inner();
        if i.kept.peers.is_empty() {
            return None;
        }
        i.me.clone()
    };
    let db = app.db();
    let r = rec(&db).filter(|r| r.w != me && !db.on("twin_left").unwrap_or(false))?;
    drop(db);
    Some((t, r))
}

/// Whether a question of the page belongs to the assistant, and the assistant works on another computer. Slack, the
/// window, the looks and this page itself stay here.
pub fn far(app: &App, what: &str, v: &Value) -> bool {
    // Passed on once already: two computers that briefly disagree must not send it round.
    if v["via"] == "twin" {
        return false;
    }
    let kind = v["what"].as_str().unwrap_or("");
    let theirs = match what {
        "state" | "do" => true,
        "ask" => !(kind.starts_with("twin_") || kind.starts_with("device_") || kind == "proof"),
        // Handing a message to the assistant, and "Giao 100%" for a chat.
        "slack" => matches!(kind, "take" | "full"),
        _ => false,
    };
    theirs && elsewhere(app).is_some()
}

/// Where work happens, for the head of the page.
fn info(t: &Twins, r: &Rec, off: bool) -> Value {
    let i = t.inner();
    let here = r.w == i.me;
    let name = if here { i.name.clone() } else { i.kept.peers.iter().find(|p| p.id == r.w).map_or_else(|| "máy khác".into(), |p| p.name.clone()) };
    let seen = i.live.get(&r.w).map(|l| l.seen).filter(|s| *s > 0);
    let at = if off { format!("Chưa nối được với máy làm việc {name}") } else { format!("Đang làm trên: {name}") };
    json!({"here":here,"name":name,"at":at,"off":off,"seen":seen})
}

/// One question or order, passed to the worker once. An order keeps its id there, so a page that tries again after
/// an unclear end is still obeyed once.
pub async fn forward(app: &App, what: &str, v: &Value) -> Result<Value> {
    let Some((t, r)) = elsewhere(app) else { bail!("máy làm việc không rõ") };
    let name = t.name_of(&r.w);
    let wait = Duration::from_secs(if what == "slack" { 180 } else { 60 });
    let mut v = v.clone();
    v["via"] = json!("twin");
    match t.ask(&r.w, what, &v, wait).await {
        Ok(x) => Ok(x),
        Err(e) if e.downcast_ref::<Gone>().is_some() => Ok(no(format!("Chưa tới được máy làm việc {name}: {e}. Lệnh chưa được gửi."))),
        // Not sent again from here: the page would not know whether the first one was done.
        Err(e) if what == "do" => Ok(no(format!("Máy làm việc {name} chưa trả lời ({e}). Lệnh có thể đã tới, bạn xem lại rồi hãy gửi lại."))),
        Err(e) => Ok(no(format!("Máy làm việc {name}: {e}."))),
    }
}

/// The page's question for news: the assistant's parts from the worker, Slack's from here. While the worker holds the
/// question, Slack news here answers at once.
pub async fn state(app: &App, v: &Value) -> Result<Value> {
    let Some((t, r)) = elsewhere(app) else { bail!("máy làm việc không rõ") };
    let epoch = i64::try_from(r.e).unwrap_or(0);
    let base = epoch * SPAN;
    let page = v["feed"].as_i64().unwrap_or(0);
    let mut ask = v.clone();
    ask["via"] = json!("twin");
    // Numbers of another worker's feed mean nothing here: from the start, then.
    ask["feed"] = json!(if page / SPAN == epoch { page % SPAN } else { 0 });
    if let Some(m) = ask.as_object_mut() {
        m.remove("slack");
    }
    let n = v["slack"].as_i64();
    let wait = v["wait"] == true;
    let mut news = app.web.news();
    news.borrow_and_update();
    let local = async {
        loop {
            if let Some(s) = n.and_then(|n| app.slack.since(n)) {
                return s;
            }
            if !wait || news.changed().await.is_err() {
                futures::future::pending::<()>().await;
            }
        }
    };
    tokio::pin!(local);
    let quick = |slack: Option<Value>, off: bool| {
        let known = t.inner().claude.clone();
        let claude = if off && known.is_null() { json!({"state":"away","why":format!("Chưa nối được với máy làm việc {}", t.name_of(&r.w))}) } else { known };
        json!({"now":now(),"feed":[],"last":page,"parts":{},"slack":slack,"claude":claude,"twin":info(&t, &r, off)})
    };
    let got = tokio::select! {
        x = t.ask(&r.w, "state", &ask, Duration::from_secs(32)) => x,
        s = &mut local => return Ok(quick(Some(s), false)),
    };
    match got {
        Ok(mut x) => {
            if let Some(all) = x["feed"].as_array_mut() {
                for f in all {
                    if let Some(k) = f["n"].as_i64() {
                        f["n"] = json!(base + k);
                    }
                }
            }
            if let Some(l) = x["last"].as_i64() {
                x["last"] = json!(base + l);
            }
            x["slack"] = json!(n.and_then(|n| app.slack.since(n)));
            // The version is this computer's: the page offers updates of this one.
            if let Some(s) = x.pointer_mut("/parts/settings/v").filter(|s| s.is_object()) {
                s["version"] = json!(env!("CARGO_PKG_VERSION"));
            }
            t.inner().claude = x["claude"].clone();
            x["twin"] = info(&t, &r, false);
            Ok(x)
        }
        Err(_) => {
            // Slack goes on here; the assistant waits for its computer.
            if wait {
                let _ = tokio::time::timeout(HOLD, &mut local).await;
            }
            Ok(quick(n.and_then(|n| app.slack.since(n)), true))
        }
    }
}

/// The page's answer when the assistant works here, or nowhere for now.
pub fn mark(app: &App, mut s: Value) -> Value {
    let Some(t) = of(app) else { return s };
    let (me, alone, name) = {
        let i = t.inner();
        (i.me.clone(), i.kept.peers.is_empty(), i.name.clone())
    };
    let (r, left, on) = {
        let db = app.db();
        (rec(&db), db.on("twin_left").unwrap_or(false), works(&db))
    };
    if left {
        s["twin"] = json!({"here":false,"name":name,"at":"Máy này đã ra khỏi nhóm, trợ lý không làm ở đây","off":true});
        s["claude"] = json!({"state":"away","why":"Máy này đã ra khỏi nhóm máy của bạn"});
        return s;
    }
    let Some(r) = r.filter(|_| !alone) else { return s };
    let mut x = info(&t, &r, false);
    if r.w == me && !on {
        x["at"] = json!(if r.from > ms() { format!("{name} sắp nhận việc") } else { format!("Đang xem máy nào làm việc… ({name})") });
    }
    s["twin"] = x;
    s
}
