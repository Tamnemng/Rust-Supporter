//! The AIs the owner connected, and which one does what. Claude Code keeps its own way in claude.rs; this decides when
//! another AI does a run instead, and talks to the others: their own programs (Antigravity, Codex) or an API key over HTTPS.
//! Keys live only in the Windows Credential Manager ("rsp-ai", one entry per connection). They reach a program only through
//! its environment, a service only in a header, and the page only as "there or not" and their last 4 letters.
use crate::{claude::{self, Claude, Mode}, flow::App, log::note};
use anyhow::{Context, Result, anyhow, bail};
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, atomic::{AtomicBool, Ordering::SeqCst}},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;

pub const SERVICE: &str = "rsp-ai";
const LIST: &str = "ai_list";
const USED: &str = "ai_used";
const TOLD: &str = "ai_told";
const NEW_CONSOLE: u32 = 0x0000_0010;
/// Longest prompt that goes on a command line (Antigravity takes it there). Windows allows about 32 000 letters in all.
const ARG_MAX: usize = 28_000;

// The makers' own pages. Nothing else is ever opened from here.
const GET_CLAUDE: &str = "https://claude.com/product/claude-code";
const GET_AGY: &str = "https://antigravity.google/download";
const GET_CODEX: &str = "https://developers.openai.com/codex/cli";
const KEY_ANTHROPIC: &str = "https://console.anthropic.com/settings/keys";
const KEY_GEMINI: &str = "https://aistudio.google.com/apikey";
const KEY_OPENAI: &str = "https://platform.openai.com/api-keys";
const ANTHROPIC: &str = "https://api.anthropic.com/v1";
const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta";
const OPENAI: &str = "https://api.openai.com/v1";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    ClaudeCli,
    ClaudeKey,
    Agy,
    Codex,
    GeminiKey,
    OpenaiLike,
}

pub const KINDS: [Kind; 6] = [Kind::ClaudeCli, Kind::ClaudeKey, Kind::Agy, Kind::Codex, Kind::GeminiKey, Kind::OpenaiLike];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::ClaudeCli => "claude_cli",
            Kind::ClaudeKey => "claude_key",
            Kind::Agy => "agy",
            Kind::Codex => "codex",
            Kind::GeminiKey => "gemini_key",
            Kind::OpenaiLike => "openai_like",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        KINDS.into_iter().find(|k| k.name() == text)
    }

    fn title(self) -> &'static str {
        match self {
            Kind::ClaudeCli => "Claude Code",
            Kind::ClaudeKey => "Claude bằng khoá API",
            Kind::Agy => "Antigravity",
            Kind::Codex => "Codex",
            Kind::GeminiKey => "Gemini bằng khoá API",
            Kind::OpenaiLike => "Khoá API kiểu OpenAI",
        }
    }

    pub fn keyed(self) -> bool {
        matches!(self, Kind::ClaudeKey | Kind::GeminiKey | Kind::OpenaiLike)
    }

    fn program(self) -> Option<&'static str> {
        match self {
            Kind::ClaudeCli => Some("claude"),
            Kind::Agy => Some("agy"),
            Kind::Codex => Some("codex"),
            _ => None,
        }
    }

    /// Why this AI may not do that, when it may not.
    pub fn can(self, u: Use) -> Result<(), &'static str> {
        match (self, u) {
            (Kind::GeminiKey | Kind::OpenaiLike, Use::Code) => Err("Chỉ trả lời bằng chữ, không sửa được file."),
            (Kind::GeminiKey | Kind::OpenaiLike, Use::Other) => Err("Không làm được việc trên file."),
            _ => Ok(()),
        }
    }

    /// Where the program, or the key, comes from.
    fn page(self) -> &'static str {
        match self {
            Kind::ClaudeCli => GET_CLAUDE,
            Kind::ClaudeKey => KEY_ANTHROPIC,
            Kind::Agy => GET_AGY,
            Kind::Codex => GET_CODEX,
            Kind::GeminiKey => KEY_GEMINI,
            Kind::OpenaiLike => KEY_OPENAI,
        }
    }
}

/// What the owner gives an AI to do.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    Read,
    Reply,
    Suggest,
    Code,
    Other,
}

pub const USES: [Use; 5] = [Use::Read, Use::Reply, Use::Suggest, Use::Code, Use::Other];

impl Use {
    pub fn words(self) -> &'static str {
        match self {
            Use::Read => "Đọc tin và phân loại",
            Use::Reply => "Viết câu trả lời",
            Use::Suggest => "Gợi ý trong ô soạn",
            Use::Code => "Kiểm lệnh agent chạy",
            Use::Other => "Việc khác",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Use::Read => "read",
            Use::Reply => "reply",
            Use::Suggest => "suggest",
            Use::Code => "code",
            Use::Other => "other",
        }
    }

    /// The use a run of Claude Code belongs to. The desktop stays with Claude for now.
    pub fn of(mode: Mode) -> Option<Use> {
        match mode {
            Mode::Read | Mode::Learn => Some(Use::Read),
            Mode::Edit | Mode::Judge | Mode::Vet => Some(Use::Code),
            Mode::Work => Some(Use::Other),
            Mode::Desktop => None,
        }
    }
}

fn yes() -> bool {
    true
}

fn five() -> f64 {
    5.0
}

fn all_uses() -> Vec<Use> {
    USES.to_vec()
}

/// One connection, as it is kept in the store. No key is ever in here.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Conn {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "all_uses")]
    pub uses: Vec<Use>,
    /// Own base address, for `openai_like`.
    #[serde(default)]
    pub base: String,
    /// Most a key may cost in a day, in USD.
    #[serde(default = "five")]
    pub day_usd: f64,
    /// USD for a million tokens in and out, as the owner reads them in the maker's price list.
    #[serde(default)]
    pub price_in: f64,
    #[serde(default)]
    pub price_out: f64,
}

impl Conn {
    pub fn new(id: &str, kind: Kind) -> Self {
        let paid = matches!(kind, Kind::GeminiKey | Kind::OpenaiLike);
        Conn {
            id: id.into(),
            kind,
            name: kind.title().into(),
            model: String::new(),
            on: true,
            uses: USES.into_iter().filter(|u| kind.can(*u).is_ok()).collect(),
            base: String::new(),
            day_usd: 5.0,
            // A guess on the safe side until the owner writes the real price.
            price_in: if paid { 3.0 } else { 0.0 },
            price_out: if paid { 15.0 } else { 0.0 },
        }
    }

    fn base(&self) -> &str {
        match self.kind {
            Kind::OpenaiLike if !self.base.trim().is_empty() => self.base.trim().trim_end_matches('/'),
            Kind::OpenaiLike => OPENAI,
            Kind::GeminiKey => GEMINI,
            _ => ANTHROPIC,
        }
    }

    /// A model on this computer: no key needed, nothing to pay.
    fn local(&self) -> bool {
        self.kind == Kind::OpenaiLike && address(self.base()).is_ok_and(|u| u.scheme() == "http")
    }

    fn does(&self, u: Use) -> bool {
        self.on && self.uses.contains(&u) && self.kind.can(u).is_ok()
    }
}

/// A key. It shows itself to nobody: not in Debug, not in JSON.
#[derive(Clone)]
pub struct Secret(String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }

    fn last4(&self) -> String {
        let all: Vec<char> = self.0.chars().collect();
        all[all.len().saturating_sub(4)..].iter().collect()
    }
}

/// Where keys are kept. Blocks for a moment, so it is called away from the async threads.
pub trait Vault: Send + Sync {
    fn get(&self, id: &str) -> Option<Secret>;
    fn put(&self, id: &str, key: &str) -> Result<()>;
    fn forget(&self, id: &str) -> Result<()>;
}

