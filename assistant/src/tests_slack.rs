//! Slack itself, against a small Slack of our own that writes down everything it is asked.
use crate::{sender::{Pressed, To}, slack::{Creds, Place}, tests::{Rig, rig}};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::SeqCst}}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, sync::broadcast};
use tokio_tungstenite::tungstenite::Message;

type Asked = (String, HashMap<String, String>);

pub struct Fake { pub base: String, pub asked: Arc<Mutex<Vec<Asked>>>, pub say: broadcast::Sender<String>, pub ended: Arc<AtomicBool>, pub mute: Arc<AtomicBool>, pub heads: Arc<Mutex<Vec<String>>>,
    /// What came over the line from the assistant, and methods that answer as if Slack did not know them.
    pub got: Arc<Mutex<Vec<String>>>, pub no: Arc<Mutex<Vec<String>>> }

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' { out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap()); i += 3; } else { out.push(b[i]); i += 1; }
    }
    String::from_utf8(out).unwrap()
}

fn one(id: &str, name: &str, real: &str) -> Value { json!({"id":id,"name":id.to_lowercase(),"profile":{"display_name":name,"real_name":real}}) }

fn answer(method: &str, a: &HashMap<String, String>, base: &str) -> Value {
    let get = |k: &str| a.get(k).map_or("", String::as_str);
    if let Some(v) = crate::tests_slack_more::more(method, a, base) {
        return v;
    }
    match method {
        "auth.test" => json!({"ok":true,"user_id":"UME","user":"tam","team":"Kho Vui","team_id":"T1"}),
        "users.list" => json!({"ok":true,"members":[one("UME", "Tum", "Thien Tam"), one("ULAN", "Lan Vu", "Vu Thi Lan"), one("UMINH", "[BA] Minh", "Minh Do"), one("UMAI1", "Mai", "Mai A"), one("UMAI2", "Mai", "Mai B"), one("UNEW", "Hoa Moi", "Hoa Moi")]}),
        "users.conversations" => if get("cursor").is_empty() { json!({"ok":true,"channels":[{"id":"DLAN","is_im":true,"user":"ULAN"},{"id":"CDEV","name":"kho-dev","is_private":true}],"response_metadata":{"next_cursor":"2"}}) }
            else { json!({"ok":true,"channels":[{"id":"CALL","name":"thong-bao"},{"id":"CMUTE","name":"on-ao"},{"id":"DMAI1","is_im":true,"user":"UMAI1"},{"id":"DMAI2","is_im":true,"user":"UMAI2"}]}) },
        "users.prefs.get" => json!({"ok":true,"prefs":{"muted_channels":"CMUTE"}}),
        "client.counts" => json!({"ok":true,"channels":[{"id":"CDEV","has_unreads":true,"mention_count":2,"last_read":"1.000001","latest":"2.000001"}],"ims":[{"id":"DLAN","has_unreads":false,"last_read":"5.000001","latest":"5.000001"}]}),
        "client.getWebSocketURL" => json!({"ok":true,"primary_websocket_url":format!("{}/ws", base.replace("http", "ws"))}),
        "conversations.replies" => json!({"ok":true,"messages":[{"ts":get("ts"),"user":"ULAN","text":"gốc","subscribed":get("ts") == "100.000001"},{"ts":"101.000001","thread_ts":get("ts"),"user":"UMINH","text":"sửa giúp nút <https://x.vn/a|Lưu> &amp; báo <@UME>"}]}),
        "conversations.history" if get("channel") == "CDEV" => { static T: std::sync::OnceLock<u64> = std::sync::OnceLock::new(); let t = *T.get_or_init(|| crate::sessions::now() / 1000); let ts = |ago: u64| format!("{}.000100", t - ago); json!({"ok":true,"messages":[
            {"ts":ts(300),"user":"UME","text":"dạ để em xem","client_msg_id":"by-auto","reactions":[{"name":"+1","count":2,"users":["ULAN","UME"]}],"edited":{"ts":"1"}},
            {"ts":ts(900),"user":"UMINH","text":"<@UME> xem giúp anh lỗi này, chi tiết ở <https://x.vn/KHO-12|KHO-12>\n• lưu xong bị trống\n• chỉ ở kho 2","reply_count":2,"latest_reply":ts(500),"thread_ts":ts(900),"files":[{"name":"loi.png","mimetype":"image/png","size":20000,"url_private":format!("{base}/anh"),"thumb_360":format!("{base}/anh")},{"name":"bao-cao.xlsx","mimetype":"application/x","size":2400000,"url_private":format!("{base}/x")}]},
            {"ts":ts(880),"user":"UMINH","text":"gấp nha :fire:"},
            {"ts":ts(90000),"subtype":"bot_message","username":"Jira","text":"","attachments":[{"title":"KHO-12 Lưu bị trống","title_link":"https://x.vn/KHO-12","text":"*Trạng thái:* Đang làm","service_name":"Jira"}]}],"has_more":false}) }
        "conversations.history" => json!({"ok":true,"messages":[{"ts":"9.000002","user":"ULAN","text":"hai"},{"ts":"9.000001","user":"UME","text":"một"}],"has_more":true}),
        "conversations.open" => json!({"ok":true,"channel":{"id":"DNEW"}}),
        "conversations.info" => json!({"ok":true,"channel":{"id":get("channel"),"is_im":true,"user":"UNEW"}}),
        "chat.postMessage" if get("channel") == "CALL" => json!({"ok":false,"error":"restricted_action"}),
        "chat.postMessage" => json!({"ok":true,"ts":"200.000001"}),
        _ => json!({"ok":true}),
    }
}

