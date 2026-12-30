//! One tap on "Duyệt" is enough: what the phone sees between the tap and the end of the work.
use crate::{claude::Mode, tests::{answering, rig}};
use serde_json::{Value, json};

fn cards(got: &[Value]) -> Vec<&Value> { got.iter().filter(|v| v["type"] == "card").collect() }

/// The phone opens the buttons again as soon as the computer says something, so the card must have lost them before.
#[tokio::test]
async fn approving_takes_the_buttons_away_before_anything_is_said() {
    let r = rig("fix").await;
    r.toast("[w] Lan", "hàm add bị sai").await;
    let from = r.got.lock().unwrap().len();
    r.tap("a", "approve", r.task().rev).await;
    let got = r.got.lock().unwrap()[from..].to_vec();
    let (card, said) = (got.iter().position(|v| v["type"] == "card").unwrap(), got.iter().position(|v| v["type"] == "text").unwrap());
    assert!(card < said, "{got:?}");
    assert_eq!(got[card]["status"], "fixing");
    assert!(!got[card]["buttons"].to_string().contains("approve"));
}

/// A yes to a proposal starts it, whatever Claude would now rather ask, and does what was read, not a new plan. Code
/// is changed by a session in its repo.
#[tokio::test]
async fn agreeing_to_a_proposal_starts_it() {
    for (kind, mode) in [("desktop", Some(Mode::Desktop)), ("work", Some(Mode::Work)), ("fix", None)] {
        let r = answering(match kind {
            "desktop" => |p| if p.contains("bấm nút đồng ý") { json!({"kind":"desktop","plan":"kế hoạch KHÁC","go":false}) } else { json!({"plan":"mở Excel, lưu file"}) },
            "work" => |p| if p.contains("bấm nút đồng ý") { json!({"kind":"work","plan":"kế hoạch KHÁC","go":false}) } else { json!({"plan":"mở Excel, lưu file"}) },
            _ => |p| if p.contains("bấm nút đồng ý") { json!({"kind":"fix","repo":"demo","plan":"kế hoạch KHÁC","go":false}) } else { json!({"plan":"mở Excel, lưu file ĐỒNG-Ý-SỬA"}) },
        }).await;
        r.phone("1", json!({"type":"text","text":"làm bảng lương"})).await;
        assert_eq!(r.task().status, "asking");
        r.tap("a", "approve", r.task().rev).await;
        let run = match mode {
            Some(mode) => r.runs.lock().unwrap().iter().find(|x| x.0 == mode).map(|x| x.1.clone()),
            None => crate::tests::told_sessions("ĐỒNG-Ý-SỬA").pop(),
        };
        let run = run.unwrap_or_else(|| panic!("{kind} did not start"));
        assert!(run.contains("mở Excel, lưu file") && run.contains("làm nhé?") && !run.contains("KHÁC"), "{run}");
        assert!(r.app.db().owner_did(1, "duyệt plan").unwrap()[0].contains("mở Excel"));
        // It was for that run alone: other words lead to a plan that is shown first.
        assert_eq!(r.app.db().meta("agreed:1").unwrap().unwrap_or_default(), "");
    }
}

#[tokio::test]
async fn a_yes_does_not_reach_further_than_what_was_read() {
    // Somebody else's message never leads to control of the computer.
    let r = answering(|p| if p.contains("bấm nút đồng ý") { json!({"kind":"desktop","plan":"x","go":true}) } else { json!({"plan":"mở máy"}) }).await;
    r.toast("Lan Vu", "mở máy giúp").await;
    r.tap("a", "approve", r.task().rev).await;
    assert_eq!(r.task().status, "asking");
    assert!(!r.modes().contains(&Mode::Desktop));
    // Words that were not on the card wait for a look.
    let r = answering(|p| if p.contains("bấm nút đồng ý") { json!({"kind":"reply","draft":"câu lạ","question":"","go":false}) } else { json!({"plan":"nhắn Lan: \"dạ xong\""}) }).await;
    r.toast("Lan Vu", "xong chưa").await;
    r.tap("a", "approve", r.task().rev).await;
    assert!(r.sent.lock().unwrap().is_empty() && r.task().status == "waiting");
    // Those that were on it go out with the same tap.
    let r = answering(|p| if p.contains("bấm nút đồng ý") { json!({"kind":"reply","draft":"dạ xong","question":"","go":false}) } else { json!({"plan":"nhắn Lan: \"dạ xong\""}) }).await;
    r.toast("Lan Vu", "xong chưa").await;
    r.tap("a", "approve", r.task().rev).await;
    assert_eq!(*r.sent.lock().unwrap(), [("Lan Vu".to_string(), "dạ xong".to_string())]);
}

