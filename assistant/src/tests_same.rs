//! One conversation is one task: an answer that went out does not make the next message a new subject.
use crate::tests::answering;
use serde_json::json;

fn count(r: &crate::tests::Rig) -> i64 { r.app.db().0.query_row("SELECT count(*) FROM tasks", [], |x| x.get(0)).unwrap() }

fn both(r: &crate::tests::Rig) -> (crate::store::Task, crate::store::Task) {
    let db = r.app.db();
    (db.get(1).unwrap(), db.get(2).unwrap())
}

/// As on 28 December: a question, the answer, one more question, then "please add it".
#[tokio::test]
async fn what_comes_after_an_answer_stays_in_the_same_task() {
    let r = answering(|p| if p.contains("bổ sung giúp anh") { json!({"kind":"fix","repo":"demo","plan":"thêm nút Xóa","question":""}) } else { json!({"kind":"reply","draft":"dạ có rồi","question":""}) }).await;
    r.toast("Phi Vo", "nút chạy ngay là làm gì vậy em?").await;
    r.tap("a", "send", r.task().rev).await;
    assert_eq!(r.task().status, "closed");
    r.toast("Phi Vo", "mà thiếu nút xóa").await;
    assert_eq!((count(&r), r.task().status.as_str()), (1, "waiting"));
    r.tap("b", "send", r.task().rev).await;
    r.toast("Phi Vo", "Em bổ sung giúp anh luôn nha").await;
    assert_eq!((count(&r), r.task().status.as_str(), r.task().kind.as_str()), (1, "waiting", "fix"));
    // Work that waits for a yes is kept apart from small talk, as before, and so is somebody else.
    r.toast("Lan Vu", "chị hỏi xíu").await;
    assert_eq!(count(&r), 2);
}

/// The result of the owner's work was sent to somebody, who now asks about it.
#[tokio::test]
async fn a_question_about_a_result_that_was_sent_goes_to_that_work() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ để e xem","question":""})).await;
    r.toast("Phi Vo", "tách test ra nha").await;
    let done = "UPDATE tasks SET status='fixed',kind='session',draft='',question='',branch='b',worktree='w' WHERE id=1";
    r.sql(done);
    // Nothing was sent yet, so what he says now is not an answer to it.
    r.toast("Phi Vo", "à còn cái này").await;
    assert_eq!((count(&r), r.task().status.as_str()), (2, "fixed"));
    r.sql("UPDATE tasks SET status='closed',updated=0 WHERE id=2");
    r.app.db().log(1, "trợ lý", "gửi Slack", "đã gửi").unwrap();
    r.app.db().log(1, "chủ", "duyệt plan", "cũ").unwrap();
    r.toast("Phi Vo", "nút chạy ngay là làm gì vậy em?").await;
    assert_eq!((count(&r), r.task().status.as_str(), r.task().kind.as_str()), (2, "waiting", "reply"));
    // An old yes and an old copy of the code are not for what comes now.
    let db = r.app.db();
    assert!(!db.approved(1).unwrap() && db.flag("fresh:1").unwrap());
    db.log(1, "chủ", "duyệt plan", "mới").unwrap();
    assert!(db.approved(1).unwrap());
}

#[tokio::test]
async fn unfinished_code_and_what_the_owner_ended_are_left_alone() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ","question":""})).await;
    r.toast("Phi Vo", "một").await;
    r.sql("UPDATE tasks SET status='fixed',kind='fix',committed=1 WHERE id=1");
    r.app.db().log(1, "trợ lý", "gửi Slack", "đã gửi").unwrap();
    r.toast("Phi Vo", "hai").await;
    assert_eq!((count(&r), r.task().status.as_str()), (2, "fixed"));
    r.phone("x", json!({"type":"action","task":2,"rev":r.app.db().get(2).unwrap().rev,"action":"close"})).await;
    r.toast("Phi Vo", "ba").await;
    assert_eq!((count(&r), r.app.db().get(2).unwrap().status), (3, "closed".to_string()));
    // Six hours later it is a new subject.
    r.sql("UPDATE tasks SET status='closed',updated=unixepoch()-21700 WHERE id=3");
    r.toast("Phi Vo", "bốn").await;
    assert_eq!(count(&r), 4);
}

