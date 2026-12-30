//! Runs Claude Code headless, without a shell. Only `Work` may use the web. Each mode gets only its own tools.
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use crate::sessions::{Step, steps};
use tokio::{io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader}, process::Command, sync::mpsc::UnboundedSender};

pub const NO_WINDOW: u32 = 0x0800_0000;
/// Files no run started by other people's words may read: where passwords and keys usually are.
const HIDDEN: &[&str] = &[
    ".env", ".env.*", "*.env", "*.pem", "*.key", "*.pfx", "*.p12", "*.jks", "*.keystore", "*.ppk", "id_rsa*", "id_ed25519*", "id_ecdsa*", ".ssh/**", ".aws/**", ".kube/**",
    ".npmrc", ".yarnrc.yml", ".pypirc", ".netrc", "_netrc", ".pgpass", ".htpasswd", ".git-credentials", ".git/config", ".docker/config.json",
    "appsettings*.json", "local.settings.json", "web*.config", "app*.config", "connectionstrings*", "docker-compose*", "compose.yml", "compose.yaml", "compose.*.yml", "compose.*.yaml",
    "keystore.properties", "local.properties", "gradle.properties", "application*.properties", "application*.yml", "application*.yaml", "*.tfvars", "*.tfstate*",
    "credentials*", "secrets*", "secret.*", "service-account*.json", "serviceaccount*.json", "wp-config.php", "database.yml",
];

pub fn secrets() -> String {
    HIDDEN.iter().map(|f| format!("Read(//**/{f})")).collect::<Vec<_>>().join(",")
}

/// Whether a file is one of those, by its name or the folder it is in.
pub fn hidden(file: &Path) -> bool {
    let path = file.to_string_lossy().replace('\\', "/").to_lowercase();
    let name = path.rsplit('/').next().unwrap_or("");
    HIDDEN.iter().any(|p| match p.strip_suffix("/**") {
        Some(dir) => path.contains(&format!("/{dir}/")),
        None if p.contains('/') => path.ends_with(&format!("/{p}")),
        None => {
            let mut left = name;
            let parts: Vec<_> = p.split('*').collect();
            parts.iter().enumerate().all(|(i, x)| {
                let at = if i + 1 == parts.len() && i > 0 { left.ends_with(x).then(|| left.len() - x.len()) } else { left.find(x) };
                let ok = at.is_some_and(|at| i > 0 || at == 0) && (parts.len() > 1 || name == *x);
                left = at.map_or(left, |at| &left[at + x.len()..]);
                ok
            })
        }
    })
}

/// Turns `data` back in everything Claude answered.
pub fn restored(v: Value) -> Value {
    match v {
        Value::String(s) => crate::store::restore(&s).into(),
        Value::Array(a) => a.into_iter().map(restored).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, restored(v))).collect(),
        v => v,
    }
}

#[cfg(test)]
pub type Fake = Box<dyn Fn(&str, Mode, &Path) -> Value + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Read,
    /// No task runs in it: code is changed by the agent of its repo. The other brains are still tried in it.
    #[cfg_attr(not(test), allow(dead_code))]
    Edit,
    /// DeskDive's screen, mouse and keyboard tools, and no file tools.
    Desktop,
    /// Files in its own folder, and the web.
    Work,
    /// Only thinks about what is in the prompt: no tools at all.
    Learn,
    /// Says yes or no to one command of a session, from the command alone: no tools at all.
    Judge,
    /// The same for a command of a look-up that uses a program of the repo, and whether that program with that first
    /// word only ever reads: no tools at all.
    Vet,
}

impl Mode {
    /// What the owner reads next to the tokens it used.
    fn purpose(self) -> &'static str {
        match self {
            Mode::Read => "Đọc tin",
            Mode::Edit => "Sửa code",
            Mode::Desktop => "Thao tác máy",
            Mode::Learn => "Tự học",
            Mode::Judge => "Xét quyền",
            Mode::Vet => "Xét lệnh tra code",
            Mode::Work => "Việc khác",
        }
    }
}

