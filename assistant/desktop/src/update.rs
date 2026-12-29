//! New versions. GitHub builds one from every push, and this looks there now and then. Nothing is taken over without the
//! owner's click, and nothing that differs from what GitHub says it built.
use crate::sys::{Result, home};
use sha2::{Digest, Sha256};
use serde_json::Value;
use std::{fs, io::Read, path::PathBuf, time::Duration};

const LATEST: &str = "https://api.github.com/repos/Tamnemng/Rust-Supporter/releases/latest";
const FROM: &str = "https://github.com/Tamnemng/Rust-Supporter/releases/download/";
const MOST: u64 = 200 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct New {
    pub version: String,
    url: String,
    sum: String,
}

fn numbers(v: &str) -> Option<[u32; 3]> {
    let all: Vec<u32> = v.trim_start_matches('v').split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    all.try_into().ok()
}

fn get(url: &str, limit: u64, wait: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(wait))).https_only(true).build().into();
    let mut out = vec![];
    agent.get(url).header("user-agent", "RSP").call()?.body_mut().with_config().limit(limit).reader().read_to_end(&mut out)?;
    Ok(out)
}

/// The newer version in GitHub's answer, if there is one with everything it needs.
pub fn newer(v: &Value, now: &str) -> Option<New> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    if v["draft"] == true || v["prerelease"] == true || numbers(&version)? <= numbers(now)? {
        return None;
    }
    let file = v["assets"].as_array()?.iter().find(|a| a["name"] == "rsp.exe")?;
    let url = file["browser_download_url"].as_str().filter(|u| u.starts_with(FROM))?;
    let sum = file["digest"].as_str()?.strip_prefix("sha256:").filter(|s| s.len() == 64)?;
    Some(New { version, url: url.into(), sum: sum.to_lowercase() })
}

pub fn look() -> Option<New> {
    newer(&serde_json::from_slice(&get(LATEST, 2 << 20, 30).ok()?).ok()?, env!("CARGO_PKG_VERSION"))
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
    use serde_json::json;

    fn said(tag: &str, name: &str, url: &str, digest: &str) -> Value {
        json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":name,"browser_download_url":url,"digest":digest}]})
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
}
