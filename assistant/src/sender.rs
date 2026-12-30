//! Sends one approved reply through the Slack desktop window.
//! Every keystroke requires the expected window in front, and Enter is pressed only
//! after the window title names the right person and the box holds exactly the draft.
use anyhow::{Context, Result, bail};
use std::ffi::c_void;
use clipboard_win::{get_clipboard_string, set_clipboard_string};
use std::{
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        System::{
            SystemInformation::GetTickCount,
            Diagnostics::ToolHelp::*,
            RemoteDesktop::*,
            Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::{
            Accessibility::*,
            Shell::ShellExecuteW,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR},
};

/// Who gets the text. `thread` is Slack's link to a message and that message's text. Without it the text goes to the
/// chat itself: a person's, or a channel's when `channel` is set. `file` goes along with the text.
#[derive(Clone, Debug, Default)]
pub struct To {
    pub name: String,
    pub thread: Option<(String, String)>,
    pub channel: bool,
    pub file: Option<PathBuf>,
}

/// The box holds words of the owner's own.
#[derive(Debug)]
pub struct Draft(pub String);

impl std::fmt::Display for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let cut: String = self.0.trim().chars().take(200).collect();
        write!(f, "ô chat này trong Slack trên máy đang có chữ bạn gõ dở \"{cut}\", tôi chưa gõ gì")
    }
}

impl std::error::Error for Draft {}

/// Nothing was typed because the computer is not free. The same text can be sent later.
#[derive(Debug)]
pub struct Later(pub &'static str);

impl std::fmt::Display for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Later {}

/// Enter was pressed, but whether Slack took the message could not be seen. It must never be typed again by itself.
#[derive(Debug)]
pub struct Pressed;

impl std::fmt::Display for Pressed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("đã bấm gửi nhưng không xem lại được Slack có nhận không")
    }
}

impl std::error::Error for Pressed {}

const LOCKED: Later = Later("máy tính đang khoá");

pub fn locked() -> bool {
    let (mut p, mut n) = (PWSTR::null(), 0);
    unsafe {
        if WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut p, &mut n).is_err() {
            return false;
        }
        let info = &*(p.0 as *const WTSINFOEXW);
        let on = info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
        WTSFreeMemory(p.0 as *mut c_void);
        on
    }
}

/// Whether a program is running, with or without a window.
pub fn running(program: &str) -> bool {
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut p).is_ok();
        let mut found = false;
        while more && !found {
            let name = String::from_utf16_lossy(&p.szExeFile);
            found = name.trim_end_matches('\0').eq_ignore_ascii_case(program);
            more = Process32NextW(all, &mut p).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}

/// Whether the assistant has a Claude or a git at work, which no task needs to stand behind.
pub fn working() -> bool {
    let mut all = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut p).is_ok();
        while more {
            all.push((p.th32ProcessID, p.th32ParentProcessID, String::from_utf16_lossy(&p.szExeFile).trim_end_matches('\0').to_lowercase()));
            more = Process32NextW(list, &mut p).is_ok();
        }
        let _ = CloseHandle(list);
    }
    under(&all)
}

pub fn under(all: &[(u32, u32, String)]) -> bool {
    let own = |id: u32| all.iter().any(|(i, _, n)| *i == id && n.starts_with("deskdive-assistant"));
    all.iter().any(|(_, up, n)| own(*up) && ["claude.exe", "git.exe", "node.exe"].contains(&n.as_str()))
}

const EMPTY: &str = "\u{2063}deskdive\u{2063}";

fn ms(n: u64) {
    sleep(Duration::from_millis(n));
}

fn title(w: HWND) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(w, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}

/// Minimises the window in front when it belongs to this program. True when it did.
pub fn put_away(program: &str) -> bool {
    let w = unsafe { GetForegroundWindow() };
    let there = exe(w).is_some_and(|x| x.eq_ignore_ascii_case(program));
    if there {
        let _ = unsafe { ShowWindow(w, SW_MINIMIZE) };
        ms(300);
    }
    there
}

fn exe(w: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(w, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        r.ok()?;
        String::from_utf16_lossy(&b[..n as usize]).rsplit('\\').next().map(str::to_lowercase)
    }
}

fn find(program: &str) -> Option<HWND> {
    unsafe extern "system" fn each(w: HWND, out: LPARAM) -> BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<HWND>) };
        if unsafe { IsWindowVisible(w) }.as_bool() && title(w).ends_with("Slack") {
            out.push(w);
        }
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) };
    all.into_iter().find(|w| exe(*w).as_deref() == Some(program))
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                ..Default::default()
            },
        },
    }
}

