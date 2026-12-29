//! The assistant's bubble on the desktop: a small round window above all others that opens the assistant's page beside
//! it. It never takes the keys by itself; only its page does, once the owner clicks the bubble.
use crate::sys;
use serde_json::{Value, json};
use std::time::Instant;
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::EventLoopWindowTarget,
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, Window, WindowBuilder, WindowId},
};
use wry::{NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder};

const HTML: &str = include_str!("bubble.html");
/// Room between the bubble and the edge of the screen, in physical pixels.
const GAP: i32 = 8;
const SIZE: f64 = 64.0;
const POP: (f64, f64) = (380.0, 520.0);

pub struct Bubble {
    // Pages go before the windows they are in.
    pub pop: Option<Pop>,
    view: WebView,
    pub win: Window,
    shown: bool,
    moved: bool,
    count: String,
}

/// The assistant's page beside the bubble.
pub struct Pop {
    pub view: WebView,
    pub win: Window,
    /// It lost the keys at this time, perhaps only to its own page.
    pub blur: Option<Instant>,
}

/// Against the nearest edge of the screen part `work` (left, top, right, bottom), and inside it.
pub fn snap(at: (i32, i32), s: i32, work: (i32, i32, i32, i32)) -> (i32, i32) {
    let (l, t, r, b) = work;
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    let (x, y) = (fit(at.0, l + GAP, r - s - GAP), fit(at.1, t + GAP, b - s - GAP));
    let (cx, cy) = (x + s / 2, y + s / 2);
    let far = [cx - l, r - cx, cy - t, b - cy];
    match (0..4).min_by_key(|&i| far[i]).unwrap_or(1) {
        0 => (l + GAP, y),
        1 => (fit(r - s - GAP, l + GAP, r), y),
        2 => (x, t + GAP),
        _ => (x, fit(b - s - GAP, t + GAP, b)),
    }
}

/// Where a window of `size` goes beside the bubble: on the side with more room, and inside `work`.
pub fn beside(at: (i32, i32), s: i32, size: (i32, i32), work: (i32, i32, i32, i32)) -> (i32, i32) {
    let (l, t, r, b) = work;
    let (w, h) = size;
    let fit = |v: i32, lo: i32, hi: i32| v.min(hi).max(lo);
    let x = if at.0 + s / 2 < (l + r) / 2 { at.0 + s + GAP } else { at.0 - w - GAP };
    let y = at.1 + s / 2 - h / 2;
    (fit(x, l + GAP, r - w - GAP), fit(y, t + GAP, b - h - GAP))
}

/// Only the microphone and the screen picker, for calls.
pub fn allow(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone | PermissionKind::DisplayCapture => PermissionResponse::Allow,
        _ => PermissionResponse::Deny,
    }
}

/// Where the look chosen on the page is kept between starts.
fn look_file() -> std::path::PathBuf {
    sys::home().join("bubble-look.json")
}

/// The look the page sends in its 'bubble' message ({look:{…}}), with only what the bubble knows, each in its bounds.
/// A picture is only a data: address of an image. Null when it is not an object.
pub fn clean(v: &Value) -> Value {
    if !v.is_object() {
        return Value::Null;
    }
    let s = |k: &str, n: usize| v[k].as_str().unwrap_or("").trim().chars().take(n).collect::<String>();
    let img = v["img"].as_str().unwrap_or("");
    let picture = img.len() <= 400_000 && ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/webp;base64,", "data:image/svg+xml,"].iter().any(|p| img.starts_with(p));
    let color = s("color", 7);
    let color = if color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit()) { color } else { String::new() };
    let shape = v["shape"].as_str().filter(|s| matches!(*s, "round" | "square" | "none")).unwrap_or("round");
    json!({"img":if picture { img } else { "" },"emoji":s("emoji", 8),"shape":shape,"size":v["size"].as_f64().unwrap_or(52.0).clamp(36.0, 96.0).round(),"color":color,
        "idle":v["idle"].as_f64().unwrap_or(1.0).clamp(0.3, 1.0),"badge":v["badge"] != false,"move":v["move"] != false,"name":s("name", 24)})
}