pub struct Claude {
    pub exe: PathBuf,
    pub model: Option<String>,
    pub budget: f64,
    pub deskdive: PathBuf,
    pub seen: std::sync::Arc<crate::usage::Seen>,
    #[cfg(test)]
    pub fake: Option<Fake>,
}

/// A program in one of the folders of PATH.
pub fn in_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path).filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| p.is_file())
}

pub fn find() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").context("thiếu USERPROFILE")?);
    find_in(&home, &std::env::var_os("PATH").unwrap_or_default())
}

/// The binary bundled with the newest VS Code extension, or else the one installed by itself.
pub fn find_in(home: &Path, path: &OsStr) -> Result<PathBuf> {
    let mut found: Vec<(Vec<u32>, PathBuf)> = vec![];
    for e in std::fs::read_dir(home.join(".vscode/extensions")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("anthropic.claude-code-") else { continue };
        let version = rest.split('-').next().unwrap_or("");
        let exe = e.path().join("resources/native-binary/claude.exe");
        if exe.exists() {
            found.push((version.split('.').filter_map(|p| p.parse().ok()).collect(), exe));
        }
    }
    found.sort();
    found.pop().map(|f| f.1)
        .or_else(|| Some(home.join(".local/bin/claude.exe")).filter(|p| p.is_file()))
        .or_else(|| in_path(path, "claude.exe"))
        .ok_or_else(|| anyhow!("không tìm thấy Claude Code trên máy (đã tìm trong VS Code, .local\\bin và PATH)"))
}

/// VS Code deletes the old version when it updates the extension, so the path can go stale while this program runs.
pub fn current(exe: &Path, find: impl FnOnce() -> Result<PathBuf>) -> PathBuf {
    if exe.exists() { exe.into() } else { find().unwrap_or_else(|_| exe.into()) }
}

/// A command for the Claude that is installed now.
pub fn command(exe: &Path) -> Command {
    Command::new(if cfg!(test) { exe.into() } else { current(exe, find) })
}

/// Between the rules, which are the same for every message, and what this message is about.
pub const RULES_END: &str = "\n\u{1}\n";

/// Start of the message when the account has no more use left for now.
pub const LIMIT: &str = "Claude đã hết lượt dùng";

/// Claude's own words for why it failed, as something the owner can act on.
pub fn explain(why: &str) -> String {
    let l = why.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| l.contains(w));
    let why: String = why.chars().take(400).collect();
    if l.contains("limit") && has(&["hit your", "reached", "usage", "rate"]) {
        format!("{LIMIT} ({why}).")
    } else if has(&["not logged in", "/login", "oauth", "authenticat", "invalid api key"]) {
        "Claude trên máy tính đã bị đăng xuất. Cần mở Claude Code trên máy (trong VS Code, hoặc gõ claude) và đăng nhập lại.".into()
    } else {
        format!("Claude báo lỗi: {why}")
    }
}

fn triage_schema() -> Value {
    let event = json!({"type":"object","additionalProperties":false,"properties":{"op":{"type":"string","enum":["add","change","drop","done"]},"event":{"type":"integer"},"kind":{"type":"string","enum":["event","todo"]},"title":{"type":"string"},"place":{"type":"string"},"people":{"type":"string"},"note":{"type":"string"},"start":{"type":"string"},"end":{"type":"string"},"all_day":{"type":"boolean"},"remind":{"type":"array","items":{"type":"integer"}},"repeat":{"type":"string","enum":["","daily","weekdays","weekly","monthly","yearly"]},"until":{"type":"string"},"day":{"type":"string"},"from":{"type":"string"}},
                "required":["op","event","kind","title","place","people","note","start","end","all_day","remind","repeat","until","day","from"]});
    json!({"type":"object","additionalProperties":false,
        "properties":{
            "kind":{"type":"string","enum":["fix","session","desktop","work","reply","question","fyi"]},
            "title":{"type":"string"},"summary":{"type":"string"},"plan":{"type":"string"},
            "repo":{"type":"string"},"draft":{"type":"string"},"to":{"type":"string"},"file":{"type":"string"},"auto":{"type":"string"},"about":{"type":"integer"},"new_topic":{"type":"boolean"},"go":{"type":"boolean"},"send_after":{"type":"boolean"},"session":{"type":"string"},"status":{"type":"string"},"learn":{"type":"string"},"status_from":{"type":"string"},"learn_from":{"type":"string"},"events":{"type":"array","maxItems":20,"items":event},"question":{"type":"string"},"look":{"type":"string"},"clone":{"type":"string"},"ended":{"type":"boolean"},"priority":{"type":"string","enum":["gấp","cao","thường","thấp"]},"priority_why":{"type":"string"},"helper":{"type":"string"}},
        "required":["helper","priority","priority_why","look","clone","ended","kind","title","summary","plan","repo","draft","to","file","auto","about","new_topic","go","send_after","session","status","learn","status_from","learn_from","events","question"]})
}

