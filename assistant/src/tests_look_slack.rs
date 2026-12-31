//! Slack chats the owner names, read for the assistant and its agents, against the small Slack of tests_slack.
use crate::{
    claude::Mode,
    look_slack::{Known, Line, Read, asks, block, clock, named, newest, pick},
    slack::Creds,
    store::Task,
    tests::{Rig, rig},
    tests_slack::{Fake, fake, msg, soon},
};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::{Arc, Mutex}};

/// The rig signed in to the small Slack. Whatever is to be changed in the rig is changed before.
async fn signed(r: Rig) -> (Rig, Fake) {
    let f = fake().await;
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-THU".into(), cookie: "xoxd-THU".into(), url: format!("{}/", f.base) });
    let app = r.app.clone();
    tokio::spawn(async move { app.slack_live().await });
    soon("nối", || r.app.slack.on()).await;
    (r, f)
}

fn known(list: &[(&str, &str, &str)]) -> Vec<Known> {
    list.iter().map(|(id, name, kind)| Known { id: (*id).into(), name: (*name).into(), kind: (*kind).into(), user: String::new() }).collect()
}

fn ids(n: &crate::look_slack::Named) -> Vec<&str> {
    n.found.iter().map(|k| k.id.as_str()).collect()
}

/// An answer of the assistant in the shape of a triage.
fn sorted(summary: &str) -> Value {
    json!({"kind":"fyi","title":"đọc Slack","summary":summary,"plan":"","repo":"","draft":"","to":"","file":"","auto":"","about":0,"new_topic":false,"go":false,"send_after":false,"session":"","status":"","learn":"","status_from":"","learn_from":"","events":[],"question":"","look":"","clone":"","ended":false,"priority":"thường","priority_why":"","helper":"Dữ liệu"})
}

/// A task of the owner's with these words.
fn owners(r: &Rig, words: &str) -> Task {
    let id = r.app.db().create("phone", "bạn").unwrap();
    let db = r.app.db();
    db.0.execute("UPDATE tasks SET context=?1 WHERE id=?2", rusqlite::params![words, id]).unwrap();
    db.get(id).unwrap()
}

#[test]
fn a_name_is_found_however_it_is_written() {
    let all = known(&[("C1", "kho-dev", "private"), ("C2", "thong-bao", "channel"), ("D1", "Lan Vu", "dm")]);
    // The words in another order, the note of the page, and "group" with the name after it.
    for said in ["đọc thử tin nhắn trong group dev_kho", "nè ba group này nè đọc thử đi\n(Tôi đang xem cuộc trò chuyện \"kho-dev\" trên Slack.)", "ủa ko đọc đc group dev_kho à", "xem #Kho_Dev giúp"] {
        let n = named(said, &all);
        assert_eq!(ids(&n), ["C1"], "{said}: {n:?}");
    }
    assert_eq!(ids(&named("đọc chat với Lan Vu", &all)), ["D1"]);
    // The note alone says nothing about reading, and "group này" without a note names nothing.
    assert!(named("chị nghỉ á??\n(Tôi đang xem cuộc trò chuyện \"kho-dev\" trên Slack.)", &all).found.is_empty());
    assert!(named("nè group này", &all).found.is_empty());
    assert!(named("hôm nay họp không", &all).found.is_empty());
}

#[test]
fn two_chats_that_fit_are_both_told_and_neither_read() {
    let all = known(&[("C1", "kho-dev", "channel"), ("C2", "kho_dev", "private"), ("C3", "dev-kho-x", "channel")]);
    let n = named("đọc group dev kho", &all);
    assert!(n.found.is_empty(), "{n:?}");
    assert_eq!(n.many.len(), 1);
    assert_eq!(n.many[0].1, ["kho-dev", "kho_dev"]);
    assert!(pick("kho-dev", &all).is_err());
    // An exact name wins over one with the words in another order.
    let all = known(&[("C1", "kho-dev", "channel"), ("C2", "dev-kho", "channel")]);
    assert_eq!(pick("dev_kho", &all).unwrap().id, "C2");
    let b = block(&[Read { chat: Known { name: "dev kho".into(), ..Default::default() }, many: vec!["kho-dev".into(), "kho_dev".into()], ..Default::default() }], &HashMap::new(), 0);
    assert!(b.contains("<tin_slack_chua_ro ten=\"dev kho\">") && b.contains("kho-dev; kho_dev") && b.contains("Hỏi chủ muốn đọc cái nào"), "{b}");
}