fn inject(keys: &[INPUT]) -> Result<()> {
    if unsafe { SendInput(keys, size_of::<INPUT>() as i32) } as usize != keys.len() {
        bail!("Windows không cho gõ phím (máy có thể đang khoá)");
    }
    Ok(())
}

struct Window(HWND);

impl Window {
    /// Presses one key, with Ctrl if asked, only while this window is in front.
    fn press(&self, vk: VIRTUAL_KEY, ctrl: bool) -> Result<()> {
        let now = unsafe { GetForegroundWindow() };
        if now != self.0 {
            bail!("{} chen lên trước Slack nên tôi dừng", exe(now).unwrap_or_else(|| "cửa sổ khác".into()));
        }
        if ctrl {
            inject(&[key(VK_CONTROL, false), key(vk, false), key(vk, true), key(VK_CONTROL, true)])?;
        } else {
            inject(&[key(vk, false), key(vk, true)])?;
        }
        ms(120);
        Ok(())
    }

    fn paste(&self, text: &str) -> Result<()> {
        copy(text)?;
        self.press(VK_V, true)?;
        ms(400);
        Ok(())
    }

    /// Text of the focused box, or None when nothing could be selected.
    fn read_box(&self) -> Result<Option<String>> {
        copy(EMPTY)?;
        self.press(VK_A, true)?;
        self.press(VK_C, true)?;
        ms(250);
        let got = clip().unwrap_or_default();
        // Collapses the selection so a later key cannot replace the text.
        self.press(VK_RIGHT, false)?;
        Ok((got != EMPTY).then_some(got))
    }

    fn front(&self) -> Result<()> {
        unsafe {
            if IsIconic(self.0).as_bool() {
                let _ = ShowWindow(self.0, SW_RESTORE);
            }
            for _ in 0..5 {
                if GetForegroundWindow() == self.0 {
                    ms(200);
                    return Ok(());
                }
                // Windows lets a process change the front window right after it made input.
                inject(&[key(VK_MENU, false), key(VK_MENU, true)])?;
                let _ = SetForegroundWindow(self.0);
                ms(250);
            }
        }
        // Always before the first key, so a lock that came meanwhile only delays the message.
        if locked() {
            bail!(LOCKED);
        }
        bail!("không đưa được Slack lên trước")
    }
}

fn copy(text: &str) -> Result<()> {
    set_clipboard_string(text).map_err(|e| anyhow::anyhow!("không dùng được clipboard: {e}"))
}

/// Slack's window with the open chat's own box, so that the text cannot land in a thread beside it.
fn main_box(w: &Window, name: &str) -> Result<IUIAutomationElement> {
    let r = Reader::new(w.0)?;
    let wanted = format!("Message to {name}");
    let all = r.all(&r.1)?;
    let found = all.into_iter().find(|(e, n)| *n == wanted && unsafe { e.CurrentControlType() } == Ok(UIA_EditControlTypeId));
    found.map(|x| x.0).context("không thấy ô soạn tin của kênh")
}

/// The buttons that take a file out of a message that is being written, and whether one is still being uploaded.
fn files(w: &Window) -> Result<(Vec<IUIAutomationElement>, bool)> {
    let r = Reader::new(w.0)?;
    let all = r.all(&r.1)?;
    let busy = all.iter().any(|(_, n)| n == "Processing uploaded file…" || n.strip_suffix('%').is_some_and(|n| n.parse::<u8>().is_ok()));
    Ok((all.into_iter().filter(|x| x.1 == "Remove file").map(|x| x.0).collect(), busy))
}

/// Takes the file out again unless the message was sent, so that nothing of it stays in the owner's box.
struct Attached<'a>(&'a Window, bool);

impl Drop for Attached<'_> {
    fn drop(&mut self) {
        if self.1 {
            take_out(self.0);
        }
    }
}

fn take_out(w: &Window) {
    for b in files(w).map(|x| x.0).unwrap_or_default() {
        let _ = unsafe { b.GetCurrentPattern(UIA_InvokePatternId) }.and_then(|p| p.cast::<IUIAutomationInvokePattern>()).and_then(|p| unsafe { p.Invoke() });
    }
    ms(300);
}

