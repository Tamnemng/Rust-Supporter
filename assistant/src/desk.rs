//! The owner's code workbench, the page "Code": files and git of the repositories the assistant knows. Only the
//! owner's page asks here, sealed with the web key like every question of it. Claude's sessions have tools of their own.
use crate::flow::App;
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Larger files are not opened in the editor.
pub(crate) const BIG: u64 = 2 * 1024 * 1024;
/// What git may print for one question.
const MOST: usize = 4 * 1024 * 1024;
const HITS: usize = 200;
/// Folders that are listed but only opened when asked.
const HEAVY: [&str; 5] = [".git", "node_modules", "target", "bin", "obj"];
/// Copies of what was discarded are kept so long.
const KEEP: Duration = Duration::from_secs(7 * 86400);
/// Files up to this size may be opened read-only, without the editor's heavier features.
const LARGE: u64 = 8 * 1024 * 1024;
/// What the viewer may have of one file, and how much of it one answer carries.
const VIEW_MOST: u64 = 40 * 1024 * 1024;
const PIECE: u64 = 3 * 1024 * 1024;
/// Files of one commit or comparison.
const FILES: usize = 3000;
/// The fields of one commit in a log, separated by 0x1f; the subject last, as the only one that is free text.
const FORMAT: &str = "--format=%H%x1f%P%x1f%aN%x1f%aE%x1f%at%x1f%D%x1f%s";

/// A repository the page may ask about. The page only ever names one; the path comes from here.
pub struct Known {
    pub name: String,
    pub path: PathBuf,
    pub task: Option<i64>,
}

impl App {
    /// The repositories in the config, and the worktrees of open tasks.
    pub fn desk_known(&self) -> Vec<Known> {
        let mut all: Vec<Known> = self.cfg.scan().into_iter().filter(|r| r.git()).map(|r| Known { name: r.name, path: r.path, task: None }).collect();
        for t in self.db().open_tasks().unwrap_or_default() {
            if !t.worktree.is_empty() && Path::new(&t.worktree).is_dir() {
                all.push(Known { name: format!("{} #{}", t.repo, t.id), path: PathBuf::from(&t.worktree), task: Some(t.id) });
            }
        }
        all
    }

    /// A question of the page. Refusals come back as {"no": words} for the page to show.
    pub async fn desk(&self, v: &Value) -> Result<Value> {
        let (list, data, v) = (self.desk_known(), self.data.clone(), v.clone());
        let got = tokio::task::spawn_blocking(move || answer(&list, &data, &v)).await?;
        Ok(got.unwrap_or_else(|e| json!({"no": e.to_string()})))
    }
}

pub fn answer(list: &[Known], data: &Path, v: &Value) -> Result<Value> {
    let what = v["what"].as_str().unwrap_or("");
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    if what == "desk_repos" {
        return Ok(repos(list, v["quick"] == true));
    }
    let name = s("repo");
    let k = list.iter().find(|k| k.name == name).context("RSP không biết repo này")?;
    let root = k.path.canonicalize().context("không mở được thư mục của repo")?;
    let root = root.as_path();
    let paths = || -> Result<Vec<String>> {
        let all = v["paths"].as_array().context("thiếu danh sách file")?;
        if all.is_empty() || all.len() > 1000 {
            bail!("danh sách file không hợp lệ");
        }
        all.iter().map(|p| Ok(rel_of(root, &place(root, p.as_str().context("đường dẫn không hợp lệ")?)?))).collect()
    };
    let done = || -> Result<Value> { Ok(json!({"ok":true})) };
    match what {
        "desk_tree" => tree(root, &s("dir")),
        "desk_read" => read(root, &s("path"), v["sure"] == true, v["large"] == true),
        "desk_stat" => stat(root, &paths()?),
        "desk_log" => log(root, v),
        "desk_commit_show" => commit_show(root, &s("hash")),
        "desk_diff" if !s("rev").is_empty() => rev_diff(root, &s("path"), &s("from"), &s("rev"), &s("base"), v["sure"] == true),
        "desk_blame" => blame(root, data, &s("path"), &s("rev"), v["stash"].as_str(), v["sure"] == true),
        "desk_file_at" => file_at(root, &s("hash"), &s("path"), v["sure"] == true),
        "desk_compare" => compare(root, &s("a"), &s("b")),
        "desk_bytes" => bytes(root, &s("path"), v["at"].as_u64().unwrap_or(0)),
        "desk_write" => write(root, &s("path"), v["text"].as_str().context("thiếu nội dung")?, &s("stamp")),
        "desk_new" => make(root, &s("path"), v["dir"] == true),
        "desk_rename" => rename(root, &s("path"), &s("to")),
        "desk_drop" => bin(root, &s("path")),
        "desk_find" => find(root, &s("q")),
        "desk_changes" => changes(root),
        "desk_diff" => diff(root, &s("path"), &s("from"), v["staged"] == true, v["sure"] == true),
        "desk_stage" => {
            let p = paths()?;
            git(root, &with(&["add", "-A", "--"], &p))?;
            done()
        }
        "desk_unstage" => {
            let p = paths()?;
            // Before the first commit there is nothing to go back to.
            if run(root, &["rev-parse", "--verify", "-q", "HEAD"], 30)?.ok {
                git(root, &with(&["reset", "-q", "--"], &p))?;
            } else {
                git(root, &with(&["rm", "--cached", "-q", "-r", "--"], &p))?;
            }
            done()
        }
        "desk_discard" => discard(root, data, paths()?),
        "desk_commit" => {
            let m = s("message");
            if m.trim().is_empty() || m.len() > 20000 {
                bail!("Bạn viết lời nhắn cho commit trước nhé");
            }
            git(root, &["commit", &format!("--message={}", m.trim_end())])?;
            done()
        }
        "desk_branches" => branches(root),
        "desk_switch" => {
            let b = branch_name(root, &s("branch"))?;
            git(root, &["switch", &b])?;
            done()
        }
        "desk_new_branch" => {
            let b = branch_name(root, &s("branch"))?;
            git(root, &["switch", "-c", &b])?;
            done()
        }
        "desk_push" => push(root),
        _ => bail!("câu hỏi không hợp lệ"),
    }
}