fn learn_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["habits"],
        "properties":{"habits":{"type":"array","maxItems":3,"items":{"type":"object","additionalProperties":false,"required":["text","from"],
            "properties":{"text":{"type":"string"},"from":{"type":"array","items":{"type":"integer"}}}}}}})
}

fn judge_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["why","allow"],"properties":{"why":{"type":"string"},"allow":{"type":"boolean"}}})
}

/// A schema of its own, so that the judge of handed-over work stays as it is.
fn vet_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"required":["why","allow","always"],"properties":{"why":{"type":"string"},"allow":{"type":"boolean"},"always":{"type":"boolean"}}})
}

fn fix_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "properties":{"summary":{"type":"string"},"draft":{"type":"string"},"question":{"type":"string"}},
        "required":["summary","draft","question"]})
}

fn work_schema() -> Value {
    json!({"type":"object","additionalProperties":false,
        "properties":{"summary":{"type":"string"},"draft":{"type":"string"},"question":{"type":"string"},"file":{"type":"string"}},
        "required":["summary","draft","question","file"]})
}

/// The shape of the answer of a run in this mode.
pub fn schema(mode: Mode) -> Value {
    match mode {
        Mode::Read => triage_schema(),
        Mode::Learn => learn_schema(),
        Mode::Judge => judge_schema(),
        Mode::Vet => vet_schema(),
        Mode::Work => work_schema(),
        Mode::Edit | Mode::Desktop => fix_schema(),
    }
}

impl Claude {
    /// `way`: where DeskDive asks the owner about a step, for the desktop only. Another AI does the run when the owner
    /// chose one for its use (brains.rs); the desktop stays with Claude.
    #[allow(clippy::too_many_arguments)]
    pub async fn run(
        &self,
        prompt: &str,
        cwd: &Path,
        dirs: &[PathBuf],
        mode: Mode,
        limit: Duration,
        progress: Option<UnboundedSender<Step>>,
        way: &str,
    ) -> Result<Value> {
        if let Some(u) = crate::brains::Use::of(mode)
            && let Some(list) = self.seen.brains.order(u)
        {
            return self.seen.brains.run_for(self, list, u, prompt, cwd, dirs, mode, limit, progress, way).await;
        }
        Ok(self.run_claude(prompt, cwd, dirs, mode, limit, progress, way, crate::brains::As::default()).await?.0)
    }

