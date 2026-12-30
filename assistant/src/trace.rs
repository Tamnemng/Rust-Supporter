//! What the Claude session of a task does, step by step, as the page shows it: read from Claude's own record of the
//! session (its jsonl file), from where the page read last. And the code the task changed, repo by repo.
//! Everything here only reads, and nothing of it goes to the log: commands and their output can hold anything.
use crate::{
    desk::{BIG, changes as status, commit_of, decode, run, secret},
    flow::{App, conv_of, look_key},
    rights::{DIFF, split_patch},
    sessions::{cover, hide, millis, now, screen_word, transcript},
    store::{Db, OWNER},
};
use anyhow::Result;
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// The first look reads this much of the end of the record, and keeps this many steps of it.
const TAIL: u64 = 2 << 20;
const FIRST: usize = 300;
/// Steps of one look further back.
const BACK: usize = 1000;
/// A page that was away for more than this goes on from the end, as on a first look.
const LEAP: u64 = 4 << 20;
/// What runs now is looked for in this much of the end.
const NOW_TAIL: u64 = 256 << 10;
/// Of a command's output: lines, then bytes.
const OUT_LINES: usize = 60;
const OUT_BYTES: usize = 6 * 1024;
/// Lines of one side of a change.
const HUNK: usize = 400;
/// Repos in one answer about changes, and new files read in one repo.
const REPOS: usize = 5;
const NEW_FILES: usize = 200;
/// How long a git status of a repo is good for, while the page asks every few seconds.
const FRESH: Duration = Duration::from_secs(3);
/// The tools that change files.
const EDITS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];
/// How flow.rs passes the owner's words to a session that is working.
const MORE: &str = "Chủ vừa nhắn thêm khi bạn đang làm.";
/// Parts of the assistant's own prompts, which are long and not the owner's words.
const PROMPT: [&str; 5] = ["<loi_chu_dan", "<hoi_thoai_slack>", "<can_tra_loi>", "<viec>", "<tin_moi>"];
/// What Claude Code itself puts in the conversation.
const QUIET: [&str; 5] = ["<command-", "<local-command", "<system-reminder>", "Caveat:", "[Request interrupted"];
/// Claude Code's word that a command in the background ended.
const NOTICES: [&str; 3] = ["<bash-notification>", "<task-notification>", "<shell-notification>"];
/// Tags of the assistant's answers, said plainly.
const SAID: [(&str, &str); 7] = [("tra_loi_slack", "Trả lời gửi đi:"), ("can_hoi", "Cần hỏi bạn:"), ("nhanh", "Nhánh:"), ("file_slack", "File gửi kèm:"),
    ("repo_khac", "Code ở repo khác:"), ("hoi_ho", "Nhờ hỏi giúp:"), ("hoi_ai", "Hỏi ai:")];
static NULL: Value = Value::Null;

impl Db {
    /// (real, cwd) of a session the assistant knows, however old.
    fn session_of(&self, sid: &str) -> Result<Option<(String, String)>> {
        Ok(self.0.query_row("SELECT real,cwd FROM sessions WHERE sid=?", [sid], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }
}

/// The session a question of the page is about.
struct Place {
    sid: String,
    real: String,
    cwd: String,
    plan: String,
}

enum Found {
    Here(Place),
    /// A task that has no session.
    Nothing,
    Gone,
    Refused,
}

/// What one look reads and how it is shown.
struct Ask<'a> {
    real: &'a str,
    cwd: &'a str,
    plan: &'a str,
    after: &'a str,
    before: &'a str,
    /// When the run in progress began, 0 without one.
    since: i64,
    known: &'a [(PathBuf, String)],
}

impl App {
    /// The steps of a task's session, or of one of the owner's sessions, from where the page read last.
    pub async fn trace(&self, v: &Value) -> Result<Value> {
        let p = match self.place_of(v).await? {
            Found::Gone => return Ok(json!({"gone":true})),
            Found::Refused => return Ok(json!({"no":"Phiên này không thuộc danh sách của bạn nên không xem được ở đây."})),
            Found::Nothing => return Ok(empty("")),
            Found::Here(p) => p,
        };
        let Some(file) = transcript(&self.home, &p.real) else { return Ok(empty(&p.sid)) };
        let since = self.sessions.since(&p.sid).max(self.sessions.since(&look_key(&p.sid))) as i64;
        let known = self.known_repos();
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let (after, before, real, cwd, plan) = (text("after"), text("before"), p.real.clone(), p.cwd.clone(), p.plan.clone());
        let mut out = tokio::task::spawn_blocking(move || {
            read(&file, &Ask { real: &real, cwd: &cwd, plan: &plan, after: &after, before: &before, since, known: &known })
        }).await??;
        out["sid"] = json!(p.sid);
        out["busy"] = json!(since > 0);
        out["since"] = json!(since);
        out["context"] = self.contexts(vec![p.real.clone()]).await.remove(&p.real).unwrap_or(Value::Null);
        Ok(out)
    }

