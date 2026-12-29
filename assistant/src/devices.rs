//! This computer working for another computer or a phone. What exists stays where it is: pairing the phone (main.rs
//! `pair`), the code for another computer (remote.rs), the web key (web.rs). This is the page's way to them.
//! Keys go to the page only when the owner asks for them there, and never to the log.
use crate::{flow::App, jobs::LOCKED_WORK, store::Db};
use anyhow::Result;
use serde_json::{Value, json};
use std::sync::{PoisonError, atomic::{AtomicBool, Ordering::Relaxed}};

/// The setting "do not sleep while plugged in".
pub const AWAKE: &str = "device_awake";
static KEEP_AWAKE: AtomicBool = AtomicBool::new(false);

/// Takes the setting in, and keeps the computer from falling asleep while it is on and the computer is plugged in.
pub fn stay_awake(db: &Db) {
    let on = db.on(AWAKE).unwrap_or(false);
    KEEP_AWAKE.store(on, Relaxed);
    if on {
        keeper();
    }
}

#[cfg(not(test))]
fn keeper() {
    use windows::Win32::System::Power::{ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        // A thread of its own: it only sleeps, and never stands in the way of the async ones.
        let _ = std::thread::Builder::new().name("awake".into()).spawn(|| {
            while !KEEPER_GONE.load(Relaxed) {
                if KEEP_AWAKE.load(Relaxed) && plugged() {
                    // Restarts the idle timer of the system, not of the screen.
                    unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
                }
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
        });
    });
}

/// Never set: the thread lives as long as the program.
#[cfg(not(test))]
static KEEPER_GONE: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
fn keeper() {}

/// On mains power. A computer without a battery says so too.
pub fn plugged() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.ACLineStatus == 1
}

/// Whether RSP starts with Windows, as the app itself writes it.
#[cfg(not(test))]
async fn at_login() -> Option<bool> {
    let mut c = tokio::process::Command::new("reg");
    c.args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "RSP"]).creation_flags(crate::claude::NO_WINDOW).kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(5), c.output()).await.ok()?.ok()?;
    Some(out.status.success())
}

#[cfg(test)]
async fn at_login() -> Option<bool> {
    None
}

/// The phone's key as it is stored now, which after "Ngắt tất cả" is newer than the one this process started with.
#[cfg(not(test))]
async fn phone_key() -> Option<crate::phone::Key> {
    tokio::task::spawn_blocking(|| keyring::Entry::new("deskdive-assistant", "phone").ok()?.get_password().ok().and_then(|k| crate::phone::Key::parse(&k).ok())).await.ok().flatten()
}

#[cfg(test)]
async fn phone_key() -> Option<crate::phone::Key> {
    None
}

/// A new key for the phone, used from the next start. The old phone has to pair again.
#[cfg(not(test))]
async fn new_phone_key() -> Result<()> {
    tokio::task::spawn_blocking(|| -> Result<()> {
        keyring::Entry::new("deskdive-assistant", "phone")?.set_password(&crate::phone::Key::generate().text())?;
        Ok(())
    }).await?
}

#[cfg(test)]
async fn new_phone_key() -> Result<()> {
    Ok(())
}

/// The modules of a QR code, row by row, "1" for dark. The page draws them itself.
pub fn modules(text: &str) -> Result<(usize, String)> {
    let code = qrcode::QrCode::new(text.as_bytes())?;
    Ok((code.width(), code.to_colors().iter().map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' }).collect()))
}

impl App {
    fn home_url(&self) -> String {
        let up = self.host.url.lock().unwrap_or_else(PoisonError::into_inner).clone();
        up.or_else(|| self.db().meta("home_url").ok().flatten()).unwrap_or_default()
    }

    pub async fn device_ask(&self, what: &str, v: &Value) -> Result<Value> {
        match what {
            "device_ping" => Ok(json!({"pong":crate::sessions::now()})),
            "device_state" => {
                let (others, awake, locked_work) = {
                    let db = self.db();
                    stay_awake(&db);
                    (db.meta("others")?.as_deref() == Some("1"), db.on(AWAKE)?, db.meta(LOCKED_WORK)?.as_deref() != Some("0"))
                };
                let (seen, far) = (self.host.seen.load(Relaxed), self.host.far.load(Relaxed));
                Ok(json!({
                    "phone":{"seen":seen.max(far) * 1000,"direct":self.host.direct()},
                    "others":others,"up":self.host.up(),"login":at_login().await,
                    "awake":awake,"plugged":plugged(),"locked_work":locked_work,"locked":crate::sender::locked(),
                    "slack":self.slack.on(),"hands":self.claude.deskdive.is_file()
                }))
            }
            // Asked for by a tap on "Hiện mã". Kept nowhere and written nowhere.
            "device_qr" => {
                let key = phone_key().await.unwrap_or_else(|| self.phone.key.clone());
                let home = self.home_url();
                let (size, dark) = modules(&format!("deskdive1|{}|{}|{home}", key.text(), self.cfg.relay))?;
                Ok(json!({"size":size,"dark":dark,"home":!home.is_empty()}))
            }
            "device_code" => {
                let key = match self.web.key() {
                    Some(k) => k,
                    None => (self.web.make)()?,
                };
                self.db().set_meta("others", "1")?;
                Ok(json!({"code":crate::remote::Code { key, relay: self.cfg.relay.trim_end_matches('/').to_string() }.text()}))
            }
            "device_set" => {
                let on = v["on"] == true;
                let key = match v["k"].as_str() {
                    Some("awake") => AWAKE,
                    Some("locked_work") => LOCKED_WORK,
                    _ => return Ok(json!({"no":"không có cài đặt này"})),
                };
                {
                    let db = self.db();
                    db.set_meta(key, if on { "1" } else { "0" })?;
                    stay_awake(&db);
                }
                // A new rule for starting jobs while the screen is locked.
                self.lanes();
                Ok(json!({"ok":true}))
            }
            // "Ngắt tất cả": every code, link and browser stops working, and the phone after the next start.
            "device_cut" => {
                (self.web.make)()?;
                new_phone_key().await?;
                let db = self.db();
                db.set_meta("others", "")?;
                db.set_meta("phone", "all")?;
                db.unhost()?;
                db.log(0, "chủ", "ngắt mọi thiết bị", "")?;
                Ok(json!({"ok":true,"restart":true}))
            }
            _ => Ok(json!({})),
        }
    }
}
