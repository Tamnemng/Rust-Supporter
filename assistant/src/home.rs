//! The assistant's own relay on this computer. The phone reaches it through a Cloudflare quick tunnel, which only opens
//! connections outwards and shows Cloudflare nothing but ciphertext. ntfy.sh is left for two things: telling the phone
//! and the owner's other computers the tunnel's address, which is a new one after every start, and the messages that
//! matter while the tunnel is down.
use crate::{
    flow::App,
    log::{brief, note},
    outbox::LOW,
    phone::{Full, Key, Parts, TO_PC, TO_PHONE, age},
    sessions::now,
};
use anyhow::{Context, Result, anyhow, bail};
use http_body_util::{BodyExt, Full as Whole, Limited};
use hyper::{Method, Request, Response, StatusCode, body::{Bytes, Incoming}, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    convert::Infallible,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, atomic::{AtomicI64, Ordering::Relaxed}},
    time::{Duration, SystemTime},
};
use tokio::{io::{AsyncBufReadExt, BufReader}, net::TcpListener, process::Command, sync::{Semaphore, watch}};

/// How long a question for news stays open. Cloudflare gives up at 100 seconds.
const HOLD: Duration = Duration::from_secs(55);
/// A phone that asked this many seconds ago is still there.
const THERE: i64 = 75;
/// What the phone has not fetched after this many seconds goes over ntfy too.
const COPY: i64 = 20;
/// So many messages of the free relay are kept back for telling the phone a new address.
const SPARE: i64 = 10;
/// A sealed part is under 4096 bytes.
const BODY: usize = 8192;
/// The phone's address book: how often a phone that has not come here is told the address again.
const AGAIN: i64 = 6 * 3600;

pub struct Home {
    /// Public address, while it is known to work.
    pub url: Mutex<Option<String>>,
    /// When the phone last asked here, and when it last wrote over ntfy, in seconds.
    pub seen: AtomicI64,
    pub far: AtomicI64,
    /// When the address last went out over ntfy.
    told: AtomicI64,
    news: watch::Sender<()>,
    parts: Mutex<Parts>,
    polls: Semaphore,
    /// The phone app that lies ready here, as it was last read.
    apk: Mutex<Option<(PathBuf, SystemTime, Value, Bytes)>>,
}

impl Default for Home {
    fn default() -> Self {
        Self { url: Default::default(), seen: Default::default(), far: Default::default(), told: Default::default(), news: watch::channel(()).0, parts: Default::default(), polls: Semaphore::new(16), apk: Default::default() }
    }
}

fn seconds() -> i64 {
    now() as i64 / 1000
}

impl Home {
    pub fn up(&self) -> bool {
        self.url.lock().unwrap().is_some()
    }

    /// The phone is listening here right now, so nothing needs to be saved up or spared.
    pub fn direct(&self) -> bool {
        self.up() && seconds() - self.seen.load(Relaxed) < THERE
    }

    pub fn ring(&self) {
        self.news.send_replace(());
    }
}

/// The secret part of the address. Not the ntfy topic, which that service knows.
fn door(key: &Key) -> String {
    key.topic("home")
}

pub type Answer = Response<Whole<Bytes>>;
pub type Take = Arc<dyn Fn(Value) + Send + Sync>;

pub fn answer(code: StatusCode, body: String) -> Answer {
    let mut r = Response::new(Whole::new(Bytes::from(body)));
    *r.status_mut() = code;
    r.headers_mut().insert("cache-control", hyper::header::HeaderValue::from_static("no-store"));
    r
}

/// Takes the same time however much of the guess is right.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |x, (a, b)| x | (a ^ b)) == 0
}