    /// Only the owner's own sessions: those of a task, and those on the owner's list that never answered other people.
    async fn place_of(&self, v: &Value) -> Result<Found> {
        if let Some(id) = v["task"].as_i64() {
            let db = self.db();
            let Ok(t) = db.get(id) else { return Ok(Found::Gone) };
            let own = db.meta(&format!("session:{id}"))?.unwrap_or_default();
            // A task that only looked something up for somebody has that look-up as its session.
            let sid = if own.is_empty() && t.channel != OWNER { db.meta(&format!("talk:{}", conv_of(&t)))?.unwrap_or_default() } else { own };
            if sid.is_empty() {
                return Ok(Found::Nothing);
            }
            let Some((real, cwd)) = db.session_of(&sid)? else { return Ok(Found::Nothing) };
            return Ok(Found::Here(Place { sid, real, cwd, plan: t.plan }));
        }
        let sid = v["sid"].as_str().unwrap_or("").to_string();
        if sid.is_empty() {
            return Ok(Found::Refused);
        }
        let (row, talks) = {
            let db = self.db();
            (db.session_of(&sid)?, db.talks()?)
        };
        if talks.contains(&sid) {
            return Ok(Found::Refused);
        }
        match row {
            Some((real, _)) if talks.contains(&real) => Ok(Found::Refused),
            Some((real, cwd)) => Ok(Found::Here(Place { sid, real, cwd, plan: String::new() })),
            // Open in VS Code, which the owner started.
            None => {
                let live = self.sessions.live().await.unwrap_or_default();
                let Some(x) = live.iter().find(|x| x["sessionId"] == sid.as_str() && x["kind"] == "interactive") else { return Ok(Found::Refused) };
                let cwd = x["cwd"].as_str().unwrap_or("").to_string();
                Ok(Found::Here(Place { real: sid.clone(), sid, cwd, plan: String::new() }))
            }
        }
    }

    /// Where the page "Code" can open what, by its own names.
    fn known_repos(&self) -> Vec<(PathBuf, String)> {
        self.desk_known().into_iter().map(|k| (k.path, k.name)).collect()
    }

    /// The code a task changed: for every repo that holds a file its session changed, and its own repo, the commits since
    /// the base and what is not committed yet. The files of this session come first; the rest of the branch is apart.
    pub async fn changes(&self, id: i64) -> Result<Value> {
        let (t, base, real) = {
            let db = self.db();
            let Ok(t) = db.get(id) else { return Ok(json!({"gone":true})) };
            let base = db.meta(&format!("base:{id}"))?.unwrap_or_default();
            let sid = db.meta(&format!("session:{id}"))?.unwrap_or_default();
            let real = if sid.is_empty() { String::new() } else { db.session_of(&sid)?.map(|x| x.0).unwrap_or_default() };
            (t, base, real)
        };
        let base = if base.is_empty() { self.cfg.repos.get(&t.repo).and_then(|c| c.base.clone()).unwrap_or_default() } else { base };
        // Its own repo counts once it has a branch there.
        let own = self.all_repos().into_iter().find(|(r, _)| r.name == t.repo).map(|(r, _)| {
            if !t.worktree.is_empty() && Path::new(&t.worktree).is_dir() { PathBuf::from(&t.worktree) } else { r.path }
        }).filter(|_| !t.branch.is_empty() || !t.worktree.is_empty());
        let file = if real.is_empty() { None } else { transcript(&self.home, &real) };
        let known = self.known_repos();
        let repos = tokio::task::spawn_blocking(move || {
            let mine = file.as_deref().map(changed).unwrap_or_default();
            let (mut roots, mut ours) = (Vec::<PathBuf>::new(), Vec::<HashSet<String>>::new());
            let mut found = HashMap::new();
            let mut put = |root: PathBuf, rel: Option<String>, first: bool| {
                let i = match roots.iter().position(|r| same(r, &root)) {
                    Some(i) => i,
                    None if first => {
                        roots.insert(0, root);
                        ours.insert(0, HashSet::new());
                        0
                    }
                    None => {
                        roots.push(root);
                        ours.push(HashSet::new());
                        roots.len() - 1
                    }
                };
                if let Some(r) = rel {
                    ours[i].insert(r.to_lowercase());
                }
            };
            for c in &mine {
                if let Some((root, rel)) = repo_of(&c.full, &mut found) {
                    put(root, Some(rel), false);
                }
            }
            if let Some(root) = own.as_deref().and_then(|d| d.ancestors().find(|x| x.join(".git").exists())) {
                put(root.to_path_buf(), None, true);
            }
            let own_root = own.as_deref().and_then(|d| d.ancestors().find(|x| x.join(".git").exists()).map(Path::to_path_buf));
            let mut budget = DIFF;
            roots.iter().zip(&ours).take(REPOS).map(|(root, mine)| {
                let base = if own_root.as_deref().is_some_and(|o| same(o, root)) { base.as_str() } else { "" };
                repo_changes(root, base, mine, &known, &mut budget)
            }).collect::<Vec<_>>()
        }).await?;
        Ok(json!({"task":id,"repos":repos,"at":now()}))
    }
}

fn empty(sid: &str) -> Value {
    json!({"cursor":"","first":"","fresh":true,"sid":sid,"busy":false,"since":0,"items":[],"files":[],"now":null,"context":null,"more":false,"folder":"","branch":""})
}

/// The offset in "real:offset", when it belongs to this session.
fn cursor(c: &str, real: &str) -> Option<u64> {
    let (id, n) = c.rsplit_once(':')?;
    (id == real).then(|| n.parse().ok()).flatten()
}

/// A line of the record, with where it starts.
type Line = (u64, String);

/// Whole lines of `file` from `from` up to `to`, each with where it starts, then where the first and the next would
/// start. A line still being written waits for the next look. `skip`: `from` may be inside a line.
fn lines(file: &Path, from: u64, to: u64, skip: bool) -> Result<(Vec<Line>, u64, u64)> {
    let mut f = std::fs::File::open(file)?;
    f.seek(SeekFrom::Start(from))?;
    let mut b = vec![];
    f.take(to.saturating_sub(from)).read_to_end(&mut b)?;
    let start = if skip { b.iter().position(|c| *c == b'\n').map_or(b.len(), |i| i + 1) } else { 0 };
    let end = b.iter().rposition(|c| *c == b'\n').map_or(start, |i| (i + 1).max(start));
    let mut out = vec![];
    let mut at = start;
    for l in b[start..end].split(|c| *c == b'\n') {
        let here = from + at as u64;
        at += l.len() + 1;
        let l = String::from_utf8_lossy(l);
        let l = l.trim_end_matches('\r');
        if !l.trim().is_empty() {
            out.push((here, l.to_string()));
        }
    }
    Ok((out, from + start as u64, from + end as u64))
}

/// One look: from the cursor on, or the end of the record the first time, or the part before `before`.
fn read(file: &Path, a: &Ask) -> Result<Value> {
    let len = std::fs::metadata(file)?.len();
    let mut t = Trace::new(a.cwd, a.plan, a.known);
    let (cursor_out, fresh, keep, begin) = match cursor(a.before, a.real).filter(|n| *n <= len) {
        Some(end) => {
            let from = end.saturating_sub(TAIL);
            let (all, begin, _) = lines(file, from, end, from > 0)?;
            all.iter().for_each(|(at, l)| t.take(*at, l));
            (Value::Null, false, BACK, begin)
        }
        None => {
            let after = cursor(a.after, a.real).filter(|n| *n <= len && len - *n <= LEAP);
            let from = after.unwrap_or_else(|| len.saturating_sub(TAIL));
            let (all, begin, next) = lines(file, from, len, after.is_none() && from > 0)?;
            all.iter().for_each(|(at, l)| t.take(*at, l));
            (json!(format!("{}:{next}", a.real)), after.is_none(), if after.is_none() { FIRST } else { usize::MAX }, begin)
        }
    };
    let drop = t.items.len().saturating_sub(keep);
    let first = t.offsets.get(drop).copied().unwrap_or(begin).max(begin);
    let older = a.before.is_empty() && !fresh;
    // A step left out for being old may have ended in the part that is given: its end goes along as an update, for
    // when the page reads that step later.
    let late: Vec<Value> = (0..drop).filter(|i| t.touched.get(i).is_some_and(|at| *at >= first)).map(|i| {
        let mut u = t.items[i].clone();
        u["upd"] = json!(true);
        u
    }).collect();
    let items: Vec<Value> = late.into_iter().chain(t.items.into_iter().skip(drop)).collect();
    let folder = Path::new(a.cwd).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let branch = Path::new(a.cwd).ancestors().find(|x| x.join(".git").exists()).and_then(look).map(|l| l.branch).unwrap_or_default();
    let now = if a.since > 0 { now_of(file, len, a)? } else { Value::Null };
    Ok(json!({
        "cursor":cursor_out,"first":format!("{}:{first}", a.real),"fresh":fresh,"items":items,"more":!older && first > 0,
        "files":files(file, a.known),"now":now,"folder":folder,"branch":branch
    }))
}

/// The step that runs at the moment, from the end of the record. Without one, Claude is thinking.
fn now_of(file: &Path, len: u64, a: &Ask) -> Result<Value> {
    let from = len.saturating_sub(NOW_TAIL);
    let (all, _, _) = lines(file, from, len, from > 0)?;
    let mut t = Trace::new(a.cwd, a.plan, a.known);
    all.iter().for_each(|(at, l)| t.take(*at, l));
    Ok(t.now().unwrap_or_else(|| json!({"k":"think","since":t.last.max(a.since)})))
}

/// The steps of a part of the record. A result updates its step; a step from before this part gets the result as an
/// update of its own ({id, upd: true, …}), which the page puts into the step it has.
struct Trace<'a> {
    /// The folder of the session as paths start with it, lower case, with a slash at the end.
    cwd: String,
    real_cwd: &'a str,
    plan: &'a str,
    known: &'a [(PathBuf, String)],
    items: Vec<Value>,
    /// Where the line of each item starts.
    offsets: Vec<u64>,
    at: u64,
    /// The newest time seen.
    last: i64,
    by_id: HashMap<String, usize>,
    /// Background commands: their shell, and the step that started it.
    shells: HashMap<String, String>,
    /// Steps that look at a background command (BashOutput) or stop it, by their own id.
    peeks: HashMap<String, (String, bool)>,
    roots: HashMap<PathBuf, Option<PathBuf>>,
    /// Where the newest end of each step came, by its place in `items`.
    touched: HashMap<usize, u64>,
}

