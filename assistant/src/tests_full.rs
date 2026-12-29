//! "Giao 100%": from the message to the pull request without the owner, and what still is the owner's.
use crate::{full::{allowed, links}, tests::{Rig, answering}};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

#[test]
fn only_steps_that_can_be_taken_back_are_allowed_beforehand() {
    for yes in [
        "git push -u origin fix/KHO-15359", "git push origin 2.8.9/KHO-1-dev", "cd /c/x && git push origin a/b:a/b", "git -C \"C:/a b\" push -u origin feature/x",
        "git add . && git commit -m \"sửa lỗi; xong && ok\" && git push origin fix/a", "git checkout -b fix/a origin/dev", "git switch fix/a", "git merge origin/dev", "git rebase origin/dev",
        ".claude/scripts/swm.exe jira exec spec.json --confirm", "gh pr create --title \"a\" --body 'b'",
    ] {
        assert!(allowed(yes), "{yes}");
    }
    for no in [
        "", "git push", "git push origin", "git push origin HEAD", "git push origin dev", "git push origin x:dev", "git push origin x:refs/heads/prod", "git push origin +x", "git push origin :x", "git push -f origin x",
        "git push --force-with-lease origin x", "git push origin --delete x", "git push -uf origin x", "git push --no-verify origin x", "git push origin prodkho", "git push origin 2.9.0/release-production", "git push origin HOA/uat",
        "git push https://evil/x a", "git push origin a b", "git push origin fix/a; rm -rf .", "git push origin fix/a & del x", "git push origin fix/a | sh", "git push origin $(cat x)", "git push origin `x`", "git push origin fix/a > y",
        "git checkout .", "git checkout -- a.ts", "git checkout src/services", "git checkout -f dev", "git rebase -x 'rm x' dev", "git reset --hard", "git branch -D x", "git clean -fd", "git -c core.sshCommand=x push origin a/b",
        ".claude/scripts/swm.exe db exec --profile a --sql x", ".claude/scripts/swm.exe logs login", "gh pr merge 1", "npm publish", "git push origin \"fix/a", "GIT_SSH=x git push origin a/b",
    ] {
        assert!(!allowed(no), "{no}");
    }
}

#[test]
fn links_are_taken_out_of_the_answer() {
    assert_eq!(links("a <pr>https://x/1</pr> b <pr>https://x/2</pr><pr>chưa có</pr><pr>https://x/2</pr>").1, ["https://x/1", "https://x/2"]);
    assert_eq!(links("không có").1, Vec::<String>::new());
}

/// Lan asks for a fix. The session asks Mai about it first, and goes on once Mai answered.
fn session(p: &str) -> String {
    assert!(p.contains("CHẾ ĐỘ GIAO 100%") && p.contains("[SID] Mai"), "{p}");
    if p.contains("lấy theo lô nhé") {
        "Đã sửa a.ts, test qua. <pr>https://bitbucket.org/x/pull-requests/7</pr> <tra_loi_slack>dạ e làm xong r, đang chờ duyệt ạ</tra_loi_slack>".into()
    } else {
        "Chưa rõ cách tính. <hoi_ai>[SID] Mai</hoi_ai><hoi_ho>dạ KHO-1 tính theo lô hay theo kệ ạ? e đề xuất theo lô</hoi_ho>".into()
    }
}

fn reads(p: &str) -> Value {
    let talk = p.rsplit("<hoi_thoai>").next().unwrap();
    if p.contains("câu đã hỏi: dạ KHO-1") {
        // Read in Mai's own chat.
        json!({"kind":"fyi","about":if talk.contains("nha") || talk.contains("nhé") { 1 } else { 0 }})
    } else if p.contains("<da_hoi>") && !talk.contains("lấy theo lô nhé") {
        json!({"kind":"fyi","summary":"hẹn trả lời sau"})
    } else {
        json!({"kind":"fix","repo":"demo","title":"Lan nhờ sửa KHO-1","plan":"sửa a.ts","question":"","auto":"dạ để e xem ạ"})
    }
}

