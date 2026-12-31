//! What is kept of Slack on the disk (slack_cache.rs), against the small Slack of tests_slack.
use crate::{slack_cache::{Cache, name}, tests_slack::{joined, msg, soon}};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{sync::{Arc, atomic::{AtomicUsize, Ordering::SeqCst}}, time::Duration};

fn ts(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|m| m["ts"].as_str().unwrap().to_string()).collect()
}

fn alone() -> (tempfile::TempDir, Cache) {
    let tmp = tempfile::tempdir().unwrap();
    let c = Cache::default();
    c.open(tmp.path());
    assert!(c.ready());
    (tmp, c)
}

#[tokio::test]
async fn a_kept_chat_comes_at_once_and_then_fresh() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap() } };
    let heard = || r.app.db().0.query_row("SELECT count(*) FROM messages", [], |x| x.get::<_, i64>(0)).unwrap();
    let before = heard();
    let first = ask(json!({"what":"chat","chat":"CDEV"})).await;
    assert!(first["cached"].is_null());
    let n = f.of("conversations.history").len();
    let kept = ask(json!({"what":"chat","chat":"CDEV"})).await;
    assert_eq!((&kept["cached"], ts(&kept), &kept["more"]), (&json!(true), ts(&first), &json!(false)));
    assert_eq!(f.of("conversations.history").len(), n, "nothing asked of Slack");
    // The same as Slack gives it: names, own messages, files.
    assert_eq!((&kept["items"][3]["mine"], &kept["items"][0]["who"]), (&json!(true), &json!("Jira")));
    let fresh = ask(json!({"what":"chat","chat":"CDEV","fresh":true})).await;
    assert!(fresh["cached"].is_null() && f.of("conversations.history").len() == n + 1);
    // Nothing kept is news: no message for the assistant, no read mark.
    assert!(f.of("conversations.mark").is_empty() && heard() == before);
    // A thread that was opened.
    ask(json!({"what":"thread","chat":"CDEV","ts":"100.000001"})).await;
    let th = ask(json!({"what":"thread","chat":"CDEV","ts":"100.000001"})).await;
    assert_eq!((&th["cached"], ts(&th)), (&json!(true), vec!["100.000001".to_string(), "101.000001".to_string()]));
}

#[tokio::test]
async fn edits_deletes_and_emoji_reach_what_is_kept() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap() } };
    let all = ts(&ask(json!({"what":"chat","chat":"CDEV"})).await);
    let c = &r.app.slack.cache;
    let (urgent, mine) = (all[2].clone(), all[3].clone());
    f.says(json!({"type":"message","subtype":"message_changed","channel":"CDEV","ts":"9.000001","message":{"ts":urgent,"user":"UMINH","text":"gấp lắm","edited":{"ts":"9"}}}));
    soon("sửa", || c.find("CDEV", &urgent).is_some_and(|m| m["text"] == "gấp lắm")).await;
    f.says(json!({"type":"reaction_added","user":"ULAN","reaction":"eyes","item":{"type":"message","channel":"CDEV","ts":urgent}}));
    soon("emoji", || c.find("CDEV", &urgent).is_some_and(|m| m["reactions"][0]["users"] == json!(["ULAN"]))).await;
    f.says(json!({"type":"reaction_removed","user":"UME","reaction":"+1","item":{"type":"message","channel":"CDEV","ts":mine}}));
    soon("bỏ emoji", || c.find("CDEV", &mine).is_some_and(|m| m["reactions"][0]["users"] == json!(["ULAN"]) && m["reactions"][0]["count"] == 1)).await;
    f.says(json!({"type":"message","subtype":"message_deleted","channel":"CDEV","ts":"9.000002","deleted_ts":all[0]}));
    soon("xoá", || c.find("CDEV", &all[0]).is_none()).await;
    let now = format!("{}.000100", crate::sessions::now() / 1000 + 5);
    f.says(msg("CDEV", "ULAN", &now, "tin mới"));
    soon("tin mới", || c.find("CDEV", &now).is_some()).await;
    let kept = ask(json!({"what":"chat","chat":"CDEV"})).await;
    let words: Vec<&str> = kept["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert_eq!(words.len(), 4);
    assert!(words.contains(&"gấp lắm") && words.last() == Some(&"tin mới") && kept["items"][1]["marks"][0]["name"] == "eyes", "{kept}");
    // Slack no longer has a kept one: the fresh newest page takes it away.
    c.put("CDEV", "", &[json!({"ts":"5.000001","user":"ULAN","text":"cũ đã xoá"})]);
    ask(json!({"what":"chat","chat":"CDEV","fresh":true})).await;
    assert!(c.find("CDEV", "5.000001").is_none());
}

