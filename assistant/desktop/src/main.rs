//! RSP: the assistant's page in one window, with an icon beside the clock, Windows notifications, the first questions
//! on a new computer, the sign-in to Slack, a bubble on the desktop and new versions at a click.
#![windows_subsystem = "windows"]
mod bubble;
mod install;
mod line;
mod signin;
mod sys;
mod update;

use bubble::Bubble;
use serde_json::{Map, Value, json};
use signin::{SignIn, Step, origin};
use std::{
    fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Icon, Window, WindowBuilder, WindowId},
};
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent, MouseButton, MouseButtonState, menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem}};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

const FACE: &[u8] = include_bytes!("../icon.rgba");
const SETUP: &str = include_str!("setup.html");
/// Given to every page of the window before its own script. Pages only come from this computer or the one it joined.
const BRIDGE: &str = "window.RSP={ask:(what,v)=>window.ipc.postMessage(JSON.stringify({...(v||{}),what})),told:(v)=>window.RSP.ask('told',v)};";
/// The same for the page beside the bubble, which Esc closes when the page itself has no use for the key.
const BUBBLE_BRIDGE: &str = "window.RSP={bubble:true,ask:(what,v)=>window.ipc.postMessage(JSON.stringify({...(v||{}),what})),told:(v)=>window.RSP.ask('told',v)};\
addEventListener('keydown',(e)=>{if(e.key==='Escape'&&!e.defaultPrevented)window.RSP.ask('close')});";
const SHARE: &str = "Ai có mã này thì điều khiển được trợ lý trên máy này: đọc tin nhắn, chạy lệnh, sửa file.\n\nChỉ dán mã vào máy của chính bạn. Lấy mã và chép vào bộ nhớ tạm?";
/// How often new versions are looked for, and after how long opening the window looks again.
const EVERY: Duration = Duration::from_secs(30 * 60);
const AGAIN: Duration = Duration::from_secs(10 * 60);

/// A further window: its page knows that notifications, calls and the bubble belong to the first one. Answers reach it too.
const EXTRA_BRIDGE: &str = "window.RSP={extra:true,ask:(what,v)=>{if(what!=='hello')window.ipc.postMessage(JSON.stringify({...(v||{}),what}))},told(){}};";
/// How many further windows there may be.
const WINDOWS: usize = 5;

/// Which page is made.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Main,
    Pop,
    Extra(WindowId),
}

/// A further window. The page goes first when it closes.
struct Extra {
    view: WebView,
    win: Window,
}

enum Do {
    Show,
    /// The title of a further window.
    Named(WindowId, String),
    Quit,
    /// A message of the assistant's page; true when it came from the page beside the bubble.
    Page(bool, Value),
    Load(String),
    Setup(&'static str),
    Tell(String),
    Go(String),
    Title(String),
    Menu(String),
    News,
    /// A new version is known; true when its notes are to be shown now.
    Fresh(bool),
    /// The list of versions is known.
    Versions,
    /// This version was taken since the last start, with what it brought.
    Updated(Value),
    SignIn(Step),
    /// An order of the assistant for Slack's page, as a script.
    Line(String),
    Bubble(String),
    Tick,
    Remote(bool),
    Leave,
    /// What the owner chose in a folder or file dialog, for the window's page.
    Picked(Value),
}

#[derive(Default)]
struct Shared {
    /// The page of the window, or empty while there is none.
    link: String,
    new: Option<update::New>,
    /// The last versions, the newest first.
    notes: Vec<update::Note>,
    /// When versions were last looked for.
    looked: Option<Instant>,
    /// What the update button says; empty without a new version.
    word: String,
    updating: bool,
    /// Setup is on screen and wants to know what this computer has.
    asking: bool,
    /// This computer controls the assistant of another one.
    remote: bool,
    /// The page said hello since it was loaded, at `since`.
    heard: bool,
    since: Option<Instant>,
    /// A folder or file dialog is open. One at a time.
    picking: bool,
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

fn note(title: &str, body: &str, then: impl Fn() + Send + 'static) {
    let _ = tauri_winrt_notification::Toast::new("RSP").title(title).text1(body).on_activated(move |_| {
        then();
        Ok(())
    }).show();
}

fn toast(post: &Post, title: &str, body: &str, to: &str) {
    let (post, to) = (post.clone(), to.to_string());
    note(title, body, move || drop(post.send_event(Do::Go(to.clone()))));
}

fn saved() -> Map<String, Value> {
    fs::read(sys::home().join("window.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn remember(pairs: &[(&str, Value)]) {
    let mut all = saved();
    for (k, v) in pairs {
        all.insert(k.to_string(), v.clone());
    }
    let _ = fs::write(sys::home().join("window.json"), Value::Object(all).to_string());
}

/// Where the window was. A place on a screen that is gone does not count.
fn before() -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>, bool)> {
    let v = saved();
    let n = |k: &str| v.get(k).and_then(Value::as_i64).and_then(|x| i32::try_from(x).ok());
    let (w, h) = (n("w")?, n("h")?);
    (w > 300 && h > 300).then_some((PhysicalPosition::new(n("x")?, n("y")?), PhysicalSize::new(w as u32, h as u32), v.get("max") == Some(&Value::Bool(true))))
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
    remember(&[("x", json!(at.x)), ("y", json!(at.y)), ("w", json!(size.width)), ("h", json!(size.height)), ("max", json!(max))]);
}

/// The number of things that wait, as the page's title begins: "(3) RSP" gives "3".
fn waiting(title: &str) -> String {
    title.strip_prefix('(').and_then(|r| r.split_once(')')).map(|(n, _)| n).filter(|n| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit() || b == b'+')).unwrap_or("").to_string()
}

fn badge(w: &Window, tray: &TrayIcon, page: &str) {
    let n = page.starts_with('(');
    w.set_overlay_icon(if n { dot() } else { None }.as_ref());
    let _ = tray.set_icon(tray_icon::Icon::from_rgba(face(n), 64, 64).ok());
    let _ = tray.set_tooltip(Some(if n { format!("{} cần bạn", page.replace(") RSP", ")")) } else { "RSP".into() }));
}

fn run(view: &WebView, f: &str, v: &Value) {
    let _ = view.evaluate_script(&format!("window.RSP&&window.RSP.{f}&&window.RSP.{f}({v})"));
}

/// The same to the window's page and to the one beside the bubble.
fn all(page: &WebView, bub: &Option<Bubble>, more: &[Extra], f: &str, v: &Value) {
    run(page, f, v);
    for x in more {
        run(&x.view, f, v);
    }
    if let Some(p) = bub.as_ref().and_then(|b| b.pop.as_ref()) {
        run(&p.view, f, v);
    }
}

fn covered(sign: &Option<SignIn>) -> bool {
    sign.as_ref().is_some_and(|s| s.shown)
}

/// The page fills the window, except while Slack's sign-in covers it. Hidden pages know they are hidden.
fn lay(w: &Window, page: &WebView, sign: &Option<SignIn>) {
    let on = w.is_visible() && !w.is_minimized();
    let size = w.inner_size();
    let _ = page.set_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() });
    let _ = page.set_visible(on && !covered(sign));
    if let Some(s) = sign {
        s.lay(w);
    }
}

