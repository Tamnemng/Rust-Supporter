//! What went wrong on 28 December 2026: a result that was forgotten, a private message that went to a group, a promise that
//! was closed away, and passwords that were kept.
use crate::{flow::{for_the_assistant, hide, promises}, tests::answering};
use serde_json::json;
use std::time::Duration;

fn told(r: &crate::tests::Rig, what: &str) -> bool { r.got.lock().unwrap().iter().any(|v| v["text"].as_str().is_some_and(|x| x.contains(what))) }

/// 16:46: the session had found the answer, wrote no message for Slack, and "nhắn a Trọng đi" was read without its report.
#[tokio::test]
async fn the_last_result_is_known_when_the_owner_says_to_send_it() {
    let r = answering(|p| if p.contains("<ket_qua_lan_truoc>\nBUG-026 đã lên staging 15:19") { json!({"kind":"reply","draft":"dạ a test lại BUG-026 giúp e","go":true,"question":""}) } else { json!({}) }).await;
    r.toast("Văn Trọng", "WEB-608 còn bug nha").await;
    r.sql("UPDATE tasks SET status='fixed',kind='session',draft='',report='BUG-026 đã lên staging 15:19' WHERE id=1");
    r.phone("a", json!({"type":"text","task":1,"text":"nhắn a Trọng đi"})).await;
    assert_eq!(*r.sent.lock().unwrap(), [("Văn Trọng".to_string(), "dạ a test lại BUG-026 giúp e".to_string())]);
}