impl<'a> Trace<'a> {
    fn new(cwd: &'a str, plan: &'a str, known: &'a [(PathBuf, String)]) -> Self {
        let mut c = cwd.replace('\\', "/").to_lowercase();
        if !c.is_empty() && !c.ends_with('/') {
            c.push('/');
        }
        Self { cwd: c, real_cwd: cwd, plan, known, items: vec![], offsets: vec![], at: 0, last: 0, by_id: HashMap::new(), shells: HashMap::new(), peeks: HashMap::new(), roots: HashMap::new(), touched: HashMap::new() }
    }

    /// Something new about a step that is here already.
    fn update(&mut self, i: usize, u: Value) {
        merge(&mut self.items[i], u);
        self.touched.insert(i, self.at);
    }

    fn push(&mut self, v: Value) {
        if v["upd"] != true && let Some(id) = v["id"].as_str() {
            self.by_id.insert(id.to_string(), self.items.len());
        }
        self.items.push(v);
        self.offsets.push(self.at);
    }

    /// One line of the record. Broken lines and those of subagents are left out.
    fn take(&mut self, at: u64, line: &str) {
        self.at = at;
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        if v["isSidechain"] == true {
            return;
        }
        let when = v["timestamp"].as_str().and_then(millis).unwrap_or(0);
        self.last = self.last.max(when);
        let id = v["uuid"].as_str().map_or_else(|| format!("l{at}"), String::from);
        let c = &v["message"]["content"];
        match v["type"].as_str() {
            Some("assistant") => {
                for (n, b) in c.as_array().into_iter().flatten().enumerate() {
                    match b["type"].as_str() {
                        Some("text") => self.say(&format!("{id}:{n}"), when, b["text"].as_str().unwrap_or("")),
                        Some("tool_use") => self.tool(b, when),
                        _ => {}
                    }
                }
            }
            Some("user") if v["isMeta"] != true => {
                if let Some(s) = c.as_str() {
                    return self.words(&id, when, s);
                }
                let all: &[Value] = c.as_array().map(Vec::as_slice).unwrap_or_default();
                // Claude Code adds what a tool gave in a form of its own, once per line.
                let one = all.iter().filter(|b| b["type"] == "tool_result").count() == 1;
                for (n, b) in all.iter().enumerate() {
                    match b["type"].as_str() {
                        Some("tool_result") => self.result(b, if one { &v["toolUseResult"] } else { &NULL }, when),
                        Some("text") => self.words(&format!("{id}:{n}"), when, b["text"].as_str().unwrap_or("")),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn say(&mut self, id: &str, at: i64, text: &str) {
        let t = plain(text);
        if !t.is_empty() {
            self.push(json!({"id":id,"k":"say","at":at,"text":t}));
        }
    }

    /// Words given to Claude: the owner's, or the assistant's own long prompt, of which only the plan is shown.
    fn words(&mut self, id: &str, at: i64, text: &str) {
        let t = text.trim();
        if t.is_empty() || QUIET.iter().any(|q| t.starts_with(q)) {
            return;
        }
        if NOTICES.iter().any(|n| t.contains(n)) {
            if let Some(shell) = tag(t, &["shell-id", "bash-id", "task-id", "shell_id", "bash_id", "task_id"]) {
                self.ended(shell, shell_state(t).unwrap_or("ok"), at);
            }
            return;
        }
        let mut v = if let Some(rest) = t.strip_prefix(MORE) {
            json!({"who":"owner","text":clean(&cut(rest.split_once('\n').map_or(rest, |x| x.1).trim(), 4000))})
        } else if PROMPT.iter().any(|m| t.contains(m)) || t.starts_with("Làm tiếp việc này") || t.chars().count() > 3000 {
            let said = ["loi_chu_dan_moi", "loi_chu_dan"].iter().find_map(|k| inside(t, k)).map(|x| clean(&cut(x.trim(), 600))).unwrap_or_default();
            json!({"who":"assistant","text":"Trợ lý giao việc","plan":clean(&cut(self.plan, 3000)),"said":said})
        } else {
            json!({"who":"owner","text":clean(&cut(t, 4000))})
        };
        (v["id"], v["k"], v["at"]) = (json!(id), json!("ask"), json!(at));
        self.push(v);
    }

    fn tool(&mut self, b: &Value, at: i64) {
        let (id, name, input) = (s(&b["id"]), b["name"].as_str().unwrap_or("?"), &b["input"]);
        let text = |k: &str| input[k].as_str().unwrap_or("");
        let any = |ks: &[&str]| ks.iter().map(|k| text(k)).find(|x| !x.is_empty()).unwrap_or("");
        let mut v = match name {
            "Bash" | "PowerShell" => json!({"k":"run","tool":name,"note":clean(&cut(text("description"), 300)),"cmd":hidden(&cut(text("command"), 4000)),"back":input["run_in_background"] == true}),
            _ if EDITS.contains(&name) => self.edit(name, input),
            "Read" | "NotebookRead" | "LS" => json!({"k":"read","tool":name,"what":self.short(any(&["file_path", "notebook_path", "path"]))}),
            "Grep" => {
                let place = text("path");
                json!({"k":"read","tool":name,"what":format!("“{}”{}", clean(&cut(text("pattern"), 200)), if place.is_empty() { String::new() } else { format!(" trong {}", self.short(place)) })})
            }
            "Glob" => json!({"k":"read","tool":name,"what":clean(&cut(text("pattern"), 200))}),
            "WebFetch" | "WebSearch" => json!({"k":"web","tool":name,"what":hide(&cut(any(&["url", "query"]), 300))}),
            "Task" | "Agent" => json!({"k":"agent","note":clean(&cut(any(&["description", "subagent_type", "prompt"]), 200))}),
            "Skill" => json!({"k":"skill","name":clean(&cut(any(&["skill", "command", "name"]), 100))}),
            "TodoWrite" => {
                let all: Vec<Value> = input["todos"].as_array().into_iter().flatten().take(50)
                    .map(|x| json!({"text":clean(&cut(x["content"].as_str().or(x["activeForm"].as_str()).unwrap_or(""), 300)),"state":x["status"].as_str().unwrap_or("pending")})).collect();
                json!({"k":"todo","items":all})
            }
            "BashOutput" | "KillShell" | "KillBash" | "TaskOutput" | "TaskStop" => {
                let shell = any(&["bash_id", "shell_id", "task_id"]);
                if !shell.is_empty() {
                    self.peeks.insert(id, (shell.to_string(), !name.ends_with("Output")));
                }
                return;
            }
            // The newer tools of the task list: one item at a time.
            n if n.starts_with("Task") => json!({"k":"todo","items":[{"text":clean(&cut(any(&["subject", "description", "content", "taskId"]), 300)),"state":input["status"].as_str().unwrap_or("pending")}]}),
            // What was typed on the screen is never shown.
            n if n.starts_with("mcp__deskdive__") => json!({"k":"screen","text":screen_word(&n["mcp__deskdive__".len()..], input)}),
            n => {
                let first = input.as_object().into_iter().flatten().find_map(|(_, x)| x.as_str()).unwrap_or("");
                json!({"k":"other","name":n,"what":hide(&cut(first, 200))})
            }
        };
        (v["id"], v["at"], v["state"]) = (json!(id), json!(at), json!("run"));
        self.push(v);
    }

    /// A change of a file as Claude asked for it. Files that may hold passwords or keys show no lines.
    fn edit(&mut self, name: &str, input: &Value) -> Value {
        let path = input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or("");
        let pairs = pairs(name, input);
        let (add, del) = pairs.iter().fold((0, 0), |(a, d), (o, n)| {
            let (x, y) = counts(o, n);
            (a + x, d + y)
        });
        let hush = hushed(Path::new(path));
        let mut cut = false;
        let hunks: Vec<Value> = if hush { vec![] } else { pairs.iter().map(|(o, n)| json!({"at":0,"old":part(o, &mut cut),"new":part(n, &mut cut)})).collect() };
        let mut v = json!({"k":"edit","tool":name,"path":self.short(path),"add":add,"del":del,"hunks":hunks,"cut":cut,"secret":hush});
        let full = self.full(path);
        if let Some((root, rel)) = repo_of(&full, &mut self.roots) {
            v["repo"] = json!(name_of(&root, self.known).0);
            v["rel"] = json!(rel);
        }
        v
    }

    fn full(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        if p.is_absolute() || self.real_cwd.is_empty() { p } else { Path::new(self.real_cwd).join(p) }
    }

    /// A path inside the session's folder, from there.
    fn short(&self, path: &str) -> String {
        let p = path.replace('\\', "/");
        let inner = (!self.cwd.is_empty() && p.to_lowercase().starts_with(&self.cwd)).then(|| p.get(self.cwd.len()..)).flatten();
        cover(inner.unwrap_or(&p), false)
    }

    fn result(&mut self, b: &Value, extra: &Value, at: i64) {
        let id = s(&b["tool_use_id"]);
        let text = text_of(&b["content"]);
        let bad = b["is_error"] == true || extra["interrupted"] == true;
        if let Some((shell, kill)) = self.peeks.remove(&id) {
            match (kill, shell_state(&text)) {
                (true, _) if !bad => self.ended(&shell, "bad", at),
                (false, Some(state)) => self.ended(&shell, state, at),
                _ => {}
            }
            return;
        }
        let known = self.by_id.get(&id).copied();
        // A step from before this part is known by the shape of what it gave.
        let kind = known.map_or_else(|| if extra.get("stdout").is_some() || extra.get("stderr").is_some() { "run".into() } else if extra.get("structuredPatch").is_some() { "edit".into() } else { String::new() },
            |i| s(&self.items[i]["k"]));
        let mut u = json!({"state":if bad { "bad" } else { "ok" },"end":at});
        match kind.as_str() {
            "run" => {
                let out = match (extra["stdout"].as_str(), extra["stderr"].as_str()) {
                    (None, None) => text.clone(),
                    (o, e) => [o.unwrap_or(""), e.unwrap_or("")].into_iter().filter(|x| !x.trim().is_empty()).collect::<Vec<_>>().join("\n"),
                };
                u["out"] = json!(tail(&out));
                let shell = extra["backgroundTaskId"].as_str().map(String::from).or_else(|| background(&text)).filter(|_| !bad);
                if let Some(sh) = shell {
                    (u["state"], u["shell"]) = (json!("back"), json!(&sh));
                    self.shells.insert(sh, id.clone());
                }
            }
            "edit" => {
                if let Some(p) = self.patch(extra, known) {
                    merge(&mut u, p);
                }
            }
            _ => {}
        }
        match known {
            Some(i) => {
                let start = self.items[i]["at"].as_i64().unwrap_or(0);
                if start > 0 && at >= start {
                    u["ms"] = json!(at - start);
                }
                self.update(i, u);
            }
            None => {
                (u["id"], u["upd"]) = (json!(id), json!(true));
                self.push(u);
            }
        }
    }

    /// The change as it was made, with the line where it begins, from what Claude Code reports of an edit.
    fn patch(&self, extra: &Value, known: Option<usize>) -> Option<Value> {
        let all = extra["structuredPatch"].as_array().filter(|a| !a.is_empty())?;
        let hush = known.map_or_else(|| hushed(Path::new(extra["filePath"].as_str().unwrap_or(""))), |i| self.items[i]["secret"] == true);
        let (mut add, mut del, mut cut, mut hunks) = (0, 0, false, vec![]);
        for h in all {
            let lines: Vec<&str> = h["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|l| !l.starts_with('\\')).collect();
            add += lines.iter().filter(|l| l.starts_with('+')).count();
            del += lines.iter().filter(|l| l.starts_with('-')).count();
            let side = |not: char| lines.iter().filter(|l| !l.starts_with(not)).map(|l| l.get(1..).unwrap_or("")).collect::<Vec<_>>().join("\n");
            if !hush {
                hunks.push(json!({"at":h["newStart"].as_i64().unwrap_or(0),"old":part(&side('+'), &mut cut),"new":part(&side('-'), &mut cut)}));
            }
        }
        Some(json!({"add":add,"del":del,"hunks":hunks,"cut":cut,"secret":hush}))
    }

    /// A background command ended, or was stopped.
    fn ended(&mut self, shell: &str, state: &str, at: i64) {
        let id = self.shells.get(shell).cloned();
        match id.as_ref().and_then(|i| self.by_id.get(i)).copied() {
            Some(i) => {
                let start = self.items[i]["at"].as_i64().unwrap_or(0);
                self.update(i, json!({"state":state,"end":at,"ms":if start > 0 && at >= start { at - start } else { 0 }}));
            }
            None => self.push(json!({"id":id.unwrap_or_else(|| format!("shell:{shell}")),"upd":true,"shell":shell,"state":state,"end":at})),
        }
    }

    /// The newest step still running. Words of Claude or to it after it mean that it is over; so does a finished step.
    fn now(&self) -> Option<Value> {
        for it in self.items.iter().rev().filter(|x| x["upd"] != true) {
            if it["state"] == "run" {
                let mut x = it.clone();
                x["since"] = x["at"].clone();
                return Some(x);
            }
            if it["k"] == "say" || it["k"] == "ask" || it["state"].is_string() {
                return None;
            }
        }
        None
    }
}

/// (old, new) of each change a tool makes. A new file has no old lines.
fn pairs<'v>(name: &str, input: &'v Value) -> Vec<(&'v str, &'v str)> {
    let t = |v: &'v Value, k: &str| v[k].as_str().unwrap_or("");
    match name {
        "MultiEdit" => input["edits"].as_array().into_iter().flatten().map(|e| (t(e, "old_string"), t(e, "new_string"))).collect(),
        "Write" => vec![("", t(input, "content"))],
        "NotebookEdit" => vec![("", t(input, "new_source"))],
        _ => vec![(t(input, "old_string"), t(input, "new_string"))],
    }
}

/// Lines added and taken away, past what both sides begin and end with.
fn counts(old: &str, new: &str) -> (usize, usize) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[same..].iter().rev().zip(b[same..].iter().rev()).take_while(|(x, y)| x == y).count();
    (b.len() - same - end, a.len() - same - end)
}

/// One side of a change, covered line by line and cut at HUNK lines.
fn part(text: &str, cut: &mut bool) -> String {
    let all: Vec<&str> = text.lines().collect();
    if all.len() > HUNK {
        *cut = true;
    }
    all.iter().take(HUNK).map(|l| cover(l, false)).collect::<Vec<_>>().join("\n")
}

/// Whether a file's contents are never shown.
fn hushed(path: &Path) -> bool {
    let name = path.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    crate::claude::hidden(path) || secret(&name)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn merge(to: &mut Value, from: Value) {
    if let (Some(to), Value::Object(from)) = (to.as_object_mut(), from) {
        to.extend(from);
    }
}

fn cut(text: &str, n: usize) -> String {
    if text.chars().count() > n { format!("{}…", text.chars().take(n).collect::<String>()) } else { text.to_string() }
}

/// Covered line by line, as everything Claude says or is told.
fn clean(text: &str) -> String {
    text.lines().map(|l| cover(l, false)).collect::<Vec<_>>().join("\n")
}

/// Commands and what they print, with what looks like a key hidden too.
fn hidden(text: &str) -> String {
    text.lines().map(hide).collect::<Vec<_>>().join("\n")
}

/// The end of a command's output. Hidden before it is cut by bytes, so that no half of a secret is left.
fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let from = lines.len().saturating_sub(OUT_LINES);
    let mut t = hidden(&lines[from..].join("\n"));
    let mut short = from > 0;
    if t.len() > OUT_BYTES {
        let mut i = t.len() - OUT_BYTES;
        while !t.is_char_boundary(i) {
            i += 1;
        }
        t = t[i..].to_string();
        short = true;
    }
    if short { format!("…\n{t}") } else { t }
}

fn text_of(c: &Value) -> String {
    match c.as_str() {
        Some(t) => t.to_string(),
        None => c.as_array().into_iter().flatten().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
    }
}

/// The words between <name> and </name>.
fn inside<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let a = text.find(&open)? + open.len();
    let n = text[a..].find(&close)?;
    Some(&text[a..a + n])
}

fn tag<'t>(text: &'t str, names: &[&str]) -> Option<&'t str> {
    names.iter().find_map(|n| inside(text, n)).map(str::trim).filter(|x| !x.is_empty())
}

/// Whether a background command ended well, from Claude Code's words about it. None while it still runs.
fn shell_state(text: &str) -> Option<&'static str> {
    match tag(text, &["status"]).map(str::to_lowercase).as_deref() {
        Some("completed" | "done" | "success") => return Some("ok"),
        Some("failed" | "killed" | "error" | "timeout" | "stopped") => return Some("bad"),
        Some(_) => return None,
        None => {}
    }
    tag(text, &["exit_code", "exit-code"]).map(|c| if c == "0" { "ok" } else { "bad" })
}

