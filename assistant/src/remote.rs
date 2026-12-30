//! Controlling this computer from another one of the owner's. This one tells its tunnel's address over the relay, under a
//! topic of the web key and sealed with it. The code that `web code` prints carries that key and the relay. The other
//! computer believes an address only after it proved that it holds the key, because the name of a quick tunnel can be
//! handed to somebody else later. So the key is never sent there, and a link is only made after that proof.
use crate::{
    flow::App,
    log::{brief, note},
    phone::{Key, Phone},
    sessions::now,
    web::{DOWN, UP, door},
};
use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::Url;
use serde_json::{Value, json};
use std::{sync::atomic::Ordering::Relaxed, time::Duration};

pub const WAY: &str = "other";
/// Told again after this many seconds even when nothing changed, because the relay forgets after 12 hours.
const AGAIN: i64 = 6 * 3600;
/// Older addresses are gone already.
const OLDEST: i64 = 13 * 3600 * 1000;

pub struct Code {
    pub key: Key,
    pub relay: String,
}

/// Which relays and addresses are believed. Only tests use other rules.
#[derive(Clone, Copy)]
pub struct Allow {
    pub relay: fn(&Url) -> bool,
    pub home: fn(&Url) -> bool,
    /// How paired computers reach each other besides the tunnel.
    pub direct: crate::direct::Way,
}

fn https(u: &Url) -> bool {
    u.scheme() == "https" && u.host_str().is_some() && u.username().is_empty() && u.password().is_none()
}

fn cloud(u: &Url) -> bool {
    https(u) && u.port().is_none() && u.host_str().and_then(|h| h.strip_suffix(".trycloudflare.com")).is_some_and(|n| !n.is_empty() && !n.contains('.'))
}

pub const REAL: Allow = Allow { relay: https, home: cloud, direct: crate::direct::Way::Real };

impl Code {
    pub fn text(&self) -> String {
        format!("rsp1.{}", B64.encode(json!({"k":self.key.text(),"r":self.relay}).to_string()))
    }

    pub fn parse(text: &str, allow: Allow) -> Result<Self> {
        let bad = || anyhow!("mã không đúng, hãy chép lại cả mã");
        let raw = text.trim().strip_prefix("rsp1.").ok_or_else(bad)?;
        let v: Value = serde_json::from_slice(&B64.decode(raw).map_err(|_| bad())?).map_err(|_| bad())?;
        let key = Key::parse(v["k"].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
        let relay = Url::parse(v["r"].as_str().unwrap_or("")).map_err(|_| bad())?;
        if !(allow.relay)(&relay) {
            bail!("máy trung chuyển trong mã phải dùng https");
        }
        Ok(Self { key, relay: relay.as_str().trim_end_matches('/').into() })
    }
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build()?)
}

/// Read up to `most` bytes, because the other end is not trusted yet.
async fn read(mut r: reqwest::Response, most: usize) -> Result<Vec<u8>> {
    let mut out = vec![];
    while let Some(c) = r.chunk().await.map_err(|e| e.without_url())? {
        out.extend_from_slice(&c);
        if out.len() > most {
            bail!("trả lời quá dài");
        }
    }
    Ok(out)
}

/// The newest address that the holder of the key told, not yet proven.
pub async fn find(http: &reqwest::Client, code: &Code, allow: Allow) -> Result<String> {
    let r = http.get(format!("{}/{}/json", code.relay, code.key.topic(WAY))).query(&[("poll", "1"), ("since", "12h")]).timeout(Duration::from_secs(30)).send().await;
    let r = r.and_then(|r| r.error_for_status()).map_err(|e| anyhow!("không hỏi được máy trung chuyển: {}", e.without_url()))?;
    let body = read(r, 2_000_000).await?;
    let at_now = now() as i64;
    let best = body.split(|b| *b == b'\n')
        .filter_map(|l| serde_json::from_slice::<Value>(l).ok())
        .filter(|v| v["event"] == "message")
        .filter_map(|v| code.key.unlock(WAY, v["message"].as_str()?).ok())
        .filter_map(|v| {
            let at = v["at"].as_i64()?;
            let home = Url::parse(v["url"].as_str()?).ok().filter(|u| (allow.home)(u))?;
            // A little ahead is a clock that differs.
            (at_now - at <= OLDEST && at - at_now <= 600_000).then(|| (at, home.origin().ascii_serialization()))
        })
        .max_by_key(|x| x.0);
    best.map(|x| x.1).context("chưa thấy địa chỉ của máy kia. Máy kia cần đang chạy trợ lý và nối được ra ngoài, một phút nữa thử lại")
}