fn focus(page: &WebView, sign: &Option<SignIn>) {
    match sign {
        Some(s) if s.shown => s.focus(),
        _ => { let _ = page.focus(); }
    }
}

fn front(w: &Window, page: &WebView, sign: &Option<SignIn>) {
    w.set_visible(true);
    w.set_minimized(false);
    lay(w, page, sign);
    w.set_focus();
    focus(page, sign);
}

/// Versions are looked for again when the window is opened and the last look is a while ago.
fn again(state: &State, look: &mpsc::Sender<()>) {
    if state.lock().unwrap().looked.is_some_and(|t| t.elapsed() > AGAIN) {
        let _ = look.send(());
    }
}


/// The assistant's page, in the window or beside the bubble. Nothing but that page and the questions of this app is
/// ever shown there. On a computer that controls another one, that is the other one's page, from its own origin.
fn page<'a>(store: &'a mut WebContext, kind: Kind, post: &Post, state: &State) -> WebViewBuilder<'a> {
    let (say, name, at) = (post.clone(), post.clone(), state.clone());
    let pop = kind == Kind::Pop;
    let b = WebViewBuilder::new_with_web_context(store)
        .with_initialization_script(match kind { Kind::Main => BRIDGE, Kind::Pop => BUBBLE_BRIDGE, Kind::Extra(_) => EXTRA_BRIDGE }).with_hotkeys_zoom(true).with_clipboard(true).with_devtools(cfg!(debug_assertions))
        .with_background_color((250, 249, 245, 255))
        .with_ipc_handler(move |r| if let Ok(v) = serde_json::from_str(r.body()) { let _ = say.send_event(Do::Page(pop, v)); })
        .with_navigation_handler(move |url| {
            let (link, remote) = { let s = at.lock().unwrap(); (s.link.clone(), s.remote) };
            let mine = !link.is_empty() && (url.split('#').next() == link.split('#').next() || remote && origin(&url) == origin(&link) || url.starts_with(&format!("blob:{}/", origin(&link))));
            let own = url.starts_with("about:") || !pop && url.starts_with("data:text/html") || url.starts_with("blob:http://127.0.0.1:") || mine;
            if !own {
                sys::browse(&url);
            }
            own
        })
        .with_new_window_req_handler(|url, _| { sys::browse(&url); NewWindowResponse::Deny })
        // Calls need the microphone and the screen picker; nothing else is given.
        .with_permission_handler(bubble::allow)
        // wry hides WebView2's own download list, so a finished file is told in Windows instead.
        .with_download_completed_handler(|_, path, ok| if ok && let Some(path) = path { got(path) });
    match kind {
        Kind::Pop => b,
        Kind::Main => b.with_document_title_changed_handler(move |t| drop(name.send_event(Do::Title(t)))),
        Kind::Extra(id) => b.with_document_title_changed_handler(move |t| drop(name.send_event(Do::Named(id, t)))),
    }
}