/// Pastes a file into the focused box and waits until Slack has all of it.
fn attach<'a>(w: &'a Window, file: &Path) -> Result<Attached<'a>> {
    if !files(w)?.0.is_empty() {
        bail!("ô soạn tin đang có file khác, tôi chưa làm gì");
    }
    {
        let _open = clipboard_win::Clipboard::new_attempts(10).map_err(|e| anyhow::anyhow!("không dùng được clipboard: {e}"))?;
        clipboard_win::raw::empty().and_then(|()| clipboard_win::raw::set_file_list(&[file.to_string_lossy()])).map_err(|e| anyhow::anyhow!("không chép được file: {e}"))?;
    }
    w.press(VK_V, true)?;
    let (mine, began, mut calm, mut again) = (Attached(w, true), Instant::now(), 0, false);
    // Between uploading and processing nothing is shown for a moment, so it must be quiet a few times in a row.
    while calm < 4 {
        ms(500);
        let (there, busy) = files(w)?;
        calm = if there.len() == 1 && !busy { calm + 1 } else { 0 };
        if there.len() > 1 {
            bail!("có file khác chen vào ô soạn tin, tôi chưa gửi");
        }
        // Right after its window comes up Slack can miss a paste.
        if there.is_empty() && !busy && !again && began.elapsed() > Duration::from_secs(8) {
            again = true;
            w.press(VK_V, true)?;
        }
        if there.is_empty() && began.elapsed() > Duration::from_secs(20) {
            bail!("Slack không nhận file này, tôi chưa gửi");
        }
        if began.elapsed() > Duration::from_secs(600) {
            bail!("file tải lên Slack quá 10 phút chưa xong, tôi chưa gửi");
        }
    }
    Ok(mine)
}

fn clip() -> Option<String> {
    get_clipboard_string().ok()
}

/// Slack turns lines starting with "1. ", "- " or "* " into a real list and copies them back without that sign or with
/// a round one, with other blank lines. Everything else must be equal.
pub fn same(a: &str, b: &str) -> bool {
    let norm = |s: &str| -> Vec<String> {
        s.replace('\u{a0}', " ").lines().map(|l| {
            let l = l.trim();
            let l = ["- ", "* ", "• ", "◦ "].iter().find_map(|m| l.strip_prefix(m)).unwrap_or(l).trim();
            match l.split_once(". ") {
                Some((n, rest)) if !n.is_empty() && n.len() <= 2 && n.bytes().all(|c| c.is_ascii_digit()) => rest.trim().to_string(),
                _ => l.to_string(),
            }
        }).filter(|l| !l.is_empty()).collect()
    };
    // The text was pasted by this program, so what is left can only be Slack's own marks (quote, code, bold, emoji).
    // Every letter and digit must still be there, in order.
    let (a, b) = (norm(a), norm(b));
    a == b || !plain(&a.concat()).is_empty() && plain(&a.concat()) == plain(&b.concat())
}

/// Whether the box already holds this very text, left by an attempt that was cut off. Anything else in it is the
/// owner's, and stays as it is.
pub fn leftover(found: Option<&str>, text: &str) -> Result<bool> {
    match found.filter(|f| !f.trim().is_empty()) {
        None => Ok(false),
        Some(f) if same(f, text) => Ok(true),
        Some(f) => Err(Draft(f.into()).into()),
    }
}

/// Whether the box holds the text already, and whether it holds other words, which the text then replaces: the owner wants
/// what they left there gone. A trial, which sends nothing, leaves it alone.
fn look(w: &Window, text: &str, really: bool) -> Result<(bool, bool)> {
    let found = w.read_box()?.context("không đọc được ô soạn tin, tôi chưa gõ gì")?;
    match leftover(Some(&found), text) {
        Ok(there) => Ok((there, false)),
        Err(_) if really => Ok((false, true)),
        Err(e) => Err(e),
    }
}

/// Files left in the box would go out with the text.
fn no_files(w: &Window, really: bool) -> Result<()> {
    if files(w)?.0.is_empty() {
        return Ok(());
    }
    if really {
        take_out(w);
    }
    if !really || !files(w)?.0.is_empty() {
        bail!("ô soạn tin đang có file khác, tôi chưa gửi");
    }
    Ok(())
}

/// Waits for a pause in the owner's own typing.
pub fn ready() -> Result<()> {
    if locked() {
        bail!(LOCKED);
    }
    let began = Instant::now();
    loop {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        unsafe { GetLastInputInfo(&mut last).ok()? };
        if unsafe { GetTickCount() }.wrapping_sub(last.dwTime) > 3000 {
            return Ok(());
        }
        if began.elapsed() > Duration::from_secs(180) {
            bail!(Later("có người đang dùng máy tính, tôi không chen vào"));
        }
        ms(300);
    }
}

