//! The page's further questions to Slack, against the small Slack of tests_slack.
use crate::tests_slack::{joined, soon};
use serde_json::{Value, json};
use std::collections::HashMap;

/// What the small Slack answers to the methods that only these questions use.
pub fn more(method: &str, a: &HashMap<String, String>, base: &str) -> Option<Value> {
    let get = |k: &str| a.get(k).map_or("", String::as_str);
    let file = json!({"id":"F1","name":"bao-cao.xlsx","mimetype":"application/vnd.ms-excel","size":2400,"url_private":"https://files.slack.com/files-pri/T1-F1/bao-cao.xlsx","user":"ULAN","timestamp":1700000000,"channels":["CDEV"],"permalink":"https://kho.slack.com/files/ULAN/F1/bao-cao.xlsx"});
    Some(match method {
        // Out of order on purpose: the order is the one each names as next.
        "users.channelSections.list" => json!({"ok":true,"channel_sections":[
            {"channel_section_id":"L2","name":"Dự án","emoji":"rocket","type":"standard","next_channel_section_id":"L3","channel_ids_page":{"channel_ids":["CDEV"]}},
            {"channel_section_id":"L4","name":"","type":"direct_messages","channel_ids_page":{"channel_ids":[]}},
            {"channel_section_id":"L1","name":"","type":"stars","next_channel_section_id":"L2","channel_ids_page":{"channel_ids":["DLAN"]}},
            {"channel_section_id":"L3","name":"","type":"channels","next_channel_section_id":"L4","is_collapsed":true,"channel_ids_page":{"channel_ids":[]}}]}),
        "subscriptions.thread.getView" => json!({"ok":true,"total_unread_replies":3,"threads":[{"root_msg":{"ts":"100.000001","channel":"CDEV","user":"ULAN","text":"gốc"},
            "latest_replies":[{"ts":"101.000001","thread_ts":"100.000001","user":"UMINH","text":"trả lời trong thread"}],"unread_replies":[{"ts":"101.000001"}]}]}),
        "users.getPresence" => json!({"ok":true,"presence":"away","manual_away":true}),
        "dnd.info" => json!({"ok":true,"snooze_enabled":true}),
        "team.info" => json!({"ok":true,"team":{"icon":{"image_88":format!("{base}/anh")}}}),
        "emoji.list" => json!({"ok":true,"emoji":{"vui":"https://emoji.slack-edge.com/T1/vui/1.png","vui-qua":"alias:vui","la":"http://evil.example/x.png"}}),
        "usergroups.list" => json!({"ok":true,"usergroups":[{"id":"S01","handle":"kho-team","name":"Đội kho"},{"id":"S02","handle":"cu","name":"Cũ","date_delete":5}]}),
        "users.info" if get("user") == "ULAN" => json!({"ok":true,"user":{"id":"ULAN","name":"ulan","tz":"Asia/Ho_Chi_Minh","profile":{"display_name":"Lan Vu","real_name":"Vu Thi Lan",
            "title":"Kế toán kho","email":"lan@kho.vn","phone":"0900000001","status_text":"đang họp","status_emoji":":calendar:","image_192":format!("{base}/anh")}}}),
        "dnd.teamInfo" => json!({"ok":true,"users":{"ULAN":{"dnd_enabled":true,"next_dnd_start_ts":1,"next_dnd_end_ts":99_999_999_999i64},"UMINH":{"dnd_enabled":false}}}),
        "conversations.members" if get("cursor").is_empty() => json!({"ok":true,"members":["ULAN","UMINH"],"response_metadata":{"next_cursor":"dXNlcjpVMDYx"}}),
        "conversations.members" => json!({"ok":true,"members":["UME"],"response_metadata":{"next_cursor":""}}),
        "conversations.info" if get("channel") == "CDEV" => json!({"ok":true,"channel":{"id":"CDEV","name":"kho-dev","is_private":true,"topic":{"value":"Kho &amp; xe"},"purpose":{"value":"Bàn việc kho"},"creator":"UMINH","created":1700000000,"num_members":7}}),
        "conversations.info" if matches!(get("channel"), "CNEW" | "CXE") => json!({"ok":true,"channel":{"id":get("channel"),"name":if get("channel") == "CXE" { "xe" } else { "du-an-moi" }}}),
        "conversations.info" if get("channel") == "GMP1" => json!({"ok":true,"channel":{"id":"GMP1","name":"mpdm-tum--lan-vu--hoa-moi-1","is_mpim":true}}),
        "conversations.create" if get("name") == "trung" => json!({"ok":false,"error":"name_taken"}),
        "conversations.create" => json!({"ok":true,"channel":{"id":"CNEW","name":get("name")}}),
        "conversations.open" if get("users").contains(',') => json!({"ok":true,"channel":{"id":"GMP1"}}),
        "pins.list" => json!({"ok":true,"items":[{"type":"message","message":{"ts":"7.000001","user":"ULAN","text":"ghim nè","pinned_to":["CDEV"]}}]}),
        "saved.list" => json!({"ok":true,"saved_items":[{"item_id":"CDEV","item_type":"message","ts":"9.000001","state":"in_progress","date_due":1800000000},
            {"item_id":"CDEV","item_type":"message","ts":"9.000002","state":"completed","date_due":0},{"item_id":"CDEV","item_type":"message","ts":"9.000003","state":"archived"}]}),
        "files.list" => json!({"ok":true,"files":[file],"paging":{"page":1,"pages":2}}),
        // FSLOW is not ready the first two times it is asked about; FPIC is.
        "files.info" => {
            let id = get("file");
            static SLOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            if id == "FSLOW" && SLOW.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 {
                return Some(json!({"ok":true,"file":{"id":"FSLOW","mode":"file_access","file_access":"check_file_info"}}));
            }
            if !matches!(id, "FSLOW" | "FPIC") {
                return Some(json!({"ok":false,"error":"file_not_found"}));
            }
            json!({"ok":true,"file":{"id":id,"name":"anh.png","mimetype":"image/png","size":2000,"url_private":format!("{base}/anh"),"thumb_360":format!("{base}/anh"),"thumb_360_w":360,"thumb_360_h":240,
                "shares":{"public":{"CDEV":[{"ts":"300.000001"}]}}}})
        }
        "files.getUploadURLExternal" => json!({"ok":true,"upload_url":format!("{base}/up/{}", get("filename").len()),"file_id":format!("FUP{}", get("filename").chars().filter(char::is_ascii_alphanumeric).collect::<String>())}),
        "search.files" => json!({"ok":true,"files":{"matches":[file],"paging":{"page":1,"pages":1}}}),
        "search.messages" => json!({"ok":true,"messages":{"total":41,"paging":{"pages":2},"matches":[{"ts":"300.000001","user":"UMINH","text":"<@UME> xem đơn này","channel":{"id":"CDEV"},
            "permalink":"https://kho.slack.com/archives/CDEV/p300000001?thread_ts=299.000001&cid=CDEV"}]}}),
        "chat.getPermalink" => json!({"ok":true,"permalink":format!("https://kho.slack.com/archives/{}/p{}", get("channel"), get("message_ts").replace('.', ""))}),
        "chat.command" => json!({"ok":true,"response":"Đã đặt nhắc &amp; xong"}),
        "conversations.list" => json!({"ok":true,"channels":[{"id":"CKHO","name":"kho-chung","topic":{"value":"chuyện kho"},"num_members":30,"is_member":false},{"id":"CXE","name":"xe","num_members":3,"is_member":true}],"response_metadata":{"next_cursor":""}}),
        "chat.scheduleMessage" => json!({"ok":true,"scheduled_message_id":"Q123","post_at":get("post_at")}),
        "chat.scheduledMessages.list" => json!({"ok":true,"scheduled_messages":[{"id":"Q123","channel_id":"CDEV","post_at":1900000000,"text":"họp &lt;9h&gt;"}]}),
        // A long chat: 120 messages a second apart. With only `oldest` it starts there, as Slack does.
        "conversations.history" if get("channel") == "CLONG" => {
            let limit: usize = get("limit").parse().unwrap_or(100);
            let all: Vec<String> = (0..120).map(|i| format!("{}.000001", 1000 + i)).filter(|t| (get("oldest").is_empty() || t.as_str() > get("oldest")) && (get("latest").is_empty() || t.as_str() < get("latest"))).collect();
            let part: Vec<&String> = if get("latest").is_empty() && !get("oldest").is_empty() { all.iter().take(limit).rev().collect() } else { all.iter().rev().take(limit).collect() };
            json!({"ok":true,"messages":part.iter().map(|t| json!({"ts":t,"user":"ULAN","text":format!("tin {t}")})).collect::<Vec<_>>(),"has_more":all.len() > limit})
        }
        _ => return None,
    })
}

