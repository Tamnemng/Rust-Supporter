//! How much of the owner's Claude plan is used, and how full a session's context is.
//! Every number comes from Claude Code itself. What it does not say stays unknown here.
use crate::{
    claude::{NO_WINDOW, command},
    flow::App,
    outbox::LOW,
    sessions::{millis, now},
};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

#[derive(Clone)]
struct Limit {
    name: String,
    pct: i64,
    /// Milliseconds since 1970, 0 when Claude gave no time.
    resets: i64,
    /// When Claude said so.
    at: i64,
}

/// What Claude Code has told so far.
#[derive(Default)]
pub struct Seen {
    limits: Mutex<Vec<Limit>>,
    /// Names and percentages the phone has.
    shown: Mutex<Vec<(String, i64)>>,
    /// Context window of each model, 0 when Claude does not know the model.
    windows: Mutex<HashMap<String, i64>>,
    /// One question at a time, and when usage was last asked for.
    asking: tokio::sync::Mutex<Option<Instant>>,
    /// Finished runs, until they are in the database.
    spent: Mutex<Vec<Spent>>,
    /// The other AIs the owner connected, and which one does what. Here, so that it is wherever Claude is.
    pub brains: crate::brains::Hub,
}

/// (purpose, [input, cache read, cache creation, output])
pub type Spent = (&'static str, [i64; 4]);

impl Seen {
    /// Takes the numbers that come for free with any run, from one line of its output.
    pub fn line(&self, v: &Value) {
        match v["type"].as_str() {
            Some("rate_limit_event") => {
                let at = now() as i64;
                let mut all = self.limits.lock().unwrap();
                for (key, name) in [("five_hour", "5 giờ"), ("seven_day", "Tuần")] {
                    let w = &v["rate_limit_info"]["unifiedWindows"][key];
                    let Some(part) = w["utilization"].as_f64() else { continue };
                    let new = Limit { name: name.into(), pct: percent(part * 100.0), resets: w["resetsAt"].as_i64().unwrap_or(0) * 1000, at };
                    match all.iter_mut().find(|l| l.name == name) {
                        Some(l) => *l = new,
                        None => all.push(new),
                    }
                }
            }
            Some("result") => {
                let mut windows = self.windows.lock().unwrap();
                for (model, u) in v["modelUsage"].as_object().into_iter().flatten() {
                    // "[1m]" is a variant, and a transcript does not say which one it was.
                    if let Some(n) = u["contextWindow"].as_i64().filter(|n| *n > 0 && !model.contains('[')) {
                        windows.insert(model.clone(), n);
                    }
                }
            }
            _ => {}
        }
    }

    /// Tokens of a run from its result message. A session that is told more on the way gives one for each turn, and each
    /// counts only its own turn. What subagents used is not in there.
    pub fn spent(&self, purpose: &'static str, v: &Value) {
        let n = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens", "output_tokens"].map(|k| v["usage"][k].as_i64().unwrap_or(0));
        // A run refused for lack of use, or not logged in, says 0.
        if v["type"] == "result" && n.iter().any(|x| *x > 0) {
            self.spent.lock().unwrap().push((purpose, n));
        }
    }

    pub fn take_spent(&self) -> Vec<Spent> {
        std::mem::take(&mut self.spent.lock().unwrap())
    }

    /// Takes Claude's full answer about usage.
    fn answer(&self, v: &Value) -> Result<()> {
        if v["rate_limits_available"] == false {
            bail!("Tài khoản Claude trên máy tính không báo hạn mức (đăng nhập bằng khoá API, hoặc đã đăng xuất).");
        }
        let at = now() as i64;
        let all: Vec<_> = v["rate_limits"]["limits"].as_array().into_iter().flatten().filter_map(|l| {
            let kind = l["kind"].as_str()?;
            let name = match (kind, l["scope"]["model"]["display_name"].as_str()) {
                ("session", _) => "5 giờ".into(),
                ("weekly_all", _) => "Tuần".into(),
                (_, Some(model)) => format!("Tuần ({model})"),
                _ => kind.replace('_', " "),
            };
            Some(Limit { name, pct: percent(l["percent"].as_f64()?), resets: l["resets_at"].as_str().and_then(millis).unwrap_or(0), at })
        }).collect();
        if all.is_empty() {
            bail!("Claude Code chưa đọc được mức dùng lúc này, bạn thử lại sau ít phút.");
        }
        *self.limits.lock().unwrap() = all;
        Ok(())
    }

    /// Numbers that still hold: after a reset the old percentage says nothing any more.
    fn known(&self) -> Vec<Limit> {
        let mut all = self.limits.lock().unwrap().clone();
        let (now, newest) = (now() as i64, all.iter().map(|l| l.at).max().unwrap_or(0));
        // Runs report only the two main limits, so the others grow old beside them.
        all.retain(|l| (l.resets == 0 || l.resets > now) && newest - l.at < 3_600_000);
        all
    }

    /// The message for the phone. With `news` only when it would show something else than before.
    pub fn message(&self, news: bool) -> Option<Value> {
        let all = self.known();
        let short: Vec<_> = all.iter().map(|l| (l.name.clone(), l.pct)).collect();
        let mut shown = self.shown.lock().unwrap();
        if all.is_empty() || news && *shown == short {
            return None;
        }
        *shown = short;
        let limits: Vec<_> = all.iter().map(|l| json!({"name":l.name,"pct":l.pct,"resets":l.resets})).collect();
        Some(json!({"type":"usage","at":all.iter().map(|l| l.at).min(),"limits":limits,"note":""}))
    }

    /// Has Claude Code look the account's usage up. That uses no tokens.
    async fn refresh(&self, exe: &Path, dir: &Path) -> Result<()> {
        let mut asked = self.asking.lock().await;
        if asked.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) && !self.known().is_empty() {
            return Ok(());
        }
        let v = ask(exe, dir, json!({"subtype":"get_usage","skip_behaviors":true}), None).await?;
        self.answer(&v)?;
        *asked = Some(Instant::now());
        Ok(())
    }

    /// The model's context window, or 0. Asked once for a model that no run has reported yet; that uses no tokens either.
    async fn window(&self, exe: &Path, dir: &Path, model: &str) -> i64 {
        let _one = self.asking.lock().await;
        if let Some(n) = self.windows.lock().unwrap().get(model) {
            return *n;
        }
        let Ok(v) = ask(exe, dir, json!({"subtype":"get_context_usage","detail":"summary"}), Some(model)).await else { return 0 };
        // For a model it does not know Claude Code answers with a guess.
        let known = v["autocompactSource"] != "unknown-model" && v["model"] == model;
        let n = v["rawMaxTokens"].as_i64().filter(|_| known).unwrap_or(0);
        self.windows.lock().unwrap().insert(model.into(), n);
        n
    }
}

