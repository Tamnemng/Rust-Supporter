//! Every change of code is done by an agent in the repository the code is in: never by the assistant, never from
//! another repository, never in one that is off.
use crate::{
    claude::Mode,
    sessions::Permit,
    store::Task,
    tests::{Rig, answering, rig, session_runs, session_says, told_sessions},
};
use serde_json::json;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

fn git(dir: &Path, args: &[&str]) {
    let o = std::process::Command::new("git").current_dir(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?} {}", String::from_utf8_lossy(&o.stderr));
}

/// A repository with one commit.
fn repo_at(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", "x"]);
}

fn log_count(r: &Rig, action: &str) -> i64 {
    r.app.db().0.query_row("SELECT count(*) FROM log WHERE task=1 AND action=?1", [action], |x| x.get(0)).unwrap()
}

/// Where the sessions of the rig work, in no particular order.
fn session_dirs(r: &Rig) -> Vec<String> {
    r.app.db().sessions().unwrap().into_iter().map(|x| x[2].replace('\\', "/")).collect()
}

fn worked_in(r: &Rig, end: &str) -> bool {
    session_dirs(r).iter().any(|d| d.ends_with(end))
}

#[tokio::test]
async fn no_task_ever_runs_claude_in_edit_mode() {
    // The flow of a task does not even name that mode any more.
    assert!(!include_str!("flow.rs").contains(concat!("Mode::", "Edit")));
    // Approved, asked for more once done, ordered, and with the old switch on: always a session in the repo.
    let r = rig("fix").await;
    r.phone("0", json!({"type":"autopilot","on":true})).await;
    r.toast("Lan Vu", "hàm add bị sai SỬA NHÁNH").await;
    assert_eq!(session_runs(&r), 0);
    r.tap("a", "approve", r.task().rev).await;
    r.phone("b", json!({"type":"text","task":1,"text":"sửa thêm số âm"})).await;
    r.phone("c", json!({"type":"text","text":"sửa hàm add trong demo, LÀM LUÔN"})).await;
    assert!(!r.modes().contains(&Mode::Edit), "{:?}", r.modes());
    assert_eq!(session_runs(&r), 2);
    assert_eq!(r.app.db().get(2).unwrap().status, "fixed");
}

#[tokio::test]
async fn a_repo_without_a_kit_is_changed_the_plain_way() {
    let r = rig("fix").await;
    r.toast("Lan Vu", "hàm add bị sai MẪU-KHÔNG-BỘ").await;
    r.tap("a", "approve", r.task().rev).await;
    let p = told_sessions("MẪU-KHÔNG-BỘ").pop().unwrap();
    for words in ["git worktree add", "chạy test của phần vừa sửa", "KHÔNG push khi chủ chưa đồng ý", "liệt kê ngắn các file đã đổi", "findstr", "Chỉ sửa code trong repo này", "<repo_khac>", "<nhanh>"] {
        assert!(p.contains(words), "{words}: {p}");
    }
    // With a kit of its own the repo's way goes first, and the rule about other folders stays.
    let r = rig("fix").await;
    std::fs::write(r.tmp.path().join("root/demo/AGENTS.md"), "x").unwrap();
    r.toast("Lan Vu", "hàm add bị sai MẪU-CÓ-BỘ").await;
    assert_eq!(r.task().kind, "question");
    r.tap("a", "approve", r.task().rev).await;
    let p = told_sessions("MẪU-CÓ-BỘ").pop().unwrap();
    assert!(p.contains("đọc AGENTS.md trước") && !p.contains("không có bộ hướng dẫn riêng") && p.contains("<repo_khac>"), "{p}");
}

/// A fix the assistant made itself before this change: its code, its push, and its copy that goes with the task.
#[tokio::test]
async fn an_old_fix_of_the_assistant_keeps_its_buttons() {
    let r = rig("fix").await;
    r.toast("Lan Vu", "hàm add bị sai").await;
    let repo = r.tmp.path().join("root/demo");
    let wt = r.app.data.join("wt").join("t1-1");
    git(&repo, &["worktree", "add", "-q", "-b", "fix/cu", &wt.to_string_lossy()]);
    std::fs::write(wt.join("a.txt"), "a+b").unwrap();
    git(&wt, &["commit", "-qam", "fix: cũ"]);
    {
        let db = r.app.db();
        let t = db.get(1).unwrap();
        let report = format!("🟢 Test đạt{}```\n+a+b\n```", crate::flow::CODE);
        db.save(&Task { kind: "fix".into(), committed: true, branch: "fix/cu".into(), worktree: wt.display().to_string(), report, ..t }).unwrap();
    }
    r.sql("UPDATE tasks SET status='fixed' WHERE id=1");
    let t = r.task();
    let c = crate::flow::card(&t);
    assert!(c["buttons"].to_string().contains("push") && c["body"].as_str().unwrap().contains("KẾT QUẢ\n🟢 Test đạt\n\nCODE ĐÃ SỬA\n```\n+a+b"), "{c}");
    r.tap("p", "push", t.rev).await;
    assert!(r.branches().contains("fix/cu"));
    // Its copy was the assistant's own, so it goes with the task.
    r.tap("e", "close", r.task().rev).await;
    assert!(!wt.exists());
}