fn with<'a>(head: &[&'a str], tail: &'a [String]) -> Vec<&'a str> {
    head.iter().copied().chain(tail.iter().map(String::as_str)).collect()
}

/// Files whose contents should not be on screen by accident.
pub fn secret(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with(".env") || n.starts_with("id_rsa") || [".pfx", ".jks", ".pem"].iter().any(|x| n.ends_with(x)) || n.starts_with("appsettings.production") && n.ends_with(".json")
}

/// A relative path as the page wrote it, before anything on disk is looked at.
fn plain(rel: &str) -> Result<PathBuf> {
    let bad = || anyhow!("đường dẫn không hợp lệ");
    if rel.len() > 1000 || rel.starts_with(['/', '\\']) || rel.contains([':', '\0', '*', '?', '"', '<', '>', '|']) {
        return Err(bad());
    }
    let mut out = PathBuf::new();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        // Windows drops dots and spaces at the end of a name, so ".git." is .git and "..." is no name at all.
        let real = part.trim_end_matches([' ', '.']);
        if real.is_empty() || real.eq_ignore_ascii_case(".git") {
            return Err(bad());
        }
        out.push(part);
    }
    Ok(out)
}

/// Where `rel` really is, inside `root` (which is canonical). What exists is followed through links and junctions;
/// what does not yet is judged by the nearest folder that does.
fn place(root: &Path, rel: &str) -> Result<PathBuf> {
    let full = root.join(plain(rel)?);
    let mut at = full.as_path();
    let mut rest = vec![];
    let real = loop {
        match at.canonicalize() {
            Ok(p) => break p,
            // A link that leads nowhere.
            Err(_) if at.symlink_metadata().is_ok() => bail!("đường dẫn không hợp lệ"),
            Err(_) => {
                rest.push(at.file_name().context("đường dẫn không hợp lệ")?);
                at = at.parent().context("đường dẫn không hợp lệ")?;
            }
        }
    };
    let inner = real.strip_prefix(root).map_err(|_| anyhow!("đường dẫn ra ngoài repo"))?;
    // Short names such as GIT~1 come out long here.
    if inner.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
        bail!("RSP không mở thư mục .git");
    }
    let mut out = real.clone();
    for r in rest.into_iter().rev() {
        out.push(r);
    }
    Ok(out)
}

/// The path as git and the page write it.
fn rel_of(root: &Path, p: &Path) -> String {
    let r = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
    if r.is_empty() { ".".into() } else { r }
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Renaming or dropping a link would act on what it leads to.
fn link_free(root: &Path, rel: &str) -> Result<()> {
    if root.join(plain(rel)?).symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        bail!("RSP không đổi tên hay xoá link, chỉ file và thư mục thật");
    }
    Ok(())
}

fn sum(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

// ---- a file in VS Code, for the page on this computer ----

/// Where VS Code's own program may be: the user's install, then the one for everybody. Only Code.exe, never code.cmd,
/// which would run through cmd.exe.
pub fn vscode_in(places: &[Option<PathBuf>]) -> Option<PathBuf> {
    places.iter().flatten().map(|d| d.join("Microsoft VS Code").join("Code.exe")).find(|p| p.is_file())
}

pub fn vscode() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    vscode_in(&[env("LOCALAPPDATA").map(|l| l.join("Programs")), env("ProgramFiles"), env("ProgramFiles(x86)")])
}

/// What VS Code is given to open this file of a repository the assistant knows, at a line: ["-g", "path:line"]. Only
/// for the page on this computer, only a file that is really inside the repo, and never through a link.
pub fn open_args(list: &[Known], v: &Value) -> Result<Vec<String>> {
    if v["here"] != true {
        bail!("Chỉ mở được bằng VS Code từ trang trên chính máy tính này");
    }
    let name = v["repo"].as_str().unwrap_or("");
    let k = list.iter().find(|k| k.name == name).context("RSP không biết repo này")?;
    let root = k.path.canonicalize().context("không mở được thư mục của repo")?;
    let rel = v["path"].as_str().context("thiếu đường dẫn file")?;
    link_free(&root, rel)?;
    // No folder on the way may be a link either, even one that stays inside.
    let mut at = root.clone();
    for part in plain(rel)?.components() {
        at.push(part);
        if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink() || is_junction(&m)) {
            bail!("RSP không mở file qua link");
        }
    }
    let full = place(&root, rel)?;
    if !full.is_file() {
        bail!("không có file này trong repo");
    }
    let line = v["line"].as_u64().unwrap_or(1).clamp(1, 10_000_000);
    // VS Code does not read the \\?\ form that canonicalize gives.
    let shown = full.to_string_lossy().into_owned();
    let shown = shown.strip_prefix(r"\\?\").filter(|s| !s.starts_with("UNC")).map_or(shown.clone(), String::from);
    Ok(vec!["-g".into(), format!("{shown}:{line}")])
}

/// A junction of Windows, which is no symlink to Rust.
fn is_junction(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

impl App {
    /// Opens a file in VS Code on this computer, with no shell and no window of its own.
    pub fn open_file(&self, v: &Value) -> Result<Value> {
        let args = open_args(&self.desk_known(), v)?;
        let exe = vscode().context("Không thấy VS Code trên máy này")?;
        Command::new(exe).args(&args).env_remove("ELECTRON_RUN_AS_NODE").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(crate::claude::NO_WINDOW).spawn().context("không mở được VS Code")?;
        Ok(json!({"ok":true}))
    }
}

/// Text, whether it began with a BOM, and whether its lines end in CRLF. None for what is not UTF-8 text.
pub(crate) fn decode(b: &[u8]) -> Option<(String, bool, bool)> {
    let (bom, body) = match b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(r) => (true, r),
        None => (false, b),
    };
    if body[..body.len().min(8000)].contains(&0) {
        return None;
    }
    let t = String::from_utf8(body.to_vec()).ok()?;
    let crlf = t.matches("\r\n").count();
    let lf = t.matches('\n').count() - crlf;
    Some((t, bom, crlf > lf))
}


