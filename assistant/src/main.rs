mod agenda;
mod brains;
#[cfg(test)]
mod tests_brains;
mod devices;
mod direct;
#[cfg(test)]
mod tests_direct;
#[cfg(test)]
mod tests_devices;
mod jobs;
#[cfg(test)]
mod tests_jobs;
mod kit;
#[cfg(test)]
mod tests_kit;
#[cfg(test)]
mod tests_speed;
#[cfg(test)]
mod tests_repo;
mod skills;
#[cfg(test)]
mod tests_skills;
mod suggest;
#[cfg(test)]
mod tests_suggest;
mod claude;
mod config;
mod confirm;
mod flow;
mod files;
#[cfg(test)]
mod tests_files;
mod full;
mod gate;
#[cfg(test)]
mod tests_gate;
mod helpers;
mod home;
mod huddle;
#[cfg(test)]
mod tests_huddle;
mod job;
mod learn;
mod line;
#[cfg(test)]
mod tests_line;
mod log;
mod look_slack;
#[cfg(test)]
mod tests_look_slack;
mod outbox;
mod phone;
mod remote;
mod rights;
#[cfg(test)]
mod tests_rights;
#[cfg(test)]
mod tests_remote;
mod sender;
mod sessions;
mod setup;
mod slack;
mod slack_cache;
#[cfg(test)]
mod tests_slack_cache;
mod slack_more;
mod store;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_setup;
#[cfg(test)]
mod tests_look;
#[cfg(test)]
mod tests_mind;
#[cfg(test)]
mod tests_real;
#[cfg(test)]
mod tests_team;
#[cfg(test)]
mod tests_look2;
#[cfg(test)]
mod tests_tap;
#[cfg(test)]
mod tests_same;
#[cfg(test)]
mod tests_chat;
#[cfg(test)]
mod tests_demo;
#[cfg(test)]
mod tests_owed;
mod toasts;
mod trace;
#[cfg(test)]
mod tests_trace;
mod twins;
#[cfg(test)]
mod tests_twins;
mod hands;
mod usage;
mod desk;
#[cfg(test)]
mod tests_desk;
mod web;
#[cfg(test)]
mod tests_web;
#[cfg(test)]
mod tests_hands;
#[cfg(test)]
mod tests_full;
#[cfg(test)]
mod tests_slack;
#[cfg(test)]
mod tests_slack_more;

use anyhow::{Context, Result, bail};
use config::Config;
use flow::{App, FIXES, TRIAGES};
use log::{brief, note};
use phone::{Key, Phone};
use std::{fs::File, os::windows::process::CommandExt, path::PathBuf, sync::Arc, time::{Duration, Instant, SystemTime}};
use tokio::sync::{Notify, Semaphore};
use windows::Win32::System::Power::{ES_SYSTEM_REQUIRED, SetThreadExecutionState};

const HELP: &str = "deskdive-assistant <lệnh>
  setup            hỏi vài câu rồi tạo cấu hình cho người dùng mới
  doctor           xem máy còn thiếu gì, không gửi gì, không sửa gì
  pair             hiện mã QR để ghép điện thoại (pair new = đổi khoá, bỏ máy cũ)
  web              mở bản web trên máy này và hiện link (web new = đổi khoá, web off = tắt)
  web code         in mã để máy khác điều khiển máy này (web join = dán mã của máy khác, web leave = thôi)
  slack            nối thẳng với Slack: mở cửa sổ để bạn đăng nhập (slack off = thôi nối)
  check            kiểm tra quyền đọc thông báo, Claude, repo và gửi thử tới điện thoại
  try <nội dung>   thử phân tích một tin nhắn, không sửa gì
  try-send <tên>   mở chat riêng với người đó, gõ thử rồi xoá, KHÔNG gửi
  try-thread <số việc>   như trên, trong thread Slack của việc đó, KHÔNG gửi
  try-task <số việc>   gõ thử đúng câu và file của việc đó vào đúng chỗ rồi xoá, KHÔNG gửi
  send <số việc>   gửi câu trả lời soạn sẵn của việc đó qua Slack
  run              chạy trong cửa sổ này
  start / stop / status   chạy nền
  autostart on|off tự chạy khi đăng nhập Windows";

