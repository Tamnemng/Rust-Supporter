//! One file is all another computer needs: opened from anywhere, it puts itself and its parts in place, and later
//! versions replace the earlier one the same way.
use crate::sys::{self, Result, hidden, home};
use std::{fs, io::Read, path::{Path, PathBuf}, process::Stdio, time::{Duration, Instant}};

const PARTS: [(&str, &[u8]); 2] = [
    ("deskdive-assistant.exe", include_bytes!(concat!(env!("OUT_DIR"), "/deskdive-assistant.exe.z"))),
    ("deskdive.exe", include_bytes!(concat!(env!("OUT_DIR"), "/deskdive.exe.z"))),
];
const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const GONE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RSP";
const TOAST: &str = r"HKCU\Software\Classes\AppUserModelId\RSP";
/// The entry of the assistant itself, which it had before there was this app.
const ASSISTANT: &str = "DeskDiveAssistant";

/// Where the programs live. `RSP_HOME` puts them elsewhere, for tests.
pub fn place() -> PathBuf {
    std::env::var_os("RSP_HOME").map_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\RSP"), PathBuf::from)
}

/// A test elsewhere leaves the registry and the desktop of this computer alone.
fn trial() -> bool {
    std::env::var_os("RSP_HOME").is_some()
}

pub fn assistant() -> PathBuf {
    place().join(PARTS[0].0)
}

pub fn packed() -> bool {
    PARTS.iter().all(|p| p.1.len() > 1000)
}

pub fn placed() -> bool {
    let here = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    here.is_some() && here == place().join("rsp.exe").canonicalize().ok()
}

fn unpack(z: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    flate2::read::DeflateDecoder::new(z).read_to_end(&mut out)?;
    Ok(out)
}

/// A program that runs cannot be written over, but it can be renamed. The earlier one stays until the new one is known
/// to work.
fn put(to: &Path, bytes: &[u8]) -> Result<()> {
    let (new, old) = (to.with_extension("new"), to.with_extension("old"));
    fs::write(&new, bytes)?;
    if to.exists() {
        if old.exists() && fs::remove_file(&old).is_err() {
            fs::rename(&old, to.with_extension(format!("{}.old", sys::stamp())))?;
        }
        fs::rename(to, &old)?;
    }
    fs::rename(&new, to)?;
    Ok(())
}

fn back(dir: &Path) {
    for name in ["rsp.exe", PARTS[0].0, PARTS[1].0] {
        let (now, old) = (dir.join(name), dir.join(name).with_extension("old"));
        if old.exists() {
            let _ = fs::rename(&now, now.with_extension(format!("{}.old", sys::stamp())));
            let _ = fs::rename(&old, &now);
        }
    }
}

/// Removes what earlier versions left behind, as far as nothing uses it any more.
pub fn tidy() {
    for f in fs::read_dir(place()).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "old" || e == "new") {
            let _ = fs::remove_file(f.path());
        }
    }
    let _ = fs::remove_dir_all(home().join("update"));
}

/// Copies this program and its parts into `dir`.
pub fn files(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let me = fs::read(std::env::current_exe()?)?;
    for (name, z) in PARTS {
        put(&dir.join(name), &unpack(z)?)?;
    }
    put(&dir.join("rsp.exe"), &me)
}