fn chat(home: &Value, id: &str) -> Value {
    home["chats"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().unwrap_or_default()
}

#[tokio::test]
async fn home_has_the_sidebar_as_the_owner_arranged_it() {
    let (r, f) = joined("reply").await;
    let home = r.app.slack_ask(&json!({"what":"home"})).await.unwrap();
    let names: Vec<_> = home["sections"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["Gắn sao", "Dự án", "Kênh", "Tin nhắn riêng"]);
    assert_eq!((&home["sections"][1]["emoji"], &home["sections"][1]["open"], &home["sections"][2]["open"]), (&json!("rocket"), &json!(true), &json!(false)));
    let at = |id: &str| (chat(&home, id)["section"].as_str().unwrap().to_string(), chat(&home, id)["star"] == true);
    assert_eq!([at("DLAN"), at("CDEV"), at("CALL"), at("DMAI1")], [("L1".to_string(), true), ("L2".to_string(), false), ("L3".to_string(), false), ("L4".to_string(), false)]);
    assert_eq!(chat(&home, "CMUTE")["muted"], true);
    assert_eq!((&home["me_status"], &home["unread_threads"]), (&json!({"text":"","emoji":"","away":true,"dnd":true,"dnd_until":0}), &json!(3)));
    assert!(home["icon"].as_str().unwrap().starts_with("data:image/png;base64,"));
    // Kept a while, not asked with every look.
    r.app.slack_ask(&json!({"what":"home"})).await.unwrap();
    assert_eq!((f.of("users.channelSections.list").len(), f.of("team.info").len()), (1, 1));
    assert!(!home.to_string().contains("xox"));
}

#[tokio::test]
async fn home_without_sections_still_has_every_chat() {
    let (r, f) = joined("reply").await;
    for m in ["users.channelSections.list", "team.info", "dnd.info"] {
        f.no.lock().unwrap().push(m.into());
    }
    let home = r.app.slack_ask(&json!({"what":"home"})).await.unwrap();
    let chats = home["chats"].as_array().unwrap();
    assert_eq!((&home["sections"], chats.len()), (&json!([]), 6));
    assert!(chats.iter().all(|c| c["section"] == "" && c["star"] == false), "{chats:?}");
    // The parts that did answer are there.
    assert_eq!((&home["icon"], &home["unread_threads"], &home["me_status"]["away"], &home["me_status"]["dnd"]), (&json!(""), &json!(3), &json!(true), &json!(false)));
}

#[tokio::test]
async fn presence_is_followed_over_the_line_and_its_news_arrive() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()})) } };
    let got = ask(json!({"what":"presence","users":["ULAN","UMINH"]})).await;
    assert_eq!((&got["items"]["ULAN"], &got["items"]["UMINH"]["dnd"]), (&json!({"on":false,"dnd":true,"text":"","emoji":""}), &json!(false)));
    let subs = || f.got.lock().unwrap().iter().filter(|x| x.contains(r#""type":"presence_sub""#) && x.contains(r#"["ULAN","UMINH"]"#)).count();
    soon("đăng ký", || subs() >= 1).await;
    let n = subs();

    let seq = r.app.slack.since(-9).unwrap()["seq"].as_i64().unwrap();
    f.says(json!({"type":"presence_change","presence":"active","users":["ULAN","UMINH"]}));
    f.says(json!({"type":"user_status_changed","user":{"id":"ULAN","profile":{"status_text":"nghỉ trưa","status_emoji":":bento:"}}}));
    let news = || r.app.slack.since(seq).map(|v| v["news"].as_array().unwrap().clone()).unwrap_or_default();
    soon("trạng thái", || news().contains(&json!({"type":"status","user":"ULAN","text":"nghỉ trưa","emoji":":bento:"}))).await;
    assert!(news().contains(&json!({"type":"presence","user":"ULAN","on":true})) && news().contains(&json!({"type":"presence","user":"UMINH","on":true})));

    // Asked again: from what came, without asking Slack once more and without a second subscription.
    let got = ask(json!({"what":"presence","users":["ULAN","UMINH"]})).await;
    assert_eq!(got["items"]["ULAN"], json!({"on":true,"dnd":true,"text":"nghỉ trưa","emoji":":bento:"}));
    assert_eq!(r.app.slack.state().people["ULAN"].name, "Lan Vu");
    assert_eq!((f.of("dnd.teamInfo").len(), subs()), (1, n));
    assert_eq!(ask(json!({"what":"presence","users":["ULAN","lan; x"]})).await["no"], "mã người không hợp lệ");
    let many: Vec<String> = (0..61).map(|i| format!("U{i:03}")).collect();
    assert!(ask(json!({"what":"presence","users":many})).await["no"].as_str().unwrap().contains("60"));

    // A new line has to be told again.
    f.say.send("END".into()).unwrap();
    soon("đứt", || !r.app.slack.on()).await;
    soon("nối lại", || r.app.slack.on()).await;
    soon("đăng ký lại", || subs() > n).await;
}

#[tokio::test]
async fn everyone_is_called_only_when_the_page_asked_and_a_reply_can_go_to_the_channel_too() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap() } };
    ask(json!({"what":"groups"})).await;
    ask(json!({"what":"post","id":"browser-post-0001","chat":"CDEV","text":"@channel @here xem giúp, @kho-team nữa","also":true})).await;
    let m = ask(json!({"what":"post","id":"browser-post-0002","chat":"CDEV","thread":"100.000001","text":"@channel lên bản rồi","mention_all":true,"also":true})).await;
    ask(json!({"what":"post","id":"browser-post-0003","chat":"CDEV","thread":"100.000001","text":"ok @here"})).await;
    let sent = f.of("chat.postMessage");
    let one = |i: usize| (sent[i]["text"].clone(), sent[i].get("reply_broadcast").cloned(), sent[i].get("thread_ts").cloned());
    assert_eq!(one(0), ("@channel @here xem giúp, <!subteam^S01> nữa".into(), None, None));
    assert_eq!(one(1), ("<!channel> lên bản rồi".into(), Some("true".into()), Some("100.000001".into())));
    assert_eq!(one(2), ("ok @here".into(), None, Some("100.000001".into())));
    assert_eq!((&m["m"]["broadcast"], &m["m"]["by"]), (&json!(true), &json!("me")));
}

