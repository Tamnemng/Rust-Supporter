//! The steps of a session as the page of a job shows them, read from made-up records of Claude Code, and the code a
//! job changed, from small git repositories made here.
use crate::{sessions::{millis, new_id}, tests::{Rig, rig}};
use serde_json::{Value, json};
use std::{io::Write, path::{Path, PathBuf}, sync::Arc};

/// A rig whose home is its own, so that Claude's records it reads are the ones made here.
async fn here() -> Rig {
    let mut r = rig("fix").await;
    Arc::get_mut(&mut r.app).expect("nobody else has it yet").home = r.tmp.path().join("home");
    r
}

/// "2026-12-30T09:00:00.000Z" for milliseconds since 1970, as Claude Code writes its times.
fn iso(ms: i64) -> String {
    let (s, milli) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (days, rem) = (s.div_euclid(86400), s.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

/// The n-th second of a made-up morning.
const T0: i64 = 1_798_621_200_000;

fn at(n: i64) -> String {
    iso(T0 + n * 1000)
}

/// Claude's words and tools in one line of the record.
fn claude(n: i64, cwd: &Path, blocks: Value) -> Value {
    json!({"type":"assistant","uuid":format!("a{n}"),"timestamp":at(n),"cwd":cwd,"isSidechain":false,"message":{"role":"assistant","content":blocks}})
}

fn tool(n: i64, cwd: &Path, id: &str, name: &str, input: Value) -> Value {
    claude(n, cwd, json!([{"type":"tool_use","id":id,"name":name,"input":input}]))
}

fn result(n: i64, id: &str, text: &str, extra: Value) -> Value {
    json!({"type":"user","uuid":format!("r{n}"),"timestamp":at(n),"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":text}]},"toolUseResult":extra})
}

fn told(n: i64, text: &str) -> Value {
    json!({"type":"user","uuid":format!("u{n}"),"timestamp":at(n),"message":{"role":"user","content":text}})
}

/// A task with a session in `cwd`, and the record of that session, which is still empty.
fn session(r: &Rig, cwd: &Path) -> (i64, String, PathBuf) {
    let (sid, real) = (new_id(), new_id());
    let id = {
        let db = r.app.db();
        let id = db.create("Lan Vu", "Lan Vu").unwrap();
        db.save_session(&sid, &real, &cwd.to_string_lossy(), "sửa nút Lưu").unwrap();
        db.set_meta(&format!("session:{id}"), &sid).unwrap();
        id
    };
    r.sql(&format!("UPDATE tasks SET kind='session',status='fixing',repo='demo',plan='Đổi a-b thành a+b, chạy test' WHERE id={id}"));
    let dir = r.app.home.join(".claude/projects/demo");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{real}.jsonl"));
    std::fs::write(&file, "").unwrap();
    (id, sid, file)
}

fn add(file: &Path, lines: &[Value]) {
    let mut f = std::fs::OpenOptions::new().append(true).open(file).unwrap();
    for l in lines {
        writeln!(f, "{l}").unwrap();
    }
}

fn add_raw(file: &Path, text: &str) {
    std::fs::OpenOptions::new().append(true).open(file).unwrap().write_all(text.as_bytes()).unwrap();
}

async fn look(r: &Rig, v: Value) -> Value {
    r.app.trace(&v).await.unwrap()
}

fn kinds(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|x| format!("{}{}", x["k"].as_str().unwrap_or("upd"), x["tool"].as_str().map_or(String::new(), |t| format!(":{t}")))).collect()
}

fn repo(r: &Rig) -> PathBuf {
    r.tmp.path().join("root/demo")
}

#[test]
fn times_are_written_as_claude_writes_them() {
    assert_eq!(millis(&iso(T0 + 1234)), Some(T0 + 1234));
    assert_eq!(millis(&iso(1_709_164_800_000)), Some(1_709_164_800_000));
}

