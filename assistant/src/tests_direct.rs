//! Two of the owner's computers reach each other straight, on 127.0.0.1, with no relay, no address lookup and no
//! internet. Each test is over within a few seconds.
use crate::{
    direct::{self, Direct, Way},
    phone::Key,
    remote::{Allow, Others},
    sessions::now,
    tests_twins::{One, key_of, local, one_with, pair, relay},
    twins,
    web::{UP, door},
};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use serde_json::{Value, json};
use std::{
    sync::{Arc, atomic::{AtomicUsize, Ordering::SeqCst}},
    time::{Duration, Instant},
};
use tokio::net::{TcpListener, TcpStream};

const NEAR: Allow = Allow { relay: local, home: local, direct: Way::Local };

/// What becomes of the first computer's tunnel before the two are paired.
enum Tunnel {
    Kept,
    /// Its address leads nowhere.
    Dead,
    /// Every connection to it is counted.
    Counted,
}

fn direct(o: &One) -> Arc<Direct> {
    twins::direct_of(&o.r.app).unwrap()
}

/// Paired, `a` the worker, both bound with the identity of their web key. Returns what came to `a`'s tunnel.
async fn near(base: &str, tunnel: Tunnel) -> (One, One, Arc<AtomicUsize>) {
    let (a, b) = (one_with(base, 0, "PC-NHA", NEAR).await, one_with(base, 1, "LAPTOP-A", NEAR).await);
    let came = Arc::new(AtomicUsize::new(0));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let front = format!("http://{}", l.local_addr().unwrap());
    match tunnel {
        Tunnel::Kept => drop(l),
        Tunnel::Dead => {
            drop(l);
            a.r.app.keep_others(&mut Others::default(), &front).await;
        }
        Tunnel::Counted => {
            let (n, to) = (came.clone(), a.home.trim_start_matches("http://").to_string());
            tokio::spawn(async move {
                while let Ok((mut x, _)) = l.accept().await {
                    n.fetch_add(1, SeqCst);
                    let to = to.clone();
                    tokio::spawn(async move {
                        if let Ok(mut y) = TcpStream::connect(to).await {
                            let _ = tokio::io::copy_bidirectional(&mut x, &mut y).await;
                        }
                    });
                }
            });
            a.r.app.keep_others(&mut Others::default(), &front).await;
        }
    }
    pair(&a, &b).await;
    if a.worker() != a.id {
        let r = a.ask("twin_take", json!({})).await;
        assert!(r.get("no").is_none(), "{r}");
    }
    a.tick().await;
    b.tick().await;
    assert_eq!((a.worker(), b.worker()), (a.id.clone(), a.id.clone()));
    assert_eq!(direct(&a).id(), Some(direct::id_of(&key_of(0).unwrap())));
    assert_eq!(direct(&b).id(), Some(direct::id_of(&key_of(1).unwrap())));
    (a, b, came)
}

/// A request as a page would send it, sealed with `key`.
fn request(key: &Key, what: &str, v: &Value) -> Vec<u8> {
    let body = key.lock(&format!("{UP}/{what}"), v).unwrap();
    format!("POST /{}/{what} HTTP/1.1\r\nhost: rsp\r\ncontent-length: {}\r\n\r\n{body}", door(key), body.len()).into_bytes()
}

/// All that comes back on one stream from `from` to the paired computer `to`, or nothing.
async fn raw(from: &One, to: &One, key: &Key, bytes: &[u8]) -> Vec<u8> {
    let talk = async {
        let (mut s, mut r) = direct(from).stream(&to.id, key).await.ok()?;
        s.write_all(bytes).await.ok()?;
        r.read_to_end(1 << 20).await.ok()
    };
    tokio::time::timeout(Duration::from_secs(3), talk).await.ok().flatten().unwrap_or_default()
}

/// The same from an endpoint of its own.
async fn said(ep: &Endpoint, to: EndpointAddr, bytes: &[u8]) -> Vec<u8> {
    let talk = async {
        let c = ep.connect(to, direct::ALPN).await.ok()?;
        let (mut s, mut r) = c.open_bi().await.ok()?;
        s.write_all(bytes).await.ok()?;
        r.read_to_end(1 << 20).await.ok()
    };
    tokio::time::timeout(Duration::from_secs(3), talk).await.ok().flatten().unwrap_or_default()
}

