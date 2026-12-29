//! Tests.
use crate::{
    jobs::{Lanes, Wake, new_lines, person, pr_done, sleeps, tickets, weight, when},
    tests::{Rig, answering},
};
use serde_json::{Value, json};
use std::{sync::{Arc, Mutex}, time::Duration};

#[tokio::test]
async fn the_most_urgent_starts_first_and_only_as_many_as_allowed() {
    let l = Lanes::new(1);
    let first = l.take(1, 1, None).await;
    let order: Arc<Mutex<Vec<i64>>> = Default::default();
    let go = |id: i64, rank: i64| {
        let (l, o) = (l.clone(), order.clone());
        tokio::spawn(async move {
            let _lane = l.take(id, rank, None).await;
            o.lock().unwrap().push(id);
            tokio::time::sleep(Duration::from_millis(20)).await;
        })
    };
    let (low, high) = (go(2, 0), go(3, 3));
    while l.counts().1 < 2 { tokio::time::sleep(Duration::from_millis(5)).await; }
    let s = l.status();
    assert_eq!((s[&1]["state"].as_str(), s[&3]["pos"].as_i64(), s[&2]["pos"].as_i64()), (Some("run"), Some(1), Some(2)));
    assert!(s[&2]["why"].as_str().unwrap().contains("1/1 việc đang chạy"), "{s:?}");
    assert!(order.lock().unwrap().is_empty());
    drop(first);
    low.await.unwrap();
    high.await.unwrap();
    assert_eq!(*order.lock().unwrap(), [3, 2]);
    assert_eq!(l.counts().0, 0);
}

#[tokio::test]
async fn one_writer_per_place_and_other_repos_go_on() {
    let l = Lanes::new(3);
    let a = l.take(1, 1, Some("shop#fix/a".into())).await;
    let (l2, l3) = (l.clone(), l.clone());
    let same = tokio::spawn(async move { l2.take(2, 3, Some("shop#fix/a".into())).await });
    // Another repo is not in the way.
    let other = tokio::time::timeout(Duration::from_secs(2), l3.take(3, 0, Some("kho".into()))).await.expect("ran beside");
    while l.counts().1 < 1 { tokio::time::sleep(Duration::from_millis(5)).await; }
    assert_eq!(l.status()[&2]["why"], "Chờ việc #1 đang làm ở shop · fix/a");
    drop(a);
    let b = tokio::time::timeout(Duration::from_secs(2), same).await.expect("got its turn").unwrap();
    assert_eq!(l.counts(), (2, 0, 3));
    drop((b, other));
}