/// With `really` false it stops before Enter and removes the text again.
pub fn send(to: &To, text: &str, really: bool) -> Result<()> {
    send_with("slack.exe", to, text, really)
}

pub fn send_with(program: &str, to: &To, text: &str, really: bool) -> Result<()> {
    if to.name.trim().is_empty() || text.trim().is_empty() {
        bail!("thiếu người nhận hoặc nội dung");
    }
    ready()?;
    let hwnd = match find(program) {
        Some(w) => w,
        None => {
            // Slack hides its window when closed to the tray.
            std::process::Command::new("explorer.exe").arg("slack://open").spawn()?;
            let began = Instant::now();
            loop {
                ms(500);
                if let Some(w) = find(program) {
                    ms(1500);
                    break w;
                }
                if began.elapsed() > Duration::from_secs(20) {
                    bail!("không mở được Slack");
                }
            }
        }
    };
    let saved = clip();
    let before = unsafe { GetForegroundWindow() };
    let result = match &to.thread {
        None => drive(&Window(hwnd), to, text, really),
        Some((link, quote)) => thread(&Window(hwnd), to, link, quote, text, really),
    };
    // Slack shows no notification for a chat that is open in front, so never leave it there.
    unsafe {
        if before.is_invalid() || before == hwnd || !SetForegroundWindow(before).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
    }
    match saved {
        Some(s) => drop(copy(&s)),
        None => drop(copy("")),
    }
    result
}

/// Letters and digits only, so line breaks, mentions and emoji cannot hide a match.
pub fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The part of a notification to look for in the thread, without the leading "Name: ".
pub fn mark(quote: &str) -> String {
    let body = quote.split_once(": ").map_or(quote, |x| x.1);
    plain(body).chars().take(40).collect()
}

/// Slack's name for the pane of a thread: "Thread in general (channel)", but "Thread in conversation with SOM-DEV" when the
/// chat is a direct message or a group of people.
pub fn is_thread(name: &str, chat: &str) -> bool {
    name.strip_prefix("Thread in ").is_some_and(|x| x.strip_prefix(chat).is_some_and(|x| x.starts_with(" (")) || x.strip_prefix("conversation with ") == Some(chat))
}

/// The same for the box in it.
pub fn is_reply(name: &str, chat: &str) -> bool {
    name.strip_prefix("Reply to thread ").and_then(|x| x.strip_prefix("in ").or_else(|| x.strip_prefix("with "))) == Some(chat)
}

/// How Slack may write the times of day, to the second, of the message in the link and of the one its thread began with.
pub fn times(link: &str) -> Vec<[String; 2]> {
    let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    let (Some(message), Some(first)) = (get("message"), get("thread_ts")) else { return vec![] };
    let Ok(db) = rusqlite::Connection::open_in_memory() else { return vec![] };
    let all: Option<Vec<_>> = [message, first].iter().map(|ts| {
        let at: i64 = ts.split('.').next()?.parse().ok()?;
        let (h, rest): (u32, String) = db.query_row("SELECT CAST(strftime('%H',?1,'unixepoch','localtime') AS INTEGER), strftime(':%M:%S',?1,'unixepoch','localtime')", [at], |r| Ok((r.get(0)?, r.get(1)?))).ok()?;
        Some([format!(" at {}{rest} {}.", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }), format!(" at {h:02}{rest}.")])
    }).collect();
    all.unwrap_or_default()
}

/// Whether the links on the messages of a thread ("Today at 3:53:19 PM. Open in channel") show every one of these times.
pub fn timed(names: &[&str], times: &[[String; 2]]) -> bool {
    // Slack may put a narrow space before AM and PM.
    let names: Vec<String> = names.iter().map(|n| n.replace(['\u{202f}', '\u{a0}'], " ")).collect();
    !times.is_empty() && times.iter().all(|t| names.iter().any(|n| t.iter().any(|t| n.contains(t.as_str()))))
}

/// Whether the thread that is open in Slack now would be found. Only reads.
#[cfg(test)]
pub fn sees_thread(chat: &str, quote: &str, link: &str) -> Result<()> {
    Reader::new(find("slack.exe").context("Slack không mở")?)?.reply_box(chat, &mark(quote), &times(link)).map(drop)
}

/// What Slack tells screen readers about its window.
struct Reader(IUIAutomation, IUIAutomationElement);