async fn handle(app: Arc<App>, take: Take, r: Request<Incoming>) -> Answer {
    let nobody = || answer(StatusCode::NOT_FOUND, String::new());
    let path = r.uri().path().to_string();
    let Some((key, what)) = path.trim_start_matches('/').split_once('/') else { return nobody() };
    if !same(key, &door(&app.phone.key)) {
        let (key, what) = (key.to_string(), what.to_string());
        return crate::web::handle(app, &*take, &key, &what, r).await;
    }
    match (r.method(), what) {
        (&Method::GET, "ok") => answer(StatusCode::OK, "ok".into()),
        (&Method::GET, "down") => {
            let q = r.uri().query().unwrap_or("");
            let since = q.split('&').find_map(|x| x.strip_prefix("since=")?.parse().ok()).unwrap_or(0);
            match app.fetch(since, if q.ends_with("&wait=0") { Duration::ZERO } else { HOLD }).await {
                Ok(Some(lines)) => answer(StatusCode::OK, lines),
                Ok(None) => answer(StatusCode::TOO_MANY_REQUESTS, String::new()),
                Err(e) => {
                    note(format!("máy chủ: {}", brief(&e)));
                    answer(StatusCode::INTERNAL_SERVER_ERROR, String::new())
                }
            }
        }
        (&Method::GET, "app") => match app.apk() {
            Some((_, file)) => {
                let mut r = answer(StatusCode::OK, String::new());
                *r.body_mut() = Whole::new(file);
                r.headers_mut().insert("content-type", hyper::header::HeaderValue::from_static("application/vnd.android.package-archive"));
                r
            }
            None => nobody(),
        },
        (&Method::POST, "up") => {
            let body = tokio::time::timeout(Duration::from_secs(15), Limited::new(r.into_body(), BODY).collect()).await;
            let Some(body) = body.ok().and_then(Result::ok).and_then(|b| String::from_utf8(b.to_bytes().to_vec()).ok()) else {
                return answer(StatusCode::BAD_REQUEST, String::new());
            };
            // Only the paired phone can write something that opens.
            let opened = app.phone.key.open(TO_PC, &body, &mut app.host.parts.lock().unwrap());
            let Ok(msg) = opened else { return answer(StatusCode::FORBIDDEN, String::new()) };
            if let Some(mut v) = msg {
                let at = v.get("at").and_then(Value::as_i64);
                if let Some(m) = v.as_object_mut() {
                    m.insert("age".into(), age(at, 0, seconds()).into());
                }
                take(v);
            }
            answer(StatusCode::OK, "{}".into())
        }
        _ => nobody(),
    }
}

/// Answers on this computer only. The tunnel is the one door to it.
pub async fn serve(app: Arc<App>, l: &TcpListener, take: Take) -> Result<()> {
    let slots = Arc::new(Semaphore::new(64));
    loop {
        let (sock, _) = l.accept().await?;
        let Ok(slot) = slots.clone().try_acquire_owned() else { continue };
        let _ = sock.set_nodelay(true);
        let (app, take) = (app.clone(), take.clone());
        tokio::spawn(async move {
            serve_one(sock, app, take, false).await;
            drop(slot);
        });
    }
}

/// One connection, with the same limits wherever it comes from. Another of the owner's computers gets the page's door
/// alone and one request per stream.
pub(crate) async fn serve_one<T>(io: T, app: Arc<App>, take: Take, page_only: bool)
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let one = service_fn(|r| {
        let (app, take) = (app.clone(), take.clone());
        async move { Ok::<_, Infallible>(if page_only { page(app, take, r).await } else { handle(app, take, r).await }) }
    });
    let _ = http1::Builder::new().timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(30)).max_buf_size(16384)
        .keep_alive(!page_only).serve_connection(TokioIo::new(io), one).await;
}

async fn page(app: Arc<App>, take: Take, r: Request<Incoming>) -> Answer {
    let path = r.uri().path().to_string();
    let Some((key, what)) = path.trim_start_matches('/').split_once('/') else { return answer(StatusCode::NOT_FOUND, String::new()) };
    let (key, what) = (key.to_string(), what.to_string());
    crate::web::handle(app, &*take, &key, &what, r).await
}

/// The version in the name of an app file: DeskDive-0.7.0.apk.
fn version(p: &Path) -> Option<[u32; 3]> {
    let name = p.file_name()?.to_str()?.strip_prefix("DeskDive-")?.strip_suffix(".apk")?;
    let n: Vec<u32> = name.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}

impl App {
    /// The newest phone app in the folder `app` beside the database, and what the phone needs to know of it. The sum
    /// travels inside the encryption, so the phone takes this very file and no other.
    pub fn apk(&self) -> Option<(Value, Bytes)> {
        let (v, path) = std::fs::read_dir(self.data.join("app")).ok()?.flatten().filter_map(|f| Some((version(&f.path())?, f.path()))).max()?;
        let at = path.metadata().and_then(|m| m.modified()).ok()?;
        let mut kept = self.host.apk.lock().unwrap();
        if let Some((p, t, what, file)) = &*kept
            && (p, t) == (&path, &at)
        {
            return Some((what.clone(), file.clone()));
        }
        let file = Bytes::from(std::fs::read(&path).ok()?);
        let sum: String = Sha256::digest(&file).iter().map(|b| format!("{b:02x}")).collect();
        let what = json!({"version":format!("{}.{}.{}", v[0], v[1], v[2]),"size":file.len(),"sum":sum});
        *kept = Some((path, at, what.clone(), file.clone()));
        Some((what, file))
    }

