//! RSP: the assistant's page in a window of its own, with an icon beside the clock, Windows notifications, the first
//! questions on a new computer, and new versions at a click.
#![windows_subsystem = "windows"]
mod install;
mod sys;
mod update;

use serde_json::{Value, json};
use std::{fs, sync::{Arc, Mutex}, thread, time::{Duration, Instant}};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Icon, Window, WindowBuilder},
};
use tray_icon::{TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem}};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

const FACE: &[u8] = include_bytes!("../icon.rgba");
const SETUP: &str = include_str!("setup.html");
/// Given to every page of this window before its own script. Pages only come from this computer.
const BRIDGE: &str = "window.RSP={ask:(what,v)=>window.ipc.postMessage(JSON.stringify({...(v||{}),what})),told:(v)=>window.RSP.ask('told',v)};";

enum Do {
    Show,
    Quit,
    Page(Value),
    Load(String),
    Setup(&'static str),
    Tell(String),
    Go(String),
    Title(String),
    Menu(String),
    News,
}

#[derive(Default)]
struct Shared {
    /// The page that is shown, or empty while there is none.
    link: String,
    new: Option<update::New>,
    /// What the update button says; empty without a new version.
    word: String,
    updating: bool,
    /// Setup is on screen and wants to know what this computer has.
    asking: bool,
}

type State = Arc<Mutex<Shared>>;
type Post = EventLoopProxy<Do>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let done = if has("--uninstall") {
        install::remove()
    } else if install::packed() && !install::placed() {
        if install::settled() && !has("--update") { install::open(&install::place()) } else { install::run(has("--now")) }
    } else {
        window(has("--quiet"))
    };
    if let Err(e) = done {
        sys::tell(&e.to_string());
    }
}

fn face(dot: bool) -> Vec<u8> {
    let mut all = FACE.to_vec();
    if dot {
        for (i, p) in all.chunks_exact_mut(4).enumerate() {
            let (x, y) = ((i % 64) as i32 - 48, (i / 64) as i32 - 16);
            if x * x + y * y < 14 * 14 {
                p.copy_from_slice(&[0xE5, 0x3E, 0x3E, 0xFF]);
            }
        }
    }
    all
}

/// Only a dot, for the corner of the button in the taskbar.
fn dot() -> Option<Icon> {
    let mut all = vec![0; 32 * 32 * 4];
    for (i, p) in all.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % 32) as i32 - 16, (i / 32) as i32 - 16);
        if x * x + y * y < 15 * 15 {
            p.copy_from_slice(&[0xE5, 0x3E, 0x3E, 0xFF]);
        }
    }
    Icon::from_rgba(all, 32, 32).ok()
}

fn toast(post: &Post, title: &str, body: &str, to: &str) {
    let (post, to) = (post.clone(), to.to_string());
    let _ = tauri_winrt_notification::Toast::new("RSP").title(title).text1(body).on_activated(move |_| {
        let _ = post.send_event(Do::Go(to.clone()));
        Ok(())
    }).show();
}

/// Where the window was. A place on a screen that is gone does not count.
fn before() -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>, bool)> {
    let v: Value = serde_json::from_slice(&fs::read(sys::home().join("window.json")).ok()?).ok()?;
    let n = |k: &str| v[k].as_i64().and_then(|x| i32::try_from(x).ok());
    let (w, h) = (n("w")?, n("h")?);
    (w > 300 && h > 300).then_some((PhysicalPosition::new(n("x")?, n("y")?), PhysicalSize::new(w as u32, h as u32), v["max"] == true))
}

fn keep(w: &Window) {
    if w.is_minimized() || !w.is_visible() {
        return;
    }
    let (max, old) = (w.is_maximized(), before());
    let (at, size) = match (w.outer_position(), old) {
        (_, Some((at, size, _))) if max => (at, size),
        (Ok(at), _) => (at, w.inner_size()),
        _ => return,
    };
    let _ = fs::write(sys::home().join("window.json"), json!({"x":at.x,"y":at.y,"w":size.width,"h":size.height,"max":max}).to_string());
}