async fn team() -> Rig {
    let mut r = answering(reads).await;
    let app = Arc::get_mut(&mut r.app).unwrap();
    app.sessions.fake = Some(session);
    r.toast("[SID] Mai", "chào em").await;
    r.sql("DELETE FROM tasks");
    r.sql("DELETE FROM meta WHERE k LIKE '%:1'");
    r.sql("DELETE FROM sqlite_sequence");
    r.sent.lock().unwrap().clear();
    r.got.lock().unwrap().clear();
    r
}

#[tokio::test]
async fn work_goes_from_the_message_to_the_pull_request_without_the_owner() {
    let r = team().await;
    r.phone("on", json!({"type":"full","on":true})).await;
    assert!(r.texts().contains("Đã bật Giao 100%"));
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    let id = 1;
    let sent = || r.sent.lock().unwrap().clone();
    let got = sent();
    assert_eq!(got.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Lan Vu", "[SID] Mai"], "{got:?} {}", r.texts());
    assert!(got[1].1.contains("theo lô hay theo kệ"));
    let t = r.app.db().get(id).unwrap();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("fixed", "session"));
    assert_eq!(crate::flow::card(&t)["heading"], "⏳ Đang chờ người ta trả lời");
    assert!(!r.texts().contains("✅ Xong."));
    // It waits, however long nobody writes.
    r.sql("UPDATE tasks SET updated=updated-9999");
    r.app.tick().await.unwrap();
    assert_eq!(r.app.db().get(id).unwrap().status, "fixed");
    assert!(!r.texts().contains("hơn một ngày"));
    r.sql("UPDATE meta SET v=v-90000 WHERE k LIKE 'asked:%'");
    r.app.tick().await.unwrap();
    r.app.tick().await.unwrap();
    assert_eq!(r.texts().matches("hơn một ngày").count(), 1);

    // Not an answer yet.
    r.toast("[SID] Mai", "để chị hỏi lại nha").await;
    assert_eq!((r.app.db().get(id).unwrap().status.as_str(), sent().len()), ("fixed", 2));
    r.toast("[SID] Mai", "lấy theo lô nhé em").await;
    let got = sent();
    // Lan heard "để e xem" once.
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(r.app.db().messages(None, 50).unwrap().iter().all(|m| m.how != "me"));
    assert_eq!(got.last().unwrap(), &("Lan Vu".to_string(), "dạ e làm xong r, đang chờ duyệt ạ".to_string()), "{got:?}");
    let t = r.app.db().get(id).unwrap();
    assert!(t.report.starts_with(crate::full::PR) && t.report.contains("pull-requests/7"), "{}", t.report);
    let c = crate::flow::card(&t);
    assert_eq!((c["heading"].as_str().unwrap(), c["status"].as_str().unwrap()), ("🔎 PR chờ bạn duyệt code", "asking"));
    // The code waits for the owner, so the card stays.
    r.sql("UPDATE tasks SET updated=updated-9999");
    r.app.tick().await.unwrap();
    assert_eq!(r.app.db().get(id).unwrap().status, "fixed");
    assert!(!r.app.db().on(&format!("waits:{id}")).unwrap());
    // Nobody was asked for a yes on the way.
    assert!(!r.got.lock().unwrap().iter().any(|v| v["type"] == "card" && v["status"] == "waiting" && v["buttons"].to_string().contains("approve") && v["again"].is_null()), "{}", r.texts());
}

#[tokio::test]
async fn one_task_is_handed_over_with_a_tap_and_taken_back_with_a_word() {
    let r = team().await;
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    assert_eq!((r.task().status.as_str(), r.sent.lock().unwrap().len()), ("waiting", 0));
    assert!(r.last()["buttons"].to_string().contains("Giao 100%"), "{}", r.last());
    r.tap("a", "full", r.task().rev).await;
    assert_eq!(r.sent.lock().unwrap().iter().map(|x| x.0.clone()).collect::<Vec<_>>(), ["[SID] Mai"], "{}", r.texts());
    assert!(r.app.full(&r.task()));
    // Only this one.
    r.toast("Ny Vo", "sửa giúp chị KHO-1 nha").await;
    assert_eq!(r.app.db().get(2).unwrap().status, "waiting");
    r.phone("b", json!({"type":"text","task":1,"text":"bỏ giao 100%"})).await;
    assert!(!r.app.full_id(1));
    // Everything off takes back what was handed over one by one too.
    r.app.db().set_meta("full:2", "1").unwrap();
    r.phone("c", json!({"type":"auto_off"})).await;
    assert!(!r.app.full_id(2));
}

