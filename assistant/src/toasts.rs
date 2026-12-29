//! Reads what other apps show as Windows notifications.
use anyhow::{Result, bail};
use windows::{
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access},
        NotificationKinds, UserNotification,
    },
    core::Result as Win,
};

pub struct Toast {
    /// Stable for one notification, so a restart does not handle it twice.
    pub id: String,
    pub title: String,
    pub text: String,
}

/// The link a click on the notification would open. The listener API leaves it out, Windows' own store has it.
pub fn link(id: &str) -> Option<String> {
    let (n, at) = id.split_once('-')?;
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft/Windows/Notifications/wpndatabase.db");
    let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(std::time::Duration::from_secs(2)).ok()?;
    let xml: String = db
        .query_row("SELECT CAST(Payload AS TEXT) FROM Notification WHERE Id=? AND ArrivalTime=?", [n.parse::<i64>().ok()?, at.parse().ok()?], |r| r.get(0))
        .ok()?;
    clean(xml.split_once("launch=\"")?.1.split_once('"')?.0)
}

/// For a task saved without its link: the link and text of its most telling message, only when every message is still
/// in Windows' store and all of them are in one thread.
pub fn find(title: &str, texts: &[&str]) -> Option<(String, String)> {
    let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft/Windows/Notifications/wpndatabase.db");
    let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(std::time::Duration::from_secs(2)).ok()?;
    let mut q = db.prepare("SELECT CAST(Payload AS TEXT) FROM Notification WHERE Type='toast' AND CAST(Payload AS TEXT) LIKE '%slack://%' ORDER BY ArrivalTime").ok()?;
    let all: Vec<String> = q.query_map([], |r| r.get(0)).ok()?.filter_map(Result::ok).collect();
    one_thread(&all, title, texts)
}

pub fn one_thread(toasts: &[String], title: &str, texts: &[&str]) -> Option<(String, String)> {
    use crate::sender::{mark, plain};
    let seen: Vec<(String, String)> = toasts.iter().filter_map(|xml| {
        let link = clean(xml.split_once("launch=\"")?.1.split_once('"')?.0)?;
        let mut parts = xml.split("<text").skip(1).filter_map(|p| Some(unescape(p.split_once('>')?.1.split_once("</text>")?.0)));
        let name = parts.next()?;
        (plain(&name) == plain(title)).then(|| (link, plain(&parts.collect::<String>())))
    }).collect();
    let thread = |l: &str| l.split_once("thread_ts=").map(|x| x.1.to_string());
    let mut found: Option<(String, String)> = None;
    for text in texts {
        let want = plain(text);
        let mut hits = seen.iter().filter(|x| !want.is_empty() && x.1 == want).peekable();
        hits.peek()?;
        for (link, _) in hits {
            if found.as_ref().is_some_and(|f| thread(&f.0) != thread(link)) {
                return None;
            }
            // The longest message is the surest sign of the right thread. "@Tâm" alone is in many.
            if found.as_ref().is_none_or(|f| mark(text).chars().count() >= mark(&f.1).chars().count()) {
                found = Some((link.clone(), text.to_string()));
            }
        }
    }
    found
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// "channel id:thread time" of a link made by `clean`.
pub fn thread_key(link: &str) -> Option<String> {
    let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    Some(format!("{}:{}", get("id")?, get("thread_ts")?))
}

/// Whether the message stands in the channel itself, not below another one.
pub fn on_top(link: &str) -> bool {
    let get = |k: &str| link.split(['?', '&']).find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    get("message").is_some_and(|m| Some(m) == get("thread_ts"))
}

/// Rebuilds a message link from its parts, so nothing else in it can be opened. A reply goes under the message itself
/// when it is not in a thread yet.
pub fn clean(raw: &str) -> Option<String> {
    let raw = raw.replace("&amp;", "&");
    let query = raw.strip_prefix("slack://channel?")?;
    let get = |k: &str| {
        query.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('='))
            .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
    };
    let (team, id, message) = (get("team")?, get("id")?, get("message")?);
    Some(format!("slack://channel?team={team}&id={id}&message={message}&thread_ts={}", get("thread_ts").unwrap_or(message)))
}

/// Notices changes in Windows' own store of notifications. Asking it costs microseconds, while listing all notifications
/// takes about 40 ms of processor time, and the listener's change event is refused to programs without a package.
pub struct Changes(Option<(rusqlite::Connection, i64)>);

impl Changes {
    pub fn new() -> Self {
        Self(Self::open())
    }

    fn open() -> Option<(rusqlite::Connection, i64)> {
        let path = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft/Windows/Notifications/wpndatabase.db");
        let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        let v = version(&db)?;
        Some((db, v))
    }

    /// None when that store cannot be read, and only listing is left.
    pub fn any(&mut self) -> Option<bool> {
        let now = self.0.as_ref().and_then(|x| version(&x.0));
        match (&mut self.0, now) {
            (Some((_, seen)), Some(now)) => Some(std::mem::replace(seen, now) != now),
            _ => {
                self.0 = Self::open();
                None
            }
        }
    }
}

fn version(db: &rusqlite::Connection) -> Option<i64> {
    db.query_row("PRAGMA data_version", [], |r| r.get(0)).ok()
}

/// Only looks. `allowed` also asks Windows for it.
pub fn permitted() -> bool {
    UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()).is_ok_and(|a| a == Access::Allowed)
}

pub fn allowed() -> Result<()> {
    let l = UserNotificationListener::Current()?;
    if l.GetAccessStatus()? != Access::Allowed && l.RequestAccessAsync()?.join()? != Access::Allowed {
        bail!("Windows chưa cho đọc thông báo. Mở Cài đặt > Quyền riêng tư và bảo mật > Thông báo để bật");
    }
    Ok(())
}

fn read(n: &UserNotification, apps: &[String]) -> Win<Option<Toast>> {
    let app = n.AppInfo()?.AppUserModelId()?.to_string();
    if !apps.iter().any(|a| app.contains(a.as_str())) {
        return Ok(None);
    }
    let texts = n
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?;
    let mut lines = vec![];
    for i in 0..texts.Size()? {
        lines.push(texts.GetAt(i)?.Text()?.to_string());
    }
    if lines.len() < 2 {
        return Ok(None);
    }
    Ok(Some(Toast {
        id: format!("{}-{}", n.Id()?, n.CreationTime()?.UniversalTime),
        title: lines.remove(0).trim().to_string(),
        text: lines.join("\n"),
    }))
}

/// Current notifications of the chosen apps, oldest first.
pub fn list(apps: &[String]) -> Result<Vec<Toast>> {
    let all = UserNotificationListener::Current()?
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .join()?;
    let mut out = vec![];
    for i in 0..all.Size()? {
        // One app without identity must not hide the others.
        if let Ok(Some(t)) = read(&all.GetAt(i)?, apps) {
            out.push(t);
        }
    }
    out.sort_by_key(|t| t.id.rsplit('-').next().and_then(|x| x.parse::<i64>().ok()));
    Ok(out)
}