#[tokio::test]
async fn another_owner_finds_nothing_of_the_one_before() {
    let (_tmp, c) = alone();
    assert!(!c.owner("T1:UME"));
    c.put("C1", "", &[json!({"ts":"1.000001","text":"bí mật","files":[{"id":"F1","url_private":"https://files.slack.com/x?t=xoxe-123-abc","permalink_public":"https://slack-files.com/T1-F1-abc"}]})]);
    c.set_home(&json!({"me":"UME","chats":[]}));
    c.file_put(&name("T1", "https://files.slack.com/a"), "image/png", b"anh").await;
    // Nothing that signs in is kept.
    let m = c.find("C1", "1.000001").unwrap();
    assert!(!m.to_string().contains("xoxe") && m["files"][0]["permalink_public"].is_null(), "{m}");
    assert!(!c.owner("T1:UME") && c.chat("C1").is_some());
    assert!(c.owner("T2:UME"));
    assert!(c.chat("C1").is_none() && c.home().is_none() && c.file_get(&name("T1", "https://files.slack.com/a")).await.is_none());
    // And the page's button.
    c.put("C1", "", &[json!({"ts":"1.000001","text":"x"})]);
    c.clear();
    assert!(c.chat("C1").is_none());
}

#[tokio::test]
async fn the_oldest_used_files_go_first() {
    let (_tmp, c) = alone();
    c.most.store(100, SeqCst);
    let data = [7u8; 40];
    for n in ["aa", "bb"] { c.file_put(n, "image/png", &data).await; }
    assert!(c.file_get("aa").await.is_some());
    c.file_put("cc", "image/png", &data).await;
    assert!(c.file_get("bb").await.is_none());
    assert_eq!((c.file_get("aa").await.map(|x| x.0), c.file_get("cc").await.map(|x| x.1.len())), (Some("image/png".into()), Some(40)));
    // Too large, or a page instead of a file: never kept.
    c.file_put("dd", "text/html; charset=utf-8", b"<html>").await;
    assert!(c.file_get("dd").await.is_none());
    c.most.store(0, SeqCst);
    c.file_put("ee", "application/pdf", &vec![0u8; crate::slack_cache::ONE + 1]).await;
    assert!(c.file_get("ee").await.is_none());
}

#[tokio::test]
async fn a_half_written_file_is_never_taken() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("cache/slack");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ab.part77"), b"dang ghi").unwrap();
    let c = Cache::default();
    c.open(tmp.path());
    assert!(!dir.join("ab.part77").exists());
    c.file_put("ab", "image/png", b"0123456789").await;
    std::fs::write(dir.join("ab"), b"01234").unwrap();
    assert!(c.file_get("ab").await.is_none());
    // Forgotten, so it is fetched again.
    std::fs::write(dir.join("ab"), b"0123456789").unwrap();
    assert!(c.file_get("ab").await.is_none());
}

#[tokio::test]
async fn the_same_file_asked_twice_at_once_is_fetched_once() {
    let (_tmp, c) = alone();
    let n = &AtomicUsize::new(0);
    let work = || async move { n.fetch_add(1, SeqCst); tokio::time::sleep(Duration::from_millis(100)).await; Ok(("image/png".to_string(), vec![1, 2, 3])) };
    let (a, b) = tokio::join!(c.once("k", work), c.once("k", work));
    assert_eq!((a.unwrap().1, b.unwrap().1.len(), n.load(SeqCst), c.flying()), (Arc::new(vec![1, 2, 3]), 3, 1, 0));
    // A failure is not kept either.
    assert!(c.once("k", || async { anyhow::bail!("hỏng") }).await.is_err());
    assert_eq!(c.flying(), 0);
}