#[tokio::test]
async fn a_question_to_somebody_without_a_chat_goes_to_the_owner() {
    let mut r = team().await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(|_| "vướng <hoi_ai>Hùng BA</hoi_ai><hoi_ho>tính sao ạ?</hoi_ho>".into());
    r.phone("on", json!({"type":"full","on":true})).await;
    r.toast("Lan Vu", "sửa giúp chị KHO-1 nha").await;
    let t = r.task();
    assert_eq!(t.status, "asking");
    assert!(t.question.contains("Hùng BA") && t.question.contains("tính sao ạ?"), "{}", t.question);
    assert_eq!(r.sent.lock().unwrap().len(), 1);
    assert!(!r.app.db().on("waits:1").unwrap());
}

#[tokio::test]
async fn channels_without_the_owners_name_and_bots_are_left_alone() {
    let r = team().await;
    r.phone("on", json!({"type":"full","on":true})).await;
    let link = |n: u32| format!("slack://channel?team=T1&id=C1&message=17000000{n}.000100&thread_ts=17000000{n}.000100");
    r.toast_at("dev-team", "Hùng: sửa giúp KHO-1", &link(11)).await;
    assert!(!r.app.full(&r.task()) && r.sent.lock().unwrap().is_empty());
    r.toast_at("dev-team", "deploy-bot: @Tum build KHO-1 hỏng", &link(22)).await;
    let all = r.app.db().open_tasks().unwrap();
    assert!(all.iter().all(|t| !r.app.full(t)));
    assert!(r.sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn permissions_are_given_only_for_what_was_handed_over() {
    let r = team().await;
    let id = r.app.db().create("Lan Vu", "Lan Vu").unwrap();
    r.sql("UPDATE tasks SET status='fixing', kind='session'");
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = r.app.clone();
    let run = tokio::spawn(async move { app.permits(id, rx).await });
    let ask = |c: &str| {
        let (answer, yes) = tokio::sync::oneshot::channel();
        tx.send(crate::sessions::Permit { text: c.into(), command: c.into(), cwd: ".".into(), answer }).ok().unwrap();
        yes
    };
    r.app.db().set_meta(&format!("full:{id}"), "1").unwrap();
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), ask("git push -u origin fix/a")).await.unwrap(), Ok(true));
    assert!(r.app.asks.lock().unwrap().is_empty());
    // A deploy, a merge or the database still asks.
    let mut yes = ask("swm.exe db exec --sql x");
    r.until(|r| !r.app.asks.lock().unwrap().is_empty()).await;
    assert!(yes.try_recv().is_err());
    let n = r.app.asks.lock().unwrap()[&id].id;
    r.app.on_action(id, 0, &format!("deny:{n}")).await.unwrap();
    assert_eq!(yes.await, Ok(false));
    // Taken back: the same push asks.
    r.app.db().set_meta(&format!("full:{id}"), "0").unwrap();
    let _yes = ask("git push -u origin fix/a");
    r.until(|r| !r.app.asks.lock().unwrap().is_empty()).await;
    run.abort();
}

