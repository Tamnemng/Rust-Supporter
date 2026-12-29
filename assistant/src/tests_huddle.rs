//! Huddles against a small Slack of our own: what is asked to start, join and leave, what is refused, and what the line tells.
use crate::{
    huddle::{Event, Rooms, read},
    slack::Creds,
    tests::{Rig, rig},
};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::broadcast,
};
use tokio_tungstenite::tungstenite::Message;

type Asked = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

struct Fake {
    base: String,
    asked: Asked,
    say: broadcast::Sender<String>,
}

const TOKEN: &str = "JOIN-TOKEN-SECRET-7f3a";
const SIGNAL: &str = "wss://signal.z3.ec1.m.chime.aws/control/m-1";

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// Slack's answer to `rooms.join`, cut down to what is read, in the shape of slaq's capture.
fn call(room: &str, signal: &str, attendee: &str) -> Value {
    json!({"call_id":room,"free_willy":{
        "meeting":{"MeetingId":"m-1","ExternalMeetingId":format!("T1-{room}-UME"),"MediaRegion":"eu-central-1","is_prewarmed":true,"MediaPlacement":{
            "SignalingUrl":signal,"AudioHostUrl":"h1.k.m3.ec1.app.chime.aws:3478","AudioFallbackUrl":"wss://wss.k.m3.ec1.app.chime.aws:443/calls/m-1",
            "TurnControlUrl":"https://2.cell.us-east-1.meetings.chime.aws/v2/turn_sessions","EventIngestionUrl":"https://data.svc.ue1.ingest.chime.aws/v1/client-events"}},
        "attendee":{"AttendeeId":attendee,"ExternalUserId":format!("T1-{room}-UME"),"JoinToken":TOKEN,"Capabilities":{"Audio":"SendReceive","Video":"SendReceive","Content":"SendReceive"}}}})
}

fn answer(method: &str, a: &HashMap<String, String>, base: &str) -> Value {
    let get = |k: &str| a.get(k).map_or("", String::as_str);
    let no = |why: &str| json!({"ok":false,"error":why});
    match method {
        "auth.test" => json!({"ok":true,"user_id":"UME","user":"tam","team":"Kho Vui","team_id":"T1"}),
        "users.list" => json!({"ok":true,"members":[{"id":"UME","name":"tam","profile":{"display_name":"Tum"}},{"id":"ULAN","name":"lan","profile":{"display_name":"Lan Vu"}},{"id":"UMINH","name":"minh","profile":{"display_name":"Minh"}}]}),
        "users.conversations" => json!({"ok":true,"channels":[{"id":"DLAN","is_im":true,"user":"ULAN"},{"id":"CDEV","name":"kho-dev"},{"id":"COLD","name":"cu"},{"id":"CEVIL","name":"la"},{"id":"CNO","name":"ngoai"}]}),
        "client.getWebSocketURL" => json!({"ok":true,"primary_websocket_url":format!("{}/ws", base.replace("http", "ws"))}),
        "rooms.join" => match (get("channel_id"), get("id")) {
            // Somebody else's chat, where the owner is only a guest.
            ("DGUEST" | "DSOLO", _) => no("permission_denied"),
            ("", "RGUEST") => json!({"ok":true,"call":call("RGUEST", SIGNAL, "a-room")}),
            ("", _) => no("room_not_found"),
            ("COLD", _) => json!({"ok":true,"call":{"call_id":"ROLD","token":"t","hostname":"h","port":443}}),
            ("CEVIL", _) => json!({"ok":true,"call":call("REVIL", "wss://signal.chime.aws.evil.example/control/m-1", "a-1")}),
            ("CNO", _) => no("not_in_channel"),
            (c, _) => json!({"ok":true,"call":call(&format!("R{c}"), SIGNAL, "a-1"),"huddle":{"id":format!("R{c}"),"channels":[c],"participants":[]}}),
        },
        _ => json!({"ok":true}),
    }
}