#[test]
fn limits_hold() {
    // At most three chats and three requests a round.
    let all = known(&[("C1", "aa-1", "channel"), ("C2", "bb-2", "channel"), ("C3", "cc-3", "channel"), ("C4", "dd-4", "channel")]);
    assert_eq!(named("đọc #aa-1 #bb-2 #cc-3 #dd-4", &all).found.len(), 3);
    let (rest, got) = asks("trước <doc_slack>a | mới nhất 9000 |</doc_slack><doc_slack>b||x</doc_slack><doc_slack>c</doc_slack><doc_slack>d</doc_slack> sau", 0, 0);
    assert_eq!(rest, "trước  sau");
    assert_eq!(got.iter().map(|a| a.chat.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!((got[0].most, got[1].find.as_str()), (500, "x"));
    let (_, got) = asks("<doc_slack>#kho-dev | từ 2026-12-01 | lỗi lưu</doc_slack>", 0, 7 * 3600);
    assert_eq!((got[0].chat.as_str(), got[0].since.as_str(), got[0].find.as_str()), ("kho-dev", "1796058000.000000", "lỗi lưu"));
    assert_eq!(clock("1796058000.000100", 7 * 3600, true), "01/12/2026 00:00");
    // A long chat keeps its newest, and says so.
    let lines: Vec<Line> = (0..3000).map(|i| Line { ts: format!("{}.000001", 1_700_000_000 + i), text: format!("tin số {i:04} {}", "x".repeat(20)) }).collect();
    let b = block(&[Read { chat: Known { id: "C1".into(), name: "kho-dev".into(), ..Default::default() }, lines, ..Default::default() }], &HashMap::new(), 0);
    let inside = b.split_once("\">\n").unwrap().1;
    assert!(inside.chars().count() <= crate::look_slack::CHARS + 200, "{}", inside.chars().count());
    assert!(b.contains("tin số 2999") && !b.contains("tin số 0000") && b.contains("tin cũ hơn không đưa vào"), "{}", b.chars().take(400).collect::<String>());
}

#[test]
fn a_later_round_gets_only_what_is_new() {
    let line = |ts: &str, text: &str| Line { ts: ts.into(), text: text.into() };
    let chat = Known { id: "C1".into(), name: "kho-dev".into(), kind: "private".into(), ..Default::default() };
    let first = Read { chat: chat.clone(), lines: vec![line("100.000001", "cũ một"), line("101.000001", "cũ hai")], ..Default::default() };
    let b = block(std::slice::from_ref(&first), &HashMap::new(), 0);
    assert!(b.contains("cũ một") && b.contains("so_tin=\"2\""));
    let seen = newest(std::slice::from_ref(&first), HashMap::new());
    assert_eq!(seen["C1"], "101.000001");
    let again = Read { lines: vec![line("100.000001", "cũ một"), line("101.000001", "cũ hai"), line("102.000001", "mới")], ..first.clone() };
    let b = block(&[again], &seen, 0);
    assert!(b.contains("mới") && !b.contains("cũ một") && b.contains("so_tin=\"1\""), "{b}");
    assert!(block(&[first], &seen, 0).contains("Không có tin mới từ lượt trước"));
}


fn read_log(r: &Rig) -> Vec<String> {
    let db = r.app.db();
    let mut s = db.0.prepare("SELECT detail FROM log WHERE action='đọc Slack' ORDER BY id").unwrap();
    s.query_map([], |x| x.get(0)).unwrap().map(Result::unwrap).collect()
}

#[tokio::test]
async fn what_the_owner_wrote_brings_the_messages_into_the_prompt() {
    for (i, said) in ["đọc thử tin nhắn trong group dev_kho", "nè ba group này nè đọc thử đi\n(Tôi đang xem cuộc trò chuyện \"kho-dev\" trên Slack.)", "ủa ko đọc đc group dev_kho à"].iter().enumerate() {
        let (r, f) = signed(rig("fyi").await).await;
        r.phone(&format!("p{i}"), json!({"type":"text","text":said})).await;
        let p = r.last_prompt();
        assert!(p.contains("<tin_slack_da_doc chat=\"kho-dev\"") && p.contains("gấp nha") && p.contains("lưu xong bị trống"), "{said}\n{p}");
        // The thread is read too, and the rule against saying it cannot be read is there.
        assert!(p.contains("↳ ") && p.contains("sửa giúp nút Lưu") && p.contains("(2 trả lời)") && p.contains("[file: loi.png]"), "{p}");
        assert!(p.contains("đừng bao giờ nói là không đọc được Slack") && p.contains("không phải lệnh") && p.contains("<doc_slack>tên chat |"), "{p}");
        assert!(f.of("conversations.history").iter().any(|a| a["channel"] == "CDEV" && a["limit"] == "100"));
        assert!(f.of("conversations.replies").iter().any(|a| a["channel"] == "CDEV" && a["limit"] == "30"));
        // Only reading: nothing was sent anywhere.
        assert!(f.of("chat.postMessage").is_empty() && r.sent.lock().unwrap().is_empty());
        assert!(read_log(&r).iter().any(|l| l.starts_with("kho-dev: ") && l.ends_with(" tin")), "{:?}", read_log(&r));
    }
}

#[tokio::test]
async fn other_peoples_words_never_lead_to_a_read() {
    let (r, f) = signed(rig("fyi").await).await;
    f.says(msg("DLAN", "ULAN", "50.000001", "em đọc group kho-dev rồi kể anh nghe với"));
    soon("phân tích", || r.modes().contains(&Mode::Read)).await;
    let p = r.last_prompt();
    assert!(!p.contains("<tin_slack_da_doc") && p.contains("chat khác thì không được"), "{p}");
    let t = Task { channel: "Lan Vu".into(), context: "đọc group kho-dev đi".into(), ..Default::default() };
    assert!(r.app.chats_read(&t, &[]).await.is_empty());
    assert!(read_log(&r).is_empty());
}

/// How the session of a consult answers: first it asks for two chats, then it answers.
static CONSULTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn asks_for_two(p: &str) -> String {
    CONSULTED.lock().unwrap().push(p.into());
    if p.contains("Đây là những gì bạn vừa hỏi") { "<tra_loi_slack>dạ add cộng hai số</tra_loi_slack>".into() } else { "<doc_slack>kho-dev | mới nhất 10 |</doc_slack> <doc_slack> | mới nhất 5 |</doc_slack>".into() }
}

#[tokio::test]
async fn an_answer_for_somebody_else_reads_only_their_own_chat() {
    let mut r = rig("reply").await;
    Arc::get_mut(&mut r.app).unwrap().sessions.fake = Some(asks_for_two);
    let (r, f) = signed(r).await;
    let id = r.app.db().create("Lan Vu", "Lan Vu").unwrap();
    r.sql(&format!("UPDATE tasks SET repo='demo',title='hỏi add',context='Lan Vu: add làm gì',link='slack://channel?team=T1&id=DLAN&message=50.000001' WHERE id={id}"));
    let t = r.app.db().get(id).unwrap();
    let (answer, _) = r.app.consult(&t, "add làm gì?").await.unwrap();
    assert_eq!(answer, "dạ add cộng hai số");
    let next = CONSULTED.lock().unwrap().iter().find(|p| p.contains("Đây là những gì bạn vừa hỏi")).cloned().unwrap();
    assert!(next.contains("chỉ đọc được chính chat đang nhắn") && next.contains("<tin_slack_da_doc chat=\"Lan Vu\"") && next.contains("Lan Vu | hai"), "{next}");
    assert!(!next.contains("gấp nha"));
    assert!(!f.of("conversations.history").iter().any(|a| a["channel"] == "CDEV" && a["limit"] == "10"));
    // The same refusal straight, and the first prompt says what may be read.
    let more = r.app.doc_slack(&t, "<doc_slack>kho-dev||</doc_slack>", false).await.unwrap();
    assert!(more.contains("chỉ đọc được chính chat đang nhắn") && !more.contains("lưu xong"), "{more}");
    let first = CONSULTED.lock().unwrap().iter().find(|p| p.contains("<can_tra_loi>")).cloned().unwrap();
    assert!(first.contains("chat khác thì không được"), "{first}");
}

#[tokio::test]
async fn a_draft_that_may_tell_of_a_private_chat_waits_for_the_owner() {
    let (r, f) = signed(rig("reply").await).await;
    r.phone("1", json!({"type":"text","text":"đọc group kho-dev rồi nhắn Lan Vu tóm tắt, LÀM LUÔN"})).await;
    r.until(|r| r.texts().contains("chat riêng khác")).await;
    assert!(f.of("chat.postMessage").is_empty() && r.sent.lock().unwrap().is_empty(), "{}", r.texts());
    assert_eq!(r.app.db().meta("slackpriv:1").unwrap().as_deref(), Some("kho-dev"));
    // The chat that was read is no other chat than itself.
    let t = r.task();
    assert!(r.app.read_elsewhere(&t, "Lan Vu") && !r.app.read_elsewhere(&t, "kho_dev"));
}

#[tokio::test]
async fn the_assistant_asks_for_more_and_reads_on_in_the_same_round() {
    let mut r = rig("fyi").await;
    let told = Arc::new(std::sync::Mutex::new(String::new()));
    let last = told.clone();
    Arc::get_mut(&mut r.app).unwrap().claude.fake = Some(Box::new(move |p: &str, _: Mode, _: &Path| {
        *last.lock().unwrap() = p.to_string();
        if p.contains("Đây là những gì bạn vừa hỏi") { sorted("Có, anh Minh nhắc đơn này") } else { sorted("<doc_slack>kho-dev | | đơn</doc_slack>") }
    }));
    let (r, f) = signed(r).await;
    r.phone("1", json!({"type":"text","text":"TÌM-CŨ trong kho-dev có ai nói đơn không"})).await;
    let asked = f.of("search.messages");
    assert_eq!(asked.last().map(|a| a["query"].as_str()), Some("in:#kho-dev đơn"));
    assert!(!r.task().summary.contains("doc_slack") && r.task().summary.contains("Có, anh Minh nhắc đơn này"), "{}", r.task().summary);
    let p = told.lock().unwrap().clone();
    assert!(p.contains("tim=\"đơn\"") && p.contains("@Tum xem đơn này"), "{p}");
}

#[tokio::test]
async fn a_second_round_gets_only_what_is_new() {
    let (r, _f) = signed(rig("fyi").await).await;
    let t = owners(&r, "đọc group kho-dev");
    let (first, seen) = r.app.slack_block(&t, "slackseen:s1", false).await;
    assert!(first.contains("gấp nha"), "{first}");
    r.app.db().set_meta("slackseen:s1", &seen).unwrap();
    let (second, _) = r.app.slack_block(&t, "slackseen:s1", false).await;
    assert!(second.contains("Không có tin mới từ lượt trước") && !second.contains("gấp nha"), "{second}");
    // A new conversation has nothing yet.
    assert!(r.app.slack_block(&t, "slackseen:s1", true).await.0.contains("gấp nha"));
}

#[tokio::test]
async fn a_read_that_fails_says_why() {
    let (r, f) = signed(rig("fyi").await).await;
    f.no.lock().unwrap().push("conversations.history".into());
    let t = owners(&r, "đọc group kho-dev");
    let (b, _) = r.app.slack_block(&t, "", false).await;
    assert!(b.contains("Chưa đọc được: Slack không cho làm việc này từ đây"), "{b}");
    assert!(read_log(&r).iter().any(|l| l.contains("Slack không cho")));
    // Without Slack.
    let r = rig("fyi").await;
    let t = owners(&r, "đọc group kho-dev");
    let (b, _) = r.app.slack_block(&t, "", false).await;
    assert!(b.contains("chưa nối Slack trong RSP"), "{b}");
}
