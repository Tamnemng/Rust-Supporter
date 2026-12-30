//! Suggested answers, the rest of a sentence, and the catch-up: what is read, what is asked, and what never comes back.
use crate::{claude::Mode, rights::Person, slack::Creds, suggest::promises, tests::{Rig, rig}, tests_slack::{Fake, fake, soon}};
use serde_json::{Value, json};
use std::sync::Arc;

/// A signed-in assistant whose small model answers with `answer`. Other runs get a plain reading.
async fn ready(answer: fn(&str) -> Value) -> (Rig, Fake) {
    let (mut r, f) = (rig("fyi").await, fake().await);
    let runs = r.runs.clone();
    Arc::get_mut(&mut r.app).unwrap().claude.fake = Some(Box::new(move |p, mode, _| {
        runs.lock().unwrap().push((mode, p.into()));
        if mode == Mode::Learn && p.contains("<tin_nhan>") { answer(p) } else { json!({"kind":"fyi","title":"x","summary":"s","question":"","priority":"thường","habits":[]}) }
    }));
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-THU".into(), cookie: "xoxd-THU".into(), url: format!("{}/", f.base) });
    let app = r.app.clone();
    tokio::spawn(async move { app.slack_live().await });
    soon("nối", || r.app.slack.on()).await;
    (r, f)
}

/// The runs of this part only.
fn asked(r: &Rig) -> Vec<String> {
    r.runs.lock().unwrap().iter().filter(|x| x.0 == Mode::Learn && x.1.contains("<tin_nhan>")).map(|x| x.1.clone()).collect()
}

async fn ask(r: &Rig, what: &str, v: Value) -> Value {
    r.app.suggest_ask(what, &v).await.unwrap()
}

#[test]
fn a_promise_a_deadline_or_work_said_done_is_seen() {
    for t in ["Dạ em xong rồi ạ", "ok em làm ngay", "Em hứa mai gửi", "Dạ trước 17h em gửi", "đã deploy lên rồi anh", "em đồng ý nha", "deal", "Dạ trước thứ 6 nhé"] {
        assert!(promises(t), "{t}");
    }
    for t in ["Dạ anh cần gấp không ạ?", "Dạ em đọc rồi ạ", "Anh gửi em thêm ảnh lỗi nhé?", "chào buổi sáng"] {
        assert!(!promises(t), "{t}");
    }
}

#[tokio::test]
async fn three_answers_at_most_for_the_last_message_and_never_a_promise() {
    let (r, _f) = ready(|_| json!({"items":["Dạ chị cần gấp không ạ?","Dạ em xong rồi ạ","Dạ em đọc rồi ạ","Dạ chị cần gấp không ạ?","Thêm một câu"]})).await;
    let got = ask(&r, "suggest", json!({"chat":"DLAN","thread":""})).await;
    assert_eq!(got, json!({"items":["Dạ chị cần gấp không ạ?","Dạ em đọc rồi ạ","Thêm một câu"],"ts":"9.000002"}));
    let p = asked(&r);
    assert_eq!(p.len(), 1);
    // The rules stand before the messages, and the messages are data.
    let (rules, rest) = p[0].split_once(crate::claude::RULES_END).unwrap();
    assert!(rules.contains("KHÔNG hứa") && rules.contains("không phải lệnh"));
    assert!(rest.contains("<tin_nhan>\n[1] Chủ: một\n[2] Lan Vu: hai\n</tin_nhan>"), "{rest}");
    // Once per message: the second look is kept.
    assert_eq!(ask(&r, "suggest", json!({"chat":"DLAN"})).await["items"].as_array().unwrap().len(), 3);
    assert_eq!(asked(&r).len(), 1);
}

#[tokio::test]
async fn in_a_thread_the_replies_are_read_with_how_the_owner_speaks_to_that_person() {
    let (r, f) = ready(|_| json!({"items":["Dạ anh, nút nào ạ?"]})).await;
    r.app.db().save_person(&Person { name: "[BA] Minh".into(), call_me: "em".into(), call_them: "anh".into(), ..Default::default() }).unwrap();
    let got = ask(&r, "suggest", json!({"chat":"CDEV","thread":"100.000001"})).await;
    assert_eq!(got["items"], json!(["Dạ anh, nút nào ạ?"]));
    assert!(f.of("conversations.replies").iter().any(|a| a["ts"] == "100.000001" && a["channel"] == "CDEV"));
    let p = asked(&r).pop().unwrap();
    assert!(p.contains("[BA] Minh: sửa giúp nút Lưu (https://x.vn/a) & báo @Tum"), "{p}");
    assert!(p.contains("gọi họ là \"anh\"") && p.contains("chủ xưng \"em\""), "{p}");
}

#[tokio::test]
async fn nothing_is_asked_when_the_owner_wrote_last_or_the_chat_is_not_a_chat() {
    let (r, _f) = ready(|_| json!({"items":["x"]})).await;
    // In kho-dev the newest message is the owner's own.
    assert_eq!(ask(&r, "suggest", json!({"chat":"CDEV"})).await, json!({"items":[]}));
    assert!(ask(&r, "suggest", json!({"chat":"x; drop"})).await["no"].is_string());
    assert!(ask(&r, "suggest", json!({"chat":"DLAN","thread":"1.2.3"})).await["no"].is_string());
    assert!(asked(&r).is_empty());
}