#[tokio::test]
async fn a_cancelled_fetch_is_forgotten() {
    let (_tmp, c) = alone();
    let c = Arc::new(c);
    let c2 = c.clone();
    let stuck = tokio::spawn(async move { c2.once("k", || async { tokio::time::sleep(Duration::from_secs(60)).await; Ok(("x".to_string(), vec![])) }).await.map(|_| ()) });
    soon("đang tải", || c.flying() == 1).await;
    // One that waits for it takes over when it is dropped.
    let c3 = c.clone();
    let waits = tokio::spawn(async move { c3.once("k", || async { Ok(("image/png".to_string(), vec![9])) }).await.unwrap().1 });
    tokio::time::sleep(Duration::from_millis(50)).await;
    stuck.abort();
    assert_eq!(*waits.await.unwrap(), vec![9]);
    assert_eq!(c.flying(), 0);
}

#[tokio::test]
async fn a_file_slack_prepares_later_shows_in_its_message() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap() } };
    ask(json!({"what":"chat","chat":"CDEV"})).await;
    let seq = ask(json!({"what":"home"})).await["seq"].as_i64().unwrap();
    let mut m = msg("CDEV", "ULAN", "300.000001", "ảnh đây");
    m["files"] = json!([{"id":"FPIC","name":"anh.png","mimetype":"image/png","size":2000,"thumb_64":"https://files.slack.com/nho"}]);
    f.says(m);
    soon("tin", || r.app.slack.cache.find("CDEV", "300.000001").is_some()).await;
    f.says(json!({"type":"file_change","file_id":"FPIC","file":{"id":"FPIC"}}));
    let again = || r.app.slack.since(seq).map(|v| v["news"].as_array().unwrap().iter().filter(|n| n["m"]["old"] == true && n["m"]["ts"] == "300.000001").cloned().collect::<Vec<_>>()).unwrap_or_default();
    soon("tin có ảnh", || !again().is_empty()).await;
    let one = &again()[0]["m"]["files"][0];
    assert_eq!((&one["id"], &one["thumb"], &one["w"], &one["h"], &one["wait"]), (&json!("FPIC"), &json!(format!("{}/anh", f.base)), &json!(360), &json!(240), &Value::Null));
    assert_eq!(r.app.slack.cache.find("CDEV", "300.000001").unwrap()["files"][0]["thumb_360_w"], 360);
}