#[tokio::test]
async fn a_session_becomes_steps_and_goes_on_from_where_it_was() {
    let r = here().await;
    let cwd = repo(&r);
    let (id, _, file) = session(&r, &cwd);
    let a = cwd.join("src").join("a.rs");
    let prompt = format!("Đổi a-b thành a+b\n\n<loi_chu_dan>\nsửa nút Lưu giúp tôi\n</loi_chu_dan>\n<hoi_thoai_slack>\nkhách viết: số thẻ 4111 2222\n</hoi_thoai_slack>\n\n{}", "Quy tắc. ".repeat(400));
    add(&file, &[
        told(0, &prompt),
        claude(1, &cwd, json!([{"type":"thinking","thinking":"nghĩ thầm"},{"type":"text","text":"Tôi xem trước. <nhanh>fix/a</nhanh>"},{"type":"tool_use","id":"b1","name":"Bash","input":{"command":"npm test --token=abcdef1234567890xyz","description":"Chạy test"}}])),
        result(2, "b1", "ok\n2 passed", json!({"stdout":"ok\n2 passed","stderr":""})),
        claude(3, &cwd, json!([{"type":"tool_use","id":"r1","name":"Read","input":{"file_path":a}},{"type":"tool_use","id":"g1","name":"Grep","input":{"pattern":"fn add"}}])),
        result(4, "r1", "fn add() { BÊN TRONG FILE }", json!({})),
        result(5, "g1", "src/a.rs", json!({})),
        tool(6, &cwd, "e1", "Edit", json!({"file_path":a,"old_string":"fn add(a: i32, b: i32) -> i32 {\n    a - b\n}","new_string":"fn add(a: i32, b: i32) -> i32 {\n    a + b\n}"})),
        result(7, "e1", "đã sửa", json!({"filePath":a,"structuredPatch":[{"oldStart":3,"oldLines":3,"newStart":3,"newLines":3,"lines":[" fn add(a: i32, b: i32) -> i32 {","-    a - b","+    a + b"," }"]}]})),
        tool(8, &cwd, "t1", "TodoWrite", json!({"todos":[{"content":"Sửa add","status":"completed"},{"content":"Chạy test","status":"in_progress"}]})),
        result(9, "t1", "ok", json!({})),
        tool(10, &cwd, "bg", "Bash", json!({"command":"npm run dev","description":"Mở bản chạy thử","run_in_background":true})),
        result(11, "bg", "Command running in background with ID: bash_7", json!({"stdout":"","stderr":"","backgroundTaskId":"bash_7"})),
    ]);
    add_raw(&file, "{không phải json\n");
    add(&file, &[
        told(12, "<bash-notification><shell-id>bash_7</shell-id><status>completed</status><exit_code>0</exit_code></bash-notification>"),
        told(13, "Chủ vừa nhắn thêm khi bạn đang làm. Làm theo câu này; chỗ nào khác yêu cầu trước thì câu này thắng:\ndừng sau bước test"),
    ]);
    // Being written: it waits for its end.
    let half = claude(14, &cwd, json!([{"type":"text","text":"Xong phần sửa."}])).to_string();
    add_raw(&file, &half[..20]);

    let v = look(&r, json!({"task":id})).await;
    assert_eq!(kinds(&v), ["ask", "say", "run:Bash", "read:Read", "read:Grep", "edit:Edit", "todo", "run:Bash", "ask"], "{v}");
    let all = v["items"].as_array().unwrap();
    assert_eq!((&all[0]["who"], &all[0]["text"], &all[0]["said"], &all[0]["plan"]), (&json!("assistant"), &json!("Trợ lý giao việc"), &json!("sửa nút Lưu giúp tôi"), &json!("Đổi a-b thành a+b, chạy test")));
    assert!(all[1]["text"].as_str().unwrap().contains("Nhánh: fix/a") && !all[1]["text"].as_str().unwrap().contains('<'), "{}", all[1]);
    assert_eq!((&all[2]["state"], &all[2]["out"], &all[2]["note"], &all[2]["ms"]), (&json!("ok"), &json!("ok\n2 passed"), &json!("Chạy test"), &json!(1000)));
    assert!(!all[2]["cmd"].as_str().unwrap().contains("abcdef1234567890xyz"), "{}", all[2]["cmd"]);
    assert_eq!((&all[3]["what"], &all[3]["state"]), (&json!("src/a.rs"), &json!("ok")));
    assert_eq!(all[4]["what"], "“fn add”");
    let e = &all[5];
    assert_eq!((&e["path"], &e["rel"], &e["repo"], &e["add"], &e["del"], &e["state"]), (&json!("src/a.rs"), &json!("src/a.rs"), &json!("demo"), &json!(1), &json!(1), &json!("ok")));
    assert_eq!(e["hunks"], json!([{"at":3,"old":"fn add(a: i32, b: i32) -> i32 {\n    a - b\n}","new":"fn add(a: i32, b: i32) -> i32 {\n    a + b\n}"}]));
    assert_eq!(all[6]["items"], json!([{"text":"Sửa add","state":"completed"},{"text":"Chạy test","state":"in_progress"}]));
    assert_eq!((&all[7]["state"], &all[7]["shell"], &all[7]["back"]), (&json!("ok"), &json!("bash_7"), &json!(true)), "the notification ends it");
    assert_eq!((&all[8]["who"], &all[8]["text"]), (&json!("owner"), &json!("dừng sau bước test")));
    let said = v.to_string();
    for never in ["4111", "BÊN TRONG FILE", "nghĩ thầm", "Quy tắc. Quy tắc."] {
        assert!(!said.contains(never), "{never} in {said}");
    }
    // Changed on paper only: git has nothing uncommitted of it.
    assert_eq!(v["files"], json!([{"repo":"demo","code":"demo","path":"src/a.rs","add":1,"del":1,"committed":true,"secret":false}]));
    assert_eq!((&v["fresh"], &v["more"], &v["busy"], &v["now"], &v["folder"], &v["branch"]), (&json!(true), &json!(false), &json!(false), &Value::Null, &json!("demo"), &json!("main")));

    // Nothing new: nothing comes again.
    let cursor = v["cursor"].as_str().unwrap().to_string();
    let same = look(&r, json!({"task":id,"after":cursor})).await;
    assert_eq!((same["items"].as_array().unwrap().len(), &same["cursor"], &same["fresh"]), (0, &json!(cursor), &json!(false)));
    // The line is finished, and one more comes.
    add_raw(&file, &format!("{}\n", &half[20..]));
    add(&file, &[claude(15, &cwd, json!([{"type":"text","text":"Đã chạy test."}]))]);
    let next = look(&r, json!({"task":id,"after":cursor})).await;
    assert_eq!(next["items"].as_array().unwrap().iter().map(|x| x["text"].clone()).collect::<Vec<_>>(), [json!("Xong phần sửa."), json!("Đã chạy test.")]);
    assert_ne!(next["cursor"], json!(cursor));
    // A cursor of another session starts over from the end.
    let other = look(&r, json!({"task":id,"after":format!("{}:5", new_id())})).await;
    assert_eq!((&other["fresh"], other["items"].as_array().unwrap().len()), (&json!(true), 11));
}