/// The Windows Credential Manager.
struct Keyring;

impl Vault for Keyring {
    fn get(&self, id: &str) -> Option<Secret> {
        keyring::Entry::new(SERVICE, id).ok()?.get_password().ok().map(Secret)
    }

    fn put(&self, id: &str, key: &str) -> Result<()> {
        keyring::Entry::new(SERVICE, id)?.set_password(key)?;
        Ok(())
    }

    fn forget(&self, id: &str) -> Result<()> {
        match keyring::Entry::new(SERVICE, id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

/// For tests, so that none of them touches the real Credential Manager.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<String, String>>);

impl Vault for Memory {
    fn get(&self, id: &str) -> Option<Secret> {
        self.0.lock().ok()?.get(id).map(|k| Secret(k.clone()))
    }

    fn put(&self, id: &str, key: &str) -> Result<()> {
        self.0.lock().map_err(|_| anyhow!("vault"))?.insert(id.into(), key.into());
        Ok(())
    }

    fn forget(&self, id: &str) -> Result<()> {
        self.0.lock().map_err(|_| anyhow!("vault"))?.remove(id);
        Ok(())
    }
}


/// One start of a program. Keys go only in `env`, never in `args`.
#[derive(Debug, Default)]
pub struct Run {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(&'static str, Secret)>,
    /// Written to the program's input, then closed.
    pub input: String,
    pub cwd: PathBuf,
    pub limit: Duration,
    /// In a window of its own, for the owner to sign in. Nobody waits for it.
    pub window: bool,
}

#[derive(Debug, Default)]
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Starts a program. A function, so that tests can put made-up programs in its place.
pub type Start = Arc<dyn Fn(Run) -> BoxFuture<'static, Result<Ran>> + Send + Sync>;

/// One request over HTTPS. The key is the value of `auth`.
#[derive(Debug)]
pub struct Post {
    pub url: String,
    pub auth: Option<(&'static str, Secret)>,
    pub headers: Vec<(&'static str, String)>,
    /// None for GET.
    pub body: Option<Value>,
    pub limit: Duration,
}

pub type Poster = Arc<dyn Fn(Post) -> BoxFuture<'static, Result<(u16, Value)>> + Send + Sync>;

async fn start(r: Run) -> Result<Ran> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let name = r.exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if r.window {
        let mut c = std::process::Command::new(&r.exe);
        c.args(&r.args).current_dir(&r.cwd);
        std::os::windows::process::CommandExt::creation_flags(&mut c, NEW_CONSOLE);
        c.spawn().with_context(|| format!("không mở được {name}"))?;
        return Ok(Ran::default());
    }
    let mut c = tokio::process::Command::new(&r.exe);
    c.args(&r.args).current_dir(&r.cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in &r.env {
        c.env(k, v.expose());
    }
    let (mut child, _job) = crate::job::spawn(&mut c).with_context(|| format!("không chạy được {name} trên máy"))?;
    let mut stdin = child.stdin.take().context("không gửi được câu hỏi")?;
    let input = r.input;
    tokio::spawn(async move {
        let _ = stdin.write_all(input.as_bytes()).await;
    });
    let mut out = child.stdout.take().context("không đọc được câu trả lời")?;
    let mut err = child.stderr.take().context("không đọc được câu trả lời")?;
    let read = async {
        let (mut a, mut b) = (vec![], vec![]);
        let (mut so, mut se) = (AsyncReadExt::take(&mut out, 8 << 20), AsyncReadExt::take(&mut err, 1 << 20));
        let (x, y) = tokio::join!(so.read_to_end(&mut a), se.read_to_end(&mut b));
        x?;
        y?;
        let status = child.wait().await?;
        anyhow::Ok(Ran { code: status.code(), out: String::from_utf8_lossy(&a).into_owned(), err: String::from_utf8_lossy(&b).trim().chars().take(600).collect() })
    };
    tokio::time::timeout(r.limit, read).await.map_err(|_| anyhow!("{name} chạy quá {} giây", r.limit.as_secs()))?
}

static HTTP: LazyLock<reqwest::Client> =
    LazyLock::new(|| reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap_or_default());

async fn post(p: Post) -> Result<(u16, Value)> {
    let url = address(&p.url)?;
    let host = url.host_str().unwrap_or("").to_string();
    let mut q = match &p.body {
        Some(b) => HTTP.post(url).header("content-type", "application/json").body(b.to_string()),
        None => HTTP.get(url),
    };
    q = q.timeout(p.limit);
    for (k, v) in &p.headers {
        q = q.header(*k, v.as_str());
    }
    if let Some((k, s)) = &p.auth {
        q = q.header(*k, s.expose());
    }
    let r = q.send().await.map_err(|e| anyhow!("không gọi được {host}: {}", e.without_url()))?;
    let code = r.status().as_u16();
    let text = r.text().await.unwrap_or_default();
    Ok((code, serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text.chars().take(2000).collect()))))
}

/// An address an AI may be reached at: https anywhere, plain http only on this computer.
pub fn address(text: &str) -> Result<reqwest::Url> {
    let u = reqwest::Url::parse(text.trim()).map_err(|_| anyhow!("Địa chỉ không hợp lệ."))?;
    if !u.username().is_empty() || u.password().is_some() {
        bail!("Địa chỉ không được chứa tên đăng nhập hay mật khẩu.");
    }
    let (scheme, host) = (u.scheme().to_string(), u.host_str().unwrap_or("").to_string());
    match scheme.as_str() {
        "https" if !host.is_empty() => Ok(u),
        "http" if matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") => Ok(u),
        "http" => bail!("http chỉ dùng được cho máy này (127.0.0.1 hoặc localhost). Nơi khác phải là https."),
        _ => bail!("Địa chỉ phải bắt đầu bằng https://"),
    }
}

/// Takes out of a service's words anything that looks like a key, and the key itself.
fn scrub(text: &str, key: Option<&Secret>) -> String {
    let mut t: String = text.chars().take(400).collect();
    if let Some(k) = key.filter(|k| k.0.len() >= 4) {
        t = t.replace(&k.0, "…");
    }
    t.split(' ').map(|w| if w.chars().count() >= 20 && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_*.".contains(c)) { "…" } else { w }).collect::<Vec<_>>().join(" ")
}

fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// What one connection used: runs, tokens in, tokens out, USD. For today and for this month.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Tally {
    day: String,
    month: String,
    d: [f64; 4],
    m: [f64; 4],
}

impl Tally {
    fn roll(&mut self, day: &str) {
        if self.day != day {
            self.day = day.into();
            self.d = [0.0; 4];
        }
        let month = day.get(..7).unwrap_or(day);
        if self.month != month {
            self.month = month.into();
            self.m = [0.0; 4];
        }
    }

    fn add(&mut self, day: &str, n: [f64; 4]) {
        self.roll(day);
        for (i, x) in n.into_iter().enumerate() {
            self.d[i] += x;
            self.m[i] += x;
        }
    }

    fn json(&self, day: &str) -> Value {
        let mut t = self.clone();
        t.roll(day);
        let one = |x: [f64; 4]| json!({"n":x[0],"in":x[1],"out":x[2],"usd":(x[3] * 10000.0).round() / 10000.0});
        json!({"day":one(t.d),"month":one(t.m)})
    }
}

/// The JSON in what an AI wrote: all of it, inside a fence, or from the first brace to the last.
fn json_in(text: &str) -> Option<Value> {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).map_or(t, |x| x.trim_end().trim_end_matches("```")).trim();
    serde_json::from_str::<Value>(t).ok().filter(Value::is_object).or_else(|| {
        let (a, b) = (t.find('{')?, t.rfind('}')?);
        serde_json::from_str::<Value>(t.get(a..=b)?).ok().filter(Value::is_object)
    })
}

/// Brings an answer to the schema: keys it does not know are dropped, lists cut to their length, whole numbers taken
/// as integers. What is missing or of the wrong kind is said in words, for one more try.
pub fn fit(answer: &Value, schema: &Value) -> Result<Value, String> {
    let v = match answer {
        Value::String(s) => json_in(s).ok_or_else(|| "không thấy đối tượng JSON nào".to_string())?,
        v => v.clone(),
    };
    shape(v, schema, "")
}

fn shape(v: Value, s: &Value, at: &str) -> Result<Value, String> {
    let name = if at.is_empty() { "câu trả lời".to_string() } else { at.to_string() };
    if let Some(options) = s["enum"].as_array()
        && !options.contains(&v)
    {
        return Err(format!("{name} phải là một trong {}", Value::Array(options.clone())));
    }
    match s["type"].as_str() {
        Some("object") => {
            let Value::Object(o) = v else { return Err(format!("{name} phải là một đối tượng")) };
            let props = s["properties"].as_object();
            for r in s["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if !o.contains_key(r) {
                    return Err(format!("thiếu trường {at}{r}"));
                }
            }
            let mut out = Map::new();
            for (k, x) in o {
                match props.and_then(|p| p.get(&k)) {
                    Some(ps) => {
                        let inner = shape(x, ps, &format!("{at}{k}."))?;
                        out.insert(k, inner);
                    }
                    None if s["additionalProperties"] == false => {}
                    None => {
                        out.insert(k, x);
                    }
                }
            }
            Ok(Value::Object(out))
        }
        Some("array") => {
            let Value::Array(a) = v else { return Err(format!("{name} phải là một danh sách")) };
            let max = s["maxItems"].as_u64().map_or(usize::MAX, |n| n as usize);
            a.into_iter().take(max).map(|x| shape(x, &s["items"], at)).collect::<Result<Vec<_>, _>>().map(Value::Array)
        }
        Some("string") if v.is_string() => Ok(v),
        Some("boolean") if v.is_boolean() => Ok(v),
        Some("number") if v.is_number() => Ok(v),
        Some("integer") => match v.as_i64().or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)) {
            Some(n) => Ok(json!(n)),
            None => Err(format!("{name} phải là số nguyên")),
        },
        Some(t @ ("string" | "boolean" | "number")) => Err(format!("{name} phải là {t}")),
        _ => Ok(v),
    }
}