impl Reader {
    fn new(w: HWND) -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root = a.ElementFromHandle(w)?;
            Ok(Self(a, root))
        }
    }

    fn all(&self, from: &IUIAutomationElement) -> Result<Vec<(IUIAutomationElement, String)>> {
        unsafe {
            let found = from.FindAll(TreeScope_Descendants, &self.0.ControlViewCondition()?)?;
            (0..found.Length()?).map(|i| {
                let e = found.GetElement(i)?;
                let name = e.CurrentName().unwrap_or_default().to_string();
                Ok((e, name))
            }).collect()
        }
    }

    /// The reply box of the open thread, once that thread shows the expected message and
    /// will not also post to the whole channel. A message that was edited since is known by its time.
    fn reply_box(&self, channel: &str, mark: &str, times: &[[String; 2]]) -> Result<IUIAutomationElement> {
        let all = self.all(&self.1)?;
        let Some(pane) = all.iter().find(|(_, n)| is_thread(n, channel)).map(|x| &x.0) else { bail!("Slack chưa mở thread") };
        let inside = self.all(pane)?;
        // A mention is missing from the plain text parts, but the list item of the message has it.
        let words = |kind| plain(&inside.iter().filter(|(e, _)| unsafe { e.CurrentControlType() } == Ok(kind)).map(|x| x.1.as_str()).collect::<String>());
        let told = !mark.is_empty() && (words(UIA_TextControlTypeId).contains(mark) || words(UIA_ListItemControlTypeId).contains(mark));
        let links = || inside.iter().filter(|(e, _)| unsafe { e.CurrentControlType() } == Ok(UIA_HyperlinkControlTypeId)).map(|x| x.1.as_str()).collect::<Vec<_>>();
        if !told && !timed(&links(), times) {
            bail!("thread đang mở không có tin gốc");
        }
        for (e, name) in &inside {
            if name.starts_with("Also send") && unsafe { e.CurrentControlType()? } == UIA_CheckBoxControlTypeId {
                let on: IUIAutomationTogglePattern = unsafe { e.GetCurrentPattern(UIA_TogglePatternId)? }.cast()?;
                if unsafe { on.CurrentToggleState()? } != ToggleState_Off {
                    bail!("ô \"Also send to channel\" đang bật");
                }
            }
        }
        let found = inside.iter().find(|(e, n)| is_reply(n, channel) && unsafe { e.CurrentControlType() } == Ok(UIA_EditControlTypeId));
        found.map(|x| x.0.clone()).ok_or_else(|| anyhow::anyhow!("không thấy ô trả lời thread"))
    }
}

