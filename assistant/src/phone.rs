//! End-to-end encrypted link to the phone over an ntfy-compatible relay.
//! The relay sees two random topic names and ciphertext, nothing else.
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, AeadCore, OsRng, Payload, rand_core::RngCore},
};
use anyhow::{Result, anyhow, bail};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use futures::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Write},
    sync::atomic::{AtomicI64, Ordering::Relaxed},
    time::Duration,
};

/// ntfy turns bodies over 4096 bytes into attachments, so larger ones are split.
const PART: usize = 2700;
pub const TO_PHONE: &str = "down";
pub const TO_PC: &str = "up";

#[derive(Clone)]
pub struct Key(pub [u8; 32]);

impl Key {
    pub fn generate() -> Self {
        let mut k = [0; 32];
        OsRng.fill_bytes(&mut k);
        Self(k)
    }

    pub fn parse(s: &str) -> Result<Self> {
        let raw = B64.decode(s)?;
        Ok(Self(raw.try_into().map_err(|_| anyhow!("khoá ghép sai độ dài"))?))
    }

    pub fn text(&self) -> String {
        B64.encode(self.0)
    }

    pub fn topic(&self, way: &str) -> String {
        let mut h = Sha256::new();
        h.update(format!("deskdive-topic-{way}"));
        h.update(self.0);
        h.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect()
    }

    /// One whole message for a browser, which has no relay in between and so no limit on its size.
    pub fn lock(&self, way: &str, v: &Value) -> Result<String> {
        let mut z = DeflateEncoder::new(vec![], Compression::fast());
        z.write_all(v.to_string().as_bytes())?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let sealed = Aes256Gcm::new(&self.0.into()).encrypt(&nonce, Payload { msg: &z.finish()?, aad: way.as_bytes() }).map_err(|_| anyhow!("mã hoá lỗi"))?;
        Ok(B64.encode([nonce.as_slice(), &sealed].concat()))
    }

    pub fn unlock(&self, way: &str, body: &str) -> Result<Value> {
        let raw = B64.decode(body.trim())?;
        if raw.len() < 12 + 16 {
            bail!("tin quá ngắn");
        }
        let plain = Aes256Gcm::new(&self.0.into()).decrypt(raw[..12].into(), Payload { msg: &raw[12..], aad: way.as_bytes() }).map_err(|_| anyhow!("tin không đúng khoá"))?;
        let mut text = String::new();
        DeflateDecoder::new(&plain[..]).take(4_000_000).read_to_string(&mut text)?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Part layout before encryption: message id (8), index (1), count (1), data.
    pub fn seal(&self, way: &str, v: &Value) -> Result<Vec<String>> {
        let mut z = DeflateEncoder::new(vec![], Compression::best());
        z.write_all(v.to_string().as_bytes())?;
        let z = z.finish()?;
        let count = z.len().div_ceil(PART);
        if count > 20 {
            bail!("tin gửi điện thoại quá dài");
        }
        let mut id = [0; 8];
        OsRng.fill_bytes(&mut id);
        let cipher = Aes256Gcm::new(&self.0.into());
        z.chunks(PART)
            .enumerate()
            .map(|(i, part)| {
                let mut plain = id.to_vec();
                plain.extend([i as u8, count as u8]);
                plain.extend(part);
                let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
                let sealed = cipher
                    .encrypt(&nonce, Payload { msg: &plain, aad: way.as_bytes() })
                    .map_err(|_| anyhow!("mã hoá lỗi"))?;
                Ok(B64.encode([nonce.as_slice(), &sealed].concat()))
            })
            .collect()
    }

    /// Returns the message once its last part arrives.
    pub fn open(&self, way: &str, body: &str, parts: &mut Parts) -> Result<Option<Value>> {
        let raw = B64.decode(body.trim())?;
        if raw.len() < 12 + 16 + 10 {
            bail!("tin quá ngắn");
        }
        let plain = Aes256Gcm::new(&self.0.into())
            .decrypt(raw[..12].into(), Payload { msg: &raw[12..], aad: way.as_bytes() })
            .map_err(|_| anyhow!("tin không đúng khoá, bỏ qua"))?;
        let (id, index, count) = (plain[..8].to_vec(), plain[8], plain[9]);
        if parts.len() > 50 {
            parts.clear();
        }
        let got = parts.entry(id.clone()).or_default();
        got.insert(index, plain[10..].to_vec());
        if got.len() < count as usize {
            return Ok(None);
        }
        let mut got: Vec<_> = parts.remove(&id).unwrap().into_iter().collect();
        got.sort();
        let z: Vec<u8> = got.into_iter().flat_map(|p| p.1).collect();
        let mut text = String::new();
        DeflateDecoder::new(&z[..]).take(4_000_000).read_to_string(&mut text)?;
        Ok(Some(serde_json::from_str(&text)?))
    }
}

/// Seconds between the owner's tap and now. The relay could hold a message back or repeat it later, so the phone's own
/// time inside the encryption counts too, less a little for clocks that differ.
pub fn age(at: Option<i64>, relay: i64, now: i64) -> i64 {
    let relay = if relay > 0 { now - relay } else { 0 };
    relay.max(at.map_or(0, |at| now - at / 1000 - 120)).max(0)
}

pub type Parts = HashMap<Vec<u8>, HashMap<u8, Vec<u8>>>;

pub struct Phone {
    pub http: reqwest::Client,
    pub relay: String,
    pub key: Key,
    /// Relay messages used, both ways, and not yet written down.
    pub used: AtomicI64,
}

/// The relay takes no more for now: for the day, or only because too many came at once.
#[derive(Debug)]
pub struct Full {
    pub daily: bool,
}

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(if self.daily { "đã hết số tin miễn phí trong 24 giờ của máy trung chuyển" } else { "máy trung chuyển bảo gửi chậm lại" })
    }
}

