//! Tests.
use crate::{devices::modules, phone::Key, remote::{Allow, Code}, tests::rig};
use serde_json::json;

#[test]
fn the_qr_code_is_drawn_from_its_modules() {
    let (size, dark) = modules("deskdive1|abc|https://relay.example|").unwrap();
    assert!(size >= 21 && dark.len() == size * size && dark.chars().all(|c| c == '0' || c == '1'));
    // The three finder squares: the corner module is dark.
    assert!(dark.starts_with("1111111"));
}

#[tokio::test]
async fn the_code_for_another_computer_carries_the_web_key_and_is_switched_on() {
    let r = rig("fyi").await;
    let any = Allow { relay: |_| true, home: |_| true, direct: crate::direct::Way::Off };
    let got = r.app.device_ask("device_code", &json!({})).await.unwrap();
    let code = Code::parse(got["code"].as_str().unwrap(), any).unwrap();
    assert_eq!(code.key.text(), Key([7; 32]).text());
    assert_eq!(r.app.db().meta("others").unwrap().as_deref(), Some("1"));
    // Nothing of it in the log.
    let log: i64 = r.app.db().0.query_row("SELECT count(*) FROM log WHERE detail LIKE '%rsp1.%'", [], |x| x.get(0)).unwrap();
    assert_eq!(log, 0);
}

#[tokio::test]
async fn settings_and_cutting_everything_off() {
    let r = rig("fyi").await;
    let s = r.app.device_ask("device_state", &json!({})).await.unwrap();
    assert_eq!((s["awake"].as_bool(), s["locked_work"].as_bool(), s["others"].as_bool()), (Some(false), Some(true), Some(false)), "{s}");
    assert_eq!(r.app.device_ask("device_set", &json!({"k":"nope","on":true})).await.unwrap()["no"], "không có cài đặt này");
    r.app.device_ask("device_set", &json!({"k":"awake","on":true})).await.unwrap();
    r.app.device_ask("device_set", &json!({"k":"locked_work","on":false})).await.unwrap();
    let s = r.app.device_ask("device_state", &json!({})).await.unwrap();
    assert_eq!((s["awake"].as_bool(), s["locked_work"].as_bool()), (Some(true), Some(false)));
    assert!(r.app.lanes().pause_locked.load(std::sync::atomic::Ordering::Relaxed));
    let qr = r.app.device_ask("device_qr", &json!({})).await.unwrap();
    let n = qr["size"].as_u64().unwrap() as usize;
    assert_eq!(qr["dark"].as_str().unwrap().len(), n * n);
    r.app.device_ask("device_code", &json!({})).await.unwrap();
    let cut = r.app.device_ask("device_cut", &json!({})).await.unwrap();
    assert_eq!(cut["restart"], true);
    assert_eq!(r.app.db().meta("others").unwrap().as_deref(), Some(""));
    assert_eq!(r.app.db().meta("phone").unwrap().as_deref(), Some("all"));
    assert!(r.app.device_ask("device_ping", &json!({})).await.unwrap()["pong"].as_u64().is_some());
}