#[tokio::test]
async fn a_job_ended_while_in_line_gives_its_place_up() {
    let l = Lanes::new(1);
    let busy = l.take(1, 1, None).await;
    let l2 = l.clone();
    let waits = tokio::spawn(async move { l2.take(2, 1, None).await });
    while l.counts().1 < 1 { tokio::time::sleep(Duration::from_millis(5)).await; }
    waits.abort();
    let _ = waits.await;
    assert_eq!(l.counts().1, 0);
    l.set_held(3, true);
    drop(busy);
    let l3 = l.clone();
    let held = tokio::spawn(async move { l3.take(3, 3, None).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(l.status()[&3]["why"], "Bạn đã tạm dừng việc này");
    l.set_held(3, false);
    tokio::time::timeout(Duration::from_secs(2), held).await.expect("let go").unwrap();
}

#[test]
fn waiting_long_counts_like_priority() {
    // A usual job that waited 31 minutes goes before an urgent one that just came.
    assert!(weight(1, 31 * 60) > weight(3, 0));
    assert!(weight(3, 0) > weight(1, 60));
    assert_eq!(weight(9, 0), weight(3, 0));
}

#[test]
fn what_a_session_may_wait_for() {
    let db = crate::store::Db::open(&tempfile::tempdir().unwrap().path().join("t.db")).unwrap();
    let soon: String = db.0.query_row("SELECT strftime('%Y-%m-%d %H:%M','now','localtime','+1 day')", [], |r| r.get(0)).unwrap();
    let now: i64 = db.0.query_row("SELECT unixepoch()", [], |r| r.get(0)).unwrap();
    assert!(when(&db, &soon).is_some_and(|at| (at - now - 86400).abs() <= 60));
    assert_eq!((when(&db, "2099-01-01 08:00"), when(&db, "mai 9h"), when(&db, "2020-01-01 08:00")), (None, None, None));
    let (rest, w) = sleeps(&db, &format!("xong phần đầu <cho_den>{soon}</cho_den><cho_viec>#12</cho_viec><cho_pr>https://github.com/x/y/pull/3|merged</cho_pr>"));
    assert_eq!(rest.trim(), "xong phần đầu");
    assert_eq!((w.job, w.pr.as_str(), w.want.as_str()), (12, "https://github.com/x/y/pull/3", "merged"));
    assert!(w.at > now);
    let (_, w) = sleeps(&db, "<cho_pr>javascript:x</cho_pr>");
    assert_eq!(w, Wake::default());
    assert!(w.is_empty());
}

#[test]
fn pull_requests_are_read_from_what_gh_says() {
    let pr = |v: Value, want: &str| pr_done(&v, want);
    assert_eq!(pr(json!({"state":"OPEN","reviewDecision":"APPROVED"}), "approved").as_deref(), Some("PR đã được duyệt"));
    assert_eq!(pr(json!({"state":"OPEN","reviewDecision":"REVIEW_REQUIRED"}), "approved"), None);
    assert_eq!(pr(json!({"state":"OPEN","reviewDecision":"APPROVED"}), "merged"), None);
    assert!(pr(json!({"state":"MERGED"}), "merged").is_some());
    let checks = |c: Value| pr(json!({"state":"OPEN","statusCheckRollup":c}), "checks");
    assert_eq!(checks(json!([{"status":"IN_PROGRESS"},{"status":"COMPLETED","conclusion":"SUCCESS"}])), None);
    assert_eq!(checks(json!([{"state":"PENDING"}])), None);
    assert!(checks(json!([{"status":"COMPLETED","conclusion":"SUCCESS"},{"state":"SUCCESS"}])).unwrap().contains("đều qua"));
    assert!(checks(json!([{"status":"COMPLETED","conclusion":"FAILURE"}])).unwrap().contains("hỏng"));
    assert_eq!(checks(json!([])), None);
}

#[test]
fn words_for_people_tickets_and_what_is_new() {
    assert_eq!((person("[SID] Lan"), person("Lan Vu"), person("[] x")), ("Lan (SID)".to_string(), "Lan Vu".to_string(), "[] x".to_string()));
    assert_eq!(tickets("dạ KHO-1 và WEB-651, kho-2, A-1, KHO-1"), ["KHO-1", "WEB-651"]);
    assert_eq!(new_lines("a\nb\nc\nb\nd", "b").as_deref(), Some("d"));
    assert_eq!(new_lines("a\nb", "x"), None);
    assert_eq!(new_lines("a\nb", "b").as_deref(), Some(""));
}

/// Lan asks for a fix; the session asks the people named in `who`, and makes the pull request once it knows.
fn reads(p: &str) -> Value {
    let talk = p.rsplit("<hoi_thoai>").next().unwrap();
    if p.contains("câu đã hỏi: dạ KHO-1") {
        json!({"kind":"fyi","about":if talk.contains("nhé") { 1 } else { 0 }})
    } else {
        json!({"kind":"fix","repo":"demo","title":"Lan nhờ sửa KHO-1","plan":"sửa a.ts","question":"","auto":"dạ để e xem ạ"})
    }
}

fn done(p: &str) -> Option<String> {
    p.contains("lấy theo lô nhé").then(|| "Đã sửa a.ts. <pr>https://x/pull-requests/7</pr> <tra_loi_slack>dạ e làm xong r, đang chờ duyệt ạ</tra_loi_slack>".into())
}

fn asks_mai(p: &str) -> String {
    done(p).unwrap_or_else(|| "<hoi_ai>[SID] Mai</hoi_ai><hoi_ho>dạ KHO-1 tính theo lô hay theo kệ ạ?</hoi_ho>".into())
}

fn asks_both(p: &str) -> String {
    if p.contains("ok cả hai nhé") { return done("lấy theo lô nhé").unwrap(); }
    "<hoi_ai>cả: [SID] Mai; [BA] Ny</hoi_ai><hoi_ho>dạ KHO-1 tính theo lô hay theo kệ ạ?</hoi_ho>".into()
}

async fn handed(session: fn(&str) -> String) -> Rig {
    let mut r = answering(reads).await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(session);
    r.toast("[SID] Mai", "chào em").await;
    r.toast("[BA] Ny", "chào em").await;
    r.sql("DELETE FROM tasks");
    r.sql("DELETE FROM meta WHERE k LIKE '%:1' OR k LIKE '%:2'");
    r.sql("DELETE FROM sqlite_sequence");
    r.sent.lock().unwrap().clear();
    r.phone("on", json!({"type":"full","on":true})).await;
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    r
}

#[tokio::test]
async fn a_job_that_waits_holds_nothing_until_the_answer_comes() {
    let r = handed(asks_mai).await;
    let t = r.app.db().get(1).unwrap();
    assert_eq!(t.status, "fixed", "{}", r.texts());
    let sid = r.app.db().meta("session:1").unwrap().unwrap();
    // No session, no lane, no place in the line.
    assert!(!r.app.sessions.busy(&sid) && r.app.sessions.running.lock().unwrap().is_empty());
    assert!(r.app.lanes().status().is_empty());
    assert_eq!(r.app.lanes().counts().0, 0);
    // And no AI looks at it while it waits.
    let runs = r.runs.lock().unwrap().len();
    for _ in 0..3 {
        r.app.still_waiting_at(true).await.unwrap();
        r.app.retry().await.unwrap();
    }
    assert_eq!(r.runs.lock().unwrap().len(), runs);
    let b = r.app.jobs_ask("job_board", &json!({})).await.unwrap();
    let j = b["jobs"].as_array().unwrap().iter().find(|j| j["task"] == 1).unwrap().clone();
    assert_eq!((j["col"].as_str(), j["sleep"]["who"][0].as_str(), j["sleep"]["nudged"].as_i64()), (Some("sleep"), Some("Mai (SID)"), Some(0)), "{j}");
    // What it waits for is in the database, so a restart loses nothing.
    let again = crate::store::Db::open(&r.tmp.path().join("data/t.db")).unwrap();
    assert_eq!(again.meta("waits:1").unwrap().as_deref(), Some("[SID] Mai"));
    assert!(again.meta("slept:1").unwrap().is_some_and(|l| !l.is_empty()));
    r.toast("[SID] Mai", "lấy theo lô nhé em").await;
    assert!(r.app.db().get(1).unwrap().report.contains("pull-requests/7"));
    assert!(!r.app.db().on("waits:1").unwrap() && !r.app.db().on("slept:1").unwrap());
}

#[tokio::test]
async fn a_job_that_needs_everybody_sleeps_until_the_last_one_answers() {
    let r = handed(asks_both).await;
    let to = || r.sent.lock().unwrap().iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(to(), ["Lan Vu", "[SID] Mai"], "{}", r.texts());
    // The next one hears the same question.
    r.app.still_waiting_at(true).await.unwrap();
    assert_eq!(to(), ["Lan Vu", "[SID] Mai", "[BA] Ny"]);
    assert!(r.sent.lock().unwrap()[2].1.contains("theo lô hay theo kệ"));
    r.toast("[SID] Mai", "theo lô nhé").await;
    assert_eq!(r.app.db().get(1).unwrap().status, "fixed");
    assert!(r.app.db().on("waits:1").unwrap());
    r.toast("[BA] Ny", "ok cả hai nhé").await;
    assert_eq!(to(), ["Lan Vu", "[SID] Mai", "[BA] Ny", "Lan Vu"], "{}", r.texts());
    assert!(r.app.db().get(1).unwrap().report.contains("pull-requests/7"));
}

#[tokio::test]
async fn the_owner_sets_how_many_run_and_the_order() {
    let r = handed(asks_mai).await;
    assert_eq!(r.app.jobs_ask("job_most", &json!({"n":7})).await.unwrap()["no"], "Chọn từ 1 tới 6 việc.");
    r.app.jobs_ask("job_most", &json!({"n":5})).await.unwrap();
    assert_eq!(r.app.lanes().counts().2, 5);
    r.app.jobs_ask("job_priority", &json!({"tasks":[1],"rank":3})).await.unwrap();
    assert!(r.app.db().get(1).unwrap().priority.starts_with("gấp"));
    // Waits for another job too, but not for itself.
    assert!(r.app.jobs_ask("job_wait", &json!({"task":1,"job":1})).await.unwrap()["no"].is_string());
    r.sql("INSERT INTO tasks(channel,thread,ts,title,status,kind) VALUES('Lan Vu','','','việc khác','waiting','fix')");
    let other = r.app.db().0.query_row("SELECT max(id) FROM tasks", [], |x| x.get::<_, i64>(0)).unwrap();
    let w = r.app.jobs_ask("job_wait", &json!({"task":1,"job":other})).await.unwrap();
    assert!(w["words"].as_str().is_some_and(|x| x.contains(&format!("việc #{other} xong"))), "{w}");
    assert_eq!(crate::jobs::wake_of(&r.app.db(), 1).job, other);
    r.app.jobs_ask("job_times", &json!({"task":1,"nudge_h":0,"max_h":48})).await.unwrap();
    assert_eq!(r.app.db().meta("max_wait:1").unwrap().as_deref(), Some("48"));
    // "Nhắc ngay" puts the first reminder on the job, for the page to send.
    let n = r.app.jobs_ask("job_nudge", &json!({"task":1})).await.unwrap();
    assert_eq!(n["ok"], true, "{n}");
    assert!(r.app.db().get(1).unwrap().draft.contains("xem giúp e"));
}