fn window(quiet: bool) -> sys::Result<()> {
    let events = EventLoopBuilder::<Do>::with_user_event().build();
    let post = events.create_proxy();
    let (a, b) = (post.clone(), post.clone());
    if !sys::only_one(move || drop(a.send_event(Do::Show)), move || drop(b.send_event(Do::Quit))) {
        return Ok(());
    }
    fs::create_dir_all(sys::home())?;
    let mut w = WindowBuilder::new().with_title("RSP").with_inner_size(LogicalSize::new(1240.0, 800.0)).with_min_inner_size(LogicalSize::new(380.0, 480.0))
        .with_window_icon(Icon::from_rgba(FACE.to_vec(), 64, 64).ok()).with_visible(false);
    if let Some((at, size, max)) = before() {
        let there = events.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            at.x + 100 > p.x && at.y + 20 > p.y && at.x + 100 < p.x + s.width as i32 && at.y + 20 < p.y + s.height as i32
        });
        w = w.with_inner_size(size).with_maximized(max);
        if there {
            w = w.with_position(at);
        }
    }
    let w = w.build(&events)?;

    let state = State::default();
    let mut store = WebContext::new(Some(sys::home().join("cua-so")));
    let (say, name, at) = (post.clone(), post.clone(), state.clone());
    let page = WebViewBuilder::new_with_web_context(&mut store)
        .with_initialization_script(BRIDGE).with_hotkeys_zoom(true).with_clipboard(true).with_devtools(cfg!(debug_assertions)).with_background_color((250, 249, 245, 255))
        .with_ipc_handler(move |r| if let Ok(v) = serde_json::from_str(r.body()) { let _ = say.send_event(Do::Page(v)); })
        .with_document_title_changed_handler(move |t| drop(name.send_event(Do::Title(t))))
        // Nothing but the assistant's page and the questions of this app is ever shown here.
        .with_navigation_handler(move |url| {
            let link = at.lock().unwrap().link.clone();
            let own = url.starts_with("about:") || url.starts_with("data:text/html") || url.starts_with("blob:http://127.0.0.1:") || !link.is_empty() && url.split('#').next() == link.split('#').next();
            if !own {
                sys::browse(&url);
            }
            own
        })
        .with_new_window_req_handler(|url, _| { sys::browse(&url); NewWindowResponse::Deny })
        .with_html(SETUP).build(&w)?;

    let menu = Menu::new();
    let (show, again, fresh, quit) = (MenuItem::with_id("show", "Mở RSP", true, None), MenuItem::with_id("reload", "Tải lại trang", true, None), MenuItem::with_id("update", "Tìm bản mới", true, None), MenuItem::with_id("quit", "Thoát cửa sổ (trợ lý vẫn chạy)", true, None));
    let login = CheckMenuItem::with_id("login", "Mở cùng Windows", true, install::at_login(), None);
    menu.append_items(&[&show, &again, &fresh, &login, &PredefinedMenuItem::separator(), &quit])?;
    let tray = TrayIconBuilder::new().with_tooltip("RSP").with_icon(tray_icon::Icon::from_rgba(face(false), 64, 64)?).with_menu(Box::new(menu)).with_menu_on_left_click(false).build()?;
    let p = post.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| drop(p.send_event(Do::Menu(e.id.0))))));
    let p = post.clone();
    TrayIconEvent::set_event_handler(Some(move |e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { let _ = p.send_event(Do::Show); }));

    if quiet {
        let _ = page.set_visible(false);
    } else {
        w.set_visible(true);
        w.set_focus();
    }
    watch(post.clone(), state.clone());
    look(post.clone(), state.clone());

    let mut hinted = sys::home().join("window.json").exists();
    let (mut mode, mut go) = ("wait", String::new());
    events.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        let front = || {
            w.set_visible(true);
            let _ = page.set_visible(true);
            w.set_minimized(false);
            w.set_focus();
            let _ = page.focus();
        };
        let run = |f: &str, v: &Value| drop(page.evaluate_script(&format!("window.RSP&&window.RSP.{f}&&window.RSP.{f}({v})")));
        match e {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                keep(&w);
                w.set_visible(false);
                // Hidden, the page must not take messages for read.
                let _ = page.set_visible(false);
                if !hinted {
                    hinted = true;
                    toast(&post, "RSP vẫn chạy", "Bấm icon cạnh đồng hồ để mở lại.", "");
                }
            }
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => { let _ = page.set_visible(w.is_visible() && !w.is_minimized()); }
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } => { let _ = page.focus(); }
            Event::UserEvent(what) => match what {
                Do::Show => front(),
                Do::Quit => { keep(&w); *flow = ControlFlow::Exit; }
                Do::Setup(m) => {
                    mode = m;
                    state.lock().unwrap().asking = m == "ask";
                    run("mode", &json!(m));
                }
                Do::Load(url) => {
                    mode = "page";
                    { let mut s = state.lock().unwrap(); s.link = url.clone(); s.asking = false; }
                    let _ = page.load_url(&url);
                }
                Do::Tell(x) => run("said", &json!(x)),
                Do::Go(to) => {
                    front();
                    if mode == "page" && !to.is_empty() { run("go", &json!(to)); } else { go = to; }
                }
                Do::Title(t) => {
                    let n = t.strip_prefix('(').is_some();
                    w.set_title(if t.is_empty() || t == "about:blank" { "RSP" } else { &t });
                    w.set_overlay_icon(if n { dot() } else { None }.as_ref());
                    let _ = tray.set_icon(tray_icon::Icon::from_rgba(face(n), 64, 64).ok());
                    let _ = tray.set_tooltip(Some(if n { format!("{} cần bạn", t.replace(") RSP", ")")) } else { "RSP".into() }));
                }
                Do::News => {
                    let s = state.lock().unwrap();
                    fresh.set_text(if s.word.is_empty() { "Tìm bản mới" } else { &s.word });
                    run("news", &json!(s.word));
                }
                Do::Menu(id) => match id.as_str() {
                    "show" => front(),
                    "reload" => {
                        let link = state.lock().unwrap().link.clone();
                        if link.is_empty() { front(); } else { let _ = page.load_url(&link); }
                    }
                    "login" => install::set_login(login.is_checked()),
                    "update" => take(post.clone(), state.clone(), true),
                    _ => { let _ = post.send_event(Do::Quit); }
                },
                Do::Page(v) => match v["what"].as_str().unwrap_or("") {
                    // The page is there and listens.
                    "hello" => {
                        run("news", &json!(state.lock().unwrap().word));
                        if !go.is_empty() { run("go", &json!(std::mem::take(&mut go))); }
                    }
                    "setup" => run("mode", &json!(mode)),
                    "told" if v["slack"] != true || !sys::program("slack.exe") => toast(&post, v["title"].as_str().unwrap_or("RSP"), v["body"].as_str().unwrap_or(""), v["to"].as_str().unwrap_or("")),
                    "update" => take(post.clone(), state.clone(), false),
                    "folder" => {
                        if let Some(d) = rfd::FileDialog::new().set_parent(&w).pick_folder() { run("folder", &json!(d.display().to_string())); }
                    }
                    "save" => {
                        let (post, v) = (post.clone(), v.clone());
                        thread::spawn(move || {
                            let said = sys::ask(&["setup", "json"], Some(&v["answers"].to_string()));
                            if let Err(e) = said {
                                let _ = post.send_event(Do::Tell(e.to_string()));
                                return;
                            }
                            let _ = post.send_event(Do::Setup("wait"));
                            if !install::start() {
                                let _ = post.send_event(Do::Setup("stuck"));
                            }
                        });
                    }
                    "get" => get(v["which"].as_str().unwrap_or("")),
                    "log" => { let _ = std::process::Command::new("notepad").arg(sys::home().join("assistant.log")).spawn(); }
                    _ => {}
                },
            },
            _ => {}
        }
    })
}

