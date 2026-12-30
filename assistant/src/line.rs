//! The line: Slack's own page (https://app.slack.com/client) stays open, hidden, in RSP, where the owner signed in, and
//! everything said to Slack goes through that page. Token and cookie stay in the page: they never come here, into a
//! log, or over the pipes.
//!
//! RSP and the assistant talk over two named pipes, one for each way, with one JSON object per line. The assistant is
//! the server: one client at a time, only on this computer and only for the same Windows user.
//! From RSP: `{"t":"hello","key"}` first, then `{"t":"who","signed_in","team","user"}`, `{"t":"sock","open"}`,
//! `{"t":"frame","text"}` and answers `{"t":"re","id",...}`. To RSP: the hello again, then orders `{"id","do",...}`.
use crate::{log::note, slack::{FILE, LOAD, Unreached, too_big}};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::{CStr, c_void},
    io,
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard, atomic::{AtomicBool, Ordering::SeqCst}},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::{Notify, mpsc, oneshot},
};

/// How long Slack's page may take to say who is signed in.
const OPENING: Duration = Duration::from_secs(15);
/// What an order says when RSP is not there to take it. Nothing reached Slack then.
pub const AWAY: &str = "chưa đăng nhập Slack trong RSP, hoặc RSP chưa mở";
/// An order went out and no answer came: Slack may or may not have done it.
const UNCLEAR: &str = "RSP không trả lời kịp, chưa rõ Slack đã nhận hay chưa";
/// The longest line either way.
pub const MOST: usize = 8 * 1024 * 1024;
/// How long one order may take.
pub const LIMIT: Duration = Duration::from_secs(30);
/// How long fetching one file may take: 50 MB through the page and back here in pieces.
pub const FETCH: Duration = Duration::from_secs(180);
/// Files go in pieces of this many bytes, as base64.
pub const PART: usize = 256 * 1024;

/// The pipes' name: RSP_LINE, or one of this Windows user's own.
#[cfg(not(test))]
pub fn name() -> String {
    std::env::var("RSP_LINE").ok().filter(|n| fit(n)).unwrap_or_else(own)
}

/// Tests never meet the line of a real RSP, nor each other's.
#[cfg(test)]
pub fn name() -> String {
    // The page to look at with the owner's own Slack names the line of its RSP.
    if let Ok(n) = std::env::var("RSP_LINE") {
        return n;
    }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("rsp-line-test-{}-{}", std::process::id(), N.fetch_add(1, SeqCst))
}