/// In a channel only the same thread counts.
#[tokio::test]
async fn threads_of_a_channel_stay_apart() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ","question":""})).await;
    let at = |n: &str| format!("slack://channel?team=T1&id=C1&message=2.{n}&thread_ts=1.{n}");
    r.toast_at("sid-ask", "Hương: hỏi", &at("1")).await;
    r.sql("UPDATE tasks SET status='closed' WHERE id=1");
    r.toast_at("sid-ask", "Hương: hỏi tiếp", &at("1")).await;
    assert_eq!(count(&r), 1);
    r.toast_at("sid-ask", "Ny: chuyện khác", &at("2")).await;
    assert_eq!(count(&r), 2);
}

/// Shut down before it was read: the message is still looked at after a restart.
#[tokio::test]
async fn a_reopened_task_survives_a_restart() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ","question":""})).await;
    r.toast("Phi Vo", "một").await;
    r.tap("a", "send", r.task().rev).await;
    r.app.hear("Phi Vo".into(), "hai".into(), String::new()).await.unwrap();
    assert_eq!(r.task().status, "triaging");
    assert_eq!(r.app.recover_now().await.unwrap(), [1]);
}

/// Code that is on the server and was reported: more about it is the same task, on a new branch.
#[tokio::test]
async fn more_about_code_that_was_pushed_starts_from_a_new_copy() {
    let r = crate::tests::rig("fix").await;
    r.toast("Phi Vo", "hàm add bị sai SỬA NHÁNH").await;
    r.tap("a", "approve", r.task().rev).await;
    let old = r.task();
    assert!(old.committed && old.status == "fixed");
    r.tap("b", "push", old.rev).await;
    r.tap("c", "send", r.task().rev).await;
    assert!(r.task().pushed && r.task().draft.is_empty(), "{:?}", r.task().status);
    r.toast("Phi Vo", "thêm giúp anh nữa nha").await;
    assert_eq!((count(&r), r.task().status.as_str(), r.task().kind.as_str()), (1, "waiting", "fix"));
    r.tap("d", "approve", r.task().rev).await;
    let new = r.task();
    assert!(new.committed && !new.pushed && new.branch != old.branch && new.status == "fixed", "{} {}", new.status, new.question);
    // The session's own worktree of the first branch is the repo's to keep, and that branch is on the server.
    assert!(std::path::Path::new(&old.worktree).exists() && r.branches().contains(&old.branch));
}

/// The time only makes a guess. Claude reads both, and says "chuyện khác" here for whatever is about leave.
async fn telling() -> crate::tests::Rig {
    answering(|p| {
        let new = p.contains("<tin_moi>\n") && p.split("<tin_moi>\n").nth(1).unwrap().split("</tin_moi>").next().unwrap().contains("nghỉ phép");
        json!({"kind":"reply","title":if new { "xin nghỉ" } else { "nút xóa" },"draft":if new { "dạ nghỉ" } else { "dạ xóa" },"question":"","new_topic":new})
    }).await
}

#[tokio::test]
async fn hours_later_the_same_subject_is_the_same_task() {
    let r = telling().await;
    r.toast("Phi Vo", "thiếu nút xóa").await;
    r.sql("UPDATE tasks SET updated=unixepoch()-5*3600");
    r.toast("Phi Vo", "nút xóa sao rồi em").await;
    assert_eq!((count(&r), r.task().status.as_str()), (1, "waiting"));
    assert!(!r.app.db().on("was:1").unwrap());
    r.tap("a", "send", r.task().rev).await;
    r.sql("UPDATE tasks SET updated=unixepoch()-5*3600");
    r.toast("Phi Vo", "à nút xóa cho cả kênh API nha").await;
    assert_eq!((count(&r), r.task().status.as_str()), (1, "waiting"));
}

