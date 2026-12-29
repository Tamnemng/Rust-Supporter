//! What the owner types in the assistant's own chat goes on with the task it is about, instead of making one more.
use crate::{store::OWNER, tests::{Rig, answering}};
use serde_json::json;

fn count(r: &Rig) -> i64 { r.app.db().open_tasks().unwrap().len() as i64 }

/// As Claude does: more about Trân is about the first task, whatever it is asked in.
async fn chat() -> Rig {
    answering(|p| {
        let new = p.split("<hoi_thoai>\n").nth(1).unwrap_or("");
        json!({"kind":"question","title":if new.contains("Trân") { "Xem chị Trân trả lời chưa" } else { "Việc khác" },"question":"làm nhé?",
            "learn":if new.contains("nhớ") { "x" } else { "" },"about":if new.contains("rồi xử lí") { 1 } else { 0 }})
    }).await
}

#[tokio::test]
async fn more_about_the_same_thing_goes_to_the_task_that_is_there() {
    let r = chat().await;
    r.phone("a", json!({"type":"text","text":"xem chị Trân trả lời chưa"})).await;
    r.phone("b", json!({"type":"text","text":"xem chị Trân trả lời chưa rồi xử lí"})).await;
    assert_eq!((count(&r), r.task().status.as_str()), (1, "asking"));
    let db = r.app.db();
    assert_eq!(db.owner_did(1, "dặn").unwrap(), ["xem chị Trân trả lời chưa rồi xử lí"]);
    let two = db.get(2).unwrap();
    assert_eq!((two.status.as_str(), two.title.as_str()), ("closed", "Nhắn tiếp việc #1"));
    drop(db);
    assert!(r.texts().contains("nói tiếp việc #1"));
    // The first reading saw the older task, the second one the owner's new words in it.
    let runs = r.runs.lock().unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[1].1.contains("#1 Xem chị Trân trả lời chưa (asking)") && runs[1].1.contains("đang chờ chủ: làm nhé?"));
    assert!(runs[2].1.contains("<loi_dan_moi_nhat>\nxem chị Trân trả lời chưa rồi xử lí"));
}

#[tokio::test]
async fn something_else_is_a_task_of_its_own() {
    let r = chat().await;
    r.phone("a", json!({"type":"text","text":"xem chị Trân trả lời chưa"})).await;
    r.phone("b", json!({"type":"text","text":"đặt vé đi"})).await;
    assert_eq!(count(&r), 2);
}

/// Only the owner's own open tasks count: not what others asked, not what is over, not a number that is made up.
#[tokio::test]
async fn words_never_go_to_a_task_of_somebody_else_or_one_that_is_over() {
    let r = chat().await;
    r.toast("Lan Vu", "chị Trân hỏi").await;
    r.phone("b", json!({"type":"text","text":"rồi xử lí"})).await;
    assert!(r.app.db().owner_did(1, "dặn").unwrap().is_empty());
    assert_eq!(count(&r), 2);
    let r = chat().await;
    r.phone("a", json!({"type":"text","text":"xem chị Trân trả lời chưa"})).await;
    r.sql("UPDATE tasks SET status='closed' WHERE id=1");
    r.phone("b", json!({"type":"text","text":"rồi xử lí"})).await;
    assert_eq!((r.task().status.as_str(), count(&r)), ("closed", 1));
}

/// Words that agree are read by Claude with the task. They do not press its button.
#[tokio::test]
async fn a_yes_in_the_chat_does_not_press_a_button() {
    let r = answering(|p| json!({"kind":"fix","repo":"demo","plan":"sửa","question":"","about":if p.contains("<hoi_thoai>\nlàm đi") { 1 } else { 0 },"go":false})).await;
    r.phone("a", json!({"type":"text","text":"sửa hàm add, xem trước đã"})).await;
    assert_eq!(r.task().status, "waiting");
    r.phone("b", json!({"type":"text","text":"làm đi"})).await;
    assert_eq!((count(&r), r.task().status.as_str()), (1, "waiting"));
    assert_eq!(r.app.db().owner_did(1, "dặn").unwrap(), ["làm đi"]);
}

/// Two messages read at the same time cannot each be put with the other.
#[tokio::test]
async fn only_an_earlier_task_can_take_the_words() {
    let r = answering(|_| json!({"kind":"question","about":2})).await;
    r.phone("a", json!({"type":"text","text":"một"})).await;
    r.phone("b", json!({"type":"text","text":"hai"})).await;
    assert_eq!(count(&r), 2);
}

#[tokio::test]
async fn two_tasks_the_owner_gave_can_be_made_one() {
    let r = chat().await;
    r.phone("a", json!({"type":"text","text":"xem chị Trân trả lời chưa\nb trước a"})).await;
    r.phone("b", json!({"type":"text","text":"xem chị Duyên nữa"})).await;
    r.app.join(1, 2).await.unwrap();
    let db = r.app.db();
    let (a, b) = (db.get(1).unwrap(), db.get(2).unwrap());
    assert_eq!((a.status.as_str(), b.status.as_str(), b.channel.as_str()), ("closed", "asking", OWNER));
    assert_eq!(b.context, "xem chị Trân trả lời chưa\nb trước a\nxem chị Duyên nữa");
}

/// The phone learns of a newer app and fetches it from here.
#[tokio::test]
async fn the_newest_app_is_offered_to_the_phone() {
    let r = chat().await;
    assert!(r.app.apk().is_none());
    let dir = r.app.data.join("app");
    std::fs::create_dir_all(&dir).unwrap();
    for (n, x) in [("DeskDive-0.9.0.apk", "old"), ("DeskDive-0.10.0.apk", "new"), ("DeskDive-1.0.apk", "?"), ("DeskDive-2.0.0.apk.part", "?"), ("khác.apk", "?")] {
        std::fs::write(dir.join(n), x).unwrap();
    }
    let (what, file) = r.app.apk().unwrap();
    assert_eq!((what["version"].as_str(), what["size"].as_u64(), &file[..]), (Some("0.10.0"), Some(3), &b"new"[..]));
    assert_eq!(what["sum"], "11507a0e2f5e69d5dfa40a62a1bd7b6ee57e6bcd85c67c9b8431b36fff21c437");
    r.phone("p", json!({"type":"ping","app":"0.9.0"})).await;
    assert_eq!(r.last()["apk"], what);

    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let a = r.app.clone();
    tokio::spawn(async move { crate::home::serve(a, &l, std::sync::Arc::new(|_| ())).await });
    let got = reqwest::get(format!("{base}/{}/app", r.app.phone.key.topic("home"))).await.unwrap();
    assert_eq!((got.status().as_u16(), &got.bytes().await.unwrap()[..]), (200, &b"new"[..]));
    assert_eq!(reqwest::get(format!("{base}/{}/app", r.app.phone.key.topic("web"))).await.unwrap().status(), 404);
}
