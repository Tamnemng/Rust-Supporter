//! assistant.log: when something happened and what kind of thing it was. Never message texts or keys.
use anyhow::{Result, anyhow};
use futures::FutureExt;
use std::{fs::File, io::Write, panic::AssertUnwindSafe, path::PathBuf, sync::OnceLock};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX: u64 = 1_000_000;
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// From here on lines go to this file instead of the window.
pub fn to_file(path: PathBuf) {
    let _ = FILE.set(path);
}

pub fn note(text: impl std::fmt::Display) {
    let t = unsafe { GetLocalTime() };
    let line = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} {text}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    match FILE.get() {
        Some(path) => append(path, &line, MAX),
        None => eprintln!("{line}"),
    }
}

/// Two files of at most `max` bytes: the current one and the one before it.
pub fn append(path: &std::path::Path, line: &str, max: u64) {
    if path.metadata().is_ok_and(|m| m.len() > max) {
        let _ = std::fs::rename(path, path.with_extension("old.log"));
    }
    if let Ok(mut f) = File::options().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// An error without its details, which can quote a message or what Claude said.
pub fn brief(e: &anyhow::Error) -> String {
    let text = e.to_string();
    text.split([':', '(', '"', '\n']).next().unwrap_or("").trim().chars().take(100).collect()
}

/// A panic message can quote the text it failed on, so only its place is written down.
pub fn watch_panics() {
    std::panic::set_hook(Box::new(|p| note(format!("lỗi bất ngờ tại {}", p.location().map_or("?".into(), ToString::to_string)))));
}

/// Turns a panic into an ordinary error.
pub async fn caught<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    AssertUnwindSafe(work).catch_unwind().await.unwrap_or_else(|_| Err(anyhow!("chương trình gặp lỗi bất ngờ")))
}