pub async fn fake() -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let f = Fake { base: base.clone(), asked: Default::default(), say: broadcast::channel(64).0, ended: Default::default(), mute: Default::default(), heads: Default::default(), got: Default::default(), no: Default::default() };
    let (asked, say, ended, mute, heads, got, no) = (f.asked.clone(), f.say.clone(), f.ended.clone(), f.mute.clone(), f.heads.clone(), f.got.clone(), f.no.clone());
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l.accept().await {
            let (asked, say, ended, mute, heads, base, got, no) = (asked.clone(), say.clone(), ended.clone(), mute.clone(), heads.clone(), base.clone(), got.clone(), no.clone());
            tokio::spawn(async move {
                let mut b = [0; 7];
                sock.peek(&mut b).await.unwrap();
                if &b == b"GET /ws" {
                    let mut news = say.subscribe();
                    let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
                    ws.send(Message::text(r#"{"type":"hello"}"#)).await.unwrap();
                    loop {
                        tokio::select! {
                            x = news.recv() => { let x = x.unwrap(); if x == "END" || ws.send(Message::text(x)).await.is_err() { return; } }
                            x = ws.next() => {
                                match x {
                                    Some(Ok(Message::Text(t))) => got.lock().unwrap().push(t.as_str().to_string()),
                                    Some(Ok(_)) => {}
                                    _ => return,
                                }
                            }
                        }
                    }
                }
                let mut buf = vec![];
                let (head, body) = loop {
                    let mut b = [0; 8192];
                    let k = sock.read(&mut b).await.unwrap_or(0);
                    if k == 0 { return; }
                    buf.extend(&b[..k]);
                    let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buf[..i]).to_string();
                    let len: usize = head.to_lowercase().lines().find_map(|x| x.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
                    if buf.len() >= i + 4 + len { break (head, String::from_utf8_lossy(&buf[i + 4..]).to_string()); }
                };
                let method = head.split_whitespace().nth(1).unwrap().trim_start_matches("/api/").to_string();
                let args: HashMap<String, String> = body.split('&').filter_map(|x| x.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
                heads.lock().unwrap().push(head.to_lowercase());
                asked.lock().unwrap().push((method.clone(), args.clone()));
                if matches!(method.as_str(), "chat.postMessage" | "files.completeUploadExternal") && mute.load(SeqCst) { return; }
                // Slack says yes to any form, and keeps only what the present one says.
                if method == "users.prefs.get" {
                    let mut own = serde_json::Map::new();
                    for (_, a) in asked.lock().unwrap().iter().filter(|x| x.0 == "users.prefs.setNotifications" && x.1.contains_key("prefs")) {
                        let p: Value = serde_json::from_str(&a["prefs"]).unwrap();
                        own.insert(a["channel_ids"].clone(), json!({"desktop":"everything","muted":p[0]["value"] == "true"}));
                    }
                    let b = json!({"ok":true,"prefs":{"muted_channels":"CMUTE","all_notifications_prefs":json!({"channels":own}).to_string()}}).to_string();
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{b}", b.len()).as_bytes()).await;
                    return;
                }
                if method == "/anh" {
                    use base64::Engine;
                    let b = base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==").unwrap();
                    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: image/png\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", b.len()).as_bytes()).await;
                    let _ = sock.write_all(&b).await;
                    return;
                }
                let v = if ended.load(SeqCst) { json!({"ok":false,"error":"token_revoked"}) } else if no.lock().unwrap().contains(&method) { json!({"ok":false,"error":"unknown_method"}) } else { answer(&method, &args, &base) }.to_string();
                let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{v}", v.len()).as_bytes()).await;
            });
        }
    });
    f
}

