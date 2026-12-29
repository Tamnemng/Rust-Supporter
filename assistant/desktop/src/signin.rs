//! Slack's own page: it covers the window until the owner is signed in, then it stays open, hidden, as the line that
//! everything said to Slack goes through (line.rs). Token and cookie never leave the page. An official Slack app may
//! take the place of this file one day.
use crate::{line::{self, Line}, sys};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use tao::{dpi::{PhysicalPosition, PhysicalSize}, window::Window};
use wry::{NewWindowResponse, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder};

const SLACK: &str = "https://app.slack.com/client";
const BAR: &str = r#"<!DOCTYPE html><html lang="vi"><head><meta charset="utf-8"><title>Đăng nhập Slack</title><style>
:root{--bg:#faf9f5;--ink:#23211e;--soft:#6b665e;--line:#ddd8cc;--accent:#a34727;color-scheme:light dark}
@media(prefers-color-scheme:dark){:root{--bg:#1f1e1b;--ink:#ece9e1;--soft:#a8a297;--line:#3b3833;--accent:#e08d6d}}
html,body{margin:0;height:100%;overflow:hidden}body{display:flex;align-items:center;gap:12px;padding:0 12px;background:var(--bg);color:var(--ink);font:14px "Segoe UI",sans-serif;border-bottom:1px solid var(--line);box-sizing:border-box}
b{font-weight:600}#say{flex:1;color:var(--accent);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
button{padding:5px 14px;border:1px solid var(--line);border-radius:8px;background:transparent;color:inherit;font:600 13px "Segoe UI",sans-serif;cursor:pointer}
button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
</style></head><body><b>Đăng nhập Slack để RSP dùng</b><span id="say" role="status"></span><button id="no" type="button">Huỷ</button>
<script>
const no=()=>window.ipc.postMessage('cancel');
document.getElementById('no').addEventListener('click',no);
addEventListener('keydown',(e)=>{if(e.key==='Escape')no()});
</script></body></html>"#;
/// Height of the bar in logical pixels.
const BAR_PX: f64 = 40.0;

/// What the sign-in tells the window.
pub enum Step {
    Cancel,
    /// Slack wants to go on in its own program; its page starts again instead.
    Home,
}

pub struct SignIn {
    bar: WebView,
    view: WebView,
    /// It covers the window for the sign-in. Otherwise it is out of sight and only the line.
    pub shown: bool,
    hidden: Arc<AtomicBool>,
    _store: WebContext,
}

/// Scheme and host of a link, in lower case.
pub fn parts(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let place = rest.split(['/', '?', '#', '\\']).next()?;
    let host = place.rsplit('@').next()?.split(':').next()?;
    Some((scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

pub fn origin(url: &str) -> String {
    url.split_once("://").map_or_else(String::new, |(s, rest)| format!("{}://{}", s.to_ascii_lowercase(), rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase()))
}

fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'))
}

/// Slack and the sign-in pages it sends the owner to.
fn slackish(url: &str) -> bool {
    parts(url).is_some_and(|(s, h)| {
        s == "https" && (under(&h, "slack.com") || under(&h, "slack-edge.com") || under(&h, "okta.com") || ["accounts.google.com", "appleid.apple.com", "login.microsoftonline.com"].contains(&h.as_str()))
    })
}

impl SignIn {
    pub fn open<F: Fn(Step) + Clone + Send + 'static>(w: &Window, line: &Line, shown: bool, tell: F) -> wry::Result<SignIn> {
        let mut store = WebContext::new(Some(sys::home().join("slack-web")));
        let t = tell.clone();
        let bar = WebViewBuilder::new_with_web_context(&mut store)
            .with_html(BAR).with_bounds(Rect::default()).with_devtools(cfg!(debug_assertions))
            .with_ipc_handler(move |r| if r.body() == "cancel" { t(Step::Cancel) })
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .build_as_child(w)?;
        // A chat was shown. Before that the owner is signing in, which may lead over any company's own page.
        let inside = Arc::new(AtomicBool::new(false));
        let (in1, in2) = (inside.clone(), inside);
        let hidden = Arc::new(AtomicBool::new(!shown));
        let (h1, h2) = (hidden.clone(), hidden.clone());
        let (l1, l2) = (line.clone(), line.clone());
        let view = WebViewBuilder::new_with_web_context(&mut store)
            .with_initialization_script_for_main_only(line::JS, true).with_hotkeys_zoom(true).with_devtools(cfg!(debug_assertions)).with_bounds(Rect::default())
            .with_ipc_handler(move |r| if r.uri().host() == Some("app.slack.com") { l1.page(r.body()); })
            .with_navigation_handler(move |url| {
                l2.moved(&url);
                if url.starts_with("about:") || url.starts_with("blob:https://app.slack.com/") {
                    return true;
                }
                if url.starts_with("slack:") {
                    tell(Step::Home);
                    return false;
                }
                let ok = slackish(&url) || !in1.load(Ordering::Relaxed) && url.starts_with("https://");
                if ok {
                    in1.store(url.starts_with("https://app.slack.com/client/"), Ordering::Relaxed);
                } else if !h1.load(Ordering::Relaxed) {
                    sys::browse(&url);
                }
                ok
            })
            .with_new_window_req_handler(move |url, _| if h2.load(Ordering::Relaxed) { NewWindowResponse::Deny } else if slackish(&url) || !in2.load(Ordering::Relaxed) && url.starts_with("https://") { NewWindowResponse::Allow } else { sys::browse(&url); NewWindowResponse::Deny })
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_visible(shown).with_url(SLACK).build_as_child(w)?;
        let me = SignIn { bar, view, shown, hidden, _store: store };
        me.lay(w);
        if shown {
            me.focus();
        }
        Ok(me)
    }

    pub fn lay(&self, w: &Window) {
        let size = w.inner_size();
        let top = ((BAR_PX * w.scale_factor()).round() as u32).min(size.height);
        let at = |y: u32, height: u32| Rect { position: PhysicalPosition::new(0, y as i32).into(), size: PhysicalSize::new(size.width, height).into() };
        let _ = self.bar.set_bounds(at(0, top));
        let _ = self.view.set_bounds(at(top, size.height - top));
        let _ = self.bar.set_visible(self.shown);
        let _ = self.view.set_visible(self.shown);
    }

    /// Covers the window with Slack's page, or keeps it only as the line.
    pub fn show(&mut self, on: bool, w: &Window) {
        self.shown = on;
        self.hidden.store(!on, Ordering::Relaxed);
        self.lay(w);
        if on {
            self.focus();
        }
    }

    /// Slack's page forgets who was signed in on this computer.
    pub fn forget(&self) {
        let _ = self.view.clear_all_browsing_data();
    }

    pub fn focus(&self) {
        let _ = self.view.focus();
    }

    pub fn home(&self) {
        let _ = self.view.load_url(SLACK);
    }

    /// Hands an order of the assistant to the page.
    pub fn order(&self, script: &str) {
        let _ = self.view.evaluate_script(script);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_slack_and_its_sign_in_count() {
        for u in ["https://app.slack.com/client/T1/C1", "https://files.slack.com/x", "https://a.slack-edge.com/y", "https://accounts.google.com/o", "https://acme.okta.com/", "https://login.microsoftonline.com/"] {
            assert!(slackish(u), "{u}");
        }
        for u in ["http://app.slack.com/", "https://slack.com.evil.example/", "https://evilslack.com/", "https://app.slack.com@evil.example/", "https://example.com/?u=https://slack.com", "https://google.com/"] {
            assert!(!slackish(u), "{u}");
        }
        assert_eq!(origin("HTTPS://App.Slack.com/client?x"), "https://app.slack.com");
    }
}
