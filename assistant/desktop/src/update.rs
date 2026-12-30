//! New versions. GitHub builds one from every push, and this looks there now and then. Nothing is taken over without the
//! owner's click, and nothing that differs from what GitHub says it built.
use crate::sys::{Result, home};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::PathBuf, time::Duration};

const RELEASES: &str = "https://api.github.com/repos/Tamnemng/Rust-Supporter/releases?per_page=20";
const FROM: &str = "https://github.com/Tamnemng/Rust-Supporter/releases/download/";
const MOST: u64 = 200 << 20;
/// How many releases are read, and how much of each one's text.
pub const COUNT: usize = 20;
pub const BODY: usize = 20 * 1024;

/// What a version brought, as its release says.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub version: String,
    pub date: String,
    pub text: String,
}

impl Note {
    pub fn json(&self) -> Value {
        json!({"version":self.version,"date":self.date,"text":self.text})
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub version: String,
    url: String,
    sum: String,
    /// Every version after this one, the newest first.
    pub notes: Vec<Note>,
}

impl New {
    pub fn json(&self) -> Value {
        json!({"version":self.version,"notes":self.notes.iter().map(Note::json).collect::<Vec<_>>()})
    }
}

pub fn numbers(v: &str) -> Option<[u32; 3]> {
    let all: Vec<u32> = v.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    all.try_into().ok()
}

fn get(url: &str, limit: u64, wait: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(wait))).https_only(true).build().into();
    let mut out = vec![];
    agent.get(url).header("user-agent", "RSP").call()?.body_mut().with_config().limit(limit).reader().read_to_end(&mut out)?;
    Ok(out)
}

/// The newer version in one release of GitHub's answer, if it has everything it needs.
pub fn newer(v: &Value, now: &str) -> Option<New> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if v["draft"] == true || v["prerelease"] == true || numbers(&version)? <= numbers(now)? {
        return None;
    }
    let file = v["assets"].as_array()?.iter().find(|a| a["name"] == "rsp.exe")?;
    let url = file["browser_download_url"].as_str().filter(|u| u.starts_with(FROM))?;
    let sum = file["digest"].as_str()?.strip_prefix("sha256:").filter(|s| s.len() == 64)?;
    Some(New { version, url: url.into(), sum: sum.to_lowercase(), notes: vec![] })
}

