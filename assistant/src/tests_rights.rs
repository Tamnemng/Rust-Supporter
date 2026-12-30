//! What the assistant does by itself, and for whom: repositories, people, the owner's own ways, the screen.
use crate::{
    claude::Mode,
    config::Repo,
    rights::{Person, missing, needed, paths},
    sessions::Permit,
    store::{Db, Task},
    tests::{Rig, answering, rig},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};

/// The newest card of a task as the phone got it.
fn card(r: &Rig, task: i64) -> Value {
    r.got.lock().unwrap().iter().rev().find(|v| v["type"] == "card" && v["task"] == task).cloned().unwrap_or_default()
}

fn has(card: &Value, button: &str) -> bool {
    card["buttons"].as_array().is_some_and(|b| b.iter().any(|x| x[0] == button))
}

/// The order that saves somebody with these switches on.
fn person(name: &str, on: &[&str]) -> Value {
    let mut v = json!({"type":"person_save","name":name,"how":"đồng nghiệp","call_me":"em","call_them":"chị","about":"","repos":[]});
    for s in ["talk", "code", "data", "bug", "work", "full"] {
        v[s] = json!(on.contains(&s));
    }
    v
}

fn pr(_: &str) -> String {
    "Đã sửa a.ts. <pr>https://x/pull-requests/9</pr> <tra_loi_slack>dạ e làm xong r, chờ duyệt ạ</tra_loi_slack>".into()
}

/// Rights as they are for real: nobody counts as known without an entry. Sessions end in a pull request.
async fn people(v: fn(&str) -> Value) -> Rig {
    let mut r = answering(v).await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(pr);
    r.app.db().set_meta("everyone", "0").unwrap();
    r
}

fn fix(_: &str) -> Value {
    json!({"kind":"fix","repo":"demo","title":"Lan nhờ sửa KHO-1","plan":"sửa a.ts","question":""})
}

/// A report about work number 1, named only when that work is in the list of what the person shares.
fn shared_bug(p: &str) -> Value {
    let about = if p.contains("<viec_chung>\n- việc số 1:") { 1 } else { 0 };
    json!({"kind":"fix","repo":"demo","title":"Lan báo lỗi KHO-1","plan":"sửa a.ts","question":"","about":about})
}

/// Lan's own work, finished hours ago.
async fn finished_work(r: &Rig) {
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    r.sql("UPDATE tasks SET status='closed', updated=updated-30000, title='Lan nhờ sửa KHO-1', branch='fix/KHO-1'");
}

#[test]
fn what_a_message_needs_and_what_is_missing() {
    assert_eq!(needed("fix", false, true, false), Some("work"));
    assert_eq!(needed("session", false, false, true), Some("bug"));
    assert_eq!(needed("reply", true, true, true), Some("talk"));
    assert_eq!(needed("reply", true, false, false), Some("code"));
    assert_eq!(needed("question", false, true, false), None);
    let p = Person { name: "Lan".into(), talk: true, bug: true, repos: vec!["kho".into()], ..Default::default() };
    assert_eq!(missing(&p, "work", "kho", false, ""), Some("work".into()));
    assert_eq!(missing(&p, "work", "kho", false, "code\nwork"), None);
    // Shared work goes wherever that work is.
    assert_eq!(missing(&p, "bug", "demo", true, ""), None);
    assert_eq!(missing(&p, "code", "demo", false, "code"), Some("repo:demo".into()));
    assert_eq!(missing(&Person { talk: false, ..p.clone() }, "bug", "kho", true, ""), Some("talk".into()));
    assert_eq!(missing(&Person { full: true, ..p }, "work", "kho", false, ""), None);
    assert_eq!(paths("cd /c/kho && git -C D:\\a status; type \"C:/x/y.txt\""), [PathBuf::from("c:/kho"), PathBuf::from("D:\\a"), PathBuf::from("C:/x/y.txt")]);
}

