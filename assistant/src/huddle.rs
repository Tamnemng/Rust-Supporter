//! Huddles, Slack's calls. They run on Amazon Chime: Slack signs the owner in and hands over a Chime meeting and an
//! attendee, and the page joins that with amazon-chime-sdk-js (Apache-2.0), so sound and picture never pass through here.
//! What Slack is asked and what its line says about calls was learnt from slaq
//! (https://github.com/DangerBlack/slaq, MIT, Copyright (c) 2026 Daniele Baschieri).
//! Nothing here joins a call by itself. Only the page asks, on the owner's click, and the assistant has no way to.
use crate::{
    flow::App,
    slack::{Refused, Slack},
};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{MutexGuard, PoisonError},
};

/// A call going on in one chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub id: String,
    /// Who is in it now, not who passed through.
    pub who: Vec<String>,
    /// Somebody is calling the owner in it.
    pub ring: bool,
    /// The room and Chime's meeting that the invite brought, for a chat the owner cannot join by its own name.
    invite: Option<(String, Option<Value>)>,
}

impl Room {
    fn on(&self) -> bool {
        !self.who.is_empty() || self.ring
    }
}

#[derive(Default)]
pub struct Rooms {
    all: HashMap<String, Room>,
    /// The chat whose call the page is in.
    pub inside: Option<String>,
}

/// What Slack's line says about calls.
#[derive(Debug, PartialEq)]
pub enum Event {
    /// The room changed. `over` is Slack's own word that it ended.
    Room { chat: String, id: String, who: Vec<String>, over: bool },
    /// Somebody calls the owner. Slack sends it only for chats of two.
    Invite { chat: String, room: String, media: Option<Value> },
    /// They hung up before the owner answered.
    Cancel { chat: String },
}

