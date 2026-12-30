//! Claude Code sessions on this computer: list them, continue them, start new ones.
//! These are the owner's own full sessions, with their settings and tools.
use crate::claude::{NO_WINDOW, command, explain};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader}, sync::{mpsc, oneshot}};

/// Time spent waiting for the owner, which is not time spent working. It counts while a question is still open too.
#[derive(Default)]
pub struct Waits { done: Duration, open: u32, since: Option<std::time::Instant> }

impl Waits {
    pub fn ask(&mut self) {
        self.open += 1;
        self.since.get_or_insert_with(std::time::Instant::now);
    }

    pub fn answered(&mut self) {
        self.open = self.open.saturating_sub(1);
        if self.open == 0 {
            self.done += self.since.take().map_or(Duration::ZERO, |x| x.elapsed());
        }
    }

    pub fn total(&self) -> Duration {
        self.done + self.since.map_or(Duration::ZERO, |x| x.elapsed())
    }
}

/// The run waits for something that is not its own work, until this is dropped.
pub struct Paused(Arc<Mutex<Waits>>);

impl Paused {
    pub fn new(w: &Arc<Mutex<Waits>>) -> Self {
        w.lock().unwrap().ask();
        Self(w.clone())
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        self.0.lock().unwrap().answered();
    }
}

/// DeskDive for a run: how Claude Code reaches it, what Claude has to know, and the time spent waiting for others.
pub struct Screen {
    pub config: String,
    pub rules: String,
    pub waits: Arc<Mutex<Waits>>,
}

/// What a run just did: "tool" with "Name\targument", or "claude" with its words.
pub type Step = (&'static str, String);

/// Something Claude may only do with a yes: a rule of the repo or of Claude Code itself says so.
pub struct Permit {
    pub text: String,
    /// The command itself, and where it would run.
    pub command: String,
    /// The file a tool such as Edit or Write is aimed at, as Claude wrote it.
    pub path: String,
    pub cwd: PathBuf,
    pub answer: oneshot::Sender<bool>,
    /// Why a no was said without the owner, for Claude to hear instead of "the owner said no".
    pub why: Arc<Mutex<String>>,
}

/// What a run may reach. `Look` and `Guarded` are for runs started by other people's words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// The owner's own settings and tools.
    Full,
    /// Files in its folder and nothing else, whatever the owner's settings allow.
    Look,
    /// A look-up by the agent of a repo with its own kit (kit.rs): its skills, subagents and programs, and every command
    /// comes as a Permit to be judged, also those of subagents. Nothing changes files.
    Guarded,
}

/// What Claude hears when a command of a guarded look-up is refused.
pub const LOOK_NO: &str = "Lệnh này không nằm trong phần chỉ đọc. Dùng cách đọc khác, hoặc ghi điều cần chủ làm vào can_hoi.";

pub struct Sessions {
    pub exe: PathBuf,
    /// Permission mode for prompts from the phone, where nobody can answer a dialog.
    pub mode: String,
    pub running: Mutex<HashMap<String, Live>>,
    pub seen: Arc<crate::usage::Seen>,
    #[cfg(test)]
    pub fake: Option<fn(&str) -> String>,
}

/// A run in progress: a way to stop it, and a way to say more to it.
pub struct Live {
    /// Tells this run from a newer one under the same key.
    run: u64,
    /// Milliseconds since 1970.
    since: u64,
    stop: oneshot::Sender<()>,
    more: mpsc::UnboundedSender<String>,
}

/// Takes the run off the list however it ends, also when its caller is dropped.
struct Listed<'a>(&'a Sessions, &'a str, u64);

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        let mut all = self.0.running.lock().unwrap();
        if all.get(self.1).is_some_and(|l| l.run == self.2) {
            all.remove(self.1);
        }
    }
}

pub fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64)
}

fn user(text: &str) -> Vec<u8> {
    format!("{}\n", json!({"type":"user","message":{"role":"user","content":text}})).into_bytes()
}