/// The address of a further window: the key, then the place, which the page takes apart. None for a place that is none.
fn place(link: &str, to: &str) -> Option<String> {
    let fine = !to.is_empty() && to.len() < 200 && to.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-%".contains(&b));
    (fine && link.contains('#')).then(|| format!("{link}/{to}"))
}

fn fill(x: &Extra) {
    let size = x.win.inner_size();
    let _ = x.view.set_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(size.width, size.height).into() });
}

/// Another window on the same assistant, a step beside the one before.
fn another(target: &tao::event_loop::EventLoopWindowTarget<Do>, near: &Window, store: &mut WebContext, post: &Post, state: &State, url: &str) -> sys::Result<Extra> {
    let mut b = WindowBuilder::new().with_title("RSP").with_inner_size(LogicalSize::new(820.0, 720.0)).with_min_inner_size(LogicalSize::new(360.0, 420.0))
        .with_window_icon(Icon::from_rgba(FACE.to_vec(), 64, 64).ok());
    if let Ok(at) = near.outer_position() && !near.is_minimized() && at.x > -30000 {
        b = b.with_position(PhysicalPosition::new(at.x + 48, at.y + 48));
    }
    let win = b.build(target)?;
    let view = page(store, Kind::Extra(win.id()), post, state).with_bounds(Rect::default()).with_url(url).build_as_child(&win)?;
    let x = Extra { view, win };
    fill(&x);
    x.win.set_focus();
    let _ = x.view.focus();
    Ok(x)
}