/// Set for the copy in the background: where it writes its log.
const LOG: &str = "DESKDIVE_LOG";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
fn data_dir() -> Result<PathBuf> {
    let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("thiếu LOCALAPPDATA")?)
        .join("deskdive-assistant");
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

fn entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("deskdive-assistant", "phone")?)
}

fn key() -> Result<Key> {
    let text = entry()?
        .get_password()
        .context("chưa ghép điện thoại, hãy chạy: deskdive-assistant pair")?;
    Key::parse(&text)
}

fn web_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("deskdive-assistant", "web")?)
}

fn web_key() -> Option<Key> {
    Key::parse(&web_entry().ok()?.get_password().ok()?).ok()
}

fn new_web_key() -> Result<Key> {
    let k = Key::generate();
    web_entry()?.set_password(&k.text())?;
    Ok(k)
}

fn slack_entry() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("deskdive-assistant", "slack")?)
}

fn slack_creds() -> Option<slack::Creds> {
    serde_json::from_str(&slack_entry().ok()?.get_password().ok()?).ok()
}

fn keep_slack(c: Option<&slack::Creds>) -> Result<()> {
    match c {
        Some(c) => slack_entry()?.set_password(&serde_json::to_string(c)?)?,
        None => match slack_entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(e.into()),
        },
    }
    Ok(())
}

/// Opens the browser version on this computer, or changes who can.
async fn web_page(what: Option<&str>) -> Result<()> {
    let db = || -> Result<store::Db> { store::Db::open(&data_dir()?.join("assistant.db")) };
    match what {
        Some("off") => {
            let gone = matches!(web_entry()?.delete_credential(), Ok(()));
            // Codes for other computers held the old key, so they open nothing any more.
            db()?.set_meta("others", "")?;
            println!("{}", if gone { "Đã tắt bản web. Mọi link cũ hết tác dụng sau vài giây." } else { "Bản web đang tắt sẵn rồi." });
            return Ok(());
        }
        Some("new") => {
            new_web_key()?;
            db()?.set_meta("others", "")?;
        }
        Some("code") => {
            let key = match web_key() { Some(k) => k, None => new_web_key()? };
            let relay = Config::load(&config_path()?)?.relay.trim_end_matches('/').to_string();
            db()?.set_meta("others", "1")?;
            println!("{}", remote::Code { key, relay }.text());
            return Ok(());
        }
        Some("join") => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::Read::take(std::io::stdin(), 4097), &mut text)?;
            if text.len() > 4096 {
                bail!("mã quá dài");
            }
            remote::join(&text).await?;
            println!("{{\"ok\":true}}");
            return Ok(());
        }
        Some("leave") => {
            let gone = remote::leave()?;
            println!("{}", if gone { "Máy này đã thôi điều khiển máy kia." } else { "Máy này đang không điều khiển máy nào." });
            return Ok(());
        }
        None | Some("link") => {
            if let Some(there) = remote::link().await? {
                if what == Some("link") {
                    println!("{there}");
                } else {
                    println!("Máy kia:\n{there}");
                    open(&there);
                }
                return Ok(());
            }
        }
        _ => bail!("dùng: web [new|off|code|join|leave]"),
    }
    let key = match web_key() { Some(k) => k, None => new_web_key()? };
    if lock()?.is_some() {
        bail!("trợ lý chưa chạy, hãy chạy: deskdive-assistant start");
    }
    let db = db()?;
    let port = db.meta("web_port")?.context("trợ lý đang chạy là bản cũ, chưa có bản web")?;
    let here = web::link(&format!("http://127.0.0.1:{port}"), &key);
    // For the app's own window, which reads it from here and shows it nowhere.
    if what == Some("link") {
        println!("{here}");
        return Ok(());
    }
    println!("Trên máy này:\n{here}");
    if let Some(url) = db.meta("home_url")? {
        println!("\nTừ nơi khác (đổi mỗi lần trợ lý khởi động lại):\n{}", web::link(&url, &key));
    }
    println!("\nAi có link là điều khiển được trợ lý, đừng gửi cho ai. Lộ thì chạy: deskdive-assistant web new");
    open(&here);
    Ok(())
}

