//! What a second look at the team and at work of any kind found.
use crate::{claude::Mode, tests::{Rig, rig}};
use serde_json::{Value, json};
use std::sync::Arc;

/// Work that answers `v`, whatever is asked.
async fn works(v: Value) -> Rig {
    let mut r = rig("work").await;
    let app = Arc::get_mut(&mut r.app).unwrap();
    let old = app.claude.fake.take().unwrap();
    app.claude.fake = Some(Box::new(move |p, mode, cwd| { let was = old(p, mode, cwd); if mode == Mode::Work { v.clone() } else { was } }));
    r
}

#[tokio::test]
async fn work_that_reaches_the_web_gets_only_notes_that_matter() {
    let r = rig("work").await;
    r.toast("Chị Lan", "alo").await;
    r.toast("Minh Tran", "alo").await;
    {
        let db = r.app.db();
        db.add_note("Luôn trả lời ngắn").unwrap();
        db.add_note("Lan thích số liệu").unwrap();
        db.add_note("Tran đang nợ tiền tôi").unwrap();
        db.add_guess("Thích bảng so sánh có link").unwrap();
    }
    r.phone("1", json!({"type":"text","text":"LÀM LUÔN so sánh giá máy in cho Lan Vu"})).await;
    let p = r.last_prompt();
    assert_eq!(r.modes().last(), Some(&Mode::Work));
    assert!(p.contains("Luôn trả lời ngắn") && !p.contains("nợ tiền"), "{p}");
    assert!(p.find("Đoán từ thói quen").unwrap() < p.find("Thích bảng so sánh").unwrap());
}

#[tokio::test]
async fn unfinished_work_sends_nothing() {
    let r = works(json!({"summary":"mới xong nửa đầu","draft":"đây ạ","question":"năm nào?","file":""})).await;
    r.toast("Lan Vu", "alo").await;
    r.phone("1", json!({"type":"text","text":"LÀM LUÔN báo giá cho Lan RỒI GỬI"})).await;
    let t = r.app.db().get(2).unwrap();
    assert_eq!((t.status.as_str(), t.question.as_str()), ("asking", "năm nào?"));
    assert!(r.sent.lock().unwrap().is_empty() && !r.texts().contains("✅ Xong"));
}

#[tokio::test]
async fn a_run_that_only_asks_keeps_the_earlier_result() {
    let r = works(json!({"summary":"","draft":"","question":"năm nào?","file":""})).await;
    r.app.db().set_meta("work:1", "bản cũ").unwrap();
    r.phone("1", json!({"type":"text","text":"LÀM LUÔN đọc C:\\khong-co-dau\\a.csv"})).await;
    assert!(r.task().summary.contains("hoặc đây là thư mục"));
    assert_eq!(r.app.db().meta("work:1").unwrap().unwrap(), "bản cũ");
}

#[tokio::test]
async fn an_empty_answer_is_not_a_result() {
    let r = works(json!({"summary":"","draft":"","question":"","file":""})).await;
    r.phone("1", json!({"type":"text","text":"LÀM LUÔN đọc C:\\khong-co-dau\\a.csv"})).await;
    assert_eq!(r.task().status, "asking");
    assert!(!r.texts().contains("✅ Xong"));
}

#[tokio::test]
async fn many_long_results_still_reach_the_phone() {
    let r = rig("work").await;
    let mut n = 1u64;
    for _ in 0..12 {
        let db = r.app.db();
        let id = db.create(crate::store::OWNER, "bạn").unwrap();
        // Words that hardly get smaller when packed.
        let text: String = (0..12000).map(|_| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); char::from_u32(0x1ea0 + (n >> 40) as u32 % 90).unwrap() }).collect();
        db.save(&crate::store::Task { summary: text, kind: "work".into(), ..db.get(id).unwrap() }).unwrap();
        db.advance(id, db.get(id).unwrap().rev, &["triaging"], "fixed").unwrap();
    }
    r.phone("s", json!({"type":"sync"})).await;
    assert!(!r.texts().contains("quá dài"));
    let got = r.got.lock().unwrap();
    let cards = got.iter().filter(|v| v["type"] == "batch").flat_map(|v| v["items"].as_array().unwrap()).filter(|v| v["type"] == "card").count();
    assert_eq!(cards, 12);
}

#[tokio::test]
async fn a_change_that_is_refused_or_repeated_gets_its_own_answer() {
    let r = rig("fyi").await;
    r.phone("h1", json!({"type":"helper_drop","n":1})).await;
    r.phone("m1", json!({"type":"memory_drop","n":77})).await;
    for id in ["h1", "m1"] {
        assert!(r.got.lock().unwrap().iter().any(|v| v["type"] == "text" && v["re"] == id), "{id}");
    }
    // The phone sends a change again when it never saw the list that came of it.
    for (id, v, list) in [("a", json!({"type":"helper_save","n":0,"name":"Kế toán","job":"x","on":true}), "helpers"), ("b", json!({"type":"memory_save","n":0,"text":"Báo cáo viết ngắn"}), "memory")] {
        r.phone(id, v.clone()).await;
        r.got.lock().unwrap().clear();
        r.phone(id, v).await;
        assert_eq!(r.got.lock().unwrap().iter().filter(|v| v["type"] == list).count(), 1);
    }
    let db = r.app.db();
    assert_eq!((db.helpers().unwrap().len(), db.note_rows().unwrap().len()), (7, 1));
}