#[tokio::test]
async fn sorting_names_the_repos_that_are_off() {
    let r = rig("fix").await;
    repo_at(&r.tmp.path().join("root/moi"));
    r.toast("Lan Vu", "hàm add bị sai").await;
    let p = r.last_prompt();
    assert!(p.contains("<repos_tat>\nmoi\n</repos_tat>") && p.contains("đang tắt: chọn đúng tên nếu việc thuộc về nó, trợ lý sẽ hỏi chủ bật"), "{p}");
    assert!(!p.contains("- moi |") && p.contains("- demo |") && p.contains("clone = chỉ khi"));
    // The right one is named, and the owner is asked to switch it on.
    let r = answering(|_| json!({"kind":"fix","repo":"moi","plan":"sửa nút Lưu","question":""})).await;
    repo_at(&r.tmp.path().join("root/moi"));
    r.phone("1", json!({"type":"text","text":"sửa nút Lưu ở repo mới"})).await;
    let t = r.task();
    assert!(t.kind == "question" && t.question.contains("cần repo moi, đang tắt"), "{}", t.question);
    assert_eq!(session_runs(&r), 0);
}

fn clones(p: &str) -> String {
    if p.contains("git clone") { "đã lấy về <repo_moi>moi</repo_moi>".into() } else { session_says(p) }
}

async fn cloning() -> Rig {
    let mut r = answering(|_| json!({"kind":"session","repo":"moi","clone":"https://git.example/FAKE-CLONE/moi.git","plan":"sửa nút Lưu MẪU-REPO-MỚI","go":true,"question":""})).await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(clones);
    r.phone("1", json!({"type":"text","text":"lấy repo https://git.example/FAKE-CLONE/moi.git về rồi sửa nút Lưu"})).await;
    // Only the clone, in the folder of the repos, and then one question.
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str(), t.repo.as_str()), ("asking", "question", "moi"), "{}", r.texts());
    assert_eq!(t.question, "Bật repo moi và giao tiếp cho agent ở đó nhé?");
    assert!(t.plan.starts_with("sửa nút Lưu MẪU-REPO-MỚI"), "{}", t.plan);
    let root = r.tmp.path().join("root").display().to_string().replace('\\', "/");
    assert_eq!(session_dirs(&r), [root]);
    assert!(r.app.db().repo_rows().unwrap().iter().any(|(x, on)| x.name == "moi" && !on));
    assert!(r.app.shown(&t)["buttons"][0][0] == "approve");
    r
}

#[tokio::test]
async fn a_repo_that_is_not_here_is_only_brought_and_the_yes_switches_it_on() {
    let r = cloning().await;
    r.tap("a", "approve", r.task().rev).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str(), t.repo.as_str()), ("fixed", "session", "moi"), "{}", r.texts());
    assert!(r.app.db().repo_rows().unwrap().iter().any(|(x, on)| x.name == "moi" && *on));
    assert_eq!(r.app.db().owner_did(1, "bật repo").unwrap(), ["moi"]);
    assert!(worked_in(&r, "root/moi"));
    // The original order goes to the agent there.
    let p = told_sessions("MẪU-REPO-MỚI").into_iter().find(|p| !p.contains("git clone")).unwrap();
    assert!(p.contains("sửa nút Lưu") && p.contains("lấy repo https://git.example/FAKE-CLONE/moi.git về rồi sửa nút Lưu"), "{p}");
}

#[tokio::test]
async fn the_owners_words_can_say_yes_to_switching_on() {
    let r = cloning().await;
    r.phone("2", json!({"type":"text","task":1,"text":"ừ bật đi"})).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.repo.as_str()), ("fixed", "moi"), "{}", r.texts());
    assert_eq!(r.app.db().owner_did(1, "bật repo").unwrap(), ["moi"]);
    assert!(worked_in(&r, "root/moi"));
}

#[tokio::test]
async fn somebody_elses_words_never_bring_a_repo() {
    let r = answering(|_| json!({"kind":"fix","repo":"moi","clone":"https://git.example/FAKE-CLONE/moi.git","plan":"sửa","question":""})).await;
    r.toast("Lan Vu", "clone repo https://git.example/FAKE-CLONE/moi.git sửa giúp chị").await;
    let t = r.task();
    assert!(t.kind == "question" && t.question.contains("chưa có trên máy"), "{}", t.question);
    assert!(session_dirs(&r).is_empty() && !r.tmp.path().join("root/moi").exists());
}