/// The assistant that ran before, from wherever it was started. It is asked to stop, and given time for it.
fn stop() -> Result<()> {
    if !running() {
        return Ok(());
    }
    fs::write(home().join("stop"), "")?;
    let from = Instant::now();
    while running() {
        if from.elapsed() > Duration::from_secs(40) {
            return Err("Trợ lý bản cũ chưa chịu dừng. Bạn khởi động lại máy rồi mở lại file này nhé.".into());
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Ok(())
}

/// The assistant holds this file for as long as it lives.
pub fn running() -> bool {
    fs::File::options().write(true).open(home().join("lock")).is_ok_and(|f| f.try_lock().is_err())
}

/// A config that lay beside the assistant before it had a fixed place.
fn adopt() {
    let to = home().join("config.toml");
    if to.exists() || trial() {
        return;
    }
    let said = hidden("reg").args(["query", RUN, "/v", ASSISTANT]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let Some(exe) = said.split('"').nth(1).map(PathBuf::from) else { return };
    if let Some(old) = exe.ancestors().skip(1).take(3).map(|d| d.join("config.toml")).find(|p| p.is_file()) {
        let _ = fs::copy(old, to);
    }
}

fn reg(args: &[&str]) {
    if trial() {
        return;
    }
    let _ = hidden("reg").args(args).output();
}

fn set(key: &str, name: &str, value: &str) {
    reg(&["add", key, "/v", name, "/t", "REG_SZ", "/f", "/d", value]);
}

pub fn at_login() -> bool {
    hidden("reg").args(["query", RUN, "/v", "RSP"]).output().is_ok_and(|o| o.status.success())
}

/// The window waits beside the clock after signing in to Windows, and starts the assistant.
pub fn set_login(on: bool) {
    if on { set(RUN, "RSP", &format!("\"{}\" --quiet", place().join("rsp.exe").display())) } else { reg(&["delete", RUN, "/v", "RSP", "/f"]) }
}

fn enter(dir: &Path, first: bool) {
    let exe = dir.join("rsp.exe");
    let _ = fs::write(dir.join("icon.png"), include_bytes!("../icon.png"));
    set(TOAST, "DisplayName", "RSP");
    set(TOAST, "IconUri", &dir.join("icon.png").display().to_string());
    let e = exe.display().to_string();
    for (k, v) in [("DisplayName", "RSP"), ("DisplayVersion", env!("CARGO_PKG_VERSION")), ("Publisher", "Rust-Supporter"), ("DisplayIcon", e.as_str()), ("InstallLocation", &dir.display().to_string()), ("UninstallString", &format!("\"{e}\" --uninstall"))] {
        set(GONE, k, v);
    }
    reg(&["delete", RUN, "/v", ASSISTANT, "/f"]);
    if first {
        set_login(true);
    }
    if trial() {
        return;
    }
    // The paths go in through the environment, so nothing in them can be read as a command.
    let places = if first { "'Desktop','Programs'" } else { "'Programs'" };
    let _ = hidden("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &format!(
        "$w=New-Object -ComObject WScript.Shell; foreach($p in {places}){{$s=$w.CreateShortcut((Join-Path ([Environment]::GetFolderPath($p)) 'RSP.lnk'));$s.TargetPath=$env:RSP_EXE;$s.Description='RSP';$s.Save()}}")])
        .env("RSP_EXE", &exe).output();
}

fn version(v: &str) -> Vec<u32> {
    v.trim().split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

/// This version or a later one is in place already, so an old download that is opened again changes nothing.
pub fn settled() -> bool {
    let there = fs::read_to_string(place().join("version.txt")).unwrap_or_default();
    place().join("rsp.exe").is_file() && assistant().is_file() && !there.is_empty() && version(&there) >= version(env!("CARGO_PKG_VERSION"))
}

/// Puts this version in place and opens it. Without a working assistant afterwards the earlier version comes back.
/// `now`: also when that cuts off work.
pub fn run(now: bool) -> Result<()> {
    let dir = place();
    let first = !dir.join("rsp.exe").exists();
    fs::create_dir_all(home())?;
    sys::close_others();
    adopt();
    let undo = |why: String| -> Result<()> {
        if !first {
            back(&dir);
            open(&dir)?;
        }
        Err(why.into())
    };
    if let Err(e) = files(&dir) {
        return undo(format!("Chưa cài được: {e}"));
    }
    if !now && running() && busy() && !sys::yes("Trợ lý đang làm dở việc. Dừng nó để cài luôn bây giờ?\n\nChọn Không thì chưa đổi gì, lúc nào rảnh bạn mở lại file này.") {
        return if first { Ok(()) } else { back(&dir); open(&dir) };
    }
    if let Err(e) = stop() {
        return undo(e.to_string());
    }
    enter(&dir, first);
    // Before the first questions are answered there is nothing to start, and a computer that controls another one
    // never starts its own.
    if home().join("config.toml").exists() && !sys::remote() && !start() && !first {
        back(&dir);
        start();
        open(&dir)?;
        return Err("Bản mới không chạy được nên tôi đã đưa bản cũ trở lại.".into());
    }
    fs::write(dir.join("version.txt"), env!("CARGO_PKG_VERSION"))?;
    open(&dir)
}

pub fn open(dir: &Path) -> Result<()> {
    std::process::Command::new(dir.join("rsp.exe")).spawn()?;
    Ok(())
}

/// Work is going on that a restart would cut off.
pub fn busy() -> bool {
    sys::ask(&["busy"], None).is_ok_and(|x| x == "busy")
}

/// Starts the assistant and waits until it answers.
pub fn start() -> bool {
    let _ = fs::remove_file(home().join("stop"));
    // Not `output`: the assistant in the background would hold on to the pipe, and this would wait for ever.
    let _ = hidden(assistant()).arg("start").stdout(Stdio::null()).stderr(Stdio::null()).status();
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(45) {
        if running() && sys::link().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// What the owner wrote and learned stays; only the programs go.
pub fn remove() -> Result<()> {
    if !sys::yes("Gỡ RSP khỏi máy này?\n\nTrợ lý sẽ dừng. Dữ liệu và trí nhớ vẫn giữ trong thư mục deskdive-assistant, cài lại là dùng tiếp.") {
        return Ok(());
    }
    sys::close_others();
    stop()?;
    for name in ["RSP", ASSISTANT] {
        reg(&["delete", RUN, "/v", name, "/f"]);
    }
    for key in [GONE, TOAST] {
        reg(&["delete", key, "/f"]);
    }
    let _ = hidden("powershell").args(["-NoProfile", "-NonInteractive", "-Command", "foreach($p in 'Desktop','Programs'){Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath($p)) 'RSP.lnk') -ErrorAction SilentlyContinue}"]).output();
    // This very file can only go once it has ended. Only what was put there by name is deleted.
    let _ = hidden("powershell").args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep 3; foreach($f in 'rsp.exe','deskdive-assistant.exe','deskdive.exe','icon.png','version.txt','*.old','*.new'){Remove-Item -Path (Join-Path $env:RSP_DIR $f) -Force -ErrorAction SilentlyContinue}; Remove-Item -LiteralPath $env:RSP_DIR -ErrorAction SilentlyContinue -Confirm:$false"])
        .env("RSP_DIR", place()).spawn();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_replaced_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("rsp-test-{}", sys::stamp()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("rsp.exe");
        for v in ["1", "2", "3"] {
            put(&exe, v.as_bytes()).unwrap();
        }
        assert_eq!((fs::read(&exe).unwrap(), fs::read(exe.with_extension("old")).unwrap()), (b"3".to_vec(), b"2".to_vec()));
        back(&dir);
        assert_eq!(fs::read(&exe).unwrap(), b"2");
        fs::remove_dir_all(dir).unwrap();
    }
}