/// At most `most` bytes of a text, cut where a letter ends.
pub fn cut(s: &str, most: usize) -> &str {
    if s.len() <= most {
        return s;
    }
    let mut end = most;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// What the owner reads of a release: its changelog part, without the line about downloading.
fn clean(body: &str) -> String {
    let body = cut(body, BODY).replace("\r\n", "\n").replace(['\0', '\r'], "");
    let lines: Vec<&str> = body.lines().collect();
    let from = lines.iter().position(|l| l.starts_with("### ")).unwrap_or_else(|| usize::from(lines.first().is_some_and(|l| l.starts_with("Tải `rsp.exe`"))));
    lines[from..].join("\n").trim().to_string()
}

/// The versions of GitHub's answer, the newest first.
pub fn list(all: &Value) -> Vec<Note> {
    let mut out: Vec<Note> = all.as_array().into_iter().flatten().take(COUNT)
        .filter(|v| v["draft"] != true && v["prerelease"] != true)
        .filter_map(|v| {
            let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
            numbers(&version)?;
            let date = v["published_at"].as_str().or(v["created_at"].as_str()).unwrap_or("").chars().take(10).collect();
            Some(Note { version, date, text: clean(v["body"].as_str().unwrap_or("")) })
        })
        .collect();
    out.sort_by(|a, b| numbers(&b.version).cmp(&numbers(&a.version)));
    out
}

/// The notes of the versions after `after` up to `upto`, both given as numbers.
pub fn between(notes: &[Note], after: &str, upto: &str) -> Vec<Note> {
    let (Some(a), Some(u)) = (numbers(after), numbers(upto)) else { return vec![] };
    notes.iter().filter(|n| numbers(&n.version).is_some_and(|v| v > a && v <= u)).cloned().collect()
}

/// The newest version that can be taken, with the notes of everything after `now`.
pub fn newest(all: &Value, now: &str) -> Option<New> {
    let mut new = all.as_array()?.iter().take(COUNT).filter_map(|v| newer(v, now)).max_by_key(|n| numbers(&n.version))?;
    new.notes = between(&list(all), now, &new.version);
    Some(new)
}

/// GitHub's answer about the last releases.
pub fn releases() -> Option<Value> {
    serde_json::from_slice(&get(RELEASES, 8 << 20, 30).ok()?).ok()
}

/// The version that can be taken, if any, and the notes of all versions there are.
pub fn look() -> Option<(Option<New>, Vec<Note>)> {
    let all = releases()?;
    Some((newest(&all, env!("CARGO_PKG_VERSION")), list(&all)))
}

/// The first part of a changelog: its heading and what is under it, or nothing when it says nothing.
#[cfg(test)]
pub fn top(changelog: &str) -> Option<(String, String)> {
    let all = changelog.replace("\r\n", "\n");
    let part = match all.strip_prefix("## ") {
        Some(p) => p,
        None => all.split_once("\n## ")?.1,
    };
    let part = part.split("\n## ").next().unwrap_or("");
    let (head, body) = part.split_once('\n').unwrap_or((part, ""));
    let body = body.trim();
    body.lines().any(|l| l.trim_start().starts_with("- ")).then(|| (head.trim().to_string(), body.to_string()))
}

/// The new things a note names, in its order.
pub fn things(text: &str) -> Vec<String> {
    let mut on = false;
    let mut out = vec![];
    for l in text.lines() {
        if let Some(h) = l.strip_prefix("### ") {
            on = h.trim() == "Mới";
        } else if on && let Some(x) = l.trim_start().strip_prefix("- ") {
            out.push(x.trim().to_string());
        }
    }
    out
}

/// Downloads the new version and returns where it lies.
pub fn fetch(new: &New) -> Result<PathBuf> {
    let bytes = get(&new.url, MOST, 900)?;
    let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if sum != new.sum {
        return Err("file tải về không khớp với bản trên GitHub".into());
    }
    let dir = home().join("update");
    fs::create_dir_all(&dir)?;
    let to = dir.join(format!("rsp-{}.exe", new.version));
    fs::write(&to, bytes)?;
    Ok(to)
}


#[cfg(test)]
mod tests {
    use super::*;

    fn said(tag: &str, name: &str, url: &str, digest: &str) -> Value {
        json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":name,"browser_download_url":url,"digest":digest}]})
    }

    fn release(tag: &str, body: &str) -> Value {
        let sum = format!("sha256:{}", "a".repeat(64));
        json!({"tag_name":tag,"draft":false,"prerelease":false,"published_at":"2026-12-20T08:00:00Z","body":body,
            "assets":[{"name":"rsp.exe","browser_download_url":format!("{FROM}{tag}/rsp.exe"),"digest":sum}]})
    }

    #[test]
    fn only_a_later_version_from_the_right_place_counts() {
        let (url, sum) = (format!("{FROM}v0.10.12/rsp.exe"), format!("sha256:{}", "a".repeat(64)));
        assert_eq!(newer(&said("v0.10.12", "rsp.exe", &url, &sum), "0.10.9").unwrap().version, "0.10.12");
        for (v, now) in [
            (said("v0.10.12", "rsp.exe", &url, &sum), "0.10.12"), (said("v0.10.12", "rsp.exe", &url, &sum), "0.11.0"),
            (said("v0.10.12", "khac.exe", &url, &sum), "0.10.9"), (said("v0.10.12", "rsp.exe", "https://evil.example/rsp.exe", &sum), "0.10.9"),
            (said("v0.10.12", "rsp.exe", &url, ""), "0.10.9"), (said("moi", "rsp.exe", &url, &sum), "0.10.9"), (json!({}), "0.10.9"),
        ] {
            assert_eq!(newer(&v, now), None, "{v}");
        }
    }

    #[test]
    fn the_newest_comes_with_all_notes_after_this_one() {
        let all = json!([release("v0.10.9", "### Mới\n- C"), release("v0.10.11", "### Mới\n- B"), release("v0.10.12", "### Mới\n- A"), release("v0.10.8", "### Mới\n- D")]);
        let new = newest(&all, "0.10.9").unwrap();
        assert_eq!(new.version, "0.10.12");
        assert_eq!(new.notes.iter().map(|n| n.version.as_str()).collect::<Vec<_>>(), ["0.10.12", "0.10.11"]);
        assert_eq!(new.notes[0].date, "2026-12-20");
        assert_eq!(new.json()["notes"][1]["text"], "### Mới\n- B");
        assert!(newest(&all, "0.10.12").is_none());
        assert_eq!(between(&list(&all), "0.10.8", "0.10.11").len(), 2);
        assert!(between(&list(&all), "moi", "0.10.11").is_empty());
    }

    #[test]
    fn releases_are_read_within_limits() {
        let mut many: Vec<Value> = (0..30).map(|i| release(&format!("v0.10.{i}"), "x")).collect();
        many.push(json!({"tag_name":"v9.9.9","draft":true}));
        many[3]["prerelease"] = json!(true);
        let notes = list(&Value::Array(many));
        assert_eq!(notes.len(), COUNT - 1);
        assert_eq!(notes[0].version, "0.10.19");
        let long = format!("### Mới\n- {}", "ữ".repeat(BODY));
        let one = list(&json!([release("v1.0.0", &long)]));
        assert!(one[0].text.len() <= BODY && one[0].text.starts_with("### Mới"));
        assert!(list(&json!({"message":"rate limited"})).is_empty());
    }

    #[test]
    fn a_release_text_is_its_changelog_part() {
        let body = "Tải `rsp.exe` bên dưới rồi mở lên.\r\n\r\nBản 0.10.7 · 2026-12-29\r\n\r\n### Mới\r\n- Bong bóng\r\n- Gọi nhóm\r\n### Sửa lỗi\r\n- Hết treo";
        let text = clean(body);
        assert!(text.starts_with("### Mới\n- Bong bóng"));
        assert_eq!(things(&text), ["Bong bóng", "Gọi nhóm"]);
        assert_eq!(clean("Tải `rsp.exe` bên dưới.\nSửa nút gửi"), "Sửa nút gửi");
        assert_eq!(cut("ăn", 1), "");
    }

    #[test]
    fn the_changelog_has_a_first_part_with_news() {
        let (head, body) = top(include_str!("../../../docs/CHANGELOG.md")).expect("docs/CHANGELOG.md: phần đầu trống");
        assert!(!head.is_empty());
        // A version may bring only repairs.
        assert!(body.contains("- "));
        assert_eq!(top("# Nhật ký\n\n## Bản tới\n\n### Mới\n\n## 0.9.1\n### Mới\n- Cũ"), None);
        assert_eq!(top("## Bản tới\n### Sửa lỗi\n- Nút gửi\n## 0.9.1\n- Cũ").unwrap(), (String::from("Bản tới"), String::from("### Sửa lỗi\n- Nút gửi")));
    }
}