impl Fake {
    pub fn of(&self, method: &str) -> Vec<HashMap<String, String>> { self.asked.lock().unwrap().iter().filter(|x| x.0 == method).map(|x| x.1.clone()).collect() }
    pub fn says(&self, v: Value) { self.say.send(v.to_string()).unwrap(); }
}

pub async fn soon(what: &str, f: impl Fn() -> bool) {
    for _ in 0..400 {
        if f() { return; }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("chưa thấy: {what}");
}

/// A signed-in assistant with the line up.
pub async fn joined(kind: &'static str) -> (Rig, Fake) {
    let (r, f) = (rig(kind).await, fake().await);
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-THU".into(), cookie: "xoxd-THU".into(), url: format!("{}/", f.base) });
    let app = r.app.clone();
    tokio::spawn(async move { app.slack_live().await });
    soon("nối", || r.app.slack.on()).await;
    (r, f)
}

pub fn msg(chat: &str, user: &str, ts: &str, text: &str) -> Value { json!({"type":"message","channel":chat,"user":user,"ts":ts,"text":text}) }

fn heard(r: &Rig) -> Vec<(String, String, String)> {
    let db = r.app.db();
    let mut s = db.0.prepare("SELECT channel,how,text FROM messages ORDER BY id").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

#[tokio::test]
async fn what_slack_would_ring_for_is_heard_at_once_and_once() {
    let (r, f) = joined("reply").await;
    // Its own name, not that of Slack's program, and the sign-in only in the form and the cookie.
    let head = f.heads.lock().unwrap()[0].clone();
    assert!(head.contains("user-agent: deskdive-assistant/") && head.contains("cookie: d=xoxd-thu") && !head.contains("xoxc"), "{head}");

    f.says(msg("DLAN", "ULAN", "50.000001", "xong ch\u{1b0}a em &lt;3"));
    soon("tin riêng", || heard(&r).iter().any(|m| m == &("Lan Vu".into(), "in".into(), "xong chưa em <3".into()))).await;
    // Windows shows the same one a moment later.
    assert!(r.app.slack_twice("slack://channel?team=T1&id=DLAN&message=50.000001&thread_ts=50.000001").unwrap());
    assert!(!r.app.slack_twice("slack://channel?team=T1&id=DLAN&message=51.000001&thread_ts=51.000001").unwrap());
    f.says(msg("DLAN", "ULAN", "51.000001", "lần hai"));

    // Channel talk is not, unless it names the owner; a thread is when the owner takes part in it.
    f.says(msg("CDEV", "UMINH", "52.000001", "nói chuyện chung"));
    f.says(msg("CMUTE", "UMINH", "52.000002", "<!channel> ồn"));
    f.says(msg("CDEV", "UMINH", "53.000001", "<@UME> xem giúp"));
    let reply = |thread: &str, ts: &str, text: &str| { let mut m = msg("CDEV", "ULAN", ts, text); m["thread_ts"] = json!(thread); m };
    f.says(reply("60.000001", "61.000001", "thread của người khác"));
    f.says(reply("100.000001", "102.000001", "thread tôi theo"));
    // A bot, an edit, someone joining.
    f.says(json!({"type":"message","subtype":"channel_join","channel":"DLAN","user":"ULAN","ts":"103.000001","text":"joined"}));
    f.says(json!({"type":"message","subtype":"message_changed","channel":"DLAN","ts":"104.000001","message":{"ts":"50.000001","user":"ULAN","text":"đã sửa"}}));
    f.says(msg("DLAN", "ULAN", "105.000001", "hết"));
    soon("hết", || heard(&r).iter().any(|m| m.2 == "hết")).await;
    let all: Vec<_> = heard(&r).into_iter().filter(|m| m.1 == "in").map(|m| (m.0, m.2)).collect();
    let want = [("Lan Vu", "xong chưa em <3"), ("kho-dev", "[BA] Minh: @Tum xem giúp"), ("kho-dev", "Lan Vu: thread tôi theo"), ("Lan Vu", "hết")];
    assert_eq!(all, want.map(|x| (x.0.to_string(), x.1.to_string())));
    let links: Vec<_> = r.app.db().recent_tasks(30).unwrap().into_iter().map(|t| t.0.link).collect();
    assert!(links.contains(&"slack://channel?team=T1&id=CDEV&message=102.000001&thread_ts=100.000001".to_string()), "{links:?}");
}

#[tokio::test]
async fn the_owners_own_words_are_known_and_not_counted_twice() {
    let (r, f) = joined("reply").await;
    f.says(msg("DLAN", "UME", "49.000001", "chưa ai hỏi"));
    f.says(msg("DLAN", "ULAN", "50.000001", "xong chưa em"));
    soon("tin", || heard(&r).len() == 1).await;
    f.says(msg("DLAN", "UME", "51.000001", "dạ e xong rồi"));
    soon("chủ tự nhắn", || heard(&r).last().unwrap() == &("Lan Vu".into(), "me".into(), "dạ e xong rồi".into())).await;
    // The assistant's own message comes back from Slack with its mark.
    r.phone("p1", json!({"type":"send","chat":"Lan Vu","text":"gửi từ điện thoại nha"})).await;
    let sent = f.of("chat.postMessage");
    let mut back = msg("DLAN", "UME", "200.000001", "gửi từ điện thoại nha");
    back["client_msg_id"] = json!(sent[0]["client_msg_id"]);
    f.says(back);
    f.says(msg("DLAN", "ULAN", "201.000001", "ok em"));
    soon("ok em", || heard(&r).iter().any(|m| m.2 == "ok em")).await;
    assert_eq!(heard(&r).iter().filter(|m| m.2 == "gửi từ điện thoại nha").count(), 1);
}

#[tokio::test]
async fn an_answer_goes_straight_to_its_place_without_the_keyboard() {
    let (r, f) = joined("reply").await;
    r.locked.store(true, SeqCst);
    f.says(msg("DLAN", "ULAN", "50.000001", "xong chưa em"));
    soon("tin", || heard(&r).len() == 1).await;
    r.phone("p1", json!({"type":"send","chat":"Lan Vu","text":"dạ rồi <!channel> & @[BA] Minh xem a@Minh"})).await;
    let sent = f.of("chat.postMessage");
    assert_eq!((sent[0]["channel"].as_str(), sent[0]["text"].as_str(), sent[0].contains_key("thread_ts")), ("DLAN", "dạ rồi &lt;!channel&gt; &amp; <@UMINH> xem a@Minh", false));
    assert!(r.sent.lock().unwrap().is_empty());

    let s = &r.app.slack;
    let to = |name: &str, channel| To { name: name.into(), channel, ..Default::default() };
    let at = |chat: &str, user: &str, thread: &str| Some(Place { chat: chat.into(), user: user.into(), thread: thread.into() });
    assert_eq!(s.place(&To { thread: Some(("slack://channel?team=T1&id=CDEV&message=9.1&thread_ts=8.1".into(), "x".into())), ..to("kho-dev", false) }), at("CDEV", "", "8.1"));
    assert_eq!((s.place(&to("#thong-bao", true)), s.place(&to("Vu Thi Lan", false)), s.place(&to("Hoa Moi", false))), (at("CALL", "", ""), at("DLAN", "", ""), at("", "UNEW", "")));
    // Two people of one name, nobody, and a chat the owner is not in: never a guess.
    assert_eq!((s.place(&to("Mai", false)), s.place(&to("Ai Do", false))), (None, None));
    assert_eq!(s.place(&To { thread: Some(("slack://channel?team=T1&id=CXX&message=9.1&thread_ts=8.1".into(), "x".into())), ..to("la", false) }), None);

    s.send(&at("", "UNEW", "").unwrap(), "chào", None, "a").await.unwrap();
    assert_eq!(f.of("chat.postMessage")[1]["channel"], "DNEW");
    let no = s.send(&at("CALL", "", "").unwrap(), "chào", None, "b").await.unwrap_err();
    assert!(no.to_string().contains("không cho bạn nhắn") && !no.is::<Pressed>());
    // No answer after it was sent: it may be there, so it is not sent again.
    f.mute.store(true, SeqCst);
    let n = f.of("chat.postMessage").len();
    assert!(s.send(&at("DLAN", "", "").unwrap(), "chào", None, "c").await.unwrap_err().is::<Pressed>());
    assert_eq!(f.of("chat.postMessage").len(), n + 1);
}

#[tokio::test]
async fn a_chat_that_never_wrote_is_found_and_slack_is_never_typed_into() {
    let (r, f) = joined("reply").await;
    // "kho-dev" and "thong-bao" never wrote anything to the owner's computer.
    let find = |r: &crate::tests::Rig, n: &str| r.app.chat_named(n).unwrap();
    assert_eq!((find(&r, "kho dev").as_deref(), find(&r, "#thong_bao").as_deref(), find(&r, "Hoa Moi").as_deref()), (Some("kho-dev"), Some("thong-bao"), Some("Hoa Moi")));
    assert!(find(&r, "Mai").is_none() && find(&r, "không có").is_none());
    let all = r.app.slack.names("nhắn moi giúp anh");
    assert!(["kho-dev", "thong-bao", "Hoa Moi"].iter().all(|n| all.iter().any(|x| x == n)), "{all:?}");
    // The longer name of another group is not taken for it, even when only that one ever wrote.
    r.app.db().add_message("dept_dev_app", "alo", "in").unwrap();
    assert!(find(&r, "dev_app").is_none() && find(&r, "dept-dev-app").as_deref() == Some("dept_dev_app"));
    // A name Slack does not have is said, not looked for with the keyboard.
    r.phone("p1", json!({"type":"send","cid":"c1","chat":"Ai Do","text":"alo"})).await;
    assert!(r.sent.lock().unwrap().is_empty() && f.of("chat.postMessage").is_empty());
}

#[tokio::test]
async fn an_answer_waits_while_slack_is_away() {
    let mut r = rig("reply").await;
    std::sync::Arc::get_mut(&mut r.app).unwrap().cfg.type_into_slack = false;
    r.toast("Lan Vu", "xong chưa em").await;
    r.phone("p1", json!({"type":"send","cid":"c1","chat":"Lan Vu","text":"dạ rồi"})).await;
    assert!(r.sent.lock().unwrap().is_empty() && r.app.db().sends().unwrap().len() == 1);
}

#[tokio::test]
async fn a_line_that_breaks_comes_back_and_a_sign_in_that_ended_is_told() {
    let (r, f) = joined("reply").await;
    f.say.send("END".into()).unwrap();
    soon("đứt", || !r.app.slack.on()).await;
    soon("nối lại", || r.app.slack.on()).await;
    // Everybody is asked for only once.
    assert_eq!(f.of("users.list").len(), 1);
    f.ended.store(true, SeqCst);
    f.say.send("END".into()).unwrap();
    soon("báo chủ", || r.texts().contains("Slack đã đăng xuất")).await;
    assert_eq!(r.app.slack.place(&To { name: "Lan Vu".into(), ..Default::default() }), None);
}

#[tokio::test]
async fn a_browser_reads_and_writes_slack() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await } };
    let home = ask(json!({"what":"home"})).await.unwrap();
    assert!(home["on"] == true && !home.to_string().contains("xox"));
    let dev = home["chats"].as_array().unwrap().iter().find(|c| c["id"] == "CDEV").unwrap();
    assert_eq!((&dev["name"], &dev["kind"], &dev["unread"], &dev["n"]), (&json!("kho-dev"), &json!("private"), &json!(true), &json!(2)));
    let chat = ask(json!({"what":"chat","chat":"DLAN"})).await.unwrap();
    assert_eq!((&chat["items"][0]["text"], &chat["items"][0]["mine"], &chat["more"]), (&json!("một"), &json!(true), &json!(true)));

    let seq = home["seq"].as_i64().unwrap();
    f.says(msg("DLAN", "ULAN", "50.000001", "mới"));
    soon("tin trực tiếp", || r.app.slack.since(seq).is_some_and(|v| v["news"].to_string().contains("mới"))).await;
    assert_eq!((r.app.slack.since(r.app.slack.since(seq).unwrap()["seq"].as_i64().unwrap()), &r.app.slack.since(3).unwrap()["again"]), (None, &json!(true)));

    let post = json!({"what":"post","id":"browser-post-0001","chat":"CDEV","thread":"100.000001","text":"ok a"});
    assert_eq!(ask(post.clone()).await.unwrap()["m"]["ts"], "200.000001");
    assert!(ask(post).await.is_err());
    let sent = f.of("chat.postMessage");
    assert_eq!((sent.len(), sent[0]["thread_ts"].as_str()), (1, "100.000001"));

    // An address that a message brought along does not get the sign-in.
    for url in ["https://evil.example/x.png", "https://slack.com.evil.example/x", "http://files.slack.com/x", "file:///c:/x"] {
        assert!(ask(json!({"what":"file","url":url})).await.is_err(), "{url}");
    }

    // The owner hands a message over, with a word about it.
    let t = ask(json!({"what":"take","chat":"CDEV","ts":"101.000001","thread":"100.000001","text":"soạn câu trả lời cho tôi xem"})).await.unwrap()["task"].as_i64().unwrap();
    soon("việc", || r.app.db().owner_did(t, "dặn").unwrap() == ["soạn câu trả lời cho tôi xem"]).await;
    let task = r.app.db().get(t).unwrap();
    assert_eq!((task.channel.as_str(), task.quote.as_str()), ("kho-dev", "[BA] Minh: sửa giúp nút Lưu (https://x.vn/a) & báo @Tum"));
    ask(json!({"what":"take","chat":"CDEV","ts":"101.000001","thread":"100.000001","text":"","full":true})).await.unwrap();
    soon("giao 100%", || r.app.full_id(t)).await;

    // A whole chat is handed over, by the name its messages come under.
    ask(json!({"what":"full","chat":"DLAN","on":true})).await.unwrap();
    assert_eq!(r.app.db().flagged("fullchat:").unwrap(), ["Lan Vu"]);
    ask(json!({"what":"full","chat":"DLAN","on":false})).await.unwrap();
    assert!(r.app.db().flagged("fullchat:").unwrap().is_empty());
    assert!(ask(json!({"what":"full","chat":"DKHONGCO","on":true})).await.is_err());
}