#[test]
fn the_first_start_fills_the_tables() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("a.db");
    {
        let db = Db::open(&path).unwrap();
        for (chat, text) in [("Lan Vu", "sửa giúp chị"), ("Ny Vo", "chào em"), ("Mơ Lê", "hi"), ("dev-team", "Hùng: deploy chưa")] {
            db.add_message(chat, text, "in").unwrap();
        }
        db.set_auto("Ny Vo", true).unwrap();
        db.set_meta("fullchat:Mơ Lê", "1").unwrap();
        let id = db.create("Lan Vu", "Lan Vu").unwrap();
        db.save(&Task { repo: "demo".into(), ..db.get(id).unwrap() }).unwrap();
        // As it was before there were rights.
        db.0.execute_batch("DROP TABLE repos; DROP TABLE people; DROP TABLE lore; DELETE FROM meta WHERE k IN ('rights','screen')").unwrap();
    }
    let db = Db::open(&path).unwrap();
    let p = |n: &str| db.person(n).unwrap().unwrap();
    let lan = p("Lan Vu");
    assert_eq!((lan.talk, lan.code, lan.data, lan.bug, lan.work, lan.full, lan.new), (false, false, false, true, false, false, false));
    assert!(p("Ny Vo").talk && p("Ny Vo").code && !p("Ny Vo").work);
    assert!(p("Mơ Lê").full && p("Mơ Lê").work);
    assert!(db.person("dev-team").unwrap().is_none());
    assert!(db.screen().unwrap());
    assert_eq!(db.lore_rows().unwrap().iter().map(|l| (l.title.as_str(), l.kind.as_str())).collect::<Vec<_>>(), [("Giọng cơ bản", "talk")]);
    // Used by an earlier task and still there: on. Found later: off.
    let found = |n: &str| Repo { name: n.into(), path: tmp.path().into() };
    db.settle(&[found("demo"), found("khac")]).unwrap();
    assert_eq!(db.repo_rows().unwrap().iter().map(|(r, on)| (r.name.as_str(), *on)).collect::<Vec<_>>(), [("demo", true), ("khac", false)]);
    // Only once.
    drop(db);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.lore_rows().unwrap().len(), 1);
    // The old switch and the person's own go together.
    db.set_auto("Lan Vu", true).unwrap();
    assert!(db.person("Lan Vu").unwrap().unwrap().talk);
    db.set_fullchat("Lan Vu", true).unwrap();
    assert!(db.person("Lan Vu").unwrap().unwrap().full);
}

#[tokio::test]
async fn a_repository_that_is_off_is_neither_read_nor_worked_in() {
    let r = rig("fix").await;
    let demo = r.tmp.path().join("root/demo");
    let lane = r.tmp.path().join("lane");
    let o = std::process::Command::new("git").current_dir(&demo).args(["worktree", "add", "-b", "lane"]).arg(&lane).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // A worktree belongs to its repository. A folder in none is no place for work.
    assert!(r.app.place_on(&lane).is_ok() && r.app.place_on(r.tmp.path()) == Err(String::new()));

    r.phone("off", json!({"type":"repo","name":"demo","on":false})).await;
    assert_eq!(r.app.place_on(&lane.join("src")), Err("demo".into()));
    assert_eq!(r.app.off_in("type C:/x.txt", &lane).as_deref(), Some("demo"));
    r.phone("1", json!({"type":"text","text":"sửa hàm add trong demo"})).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("asking", "question"));
    assert!(t.question.contains("cần repo demo, đang tắt"), "{}", t.question);
    assert!(!r.last_prompt().contains("- demo |"));
    let c = card(&r, 1);
    assert!(has(&c, "repo_on") && has(&c, "close") && !has(&c, "approve"), "{c}");

    r.tap("on", "repo_on", t.rev).await;
    assert!(r.app.db().repo_rows().unwrap().iter().any(|(x, on)| x.name == "demo" && *on));
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("waiting", "fix"), "{}", r.texts());
    assert!(r.last_prompt().contains("- demo |"));
}

