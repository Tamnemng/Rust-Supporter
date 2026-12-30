//! The line, against a made-up RSP on a pipe of the test's own: it answers orders as Slack's page would.
use crate::{line::{AWAY, path}, sender::Pressed, slack::{Refused, Slack, unreached}, tests::rig, tests_slack::soon};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{sync::{Arc, Mutex}, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient},
    sync::mpsc,
};

async fn open(p: &str, write: bool) -> NamedPipeClient {
    for _ in 0..250 {
        let mut o = ClientOptions::new();
        if write { o.read(false) } else { o.write(false) };
        if let Ok(c) = o.open(p) {
            return c;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("không mở được {p}");
}

/// RSP with Slack's page in it, as far as the pipes can tell.
struct Page {
    to: NamedPipeClient,
    from: Lines<BufReader<NamedPipeClient>>,
}

async fn page(name: &str) -> Page {
    let mut to = open(&path(name, "up"), true).await;
    to.write_all(b"{\"t\":\"hello\",\"key\":\"kiem-tra-1234\"}\n").await.unwrap();
    let mut from = BufReader::new(open(&path(name, "down"), false).await).lines();
    let hello: Value = serde_json::from_str(&from.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(hello, json!({"t":"hello","key":"kiem-tra-1234"}));
    Page { to, from }
}

impl Page {
    async fn say(&mut self, v: Value) {
        self.to.write_all(format!("{v}\n").as_bytes()).await.unwrap();
    }

    async fn signed_in(&mut self) {
        self.say(json!({"t":"who","signed_in":true,"team":"T1","user":"UME"})).await;
        self.say(json!({"t":"sock","open":true})).await;
    }

    async fn next(&mut self, wait: Duration) -> Option<Value> {
        match tokio::time::timeout(wait, self.from.next_line()).await {
            Ok(Ok(Some(l))) => Some(serde_json::from_str(&l).unwrap()),
            _ => None,
        }
    }

    async fn order(&mut self) -> Value {
        self.next(Duration::from_secs(5)).await.expect("chưa có việc nào tới")
    }

    async fn answer(&mut self, o: &Value, status: u16, body: Value) {
        self.say(json!({"t":"re","id":o["id"],"ok":true,"status":status,"retry_after":if status == 429 { json!(1) } else { Value::Null },"body":body.to_string()})).await;
    }
}

/// A line that serves, with RSP connected and signed in.
async fn up() -> (Arc<Slack>, Page) {
    let s = Arc::new(Slack::default());
    s.pipe.serve().unwrap();
    let mut p = page(s.pipe.name()).await;
    p.signed_in().await;
    soon("RSP sẵn sàng", || s.pipe.ready()).await;
    (s, p)
}

#[tokio::test]
async fn a_call_goes_to_the_page_and_comes_back() {
    let (s, mut p) = up().await;
    let asked = { let s = s.clone(); tokio::spawn(async move { s.call("conversations.info", &[("channel", "C1")]).await }) };
    let o = p.order().await;
    assert_eq!((o["do"].as_str(), o["method"].as_str(), &o["args"]), (Some("api"), Some("conversations.info"), &json!({"channel":"C1"})));
    // The sign-in stays in the page.
    assert!(!o.to_string().contains("token") && !o.to_string().contains("xox"));
    p.answer(&o, 200, json!({"ok":true,"channel":{"id":"C1","name":"kho"}})).await;
    assert_eq!(asked.await.unwrap().unwrap()["channel"]["name"], "kho");
    // Slack's own no, and its "slow down" asked again after the time it gave.
    let asked = { let s = s.clone(); tokio::spawn(async move { s.call("chat.delete", &[("channel", "C1"), ("ts", "1.000001")]).await }) };
    let o = p.order().await;
    p.answer(&o, 429, json!({})).await;
    let o = p.order().await;
    p.answer(&o, 200, json!({"ok":false,"error":"message_not_found"})).await;
    let e = asked.await.unwrap().unwrap_err();
    assert_eq!(e.downcast_ref::<Refused>().map(|r| r.0.as_str()), Some("message_not_found"));
    // A token is never handed to the page, not even by mistake.
    assert!(s.pipe.api("auth.test", &[("token", "x")]).await.is_err() && s.pipe.api("auth.test;x", &[]).await.is_err());
    assert!(p.next(Duration::from_millis(200)).await.is_none());
}

#[tokio::test]
async fn without_rsp_nothing_is_sent_and_it_says_why() {
    let s = Slack::default();
    // Not even listening yet: as before, Slack is not connected.
    assert!(!unreached(&s.call("auth.test", &[]).await.unwrap_err()));
    s.pipe.serve().unwrap();
    let e = s.call("auth.test", &[]).await.unwrap_err();
    assert!(unreached(&e) && e.to_string() == AWAY, "{e}");
    // RSP is open but nobody signed in.
    let mut p = page(s.pipe.name()).await;
    p.say(json!({"t":"who","signed_in":false,"team":"","user":""})).await;
    soon("RSP", || s.pipe.up()).await;
    let e = s.call("auth.test", &[]).await.unwrap_err();
    assert!(unreached(&e) && e.to_string() == AWAY, "{e}");
    assert!(p.next(Duration::from_millis(200)).await.is_none() && !s.pipe.ready());
}

#[tokio::test]
async fn a_message_whose_answer_is_lost_is_never_sent_again() {
    let (s, mut p) = up().await;
    let sent = { let s = s.clone(); tokio::spawn(async move { s.post("C1", "", "xong rồi", "dau-1", false).await }) };
    let o = p.order().await;
    assert_eq!((o["method"].as_str(), o["args"]["text"].as_str()), (Some("chat.postMessage"), Some("xong rồi")));
    // RSP goes away before it answers.
    drop(p);
    let e = sent.await.unwrap().unwrap_err();
    assert!(e.is::<Pressed>(), "{e}");
    soon("RSP đi", || !s.pipe.up()).await;
    let mut p = page(s.pipe.name()).await;
    p.signed_in().await;
    assert!(p.next(Duration::from_millis(500)).await.is_none());
}

#[tokio::test]
async fn files_come_and_go_in_pieces() {
    let (s, mut p) = up().await;
    let data: Vec<u8> = (0..600_000u32).map(|i| (i % 251) as u8).collect();
    let got = { let s = s.clone(); tokio::spawn(async move { s.file("https://files.slack.com/files-pri/T1-F1/a.png").await }) };
    let o = p.order().await;
    assert_eq!((o["do"].as_str(), o["url"].as_str(), o["most"].as_u64()), (Some("file"), Some("https://files.slack.com/files-pri/T1-F1/a.png"), Some(crate::slack::FILE as u64)));
    let parts: Vec<&[u8]> = data.chunks(crate::line::PART).collect();
    for (n, c) in parts.iter().enumerate() {
        p.say(json!({"t":"re","id":o["id"],"part":n,"data":STANDARD.encode(c)})).await;
    }
    p.say(json!({"t":"re","id":o["id"],"ok":true,"status":200,"type":"image/png","parts":parts.len()})).await;
    assert_eq!(got.await.unwrap().unwrap(), ("image/png".to_string(), data.clone()));
    // Only Slack's own places, and nothing for them is asked.
    assert!(s.file("https://evil.example/a.png").await.is_err() && s.file("http://files.slack.com/a").await.is_err());
    assert!(p.next(Duration::from_millis(200)).await.is_none());
    // A file for the work of a task may be larger, and its order says so.
    let got = { let s = s.clone(); tokio::spawn(async move { s.fetch("https://files.slack.com/files-pri/T1-F2/b.docx").await }) };
    let o = p.order().await;
    assert_eq!((o["do"].as_str(), o["most"].as_u64()), (Some("file"), Some(crate::slack::LOAD as u64)));
    p.say(json!({"t":"re","id":o["id"],"part":0,"data":STANDARD.encode(b"PK")})).await;
    p.say(json!({"t":"re","id":o["id"],"ok":true,"status":200,"type":"application/x","parts":1})).await;
    assert_eq!(got.await.unwrap().unwrap().1, b"PK");
    // Uploads: pieces first, then the order to send them.
    let put = { let s = s.clone(); let d = data.clone(); tokio::spawn(async move { s.pipe.put("https://files.slack.com/upload/v1/X", &d).await }) };
    let mut back = vec![];
    loop {
        let o = p.order().await;
        if o["do"] == "put" {
            assert_eq!((o["url"].as_str(), o["parts"].as_u64()), (Some("https://files.slack.com/upload/v1/X"), Some(parts.len() as u64)));
            p.say(json!({"t":"re","id":o["id"],"ok":true,"status":200})).await;
            break;
        }
        assert_eq!(o["do"], "piece");
        back.extend(STANDARD.decode(o["data"].as_str().unwrap()).unwrap());
        p.say(json!({"t":"re","id":o["id"],"ok":true})).await;
    }
    assert_eq!((put.await.unwrap().unwrap(), back == data), (200, true));
}

#[tokio::test]
async fn one_rsp_at_a_time_and_no_endless_lines() {
    let (s, mut p) = up().await;
    let second = ClientOptions::new().read(false).open(path(s.pipe.name(), "up"));
    assert_eq!(second.err().and_then(|e| e.raw_os_error()), Some(231));
    // An order larger than a line may be is not sent at all.
    let big = "x".repeat(crate::line::MOST + 1);
    assert!(s.pipe.api("chat.postMessage", &[("text", &big)]).await.is_err());
    assert!(p.next(Duration::from_millis(200)).await.is_none());
    // A line from RSP that never ends costs RSP its connection.
    p.to.write_all(&vec![b'a'; crate::line::MOST + 10]).await.ok();
    soon("RSP bị ngắt", || !s.pipe.up()).await;
}

fn slackish(method: &str) -> Value {
    match method {
        "auth.test" => json!({"ok":true,"user_id":"UME","user":"tam","team":"Kho Vui","team_id":"T1"}),
        "users.list" => json!({"ok":true,"members":[{"id":"UME","name":"tam","profile":{"display_name":"Tum"}},{"id":"ULAN","name":"lan","profile":{"display_name":"Lan Vu"}}]}),
        "users.conversations" => json!({"ok":true,"channels":[{"id":"DLAN","is_im":true,"user":"ULAN"}]}),
        "client.counts" => json!({"ok":true,"ims":[{"id":"DLAN","has_unreads":false,"last_read":"5.000001","latest":"5.000001"}]}),
        _ => json!({"ok":true}),
    }
}

/// RSP answering every order as a small Slack would, and passing on what it is given.
fn answering(p: Page) -> (mpsc::UnboundedSender<Value>, Arc<Mutex<Vec<Value>>>) {
    let (put, mut queue) = mpsc::unbounded_channel::<Value>();
    let seen = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    let Page { mut to, mut from } = p;
    tokio::spawn(async move {
        loop {
            let say = tokio::select! {
                l = from.next_line() => {
                    let Ok(Some(l)) = l else { return };
                    let o: Value = serde_json::from_str(&l).unwrap();
                    s.lock().unwrap().push(o.clone());
                    json!({"t":"re","id":o["id"],"ok":true,"status":200,"retry_after":null,"body":slackish(o["method"].as_str().unwrap_or("")).to_string()})
                }
                Some(v) = queue.recv() => v,
            };
            if to.write_all(format!("{say}\n").as_bytes()).await.is_err() {
                return;
            }
        }
    });
    (put, seen)
}

#[tokio::test]
async fn what_the_page_s_socket_hears_reaches_the_assistant() {
    let r = rig("reply").await;
    let app = r.app.clone();
    let live = app.clone();
    tokio::spawn(async move { live.slack_live().await });
    let s = &r.app.slack;
    let p = page(s.pipe.name()).await;
    let (say, seen) = answering(p);
    soon("RSP", || s.pipe.up()).await;
    assert!(!s.on() && s.state().why == AWAY);
    // Just opened is not signed out, and a page that starts to wait now has a number to go on from.
    let home = app.slack_ask(&json!({"what":"home"})).await.unwrap();
    assert!(home["on"] == false && home["busy"] == true, "{home}");
    let from = home["seq"].as_i64().unwrap();
    assert!(s.since(from).is_none());
    say.send(json!({"t":"who","signed_in":true,"team":"T1","user":"UME"})).unwrap();
    say.send(json!({"t":"sock","open":true})).unwrap();
    soon("nối", || s.on()).await;
    soon("trang nghe", || s.since(from).is_some_and(|v| v["again"] == false && v["news"][0] == json!({"type":"on","on":true}))).await;
    assert!(app.slack_ask(&json!({"what":"home"})).await.unwrap()["busy"] == false);
    assert!(seen.lock().unwrap().iter().all(|o| o["do"] == "api" && !o.to_string().contains("xox")));
    say.send(json!({"t":"frame","text":json!({"type":"message","channel":"DLAN","user":"ULAN","ts":"50.000001","text":"xong chưa em"}).to_string()})).unwrap();
    soon("tin tới", || s.state().chats.get("DLAN").is_some_and(|c| c.last == "50.000001" && c.unread)).await;
    // The page's socket closes: the assistant says so, and catches up when it opens again.
    say.send(json!({"t":"sock","open":false})).unwrap();
    soon("mất nối", || !s.on()).await;
    let before = seen.lock().unwrap().iter().filter(|o| o["method"] == "client.counts").count();
    say.send(json!({"t":"sock","open":true})).unwrap();
    soon("nối lại", || s.on()).await;
    assert_eq!(seen.lock().unwrap().iter().filter(|o| o["method"] == "client.counts").count(), before + 1);
}

/// Right after a sign-in Slack's page opens its socket first and knows who it is a little later.
#[tokio::test]
async fn the_socket_may_open_before_the_sign_in_is_known() {
    let (s, mut p) = up().await;
    p.say(json!({"t":"sock","open":false})).await;
    p.say(json!({"t":"who","signed_in":false,"team":"","user":""})).await;
    soon("đăng xuất", || !s.pipe.ready()).await;
    p.say(json!({"t":"sock","open":true})).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!s.pipe.ready());
    p.say(json!({"t":"who","signed_in":true,"team":"T1","user":"UME"})).await;
    soon("đăng nhập", || s.pipe.ready()).await;
}