async fn fake() -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let f = Fake { base: base.clone(), asked: Default::default(), say: broadcast::channel(64).0 };
    let (asked, say) = (f.asked.clone(), f.say.clone());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l.accept().await {
            let (asked, say, base) = (asked.clone(), say.clone(), base.clone());
            tokio::spawn(async move {
                let mut b = [0; 7];
                sock.peek(&mut b).await.unwrap();
                if &b == b"GET /ws" {
                    let mut news = say.subscribe();
                    let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
                    ws.send(Message::text(r#"{"type":"hello"}"#)).await.unwrap();
                    loop {
                        tokio::select! {
                            x = news.recv() => { let Ok(x) = x else { return }; if ws.send(Message::text(x)).await.is_err() { return; } }
                            x = ws.next() => if !matches!(x, Some(Ok(_))) { return; }
                        }
                    }
                }
                let mut buf = vec![];
                let (head, body) = loop {
                    let mut b = [0; 8192];
                    let k = sock.read(&mut b).await.unwrap_or(0);
                    if k == 0 {
                        return;
                    }
                    buf.extend(&b[..k]);
                    let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buf[..i]).to_string();
                    let len: usize = head.to_lowercase().lines().find_map(|x| x.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
                    if buf.len() >= i + 4 + len {
                        break (head, String::from_utf8_lossy(&buf[i + 4..]).to_string());
                    }
                };
                let method = head.split_whitespace().nth(1).unwrap().trim_start_matches("/api/").to_string();
                let args: HashMap<String, String> = body.split('&').filter_map(|x| x.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
                asked.lock().unwrap().push((method.clone(), args.clone()));
                let v = answer(&method, &args, &base).to_string();
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{v}", v.len()).as_bytes()).await;
            });
        }
    });
    f
}

impl Fake {
    fn of(&self, method: &str) -> Vec<HashMap<String, String>> {
        self.asked.lock().unwrap().iter().filter(|x| x.0 == method).map(|x| x.1.clone()).collect()
    }
    fn says(&self, v: Value) {
        self.say.send(v.to_string()).unwrap();
    }
}

async fn soon(what: &str, f: impl Fn() -> bool) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("chưa thấy: {what}");
}

async fn joined() -> (Rig, Fake) {
    let (r, f) = (rig("fyi").await, fake().await);
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-THU".into(), cookie: "xoxd-THU".into(), url: format!("{}/", f.base) });
    let app = r.app.clone();
    tokio::spawn(async move { app.slack_live().await });
    soon("nối", || r.app.slack.on()).await;
    (r, f)
}

/// As the page asks.
async fn ask(r: &Rig, v: Value) -> anyhow::Result<Value> {
    r.app.slack_ask(&v).await
}

fn invite(chat: &str, room: &str) -> Value {
    json!({"type":"huddle_invite","call_id":room,"channel_id":chat,"sender_user_id":"ULAN","team_id":"T1"})
}

fn room(kind: &str, chat: &str, id: &str, who: &[&str]) -> Value {
    json!({"type":kind,"event_ts":"1790760401.000200","huddle":{"channel_id":chat},"user":"ULAN",
        "room":{"id":id,"call_family":"huddle","channels":[chat],"created_by":"ULAN","has_ended":false,"participant_history":who,"participants":who}})
}

fn ringing(r: &Rig, chat: &str) -> bool {
    r.app.slack.rooms().get(chat).is_some_and(|x| x.ring)
}

/// Everything under the data folder, as text.
fn kept(r: &Rig) -> String {
    std::fs::read_dir(&r.app.data).unwrap().flatten().filter(|e| e.path().is_file()).map(|e| String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()).to_string()).collect()
}

#[tokio::test]
async fn a_click_starts_a_call_with_just_what_chime_needs() {
    let (r, f) = joined().await;
    let seq = ask(&r, json!({"what":"home"})).await.unwrap()["seq"].as_i64().unwrap();
    let got = ask(&r, json!({"what":"huddle_start","chat":"CDEV"})).await.unwrap();
    let mut keys: Vec<String> = got.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["attendee", "meeting"]);
    assert_eq!((&got["attendee"]["JoinToken"], &got["attendee"]["AttendeeId"]), (&json!(TOKEN), &json!("a-1")));
    assert_eq!(got["meeting"]["MediaPlacement"]["SignalingUrl"], SIGNAL);
    assert!(got["meeting"]["MediaPlacement"]["EventIngestionUrl"].is_null());
    let asked = f.of("rooms.join");
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0]["channel_id"].as_str(), asked[0]["regions"].as_str(), asked[0]["multidevice"].as_str(), asked[0]["token"].as_str()), ("CDEV", "", "false", "xoxc-THU"));
    // Slack's own sign-in stays here; Chime's token goes to the page and nowhere else.
    assert!(!got.to_string().contains("xoxc") && !got.to_string().contains("xoxd"));
    assert!(r.app.slack.since(seq).is_none_or(|v| !v.to_string().contains(TOKEN)));
    assert!(!kept(&r).contains(TOKEN));
    assert_eq!(r.app.slack.rooms().inside.as_deref(), Some("CDEV"));
    // Joining a call that is there asks the same.
    ask(&r, json!({"what":"huddle_join","chat":"DLAN"})).await.unwrap();
    assert_eq!(f.of("rooms.join")[1]["channel_id"], "DLAN");
}

