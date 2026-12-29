//! Small things asked of Windows and of the assistant.
use std::{ffi::OsStr, io::Write, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio}, time::{SystemTime, UNIX_EPOCH}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::{Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS}, Threading::{CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForSingleObject}},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::{MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW, IDYES, SW_SHOWNORMAL}},
    },
    core::{HSTRING, PCWSTR, w},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The assistant's own folder, which it had before there was this app.
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("deskdive-assistant")
}

pub fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis())
}

/// A command without a black window.
pub fn hidden(exe: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(0x0800_0000).stdin(Stdio::null());
    c
}

/// What the assistant says to a question of this app. The error is its own words.
pub fn ask(args: &[&str], input: Option<&str>) -> Result<String> {
    let mut c = hidden(crate::install::assistant());
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c.spawn()?;
    if let (Some(text), Some(mut to)) = (input, child.stdin.take()) {
        to.write_all(text.as_bytes())?;
    }
    let o = child.wait_with_output()?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or("").trim_start_matches("Error: ").to_string();
        return Err(e.into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The page on this computer, with its key. Kept in memory only.
pub fn link() -> Option<String> {
    ask(&["web", "link"], None).ok().filter(|l| l.starts_with("http://127.0.0.1:"))
}

pub fn program(name: &str) -> bool {
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut more, mut found) = (Process32FirstW(all, &mut p).is_ok(), false);
        while more && !found {
            found = String::from_utf16_lossy(&p.szExeFile).trim_end_matches('\0').eq_ignore_ascii_case(name);
            more = Process32NextW(all, &mut p).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}

/// Opens a link in the owner's browser. Only the kinds that belong there.
pub fn browse(url: &str) {
    let l = url.to_lowercase();
    if ["https://", "http://", "mailto:", "tel:", "ms-settings:"].iter().any(|k| l.starts_with(k)) {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    }
}

fn say(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("RSP"), style) == IDYES }
}

pub fn tell(text: &str) {
    say(text, MB_ICONINFORMATION);
}

pub fn yes(text: &str) -> bool {
    say(text, MB_ICONQUESTION | MB_YESNO)
}

struct Bell(HANDLE);
unsafe impl Send for Bell {}

fn bell(name: PCWSTR) -> Option<(Bell, bool)> {
    unsafe {
        let h = CreateEventW(None, true, false, name).ok()?;
        Some((Bell(h), GetLastError() == ERROR_ALREADY_EXISTS))
    }
}

const SHOW: PCWSTR = w!("Local\\RSP-show");
const QUIT: PCWSTR = w!("Local\\RSP-quit");

/// False when the app is open already. That one comes to the front then.
pub fn only_one(show: impl Fn() + Send + 'static, quit: impl Fn() + Send + 'static) -> bool {
    let Some((b, old)) = bell(SHOW) else { return true };
    if old {
        unsafe { let _ = SetEvent(b.0); let _ = CloseHandle(b.0); }
        return false;
    }
    let listen = |b: Bell, f: Box<dyn Fn() + Send>| { std::thread::spawn(move || { let b = b; loop { unsafe { WaitForSingleObject(b.0, INFINITE); let _ = ResetEvent(b.0); } f(); } }); };
    listen(b, Box::new(show));
    if let Some((q, _)) = bell(QUIT) {
        listen(q, Box::new(quit));
    }
    true
}

/// Asks an open window to end, and waits for it.
pub fn close_others() {
    for _ in 0..50 {
        let Some((b, old)) = bell(QUIT) else { return };
        if old {
            unsafe { let _ = SetEvent(b.0); }
        }
        unsafe { let _ = CloseHandle(b.0); }
        if !old {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
