//! Two of the owner's computers on a made-up relay: they find each other, pair after the owner compared the digits on
//! both, and exactly one of them works.
use crate::{
    home::{answer, serve},
    phone::{Key, Parts, Phone, TO_PHONE},
    remote::{Allow, Others, prove},
    sessions::now,
    tests::{Rig, rig},
    twins::{self, FORCE_WAIT, OFFLINE, Setup, Vault},
    web::{DOWN, UP, Web, door},
};
use http_body_util::BodyExt;
use hyper::{Method, Request, StatusCode, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use reqwest::Url;
use serde_json::{Value, json};
use std::{cell::RefCell, convert::Infallible, sync::{Arc, Mutex}, time::Duration};
use tokio::net::TcpListener;

/// (number, topic, message), as the relay keeps them.
type Posts = Arc<Mutex<Vec<(u64, String, String)>>>;

pub(crate) fn local(u: &Url) -> bool {
    u.scheme() == "http" && u.host_str() == Some("127.0.0.1")
}

const LOCAL: Allow = Allow { relay: local, home: local, direct: crate::direct::Way::Off };

/// Like ntfy: posts to a topic, and polls of several topics at once from a number on.
pub(crate) async fn relay() -> (String, Posts) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let posts: Posts = Default::default();
    let p = posts.clone();
    tokio::spawn(async move {
        while let Ok((sock, _)) = l.accept().await {
            let p = p.clone();
            tokio::spawn(async move {
                let one = service_fn(move |r: Request<Incoming>| {
                    let p = p.clone();
                    async move {
                        let path = r.uri().path().trim_start_matches('/').to_string();
                        let since = r.uri().query().unwrap_or("").split('&').find_map(|x| x.strip_prefix("since=")).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
                        let body = if r.method() == Method::POST {
                            let b = r.into_body().collect().await.map(|b| b.to_bytes().to_vec()).unwrap_or_default();
                            let mut all = p.lock().unwrap();
                            let n = all.len() as u64 + 1;
                            all.push((n, path, String::from_utf8_lossy(&b).into()));
                            String::new()
                        } else {
                            let topics: Vec<String> = path.strip_suffix("/json").unwrap_or("").split(',').map(str::to_string).collect();
                            let mut out = format!("{}\n", json!({"event":"open","time":1}));
                            for (n, t, m) in p.lock().unwrap().iter().filter(|x| topics.contains(&x.1) && x.0 > since) {
                                out += &format!("{}\n", json!({"event":"message","id":n.to_string(),"topic":t,"time":1,"message":m}));
                            }
                            out
                        };
                        Ok::<_, Infallible>(answer(StatusCode::OK, body))
                    }
                });
                let _ = http1::Builder::new().timer(TokioTimer::new()).serve_connection(TokioIo::new(sock), one).await;
            });
        }
    });
    (base, posts)
}

/// Something said on the relay by somebody other than the computers under test.
fn put(posts: &Posts, topic: &str, body: String) {
    let mut all = posts.lock().unwrap();
    let n = all.len() as u64 + 1;
    all.push((n, topic.into(), body));
}

// Each computer has a web key of its own. A test runs on one thread, so the keys live there.
thread_local! { static KEYS: RefCell<[Option<Key>; 2]> = const { RefCell::new([None, None]) }; }
pub(crate) fn key_of(n: usize) -> Option<Key> {
    KEYS.with(|k| k.borrow()[n].clone())
}
fn new_key(n: usize) -> anyhow::Result<Key> {
    let k = Key::generate();
    KEYS.with(|x| x.borrow_mut()[n] = Some(k.clone()));
    Ok(k)
}
fn read0() -> Option<Key> { key_of(0) }
fn read1() -> Option<Key> { key_of(1) }
fn make0() -> anyhow::Result<Key> { new_key(0) }
fn make1() -> anyhow::Result<Key> { new_key(1) }

pub(crate) struct One {
    pub(crate) r: Rig,
    n: usize,
    pub(crate) home: String,
    pub(crate) id: String,
    name: String,
    keep: Arc<Mutex<Option<String>>>,
    pub(crate) phone: Key,
}

const TEAM: &str = "T0DEMO";
const ME: &str = "U0CHUMAY";

