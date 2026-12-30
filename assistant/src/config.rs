use anyhow::{Context, Result};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct RepoCfg {
    pub base: Option<String>,
    pub test: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub repo_roots: Vec<PathBuf>,
    pub exclude: Vec<String>,
    pub notify_apps: Vec<String>,
    pub ignore: Vec<String>,
    pub owner: String,
    /// What the owner is called on Slack.
    pub names: Vec<String>,
    /// The owner's work in a few words. Not set at all: see `job()`.
    pub job: Option<String>,
    pub digest: String,
    /// When the morning summary comes, "" for never.
    pub brief: String,
    pub session_mode: String,
    /// Whether the phone may reach this computer directly, through a Cloudflare tunnel.
    pub host: bool,
    pub cloudflared: Option<PathBuf>,
    pub relay: String,
    /// Messages the relay takes from one address in 24 hours.
    pub relay_per_day: i64,
    pub debounce_secs: u64,
    pub max_triage_per_day: i64,
    pub max_auto_per_chat: i64,
    /// Questions about code or how something works are answered from the code in every private chat, also where
    /// answering by itself is off.
    pub answer_questions: bool,
    /// Without Slack in RSP: type answers into the Slack app with the keyboard. Off, they wait until Slack is connected.
    pub type_into_slack: bool,
    /// In "Giao 100%": somebody who was asked is reminded after this many hours, on workdays. 0 for never.
    pub nudge_hours: i64,
    /// A conversation with no new message for this long is over.
    pub idle_end_minutes: i64,
    pub max_budget_usd: f64,
    pub fix_minutes: u64,
    pub model: Option<String>,
    pub claude_path: Option<PathBuf>,
    pub repos: HashMap<String, RepoCfg>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            repo_roots: vec![],
            exclude: vec![],
            notify_apps: vec!["slackdesktop".into()],
            ignore: vec![],
            owner: "chủ".into(),
            names: vec![],
            job: None,
            digest: String::new(),
            brief: String::new(),
            session_mode: "auto".into(),
            host: true,
            cloudflared: None,
            relay: "https://ntfy.sh".into(),
            relay_per_day: 250,
            debounce_secs: 20,
            max_triage_per_day: 500,
            max_auto_per_chat: 30,
            answer_questions: false,
            type_into_slack: false,
            nudge_hours: 4,
            idle_end_minutes: 60,
            max_budget_usd: 3.0,
            fix_minutes: 20,
            model: None,
            claude_path: None,
            repos: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Repo {
    pub name: String,
    pub path: PathBuf,
}

impl Repo {
    pub fn git(&self) -> bool {
        self.path.join(".git").exists()
    }
}

/// The config file in use. One named in DESKDIVE_CONFIG is never passed over, so a typing mistake there is noticed.
pub fn locate(named: Option<PathBuf>, places: &[PathBuf]) -> Option<PathBuf> {
    named.or_else(|| places.iter().find(|p| p.is_file()).cloned())
}

impl Config {
    /// A config from before this key existed belongs to somebody with code folders, that is a programmer.
    pub fn job(&self) -> Option<&str> {
        match &self.job {
            Some(j) => Some(j.trim()).filter(|j| !j.is_empty()),
            None => (!self.repo_roots.is_empty()).then_some("lập trình viên"),
        }
    }

    /// The names on Slack, and the last word of a Vietnamese full name, which is what people say.
    pub fn called(&self) -> String {
        let all = self.names.join(" / ");
        match self.owner.split_whitespace().collect::<Vec<_>>()[..] {
            [_, .., last] if !self.names.iter().any(|n| n == last) => format!("{all}, có khi gọi tắt là {last}"),
            _ => all,
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("không đọc được {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} sai cú pháp", path.display()))
    }

    /// Git repositories under the roots, up to three levels deep. A root with none in it stands for itself.
    pub fn scan(&self) -> Vec<Repo> {
        fn walk(root: &Path, dir: &Path, depth: u8, out: &mut Vec<Repo>) {
            if depth > 0 && dir.join(".git").exists() {
                let name = dir.strip_prefix(root).unwrap_or(dir);
                out.push(Repo {
                    name: name.to_string_lossy().replace('\\', "/"),
                    path: dir.to_path_buf(),
                });
            }
            if depth == 3 {
                return;
            }
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                // file_type does not follow links, so junctions cannot escape the root.
                let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                if is_dir && !name.starts_with('.') && name != "node_modules" && name != "target" {
                    walk(root, &entry.path(), depth + 1, out);
                }
            }
        }
        let mut out = vec![];
        for root in &self.repo_roots {
            let before = out.len();
            walk(root, root, 0, &mut out);
            if out.len() == before && root.is_dir() {
                let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned();
                out.push(Repo { name, path: root.clone() });
            }
        }
        out.retain(|r| {
            !self
                .exclude
                .iter()
                .any(|x| r.name == *x || r.name.starts_with(&format!("{x}/")))
        });
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}