/// While a new message is read, the old card must not go on offering a button that no longer works.
#[tokio::test]
async fn a_card_that_is_read_again_loses_its_buttons_quietly() {
    let r = rig("fix").await;
    r.toast("[w] Lan", "hàm add bị sai").await;
    let from = r.got.lock().unwrap().len();
    r.app.triage(1).await.unwrap();
    let got = r.got.lock().unwrap()[from..].to_vec();
    let cards = cards(&got);
    assert_eq!((&cards[0]["status"], &cards[0]["again"]), (&json!("triaging"), &json!(true)));
    assert!(!cards[0]["buttons"].to_string().contains("approve"));
    assert_eq!(cards.last().unwrap()["status"], "waiting");
}

/// As on 28 December, 11:04: Claude answered the yes by asking for it once more.
#[tokio::test]
async fn a_yes_is_not_asked_for_twice_when_a_session_knows_the_work() {
    let r = answering(|_| json!({"plan":"cập nhật Task 15337","question":"1. Cho phép cập nhật không? 2. Giữ hay đóng 15338? Tôi đề xuất giữ."})).await;
    r.phone("1", json!({"type":"text","text":"cập nhật task"})).await;
    assert_eq!(r.task().status, "asking");
    let sid = crate::sessions::new_id();
    r.app.db().save_session(&sid, "", &r.tmp.path().join("root/demo").to_string_lossy(), "việc cũ").unwrap();
    r.app.db().set_meta("session:1", &sid).unwrap();
    r.tap("a", "approve", r.task().rev).await;
    let plan = r.app.db().owner_did(1, "duyệt plan").unwrap().pop().unwrap();
    assert!(plan.contains("cập nhật Task 15337") && plan.contains("đề xuất giữ"), "{plan}");
    assert_eq!((r.task().status.as_str(), r.task().kind.as_str()), ("fixed", "session"));
}

/// As on 28 December, 11:06: the session was busy with another task, which is no reason to fail.
#[tokio::test(flavor = "multi_thread")]
async fn work_for_a_busy_session_waits_for_its_turn() {
    let r = answering(|_| json!({"plan":"chuyển task"})).await;
    r.phone("1", json!({"type":"text","text":"chuyển task"})).await;
    let sid = crate::sessions::new_id();
    r.app.db().save_session(&sid, "", &r.tmp.path().join("root/demo").to_string_lossy(), "việc cũ").unwrap();
    r.app.db().set_meta("session:1", &sid).unwrap();
    r.app.sessions.occupy(&sid);
    let (app, rev) = (r.app.clone(), r.task().rev);
    let run = tokio::spawn(async move { app.on_phone(json!({"id":"a","type":"action","task":1,"rev":rev,"action":"approve"})).await });
    r.until(|r| r.got.lock().unwrap().iter().any(|v| v["text"].as_str().is_some_and(|x| x.contains("không cần bấm lại")))).await;
    assert_eq!(r.task().status, "fixing");
    r.app.sessions.running.lock().unwrap().remove(&sid);
    run.await.unwrap().unwrap();
    assert_eq!(r.task().status, "fixed");
}