pub enum Start {
    New(String),
    Continue(String),
    /// Copies a conversation that is open elsewhere and goes on in the copy.
    Fork(String),
}

fn valid(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// For tests: what an agent leaves after a change of code, a branch with one commit in a worktree beside its folder.
#[cfg(test)]
fn fake_branch(cwd: &Path) -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let branch = format!("fix/t-{n}");
    let wt = cwd.parent().and_then(Path::parent).unwrap_or(cwd).join(format!("wt-{n}")).to_string_lossy().into_owned();
    let git = |dir: &Path, args: &[&str]| drop(std::process::Command::new("git").current_dir(dir).args(args).output());
    git(cwd, &["worktree", "add", "-q", "-b", branch.as_str(), wt.as_str(), "HEAD"]);
    let _ = std::fs::write(Path::new(&wt).join("a.txt"), "a+b");
    git(Path::new(&wt), &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qam", "sửa"]);
    branch
}

pub fn new_id() -> String {
    use aes_gcm::aead::{OsRng, rand_core::RngCore};
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

impl Sessions {
    /// Sessions open right now, as Claude Code itself reports them.
    pub async fn live(&self) -> Result<Vec<Value>> {
        let mut c = command(&self.exe);
        c.args(["agents", "--json"]).stdin(Stdio::null()).creation_flags(NO_WINDOW).kill_on_drop(true);
        let out = tokio::time::timeout(Duration::from_secs(30), c.output()).await.context("Claude không trả lời")??;
        serde_json::from_slice(&out.stdout).map_err(|_| anyhow!("không đọc được danh sách phiên Claude"))
    }

    /// Runs one prompt to the end. Returns the session id to continue from and the answer.
    /// What Claude says and does on the way goes to `progress`. `reach` says what the run may touch (see `Reach`).
    /// `screen` is for the owner's own work and is left out of the other kinds of run.
    /// `never`: what this run may not do even where the owner's settings allow it.
    /// `permits` takes what needs the owner's yes. Without it all of that is refused.
    /// `dirs`: folders it may read besides its own, such as the files of its task (files.rs).
    #[allow(clippy::too_many_arguments)]
    pub async fn prompt(&self, key: &str, start: Start, cwd: &Path, text: &str, progress: Option<mpsc::UnboundedSender<Step>>, permits: Option<mpsc::UnboundedSender<Permit>>, reach: Reach, screen: Option<Screen>, never: &str, dirs: &[PathBuf]) -> Result<(String, String)> {
        if !cwd.is_dir() {
            bail!("không có thư mục {}", cwd.display());
        }
        // Without somebody to judge each command, the repo's own rules would decide what runs.
        if reach == Reach::Guarded && permits.is_none() {
            bail!("tra code theo bộ hướng dẫn của repo cần có người xét từng lệnh");
        }
        #[cfg(test)]
        if let Some(f) = self.fake {
            let (Start::New(id) | Start::Continue(id) | Start::Fork(id)) = start;
            let (stop, _s) = oneshot::channel();
            let (more, mut said) = mpsc::unbounded_channel();
            let _listed = self.list(key, Live { run: 0, since: now(), stop, more })?;
            let mut text = text.to_string();
            if text.contains("CHỜ THÊM") {
                if let Some(p) = &progress {
                    let _ = p.send(("claude", "đang chạy tsc".into()));
                    let _ = p.send(("tool", "Bash\tnpx tsc".into()));
                }
                text = said.recv().await.unwrap();
            }
            if text.contains("XIN QUYỀN") {
                let (answer, yes) = oneshot::channel();
                let ask = json!({"tool_name":"Bash","input":{"command":"swm.exe jira exec spec.json --confirm","description":"tạo Task"}});
                let _ = permits.unwrap().send(Permit { text: wants(&ask, cwd), command: String::new(), path: String::new(), cwd: cwd.into(), answer, why: Default::default() });
                return Ok((id, if yes.await == Ok(true) { "đã tạo Task <tra_loi_slack>dạ xong ạ</tra_loi_slack>".into() } else { format!("chưa tạo\n\n⚠️ 1 {BLOCKED}") }));
            }
            // Like an agent that changed code: a branch of its own in a worktree beside the repo, with one commit. One that
            // goes on with work on a branch stays on it.
            if text.contains("SỬA NHÁNH") && !text.contains("đã có code trên nhánh") {
                return Ok((id, format!("{} <nhanh>{}</nhanh>", f(&text), fake_branch(cwd))));
            }
            // Like an agent that brought a repo here: "…/FAKE-CLONE/<name>.git" becomes a repo of that name.
            if let Some(name) = text.split("FAKE-CLONE/").nth(1).and_then(|x| x.split(['.', '"', ' ', '\n']).next()).filter(|_| text.contains("git clone")) {
                let to = cwd.join(name);
                std::fs::create_dir_all(&to)?;
                for args in [&["init", "-q"][..], &["commit", "-q", "--allow-empty", "-m", "x"]] {
                    std::process::Command::new("git").current_dir(&to).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output()?;
                }
            }
            return Ok((id, f(&text)));
        }
        let mut c = command(&self.exe);
        c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--replay-user-messages"])
            .args(if permits.is_some() { &["--permission-prompts", "host", "--permission-prompt-tool", "stdio"][..] } else { &["--permission-prompts", "none"] });
        match reach {
            Reach::Look => {
                c.args(["--restricted", "--strict-mcp-config", "--tools", "Read,Grep,Glob"]).args(["--disallowedTools", &crate::claude::secrets()]);
            }
            Reach::Guarded => {
                // The ask rule wins over the repo's own allow rules, so every command comes here, also from subagents.
                // Each command starts in the folder of the run, which is the folder it is judged in.
                c.env("CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR", "1");
                c.args(["--permission-mode", "default", "--strict-mcp-config", "--tools", "Read,Grep,Glob,Skill,Agent,Bash"])
                    .args(["--settings", r#"{"permissions":{"ask":["Bash","PowerShell"]}}"#])
                    .args(["--disallowedTools", &format!("{},Edit,Write,NotebookEdit,WebFetch,WebSearch", crate::claude::secrets())]);
            }
            Reach::Full => {
                c.args(["--permission-mode", &self.mode]);
                if !never.is_empty() {
                    c.args(["--disallowedTools", never]);
                }
                if let Some(s) = &screen {
                    // A step may wait for its turn and for the owner's answer.
                    c.env("MCP_TOOL_TIMEOUT", "1200000");
                    c.args(["--mcp-config", &s.config, "--allowedTools", "mcp__deskdive", "--append-system-prompt", &s.rules]);
                }
            }
        }
        let guarded = reach == Reach::Guarded;
        for d in dirs {
            c.arg("--add-dir").arg(d);
        }
        let (flag, id) = match &start {
            Start::New(id) => ("--session-id", id),
            Start::Continue(id) | Start::Fork(id) => ("--resume", id),
        };
        if !valid(id) {
            bail!("mã phiên không hợp lệ");
        }
        c.args([flag, id]);
        if matches!(start, Start::Fork(_)) {
            c.arg("--fork-session");
        }
        let (stop, stopped) = oneshot::channel();
        let (more, mut said) = mpsc::unbounded_channel::<String>();
        let _listed = self.list(key, Live { run: 0, since: now(), stop, more })?;
        let held = screen.as_ref().map_or_else(Default::default, |s| s.waits.clone());
        let work = async {
            let (answered, mut answers) = mpsc::unbounded_channel::<(Value, Value, Option<bool>, String)>();
            let (mut child, job) = crate::job::spawn(c.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()))
                .context("không chạy được Claude Code trên máy tính (có thể đã bị gỡ hoặc đang cập nhật)")?;
            let mut stdin = child.stdin.take().unwrap();
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            let mut stderr = child.stderr.take().unwrap();
            let errors = tokio::spawn(async move {
                let mut b = vec![];
                let _ = stderr.read_to_end(&mut b).await;
                String::from_utf8_lossy(&b).trim().chars().take(500).collect::<String>()
            });
            // A failed write shows up as the end of the output below.
            let _ = stdin.write_all(&user(text)).await;
            // Claude echoes each message when it takes it in, so an answer counts only when none is left waiting.
            let (mut waiting, mut sent, mut last) = (1, 1, None);
            let mut turned = vec![];
            let v = loop {
                tokio::select! {
                    // An answer came, a message was never echoed, and Claude has gone quiet.
                    () = tokio::time::sleep(Duration::from_secs(60)), if last.is_some() => { said.close(); break last.take().unwrap() }
                    Some(t) = said.recv() => {
                        (waiting, sent) = (waiting + 1, sent + 1);
                        let _ = stdin.write_all(&user(&t)).await;
                    }
                    Some((id, input, yes, why)) = answers.recv() => {
                        held.lock().unwrap().answered();
                        let _ = stdin.write_all(&decision(&id, &input, yes, guarded, &why)).await;
                    }
                    line = lines.next_line() => {
                        let Some(line) = line? else { bail!(explain(&errors.await.unwrap_or_default())) };
                        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                        self.seen.line(&v);
                        self.seen.spent(if reach == Reach::Full { "Phiên Claude" } else { "Tra code" }, &v);
                        turned.extend(turned_away(&v));
                        match v["type"].as_str() {
                            Some("control_request") if v["request"]["subtype"] == "can_use_tool" => {
                                let (r, answered) = (&v["request"], answered.clone());
                                held.lock().unwrap().ask();
                                let (id, input) = (v["request_id"].clone(), r["input"].clone());
                                let (answer, yes) = oneshot::channel();
                                // These are questions to somebody at the computer, which a yes does not answer. A guarded
                                // look-up has only its commands judged; anything else it asks for is a no.
                                let asks = !matches!(r["tool_name"].as_str(), Some("AskUserQuestion" | "ExitPlanMode")) && (!guarded || r["tool_name"] == "Bash");
                                let why: Arc<Mutex<String>> = Default::default();
                                let sent = asks && permits.as_ref().is_some_and(|to| to.send(Permit { text: wants(r, cwd), command: s_of(&input["command"]), path: aimed_at(&input), cwd: cwd.into(), answer, why: why.clone() }).is_ok());
                                tokio::spawn(async move {
                                    let yes = if sent { yes.await.ok() } else { None };
                                    let why = why.lock().unwrap().clone();
                                    let _ = answered.send((id, input, yes, why));
                                });
                            }
                            Some("user") if v["isReplay"] == true => waiting -= 1,
                            Some("assistant") if v["parent_tool_use_id"].is_null() => {
                                last = None;
                                if let Some(p) = &progress {
                                    steps(&v, cwd).into_iter().for_each(|s| drop(p.send(s)));
                                }
                            }
                            Some("result") if v["is_error"] == true || waiting <= 0 || sent == 1 => {
                                // From here on `more` refuses, and the caller keeps the words for the next run.
                                said.close();
                                match said.try_recv() {
                                    Ok(t) if v["is_error"] != true => {
                                        (waiting, sent) = (waiting + 1, sent + 1);
                                        let _ = stdin.write_all(&user(&t)).await;
                                    }
                                    _ => break v,
                                }
                            }
                            Some("result") => last = Some(v),
                            _ => {}
                        }
                    }
                }
            };
            drop(stdin);
            // Lets Claude save the conversation before it is let go.
            if tokio::time::timeout(Duration::from_secs(20), child.wait()).await.is_ok() {
                // A server or an app it opened for the owner stays. Stopping the run ends those too, and so does waiting for
                // somebody's answer, which can take days.
                if !v["result"].as_str().is_some_and(|x| x.contains("<hoi_ho>")) {
                    job.release();
                }
            }
            if v["is_error"] == true || v["subtype"].as_str().is_some_and(|s| s != "success") {
                bail!(explain(v["result"].as_str().or(v["subtype"].as_str()).unwrap_or("không rõ")));
            }
            let mut answer = v["result"].as_str().filter(|x| !x.trim().is_empty()).unwrap_or(SILENT).to_string();
            let denied = v["permission_denials"].as_array().into_iter().flatten().filter(|d| !turned.iter().any(|t| d["tool_use_id"] == **t)).count();
            if denied > 0 {
                answer += &format!("\n\n⚠️ {denied} {BLOCKED}");
            }
            Ok((v["session_id"].as_str().unwrap_or(id).to_string(), answer))
        };
        tokio::select! {
            r = work => r,
            _ = stopped => Err(anyhow!("đã dừng")),
            () = async {
                let from = std::time::Instant::now();
                while from.elapsed() < Duration::from_secs(3 * 3600) + held.lock().unwrap().total() {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            } => Err(anyhow!("chạy quá 3 tiếng (không tính lúc chờ bạn cho phép) nên đã dừng")),
        }
    }

    pub fn busy(&self, key: &str) -> bool {
        self.running.lock().unwrap().contains_key(key)
    }

    #[cfg(test)]
    pub fn occupy(&self, key: &str) {
        let live = Live { run: u64::MAX, since: now(), stop: oneshot::channel().0, more: mpsc::unbounded_channel().0 };
        self.running.lock().unwrap().insert(key.into(), live);
    }

    fn list<'a>(&'a self, key: &'a str, mut live: Live) -> Result<Listed<'a>> {
        static RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        live.run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut all = self.running.lock().unwrap();
        if all.contains_key(key) {
            bail!("phiên này đang chạy dở, đợi xong hoặc bấm Dừng");
        }
        let listed = Listed(self, key, live.run);
        all.insert(key.into(), live);
        Ok(listed)
    }

    /// Adds to a run in progress. Claude reads it after the step it is on. False when there is no such run.
    pub fn more(&self, key: &str, text: &str) -> bool {
        self.running.lock().unwrap().get(key).is_some_and(|l| l.more.send(text.into()).is_ok())
    }

    /// When the run in progress began, or 0 without one.
    pub fn since(&self, key: &str) -> u64 {
        self.running.lock().unwrap().get(key).map_or(0, |l| l.since)
    }

    pub fn stop(&self, key: &str) -> bool {
        self.running.lock().unwrap().remove(key).is_some_and(|l| l.stop.send(()).is_ok())
    }
}

/// Steps that a hook of the project itself stopped. Claude is told what to use instead, so nobody's yes was missing.
pub fn turned_away(v: &Value) -> Vec<String> {
    v["message"]["content"].as_array().into_iter().flatten()
        .filter(|b| v["type"] == "user" && b["type"] == "tool_result" && b["is_error"] == true && b["content"].to_string().contains("hook error"))
        .map(|b| s_of(&b["tool_use_id"])).collect()
}

/// End of the answer when Claude wanted to do things it may not do without someone at the computer.
pub const BLOCKED: &str = "thao tác không chạy vì chưa có bạn cho phép.";
pub const SILENT: &str = "(không có câu trả lời)";

fn s_of(v: &Value) -> String {
    v.as_str().unwrap_or("").into()
}

/// Answers Claude's request. No answer is a no. `look`: the run is a guarded look-up, where a no only means that this
/// way of reading is not one that is let through. `why`: a no that was said without the owner, and why.
fn decision(id: &Value, input: &Value, yes: Option<bool>, look: bool, why: &str) -> Vec<u8> {
    let r = match yes {
        Some(true) => json!({"behavior":"allow","updatedInput":input}),
        _ if look => json!({"behavior":"deny","message":LOOK_NO}),
        Some(false) if !why.is_empty() => json!({"behavior":"deny","message":why}),
        Some(false) => json!({"behavior":"deny","message":"Chủ đã xem trên điện thoại và KHÔNG cho phép. Đừng làm bước này bằng cách khác."}),
        None => json!({"behavior":"deny","message":"Không có ai trả lời. Bước này CHƯA được làm, đừng làm bằng cách khác. Cần hỏi chủ thì ghi vào can_hoi."}),
    };
    format!("{}\n", json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":r}})).into_bytes()
}

/// The file a tool such as Edit, Write or NotebookEdit is aimed at.
fn aimed_at(input: &Value) -> String {
    ["file_path", "notebook_path", "path"].iter().find_map(|k| input[*k].as_str()).unwrap_or("").into()
}

/// What Claude wants to do, for the owner to read before saying yes. Nothing is left out without saying so.
fn wants(r: &Value, cwd: &Path) -> String {
    let (name, input) = (r["tool_name"].as_str().unwrap_or("?"), &r["input"]);
    let what = match input["command"].as_str() {
        Some(c) => c.to_string(),
        None => input.as_object().into_iter().flatten().map(|(k, v)| format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), String::from))).collect::<Vec<_>>().join("\n"),
    };
    let what = hide(&what);
    let all = what.chars().count();
    let what = if all > 3000 { format!("⚠️ Dài quá, còn {} ký tự không hiện ở đây.\n{}…", all - 3000, what.chars().take(3000).collect::<String>()) } else { what };
    let why = input["description"].as_str().filter(|_| input["command"].is_string()).map_or(String::new(), |d| format!("\n\nClaude nói là để: {}", d.split_whitespace().collect::<Vec<_>>().join(" ")));
    format!("Claude muốn {}:\n{what}{why}\n\nThư mục: {}\nChỉ cho phép đúng lần này.", match name { "Bash" | "PowerShell" => "chạy lệnh".into(), n => format!("dùng {n}") }, cwd.display())
}

/// The steps in one line of Claude's output, for the owner to follow along.
pub fn steps(v: &Value, cwd: &Path) -> Vec<Step> {
    if v["type"] != "assistant" || !v["parent_tool_use_id"].is_null() {
        return vec![];
    }
    let here = format!("{}\\", cwd.display());
    v["message"]["content"].as_array().into_iter().flatten().filter_map(|b| {
        if let Some(t) = b["text"].as_str().filter(|t| !t.trim().is_empty()) {
            return Some(("claude", t.trim().into()));
        }
        let name = b["name"].as_str().filter(|_| b["type"] == "tool_use")?;
        let input = &b["input"];
        if let Some(tool) = name.strip_prefix("mcp__deskdive__") {
            return Some(("tool", format!("Máy tính\t{}", screen_word(tool, input))));
        }
        let known = ["command", "file_path", "path", "pattern", "url", "query", "description", "prompt"];
        let arg = known.iter().find_map(|k| input[*k].as_str()).or_else(|| input.as_object()?.values().find_map(Value::as_str)).unwrap_or("");
        let arg = arg.replace(&here, "").split_whitespace().collect::<Vec<_>>().join(" ");
        // Hidden before it is cut, or half a secret could be left over that no longer looks like one.
        Some(("tool", format!("{name}\t{}", hide(&arg)).chars().take(200).collect()))
    }).collect()
}

/// What a step on the screen does, in a few words. What is typed stays on the computer.
pub fn screen_word(tool: &str, input: &Value) -> &'static str {
    let act = input["action"].as_object().and_then(|a| a.keys().next()).map_or("", String::as_str);
    match (tool, act) {
        ("desktop_observe", _) => "Nhìn màn hình",
        (_, "click") => "Bấm chuột",
        (_, "text") => "Gõ chữ",
        (_, "key") => "Nhấn phím",
        (_, "scroll") => "Cuộn",
        (_, "drag") => "Kéo thả",
        ("desktop_act", _) => "Thao tác",
        _ => "Kiểm tra phiên điều khiển",
    }
}

/// Puts dots where a password, key or token seems to be.
pub fn hide(text: &str) -> String {
    cover(text, true)
}

/// `guess`: also what only looks like a key because it is long, which branch names and commit hashes do too.
pub fn cover(text: &str, guess: bool) -> String {
    const DOTS: &str = "•••";
    let (mut next, mut user) = (false, false);
    text.split(' ').map(|word| {
        let l = word.to_lowercase();
        let about = |s: &str| ["password", "passwd", "pwd", "secret", "token", "apikey", "api_key", "api-key", "access_key", "private_key", "mật_khẩu"].iter().any(|k| s.contains(k));
        let (was, bearer) = (next && (!user || word.contains(':')), l.ends_with("bearer") || l.ends_with("basic"));
        // "--password x", "token: x", "Bearer x" and curl's "-u name:x" have the value in the next word.
        user = l == "-u";
        next = bearer || user || about(&l) && (l.starts_with('-') && !l.contains('=') || l.ends_with([':', '=']));
        if was && !next {
            return DOTS.into();
        }
        if let Some(i) = word.match_indices(['=', ':']).map(|x| x.0).find(|i| about(&word[..*i].to_lowercase()) && i + 1 < word.len()) {
            return format!("{}{DOTS}", &word[..=i]);
        }
        // user:password@host
        if let Some((a, rest)) = word.split_once("://")
            && let Some((who, host)) = rest.split_once('@').filter(|x| x.0.contains(':'))
        {
            return format!("{a}://{}:{DOTS}@{host}", who.split(':').next().unwrap_or(""));
        }
        // Long runs that mix letters and digits, piece by piece so that paths stay readable.
        let piece = |c: char| c.is_ascii_alphanumeric() || "_-+".contains(c);
        let mut out = String::new();
        let mut rest = word;
        while !rest.is_empty() {
            let n = rest.find(|c| !piece(c)).unwrap_or(rest.len());
            let (p, digits) = (&rest[..n], rest[..n].bytes().filter(u8::is_ascii_digit).count());
            let known = ["sk-", "ghp_", "github_pat_", "xox", "AKIA", "eyJ", "glpat-", "gho_", "ghs_", "npm_", "hf_", "AIza", "ASIA", "sk_live_", "rk_live_", "xapp-"].iter().any(|k| p.starts_with(k));
            out += if guess && n >= 20 && digits >= 3 && digits < n || n >= 12 && known { DOTS } else { p };
            let gap = rest[n..].find(piece).unwrap_or(rest.len() - n);
            out += &rest[n..n + gap];
            rest = &rest[n + gap..];
        }
        out
    }).collect::<Vec<_>>().join(" ")
}

/// Claude's own record of a session, once there is one.
pub fn transcript(home: &Path, id: &str) -> Option<PathBuf> {
    let dirs = std::fs::read_dir(home.join(".claude/projects")).into_iter().flatten().flatten();
    dirs.map(|d| d.path().join(format!("{id}.jsonl"))).find(|p| valid(id) && p.is_file())
}

/// "2026-12-25T15:11:26.123Z" as milliseconds since 1970.
pub fn millis(t: &str) -> Option<i64> {
    let n = |a: usize, b: usize| t.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    // Counts years from March, so the leap day comes last.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 719469;
    Some((((days * 24 + n(11, 13)?) * 60 + n(14, 16)?) * 60 + n(17, 19)?) * 1000 + n(20, 23).unwrap_or(0))
}

/// The last few things said in a session, from its transcript.
pub fn history(home: &Path, id: &str, n: usize) -> Vec<Value> {
    let Some(path) = transcript(home, id) else { return vec![] };
    let text = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut out = vec![];
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let how = match v["type"].as_str() {
            Some("user") if v["isMeta"] != true => "me",
            Some("assistant") => "claude",
            _ => continue,
        };
        if v["isSidechain"] == true {
            continue;
        }
        let c = &v["message"]["content"];
        let said = match c.as_str() {
            Some(s) => s.to_string(),
            None => c.as_array().into_iter().flatten().filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str()).filter(|t| !t.starts_with('<')).collect::<Vec<_>>().join("\n"),
        };
        let said = said.trim();
        if said.is_empty() || said.starts_with('<') {
            continue;
        }
        out.push(json!({"how":how,"text":said.chars().take(1500).collect::<String>(),"at":v["timestamp"].as_str().and_then(millis).unwrap_or(0)}));
        if out.len() == n {
            break;
        }
    }
    out.reverse();
    out
}