/// A computer of the owner: signed in to the made-up Slack, its page served, its address told on the relay.
async fn one(relay: &str, n: usize, name: &str) -> One {
    one_with(relay, n, name, LOCAL).await
}

pub(crate) async fn one_with(relay: &str, n: usize, name: &str, allow: Allow) -> One {
    let mut r = rig("fyi").await;
    let phone = Key::generate();
    {
        let app = Arc::get_mut(&mut r.app).unwrap();
        app.phone = Phone::new(relay, phone.clone()).unwrap();
        app.web = if n == 0 { Web::new(read0, make0) } else { Web::new(read1, make1) };
    }
    new_key(n).unwrap();
    {
        let mut s = r.app.slack.state();
        (s.team_id, s.me) = (TEAM.into(), ME.into());
    }
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let home = format!("http://{}", l.local_addr().unwrap());
    let (app, to) = (r.app.clone(), r.app.clone());
    tokio::spawn(async move { serve(app, &l, Arc::new(move |v| { tokio::spawn(to.clone().on_phone(v)); })).await });
    r.app.db().set_meta("others", "1").unwrap();
    r.app.keep_others(&mut Others::default(), &home).await;
    let keep: Arc<Mutex<Option<String>>> = Default::default();
    twins::start(&r.app, Setup { vault: Vault::memory(keep.clone()), allow, name: name.into() }).unwrap();
    let mut o = One { r, n, home, id: String::new(), name: name.into(), keep, phone };
    o.id = o.ask("twin_state", json!({})).await["me"]["id"].as_str().unwrap().to_string();
    o
}

impl One {
    pub(crate) async fn ask(&self, what: &str, v: Value) -> Value {
        self.r.app.twin_ask(what, &v).await.unwrap()
    }
    pub(crate) async fn tick(&self) {
        twins::tick(&self.r.app, true).await.unwrap();
    }
    fn works(&self) -> bool {
        twins::works(&self.r.app.db())
    }
    fn tasks(&self) -> i64 {
        self.r.app.db().0.query_row("SELECT count(*) FROM tasks", [], |r| r.get(0)).unwrap()
    }
    pub(crate) fn worker(&self) -> String {
        twins::rec(&self.r.app.db()).map(|r| r.w).unwrap_or_default()
    }
    /// The page of this computer, as a browser talks to it.
    pub(crate) async fn page(&self, what: &str, v: Value) -> Value {
        let key = key_of(self.n).unwrap();
        let body = key.lock(&format!("{UP}/{what}"), &v).unwrap();
        let r = reqwest::Client::new().post(format!("{}/{}/{what}", self.home, door(&key))).body(body).send().await.unwrap();
        assert_eq!(r.status(), 200);
        key.unlock(&format!("{DOWN}/{what}"), &r.text().await.unwrap()).unwrap()
    }
    /// The key of the pair with the other, from this computer's store.
    fn pair_key(&self) -> Key {
        let kept: Value = serde_json::from_str(self.keep.lock().unwrap().as_deref().unwrap()).unwrap();
        Key::parse(kept["peers"][0]["pair"].as_str().unwrap()).unwrap()
    }
    /// What went to this computer's phone, opened.
    fn to_phone(&self, posts: &Posts) -> Vec<Value> {
        let mut parts = Parts::new();
        let topic = self.phone.topic(TO_PHONE);
        posts.lock().unwrap().iter().filter(|p| p.1 == topic).filter_map(|p| self.phone.open(TO_PHONE, &p.2, &mut parts).ok().flatten()).collect()
    }
}