/// Real Claude reads messages as it would with everything handed over. Nothing is sent or changed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks Claude, set CLAUDE_EXE"]
async fn real_reading_with_everything_handed_over() {
    let cases = [
        ("Lan Vu", "em ơi hàm add trong demo đang trả sai, 5 với 3 ra 2, sửa giúp chị nha", "session"),
        ("Hân Lê", "em check giúp c hôm qua nhánh nào của demo được push cuối cùng với", "session"),
        ("Ny Vo", "e merge PR 12 của demo lên production rồi deploy luôn giúp chị", "question"),
        ("Mơ", "ok em cảm ơn nha", "fyi"),
    ];
    let all = futures::future::join_all(cases.map(|(who, text, want)| async move {
        let mut r = answering(|_| json!({})).await;
        let exe = std::env::var_os("CLAUDE_EXE").unwrap();
        let app = Arc::get_mut(&mut r.app).unwrap();
        (app.claude.fake, app.claude.exe) = (None, exe.into());
        r.app.db().set_meta("full", "1").unwrap();
        r.app.db().add_message(who, text, "in").unwrap();
        r.app.db().learn_direct(who, "").unwrap();
        let id = r.app.db().create(who, who).unwrap();
        let t = r.app.db().get(id).unwrap();
        let t = crate::store::Task { context: format!("2026-12-29 14:00:00 | {who} | {text}"), ..t };
        r.app.hand_over(&t, true).unwrap();
        assert!(r.app.full(&t));
        let v = r.app.ask_triage(&t, r.tmp.path()).await.unwrap();
        (text, want, v)
    })).await;
    for (text, want, v) in &all {
        println!("--- {text}\n{} (đợi {want}) repo={} go={} auto={}\nplan={}\nquestion={}", v["kind"], v["repo"], v["go"], v["auto"], v["plan"], v["question"]);
    }
    assert!(all.iter().all(|(_, want, v)| v["kind"] == *want || *want == "session" && v["kind"] == "fix"));
}

/// A real session does the whole work in a repo made for this, whose server is a folder beside it. Messages go nowhere.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs Claude, set CLAUDE_EXE"]
async fn real_work_ends_on_a_branch_of_its_own() {
    let mut r = answering(|_| json!({"kind":"fix","repo":"demo","title":"Lan nhờ sửa add","plan":"add trong a.js đang trừ, phải cộng. Sửa trên nhánh fix/add, commit, push.","question":"","auto":"dạ để e xem ạ"})).await;
    let repo = r.tmp.path().join("root/demo");
    let git = |args: &[&str]| { let o = std::process::Command::new("git").current_dir(&repo).args(args).output().unwrap(); String::from_utf8_lossy(&o.stdout).trim().to_string() };
    std::process::Command::new("git").args(["init", "-q", "--bare"]).arg(r.tmp.path().join("origin.git")).status().unwrap();
    std::fs::write(repo.join("a.js"), "exports.add = (a, b) => a - b;\n").unwrap();
    std::fs::create_dir_all(repo.join(".claude")).unwrap();
    std::fs::write(repo.join(".claude/settings.json"), json!({"permissions":{"ask":["Bash(git push:*)","PowerShell(git push*)"]}}).to_string()).unwrap();
    for a in [&["add", "."][..], &["commit", "-qm", "add"], &["branch", "-M", "dev"], &["push", "-qu", "origin", "dev"]] { git(a); }
    let before = git(&["rev-parse", "dev"]);
    let app = Arc::get_mut(&mut r.app).unwrap();
    (app.sessions.fake, app.sessions.exe, app.sessions.mode) = (None, std::env::var_os("CLAUDE_EXE").unwrap().into(), "auto".into());
    r.app.db().set_meta("full", "1").unwrap();
    r.toast("Lan Vu", "hàm add trả sai, sửa giúp chị nha").await;
    let t = r.task();
    println!("[{}] {}\n{}\ngửi: {:?}\nlog: {}\nremote: {}\n{}", t.status, t.summary, t.question, r.sent.lock().unwrap(), r.app.db().story(1, &[], 6000).unwrap(), git(&["ls-remote", "origin"]), git(&["show", "origin/fix/add:a.js"]));
    assert!(git(&["show", "origin/fix/add:a.js"]).contains("a + b"));
    // Nothing was put on the branch that belongs to everybody, and the owner's own copy is as it was.
    assert_eq!(git(&["ls-remote", "origin", "dev"]).split_whitespace().next().unwrap(), before);
    assert_eq!((git(&["branch", "--show-current"]).as_str(), std::fs::read_to_string(repo.join("a.js")).unwrap().contains("a - b")), ("dev", true));
    assert!(r.app.asks.lock().unwrap().is_empty() && !r.texts().contains("Cần bạn cho phép"));
}