/// The side of the window for a bubble of this look.
fn side(look: &Value) -> f64 {
    look["size"].as_f64().map_or(SIZE, |s| s + 12.0)
}

impl Bubble {
    /// `at`: where it was last time. `near`: a window whose screen it goes to otherwise. `count`: what waits now.
    pub fn open<T: 'static>(target: &EventLoopWindowTarget<T>, store: &mut WebContext, at: Option<(i32, i32)>, near: isize, count: &str, tell: impl Fn(String) + 'static) -> sys::Result<Bubble> {
        let there = at.filter(|&(x, y)| target.available_monitors().any(|m| {
            let (p, s) = (m.position(), m.size());
            x >= p.x && y >= p.y && x < p.x + s.width as i32 && y < p.y + s.height as i32
        }));
        let at = there.or_else(|| sys::work(near).map(|(_, t, r, b)| (r - 64, t + (b - t) * 2 / 3))).unwrap_or((100, 100));
        let look = std::fs::read_to_string(look_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map_or(Value::Null, |v| clean(&v));
        let s = side(&look);
        let win = WindowBuilder::new().with_title("RSP").with_decorations(false).with_transparent(true).with_always_on_top(true).with_skip_taskbar(true)
            .with_resizable(false).with_minimizable(false).with_maximizable(false).with_inner_size(LogicalSize::new(s, s))
            .with_position(PhysicalPosition::new(at.0, at.1)).with_visible(false).with_focused(false).with_focusable(false).build(target)?;
        let view = WebViewBuilder::new_with_web_context(store)
            .with_transparent(true).with_html(HTML).with_focused(false).with_devtools(false)
            .with_initialization_script(format!("window.__count={};window.__look={look};", json!(count)))
            .with_ipc_handler(move |r| tell(r.body().clone()))
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .build(&win)?;
        Ok(Bubble { pop: None, view, win, shown: false, moved: true, count: count.to_string() })
    }

    pub fn id(&self) -> WindowId {
        self.win.id()
    }

    pub fn pop_id(&self) -> Option<WindowId> {
        self.pop.as_ref().map(|p| p.win.id())
    }

    /// Hidden while `hide`, except while its page is open.
    pub fn show(&mut self, hide: bool) {
        let on = !hide || self.pop.is_some();
        if on != self.shown {
            self.shown = on;
            sys::quiet(self.win.hwnd(), on);
        }
    }

    pub fn count(&mut self, c: &str) {
        if c != self.count {
            self.count = c.to_string();
            let _ = self.view.evaluate_script(&format!("window.count&&window.count({})", json!(c)));
        }
    }

    /// The look chosen on the page, from its 'bubble' message: shown at once and kept for the next start.
    pub fn look(&mut self, v: &Value) {
        let look = clean(v);
        if look.is_null() {
            return;
        }
        let s = side(&look);
        if self.win.inner_size().to_logical::<f64>(self.win.scale_factor()).width.round() != s {
            self.win.set_inner_size(LogicalSize::new(s, s));
            // A larger bubble may now stand past the edge; it goes back inside.
            self.moved = true;
        }
        let _ = self.view.evaluate_script(&format!("window.look&&window.look({look})"));
        let _ = std::fs::write(look_file(), look.to_string());
    }

    pub fn drag(&mut self) {
        self.close();
        self.moved = true;
        let _ = self.win.drag_window();
    }

    pub fn moved(&mut self) {
        self.moved = true;
    }

    /// After a move, goes to the nearest edge. Returns the place to keep, when it changed.
    pub fn settle(&mut self) -> Option<(i32, i32)> {
        if !self.moved || sys::moving() {
            return None;
        }
        self.moved = false;
        let now = self.win.outer_position().ok()?;
        let work = sys::work(self.win.hwnd())?;
        let to = snap((now.x, now.y), self.win.outer_size().width as i32, work);
        if to != (now.x, now.y) {
            self.win.set_outer_position(PhysicalPosition::new(to.0, to.1));
        }
        Some(to)
    }

    /// Opens the assistant's page beside the bubble, or closes it when it is open.
    pub fn toggle<T: 'static>(&mut self, target: &EventLoopWindowTarget<T>, page: WebViewBuilder<'_>) -> sys::Result<()> {
        if self.pop.take().is_some() {
            return Ok(());
        }
        let scale = self.win.scale_factor();
        let size = ((POP.0 * scale).round() as i32, (POP.1 * scale).round() as i32);
        let at = self.win.outer_position().map(|p| (p.x, p.y)).unwrap_or((100, 100));
        let s = self.win.outer_size().width as i32;
        let to = sys::work(self.win.hwnd()).map_or(at, |work| beside(at, s, size, work));
        let win = WindowBuilder::new().with_title("RSP").with_decorations(false).with_undecorated_shadow(true).with_always_on_top(true).with_skip_taskbar(true)
            .with_resizable(false).with_minimizable(false).with_maximizable(false).with_inner_size(LogicalSize::new(POP.0, POP.1))
            .with_position(PhysicalPosition::new(to.0, to.1)).with_window_icon(self.win_icon()).with_visible(false).build(target)?;
        let view = page.build(&win)?;
        win.set_visible(true);
        win.set_focus();
        let _ = view.focus();
        self.pop = Some(Pop { win, view, blur: None });
        Ok(())
    }

    fn win_icon(&self) -> Option<Icon> {
        Icon::from_rgba(crate::FACE.to_vec(), 64, 64).ok()
    }

    pub fn close(&mut self) {
        self.pop = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_checked_look_reaches_the_bubble() {
        let v = clean(&json!({"img":"javascript:alert(1)","emoji":"🦊🦊🦊🦊🦊🦊🦊🦊🦊","shape":"star","size":500,"color":"red","idle":0,"badge":false,"name":"  Bong bong rat la dai dong luon do  ","x":1}));
        assert_eq!(v, json!({"img":"","emoji":"🦊🦊🦊🦊🦊🦊🦊🦊","shape":"round","size":96.0,"color":"","idle":0.3,"badge":false,"move":true,"name":"Bong bong rat la dai don"}));
        let v = clean(&json!({"img":"data:image/svg+xml,%3Csvg%3E","shape":"square","size":40.4,"color":"#A1b2C3","idle":0.8}));
        assert_eq!((v["img"].as_str(), v["shape"].as_str(), v["size"].as_f64(), v["color"].as_str()), (Some("data:image/svg+xml,%3Csvg%3E"), Some("square"), Some(40.0), Some("#A1b2C3")));
        assert_eq!(side(&v), 52.0);
        assert!(clean(&json!("x")).is_null() && side(&Value::Null) == SIZE);
        let big = format!("data:image/png;base64,{}", "A".repeat(400_001));
        assert_eq!(clean(&json!({"img":big}))["img"], "");
    }

    #[test]
    fn the_bubble_goes_to_the_nearest_edge() {
        let work = (0, 0, 1920, 1040);
        assert_eq!(snap((1800, 500), 64, work), (1920 - 64 - GAP, 500));
        assert_eq!(snap((30, 400), 64, work), (GAP, 400));
        assert_eq!(snap((900, 10), 64, work), (900, GAP));
        assert_eq!(snap((900, 1000), 64, work), (900, 1040 - 64 - GAP));
        // Dropped beyond the screen, it comes back inside.
        assert_eq!(snap((5000, -300), 64, work), (1920 - 64 - GAP, GAP));
        assert_eq!(snap((-2000, 500), 64, (-1920, 0, 0, 1080)), (-1920 + GAP, 500));
    }

    #[test]
    fn its_page_opens_beside_it_on_the_screen() {
        let work = (0, 0, 1920, 1040);
        let (x, y) = beside((1848, 900), 64, (380, 520), work);
        assert_eq!(x, 1848 - 380 - GAP);
        assert!(y + 520 <= 1040 - GAP && y >= GAP);
        assert_eq!(beside((GAP, 10), 64, (380, 520), work), (GAP + 64 + GAP, GAP));
        // A screen too small for it still shows its top left corner.
        assert_eq!(beside((0, 0), 64, (380, 520), (0, 0, 300, 400)), (GAP, GAP));
    }
}
