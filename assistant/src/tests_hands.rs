//! DeskDive for sessions, with a stand-in that touches no screen.
use crate::{hands::{Hands, WAY}, sessions::Waits, tests::rig};
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::Ordering::SeqCst}, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines}, net::{TcpStream, tcp::{OwnedReadHalf, OwnedWriteHalf}}};

/// Answers like DeskDive. `log` beside it tells what was started, `state` is what the owner did.
fn stand_in(dir: &Path) -> PathBuf {
    let (src, exe) = (dir.join("d.rs"), dir.join("d.exe"));
    std::fs::write(&src, r##"
use std::io::{BufRead, Write};
fn main() {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().to_path_buf();
    let dry = std::env::args().any(|a| a == "--headless");
    let way = std::env::var("DESKDIVE_OWNER_REVIEW").unwrap_or_default();
    if !dry { writeln!(std::fs::OpenOptions::new().append(true).create(true).open(dir.join("log")).unwrap(), "start {way}").unwrap(); }
    for l in std::io::stdin().lock().lines() {
        let l = l.unwrap();
        let id: String = l.split("\"id\":").nth(1).unwrap().chars().take_while(|c| c.is_ascii_digit()).collect();
        if l.contains("DIE") { return; }
        if l.contains("SLOW") { std::thread::sleep(std::time::Duration::from_secs(60)); }
        let state = std::fs::read_to_string(dir.join("state")).unwrap_or("ready".into());
        let r = if l.contains("tools/list") { "{\"tools\":[{\"name\":\"desktop_observe\"}]}".to_string() }
            else if l.contains("session_status") { format!("{{\"content\":[{{\"type\":\"text\",\"text\":\"{{\\\"state\\\":\\\"{state}\\\"}}\"}}]}}") }
            else { "{\"content\":[{\"type\":\"text\",\"text\":\"done\"}]}".into() };
        println!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{r}}}");
    }
    if !dry { writeln!(std::fs::OpenOptions::new().append(true).open(dir.join("log")).unwrap(), "end").unwrap(); }
}
"##).unwrap();
    assert!(std::process::Command::new("rustc").arg(&src).arg("-o").arg(&exe).status().unwrap().success());
    exe
}

struct Session(Lines<BufReader<OwnedReadHalf>>, OwnedWriteHalf);