fn window(quiet: bool) -> sys::Result<()> {
    let events = EventLoopBuilder::<Do>::with_user_event().build();
    let post = events.create_proxy();
    let (a, b) = (post.clone(), post.clone());
    // A trial runs beside the installed one.
    let trial = cfg!(debug_assertions) && std::env::var_os("RSP_LINK").is_some();
    if !trial && !sys::only_one(move || drop(a.send_event(Do::Show)), move || drop(b.send_event(Do::Quit))) {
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
    let main = page(&mut store, Kind::Main, &post, &state).with_bounds(Rect::default()).with_html(SETUP).build_as_child(&w)?;

    let mut was = saved();
    // From the time the window showed Slack and VS Code beside the panel.
    if ["code", "view", "wide"].iter().fold(false, |any, k| was.remove(*k).is_some() || any) {
        let _ = fs::write(sys::home().join("window.json"), Value::Object(was.clone()).to_string());
    }
    let bubbled = was.get("bubble") == Some(&Value::Bool(true));

    let menu = Menu::new();
    let (show, again_item, pair, fresh, quit) = (MenuItem::with_id("show", "Mở RSP", true, None), MenuItem::with_id("reload", "Tải lại trang", true, None), MenuItem::with_id("pair", "Lấy mã cho máy khác", true, None), MenuItem::with_id("update", "Tìm bản mới", true, None), MenuItem::with_id("quit", "Thoát cửa sổ (trợ lý vẫn chạy)", true, None));
    let login = CheckMenuItem::with_id("login", "Mở cùng Windows", true, install::at_login(), None);
    let ball = CheckMenuItem::with_id("bubble", "Bong bóng trợ lý trên màn hình", true, bubbled, None);
    menu.append_items(&[&show, &again_item, &pair, &fresh, &ball, &login, &PredefinedMenuItem::separator(), &quit])?;
    let tray = TrayIconBuilder::new().with_tooltip("RSP").with_icon(tray_icon::Icon::from_rgba(face(false), 64, 64)?).with_menu(Box::new(menu)).with_menu_on_left_click(false).build()?;
    let p = post.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| drop(p.send_event(Do::Menu(e.id.0))))));
    let p = post.clone();
    TrayIconEvent::set_event_handler(Some(move |e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { let _ = p.send_event(Do::Show); }));

    let to_bubble = |post: &Post| { let p = post.clone(); move |what: String| drop(p.send_event(Do::Bubble(what))) };
    let mut bub: Option<Bubble> = None;
    if bubbled {
        set_bubble(&mut bub, true, &events, &mut store, w.hwnd(), "", to_bubble(&post));
    }
    let mut sign: Option<SignIn> = None;
    let tell = { let p = post.clone(); move |s: Step| drop(p.send_event(Do::SignIn(s))) };

    if !quiet {
        w.set_visible(true);
        w.set_focus();
    }
    let line = { let p = post.clone(); line::Line::start(move |x| drop(p.send_event(Do::Line(x)))) };
    // Signed in before: the page comes back out of sight and the line works at once.
    if was.get("slack") == Some(&Value::Bool(true)) && !sys::remote() {
        sign = SignIn::open(&w, &line, false, tell.clone()).ok();
    }
    lay(&w, &main, &sign);
    watch(post.clone(), state.clone());
    let looking = look(post.clone(), state.clone());
    updated(&post, &was);
    {
        let p = post.clone();
        thread::spawn(move || while p.send_event(Do::Tick).is_ok() { thread::sleep(Duration::from_millis(500)) });
    }

    let mut hinted = !was.is_empty();
    let (mut mode, mut go, mut title) = ("wait", String::new(), String::new());
    let (mut asked, mut news) = (false, None::<Value>);
    let mut more: Vec<Extra> = vec![];

    events.run(move |e, target, flow| {
        *flow = ControlFlow::Wait;
        match e {
            Event::WindowEvent { window_id, event, .. } if window_id != w.id() => {
                if let Some(i) = more.iter().position(|x| x.win.id() == window_id) {
                    match event {
                        WindowEvent::CloseRequested => drop(more.remove(i)),
                        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => fill(&more[i]),
                        WindowEvent::Focused(true) => { let _ = more[i].view.focus(); }
                        _ => {}
                    }
                    return;
                }
                let Some(b) = &mut bub else { return };
                let pop = b.pop_id() == Some(window_id);
                match event {
                    WindowEvent::Moved(_) if window_id == b.id() => b.moved(),
                    WindowEvent::Focused(on) if pop => if let Some(p) = &mut b.pop { p.blur = (!on).then(Instant::now); },
                    WindowEvent::CloseRequested if pop => b.close(),
                    _ => {}
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                keep(&w);
                w.set_visible(false);
                // Hidden, the page must not take messages for read.
                lay(&w, &main, &sign);
                if !hinted {
                    hinted = true;
                    toast(&post, "RSP vẫn chạy", "Bấm icon cạnh đồng hồ để mở lại.", "");
                }
            }
            Event::WindowEvent { event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, .. } => lay(&w, &main, &sign),
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } => focus(&main, &sign),
            Event::UserEvent(what) => match what {
                Do::Show => {
                    front(&w, &main, &sign);
                    again(&state, &looking);
                }
                Do::Named(id, t) => if let Some(x) = more.iter().find(|x| x.win.id() == id) { x.win.set_title(if t.is_empty() { "RSP" } else { &t }); },
                Do::Quit => { keep(&w); *flow = ControlFlow::Exit; }
                Do::Tick => {
                    if line.signed_in() && let Some(s) = &mut sign && s.shown {
                        s.show(false, &w);
                        remember(&[("slack", json!(true))]);
                        lay(&w, &main, &sign);
                        focus(&main, &sign);
                        linked(&main, &post, &json!({"ok":true,"title":"Đã nối Slack","body":"RSP đang lấy tin nhắn của bạn."}));
                    }
                    if let Some(b) = &mut bub {
                        if let Some(at) = b.settle() {
                            remember(&[("bubble_at", json!([at.0, at.1]))]);
                        }
                        let fg = sys::front();
                        b.show(fg == w.hwnd() || sys::full_screen());
                        let gone = b.pop.as_ref().is_some_and(|p| p.blur.is_some_and(|t| t.elapsed() > Duration::from_millis(300)) && fg != p.win.hwnd());
                        if gone {
                            b.close();
                        }
                    }
                }
                Do::Bubble(m) => if let Some(b) = &mut bub {
                    match m.as_str() {
                        "drag" => b.drag(),
                        "open" => {
                            let link = state.lock().unwrap().link.clone();
                            if mode != "page" || link.is_empty() {
                                front(&w, &main, &sign);
                            } else if b.toggle(target, page(&mut store, Kind::Pop, &post, &state).with_url(link)).is_err() {
                                toast(&post, "Chưa mở được trợ lý", "Bạn thử bấm lại nhé.", "");
                            }
                        }
                        _ => {}
                    }
                },
                Do::Setup(m) => {
                    mode = m;
                    state.lock().unwrap().asking = m == "ask";
                    run(&main, "mode", &json!(m));
                }
                Do::Load(url) => {
                    mode = "page";
                    {
                        let mut s = state.lock().unwrap();
                        s.link = url.clone();
                        s.asking = false;
                        s.heard = false;
                        s.since = Some(Instant::now());
                    }
                    let _ = main.load_url(&url);
                    for x in &more { let _ = x.view.load_url(&url); }
                    if let Some(b) = &mut bub { b.close(); }
                    lay(&w, &main, &sign);
                }
                Do::Leave => {
                    mode = "wait";
                    sign = None;
                    // It belonged to the other computer.
                    if let Some(b) = &mut bub { b.close(); }
                    more.clear();
                    let _ = main.load_html(SETUP);
                    lay(&w, &main, &sign);
                }
                Do::Remote(on) => pair.set_text(if on { "Thôi nối máy kia" } else { "Lấy mã cho máy khác" }),
                Do::Picked(v) => {
                    if v["busy"] != true { state.lock().unwrap().picking = false; }
                    // The setup page takes folders one by one, the assistant's page all at once.
                    if v["old"] == true {
                        for p in v["paths"].as_array().into_iter().flatten() { run(&main, "folder", p); }
                    } else {
                        run(&main, "picked", &v);
                        for x in &more { run(&x.view, "picked", &v); }
                    }
                }
                Do::Tell(x) => run(&main, "said", &json!(x)),
                Do::Go(to) => {
                    front(&w, &main, &sign);
                    if mode == "page" && !to.is_empty() { run(&main, "go", &json!(to)); } else { go = to; }
                }
                Do::Title(t) => {
                    w.set_title(if t.is_empty() || t == "about:blank" { "RSP" } else { &t });
                    badge(&w, &tray, &t);
                    if let Some(b) = &mut bub { b.count(&waiting(&t)); }
                    title = t;
                }
                Do::News => {
                    let s = state.lock().unwrap();
                    fresh.set_text(if s.word.is_empty() { "Tìm bản mới" } else { &s.word });
                    all(&main, &bub, &more, "news", &json!(s.word));
                }
                Do::Fresh(open) => {
                    let new = state.lock().unwrap().new.as_ref().map(update::New::json);
                    if let Some(mut v) = new {
                        if open {
                            front(&w, &main, &sign);
                            v["open"] = json!(true);
                        }
                        all(&main, &bub, &more, "fresh", &v);
                    }
                }
                Do::Versions => if std::mem::take(&mut asked) {
                    let v = json!(state.lock().unwrap().notes.iter().map(update::Note::json).collect::<Vec<_>>());
                    all(&main, &bub, &more, "versions", &v);
                },
                Do::Updated(v) => {
                    news = Some(v);
                    if state.lock().unwrap().heard { tell_updated(&main, &mut news); }
                }
                Do::SignIn(step) => match step {
                    Step::Home => if let Some(s) = &sign { s.home(); },
                    Step::Cancel => {
                        sign = None;
                        lay(&w, &main, &sign);
                        focus(&main, &sign);
                        run(&main, "linked", &json!({"ok":false}));
                    }
                },
                Do::Line(x) => if let Some(s) = &sign { s.order(&x); },
                Do::Menu(id) => match id.as_str() {
                    "show" => { front(&w, &main, &sign); again(&state, &looking); }
                    "reload" => {
                        let link = state.lock().unwrap().link.clone();
                        if link.is_empty() { front(&w, &main, &sign); } else { let _ = main.load_url(&link); }
                    }
                    "pair" => if state.lock().unwrap().remote { leave(post.clone(), state.clone()) } else { share(post.clone()) },
                    "login" => install::set_login(login.is_checked()),
                    "bubble" => {
                        let on = ball.is_checked();
                        set_bubble(&mut bub, on, target, &mut store, w.hwnd(), &title, to_bubble(&post));
                        ball.set_checked(bub.is_some());
                    }
                    "update" => take(post.clone(), state.clone(), true),
                    _ => { let _ = post.send_event(Do::Quit); }
                },

                Do::Page(pop, v) => {
                    let to = |f: &str, x: &Value| match bub.as_ref().and_then(|b| b.pop.as_ref()) {
                        Some(p) if pop => run(&p.view, f, x),
                        _ if pop => {}
                        _ => run(&main, f, x),
                    };
                    match v["what"].as_str().unwrap_or("") {
                        // The page is there and listens.
                        "hello" => {
                            let (word, new) = {
                                let mut s = state.lock().unwrap();
                                if !pop { s.heard = true; }
                                (s.word.clone(), s.new.as_ref().map(update::New::json))
                            };
                            to("news", &json!(word));
                            to("bubbled", &json!(bub.is_some()));
                            if let Some(new) = new { to("fresh", &new); }
                            if !pop {
                                if !go.is_empty() { run(&main, "go", &json!(std::mem::take(&mut go))); }
                                tell_updated(&main, &mut news);
                            }
                        }
                        "setup" if !pop => run(&main, "mode", &json!(mode)),
                        "told" if v["slack"] != true || !sys::program("slack.exe") => toast(&post, v["title"].as_str().unwrap_or("RSP"), v["body"].as_str().unwrap_or(""), v["to"].as_str().unwrap_or("")),
                        "go" => { let _ = post.send_event(Do::Go(v["to"].as_str().unwrap_or("").into())); }
                        "window" if !pop && mode == "page" => {
                            let url = place(&state.lock().unwrap().link, v["to"].as_str().unwrap_or("slack"));
                            if more.len() >= WINDOWS {
                                toast(&post, "Đã mở đủ cửa sổ", "Đóng bớt một cửa sổ rồi mở lại nhé.", "");
                            } else if let Some(url) = url {
                                match another(target, more.last().map_or(&w, |x| &x.win), &mut store, &post, &state, &url) {
                                    Ok(x) => more.push(x),
                                    Err(_) => toast(&post, "Chưa mở được cửa sổ", "Bạn thử lại nhé.", ""),
                                }
                            }
                        }
                        "close" if pop => if let Some(b) = &mut bub { b.close(); },
                        "link_slack" => {
                            if state.lock().unwrap().remote {
                                let body = "Máy này đang điều khiển trợ lý ở máy khác, nên Slack được nối ở máy kia.";
                                let v = json!({"ok":false,"far":true,"title":"Slack nối ở máy kia","body":body});
                                match bub.as_ref().and_then(|b| b.pop.as_ref()) {
                                    Some(p) if pop => linked(&p.view, &post, &v),
                                    _ => linked(&main, &post, &v),
                                }
                            } else {
                                if pop && let Some(b) = &mut bub { b.close(); }
                                if let Some(s) = &mut sign {
                                    s.show(true, &w);
                                } else {
                                    match SignIn::open(&w, &line, true, tell.clone()) {
                                        Ok(s) => sign = Some(s),
                                        Err(_) => toast(&post, "Chưa mở được Slack", "Bạn thử lại sau ít phút nhé.", ""),
                                    }
                                }
                                front(&w, &main, &sign);
                            }
                        }
                        "unlink_slack" if !pop => {
                            if let Some(s) = &sign { s.forget(); s.home(); }
                            line.moved("");
                            remember(&[("slack", json!(false))]);
                            lay(&w, &main, &sign);
                        }
                        "versions" => {
                            asked = true;
                            if state.lock().unwrap().notes.is_empty() {
                                let (p, s) = (post.clone(), state.clone());
                                thread::spawn(move || {
                                    if let Some(all) = update::releases() {
                                        s.lock().unwrap().notes = update::list(&all);
                                    }
                                    let _ = p.send_event(Do::Versions);
                                });
                            } else {
                                let _ = post.send_event(Do::Versions);
                            }
                        }
                        "bubble" => {
                            set_bubble(&mut bub, v["on"] == true, target, &mut store, w.hwnd(), &title, to_bubble(&post));
                            if let Some(b) = &mut bub { b.look(&v["look"]); }
                            ball.set_checked(bub.is_some());
                            all(&main, &bub, &more, "bubbled", &json!(bub.is_some()));
                        }
                        "join" if !pop => join(post.clone(), state.clone(), v["code"].as_str().unwrap_or("").trim().to_string()),
                        "login" if !pop => {
                            install::set_login(v["on"] == true);
                            login.set_checked(install::at_login());
                        }
                        // The keys changed: the assistant starts again with them and the page gets its new address.
                        "restart" if !pop && !state.lock().unwrap().remote => {
                            let post = post.clone();
                            thread::spawn(move || {
                                let _ = sys::ask(&["stop"], None);
                                let from = Instant::now();
                                while install::running() && from.elapsed() < Duration::from_secs(30) { thread::sleep(Duration::from_millis(300)); }
                                if install::start() && let Some(link) = sys::link() { let _ = post.send_event(Do::Load(link)); }
                            });
                        }
                        "leave" if !pop => leave(post.clone(), state.clone()),
                        "update" => take(post.clone(), state.clone(), false),
                        "folder" if !pop => pick(&post, &state, &json!({"id":"","kind":"folder","title":"Chọn thư mục code"}), true),
                        "pick" if !pop => pick(&post, &state, &v, false),
                        "save" if !pop => {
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
                        "get" if !pop => get(v["which"].as_str().unwrap_or("")),
                        "log" => { let _ = std::process::Command::new("notepad").arg(sys::home().join("assistant.log")).spawn(); }
                        _ => {}
                    }
                }
            },
            _ => {}
        }
    })
}