/// Both see each other, the owner compares the digits and says "Giống nhau" on both. Returns the digits.
pub(crate) async fn pair(a: &One, b: &One) -> String {
    a.tick().await;
    b.tick().await;
    a.tick().await;
    assert!(a.ask("twin_state", json!({})).await["strangers"].as_array().unwrap().iter().any(|s| s["id"] == b.id.as_str() && s["name"] == b.name.as_str()));
    let r = a.ask("twin_pair", json!({"id":b.id})).await;
    assert!(r.get("no").is_none(), "{r}");
    b.tick().await;
    a.tick().await;
    let (x, y) = (a.ask("twin_state", json!({})).await, b.ask("twin_state", json!({})).await);
    let digits = x["pair"]["digits"].as_str().unwrap().to_string();
    assert_eq!(y["pair"]["digits"], digits.as_str(), "{x}\n{y}");
    assert!(digits.len() == 6 && digits.bytes().all(|c| c.is_ascii_digit()));
    // Pressed on one only, nothing is joined yet.
    assert!(a.ask("twin_same", json!({})).await.get("no").is_none());
    b.tick().await;
    assert!(b.ask("twin_state", json!({})).await["peers"].as_array().unwrap().is_empty());
    assert!(b.ask("twin_same", json!({})).await.get("no").is_none());
    a.tick().await;
    b.tick().await;
    digits
}

/// Paired, with `a` as the worker.
async fn two(base: &str) -> (One, One) {
    let (a, b) = (one(base, 0, "PC-NHA").await, one(base, 1, "LAPTOP-A").await);
    pair(&a, &b).await;
    if a.worker() != a.id {
        let r = a.ask("twin_take", json!({})).await;
        assert!(r.get("no").is_none(), "{r}");
    }
    a.tick().await;
    b.tick().await;
    assert_eq!((a.worker(), b.worker()), (a.id.clone(), a.id.clone()));
    assert!(a.works() && !b.works());
    (a, b)
}


#[tokio::test]
async fn two_computers_find_each_other_and_agree_on_one_worker() {
    let (base, posts) = relay().await;
    let (a, b) = two(&base).await;
    // Nothing on the topic where they found each other says who the owner is, or opens anything.
    let hi = twins::hello(&a.r.app).unwrap().topic("twins-hi");
    let said: Vec<String> = posts.lock().unwrap().iter().filter(|p| p.1 == hi).map(|p| p.2.clone()).collect();
    assert!(!said.is_empty());
    for m in &said {
        assert!(!m.contains(TEAM) && !m.contains(ME) && !m.contains("rsp1.") && m.len() < 1500, "{m}");
        assert!(!m.contains(&key_of(0).unwrap().text()) && !m.contains(&key_of(1).unwrap().text()));
    }
    // Each one shows the other, on, with its version, and the same worker.
    let (x, y) = (a.ask("twin_state", json!({})).await, b.ask("twin_state", json!({})).await);
    assert_eq!(x["peers"][0]["name"], "LAPTOP-A");
    assert_eq!(y["peers"][0]["name"], "PC-NHA");
    assert_eq!((x["peers"][0]["on"].clone(), x["peers"][0]["v"].clone()), (json!(true), json!(env!("CARGO_PKG_VERSION"))));
    assert_eq!((x["me"]["worker"].clone(), y["me"]["worker"].clone(), y["peers"][0]["worker"].clone()), (json!(true), json!(false), json!(true)));
    // The page has no key and no code in it.
    for v in [&x, &y] {
        let text = v.to_string();
        assert!(!text.contains("rsp1.") && !text.contains(&a.pair_key().text()) && !text.contains(&key_of(0).unwrap().text()));
    }
    // A name the owner gives is short and plain, and the other one learns it.
    assert_eq!(a.ask("twin_name", json!({"name":"  PC   Nhà\n\u{7}mới  "})).await["me"]["name"], "PC Nhà mới");
    b.tick().await;
    assert_eq!(b.ask("twin_state", json!({})).await["peers"][0]["name"], "PC Nhà mới");
}

#[test]
fn both_get_the_same_digits() {
    let (p, q) = ([3; 32], [9; 32]);
    let (x, y) = ("0123456789abcdef0123456789abcdef", "fedcba9876543210fedcba9876543210");
    assert_eq!(twins::digits((x, &p), (y, &q)), twins::digits((y, &q), (x, &p)));
    assert_ne!(twins::digits((x, &p), (y, &q)), twins::digits((x, &p), (y, &[8; 32])));
    assert_eq!(twins::clean_name("a\tb\u{0}c"), "a b c");
    assert_eq!(twins::clean_name(&"x".repeat(90)).chars().count(), 40);
}