impl Session {
    async fn open(config: &str) -> Self {
        let v: Value = serde_json::from_str(config).unwrap();
        let (at, secret) = v["mcpServers"]["deskdive"]["env"][WAY].as_str().unwrap().split_once('/').unwrap();
        let (r, mut w) = TcpStream::connect(at).await.unwrap().into_split();
        w.write_all(format!("{secret}\n").as_bytes()).await.unwrap();
        Self(BufReader::new(r).lines(), w)
    }
    async fn send(&mut self, method: &str, params: Value) {
        self.1.write_all(format!("{}\n", json!({"jsonrpc":"2.0","id":"a","method":method,"params":params})).as_bytes()).await.unwrap();
    }
    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params).await;
        let v: Value = serde_json::from_str(&tokio::time::timeout(Duration::from_secs(15), self.0.next_line()).await.unwrap().unwrap().unwrap()).unwrap();
        assert_eq!(v["id"], "a");
        v["result"].clone()
    }
    async fn tool(&mut self, name: &str) -> String {
        self.ask("tools/call", json!({"name":name,"arguments":{}})).await["content"][0]["text"].as_str().unwrap().into()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_holds_the_screen_only_while_it_uses_it() {
    let mut r = rig("fyi").await;
    let dir = tempfile::tempdir().unwrap();
    let exe = { let d = dir.path().to_path_buf(); tokio::task::spawn_blocking(move || stand_in(&d)).await.unwrap() };
    Arc::get_mut(&mut r.app).unwrap().claude.deskdive = exe;
    let log = || std::fs::read_to_string(dir.path().join("log")).unwrap_or_default().lines().map(str::to_string).collect::<Vec<_>>();
    let waits = Arc::new(Mutex::new(Waits::default()));
    let hands = Hands::open(&r.app, "127.0.0.1:1/way".into(), waits.clone()).await.unwrap();
    let config = hands.config().unwrap();
    // The session is not told where the owner is asked.
    assert!(!config.contains("way"), "{config}");
    let free = || r.app.type_slots.available_permits() == 1;
    let test = async {
        let mut s = Session::open(&config).await;
        assert_eq!(s.ask("initialize", json!({"protocolVersion":"2025-06-18"})).await["protocolVersion"], "2025-06-18");
        assert_eq!(s.ask("tools/list", json!({})).await["tools"][0]["name"], "desktop_observe");
        // Knowing the tools starts nothing, nor does letting go of what was never taken.
        s.tool("session_stop").await;
        assert!(log().is_empty() && free());

        // It waits for a Slack message being typed, and that wait is not the run's.
        let typing = r.app.type_slots.acquire().await.unwrap();
        s.send("tools/call", json!({"name":"desktop_observe","arguments":{}})).await;
        for _ in 0..100 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if waits.lock().unwrap().total() >= Duration::from_millis(100) { break; }
        }
        assert!(log().is_empty() && waits.lock().unwrap().total() >= Duration::from_millis(100));
        drop(typing);
        assert!(s.0.next_line().await.unwrap().unwrap().contains("done"));
        let waited = waits.lock().unwrap().total();
        assert_eq!(s.tool("desktop_act").await, "done");
        assert_eq!((log(), free(), waits.lock().unwrap().total()), (vec!["start 127.0.0.1:1/way".into()], false, waited));

        // Let go, and taken again: the first step after that has to look first.
        assert!(s.tool("session_stop").await.contains("Đã nhả"));
        assert!(free() && log().last().unwrap() == "end");
        assert!(s.tool("desktop_act").await.contains("quan sát lại"));
        assert_eq!(s.tool("desktop_act").await, "done");
        s.tool("session_stop").await;

        r.locked.store(true, SeqCst);
        assert!(s.tool("desktop_observe").await.contains("máy tính đang khoá") && free());
        r.locked.store(false, SeqCst);

        // Claude goes away in the middle of a step: a new connection is served.
        assert_eq!(s.tool("desktop_observe").await, "done");
        drop(s);
        let mut s = Session::open(&config).await;
        assert_eq!(s.tool("desktop_act").await, "done");

        // The owner took the mouse. Letting go must not be a way around that.
        std::fs::write(dir.path().join("state"), "paused").unwrap();
        s.tool("session_stop").await;
        let n = log().len();
        assert!(s.tool("desktop_observe").await.contains("Chủ đã chạm"));
        assert!(log().len() == n && free());

        // Whoever does not know the secret gets nothing.
        let (at, _) = config.split_once("127.0.0.1:").unwrap().1.split_once('/').unwrap();
        let mut w = TcpStream::connect(format!("127.0.0.1:{at}")).await.unwrap();
        w.write_all(b"x\n{\"id\":1,\"method\":\"ping\"}\n").await.unwrap();
        let mut l = String::new();
        let _ = BufReader::new(w).read_line(&mut l).await;
        assert_eq!(l, "");
    };
    tokio::select! { () = test => {}, () = hands.serve() => unreachable!() }

    // Stopped from the computer: DeskDive ends by itself, and does not come back in this run.
    std::fs::write(dir.path().join("state"), "ready").unwrap();
    let hands = Hands::open(&r.app, String::new(), Default::default()).await.unwrap();
    let config = hands.config().unwrap();
    let test = async {
        let mut s = Session::open(&config).await;
        assert_eq!(s.tool("desktop_observe").await, "done");
        assert_eq!(log().last().unwrap(), "start ");
        assert!(s.tool("DIE").await.contains("Chủ đã chạm") && free());
        assert!(s.tool("desktop_observe").await.contains("Chủ đã chạm"));
    };
    tokio::select! { () = test => {}, () = hands.serve() => unreachable!() }

    // The run was stopped in the middle of a step: nothing is left behind.
    let hands = Hands::open(&r.app, String::new(), Default::default()).await.unwrap();
    let config = hands.config().unwrap();
    let test = async {
        let mut s = Session::open(&config).await;
        s.send("tools/call", json!({"name":"SLOW"})).await;
        while free() { tokio::time::sleep(Duration::from_millis(20)).await; }
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    tokio::select! { () = test => {}, () = hands.serve() => unreachable!() }
    drop(hands);
    assert!(free());
}

#[tokio::test]
async fn two_questions_on_one_card_take_turns() {
    let r = rig("fyi").await;
    let id = r.app.db().create("phone", "bạn").unwrap();
    r.sql("UPDATE tasks SET status='fixing', kind='session'");
    let hour = [Duration::from_secs(3600); 3];
    let ask = |t: &str| { let (app, t) = (r.app.clone(), t.to_string()); tokio::spawn(async move { app.permit(id, t, hour).await.unwrap() }) };
    let shown = || r.app.asks.lock().unwrap().get(&id).map(|a| (a.id, a.text.clone()));
    let first = ask("một");
    r.until(|r| !r.app.asks.lock().unwrap().is_empty()).await;
    let second = ask("hai");
    tokio::time::sleep(Duration::from_millis(250)).await;
    let (n, text) = shown().unwrap();
    assert_eq!(text, "một");
    r.app.on_action(id, 0, &format!("allow:{n}")).await.unwrap();
    assert_eq!(first.await.unwrap(), Some(true));
    r.until(|r| r.app.asks.lock().unwrap().get(&id).is_some_and(|a| a.text == "hai")).await;
    r.app.on_action(id, 0, &format!("deny:{}", shown().unwrap().0)).await.unwrap();
    assert_eq!(second.await.unwrap(), Some(false));
    assert!(r.app.asks.lock().unwrap().is_empty());
}

/// Real Claude and the real tools, asked about and not used.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "asks Claude, set CLAUDE_EXE, DESKDIVE_EXE and HANDS_EXE"]
async fn real_session_has_the_tools() {
    let mut r = rig("fyi").await;
    Arc::get_mut(&mut r.app).unwrap().claude.deskdive = std::env::var_os("DESKDIVE_EXE").unwrap().into();
    Arc::get_mut(&mut r.app).unwrap().sessions.mode = std::env::var("MODE").unwrap_or("auto".into());
    let sid = crate::sessions::new_id();
    r.app.db().save_session(&sid, "", &r.tmp.path().to_string_lossy(), "thử").unwrap();
    r.phone("p", json!({"type":"prompt","sid":sid,"text":std::env::var("ASK").unwrap_or("Bạn có công cụ nào để nhìn và bấm trên màn hình? Chỉ liệt kê tên đầy đủ của từng công cụ, KHÔNG gọi công cụ nào.".into())})).await;
    r.until(|r| r.got.lock().unwrap().iter().any(|v| v["type"] == "session_msg" && v["how"] != "tool")).await;
    for v in r.got.lock().unwrap().iter() { println!("{v}"); }
}