/// A folder or file dialog of Windows for the page, on a thread of its own so the window goes on working. Its answer
/// comes back as RSP.picked({id, paths}); a second one while the first is open is answered at once with `busy`.
/// `old`: the setup page, which hears of each folder through RSP.folder.
fn pick(post: &Post, state: &State, v: &Value, old: bool) {
    let id: String = v["id"].as_str().unwrap_or("").chars().take(100).collect();
    // The page of another computer would get paths of this one.
    if state.lock().unwrap().remote {
        let _ = post.send_event(Do::Picked(json!({"id":id,"paths":[],"busy":true,"far":true})));
        return;
    }
    if std::mem::replace(&mut state.lock().unwrap().picking, true) {
        if !old {
            let _ = post.send_event(Do::Picked(json!({"id":id,"paths":[],"busy":true})));
        }
        return;
    }
    let files = v["kind"] == "files";
    let title: String = v["title"].as_str().unwrap_or(if files { "Chọn file" } else { "Chọn thư mục" }).chars().take(200).collect();
    // Only plain extensions, a few of them.
    let types: Vec<String> = v["types"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| t.trim_start_matches('.').to_lowercase())
        .filter(|t| !t.is_empty() && t.len() <= 10 && t.bytes().all(|b| b.is_ascii_alphanumeric())).take(20).collect();
    let post = post.clone();
    thread::spawn(move || {
        let mut d = rfd::FileDialog::new().set_title(title.as_str());
        if files && !types.is_empty() {
            d = d.add_filter(types.join(", "), &types[..]);
        }
        let got = if files { d.pick_files() } else { d.pick_folders() }.unwrap_or_default();
        let paths: Vec<String> = got.iter().take(50).map(|p| p.display().to_string()).collect();
        let _ = post.send_event(Do::Picked(json!({"id":id,"paths":paths,"old":old})));
    });
}