/// The shell of a command that went on in the background: "Command running in background with ID: bash_1".
fn background(text: &str) -> Option<String> {
    let at = text.find("background with ID:")? + "background with ID:".len();
    let id: String = text[at..].trim_start().chars().take_while(|c| c.is_alphanumeric() || "_-".contains(*c)).collect();
    (!id.is_empty()).then_some(id)
}

/// Claude's words, with the tags of the assistant's answers said plainly.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let after = &rest[i..];
        let name = after.find('>').map(|e| &after[1..e]).filter(|t| {
            let n = t.strip_prefix('/').unwrap_or(t);
            !n.is_empty() && n.len() <= 30 && n.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
        });
        match name {
            Some(n) => {
                if let Some(w) = SAID.iter().find(|x| x.0 == n) {
                    out += "\n";
                    out += w.1;
                    out += " ";
                } else if n.starts_with('/') {
                    out += "\n";
                }
                rest = &after[n.len() + 2..];
            }
            None => {
                out.push('<');
                rest = &after[1..];
            }
        }
    }
    out += rest;
    let mut text = clean(out.trim());
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text
}

/// The same place, as Windows sees it.
fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase();
    n(a) == n(b)
}

/// The git repository a file is in, and its path there.
fn repo_of(file: &Path, roots: &mut HashMap<PathBuf, Option<PathBuf>>) -> Option<(PathBuf, String)> {
    let dir = file.parent()?;
    let root = roots.entry(dir.to_path_buf()).or_insert_with(|| dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)).clone()?;
    let rel = file.strip_prefix(&root).ok()?.to_string_lossy().replace('\\', "/");
    Some((root, rel))
}