fn open(link: &str) {
    use windows::{Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}, core::{HSTRING, w}};
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL) };
}

/// The assistant runs on the computer that this one controls, not here.
fn alone() -> Result<()> {
    if remote::joined() {
        bail!("Máy này đang điều khiển máy khác nên không chạy trợ lý riêng. Muốn chạy thì trước hết chạy: deskdive-assistant web leave");
    }
    Ok(())
}

/// Held for the life of the process, so only one copy handles messages.
fn lock() -> Result<Option<File>> {
    let f = File::create(data_dir()?.join("lock"))?;
    Ok(f.try_lock().is_ok().then_some(f))
}

fn app(cfg: Config, key: Key) -> Result<App> {
    let claude = claude::Claude {
        exe: match &cfg.claude_path {
            Some(p) => p.clone(),
            // Looked for again at each run, so a missing Claude is reported instead of stopping everything.
            None => claude::find().unwrap_or_else(|_| "claude.exe".into()),
        },
        model: cfg.model.clone(),
        budget: cfg.max_budget_usd,
        deskdive: setup::deskdive(),
        seen: Default::default(),
        #[cfg(test)]
        fake: None,
    };
    let data = data_dir()?;
    let sessions = sessions::Sessions { exe: claude.exe.clone(), mode: cfg.session_mode.clone(), running: Default::default(), seen: claude.seen.clone(), #[cfg(test)] fake: None };
    Ok(App {
        sessions,
        home: PathBuf::from(std::env::var_os("USERPROFILE").context("thiếu USERPROFILE")?),
        host: Default::default(),
        web: web::Web::new(web_key, new_web_key),
        slack: slack::Slack::new(slack_creds, keep_slack),
        db: std::sync::Mutex::new(store::Db::open(&data.join("assistant.db"))?),
        phone: Phone::new(&cfg.relay, key)?,
        cfg,
        claude,
        data,
        pending: Default::default(),
        triage_slots: Semaphore::new(TRIAGES),
        fix_slots: Semaphore::new(FIXES),
        look_slots: Semaphore::new(2),
        ends: Default::default(),
        toast: true,
        type_slots: Semaphore::new(1),
        outbox: None,
        work: Default::default(),
        watching: Default::default(),
        asks: Default::default(),
        sending: Default::default(),
        ready: Arc::new(sender::ready),
        send: Arc::new(|to, text| sender::send(to, text, true)),
    })
}

fn report(what: &str, r: Result<()>) {
    if let Err(e) = r {
        note(format!("lỗi {what}: {}", brief(&e)));
    }
}

/// Runs work of its own. An error or a panic in it is written down.
fn start(what: &'static str, work: impl Future<Output = Result<()>> + Send + 'static) {
    tokio::spawn(async move { report(what, log::caught(work).await) });
}

/// The same for work that never ends: it is started again after an error.
fn keep<F: Future<Output = Result<()>> + Send>(what: &'static str, work: impl Fn() -> F + Send + 'static) {
    tokio::spawn(async move {
        loop {
            report(what, log::caught(work()).await);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

/// Notifications already on screen at the very first start are old news.
async fn watch_toasts(app: Arc<App>) -> Result<()> {
    let (mut failures, mut changes, mut listed) = (0, toasts::Changes::new(), None::<Instant>);
    loop {
        // Listed when Windows' store changed, and now and then in case a change was missed.
        let after = match changes.any() {
            Some(true) => Duration::ZERO,
            Some(false) => Duration::from_secs(30),
            None => Duration::from_secs(2),
        };
        if listed.is_some_and(|l| l.elapsed() < after) {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        }
        listed = Some(Instant::now());
        let apps = app.cfg.notify_apps.clone();
        let found = tokio::task::spawn_blocking(move || toasts::list(&apps)).await;
        match found.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(list) => {
                if failures >= 3 {
                    app.tell("✅ Máy tính đọc lại được thông báo rồi.").await?;
                }
                failures = 0;
                let fresh = {
                    let db = app.db();
                    let first = matches!(db.meta("toasts"), Ok(None));
                    let fresh: Vec<_> = list
                        .into_iter()
                        .filter(|t| db.first_seen("toast", &t.id).unwrap_or(false) && !first)
                        .collect();
                    report("lưu", db.set_meta("toasts", "1"));
                    fresh
                };
                // One after another, so that messages keep the order they were written in.
                for t in fresh {
                    let link = toasts::link(&t.id).unwrap_or_default();
                    if app.slack_twice(&link)? {
                        continue;
                    }
                    match app.hear(t.title, t.text, link.clone()).await {
                        Ok(Some(h)) => {
                            let app = app.clone();
                            start("tin nhắn", async move { app.consider(h).await });
                        }
                        Ok(None) => {}
                        Err(e) => {
                            // Not written down, so the next look takes it again.
                            note(format!("chưa ghi được tin nhắn: {}", brief(&e)));
                            app.db().unsee("toast", &t.id)?;
                            app.slack_unheard(&link)?;
                        }
                    }
                }
            }
            Err(e) => {
                failures += 1;
                if failures == 3 {
                    note(format!("không đọc được thông báo Windows: {}", brief(&e)));
                    app.tell("⚠️ Máy tính không đọc được thông báo Windows nữa, nên tin Slack mới sẽ KHÔNG tới đây. Tôi vẫn thử lại liên tục.").await?;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        // A burst of changes in the store is still listed only a few times a second.
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// How often the pulse is looked at, and how many looks without one mean that the assistant hangs.
const PULSE: Duration = Duration::from_secs(10);
const STILL: u32 = 12;

/// Says once when nothing moved for `most` looks in a row. Looks are counted, not time, so that a computer that slept
/// is not taken for a program that hangs.
fn stands(last: &mut (u64, u32), beat: u64, most: u32) -> bool {
    *last = if beat == last.0 { (beat, last.1 + 1) } else { (beat, 0) };
    last.1 == most
}

/// A lock that nobody lets go of stops every part at once, and then nothing inside can say so. A thread of its own
/// notices it and ends the program; RSP starts it again within seconds, and interrupted work is taken up as after any start.
fn guard(app: &Arc<App>) {
    let beats = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let (b, a) = (beats.clone(), app.clone());
    tokio::spawn(async move { loop {
        drop(a.db());
        b.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tokio::time::sleep(Duration::from_secs(2)).await;
    } });
    std::thread::spawn(move || {
        let mut last = (0, 0);
        loop {
            std::thread::sleep(PULSE);
            if stands(&mut last, beats.load(std::sync::atomic::Ordering::Relaxed), STILL) {
                // Beside this thread: what hangs may be the log itself.
                std::thread::spawn(|| note("trợ lý bị treo 2 phút, tự khởi động lại"));
                std::thread::sleep(Duration::from_secs(1));
                std::process::exit(1);
            }
        }
    });
}

/// Returns after the computer slept, when a connection looks alive but is not.
async fn slept() {
    loop {
        let before = SystemTime::now();
        tokio::time::sleep(Duration::from_secs(5)).await;
        if before.elapsed().is_ok_and(|d| d > Duration::from_secs(30)) {
            return;
        }
    }
}

/// Begins at once and in the caller, so that messages which arrive together take effect in the order they were written.
fn take(app: Arc<App>, v: serde_json::Value) {
    let mut work = Box::pin(app.on_phone(v));
    match futures::FutureExt::now_or_never(work.as_mut()) {
        Some(done) => report("tin từ điện thoại", done),
        None => start("tin từ điện thoại", work),
    }
}

async fn watch_phone(app: Arc<App>) -> Result<()> {
    let mut wait = 1;
    loop {
        let began = Instant::now();
        let since = app.db().meta("phone")?.unwrap_or_else(|| "all".into());
        let link = app.phone.listen(phone::TO_PC, &since, |id, msg| {
            if let Some(v) = msg {
                take(app.clone(), v);
                let app = app.clone();
                tokio::spawn(async move { app.wrote_far().await });
            }
            if !id.is_empty() {
                report("lưu", app.db().set_meta("phone", id));
            }
        });
        let ended = tokio::select! {
            r = link => r,
            () = slept() => { wait = 1; Ok(()) }
        };
        if let Err(e) = ended {
            note(format!("điện thoại: {}; nối lại sau {wait} giây", brief(&e)));
        }
        if began.elapsed() > Duration::from_secs(60) {
            wait = 1;
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60);
    }
}

/// Reminders, and what must stay true around the assistant while it works.
async fn clock(app: Arc<App>) -> Result<()> {
    let (slack, mut off, mut told) = (app.cfg.notify_apps.iter().any(|a| a.contains("slack")), Instant::now(), false);
    loop {
        // Reminders and summaries are the assistant's, and plain Slack has none.
        if app.assistant_on() {
            report("nhắc việc", app.tick().await);
        }
        if app.busy() > 0 {
            // The computer must not fall asleep in the middle of work. This only restarts its idle timer.
            unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED) };
        }
        if !slack || app.slack.on() || sender::running("slack.exe") {
            off = Instant::now();
            if std::mem::take(&mut told) {
                app.tell("✅ Slack trên máy tính đã chạy lại.").await?;
            }
        } else if !told && off.elapsed() > Duration::from_secs(600) {
            told = true;
            app.tell("⚠️ Slack trên máy tính đang tắt, nên tin Slack mới sẽ KHÔNG tới đây cho tới khi Slack được mở lại.").await?;
        }
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
}

async fn run(cfg: Config) -> Result<()> {
    let Some(_lock) = lock()? else { bail!("trợ lý đang chạy rồi") };
    if let Some(path) = std::env::var_os(LOG) {
        log::to_file(path.into());
    }
    log::watch_panics();
    let stop = data_dir()?.join("stop");
    let _ = std::fs::remove_file(&stop);
    toasts::allowed()?;
    let mut app = app(cfg, key()?)?;
    app.outbox = Some(Notify::new());
    let app = Arc::new(app);
    note(format!("trợ lý {} đã chạy", env!("CARGO_PKG_VERSION")));
    guard(&app);
    // Before anything else, so that nothing is taken up for the assistant while it may not work.
    report("xem Claude", app.claude_look().await.map(drop));
    let a = app.clone();
    keep("xem Claude", move || gate::watch(a.clone()));
    // Before Slack and the notifications: of the owner's computers only one takes in work.
    match twins::start(&app, twins::Setup::real()) {
        Ok(_) => {
            let a = app.clone();
            keep("máy của bạn", move || twins::run(a.clone()));
            let a = app.clone();
            keep("nối thẳng", move || direct::run(a.clone()));
        }
        Err(e) => report("máy của bạn", Err(e)),
    }
    let a = app.clone();
    keep("gửi tới điện thoại", move || { let a = a.clone(); async move { a.deliver().await } });
    // First, so that it does not take what arrives from now on for interrupted work.
    let cut_off = log::caught(app.recover_now()).await.unwrap_or_else(|e| {
        report("khôi phục", Err(e));
        vec![]
    });
    let a = app.clone();
    start("khôi phục", async move { a.recover_triage(cut_off).await });
    let a = app.clone();
    keep("nhắc việc", move || clock(a.clone()));
    let a = app.clone();
    keep("tin chờ gửi", move || { let a = a.clone(); async move { loop {
        a.send_waiting().await?;
        tokio::time::sleep(Duration::from_secs(10)).await;
    } } });
    let a = app.clone();
    keep("thử lại", move || { let a = a.clone(); async move { loop {
        if a.assistant_on() {
            a.retry().await?;
            report("tự học", a.learn().await);
        }
        a.save_spend();
        tokio::time::sleep(Duration::from_secs(60)).await;
    } } });
    let a = app.clone();
    keep("đánh thức việc", move || { let a = a.clone(); async move { loop {
        if a.assistant_on() {
            for (id, why) in a.due().await? {
                let a = a.clone();
                start("làm tiếp", async move { a.wake(id, &why).await.map(drop) });
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    } } });
    let a = app.clone();
    keep("thông báo Windows", move || watch_toasts(a.clone()));
    let a = app.clone();
    keep("Slack", move || { let a = a.clone(); async move { a.slack_live().await } });
    if app.cfg.host {
        let l = match tokio::net::TcpListener::bind(("127.0.0.1", web::PORT)).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind("127.0.0.1:0").await?,
        };
        let l = Arc::new(l);
        let port = l.local_addr()?.port();
        app.db().set_meta("web_port", &port.to_string())?;
        let a = app.clone();
        keep("máy chủ", move || {
            let (a, l) = (a.clone(), l.clone());
            async move {
                let b = a.clone();
                home::serve(a, &l, Arc::new(move |v| take(b.clone(), v))).await
            }
        });
        let a = app.clone();
        keep("đường ra ngoài", move || home::keep_tunnel(a.clone(), port));
        let a = app.clone();
        keep("gửi thêm qua ntfy", move || { let a = a.clone(); async move { a.copy_out().await } });
    }
    let a = app.clone();
    keep("nối với điện thoại", move || watch_phone(a.clone()));
    let stopped = async {
        while !stop.exists() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    tokio::select! {
        () = stopped => { let _ = std::fs::remove_file(&stop); }
        _ = tokio::signal::ctrl_c() => {}
    }
    Ok(())
}

fn pair(renew: bool) -> Result<()> {
    let key = match key() {
        Ok(k) if !renew => k,
        _ => {
            let k = Key::generate();
            entry()?.set_password(&k.text())?;
            // The old position belongs to the old topic.
            let db = store::Db::open(&data_dir()?.join("assistant.db"))?;
            db.set_meta("phone", "all")?;
            db.unhost()?;
            k
        }
    };
    let relay = Config::load(&config_path()?)?.relay;
    // The address of this computer goes along, so that a new phone needs nobody else to find it.
    let home = store::Db::open(&data_dir()?.join("assistant.db"))?.meta("home_url")?.unwrap_or_default();
    let code = qrcode::QrCode::new(format!("deskdive1|{}|{relay}|{home}", key.text()))?;
    let picture = code
        .render::<qrcode::render::unicode::Dense1x2>()
        .dark_color(qrcode::render::unicode::Dense1x2::Light)
        .light_color(qrcode::render::unicode::Dense1x2::Dark)
        .build();
    println!("{picture}\nMở app DeskDive trên điện thoại, bấm \"Quét mã ghép\".");
    println!("Đừng chụp hay gửi mã này cho ai: có mã là điều khiển được trợ lý.");
    Ok(())
}

fn config_path() -> Result<PathBuf> {
    setup::current().context("chưa có cấu hình, hãy chạy: deskdive-assistant setup")
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = || Config::load(&config_path()?);
    match args.first().map(String::as_str) {
        Some("pair") => pair(args.get(1).is_some_and(|a| a == "new"))?,
        Some("web") => web_page(args.get(1).map(String::as_str)).await?,
        // The app asks the questions in its own window and hands the answers over here.
        Some("setup") if args.get(1).is_some_and(|a| a == "json") => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)?;
            let to = setup::writes_to().context("thiếu LOCALAPPDATA")?;
            setup::answers(&serde_json::from_str(&text)?, &to, setup::current().as_deref())?;
            // Without a phone the key has nobody to talk to, but messages to the owner are kept under it.
            if key().is_err() {
                entry()?.set_password(&Key::generate().text())?;
            }
            println!("{{\"ok\":true}}");
        }
        Some("doctor") if args.get(1).is_some_and(|a| a == "json") => {
            let path = setup::current();
            let cfg = path.as_deref().map(Config::load).transpose()?;
            let known = cfg.clone().unwrap_or_default();
            println!("{}", setup::Facts::look(&known, toasts::permitted(), Some(key().is_ok())).json(cfg.as_ref()));
        }
        Some("busy") => {
            let db = data_dir()?.join("assistant.db");
            let work = db.is_file() && store::Db::open(&db)?.at_work()?;
            println!("{}", if work || sender::working() { "busy" } else { "idle" });
        }
        Some("setup") => {
            let to = setup::writes_to().context("thiếu LOCALAPPDATA")?;
            let ask = |c: &Config| setup::Facts::look(c, toasts::allowed().is_ok(), None);
            setup::run(&mut std::io::stdin().lock(), &mut std::io::stdout(), &to, setup::current().as_deref(), ask)?;
        }
        Some("doctor") => {
            let path = config_path()?;
            println!("Cấu hình: {}", path.display());
            let cfg = Config::load(&path)?;
            print!("{}", setup::Facts::look(&cfg, toasts::permitted(), Some(key().is_ok())).words(&cfg));
        }
        Some("check") => {
            let cfg = cfg()?;
            let repos = cfg.scan();
            println!("{} repo:", repos.len());
            for r in &repos {
                println!("  {}", r.name);
            }
            for name in cfg.repos.keys().filter(|n| !repos.iter().any(|r| r.name == **n)) {
                println!("⚠️ [repos.\"{name}\"] không khớp repo nào");
            }
            match claude::find() {
                Ok(p) => println!("Claude: {}", p.display()),
                Err(_) => println!("Claude: chưa có trên máy, RSP chạy như Slack thường"),
            }
            toasts::allowed()?;
            println!("Thông báo: đọc được, đang có {} cái từ Slack", toasts::list(&cfg.notify_apps)?.len());
            app(cfg, key()?)?
                .phone
                .send(phone::TO_PHONE, &serde_json::json!({"type":"text","text":"🔔 Tin thử từ máy tính."}))
                .await?;
            println!("Điện thoại: đã gửi tin thử, bạn xem app có hiện không.");
        }
        Some("try") if args.len() > 1 => {
            let a = app(cfg()?, Key::generate())?;
            let dir = a.data.join("try");
            std::fs::create_dir_all(&dir)?;
            let t = store::Task { sender: "thử".into(), channel: "phone".into(), context: args[1..].join(" "), ..Default::default() };
            println!("{}", serde_json::to_string_pretty(&a.ask_triage(&t, &dir).await?)?);
        }
        Some("try-send") if args.len() > 1 => {
            sender::send(&sender::To { name: args[1..].join(" "), ..Default::default() }, "Tin thử của DeskDive (không gửi)", false)?;
            println!("Được: đã mở đúng người, gõ đúng chữ và xoá đi. Chưa gửi gì.");
        }
        Some("join") if args.len() == 3 => {
            let (from, into) = (args[1].parse()?, args[2].parse()?);
            app(cfg()?, key()?)?.join(from, into).await?;
            println!("Đã gộp việc #{from} vào việc #{into}.");
        }
        Some("try-task") if args.len() == 2 => {
            let a = app(cfg()?, key()?)?;
            let t = a.db.lock().unwrap().get(args[1].parse()?)?;
            let to = a.address(&t)?;
            println!("{to:?}");
            sender::send(&to, &t.draft, false)?;
            println!("Được: đúng chỗ, đúng chữ{}, đã xoá. Chưa gửi gì.", if to.file.is_some() { ", file tải lên xong" } else { "" });
        }
        Some("try-thread") if args.len() == 2 => {
            let a = app(cfg()?, key()?)?;
            let mut t = a.db.lock().unwrap().get(args[1].parse()?)?;
            a.locate(&mut t)?;
            println!("Thread ở {}, dưới tin: {}", t.target, t.quote);
            sender::send(&a.address(&t)?, "@[ABC] Thử ơi, tin thử của DeskDive (không gửi):\n\n• dòng một: 20:36\n• dòng hai\n\nBước:\n1. một\n2. hai", false)?;
            println!("Được: đã mở đúng thread, gõ đúng chữ và xoá đi. Chưa gửi gì.");
        }
        Some("send") if args.len() == 2 => {
            let a = app(cfg()?, key()?)?;
            let mut t = a.db.lock().unwrap().get(args[1].parse()?)?;
            a.locate(&mut t)?;
            println!("Gửi cho {}:\n{}", t.target, t.draft);
            a.on_action(t.id, t.rev, "send").await?;
            let left = a.db.lock().unwrap().get(t.id)?.draft;
            println!("{}", if left.is_empty() { "Đã gửi." } else { "CHƯA gửi được, lý do ở trong app." });
        }
        // Started by Claude Code for a session of the assistant.
        Some("hands") => hands::pass().await?,
        Some("run") => {
            alone()?;
            let end = run(cfg()?).await;
            if let Err(e) = &end {
                note(format!("trợ lý dừng: {}", brief(e)));
            }
            // A thread that waits for Windows would keep the ended program there for good, beside the next one.
            std::process::exit(i32::from(end.is_err()));
        }
        Some("start") => {
            alone()?;
            key()?;
            cfg()?;
            if lock()?.is_none() {
                println!("Trợ lý đang chạy rồi.");
                return Ok(());
            }
            let log = File::options().create(true).append(true).open(data_dir()?.join("assistant.log"))?;
            std::process::Command::new(std::env::current_exe()?)
                .arg("run")
                .env(LOG, data_dir()?.join("assistant.log"))
                .stdin(std::process::Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .creation_flags(claude::NO_WINDOW)
                .spawn()?;
            println!("Đã chạy nền. Log: {}", data_dir()?.join("assistant.log").display());
        }
        Some("stop") => {
            if lock()?.is_some() {
                println!("Trợ lý không chạy.");
                return Ok(());
            }
            std::fs::write(data_dir()?.join("stop"), "")?;
            println!("Đang dừng.");
        }
        Some("status") => {
            println!("{}", if lock()?.is_none() { "Đang chạy." } else { "Không chạy." });
        }
        Some("autostart") => {
            let mut c = std::process::Command::new("reg");
            match args.get(1).map(String::as_str) {
                Some("on") => {
                    let cmd = format!("\"{}\" start", std::env::current_exe()?.display());
                    c.args(["add", RUN_KEY, "/v", "DeskDiveAssistant", "/t", "REG_SZ", "/f", "/d", &cmd]);
                }
                Some("off") => {
                    c.args(["delete", RUN_KEY, "/v", "DeskDiveAssistant", "/f"]);
                }
                _ => bail!("dùng: autostart on|off"),
            }
            if !c.status()?.success() {
                bail!("không đổi được cài đặt tự chạy");
            }
        }
        _ => println!("{HELP}"),
    }
    Ok(())
}