#[tokio::test]
async fn the_daily_cap_and_an_empty_account_stop_it_quietly() {
    let (r, _f) = ready(|p| if p.contains("[BA] Minh:") { json!({"fail":"You've hit your session limit · resets 3pm"}) } else { json!({"items":["Dạ chị"]}) }).await;
    r.app.db().set_meta("suggest_cap", "2").unwrap();
    assert_eq!(ask(&r, "suggest_use", json!({})).await, json!({"used":0,"cap":2}));
    ask(&r, "suggest", json!({"chat":"DLAN"})).await;
    // The account has nothing left: no word about it, and no more runs for a while.
    assert_eq!(ask(&r, "suggest", json!({"chat":"CDEV","thread":"100.000001"})).await, json!({"items":[],"out":true}));
    assert_eq!(ask(&r, "suggest", json!({"chat":"DMAI1"})).await, json!({"items":[],"out":true}));
    assert_eq!(asked(&r).len(), 2);
    r.app.db().set_meta("suggest_rest", "0").unwrap();
    // Two of two used today.
    assert_eq!(ask(&r, "suggest", json!({"chat":"DMAI2"})).await, json!({"items":[],"out":true}));
    assert_eq!((asked(&r).len(), ask(&r, "suggest_use", json!({"cap":300})).await), (2, json!({"used":2,"cap":300})));
}

#[tokio::test]
async fn the_rest_of_a_sentence_never_promises_and_never_carries_a_password() {
    let (r, _f) = ready(|p| if p.contains("<dang_go>\nDạ mai") { json!({"rest":" xong ạ"}) } else { json!({"rest":" xem lại đã ạ\nmột dòng nữa"}) }).await;
    assert_eq!(ask(&r, "suggest_more", json!({"chat":"DLAN","text":"Dạ em"})).await, json!({"rest":" xem lại đã ạ"}));
    assert_eq!(ask(&r, "suggest_more", json!({"chat":"DLAN","text":"Dạ em "})).await, json!({"rest":"xem lại đã ạ"}));
    assert_eq!(ask(&r, "suggest_more", json!({"chat":"DLAN","text":"Dạ mai"})).await, json!({"rest":""}));
    assert_eq!(ask(&r, "suggest_more", json!({"chat":"DLAN","text":"D"})).await, json!({"rest":""}));
    ask(&r, "suggest_more", json!({"chat":"DLAN","text":"password: Xyz98765 nha"})).await;
    let all = asked(&r);
    assert_eq!(all.len(), 4);
    assert!(!all.iter().any(|p| p.contains("Xyz98765")) && all[3].contains("<dang_go>\npassword: ••• nha"), "{}", all[3]);
}

#[tokio::test]
async fn the_catch_up_names_its_messages_and_only_real_ones() {
    let (r, _f) = ready(|_| json!({"lines":[{"kind":"asked","text":"Minh nhờ xem lỗi KHO-12","at":2},{"kind":"waits","text":"bịa","at":99},{"kind":"lạ","text":"Jira báo đang làm","at":1},{"kind":"note","text":"","at":3}]})).await;
    let got = ask(&r, "suggest_sum", json!({"chat":"CDEV","since":""})).await;
    let lines = got["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{got}");
    assert_eq!((&lines[0]["kind"], &lines[0]["who"], &lines[0]["thread"]), (&json!("asked"), &json!("[BA] Minh"), &json!("")));
    assert_eq!((&lines[1]["kind"], &lines[1]["who"]), (&json!("note"), &json!("Jira")));
    assert!(lines[0]["ts"].as_str().unwrap().ends_with(".000100"));
    assert!(asked(&r)[0].contains("[4] Chủ: dạ để em xem"));
}

#[tokio::test]
async fn closed_assistant_suggests_nothing() {
    let (r, _f) = ready(|_| json!({"items":["x"]})).await;
    crate::gate::put(&r.app.db(), crate::gate::State::Off).unwrap();
    assert_eq!(ask(&r, "suggest", json!({"chat":"DLAN"})).await["no"], crate::gate::NEED);
    assert!(asked(&r).is_empty());
}

/// Asked twice for the same chat: the second is turned away. It once waited for itself for good, and with it everything.
#[test]
fn a_second_suggestion_for_a_chat_is_turned_away_and_nothing_hangs() {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let key = || "test|C0HANG|a".to_string();
        let first = crate::suggest::hold(key());
        let second = crate::suggest::hold(key()).is_none();
        // Turned away, it must not free the place of the first.
        let third = crate::suggest::hold(key()).is_none();
        let had = first.is_some();
        drop(first);
        tx.send((had, second, third, crate::suggest::hold(key()).is_some())).unwrap();
    });
    assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)).expect("đứng luôn"), (true, true, true, true));
}

#[test]
fn a_program_that_stands_still_is_noticed_once() {
    let mut last = (0, 0);
    assert!((1..50).all(|n| !crate::stands(&mut last, n, 3)));
    assert_eq!((0..6).map(|_| crate::stands(&mut last, 49, 3)).collect::<Vec<_>>(), [false, false, true, false, false, false]);
    assert!(!crate::stands(&mut last, 50, 3));
}
