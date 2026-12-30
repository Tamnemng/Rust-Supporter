//! Another computer finds this one through a local fake relay and proves it before it believes it.
use crate::{
    home::{answer, serve},
    phone::{Key, Phone},
    remote::{Allow, Code, Others, REAL, WAY, find, prove, reach},
    sessions::now,
    tests::{Rig, rig},
    tests_web::KEY,
    web::{door, link},
};
use http_body_util::BodyExt;
use hyper::{Method, Request, StatusCode, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use reqwest::Url;
use serde_json::{Value, json};
use std::{convert::Infallible, sync::{Arc, Mutex, atomic::Ordering::SeqCst}};
use tokio::net::TcpListener;

type Posts = Arc<Mutex<Vec<(String, String)>>>;

fn local(u: &Url) -> bool {
    u.scheme() == "http" && u.host_str() == Some("127.0.0.1")
}

const LOCAL: Allow = Allow { relay: local, home: local, direct: crate::direct::Way::Off };

/// Keeps what is posted to a topic and gives it back like ntfy's poll, with a line of something else in between.
async fn relay() -> (String, Posts) {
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
                        let body = if r.method() == Method::POST {
                            let b = r.into_body().collect().await.map(|b| b.to_bytes().to_vec()).unwrap_or_default();
                            p.lock().unwrap().push((path, String::from_utf8_lossy(&b).into()));
                            String::new()
                        } else {
                            let topic = path.strip_suffix("/json").unwrap_or("").to_string();
                            let mut out = format!("{}\nnot json\n", json!({"event":"open","time":1}));
                            for (t, m) in p.lock().unwrap().iter().filter(|x| x.0 == topic) {
                                out += &format!("{}\n", json!({"event":"message","topic":t,"time":1,"message":m}));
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

/// The assistant's page server, whose web key is KEY.
async fn page(r: &Rig) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let app = r.app.clone();
    tokio::spawn(async move { serve(app, &l, Arc::new(|_: Value| {})).await });
    base
}

/// A rig that talks to `relay` instead of its own.
async fn rig_on(relay: &str) -> Rig {
    let mut r = rig("fyi").await;
    Arc::get_mut(&mut r.app).unwrap().phone = Phone::new(relay, Key::generate()).unwrap();
    r
}

fn put(posts: &Posts, key: &Key, v: Value) {
    posts.lock().unwrap().push((key.topic(WAY), key.lock(WAY, &v).unwrap()));
}

fn hours_ago(h: i64) -> i64 {
    now() as i64 - h * 3_600_000
}

#[tokio::test]
async fn a_code_goes_round() {
    let code = Code { key: KEY, relay: "https://relay.example".into() };
    let back = Code::parse(&format!("  {}\n", code.text()), REAL).unwrap();
    assert!(code.text().starts_with("rsp1.") && !code.text().contains('='));
    assert_eq!((back.key.text(), back.relay.as_str()), (KEY.text(), "https://relay.example"));

    let (base, posts) = relay().await;
    let r = rig_on(&base).await;
    let home = page(&r).await;
    r.app.db().set_meta("others", "1").unwrap();
    r.app.keep_others(&mut Others::default(), &home).await;
    assert_eq!(r.app.phone.used.load(SeqCst), 1);
    let code = Code { key: KEY, relay: base };
    assert_eq!(reach(&code, LOCAL).await.unwrap(), home);
    let url = link(&home, &code.key);
    assert!(url.contains(&door(&KEY)) && url.ends_with(&KEY.text()));
    // What went over the relay opens with nothing but the key.
    let p = posts.lock().unwrap();
    assert!(p.iter().all(|(t, m)| *t == KEY.topic(WAY) && !m.contains(&home) && !m.contains(&KEY.text())));
}

#[tokio::test]
async fn wrong_old_and_foreign_messages_are_passed_over() {
    let (base, posts) = relay().await;
    let code = Code { key: KEY, relay: base.clone() };
    let http = reqwest::Client::new();
    assert!(find(&http, &code, LOCAL).await.is_err());
    posts.lock().unwrap().push((KEY.topic(WAY), "x".into()));
    put(&posts, &KEY, json!({"url":"http://127.0.0.1:1","at":hours_ago(14)}));
    put(&posts, &KEY, json!({"url":"http://127.0.0.1:2","at":hours_ago(-2)}));
    posts.lock().unwrap().push((KEY.topic(WAY), Key([8; 32]).lock(WAY, &json!({"url":"http://127.0.0.1:3","at":now()})).unwrap()));
    posts.lock().unwrap().push((KEY.topic(WAY), KEY.lock("web-down/state", &json!({"url":"http://127.0.0.1:4","at":now()})).unwrap()));
    put(&posts, &KEY, json!({"url":"https://a-b.trycloudflare.com","at":now()}));
    put(&posts, &KEY, json!({"url":"http://127.0.0.1:5"}));
    assert!(find(&http, &code, LOCAL).await.is_err());
    put(&posts, &KEY, json!({"url":"http://127.0.0.1:6/x?y","at":hours_ago(3)}));
    put(&posts, &KEY, json!({"url":"http://127.0.0.1:7","at":hours_ago(12)}));
    assert_eq!(find(&http, &code, LOCAL).await.unwrap(), "http://127.0.0.1:6");
}

#[tokio::test]
async fn an_address_that_cannot_prove_the_key_is_refused() {
    let (base, posts) = relay().await;
    let r = rig_on(&base).await;
    let home = page(&r).await;
    let http = reqwest::Client::new();
    prove(&http, &home, &KEY).await.unwrap();
    // Another key opens no door there, and a server that answers anything proves nothing.
    let other = Key([9; 32]);
    assert!(prove(&http, &home, &other).await.is_err());
    assert!(prove(&http, &base, &KEY).await.is_err());
    put(&posts, &other, json!({"url":home,"at":now()}));
    assert!(reach(&Code { key: other, relay: base.clone() }, LOCAL).await.is_err());
    put(&posts, &KEY, json!({"url":base,"at":now()}));
    assert!(reach(&Code { key: KEY, relay: base.clone() }, LOCAL).await.is_err());
    // Nothing of the key was sent to the one that could not prove it.
    assert!(posts.lock().unwrap().iter().all(|(_, m)| !m.contains(&KEY.text())));
}

#[test]
fn only_https_and_quick_tunnels_count() {
    for relay in ["http://relay.example", "ftp://relay.example", "https://u:p@relay.example"] {
        assert!(Code::parse(&Code { key: KEY, relay: relay.into() }.text(), REAL).is_err(), "{relay}");
    }
    for bad in ["", "rsp1.", "rsp1.!!", "rsp2.e30", "rsp1.e30"] {
        assert!(Code::parse(bad, REAL).is_err(), "{bad}");
    }
    for (url, ok) in [("https://a-b.trycloudflare.com", true), ("https://a-b.trycloudflare.com/", true), ("http://a-b.trycloudflare.com", false),
        ("https://trycloudflare.com", false), ("https://.trycloudflare.com", false), ("https://a.trycloudflare.com.example.org", false),
        ("https://a.b.trycloudflare.com", false), ("https://a-b.trycloudflare.com:8443", false), ("http://127.0.0.1:1", false)] {
        assert_eq!(Url::parse(url).is_ok_and(|u| (REAL.home)(&u)), ok, "{url}");
    }
}

#[tokio::test]
async fn the_address_goes_out_only_after_web_code() {
    let (base, posts) = relay().await;
    let r = rig_on(&base).await;
    let mut o = Others::default();
    r.app.keep_others(&mut o, "https://a-b.trycloudflare.com").await;
    assert!(posts.lock().unwrap().is_empty());
    r.app.db().set_meta("others", "1").unwrap();
    r.app.keep_others(&mut o, "https://a-b.trycloudflare.com").await;
    r.app.keep_others(&mut o, "https://a-b.trycloudflare.com").await;
    assert_eq!(posts.lock().unwrap().len(), 1);
    // A new address goes out at once.
    r.app.keep_others(&mut o, "https://c-d.trycloudflare.com").await;
    let code = Code { key: KEY, relay: base };
    assert_eq!(find(&reqwest::Client::new(), &code, REAL).await.unwrap(), "https://c-d.trycloudflare.com");
    // `web off` and `web new` take it back.
    r.app.db().set_meta("others", "").unwrap();
    r.app.keep_others(&mut Others::default(), "https://e-f.trycloudflare.com").await;
    assert_eq!(posts.lock().unwrap().len(), 2);
}