#[tokio::test]
async fn a_result_after_the_cursor_updates_its_step_and_tells_what_runs() {
    let r = here().await;
    let cwd = repo(&r);
    let (id, sid, file) = session(&r, &cwd);
    r.app.sessions.occupy(&sid);
    add(&file, &[tool(1, &cwd, "b1", "PowerShell", json!({"command":"cargo test","description":"Chạy hai nhóm test"}))]);
    let v = look(&r, json!({"task":id})).await;
    assert_eq!((&v["busy"], &v["items"][0]["state"], &v["now"]["k"], &v["now"]["note"], &v["now"]["since"]), (&json!(true), &json!("run"), &json!("run"), &json!("Chạy hai nhóm test"), &json!(T0 + 1000)), "{v}");
    add(&file, &[result(30, "b1", "test result: FAILED", json!({"stdout":"test result: FAILED","stderr":"error: 1 test failed"})), told(31, "x")]);
    let next = look(&r, json!({"task":id,"after":v["cursor"]})).await;
    let u = &next["items"][0];
    assert_eq!((&u["id"], &u["upd"], &u["state"], &u["end"], &u["out"]), (&json!("b1"), &json!(true), &json!("ok"), &json!(T0 + 30_000), &json!("test result: FAILED\nerror: 1 test failed")), "{next}");
    // The owner said something after it: nothing runs, Claude is thinking.
    assert_eq!(next["now"]["k"], "think", "{next}");
    // A failed command, and a background one that has not ended.
    add(&file, &[
        tool(40, &cwd, "b2", "Bash", json!({"command":"exit 3"})),
        json!({"type":"user","uuid":"r41","timestamp":at(41),"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"b2","content":"Exit code 3","is_error":true}]}}),
        tool(42, &cwd, "b3", "Bash", json!({"command":"npm run dev","run_in_background":true})),
        result(43, "b3", "Command running in background with ID: bash_9", json!({"stdout":"","stderr":""})),
    ]);
    let more = look(&r, json!({"task":id,"after":next["cursor"]})).await;
    assert_eq!(more["items"].as_array().unwrap().iter().map(|x| x["state"].clone()).collect::<Vec<_>>(), [json!("bad"), json!("back")]);
    assert_eq!(more["now"]["k"], "think", "a background command is not what runs now");
    // Its end comes later, in a look of its own: the page finds the step by its shell.
    add(&file, &[told(50, "<task-notification><task-id>bash_9</task-id><status>failed</status></task-notification>")]);
    let end = look(&r, json!({"task":id,"after":more["cursor"]})).await;
    assert_eq!(end["items"], json!([{"id":"shell:bash_9","upd":true,"shell":"bash_9","state":"bad","end":T0 + 50_000}]));
}

#[tokio::test]
async fn a_big_record_is_read_from_its_end_and_further_back_on_asking() {
    let r = here().await;
    let cwd = repo(&r);
    let (id, _, file) = session(&r, &cwd);
    let words = "chữ ".repeat(150);
    let lines: Vec<Value> = (0..5000).map(|n| claude(n, &cwd, json!([{"type":"text","text":format!("câu {n} {words}")}]))).collect();
    add(&file, &lines);
    assert!(std::fs::metadata(&file).unwrap().len() > 3 << 20);
    let v = look(&r, json!({"task":id})).await;
    let all = v["items"].as_array().unwrap();
    assert_eq!((all.len(), &v["more"]), (300, &json!(true)));
    assert!(all[299]["text"].as_str().unwrap().starts_with("câu 4999 "));
    assert!(all[0]["text"].as_str().unwrap().starts_with("câu 4700 "), "{}", &all[0]["text"].as_str().unwrap()[..20]);
    let back = look(&r, json!({"task":id,"before":v["first"]})).await;
    let older = back["items"].as_array().unwrap();
    assert_eq!((older.last().unwrap()["text"].as_str().unwrap().split(' ').nth(1), &back["cursor"], &back["more"]), (Some("4699"), &Value::Null, &json!(true)));
}

#[tokio::test]
async fn secrets_and_the_screen_stay_covered() {
    let r = here().await;
    let cwd = repo(&r);
    let (id, _, file) = session(&r, &cwd);
    add(&file, &[
        claude(1, &cwd, json!([{"type":"text","text":"Mật khẩu cũ là password=hunter2 nhé"}])),
        tool(2, &cwd, "b1", "Bash", json!({"command":"curl -u bob:pa55word https://x.example/api"})),
        result(3, "b1", "token: ghp_abcdefghijklmnop1234", json!({"stdout":"token: ghp_abcdefghijklmnop1234","stderr":""})),
        tool(4, &cwd, "e1", "Write", json!({"file_path":cwd.join(".env"),"content":"KEY=sk-abcdefghijklmnopqrst\nDB=postgres://u:p@h/db"})),
        result(5, "e1", "ok", json!({"filePath":cwd.join(".env"),"structuredPatch":[{"oldStart":1,"oldLines":0,"newStart":1,"newLines":2,"lines":["+KEY=sk-abcdefghijklmnopqrst","+DB=x"]}]})),
        tool(6, &cwd, "e2", "Edit", json!({"file_path":cwd.join("appsettings.Production.json"),"old_string":"\"Pwd\": \"a\"","new_string":"\"Pwd\": \"BÍ MẬT\""})),
        tool(7, &cwd, "s1", "mcp__deskdive__desktop_act", json!({"action":{"text":{"value":"mã OTP 778899"}}})),
        tool(8, &cwd, "r1", "Read", json!({"file_path":cwd.join(".env")})),
        result(9, "r1", "KEY=sk-abcdefghijklmnopqrst", json!({})),
    ]);
    let v = look(&r, json!({"task":id})).await;
    let said = v.to_string();
    for never in ["hunter2", "pa55word", "ghp_abcdefghijklmnop1234", "sk-abcdefghijklmnopqrst", "BÍ MẬT", "778899"] {
        assert!(!said.contains(never), "{never} in {said}");
    }
    let all = v["items"].as_array().unwrap();
    assert!(all[0]["text"].as_str().unwrap().contains("password=•••"));
    assert_eq!((&all[2]["secret"], &all[2]["hunks"], &all[2]["add"]), (&json!(true), &json!([]), &json!(2)), "{}", all[2]);
    assert_eq!((&all[3]["secret"], &all[3]["hunks"]), (&json!(true), &json!([])));
    assert_eq!((&all[4]["k"], &all[4]["text"]), (&json!("screen"), &json!("Gõ chữ")));
    assert!(v["files"].as_array().unwrap().iter().all(|f| f["secret"] == true), "{}", v["files"]);
}

#[tokio::test]
async fn a_task_without_a_session_gives_nothing_and_strangers_get_nothing() {
    let r = here().await;
    let id = r.app.db().create("Lan Vu", "Lan Vu").unwrap();
    let v = look(&r, json!({"task":id})).await;
    assert_eq!((&v["items"], &v["files"], &v["cursor"], &v["now"]), (&json!([]), &json!([]), &json!(""), &Value::Null));
    assert_eq!(look(&r, json!({"task":id + 50})).await, json!({"gone":true}));
    // A session that answered somebody else on Slack, asked for by itself.
    let (sid, real) = (new_id(), new_id());
    {
        let db = r.app.db();
        db.save_session(&sid, &real, &repo(&r).to_string_lossy(), "Trả lời Hân: hỏi code").unwrap();
        db.set_meta("talk:Hân Lê", &sid).unwrap();
    }
    assert!(look(&r, json!({"sid":sid})).await["no"].is_string());
    assert!(look(&r, json!({"sid":real})).await["no"].is_string());
    assert!(look(&r, json!({"sid":new_id()})).await["no"].is_string(), "not on the owner's list");
    assert!(look(&r, json!({})).await["no"].is_string());
    // The task of that look-up may see it.
    let asked = r.app.db().create("Hân Lê", "Hân Lê").unwrap();
    assert_eq!(look(&r, json!({"task":asked})).await["sid"], json!(sid));
    // One of the owner's own sessions.
    let mine = new_id();
    r.app.db().save_session(&mine, &new_id(), &repo(&r).to_string_lossy(), "phiên của tôi").unwrap();
    assert_eq!(look(&r, json!({"sid":mine})).await["sid"], json!(mine));
}

fn git(dir: &Path, args: &[&str]) {
    let o = std::process::Command::new("git").current_dir(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

#[tokio::test]
async fn changes_are_the_sessions_first_with_the_rest_of_the_branch_apart() {
    let r = here().await;
    let cwd = repo(&r);
    std::fs::write(cwd.join("b.txt"), "một\nhai\n").unwrap();
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-qm", "b"]);
    git(&cwd, &["switch", "-q", "-c", "fix/x"]);
    std::fs::write(cwd.join("a.txt"), "a+b").unwrap();
    git(&cwd, &["commit", "-qam", "sửa add"]);
    std::fs::write(cwd.join("b.txt"), "một\nba\n").unwrap();
    std::fs::write(cwd.join("c.txt"), "hello\n").unwrap();
    std::fs::write(cwd.join(".env"), "KEY=sk-abcdefghijklmnopqrst\n").unwrap();
    // A second repo, beside the first, that the session also changed.
    let far = r.tmp.path().join("other");
    std::fs::create_dir_all(&far).unwrap();
    git(&far, &["init", "-q", "-b", "main"]);
    std::fs::write(far.join("o.txt"), "x\n").unwrap();
    git(&far, &["add", "."]);
    git(&far, &["commit", "-qm", "o"]);
    std::fs::write(far.join("o.txt"), "y\n").unwrap();

    let (id, _, file) = session(&r, &cwd);
    r.sql(&format!("UPDATE tasks SET branch='fix/x' WHERE id={id}"));
    add(&file, &[
        tool(1, &cwd, "e1", "Edit", json!({"file_path":cwd.join("a.txt"),"old_string":"a-b","new_string":"a+b"})),
        tool(2, &cwd, "e2", "Edit", json!({"file_path":"b.txt","old_string":"hai","new_string":"ba"})),
        tool(3, &cwd, "e3", "Edit", json!({"file_path":far.join("o.txt"),"old_string":"x","new_string":"y"})),
    ]);
    let v = r.app.changes(id).await.unwrap();
    let repos = v["repos"].as_array().unwrap();
    assert_eq!(repos.len(), 2, "{v}");
    let (a, b) = (&repos[0], &repos[1]);
    assert_eq!((&a["name"], &a["code"], &a["branch"], a["commits"].as_array().unwrap().len()), (&json!("demo"), &json!("demo"), &json!("fix/x"), 1), "{a}");
    assert_eq!(a["commits"][0]["subject"], "sửa add");
    let files: Vec<_> = a["files"].as_array().unwrap().iter().map(|f| (f["path"].as_str().unwrap(), f["status"].as_str().unwrap(), f["mine"] == true, f["committed"] == true)).collect();
    assert_eq!(files, [("a.txt", "M", true, true), ("b.txt", "M", true, false), (".env", "A", false, false), ("c.txt", "A", false, false)]);
    let one = |p: &str| a["files"].as_array().unwrap().iter().find(|f| f["path"] == p).unwrap().clone();
    assert!(one("a.txt")["diff"].as_str().unwrap().contains("+a+b") && one("b.txt")["diff"].as_str().unwrap().contains("+ba"));
    assert!(one("c.txt")["diff"].as_str().unwrap().contains("+hello"));
    assert_eq!((&one(".env")["secret"], &one(".env")["diff"]), (&json!(true), &json!("")));
    assert_eq!((&b["name"], &b["code"], &b["commits"], &b["files"][0]["path"], &b["files"][0]["mine"]), (&json!("other"), &json!(""), &json!([]), &json!("o.txt"), &json!(true)), "{b}");
    assert!(!v.to_string().contains("sk-abcdefghijklmnopqrst"));
    assert_eq!(r.app.changes(id + 50).await.unwrap(), json!({"gone":true}));
}

// ---- the demo ----

/// A session at work on a job of the demo, with every kind of step, in the demo's repo. It looks busy until the demo ends.
pub fn demo(r: &Rig, repo: &Path) {
    let id: i64 = rusqlite::Connection::open(r.tmp.path().join("data/t.db")).unwrap()
        .query_row("SELECT id FROM tasks WHERE title LIKE 'Thêm nút xuất Excel%'", [], |x| x.get(0)).unwrap();
    let (sid, real) = (new_id(), new_id());
    {
        let db = r.app.db();
        db.save_session(&sid, &real, &repo.to_string_lossy(), "Thêm nút xuất Excel").unwrap();
        db.set_meta(&format!("session:{id}"), &sid).unwrap();
    }
    r.app.sessions.occupy(&sid);
    let dir = r.app.home.join(".claude/projects/kho-vui");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{real}.jsonl"));
    // Seconds before now, so the times look like a morning of work.
    let start = crate::sessions::now() as i64 - 14 * 60_000;
    let when = |s: i64| iso(start + s * 1000);
    let p = |rel: &str| repo.join(rel.replace('/', "\\"));
    let say = |s: i64, text: &str| json!({"type":"assistant","uuid":format!("d{s}"),"timestamp":when(s),"cwd":repo,"message":{"role":"assistant","model":"claude-opus-4-5","content":[{"type":"text","text":text}],
        "usage":{"input_tokens":12,"cache_read_input_tokens":84_000 + s * 40,"cache_creation_input_tokens":2100,"output_tokens":300}}});
    let use_ = |s: i64, id: &str, name: &str, input: Value| json!({"type":"assistant","uuid":format!("d{s}"),"timestamp":when(s),"cwd":repo,"message":{"role":"assistant","content":[{"type":"tool_use","id":id,"name":name,"input":input}]}});
    let got = |s: i64, id: &str, text: &str, bad: bool, extra: Value| json!({"type":"user","uuid":format!("d{s}"),"timestamp":when(s),"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":text,"is_error":bad}]},"toolUseResult":extra});
    let out = |t: &str| json!({"stdout":t,"stderr":""});
    let lines = [
        json!({"type":"user","uuid":"d0","timestamp":when(0),"message":{"role":"user","content":"Thêm xuất Excel\n\n<loi_chu_dan>\nLàm nút xuất Excel cho báo cáo tồn, cần trước 17h\n</loi_chu_dan>\n<hoi_thoai_slack>\n</hoi_thoai_slack>\n\nViệc này do chủ giao từ điện thoại qua trợ lý."}}),
        say(5, "Tôi xem phần báo cáo tồn và trang tồn kho trước."),
        use_(8, "r1", "Read", json!({"file_path":p("tools/bao_cao.py")})), got(9, "r1", "…", false, json!({})),
        use_(10, "r2", "Read", json!({"file_path":p("src/routes/ton-kho.ts")})), got(11, "r2", "…", false, json!({})),
        use_(12, "g1", "Grep", json!({"pattern":"tonTheoKho","path":p("src")})), got(13, "g1", "src/db/ket-noi.ts", false, json!({})),
        use_(14, "g2", "Glob", json!({"pattern":"web/kho/*.js"})), got(15, "g2", "web/kho/form-luu.js", false, json!({})),
        use_(20, "t1", "TodoWrite", json!({"todos":[{"content":"Thêm xuat_excel vào tools/bao_cao.py","status":"in_progress"},{"content":"Trang tồn kho trả file Excel","status":"pending"},{"content":"Thêm nút Xuất Excel","status":"pending"}]})), got(21, "t1", "ok", false, json!({})),
        use_(40, "e1", "Edit", json!({"file_path":p("tools/bao_cao.py"),"old_string":"\"\"\"Báo cáo tồn kho theo tuần.\"\"\"\n","new_string":"\"\"\"Báo cáo tồn kho theo tuần.\"\"\"\nfrom openpyxl import Workbook\n"})), got(41, "e1", "ok", false, json!({})),
        use_(60, "e2", "Edit", json!({"file_path":p("tools/bao_cao.py"),"old_string":"    return sum(int(r[\"so_luong\"]) for r in rows)\n","new_string":"    return sum(int(r[\"so_luong\"]) for r in rows)\n\n\ndef xuat_excel(rows, path):\n    wb = Workbook()\n    ws = wb.active\n    ws.append([\"Mã kho\", \"Tồn\"])\n    for r in rows:\n        ws.append([r[\"ma_kho\"], r[\"ton\"]])\n    wb.save(path)\n"})), got(61, "e2", "ok", false, json!({})),
        use_(90, "b1", "Bash", json!({"command":"python -m pytest tools -q","description":"Chạy test phần Python"})),
        got(104, "b1", "ModuleNotFoundError: No module named 'openpyxl'", true, json!({"stdout":"","stderr":"ImportError while importing test module 'tools/test_bao_cao.py'.\nModuleNotFoundError: No module named 'openpyxl'"})),
        say(110, "Thiếu openpyxl. Tôi cài vào môi trường ảo của repo rồi chạy lại."),
        use_(115, "b2", "Bash", json!({"command":"python -m pip install -r tools/requirements.txt","description":"Cài thư viện Python"})),
        got(141, "b2", "Successfully installed openpyxl-3.1.5", false, out("Collecting openpyxl==3.1.5\n  Downloading openpyxl-3.1.5-py2.py3-none-any.whl (250 kB)\nInstalling collected packages: et-xmlfile, openpyxl\nSuccessfully installed et-xmlfile-2.0.0 openpyxl-3.1.5")),
        use_(150, "b3", "Bash", json!({"command":"python -m pytest tools -q","description":"Chạy lại test phần Python"})),
        got(158, "b3", "3 passed", false, out("...                                                   [100%]\n3 passed in 0.41s")),
        use_(170, "w1", "WebSearch", json!({"query":"openpyxl append row header bold"})), got(175, "w1", "…", false, json!({})),
        use_(200, "e3", "Edit", json!({"file_path":p("src/routes/ton-kho.ts"),"old_string":"export async function tonKho(_req, res) {\n  const rows = await tonTheoKho();\n","new_string":"export async function tonKho(req, res) {\n  const rows = await tonTheoKho();\n  if (req.headers.accept?.includes('spreadsheet')) return guiExcel(res, rows);\n"})), got(201, "e3", "ok", false, json!({})),
        use_(230, "e4", "Write", json!({"file_path":p("web/kho/xuat-excel.js"),"content":"export function nutXuat() {\n  const b = document.createElement('button');\n  b.textContent = 'Xuất Excel';\n  b.addEventListener('click', () => { location.href = '/ton-kho?excel=1'; });\n  return b;\n}\n"})), got(231, "e4", "ok", false, json!({})),
        use_(250, "e5", "Edit", json!({"file_path":p("web/app.js"),"old_string":"import { formLuu } from './kho/form-luu.js';\n\ndocument.getElementById('app').append(formLuu());\n","new_string":"import { formLuu } from './kho/form-luu.js';\nimport { nutXuat } from './kho/xuat-excel.js';\n\ndocument.getElementById('app').append(formLuu(), nutXuat());\n"})), got(251, "e5", "ok", false, json!({})),
        use_(270, "e6", "Edit", json!({"file_path":p(".env"),"old_string":"EXCEL_DIR=","new_string":"EXCEL_DIR=D:\\bao-cao"})), got(271, "e6", "ok", false, json!({})),
        use_(300, "a1", "Agent", json!({"description":"Xem lại code xuất Excel","subagent_type":"reviewer","prompt":"Đọc lại phần xuất Excel"})), got(420, "a1", "Ổn, có một chỗ nên đặt tên rõ hơn.", false, json!({})),
        use_(430, "k1", "Skill", json!({"skill":"review"})), got(431, "k1", "ok", false, json!({})),
        use_(440, "s1", "mcp__deskdive__desktop_observe", json!({})), got(445, "s1", "ok", false, json!({})),
        use_(460, "b4", "Bash", json!({"command":"npm run dev","description":"Mở bản chạy thử","run_in_background":true})),
        got(462, "b4", "Command running in background with ID: bash_1", false, json!({"stdout":"","stderr":"","backgroundTaskId":"bash_1"})),
        use_(480, "t2", "TodoWrite", json!({"todos":[{"content":"Thêm xuat_excel vào tools/bao_cao.py","status":"completed"},{"content":"Trang tồn kho trả file Excel","status":"completed"},{"content":"Thêm nút Xuất Excel","status":"in_progress"}]})), got(481, "t2", "ok", false, json!({})),
        say(500, "Phần Python và trang tồn kho xong. Tôi chạy test trang tồn kho, xong thì báo bạn.\n\nCòn hàm `guiExcel` đang trả **501**, tôi nối nó với `tools/bao_cao.py` ở bước sau."),
        use_(520, "b5", "PowerShell", json!({"command":"npx vitest run tests/ton-kho.test.ts","description":"Chạy test trang tồn kho"})),
    ];
    std::fs::write(&file, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
}