pub(crate) struct Out {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: String,
    /// There was more than MOST.
    pub cut: bool,
}

fn drain(mut from: impl Read + Send + 'static, most: usize) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut b = vec![];
        let _ = (&mut from).take(most as u64 + 1).read_to_end(&mut b);
        // The rest is read too, or git would wait for somebody to read it.
        let _ = std::io::copy(&mut from, &mut std::io::sink());
        b
    })
}

/// Git without a shell, a window or a prompt, with its hooks as usual. Pushing waits longer. GIT_OPTIONAL_LOCKS=0, so
/// a look never disturbs an agent that works in the same repo.
pub(crate) fn run(dir: &Path, args: &[&str], secs: u64) -> Result<Out> {
    let mut c = Command::new("git");
    c.args(["--no-pager", "-c", "core.quotepath=false", "-c", "core.longpaths=true", "-c", "color.ui=false", "--literal-pathspecs"]).args(args).current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0").env("GCM_INTERACTIVE", "never").env("GIT_PAGER", "cat").env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(crate::claude::NO_WINDOW);
    let mut child = c.spawn().context("không chạy được git, máy đã cài git chưa?")?;
    let (out, err) = (child.stdout.take().context("thiếu đầu ra của git")?, child.stderr.take().context("thiếu đầu ra của git")?);
    let (out, err) = (drain(out, MOST), drain(err, 65536));
    let until = Instant::now() + Duration::from_secs(secs);
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > until {
            let _ = child.kill();
            bail!("git chạy quá {secs} giây nên đã dừng");
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let mut out = out.join().unwrap_or_default();
    let err = String::from_utf8_lossy(&err.join().unwrap_or_default()).trim().to_string();
    let cut = out.len() > MOST;
    out.truncate(MOST);
    Ok(Out { ok: status.success(), out, err, cut })
}

/// Git's own words when it refused.
pub(crate) fn words(o: &Out) -> String {
    let all = if o.err.is_empty() { String::from_utf8_lossy(&o.out).trim().to_string() } else { o.err.clone() };
    let n = all.chars().count();
    let tail: String = all.chars().skip(n.saturating_sub(800)).collect();
    if tail.is_empty() { "git báo lỗi".into() } else { tail }
}

fn git_for(dir: &Path, args: &[&str], secs: u64) -> Result<String> {
    let o = run(dir, args, secs)?;
    if !o.ok {
        bail!("{}", words(&o));
    }
    if o.cut {
        bail!("git trả lời quá dài");
    }
    Ok(String::from_utf8_lossy(&o.out).into_owned())
}

fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_for(dir, args, 30)
}

fn tree(root: &Path, dir: &str) -> Result<Value> {
    let at = place(root, dir)?;
    let mut all = vec![];
    for e in std::fs::read_dir(&at).context("không mở được thư mục này")?.flatten().take(5000) {
        let name = e.file_name().to_string_lossy().into_owned();
        let link = e.file_type().is_ok_and(|t| t.is_symlink());
        all.push((e.path().is_dir(), name, link));
    }
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    Ok(json!(all.into_iter().map(|(dir, name, link)| {
        let heavy = dir && HEAVY.iter().any(|h| name.eq_ignore_ascii_case(h));
        let hidden = !dir && secret(&name);
        json!({"name":name,"dir":dir,"heavy":heavy,"secret":hidden,"link":link})
    }).collect::<Vec<_>>()))
}

fn read(root: &Path, rel: &str, sure: bool, large: bool) -> Result<Value> {
    let at = place(root, rel)?;
    let meta = std::fs::metadata(&at).context("không có file này")?;
    if !meta.is_file() {
        bail!("đây không phải file");
    }
    if secret(&name_of(&at)) && !sure {
        return Ok(json!({"secret":true}));
    }
    if meta.len() > if large { LARGE } else { BIG } {
        return Ok(json!({"big":true,"size":meta.len()}));
    }
    let bytes = std::fs::read(&at)?;
    let (size, mtime) = (bytes.len(), mtime(&meta));
    Ok(match decode(&bytes) {
        Some((text, bom, crlf)) => json!({"text":text,"stamp":sum(&bytes),"bom":bom,"eol":if crlf { "crlf" } else { "lf" },"size":size,"mtime":mtime}),
        None => json!({"binary":true,"stamp":sum(&bytes),"size":size,"mtime":mtime}),
    })
}

fn mtime(m: &std::fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

/// Size and time of open files, so the page reads again only what changed.
fn stat(root: &Path, paths: &[String]) -> Result<Value> {
    Ok(json!(paths.iter().map(|p| match std::fs::metadata(root.join(p)) {
        Ok(m) if m.is_file() => json!({"path":p,"size":m.len(),"mtime":mtime(&m)}),
        _ => json!({"path":p,"gone":true}),
    }).collect::<Vec<_>>()))
}

/// Only over the version the page read. The file keeps its line endings and BOM.
fn write(root: &Path, rel: &str, text: &str, stamp: &str) -> Result<Value> {
    let at = place(root, rel)?;
    if text.len() as u64 > 2 * BIG {
        bail!("nội dung quá lớn");
    }
    let old = std::fs::read(&at).context("không có file này")?;
    if sum(&old) != stamp {
        return Ok(json!({"changed":true}));
    }
    let (_, bom, crlf) = decode(&old).unwrap_or_default();
    let lf = text.replace("\r\n", "\n");
    let body = if crlf { lf.replace('\n', "\r\n") } else { lf };
    let mut bytes = if bom { vec![0xEF, 0xBB, 0xBF] } else { vec![] };
    bytes.extend_from_slice(body.as_bytes());
    put(&at, &bytes)?;
    Ok(json!({"stamp":sum(&bytes)}))
}

/// Written beside it and then put in its place, so nobody ever reads half a file.
fn put(at: &Path, bytes: &[u8]) -> Result<()> {
    let dir = at.parent().context("đường dẫn không hợp lệ")?;
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let tmp = dir.join(format!(".{}.rsp-{}-{n}.tmp", name_of(at), std::process::id()));
    std::fs::write(&tmp, bytes).context("chưa ghi được file")?;
    if let Err(e) = std::fs::rename(&tmp, at) {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow!("chưa ghi được file: {e}"));
    }
    Ok(())
}