/// Things that come from elsewhere are fetched by their own makers' installers, in a window the owner sees.
fn get(which: &str) {
    let command = match which {
        "claude" => "irm https://claude.ai/install.ps1 | iex",
        "signin" => "$c=(Get-ChildItem \"$env:USERPROFILE\\.vscode\\extensions\\anthropic.claude-code-*\\resources\\native-binary\\claude.exe\",\"$env:USERPROFILE\\.local\\bin\\claude.exe\" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1); if($c){& $c.FullName auth login}else{claude auth login}",
        "cloudflared" => "winget install --id Cloudflare.cloudflared",
        "git" => "winget install --id Git.Git",
        "toasts" => return sys::browse("ms-settings:privacy-notifications"),
        _ => return,
    };
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &format!("{command}; Write-Host ''; Read-Host 'Xong. Bấm Enter để đóng'")]).spawn();
}

/// Keeps the assistant running and its page on screen.
fn watch(post: Post, state: State) {
    thread::spawn(move || {
        if cfg!(debug_assertions) && let Ok(link) = std::env::var("RSP_LINK") {
            thread::sleep(Duration::from_secs(1));
            let _ = post.send_event(Do::Load(link));
            return;
        }
        let set = || sys::ask(&["doctor", "json"], None).ok().and_then(|x| serde_json::from_str::<Value>(&x).ok());
        let (mut tried, mut shown) = (None::<Instant>, "");
        loop {
            let up = install::running();
            if !up && !sys::home().join("config.toml").exists() {
                let facts = set();
                if facts.as_ref().is_some_and(|f| f["set"] != true) {
                    if shown != "ask" {
                        shown = "ask";
                        let _ = post.send_event(Do::Setup("ask"));
                    }
                    let _ = post.send_event(Do::Tell(json!({"facts":facts}).to_string()));
                    thread::sleep(Duration::from_secs(4));
                    continue;
                }
            }
            if !up && !state.lock().unwrap().updating && tried.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                tried = Some(Instant::now());
                if state.lock().unwrap().link.is_empty() {
                    shown = "wait";
                    let _ = post.send_event(Do::Setup("wait"));
                }
                if !install::start() && state.lock().unwrap().link.is_empty() {
                    shown = "stuck";
                    let _ = post.send_event(Do::Setup("stuck"));
                }
            }
            if (up || install::running()) && (state.lock().unwrap().link.is_empty() || tried.take().is_some()) && let Some(link) = sys::link() && state.lock().unwrap().link != link {
                shown = "page";
                let _ = post.send_event(Do::Load(link));
            }
            thread::sleep(Duration::from_secs(3));
        }
    });
}