#[tokio::test]
async fn the_page_reaches_the_rest_of_slack() {
    let (r, f) = joined("reply").await;
    let all = std::sync::Mutex::new(String::new());
    let ask = |v: Value| {
        let (app, all) = (r.app.clone(), &all);
        async move {
            let got = app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()}));
            all.lock().unwrap().push_str(&got.to_string());
            got
        }
    };
    let arg = |m: &str, k: &str| -> String { f.of(m).last().and_then(|a| a.get(k).cloned()).unwrap_or_default() };

    // Emoji, groups and people, each kept a while.
    let e = ask(json!({"what":"custom_emoji"})).await;
    assert_eq!(e["items"], json!({"vui":"https://emoji.slack-edge.com/T1/vui/1.png","vui-qua":"alias:vui"}));
    ask(json!({"what":"custom_emoji"})).await;
    assert_eq!(f.of("emoji.list").len(), 1);
    assert_eq!(ask(json!({"what":"groups"})).await["items"], json!([{"id":"S01","handle":"kho-team","name":"Đội kho"}]));
    let p = ask(json!({"what":"person","user":"ULAN"})).await;
    assert_eq!((&p["real"], &p["title"], &p["tz"], &p["emoji"]), (&json!("Vu Thi Lan"), &json!("Kế toán kho"), &json!("Asia/Ho_Chi_Minh"), &json!(":calendar:")));
    assert!(p["face"].as_str().unwrap().starts_with("data:image/png;base64,"));
    ask(json!({"what":"person","user":"ULAN"})).await;
    assert_eq!(f.of("users.info").iter().filter(|a| a["user"] == "ULAN").count(), 1);

    // One chat: members, details, pins, files.
    let m = ask(json!({"what":"members","chat":"CDEV"})).await;
    assert_eq!((&m["items"], &m["next"]), (&json!(["ULAN", "UMINH"]), &json!("dXNlcjpVMDYx")));
    let m = ask(json!({"what":"members","chat":"CDEV","cursor":"dXNlcjpVMDYx"})).await;
    assert_eq!((&m["next"], arg("conversations.members", "cursor")), (&json!(""), "dXNlcjpVMDYx".to_string()));
    let i = ask(json!({"what":"info","chat":"CDEV"})).await;
    assert_eq!(i, json!({"topic":"Kho & xe","purpose":"Bàn việc kho","creator":"UMINH","created":1700000000,"members":7,"private":true,"archived":false}));
    let pins = ask(json!({"what":"pins","chat":"CDEV"})).await;
    assert_eq!((&pins["items"][0]["text"], &pins["items"][0]["pinned"]), (&json!("ghim nè"), &json!(true)));
    ask(json!({"what":"pin","chat":"CDEV","ts":"7.000001","on":false})).await;
    assert_eq!((arg("pins.remove", "channel"), arg("pins.remove", "timestamp")), ("CDEV".into(), "7.000001".into()));
    let files = ask(json!({"what":"files","chat":"CDEV"})).await;
    assert_eq!((&files["items"][0]["name"], &files["items"][0]["chat"], &files["items"][0]["ts"], &files["next"]), (&json!("bao-cao.xlsx"), &json!("CDEV"), &json!(1700000000), &json!("2")));
    let found = ask(json!({"what":"find_files","text":"báo cáo"})).await;
    assert_eq!((&found["items"][0]["id"], &found["next"], arg("search.files", "query")), (&json!("F1"), &json!(""), "báo cáo".to_string()));

    // Saved for later, and what happened to the owner.
    let saved = ask(json!({"what":"saved"})).await;
    let s: Vec<_> = saved["items"].as_array().unwrap().iter().map(|x| (x["chat"].clone(), x["m"]["ts"].clone(), x["done"].clone(), x["due"].clone())).collect();
    assert_eq!(s, [(json!("CDEV"), json!("9.000001"), json!(false), json!(1800000000)), (json!("CDEV"), json!("9.000002"), json!(true), Value::Null)]);
    ask(json!({"what":"save","chat":"CDEV","ts":"9.000001","on":true})).await;
    ask(json!({"what":"save_done","chat":"CDEV","ts":"9.000001","on":true})).await;
    assert_eq!((arg("saved.add", "item_id"), arg("saved.add", "ts"), arg("saved.update", "mark")), ("CDEV".into(), "9.000001".into(), "completed".into()));
    let a = ask(json!({"what":"activity"})).await;
    let kinds: Vec<_> = a["items"].as_array().unwrap().iter().map(|x| (x["kind"].clone(), x["at"].clone(), x["who"].clone(), x["unread"].clone())).collect();
    assert_eq!(kinds, [(json!("mention"), json!("300.000001"), json!("[BA] Minh"), json!(true)), (json!("reply"), json!("101.000001"), json!("[BA] Minh"), json!(true))]);
    assert_eq!((&a["items"][0]["m"]["thread"], arg("search.messages", "query")), (&json!("299.000001"), "<@UME>".to_string()));

    // Search with pages and order.
    let found = ask(json!({"what":"search","text":"đơn","sort":"score","page":2})).await;
    assert_eq!((&found["total"], &found["pages"], arg("search.messages", "sort"), arg("search.messages", "page")), (&json!(41), &json!(2), "score".into(), "2".into()));

    // Passing a message on, once.
    assert_eq!(ask(json!({"what":"link","chat":"CDEV","ts":"101.000001"})).await["url"], "https://kho.slack.com/archives/CDEV/p101000001");
    let fw = json!({"what":"forward","chat":"CDEV","ts":"101.000001","to":"DLAN","text":"chị xem @channel"});
    assert_eq!(ask(fw.clone()).await["ok"], true);
    assert_eq!(ask(fw).await["no"], "việc này vừa gửi rồi, bạn xem trong Slack");
    let sent = f.of("chat.postMessage");
    assert_eq!((sent.len(), sent[0]["channel"].as_str(), sent[0]["text"].as_str()), (1, "DLAN", "chị xem @channel\nhttps://kho.slack.com/archives/CDEV/p101000001"));

    // A slash command.
    assert_eq!(ask(json!({"what":"command","chat":"CDEV","text":"/Remind me họp lúc 9h"})).await, json!({"ok":true,"said":"Đã đặt nhắc & xong"}));
    assert_eq!((arg("chat.command", "command"), arg("chat.command", "text"), arg("chat.command", "channel")), ("/remind".into(), "me họp lúc 9h".into(), "CDEV".into()));
    assert!(ask(json!({"what":"command","chat":"CDEV","text":"remind me"})).await["no"].as_str().unwrap().contains("/remind"));

    // Star, mute, unread, a thread read. The sidebar is known first, as the page has it.
    ask(json!({"what":"home"})).await;
    ask(json!({"what":"star","chat":"CDEV","on":true})).await;
    ask(json!({"what":"mute","chat":"CMUTE","on":false})).await;
    ask(json!({"what":"unread","chat":"DLAN","ts":"5.000001"})).await;
    ask(json!({"what":"thread_read","chat":"CDEV","ts":"100.000001","last":"101.000001"})).await;
    let home = ask(json!({"what":"home"})).await;
    assert_eq!((&chat(&home, "CDEV")["star"], &chat(&home, "CDEV")["section"], &chat(&home, "CMUTE")["muted"], &chat(&home, "DLAN")["unread"]), (&json!(true), &json!("L1"), &json!(false), &json!(true)));
    assert_eq!(arg("stars.add", "channel"), "CDEV");
    assert_eq!((arg("users.prefs.setNotifications", "channel_ids"), arg("users.prefs.setNotifications", "global")), ("CMUTE".into(), "false".into()));
    assert!(arg("users.prefs.setNotifications", "prefs").contains(r#""name":"muted""#));
    assert_eq!(arg("conversations.mark", "ts"), "5.000000");
    assert_eq!((arg("subscriptions.thread.mark", "thread_ts"), arg("subscriptions.thread.mark", "ts")), ("100.000001".into(), "101.000001".into()));

    // Chats made, joined, changed and left.
    let made = ask(json!({"what":"create","name":"Dự án mới","private":false})).await;
    assert_eq!((&made["chat"], arg("conversations.create", "name"), arg("conversations.create", "is_private")), (&json!("CNEW"), "dự-án-mới".into(), "false".into()));
    assert_eq!(ask(json!({"what":"create","name":"trung"})).await["no"], "tên kênh này đã có rồi");
    assert!(ask(json!({"what":"create","name":"a/b"})).await["no"].as_str().unwrap().contains("tên kênh chỉ gồm"));
    ask(json!({"what":"invite","chat":"CNEW","users":["ULAN","UMINH","ULAN"]})).await;
    assert_eq!(arg("conversations.invite", "users"), "ULAN,UMINH");
    assert_eq!(ask(json!({"what":"invite","chat":"CNEW","users":["ULAN","x"]})).await["no"], "mã người không hợp lệ");
    ask(json!({"what":"topic","chat":"CNEW","text":"Bàn <dự án> & @channel"})).await;
    assert_eq!(arg("conversations.setTopic", "topic"), "Bàn &lt;dự án&gt; &amp; @channel");
    ask(json!({"what":"rename","chat":"CNEW","name":"du-an-2"})).await;
    assert_eq!(chat(&ask(json!({"what":"home"})).await, "CNEW")["name"], "du-an-2");
    let b = ask(json!({"what":"browse","q":"#kho"})).await;
    assert_eq!(b, json!({"items":[{"id":"CKHO","name":"kho-chung","topic":"chuyện kho","members":30,"in":false}],"next":""}));
    ask(json!({"what":"join","chat":"CXE"})).await;
    assert_eq!(chat(&ask(json!({"what":"home"})).await, "CXE")["name"], "xe");
    ask(json!({"what":"leave_chat","chat":"CXE"})).await;
    ask(json!({"what":"archive","chat":"CNEW"})).await;
    let home = ask(json!({"what":"home"})).await;
    assert!(chat(&home, "CXE").is_null() && chat(&home, "CNEW").is_null());
    assert_eq!((arg("conversations.leave", "channel"), arg("conversations.archive", "channel")), ("CXE".into(), "CNEW".into()));
    let g = ask(json!({"what":"group","users":["ULAN","UNEW"]})).await;
    assert_eq!((&g["chat"], arg("conversations.open", "users")), (&json!("GMP1"), "ULAN,UNEW".to_string()));
    assert_eq!(ask(json!({"what":"leave_chat","chat":"general"})).await["no"], "mã không hợp lệ");

    // The owner's own status, away and quiet hours.
    ask(json!({"what":"status","text":"Đi gặp khách","emoji":"car","until":0})).await;
    let set: Value = serde_json::from_str(&arg("users.profile.set", "profile")).unwrap();
    assert_eq!(set, json!({"status_text":"Đi gặp khách","status_emoji":":car:","status_expiration":0}));
    ask(json!({"what":"away","on":true})).await;
    ask(json!({"what":"dnd","minutes":30})).await;
    assert_eq!((arg("users.setPresence", "presence"), arg("dnd.setSnooze", "num_minutes")), ("away".into(), "30".into()));
    let mut status = ask(json!({"what":"home"})).await["me_status"].take();
    assert!(status["dnd_until"].take().as_i64().unwrap() > 1700);
    assert_eq!(status, json!({"text":"Đi gặp khách","emoji":":car:","away":true,"dnd":true,"dnd_until":null}));
    ask(json!({"what":"dnd","minutes":0})).await;
    assert_eq!(f.of("dnd.endSnooze").len(), 1);

    // Messages for later.
    let at = crate::sessions::now() / 1000 + 3600;
    assert_eq!(ask(json!({"what":"schedule","chat":"CDEV","thread":"","text":"nhắc họp @here","at":at})).await, json!({"id":"Q123"}));
    assert_eq!((arg("chat.scheduleMessage", "post_at"), arg("chat.scheduleMessage", "text")), (at.to_string(), "nhắc họp @here".into()));
    assert_eq!(ask(json!({"what":"schedule","chat":"CDEV","text":"muộn","at":at - 7200})).await["no"], "giờ hẹn đã qua rồi");
    assert_eq!(ask(json!({"what":"scheduled"})).await, json!({"items":[{"id":"Q123","chat":"CDEV","text":"họp <9h>","at":1900000000}]}));
    ask(json!({"what":"unschedule","chat":"CDEV","id":"Q123"})).await;
    assert_eq!(arg("chat.deleteScheduledMessage", "scheduled_message_id"), "Q123");

    // Typing goes over the open line, at most every 3 seconds.
    assert_eq!(ask(json!({"what":"typing","chat":"CDEV","thread":"100.000001"})).await["ok"], true);
    assert_eq!(ask(json!({"what":"typing","chat":"CDEV","thread":"100.000001"})).await["ok"], false);
    soon("đang gõ", || f.got.lock().unwrap().iter().any(|x| x.contains(r#""type":"typing""#) && x.contains(r#""channel":"CDEV""#) && x.contains(r#""thread_ts":"100.000001""#))).await;

    assert!(!all.lock().unwrap().contains("xox"));
}

#[tokio::test]
async fn a_chat_is_read_downwards_from_an_old_message() {
    let (r, f) = joined("reply").await;
    let ask = |v: Value| { let app = r.app.clone(); async move { app.slack_ask(&v).await.unwrap_or_else(|e| json!({"no":e.to_string()})) } };
    let ts = |v: &Value| -> Vec<String> { v["items"].as_array().unwrap().iter().map(|m| m["ts"].as_str().unwrap().to_string()).collect() };
    let got = ask(json!({"what":"chat","chat":"CLONG","after":"1010.000001"})).await;
    let all = ts(&got);
    assert_eq!((all.len(), all[0].as_str(), all[49].as_str(), &got["more"]), (50, "1011.000001", "1060.000001", &json!(true)));
    let asked = f.of("conversations.history").last().cloned().unwrap();
    assert_eq!((asked.get("oldest").map(String::as_str), asked.get("limit").map(String::as_str), asked.get("latest")), (Some("1010.000001"), Some("50"), None));
    // The last part, and nothing after the newest.
    let got = ask(json!({"what":"chat","chat":"CLONG","after":"1100.000001"})).await;
    assert_eq!((ts(&got).len(), ts(&got)[0].as_str(), &got["more"]), (19, "1101.000001", &json!(false)));
    let got = ask(json!({"what":"chat","chat":"CLONG","after":"1119.000001"})).await;
    assert_eq!((ts(&got).len(), &got["more"]), (0, &json!(false)));
    // Upwards it is as before: the newest ones before, oldest first.
    let got = ask(json!({"what":"chat","chat":"CLONG","before":"1050.000001"})).await;
    let up = ts(&got);
    assert_eq!((up.len(), up[0].as_str(), up.last().unwrap().as_str(), &got["more"]), (50, "1000.000001", "1049.000001", &json!(false)));
    // A time that is not one never reaches Slack.
    let n = f.of("conversations.history").len();
    for bad in ["1010", "x.000001", "1010.1", "1010.000001&latest=1", "-1.000001", "1010.0000011"] {
        for k in ["after", "before"] {
            let mut v = json!({"what":"chat","chat":"CLONG"});
            v[k] = json!(bad);
            assert_eq!(ask(v).await["no"], "mốc thời gian của tin không hợp lệ", "{k} {bad}");
        }
    }
    assert_eq!(f.of("conversations.history").len(), n);
}