/// The page with a made-up Slack behind it: SLACK_DEMO=seconds, then open the address it prints.
#[tokio::test]
#[ignore = "serves a page with made-up data, set SLACK_DEMO to the seconds"]
async fn slack_demo() {
    let (r, f) = joined("reply").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    println!("DEMO http://{}/{}/#{}", l.local_addr().unwrap(), crate::web::door(&crate::tests_web::KEY), crate::tests_web::KEY.text());
    let (app, to) = (r.app.clone(), r.app.clone());
    tokio::spawn(async move { crate::home::serve(app, &l, Arc::new(move |v| { tokio::spawn(to.clone().on_phone(v)); })).await });
    for who in ["auto", "ok", "me"] { r.app.db().sign(&format!("by-{who}"), who).unwrap(); }
    for n in 0..std::env::var("SLACK_DEMO").unwrap().parse::<u64>().unwrap() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if n == 3 { for (i, (who, said)) in [("ok", "em sửa xong phần lưu rồi, anh thử lại giúp em"), ("me", "tối em lên bản luôn nha")].into_iter().enumerate() {
            let mut v = msg("CDEV", "UME", &format!("{}.00000{i}", crate::sessions::now() / 1000), said);
            v["client_msg_id"] = json!(format!("by-{who}"));
            f.says(v);
        } }
        if n == 16 && std::env::var_os("SLACK_WAITS").is_some() {
            let t = crate::sessions::now() / 1000;
            for (i, (who, said)) in [("ULAN", "em ơi đơn don_48213 bấm Lưu nó báo lỗi hoài"), ("UME", "dạ chị gửi em xem lỗi với"), ("ULAN", "nó ghi là *thiếu mã kho*, mà chị chọn kho rồi")].into_iter().enumerate() {
                f.says(msg("DLAN", who, &format!("{}.00000{i}", t - 600 + i as u64 * 140), said));
            }
        }
        if n == 9 && std::env::var_os("SLACK_WAITS").is_some() {
            r.app.db().0.execute("UPDATE tasks SET title='Đơn don_48213 báo thiếu mã kho', summary='Form không gửi mã kho khi kho được chọn sẵn.', draft='dạ e thấy lỗi rồi, form quên gửi mã kho khi chọn sẵn, e sửa liền ạ' WHERE kind='reply'", []).unwrap();
            r.app.web.ring();
        }
        if n == 5 && std::env::var_os("SLACK_WAITS").is_some() {
            let db = r.app.db();
            let id = db.create("Lan Vu", "Lan Vu").unwrap();
            db.0.execute("UPDATE tasks SET status='fixed', kind='session', title='Sửa nút Lưu KHO-1', target='Lan Vu', summary='⏳ Đã hỏi Lan Vu, có trả lời là tôi làm tiếp.' WHERE id=?", [id]).unwrap();
            for (k, v) in [("full", "1"), ("waits", "Lan Vu"), ("asks", "dạ KHO-1 tính theo lô hay theo kệ ạ? e đề xuất theo lô")] { db.set_meta(&format!("{k}:{id}"), v).unwrap(); }
        }
        if n == 6 { let t = crate::sessions::now() / 1000; f.says(msg("DLAN", "ULAN", &format!("{t}.000001"), "em ơi <@UME> xem *gấp* giúp chị `don_48213` nha :pray:\n&gt; lỗi khi lưu\n```SELECT 1```")); }
    }
}