fn proof() -> Value {
    json!({"what":"proof","nonce":"n-0001"})
}

#[tokio::test]
async fn with_the_tunnel_dead_the_two_still_answer_straight() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Dead).await;
    let order = json!({"type":"status","text":"đang họp ở phòng 5","id":"twin-order-0000000101","at":now()});
    assert_eq!(b.page("do", order).await, json!({"ok":true}));
    a.r.until(|r| r.app.db().meta("status").unwrap().is_some_and(|s| s.contains("phòng 5"))).await;
    let s = b.page("state", json!({})).await;
    assert_eq!(s["twin"]["at"], "Đang làm trên: PC-NHA", "{s}");
    let v = b.ask("twin_state", json!({})).await;
    assert_eq!((v["peers"][0]["on"].clone(), v["peers"][0]["way"].clone(), v["open"].clone()), (json!(true), json!("direct"), json!(true)), "{v}");
    assert!(v["peers"][0]["ms"].is_u64());
}

#[tokio::test]
async fn a_stranger_is_closed_before_a_byte_of_an_answer() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let key = key_of(0).unwrap();
    // The paired computer gets an answer to this very request.
    assert!(raw(&b, &a, &key, &request(&key, "ask", &proof())).await.starts_with(b"HTTP/1.1 200"));
    // Somebody else, even with the web key, gets nothing.
    let id = direct::id_of(&key);
    let to = EndpointAddr::new(id).with_ip_addr(direct::addr_of(id).unwrap());
    let stranger = direct::bind(Way::Local, SecretKey::generate()).await.unwrap().unwrap();
    assert!(said(&stranger, to, &request(&key, "ask", &proof())).await.is_empty());
    assert_eq!(direct(&a).served_from(stranger.id()), 0);
}

#[tokio::test]
async fn a_computer_that_was_let_go_is_cut_off_and_stays_out() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let old_key = key_of(0).unwrap();
    let held = direct(&b).called(&a.id).unwrap();
    assert!(held.close_reason().is_none());
    let v = a.ask("twin_drop", json!({"id":b.id})).await;
    assert!(v["peers"].as_array().unwrap().is_empty(), "{v}");
    // Its open connection ends at once.
    assert!(tokio::time::timeout(Duration::from_secs(2), held.closed()).await.is_ok());
    // It comes again, as B still holds the old code: closed before anything is read.
    direct(&b).retry_now();
    assert!(raw(&b, &a, &old_key, &request(&old_key, "ask", &proof())).await.is_empty());
    let order = json!({"type":"status","text":"không được làm","id":"twin-order-0000000102","at":now()});
    let r = b.page("do", order).await;
    assert!(r["no"].as_str().is_some_and(|w| w.contains("Lệnh chưa được gửi")), "{r}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(a.r.app.db().meta("status").unwrap().is_none_or(|s| !s.contains("không được làm")));
    // With nobody paired the endpoint is closed.
    a.tick().await;
    assert!(direct(&a).id().is_none());
}

#[tokio::test]
async fn a_new_web_key_moves_the_identity() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let before = direct(&a).id().unwrap();
    let held = direct(&b).called(&a.id).unwrap();
    a.r.app.web.renew().unwrap();
    a.tick().await;
    let after = direct(&a).id().unwrap();
    assert_ne!(after, before);
    assert_eq!(after, direct::id_of(&key_of(0).unwrap()));
    assert!(direct::addr_of(before).is_none());
    assert!(tokio::time::timeout(Duration::from_secs(2), held.closed()).await.is_ok());
    // The new identity answers the paired computer once it has the new code.
    let key = key_of(0).unwrap();
    assert!(raw(&b, &a, &key, &request(&key, "ask", &proof())).await.starts_with(b"HTTP/1.1 200"));
}