fn thread(w: &Window, to: &To, link: &str, quote: &str, text: &str, really: bool) -> Result<()> {
    let channel = to.name.as_str();
    // Rebuilt from its parts again, because this string is handed to Windows to open.
    let link = crate::toasts::clean(link).context("đường dẫn thread không hợp lệ")?;
    let (mark, times) = (mark(quote), times(&link));
    let reader = Reader::new(w.0)?;
    unsafe { ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(link), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    ms(1500);
    w.front()?;
    let began = Instant::now();
    let edit = loop {
        match reader.reply_box(channel, &mark, &times) {
            Ok(e) => break e,
            Err(e) if began.elapsed() > Duration::from_secs(12) => bail!("{e:#}, tôi chưa gõ gì"),
            Err(_) => ms(500),
        }
    };
    let blank = unsafe { edit.CurrentClassName()? }.to_string().contains("ql-blank");
    let focused = || unsafe { edit.CurrentHasKeyboardFocus() }.is_ok_and(|b| b.as_bool());
    unsafe { edit.SetFocus()? };
    ms(300);
    if !focused() {
        bail!("không đặt được con trỏ vào ô trả lời thread, tôi chưa gõ gì");
    }
    // Slack's mark for an empty box is missing, so there must be something to read. Not being able to read it is no.
    no_files(w, really)?;
    let (there, other) = if blank { (false, false) } else { look(w, text, really)? };
    let mut file = to.file.as_deref().map(|f| attach(w, f)).transpose()?;
    if !focused() {
        bail!("Slack chuyển sang chỗ khác giữa chừng, tôi chưa gửi");
    }
    if !there {
        if other { w.press(VK_A, true)?; }
        w.paste(text)?;
    }
    let typed = w.read_box()?;
    if !focused() {
        bail!("Slack chuyển sang chỗ khác giữa chừng, tôi chưa gửi");
    }
    let same_text = typed.as_deref().is_some_and(|t| same(t, text));
    if !same_text && !really {
        println!("Đã dán: {text:?}\nĐọc lại: {typed:?}");
    }
    let right = reader.reply_box(channel, &mark, &times).is_ok() && focused();
    if !same_text || !right || !really {
        w.press(VK_A, true)?;
        w.press(VK_BACK, false)?;
        if !same_text {
            bail!("ô trả lời không khớp câu đã duyệt, tôi chưa gửi");
        }
        if !right {
            bail!("thread thay đổi giữa chừng, tôi chưa gửi");
        }
        return Ok(());
    }
    w.press(VK_RETURN, false)?;
    ms(900);
    let cleared = unsafe { edit.CurrentClassName() }.unwrap_or_default().to_string().contains("ql-blank");
    pressed(w, &mut file, cleared)
}

/// After Enter: whether Slack took the text, and the file when there was one.
fn pressed(w: &Window, file: &mut Option<Attached>, cleared: bool) -> Result<()> {
    if let Some(f) = file {
        // Nothing is taken back any more, whatever is seen now.
        f.1 = false;
        ms(600);
    }
    if !cleared || file.is_some() && files(w).map_or(true, |x| !x.0.is_empty()) {
        bail!(Pressed);
    }
    Ok(())
}

fn drive(w: &Window, chat: &To, text: &str, really: bool) -> Result<()> {
    let to = chat.name.as_str();
    w.front()?;
    w.press(VK_ESCAPE, false)?;
    w.press(VK_K, true)?;
    ms(500);
    w.paste(to)?;
    ms(900);
    w.press(VK_RETURN, false)?;

    // Slack titles look like "Name (DM) - Workspace - 2 new items - Slack".
    let wanted: Vec<_> = if chat.channel { vec!["Channel", "Private channel"] } else { vec!["DM"] }.iter().map(|k| format!("{} ({k}) - ", to.trim())).collect();
    let open = || wanted.iter().any(|x| title(w.0).trim_start_matches(['*', '!', ' ']).starts_with(x));
    let began = Instant::now();
    while !open() {
        if began.elapsed() > Duration::from_secs(6) {
            let _ = w.press(VK_ESCAPE, false);
            bail!("không mở đúng được {} \"{to}\" nên tôi chưa gõ gì", if chat.channel { "kênh" } else { "chat riêng với" });
        }
        ms(200);
    }
    ms(700);
    if chat.channel {
        // A thread may be open beside the channel and have the cursor.
        let e = main_box(w, to)?;
        unsafe { e.SetFocus()? };
        ms(300);
        if !unsafe { e.CurrentHasKeyboardFocus()? }.as_bool() {
            bail!("không đặt được con trỏ vào ô soạn tin của kênh, tôi chưa gõ gì");
        }
    }
    // Slack marks its box and says when it is empty. In any other window the comparison below has to do.
    let class = Reader::new(w.0).and_then(|r| Ok(unsafe { r.0.GetFocusedElement()?.CurrentClassName()? }.to_string())).unwrap_or_default();
    no_files(w, really)?;
    let (there, other) = if class.contains("ql-blank") {
        (false, false)
    } else if class.contains("ql-editor") {
        look(w, text, really)?
    } else {
        look(w, text, really).unwrap_or_default()
    };
    let mut file = chat.file.as_deref().map(|f| attach(w, f)).transpose()?;
    if !open() {
        bail!("Slack chuyển sang chỗ khác giữa chừng, tôi chưa gửi");
    }
    if !there {
        if other { w.press(VK_A, true)?; }
        w.paste(text)?;
    }
    let typed = w.read_box()?;
    if !typed.as_deref().is_some_and(|t| same(t, text)) {
        if !there {
            w.press(VK_Z, true)?;
        }
        bail!("ô soạn tin không khớp câu đã duyệt (có thể đang có tin soạn dở), tôi chưa gửi");
    }
    let right = open() && (!chat.channel || unsafe { main_box(w, to)?.CurrentHasKeyboardFocus()? }.as_bool());
    if !right || !really {
        w.press(VK_A, true)?;
        w.press(VK_BACK, false)?;
        if !right {
            bail!("Slack chuyển sang chỗ khác giữa chừng, tôi chưa gửi");
        }
        return Ok(());
    }
    w.press(VK_RETURN, false)?;
    ms(700);
    let cleared = w.read_box().is_ok_and(|left| !left.as_deref().is_some_and(|t| same(t, text)));
    pressed(w, &mut file, cleared)
}