/// 17:33: "nhắn riêng nha", then a tap on "Đồng ý" to a question that named the group as the other way.
#[tokio::test]
async fn private_words_do_not_go_to_a_group_without_a_tap_on_send() {
    let r = answering(|p| if p.contains("<loi_dan_moi_nhat>") { json!({"kind":"reply","draft":"dạ a Quân, e hỏi xíu","go":true,"question":""}) } else { json!({"plan":"nhắn a Quân: dạ a Quân, e hỏi xíu, không thì gửi vào khach-a-dev"}) }).await;
    r.toast_at("khach-a-dev", "Quân: nhờ xem 4 task", "slack://channel?team=T1&id=C1&message=2.1&thread_ts=2.1").await;
    r.phone("a", json!({"type":"text","task":1,"text":"nhắn riêng nha"})).await;
    assert!(r.sent.lock().unwrap().is_empty() && told(&r, "Bạn dặn nhắn riêng"), "{}", r.texts());
    r.sql("UPDATE tasks SET status='asking',kind='question',plan='nhắn khach-a-dev: dạ a Quân, e hỏi xíu' WHERE id=1");
    r.tap("b", "approve", r.task().rev).await;
    assert!(r.sent.lock().unwrap().is_empty());
    // The button names the group, so a tap on it is a choice. So is saying it.
    assert_eq!(r.task().status, "waiting");
    r.tap("c", "send", r.task().rev).await;
    assert_eq!(r.sent.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_owner_may_change_to_the_group_and_private_chats_are_not_held() {
    let ask = |_: &str| json!({"kind":"reply","draft":"dạ a Quân, e hỏi xíu","go":true,"question":""});
    let r = answering(ask).await;
    r.toast_at("khach-a-dev", "Quân: nhờ xem 4 task", "slack://channel?team=T1&id=C1&message=2.1&thread_ts=2.1").await;
    r.phone("a", json!({"type":"text","task":1,"text":"nhắn riêng nha"})).await;
    r.phone("b", json!({"type":"text","task":1,"text":"thôi gửi vào nhóm đi"})).await;
    assert_eq!(r.sent.lock().unwrap().len(), 1);
    let r = answering(ask).await;
    r.toast("Văn Quân", "alo").await;
    r.phone("a", json!({"type":"text","task":1,"text":"nhắn riêng nha"})).await;
    assert_eq!(r.sent.lock().unwrap().len(), 1);
}

/// 17:53: nobody tapped for an hour, and the hour of work ran out at the same moment.
#[test]
fn the_time_of_a_question_that_is_still_open_counts_as_waiting() {
    let mut w = crate::sessions::Waits::default();
    assert_eq!(w.total(), Duration::ZERO);
    w.ask();
    w.ask();
    std::thread::sleep(Duration::from_millis(60));
    let open = w.total();
    assert!(open >= Duration::from_millis(60));
    w.answered();
    std::thread::sleep(Duration::from_millis(30));
    w.answered();
    // Two at once are one wait, and it stops with the last answer.
    let done = w.total();
    assert!(done >= Duration::from_millis(90) && done < Duration::from_millis(1000), "{done:?}");
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(w.total(), done);
}

#[tokio::test]
async fn a_question_that_waits_is_said_again_and_can_still_be_answered() {
    let r = answering(|_| json!({})).await;
    r.toast("Lan Vu", "tạo task").await;
    r.sql("UPDATE tasks SET status='fixing' WHERE id=1");
    let ms = Duration::from_millis;
    let app = r.app.clone();
    let run = tokio::spawn(async move { app.permit(1, "chạy lệnh".into(), [ms(50), ms(60_000), ms(1)]).await.unwrap() });
    r.until(|r| told(r, "Vẫn đang chờ bạn bấm")).await;
    let act = r.app.shown(&r.task())["buttons"][0][0].as_str().unwrap().to_string();
    r.tap("a", &act, 0).await;
    assert_eq!(run.await.unwrap(), Some(true));
    assert_eq!(r.app.permit(1, "chạy lệnh".into(), [ms(1); 3]).await.unwrap(), None);
    assert!(told(&r, "4 tiếng chưa thấy bạn bấm") && r.app.asks.lock().unwrap().is_empty());
}

/// 16:36: "dạ để e xem rồi báo lại c nha", and the task was ended at 16:50.
#[tokio::test]
async fn ending_a_task_names_the_answer_that_is_still_owed() {
    for (after, owed) in [("", true), ("INSERT INTO messages(channel,text,how,at) VALUES('Bích Ngân','xong rồi c','me',unixepoch()+5)", false), ("INSERT INTO messages(channel,text,how,at) VALUES('Lan Vu','xong rồi c','me',unixepoch()+5)", true)] {
        let r = answering(|_| json!({"kind":"question","auto":"dạ để e xem rồi báo lại c nha"})).await;
        r.app.db().set_meta("auto_all", "1").unwrap();
        r.toast("Bích Ngân", "thả giúp 1 file").await;
        assert_eq!(r.sent.lock().unwrap().len(), 1, "{}", r.texts());
        if !after.is_empty() { r.sql(after); }
        r.tap("a", "close", r.task().rev).await;
        assert_eq!((r.task().status.as_str(), told(&r, "còn nợ câu trả lời")), ("closed", owed), "{after}");
    }
}

#[test]
fn promises_are_told_from_answers() {
    for x in ["dạ để e xem rồi báo lại c nha", "dạ để e coi lại r báo chị nha", "dạ để em xem rồi báo lại ạ", "dạ e nhận được r, để e xem lại rồi báo a nha"] { assert!(promises(x), "{x}"); }
    for x in ["dạ e nghe ạ", "dạ hong phiền đâu chị", "dạ ko a, cả 2 đều là site dev nha"] { assert!(!promises(x), "{x}"); }
}

/// 15:19: "phần này kêu bả hỏi a Trung" went to the person it was about.
#[tokio::test]
async fn words_about_the_other_person_are_held_once() {
    let r = answering(|_| json!({})).await;
    r.toast("Thu Mơ", "em lấy được danh sách khum").await;
    let v = json!({"type":"send","chat":"Thu Mơ","text":"phần này kêu bả hỏi a Trung cho clear hơn"});
    r.phone("a", v.clone()).await;
    assert!(r.sent.lock().unwrap().is_empty());
    assert!(r.last()["type"] == "fail" && r.last()["cid"] == "a" && r.last()["error"].as_str().unwrap().contains("dặn trợ lý"));
    r.phone("b", v).await;
    assert_eq!(r.sent.lock().unwrap().len(), 1);
    r.phone("c", json!({"type":"send","chat":"Thu Mơ","text":"dạ chị hỏi a Trung nhe"})).await;
    assert_eq!(r.sent.lock().unwrap().len(), 2);
}

#[test]
fn only_orders_look_like_orders() {
    for x in ["phần này kêu bả hỏi a Trung cho clear hơn", "nhắn ổng mai test", "trả lời bả là chưa có", "rep lại bả đi", "bảo ảnh chờ xíu", "nói với ổng là oke"] { assert!(for_the_assistant(x), "{x}"); }
    for x in ["để e hỏi bả rồi báo", "anh nhắn ổng giúp e", "e nhắn ổng rồi", "dạ chị hỏi a Trung nhe", "gửi ảnh cho e", "em có nói bả rồi", "chị kêu bả giúp e với", "nói chung là oke", "kêu bả giúp e nha chị", "dạ e nói ảnh rồi", "nhắn ảnh qua zalo cũng đc"] { assert!(!for_the_assistant(x), "{x}"); }
}

#[test]
fn only_the_secret_goes() {
    for (x, want) in [
        ("tk abc-sp pass XYZ!@#", "tk abc-sp pass •••"), ("tk abc-qa pass 123", "tk abc-qa pass •••"), ("pass: hunter\nlink đây", "pass: •••\nlink đây"),
        ("mật khẩu là Abc12345 nha", "mật khẩu là ••• nha"), ("Server=db1;User Id=sa;Pwd=x9y;", "Server=db1;User Id=sa;Pwd=•••"), ("db: a\nuser: b\npass Zx9#kkQ", "db: a\nuser: b\npass •••"),
    ] {
        let (now, gone) = hide(x);
        assert_eq!(now, want);
        assert_eq!(gone.len(), 1, "{x}");
    }
    for x in ["Em test pass: 12/12 rồi ạ", "Lỗi do token hết hạn, em sửa rồi", "Màn đổi mật khẩu đã sửa xong", "user id = 5 bị trùng", "guid=5", "test pass hết 100% nha", "WEB-608 token hết hạn", "TC-009 mình chấm lại PASS trên 2 dòng",
        "test pass WEB-608 nha", "chuyển qua\n\n  dòng  mới", "pass link https://a.example/b1", ""] {
        assert_eq!(hide(x), (x.to_string(), vec![]));
    }
}

#[tokio::test]
async fn a_password_is_kept_nowhere_and_old_ones_are_taken_out_once() {
    let r = answering(|_| json!({})).await;
    r.toast("Huy Lý", "pass Qw3rty!99").await;
    let db = r.app.db();
    assert!(!db.get(1).unwrap().context.contains("Qw3rty") && db.get(1).unwrap().context.contains("•••"));
    drop(db);
    assert!(!r.texts().contains("Qw3rty") && !r.last_prompt().contains("Qw3rty"));
    r.sql("INSERT INTO messages(channel,text) VALUES('Huy Lý','tk a pass Old5ecret!')");
    r.sql("UPDATE tasks SET context='tk a pass Old5ecret!, token: string' WHERE id=1");
    r.sql("INSERT INTO log(task,actor,action,detail) VALUES(1,'x','y','dùng Old5ecret! nhé')");
    r.sql("INSERT INTO feed(v) VALUES('{\"text\":\"Old5ecret!\"}')");
    r.sql("INSERT INTO memory(body,task) VALUES('có Old5ecret! đây',1)");
    r.sql("DELETE FROM meta WHERE k='hid'");
    let db = crate::store::Db::open(&r.tmp.path().join("data/t.db")).unwrap();
    for q in ["SELECT group_concat(text) FROM messages", "SELECT group_concat(context) FROM tasks", "SELECT group_concat(detail) FROM log", "SELECT group_concat(v) FROM feed", "SELECT group_concat(body) FROM memory"] {
        let all: String = db.0.query_row(q, [], |x| x.get(0)).unwrap();
        assert!(!all.contains("Old5ecret") && all.contains("•••"), "{q} {all}");
    }
    assert!(db.get(1).unwrap().context.ends_with("token: string"));
}

/// The clean-up of old passwords on a copy of a real database: HIDE_DB=<copy> cargo test cleaning_a_copy -- --ignored --nocapture
#[test]
#[ignore = "needs a copy of a database, which it changes"]
fn cleaning_a_copy() {
    let path = std::env::var("HIDE_DB").unwrap();
    assert!(!path.contains("deskdive-assistant"), "a copy, not the real one");
    let at = std::time::Instant::now();
    let db = crate::store::Db::open(std::path::Path::new(&path)).unwrap();
    println!("cleaned in {:?}", at.elapsed());
    let ok: String = db.0.query_row("PRAGMA integrity_check", [], |x| x.get(0)).unwrap();
    assert_eq!(ok, "ok");
}

/// 29 December, 10:10: SOM-DEV is a group of people, not a channel, and its open thread was not recognised.
#[test]
fn threads_of_channels_and_of_groups_are_recognised() {
    use crate::sender::{is_reply, is_thread};
    assert!(is_thread("Thread in khach-a-dev (channel)", "khach-a-dev") && is_reply("Reply to thread in khach-a-dev", "khach-a-dev"));
    assert!(is_thread("Thread in conversation with SOM-DEV", "SOM-DEV") && is_reply("Reply to thread with SOM-DEV", "SOM-DEV"));
    for x in ["Thread in conversation with SOM-DEV2", "Thread in conversation with SOM", "Thread in SOM-DEV-2 (channel)", "Thread", "Threads"] { assert!(!is_thread(x, "SOM-DEV"), "{x}"); }
    for x in ["Reply to thread with SOM-DEV2", "Reply to thread in khach-a-dev", "Message to SOM-DEV"] { assert!(!is_reply(x, "SOM-DEV"), "{x}"); }
}

/// #198: the sender edited the message after its notification came, so its words were nowhere in the thread.
#[test]
fn an_edited_message_is_known_by_its_time() {
    use crate::sender::{timed, times};
    let link = "slack://channel?team=T1&id=C1&message=1772614399.123456&thread_ts=1772511087.654321";
    let want = times(link);
    assert_eq!(want.len(), 2);
    for i in 0..2 {
        let (first, reply) = (format!("Yesterday{} Open in channel", want[1][i]), format!("Today{} Open in channel", want[0][i].replace(" AM", "\u{202f}AM").replace(" PM", "\u{202f}PM")));
        assert!(timed(&["x", &first, &reply], &want), "{first} {reply}");
        // One of the two alone, or another second, is another thread.
        assert!(!timed(&[&first], &want) && !timed(&[&reply], &want));
        assert!(!timed(&[&first, &reply.replace(":19", ":18")], &want));
    }
    // A link that cannot be read proves nothing.
    for bad in ["", "slack://channel?team=T1&id=C1", "slack://channel?message=x&thread_ts=1772511087.2"] { assert!(!timed(&["Today at 3:53:19 PM. Open in channel"], &times(bad)), "{bad}"); }
}

/// SEE_CHAT, SEE_QUOTE and SEE_LINK name the thread that is open in Slack now.
#[test]
#[ignore = "reads the open Slack window"]
fn the_open_thread_is_seen() {
    crate::sender::sees_thread(&std::env::var("SEE_CHAT").unwrap(), &std::env::var("SEE_QUOTE").unwrap(), &std::env::var("SEE_LINK").unwrap_or_default()).unwrap();
}

/// 10:15: "gửi lại" went out, and #155 was closed with the session that had found the answer.
#[tokio::test]
async fn sending_an_answer_keeps_the_session_of_the_task() {
    let session = "INSERT INTO sessions(sid,real,cwd,name) VALUES('s1','r1','C:/x','x'); INSERT INTO meta(k,v) VALUES('session:1','s1')";
    let reply = |_: &str| json!({"kind":"reply","draft":"dạ rồi a","go":true,"question":""});
    // By words that ask for it, by the button's own words, by the button.
    for how in ["nhắn a ấy đi", "gửi lại", ""] {
        let r = answering(reply).await;
        r.toast("Phi Vo", "xong chưa em").await;
        r.app.db().0.execute_batch(session).unwrap();
        r.sql("UPDATE tasks SET report='đã merge' WHERE id=1");
        if how.is_empty() { r.tap("a", "send", r.task().rev).await } else { r.phone("a", json!({"type":"text","task":1,"text":how})).await }
        let t = r.task();
        assert_eq!((r.sent.lock().unwrap().len(), t.status.as_str(), t.kind.as_str(), t.report.as_str()), (1, "fixed", "session", "đã merge"), "{how}");
        assert_eq!(r.app.db().meta("session:1").unwrap().as_deref(), Some("s1"));
        assert_eq!(r.app.shown(&t)["status"], "fixed");
        // It still ends by itself later, and when the owner says so.
        assert_eq!(r.app.db().answered(0).unwrap().len(), 1);
        r.tap("z", "close", t.rev).await;
        assert_eq!(r.task().status, "closed");
    }
    // Without a session an answer is all there was.
    let r = answering(reply).await;
    r.toast("Phi Vo", "xong chưa em").await;
    r.tap("a", "send", r.task().rev).await;
    assert_eq!(r.task().status, "closed");
}

#[tokio::test]
async fn an_automatic_answer_keeps_the_session_too() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ","auto":"dạ rồi a","question":""})).await;
    r.sql("INSERT INTO meta(k,v) VALUES('session:1','s1')");
    r.app.db().set_meta("auto_all", "1").unwrap();
    r.toast("Phi Vo", "xong chưa em").await;
    let t = r.task();
    assert_eq!((r.sent.lock().unwrap().len(), t.status.as_str(), t.kind.as_str()), (1, "fixed", "session"), "{}", r.texts());
    assert_eq!(r.app.db().answered(0).unwrap().len(), 1);
}

/// "đơn sai trạng thái nhiều lắm" came as #160 had just been approved, and became #171 with the same work.
#[tokio::test]
async fn more_about_work_that_is_being_done_makes_no_second_task() {
    let r = answering(|p| if p.contains("sai trạng thái") { json!({"kind":"fix","repo":"demo","plan":"thêm popup","about":1,"auto":"dạ c gửi e vài mã đơn nha","question":""}) } else { json!({"kind":"question"}) }).await;
    r.app.db().set_meta("auto_all", "1").unwrap();
    r.toast("Hân Lê", "thêm thông báo giúp c").await;
    r.sql("UPDATE tasks SET status='fixing',kind='session',question='' WHERE id=1");
    let before = r.sent.lock().unwrap().len();
    r.toast("Hân Lê", "đơn đang bị sai trạng thái nhiều lắm").await;
    let two = r.app.db().get(2).unwrap();
    assert_eq!((r.task().status.as_str(), two.status.as_str(), two.title.as_str()), ("fixing", "closed", "Nói tiếp việc #1"));
    // She is answered, and the owner hears of it where the work is. The session itself is not told by her.
    assert_eq!(r.sent.lock().unwrap().len(), before + 1);
    assert!(told(&r, "nhắn thêm khi việc này đang làm: \"đơn đang bị sai trạng thái nhiều lắm\""), "{}", r.texts());
    // Work of another chat is another matter.
    r.toast("Lan Vu", "chị cũng bị sai trạng thái").await;
    assert_eq!(r.app.db().get(3).unwrap().status, "waiting");
}

/// The branch "assistant/task-171-3" in a repo that has rules for names of branches.
#[tokio::test]
async fn code_in_a_folder_with_rules_goes_to_a_session_that_follows_them() {
    let mut r = answering(|_| json!({"kind":"fix","repo":"demo","plan":"thêm popup","question":""})).await;
    std::sync::Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(|p| {
        assert!(p.contains("đúng quy tắc của repo") && p.contains("không tạo nhánh hay PR thứ hai") && p.contains("đọc như chính chủ gõ"), "{p}");
        "xong".into()
    });
    std::fs::write(r.tmp.path().join("root/demo/CLAUDE.md"), "Nhánh: <SPRINT>/<KEY>").unwrap();
    r.toast("Hân Lê", "thêm popup giúp c").await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str(), t.plan.as_str()), ("asking", "question", "thêm popup"));
    assert!(t.question.contains("phiên Claude ở demo") && r.app.shown(&t)["buttons"][0][0] == "approve");
    r.tap("a", "approve", t.rev).await;
    r.until(|r| r.task().status == "fixed").await;
    let t = r.task();
    assert_eq!((t.kind.as_str(), t.branch.as_str(), t.committed), ("session", "", false));
}

