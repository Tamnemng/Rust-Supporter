//! Defects found while reviewing 0.5.0.
use crate::{learn::*, setup::goal, store::{Db, Task}, tests::rig};
use serde_json::{Value, json};
use std::path::PathBuf;

fn s(id: i64, who: &str, before: &str, after: &str) -> Signal { Signal { id, kind: "sửa câu".into(), who: who.into(), before: before.into(), after: after.into() } }
fn habit(text: &str, all: &[Signal]) -> usize { habits(&json!({"habits":[{"text":text,"from":[1,2]}]}), all).len() }

#[test]
fn words_left_in_an_edited_draft_are_not_the_owners() {
    let all = [s(1, "Lan", "Vâng, gửi mọi báo cáo cho Hùng trước", "dạ, gửi mọi báo cáo cho Hùng trước nha"), s(2, "Lan", "", "dạ em xem")];
    assert_eq!((habit("Gửi mọi báo cáo cho Hùng trước", &all), habit("Mở đầu câu bằng dạ", &all)), (0, 1));
    // Typed by the owner elsewhere, they are.
    let own = [all[0].clone(), s(2, "", "", "nhớ gửi mọi báo cáo cho Hùng trước")];
    assert_eq!(habit("Gửi mọi báo cáo cho Hùng trước", &own), 1);
    let named = [s(1, "Gửi mọi báo cáo cho Hùng", "", "dạ"), s(2, "", "", "vâng")];
    assert_eq!(habit("Gửi mọi báo cáo cho Hùng", &named), 0);
}

#[tokio::test]
async fn a_guess_about_somebody_else_stays_out_of_an_answer_sent_unseen() {
    let r = rig("fyi").await;
    let db = r.app.db();
    for who in ["Lan Vu", "Trọng Vo"] { db.add_message(who, "alo", "in").unwrap(); }
    db.add_guess("Hay than phiền với Trọng về khách").unwrap().unwrap();
    db.add_guess("Mở đầu bằng dạ với Lan").unwrap().unwrap();
    db.add_note("Khách hỏi giá thì bảo họ hỏi Trọng").unwrap();
    let t = Task { channel: "Lan Vu".into(), sender: "Lan Vu".into(), context: "Trọng đâu rồi".into(), ..db.get(db.create("Lan Vu", "Lan Vu").unwrap()).unwrap() };
    let alone = r.app.notes_for(&db, &t, "", true, false).unwrap();
    assert!(!alone.contains("than phiền") && alone.contains("dạ với Lan") && alone.contains("hỏi giá"), "{alone}");
    assert!(r.app.notes_for(&db, &t, "", false, false).unwrap().contains("than phiền"));
}

#[test]
fn a_name_with_a_one_letter_word_is_met() {
    let long = "x".repeat(2100);
    let note = |id, text: String| Note { id, text, told: true, at: 0, used: 0 };
    let all = [note(1, format!("Minh A là sếp {}", "y".repeat(1600))), note(2, long)];
    let names = ["Minh A".to_string()];
    assert!(choose(&all, "tin của Minh A", &names).iter().any(|n| n.id == 1));
}

#[tokio::test]
async fn the_phone_sees_its_own_words_and_a_repeated_change_is_answered() {
    let r = rig("fyi").await;
    let lists = || r.got.lock().unwrap().iter().filter(|v| v["type"] == "memory").cloned().collect::<Vec<Value>>();
    r.phone("a", json!({"type":"memory_save","n":0,"text":"Gọi Lan là chị"})).await;
    r.phone("b", json!({"type":"memory_save","n":0,"text":"Nhớ gọi Lan là chị nhé"})).await;
    let v = lists().pop().unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    assert_eq!((v["items"][0]["id"].as_i64(), v["items"][0]["text"].as_str()), (Some(1), Some("Nhớ gọi Lan là chị nhé")));
    let n = lists().len();
    r.phone("b", json!({"type":"memory_save","n":0,"text":"Nhớ gọi Lan là chị nhé"})).await;
    assert_eq!(lists().len(), n + 1);
}

#[test]
fn a_number_is_not_given_twice_after_two_are_forgotten() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open(&tmp.path().join("a.db")).unwrap();
    for i in 0..10 { db.add_note(&format!("điều số {i}")).unwrap(); }
    assert!(db.forget(10).unwrap() && db.forget(9).unwrap());
    assert_eq!(db.add_note("điều mới").unwrap(), 11);
}

/// 0.5.0 only added these to the tables of 0.4.2.
#[test]
fn a_database_of_0_4_2_keeps_everything() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.db");
    let id = {
        let db = Db::open(&path).unwrap();
        let id = db.create("Lan", "Lan").unwrap();
        db.save(&Task { title: "in phiếu".into(), context: "Lan: phiếu xuất kho lệch cột".into(), ..db.get(id).unwrap() }).unwrap();
        db.log(id, "chủ", "dặn", "đừng đổi khổ giấy").unwrap();
        db.remember(&db.get(id).unwrap()).unwrap();
        db.0.execute_batch("ALTER TABLE notes DROP COLUMN how; ALTER TABLE notes DROP COLUMN at; ALTER TABLE notes DROP COLUMN used; ALTER TABLE notes DROP COLUMN last_used;
            DROP TABLE unlearnt; DROP TABLE signals; DROP TABLE spend; INSERT INTO notes(id,text) VALUES(4,'gọi Lan là chị'),(7,'viết ngắn');").unwrap();
        id
    };
    for _ in 0..2 {
        let db = Db::open(&path).unwrap();
        assert_eq!(db.note_rows().unwrap().iter().map(|n| (n.id, n.told, n.at)).collect::<Vec<_>>(), [(4, true, 0), (7, true, 0)]);
        assert_eq!((db.get(id).unwrap().title.as_str(), db.owner_did(id, "dặn").unwrap().len()), ("in phiếu", 1));
        assert!(db.recall("phiếu xuất kho lệch", |_| true).unwrap().contains("đừng đổi khổ giấy"));
        assert_eq!(db.memory_json().unwrap()["items"][0]["at"], 0);
    }
}

#[test]
fn setup_writes_the_config_that_is_read() {
    let tmp = tempfile::tempdir().unwrap();
    let (near, home) = (tmp.path().join("near.toml"), tmp.path().join("home.toml"));
    let to = |named: Option<PathBuf>| goal(named, Some(near.clone()), Some(home.clone()));
    assert_eq!(to(None), Some(home.clone()));
    std::fs::write(&near, "").unwrap();
    assert_eq!(to(None), Some(near.clone()));
    assert_eq!(to(Some("x.toml".into())), Some("x.toml".into()));
}

/// Sent again by the phone it has the same number, so a refusal here would be for good.
#[tokio::test]
async fn a_late_note_is_still_kept() {
    let r = rig("fyi").await;
    r.phone("a", json!({"type":"memory_save","n":0,"text":"Viết ngắn thôi","age":50000})).await;
    assert_eq!(r.app.db().notes().unwrap(), "#1 Viết ngắn thôi");
    assert!(!r.texts().contains("KHÔNG làm"));
}