fn percent(p: f64) -> i64 {
    p.round().clamp(0.0, 100.0) as i64
}

/// One question to Claude Code itself, without a prompt, so no model runs and nothing is saved.
async fn ask(exe: &Path, dir: &Path, request: Value, model: Option<&str>) -> Result<Value> {
    let mut c = command(exe);
    c.args(["-p", "--restricted", "--strict-mcp-config", "--no-session-persistence", "--tools", "", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"]);
    if let Some(m) = model {
        c.args(["--model", m]);
    }
    c.current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).kill_on_drop(true);
    let mut child = c.spawn().context("Không chạy được Claude Code trên máy tính.")?;
    let line = format!("{}\n", json!({"type":"control_request","request_id":"1","request":request}));
    // Closed right after, which ends the program once it has answered.
    child.stdin.take().unwrap().write_all(line.as_bytes()).await?;
    let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output()).await.context("Claude Code không trả lời, bạn thử lại sau ít phút.")??;
    String::from_utf8_lossy(&out.stdout).lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "control_response" && v["response"]["subtype"] == "success")
        .map(|mut v| v["response"]["response"].take())
        .ok_or_else(|| anyhow!("Bản Claude Code trên máy tính không cho xem số này."))
}

/// Tokens in a session's context at its last answer, and the model, from the end of its transcript.
/// None right after a compaction: the size Claude notes there leaves out most of what the next turn really holds.
pub fn context(transcript: &Path) -> Option<(i64, String)> {
    let mut f = std::fs::File::open(transcript).ok()?;
    let len = f.metadata().ok()?.len();
    // Usually the last few KB are enough. One line with a picture can be megabytes.
    for want in [64 << 10, 512 << 10, 4 << 20, 16 << 20] {
        let from = len.saturating_sub(want);
        let mut b = vec![];
        f.seek(SeekFrom::Start(from)).ok()?;
        f.by_ref().take(want).read_to_end(&mut b).ok()?;
        let text = String::from_utf8_lossy(&b);
        for line in text.lines().skip(usize::from(from > 0)).collect::<Vec<_>>().into_iter().rev() {
            if !line.contains("\"usage\"") && !line.contains("compact_boundary") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            if v["isSidechain"] == true {
                continue;
            }
            if v["type"] == "system" && v["subtype"] == "compact_boundary" {
                return None;
            }
            let (m, u) = (&v["message"], &v["message"]["usage"]);
            let used = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[*k].as_i64()).sum();
            // Claude Code's own notices are written as answers of 0 tokens.
            if v["type"] == "assistant" && used > 0 {
                return Some((used, m["model"].as_str()?.into()));
            }
        }
        if from == 0 {
            break;
        }
    }
    None
}