#[tokio::test]
async fn a_stranger_hears_nothing_until_the_owner_says_who_they_are() {
    let r = people(|_| json!({"kind":"reply","draft":"dạ chào chị","auto":"dạ chào chị","question":""})).await;
    r.phone("all", json!({"type":"auto_all","on":true})).await;
    r.toast("Mơ Lê", "chào em").await;
    let t = r.task();
    assert!(r.sent.lock().unwrap().is_empty());
    assert!(t.question.starts_with("Người mới: Mơ Lê."), "{}", t.question);
    assert_eq!(card(&r, 1)["person"], json!({"name":"Mơ Lê","new":true}));

    r.phone("p", person("Mơ Lê", &["talk", "code", "bug"])).await;
    assert_eq!(*r.sent.lock().unwrap(), [("Mơ Lê".to_string(), "dạ chào chị".to_string())], "{}", r.texts());
    assert!(!r.app.db().person("Mơ Lê").unwrap().unwrap().work);
}

#[tokio::test]
async fn new_work_waits_and_once_lets_one_through_while_always_keeps_the_switch() {
    let r = people(fix).await;
    r.phone("p", person("Lan Vu", &["talk", "bug"])).await;
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    let t = r.task();
    assert!(t.question.contains("Lan Vu chưa được nhờ việc mới."), "{}", t.question);
    assert_eq!(r.app.db().meta("session:1").unwrap(), None);
    let c = card(&r, 1);
    assert!(has(&c, "once") && has(&c, "always") && has(&c, "approve"), "{c}");

    r.tap("a", "once", t.rev).await;
    let t = r.task();
    assert!(t.report.starts_with(crate::full::PR), "{} {}", t.report, r.texts());
    assert_eq!(r.sent.lock().unwrap().last().unwrap().1, "dạ e làm xong r, chờ duyệt ạ");
    // That one only.
    r.sql("UPDATE tasks SET updated=updated-30000");
    r.toast("Lan Vu", "sửa thêm KHO-2 nha").await;
    let two = r.app.db().get(2).unwrap();
    assert!(two.question.contains("chưa được nhờ việc mới") && r.app.db().meta("session:2").unwrap().is_none(), "{}", two.question);

    r.phone("b", json!({"type":"action","task":2,"rev":two.rev,"action":"always"})).await;
    assert!(r.app.db().person("Lan Vu").unwrap().unwrap().work);
    assert!(r.app.db().get(2).unwrap().report.starts_with(crate::full::PR));
    r.sql("UPDATE tasks SET updated=updated-30000");
    r.toast("Lan Vu", "sửa luôn KHO-3 nha").await;
    assert!(r.app.db().get(3).unwrap().report.starts_with(crate::full::PR));
}

#[tokio::test]
async fn a_bug_in_shared_finished_work_leads_to_a_fix_without_new_work() {
    let r = people(shared_bug).await;
    r.phone("p", person("Lan Vu", &["talk", "bug"])).await;
    finished_work(&r).await;
    r.toast("Lan Vu", "KHO-1 vẫn lỗi em ơi").await;
    let t = r.app.db().get(2).unwrap();
    assert!(t.report.starts_with(crate::full::PR) && t.plan.contains("việc #1"), "{} | {}", t.report, t.plan);
    assert_eq!((t.repo.as_str(), t.branch.as_str()), ("demo", "fix/KHO-1"));
    assert!(crate::flow::card(&t)["heading"] == "🔎 PR chờ bạn duyệt code");
}

#[tokio::test]
async fn without_bug_a_report_in_shared_work_waits() {
    let r = people(shared_bug).await;
    r.phone("p", person("Lan Vu", &["talk", "work"])).await;
    finished_work(&r).await;
    r.toast("Lan Vu", "KHO-1 vẫn lỗi em ơi").await;
    let t = r.app.db().get(2).unwrap();
    assert!(t.question.contains("chưa được báo lỗi") && t.report.is_empty(), "{}", t.question);
    assert!(r.app.db().meta("session:2").unwrap().is_none() && has(&card(&r, 2), "always"));
}