/// Somebody who knows the team, the owner's Slack id and the relay speaks on the topic.
#[tokio::test]
async fn a_stranger_with_the_ids_alone_gets_nothing() {
    let (base, posts) = relay().await;
    let a = one(&base, 0, "PC-NHA").await;
    a.tick().await;
    let hk = twins::hello(&a.r.app).unwrap();
    let say = |v: Value| put(&posts, &hk.topic("twins-hi"), v.to_string());
    let fake = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";
    let pk = [5; 32];
    // Broken, too long, badly formed, or a key that was never promised.
    put(&posts, &hk.topic("twins-hi"), "{not json".into());
    say(json!({"t":"hi","id":"KHÔNG-PHẢI-ID","name":"X","v":"1.0","c":"00","at":now()}));
    say(json!({"t":"hi","id":fake,"name":"A".repeat(5000),"v":"1.0","c":twins::commit(&pk, fake),"at":now()}));
    say(json!({"t":"key","from":fake,"to":a.id,"pk":"07".repeat(32),"at":now()}));
    say(json!({"t":"ok","from":fake,"to":a.id,"box":Key([4; 32]).lock("twins-ok", &json!({"code":"rsp1.x"})).unwrap()}));
    a.tick().await;
    let v = a.ask("twin_state", json!({})).await;
    assert!(v["peers"].as_array().unwrap().is_empty() && v["pair"].is_null() && v["strangers"].as_array().unwrap().is_empty(), "{v}");
    // One that promised its key properly is shown, never as trusted, and gets nothing until the owner says so.
    say(json!({"t":"hi","id":fake,"name":"MÁY LẠ","v":"1.0","c":twins::commit(&pk, fake),"at":now()}));
    a.tick().await;
    assert_eq!(a.ask("twin_state", json!({})).await["strangers"][0]["name"], "MÁY LẠ");
    say(json!({"t":"key","from":fake,"to":a.id,"pk":"05".repeat(32),"at":now()}));
    a.tick().await;
    let v = a.ask("twin_state", json!({})).await;
    assert!(v["pair"]["digits"].as_str().is_some_and(|d| d.len() == 6), "{v}");
    // The owner sees other digits on the own computer and says so.
    a.ask("twin_differ", json!({})).await;
    say(json!({"t":"ok","from":fake,"to":a.id,"box":"x"}));
    a.tick().await;
    let v = a.ask("twin_state", json!({})).await;
    assert!(v["pair"].is_null() && v["peers"].as_array().unwrap().is_empty());
    // Nothing that went out holds a code or a key, and nothing for the stranger was sealed.
    for (_, _, m) in posts.lock().unwrap().iter().filter(|p| p.1 == hk.topic("twins-hi")) {
        let v: Value = serde_json::from_str(m).unwrap_or_default();
        assert!(!m.contains("rsp1.") && !m.contains(&key_of(0).unwrap().text()), "{m}");
        assert!(!(v["t"] == "ok" && v["from"] == a.id.as_str()), "{m}");
    }
    assert!(a.works(), "a computer alone works as before");
}