/// The transcripts of these sessions, found in one pass over the folders.
fn transcripts(home: &Path, ids: &[String]) -> HashMap<String, PathBuf> {
    let dirs = std::fs::read_dir(home.join(".claude/projects")).into_iter().flatten().flatten();
    dirs.filter_map(|d| std::fs::read_dir(d.path()).ok()).flatten().flatten().filter_map(|f| {
        let id = f.file_name().to_str()?.strip_suffix(".jsonl")?.to_string();
        ids.contains(&id).then(|| (id, f.path()))
    }).collect()
}

impl App {
    /// Answers the owner who opened the usage screen.
    pub async fn usage_now(&self) -> Result<()> {
        let v = self.usage_json().await;
        self.push(v).await
    }

    pub async fn usage_json(&self) -> Value {
        let failed = self.sessions.seen.refresh(&self.sessions.exe, &self.data).await.err();
        self.sessions.seen.message(false).unwrap_or_else(|| {
            let why = failed.map_or("Chưa có số liệu, bạn thử lại sau ít phút.".into(), |e| e.to_string());
            json!({"type":"usage","at":now(),"limits":[],"note":why})
        })
    }

    /// After a run: shows the account's usage when it changed. The result that follows takes it along in one relay message.
    pub async fn show_usage(&self) {
        self.save_spend();
        if self.left() > LOW && let Some(v) = self.sessions.seen.message(true) {
            // A run is worth more than this number.
            let _ = self.push(v).await;
        }
    }

    /// "used", "model" and, when known, "max" of these sessions, by Claude's own session id.
    pub async fn contexts(&self, ids: Vec<String>) -> HashMap<String, Value> {
        let home = self.home.clone();
        let found = tokio::task::spawn_blocking(move || {
            transcripts(&home, &ids).into_iter().filter_map(|(id, p)| Some((id, context(&p)?))).collect::<Vec<_>>()
        }).await.unwrap_or_default();
        let (mut out, mut windows) = (HashMap::new(), HashMap::new());
        for (id, (used, model)) in found {
            if !windows.contains_key(&model) {
                windows.insert(model.clone(), self.sessions.seen.window(&self.sessions.exe, &self.data, &model).await);
            }
            let max = windows[&model];
            let mut v = json!({"used":used,"model":model});
            // More than fits means that it ran with a larger variant of the model.
            if max >= used {
                v["max"] = json!(max);
            }
            out.insert(id, v);
        }
        out
    }

    pub async fn show_context(&self, sid: &str, task: i64, real: &str) {
        if self.left() > LOW && let Some(mut v) = self.contexts(vec![real.into()]).await.remove(real) {
            (v["type"], v["sid"], v["task"]) = (json!("context"), json!(sid), json!(task));
            let _ = self.push(v).await;
        }
    }
}