fn make(root: &Path, rel: &str, dir: bool) -> Result<Value> {
    let at = place(root, rel)?;
    if at == root || at.symlink_metadata().is_ok() {
        bail!("đã có file hoặc thư mục tên này");
    }
    if dir {
        std::fs::create_dir_all(&at)?;
    } else {
        if let Some(p) = at.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::OpenOptions::new().write(true).create_new(true).open(&at).context("chưa tạo được file")?;
    }
    Ok(json!({"ok":true,"path":rel_of(root, &at)}))
}

fn rename(root: &Path, from: &str, to: &str) -> Result<Value> {
    let (a, b) = (place(root, from)?, place(root, to)?);
    link_free(root, from)?;
    if a == root || a.symlink_metadata().is_err() {
        bail!("không có file này");
    }
    if b == root || b.symlink_metadata().is_ok() {
        bail!("đã có file hoặc thư mục tên này");
    }
    if let Some(p) = b.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::rename(&a, &b).context("chưa đổi tên được")?;
    Ok(json!({"ok":true,"path":rel_of(root, &b)}))
}

/// Into the recycle bin, so that it can be had back.
fn bin(root: &Path, rel: &str) -> Result<Value> {
    let at = place(root, rel)?;
    link_free(root, rel)?;
    if at == root || at.symlink_metadata().is_err() {
        bail!("không có file này");
    }
    recycle(&at)?;
    Ok(json!({"ok":true}))
}

fn recycle(at: &Path) -> Result<()> {
    use windows::{Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW}, core::PCWSTR};
    // The shell does not take \\?\ paths.
    let text = at.to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\UNC\") {
        Some(r) => format!(r"\\{r}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_string(),
    };
    let from: Vec<u16> = plain.encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() {
        bail!("chưa bỏ được vào thùng rác (mã {r})");
    }
    Ok(())
}