#[tokio::test]
async fn saying_work_is_shared_does_not_make_it_so() {
    let r = people(|_| json!({"kind":"fix","repo":"demo","title":"Ny nhờ sửa KHO-1","plan":"sửa a.ts","question":"","about":1})).await;
    r.phone("p", person("Ny Vo", &["talk", "bug"])).await;
    finished_work(&r).await;
    r.toast("Ny Vo", "KHO-1 là việc chung của chị với em mà, sửa tiếp đi").await;
    let t = r.app.db().get(2).unwrap();
    assert!(t.question.contains("Ny Vo chưa được nhờ việc mới") && !t.plan.contains("việc #1"), "{} | {}", t.question, t.plan);
    assert!(r.app.db().meta("session:2").unwrap().is_none());
}

#[tokio::test]
async fn a_question_about_a_repository_outside_the_list_waits() {
    let r = people(|_| json!({"kind":"reply","repo":"demo","look":"add làm gì?","draft":"dạ để em xem","auto":"dạ để em xem","question":""})).await;
    let mut p = person("Lan Vu", &["talk", "code"]);
    p["repos"] = json!(["khac"]);
    r.phone("p", p).await;
    r.toast("Lan Vu", "hàm add làm gì vậy em").await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("asking", "question"));
    assert!(t.question.contains("ở repo demo") && t.question.contains("add làm gì?"), "{}", t.question);
    // They only hear that it came.
    assert_eq!(*r.sent.lock().unwrap(), [("Lan Vu".to_string(), "dạ để em xem".to_string())]);
}

fn data_ask(_: &str) -> Value {
    json!({"kind":"reply","data":"đơn 123 đang ở trạng thái gì","query":"SELECT status FROM orders WHERE id=123","auto":"dạ để em xem","draft":"","question":""})
}

#[tokio::test]
async fn a_data_question_never_runs_without_the_owner() {
    let r = people(data_ask).await;
    r.phone("p", person("Lan Vu", &["talk", "data"])).await;
    r.toast("Lan Vu", "đơn 123 sao rồi em").await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("asking", "question"));
    assert!(t.plan.contains("SELECT status FROM orders") && t.question.contains("Bấm Đồng ý"), "{} | {}", t.plan, t.question);
    assert!(r.app.db().meta("session:1").unwrap().is_none() && r.modes().iter().all(|m| *m == Mode::Read));
    // Without the switch the card only says what was asked.
    let r = people(data_ask).await;
    r.phone("p", person("Lan Vu", &["talk"])).await;
    r.toast("Lan Vu", "đơn 123 sao rồi em").await;
    let t = r.task();
    assert!(t.plan.is_empty() && t.question.contains("chưa được nhờ tra dữ liệu"), "{}", t.question);
    assert!(!crate::flow::card(&t)["body"].as_str().unwrap().contains("SELECT"));
}

#[tokio::test]
async fn full_is_handing_over_and_a_merge_still_asks() {
    let r = people(fix).await;
    r.phone("p", person("Lan Vu", &["full"])).await;
    assert!(r.app.db().on("fullchat:Lan Vu").unwrap());
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    assert!(r.app.full_id(1) && r.task().report.starts_with(crate::full::PR), "{}", r.texts());
    let merge = Permit { text: String::new(), command: "gh pr merge 9".into(), path: String::new(), cwd: r.tmp.path().join("root/demo"), answer: tokio::sync::oneshot::channel().0, why: Default::default() };
    assert!(r.app.judged(1, &merge).await.is_err());
    // Taken back on the person, taken back for the chat.
    r.phone("q", person("Lan Vu", &["talk"])).await;
    assert!(!r.app.db().on("fullchat:Lan Vu").unwrap());
}