/// The name of a repo, and the name the page "Code" knows it by, if it does.
fn name_of(root: &Path, known: &[(PathBuf, String)]) -> (String, String) {
    match known.iter().find(|(p, _)| same(p, root)) {
        Some((_, n)) => (n.clone(), n.clone()),
        None => (root.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(), String::new()),
    }
}

/// A file a session changed, with lines added and taken away as Claude asked for them.
#[derive(Clone)]
struct Changed {
    full: PathBuf,
    add: usize,
    del: usize,
}

/// How far a record was read for the files it changed. Read on from there each time, never from the start again.
#[derive(Default)]
struct Scan {
    at: u64,
    files: Vec<Changed>,
}

static SCANS: LazyLock<Mutex<HashMap<PathBuf, Scan>>> = LazyLock::new(Default::default);

/// Every file the session changed, also in another repo than its folder.
fn changed(file: &Path) -> Vec<Changed> {
    let mut all = SCANS.lock().unwrap_or_else(PoisonError::into_inner);
    if all.len() >= 64 && !all.contains_key(file) {
        all.clear();
    }
    let s = all.entry(file.to_path_buf()).or_default();
    let len = std::fs::metadata(file).map_or(0, |m| m.len());
    if len < s.at {
        *s = Scan::default();
    }
    let Ok(f) = std::fs::File::open(file) else { return s.files.clone() };
    let mut r = BufReader::new(f);
    if r.seek(SeekFrom::Start(s.at)).is_err() {
        return s.files.clone();
    }
    let mut line = vec![];
    loop {
        line.clear();
        match r.read_until(b'\n', &mut line) {
            // A line still being written is read again next time.
            Ok(n) if n > 0 && line.ends_with(b"\n") => {
                s.at += n as u64;
                if line.windows(10).any(|w| w == b"\"tool_use\"") {
                    edits_in(&line, &mut s.files);
                }
            }
            _ => break,
        }
    }
    s.files.clone()
}