/// File names that contain the words, and lines that do, by git grep.
fn find(root: &Path, q: &str) -> Result<Value> {
    let q = q.trim();
    if q.is_empty() || q.chars().count() > 200 {
        bail!("từ cần tìm không hợp lệ");
    }
    let low = q.to_lowercase();
    let listed = run(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"], 30)?;
    if !listed.ok {
        bail!("{}", words(&listed));
    }
    let listed = String::from_utf8_lossy(&listed.out).into_owned();
    let mut files: Vec<&str> = listed.split('\0').filter(|p| !p.is_empty() && p.to_lowercase().contains(&low)).collect();
    files.dedup();
    files.sort_by_key(|p| (!p.rsplit('/').next().unwrap_or(p).to_lowercase().contains(&low), p.len()));
    files.truncate(HITS);
    let o = run(root, &["grep", "-n", "-I", "-i", "-F", "-z", "--untracked", "-e", q], 30)?;
    let mut hits = vec![];
    for l in String::from_utf8_lossy(&o.out).split('\n') {
        let mut p = l.splitn(3, '\0');
        let (Some(path), Some(n), Some(text)) = (p.next(), p.next(), p.next()) else { continue };
        if hits.len() == HITS {
            break;
        }
        hits.push(json!({"path":path,"line":n.parse::<u64>().unwrap_or(0),"text":text.trim().chars().take(300).collect::<String>()}));
    }
    let more = o.cut || hits.len() == HITS;
    Ok(json!({"files":files,"hits":hits,"more":more}))
}


/// What git status says, for "File thay đổi".
pub(crate) fn changes(root: &Path) -> Result<Value> {
    let out = git(root, &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"])?;
    let (mut branch, mut ahead, mut behind) = (String::new(), 0i64, 0i64);
    let (mut staged, mut open) = (vec![], vec![]);
    let mut all = out.split('\0');
    while let Some(r) = all.next() {
        if let Some(h) = r.strip_prefix("# branch.head ") {
            branch = h.to_string();
        } else if let Some(ab) = r.strip_prefix("# branch.ab ") {
            for x in ab.split(' ') {
                if let Some(n) = x.strip_prefix('+') {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = x.strip_prefix('-') {
                    behind = n.parse().unwrap_or(0);
                }
            }
        } else if let Some(p) = r.strip_prefix("? ") {
            open.push(json!({"path":p,"state":"?"}));
        } else if let Some(kind @ ('1' | '2' | 'u')) = r.chars().next().filter(|_| r.as_bytes().get(1) == Some(&b' ')) {
            let n = match kind { '1' => 9, '2' => 10, _ => 11 };
            let f: Vec<&str> = r.splitn(n, ' ').collect();
            // A rename has the old name in a record of its own.
            let from = if kind == '2' { all.next().unwrap_or("") } else { "" };
            if f.len() < n || f[1].len() != 2 {
                continue;
            }
            let path = f[n - 1];
            if kind == 'u' {
                open.push(json!({"path":path,"state":"U"}));
                continue;
            }
            for (state, list) in [(&f[1][..1], &mut staged), (&f[1][1..], &mut open)] {
                if state != "." {
                    let mut e = json!({"path":path,"state":state});
                    if matches!(state, "R" | "C") {
                        e["from"] = json!(from);
                    }
                    list.push(e);
                }
            }
        }
    }
    Ok(json!({"branch":branch,"ahead":ahead,"behind":behind,"staged":staged,"open":open}))
}

/// The two texts the editor sets side by side. Staged: last commit against the index; else the index against the file.
fn diff(root: &Path, rel: &str, from: &str, staged: bool, sure: bool) -> Result<Value> {
    let at = place(root, rel)?;
    if secret(&name_of(&at)) && !sure {
        return Ok(json!({"secret":true}));
    }
    let path = rel_of(root, &at);
    let before = if from.is_empty() { path.clone() } else { rel_of(root, &place(root, from)?) };
    let show = |spec: String| -> Option<Vec<u8>> {
        let o = run(root, &["cat-file", "blob", &spec], 30).ok()?;
        (o.ok && !o.cut).then_some(o.out)
    };
    let (old, new) = if staged {
        (show(format!("HEAD:{before}")), show(format!(":{path}")))
    } else {
        let now = match std::fs::metadata(&at) {
            Ok(m) if m.is_file() && m.len() > BIG => return Ok(json!({"big":true})),
            Ok(m) if m.is_file() => Some(std::fs::read(&at)?),
            _ => None,
        };
        (show(format!(":{path}")), now)
    };
    let (old, new) = (old.unwrap_or_default(), new.unwrap_or_default());
    if old.len() as u64 > BIG || new.len() as u64 > BIG {
        return Ok(json!({"big":true}));
    }
    Ok(match (decode(&old), decode(&new)) {
        (Some(a), Some(b)) => json!({"path":path,"old":a.0,"new":b.0}),
        _ => json!({"binary":true}),
    })
}

/// Back to what git has, for files git knows. What they held is copied to the data folder first.
fn discard(root: &Path, data: &Path, paths: Vec<String>) -> Result<Value> {
    for p in &paths {
        if root.join(p).is_dir() || !run(root, &["ls-files", "--error-unmatch", "--", p], 30)?.ok {
            bail!("{p} chưa có trong git. RSP chỉ bỏ thay đổi của file git đang theo dõi.");
        }
    }
    let all = data.join("desk-kept");
    tidy(&all);
    let kept = all.join(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis().to_string());
    for p in &paths {
        let at = root.join(p);
        if at.is_file() {
            let to = kept.join(p);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::copy(&at, &to).context("chưa giữ được bản cũ nên chưa bỏ thay đổi")?;
        }
    }
    git(root, &with(&["restore", "--worktree", "--"], &paths))?;
    Ok(json!({"ok":true,"kept":kept.display().to_string()}))
}

/// Copies older than a week go.
fn tidy(all: &Path) {
    for e in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > KEEP);
        if old && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn branches(root: &Path) -> Result<Value> {
    let out = git(root, &["for-each-ref", "--format=%(HEAD)%00%(refname)", "refs/heads", "refs/remotes", "refs/tags"])?;
    let (mut here, mut local, mut far, mut tags) = (String::new(), vec![], vec![], vec![]);
    for l in out.lines() {
        let Some((head, name)) = l.split_once('\0') else { continue };
        if let Some(b) = name.strip_prefix("refs/heads/") {
            if head == "*" {
                here = b.to_string();
            }
            local.push(b.to_string());
        } else if let Some(b) = name.strip_prefix("refs/remotes/").filter(|b| !b.ends_with("/HEAD")) {
            far.push(b.to_string());
        } else if let Some(t) = name.strip_prefix("refs/tags/")
            && tags.len() < 500
        {
                tags.push(t.to_string());
            }
    }
    Ok(json!({"current":here,"local":local,"remote":far,"tags":tags}))
}

fn branch_name(root: &Path, b: &str) -> Result<String> {
    let b = b.trim();
    if b.is_empty() || b.len() > 200 || b.starts_with('-') || !run(root, &["check-ref-format", "--branch", b], 30)?.ok {
        bail!("tên nhánh không hợp lệ");
    }
    Ok(b.to_string())
}

/// Branches the whole team builds on.
pub fn guarded(b: &str) -> bool {
    let b = b.to_lowercase();
    matches!(b.as_str(), "main" | "master" | "develop") || b.starts_with("release")
}

/// The current branch to its own name on the server, never forced and never onto a shared branch.
fn push(root: &Path) -> Result<Value> {
    let b = git(root, &["symbolic-ref", "--short", "-q", "HEAD"]).map(|x| x.trim().to_string()).unwrap_or_default();
    if b.is_empty() {
        bail!("Repo đang không ở nhánh nào nên chưa push được.");
    }
    let config = |k: String| git(root, &["config", "--get", &k]).map(|x| x.trim().to_string()).ok().filter(|x| !x.is_empty() && !x.starts_with('-'));
    let to = config(format!("branch.{b}.merge")).and_then(|m| m.strip_prefix("refs/heads/").map(str::to_string)).unwrap_or_else(|| b.clone());
    for x in [&b, &to] {
        if guarded(x) {
            bail!("{x} là nhánh chung, RSP không push thẳng lên đó. Bạn tạo nhánh riêng rồi push nhánh đó nhé.");
        }
    }
    let remote = config(format!("branch.{b}.remote")).unwrap_or_else(|| "origin".into());
    git_for(root, &["push", "--set-upstream", &remote, &format!("refs/heads/{b}:refs/heads/{to}")], 120)?;
    Ok(json!({"ok":true,"branch":b}))
}

/// The repositories with their branch and number of changes. Several are asked at once, a few at a time; with
/// `quick` none is asked, so the page has the names at once and the rest a moment later.
fn repos(list: &[Known], quick: bool) -> Value {
    let base = |k: &Known| json!({"name":k.name,"path":k.path.display().to_string(),"task":k.task});
    if quick {
        return json!(list.iter().map(base).collect::<Vec<_>>());
    }
    let got = each(list, 4, |k| {
        let mut e = base(k);
        if let Ok((branch, n)) = brief(&k.path) {
            e["branch"] = json!(branch);
            e["changed"] = json!(n);
        }
        e
    });
    json!(got.into_iter().zip(list).map(|(e, k)| e.unwrap_or_else(|| base(k))).collect::<Vec<_>>())
}

/// `f` over all items on at most `most` threads, in the order of the items. What panicked is None.
fn each<T: Sync, R: Send>(items: &[T], most: usize, f: impl Fn(&T) -> R + Sync) -> Vec<Option<R>> {
    let next = AtomicUsize::new(0);
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    std::thread::scope(|s| {
        let (next, f) = (&next, &f);
        let hands: Vec<_> = (0..most.min(items.len()))
            .map(|_| {
                s.spawn(move || {
                    let mut got = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(x) = items.get(i) else { break };
                        got.push((i, f(x)));
                    }
                    got
                })
            })
            .collect();
        for h in hands {
            for (i, r) in h.join().unwrap_or_default() {
                if let Some(slot) = out.get_mut(i) {
                    *slot = Some(r);
                }
            }
        }
    });
    out
}

/// Branch and number of changed files, for the list of repositories: a short git status.
fn brief(root: &Path) -> Result<(String, usize)> {
    let o = run(root, &["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=normal"], 10)?;
    if !o.ok {
        bail!("{}", words(&o));
    }
    let out = String::from_utf8_lossy(&o.out);
    let (mut branch, mut n) = (String::new(), 0);
    let mut all = out.split('\0');
    while let Some(r) = all.next() {
        if let Some(h) = r.strip_prefix("# branch.head ") {
            branch = h.to_string();
        } else if r.starts_with("2 ") {
            n += 1;
            all.next();
        } else if ["1 ", "u ", "? "].iter().any(|p| r.starts_with(p)) {
            n += 1;
        }
    }
    Ok((branch, n))
}

/// A commit as the page names it: hex only, so it can never be read as an option.
fn hash_of(h: &str) -> Result<&str> {
    let h = h.trim();
    if (7..=40).contains(&h.len()) && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(h)
    } else {
        bail!("mã commit không hợp lệ")
    }
}

/// A branch, tag or commit as the full hash of a commit that is there.
pub(crate) fn commit_of(root: &Path, name: &str) -> Result<String> {
    let n = name.trim();
    let odd = |c: char| c.is_whitespace() || c.is_control() || matches!(c, ':' | '~' | '^' | '?' | '*' | '[' | '\\');
    if n.is_empty() || n.len() > 200 || n.starts_with('-') || n.contains("..") || n.contains("@{") || n.chars().any(odd) {
        bail!("tên nhánh hay commit không hợp lệ");
    }
    let o = run(root, &["rev-parse", "--verify", "-q", &format!("{n}^{{commit}}")], 30)?;
    let h = String::from_utf8_lossy(&o.out).trim().to_string();
    if !o.ok || h.len() != 40 || hash_of(&h).is_err() {
        bail!("không thấy nhánh hay commit {n}");
    }
    Ok(h)
}

/// What %D says with --decorate=full: "HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1".
fn refs(d: &str) -> Vec<Value> {
    let mut out = vec![];
    for r in d.split(", ").map(str::trim).filter(|r| !r.is_empty()) {
        let (head, r) = match r.strip_prefix("HEAD -> ") {
            Some(x) => (true, x),
            None => (false, r),
        };
        if r == "HEAD" {
            out.push(json!({"name":"HEAD","kind":"head","head":true}));
            continue;
        }
        let (kind, name) = if let Some(t) = r.strip_prefix("tag: refs/tags/") {
            ("tag", t)
        } else if let Some(b) = r.strip_prefix("refs/heads/") {
            ("branch", b)
        } else if let Some(b) = r.strip_prefix("refs/remotes/").filter(|b| !b.ends_with("/HEAD")) {
            ("remote", b)
        } else {
            continue;
        };
        out.push(json!({"name":name,"kind":kind,"head":head}));
    }
    out
}

/// Commits newest first, `n` of them after the first `from`. Without filters in topological order, for the graph.
fn log(root: &Path, v: &Value) -> Result<Value> {
    let n = v["n"].as_u64().unwrap_or(100).clamp(1, 500);
    let from = v["from"].as_u64().unwrap_or(0).min(10_000_000);
    let text = |k: &str| -> Result<String> {
        let t = v[k].as_str().unwrap_or("").trim().to_string();
        if t.chars().count() > 200 || t.contains('\0') {
            bail!("từ cần tìm không hợp lệ");
        }
        Ok(t)
    };
    let (q, author, branch, path) = (text("q")?, text("author")?, text("branch")?, text("path")?);
    let mut args: Vec<String> = ["log", "-z", "--no-color", "--no-show-signature", "--decorate=full", FORMAT].into_iter().map(String::from).collect();
    args.push(format!("--max-count={}", n + 1));
    args.push(format!("--skip={from}"));
    if q.is_empty() && author.is_empty() && path.is_empty() {
        args.push("--topo-order".into());
    }
    if !q.is_empty() || !author.is_empty() {
        args.extend(["--regexp-ignore-case", "--fixed-strings"].map(String::from));
    }
    if !q.is_empty() {
        args.push(format!("--grep={q}"));
    }
    if !author.is_empty() {
        args.push(format!("--author={author}"));
    }
    let born = run(root, &["rev-parse", "--verify", "-q", "HEAD"], 30)?.ok;
    if v["all"] == true {
        args.extend(["--branches", "--remotes", "--tags"].map(String::from));
        if born {
            args.push("HEAD".into());
        }
    } else if !branch.is_empty() {
        args.push(commit_of(root, &branch)?);
    } else if born {
        args.push("HEAD".into());
    } else {
        // No commit yet.
        return Ok(json!({"items":[],"more":false,"from":from}));
    }
    args.push("--".into());
    if !path.is_empty() {
        let at = place(root, &path)?;
        if v["follow"] == true && !at.is_dir() {
            args.insert(1, "--follow".into());
        }
        args.push(rel_of(root, &at));
    }
    let out = git(root, &args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let mut items = vec![];
    for r in out.split('\0') {
        let f: Vec<&str> = r.trim_start_matches('\n').splitn(7, '\x1f').collect();
        if f.len() < 7 || hash_of(f[0]).is_err() {
            continue;
        }
        let parents: Vec<&str> = f[1].split(' ').filter(|p| !p.is_empty()).collect();
        items.push(json!({"hash":f[0],"parents":parents,"author":f[2],"email":f[3],"time":f[4].parse::<i64>().unwrap_or(0),"refs":refs(f[5]),"subject":f[6]}));
    }
    let more = items.len() as u64 > n;
    items.truncate(n as usize);
    Ok(json!({"items":items,"more":more,"from":from}))
}

/// Files that differ from `base` to `to`, with status and lines added and removed. Without a base: the first commit.
fn files_between(root: &Path, base: Option<&str>, to: &str) -> Result<(Vec<Value>, bool)> {
    let ask = |how: &str| {
        let mut a = vec!["diff-tree", "-r", "-z", "-M", "--no-commit-id", "--no-color", "--no-ext-diff", how];
        match base {
            Some(b) => a.extend([b, to]),
            None => a.extend(["--root", to]),
        }
        git(root, &a)
    };
    let (nums, names) = (ask("--numstat")?, ask("--name-status")?);
    let mut counts: HashMap<&str, (Option<u64>, Option<u64>)> = HashMap::new();
    let mut it = nums.split('\0');
    while let Some(rec) = it.next() {
        let mut p = rec.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (p.next(), p.next(), p.next()) else { continue };
        // A rename has both names in records of their own.
        let path = if path.is_empty() {
            it.next();
            it.next().unwrap_or("")
        } else {
            path
        };
        counts.insert(path, (a.parse().ok(), d.parse().ok()));
    }
    let mut files = vec![];
    let mut it = names.split('\0').filter(|x| !x.is_empty());
    while let Some(st) = it.next() {
        let letter = st.get(..1).unwrap_or("M");
        let from = if matches!(letter, "R" | "C") { it.next().unwrap_or("") } else { "" };
        let Some(path) = it.next() else { break };
        if files.len() == FILES {
            return Ok((files, true));
        }
        let (add, del) = counts.get(path).copied().unwrap_or((None, None));
        let mut e = json!({"path":path,"status":letter,"add":add,"del":del,"binary":add.is_none() && del.is_none()});
        if !from.is_empty() {
            e["from"] = json!(from);
        }
        files.push(e);
    }
    Ok((files, false))
}

/// One commit: its words, who and when, and its files against its first parent.
fn commit_show(root: &Path, h: &str) -> Result<Value> {
    let full = commit_of(root, hash_of(h)?)?;
    let out = git(root, &["show", "-s", "-z", "--no-color", "--no-show-signature", "--decorate=full", "--format=%H%x00%P%x00%aN%x00%aE%x00%at%x00%cN%x00%ct%x00%D%x00%B", &full])?;
    let f: Vec<&str> = out.splitn(9, '\0').collect();
    if f.len() < 9 {
        bail!("git trả lời lạ");
    }
    let parents: Vec<&str> = f[1].split(' ').filter(|p| !p.is_empty()).collect();
    let (files, cut) = files_between(root, parents.first().copied(), &full)?;
    Ok(json!({
        "hash":full,"parents":parents,"author":f[2],"email":f[3],"time":f[4].parse::<i64>().unwrap_or(0),
        "committer":f[5],"ctime":f[6].parse::<i64>().unwrap_or(0),"refs":refs(f[7]),"message":f[8].trim_end_matches('\0').trim_end(),
        "files":files,"cut":cut,
    }))
}

enum Blob {
    Gone,
    Big,
    Bytes(Vec<u8>),
}

/// What git holds at "<commit>:<path>".
fn blob(root: &Path, spec: &str) -> Result<Blob> {
    let s = run(root, &["cat-file", "-s", spec], 30)?;
    if !s.ok {
        return Ok(Blob::Gone);
    }
    if String::from_utf8_lossy(&s.out).trim().parse::<u64>().unwrap_or(u64::MAX) > BIG {
        return Ok(Blob::Big);
    }
    let o = run(root, &["cat-file", "blob", spec], 30)?;
    Ok(if o.ok && !o.cut { Blob::Bytes(o.out) } else { Blob::Gone })
}

fn text_of(b: Blob) -> std::result::Result<String, Value> {
    match b {
        Blob::Gone => Ok(String::new()),
        Blob::Big => Err(json!({"big":true})),
        Blob::Bytes(b) => decode(&b).map(|t| t.0).ok_or_else(|| json!({"binary":true})),
    }
}

/// A file as it was in `rev` and in `base`, or in the first parent of `rev` when no base is named.
fn rev_diff(root: &Path, rel: &str, from: &str, rev: &str, base: &str, sure: bool) -> Result<Value> {
    let at = place(root, rel)?;
    if secret(&name_of(&at)) && !sure {
        return Ok(json!({"secret":true}));
    }
    let path = rel_of(root, &at);
    let before = if from.is_empty() { path.clone() } else { rel_of(root, &place(root, from)?) };
    let new = commit_of(root, hash_of(rev)?)?;
    let old = if base.is_empty() {
        let o = run(root, &["rev-parse", "--verify", "-q", &format!("{new}^1")], 30)?;
        o.ok.then(|| String::from_utf8_lossy(&o.out).trim().to_string()).filter(|h| hash_of(h).is_ok())
    } else {
        Some(commit_of(root, hash_of(base)?)?)
    };
    let a = match &old {
        Some(o) => blob(root, &format!("{o}:{before}"))?,
        None => Blob::Gone,
    };
    let b = blob(root, &format!("{new}:{path}"))?;
    let (a, b) = match (text_of(a), text_of(b)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return Ok(e),
    };
    Ok(json!({"path":path,"old":a,"new":b,"rev":new,"base":old}))
}

/// A file as it was in one commit.
fn file_at(root: &Path, h: &str, rel: &str, sure: bool) -> Result<Value> {
    let at = place(root, rel)?;
    if secret(&name_of(&at)) && !sure {
        return Ok(json!({"secret":true}));
    }
    let path = rel_of(root, &at);
    let full = commit_of(root, hash_of(h)?)?;
    Ok(match blob(root, &format!("{full}:{path}"))? {
        Blob::Gone => json!({"gone":true}),
        Blob::Big => json!({"big":true}),
        Blob::Bytes(b) => match decode(&b) {
            Some((t, _, _)) => json!({"text":t,"path":path,"hash":full}),
            None => json!({"binary":true}),
        },
    })
}

/// Two branches or commits, file by file.
fn compare(root: &Path, a: &str, b: &str) -> Result<Value> {
    let (x, y) = (commit_of(root, a)?, commit_of(root, b)?);
    let (files, cut) = files_between(root, Some(&x), &y)?;
    Ok(json!({"a":x,"b":y,"files":files,"cut":cut}))
}


/// Who wrote each line: ranges [first line, count, hash] and what is known of each commit. With `stash`, the text
/// the editor holds now (not yet saved) is what is annotated, so the lines match what the owner sees.
fn blame(root: &Path, data: &Path, rel: &str, rev: &str, stash: Option<&str>, sure: bool) -> Result<Value> {
    let at = place(root, rel)?;
    if secret(&name_of(&at)) && !sure {
        return Ok(json!({"secret":true}));
    }
    let path = rel_of(root, &at);
    if std::fs::metadata(&at).is_ok_and(|m| m.len() > BIG) || stash.is_some_and(|t| t.len() as u64 > BIG) {
        return Ok(json!({"big":true}));
    }
    let rev = if rev.is_empty() { None } else { Some(commit_of(root, hash_of(rev)?)?) };
    let mut args: Vec<String> = vec!["blame".into(), "--incremental".into()];
    let mut tmp = None;
    if let Some(t) = stash {
        let dir = data.join("desk-blame");
        std::fs::create_dir_all(&dir)?;
        let n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let f = dir.join(format!("{}-{n}.txt", std::process::id()));
        std::fs::write(&f, t)?;
        args.extend(["--contents".into(), f.display().to_string()]);
        tmp = Some(f);
    }
    args.extend(rev);
    args.extend(["--".into(), path.clone()]);
    let o = run(root, &args.iter().map(String::as_str).collect::<Vec<_>>(), 30);
    if let Some(f) = &tmp {
        let _ = std::fs::remove_file(f);
    }
    let o = o?;
    // Not in git yet, or no commit at all.
    if !o.ok {
        return Ok(json!({"none":true}));
    }
    if o.cut {
        return Ok(json!({"big":true}));
    }
    let text = String::from_utf8_lossy(&o.out);
    let mut commits = serde_json::Map::new();
    let mut lines = vec![];
    let mut cur = String::new();
    for l in text.lines() {
        let p: Vec<&str> = l.split(' ').collect();
        if p.len() == 4 && p[0].len() == 40 && hash_of(p[0]).is_ok() {
            cur = p[0].to_string();
            lines.push(json!([p[2].parse::<u64>().unwrap_or(0), p[3].parse::<u64>().unwrap_or(0), p[0]]));
            commits.entry(cur.clone()).or_insert_with(|| json!({"author":"","time":0,"summary":""}));
            continue;
        }
        let Some(c) = commits.get_mut(&cur) else { continue };
        if let Some(x) = l.strip_prefix("author ") {
            c["author"] = json!(x);
        } else if let Some(x) = l.strip_prefix("author-time ") {
            c["time"] = json!(x.parse::<i64>().unwrap_or(0));
        } else if let Some(x) = l.strip_prefix("summary ") {
            c["summary"] = json!(x);
        } else if let Some((h, f)) = l.strip_prefix("previous ").and_then(|x| x.split_once(' ')) {
            c["prev"] = json!(h);
            c["from"] = json!(f);
        } else if let Some(x) = l.strip_prefix("filename ") {
            c["path"] = json!(x);
        }
    }
    Ok(json!({"path":path,"lines":lines,"commits":commits}))
}

/// A file for the viewer, a piece at a time from `from`. Files that may hold passwords or keys are not given.
fn bytes(root: &Path, rel: &str, from: u64) -> Result<Value> {
    let at = place(root, rel)?;
    let path = rel_of(root, &at);
    if crate::claude::hidden(Path::new(&format!("/{path}"))) || secret(&name_of(&at)) {
        bail!("File này có thể chứa mật khẩu hay khoá nên RSP không mở để xem");
    }
    let meta = std::fs::metadata(&at).context("không có file này")?;
    if !meta.is_file() {
        bail!("đây không phải file");
    }
    let size = meta.len();
    if size > VIEW_MOST {
        bail!("File lớn hơn 40 MB nên không xem ở đây");
    }
    if from > size {
        bail!("vị trí đọc không hợp lệ");
    }
    let mut f = std::fs::File::open(&at).context("không mở được file")?;
    f.seek(SeekFrom::Start(from))?;
    let mut b = vec![];
    f.take(PIECE.min(size - from)).read_to_end(&mut b)?;
    let more = from + (b.len() as u64) < size;
    Ok(json!({"name":name_of(&at),"size":size,"at":from,"data":STANDARD.encode(b),"more":more}))
}