/// Minutes later, but about something else: the old card is as it was, with its answer and its buttons.
#[tokio::test]
async fn another_subject_gets_a_task_of_its_own() {
    let r = telling().await;
    r.toast("Phi Vo", "thiếu nút xóa").await;
    r.sql("UPDATE tasks SET updated=unixepoch()-600");
    let updated = |id: i64| r.app.db().0.query_row("SELECT updated FROM tasks WHERE id=?", [id], |x| x.get::<_, i64>(0)).unwrap();
    let was = r.app.db().get(1).unwrap();
    let (at, runs) = (updated(1), r.runs.lock().unwrap().len());
    r.toast("Phi Vo", "mai em nghỉ phép hả").await;
    let (old, new) = both(&r);
    assert_eq!((old.status.as_str(), old.kind.as_str(), &old.draft, &old.context, updated(1)), ("waiting", "reply", &was.draft, &was.context, at));
    assert_eq!((new.status.as_str(), new.draft.as_str(), count(&r)), ("waiting", "dạ nghỉ", 2));
    // Read once, not twice.
    assert_eq!(r.runs.lock().unwrap().len(), runs + 1);
    assert_eq!(r.app.recover_now().await.unwrap(), Vec::<i64>::new());
    // Both can still be answered.
    r.phone("x", json!({"type":"action","task":1,"rev":old.rev,"action":"send"})).await;
    r.phone("y", json!({"type":"action","task":2,"rev":new.rev,"action":"send"})).await;
    let (a, b) = both(&r);
    assert_eq!((a.status.as_str(), b.status.as_str()), ("closed", "closed"));
}

/// Finished work that a message was wrongly put with keeps its report, its copy of the code and what was approved.
#[tokio::test]
async fn finished_work_is_put_back_as_it_was() {
    let r = telling().await;
    r.toast("Phi Vo", "tách test").await;
    r.sql("UPDATE tasks SET status='fixed',kind='session',draft='',report='xong',branch='b',worktree='w'");
    r.app.db().log(1, "chủ", "duyệt plan", "cũ").unwrap();
    r.app.db().log(1, "trợ lý", "gửi Slack", "đã gửi").unwrap();
    r.toast("Phi Vo", "mai em nghỉ phép hả").await;
    let old = r.app.db().get(1).unwrap();
    assert_eq!((old.status.as_str(), old.kind.as_str(), old.report.as_str(), old.worktree.as_str()), ("fixed", "session", "xong", "w"));
    assert!(r.app.db().approved(1).unwrap());
    assert!(!r.app.db().flag("fresh:1").unwrap());
    assert_eq!((count(&r), r.app.db().get(2).unwrap().draft), (2, "dạ nghỉ".into()));
}

/// Claude cannot be reached: the answer that was ready is not replaced by the error.
#[tokio::test]
async fn an_error_does_not_take_the_old_card_along() {
    let r = answering(|p| if p.contains("lỗi nha") { json!({"fail":"hỏng"}) } else { json!({"kind":"reply","draft":"dạ xóa","question":""}) }).await;
    r.toast("Phi Vo", "thiếu nút xóa").await;
    r.toast("Phi Vo", "lỗi nha").await;
    let (old, new) = both(&r);
    assert_eq!((old.status.as_str(), old.draft.as_str(), new.status.as_str()), ("waiting", "dạ xóa", "asking"));
    // More of the same trouble stays on that one card.
    r.toast("Phi Vo", "lỗi nha 2").await;
    assert_eq!(count(&r), 2);
}

/// Two finished subjects in one chat: the message goes to the one it is about, not to the latest.
#[tokio::test]
async fn a_message_finds_the_older_of_two_subjects() {
    let r = answering(|p| {
        let new = p.split("<tin_moi>\n").nth(1).map_or("", |x| x.split("</tin_moi>").next().unwrap()).to_string();
        let (leave, back) = (new.contains("nghỉ phép"), new.contains("quay lại nút xóa"));
        json!({"kind":"reply","title":if leave { "xin nghỉ" } else { "nút xóa" },"draft":"dạ","question":"","new_topic":leave || back,"about":if back { 1 } else { 0 }})
    }).await;
    r.toast("Phi Vo", "thiếu nút xóa").await;
    r.tap("a", "send", r.task().rev).await;
    r.toast("Phi Vo", "mai em nghỉ phép hả").await;
    let two = r.app.db().get(2).unwrap();
    r.phone("y", json!({"type":"action","task":2,"rev":two.rev,"action":"send"})).await;
    r.sql("UPDATE tasks SET updated=updated-60 WHERE id=1");
    r.toast("Phi Vo", "quay lại nút xóa nha").await;
    let db = r.app.db();
    assert_eq!((db.get(1).unwrap().status, db.get(2).unwrap().status, db.get(2).unwrap().title), ("waiting".into(), "closed".into(), "xin nghỉ".into()));
    assert!(db.get(1).unwrap().context.contains("quay lại"));
}