/// Tells the page how the sign-in to Slack went, or Windows when the page has no ear for it.
fn linked(view: &WebView, post: &Post, v: &Value) {
    let (p, title, body) = (post.clone(), v["title"].as_str().unwrap_or("").to_string(), v["body"].as_str().unwrap_or("").to_string());
    let js = format!("(window.RSP&&window.RSP.linked)?(window.RSP.linked({v}),1):0");
    let _ = view.evaluate_script_with_callback(&js, move |r| if r.trim() != "1" && !title.is_empty() { toast(&p, &title, &body, "") });
}

/// Switches the bubble on or off, and keeps that for the next start.
fn set_bubble(bub: &mut Option<Bubble>, on: bool, target: &tao::event_loop::EventLoopWindowTarget<Do>, store: &mut WebContext, near: isize, title: &str, tell: impl Fn(String) + 'static) {
    if on && bub.is_none() {
        let at = saved().get("bubble_at").and_then(Value::as_array).and_then(|a| Some((i32::try_from(a.first()?.as_i64()?).ok()?, i32::try_from(a.get(1)?.as_i64()?).ok()?)));
        if let Ok(b) = Bubble::open(target, store, at, near, &waiting(title), tell) {
            *bub = Some(b);
        }
    } else if !on {
        *bub = None;
    }
    remember(&[("bubble", json!(bub.is_some()))]);
}