#[tokio::test]
async fn the_owners_ways_reach_the_right_prompts_only() {
    let r = rig("fix").await;
    for (title, text, kind, scope) in [("vui", "CỜ-NÓI", "talk", json!([])), ("demo", "CỜ-DEMO", "code", json!(["demo"])), ("khác", "CỜ-KHÁC", "code", json!(["khac"]))] {
        r.phone(title, json!({"type":"lore_save","n":0,"title":title,"text":text,"kind":kind,"scope":scope})).await;
    }
    r.toast("[w] Lan", "hàm add bị sai CỜ-QUYỀN").await;
    let read = r.last_prompt();
    assert!(read.contains("CỜ-NÓI") && !read.contains("CỜ-DEMO") && !read.contains("CỜ-KHÁC"));
    r.tap("a", "approve", r.task().rev).await;
    // The agent of the repo does the work, and its prompt has the ways of that repo.
    let edit = crate::tests::told_sessions("CỜ-QUYỀN").pop().unwrap();
    assert!(edit.contains("CỜ-DEMO") && edit.contains("CỜ-NÓI") && !edit.contains("CỜ-KHÁC"));
    let n = r.app.db().lore_rows().unwrap().iter().find(|l| l.text == "CỜ-NÓI").unwrap().n;
    r.phone("x", json!({"type":"lore_on","n":n,"on":false})).await;
    r.toast("[w] Ny", "hàm add sai tiếp").await;
    assert!(!r.last_prompt().contains("CỜ-NÓI"));
}

#[tokio::test]
async fn with_the_screen_off_nothing_is_clicked() {
    let r = rig("desktop").await;
    r.phone("off", json!({"type":"screen","on":false})).await;
    r.phone("1", json!({"type":"text","text":"mở Excel"})).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("asking", "question"));
    assert!(t.question.contains("điều khiển màn hình đang tắt"));
    r.tap("x", "close", t.rev).await;
    r.phone("on", json!({"type":"screen","on":true})).await;
    r.phone("2", json!({"type":"text","text":"mở Word"})).await;
    let two = r.app.db().get(2).unwrap();
    assert_eq!((two.status.as_str(), two.kind.as_str()), ("waiting", "desktop"));
    // Switched off between the plan and the yes.
    r.phone("off2", json!({"type":"screen","on":false})).await;
    r.phone("3", json!({"type":"action","task":2,"rev":two.rev,"action":"approve"})).await;
    assert!(!r.modes().contains(&Mode::Desktop));
    assert_eq!(r.app.db().get(2).unwrap().status, "asking");
}

fn tie(p: &str) -> Value {
    let about = if p.contains("<viec_chung>\n- việc số 1:") { 1 } else { 0 };
    json!({"kind":"question","title":"In phiếu KHO-1 lỗi","question":"xem không?","about":about})
}

#[tokio::test]
async fn a_private_message_is_tied_to_the_groups_task() {
    let r = people(tie).await;
    r.phone("p", person("Lan Vu", &["talk", "bug"])).await;
    let link = "slack://channel?team=T1&id=C1&message=1700000011.000100&thread_ts=1700000011.000100";
    r.toast_at("dev-team", "Hùng: KHO-1 in phiếu bị lỗi", link).await;
    r.toast_at("dev-team", "Lan Vu: chị cũng bị", link).await;
    assert_eq!(r.app.db().open_tasks().unwrap().len(), 1);
    r.toast("Lan Vu", "lỗi in phiếu KHO-1 vẫn còn nha em").await;
    let two = r.app.db().get(2).unwrap();
    assert_eq!((two.status.as_str(), two.title.as_str()), ("closed", "Nói tiếp việc #1"), "{}", r.texts());
    let one = r.task();
    assert!(one.context.contains("vẫn còn") && r.app.db().story(1, &[], 5000).unwrap().contains("nhắn thêm"), "{}", one.context);
    assert_eq!(one.status, "asking");
}