/// One event of the line, when it is about calls.
pub fn read(v: &Value) -> Option<Event> {
    let get = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    match v["type"].as_str()? {
        "huddle_invite" => {
            let chat = get(v, "channel_id");
            if chat.is_empty() {
                return None;
            }
            Some(Event::Invite { chat, room: get(v, "call_id"), media: v["free_willy"].is_object().then(|| v["free_willy"].clone()) })
        }
        "huddle_invite_cancel" => {
            let chat = get(v, "channel_id");
            (!chat.is_empty()).then_some(Event::Cancel { chat })
        }
        // All three carry the whole room.
        "sh_room_update" | "sh_room_join" | "sh_room_leave" => {
            let room = v.get("room").filter(|r| r.is_object())?;
            // Old Slack calls have no `huddle`, only the room's own list.
            let chat = v["huddle"]["channel_id"].as_str().or_else(|| room["channels"][0].as_str()).filter(|c| !c.is_empty())?.to_string();
            let who = room["participants"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            Some(Event::Room { chat, id: get(room, "id"), who, over: room["has_ended"] == true })
        }
        _ => None,
    }
}

impl Rooms {
    #[cfg(test)]
    pub fn get(&self, chat: &str) -> Option<&Room> {
        self.all.get(chat)
    }

    /// Takes in what the line said, and gives the news for the page.
    pub fn apply(&mut self, e: Event, me: &str) -> Value {
        let chat = match e {
            Event::Room { chat, id, who, over } => {
                let ring = self.all.get(&chat).is_some_and(|r| r.ring);
                // A room nobody is in yet is also what a new call looks like before the caller is in it.
                if over || who.is_empty() && !ring {
                    self.all.remove(&chat);
                } else {
                    let r = self.all.entry(chat.clone()).or_default();
                    // An invite to another room would lead into a call that is over.
                    if r.invite.as_ref().is_some_and(|i| !i.0.is_empty() && !id.is_empty() && i.0 != id) {
                        r.invite = None;
                    }
                    if who.iter().any(|u| u == me) {
                        r.ring = false;
                    }
                    (r.id, r.who) = (id, who);
                }
                chat
            }
            Event::Invite { chat, room, media } => {
                let r = self.all.entry(chat.clone()).or_default();
                r.ring = true;
                // A ring again that carries nothing does not wipe out what the first one brought.
                if !room.is_empty() || media.is_some() {
                    r.invite = Some((room, media));
                }
                chat
            }
            Event::Cancel { chat } => {
                if let Some(r) = self.all.get_mut(&chat) {
                    r.ring = false;
                }
                chat
            }
        };
        self.all.retain(|_, r| r.on());
        self.news(&chat)
    }

    fn news(&self, chat: &str) -> Value {
        let r = self.all.get(chat);
        json!({"type":"huddle","chat":chat,"on":r.is_some_and(Room::on),"who":r.map_or(Vec::new(), |r| r.who.clone()),"ring":r.is_some_and(|r| r.ring)})
    }
}

impl Slack {
    pub fn rooms(&self) -> MutexGuard<'_, Rooms> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the page needs to join: Chime's meeting and attendee, as Slack gave them. Only when Slack points at Chime itself.
pub fn media(call: &Value) -> Result<Value> {
    let fw = &call["free_willy"];
    if !fw.is_object() {
        bail!("cuộc gọi này dùng kiểu cũ của Slack, RSP chưa vào được");
    }
    let (meeting, attendee) = (&fw["meeting"], &fw["attendee"]);
    let pick = |o: &Value, a: &str, b: &str| o[a].as_str().or(o[b].as_str()).unwrap_or("").to_string();
    let place = if meeting["MediaPlacement"].is_object() { &meeting["MediaPlacement"] } else { &meeting["mediaPlacement"] };
    let chime = |url: &str, scheme: &str| {
        reqwest::Url::parse(url).ok().is_some_and(|u| u.scheme() == scheme && u.host_str().is_some_and(|h| h.trim_end_matches('.').to_ascii_lowercase().ends_with(".chime.aws")))
    };
    if [pick(meeting, "MeetingId", "meetingId"), pick(attendee, "AttendeeId", "attendeeId"), pick(attendee, "JoinToken", "joinToken")].iter().any(String::is_empty) {
        bail!("Slack chưa đưa đủ thông tin để vào cuộc gọi");
    }
    let turn = pick(place, "TurnControlUrl", "turnControlUrl");
    if !chime(pick(place, "SignalingUrl", "signalingUrl").as_str(), "wss") || !(turn.is_empty() || chime(turn.as_str(), "https")) {
        bail!("Slack đưa chỗ gọi lạ, tôi không nối");
    }
    // The SDK reports to this address when it is there. The call does not need it.
    let mut meeting = meeting.clone();
    for k in ["MediaPlacement", "mediaPlacement"] {
        if let Some(p) = meeting.get_mut(k).and_then(Value::as_object_mut) {
            p.remove("EventIngestionUrl");
            p.remove("eventIngestionUrl");
        }
    }
    Ok(json!({"meeting":meeting,"attendee":attendee}))
}

/// Slack looked and said no to this chat, as it does to a guest. A busy Slack or an ended sign-in stays what it is.
fn refusal(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Refused>().is_some_and(|r| {
        !matches!(r.0.as_str(), "ratelimited" | "internal_error" | "fatal_error" | "invalid_auth" | "not_authed" | "account_inactive" | "token_revoked" | "token_expired")
    })
}

fn is_chat(id: &str) -> bool {
    (2..=30).contains(&id.len()) && id.starts_with(['C', 'D', 'G']) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl App {
    /// A word of Slack's line about calls. False when it is about something else.
    pub fn huddle_news(&self, v: &Value) -> bool {
        let Some(e) = read(v) else { return false };
        let me = self.slack.state().me.clone();
        let n = self.slack.rooms().apply(e, &me);
        self.slack.tell(n);
        true
    }

    /// What the page asks about calls. The answer to start and join goes to the page only.
    pub async fn huddle_ask(&self, what: &str, v: &Value) -> Result<Value> {
        let s = &self.slack;
        if what == "huddle_state" {
            let h = s.rooms();
            let items: Vec<Value> = v["chats"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3000).filter(|c| h.all.contains_key(*c)).map(|c| h.news(c)).collect();
            return Ok(json!({"items":items,"inside":h.inside}));
        }
        let chat = v["chat"].as_str().unwrap_or("");
        if !is_chat(chat) {
            bail!("không rõ cuộc gọi ở chat nào");
        }
        match what {
            "huddle_start" | "huddle_join" => self.huddle_enter(chat).await,
            // Slack's own app does not tell Slack either: the call ends for the owner when the page leaves Chime.
            "huddle_leave" => {
                let mut h = s.rooms();
                if h.inside.as_deref() == Some(chat) {
                    h.inside = None;
                }
                Ok(json!({"ok":true}))
            }
            // Only here: Slack is not told, as slaq does not tell it.
            "huddle_decline" => {
                let n = {
                    let mut h = s.rooms();
                    if let Some(r) = h.all.get_mut(chat) {
                        r.ring = false;
                    }
                    h.all.retain(|_, r| r.on());
                    h.news(chat)
                };
                s.tell(n);
                self.web.ring();
                Ok(json!({"ok":true}))
            }
            _ => bail!("không có lệnh này"),
        }
    }

    /// `rooms.join` joins the call of a chat, or starts one when there is none.
    async fn huddle_enter(&self, chat: &str) -> Result<Value> {
        let s = &self.slack;
        let invite = s.rooms().all.get(chat).and_then(|r| r.invite.clone());
        let call = match s.call("rooms.join", &[("channel_id", chat), ("regions", ""), ("multidevice", "false")]).await {
            Ok(v) => v["call"].clone(),
            Err(e) => match invite.filter(|_| refusal(&e)) {
                Some((room, given)) => self.huddle_invited(&room, given).await.ok_or(e)?,
                None => return Err(e),
            },
        };
        let m = media(&call)?;
        let n = {
            let mut h = s.rooms();
            h.inside = Some(chat.into());
            let rang = h.all.get_mut(chat).is_some_and(|r| std::mem::take(&mut r.ring));
            rang.then(|| h.news(chat))
        };
        if let Some(n) = n {
            s.tell(n);
            self.web.ring();
        }
        Ok(m)
    }

    /// A guest: by the room itself, then with what the invite brought.
    async fn huddle_invited(&self, room: &str, given: Option<Value>) -> Option<Value> {
        if !room.is_empty()
            && let Ok(v) = self.slack.call("rooms.join", &[("id", room), ("regions", ""), ("multidevice", "false")]).await
            && v["call"]["free_willy"].is_object()
        {
            return Some(v["call"].clone());
        }
        given.map(|m| json!({"free_willy":m}))
    }
}
