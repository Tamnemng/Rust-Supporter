//! The browser version, talked to the way a browser does.
use crate::{home::serve, phone::Key, tests::{Rig, rig}, web::{DOWN, UP, door, link}};
use serde_json::{Value, json};
use std::{sync::Arc, time::{Duration, Instant}};
use tokio::net::TcpListener;

pub const KEY: Key = Key([7; 32]);

async fn up(r: &Rig) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/{}/", l.local_addr().unwrap(), door(&KEY));
    let (app, to) = (r.app.clone(), r.app.clone());
    tokio::spawn(async move { serve(app, &l, Arc::new(move |v| { tokio::spawn(to.clone().on_phone(v)); })).await });
    base
}

async fn call(base: &str, what: &str, v: Value) -> Value {
    let body = KEY.lock(&format!("{UP}/{what}"), &v).unwrap();
    let r = reqwest::Client::new().post(format!("{base}{what}")).body(body).send().await.unwrap();
    assert_eq!(r.status(), 200);
    KEY.unlock(&format!("{DOWN}/{what}"), &r.text().await.unwrap()).unwrap()
}

fn order(n: u8, v: Value) -> Value {
    let mut v = v;
    v["id"] = json!(format!("browser-order-{n:04}"));
    v["at"] = json!(crate::sessions::now());
    v
}

#[tokio::test]
async fn a_browser_sees_the_work_and_decides_it() {
    let r = rig("fix").await;
    let base = up(&r).await;
    r.toast("[w] Lan", "hàm add bị sai").await;
    let first = call(&base, "state", json!({})).await;
    let t = &first["parts"]["tasks"]["v"][0];
    assert_eq!((&t["status"], &t["buttons"][0][0]), (&json!("waiting"), &json!("approve")));
    assert_eq!(first["parts"]["chats"]["v"][0]["chat"], "[w] Lan");

    // Only what is new comes again, and a question is held until there is something.
    let have: serde_json::Map<String, Value> = first["parts"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v["sum"].clone())).collect();
    let since = first["last"].as_i64().unwrap();
    let again = call(&base, "state", json!({"have":have,"feed":since})).await;
    assert_eq!(again["parts"], json!({}));
    let (b, h) = (base.clone(), have.clone());
    let began = Instant::now();
    let held = tokio::spawn(async move { call(&b, "state", json!({"have":h,"feed":since,"wait":true})).await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held.is_finished());
    let rev = t["rev"].as_i64().unwrap();
    let tap = order(1, json!({"type":"action","task":1,"rev":rev,"action":"approve"}));
    assert_eq!(call(&base, "do", tap.clone()).await, json!({"ok":true}));
    let news = held.await.unwrap();
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(news["feed"].as_array().unwrap().iter().any(|v| v["type"] == "me" && v["action"] == true && v["task"] == 1), "{news}");
    r.until(|r| r.task().status == "fixed").await;
    // Repeated, it counts once.
    call(&base, "do", tap).await;
    let runs = r.modes().len();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.modes().len(), runs);
    let one = call(&base, "ask", json!({"what":"task","task":1})).await;
    assert_eq!(one["card"]["status"], "fixed");
    assert!(one["log"].as_array().unwrap().iter().any(|l| l["what"] == "duyệt plan" && l["who"] == "chủ"));
}