impl std::error::Error for Full {}

impl Phone {
    pub fn new(relay: &str, key: Key) -> Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build()?,
            relay: relay.trim_end_matches('/').into(),
            key,
            used: Default::default(),
        })
    }

    pub async fn send(&self, way: &str, v: &Value) -> Result<()> {
        for part in self.key.seal(way, v)? {
            self.post(way, &part).await?;
        }
        Ok(())
    }

    /// Hands one sealed part to the relay.
    pub async fn post(&self, way: &str, part: &str) -> Result<()> {
        let url = format!("{}/{}", self.relay, self.key.topic(way));
        let mut wait = 2;
        loop {
            let r = self.http.post(&url).timeout(Duration::from_secs(20)).body(part.to_string()).send().await;
            let r = match r {
                // 42908 is ntfy's own number for the daily quota.
                Ok(r) if r.status() == 429 => bail!(Full { daily: r.text().await.unwrap_or_default().contains("42908") }),
                r => r.and_then(|r| r.error_for_status()),
            };
            match r {
                Ok(_) => {
                    self.used.fetch_add(1, Relaxed);
                    return Ok(());
                }
                Err(e) if wait > 16 => bail!("không gửi được tới điện thoại: {}", e.without_url()),
                Err(_) => tokio::time::sleep(Duration::from_secs(wait)).await,
            }
            wait *= 2;
        }
    }

    /// Streams messages until the link drops. `on` gets the relay id to resume from.
    pub async fn listen(&self, way: &str, since: &str, mut on: impl FnMut(&str, Option<Value>)) -> Result<()> {
        let url = format!("{}/{}/json", self.relay, self.key.topic(way));
        let r = self.http.get(url).query(&[("since", since)]).send().await;
        let r = r.and_then(|r| r.error_for_status()).map_err(|e| e.without_url())?;
        let mut body = r.bytes_stream();
        let (mut buf, mut parts) = (vec![], Parts::new());
        // The relay's own clock, so that a wrong one here does not make everything look old.
        let mut clock: Option<(i64, std::time::Instant)> = None;
        // ntfy sends a keepalive every 45 seconds.
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(120), body.next())
            .await
            .map_err(|_| anyhow!("mất tín hiệu"))?
        {
            buf.extend_from_slice(&chunk.map_err(|e| e.without_url())?);
            while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                let time = v["time"].as_i64().unwrap_or(0);
                if v["event"] != "message" {
                    clock = (time > 0).then(|| (time, std::time::Instant::now())).or(clock);
                    continue;
                }
                let now = clock.map_or(crate::sessions::now() as i64 / 1000, |(t, at)| t + at.elapsed().as_secs() as i64);
                self.used.fetch_add(1, Relaxed);
                let opened = self.key.open(way, v["message"].as_str().unwrap_or(""), &mut parts);
                let mut msg = opened.unwrap_or_else(|e| {
                    crate::log::note(format!("điện thoại: {e:#}"));
                    None
                });
                // How many seconds the relay held it, for messages sent while this computer was off.
                if let Some(Value::Object(m)) = &mut msg {
                    m.insert("age".into(), age(m.get("at").and_then(Value::as_i64), time, now).into());
                }
                // A half-received message must be fetched again after a reconnect.
                if parts.is_empty() {
                    on(v["id"].as_str().unwrap_or(""), msg);
                } else if let Some(msg) = msg {
                    on("", Some(msg));
                }
            }
            if buf.len() > 1_000_000 {
                bail!("dữ liệu lạ từ máy trung chuyển");
            }
        }
        Ok(())
    }
}