#[tokio::test]
async fn a_question_that_broke_off_after_it_was_written_is_not_sent_again() {
    let (base, _posts) = relay().await;
    let (a, b, came) = near(&base, Tunnel::Counted).await;
    let before = came.load(SeqCst);
    // The worker takes the question to stop, and the line breaks while it is at it.
    let (v, ()) = tokio::join!(b.ask("twin_take", json!({})), async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        direct(&a).cut();
    });
    assert!(v["no"].as_str().is_some_and(|w| w.contains("mất nối giữa chừng")), "{v}");
    assert_eq!(came.load(SeqCst), before, "nothing went over the tunnel");
    // It got there once: the old worker gave the work away.
    assert_eq!(a.worker(), b.id);
}

#[tokio::test]
async fn the_phones_door_is_not_there() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let path = format!("/{}/ok", a.phone.topic("home"));
    // Through the tunnel the phone finds it.
    assert_eq!(reqwest::get(format!("{}{path}", a.home)).await.unwrap().text().await.unwrap(), "ok");
    let got = raw(&b, &a, &key_of(0).unwrap(), format!("GET {path} HTTP/1.1\r\nhost: rsp\r\n\r\n").as_bytes()).await;
    assert!(got.is_empty() || got.starts_with(b"HTTP/1.1 404"), "{}", String::from_utf8_lossy(&got));
}

#[tokio::test]
async fn two_questions_at_once_share_one_connection() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let me = direct::id_of(&key_of(1).unwrap());
    direct(&b).cut();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(direct(&a).served_from(me), 0);
    let (x, y) = tokio::join!(b.page("ask", json!({"what":"chat","chat":"C0KENH"})), b.page("ask", json!({"what":"task","task":999})));
    assert!(x["items"].is_array() && y["gone"] == true, "{x}\n{y}");
    assert_eq!(direct(&a).served_from(me), 1);
}

#[tokio::test]
async fn a_slow_stream_does_not_hold_up_another() {
    let (base, _posts) = relay().await;
    let (a, b, _) = near(&base, Tunnel::Kept).await;
    let key = key_of(0).unwrap();
    let (mut slow, _back) = direct(&b).stream(&a.id, &key).await.unwrap();
    let head = format!("POST /{}/ask HTTP/1.1\r\nhost: rsp\r\ncontent-length: 5000\r\n\r\nabc", door(&key));
    slow.write_all(head.as_bytes()).await.unwrap();
    let began = Instant::now();
    assert!(raw(&b, &a, &key, &request(&key, "ask", &proof())).await.starts_with(b"HTTP/1.1 200"));
    assert!(began.elapsed() < Duration::from_secs(2));
}

/// Through iroh's relays and address lookup: cargo test over_the_internet -- --ignored --nocapture
#[tokio::test]
#[ignore = "needs the internet"]
async fn over_the_internet() {
    let (mine, theirs) = (SecretKey::from_bytes(&[41; 32]), SecretKey::from_bytes(&[42; 32]));
    let id = mine.public();
    let server = direct::bind(Way::Real, mine).await.unwrap().unwrap();
    let t = Instant::now();
    server.online().await;
    println!("online after {:?}", t.elapsed());
    tokio::spawn(async move {
        while let Some(i) = server.accept().await {
            let Ok(c) = i.await else { continue };
            tokio::spawn(async move {
                while let Ok((mut s, mut r)) = c.accept_bi().await {
                    let b = r.read_to_end(1000).await.unwrap_or_default();
                    let _ = s.write_all(&b).await;
                    let _ = s.finish();
                }
            });
        }
    });
    let client = direct::bind(Way::Real, theirs).await.unwrap().unwrap();
    let t = Instant::now();
    let conn = tokio::time::timeout(Duration::from_secs(20), client.connect(id, direct::ALPN)).await.unwrap().unwrap();
    println!("connect {:?}, {}", t.elapsed(), direct::way(&conn));
    for _ in 0..6 {
        let t = Instant::now();
        let (mut s, mut r) = conn.open_bi().await.unwrap();
        s.write_all(b"ping").await.unwrap();
        s.finish().unwrap();
        assert_eq!(r.read_to_end(100).await.unwrap(), b"ping");
        println!("{:?} {}", t.elapsed(), direct::way(&conn));
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
