//! Tests: the assistant is not slower than the owner typing into the repo himself.
use crate::{
    claude::Mode,
    flow::{keeps_send, straight},
    jobs::{Lanes, REST_AFTER, SCREEN, only_reads, place_of, round_prompt, without_mark},
    store::Task,
    tests::{Rig, answering, rig},
};
use serde_json::json;
use std::{sync::{Arc, Mutex}, time::Duration};

/// What sessions were told. Tests run at the same time, so each one looks for its own words.
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn session(p: &str) -> String {
    SAID.lock().unwrap().push(p.into());
    if p.contains("cũng đang làm trong thư mục này") { "THẤY VIỆC BÊN CẠNH".into() } else { "đã xem xong".into() }
}

fn said(mark: &str) -> Vec<String> {
    SAID.lock().unwrap().iter().filter(|p| p.contains(mark)).cloned().collect()
}

fn reads(r: &Rig) -> usize {
    r.modes().iter().filter(|m| **m == Mode::Read).count()
}

/// A session job of the owner's, ready to start.
fn job(r: &Rig, title: &str, plan: &str) -> Task {
    let id = r.app.db().create("phone", "bạn").unwrap();
    r.sql(&format!("UPDATE tasks SET status='fixing',kind='session',repo='demo',title='{title}',context='{title}',plan='{plan}' WHERE id={id}"));
    r.app.db().get(id).unwrap()
}