/// Looks for a new version soon after the start and then every hour.
fn look(post: Post, state: State) {
    if !install::packed() {
        return;
    }
    thread::spawn(move || {
        install::tidy();
        thread::sleep(Duration::from_secs(20));
        let mut told = String::new();
        loop {
            if let Some(new) = update::look() {
                let v = new.version.clone();
                found(&post, &state, new);
                if told != v {
                    toast(&post, "RSP có bản mới", &format!("Bản {v} đã sẵn sàng. Mở RSP rồi bấm Cập nhật."), "");
                    told = v;
                }
            }
            thread::sleep(Duration::from_secs(3600));
        }
    });
}

fn found(post: &Post, state: &State, new: update::New) {
    let mut s = state.lock().unwrap();
    if !s.updating {
        s.word = format!("Cập nhật bản {}", new.version);
        s.new = Some(new);
        let _ = post.send_event(Do::News);
    }
}

/// The owner wants the new version: downloads it, waits until no work would be cut off, and hands over to it.
fn take(post: Post, state: State, asked: bool) {
    {
        let mut s = state.lock().unwrap();
        if s.updating {
            return;
        }
        s.updating = s.new.is_some();
    }
    thread::spawn(move || {
        let word = |x: &str| { state.lock().unwrap().word = x.into(); let _ = post.send_event(Do::News); };
        let Some(new) = state.lock().unwrap().new.clone() else {
            match update::look() {
                Some(new) => found(&post, &state, new),
                None if asked => toast(&post, "RSP", &format!("Bạn đang dùng bản mới nhất ({}).", env!("CARGO_PKG_VERSION")), ""),
                None => {}
            }
            return;
        };
        word("Đang tải bản mới…");
        let ready = update::fetch(&new).and_then(|file| {
            // Work in progress comes first. The button says so meanwhile.
            while install::busy() {
                word("Đã tải, chờ việc đang chạy xong…");
                thread::sleep(Duration::from_secs(5));
            }
            word("Đang cập nhật…");
            std::process::Command::new(file).args(["--update", "--now"]).spawn()?;
            Ok(())
        });
        if let Err(e) = ready {
            toast(&post, "Chưa cập nhật được", &e.to_string(), "");
            state.lock().unwrap().updating = false;
            word(&format!("Cập nhật bản {}", new.version));
        }
    });
}