/// Asks the address something that only the holder of the key can answer, about a value it never saw.
pub async fn prove(http: &reqwest::Client, home: &str, key: &Key) -> Result<()> {
    let nonce = Key::generate().text();
    let body = key.lock(&format!("{UP}/ask"), &json!({"what":"proof","nonce":nonce}))?;
    let no = || anyhow!("địa chỉ tìm thấy không phải của máy kia");
    let r = http.post(format!("{home}/{}/ask", door(key))).body(body).timeout(Duration::from_secs(20)).send().await;
    let r = r.map_err(|e| anyhow!("không nối được tới máy kia: {}", e.without_url()))?;
    if !r.status().is_success() {
        return Err(no());
    }
    let text = String::from_utf8(read(r, 65536).await?).map_err(|_| no())?;
    let v = key.unlock(&format!("{DOWN}/ask"), &text).map_err(|_| no())?;
    if v["proof"].as_str() != Some(nonce.as_str()) {
        return Err(no());
    }
    Ok(())
}

/// The other computer's address, proven.
pub async fn reach(code: &Code, allow: Allow) -> Result<String> {
    let http = client()?;
    let home = find(&http, code, allow).await?;
    prove(&http, &home, &code.key).await?;
    Ok(home)
}

fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("deskdive-assistant", "other")?)
}

/// This computer controls another one.
pub fn joined() -> bool {
    entry().is_ok_and(|e| e.get_password().is_ok())
}

pub async fn join(text: &str) -> Result<()> {
    let code = Code::parse(text, REAL)?;
    reach(&code, REAL).await?;
    entry()?.set_password(&code.text())?;
    Ok(())
}

/// The full link of the other computer's page, or None when this computer joined none.
pub async fn link() -> Result<Option<String>> {
    let Ok(text) = entry()?.get_password() else { return Ok(None) };
    let code = Code::parse(&text, REAL)?;
    let home = reach(&code, REAL).await?;
    Ok(Some(crate::web::link(&home, &code.key)))
}

/// False when there was nothing to forget.
pub fn leave() -> Result<bool> {
    match entry()?.delete_credential() {
        Ok(()) => Ok(true),
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// What went out to other computers, and when to try again after a failure.
#[derive(Default)]
pub struct Others {
    told: Option<(i64, [u8; 32], String)>,
    tried: i64,
    wait: i64,
}

impl App {
    /// The web key, once `web code` was used for it.
    fn others(&self) -> Option<Key> {
        let on = self.db().meta("others").ok().flatten().is_some_and(|v| v == "1");
        if on { self.web.key() } else { None }
    }

    /// Tells other computers this address when it is new, the key is new, or it was told long ago.
    pub async fn keep_others(&self, o: &mut Others, url: &str) {
        let Some(key) = self.others() else { return };
        let at = now() as i64 / 1000;
        let fresh = o.told.as_ref().is_some_and(|(t, k, u)| *k == key.0 && u == url && at - t < AGAIN);
        if fresh || at - o.tried < o.wait {
            return;
        }
        o.tried = at;
        if self.tell_others(&key, url).await {
            (o.told, o.wait) = (Some((at, key.0, url.into())), 0);
        } else {
            // Refused for the day, it will not work half a minute later.
            o.wait = (o.wait * 2).clamp(30, 600);
        }
    }

    async fn tell_others(&self, key: &Key, url: &str) -> bool {
        let one = Phone { http: self.phone.http.clone(), relay: self.phone.relay.clone(), key: key.clone(), used: Default::default() };
        let sent = match key.lock(WAY, &json!({"url":url,"at":now()})) {
            Ok(body) => one.post(WAY, &body).await,
            Err(e) => Err(e),
        };
        // The same relay and the same daily limit as the phone's messages.
        self.phone.used.fetch_add(one.used.load(Relaxed), Relaxed);
        if let Err(e) = &sent {
            note(format!("chưa báo được địa chỉ mới cho máy khác: {}", brief(e)));
        }
        sent.is_ok()
    }
}