/// Three writers behind one name: the assistant alone, the assistant with the owner's yes, and the owner.
#[tokio::test]
async fn every_message_says_who_wrote_it() {
    let (r, f) = joined("reply").await;
    let app = &r.app;
    let (t, start) = (crate::sessions::now() / 1000, app.slack.since(-9).unwrap()["seq"].as_i64().unwrap());
    f.says(msg("DLAN", "ULAN", &format!("{}.000001", t - 9), "xong chưa em"));
    soon("việc", || app.db().get(1).is_ok_and(|x| x.status == "waiting")).await;
    r.phone("p1", json!({"type":"action","task":1,"rev":app.db().get(1).unwrap().rev,"action":"send"})).await;
    r.phone("p2", json!({"type":"send","chat":"Lan Vu","text":"tôi tự gõ"})).await;
    r.phone("p3", json!({"type":"auto","chat":"Lan Vu","on":true})).await;
    f.says(msg("DLAN", "ULAN", &format!("{}.000002", t), "còn bài kia"));
    soon("tự trả lời", || f.of("chat.postMessage").len() == 3).await;
    // Slack tells of each of them with the mark it was sent with.
    let sent = f.of("chat.postMessage");
    let who: Vec<_> = sent.iter().map(|m| (m["text"].as_str(), app.db().signed(&m["client_msg_id"]).unwrap().unwrap())).collect();
    assert_eq!(who, [("ok em", "ok".to_string()), ("tôi tự gõ", "me".to_string()), ("dạ để em xem", "auto".to_string())]);
    for (i, m) in sent.iter().enumerate() {
        let mut v = msg("DLAN", "UME", &format!("{t}.10000{i}"), &m["text"]);
        v["client_msg_id"] = json!(m["client_msg_id"]);
        f.says(v);
    }
    f.says(msg("DLAN", "UME", &format!("{t}.200000"), "gõ tay trong Slack"));
    let by = || -> Vec<Value> { app.slack.since(start).unwrap()["news"].as_array().unwrap().iter().filter(|n| n["m"]["mine"] == true).map(|n| n["m"]["by"].clone()).collect() };
    soon("nhãn", || by().len() == 4).await;
    assert_eq!(by(), ["ok", "me", "auto", "me"]);

    // Without the mark, by the words and the time. What is older than all this stays unsaid.
    soon("ghi lại", || app.db().messages(Some("Lan Vu"), 20).unwrap().iter().any(|m| m.text.starts_with("gõ tay"))).await;
    let (db, t) = (app.db(), t as i64);
    let of = |x: &str, at: i64| db.who_wrote("Lan Vu", x, at).unwrap();
    assert_eq!([of("ok em", t), of("dạ để em xem", t), of("tôi tự gõ", t), of("câu lạ", t + 5)].map(Option::unwrap), ["ok", "auto", "me", "me"]);
    assert_eq!((of("ok em", t - 9000), of("câu lạ", 9)), (None, None));
    // The keyboard's text is known before it is written down.
    db.sign(&crate::store::typed_key("Lan Vu", "đang gõ"), "auto").unwrap();
    assert_eq!(of("đang gõ", t).unwrap(), "auto");
    // Sent by an earlier version.
    db.0.execute("INSERT INTO messages(channel,text,how) VALUES('Lan Vu','câu cũ','me')", []).unwrap();
    assert_eq!(of("câu cũ", t).unwrap(), "via");
}

