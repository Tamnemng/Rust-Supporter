//! The assistant opens only once Claude Code is connected. Before that, and while it is switched off, RSP is an ordinary
//! Slack. While Claude is lost, work waits instead of being dropped.
use crate::{claude::Mode, gate::{LOST, Look, NEED, State, put, settle, state}, store::Db, tests::{Rig, rig}};
use serde_json::{Value, json};
use std::time::Duration;

fn said(r: &Rig) -> Vec<String> {
    r.got.lock().unwrap().iter().filter(|v| v["type"] == "text").filter_map(|v| v["text"].as_str().map(String::from)).collect()
}

fn any(r: &Rig, what: impl Fn(&Value) -> bool) -> bool {
    r.got.lock().unwrap().iter().any(what)
}

fn open(r: &Rig) -> Vec<crate::store::Task> {
    r.app.db().open_tasks().unwrap()
}

#[tokio::test]
async fn plain_slack_makes_no_job_and_starts_no_claude() {
    let r = rig("fix").await;
    put(&r.app.db(), State::None).unwrap();
    r.toast("[w] Lan", "hàm add bị sai").await;
    r.app.wrote_there("[w] Lan", "để anh xem", "").await.unwrap();
    assert!(open(&r).is_empty());
    assert!(r.runs.lock().unwrap().is_empty());
    // The message still reaches the phone, as Slack itself would show it. Nothing of the assistant does.
    assert!(any(&r, |v| v["type"] == "msg" && v["text"] == "hàm add bị sai"));
    assert!(!any(&r, |v| v["type"] == "card"));
    assert!(said(&r).is_empty());
    // Reminders and learning wait too.
    assert!(!r.app.assistant_on());
}

#[tokio::test]
async fn connecting_later_leaves_old_messages_alone_and_takes_new_ones() {
    let r = rig("fix").await;
    put(&r.app.db(), State::None).unwrap();
    r.toast("[w] Lan", "hàm add bị sai").await;
    assert_eq!(r.app.claude_seen(Look::In).await.unwrap()["state"], "ready");
    assert_eq!(state(&r.app.db()), State::Ready);
    // The page and the phone hear of the change.
    assert!(any(&r, |v| v["type"] == "claude" && v["state"] == "ready"));
    r.toast("[w] Minh", "hàm trừ bị sai").await;
    let all = open(&r);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].sender, "[w] Minh");
    assert_eq!(r.modes(), [Mode::Read]);
}

#[tokio::test]
async fn off_holds_work_where_it_stands_and_on_goes_on() {
    let r = rig("fix").await;
    r.toast("[w] Lan", "hàm add bị sai").await;
    let t = r.task();
    assert_eq!(t.status, "waiting");
    assert_eq!(r.app.claude_use(false).await.unwrap()["state"], "off");
    // An approval is an order of the assistant, so it is refused.
    r.tap("a", "approve", t.rev).await;
    assert!(said(&r).iter().any(|t| t == NEED));
    // A job on its way waits where it stands.
    let a = r.app.clone();
    let job = tokio::spawn(async move { a.triage(1).await });
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(r.modes(), [Mode::Read]);
    assert!(!job.is_finished());
    // Messages meanwhile pass, as in an ordinary Slack.
    r.toast("[w] Minh", "hàm trừ bị sai").await;
    assert_eq!(open(&r).len(), 1);
    assert_eq!(r.app.claude_use(true).await.unwrap()["state"], "ready");
    tokio::time::timeout(Duration::from_secs(20), job).await.unwrap().unwrap().unwrap();
    assert_eq!(r.modes(), [Mode::Read, Mode::Read]);
    assert_eq!(r.task().status, "waiting");
}

#[tokio::test]
async fn lost_keeps_work_and_new_messages_until_claude_is_back() {
    let r = rig("fix").await;
    r.app.claude_seen(Look::In).await.unwrap();
    r.app.claude_seen(Look::Out("x")).await.unwrap();
    r.app.claude_seen(Look::Unknown).await.unwrap();
    assert_eq!(state(&r.app.db()), State::Ready, "one miss, or no answer, is no change");
    r.app.claude_seen(Look::Out("x")).await.unwrap();
    assert_eq!(state(&r.app.db()), State::Lost);
    r.app.claude_seen(Look::Out("x")).await.unwrap();
    assert_eq!(said(&r).iter().filter(|t| t.contains(LOST)).count(), 1, "the owner is told once");
    assert_eq!(crate::gate::json(&r.app.db())["why"], LOST);
    // A new message is kept, and its job waits.
    let a = r.app.clone();
    let heard = tokio::spawn(async move { a.on_toast("[w] Lan".into(), "hàm add bị sai".into(), String::new()).await });
    r.until(|r| !open(r).is_empty()).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(r.modes().is_empty());
    assert_eq!(r.task().status, "triaging");
    r.app.claude_seen(Look::In).await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), heard).await.unwrap().unwrap().unwrap();
    assert_eq!(r.modes(), [Mode::Read]);
    assert_eq!(r.task().status, "waiting");
}

#[test]
fn an_old_store_counts_as_ready_and_a_new_one_as_never_connected() {
    let tmp = tempfile::tempdir().unwrap();
    let old = Db::open(&tmp.path().join("old.db")).unwrap();
    old.create("Lan Vu", "Lan Vu").unwrap();
    assert_eq!(settle(&old, Look::Unknown).unwrap(), (State::Ready, State::Ready));
    assert_eq!(settle(&old, Look::Out("x")).unwrap(), (State::Ready, State::Ready));
    assert_eq!(settle(&old, Look::Out("x")).unwrap(), (State::Ready, State::Lost));
    assert_eq!(settle(&old, Look::In).unwrap(), (State::Lost, State::Ready));
    let new = Db::open(&tmp.path().join("new.db")).unwrap();
    assert_eq!(settle(&new, Look::Out("Claude Code chưa đăng nhập")).unwrap(), (State::None, State::None));
    assert_eq!(crate::gate::json(&new), json!({"state":"none","why":"Claude Code chưa đăng nhập"}));
    assert_eq!(settle(&new, Look::In).unwrap(), (State::None, State::Ready));
}

#[tokio::test]
async fn orders_are_refused_without_claude_and_plain_slack_still_answers() {
    let r = rig("reply").await;
    put(&r.app.db(), State::None).unwrap();
    r.phone("1", json!({"type":"text","text":"LÀM LUÔN nhắn Lan Vu là ok"})).await;
    // A screen of the assistant that the phone fills is no order, and gets no answer.
    r.phone("2", json!({"type":"memory"})).await;
    r.phone("3", json!({"type":"ping"})).await;
    assert_eq!(said(&r), [NEED]);
    assert!(any(&r, |v| v["type"] == "pong" && v["claude"]["state"] == "none"));
    assert!(open(&r).is_empty() && r.runs.lock().unwrap().is_empty());
    // Taking a message up from the page is an order too.
    let e = r.app.hand_in("Lan Vu".into(), "alo".into(), String::new(), "", false).await.unwrap_err();
    assert_eq!(e.to_string(), NEED);
    // Never connected, the assistant cannot be switched on.
    assert_eq!(r.app.claude_use(true).await.unwrap()["state"], "none");
}