#[tokio::test]
async fn a_guest_joins_by_the_room_and_else_by_what_the_invite_brought() {
    let (r, f) = joined().await;
    f.says(invite("DGUEST", "RGUEST"));
    soon("chuông", || ringing(&r, "DGUEST")).await;
    let got = ask(&r, json!({"what":"huddle_join","chat":"DGUEST"})).await.unwrap();
    assert_eq!(got["attendee"]["AttendeeId"], "a-room");
    let asked: Vec<(String, String)> = f.of("rooms.join").iter().map(|a| (a.get("channel_id").cloned().unwrap_or_default(), a.get("id").cloned().unwrap_or_default())).collect();
    assert_eq!(asked, [("DGUEST".to_string(), String::new()), (String::new(), "RGUEST".to_string())]);
    // Answering stops the ring.
    assert!(!ringing(&r, "DGUEST"));

    let mut solo = invite("DSOLO", "RSOLO");
    solo["free_willy"] = call("RSOLO", SIGNAL, "a-invite")["free_willy"].clone();
    f.says(solo);
    soon("chuông", || ringing(&r, "DSOLO")).await;
    let got = ask(&r, json!({"what":"huddle_join","chat":"DSOLO"})).await.unwrap();
    assert_eq!(got["attendee"]["AttendeeId"], "a-invite");
    assert_eq!(f.of("rooms.join").last().unwrap()["id"], "RSOLO");
}

#[tokio::test]
async fn leaving_and_saying_no_ask_slack_nothing() {
    let (r, f) = joined().await;
    ask(&r, json!({"what":"huddle_start","chat":"DLAN"})).await.unwrap();
    let n = f.asked.lock().unwrap().len();
    assert_eq!(ask(&r, json!({"what":"huddle_leave","chat":"DLAN"})).await.unwrap()["ok"], true);
    assert_eq!(r.app.slack.rooms().inside, None);

    let seq = ask(&r, json!({"what":"home"})).await.unwrap()["seq"].as_i64().unwrap();
    f.says(invite("DLAN", "RLAN"));
    soon("chuông", || ringing(&r, "DLAN")).await;
    ask(&r, json!({"what":"huddle_decline","chat":"DLAN"})).await.unwrap();
    assert!(!ringing(&r, "DLAN"));
    let news = r.app.slack.since(seq).unwrap()["news"].clone();
    assert_eq!(news.as_array().unwrap().last().unwrap(), &json!({"type":"huddle","chat":"DLAN","on":false,"who":[],"ring":false}));
    // Slack's own app does not tell Slack either; only the line was read.
    let after: Vec<String> = f.asked.lock().unwrap()[n..].iter().map(|x| x.0.clone()).filter(|m| m.starts_with("rooms.") || m.starts_with("calls.")).collect();
    assert!(after.is_empty(), "{after:?}");
}

#[tokio::test]
async fn what_slack_refuses_is_said_plainly() {
    let (r, _f) = joined().await;
    for (chat, says) in [("COLD", "kiểu cũ"), ("CEVIL", "chỗ gọi lạ"), ("CNO", "không ở trong kênh"), ("DGUEST", "permission_denied")] {
        let e = ask(&r, json!({"what":"huddle_start","chat":chat})).await.unwrap_err().to_string();
        assert!(e.contains(says), "{chat}: {e}");
    }
    for v in [json!({"what":"huddle_join","chat":"../x"}), json!({"what":"huddle_join"}), json!({"what":"huddle_join","chat":"CDEV&id=R1"})] {
        assert!(ask(&r, v.clone()).await.is_err(), "{v}");
    }
    assert_eq!(r.app.slack.rooms().inside, None);
    // Without Slack there is no call either.
    let lone = rig("fyi").await;
    assert!(ask(&lone, json!({"what":"huddle_start","chat":"CDEV"})).await.unwrap_err().to_string().contains("chưa nối"));
}