#[tokio::test]
async fn a_file_to_ask_about_is_asked_again_until_it_is_there() {
    let (r, f) = joined("reply").await;
    let seq = r.app.slack_ask(&json!({"what":"home"})).await.unwrap()["seq"].as_i64().unwrap();
    let mut m = msg("CDEV", "ULAN", "301.000001", "");
    m["files"] = json!([{"id":"FSLOW","mode":"file_access","file_access":"check_file_info"}]);
    f.says(m);
    let news = || r.app.slack.since(seq).map(|v| v["news"].as_array().unwrap().iter().filter(|n| n["m"]["ts"] == "301.000001").cloned().collect::<Vec<_>>()).unwrap_or_default();
    soon("tin", || !news().is_empty()).await;
    assert_eq!(news()[0]["m"]["files"][0]["wait"], true);
    for _ in 0..300 {
        if news().iter().any(|n| n["m"]["old"] == true) { break; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let done = news().into_iter().find(|n| n["m"]["old"] == true).expect("ảnh tới sau");
    assert!(done["m"]["files"][0]["wait"].is_null() && done["m"]["files"][0]["thumb"].as_str().unwrap().ends_with("/anh"), "{done}");
    // Once each time, three times in all, and not any more.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(f.of("files.info").iter().filter(|a| a["file"] == "FSLOW").count(), 3);
}

#[tokio::test]
async fn several_files_go_as_one_message() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()})) } };
    let b64 = |s: &str| STANDARD.encode(s);
    let got = ask(json!({"what":"upload","id":"upload-many-00001","chat":"DLAN","thread":"","text":"hai file","files":[{"name":"a.png","data":b64("anh")},{"name":"C:\\x\\b.txt","data":b64("chu")}]})).await;
    assert_eq!(got, json!({"ok":true,"ids":["FUPapng","FUPbtxt"]}));
    let done = f.of("files.completeUploadExternal");
    assert_eq!((f.of("files.getUploadURLExternal").len(), done.len()), (2, 1));
    assert_eq!((done[0]["files"].as_str(), done[0].get("initial_comment").map(String::as_str)), (r#"[{"id":"FUPapng","title":"a.png"},{"id":"FUPbtxt","title":"b.txt"}]"#, Some("hai file")));
    // The old way, one file.
    assert_eq!(ask(json!({"what":"upload","chat":"DLAN","thread":"","name":"c.png","data":b64("c")})).await["ok"], true);
    // A large one staged first, then shared by its id; an id that was not staged here is refused.
    let id = ask(json!({"what":"stage","name":"lon.pdf","data":b64("pdf")})).await["id"].as_str().unwrap().to_string();
    assert_eq!(ask(json!({"what":"upload","chat":"DLAN","thread":"","files":[{"name":"lon.pdf","id":id}]})).await, json!({"ok":true,"ids":[id]}));
    assert!(ask(json!({"what":"upload","chat":"DLAN","thread":"","files":[{"name":"x.pdf","id":"FKHAC"}]})).await["no"].is_string());
    assert_eq!(f.of("files.completeUploadExternal").len(), 3);
}

#[tokio::test]
async fn a_lost_answer_is_said_and_never_sent_again() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()})) } };
    let id = "6f1c2a3b-4d5e-4f60-8a9b-0c1d2e3f4a5b";
    let sent = ask(json!({"what":"post","id":id,"chat":"DLAN","thread":"","text":"chào"})).await;
    // The page's id is Slack's mark, so the page knows its message when Slack tells of it.
    assert_eq!((&sent["m"]["mark"], f.of("chat.postMessage")[0].get("client_msg_id").map(String::as_str)), (&json!(id), Some(id)));
    f.mute.store(true, SeqCst);
    let lost = ask(json!({"what":"post","id":"6f1c2a3b-4d5e-4f60-8a9b-0c1d2e3f4a5c","chat":"DLAN","thread":"","text":"lần hai"})).await;
    assert_eq!(lost["maybe"], true, "{lost}");
    let file = ask(json!({"what":"upload","id":"upload-lost-00001","chat":"DLAN","thread":"","files":[{"name":"a.png","data":STANDARD.encode("a")}]})).await;
    assert_eq!(file["maybe"], true, "{file}");
    f.mute.store(false, SeqCst);
    let twice = ask(json!({"what":"upload","id":"upload-lost-00001","chat":"DLAN","thread":"","files":[{"name":"a.png","data":STANDARD.encode("a")}]})).await;
    assert!(twice["no"].as_str().unwrap().contains("đã được nhận"));
    assert_eq!(f.of("files.completeUploadExternal").len(), 1);
    // Refused by Slack: it surely did not go, so the same id may try again.
    let no = ask(json!({"what":"post","id":"6f1c2a3b-4d5e-4f60-8a9b-0c1d2e3f4a5d","chat":"CALL","thread":"","text":"x"})).await;
    assert!(no["maybe"].is_null() && no["no"].is_string());
    assert!(ask(json!({"what":"post","id":"6f1c2a3b-4d5e-4f60-8a9b-0c1d2e3f4a5d","chat":"CALL","thread":"","text":"x"})).await["no"].as_str().unwrap().contains("không cho"));
}

#[tokio::test]
async fn before_slack_is_there_the_page_gets_what_was_kept() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()})) } };
    ask(json!({"what":"home"})).await;
    ask(json!({"what":"chat","chat":"CDEV"})).await;
    let pic = ask(json!({"what":"file","url":format!("{}/anh", f.base)})).await;
    assert_eq!(pic["type"], "image/png");
    let asked = f.asked.lock().unwrap().iter().filter(|x| x.0 == "/anh").count();
    // As at a new start: nothing known yet, Slack not there.
    {
        let mut x = r.app.slack.state();
        (x.on, x.people, x.me) = (false, Default::default(), String::new());
    }
    let h = ask(json!({"what":"home"})).await;
    assert_eq!((&h["cached"], &h["on"], &h["busy"]), (&json!(true), &json!(true), &json!(true)));
    let kept = ask(json!({"what":"chat","chat":"CDEV"})).await;
    assert_eq!((&kept["cached"], &kept["items"][1]["who"], &kept["items"][3]["mine"]), (&json!(true), &json!("[BA] Minh"), &json!(true)));
    assert!(ask(json!({"what":"chat","chat":"CDEV","fresh":true})).await["no"].is_string());
    // The picture from the disk, not from Slack.
    assert_eq!(ask(json!({"what":"file","url":format!("{}/anh", f.base)})).await["type"], "image/png");
    assert_eq!(f.asked.lock().unwrap().iter().filter(|x| x.0 == "/anh").count(), asked);
    assert!(ask(json!({"what":"cache_info"})).await["bytes"].as_u64().unwrap() > 0);
    r.app.slack.state().on = true;
}
