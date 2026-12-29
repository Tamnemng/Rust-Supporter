//! RSP's end of the line (see assistant/src/line.rs). Slack's real page stays open in a hidden view; line.js in that
//! page answers the assistant's orders and passes on what its socket hears. This side only carries lines between the
//! page and the assistant's two named pipes, with plain threads, and connects again after a loss. Token and cookie
//! never come here: line.js takes them out, and anything that still looks like one is taken out again below.
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    os::windows::io::AsRawHandle,
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
    time::{Duration, Instant},
};

/// The initialization script of the line's view: main frame only, and it does nothing outside https://app.slack.com.
pub const JS: &str = include_str!("line.js");
/// The longest line either way, as in the assistant.
const MOST: usize = 8 * 1024 * 1024;
const ERROR_PIPE_BUSY: i32 = 231;

/// RSP_LINE, or "rsp-line-" and a hash of the user name. The assistant works it out the same way.
pub fn name() -> String {
    std::env::var("RSP_LINE").ok().filter(|n| fit(n)).unwrap_or_else(own)
}

fn own() -> String {
    use sha2::{Digest, Sha256};
    let who = std::env::var("USERNAME").unwrap_or_default().to_lowercase();
    let h = Sha256::digest(who.as_bytes());
    format!("rsp-line-{}", h[..8].iter().map(|b| format!("{b:02x}")).collect::<String>())
}

fn fit(n: &str) -> bool {
    (1..=80).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn path(name: &str, way: &str) -> String {
    format!(r"\\.\pipe\{name}-{way}")
}

/// How an order of the assistant is handed to the page.
pub fn script(order: &str) -> String {
    format!("window.__rspLine&&window.__rspLine({order})")
}

/// Takes out whatever looks like a Slack token or cookie: "xox", a letter, "-" and at least 20 more.
pub fn scrub(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut last, mut at) = (String::with_capacity(s.len()), 0, 0);
    while let Some(k) = s[at..].find("xox") {
        let i = at + k;
        let mut end = i + 5;
        if b.len() > i + 4 && b[i + 3].is_ascii_lowercase() && b[i + 4] == b'-' {
            while end < b.len() && (b[end].is_ascii_alphanumeric() || b[end] == b'-') {
                end += 1;
            }
            if end - (i + 5) >= 20 {
                out.push_str(&s[last..i]);
                last = end;
                at = end;
                continue;
            }
        }
        at = i + 3;
    }
    out.push_str(&s[last..]);
    out
}

