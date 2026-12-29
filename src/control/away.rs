//! Lets the owner answer a review from somewhere else, through the program that started this process.
//!
//! The way there comes from the starter's environment and is never part of a tool, a result or a log, so the model
//! whose action is under review can neither answer nor learn where answers come from. The card on this computer
//! stays, and whichever answer comes first counts. Every check that follows a click on it follows this one too.
use std::{net::SocketAddr, time::Duration};

use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

use crate::{
    desktop::WindowInfo,
    overlay::{ReviewAction, ReviewDetails, ReviewPrompt},
};

pub const OWNER_REVIEW: &str = "DESKDIVE_OWNER_REVIEW";
/// Somebody who is not at the computer needs longer than one who is.
pub(super) const AWAY: Duration = Duration::from_secs(300);

#[derive(Clone, PartialEq, Eq)]
pub struct AwayReview {
    at: SocketAddr,
    secret: String,
}

impl std::fmt::Debug for AwayReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AwayReview")
    }
}

impl AwayReview {
    /// `address/secret`. Only this computer may be asked.
    pub fn parse(text: &str) -> Option<Self> {
        let (at, secret) = text.split_once('/')?;
        let at: SocketAddr = at.parse().ok()?;
        (at.ip().is_loopback() && secret.len() >= 32).then(|| Self {
            at,
            secret: secret.into(),
        })
    }

    pub fn from_env() -> Option<Self> {
        Self::parse(&std::env::var(OWNER_REVIEW).ok()?)
    }

    /// The owner's answer, or None when nobody could be asked.
    pub(super) async fn ask(
        self,
        prompt: ReviewPrompt,
        window: Option<WindowInfo>,
        lines: Option<usize>,
    ) -> Option<bool> {
        let mut socket = TcpStream::connect(self.at).await.ok()?;
        let line = format!(
            "{}\n",
            json!({"secret":self.secret,"presentation":prompt.presentation_id,"seconds":AWAY.as_secs(),
                "step":step(&prompt.details),"window":window.map(|w| json!({"app":w.app,"title":w.title})),"lines":lines})
        );
        socket.write_all(line.as_bytes()).await.ok()?;
        let mut answer = String::new();
        BufReader::new(socket).read_line(&mut answer).await.ok()?;
        // The answer names the card it was given to.
        match answer.trim().split_once(' ') {
            Some((word, id)) if id == prompt.presentation_id.to_string() => match word {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

/// What the card on this computer shows, which leaves out text that goes into a field nobody could identify.
fn step(d: &ReviewDetails) -> serde_json::Value {
    let (kind, more) = match &d.action {
        ReviewAction::StillExport => ("still_export", json!(null)),
        ReviewAction::Move => ("move", json!(null)),
        ReviewAction::Click { button, count } => ("click", json!({"button":button,"count":count})),
        ReviewAction::Drag => ("drag", json!(null)),
        ReviewAction::Scroll { delta } => ("scroll", json!(delta)),
        ReviewAction::Key { chord } => ("key", json!(chord)),
        ReviewAction::Text { characters } => ("text", json!(characters)),
        ReviewAction::Paste { characters } => ("paste", json!(characters)),
        ReviewAction::Wait { ms } => ("wait", json!(ms)),
        ReviewAction::LaunchApp => ("launch_app", json!(null)),
        ReviewAction::OpenUrl => ("open_url", json!(null)),
        ReviewAction::FocusWindow => ("focus_window", json!(null)),
        ReviewAction::Block { steps } => ("block", json!(steps)),
    };
    json!({"kind":kind,"more":more,"target":d.target,"application":d.application,"effect":d.effect})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_with_a_real_secret_is_asked() {
        let secret = "s".repeat(32);
        assert!(AwayReview::parse(&format!("127.0.0.1:9/{secret}")).is_some());
        for bad in ["", "127.0.0.1:9", "127.0.0.1:9/short"] {
            assert!(AwayReview::parse(bad).is_none());
        }
        for host in ["10.0.0.2:9", "0.0.0.0:9", "example.com:9"] {
            assert!(AwayReview::parse(&format!("{host}/{secret}")).is_none());
        }
        let shown = format!("{:?}", AwayReview::parse(&format!("127.0.0.1:9/{secret}")));
        assert!(!shown.contains(&secret));
    }
}
