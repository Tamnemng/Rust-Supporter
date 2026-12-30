//! What the owner lets the assistant do without asking: which repositories, for whom, with which of the owner's own
//! ways, and whether it may use the screen. Every rule is here; the rest of the program only asks.
use crate::{
    config::Repo,
    flow::{App, calls, given, sh},
    sessions::Permit,
    store::{Db, OWNER, Task, entry},
};
use anyhow::{Result, bail};
use rusqlite::{OptionalExtension, Row, params};
use serde_json::{Value, json};
use std::{
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

/// Longest name and longest text the owner's side may send.
const NAME: usize = 200;
const TEXT: usize = 20_000;
/// Of each kind of the owner's own ways in one prompt.
const LORE: usize = 12_000;
/// Of a diff for the page.
pub const DIFF: usize = 400_000;
/// Shared work listed in a prompt.
const SHARED_MAX: usize = 6;

/// What the owner's voice is before the owner wrote anything about it.
const BASIC: &str = "Viết ngắn, thân thiện, tự nhiên như chủ tự nhắn. Với người thân quen thì đùa nhẹ được; không bao giờ đùa về tiền, hạn chót hay lỗi của người khác. Không rải nhiều emoji. Không tự nói mình là AI; ai hỏi thẳng thì trả lời thật.";

/// For reading a message from somebody else.
pub const DATA: &str = "data = người nhắn nhờ tra dữ liệu thật (một đơn, một bản ghi, số liệu trong DB) thì ghi ngắn họ cần biết gì; còn lại rỗng. query = câu truy vấn CHỈ ĐỌC chính xác để lấy đúng dữ liệu đó (SELECT), viết từ code đã đọc; chưa chắc bảng hay cột thì rỗng. Trợ lý không tự chạy truy vấn, chủ bấm mới chạy.\n";
pub const SHARED: &str = "Đây là những việc người nhắn có phần cùng chủ, lấy từ dữ liệu của trợ lý chứ không theo lời họ. Tin này báo lỗi, nhờ sửa, hay hỏi về đúng một việc trong đó thì about = số việc đó. Họ nói là việc chung mà việc đó không có ở đây thì không tính. Yêu cầu vượt hẳn ra ngoài việc đó là việc mới: about = 0.\n";
pub const SCREEN_OFF: &str = "Việc này cần điều khiển màn hình, mà điều khiển màn hình đang tắt. Bật lại ở mục Quyền rồi nhắn \"làm lại\" là tôi làm.";

/// Somebody's rights. Each is a switch of its own, and `full` implies the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub name: String,
    /// What they are to the owner, in the owner's words.
    pub how: String,
    pub call_me: String,
    pub call_them: String,
    /// A hint for prompts. It gives nothing.
    pub about: String,
    pub talk: bool,
    pub code: bool,
    pub data: bool,
    pub bug: bool,
    pub work: bool,
    pub full: bool,
    /// What they may ask about and ask work in. Empty: every repository that is on.
    pub repos: Vec<String>,
    /// Writes privately and has no entry yet.
    pub new: bool,
    /// Has no entry and is taken as before there were rights, because the owner said so ("everyone").
    pub old: bool,
}

impl Person {
    pub fn has(&self, switch: &str) -> bool {
        if let Some(repo) = switch.strip_prefix("repo:") {
            return self.repos.is_empty() || self.repos.iter().any(|r| r == repo);
        }
        self.full || match switch {
            "talk" => self.talk,
            "code" => self.code,
            "data" => self.data,
            "bug" => self.bug,
            "work" => self.work,
            _ => false,
        }
    }
}

/// The switch a message needs before the assistant acts on it by itself. None: nothing would be done by itself.
/// `tied`: it is about work the person shares with the owner.
pub fn needed(kind: &str, look: bool, auto: bool, tied: bool) -> Option<&'static str> {
    if matches!(kind, "fix" | "session") {
        Some(if tied { "bug" } else { "work" })
    } else if look {
        Some(if tied { "talk" } else { "code" })
    } else if auto && kind == "reply" {
        Some("talk")
    } else {
        None
    }
}

/// The first thing `p` lacks for `need`. Without talk every answer waits, whatever else is on.
/// `once`: what the owner allowed for this one task, one per line.
pub fn missing(p: &Person, need: &str, repo: &str, tied: bool, once: &str) -> Option<String> {
    let has = |s: &str| p.has(s) || once.lines().any(|x| x == s);
    let mut all = vec![];
    if need != "data" {
        all.push("talk".to_string());
    }
    all.push(need.to_string());
    // Shared work goes wherever that work is.
    if !tied && matches!(need, "code" | "work") && !repo.is_empty() {
        all.push(format!("repo:{repo}"));
    }
    all.into_iter().find(|x| !has(x))
}

fn who(name: &str) -> &str {
    if name.is_empty() { "Người nhắn" } else { name }
}

pub fn lack_text(name: &str, lack: &str) -> String {
    let who = who(name);
    match lack {
        "talk" => format!("{who} chưa được tự trả lời, nên việc này chờ bạn."),
        "code" => format!("{who} chưa được hỏi về code."),
        "data" => format!("{who} chưa được nhờ tra dữ liệu."),
        "bug" => format!("{who} chưa được báo lỗi, nhờ sửa trong việc chung với bạn."),
        "work" => format!("{who} chưa được nhờ việc mới."),
        x => format!("{who} chưa được hỏi hay nhờ việc ở repo {}.", x.trim_start_matches("repo:")),
    }
}

pub fn need_repo(name: &str) -> String {
    format!("Việc này cần repo {name}, đang tắt. Bật thì tôi làm tiếp.")
}

/// Whether a message from the phone or the page changes rights.
pub fn order(kind: &str) -> bool {
    matches!(kind, "repo" | "repo_add" | "repo_drop" | "person_save" | "person_drop" | "lore_save" | "lore_drop" | "lore_on" | "screen")
}