/// The rules hold nothing of the message, or Claude could not keep them from one run to the next.
#[tokio::test]
async fn the_rules_are_the_same_for_every_message() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ","question":""})).await;
    r.toast("Phi Vo", "một").await;
    r.toast("Lan Vu", "hai").await;
    let runs = r.runs.lock().unwrap();
    let parts: Vec<_> = runs.iter().map(|x| x.1.split_once(crate::claude::RULES_END).unwrap()).collect();
    assert!(parts.len() == 2 && parts[0].0 == parts[1].0);
    // Windows takes no more than 32767 characters in one command.
    assert!(parts[0].0.contains("Chọn kind") && parts[0].0.encode_utf16().count() < 16000);
    assert!(parts[0].1.contains("Người gửi: Phi Vo") && !parts[0].0.contains("Phi Vo"));
}

#[tokio::test]
async fn two_tasks_of_one_chat_can_be_made_one() {
    let r = answering(|_| json!({"kind":"reply","draft":"dạ xong","question":""})).await;
    r.toast("Phi Vo", "tách test").await;
    r.sql("UPDATE tasks SET status='fixed',kind='session',title='tách test',draft='' WHERE id=1");
    r.app.db().set_meta("session:1", "S").unwrap();
    r.toast("Phi Vo", "thêm nút xóa").await;
    assert!(r.app.join(2, 1).await.is_err(), "an answer that waits is not lost");
    r.app.join(1, 2).await.unwrap();
    let (a, b) = both(&r);
    assert_eq!((a.status.as_str(), b.status.as_str(), b.draft.as_str()), ("closed", "waiting", "dạ xong"));
    assert!(b.context.contains("tách test") && b.summary.contains("#1"));
    assert!(r.app.db().meta("session:2").unwrap().as_deref() == Some("S"));
    assert!(r.app.join(1, 2).await.is_err());
}

/// Questions about code are answered from the code also where the rest waits for the owner. Everything else still waits.
#[tokio::test]
async fn only_a_question_about_code_is_answered_where_answering_is_off() {
    let mut r = crate::tests::rig("reply").await;
    let ask = |r: &crate::tests::Rig| r.sent.lock().unwrap().clone();
    r.toast("Lan Vu", "alo").await;
    r.phone("1", json!({"type":"auto","chat":"Lan Vu","on":false})).await;
    r.toast("Ny Le", "HỎI CODE add làm gì").await;
    assert!(ask(&r).is_empty(), "off unless the config says so");
    std::sync::Arc::get_mut(&mut r.app).unwrap().cfg.answer_questions = true;
    r.sql("UPDATE tasks SET status='closed',updated=0");
    r.toast("Lan Vu", "đi ăn không").await;
    assert!(ask(&r).is_empty());
    r.sql("UPDATE tasks SET status='closed',updated=0");
    r.toast("Lan Vu", "HỎI CODE add làm gì").await;
    // The answer only, without "dạ để em xem" before it.
    assert_eq!(ask(&r), [("Lan Vu".to_string(), "add cộng hai số ạ".to_string())]);
    assert!(!r.app.db().open_tasks().unwrap().iter().any(|t| t.channel == "Lan Vu"));
    r.toast_at("du-an", "[A] Ny Le: HỎI CODE @T", "slack://channel?team=T1&id=C1&message=9.5&thread_ts=9.5").await;
    assert_eq!(ask(&r).len(), 1, "a channel is not a private chat");
    r.toast("Lan Vu", "HỎI CODE CẦN DB").await;
    assert_eq!(ask(&r).len(), 1, "what the code does not say comes to the owner");
}

/// As on 28 December: the owner asked something, and got only a question back.
#[tokio::test]
async fn what_a_session_found_out_comes_before_its_question() {
    let r = crate::tests::rig("session").await;
    r.phone("1", json!({"type":"text","text":"nhờ claude xem KẸT, LÀM LUÔN"})).await;
    let said = r.got.lock().unwrap().iter().filter(|v| v["type"] == "text").cloned().next_back().unwrap();
    assert_eq!((said["text"].as_str(), said["mine"].as_bool()), (Some("dở\n\n❓ nhánh nào?"), Some(true)));
}