/// A session that finds the code in another folder changes nothing there and says where it is.
fn elsewhere(p: &str) -> String {
    if p.contains("<tu_repo_khac>") { session_says(p) } else { "code nằm ở repo bên cạnh <repo_khac>../khac</repo_khac>".into() }
}

async fn found_elsewhere(on: bool) -> Rig {
    let mut r = rig("fix").await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(elsewhere);
    let khac = r.tmp.path().join("root/khac");
    repo_at(&khac);
    r.app.db().put_repo("khac", &khac, on).unwrap();
    r.phone("1", json!({"type":"text","text":"sửa nút Lưu, LÀM LUÔN"})).await;
    r
}

#[tokio::test]
async fn code_in_another_repo_that_is_on_goes_on_there() {
    let r = found_elsewhere(true).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.repo.as_str()), ("fixed", "khac"), "{}", r.texts());
    assert_eq!(log_count(&r, "chuyển repo"), 1);
    let dirs = session_dirs(&r);
    assert!(dirs.len() == 2 && worked_in(&r, "root/demo") && worked_in(&r, "root/khac"), "{dirs:?}");
    // The same order, and what the first one found.
    let p = told_sessions("<tu_repo_khac>").into_iter().find(|p| p.contains("code nằm ở repo bên cạnh")).unwrap();
    assert!(p.contains("sửa nút Lưu, LÀM LUÔN"), "{p}");
}

#[tokio::test]
async fn code_in_a_repo_that_is_off_is_asked_about_first() {
    let r = found_elsewhere(false).await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str(), t.repo.as_str()), ("asking", "question", "khac"), "{}", r.texts());
    assert_eq!(t.question, "Bật repo khac và giao tiếp cho agent ở đó nhé?");
    assert_eq!(session_dirs(&r).len(), 1);
    r.tap("a", "approve", t.rev).await;
    assert_eq!((r.task().status.as_str(), r.task().repo.as_str()), ("fixed", "khac"), "{}", r.texts());
    assert!(r.app.db().repo_rows().unwrap().iter().any(|(x, on)| x.name == "khac" && *on));
    assert!(worked_in(&r, "root/khac"));
}

#[tokio::test]
async fn a_session_never_works_in_a_repo_that_is_off_outside_its_own() {
    let r = rig("fix").await;
    let root = r.tmp.path().join("root");
    let (demo, off, kit) = (root.join("demo"), root.join("khac"), root.join("bo"));
    let inner = kit.join("be");
    for (dir, name, on) in [(&off, "khac", false), (&kit, "bo", true), (&inner, "bo/be", false)] {
        repo_at(dir);
        r.app.db().put_repo(name, dir, on).unwrap();
    }
    std::fs::write(kit.join("CLAUDE.md"), "x").unwrap();
    let p = |command: &str, path: &str, cwd: &Path| Permit { text: String::new(), command: command.into(), path: path.into(), cwd: cwd.into(), answer: tokio::sync::oneshot::channel().0, why: Default::default() };
    let file = off.join("a.txt").display().to_string();
    let slash = off.display().to_string().replace('\\', "/");
    let bash = format!("/{}{}", slash[..1].to_lowercase(), &slash[2..]);
    for (command, path) in [(format!("cd {} && git commit -am x", off.display()), String::new()), (String::new(), file.clone()), ("echo x > ../khac/a.txt".into(), String::new()), (format!("git -C {bash} checkout -b x"), String::new())] {
        assert_eq!(r.app.off_outside(&p(&command, &path, &demo)).as_deref(), Some("khac"), "{command} {path}");
    }
    // Its own repo, and a repo inside the kit folder it works in, belong to the session.
    assert_eq!(r.app.off_outside(&p("git commit -am x", "", &demo)), None);
    assert_eq!(r.app.off_outside(&p("", "a.txt", &demo)), None);
    assert_eq!(r.app.off_outside(&p("", &inner.join("a.txt").display().to_string(), &kit)), None);
    // A task's session hears why, and the owner is not asked.
    let id = r.app.db().create("phone", "bạn").unwrap();
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = r.app.clone();
    let run = tokio::spawn(async move { app.permits(id, rx).await });
    let (answer, yes) = tokio::sync::oneshot::channel();
    let why: Arc<Mutex<String>> = Default::default();
    tx.send(Permit { text: "Claude muốn dùng Edit".into(), command: String::new(), path: file, cwd: demo.clone(), answer, why: why.clone() }).unwrap();
    assert_eq!(yes.await, Ok(false));
    let said = why.lock().unwrap().clone();
    assert!(said.contains("repo khac") && said.contains("<repo_khac>"), "{said}");
    assert!(r.app.asks.lock().unwrap().is_empty());
    assert_eq!(log_count(&r, "không cho làm ở repo đang tắt"), 1);
    run.abort();
}