fn edits_in(line: &[u8], files: &mut Vec<Changed>) {
    let Ok(v) = serde_json::from_slice::<Value>(line) else { return };
    if v["type"] != "assistant" || v["isSidechain"] == true {
        return;
    }
    let cwd = v["cwd"].as_str().unwrap_or("");
    for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_use") {
        let name = b["name"].as_str().unwrap_or("");
        let input = &b["input"];
        let Some(path) = input["file_path"].as_str().or(input["notebook_path"].as_str()).filter(|p| EDITS.contains(&name) && !p.is_empty()) else { continue };
        let p = PathBuf::from(path);
        let full = if p.is_absolute() || cwd.is_empty() { p } else { Path::new(cwd).join(p) };
        let (add, del) = pairs(name, input).iter().fold((0, 0), |(a, d), (o, n)| {
            let (x, y) = counts(o, n);
            (a + x, d + y)
        });
        match files.iter().position(|f| same(&f.full, &full)) {
            Some(i) => (files[i].add, files[i].del) = (files[i].add + add, files[i].del + del),
            None => files.push(Changed { full, add, del }),
        }
    }
}

/// What git status says of a repo, for a few seconds.
#[derive(Clone)]
struct Look {
    branch: String,
    /// Paths with changes that are not committed, lower case.
    dirty: HashSet<String>,
    /// Files git does not know yet.
    new: Vec<String>,
}