#[tokio::test]
async fn replayed_or_changed_messages_are_refused() {
    let (base, posts) = relay().await;
    let (a, b) = two(&base).await;
    let key = a.pair_key();
    let topic = key.topic("twins");
    let put = |body: String| put(&posts, &topic, body);
    let rec = |e: u64, from: &str, at: i64| key.lock("twins", &json!({"t":"rec","rec":{"w":b.id,"e":e},"from":from,"at":at})).unwrap();
    // Changed on the way: it does not open.
    let mut bad: Vec<char> = rec(50, &b.id, now() as i64).chars().collect();
    let mid = bad.len() / 2;
    bad[mid] = if bad[mid] == 'A' { 'B' } else { 'A' };
    put(bad.into_iter().collect());
    // Sealed right, said to come from somebody else.
    put(rec(51, "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f", now() as i64));
    // Sealed with another key.
    put(Key([6; 32]).lock("twins", &json!({"t":"rec","rec":{"w":b.id,"e":52},"from":b.id,"at":now()})).unwrap());
    a.tick().await;
    assert_eq!(twins::rec(&a.r.app.db()).map(|r| (r.w, r.e)).unwrap().0, a.id);
    // A real one counts; an older one, sent again later, does not.
    put(rec(60, &b.id, now() as i64));
    a.tick().await;
    assert_eq!(twins::rec(&a.r.app.db()).map(|r| (r.w, r.e)).unwrap(), (b.id.clone(), 60));
    put(rec(9, &b.id, now() as i64 - 60_000));
    put(key.lock("twins", &json!({"t":"rec","rec":{"w":a.id,"e":7},"from":b.id,"at":now()})).unwrap());
    a.tick().await;
    assert_eq!(twins::rec(&a.r.app.db()).unwrap().e, 60);
    assert!(!a.works());
    // A "let go" from long before the two were paired is old news.
    put(key.lock("twins", &json!({"t":"drop","id":a.id,"from":b.id,"at":now() as i64 - 3_600_000})).unwrap());
    a.tick().await;
    assert_eq!(a.ask("twin_state", json!({})).await["peers"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn exactly_one_takes_a_message_also_when_the_worker_changes() {
    let (base, _posts) = relay().await;
    let (a, b) = two(&base).await;
    for o in [&a, &b] {
        o.r.toast("Lan Vu", "anh xem giúp em lỗi đăng nhập").await;
    }
    assert_eq!((a.tasks(), b.tasks()), (1, 0));
    // From B: the old worker stops first, then B begins.
    let v = b.ask("twin_take", json!({})).await;
    assert!(v.get("no").is_none(), "{v}");
    assert!(v["word"].as_str().unwrap().contains("Việc đang dở ở máy cũ vẫn ở máy đó"));
    assert!(!a.works() && b.works());
    for o in [&a, &b] {
        o.r.toast("Ngân Hà", "chị cần số liệu tháng 11").await;
    }
    assert_eq!((a.tasks(), b.tasks()), (1, 1));
    a.tick().await;
    b.tick().await;
    assert!(!a.works() && b.works());
    assert_eq!((a.worker(), b.worker()), (b.id.clone(), b.id.clone()));
}

#[tokio::test]
async fn after_a_restart_or_a_long_sleep_it_reads_the_record_first() {
    let (base, _posts) = relay().await;
    let (a, b) = two(&base).await;
    a.r.app.db().set_meta("slack:C0KENH", "1700000000.000100").unwrap();
    // Started again: until the record was read nothing is taken.
    twins::start(&a.r.app, Setup { vault: Vault::memory(a.keep.clone()), allow: LOCAL, name: "PC-NHA".into() }).unwrap();
    assert!(!a.works());
    a.r.app.db().set_meta("slack:C0KENH", "1700000000.000300").unwrap();
    a.r.toast("Lan Vu", "tin lúc vừa bật máy").await;
    assert_eq!(a.tasks(), 0);
    a.tick().await;
    assert!(a.works() && !b.works());
    // What came meanwhile is caught up from where it stopped.
    let caught: Value = serde_json::from_str(&a.r.app.db().meta("twin_caught").unwrap().unwrap()).unwrap();
    assert_eq!(caught, json!({"from":{"C0KENH":"1700000000.000100"},"to":{"C0KENH":"1700000000.000300"}}));
    // Not able to read the record for ten minutes: it stops by itself, before any look.
    let until = a.r.app.db().meta("twin_until").unwrap().unwrap().parse::<i64>().unwrap();
    assert!(until > now() as i64 && until <= now() as i64 + OFFLINE);
    a.r.app.db().set_meta("twin_until", &(now() as i64 - 1).to_string()).unwrap();
    assert!(!a.works());
    a.r.toast("Lan Vu", "tin lúc máy vừa thức dậy").await;
    assert_eq!(a.tasks(), 0);
    a.tick().await;
    assert!(a.works());
    assert!(twins::settle(&a.r.app, now() as i64 + OFFLINE + 1).is_ok());
    assert!(!a.works());
    a.tick().await;
    assert!(a.works() && !b.works());
}

#[tokio::test]
async fn taken_without_the_old_ones_yes_it_begins_only_later() {
    let (base, _posts) = relay().await;
    let (a, b) = two(&base).await;
    let v = b.ask("twin_take", json!({"force":true})).await;
    assert!(v.get("no").is_none(), "{v}");
    assert!(v["from"].as_i64().unwrap() >= now() as i64 + FORCE_WAIT - 5000);
    // The old one hears the higher number and stays quiet; the new one waits until the old one has surely stopped.
    a.tick().await;
    b.tick().await;
    assert!(!a.works() && !b.works());
    a.r.toast("Lan Vu", "tin trong lúc chuyển").await;
    b.r.toast("Lan Vu", "tin trong lúc chuyển").await;
    assert_eq!((a.tasks(), b.tasks()), (0, 0));
}

#[tokio::test]
async fn an_order_given_on_b_is_done_on_a_once() {
    let (base, posts) = relay().await;
    let (a, b) = two(&base).await;
    let order = json!({"type":"status","text":"đang họp ở phòng 3","id":"twin-order-0000000001","at":now()});
    assert_eq!(b.page("do", order.clone()).await, json!({"ok":true}));
    // Tried again after an answer that got lost: the same id, so it is done once.
    assert_eq!(b.page("do", order).await, json!({"ok":true}));
    a.r.until(|r| r.app.db().meta("status").unwrap().is_some_and(|s| s.contains("phòng 3"))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(b.r.app.db().meta("status").unwrap().is_none_or(|s| s.is_empty()));
    assert_eq!(a.to_phone(&posts).iter().filter(|v| v["type"] == "status").count(), 1);
    assert!(b.to_phone(&posts).iter().all(|v| v["type"] != "status"));
    // The assistant's state on B is the worker's, and says where the work happens.
    let s = b.page("state", json!({})).await;
    assert_eq!((s["twin"]["name"].clone(), s["twin"]["here"].clone(), s["twin"]["at"].clone()), (json!("PC-NHA"), json!(false), json!("Đang làm trên: PC-NHA")));
    assert!(s["parts"]["settings"]["v"]["status"].as_str().unwrap().contains("phòng 3"), "{s}");
    assert!(s["last"].as_i64().unwrap() >= 1 << 32);
    assert_eq!(a.page("state", json!({})).await["twin"]["here"], true);
    // This page's own questions stay on B.
    assert_eq!(b.page("ask", json!({"what":"twin_state"})).await["me"]["id"], b.id.as_str());
}

#[tokio::test]
async fn letting_a_computer_go_shuts_the_door_at_once() {
    let (base, _posts) = relay().await;
    let (a, b) = two(&base).await;
    // The worker cannot go before another one works.
    assert!(b.ask("twin_drop", json!({"id":a.id})).await["no"].is_string());
    let (http, old) = (reqwest::Client::new(), key_of(0).unwrap());
    prove(&http, &a.home, &old).await.unwrap();
    let v = a.ask("twin_drop", json!({"id":b.id})).await;
    assert!(v["peers"].as_array().unwrap().is_empty(), "{v}");
    let new = key_of(0).unwrap();
    assert_ne!(new.text(), old.text());
    assert!(prove(&http, &a.home, &old).await.is_err());
    prove(&http, &a.home, &new).await.unwrap();
    // What B still passes on is not done there.
    let order = json!({"type":"status","text":"không được làm","id":"twin-order-0000000002","at":now()});
    let r = b.page("do", order).await;
    assert!(r["no"].as_str().is_some_and(|w| w.contains("Lệnh chưa được gửi")), "{r}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(a.r.app.db().meta("status").unwrap().is_none_or(|s| !s.contains("không được làm")));
    // B hears it is out, forgets the others and takes in nothing until the owner says so there.
    b.tick().await;
    let v = b.ask("twin_state", json!({})).await;
    assert!(v["left"] == true && v["peers"].as_array().unwrap().is_empty(), "{v}");
    let kept: Value = serde_json::from_str(b.keep.lock().unwrap().as_deref().unwrap()).unwrap();
    assert!(kept["peers"].as_array().unwrap().is_empty());
    assert!(!b.works());
    b.r.toast("Lan Vu", "tin sau khi bỏ máy").await;
    assert_eq!(b.tasks(), 0);
    assert_eq!(b.page("state", json!({})).await["claude"]["state"], "away");
    // A goes on alone, and B only when the owner says so on B.
    a.tick().await;
    assert!(a.works());
    b.ask("twin_alone", json!({})).await;
    assert!(b.works());
}