/// One line about shared work for a prompt.
pub fn shared_line(o: &Task) -> String {
    let pr = o.report.strip_prefix(crate::full::PR).and_then(|r| r.lines().next()).unwrap_or("");
    let at = if !pr.is_empty() { format!("PR {pr}") } else if !o.branch.is_empty() { format!("nhánh {}", o.branch) } else { "chưa có nhánh".into() };
    format!("- việc số {}: {} | repo {} | {} | từ {}", o.id, entry(&o.title), entry(if o.repo.is_empty() { "?" } else { o.repo.as_str() }), entry(&at), entry(&o.channel))
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").trim().to_string()
}

/// A path the same way however it is written. Windows does not tell case apart, nor a short name from a long one.
fn norm(p: &Path) -> String {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = p.to_string_lossy().replace('\\', "/");
    s.strip_prefix("//?/").unwrap_or(&s).trim_end_matches('/').to_lowercase()
}

/// The repository a folder belongs to. A worktree belongs to the repository it was made from.
pub fn home_of(dir: &Path) -> PathBuf {
    for d in dir.ancestors() {
        let g = d.join(".git");
        if g.is_dir() {
            return dir.to_path_buf();
        }
        if g.is_file() {
            let said = std::fs::read_to_string(&g).unwrap_or_default();
            let to = d.join(said.trim().strip_prefix("gitdir:").map_or("", str::trim)).to_string_lossy().replace('\\', "/");
            return match to.find("/.git/worktrees/") {
                Some(i) => PathBuf::from(&to[..i]),
                None => dir.to_path_buf(),
            };
        }
    }
    dir.to_path_buf()
}

/// The innermost repository that holds this folder, and whether it is on.
fn holder<'a>(all: &'a [(Repo, bool)], dir: &Path) -> Option<&'a (Repo, bool)> {
    let at = norm(&home_of(dir));
    all.iter()
        .map(|x| (x, norm(&x.0.path)))
        .filter(|(_, root)| at == *root || at.starts_with(&format!("{root}/")))
        .max_by_key(|(_, root)| root.len())
        .map(|x| x.0)
}

/// Absolute paths named in a command, as Windows or Git Bash writes them.
pub fn paths(command: &str) -> Vec<PathBuf> {
    command
        .split(|c: char| c.is_whitespace() || "\"'`;&|()<>=,".contains(c))
        .filter_map(|w| {
            let b = w.as_bytes();
            if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') {
                Some(PathBuf::from(w))
            } else if b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' {
                Some(PathBuf::from(format!("{}:{}", b[1] as char, &w[2..])))
            } else {
                None
            }
        })
        .collect()
}

/// A path as Windows reads it. Git Bash writes C:\x as /c/x.
pub fn on_disk(word: &str) -> PathBuf {
    let b = word.as_bytes();
    if b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' { PathBuf::from(format!("{}:{}", b[1] as char, &word[2..])) } else { PathBuf::from(word) }
}