static LOOKS: LazyLock<Mutex<HashMap<PathBuf, (Instant, Look)>>> = LazyLock::new(Default::default);

fn look(root: &Path) -> Option<Look> {
    if let Some((at, l)) = LOOKS.lock().unwrap_or_else(PoisonError::into_inner).get(root)
        && at.elapsed() < FRESH
    {
        return Some(l.clone());
    }
    // Not under the lock: git may take a while, and other looks go on meanwhile.
    let v = status(root).ok()?;
    let entries: Vec<Value> = ["staged", "open"].iter().flat_map(|k| v[*k].as_array().cloned().unwrap_or_default()).collect();
    let mut dirty = HashSet::new();
    for e in &entries {
        for k in ["path", "from"] {
            if let Some(p) = e[k].as_str().filter(|p| !p.is_empty()) {
                dirty.insert(p.to_lowercase());
            }
        }
    }
    let new = entries.iter().filter(|e| e["state"] == "?").filter_map(|e| e["path"].as_str().map(String::from)).collect();
    let l = Look { branch: v["branch"].as_str().unwrap_or("").to_string(), dirty, new };
    let mut all = LOOKS.lock().unwrap_or_else(PoisonError::into_inner);
    if all.len() >= 64 {
        all.clear();
    }
    all.insert(root.to_path_buf(), (Instant::now(), l.clone()));
    Some(l)
}

/// The files of a session for the page: repo, path there, lines, and whether all of it is committed.
fn files(file: &Path, known: &[(PathBuf, String)]) -> Vec<Value> {
    let mut roots = HashMap::new();
    changed(file).into_iter().map(|c| {
        let hush = hushed(&c.full);
        match repo_of(&c.full, &mut roots) {
            Some((root, rel)) => {
                let (repo, code) = name_of(&root, known);
                let committed = look(&root).map(|l| !l.dirty.contains(&rel.to_lowercase()));
                json!({"repo":repo,"code":code,"path":rel,"add":c.add,"del":c.del,"committed":committed,"secret":hush})
            }
            None => json!({"repo":"","code":"","path":c.full.to_string_lossy().replace('\\', "/"),"add":c.add,"del":c.del,"committed":null,"secret":hush}),
        }
    }).collect()
}