    /// Messages after `since`, one JSON per line behind a line with this computer's clock. Without any it waits for the
    /// first one. The tunnel holds an answer back until it is complete, so each one ends here. None when too many wait.
    pub async fn fetch(&self, since: i64, hold: Duration) -> Result<Option<String>> {
        let Ok(_slot) = self.host.polls.try_acquire() else { return Ok(None) };
        let mut news = self.host.news.subscribe();
        let back = !self.host.direct();
        self.host.seen.store(seconds(), Relaxed);
        if back {
            // What it heard over ntfy, such as how few messages are left there, no longer holds.
            self.pong().await?;
        }
        let since = self.db().hosted_until(since)?;
        let until = tokio::time::Instant::now() + hold;
        let rows = loop {
            let rows = self.db().hosted(since, 200)?;
            if !rows.is_empty() || tokio::time::timeout_at(until, news.changed()).await.is_err() {
                break rows;
            }
        };
        let mut out = format!("{}\n", json!({"event":"open","time":seconds()}));
        for (id, body, at) in rows {
            out += &format!("{}\n", json!({"event":"message","id":id.to_string(),"time":at,"message":body}));
        }
        // An answer to somebody who stopped listening proves nothing, but the next question comes only from one who heard it.
        Ok(Some(out))
    }

