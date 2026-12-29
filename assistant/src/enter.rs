//! Signing in to Slack. The owner does it in a browser window of its own, on Slack's own page. Nothing is read from the
//! browser or the Slack program that the owner uses otherwise, and the window's traces are removed afterwards.
use crate::slack::{Creds, Slack};
use anyhow::{Context, Result, anyhow, bail};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, time::{Duration, Instant}};
use tokio_tungstenite::tungstenite::Message;

const LIMIT: Duration = Duration::from_secs(600);

/// The sign-in that Slack's page keeps for itself, with the workspace it is for.
const LOOK: &str = r"(()=>{
  if(!/(^|\.)slack\.com$/.test(location.hostname))return '';
  try{const c=JSON.parse(localStorage.getItem('localConfig_v2')||'{}');const t=c.teams||{};const one=t[c.lastActiveTeamId]||Object.values(t).find(x=>x&&x.token);if(one&&one.token)return JSON.stringify({token:one.token,url:one.url||''});}catch(e){}
  try{const b=window.boot_data;if(b&&b.api_token)return JSON.stringify({token:b.api_token,url:b.team_url||location.origin+'/'});}catch(e){}
  return '';
})()";

pub fn browser() -> Option<PathBuf> {
    let places = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].map(std::env::var_os);
    ["Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe"].iter().flat_map(|exe| places.iter().flatten().map(move |p| Path::new(p).join(exe))).find(|p| p.is_file())
}

/// Opens the window, waits for the owner to sign in, and keeps the sign-in. Returns whose it is.
pub async fn sign_in(slack: &Slack, data: &Path) -> Result<String> {
    let Ok(_one) = slack.entering.try_lock() else { bail!("cửa sổ đăng nhập đang mở sẵn trên máy tính") };
    let exe = browser().context("máy này không có Edge hay Chrome để mở trang đăng nhập")?;
    let dir = data.join(format!("dang-nhap-{}", crate::sessions::new_id()));
    std::fs::create_dir_all(&dir)?;
    let got = window(slack, &exe, &dir).await;
    // It held the same sign-in. The browser needs a moment to let go of it.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let creds = got?;
    let who = slack.who(&creds).await?;
    slack.enter(Some(creds))?;
    Ok(who)
}

async fn window(slack: &Slack, exe: &Path, dir: &Path) -> Result<Creds> {
    let mut c = tokio::process::Command::new(exe);
    c.arg(format!("--user-data-dir={}", dir.display())).args(["--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--disable-sync", "--window-size=1000,800", "--app=https://slack.com/signin"]);
    let (mut child, _job) = crate::job::spawn(&mut c)?;
    let began = Instant::now();
    let port: u16 = loop {
        if let Some(p) = std::fs::read_to_string(dir.join("DevToolsActivePort")).ok().and_then(|x| x.lines().next()?.parse().ok()) {
            break p;
        }
        if began.elapsed() > Duration::from_secs(30) {
            bail!("không mở được cửa sổ đăng nhập");
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let http = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(5)).build()?;
    let mut sent_on = false;
    while began.elapsed() < LIMIT {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let pages: Value = match http.get(format!("http://127.0.0.1:{port}/json/list")).send().await {
            Ok(r) => serde_json::from_str(&r.text().await?).unwrap_or_default(),
            Err(_) if child.try_wait()?.is_some() => bail!("cửa sổ đăng nhập đã đóng trước khi xong"),
            Err(_) => continue,
        };
        let open: Vec<&Value> = pages.as_array().into_iter().flatten().filter(|p| p["type"] == "page").collect();
        if open.is_empty() {
            bail!("cửa sổ đăng nhập đã đóng trước khi xong");
        }
        for p in open {
            let url = reqwest::Url::parse(p["url"].as_str().unwrap_or("")).ok();
            if !url.as_ref().and_then(|u| u.host_str()).is_some_and(|h| h == "slack.com" || h.ends_with(".slack.com")) {
                continue;
            }
            let Some(at) = p["webSocketDebuggerUrl"].as_str() else { continue };
            let Ok(Some((creds, signed_in))) = tokio::time::timeout(Duration::from_secs(8), look(at)).await.unwrap_or(Ok(None)) else { continue };
            if let Some(creds) = creds {
                // The page may still hold one that ended.
                if slack.who(&creds).await.is_ok() {
                    return Ok(creds);
                }
            } else if signed_in && !sent_on && url.is_some_and(|u| u.path().contains("ssb/redirect")) {
                // Slack wants to go on in its own program here.
                sent_on = true;
                let _ = say(at, "Page.navigate", json!({"url":"https://app.slack.com/client"})).await;
            }
        }
    }
    bail!("chờ 10 phút mà chưa đăng nhập xong")
}

async fn say(at: &str, method: &str, params: Value) -> Result<Value> {
    let (mut ws, _) = tokio_tungstenite::connect_async(at).await.map_err(|_| anyhow!("không hỏi được cửa sổ"))?;
    ws.send(Message::text(json!({"id":1,"method":method,"params":params}).to_string())).await?;
    while let Some(Ok(m)) = ws.next().await {
        if let Message::Text(t) = m && let Ok(mut v) = serde_json::from_str::<Value>(&t) && v["id"] == 1 {
            return Ok(v["result"].take());
        }
    }
    bail!("cửa sổ không trả lời")
}

/// What a page of Slack knows: the sign-in when it is complete, and whether the owner is signed in at all.
async fn look(at: &str) -> Result<Option<(Option<Creds>, bool)>> {
    let jar = say(at, "Network.getCookies", json!({"urls":["https://app.slack.com/","https://slack.com/"]})).await?;
    let Some(cookie) = jar["cookies"].as_array().into_iter().flatten().find(|c| c["name"] == "d").and_then(|c| c["value"].as_str()) else { return Ok(Some((None, false))) };
    let got = say(at, "Runtime.evaluate", json!({"expression":LOOK,"returnByValue":true})).await?;
    let v: Value = serde_json::from_str(got["result"]["value"].as_str().unwrap_or("")).unwrap_or_default();
    Ok(Some((creds(&v, cookie), true)))
}

pub fn creds(v: &Value, cookie: &str) -> Option<Creds> {
    let token = v["token"].as_str().filter(|t| t.starts_with("xox"))?;
    let url = reqwest::Url::parse(v["url"].as_str()?).ok()?;
    let host = url.host_str().filter(|h| h.ends_with(".slack.com"))?;
    Some(Creds { token: token.into(), cookie: cookie.into(), url: format!("https://{host}/") })
}