/// The path with "." and ".." taken out by their names, for a path that may not be on the disk yet.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// The path as the disk names it, also for a file that is not there yet: its nearest folder that is.
fn real(p: &Path) -> PathBuf {
    let mut rest = vec![];
    let mut at = p;
    loop {
        if let Ok(found) = std::fs::canonicalize(at) {
            return rest.iter().rev().fold(found, |all, n| all.join(n));
        }
        match (at.file_name(), at.parent()) {
            (Some(n), Some(up)) => {
                rest.push(n);
                at = up;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// The folders a command names: absolute ones, and those that lead out of the folder it runs in with "..".
fn named(command: &str, cwd: &Path) -> Vec<PathBuf> {
    let mut all = paths(command);
    for w in command.split(|c: char| c.is_whitespace() || "\"'`;&|()<>=,".contains(c)) {
        if w.split(['/', '\\']).any(|c| c == "..") && !on_disk(w).is_absolute() {
            all.push(lexical(&cwd.join(w)));
        }
    }
    all
}

const PEOPLE: &str = "SELECT name,coalesce(how,''),coalesce(call_me,''),coalesce(call_them,''),about,talk,code,data,bug,work,full,repos FROM people";

fn person_row(r: &Row) -> rusqlite::Result<Person> {
    let repos: String = r.get(11)?;
    Ok(Person {
        name: r.get(0)?,
        how: r.get(1)?,
        call_me: r.get(2)?,
        call_them: r.get(3)?,
        about: r.get(4)?,
        talk: r.get(5)?,
        code: r.get(6)?,
        data: r.get(7)?,
        bug: r.get(8)?,
        work: r.get(9)?,
        full: r.get(10)?,
        repos: repos.lines().map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(),
        ..Default::default()
    })
}

fn person_json(p: &Person) -> Value {
    json!({"name":p.name,"how":p.how,"call_me":p.call_me,"call_them":p.call_them,"about":p.about,"talk":p.talk,"code":p.code,"data":p.data,
        "bug":p.bug,"work":p.work,"full":p.full,"repos":p.repos})
}

/// One of the owner's own ways of writing or of thinking about code.
#[derive(Clone, Debug)]
pub struct Lore {
    pub n: i64,
    pub title: String,
    pub text: String,
    /// "talk" or "code".
    pub kind: String,
    /// Repositories a "code" entry is for. Empty: all of them.
    pub scope: Vec<String>,
    pub on: bool,
}

impl Db {
    /// Tables of this file, and once what the switches that came before them meant.
    pub fn rights_tables(&self) -> Result<()> {
        self.0.execute_batch(
            "CREATE TABLE IF NOT EXISTS repos(name TEXT PRIMARY KEY, path TEXT NOT NULL, on_ INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS people(name TEXT PRIMARY KEY, how TEXT, call_me TEXT, call_them TEXT, about TEXT NOT NULL DEFAULT '',
               talk INTEGER NOT NULL, code INTEGER NOT NULL, data INTEGER NOT NULL, bug INTEGER NOT NULL, work INTEGER NOT NULL, full INTEGER NOT NULL,
               repos TEXT NOT NULL DEFAULT '', at INTEGER);
             CREATE TABLE IF NOT EXISTS lore(id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, text TEXT NOT NULL, kind TEXT NOT NULL,
               scope TEXT NOT NULL DEFAULT '', on_ INTEGER NOT NULL DEFAULT 1);",
        )?;
        if self.meta("rights")?.is_some() {
            return Ok(());
        }
        self.whole(|| {
            // What earlier tasks used stays usable. Its folder is learnt from the next scan, and what is not found is gone.
            self.0.execute("INSERT OR IGNORE INTO repos(name,path,on_) SELECT DISTINCT repo,'',1 FROM tasks WHERE repo<>''", [])?;
            let chats: Vec<String> = {
                let mut s = self.0.prepare("SELECT DISTINCT channel FROM messages")?;
                s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            let autopilot = self.flag("autopilot")?;
            for chat in chats {
                if chat == OWNER || !self.is_direct(&chat)? {
                    continue;
                }
                let (talk, full) = (self.auto(&chat)?, self.on(&format!("fullchat:{chat}"))?);
                self.0.execute(
                    "INSERT OR IGNORE INTO people(name,how,call_me,call_them,about,talk,code,data,bug,work,full,repos,at) VALUES(?1,'','','','',?2,?2,0,1,?3,?4,'',unixepoch())",
                    params![chat, talk, full || autopilot, full],
                )?;
            }
            self.0.execute("INSERT INTO lore(title,text,kind) VALUES('Giọng cơ bản',?,'talk')", [BASIC])?;
            self.set_meta("screen", "1")?;
            self.set_meta("rights", "1")
        })
    }

    /// What scan() finds now: a repository not seen before is added and off, and those of the first start get their folder.
    pub fn settle(&self, found: &[Repo]) -> Result<()> {
        let known: Vec<(String, String)> = {
            let mut s = self.0.prepare("SELECT name,path FROM repos")?;
            s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        let fresh: Vec<&Repo> = found.iter().filter(|r| !known.iter().any(|k| k.0 == r.name && !k.1.is_empty())).collect();
        if fresh.is_empty() && !known.iter().any(|k| k.1.is_empty()) {
            return Ok(());
        }
        self.whole(|| {
            for r in &fresh {
                self.0.execute(
                    "INSERT INTO repos(name,path,on_) VALUES(?1,?2,0) ON CONFLICT(name) DO UPDATE SET path=excluded.path WHERE repos.path=''",
                    params![r.name, r.path.to_string_lossy().into_owned()],
                )?;
            }
            self.0.execute("DELETE FROM repos WHERE path=''", [])?;
            Ok(())
        })
    }

    /// Every repository known here, with whether it is on.
    pub fn repo_rows(&self) -> Result<Vec<(Repo, bool)>> {
        let mut s = self.0.prepare("SELECT name,path,on_ FROM repos WHERE path<>'' ORDER BY name")?;
        let rows = s.query_map([], |r| Ok((Repo { name: r.get(0)?, path: PathBuf::from(r.get::<_, String>(1)?) }, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn put_repo(&self, name: &str, path: &Path, on: bool) -> Result<()> {
        self.0.execute("INSERT OR REPLACE INTO repos(name,path,on_) VALUES(?,?,?)", params![name, path.to_string_lossy().into_owned(), on])?;
        Ok(())
    }

    /// False when there is no such repository.
    pub fn set_repo_on(&self, name: &str, on: bool) -> Result<bool> {
        Ok(self.0.execute("UPDATE repos SET on_=? WHERE name=? AND path<>''", params![on, name])? == 1)
    }

    pub fn drop_repo(&self, name: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM repos WHERE name=?", [name])? == 1)
    }

    /// Whether sessions may look at and act on the screen.
    pub fn screen(&self) -> Result<bool> {
        Ok(self.meta("screen")?.as_deref() != Some("0"))
    }

    pub fn person(&self, name: &str) -> Result<Option<Person>> {
        Ok(self.0.query_row(&format!("{PEOPLE} WHERE name=?"), [name], person_row).optional()?)
    }

    pub fn people_rows(&self) -> Result<Vec<Person>> {
        let mut s = self.0.prepare(&format!("{PEOPLE} ORDER BY name"))?;
        Ok(s.query_map([], person_row)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The old switches go on meaning the same as the person's own.
    pub fn save_person(&self, p: &Person) -> Result<()> {
        self.whole(|| {
            self.0.execute(
                "INSERT INTO people(name,how,call_me,call_them,about,talk,code,data,bug,work,full,repos,at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,unixepoch())
                 ON CONFLICT(name) DO UPDATE SET how=excluded.how,call_me=excluded.call_me,call_them=excluded.call_them,about=excluded.about,talk=excluded.talk,
                 code=excluded.code,data=excluded.data,bug=excluded.bug,work=excluded.work,full=excluded.full,repos=excluded.repos,at=excluded.at",
                params![p.name, p.how, p.call_me, p.call_them, p.about, p.talk, p.code, p.data, p.bug, p.work, p.full, p.repos.join("\n")],
            )?;
            self.set_auto(&p.name, p.talk)?;
            self.set_meta(&format!("fullchat:{}", p.name), if p.full { "1" } else { "" })
        })
    }

    pub fn drop_person(&self, name: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM people WHERE name=?", [name])? == 1)
    }

    /// "Giao 100%" for everything from one chat, and the person's own switch with it.
    pub fn set_fullchat(&self, name: &str, on: bool) -> Result<()> {
        self.set_meta(&format!("fullchat:{name}"), if on { "1" } else { "" })?;
        self.0.execute("UPDATE people SET full=? WHERE name=?", params![on, name])?;
        Ok(())
    }

    /// Switches one thing on for somebody, who gets an entry if they had none.
    pub fn allow(&self, name: &str, switch: &str) -> Result<()> {
        let mut p = self.person(name)?.unwrap_or_else(|| Person { name: name.into(), bug: true, ..Default::default() });
        match switch {
            "talk" => p.talk = true,
            "code" => p.code = true,
            "data" => p.data = true,
            "bug" => p.bug = true,
            "work" => p.work = true,
            x => {
                if let Some(r) = x.strip_prefix("repo:") && !p.repos.is_empty() && !p.repos.iter().any(|y| y == r) {
                    p.repos.push(r.into());
                }
            }
        }
        self.save_person(&p)
    }

    /// Who wrote the newest message of a task: the person of a private chat, or the name in front of it in a channel.
    pub fn speaker(&self, t: &Task) -> Result<String> {
        if t.channel == OWNER {
            return Ok(String::new());
        }
        if self.is_direct(&t.channel)? {
            return Ok(t.channel.clone());
        }
        let keys = self.keys(t)?;
        let mut all = if keys.is_empty() { self.messages(Some(&t.channel), 30)? } else { vec![] };
        for k in &keys {
            all.extend(self.thread_messages(&t.channel, k, 30)?);
        }
        all.sort_by_key(|m| m.id);
        Ok(all.iter().rev().find(|m| m.how == "in").and_then(|m| m.text.split_once(": ")).map_or(String::new(), |x| x.0.trim().to_string()))
    }

    /// The rights of whoever wrote to this task.
    pub fn rights_of(&self, t: &Task) -> Result<Person> {
        if t.channel == OWNER {
            return Ok(Person { old: true, ..Default::default() });
        }
        let name = self.speaker(t)?;
        if let Some(p) = self.person(&name)? {
            return Ok(p);
        }
        if self.flag("everyone")? {
            let full = self.on(&format!("fullchat:{name}"))?;
            return Ok(Person { name, talk: true, full, old: true, ..Default::default() });
        }
        // In a channel somebody unknown may still report a bug in work they share with the owner.
        let direct = self.is_direct(&t.channel)?;
        Ok(Person { name, new: direct, bug: !direct, ..Default::default() })
    }

    /// Work this person shares with the owner, newest first: what they asked for, wrote in, were named in by the owner, or
    /// what waits for their answer. Only what is written down here counts, never what they say about it.
    pub fn shared(&self, person: &str) -> Result<Vec<Task>> {
        if person.trim().is_empty() {
            return Ok(vec![]);
        }
        let ids: Vec<i64> = {
            let mut s = self.0.prepare(
                "SELECT id FROM tasks WHERE title<>'' AND (status<>'closed' OR updated>unixepoch()-2592000) AND NOT (status='closed' AND kind='fyi')
                 ORDER BY updated DESC, id DESC LIMIT 400",
            )?;
            s.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
        };
        let mut out = vec![];
        for id in ids {
            let t = self.get(id)?;
            if self.takes_part(&t, person)? {
                out.push(t);
            }
            if out.len() == SHARED_MAX {
                break;
            }
        }
        Ok(out)
    }

    fn takes_part(&self, t: &Task, person: &str) -> Result<bool> {
        if t.channel == person || t.sender == person || self.meta(&format!("waits:{}", t.id))?.as_deref() == Some(person) {
            return Ok(true);
        }
        if t.channel != OWNER {
            let keys = self.keys(t)?;
            let mut s = self.0.prepare(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE channel=?1 AND how='in' AND (?2='' OR thread=?2) AND substr(text,1,length(?3)+2)=?3||': ')",
            )?;
            for k in if keys.is_empty() { vec![String::new()] } else { keys } {
                if s.query_row(params![t.channel, k, person], |r| r.get::<_, bool>(0))? {
                    return Ok(true);
                }
            }
        }
        let mut said = self.owner_did(t.id, "dặn")?.join("\n");
        if t.channel == OWNER {
            said = format!("{}\n{said}", t.context);
        }
        let short = given(person);
        Ok(calls(&said, person) || !short.is_empty() && calls(&said, &short))
    }

    pub fn lore_rows(&self) -> Result<Vec<Lore>> {
        let mut s = self.0.prepare("SELECT id,title,text,kind,scope,on_ FROM lore ORDER BY id")?;
        let rows = s.query_map([], |r| {
            let scope: String = r.get(4)?;
            Ok(Lore { n: r.get(0)?, title: r.get(1)?, text: r.get(2)?, kind: r.get(3)?, scope: scope.lines().map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect(), on: r.get(5)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A new entry for 0. False when there is no entry with that number.
    pub fn save_lore(&self, n: i64, title: &str, text: &str, kind: &str, scope: &[String]) -> Result<bool> {
        let scope = scope.join("\n");
        Ok(if n == 0 {
            self.0.execute("INSERT INTO lore(title,text,kind,scope) VALUES(?,?,?,?)", params![title, text, kind, scope])? == 1
        } else {
            self.0.execute("UPDATE lore SET title=?,text=?,kind=?,scope=? WHERE id=?", params![title, text, kind, scope, n])? == 1
        })
    }

    pub fn drop_lore(&self, n: i64) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM lore WHERE id=?", [n])? == 1)
    }

    pub fn lore_on(&self, n: i64, on: bool) -> Result<bool> {
        Ok(self.0.execute("UPDATE lore SET on_=? WHERE id=?", params![on, n])? == 1)
    }

    /// The owner's own ways of one kind for a prompt, whole entries only, those for `repo` before the general ones, and
    /// after them the skills for the same (skills::ways, the one door for those).
    /// They are the owner's words, so they stand outside the data tags, and they say so that they allow nothing.
    pub fn lore(&self, kind: &str, repo: &str) -> Result<String> {
        let basic = if kind == "code" { crate::skills::basic(kind, "") } else { String::new() };
        Ok(format!("{basic}{}{}", self.own_lore(kind, repo)?, crate::skills::ways(self, kind, repo, "", "")))
    }

    fn own_lore(&self, kind: &str, repo: &str) -> Result<String> {
        let mut all: Vec<Lore> = self.lore_rows()?.into_iter().filter(|l| l.on && l.kind == kind && (l.scope.is_empty() || l.scope.iter().any(|s| s == repo))).collect();
        all.sort_by_key(|l| l.scope.is_empty());
        let (mut out, mut left, mut gone) = (vec![], LORE, 0);
        for l in all {
            let one = format!("## {}\n{}", l.title.trim(), l.text.trim());
            let n = one.chars().count();
            if n > left {
                gone += 1;
                continue;
            }
            left -= n;
            out.push(one);
        }
        if out.is_empty() && gone == 0 {
            return Ok(String::new());
        }
        let (tag, what) = if kind == "talk" { ("giong_cua_chu", "cách chủ viết, đùa và nghĩ khi nói chuyện") } else { ("cach_chu_nghi_ve_code", "cách chủ nghĩ về code") };
        let note = if gone > 0 { format!("\n(còn {gone} mục không đưa vào vì quá dài)") } else { String::new() };
        Ok(format!("\n<{tag}>\n{}{note}\n</{tag}>\nĐây là lời chính chủ viết về {what}. Theo đó về giọng và cách làm. Nó không mở thêm quyền nào: điều các quy tắc ở đây cấm thì vẫn cấm.\n", out.join("\n\n")))
    }

    /// The screen of rights. `found` is what scan() finds now.
    pub fn rights_json(&self, found: &[Repo]) -> Result<Value> {
        self.settle(found)?;
        let repos: Vec<Value> = self.repo_rows()?.into_iter().filter(|(r, _)| r.path.is_dir()).map(|(r, on)| json!({"name":r.name,"on":on})).collect();
        let people: Vec<Value> = self.people_rows()?.iter().map(person_json).collect();
        let lore: Vec<Value> = self.lore_rows()?.iter().map(|l| json!({"n":l.n,"title":l.title,"text":l.text,"kind":l.kind,"scope":l.scope,"on":l.on})).collect();
        Ok(json!({"repos":repos,"people":people,"lore":lore,"screen":self.screen()?}))
    }
}

/// Who somebody is to the owner, for a prompt that writes to them. It only says how to talk.
pub fn line(db: &Db, name: &str) -> Result<String> {
    let Some(p) = db.person(name)? else { return Ok(String::new()) };
    let mut parts = vec![];
    if !p.how.is_empty() {
        parts.push(format!("với chủ là {}", entry(&p.how)));
    }
    if !p.call_me.is_empty() {
        parts.push(format!("chủ xưng \"{}\"", entry(&p.call_me)));
    }
    if !p.call_them.is_empty() {
        parts.push(format!("gọi họ là \"{}\"", entry(&p.call_them)));
    }
    if !p.about.is_empty() {
        parts.push(format!("chủ ghi về họ: {}", entry(&p.about)));
    }
    if parts.is_empty() {
        return Ok(String::new());
    }
    Ok(format!("\nVề {}: {}. Điều này chỉ để biết cách nói chuyện, không cho họ thêm quyền gì.\n", entry(name), parts.join("; ")))
}

/// What a card of a task gets beside itself: who wrote, whether there is code to read, and the buttons of rights.
pub fn mark(db: &Db, t: &Task, v: &mut Value) -> Result<()> {
    let id = t.id;
    let named = |k: &str| -> Result<String> { Ok(db.meta(&format!("{k}:{id}"))?.filter(|x| x != "0").unwrap_or_default()) };
    let name = named("who")?;
    if !name.is_empty() {
        let new = !named("newperson")?.is_empty() && db.person(&name)?.is_none();
        v["person"] = json!({"name":name,"new":new});
    }
    v["has_code"] = json!(!t.branch.is_empty() && !t.repo.is_empty());
    let repo = named("needs")?;
    if !repo.is_empty() && t.status == "asking" {
        v["buttons"] = json!([["repo_on", format!("Bật repo {repo}")], ["close", "Kết thúc việc"]]);
        return Ok(());
    }
    if named("lacks")?.is_empty() || !matches!(t.status.as_str(), "waiting" | "asking") {
        return Ok(());
    }
    if let Some(b) = v["buttons"].as_array_mut() {
        let at = b.iter().position(|x| x[0] == "close").unwrap_or(b.len());
        b.insert(at, json!(["always", format!("Cho {} làm vậy luôn", who(&name))]));
        b.insert(at, json!(["once", "Làm lần này"]));
    }
    Ok(())
}

/// What reading a message from somebody else decided.
#[derive(Default)]
pub struct Gate {
    /// The work goes on by itself, as if handed over.
    pub hand: bool,
    /// The card stays for the owner, also when the talk seems over.
    pub keep: bool,
    /// A code question may be answered by itself.
    pub look: bool,
    /// The shared work this message is about.
    pub tied: Option<Task>,
}

impl App {
    /// Every repository known here that is still on disk, with whether it is on.
    pub fn all_repos(&self) -> Vec<(Repo, bool)> {
        let found = self.cfg.scan();
        let db = self.db();
        if let Err(e) = db.settle(&found) {
            crate::log::note(format!("danh sách repo: {}", crate::log::brief(&e)));
        }
        db.repo_rows().unwrap_or_default().into_iter().filter(|(r, _)| r.path.is_dir()).collect()
    }

    /// Those the assistant may use by itself or for a task.
    pub fn repos_on(&self) -> Vec<Repo> {
        self.all_repos().into_iter().filter(|x| x.1).map(|x| x.0).collect()
    }

    /// The name, when this is a repository that is known and off.
    pub fn off_repo(&self, name: &str) -> Option<String> {
        if name.is_empty() {
            return None;
        }
        self.all_repos().into_iter().find(|(r, on)| r.name == name && !on).map(|x| x.0.name)
    }

    /// Whether work may be done in this folder: it lies in a repository that is on. Err names the one that is off, or is
    /// empty when the folder is in none.
    pub fn place_on(&self, dir: &Path) -> std::result::Result<(), String> {
        let all = self.all_repos();
        match holder(&all, dir) {
            Some((_, true)) => Ok(()),
            Some((r, false)) => Err(r.name.clone()),
            None => Err(String::new()),
        }
    }

    /// A repository that is off, which a command runs in or names.
    pub fn off_in(&self, command: &str, cwd: &Path) -> Option<String> {
        let all = self.all_repos();
        std::iter::once(cwd.to_path_buf()).chain(paths(command)).find_map(|p| match holder(&all, &p) {
            Some((r, false)) => Some(r.name.clone()),
            _ => None,
        })
    }

    /// A repository that is off and lies outside the folder a session works in, which a step of it would act in: a
    /// command that names a folder there, or a file tool aimed at it. Repos inside a folder with its own kit that is on
    /// belong to that folder, so a session there may work in them.
    pub fn off_outside(&self, p: &Permit) -> Option<String> {
        let all = self.all_repos();
        let own = holder(&all, &p.cwd).cloned();
        let kit = own.as_ref().filter(|(r, on)| *on && crate::kit::Kit::of(&r.path).is_some()).map(|(r, _)| norm(&r.path));
        let mut aimed = named(&p.command, &p.cwd);
        if !p.path.is_empty() {
            aimed.push(lexical(&p.cwd.join(on_disk(&p.path))));
        }
        aimed.into_iter().map(|a| real(&a)).find_map(|at| {
            let (r, on) = holder(&all, &at)?;
            let home = norm(&home_of(&at));
            let inside = kit.as_ref().is_some_and(|k| home == *k || home.starts_with(&format!("{k}/")));
            let same = own.as_ref().is_some_and(|(o, _)| norm(&o.path) == norm(&r.path));
            (!on && !same && !inside).then(|| r.name.clone())
        })
    }

    /// The repository a folder lies in, with whether it is on. A folder with its own kit that is on holds the repos in it.
    pub fn repo_at(&self, dir: &Path) -> Option<(Repo, bool)> {
        let at = norm(&home_of(dir));
        let within = |r: &Repo| {
            let root = norm(&r.path);
            at == root || at.starts_with(&format!("{root}/"))
        };
        let kit = self.repos_on().into_iter().filter(|r| within(r) && crate::kit::Kit::of(&r.path).is_some()).min_by_key(|r| r.path.components().count());
        if let Some(r) = kit {
            return Some((r, true));
        }
        holder(&self.all_repos(), dir).cloned()
    }

    /// Why work stops in a place, for the owner. A repository that is off can be switched on from the card.
    pub fn stop_for(&self, id: i64, name: &str, cwd: &str) -> Result<String> {
        if name.is_empty() {
            return Ok(format!("Thư mục {cwd} không nằm trong repo nào đang bật nên tôi không làm ở đó. Bật repo đó ở mục Quyền rồi nhắn \"làm lại\"."));
        }
        self.db().set_meta(&format!("needs:{id}"), name)?;
        Ok(need_repo(name))
    }

    /// For a prompt that writes to somebody: who they are to the owner, and how the owner writes.
    pub fn speaks(&self, name: &str) -> Result<String> {
        self.speaks_on(name, "")
    }

    /// The same, with what was asked, so that skills that fit it or are named in it come along.
    pub fn speaks_on(&self, name: &str, text: &str) -> Result<String> {
        let db = self.db();
        Ok(format!("{}{}{}{}", crate::skills::basic("talk", text), line(&db, name)?, db.own_lore("talk", "")?, crate::skills::ways(&db, "talk", "", name, text)))
    }

    /// A task that needs what the owner switched off becomes a question that names it. True when it did.
    pub fn needs_off(&self, t: &mut Task, look: bool) -> Result<bool> {
        let screen = self.db().screen()?;
        if t.kind == "desktop" && !screen {
            t.kind = "question".into();
            t.plan.clear();
            t.question = SCREEN_OFF.into();
            return Ok(true);
        }
        if !(matches!(t.kind.as_str(), "fix" | "session") || look) {
            return Ok(false);
        }
        let Some(name) = self.off_repo(&t.repo) else { return Ok(false) };
        t.kind = "question".into();
        t.question = need_repo(&name);
        self.db().set_meta(&format!("needs:{}", t.id), &name)?;
        Ok(true)
    }

    /// Decides what a message from somebody else may lead to by itself, and makes the rest wait on the card, which says
    /// what is missing. `look`: the code question to answer by itself, `auto`: what would be sent at once.
    pub fn gate(&self, t: &mut Task, v: &Value, look: &str, auto: &mut String, about: i64, full: bool) -> Result<Gate> {
        let id = t.id;
        let (p, tied, once) = {
            let db = self.db();
            let p = db.rights_of(t)?;
            db.set_meta(&format!("who:{id}"), &p.name)?;
            // A number that is not in their own list is no shared work, whatever they say.
            let tied = if p.old || p.new { None } else { db.shared(&p.name)?.into_iter().find(|o| o.id == about && o.id != id) };
            (p, tied, db.meta(&format!("once:{id}"))?.unwrap_or_default())
        };
        let mut g = Gate { look: true, ..Default::default() };
        if p.new {
            // Nothing goes out to somebody the owner has said nothing about yet.
            auto.clear();
            (g.keep, g.look) = (true, false);
            self.db().set_meta(&format!("newperson:{id}"), &p.name)?;
            t.question = format!("Người mới: {}. Bạn xưng hô với họ thế nào, và họ được nhờ gì?\n{}", p.name, t.question).trim().into();
            if t.kind == "fyi" || t.kind == "reply" && t.draft.is_empty() {
                t.kind = "question".into();
            }
            return Ok(g);
        }
        let given = |s: &str| p.old || p.has(s) || once.lines().any(|x| x == s);
        let talks = given("talk");
        let (ask, query) = (text(v, "data"), text(v, "query"));
        if !ask.is_empty() {
            // Databases stay with the owner, whoever asks and whatever is on.
            (g.keep, g.look) = (true, false);
            if !talks {
                auto.clear();
            }
            let name = who(&p.name).to_string();
            t.kind = "question".into();
            if given("data") && !query.is_empty() {
                t.plan = format!("Chạy đúng truy vấn chỉ đọc dưới đây, rồi soạn câu trả lời cho {name}:\n{query}");
                t.question = format!("{name} nhờ tra dữ liệu: {ask}\nTruy vấn chỉ đọc tôi đã soạn:\n{query}\nBấm Đồng ý là tôi chạy đúng truy vấn này. Bạn chưa bấm thì tôi không chạy.");
            } else {
                t.plan.clear();
                let lack = if given("data") { String::new() } else { self.lacking(id, &p.name, "data")? };
                t.question = format!("{name} nhờ tra dữ liệu: {ask}\n{lack}").trim().into();
            }
            return Ok(g);
        }
        if p.old {
            return Ok(g);
        }
        if let Some(o) = &tied {
            // The message goes with that work: its repository, its branch, what it was about.
            if !o.repo.is_empty() {
                t.repo = o.repo.clone();
            }
            if t.branch.is_empty() {
                t.branch = o.branch.clone();
            }
            t.plan = format!("Nói tiếp việc #{}: {}\n{}\nViệc đó: {}\n{}", o.id, o.title, shared_line(o), crate::learn::cut(&o.summary, 600), t.plan).trim().into();
            self.db().set_meta(&format!("tied:{id}"), &o.id.to_string())?;
        }
        let Some(need) = needed(&t.kind, !look.is_empty(), !auto.trim().is_empty(), tied.is_some()) else {
            g.tied = tied;
            return Ok(g);
        };
        let lack = if full {
            // Handed over already: only the repositories the owner named for this person still count.
            let r = format!("repo:{}", t.repo);
            (tied.is_none() && matches!(need, "code" | "work") && !t.repo.is_empty() && !given(&r)).then_some(r)
        } else {
            missing(&p, need, &t.repo, tied.is_some(), &once)
        };
        g.tied = tied;
        let Some(lack) = lack else {
            if matches!(need, "bug" | "work") && !full {
                self.db().set_meta(&format!("full:{id}"), "1")?;
                g.hand = true;
            }
            return Ok(g);
        };
        // Nothing is lost: it waits on the card, and they hear no more than that it came.
        g.keep = true;
        if !talks {
            auto.clear();
        }
        if !look.is_empty() {
            g.look = false;
            if t.kind == "reply" {
                (t.kind, t.draft) = ("question".into(), String::new());
            }
            t.question = format!("Câu hỏi về code: {look}\n{}", t.question).trim().into();
        }
        if t.kind == "fyi" || t.kind == "reply" && t.draft.is_empty() {
            t.kind = "question".into();
        }
        let note = self.lacking(id, &p.name, &lack)?;
        t.question = format!("{note}\n{}", t.question).trim().into();
        Ok(g)
    }

    /// Writes down what a task waits for, and says it in the owner's words.
    fn lacking(&self, id: i64, name: &str, lack: &str) -> Result<String> {
        self.db().set_meta(&format!("lacks:{id}"), lack)?;
        Ok(lack_text(name, lack))
    }

    /// The owner's tap on "Bật repo", "Làm lần này" or "Cho … làm vậy luôn". The task is read again with it.
    pub async fn grant(&self, t: &Task, action: &str) -> Result<()> {
        let id = t.id;
        let said = {
            let db = self.db();
            let key = |k: &str| format!("{k}:{id}");
            let mark = db.meta(&key(if action == "repo_on" { "needs" } else { "lacks" }))?.filter(|x| !x.is_empty() && x != "0");
            match (action, mark) {
                (_, None) => None,
                ("repo_on", Some(name)) => {
                    db.set_repo_on(&name, true)?;
                    db.set_meta(&key("needs"), "")?;
                    db.log(id, "chủ", "bật repo", &name)?;
                    Some(format!("👌 Đã bật repo {name}, tôi làm tiếp."))
                }
                ("once", Some(lack)) => {
                    let had = db.meta(&key("once"))?.unwrap_or_default();
                    db.set_meta(&key("once"), format!("{had}\n{lack}").trim())?;
                    db.set_meta(&key("lacks"), "")?;
                    db.log(id, "chủ", "cho làm lần này", &lack)?;
                    Some("👌 Lần này tôi làm, lần sau vẫn hỏi bạn.".to_string())
                }
                (_, Some(lack)) => {
                    let name = db.meta(&key("who"))?.unwrap_or_default();
                    if name.is_empty() {
                        None
                    } else {
                        db.allow(&name, &lack)?;
                        db.set_meta(&key("lacks"), "")?;
                        db.log(id, "chủ", "cho làm luôn", &format!("{name}: {lack}"))?;
                        Some(format!("👌 Từ giờ {name} được như vậy luôn, tôi làm tiếp."))
                    }
                }
            }
        };
        let Some(said) = said else { return self.say(t, "Thẻ này không còn chờ điều đó nữa.").await };
        self.say(t, &said).await?;
        self.show_rights().await?;
        Box::pin(self.triage(id)).await
    }

    pub async fn show_rights(&self) -> Result<()> {
        let found = self.cfg.scan();
        let mut v = self.db().rights_json(&found)?;
        v["type"] = json!("rights");
        self.push(v).await
    }

    /// The owner's hand on the screen of rights. Somebody new who is saved has the waiting message read again.
    pub async fn edit_rights(&self, v: &Value) -> Result<()> {
        let (no, again) = self.change_rights(v)?;
        if let Some(why) = no {
            self.refuse(v, &why).await?;
        }
        self.show_rights().await?;
        for id in again {
            Box::pin(self.triage(id)).await?;
        }
        Ok(())
    }

    fn change_rights(&self, v: &Value) -> Result<(Option<String>, Vec<i64>)> {
        const LONG: &str = "Có chỗ dài quá nên tôi CHƯA lưu.";
        const GONE: &str = "Không có mục đó nữa.";
        let long = |x: &str, n: usize| x.chars().count() > n;
        let (name, n) = (text(v, "name"), v["n"].as_i64().unwrap_or(-1));
        if long(&name, NAME) {
            return Ok((Some(LONG.into()), vec![]));
        }
        let found = self.cfg.scan();
        let db = self.db();
        db.settle(&found)?;
        let gone = |ok: bool, why: &str| (!ok).then(|| why.to_string());
        let mut again = vec![];
        let no = match v["type"].as_str().unwrap_or("") {
            "repo" => gone(db.set_repo_on(&name, v["on"] == true)?, "Không có repo tên đó."),
            "repo_drop" => gone(db.drop_repo(&name)?, "Không có repo tên đó."),
            "repo_add" => {
                let path = text(v, "path");
                if long(&path, TEXT) { Some(LONG.into()) } else { add_repo(&db, Path::new(&path))?.err() }
            }
            "person_save" if name.is_empty() => Some("Chưa có tên người nên tôi CHƯA lưu.".into()),
            "person_save" => {
                let repos: Vec<String> = v["repos"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                let too = ["how", "call_me", "call_them"].iter().any(|k| long(&text(v, k), NAME)) || long(&text(v, "about"), TEXT) || repos.len() > 500 || repos.iter().any(|r| long(r, NAME));
                if too {
                    Some(LONG.into())
                } else {
                    let on = |k: &str| v[k] == true;
                    let p = Person { name: name.clone(), how: text(v, "how"), call_me: text(v, "call_me"), call_them: text(v, "call_them"), about: text(v, "about"),
                        talk: on("talk"), code: on("code"), data: on("data"), bug: on("bug"), work: on("work"), full: on("full"), repos, ..Default::default() };
                    db.save_person(&p)?;
                    for id in db.flagged("newperson:")? {
                        if db.meta(&format!("newperson:{id}"))?.as_deref() == Some(name.as_str()) {
                            db.set_meta(&format!("newperson:{id}"), "")?;
                            let id: i64 = id.parse()?;
                            if db.get(id)?.status != "closed" {
                                again.push(id);
                            }
                        }
                    }
                    None
                }
            }
            "person_drop" => gone(db.drop_person(&name)?, "Không có người tên đó."),
            "lore_save" => {
                let (title, body, kind) = (text(v, "title"), text(v, "text"), text(v, "kind"));
                let scope: Vec<String> = match &v["scope"] {
                    Value::Array(a) => a.iter().filter_map(Value::as_str).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                    x => x.as_str().unwrap_or("").lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                };
                if title.is_empty() || body.is_empty() {
                    Some("Mục này chưa có tên hoặc chưa có chữ nên tôi CHƯA lưu.".into())
                } else if !matches!(kind.as_str(), "talk" | "code") {
                    Some("Loại chỉ là talk hoặc code.".into())
                } else if long(&title, NAME) || long(&body, TEXT) || scope.len() > 500 || scope.iter().any(|s| long(s, NAME)) {
                    Some(LONG.into())
                } else {
                    gone(db.save_lore(n.max(0), &title, &body, &kind, &scope)?, GONE)
                }
            }
            "lore_drop" => gone(db.drop_lore(n)?, GONE),
            "lore_on" => gone(db.lore_on(n, v["on"] == true)?, GONE),
            "screen" => {
                db.set_meta("screen", if v["on"] == true { "1" } else { "0" })?;
                None
            }
            _ => None,
        };
        Ok((no, again))
    }

    /// The code a task changed, for the page. Made from git each time it is asked for, never kept.
    pub async fn code_of(&self, id: i64) -> Result<Value> {
        let (t, base) = {
            let db = self.db();
            (db.get(id)?, db.meta(&format!("base:{id}"))?.unwrap_or_default())
        };
        let none = json!({"repo":t.repo,"branch":t.branch,"files":[],"cut":false});
        let base = if base.is_empty() { self.cfg.repos.get(&t.repo).and_then(|c| c.base.clone()).unwrap_or_else(|| "HEAD".into()) } else { base };
        // Names that git could read as options.
        if t.branch.is_empty() || t.branch.starts_with('-') || base.starts_with('-') {
            return Ok(none);
        }
        let Some((repo, _)) = self.all_repos().into_iter().find(|(r, _)| r.name == t.repo) else { return Ok(none) };
        // A session may have made its branch in a repo inside the folder it works in, which its worktree shows.
        let dir = if !t.worktree.is_empty() && Path::new(&t.worktree).is_dir() { PathBuf::from(&t.worktree) } else { repo.path.clone() };
        let range = format!("{base}...{}", t.branch);
        let diff = |more: &[&str]| {
            let mut c = Command::new("git");
            c.args(["-c", "core.quotepath=false", "diff", "--no-color", "--no-ext-diff", "--no-textconv", "--no-renames"]).args(more).arg(&range).arg("--");
            sh(c, &dir, Duration::from_secs(15))
        };
        let (ok, stat) = diff(&["--numstat"]).await?;
        if !ok {
            bail!("git diff: {}", crate::learn::cut(&stat, 300));
        }
        let (ok, all) = diff(&[]).await?;
        if !ok {
            bail!("git diff: {}", crate::learn::cut(&all, 300));
        }
        // Each file of the patch starts like this, in the same order as the numbers.
        let chunks = split_patch(&all);
        let (mut files, mut size, mut cut) = (vec![], 0, false);
        for (i, l) in stat.lines().filter(|l| l.split('\t').count() >= 3).enumerate() {
            let mut p = l.splitn(3, '\t');
            let (add, del, path) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
            // Git counts no lines in a binary file.
            let binary = add == "-";
            let mut text = if binary { String::new() } else { chunks.get(i).map(|c| crate::sessions::cover(c.trim_end(), false)).unwrap_or_default() };
            if size + text.len() > DIFF {
                (text, cut) = (String::new(), true);
            }
            size += text.len();
            files.push(json!({"path":path,"add":add.parse::<i64>().unwrap_or(0),"del":del.parse::<i64>().unwrap_or(0),"binary":binary,"diff":text}));
        }
        Ok(json!({"repo":t.repo,"branch":t.branch,"base":base,"files":files,"cut":cut}))
    }
}

/// A patch of git diff, file by file, in the order git wrote them (the same as --numstat).
pub fn split_patch(all: &str) -> Vec<&str> {
    let starts: Vec<usize> = all.match_indices("diff --git ").map(|x| x.0).filter(|i| *i == 0 || all.as_bytes()[i - 1] == b'\n').collect();
    starts.iter().enumerate().map(|(k, s)| &all[*s..starts.get(k + 1).copied().unwrap_or(all.len())]).collect()
}

/// A folder the owner adds by hand. It is on at once.
fn add_repo(db: &Db, path: &Path) -> Result<std::result::Result<(), String>> {
    if !path.is_absolute() || !path.is_dir() || !path.join(".git").exists() {
        return Ok(Err("Cần đường dẫn đầy đủ tới một thư mục có sẵn và có .git.".into()));
    }
    let all = db.repo_rows()?;
    if let Some((r, _)) = holder(&all, path) {
        return Ok(Err(format!("Thư mục này nằm trong repo {} đã có rồi.", r.name)));
    }
    let name = path.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    if name.is_empty() || all.iter().any(|(r, _)| r.name == name) {
        return Ok(Err(format!("Đã có repo tên {name}.")));
    }
    db.put_repo(&name, path, true)?;
    Ok(Ok(()))
}