#[tokio::test]
async fn the_line_tells_who_is_in_and_who_rings_and_joins_nothing() {
    let (r, f) = joined().await;
    let seq = ask(&r, json!({"what":"home"})).await.unwrap()["seq"].as_i64().unwrap();
    let news = || -> Vec<Value> { r.app.slack.since(seq).map(|v| v["news"].as_array().cloned().unwrap_or_default()).unwrap_or_default().into_iter().filter(|n| n["type"] == "huddle").collect() };
    let want = |chat: &str, on: bool, who: &[&str], ring: bool| json!({"type":"huddle","chat":chat,"on":on,"who":who,"ring":ring});

    f.says(invite("DLAN", "RLAN"));
    soon("mời", || news().len() == 1).await;
    // The first word of a new room, still empty, does not stop the ring.
    f.says(room("sh_room_update", "DLAN", "RLAN", &[]));
    f.says(room("sh_room_join", "DLAN", "RLAN", &["ULAN"]));
    soon("vào", || news().len() == 3).await;
    f.says(json!({"type":"huddle_invite_cancel","channel_id":"DLAN","team_id":"T1"}));
    // In a channel nobody calls the owner: the call is just there.
    f.says(room("sh_room_join", "CDEV", "RDEV", &["ULAN", "UMINH"]));
    soon("kênh", || news().len() == 5).await;
    assert_eq!(news(), [want("DLAN", true, &[], true), want("DLAN", true, &[], true), want("DLAN", true, &["ULAN"], true), want("DLAN", true, &["ULAN"], false), want("CDEV", true, &["ULAN", "UMINH"], false)]);

    let state = ask(&r, json!({"what":"huddle_state","chats":["DLAN","CDEV","CNO"]})).await.unwrap();
    assert_eq!(state["items"], json!([want("DLAN", true, &["ULAN"], false), want("CDEV", true, &["ULAN", "UMINH"], false)]));

    f.says(room("sh_room_leave", "DLAN", "RLAN", &[]));
    let mut over = room("sh_room_update", "CDEV", "RDEV", &["UMINH"]);
    over["room"]["has_ended"] = json!(true);
    f.says(over);
    soon("hết", || news().len() == 7).await;
    assert_eq!(news()[5..], [want("DLAN", false, &[], false), want("CDEV", false, &[], false)]);
    assert_eq!(ask(&r, json!({"what":"huddle_state","chats":["DLAN","CDEV"]})).await.unwrap()["items"], json!([]));
    // Ringing, rooms and their ends: none of it got the owner into a call.
    assert!(f.of("rooms.join").is_empty());
    assert_eq!(r.app.slack.rooms().inside, None);
}

#[test]
fn the_shapes_slaq_saw_are_read_and_the_rest_is_not() {
    let mut e = room("sh_room_join", "D1", "R1", &["U1"]);
    e.as_object_mut().unwrap().remove("huddle");
    assert_eq!(read(&e), Some(Event::Room { chat: "D1".into(), id: "R1".into(), who: vec!["U1".into()], over: false }));
    for e in [json!({"type":"message","channel":"C1"}), json!({"type":"huddle_invite"}), json!({"type":"sh_room_join"}), json!({"type":"huddle_invite_cancel","channel_id":""})] {
        assert_eq!(read(&e), None, "{e}");
    }
    // The owner in the room stops the ring; an invite for a room that is over is forgotten.
    let mut h = Rooms::default();
    h.apply(read(&invite("D1", "R1")).unwrap(), "UME");
    h.apply(read(&room("sh_room_join", "D1", "R1", &["U1", "UME"])).unwrap(), "UME");
    assert!(!h.get("D1").unwrap().ring);
    h.apply(read(&room("sh_room_join", "D1", "R2", &["U1"])).unwrap(), "UME");
    assert_eq!(h.get("D1").unwrap().id, "R2");
}