/// A message in the channel itself: Slack links it as the first of a thread of its own.
fn top(n: u32) -> String { format!("slack://channel?team=T1&id=C1&message=5.{n}&thread_ts=5.{n}") }

/// Says "about 1" for whatever is about the list of errors once #1 is listed, and answers like Claude did.
async fn listed() -> crate::tests::Rig {
    answering(|p| {
        let said = p.rsplit_once("<hoi_thoai>\n").unwrap().1;
        let one = p.contains("<viec_dang_mo>\n#1 ") && p.contains("tin: ");
        let kind = if said.contains("nghỉ phép") || said.contains("trưa nay") || said.contains("file") { "question" } else { "fyi" };
        json!({"kind":kind,"title":"tong-hop","question":if kind == "fyi" { "" } else { "đọc giúp nhé?" },"about":if one && !said.contains("trưa nay") { 1 } else { 0 }})
    }).await
}

/// As on 28 December: a file, then "đánh dấu từ 1 => 15" a minute later, and the channel had two tasks.
#[tokio::test]
async fn messages_of_a_channel_about_one_thing_are_one_task() {
    let r = listed().await;
    r.toast_at("nhom-dev", "[DEV] Khang Lý: file tong-hop.md", &top(1)).await;
    r.toast_at("nhom-dev", "[DEV] Khang Lý: file đánh dấu từ 1 => 15", &top(2)).await;
    let (a, b) = both(&r);
    assert_eq!((a.status.as_str(), b.status.as_str(), count(&r)), ("asking", "closed", 2));
    assert!(a.context.contains("tong-hop.md") && a.context.contains("1 => 15"));
    assert!(a.link == top(1), "work stays with whoever asked");
    // News only is kept there too, without reading it all again.
    let runs = r.runs.lock().unwrap().len();
    r.toast_at("nhom-dev", "[A] Tuấn: ok em", &top(3)).await;
    assert_eq!((r.runs.lock().unwrap().len(), r.task().status.as_str()), (runs + 1, "asking"));
    assert!(r.task().context.contains("ok em") && r.app.db().get(3).unwrap().status == "closed");
    // An answer below the second message is still the same task.
    r.toast_at("nhom-dev", "[A] Tuấn: file này đủ chưa", "slack://channel?team=T1&id=C1&message=6.1&thread_ts=5.2").await;
    assert_eq!((count(&r), r.task().status.as_str()), (3, "asking"));
    assert!(r.task().context.contains("đủ chưa") && r.task().context.contains("tong-hop.md"));
    // Something else is not.
    r.toast_at("nhom-dev", "[A] Tuấn: trưa nay ăn gì", &top(4)).await;
    let new = r.app.db().get(4).unwrap();
    assert_eq!((count(&r), new.status.as_str()), (4, "asking"));
    assert!(!r.task().context.contains("trưa nay") && !new.context.contains("tong-hop"));
}

/// Both came within the same second, so the second must wait until the first was understood.
#[tokio::test]
async fn two_messages_at_once_are_one_task() {
    let r = listed().await;
    let one = r.app.hear("nhom-dev".into(), "[A] Hồ: file tong-hop.md".into(), top(1)).await.unwrap().unwrap();
    let two = r.app.hear("nhom-dev".into(), "[A] Hồ: file có 15 lỗi".into(), top(2)).await.unwrap().unwrap();
    let (a, b) = tokio::join!(r.app.consider(two), r.app.consider(one));
    a.and(b).unwrap();
    let (a, b) = both(&r);
    assert_eq!((a.status.as_str(), b.status.as_str()), ("asking", "closed"));
    assert!(a.context.contains("15 lỗi"));
}

/// A thread that is answered by itself, and an answer inside another thread, are not mixed with the channel.
#[tokio::test]
async fn threads_that_answer_by_themselves_are_left_out() {
    let r = listed().await;
    r.toast_at("nhom-dev", "[A] Hồ: file tong-hop.md", &top(1)).await;
    r.toast_at("nhom-dev", "[A] Lan: file khác", "slack://channel?team=T1&id=C1&message=7.2&thread_ts=7.1").await;
    assert_eq!(both(&r).1.status, "asking");
    assert!(r.app.db().set_thread_auto("C1:5.1", true).unwrap());
    r.toast_at("nhom-dev", "[A] Hồ: file có 15 lỗi", &top(3)).await;
    assert_eq!(r.app.db().get(3).unwrap().status, "asking");
    assert!(r.app.join(3, 1).await.is_err());
}