/// A failure before the AI did anything, so the next one may do the same work.
#[derive(Debug)]
pub struct Before(pub String);

impl std::fmt::Display for Before {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Before {}

fn before(text: impl Into<String>) -> anyhow::Error {
    Before(text.into()).into()
}

fn hold<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn short(e: &anyhow::Error) -> String {
    e.to_string().chars().take(160).collect()
}

/// Whether the next AI may take over a run that edits files: only when the first one did nothing yet.
fn spare_ok(e: &anyhow::Error) -> bool {
    let t = e.to_string();
    e.downcast_ref::<Before>().is_some() || t.starts_with(claude::LIMIT) || t.contains("đăng xuất") || t.contains("không chạy được Claude Code")
}

/// Asks for JSON where the AI has no way to be held to a schema.
fn tail(schema: &Value) -> String {
    format!("\n\nChỉ trả lời bằng đúng một đối tượng JSON theo JSON Schema sau, không thêm chữ nào khác:\n{schema}")
}

fn shown(v: &Value) -> String {
    let t = match v {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    t.chars().take(6000).collect()
}

/// What a program printed, as an answer: its structured part when there is one, else its words.
fn cli_answer(out: &str) -> Value {
    let t = out.trim();
    let whole = serde_json::from_str::<Value>(t).ok().filter(Value::is_object)
        .or_else(|| t.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok().filter(Value::is_object)));
    let Some(v) = whole else { return Value::String(t.into()) };
    if v["structured_output"].is_object() {
        return v["structured_output"].clone();
    }
    for k in ["response", "result", "output", "text", "content", "message"] {
        if let Some(s) = v[k].as_str() {
            return Value::String(s.into());
        }
    }
    v
}

/// A folder with nothing in it, for runs that need no files.
async fn scratch() -> Result<PathBuf> {
    let d = std::env::temp_dir().join("rsp-ai");
    tokio::fs::create_dir_all(&d).await?;
    Ok(d)
}

/// Where Codex leaves its last message. One name for each run.
fn answer_file() -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("codex-{}-{}-{}.txt", std::process::id(), crate::sessions::now(), N.fetch_add(1, SeqCst))
}

/// Who runs Claude Code, when another way than the owner's own sign-in is chosen.
#[derive(Default)]
pub struct As {
    pub key: Option<Secret>,
    pub model: Option<String>,
}

/// What is known about the AIs while the program runs. It lives in `usage::Seen`, so it is wherever Claude is.
#[derive(Default)]
pub struct Hub {
    /// None: the owner never chose, so Claude Code does everything as before.
    list: Mutex<Option<Vec<Conn>>>,
    loaded: AtomicBool,
    vault: Mutex<Option<Arc<dyn Vault>>>,
    start: Mutex<Option<Start>>,
    post: Mutex<Option<Poster>>,
    used: Mutex<HashMap<String, Tally>>,
    dirty: AtomicBool,
    notice: Mutex<Option<String>>,
    states: Mutex<HashMap<String, (Instant, &'static str, String)>>,
}

impl Hub {
    #[cfg(test)]
    pub fn set_vault(&self, v: Arc<dyn Vault>) {
        *hold(&self.vault) = Some(v);
    }

    #[cfg(test)]
    pub fn set_start(&self, s: Start) {
        *hold(&self.start) = Some(s);
    }

    #[cfg(test)]
    pub fn set_post(&self, p: Poster) {
        *hold(&self.post) = Some(p);
    }

    fn vault(&self) -> Arc<dyn Vault> {
        hold(&self.vault).get_or_insert_with(|| -> Arc<dyn Vault> { if cfg!(test) { Arc::new(Memory::default()) } else { Arc::new(Keyring) } }).clone()
    }