/// A full hash git gave, or nothing.
fn hash_in(o: &crate::desk::Out) -> Option<String> {
    let h = String::from_utf8_lossy(&o.out).trim().to_string();
    (o.ok && h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

/// The commits of a repo since its base and every file that differs from the base now, committed or not, with diff.
/// `mine`: the paths this session changed, lower case. `budget` is what is left of DIFF for all repos together.
fn repo_changes(root: &Path, base: &str, mine: &HashSet<String>, known: &[(PathBuf, String)], budget: &mut usize) -> Value {
    let (name, code) = name_of(root, known);
    let l = look(root);
    let head = commit_of(root, "HEAD").ok();
    // Where the branch left what it builds on: the task's base, or the server's main branch. A repo that was not cloned
    // has no origin/HEAD, so the usual names are tried after it.
    let wants: Vec<&str> = if base.is_empty() { vec!["origin/HEAD", "origin/main", "origin/master", "main", "master"] } else { vec![base] };
    let from = wants.iter().find_map(|w| commit_of(root, w).ok())
        .and_then(|b| run(root, &["merge-base", b.as_str(), "HEAD"], 15).ok().as_ref().and_then(hash_in)).or_else(|| head.clone());
    let (mut commits, mut more) = (vec![], false);
    if let (Some(f), Some(h)) = (&from, &head)
        && f != h
        && let Ok(o) = run(root, &["log", "-z", "--no-color", "--no-show-signature", "--format=%H%x1f%at%x1f%s", "--max-count=51", &format!("{f}..{h}"), "--"], 15)
    {
        for r in String::from_utf8_lossy(&o.out).split('\0') {
            let p: Vec<&str> = r.trim_start_matches('\n').splitn(3, '\x1f').collect();
            if p.len() == 3 && p[0].len() == 40 {
                commits.push(json!({"hash":p[0],"at":p[1].parse::<i64>().unwrap_or(0) * 1000,"subject":cover(p[2], false)}));
            }
        }
        more = commits.len() > 50;
        commits.truncate(50);
    }
    let mut all: Vec<(Value, String)> = vec![];
    let mut cut = false;
    if let Some(f) = &from {
        let diff = |more: &[&str]| {
            let args: Vec<&str> = ["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames"].into_iter().chain(more.iter().copied()).chain([f.as_str(), "--"]).collect();
            run(root, &args, 30)
        };
        if let (Ok(stat), Ok(patch)) = (diff(&["--numstat"]), diff(&[])) {
            cut |= patch.cut;
            let patch = String::from_utf8_lossy(&patch.out).into_owned();
            let chunks = split_patch(&patch);
            for (i, line) in String::from_utf8_lossy(&stat.out).lines().filter(|l| l.split('\t').count() >= 3).enumerate() {
                let mut p = line.splitn(3, '\t');
                let (add, del, path) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or("").to_string());
                let chunk = chunks.get(i).copied().unwrap_or("");
                let letter = if chunk.contains("\nnew file mode") { "A" } else if chunk.contains("\ndeleted file mode") { "D" } else { "M" };
                all.push((json!({"path":path,"status":letter,"add":add.parse::<i64>().unwrap_or(0),"del":del.parse::<i64>().unwrap_or(0),"binary":add == "-"}), chunk.to_string()));
            }
        }
    }
    for p in l.as_ref().map(|l| l.new.clone()).unwrap_or_default().into_iter().take(NEW_FILES) {
        let (text, binary) = match std::fs::symlink_metadata(root.join(&p)) {
            // A link is not followed: it may lead out of the repo.
            Ok(m) if m.is_file() && m.len() <= BIG => std::fs::read(root.join(&p)).ok().and_then(|b| decode(&b)).map_or((String::new(), true), |t| (t.0, false)),
            _ => (String::new(), true),
        };
        let n = text.lines().count();
        let body: String = text.lines().map(|x| format!("+{x}\n")).collect();
        let chunk = if binary { String::new() } else { format!("diff --git a/{p} b/{p}\nnew file mode 100644\n--- /dev/null\n+++ b/{p}\n@@ -0,0 +1,{n} @@\n{body}") };
        all.push((json!({"path":p,"status":"A","add":n,"del":0,"binary":binary}), chunk));
    }
    // The session's own files come first, and have the diff first.
    all.sort_by_key(|(e, _)| (!mine.contains(&e["path"].as_str().unwrap_or("").to_lowercase()), e["path"].as_str().unwrap_or("").to_string()));
    let (mut add, mut del) = (0, 0);
    let files: Vec<Value> = all.into_iter().map(|(mut e, chunk)| {
        let path = e["path"].as_str().unwrap_or("").to_string();
        let hush = hushed(&root.join(&path));
        add += e["add"].as_i64().unwrap_or(0);
        del += e["del"].as_i64().unwrap_or(0);
        let text = if hush || e["binary"] == true { String::new() } else { chunk.trim_end().lines().map(|x| cover(x, false)).collect::<Vec<_>>().join("\n") };
        let text = if text.len() > *budget {
            cut = true;
            String::new()
        } else {
            *budget -= text.len();
            text
        };
        e["mine"] = json!(mine.contains(&path.to_lowercase()));
        e["secret"] = json!(hush);
        e["committed"] = json!(l.as_ref().map(|l| !l.dirty.contains(&path.to_lowercase())));
        e["diff"] = json!(text);
        e
    }).collect();
    json!({"name":name,"code":code,"branch":l.map(|l| l.branch).unwrap_or_default(),"base":from.map(|f| f[..7].to_string()).unwrap_or_default(),
        "commits":commits,"more_commits":more,"files":files,"add":add,"del":del,"cut":cut})
}