#[tokio::test]
async fn a_run_that_waits_for_the_owner_gives_its_lane_and_place_up() {
    let l = Lanes::new(1);
    let a = l.take(1, 1, Some("demo".into())).await;
    let l2 = l.clone();
    let b = tokio::spawn(async move { l2.take(2, 1, Some("demo".into())).await });
    while l.counts().1 < 1 { tokio::time::sleep(Duration::from_millis(5)).await; }
    assert_eq!(l.status()[&2]["why"], "Chờ việc #1 đang làm ở demo");
    let rest = l.rest(a.ticket(), true);
    let b = tokio::time::timeout(Duration::from_secs(2), b).await.expect("started beside it").unwrap();
    let s = l.status();
    assert_eq!((s[&1]["state"].as_str(), s[&1]["rest"].as_bool(), s[&1]["why"].as_str()), (Some("run"), Some(true), Some("Chờ bạn bấm Cho phép")));
    assert_eq!((l.beside(2), l.beside(1)), (vec![1], vec![2]));
    // The answer lets it go on at once, so two run where one may, and the board says so.
    l.waited(a.ticket(), Duration::from_secs(5));
    drop(rest);
    assert_eq!(l.counts(), (2, 0, 1));
    assert!(l.status()[&1]["rest"].is_null());
    assert_eq!(a.times().1, Duration::from_secs(5));
    // Nobody else starts until there is room again.
    let l3 = l.clone();
    let c = tokio::spawn(async move { l3.take(3, 3, None).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(l.status()[&3]["why"].as_str().unwrap().contains("2/1 việc đang chạy"), "{:?}", l.status());
    drop((a, b));
    tokio::time::timeout(Duration::from_secs(2), c).await.expect("room again").unwrap();
}

/// 12:00:28 a job was ordered, 12:26:24 it began: another one in the same repo waited 23 minutes for "Cho phép".
/// Now the second one starts at once, works in its own worktree, and the first hears of it once.
#[tokio::test]
async fn a_second_job_in_the_same_repo_starts_while_the_first_waits_for_the_owner() {
    let mut r = rig("fyi").await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(session);
    let one = job(&r, "việc một", "XIN QUYỀN tạo task");
    let two = job(&r, "việc hai", "xem màn đơn");
    let first = r.app.fix(one);
    let then = async {
        r.until(|r| r.app.asks.lock().unwrap().contains_key(&1)).await;
        r.app.fix(two).await.unwrap();
        let t = r.app.db().get(2).unwrap();
        assert!(t.summary.contains("THẤY VIỆC BÊN CẠNH"), "{}", t.summary);
        let seen = said("việc một");
        assert!(seen.iter().any(|p| p.contains("#1 (việc một)") && p.contains("BẮT BUỘC") && p.contains("git worktree add")
            && p.contains("không checkout, switch, stash, reset hay clean")), "{seen:?}");
        // The first was told of the second while it waited, and only once.
        assert_eq!(r.app.db().meta("beside:1").unwrap().as_deref(), Some("2"));
        let t2 = r.app.db().get(2).unwrap();
        let again = r.app.lanes().take(2, 1, place_of(&t2)).await;
        assert!(!r.app.tell_beside(1));
        let three = job(&r, "việc ba", "xem log");
        let third = r.app.lanes().take(3, 1, place_of(&three)).await;
        assert!(r.app.tell_beside(1));
        assert!(!r.app.tell_beside(1));
        assert_eq!(r.app.db().meta("beside:1").unwrap().as_deref(), Some("2\n3"));
        drop((again, third));
        r.until(|r| r.app.lanes().status()[&1]["rest"] == true).await;
        let s = r.app.lanes().status();
        assert_eq!((s[&1]["rest"].as_bool(), s[&1]["why"].as_str()), (Some(true), Some("Chờ bạn bấm Cho phép")));
        let n = r.app.asks.lock().unwrap()[&1].id;
        r.app.on_action(1, 0, &format!("allow:{n}")).await.unwrap();
    };
    let (done, ()) = tokio::join!(first, then);
    done.unwrap();
    let state = |id| r.app.db().get(id).unwrap().status;
    assert_eq!(state(1), "fixed");
    assert_eq!(state(2), "fixed");
    // The time of each run is in the open, and in no prompt.
    let line: String = r.app.db().0.query_row("SELECT detail FROM log WHERE task=1 AND action='thời gian'", [], |x| x.get(0)).unwrap();
    assert!(line.starts_with("xếp hàng ") && line.contains(" · chờ bạn ") && line.ends_with('s'), "{line}");
    assert!(!r.app.db().story(1, &[], 5000).unwrap().contains("thời gian"));
    let b = r.app.jobs_ask("job_board", &json!({})).await.unwrap();
    let j = b["jobs"].as_array().unwrap().iter().find(|j| j["task"] == 2).unwrap().clone();
    assert!(j["times"]["work"].is_u64() && j["times"]["owner"] == 0, "{j}");
}

#[tokio::test]
async fn a_look_up_is_in_nobodys_way() {
    let r = rig("fyi").await;
    let busy = r.app.lanes().take(99, 1, Some("demo#feat".into())).await;
    let t = Task { id: 5, kind: "session".into(), repo: "demo".into(), branch: "feat".into(), ..Default::default() };
    // Work on the same branch waits.
    assert!(tokio::time::timeout(Duration::from_millis(400), r.app.lane_for(&t)).await.is_err());
    r.app.db().set_meta("reads:5", "1").unwrap();
    let lane = tokio::time::timeout(Duration::from_secs(2), r.app.lane_for(&t)).await.expect("ran beside");
    assert!(r.app.lanes().beside(5).is_empty() && r.app.lanes().beside(99).is_empty());
    drop((lane, busy));
    assert!(only_reads("[chỉ đọc] xem log") && !only_reads("xem log [chỉ đọc]") && !only_reads("") && !only_reads("sửa log"));
    assert_eq!((without_mark("[chỉ đọc]  xem log"), without_mark("sửa log")), ("xem log".to_string(), "sửa log".to_string()));
}

#[tokio::test]
async fn triage_marks_a_look_up_and_the_owner_reads_the_plan_without_the_mark() {
    let r = answering(|p| {
        let plan = if p.contains("rồi sửa luôn đi") { "sửa lỗi đăng nhập" } else { "[chỉ đọc] tra log lỗi đăng nhập" };
        json!({"kind":"session","repo":"demo","plan":plan,"question":""})
    }).await;
    r.phone("a", json!({"type":"text","text":"xem giúp log lỗi đăng nhập"})).await;
    let t = r.task();
    assert_eq!((t.kind.as_str(), t.plan.as_str()), ("session", "tra log lỗi đăng nhập"));
    assert_eq!(r.app.db().meta("reads:1").unwrap().as_deref(), Some("1"));
    assert!(r.runs.lock().unwrap().iter().any(|(m, p)| *m == Mode::Read && p.contains("plan bắt đầu đúng bằng dấu \"[chỉ đọc]\"")));
    // New words of the owner may need changes, and the reading decides again.
    r.phone("b", json!({"type":"text","task":1,"text":"rồi sửa luôn đi"})).await;
    assert_eq!(r.task().plan, "sửa lỗi đăng nhập");
    assert_eq!(r.app.db().meta("reads:1").unwrap().as_deref(), Some(""));
}

#[test]
fn what_goes_straight_to_the_session() {
    let t = Task::default();
    let go = [
        "ok làm đi", "ok lam di", "sửa luôn chỗ đó đi", "k phải, ý là màn kia", "sai rồi, check lại hàm add", "chạy test lại giúp",
        "dùng enum thay cho string nhé", "thêm log vào chỗ catch", "fix luôn lỗi null ở màn chi tiết", "sua lai ham tinh tien",
        "không phải file đó, file kia", "đúng rồi, làm tiếp đi", "tiếp tục đi", "rename biến cho dễ đọc", "check xem api trả về gì",
        "sửa cả màn danh sách nữa", "viết thêm unit test", "commit đi", "tạo PR luôn", "chỗ đó dùng useMemo", "a xem lại giúp e cái validate", "ừ",
    ];
    let read = [
        "gửi anh ấy đi", "nhắn Lan là xong rồi", "trả lời chị ấy giúp em", "rep luôn đi", "tag @Lan vào", "gui cho a Trong",
        "nhắc tôi lúc 3h", "hẹn 4h họp", "nhớ là repo này dùng pnpm", "thôi khỏi làm", "khoan đã", "dừng lại", "đợi a chút",
        // Without accents "cho" may be "chờ", and "dung" may be "dừng": in doubt, read first.
        "cho a xiu", "sua luon cho do di", "dung roi lam tiep di",
        "merge vào dev đi", "deploy lên staging", "xoá nhánh cũ đi", "xóa nhánh cũ đi", "push lên đi", "gộp với việc #12", "giao 100% luôn",
        "làm bên repo shop-api", "đính kèm C:\\build\\app.apk", "bỏ phần đó đi", "hủy đi", "slack báo lỗi gì", "post vào kênh dev", "ok sửa đi, gui a Lan nhe", "",
    ];
    assert!(go.len() + read.len() >= 40);
    for p in go {
        assert!(straight(p, &t), "đi thẳng: {p}");
    }
    for p in read {
        assert!(!straight(p, &t), "đọc trước: {p}");
    }
    // An answer that waits to be sent is the owner's to decide on first.
    assert!(!straight("ok làm đi", &Task { draft: "dạ xong ạ".into(), ..Default::default() }));
    assert!(!straight("ok làm đi", &Task { file: "C:\\a.apk".into(), ..Default::default() }));
    // Thanks for finished work is no work. To a question the session asked, it is the answer.
    let done = Task { status: "fixed".into(), ..Default::default() };
    let asked = Task { status: "asking".into(), ..Default::default() };
    for p in ["ok", "oke", "okê", "ừ", "uh", "cảm ơn", "cam on", "thanks", "tốt", "ngon", "hay", "đã xem", "ok cảm ơn", "ừ ngon", "ok nhé", "cảm ơn em nhiều", "Ok!"] {
        assert!(!straight(p, &done), "đã xong, chỉ là cảm ơn: {p}");
        assert!(straight(p, &asked), "trả lời câu hỏi: {p}");
    }
    for p in ["ok sửa thêm màn kia", "tốt, giờ thêm test", "ngon, check lại hàm add"] {
        assert!(straight(p, &done), "việc mới: {p}");
    }
}

#[test]
fn sessions_of_one_repo_have_a_place_each_and_one_branch_is_one_place() {
    let s = |id: i64, branch: &str| Task { id, kind: "session".into(), repo: "demo".into(), branch: branch.into(), ..Default::default() };
    assert_eq!((place_of(&s(7, "")), place_of(&s(8, "feat"))), (Some("demo#việc 7".to_string()), Some("demo#feat".to_string())));
    assert_eq!(place_of(&Task { kind: "session".into(), ..Default::default() }), None);
    assert_eq!(place_of(&Task { kind: "desktop".into(), ..Default::default() }).as_deref(), Some(SCREEN));
}

#[tokio::test]
async fn two_sessions_of_one_repo_run_together_and_two_on_one_branch_wait() {
    let l = Lanes::new(3);
    let s = |id: i64, branch: &str| place_of(&Task { id, kind: "session".into(), repo: "demo".into(), branch: branch.into(), ..Default::default() });
    let quick = Duration::from_secs(2);
    let a = tokio::time::timeout(quick, l.take(1, 1, s(1, ""))).await.expect("first");
    let b = tokio::time::timeout(quick, l.take(2, 1, s(2, ""))).await.expect("same repo, together");
    let c = tokio::time::timeout(quick, l.take(3, 1, s(3, "feat"))).await.expect("a branch of its own");
    let l2 = l.clone();
    let d = tokio::spawn(async move { l2.take(4, 1, s(4, "feat")).await });
    while l.counts().1 < 1 { tokio::time::sleep(Duration::from_millis(5)).await; }
    let st = l.status();
    assert_eq!((st[&4]["state"].as_str(), st[&4]["why"].as_str()), (Some("queue"), Some("Chờ việc #3 đang làm ở demo · feat")));
    assert_eq!((st[&1]["place"].as_str(), st[&3]["place"].as_str()), (Some("demo · việc 1"), Some("demo · feat")));
    // All of them share the main copy of the folder.
    let mut near = l.beside(1);
    near.sort();
    assert_eq!(near, [2, 3]);
    drop(c);
    let d = tokio::time::timeout(quick, d).await.expect("its turn").unwrap();
    assert_eq!(l.counts(), (3, 0, 3));
    drop((a, b, d));
}

#[tokio::test]
async fn a_step_on_the_screen_keeps_the_screen_while_the_owner_decides() {
    let l = Lanes::new(1);
    let a = l.take(1, 1, Some(SCREEN.into())).await;
    let rest = l.rest(a.ticket(), false);
    let l2 = l.clone();
    let screen = tokio::spawn(async move { l2.take(2, 1, Some(SCREEN.into())).await });
    // The count is given up, so a job elsewhere starts.
    let other = tokio::time::timeout(Duration::from_secs(2), l.take(3, 1, None)).await.expect("the lane is free");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(l.status()[&2]["why"], "Chờ việc #1 ở màn hình, việc đó đang chờ bạn bấm Cho phép");
    drop((rest, other, a));
    tokio::time::timeout(Duration::from_secs(2), screen).await.expect("the screen is free").unwrap();
}

/// The same through the owner's answer: a desktop job keeps the screen, a session gives its place up.
#[tokio::test]
async fn waiting_for_the_owner_keeps_the_screen_of_a_desktop_job() {
    let r = rig("fyi").await;
    r.app.db().set_meta("jobs_max", "1").unwrap();
    let id = r.app.db().create("phone", "bạn").unwrap();
    r.sql(&format!("UPDATE tasks SET kind='desktop',status='fixing' WHERE id={id}"));
    let t = r.app.db().get(id).unwrap();
    let lane = r.app.lane_for(&t).await;
    let (yes, answer) = tokio::sync::oneshot::channel::<bool>();
    let wait = r.app.owner_answer(id, answer);
    let meanwhile = async {
        tokio::time::sleep(REST_AFTER + Duration::from_millis(200)).await;
        assert_eq!(r.app.lanes().status()[&id]["rest"], true);
        let screen = Task { id: 77, kind: "desktop".into(), ..Default::default() };
        assert!(tokio::time::timeout(Duration::from_millis(600), r.app.lane_for(&screen)).await.is_err());
        let work = Task { id: 78, kind: "work".into(), ..Default::default() };
        let w = tokio::time::timeout(Duration::from_secs(2), r.app.lane_for(&work)).await.expect("the lane is free");
        drop(w);
        yes.send(true).unwrap();
    };
    let ((got, rested), ()) = tokio::join!(wait, meanwhile);
    assert_eq!((got.ok(), rested), (Some(true), true));
    drop(lane);
}

#[test]
fn only_unfinished_work_keeps_send_when_done() {
    assert!(keeps_send("asking", true));
    assert!(!keeps_send("asking", false) && !keeps_send("fixed", true) && !keeps_send("waiting", true) && !keeps_send("fixed", false));
}

/// A question that only asked whether the session in a ruled repo may do the plan.
async fn ruled() -> Rig {
    let mut r = answering(|_| json!({"kind":"fix","repo":"demo","plan":"thêm popup","question":""})).await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(session);
    std::fs::write(r.tmp.path().join("root/demo/CLAUDE.md"), "Nhánh: <SPRINT>/<KEY>").unwrap();
    r.toast("Hân Lê", "thêm popup giúp c").await;
    let t = r.task();
    assert_eq!((t.status.as_str(), t.kind.as_str()), ("asking", "question"));
    assert_eq!(r.app.db().meta("ready:1").unwrap(), Some(format!("session|demo|{}", t.rev)));
    r
}

#[tokio::test]
async fn yes_to_a_ready_question_starts_the_session_without_reading_again() {
    let r = ruled().await;
    let before = reads(&r);
    r.tap("a", "approve", r.task().rev).await;
    r.until(|r| r.task().status == "fixed").await;
    assert_eq!(reads(&r), before);
    let t = r.task();
    assert_eq!((t.kind.as_str(), t.repo.as_str()), ("session", "demo"));
    assert_eq!(r.app.db().owner_did(1, "duyệt plan").unwrap().len(), 1);
    assert_eq!(r.app.db().meta("ready:1").unwrap().as_deref(), Some(""));
    assert!(said("thêm popup").iter().any(|p| p.contains("Chủ đã đồng ý sau khi được hỏi")));
}

#[tokio::test]
async fn yes_after_a_change_is_read_again() {
    let r = ruled().await;
    let before = reads(&r);
    // Something else moved the task on since the question was made.
    r.sql("UPDATE tasks SET rev=rev+1 WHERE id=1");
    r.tap("a", "approve", r.task().rev).await;
    r.until(|r| r.task().status == "fixed").await;
    assert_eq!(reads(&r), before + 1);
    assert_eq!(r.task().kind, "session");
}

#[tokio::test]
async fn the_second_round_brings_only_what_is_new() {
    let mut r = rig("fyi").await;
    let home = r.tmp.path().join("home");
    {
        let app = Arc::get_mut(&mut r.app).unwrap();
        app.sessions.fake = Some(session);
        app.home = home.clone();
    }
    let t = job(&r, "VÒNG-MỘT xem màn đơn hàng", "VÒNG-MỘT đọc màn đơn hàng");
    r.app.fix(t).await.unwrap();
    assert_eq!(r.task().status, "fixed");
    let first = said("VÒNG-MỘT");
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("Tạo nhánh, commit, PR thì theo đúng quy tắc"));
    // The conversation is kept on this computer, so the session still has the first prompt.
    let sid = r.app.db().meta("session:1").unwrap().unwrap();
    let real = r.app.db().sessions().unwrap().into_iter().find(|x| x[0] == sid).unwrap()[1].clone();
    std::fs::create_dir_all(home.join(".claude/projects/p")).unwrap();
    std::fs::write(home.join(format!(".claude/projects/p/{real}.jsonl")), "{}\n").unwrap();
    assert_eq!(r.app.db().meta("prompted:1").unwrap().as_deref(), Some(real.as_str()));
    let before = reads(&r);
    // An old "send when done" of the finished work does not send what the owner now asks about to anybody.
    r.app.db().set_meta("send:1", "1").unwrap();
    r.phone("b", json!({"type":"text","task":1,"text":"sửa luôn chỗ đó đi, màn VÒNG-HAI"})).await;
    r.until(|r| r.task().status == "fixed" && !said("VÒNG-HAI").is_empty()).await;
    assert_eq!(r.app.db().meta("send:1").unwrap().as_deref(), Some("0"));
    // Not read first, and only the new words go in.
    assert_eq!(reads(&r), before);
    let second = said("VÒNG-HAI");
    let p = &second[0];
    assert!(p.starts_with("Làm tiếp việc này trong phiên này") && p.contains("<loi_chu_dan_moi>\nsửa luôn chỗ đó đi, màn VÒNG-HAI\n</loi_chu_dan_moi>"), "{p}");
    assert!(p.contains("tra_loi_slack, can_hoi, file_slack") && !p.contains("VÒNG-MỘT") && !p.contains("<viec_da_doi>") && !p.contains("Tạo nhánh, commit"), "{p}");
    assert!(p.chars().count() * 3 < first[0].chars().count());
    let times: i64 = r.app.db().0.query_row("SELECT count(*) FROM log WHERE task=1 AND action='thời gian'", [], |x| x.get(0)).unwrap();
    assert_eq!(times, 2);
}

#[test]
fn a_later_round_leaves_out_what_did_not_change() {
    let p = round_prompt("", "làm tiếp đi", "", "");
    assert!(p.contains("<loi_chu_dan_moi>\nlàm tiếp đi\n</loi_chu_dan_moi>") && !p.contains("<tin_moi>\n") && !p.contains("<viec_da_doi>"));
    assert!(round_prompt("kế hoạch mới", "", "10:00 | Lan | ok", "").contains("<viec_da_doi>\nkế hoạch mới\n</viec_da_doi>\n<tin_moi>\n10:00 | Lan | ok\n</tin_moi>"));
}