    /// Sends over ntfy too what matters and was not fetched, or everything while the phone itself comes that way.
    pub async fn copy_out(&self) -> Result<()> {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            self.copy_once().await?;
        }
    }

    pub async fn copy_once(&self) -> Result<()> {
        if self.host.direct() && self.db().waiting_copies(COPY, true)?.is_empty() {
            return Ok(());
        }
        let far = seconds() - self.host.far.load(Relaxed) < 600 && self.host.far.load(Relaxed) > self.host.seen.load(Relaxed);
        let age = if far || !self.host.up() { 0 } else { COPY };
        let loud = !far || self.left() <= LOW;
        let rows = self.db().waiting_copies(age, loud)?;
        for (id, body) in rows {
            // The free relay is nearly full. Nothing is lost: the phone fetches it here.
            if self.left() <= SPARE {
                return Ok(());
            }
            match self.phone.post(TO_PHONE, &body).await {
                Ok(()) => self.db().copied(id)?,
                Err(e) if e.downcast_ref::<Full>().is_some_and(|f| f.daily) => {
                    self.db().every("relay_full", 0)?;
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Tells the phone the address over ntfy. False when that did not work now.
    async fn announce(&self) -> bool {
        let Some(url) = self.host.url.lock().unwrap().clone() else { return true };
        match self.phone.send(TO_PHONE, &json!({"type":"home","url":url,"at":now()})).await {
            Ok(()) => {
                self.host.told.store(seconds(), Relaxed);
                true
            }
            Err(e) => {
                note(format!("chưa báo được địa chỉ mới cho điện thoại: {}", brief(&e)));
                false
            }
        }
    }

    /// The phone wrote over ntfy, so it may not know the way here.
    pub async fn wrote_far(&self) {
        self.host.far.store(seconds(), Relaxed);
        if self.host.up() && seconds() - self.host.told.load(Relaxed) > 120 {
            self.announce().await;
        }
    }

    async fn reachable(&self, url: &str) -> bool {
        // Its questions come through the tunnel, so it works.
        if self.host.direct() {
            return true;
        }
        let r = self.phone.http.get(format!("{url}/{}/ok", door(&self.phone.key))).timeout(Duration::from_secs(10)).send().await;
        r.is_ok_and(|r| r.status().is_success())
    }

    /// One life of the tunnel program. Returns when it ended or its address stopped working.
    pub async fn tunnel(&self, exe: PathBuf, port: u16) -> Result<()> {
        // The owner's own Cloudflare settings must not mix with this.
        let cfg = self.data.join("tunnel.yml");
        std::fs::write(&cfg, "no-autoupdate: true\n")?;
        let mut c = Command::new(exe);
        // Office networks often block QUIC, which it would try first.
        c.arg("tunnel").arg("--config").arg(&cfg).args(["--no-autoupdate", "--protocol", "http2", "--metrics", "127.0.0.1:0", "--url", &format!("http://127.0.0.1:{port}")]);
        let (mut child, _job) = crate::job::spawn(c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()))?;
        let mut lines = BufReader::new(child.stderr.take().context("thiếu đầu ra")?).lines();
        let ready = async {
            let mut url = None;
            while let Some(l) = lines.next_line().await? {
                url = url.or_else(|| address(&l));
                if let Some(url) = url.as_ref().filter(|_| l.contains("Registered tunnel connection")) {
                    return Ok(url.clone());
                }
            }
            bail!("cloudflared tắt ngay khi mở")
        };
        let url: String = tokio::time::timeout(Duration::from_secs(90), ready).await.map_err(|_| anyhow!("cloudflared không nối được"))??;
        // It goes on writing, and would stop when nobody reads.
        tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
        // Asked for too early, the name counts as missing for minutes.
        tokio::time::sleep(Duration::from_secs(5)).await;
        let (mut bad, mut told, mut wait, mut tried) = (0, false, 30, 0);
        let mut others = crate::remote::Others::default();
        let out = loop {
            if let Some(end) = child.try_wait()? {
                break Err(anyhow!("cloudflared tắt với mã {}", end.code().unwrap_or(-1)));
            }
            if self.reachable(&url).await {
                bad = 0;
                let new = self.host.url.lock().unwrap().replace(url.clone()).is_none();
                if new {
                    note("máy chủ tại máy này đã nối ra ngoài");
                    self.db().set_meta("home_url", &url)?;
                }
                // It asks here already, so it knows the address.
                told |= self.host.direct();
                let quiet = seconds() - self.host.seen.load(Relaxed).max(self.host.told.load(Relaxed)) > AGAIN;
                if new || (quiet || !told) && seconds() - tried >= wait {
                    told = self.announce().await;
                    // Refused for the day, it will not work half a minute later.
                    (tried, wait) = (seconds(), if told { 30 } else { (wait * 2).min(600) });
                }
                self.keep_others(&mut others, &url).await;
            } else {
                bad += 1;
                if bad == 3 && self.host.url.lock().unwrap().take().is_some() {
                    note("đường ra ngoài không trả lời, tạm gửi qua ntfy");
                }
                if bad > 12 {
                    break Err(anyhow!("đường ra ngoài không trả lời"));
                }
            }
            tokio::time::sleep(Duration::from_secs(if self.host.up() && bad == 0 { 30 } else { 10 })).await;
        };
        *self.host.url.lock().unwrap() = None;
        out
    }
}

/// Keeps a tunnel open. A new one is asked for less and less often, because Cloudflare limits that.
pub async fn keep_tunnel(app: Arc<App>, port: u16) -> Result<()> {
    let mut wait = 5;
    loop {
        let Some(exe) = cloudflared(&app.cfg) else {
            let new = app.db().every("no_tunnel", 30 * 86400)?;
            if new {
                app.tell("⚠️ Máy tính thiếu chương trình cloudflared nên tôi vẫn phải gửi qua ntfy.sh, có giới hạn số tin mỗi ngày. Cài cloudflared xong là tôi tự chuyển.").await?;
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
            continue;
        };
        let began = std::time::Instant::now();
        if let Err(e) = app.tunnel(exe, port).await {
            note(format!("đường ra ngoài: {}; mở lại sau {wait} giây", brief(&e)));
        }
        *app.host.url.lock().unwrap() = None;
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = if began.elapsed() > Duration::from_secs(1800) { 5 } else { (wait * 2).min(600) };
    }
}

pub fn cloudflared(cfg: &crate::config::Config) -> Option<PathBuf> {
    let fixed = [r"C:\Program Files (x86)\cloudflared\cloudflared.exe", r"C:\Program Files\cloudflared\cloudflared.exe"].map(PathBuf::from);
    cfg.cloudflared.iter().cloned().chain(fixed).find(|p| p.is_file())
        .or_else(|| crate::claude::in_path(&std::env::var_os("PATH")?, "cloudflared.exe"))
}

/// The address in a line of cloudflared's output.
pub fn address(line: &str) -> Option<String> {
    line.split_whitespace().find_map(|w| {
        let name = w.strip_prefix("https://")?.strip_suffix(".trycloudflare.com")?;
        (name != "api" && !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')).then(|| w.to_string())
    })
}