    fn starter(&self) -> Start {
        hold(&self.start).get_or_insert_with(|| -> Start { Arc::new(|r: Run| -> BoxFuture<'static, Result<Ran>> { Box::pin(start(r)) }) }).clone()
    }

    fn poster(&self) -> Poster {
        hold(&self.post).get_or_insert_with(|| -> Poster { Arc::new(|p: Post| -> BoxFuture<'static, Result<(u16, Value)>> { Box::pin(post(p)) }) }).clone()
    }

    pub fn list(&self) -> Option<Vec<Conn>> {
        hold(&self.list).clone()
    }

    pub fn set_list(&self, l: Vec<Conn>) {
        *hold(&self.list) = Some(l);
    }

    /// Who does this, first choice first. None when the owner never chose.
    pub fn order(&self, u: Use) -> Option<Vec<Conn>> {
        self.list().map(|l| l.into_iter().filter(|c| c.does(u)).collect())
    }

    pub fn take_notice(&self) -> Option<String> {
        hold(&self.notice).take()
    }

    async fn key(&self, id: &str) -> Option<Secret> {
        let (v, id) = (self.vault(), id.to_string());
        tokio::task::spawn_blocking(move || v.get(&id)).await.ok().flatten()
    }

    fn spend(&self, c: &Conn, n: [f64; 4]) {
        hold(&self.used).entry(c.id.clone()).or_default().add(&today(), n);
        self.dirty.store(true, SeqCst);
    }

    /// Refuses a key that has cost its day's limit already.
    fn allowance(&self, c: &Conn) -> Result<()> {
        if !c.kind.keyed() || c.local() {
            return Ok(());
        }
        let mut t = hold(&self.used).get(&c.id).cloned().unwrap_or_default();
        t.roll(&today());
        if t.d[3] >= c.day_usd {
            return Err(before(format!("đã dùng hết {} USD của hôm nay", c.day_usd)));
        }
        Ok(())
    }

    fn cost(c: &Conn, tokens_in: f64, tokens_out: f64, told: Option<f64>) -> f64 {
        if c.local() { 0.0 } else { told.unwrap_or((tokens_in * c.price_in + tokens_out * c.price_out) / 1e6) }
    }

    /// Says once that another AI stood in. The owner hears it at most once a day (`App::brains_tick`).
    fn spare(&self, first: &Conn, now: &Conn, u: Use, why: &str) {
        let mut n = hold(&self.notice);
        if n.is_none() {
            *n = Some(format!("ℹ️ {} chưa dùng được ({why}), tôi dùng tạm {} cho \"{}\". Bạn đổi thứ tự ở Cài đặt > AI.", first.name, now.name, u.words()));
        }
    }

    /// The program of this kind on this computer. In tests, a made-up one.
    async fn program(&self, kind: Kind, claude: &Claude) -> Option<PathBuf> {
        let exe = claude.exe.clone();
        tokio::task::spawn_blocking(move || find(kind, &exe)).await.ok().flatten()
    }

    /// One question, no tools. The answer as it came: an object, or words that should hold one.
    #[allow(clippy::too_many_arguments)]
    async fn ask_once(&self, claude: &Claude, c: &Conn, system: &str, prompt: &str, schema: &Value, limit: Duration) -> Result<Value> {
        self.allowance(c)?;
        let key = if c.kind.keyed() { self.key(&c.id).await } else { None };
        if c.kind.keyed() && key.is_none() && !c.local() {
            return Err(before("chưa có khoá API"));
        }
        let program = match c.kind {
            Kind::ClaudeCli | Kind::ClaudeKey | Kind::Agy | Kind::Codex => self.program(c.kind, claude).await,
            _ => None,
        };
        match (c.kind, program) {
            (Kind::ClaudeCli | Kind::ClaudeKey, Some(exe)) => {
                let mut args: Vec<String> = ["-p", "--restricted", "--strict-mcp-config", "--no-session-persistence", "--tools", "", "--output-format", "json"].map(String::from).into();
                args.extend(["--json-schema".into(), schema.to_string(), "--max-budget-usd".into(), claude.budget.to_string()]);
                if !system.is_empty() {
                    args.extend(["--append-system-prompt".into(), system.into()]);
                }
                if !c.model.is_empty() {
                    args.extend(["--model".into(), c.model.clone()]);
                }
                let env = key.map(|k| vec![("ANTHROPIC_API_KEY", k)]).unwrap_or_default();
                let r = (self.starter())(Run { exe, args, env, input: prompt.into(), cwd: scratch().await?, limit, window: false }).await?;
                let v = serde_json::from_str::<Value>(r.out.trim()).ok()
                    .or_else(|| r.out.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok().filter(|v| v["type"] == "result")))
                    .unwrap_or(Value::Null);
                if v.is_null() {
                    bail!(claude::explain(&r.err));
                }
                if v["is_error"] == true {
                    bail!(claude::explain(v["result"].as_str().or(v["subtype"].as_str()).unwrap_or("không rõ")));
                }
                let u = &v["usage"];
                let (i, o) = (u["input_tokens"].as_f64().unwrap_or(0.0), u["output_tokens"].as_f64().unwrap_or(0.0));
                let usd = if c.kind.keyed() { v["total_cost_usd"].as_f64().unwrap_or(0.0) } else { 0.0 };
                self.spend(c, [1.0, i, o, usd]);
                // Without a structured part its words still may hold the JSON.
                Ok(if v["structured_output"].is_object() { v["structured_output"].clone() } else { v["result"].clone() })
            }
            (Kind::ClaudeCli | Kind::Agy | Kind::Codex, None) => Err(before(format!("chưa thấy {} trên máy", c.kind.title()))),
            (Kind::Agy, Some(exe)) => {
                let text = format!("{system}\n\n{prompt}{}", tail(schema));
                if text.len() > ARG_MAX {
                    return Err(before("tin quá dài để chuyển cho Antigravity"));
                }
                let mut args: Vec<String> = vec!["-p".into(), text, "--output-format".into(), "json".into(), "--json-schema".into(), schema.to_string(), "--mode".into(), "plan".into(), "--sandbox".into()];
                if !c.model.is_empty() {
                    args.extend(["--model".into(), c.model.clone()]);
                }
                let r = (self.starter())(Run { exe, args, cwd: scratch().await?, limit, ..Default::default() }).await?;
                if r.code != Some(0) {
                    bail!("Antigravity báo lỗi: {}", scrub(if r.err.is_empty() { &r.out } else { &r.err }, None));
                }
                self.spend(c, [1.0, 0.0, 0.0, 0.0]);
                Ok(cli_answer(&r.out))
            }
            (Kind::Codex, Some(exe)) => {
                let dir = scratch().await?;
                let file = dir.join(answer_file());
                let mut args: Vec<String> = ["exec", "-", "--sandbox", "read-only", "--skip-git-repo-check", "-o"].map(String::from).into();
                args.push(file.to_string_lossy().into_owned());
                if !c.model.is_empty() {
                    args.extend(["-m".into(), c.model.clone()]);
                }
                let input = format!("{system}\n\n{prompt}{}", tail(schema));
                let r = (self.starter())(Run { exe, args, input, cwd: dir, limit, ..Default::default() }).await?;
                let said = tokio::fs::read_to_string(&file).await.unwrap_or_else(|_| r.out.clone());
                let _ = tokio::fs::remove_file(&file).await;
                if r.code != Some(0) {
                    bail!("Codex báo lỗi: {}", scrub(if r.err.is_empty() { &r.out } else { &r.err }, None));
                }
                self.spend(c, [1.0, 0.0, 0.0, 0.0]);
                Ok(Value::String(said))
            }
            _ => self.ask_http(c, key, system, prompt, schema, limit).await,
        }
    }
}

/// Finds a program the way the owner would start it. Blocks.
fn find(kind: Kind, claude_exe: &Path) -> Option<PathBuf> {
    let name = match kind {
        Kind::ClaudeCli | Kind::ClaudeKey if cfg!(test) => return Some(claude_exe.into()),
        Kind::ClaudeCli | Kind::ClaudeKey => return Some(claude::current(claude_exe, claude::find)).filter(|p| p.is_file()),
        k => k.program()?,
    };
    if cfg!(test) {
        return Some(name.into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let npm = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("npm"));
    [format!("{name}.exe"), format!("{name}.cmd")].iter().find_map(|f| {
        claude::in_path(&path, f).or_else(|| npm.as_ref().map(|d| d.join(f)).filter(|p| p.is_file()))
    })
}

/// A service's refusal in words the owner can act on. Anything like a key is taken out first.
fn failed(c: &Conn, code: u16, v: &Value, key: Option<&Secret>) -> anyhow::Error {
    let said = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).map_or_else(|| shown(v), String::from);
    let said = scrub(&said, key);
    match code {
        401 | 403 => before(format!("{} không nhận khoá API ({code})", c.name)),
        429 => before(format!("{} hết lượt hoặc đang quá tải (429): {said}", c.name)),
        _ => anyhow!("{} báo lỗi {code}: {said}", c.name),
    }
}

fn bearer(key: &Option<Secret>) -> Option<(&'static str, Secret)> {
    key.as_ref().map(|k| ("authorization", Secret(format!("Bearer {}", k.0))))
}

impl Hub {
    /// One question to a service with a key: Anthropic Messages, Gemini, or anything that speaks /chat/completions.
    async fn ask_http(&self, c: &Conn, key: Option<Secret>, system: &str, prompt: &str, schema: &Value, limit: Duration) -> Result<Value> {
        let model = c.model.trim();
        if model.is_empty() {
            return Err(before("chưa chọn model"));
        }
        let send = self.poster();
        match c.kind {
            Kind::ClaudeKey => {
                // The one tool is only the shape of the answer: nothing runs.
                let body = json!({"model":model,"max_tokens":8192,"system":system,"messages":[{"role":"user","content":prompt}],
                    "tools":[{"name":"tra_loi","description":"Câu trả lời, đúng khuôn.","input_schema":schema}],"tool_choice":{"type":"tool","name":"tra_loi"}});
                let post = Post { url: format!("{ANTHROPIC}/messages"), auth: key.clone().map(|k| ("x-api-key", k)), headers: vec![("anthropic-version", "2023-06-01".into())], body: Some(body), limit };
                let (code, v) = send(post).await?;
                if code != 200 {
                    return Err(failed(c, code, &v, key.as_ref()));
                }
                let (i, o) = (v["usage"]["input_tokens"].as_f64().unwrap_or(0.0), v["usage"]["output_tokens"].as_f64().unwrap_or(0.0));
                self.spend(c, [1.0, i, o, Self::cost(c, i, o, None)]);
                let parts = v["content"].as_array().cloned().unwrap_or_default();
                Ok(parts.iter().find(|p| p["type"] == "tool_use").map(|p| p["input"].clone())
                    .unwrap_or_else(|| Value::String(parts.iter().filter_map(|p| p["text"].as_str()).collect())))
            }
            Kind::GeminiKey => {
                let model = model.trim_start_matches("models/");
                if !model.chars().all(|ch| ch.is_ascii_alphanumeric() || "-._".contains(ch)) {
                    return Err(before("tên model không hợp lệ"));
                }
                let body = json!({"systemInstruction":{"parts":[{"text":format!("{system}{}", tail(schema))}]},"contents":[{"role":"user","parts":[{"text":prompt}]}],
                    "generationConfig":{"responseMimeType":"application/json"}});
                let post = Post { url: format!("{GEMINI}/models/{model}:generateContent"), auth: key.clone().map(|k| ("x-goog-api-key", k)), headers: vec![], body: Some(body), limit };
                let (code, v) = send(post).await?;
                if code != 200 {
                    return Err(failed(c, code, &v, key.as_ref()));
                }
                let m = &v["usageMetadata"];
                let (i, o) = (m["promptTokenCount"].as_f64().unwrap_or(0.0), m["candidatesTokenCount"].as_f64().unwrap_or(0.0));
                self.spend(c, [1.0, i, o, Self::cost(c, i, o, None)]);
                Ok(Value::String(v["candidates"][0]["content"]["parts"].as_array().into_iter().flatten().filter_map(|p| p["text"].as_str()).collect()))
            }
            _ => {
                let url = format!("{}/chat/completions", c.base());
                address(&url)?;
                let messages = json!([{"role":"system","content":format!("{system}{}", tail(schema))},{"role":"user","content":prompt}]);
                let formats = [json!({"type":"json_schema","json_schema":{"name":"tra_loi","strict":true,"schema":schema}}), json!({"type":"json_object"}), Value::Null];
                let mut n = 0;
                // Not every service knows every way to ask for JSON, so a refusal of the format tries the next one.
                let (code, v) = loop {
                    let mut body = json!({"model":model,"messages":messages});
                    if !formats[n].is_null() {
                        body["response_format"] = formats[n].clone();
                    }
                    let got = send(Post { url: url.clone(), auth: bearer(&key), headers: vec![], body: Some(body), limit }).await?;
                    if got.0 != 400 || n == formats.len() - 1 {
                        break got;
                    }
                    n += 1;
                };
                if code != 200 {
                    return Err(failed(c, code, &v, key.as_ref()));
                }
                let u = &v["usage"];
                let (i, o) = (u["prompt_tokens"].as_f64().unwrap_or(0.0), u["completion_tokens"].as_f64().unwrap_or(0.0));
                self.spend(c, [1.0, i, o, Self::cost(c, i, o, u["cost"].as_f64())]);
                Ok(Value::String(v["choices"][0]["message"]["content"].as_str().unwrap_or("").into()))
            }
        }
    }

    /// One question to one AI, held to the schema, with one more try when the answer does not fit.
    pub async fn think_one(&self, claude: &Claude, c: &Conn, system: &str, prompt: &str, schema: &Value, limit: Duration) -> Result<Value> {
        let first = self.ask_once(claude, c, system, prompt, schema, limit).await?;
        match fit(&first, schema) {
            Ok(v) => Ok(v),
            Err(why) => {
                note(format!("AI {}: sai khuôn, hỏi lại ({why})", c.name));
                let again = format!("{prompt}\n\n<cau_tra_loi_truoc>\n{}\n</cau_tra_loi_truoc>\nCâu trả lời trước chưa đúng khuôn: {why}. Viết lại cho đúng khuôn, chỉ một đối tượng JSON.", shown(&first));
                let second = self.ask_once(claude, c, system, &again, schema, limit).await?;
                fit(&second, schema).map_err(|why| anyhow!("{} trả lời sai khuôn: {why}", c.name))
            }
        }
    }

    /// A question for a use, to the owner's first choice, then to the next ones when it fails.
    pub async fn think(&self, claude: &Claude, u: Use, system: &str, prompt: &str, schema: &Value, limit: Duration) -> Result<Value> {
        let list = self.order(u).unwrap_or_else(|| vec![Conn::new("claude", Kind::ClaudeCli)]);
        let mut first = String::new();
        let mut last = None;
        for (i, c) in list.iter().enumerate() {
            match self.think_one(claude, c, system, prompt, schema, limit).await {
                Ok(v) => {
                    if i > 0 {
                        self.spare(&list[0], c, u, &first);
                    }
                    return Ok(claude::restored(v));
                }
                Err(e) => {
                    note(format!("AI {}: {}", c.name, short(&e)));
                    if i == 0 {
                        first = short(&e);
                    }
                    last = Some(e);
                }
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("Chưa chọn AI nào cho \"{}\". Chọn ở Cài đặt > AI.", u.words())))
    }

    /// A run of Claude::run, by the owner's choice for its use. What edits files falls over to the next AI only when
    /// the first one did nothing yet.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_for(&self, claude: &Claude, list: Vec<Conn>, u: Use, prompt: &str, cwd: &Path, dirs: &[PathBuf], mode: Mode, limit: Duration, progress: Option<UnboundedSender<crate::sessions::Step>>, way: &str) -> Result<Value> {
        let thinks = matches!(mode, Mode::Read | Mode::Learn | Mode::Judge | Mode::Vet);
        let mut first = String::new();
        let mut last = None;
        for (i, c) in list.iter().enumerate() {
            match self.run_one(claude, c, prompt, cwd, dirs, mode, limit, progress.clone(), way).await {
                Ok(v) => {
                    if i > 0 {
                        self.spare(&list[0], c, u, &first);
                    }
                    return Ok(v);
                }
                Err(e) => {
                    let go_on = thinks || spare_ok(&e);
                    if i == 0 {
                        first = short(&e);
                    }
                    if list.len() > 1 {
                        note(format!("AI {}: {}", c.name, short(&e)));
                    }
                    last = Some(e);
                    if !go_on {
                        break;
                    }
                }
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("Chưa chọn AI nào cho \"{}\". Chọn ở Cài đặt > AI.", u.words())))
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_one(&self, claude: &Claude, c: &Conn, prompt: &str, cwd: &Path, dirs: &[PathBuf], mode: Mode, limit: Duration, progress: Option<UnboundedSender<crate::sessions::Step>>, way: &str) -> Result<Value> {
        let model = Some(c.model.trim().to_string()).filter(|m| !m.is_empty());
        match c.kind {
            Kind::ClaudeCli => Ok(claude.run_claude(prompt, cwd, dirs, mode, limit, progress, way, As { key: None, model }).await?.0),
            Kind::ClaudeKey => {
                self.allowance(c)?;
                let key = self.key(&c.id).await.ok_or_else(|| before("chưa có khoá API"))?;
                let (v, usd) = claude.run_claude(prompt, cwd, dirs, mode, limit, progress, way, As { key: Some(key), model }).await?;
                self.spend(c, [1.0, 0.0, 0.0, usd]);
                Ok(v)
            }
            // Another AI reads only what is in the prompt: no files.
            _ if matches!(mode, Mode::Read | Mode::Learn | Mode::Judge | Mode::Vet) => {
                let (rules, rest) = prompt.split_once(claude::RULES_END).unwrap_or(("", prompt));
                Ok(claude::restored(self.think_one(claude, c, rules, rest, &claude::schema(mode), limit).await?))
            }
            Kind::Agy | Kind::Codex if matches!(mode, Mode::Edit | Mode::Work) => self.tools(claude, c, prompt, cwd, mode, limit).await,
            _ => Err(before(format!("{} không làm được việc này", c.name))),
        }
    }

    /// Antigravity or Codex on a job, in a sandbox that writes only in the job's own folder.
    async fn tools(&self, claude: &Claude, c: &Conn, prompt: &str, cwd: &Path, mode: Mode, limit: Duration) -> Result<Value> {
        let exe = self.program(c.kind, claude).await.ok_or_else(|| before(format!("chưa thấy {} trên máy", c.kind.title())))?;
        let schema = claude::schema(mode);
        let (rules, rest) = prompt.split_once(claude::RULES_END).unwrap_or(("", prompt));
        let text = format!("{rules}\n\n{rest}\n\nChỉ đọc và sửa file trong thư mục hiện tại.{}", tail(&schema));
        let file = scratch().await?.join(answer_file());
        let mut args: Vec<String> = if c.kind == Kind::Codex {
            let mut a: Vec<String> = ["exec", "-", "--sandbox", "workspace-write", "--skip-git-repo-check", "-o"].map(String::from).into();
            a.push(file.to_string_lossy().into_owned());
            a
        } else {
            if text.len() > ARG_MAX {
                return Err(before("việc quá dài để chuyển cho Antigravity"));
            }
            vec!["-p".into(), text.clone(), "--output-format".into(), "json".into(), "--json-schema".into(), schema.to_string(), "--mode".into(), "accept-edits".into(), "--sandbox".into()]
        };
        if !c.model.trim().is_empty() {
            args.extend([(if c.kind == Kind::Codex { "-m" } else { "--model" }).to_string(), c.model.trim().to_string()]);
        }
        let input = if c.kind == Kind::Codex { text } else { String::new() };
        let r = (self.starter())(Run { exe, args, input, cwd: cwd.into(), limit, ..Default::default() }).await?;
        let said = if c.kind == Kind::Codex { tokio::fs::read_to_string(&file).await.ok() } else { None };
        let _ = tokio::fs::remove_file(&file).await;
        if r.code != Some(0) {
            bail!("{} báo lỗi: {}", c.name, scrub(if r.err.is_empty() { &r.out } else { &r.err }, None));
        }
        self.spend(c, [1.0, 0.0, 0.0, 0.0]);
        let raw = said.map_or_else(|| cli_answer(&r.out), Value::String);
        let v = match fit(&raw, &schema) {
            Ok(v) => v,
            // Only the shape is asked for again, without tools: the work is done.
            Err(why) => {
                let ask = format!("Chuyển câu trả lời sau thành JSON đúng khuôn ({why}):\n<cau_tra_loi>\n{}\n</cau_tra_loi>", shown(&raw));
                self.think_one(claude, c, "", &ask, &schema, Duration::from_secs(180)).await?
            }
        };
        Ok(claude::restored(v))
    }
}


const READY: (&str, &str) = ("ready", "");

impl Hub {
    /// "ready", "signed_out", "missing" or "installed" (there, but it gave no clear answer), and what is missing.
    pub async fn state(&self, claude: &Claude, c: &Conn, fresh: bool) -> (&'static str, String) {
        let kept = hold(&self.states).get(&c.id).cloned();
        if !fresh && let Some((at, s, n)) = kept && at.elapsed() < Duration::from_secs(60) {
            return (s, n);
        }
        let (s, n) = self.look(claude, c).await;
        hold(&self.states).insert(c.id.clone(), (Instant::now(), s, n.clone()));
        (s, n)
    }

    fn forget_state(&self, id: &str) {
        hold(&self.states).remove(id);
    }

    async fn look(&self, claude: &Claude, c: &Conn) -> (&'static str, String) {
        let out = |w: &str| ("signed_out", w.to_string());
        match c.kind {
            Kind::GeminiKey | Kind::OpenaiLike | Kind::ClaudeKey => {
                if c.kind == Kind::OpenaiLike && let Err(e) = address(c.base()) {
                    return out(&e.to_string());
                }
                if !c.local() && self.key(&c.id).await.is_none() {
                    return out("Chưa có khoá API.");
                }
                // A Claude key is used by Claude Code when it is there, which needs no model.
                let needs_model = c.kind != Kind::ClaudeKey || self.program(Kind::ClaudeKey, claude).await.is_none();
                if needs_model && c.model.trim().is_empty() {
                    return out("Chưa chọn model.");
                }
                (READY.0, READY.1.into())
            }
            k => {
                let Some(exe) = self.program(k, claude).await else { return ("missing", format!("Chưa thấy {} trên máy.", k.title())) };
                let args: &[&str] = match k {
                    Kind::ClaudeCli => &["auth", "status"],
                    Kind::Agy => &["login", "--status"],
                    _ => &["login", "status"],
                };
                let cwd = scratch().await.unwrap_or_else(|_| std::env::temp_dir());
                let r = (self.starter())(Run { exe, args: args.iter().map(|s| s.to_string()).collect(), cwd, limit: Duration::from_secs(20), ..Default::default() }).await;
                let unsure = ("installed", "Đã cài, chưa rõ đã đăng nhập chưa.".to_string());
                match r {
                    Ok(r) if k == Kind::ClaudeCli => match serde_json::from_str::<Value>(r.out.trim()).ok().and_then(|v| v["loggedIn"].as_bool()) {
                        Some(true) => (READY.0, READY.1.into()),
                        Some(false) => out("Chưa đăng nhập."),
                        None => unsure,
                    },
                    Ok(r) if r.code == Some(0) => (READY.0, READY.1.into()),
                    Ok(r) if r.code.is_some() => out("Chưa đăng nhập."),
                    _ => unsure,
                }
            }
        }
    }

    /// Whether an AI other than the owner's own Claude Code can read messages now.
    pub async fn ready_for_read(&self, claude: &Claude) -> bool {
        for c in self.list().unwrap_or_default().into_iter().filter(|c| c.kind != Kind::ClaudeCli && c.does(Use::Read)) {
            if self.state(claude, &c, false).await.0 == READY.0 {
                return true;
            }
        }
        false
    }

    /// Whether the owner's own Claude Code counts for reading messages. It does until the owner chose otherwise.
    pub fn claude_reads(&self) -> bool {
        self.list().is_none_or(|l| l.iter().any(|c| c.kind == Kind::ClaudeCli && c.does(Use::Read)))
    }

    /// The models an AI offers, as it says itself.
    async fn models(&self, claude: &Claude, c: &Conn) -> Result<Vec<String>> {
        let limit = Duration::from_secs(30);
        let key = if c.kind.keyed() { self.key(&c.id).await } else { None };
        let get = |url: String, auth: Option<(&'static str, Secret)>, headers: Vec<(&'static str, String)>| Post { url, auth, headers, body: None, limit };
        let clean = |w: &str| !w.is_empty() && w.chars().all(|ch| ch.is_ascii_alphanumeric() || "-._/:@".contains(ch));
        let (code, v) = match c.kind {
            Kind::Agy => {
                let exe = self.program(Kind::Agy, claude).await.ok_or_else(|| anyhow!("Chưa thấy Antigravity trên máy."))?;
                let r = (self.starter())(Run { exe, args: vec!["models".into()], cwd: scratch().await?, limit, ..Default::default() }).await?;
                return Ok(r.out.lines().filter_map(|l| l.split_whitespace().next()).filter(|w| clean(w)).map(String::from).take(200).collect());
            }
            Kind::GeminiKey => (self.poster())(get(format!("{GEMINI}/models?pageSize=1000"), key.clone().map(|k| ("x-goog-api-key", k)), vec![])).await?,
            Kind::ClaudeKey => (self.poster())(get(format!("{ANTHROPIC}/models?limit=100"), key.clone().map(|k| ("x-api-key", k)), vec![("anthropic-version", "2023-06-01".into())])).await?,
            Kind::OpenaiLike => (self.poster())(get(format!("{}/models", c.base()), bearer(&key), vec![])).await?,
            _ => return Ok(vec![]),
        };
        if code != 200 {
            return Err(failed(c, code, &v, key.as_ref()));
        }
        let items = v["data"].as_array().or(v["models"].as_array()).cloned().unwrap_or_default();
        Ok(items.iter()
            .filter(|m| m["supportedGenerationMethods"].as_array().is_none_or(|g| g.iter().any(|x| x == "generateContent")))
            .filter_map(|m| m["id"].as_str().or(m["name"].as_str()))
            .map(|s| s.trim_start_matches("models/").to_string())
            .filter(|s| clean(s.as_str()))
            .take(300)
            .collect())
    }
}

/// A question for another part of the assistant, by use: no tools, the answer held to the schema. The owner's first
/// choice answers, or the next one when it cannot.
pub async fn think(app: &App, u: Use, system: &str, prompt: &str, schema: &Value, limit: Duration) -> Result<Value> {
    app.brains_load()?;
    let got = app.claude.seen.brains.think(&app.claude, u, system, prompt, schema, limit).await;
    app.brains_keep()?;
    got
}

fn open_page(link: &'static str) {
    if cfg!(test) {
        return;
    }
    use windows::{Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}, core::{HSTRING, w}};
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL) };
}

/// The owner's changes to one connection. Only what is there is changed.
fn set(c: &mut Conn, v: &Value) -> Result<()> {
    if let Some(n) = v["name"].as_str() {
        let n: String = n.chars().filter(|ch| !ch.is_control()).collect::<String>().trim().chars().take(40).collect();
        anyhow::ensure!(!n.is_empty(), "Tên không được để trống.");
        c.name = n;
    }
    if let Some(m) = v["model"].as_str() {
        let m = m.trim();
        anyhow::ensure!(m.len() <= 120 && m.chars().all(|ch| ch.is_ascii_alphanumeric() || "-._/:@".contains(ch)), "Tên model chỉ gồm chữ không dấu, số và - . _ / : @");
        c.model = m.into();
    }
    if let Some(on) = v["on"].as_bool() {
        c.on = on;
    }
    if let Some(uses) = v["uses"].as_array() {
        let mut got = vec![];
        for u in uses {
            let u: Use = serde_json::from_value(u.clone()).map_err(|_| anyhow!("Không rõ việc này."))?;
            if c.kind.can(u).is_ok() && !got.contains(&u) {
                got.push(u);
            }
        }
        c.uses = got;
    }
    if let Some(b) = v["base"].as_str() {
        anyhow::ensure!(c.kind == Kind::OpenaiLike, "Kết nối này không đổi được địa chỉ.");
        let b = b.trim().trim_end_matches('/');
        if !b.is_empty() {
            address(b)?;
        }
        c.base = b.into();
    }
    for (k, slot) in [("day_usd", &mut c.day_usd), ("price_in", &mut c.price_in), ("price_out", &mut c.price_out)] {
        if let Some(x) = v[k].as_f64() {
            anyhow::ensure!((0.0..=10000.0).contains(&x), "Số phải từ 0 tới 10000.");
            *slot = x;
        }
    }
    Ok(())
}

impl App {
    /// Takes the owner's choices and what was used from the store, once.
    pub fn brains_load(&self) -> Result<()> {
        let hub = &self.claude.seen.brains;
        if hub.loaded.load(SeqCst) {
            return Ok(());
        }
        let db = self.db();
        if let Some(text) = db.meta(LIST)? {
            match serde_json::from_str::<Vec<Conn>>(&text) {
                Ok(l) => hub.set_list(l),
                Err(e) => note(format!("AI: danh sách hỏng ({e})")),
            }
        }
        if let Some(text) = db.meta(USED)?
            && let Ok(u) = serde_json::from_str::<HashMap<String, Tally>>(&text)
        {
            *hold(&hub.used) = u;
        }
        hub.loaded.store(true, SeqCst);
        Ok(())
    }

    fn brains_save(&self, list: Vec<Conn>) -> Result<()> {
        self.db().set_meta(LIST, &serde_json::to_string(&list)?)?;
        self.claude.seen.brains.set_list(list);
        Ok(())
    }

    /// Writes down what was used, when anything was.
    pub fn brains_keep(&self) -> Result<()> {
        let hub = &self.claude.seen.brains;
        if hub.dirty.swap(false, SeqCst) {
            let text = serde_json::to_string(&*hold(&hub.used))?;
            self.db().set_meta(USED, &text)?;
        }
        Ok(())
    }

    /// Every few seconds: keeps the numbers, and tells the owner, at most once a day, that another AI stood in.
    pub async fn brains_tick(&self) -> Result<()> {
        self.brains_load()?;
        self.brains_keep()?;
        let Some(text) = self.claude.seen.brains.take_notice() else { return Ok(()) };
        let day = today();
        let tell = {
            let db = self.db();
            let tell = db.meta(TOLD)?.as_deref() != Some(day.as_str());
            if tell {
                db.set_meta(TOLD, &day)?;
            }
            tell
        };
        if tell {
            self.tell(&text).await?;
        }
        Ok(())
    }

    /// The list as the owner sees it. Before any choice, the owner's own Claude Code alone.
    fn brains_now(&self) -> Vec<Conn> {
        self.claude.seen.brains.list().unwrap_or_else(|| vec![Conn::new("claude", Kind::ClaudeCli)])
    }

    async fn vault_do(&self, f: impl FnOnce(&dyn Vault) -> Result<()> + Send + 'static) -> Result<()> {
        let v = self.claude.seen.brains.vault();
        tokio::task::spawn_blocking(move || f(v.as_ref())).await?
    }

    /// The questions of the page "AI". A refusal comes as {"no": words}.
    pub async fn brain_ask(&self, what: &str, v: &Value) -> Result<Value> {
        Ok(self.brain_now(what, v).await.unwrap_or_else(|e| json!({"no":e.to_string()})))
    }

    async fn brain_now(&self, what: &str, v: &Value) -> Result<Value> {
        self.brains_load()?;
        let hub = &self.claude.seen.brains;
        let mut list = self.brains_now();
        let id = v["id"].as_str().unwrap_or("");
        let at = list.iter().position(|c| c.id == id);
        let one = || at.ok_or_else(|| anyhow!("Không thấy kết nối này."));
        match what {
            "ai_list" => return self.brains_json(false).await,
            "ai_look" => {
                self.claude_look().await?;
                return self.brains_json(true).await;
            }
            "ai_add" => {
                let kind = v["kind"].as_str().and_then(Kind::parse).context("Không rõ loại AI.")?;
                anyhow::ensure!(kind != Kind::ClaudeCli || !list.iter().any(|c| c.kind == kind), "Claude Code đã có trong danh sách.");
                anyhow::ensure!(list.len() < 12, "Đã đủ 12 kết nối.");
                let mut n = crate::sessions::now();
                while list.iter().any(|c| c.id == format!("{}-{n}", kind.name())) {
                    n += 1;
                }
                let mut c = Conn::new(&format!("{}-{n}", kind.name()), kind);
                let same = list.iter().filter(|x| x.kind == kind).count();
                if same > 0 {
                    c.name = format!("{} {}", c.name, same + 1);
                }
                list.push(c);
                self.brains_save(list)?;
            }
            "ai_set" => {
                let i = one()?;
                set(&mut list[i], v)?;
                let id = list[i].id.clone();
                self.brains_save(list)?;
                hub.forget_state(&id);
            }
            "ai_move" => {
                let i = one()?;
                let j = if v["by"].as_i64() == Some(-1) { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < list.len()) };
                if let Some(j) = j {
                    list.swap(i, j);
                    self.brains_save(list)?;
                }
            }
            "ai_drop" => {
                let c = list.remove(one()?);
                self.brains_save(list)?;
                hub.forget_state(&c.id);
                self.vault_do(move |v| v.forget(&c.id)).await?;
            }
            "ai_key" => {
                let c = list[one()?].clone();
                anyhow::ensure!(c.kind.keyed(), "Kết nối này đăng nhập bằng chương trình của hãng, không dùng khoá.");
                let key = v["key"].as_str().unwrap_or("").trim().to_string();
                anyhow::ensure!((8..=500).contains(&key.len()) && !key.chars().any(|ch| ch.is_whitespace() || ch.is_control()), "Khoá này trông không đúng. Dán lại đúng một khoá, không có dấu cách.");
                hub.forget_state(&c.id);
                self.vault_do(move |v| v.put(&c.id, &key)).await?;
            }
            "ai_unkey" => {
                let id = list[one()?].id.clone();
                hub.forget_state(&id);
                self.vault_do(move |v| v.forget(&id)).await?;
            }
            "ai_test" => return Ok(self.brain_test(&list[one()?]).await),
            "ai_signin" => return self.brain_signin(&list[one()?]).await,
            "ai_install" => {
                let page = list[one()?].kind.page();
                tokio::task::spawn_blocking(move || open_page(page)).await?;
                return Ok(json!({"ok":true}));
            }
            "ai_models" => return Ok(json!({"items":hub.models(&self.claude, &list[one()?]).await?})),
            _ => bail!("Không rõ câu hỏi."),
        }
        self.brains_json(false).await
    }

    /// One tiny question: how long it took, and what came back.
    async fn brain_test(&self, c: &Conn) -> Value {
        let hub = &self.claude.seen.brains;
        let t = Instant::now();
        let schema = json!({"type":"object","additionalProperties":false,"required":["answer"],"properties":{"answer":{"type":"string"}}});
        let got = hub.think_one(&self.claude, c, "Trả lời thật ngắn, bằng tiếng Việt.", "Thủ đô của Việt Nam là thành phố nào? Trả lời trong vài chữ.", &schema, Duration::from_secs(90)).await;
        let _ = self.brains_keep();
        hub.forget_state(&c.id);
        match got {
            Ok(v) => json!({"ms":t.elapsed().as_millis() as u64,"answer":v["answer"].as_str().unwrap_or("").chars().take(200).collect::<String>()}),
            Err(e) => json!({"no":short(&e)}),
        }
    }

    /// Opens the maker's own program to sign in, in a window of its own.
    async fn brain_signin(&self, c: &Conn) -> Result<Value> {
        let hub = &self.claude.seen.brains;
        hub.forget_state(&c.id);
        match c.kind {
            Kind::ClaudeCli => {
                self.claude_signin()?;
            }
            Kind::Agy | Kind::Codex => {
                let exe = hub.program(c.kind, &self.claude).await.ok_or_else(|| anyhow!("Chưa thấy {} trên máy. Bấm Cài trước.", c.kind.title()))?;
                (hub.starter())(Run { exe, args: vec!["login".into()], cwd: scratch().await?, limit: Duration::from_secs(5), window: true, ..Default::default() }).await?;
            }
            _ => bail!("Kết nối này dùng khoá API: dán khoá vào ô bên dưới."),
        }
        Ok(json!({"ok":true}))
    }

    /// The page's view: no key, only whether there is one and its last 4 letters.
    async fn brains_json(&self, fresh: bool) -> Result<Value> {
        let hub = &self.claude.seen.brains;
        let list = self.brains_now();
        let day = today();
        let used = hold(&hub.used).clone();
        let (vault, ids) = (hub.vault(), list.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
        let keys: HashMap<String, String> = tokio::task::spawn_blocking(move || ids.into_iter().filter_map(|id| Some((id.clone(), vault.get(&id)?.last4()))).collect()).await?;
        let states = futures::future::join_all(list.iter().map(|c| hub.state(&self.claude, c, fresh))).await;
        let items: Vec<Value> = list.iter().zip(states).map(|(c, (state, need))| {
            let mut v = serde_json::to_value(c).unwrap_or_default();
            let can: Map<String, Value> = USES.iter().map(|u| (u.name().to_string(), json!(c.kind.can(*u).err().unwrap_or("")))).collect();
            v["state"] = json!(state);
            v["need"] = json!(need);
            v["key"] = json!({"has":keys.contains_key(&c.id),"last4":keys.get(&c.id).cloned().unwrap_or_default()});
            v["can"] = Value::Object(can);
            v["used"] = used.get(&c.id).cloned().unwrap_or_default().json(&day);
            v["keyed"] = json!(c.kind.keyed());
            v["local"] = json!(c.local());
            v["program"] = json!(c.kind.program().is_some());
            v
        }).collect();
        let uses: Vec<Value> = USES.iter().map(|u| json!({"id":u.name(),"words":u.words()})).collect();
        let kinds: Vec<Value> = KINDS.iter().map(|k| json!({"id":k.name(),"name":k.title()})).collect();
        Ok(json!({"items":items,"uses":uses,"kinds":kinds,"claude":crate::gate::json(&self.db())}))
    }
}