/// A reply to a message put with the task moves the answer there, and moves it back when it was about something else.
#[tokio::test]
async fn a_wrong_guess_leaves_the_place_of_the_answer_alone() {
    let r = answering(|p| {
        let new = p.split("<tin_moi>\n").nth(1).is_some_and(|x| x.split("</tin_moi>").next().unwrap().contains("nghỉ phép"));
        json!({"kind":"question","title":"việc","question":"?","new_topic":new,"about":if p.contains("tin: ") { 1 } else { 0 }})
    }).await;
    r.toast_at("nhom-dev", "[A] Hồ: file tong-hop.md", &top(1)).await;
    r.toast_at("nhom-dev", "[A] Hồ: file có 15 lỗi", &top(2)).await;
    r.toast_at("nhom-dev", "[A] Lan: mai nghỉ phép", "slack://channel?team=T1&id=C1&message=8.1&thread_ts=5.2").await;
    let new = r.app.db().get(3).unwrap();
    assert_eq!((r.task().link, r.task().status.as_str()), (top(1), "asking"));
    assert!(new.context.contains("nghỉ phép") && new.link.contains("thread_ts=5.2") && !r.task().context.contains("nghỉ phép"));
}

#[tokio::test]
async fn two_tasks_of_a_channel_can_be_made_one() {
    let r = answering(|_| json!({"kind":"question","title":"x","question":"?"})).await;
    r.toast_at("nhom-dev", "[A] Hồ: file tong-hop.md", &top(1)).await;
    r.toast_at("nhom-dev", "[A] Hồ: 1 => 15", &top(2)).await;
    r.app.join(2, 1).await.unwrap();
    let (a, b) = both(&r);
    assert_eq!((a.status.as_str(), b.status.as_str()), ("asking", "closed"));
    assert!(a.context.contains("1 => 15"));
}

/// As on 28 December: Anh Tuấn wrote ten short lines, and one question showed as a task and three sessions.
#[tokio::test]
async fn one_question_is_one_task_and_one_session() {
    let r = crate::tests::rig("reply").await;
    r.toast("Lan Vu", "alo").await;
    r.phone("1", json!({"type":"auto","chat":"Lan Vu","on":true})).await;
    let app = r.app.clone();
    let first = tokio::spawn(async move { app.on_toast("Lan Vu".into(), "HỎI CODE curl CHỜ THÊM".into(), String::new()).await });
    r.until(|r| !r.app.sessions.running.lock().unwrap().is_empty()).await;
    let app = r.app.clone();
    let second = tokio::spawn(async move { app.on_toast("Lan Vu".into(), "HỎI CODE luồng 4h á".into(), String::new()).await });
    first.await.unwrap().unwrap();
    r.until(|r| !r.app.sessions.running.lock().unwrap().is_empty()).await;
    let key = r.app.sessions.running.lock().unwrap().keys().next().unwrap().clone();
    assert!(r.app.sessions.more(&key, "<can_tra_loi>"));
    second.await.unwrap().unwrap();
    assert_eq!(r.app.db().sessions().unwrap().len(), 1);
    assert_eq!(r.app.sessions_json().await.unwrap()["items"], json!([]));
    // What the owner opens is listed, and work for a task is not.
    r.phone("3", json!({"type":"new_session","sid":"mine","cwd":"demo","text":"x"})).await;
    let r2 = crate::tests::rig("session").await;
    r2.toast("Lan Vu", "nhờ xíu").await;
    r2.phone("4", json!({"type":"text","task":1,"text":"nhờ claude tạo PR, LÀM LUÔN"})).await;
    let listed = r2.app.sessions_json().await.unwrap()["items"].clone();
    assert_eq!((r2.app.db().sessions().unwrap().len(), listed), (1, json!([])));
    let all = r.app.sessions_json().await.unwrap()["items"].clone();
    assert!(all.as_array().unwrap().len() == 1 && all[0]["sid"] == "mine");
}