#[test]
fn a_branch_is_named_after_its_ticket() {
    let t = |title: &str, plan: &str| crate::flow::branch_name(&crate::store::Task { id: 7, title: title.into(), plan: plan.into(), ..Default::default() });
    assert_eq!(t("Hân nhờ sửa KHO-15359", ""), "fix/KHO-15359");
    assert_eq!(t("Trọng báo lỗi", "theo WEB-628, dòng 12-14"), "fix/WEB-628");
    assert_eq!(t("Lan nhờ sửa lỗi in phiếu nhập kho", "đổi TC-1"), "fix/lan-nho-sua-loi-in-phieu");
    assert_eq!(t("", ""), "fix/viec-7");
}

#[tokio::test]
async fn drafts_are_shown_how_the_owner_writes() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ rồi ạ","question":""})).await;
    r.sql("INSERT INTO messages(channel,text,how) VALUES('Thu Mai','dạ câu nãy e rep á chị kkk','me'),('Thu Mai','dạ câu này là AI soạn nha chị','me'),('Vi Lê','cayvl','me'),('Vi Lê','dạ e gửi link https://a.b/c nha','me'),('Vi Lê','phần này kêu bả hỏi a Trung đi','me')");
    r.sql("INSERT INTO log(task,actor,action,detail) VALUES(1,'chủ','duyệt gửi','tới Thu Mai: dạ câu này là AI soạn nha chị')");
    r.toast("Lan Vu", "xong chưa em").await;
    let p = r.last_prompt();
    assert!(p.contains("<mau_cau_cua_chu>\n- dạ câu nãy e rep á chị kkk\n</mau_cau_cua_chu>"), "{p}");
    // In that chat everything typed there is an example, except orders to the assistant.
    assert_eq!(r.app.db().own_words("Vi Lê").unwrap().len(), 3);
}

/// 13:23: "thêm vô trí nhớ" was typed into a task that somebody else's message had begun.
#[tokio::test]
async fn what_the_owner_wants_remembered_is_learnt_in_any_task() {
    let r = answering(|p| if p.contains("<loi_dan_moi_nhat>") { json!({"kind":"fyi","learn":"k đc tạo nhánh bậy","learn_from":"nhớ k đc tạo nhánh bậy"}) } else { json!({"learn":"k đc tạo nhánh bậy","learn_from":"nhớ k đc tạo nhánh bậy"}) }).await;
    r.toast("Lan Vu", "nhớ k đc tạo nhánh bậy").await;
    assert!(r.app.db().note_rows().unwrap().is_empty());
    r.phone("a", json!({"type":"text","task":1,"text":"nhớ k đc tạo nhánh bậy nha"})).await;
    assert_eq!(r.app.db().note_rows().unwrap().len(), 1);
}