    /// The run itself, with what it cost when Claude says so. `who` gives an API key and a model instead of the owner's own.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_claude(
        &self,
        prompt: &str,
        cwd: &Path,
        dirs: &[PathBuf],
        mode: Mode,
        limit: Duration,
        progress: Option<UnboundedSender<Step>>,
        way: &str,
        who: crate::brains::As,
    ) -> Result<(Value, f64)> {
        #[cfg(test)]
        if let Some(f) = &self.fake {
            // Sorting a message never opens a repository: the agent in the repository does that.
            assert!(mode != Mode::Read || dirs.is_empty(), "a triage was given folders: {dirs:?}");
            if let (Mode::Edit, Some(p)) = (mode, &progress) {
                let _ = p.send(("tool", "Edit\ta.txt".into()));
            }
            let v = f(prompt, mode, cwd);
            if let Some(why) = v["fail"].as_str() {
                bail!(explain(why));
            }
            return Ok((restored(v), 0.0));
        }
        // What never changes goes where Claude keeps it between runs, so only the rest is read anew each time. The folder
        // of the run is named after that, or no two runs would begin the same.
        let (rules, prompt) = prompt.split_once(RULES_END).unwrap_or(("", prompt));
        let mut c = command(&self.exe);
        if let Some(key) = &who.key {
            // Only in the environment of this one run, never in its arguments.
            c.env("ANTHROPIC_API_KEY", key.expose());
        }
        if !rules.is_empty() {
            c.args(["--exclude-dynamic-system-prompt-sections", "--append-system-prompt", rules]);
        }
        c.args(["-p", "--restricted", "--strict-mcp-config", "--output-format", "stream-json", "--verbose"])
            .args(["--tools", match mode {
                Mode::Read => "Read,Grep,Glob",
                Mode::Edit => "Read,Grep,Glob,Edit,Write",
                Mode::Desktop | Mode::Learn | Mode::Judge | Mode::Vet => "",
                Mode::Work => "Read,Grep,Glob,Edit,Write,WebSearch,WebFetch",
            }])
            .args(["--disallowedTools", &secrets()])
            .args(["--json-schema", &schema(mode).to_string()])
            .args(["--max-budget-usd", &self.budget.to_string()]);
        match mode {
            Mode::Read | Mode::Learn | Mode::Judge | Mode::Vet => {}
            Mode::Edit => {
                c.args(["--permission-mode", "acceptEdits"]);
            }
            // Headless there is nobody to ask, and accepting edits does not cover the web.
            Mode::Work => {
                c.args(["--permission-mode", "acceptEdits"]).args(["--allowedTools", "WebSearch,WebFetch"]);
            }
            Mode::Desktop => {
                // A step may wait for the owner's answer.
                c.env("MCP_TOOL_TIMEOUT", "900000");
                c.args(["--mcp-config", way]).args(["--allowedTools", "mcp__deskdive"]);
            }
        }
        if matches!(mode, Mode::Judge | Mode::Vet) {
            // Asked in the middle of the work, so it has to be quick.
            c.args(["--model", "sonnet"]);
        } else if let Some(m) = who.model.as_ref().or(self.model.as_ref()) {
            c.args(["--model", m]);
        }
        for d in dirs {
            c.arg("--add-dir").arg(d);
        }
        // These runs have no reason to leave anything behind, so the job ends with them.
        let (mut child, _job) = crate::job::spawn(c.current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()))
            .context("không chạy được Claude Code trên máy tính (có thể đã bị gỡ hoặc đang cập nhật)")?;
        let mut stdin = child.stdin.take().unwrap();
        let prompt = prompt.to_string();
        tokio::spawn(async move {
            let _ = stdin.write_all(prompt.as_bytes()).await;
        });
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut stderr = child.stderr.take().unwrap();
        let errors = tokio::spawn(async move {
            let mut b = vec![];
            let _ = stderr.read_to_end(&mut b).await;
            String::from_utf8_lossy(&b).trim().chars().take(400).collect::<String>()
        });
        let read = async {
            let mut last = Value::Null;
            while let Some(line) = lines.next_line().await? {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                self.seen.line(&v);
                self.seen.spent(mode.purpose(), &v);
                if v["type"] == "result" {
                    last = v;
                } else if let Some(p) = &progress {
                    steps(&v, cwd).into_iter().for_each(|s| drop(p.send(s)));
                }
            }
            anyhow::Ok(last)
        };
        let v = tokio::time::timeout(limit, read).await.map_err(|_| anyhow!("Claude chạy quá {} phút", limit.as_secs() / 60))??;
        if v.is_null() {
            bail!(explain(&errors.await.unwrap_or_default()));
        }
        if v["is_error"] == true || !v["structured_output"].is_object() {
            bail!(explain(v["result"].as_str().or(v["subtype"].as_str()).unwrap_or("không rõ")));
        }
        Ok((restored(v["structured_output"].clone()), v["total_cost_usd"].as_f64().unwrap_or(0.0)))
    }
}