/// The first start after a new version tells the page what it brought, once.
fn tell_updated(main: &WebView, news: &mut Option<Value>) {
    if let Some(v) = news.take() {
        run(main, "updated", &v);
        remember(&[("seen", json!(env!("CARGO_PKG_VERSION")))]);
    }
}

/// Compares this version with the one seen at the last start, and fetches the notes in between when it is newer. A
/// window that ran before there was this record shows what this version brought.
fn updated(post: &Post, was: &Map<String, Value>) {
    let now = env!("CARGO_PKG_VERSION");
    let seen = was.get("seen").and_then(Value::as_str).unwrap_or("").to_string();
    let newer = match (update::numbers(&seen), update::numbers(now)) {
        (Some(a), Some(b)) => a < b,
        (None, Some(_)) => !was.is_empty(),
        _ => false,
    };
    if !newer {
        if seen != now {
            remember(&[("seen", json!(now))]);
        }
        return;
    }
    let post = post.clone();
    thread::spawn(move || {
        let list = update::releases().map(|all| update::list(&all)).unwrap_or_default();
        let notes = if seen.is_empty() { list.into_iter().filter(|n| n.version == now).collect() } else { update::between(&list, &seen, now) };
        let _ = post.send_event(Do::Updated(json!({"version":now,"notes":notes.iter().map(update::Note::json).collect::<Vec<_>>()})));
    });
}

/// A finished download, with a click to show it in its folder.
fn got(path: PathBuf) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    note("Đã tải xong", &name, move || {
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    });
}

/// This computer starts controlling the assistant of another one, with the code that one gave.
fn join(post: Post, state: State, code: String) {
    if code.is_empty() || code.len() > 4096 {
        let _ = post.send_event(Do::Tell(json!({"join":"Mã này không đúng."}).to_string()));
        return;
    }
    thread::spawn(move || match sys::ask(&["web", "join"], Some(&code)) {
        Err(e) => drop(post.send_event(Do::Tell(json!({"join":e.to_string()}).to_string()))),
        Ok(_) => {
            state.lock().unwrap().remote = true;
            let _ = post.send_event(Do::Remote(true));
            let _ = post.send_event(Do::Setup("far"));
        }
    });
}

fn leave(post: Post, state: State) {
    thread::spawn(move || {
        if !sys::yes("Thôi điều khiển trợ lý ở máy kia?\n\nMáy kia không đổi gì. Máy này quay về dùng trợ lý của chính nó.") {
            return;
        }
        match sys::ask(&["web", "leave"], None) {
            Ok(_) => {
                {
                    let mut s = state.lock().unwrap();
                    s.remote = false;
                    s.link.clear();
                }
                let _ = post.send_event(Do::Remote(false));
                let _ = post.send_event(Do::Leave);
            }
            Err(e) => toast(&post, "Chưa thôi nối được", &e.to_string(), ""),
        }
    });
}