fn word(v: &Value) -> &str {
    v.as_str().filter(|x| x.len() <= 40 && x.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("")
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetTokenInformation(token: *mut c_void, class: i32, data: *mut c_void, size: u32, used: *mut u32) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn GetSecurityInfo(handle: *mut c_void, kind: i32, info: u32, owner: *mut *mut c_void, group: *mut *mut c_void, dacl: *mut *mut c_void, sacl: *mut *mut c_void, descriptor: *mut *mut c_void) -> u32;
    fn EqualSid(a: *mut c_void, b: *mut c_void) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

/// The pipe belongs to this Windows user, so it is the assistant's and not another user's program on its name.
fn mine(f: &File) -> io::Result<()> {
    const TOKEN_USER: i32 = 1;
    const TOKEN: *mut c_void = -4isize as *mut c_void;
    const SE_KERNEL_OBJECT: i32 = 6;
    const OWNER: u32 = 1;
    let mut data = [0usize; 2 + 68usize.div_ceil(size_of::<usize>())];
    let mut used = 0;
    // SAFETY: the buffer is aligned and holds TOKEN_USER with any SID. The owner SID belongs to `descriptor`, which is
    // freed after the comparison. The handle stays open meanwhile.
    unsafe {
        if GetTokenInformation(TOKEN, TOKEN_USER, data.as_mut_ptr().cast(), size_of_val(&data) as u32, &mut used) == 0 {
            return Err(io::Error::last_os_error());
        }
        let me = *data.as_ptr().cast::<*mut c_void>();
        let (mut owner, mut descriptor) = (null_mut(), null_mut());
        let e = GetSecurityInfo(f.as_raw_handle().cast(), SE_KERNEL_OBJECT, OWNER, &mut owner, null_mut(), null_mut(), null_mut(), &mut descriptor);
        if e != 0 {
            return Err(io::Error::from_raw_os_error(e as i32));
        }
        let same = !owner.is_null() && EqualSid(owner, me) != 0;
        LocalFree(descriptor);
        if !same {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

fn open(path: &str, write: bool) -> io::Result<File> {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut o = OpenOptions::new();
        if write { o.write(true) } else { o.read(true) };
        match o.open(path) {
            Ok(f) => {
                mine(&f)?;
                return Ok(f);
            }
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < until => thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e),
        }
    }
}

/// A line of at most `most` bytes, without its end. None at the end of the pipe.
fn line_of(r: &mut impl BufRead, most: usize) -> io::Result<Option<Vec<u8>>> {
    let mut out = vec![];
    loop {
        let buf = r.fill_buf()?;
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

/// A word the assistant says back in its hello, so that both pipes belong to the same connection.
fn key() -> String {
    use sha2::{Digest, Sha256};
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let here = &t as *const u128 as usize;
    let h = Sha256::digest(format!("{t}:{}:{here}:{:?}", std::process::id(), thread::current().id()).as_bytes());
    h[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn connect(name: &str) -> io::Result<(File, BufReader<File>)> {
    let mut up = open(&path(name, "up"), true)?;
    let key = key();
    up.write_all(format!("{}\n", json!({"t":"hello","key":key})).as_bytes())?;
    let mut down = BufReader::new(open(&path(name, "down"), false)?);
    let hello = line_of(&mut down, 4096)?.ok_or(io::ErrorKind::UnexpectedEof)?;
    let v: Value = serde_json::from_slice(&hello).map_err(|_| io::ErrorKind::InvalidData)?;
    if v["t"] != "hello" || v["key"] != key.as_str() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((up, down))
}


#[derive(Default)]
struct Inner {
    out: Option<mpsc::Sender<String>>,
    /// What the page said last of the sign-in and of its socket, said again to an assistant that connects.
    who: Option<String>,
    sock: Option<String>,
    signed_in: bool,
}

/// The line, shared by the view's handlers and the threads.
#[derive(Clone, Default)]
pub struct Line(Arc<Mutex<Inner>>);

impl Line {
    /// Starts connecting to the assistant, and again after every loss. `order` gets each order as a script for the
    /// line's view; it has to be run there on the window's thread.
    pub fn start(order: impl Fn(String) + Send + 'static) -> Line {
        let line = Line::default();
        let me = line.clone();
        thread::spawn(move || {
            let name = name();
            loop {
                if let Ok((up, down)) = connect(&name) {
                    me.run(up, down, &order);
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
        line
    }

    /// The owner is signed in in Slack's page.
    pub fn signed_in(&self) -> bool {
        self.lock().signed_in
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn run(&self, mut up: File, mut down: BufReader<File>, order: &impl Fn(String)) {
        let (put, queue) = mpsc::channel::<String>();
        {
            let mut i = self.lock();
            for l in [i.who.clone(), i.sock.clone()].into_iter().flatten() {
                let _ = put.send(l);
            }
            i.out = Some(put);
        }
        // Its own thread, since a pipe handle that is reading cannot write at the same time.
        let writer = thread::spawn(move || {
            for l in queue {
                if up.write_all(l.as_bytes()).and_then(|()| up.write_all(b"\n")).is_err() {
                    break;
                }
            }
        });
        while let Ok(Some(l)) = line_of(&mut down, MOST) {
            self.ordered(&l, order);
        }
        self.lock().out = None;
        let _ = writer.join();
    }

    /// One order of the assistant. Only the kinds line.js knows; when nobody is signed in it is answered here at once.
    fn ordered(&self, l: &[u8], order: &impl Fn(String)) {
        let Ok(v) = serde_json::from_slice::<Value>(l) else { return };
        let Some(id) = v["id"].as_u64() else { return };
        if !matches!(v["do"].as_str(), Some("api" | "file" | "piece" | "put" | "who")) {
            return self.say(&json!({"t":"re","id":id,"ok":false,"sent":false,"error":"unknown"}));
        }
        if !self.lock().signed_in {
            return self.say(&json!({"t":"re","id":id,"ok":false,"sent":false,"error":"signed_out"}));
        }
        order(script(&v.to_string()));
    }

    fn say(&self, v: &Value) {
        let l = scrub(&v.to_string());
        if l.len() <= MOST && let Some(o) = &self.lock().out {
            let _ = o.send(l);
        }
    }

    /// A message of the line's view, from its ipc handler, only for the main frame of https://app.slack.com. True when
    /// it was the line's; anything else is left to the caller.
    pub fn page(&self, body: &str) -> bool {
        if body.len() > MOST + 64 {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(body) else { return false };
        let Some(m) = v.get("line").filter(|m| m.is_object()) else { return false };
        let one = match m["t"].as_str().unwrap_or("") {
            "who" => {
                let on = m["signed_in"] == true;
                let w = json!({"t":"who","signed_in":on,"team":word(&m["team"]),"user":word(&m["user"])});
                let mut i = self.lock();
                (i.signed_in, i.who) = (on, Some(w.to_string()));
                w
            }
            "sock" => {
                let w = json!({"t":"sock","open":m["open"] == true});
                self.lock().sock = Some(w.to_string());
                w
            }
            "frame" => match m["text"].as_str() {
                Some(t) => json!({"t":"frame","text":t}),
                None => return true,
            },
            "re" if m["id"].as_u64().is_some() => m.clone(),
            _ => return true,
        };
        self.say(&one);
        true
    }

    /// The line's view goes to this address. Anywhere but Slack's client counts as signed out until line.js says more.
    pub fn moved(&self, url: &str) {
        let inside = url == "https://app.slack.com/client" || url.starts_with("https://app.slack.com/client/") || url.starts_with("https://app.slack.com/client?");
        if !inside {
            self.page(&json!({"line":{"t":"sock","open":false}}).to_string());
            self.page(&json!({"line":{"t":"who","signed_in":false,"team":"","user":""}}).to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_looks_like_a_token_is_taken_out() {
        let t = format!("xoxc-{}", "1234567890-abcdefghij-XYZ");
        assert_eq!(scrub(&format!(r#"{{"a":"{t}","b":"xoxd-{}"}}"#, "q".repeat(30))), r#"{"a":"","b":""}"#);
        for keep in ["xoxo-love", "xoxb-short", "abc xox", "xoxc", "đã xoxc-ngắn"] {
            assert_eq!(scrub(keep), keep);
        }
    }

    #[test]
    fn only_the_line_s_own_messages_are_taken() {
        let l = Line::default();
        assert!(!l.page(r#"{"what":"at","chat":"C1"}"#) && !l.page("nope") && !l.page(r#"{"line":"x"}"#));
        assert!(l.page(r#"{"line":{"t":"who","signed_in":true,"team":"T1","user":"U1"}}"#));
        assert!(l.lock().signed_in);
        // Nothing but ids about who it is.
        assert!(l.page(r#"{"line":{"t":"who","signed_in":true,"team":"<b>","user":"U1","token":"xoxc-1"}}"#));
        let said = |s: &Option<String>| serde_json::from_str::<Value>(s.as_deref().unwrap_or("")).unwrap_or_default();
        assert_eq!(said(&l.lock().who), json!({"t":"who","signed_in":true,"team":"","user":"U1"}));
        l.moved("https://app.slack.com/signin");
        assert!(!l.lock().signed_in);
        assert_eq!(said(&l.lock().sock), json!({"t":"sock","open":false}));
        assert_eq!(script(r#"{"id":1}"#), r#"window.__rspLine&&window.__rspLine({"id":1})"#);
    }
}