/// "rsp-line-" and a hash of the user name. RSP works it out the same way.
#[cfg_attr(test, allow(dead_code))]
pub fn own() -> String {
    use sha2::{Digest, Sha256};
    let who = std::env::var("USERNAME").unwrap_or_default().to_lowercase();
    let h = Sha256::digest(who.as_bytes());
    format!("rsp-line-{}", h[..8].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

#[cfg_attr(test, allow(dead_code))]
pub fn fit(n: &str) -> bool {
    (1..=80).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// "up" carries what RSP says, "down" what the assistant says.
pub fn path(name: &str, way: &str) -> String {
    format!(r"\\.\pipe\{name}-{way}")
}

#[repr(C)]
struct Attrs {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(token: *mut c_void, class: i32, data: *mut c_void, size: u32, used: *mut u32) -> i32;
    fn ConvertSidToStringSidA(sid: *mut c_void, text: *mut *mut u8) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl: *const u8, revision: u32, descriptor: *mut *mut c_void, size: *mut u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

/// The SID of the user this runs as, as text. The same way as DeskDive's own pipe in src/daemon/ipc/windows.rs.
fn user_sid() -> io::Result<String> {
    const TOKEN_USER: i32 = 1;
    // GetCurrentProcessToken().
    const TOKEN: *mut c_void = -4isize as *mut c_void;
    let mut data = [0usize; 2 + 68usize.div_ceil(size_of::<usize>())];
    let mut used = 0;
    // SAFETY: the buffer is aligned and large enough for TOKEN_USER with the largest SID, and lives through the calls.
    // The text Windows allocates is freed right after it is copied.
    unsafe {
        if GetTokenInformation(TOKEN, TOKEN_USER, data.as_mut_ptr().cast(), size_of_val(&data) as u32, &mut used) == 0 {
            return Err(io::Error::last_os_error());
        }
        let sid = *data.as_ptr().cast::<*mut c_void>();
        let mut text = null_mut();
        if ConvertSidToStringSidA(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let user = CStr::from_ptr(text.cast()).to_string_lossy().into_owned();
        LocalFree(text.cast());
        Ok(user)
    }
}

/// One end of one pipe. Only one instance, only the user in `sddl`, never over the network. `first_pipe_instance`
/// makes it fail when another program holds the name already.
fn create(path: &str, sddl: &str, inbound: bool) -> io::Result<NamedPipeServer> {
    let mut attrs = Attrs { length: size_of::<Attrs>() as u32, descriptor: null_mut(), inherit: 0 };
    // SAFETY: `sddl` ends with NUL. attrs and the descriptor stay valid until the pipe is made, then it is freed.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorA(sddl.as_ptr(), 1, &mut attrs.descriptor, null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut o = ServerOptions::new();
        o.first_pipe_instance(true).reject_remote_clients(true).max_instances(1);
        if inbound { o.access_outbound(false) } else { o.access_inbound(false) };
        let made = o.create_with_security_attributes_raw(path, (&raw mut attrs).cast());
        LocalFree(attrs.descriptor);
        made
    }
}

/// A line of at most `most` bytes, without its end. None at the end of the pipe; an error for a longer line.
async fn line_of<R: AsyncBufRead + Unpin>(r: &mut R, most: usize) -> io::Result<Option<Vec<u8>>> {
    let mut out = vec![];
    loop {
        let buf = r.fill_buf().await?;
        if buf.is_empty() {
            return Ok(None);
        }
        let (take, end) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (i, true),
            None => (buf.len(), false),
        };
        if out.len() + take > most {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "dòng quá dài"));
        }
        out.extend_from_slice(&buf[..take]);
        r.consume(take + usize::from(end));
        if end {
            return Ok(Some(out));
        }
    }
}

/// What RSP says of the page: whether the owner is signed in there, and as whom. Ids only, never the token.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Who {
    pub signed_in: bool,
    pub team: String,
    pub user: String,
}

/// What came from the page's socket, or that the line broke and what follows may have gaps.
#[derive(Debug)]
pub enum Ev {
    Frame(String),
    Gone,
}

/// An answer of Slack, as the page got it.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: String,
}

struct Wait {
    done: oneshot::Sender<Value>,
    parts: Vec<String>,
    size: usize,
    /// The largest file the order asked for, 0 for an order that gets no pieces.
    most: usize,
}

#[derive(Default)]
struct Inner {
    out: Option<mpsc::Sender<String>>,
    next: u64,
    waits: HashMap<u64, Wait>,
    who: Who,
    open: bool,
    /// Since when RSP is there.
    came: Option<Instant>,
    /// The team and user the assistant knew last, to notice another sign-in.
    used: (String, String),
}

pub struct Line {
    name: String,
    serving: AtomicBool,
    inner: Mutex<Inner>,
    /// Told when RSP comes or goes, signs in or out, or the socket opens or closes. One listener: the life of Slack.
    pub changed: Notify,
    ev: mpsc::Sender<Ev>,
    events: tokio::sync::Mutex<mpsc::Receiver<Ev>>,
    /// Frames were dropped because nobody took them in time.
    lost: AtomicBool,
    born: Instant,
}


impl Line {
    pub fn new(name: String) -> Self {
        let (ev, rx) = mpsc::channel(4096);
        Self { name, serving: AtomicBool::new(false), inner: Default::default(), changed: Notify::new(), ev, events: tokio::sync::Mutex::new(rx), lost: AtomicBool::new(false), born: Instant::now() }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(test)]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn serving(&self) -> bool {
        self.serving.load(SeqCst)
    }

    /// RSP is connected.
    #[cfg(test)]
    pub fn up(&self) -> bool {
        self.inner().out.is_some()
    }

    /// RSP is there, the owner is signed in in its page, and the page's socket is open.
    pub fn ready(&self) -> bool {
        let i = self.inner();
        i.out.is_some() && i.who.signed_in && i.open
    }