/// The code another computer needs to control this one, on the clipboard once the owner says yes.
fn share(post: Post) {
    thread::spawn(move || {
        if !sys::yes(SHARE) {
            return;
        }
        match sys::ask(&["web", "code"], None) {
            Ok(code) if sys::clip(&code) => toast(&post, "Đã chép mã", "Ở máy kia, mở RSP, chọn \"Điều khiển RSP ở máy khác\" rồi dán mã.", ""),
            Ok(_) => toast(&post, "Chưa chép được mã", "Bạn thử lại nhé.", ""),
            Err(e) => toast(&post, "Chưa lấy được mã", &e.to_string(), ""),
        }
    });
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

/// Keeps the assistant running and its page on screen. On a computer that controls another one, only that one's page.
fn watch(post: Post, state: State) {
    thread::spawn(move || {
        if cfg!(debug_assertions) && let Ok(link) = std::env::var("RSP_LINK") {
            thread::sleep(Duration::from_secs(1));
            let _ = post.send_event(Do::Load(link));
            return;
        }
        if sys::remote() {
            state.lock().unwrap().remote = true;
            let _ = post.send_event(Do::Remote(true));
            let _ = post.send_event(Do::Setup("far"));
        }
        let set = || sys::ask(&["doctor", "json"], None).ok().and_then(|x| serde_json::from_str::<Value>(&x).ok());
        let (mut tried, mut shown, mut looked) = (None::<Instant>, "", None::<Instant>);
        loop {
            if state.lock().unwrap().remote {
                (tried, shown) = (None, "");
                far(&post, &state, &mut looked);
                thread::sleep(Duration::from_secs(3));
                continue;
            }
            looked = None;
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

/// The other computer's page: asked for every minute and loaded when it changed, and every 20 seconds while the page
/// that was loaded has not said hello.
fn far(post: &Post, state: &State, looked: &mut Option<Instant>) {
    let (link, heard, since) = { let s = state.lock().unwrap(); (s.link.clone(), s.heard, s.since) };
    let silent = !link.is_empty() && !heard && since.is_some_and(|t| t.elapsed() > Duration::from_secs(20));
    let every = if link.is_empty() || silent { 20 } else { 60 };
    if looked.is_some_and(|t| t.elapsed() < Duration::from_secs(every)) {
        return;
    }
    *looked = Some(Instant::now());
    if let Some(now) = sys::link() && (now != link || silent) {
        let _ = post.send_event(Do::Load(now));
    }
}


/// Looks for new versions soon after the start, then every half hour and whenever it is asked to.
fn look(post: Post, state: State) -> mpsc::Sender<()> {
    let (ask, asked) = mpsc::channel::<()>();
    if !install::packed() {
        return ask;
    }
    thread::spawn(move || {
        install::tidy();
        thread::sleep(Duration::from_secs(20));
        let mut told = String::new();
        loop {
            state.lock().unwrap().looked = Some(Instant::now());
            if let Some((new, notes)) = update::look() {
                if !notes.is_empty() {
                    state.lock().unwrap().notes = notes;
                }
                if let Some(new) = new {
                    let v = new.version.clone();
                    let body = tidings(&new);
                    found(&post, &state, new);
                    if told != v {
                        let p = post.clone();
                        note("RSP có bản mới", &body, move || drop(p.send_event(Do::Fresh(true))));
                        told = v;
                    }
                }
            }
            if let Err(mpsc::RecvTimeoutError::Disconnected) = asked.recv_timeout(EVERY) {
                thread::sleep(EVERY);
            }
            // Several asks at once make one look.
            while asked.try_recv().is_ok() {}
        }
    });
    ask
}

/// The notification's words: the version and its first two new things.
fn tidings(new: &update::New) -> String {
    let plain = |s: &str| s.replace(['*', '`', '_'], "");
    let two: Vec<String> = new.notes.iter().flat_map(|n| update::things(&n.text)).take(2).map(|t| plain(update::cut(&t, 120))).collect();
    if two.is_empty() { format!("Bản {} đã sẵn sàng. Bấm để xem.", new.version) } else { format!("Bản {}: {}.", new.version, two.join("; ").trim_end_matches('.')) }
}

fn found(post: &Post, state: &State, new: update::New) {
    let mut s = state.lock().unwrap();
    if !s.updating {
        s.word = format!("Cập nhật bản {}", new.version);
        s.new = Some(new);
        let _ = post.send_event(Do::News);
        let _ = post.send_event(Do::Fresh(false));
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
                Some((Some(new), notes)) => {
                    state.lock().unwrap().notes = notes;
                    found(&post, &state, new);
                }
                _ if asked => toast(&post, "RSP", &format!("Bạn đang dùng bản mới nhất ({}).", env!("CARGO_PKG_VERSION")), ""),
                _ => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_further_window_opens_only_places_of_the_page() {
        assert_eq!(place("http://127.0.0.1:1/x/#key", "slack/C01%20").as_deref(), Some("http://127.0.0.1:1/x/#key/slack/C01%20"));
        assert!(place("http://127.0.0.1:1/x/#key", "a b").is_none() && place("", "slack").is_none() && place("http://127.0.0.1:1/x/#key", "").is_none());
    }

    #[test]
    fn the_number_that_waits_comes_from_the_title() {
        assert_eq!(waiting("(3) RSP"), "3");
        assert_eq!(waiting("(99+) RSP"), "99+");
        for t in ["RSP", "", "(x) RSP", "() RSP", "(12345) RSP", "(3 RSP"] {
            assert_eq!(waiting(t), "", "{t}");
        }
    }

    #[test]
    fn a_notification_names_two_new_things() {
        let n = |v: &str, text: &str| update::Note { version: v.into(), date: String::new(), text: text.into() };
        let mut new = update::newer(&json!({"tag_name":"v0.10.12","assets":[{"name":"rsp.exe","browser_download_url":"https://github.com/Tamnemng/Rust-Supporter/releases/download/v0.10.12/rsp.exe","digest":format!("sha256:{}", "a".repeat(64))}]}), "0.10.9").unwrap();
        new.notes = vec![n("0.10.12", "### Mới\n- **Bong bóng** trợ lý\n### Sửa lỗi\n- Nút gửi"), n("0.10.11", "### Mới\n- Gọi nhóm.\n- Màu")];
        assert_eq!(tidings(&new), "Bản 0.10.12: Bong bóng trợ lý; Gọi nhóm.");
        new.notes.clear();
        assert!(tidings(&new).starts_with("Bản 0.10.12 đã sẵn sàng"));
    }
}