/// The page with the owner's real Slack, to look at before a version is installed: SLACK_LOOK=seconds. The assistant is
/// off, no order reaches it, and the sign-in lives only in memory.
#[tokio::test]
#[ignore = "serves a page for the owner's own Slack, set SLACK_LOOK to the seconds"]
async fn slack_look() {
    crate::slack::LOOK.store(true, SeqCst);
    let r = rig("reply").await;
    let key = crate::phone::Key::generate();
    KEPT.set(key.clone()).ok();
    let mut app = Arc::into_inner(r.app).expect("nobody else has it yet");
    app.web = crate::web::Web::new(|| KEPT.get().cloned(), || Ok(KEPT.get().unwrap().clone()));
    let app = Arc::new(app);
    let l = TcpListener::bind(("127.0.0.1", std::env::var("SLACK_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0u16))).await.unwrap();
    println!("DEMO http://{}/{}/#{}", l.local_addr().unwrap(), crate::web::door(&key), key.text());
    crate::gate::put(&app.db(), crate::gate::State::Off).unwrap();
    let (a, b) = (app.clone(), app.clone());
    tokio::spawn(async move { b.slack_live().await });
    tokio::spawn(async move { crate::home::serve(a, &l, Arc::new(|_| {})).await });
    tokio::time::sleep(Duration::from_secs(std::env::var("SLACK_LOOK").unwrap().parse().unwrap())).await;
}

static KEPT: std::sync::OnceLock<crate::phone::Key> = std::sync::OnceLock::new();

#[tokio::test]
async fn a_name_after_an_at_sign_calls_that_person_however_it_is_written() {
    let (r, f) = joined("reply").await;
    let s = &r.app.slack;
    let to = |chat: &str| crate::slack::Place { chat: chat.into(), user: String::new(), thread: String::new() };
    let last = || f.of("chat.postMessage").last().unwrap()["text"].clone();
    for (said, sent) in [("nhờ anh @minh xem", "nhờ anh <@UMINH> xem"), ("@LAN VU, xem giúp", "<@ULAN>, xem giúp"), ("(@vu thi lan)", "(<@ULAN>)"), ("@Hoa Mới ơi", "<@UNEW> ơi"),
        ("a@minh.vn @media @Lan Vutt", "a@minh.vn @media @Lan Vutt")] {
        s.send(&to("DLAN"), said, None, "m").await.unwrap();
        assert_eq!(last(), sent, "{said}");
    }
    // A part of a name, when only one person has it. Two are looked for in the chat, and otherwise asked about.
    assert_eq!(s.tagged(&to("CDEV"), "nhờ @Hoa với @lan nha").await.unwrap(), "nhờ @Hoa Moi với @Lan Vu nha");
    let e = s.tagged(&to("CDEV"), "nhờ @Mai xem").await.unwrap_err().to_string();
    assert!(e.contains("\"@Mai\"") && e.contains("đủ tên"), "{e}");
    assert_eq!(s.tagged(&to("CDEV"), "@channel a@Mai @decorator").await.unwrap(), "@channel a@Mai @decorator");
}

#[test]
fn a_chat_s_own_entry_says_whether_it_is_muted() {
    let p = |own: Value| crate::slack::muted(&json!({"muted_channels":"C1,C2","all_notifications_prefs":own}));
    let got = p(json!(json!({"channels":{"C1":{"muted":false},"C3":{"muted":true},"C4":{"muted":false,"temp_mute_expiration_ts":99_999_999_999i64},"C5":{"desktop":"nothing"}}}).to_string()));
    let mut got: Vec<_> = got.into_iter().collect();
    got.sort();
    assert_eq!(got, ["C2", "C3", "C4"]);
    assert!(p(json!({"channels":{"C1":{"muted":"false"}}})).len() == 1);
    use crate::slack::quiet;
    assert!(quiet(&json!({"snooze_enabled":true,"snooze_endtime":200}), 100) && !quiet(&json!({"snooze_enabled":true,"snooze_endtime":200}), 201) && quiet(&json!({"snooze_enabled":true}), 1));
}