#[tokio::test]
async fn nobody_else_gets_in() {
    let r = rig("reply").await;
    let base = up(&r).await;
    r.toast("Lan Vu", "xong chưa em").await;
    let http = reqwest::Client::new();
    let host = base.split('/').take(3).collect::<Vec<_>>().join("/");
    for path in ["/", "/state", &format!("/{}/", "0".repeat(32)), &format!("/{}/state", "0".repeat(32))] {
        assert_eq!(http.get(format!("{host}{path}")).send().await.unwrap().status(), 404, "{path}");
    }
    // The page has no key in it and lets no foreign script run.
    let page = http.get(&base).send().await.unwrap();
    let rule = page.headers()["content-security-policy"].to_str().unwrap().to_string();
    assert!(rule.starts_with("default-src 'none'; script-src 'sha256-") && rule.contains("frame-ancestors 'self'") && !rule.contains("unsafe"));
    assert_eq!((page.headers()["referrer-policy"].to_str().unwrap(), page.headers()["cache-control"].to_str().unwrap()), ("no-referrer", "no-store"));
    let html = page.text().await.unwrap();
    assert!(html.contains("<title>RSP") && !html.contains(&KEY.text()) && !html.contains("{{"));
    // Knowing the door is not enough, and a sealed text is good for one purpose only.
    let send = order(1, json!({"type":"action","task":1,"rev":r.task().rev,"action":"send"}));
    for body in ["x".to_string(), Key([8; 32]).lock(&format!("{UP}/do"), &send).unwrap(), KEY.lock(&format!("{UP}/ask"), &send).unwrap(), KEY.lock(&format!("{DOWN}/do"), &send).unwrap()] {
        assert_eq!(http.post(format!("{base}do")).body(body).send().await.unwrap().status(), 403);
    }
    // Orders it has no use for, one without a number, and an old one.
    for v in [order(2, json!({"type":"hello"})), json!({"type":"text","text":"x"})] {
        assert!(call(&base, "do", v).await["no"].is_string());
    }
    let mut old = send;
    old["at"] = json!(crate::sessions::now() - 3_600_000);
    call(&base, "do", old).await;
    r.until(|r| r.texts().contains("CHƯA làm")).await;
    assert!(r.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_link_is_told_but_not_kept() {
    let r = rig("fyi").await;
    r.phone("1", json!({"type":"text","text":"web"})).await;
    assert!(r.last()["text"].as_str().unwrap().contains("chưa có link web"));
    *r.app.host.url.lock().unwrap() = Some("https://a-b.trycloudflare.com".into());
    r.phone("2", json!({"type":"text","text":"Bản web"})).await;
    let url = link("https://a-b.trycloudflare.com", &KEY);
    assert!(url.ends_with(&format!("/#{}", KEY.text())) && r.last()["text"].as_str().unwrap().contains(&url));
    let feed = call(&up(&r).await, "state", json!({})).await["feed"].to_string();
    assert!(feed.contains("Bản web") && !feed.contains(&KEY.text()), "{feed}");
}

/// A day with made-up people for looking at the page: WEB_DEMO=seconds, then open the address it prints.
#[tokio::test]
#[ignore = "serves a page with made-up data, set WEB_DEMO to the seconds"]
async fn web_demo() {
    let r = rig("fix").await;
    let base = up(&r).await;
    r.toast("[w] Lan Vu", "đơn 48213 bị trừ kho hai lần, em xem giúp chị").await;
    r.toast("Minh Do", "bản 2.14 chạy được với máy quét cũ không em?").await;
    r.phone("h1", json!({"type":"text","text":"tóm tắt"})).await;
    r.phone("h2", json!({"type":"memory_save","n":0,"text":"Gọi chị Lan là chị, xưng em"})).await;
    r.app.db().add_guess("Trả lời ngắn, mở đầu bằng dạ").unwrap().unwrap();
    r.sql("UPDATE tasks SET title='Bản 2.14 với máy quét cũ', kind='reply', status='waiting', plan='', draft='Dạ được anh, em vừa xem lại trong code.', target='Minh Do' WHERE id=2");
    r.sql("UPDATE tasks SET title='Đơn 48213 bị trừ kho hai lần', summary='Hai yêu cầu giữ hàng chạy cùng lúc nên trừ hai lần.', plan='1. Khoá dòng tồn kho trước khi trừ.\n2. Thêm test cho hai đơn đặt cùng lúc.\n\n```\nSELECT qty FROM stock WHERE id = 1 FOR UPDATE\n```', priority='gấp: khách đang chờ' WHERE id=1");
    r.phone("h3", json!({"type":"text","text":"chị Trân trả lời comment chưa?"})).await;
    let asked = r.app.db().get(3).unwrap();
    r.app.say(&asked, "Rồi, chị Trân trả lời đủ 6 câu lúc 11:39.\n\n❓ Ngày release lần 2 là ngày nào?").await.unwrap();
    r.phone("h4", json!({"type":"text","text":"sửa nút Lưu trong repo demo"})).await;
    r.app.host.url.lock().unwrap().take();
    let key = base.trim_end_matches('/').to_string();
    println!("DEMO {key}/#{}", KEY.text());
    tokio::time::sleep(Duration::from_secs(std::env::var("WEB_DEMO").unwrap().parse().unwrap())).await;
}

#[test]
fn the_chat_a_word_was_about_is_known() {
    use crate::web::asked_in;
    assert_eq!(asked_in("chị nghỉ á??\n(Tôi đang xem cuộc trò chuyện \"kho-dev\" trên Slack.)"), Some("kho-dev"));
    assert_eq!(asked_in("chị nghỉ á??"), None);
}