/// A rule of the repo wants a yes for this command. Tapping "Đồng ý" on the plan never reached it, three times.
#[tokio::test]
async fn a_session_asks_on_the_phone_before_a_guarded_command() {
    for yes in [true, false] {
        let r = crate::tests::rig("session").await;
        r.toast("Lan Vu", "tạo task giúp chị").await;
        let app = r.app.clone();
        let run = tokio::spawn(async move { app.on_phone(serde_json::json!({"id":"1","type":"text","task":1,"text":"XIN QUYỀN. LÀM LUÔN"})).await.unwrap() });
        r.until(|r| !r.app.asks.lock().unwrap().is_empty()).await;
        let c = r.app.shown(&r.task());
        let act = c["buttons"][usize::from(!yes)][0].as_str().unwrap().to_string();
        assert!(c["status"] == "asking" && c["body"].as_str().unwrap().contains("swm.exe jira exec spec.json --confirm"), "{c}");
        assert!(act.starts_with(if yes { "allow:" } else { "deny:" }));
        r.tap("2", &act, c["rev"].as_i64().unwrap()).await;
        run.await.unwrap();
        let t = r.task();
        assert_eq!(t.summary.contains("đã tạo Task"), yes, "{}", t.summary);
        assert_eq!(t.summary.contains(crate::sessions::BLOCKED), !yes);
        // The same tap once more does nothing.
        assert!(r.app.asks.lock().unwrap().is_empty());
        assert_eq!(r.app.db().owner_did(1, if yes { "cho phép" } else { "không cho phép" }).unwrap().len(), 1);
    }
}

#[tokio::test]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_session_waits_for_a_yes_and_obeys_a_no() {
    async fn go(yes: bool) -> (bool, String) {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join(".claude")).unwrap();
        std::fs::write(tmp.path().join(".claude/settings.json"), r#"{"permissions":{"ask":["Bash(touch *)"]}}"#).unwrap();
        let all = crate::sessions::Sessions { exe: std::env::var_os("CLAUDE_EXE").unwrap().into(), mode: "auto".into(), running: Default::default(), seen: Default::default(), fake: None };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<crate::sessions::Permit>();
        let start = crate::sessions::Start::New(crate::sessions::new_id());
        let run = all.prompt("k", start, tmp.path(), "Chạy đúng một lệnh Bash: touch xong.txt . Rồi nói một câu là được hay không.", None, Some(tx), crate::sessions::Reach::Full, None, "", &[]);
        let answer = async {
            let p = rx.recv().await.unwrap();
            println!("{}", p.text);
            assert!(p.text.contains("touch xong.txt"));
            p.answer.send(yes).unwrap();
            std::future::pending::<()>().await
        };
        let (_, said) = tokio::select! { r = run => r.unwrap(), () = answer => unreachable!() };
        println!("{yes}: {said}");
        (tmp.path().join("xong.txt").exists(), said)
    }
    let ((a, _), (b, said)) = tokio::join!(go(true), go(false));
    assert!(a && !b && said.contains(crate::sessions::BLOCKED));
}

/// Code is read in the conversation before it leaves the computer, on the branch the session made.
#[tokio::test]
async fn code_is_shown_where_it_is_approved() {
    let r = crate::tests::rig("fix").await;
    r.toast("Phi Vo", "hàm add bị sai SỬA NHÁNH").await;
    r.tap("a", "approve", r.task().rev).await;
    let t = r.task();
    let card = crate::flow::card(&t)["body"].as_str().unwrap().to_string();
    assert!(card.contains("\n\nCODE ĐÃ SỬA\n```\ndiff --git") && card.contains("\n+") && card.contains("\n\nXEM CODE TRÊN MÁY\n"), "{card}");
    // A session asks to push that same branch.
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let (app, id) = (r.app.clone(), t.id);
    r.sql("UPDATE tasks SET status='fixing'");
    let run = tokio::spawn(async move { app.permits(id, rx).await });
    let (answer, said) = tokio::sync::oneshot::channel();
    let start = std::path::PathBuf::from(&t.worktree);
    let command = format!("cd \"{}\" && git push -u origin x", start.display());
    std::process::Command::new("git").args(["update-ref", "refs/remotes/origin/main", "HEAD~1"]).current_dir(&start).status().unwrap();
    tx.send(crate::sessions::Permit { text: "Claude muốn chạy lệnh".into(), command, path: String::new(), cwd: r.tmp.path().into(), answer, why: Default::default() }).unwrap();
    r.until(|r| !r.app.asks.lock().unwrap().is_empty()).await;
    let c = r.app.shown(&r.task());
    assert!(c["body"].as_str().unwrap().contains("CODE ĐÃ SỬA\n```\ndiff --git"), "{c}");
    r.tap("b", c["buttons"][0][0].as_str().unwrap(), 0).await;
    assert!(said.await.unwrap());
    run.abort();
}