    /// Not there yet, but on its way: the owner is signed in, or RSP only just opened and its page has not looked yet.
    pub fn coming(&self) -> bool {
        let i = self.inner();
        i.who.signed_in || i.came.unwrap_or(self.born).elapsed() < OPENING
    }

    /// Whether frames were dropped since the last look.
    pub fn take_lost(&self) -> bool {
        self.lost.swap(false, SeqCst)
    }

    /// Another team or user than the last time this was asked.
    pub fn switched(&self) -> bool {
        let mut i = self.inner();
        let now = (i.who.team.clone(), i.who.user.clone());
        let was = std::mem::replace(&mut i.used, now.clone());
        !was.0.is_empty() && was != now
    }

    /// What came from the page's socket. Only the life of Slack takes them.
    pub async fn events(&self) -> tokio::sync::MutexGuard<'_, mpsc::Receiver<Ev>> {
        self.events.lock().await
    }

    /// Opens the pipes, once. Fails when another program holds the name.
    pub fn serve(self: &Arc<Self>) -> Result<()> {
        if self.serving.compare_exchange(false, true, SeqCst, SeqCst).is_err() {
            return Ok(());
        }
        let made = user_sid().map(|u| format!("O:{u}D:P(A;;GA;;;{u})\0")).and_then(|sddl| Ok((self.pair(&sddl)?, sddl)));
        match made {
            Ok((first, sddl)) => {
                let me = self.clone();
                tokio::spawn(async move { me.run(first, sddl).await });
                Ok(())
            }
            Err(e) => {
                self.serving.store(false, SeqCst);
                note(format!("đường nối với RSP: {e}"));
                bail!("chưa mở được đường nối với RSP, có thể một chương trình khác đang giữ nó")
            }
        }
    }

    fn pair(&self, sddl: &str) -> io::Result<(NamedPipeServer, NamedPipeServer)> {
        let up = create(&path(&self.name, "up"), sddl, true)?;
        let down = create(&path(&self.name, "down"), sddl, false)?;
        Ok((up, down))
    }

    async fn run(self: Arc<Self>, first: (NamedPipeServer, NamedPipeServer), sddl: String) {
        let mut next = Some(first);
        loop {
            let (up, down) = match next.take() {
                Some(p) => p,
                None => match self.pair(&sddl) {
                    Ok(p) => p,
                    Err(e) => {
                        note(format!("đường nối với RSP: {e}"));
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                },
            };
            if let Err(e) = self.one(up, down).await {
                note(format!("RSP ngắt đường nối: {e}"));
            }
            self.lost_client();
        }
    }

    /// One client from its hello until it goes.
    async fn one(&self, up: NamedPipeServer, mut down: NamedPipeServer) -> io::Result<()> {
        up.connect().await?;
        let mut from = BufReader::new(up);
        let hello = tokio::time::timeout(Duration::from_secs(5), line_of(&mut from, 4096)).await.map_err(|_| io::ErrorKind::TimedOut)??.ok_or(io::ErrorKind::UnexpectedEof)?;
        let v: Value = serde_json::from_slice(&hello).map_err(|_| io::ErrorKind::InvalidData)?;
        let key = v["key"].as_str().filter(|k| v["t"] == "hello" && (8..=128).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).ok_or(io::ErrorKind::InvalidData)?.to_string();
        tokio::time::timeout(Duration::from_secs(5), down.connect()).await.map_err(|_| io::ErrorKind::TimedOut)??;
        down.write_all(format!("{}\n", json!({"t":"hello","key":key})).as_bytes()).await?;
        let (put, mut queue) = mpsc::channel::<String>(64);
        {
            let mut i = self.inner();
            (i.out, i.came) = (Some(put), Some(Instant::now()));
        }
        self.changed.notify_one();
        let write = async {
            while let Some(l) = queue.recv().await {
                down.write_all(l.as_bytes()).await?;
                down.write_all(b"\n").await?;
            }
            Ok::<(), io::Error>(())
        };
        let read = async {
            while let Some(l) = line_of(&mut from, MOST).await? {
                self.heard(&l);
            }
            Ok::<(), io::Error>(())
        };
        tokio::select! {
            r = write => r,
            r = read => r,
        }
    }

    fn gone(&self) {
        if self.ev.try_send(Ev::Gone).is_err() {
            self.lost.store(true, SeqCst);
        }
    }

    fn lost_client(&self) {
        let was = {
            let mut i = self.inner();
            let was = i.out.is_some() && i.who.signed_in && i.open;
            (i.out, i.who, i.open) = (None, Who::default(), false);
            // The senders go, so every order still waiting ends as unclear.
            i.waits.clear();
            was
        };
        if was {
            self.gone();
        }
        self.changed.notify_one();
    }

    /// One line from RSP.
    fn heard(&self, l: &[u8]) {
        let Ok(mut v) = serde_json::from_slice::<Value>(l) else { return };
        let word = |k: &str| v[k].as_str().filter(|x| x.len() <= 40 && x.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("").to_string();
        match v["t"].as_str().unwrap_or("") {
            "who" => {
                let who = Who { signed_in: v["signed_in"] == true, team: word("team"), user: word("user") };
                let gone = {
                    let mut i = self.inner();
                    let was = i.who.signed_in && i.open;
                    let other = i.who != who;
                    i.who = who;
                    was && other
                };
                if gone {
                    self.gone();
                }
                self.changed.notify_one();
            }
            "sock" => {
                let open = v["open"] == true;
                let gone = {
                    let mut i = self.inner();
                    // The socket may open before the page knows who signed in, so it counts by itself.
                    let was = i.who.signed_in && i.open;
                    i.open = open;
                    was && !open
                };
                if gone {
                    self.gone();
                }
                self.changed.notify_one();
            }
            "frame" => {
                if let Some(t) = v["text"].as_str() && self.ev.try_send(Ev::Frame(t.to_string())).is_err() {
                    self.lost.store(true, SeqCst);
                    self.changed.notify_one();
                }
            }
            "re" => {
                let Some(id) = v["id"].as_u64() else { return };
                let mut i = self.inner();
                if v["part"].is_u64() {
                    let Some(d) = v["data"].as_str() else { return };
                    let Some(w) = i.waits.get_mut(&id) else { return };
                    w.size += d.len();
                    // Base64 of the largest file this order asked for, with the padding of every piece.
                    if w.size <= w.most.div_ceil(3) * 4 + 4 * (w.most / PART + 2) {
                        w.parts.push(d.to_string());
                    } else if let Some(w) = i.waits.remove(&id) {
                        let _ = w.done.send(json!({"ok":false,"sent":true,"error":"too_big"}));
                    }
                    return;
                }
                if let Some(w) = i.waits.remove(&id) {
                    v["pieces"] = json!(w.parts);
                    let _ = w.done.send(v);
                }
            }
            _ => {}
        }
    }

    /// Nothing went to Slack: RSP is not there or not signed in.
    fn away(&self) -> anyhow::Error {
        if !self.serving() {
            return anyhow!("chưa nối Slack");
        }
        anyhow::Error::new(Unreached).context(AWAY)
    }

    /// What a failed answer means for whoever asked.
    fn failed(&self, v: &Value) -> anyhow::Error {
        let why = v["error"].as_str().filter(|x| x.len() <= 40 && x.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')).unwrap_or("lỗi");
        let more: String = v["why"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(160).collect();
        note(format!("trang Slack: {why} {more}"));
        match (v["sent"] == false, why) {
            // Uploads; a fetch says its own limit (`file`).
            (_, "too_big") => anyhow!("file lớn hơn {} MB", FILE / 1_000_000),
            (true, "signed_out") => self.away(),
            (true, _) => anyhow!("RSP không làm được việc này ({why})"),
            // It may have reached Slack.
            (false, _) => anyhow!("Slack không trả lời"),
        }
    }

    /// One order to the page, with its answer. Never sent twice: an order whose answer is lost fails as unclear.
    pub async fn order(&self, v: Value) -> Result<Value> {
        self.order_in(v, LIMIT).await
    }

    /// The same with its own time to answer, for what takes longer than an API call.
    async fn order_in(&self, mut v: Value, wait: Duration) -> Result<Value> {
        let most = v["most"].as_u64().map_or(0, |m| usize::try_from(m).unwrap_or(LOAD).min(LOAD));
        let (done, got) = oneshot::channel();
        let (id, out) = {
            let mut i = self.inner();
            let Some(out) = i.out.clone().filter(|_| i.who.signed_in) else {
                drop(i);
                return Err(self.away());
            };
            i.next += 1;
            let id = i.next;
            i.waits.insert(id, Wait { done, parts: vec![], size: 0, most });
            (id, out)
        };
        v["id"] = json!(id);
        let line = v.to_string();
        if line.len() > MOST {
            self.inner().waits.remove(&id);
            bail!("việc gửi qua RSP quá lớn");
        }
        if out.send(line).await.is_err() {
            self.inner().waits.remove(&id);
            return Err(self.away());
        }
        match tokio::time::timeout(wait, got).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => bail!(UNCLEAR),
            Err(_) => {
                self.inner().waits.remove(&id);
                bail!(UNCLEAR)
            }
        }
    }

    /// A Slack method, asked by the page with its own sign-in.
    pub async fn api(&self, method: &str, args: &[(&str, &str)]) -> Result<Answer> {
        if method.is_empty() || method.len() > 100 || !method.bytes().all(|b| b.is_ascii_alphabetic() || b == b'.') {
            bail!("tên việc Slack không hợp lệ");
        }
        if args.iter().any(|(k, _)| k.eq_ignore_ascii_case("token")) {
            bail!("không gửi token qua RSP");
        }
        let args: serde_json::Map<String, Value> = args.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect();
        let v = self.order(json!({"do":"api","method":method,"args":args})).await?;
        if v["ok"] != true {
            return Err(self.failed(&v));
        }
        let status = v["status"].as_u64().and_then(|s| u16::try_from(s).ok()).unwrap_or(0);
        Ok(Answer { status, retry_after: v["retry_after"].as_u64(), body: v["body"].as_str().unwrap_or("").to_string() })
    }

    /// A file on Slack, fetched by the page: its type and bytes, at most `most` and never over LOAD. It comes in pieces,
    /// one line each, so that answers to other orders pass in between.
    pub async fn file(&self, url: &str, most: usize) -> Result<(String, Vec<u8>)> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let most = most.min(LOAD);
        let v = self.order_in(json!({"do":"file","url":url,"most":most}), FETCH).await?;
        if v["ok"] != true && v["error"] == "too_big" {
            bail!(too_big(most));
        }
        if v["ok"] != true {
            return Err(self.failed(&v));
        }
        if !(200..300).contains(&v["status"].as_u64().unwrap_or(0)) {
            bail!("Slack không đưa file này");
        }
        let pieces = v["pieces"].as_array().map_or(&[][..], Vec::as_slice);
        if Some(pieces.len() as u64) != v["parts"].as_u64() {
            bail!("file tải dở dang");
        }
        let mut all = vec![];
        for p in pieces {
            all.extend(STANDARD.decode(p.as_str().unwrap_or("")).map_err(|_| anyhow!("file hỏng"))?);
            if all.len() > most {
                bail!(too_big(most));
            }
        }
        Ok((v["type"].as_str().unwrap_or("").chars().take(200).collect(), all))
    }

    /// Hands a file to the address Slack gave for it, in pieces. The status of the upload.
    pub async fn put(&self, url: &str, data: &[u8]) -> Result<u16> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if data.len() > FILE {
            bail!("file lớn hơn 10 MB");
        }
        let key = crate::sessions::new_id();
        let mut n = 0;
        for c in data.chunks(PART) {
            let v = self.order(json!({"do":"piece","key":key,"n":n,"data":STANDARD.encode(c)})).await?;
            if v["ok"] != true {
                return Err(self.failed(&v));
            }
            n += 1;
        }
        let v = self.order(json!({"do":"put","url":url,"key":key,"parts":n})).await?;
        if v["ok"] != true {
            return Err(self.failed(&v));
        }
        Ok(v["status"].as_u64().and_then(|s| u16::try_from(s).ok()).unwrap_or(0))
    }
}
