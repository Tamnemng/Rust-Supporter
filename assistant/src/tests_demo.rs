//! A made-up workplace behind the whole page, to show it: `cargo test demo -- --ignored --nocapture`, then open the
//! address it prints. DEMO_FOR=seconds, 60 when not set. Slack, the relay, Claude's answers and the repository are all
//! invented and run here: nothing of this computer is read, nothing goes out to the internet and no Claude is started.
use crate::{claude::Mode, slack::{Creds, later}, tests::rig, tests_slack::soon};
use futures::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::{Arc, Mutex}, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, sync::broadcast};
use tokio_tungstenite::tungstenite::Message;

/// id, login, shown name, full name, job.
const PEOPLE: [(&str, &str, &str, &str, &str); 14] = [
    ("UME", "tam", "Tâm", "Nguyễn Thiện Tâm", "Lập trình viên"),
    ("ULAN", "lan", "Lan Vũ", "Vũ Thị Lan", "Kế toán kho"),
    ("UMINH", "minh", "[BA] Minh", "Đỗ Quang Minh", "Phân tích nghiệp vụ"),
    ("UHUNG", "hung", "Hùng", "Trần Văn Hùng", "Lập trình viên"),
    ("UNY", "ny", "Ny", "Lê Hoàng Ny", "Kiểm thử"),
    ("UTHAO", "thao", "Thảo", "Phạm Thu Thảo", "Quản lý dự án"),
    ("UKHOA", "khoa", "Khoa", "Ngô Đăng Khoa", "Vận hành hệ thống"),
    ("UVY", "vy", "Vy", "Hà Tường Vy", "Thiết kế"),
    ("UPHUC", "phuc", "Phúc", "Lý Văn Phúc", "Trưởng kho 2"),
    ("UTRANG", "trang", "Trang", "Đinh Thu Trang", "Chăm sóc khách hàng"),
    ("UBAO", "bao", "Bảo", "Võ Gia Bảo", "Thực tập sinh"),
    ("UQUAN", "quan", "Quân", "Bùi Minh Quân", "Lập trình viên"),
    ("UHA", "ha", "Hà", "Mai Thu Hà", "Nhân sự"),
    ("UJIRA", "jira", "Jira", "Jira", ""),
];
/// Not at the computer, and with notifications paused.
const AWAY: [&str; 4] = ["UVY", "UHA", "UBAO", "UPHUC"];
const PAUSED: [&str; 2] = ["UKHOA", "UHA"];
/// Who answers the owner in a direct chat, and what he says, in turn.
const BUDDY: (&str, &str) = ("DHUNG", "UHUNG");
const SAYS: [&str; 6] = [
    "dạ anh, em xem liền",
    "ok anh, để em thử lại trên máy em rồi báo anh nha",
    "em đẩy lên nhánh rồi đó anh, anh pull về xem giúp em",
    "dạ chiều nay em xong ạ :muscle:",
    "haha ok anh :joy:",
    "em chưa hiểu lắm, anh nói rõ hơn giúp em với ạ",
];
/// One pixel, for every picture a message carries.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// Everything this Slack knows. Messages of a chat are oldest first, replies among them.
struct World {
    base: String,
    /// When it began, in seconds, and a counter that keeps every time apart.
    t0: u64,
    n: u64,
    chats: Vec<Value>,
    talk: HashMap<String, Vec<Value>>,
    members: HashMap<String, Vec<String>>,
    read: HashMap<String, String>,
    /// Thread root to the last reply the owner read.
    seen: HashMap<String, String>,
    muted: Vec<String>,
    stars: Vec<String>,
    /// chat, ts, state, due
    saved: Vec<(String, String, String, i64)>,
    scheduled: Vec<Value>,
    away: bool,
    snooze: bool,
    status: (String, String),
    uploads: HashMap<String, String>,
    answered: usize,
    news: broadcast::Sender<String>,
}

fn person(p: &(&str, &str, &str, &str, &str), status: &(String, String)) -> Value {
    let (id, login, name, real, job) = *p;
    let (text, emoji) = match id {
        "UME" => status.clone(),
        "ULAN" => ("đang họp".into(), ":calendar:".into()),
        _ => (String::new(), String::new()),
    };
    json!({"id":id,"name":login,"real_name":real,"is_bot":id == "UJIRA","deleted":false,"tz":"Asia/Ho_Chi_Minh",
        "profile":{"display_name":name,"real_name":real,"title":job,"email":if id == "UJIRA" { String::new() } else { format!("{login}@khovui.example") },"phone":"",
            "status_text":text,"status_emoji":emoji,"image_48":""}})
}

fn login(id: &str) -> &'static str {
    PEOPLE.iter().find(|p| p.0 == id).map_or("ai-do", |p| p.1)
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Oldest first, as Slack's times compare.
fn order(a: &Value, b: &Value) -> std::cmp::Ordering {
    let (x, y) = (s(a, "ts"), s(b, "ts"));
    if later(&x, &y) { std::cmp::Ordering::Greater } else if later(&y, &x) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }
}

impl World {
    /// A time `ago` minutes back, never the same twice.
    fn at(&mut self, ago: u64) -> String {
        self.n += 1;
        format!("{}.{:06}", self.t0 - ago * 60, self.n)
    }

    /// A time of this moment.
    fn now(&mut self) -> String {
        self.n += 1;
        format!("{}.{:06}", crate::sessions::now() / 1000, self.n)
    }

    fn put(&mut self, chat: &str, m: Value) -> String {
        let ts = s(&m, "ts");
        let all = self.talk.entry(chat.into()).or_default();
        all.push(m);
        all.sort_by(order);
        ts
    }

    fn say(&mut self, chat: &str, user: &str, ago: u64, text: &str) -> String {
        let ts = self.at(ago);
        self.put(chat, json!({"type":"message","ts":ts,"user":user,"text":text}))
    }

    /// A reply in the thread of `root`, which learns of it.
    fn reply(&mut self, chat: &str, root: &str, user: &str, ago: u64, text: &str) -> String {
        let ts = if ago == 0 { self.now() } else { self.at(ago) };
        self.put(chat, json!({"type":"message","ts":ts,"thread_ts":root,"user":user,"text":text}));
        if let Some(r) = self.one(chat, root) {
            r["thread_ts"] = json!(root);
            r["reply_count"] = json!(r["reply_count"].as_i64().unwrap_or(0) + 1);
            r["latest_reply"] = json!(ts);
            let mut users: Vec<Value> = r["reply_users"].as_array().cloned().unwrap_or_default();
            if !users.contains(&json!(user)) {
                users.push(json!(user));
            }
            r["reply_users"] = json!(users);
        }
        ts
    }

    fn one(&mut self, chat: &str, ts: &str) -> Option<&mut Value> {
        self.talk.get_mut(chat)?.iter_mut().find(|m| m["ts"] == ts)
    }

    /// Adds something to the message just written there.
    fn with(&mut self, chat: &str, ts: &str, k: &str, v: Value) {
        if let Some(m) = self.one(chat, ts) {
            m[k] = v;
        }
    }

    /// Reactions, each with who gave it, by ids parted by spaces.
    fn react(&mut self, chat: &str, ts: &str, all: &[(&str, &str)]) {
        let marks: Vec<Value> = all.iter().map(|(name, who)| {
            let who: Vec<&str> = who.split_whitespace().collect();
            json!({"name":name,"count":who.len(),"users":who})
        }).collect();
        self.with(chat, ts, "reactions", json!(marks));
    }

    fn file(&self, name: &str, user: &str, ts: &str) -> Value {
        let picture = name.ends_with(".png");
        let kind = if picture { "image/png" } else if name.ends_with(".xlsx") { "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" } else { "application/octet-stream" };
        let id = format!("F{}", ts.replace('.', "").chars().rev().take(8).collect::<String>());
        let mut f = json!({"id":id,"name":name,"title":name,"mimetype":kind,"size":if picture { 48_213 } else { 18_400 },"url_private":format!("{}/f/{name}", self.base),"user":user,
            "timestamp":ts.split('.').next().unwrap_or("0").parse::<u64>().unwrap_or(0),"permalink":format!("https://khovui.slack.com/files/{user}/{id}/{name}")});
        if picture {
            f["thumb_360"] = json!(format!("{}/f/{name}", self.base));
            (f["thumb_360_w"], f["thumb_360_h"], f["original_w"], f["original_h"]) = (json!(360), json!(270), json!(1200), json!(900));
        }
        f
    }

    fn kind(&self, chat: &str) -> String {
        let c = self.chats.iter().find(|c| c["id"] == chat).cloned().unwrap_or_default();
        let kind = if c["is_im"] == true { "dm" } else if c["is_mpim"] == true { "group" } else if c["is_private"] == true { "private" } else { "channel" };
        kind.into()
    }

    /// Over the open line, as Slack tells of things.
    fn tell(&self, v: Value) {
        let _ = self.news.send(v.to_string());
    }
}


fn channel(id: &str, name: &str, private: bool, topic: &str, purpose: &str) -> Value {
    json!({"id":id,"name":name,"is_channel":true,"is_private":private,"topic":{"value":topic},"purpose":{"value":purpose}})
}

impl World {
    /// Kho Vui over the last three days.
    fn new(base: String, news: broadcast::Sender<String>) -> Self {
        let t0 = crate::sessions::now() / 1000;
        let humans: Vec<String> = PEOPLE.iter().filter(|p| p.0 != "UJIRA").map(|p| p.0.to_string()).collect();
        let few = |x: &[&str]| -> Vec<String> { x.iter().map(|u| u.to_string()).collect() };
        let dev = ["UME", "UMINH", "UHUNG", "UQUAN", "UKHOA", "UNY"];
        let chats = vec![
            channel("CKHO1", "kho-tong", false, "Việc chung của kho tổng", "Nhập, xuất, kiểm kê"),
            channel("CKHO2", "kho-2", false, "Kho 2 ở Thủ Đức", "Chuyện riêng của kho 2"),
            channel("CNHAP", "nhap-hang", false, "Lịch nhập và đối chiếu", ""),
            channel("CDEV", "kho-dev", true, "Bản 2.8.9 tối nay 21h", "Bàn chuyện code của kho"),
            channel("CBUG", "bao-loi", false, "Lỗi từ Jira", ""),
            channel("CREL", "phat-hanh", false, "Ghi chú các bản", ""),
            channel("CALL", "thong-bao", false, "Thông báo của công ty", ""),
            channel("CVUI", "an-trua", false, "Trưa nay ăn gì", ""),
            channel("CPHIEM", "chuyen-phiem", false, "", "Nói chuyện ngoài lề"),
            json!({"id":"DLAN","is_im":true,"user":"ULAN"}), json!({"id":"DMINH","is_im":true,"user":"UMINH"}), json!({"id":"DHUNG","is_im":true,"user":"UHUNG"}),
            json!({"id":"DTHAO","is_im":true,"user":"UTHAO"}), json!({"id":"DNY","is_im":true,"user":"UNY"}), json!({"id":"DKHOA","is_im":true,"user":"UKHOA"}),
            json!({"id":"GLANPHUC","name":"mpdm-tam--lan--phuc-1","is_mpim":true}), json!({"id":"GREVIEW","name":"mpdm-tam--hung--quan--ny-1","is_mpim":true}),
        ];
        let mut members: HashMap<String, Vec<String>> = HashMap::new();
        for c in ["CKHO1", "CALL", "CVUI", "CPHIEM"] {
            members.insert(c.into(), humans.clone());
        }
        members.insert("CKHO2".into(), few(&["UME", "ULAN", "UPHUC", "UBAO", "UMINH"]));
        members.insert("CNHAP".into(), few(&["UME", "UPHUC", "UQUAN", "ULAN", "UTRANG"]));
        members.insert("CDEV".into(), few(&dev));
        members.insert("CBUG".into(), [few(&dev), few(&["UTHAO", "UJIRA"])].concat());
        members.insert("CREL".into(), [few(&dev), few(&["UTHAO"])].concat());
        members.insert("GLANPHUC".into(), few(&["UME", "ULAN", "UPHUC"]));
        members.insert("GREVIEW".into(), few(&["UME", "UHUNG", "UQUAN", "UNY"]));
        for c in &chats {
            if c["is_im"] == true {
                members.insert(s(c, "id"), vec!["UME".into(), s(c, "user")]);
            }
        }
        let mut w = World { base, t0, n: 0, chats, talk: HashMap::new(), members, read: HashMap::new(), seen: HashMap::new(), muted: vec!["CPHIEM".into()], stars: vec!["DLAN".into()],
            saved: vec![], scheduled: vec![], away: false, snooze: false, status: Default::default(), uploads: HashMap::new(), answered: 0, news };

        // #kho-tong
        let c = "CKHO1";
        w.say(c, "UPHUC", 4200, "Sáng nay nhập 3 xe hàng từ Bình Dương, mọi người để ý khu B nha");
        let r = w.say(c, "UTRANG", 4100, "Khách hỏi đơn `don_48213` bao giờ giao ạ?");
        w.reply(c, &r, "UPHUC", 4090, "chiều mai nha em");
        w.reply(c, &r, "UTRANG", 4085, "dạ em báo khách :ok_hand:");
        let count = w.say(c, "UTHAO", 2900, "<!here> Thứ Sáu này kiểm kê cuối năm, lịch như sau:\n1. 8h khu A\n2. 10h khu B\n3. 14h kho 2\nAi bận báo chị trước nha");
        w.with(c, &count, "pinned_to", json!([c]));
        w.react(c, &count, &[("+1", "ULAN UPHUC UME UBAO UTRANG"), ("white_check_mark", "UMINH")]);
        let b4 = w.say(c, "UPHUC", 1500, "Kệ B4 hết chỗ rồi, dồn qua B6 tạm nha");
        w.with(c, &b4, "edited", json!({"user":"UPHUC","ts":format!("{}.000000", t0 - 1490 * 60)}));
        let ask = w.say(c, "ULAN", 300, "<@UME> báo cáo tồn tuần này em xuất giúp chị file Excel với :pray:");
        w.react(c, &ask, &[("eyes", "UME")]);
        w.say(c, "UTHAO", 40, "Nhớ chốt số trước 17h hôm nay nha cả nhà");

        // #kho-2
        let c = "CKHO2";
        let scan = w.say(c, "UPHUC", 3000, "Máy quét ở kho 2 lại lỗi, quét xong bấm Lưu thì form trống trơn");
        w.reply(c, &scan, "UMINH", 2990, "<@UME> em xem giúp anh với");
        let mine = w.reply(c, &scan, "UME", 2980, "dạ em xem rồi, lỗi ở form lưu, em đang sửa ở nhánh `fix/kho-12-luu-trong`");
        w.with(c, &mine, "client_msg_id", json!("demo-by-me"));
        w.reply(c, &scan, "UPHUC", 200, "ok em :+1: sửa xong báo anh test liền");
        w.seen.insert(scan.clone(), mine);
        let pic = w.say(c, "UPHUC", 2000, "Ảnh màn hình lỗi nè");
        let f = w.file("loi-may-quet.png", "UPHUC", &pic);
        w.with(c, &pic, "files", json!([f]));
        w.say(c, "UBAO", 600, "Anh ơi kho 2 có cần em qua phụ không ạ?");

        // #nhap-hang
        let c = "CNHAP";
        w.say(c, "UQUAN", 3500, "Lịch nhập tuần sau em để ở đây nha <https://docs.khovui.example/lich-nhap|Lịch nhập hàng>");
        w.say(c, "UPHUC", 1200, "Nhà cung cấp Minh Phát báo giao trễ 1 ngày");
        let sheet = w.say(c, "UQUAN", 100, "File đối chiếu nhập hàng tháng 12, mọi người xem giúp");
        let f = w.file("doi-chieu-thang-12.xlsx", "UQUAN", &sheet);
        w.with(c, &sheet, "files", json!([f]));

        // #kho-dev
        let c = "CDEV";
        let bug = w.say(c, "UMINH", 4000, "<@UME> xem giúp anh lỗi KHO-12, chi tiết ở <https://jira.khovui.example/browse/KHO-12|KHO-12>\n• lưu xong bị trống\n• chỉ ở kho 2\n• máy quét cũ thì không bị");
        w.react(c, &bug, &[("eyes", "UME UHUNG")]);
        w.reply(c, &bug, "UHUNG", 3990, "em thử trên máy em cũng bị");
        let auto = w.reply(c, &bug, "UME", 3980, "dạ để em xem");
        w.with(c, &auto, "client_msg_id", json!("demo-by-auto"));
        w.seen.insert(bug.clone(), auto);
        w.reply(c, &bug, "UMINH", 180, "ok em, có gì báo anh");
        let slow = w.say(c, "UHUNG", 2500, "Query này chạy chậm quá, ai xem giúp em:\n```SELECT ma_kho, sum(so_luong) AS ton\nFROM ton_kho\nWHERE ngay >= '2026-12-01'\nGROUP BY ma_kho;```");
        w.reply(c, &slow, "UQUAN", 2490, "thêm index cho cột `ngay` là nhanh liền");
        w.reply(c, &slow, "UHUNG", 2480, "ok để em thêm :pray:");
        let pr = w.say(c, "UME", 1400, "PR sửa KHO-12 đây <https://git.khovui.example/kho-vui/pull/42|#42>, mọi người review giúp em");
        w.with(c, &pr, "client_msg_id", json!("demo-by-ok"));
        w.react(c, &pr, &[("eyes", "UMINH"), ("+1", "UHUNG UQUAN")]);
        let gone = w.at(1300);
        w.put(c, json!({"type":"message","ts":gone,"user":"USLACKBOT","subtype":"tombstone","text":"Tin này đã bị xoá.","hidden":true}));
        w.reply(c, &gone, "UKHOA", 1290, "ok, đã xoá bản cũ trên máy chủ thử");
        w.say(c, "UKHOA", 200, "<!subteam^S01> tối nay 21h em deploy bản 2.8.9, ai còn gì chưa merge báo em nha");
        w.say(c, "UMINH", 25, "<@UME> chiều nay em rảnh không, họp nhanh 15 phút về KHO-12 nha");

        // #bao-loi
        let c = "CBUG";
        let jira = |key: &str, title: &str, state: &str| json!({"title":format!("{key} {title}"),"title_link":format!("https://jira.khovui.example/browse/{key}"),"text":format!("*Trạng thái:* {state}"),"service_name":"Jira"});
        for (ago, key, title, state) in [(3800, "KHO-12", "Lưu bị trống ở kho 2", "Đang làm"), (900, "KHO-15", "Sai số tồn sau khi trả hàng", "Mới")] {
            let ts = w.at(ago);
            w.put(c, json!({"type":"message","ts":ts,"subtype":"bot_message","bot_id":"BJIRA","username":"Jira","text":"","attachments":[jira(key, title, state)]}));
        }
        w.say(c, "UNY", 500, "KHO-15 em test lại thấy vẫn lệch 2 thùng ở lô A12");

        // #phat-hanh
        let c = "CREL";
        let up = w.say(c, "UKHOA", 2800, "Bản 2.8.8 đã lên :rocket:");
        w.react(c, &up, &[("tada", "UME UMINH UTHAO UHUNG UNY UQUAN")]);
        let notes = w.say(c, "UKHOA", 2790, "Ghi chú bản 2.8.8:\n• Sửa in phiếu xuất\n• Thêm lọc theo kho\n• Mở báo cáo nhanh hơn");
        w.with(c, &notes, "pinned_to", json!([c]));
        w.say(c, "UKHOA", 150, "Bản 2.8.9 dự kiến tối nay 21h, có sửa KHO-12");

        // #thong-bao
        let c = "CALL";
        let hi = w.say(c, "UHA", 4300, "Chào mừng Bảo vào đội kho :tada:");
        w.react(c, &hi, &[("tada", "UME ULAN UPHUC"), ("wave", "UBAO")]);
        w.say(c, "UHA", 2000, "Lịch nghỉ Tết dương lịch: nghỉ 01/01, đi làm lại 02/01");
        w.say(c, "UHA", 1000, "<!channel> Thứ Sáu tất niên lúc 18h ở nhà hàng Sen nha mọi người :partying_face:");

        // #an-trua and #chuyen-phiem
        let lunch = w.say("CVUI", "UVY", 1500, "Trưa nay ăn gì đây :bento:");
        w.reply("CVUI", &lunch, "UBAO", 1495, "bún bò đi chị");
        w.reply("CVUI", &lunch, "UNY", 1494, "+1 bún bò");
        w.reply("CVUI", &lunch, "UVY", 1490, "chốt bún bò 11h45 nha");
        w.say("CVUI", "UNY", 60, "Hôm nay ai đi cơm tấm không :rice:");
        w.say("CPHIEM", "UBAO", 2000, "Hôm qua mọi người có xem bóng đá không");
        // A long chat with many pictures, only to measure: DEMO_HEAVY=1500 messages.
        for i in 0..std::env::var("DEMO_HEAVY").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) {
            let who = ["UQUAN", "UBAO", "UVY", "UNY"][(i / 3 % 4) as usize];
            let ts = w.say("CPHIEM", who, 6000 - i.min(5900), &format!("Tin số {i}: {}", "chuyện hôm nay ở kho kể ra thì dài lắm ".repeat((i % 7) as usize + 1)));
            if i % 12 == 0 {
                let f = w.file(&format!("anh-{i}.png"), who, &ts);
                w.with("CPHIEM", &ts, "files", json!([f]));
            }
        }
        w.say("CPHIEM", "UQUAN", 30, "Mai trời lạnh nha, nhớ mang áo khoác");

        // Direct chats
        let c = "DLAN";
        w.say(c, "ULAN", 2900, "em ơi đơn don_48213 bấm Lưu nó báo lỗi hoài");
        let me = w.say(c, "UME", 2895, "dạ chị gửi em xem lỗi với");
        w.with(c, &me, "client_msg_id", json!("demo-by-me"));
        w.say(c, "ULAN", 2890, "nó ghi là *thiếu mã kho*, mà chị chọn kho rồi");
        let ok = w.say(c, "UME", 2880, "dạ em thấy rồi, form quên gửi mã kho khi chọn sẵn, em sửa liền ạ");
        w.with(c, &ok, "client_msg_id", json!("demo-by-ok"));
        w.say(c, "ULAN", 120, "báo cáo tồn tuần này em xuất giúp chị nha, sếp cần trước 5h :pray:");
        let c = "DMINH";
        w.say(c, "UMINH", 1440, "Mai em demo bản mới cho chị Thảo nha");
        w.say(c, "UME", 1430, "dạ ok anh");
        w.say(c, "UMINH", 20, "<https://git.khovui.example/kho-vui/pull/42|PR #42> anh duyệt rồi, em merge đi");
        let c = "DHUNG";
        w.say(c, "UHUNG", 700, "anh ơi index cho bảng `ton_kho` em thêm rồi, anh xem giúp em");
        w.say(c, "UME", 690, "ok để anh xem");
        let c = "DTHAO";
        w.say(c, "UTHAO", 2000, "Tâm ơi cuối tuần gửi chị tiến độ KHO-12 nha");
        let auto = w.say(c, "UME", 1990, "dạ chị, em gửi trước thứ Sáu ạ");
        w.with(c, &auto, "client_msg_id", json!("demo-by-auto"));
        w.say("DNY", "UNY", 400, "anh ơi có bản test chưa, em test KHO-15");
        let c = "DKHOA";
        let night = w.say(c, "UKHOA", 800, "tối nay deploy anh cần em trực không");
        w.with(c, &night, "edited", json!({"user":"UKHOA","ts":format!("{}.000000", t0 - 795 * 60)}));
        w.say(c, "UME", 790, "có nha, 21h nha em");

        // Two group chats
        let c = "GLANPHUC";
        w.say(c, "UPHUC", 1000, "Số kiểm kê kho 2 em gửi chị Lan rồi nha");
        w.say(c, "ULAN", 990, "ok để chị nhập vào sổ");
        let c = "GREVIEW";
        w.say(c, "UQUAN", 300, "Chiều nay họp review code 3h nha");
        w.say(c, "UNY", 295, "ok");
        let yes = w.say(c, "UHUNG", 290, ":+1:");
        w.react(c, &yes, &[("raised_hands", "UQUAN")]);

        // Read up to six hours ago, and everything the owner wrote.
        let old = format!("{}.999999", t0 - 360 * 60);
        for (chat, all) in &w.talk {
            let read = all.iter().filter(|m| (m["thread_ts"].is_null() || m["thread_ts"] == m["ts"]) && (m["user"] == "UME" || later(&old, &s(m, "ts")))).map(|m| s(m, "ts")).max_by(|a, b| if later(a, b) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less });
            w.read.insert(chat.clone(), read.unwrap_or_else(|| "0.000000".into()));
        }
        w.saved = vec![("CDEV".into(), bug, "in_progress".into(), (t0 + 86_400) as i64), ("CKHO1".into(), count, "in_progress".into(), 0), ("CREL".into(), notes, "completed".into(), 0)];
        w.scheduled = vec![json!({"id":"Q1","channel_id":"CDEV","post_at":t0 + 14 * 3600,"text":"Nhắc mọi người review PR #42 giúp em nha","date_created":t0 - 600})];
        w
    }
}


/// Not a reply, or a reply also sent to the chat.
fn top(m: &Value) -> bool {
    m["thread_ts"].is_null() || m["thread_ts"] == m["ts"] || m["subtype"] == "thread_broadcast"
}

/// Between `oldest` and `latest` as Slack takes them, newest first, and whether more are left. With only `oldest` the
/// part starts there.
fn window(all: &[Value], a: &HashMap<String, String>) -> (Vec<Value>, bool) {
    let get = |k: &str| a.get(k).cloned().unwrap_or_default();
    let (latest, oldest, both) = (get("latest"), get("oldest"), get("inclusive") == "true");
    let limit = get("limit").parse::<usize>().unwrap_or(100).clamp(1, 1000);
    let inside: Vec<&Value> = all.iter().filter(|m| {
        let t = s(m, "ts");
        (oldest.is_empty() || later(&t, &oldest) || both && t == oldest) && (latest.is_empty() || later(&latest, &t) || both && t == latest)
    }).collect();
    let part: Vec<&Value> = if latest.is_empty() && !oldest.is_empty() {
        inside.iter().take(limit).rev().copied().collect()
    } else {
        inside.iter().rev().take(limit).copied().collect()
    };
    (part.into_iter().cloned().collect(), inside.len() > limit)
}

impl World {
    fn name(&self, chat: &str) -> String {
        self.chats.iter().find(|c| c["id"] == chat).map_or(String::new(), |c| s(c, "name"))
    }

    fn known(&self, chat: &str) -> bool {
        self.chats.iter().any(|c| c["id"] == chat)
    }

    /// As the page should see it: saved or not.
    fn shown(&self, chat: &str, m: &Value) -> Value {
        let mut m = m.clone();
        if let Some(x) = self.saved.iter().find(|x| x.0 == chat && x.1 == s(&m, "ts")) {
            m["saved"] = json!({"state":x.2});
        }
        m
    }

    fn latest(&self, chat: &str) -> String {
        self.talk.get(chat).and_then(|all| all.iter().rfind(|m| top(m))).map_or(String::new(), |m| s(m, "ts"))
    }

    /// Unread messages that call the owner, or all unread ones in a direct chat.
    fn calls(&self, chat: &str, after: &str) -> usize {
        let direct = matches!(self.kind(chat).as_str(), "dm" | "group");
        self.talk.get(chat).into_iter().flatten().filter(|m| top(m) && m["user"] != "UME" && later(&s(m, "ts"), after) && (direct || s(m, "text").contains("<@UME>") || s(m, "text").contains("<!subteam^S01>"))).count()
    }

    fn counts(&self) -> Value {
        let (mut channels, mut mpims, mut ims) = (vec![], vec![], vec![]);
        for c in &self.chats {
            let id = s(c, "id");
            let (read, last) = (self.read.get(&id).cloned().unwrap_or_default(), self.latest(&id));
            let one = json!({"id":id,"has_unreads":later(&last, &read),"mention_count":self.calls(&id, &read),"last_read":read,"latest":last});
            match self.kind(&id).as_str() {
                "dm" => ims.push(one),
                "group" => mpims.push(one),
                _ => channels.push(one),
            }
        }
        json!({"ok":true,"channels":channels,"mpims":mpims,"ims":ims})
    }

    /// Threads the owner wrote in, newest first.
    fn threads(&self) -> (Vec<Value>, usize) {
        let mut out = vec![];
        for (chat, all) in &self.talk {
            for root in all.iter().filter(|m| m["reply_count"].as_i64().unwrap_or(0) > 0) {
                let ts = s(root, "ts");
                let replies: Vec<&Value> = all.iter().filter(|m| m["thread_ts"] == ts.as_str() && m["ts"] != ts.as_str()).collect();
                if root["user"] != "UME" && !replies.iter().any(|m| m["user"] == "UME") {
                    continue;
                }
                let seen = self.seen.get(&ts).cloned().unwrap_or_default();
                let unread: Vec<Value> = replies.iter().filter(|m| m["user"] != "UME" && later(&s(m, "ts"), &seen)).map(|m| json!({"ts":m["ts"]})).collect();
                let mut r = self.shown(chat, root);
                r["channel"] = json!(chat);
                let last: Vec<Value> = replies.iter().rev().take(2).rev().map(|m| { let mut x = self.shown(chat, m); x["channel"] = json!(chat); x }).collect();
                out.push((s(root, "latest_reply"), json!({"root_msg":r,"latest_replies":last,"unread_replies":unread})));
            }
        }
        out.sort_by(|a, b| if later(&a.0, &b.0) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater });
        let n = out.iter().map(|x| x.1["unread_replies"].as_array().map_or(0, Vec::len)).sum();
        (out.into_iter().map(|x| x.1).collect(), n)
    }

    /// The owner's sidebar: three sections of channels besides Slack's own.
    fn sections(&self) -> Value {
        let ids = |x: &[&str]| -> Vec<String> { x.iter().map(|c| c.to_string()).filter(|c| self.known(c)).collect() };
        let others: Vec<String> = self.chats.iter().map(|c| s(c, "id")).filter(|c| !["CKHO1", "CKHO2", "CNHAP", "CDEV", "CBUG", "CREL", "CALL", "CVUI", "CPHIEM"].contains(&c.as_str()) && !c.starts_with(['D', 'G'])).collect();
        let one = |id: &str, name: &str, kind: &str, emoji: &str, next: &str, chats: Vec<String>| json!({"channel_section_id":id,"name":name,"type":kind,"emoji":emoji,"next_channel_section_id":next,"channel_ids_page":{"channel_ids":chats}});
        json!({"ok":true,"channel_sections":[
            one("L1", "", "stars", "", "L2", self.stars.clone()),
            one("L2", "Kho", "standard", "package", "L3", ids(&["CKHO1", "CKHO2", "CNHAP"])),
            one("L3", "Dev", "standard", "computer", "L4", ids(&["CDEV", "CBUG", "CREL"])),
            one("L4", "Chung", "standard", "speech_balloon", "L5", ids(&["CALL", "CVUI", "CPHIEM"])),
            one("L5", "", "channels", "", "L6", others),
            one("L6", "", "direct_messages", "", "L7", vec![]),
            one("L7", "", "recent_apps", "", "", vec![])]})
    }

    fn link(&self, chat: &str, ts: &str) -> String {
        let thread = self.talk.get(chat).and_then(|all| all.iter().find(|m| m["ts"] == ts)).map_or(String::new(), |m| s(m, "thread_ts"));
        let base = format!("https://khovui.slack.com/archives/{chat}/p{}", ts.replace('.', ""));
        if thread.is_empty() || thread == ts { base } else { format!("{base}?thread_ts={thread}&cid={chat}") }
    }

    /// Every file of the chats the owner is in, newest first.
    fn files(&self, chat: &str, q: &str) -> Vec<Value> {
        let mut all: Vec<Value> = vec![];
        for (c, list) in self.talk.iter().filter(|(c, _)| (chat.is_empty() || c.as_str() == chat) && self.known(c)) {
            for mut f in list.iter().flat_map(|m| m["files"].as_array().cloned().unwrap_or_default()) {
                if q.is_empty() || s(&f, "name").to_lowercase().contains(q) {
                    f["channels"] = json!([c]);
                    all.push(f);
                }
            }
        }
        all.sort_by_key(|f| std::cmp::Reverse(f["timestamp"].as_u64().unwrap_or(0)));
        all
    }
}

type Shared = Arc<Mutex<World>>;

fn no(why: &str) -> Value {
    json!({"ok":false,"error":why})
}

/// Channels the owner is not in yet, to be found and joined.
const OUTSIDE: [(&str, &str, &str, i64); 2] = [("CTUYEN", "tuyen-dung", "Tuyển người cho kho", 8), ("CXE", "xe-giao-hang", "Lịch xe giao hàng mỗi ngày", 15)];

/// What this Slack answers. What it does not know it takes as done.
fn answer(all: &Shared, method: &str, a: &HashMap<String, String>) -> Value {
    let get = |k: &str| a.get(k).cloned().unwrap_or_default();
    let ok = json!({"ok":true});
    let chat = get("channel");
    let mut w = all.lock().unwrap();
    if let Some(v) = write(all, &mut w, method, a) {
        return v;
    }
    match method {
        "auth.test" => json!({"ok":true,"user_id":"UME","user":"tam","team":"Kho Vui","team_id":"TKHOVUI","url":"https://khovui.slack.com/"}),
        "users.list" => json!({"ok":true,"members":PEOPLE.iter().map(|p| person(p, &w.status)).collect::<Vec<_>>()}),
        "users.info" => match PEOPLE.iter().find(|p| p.0 == get("user")) {
            Some(p) => json!({"ok":true,"user":person(p, &w.status)}),
            None => no("user_not_found"),
        },
        "users.conversations" => json!({"ok":true,"channels":w.chats,"response_metadata":{"next_cursor":""}}),
        "users.prefs.get" => json!({"ok":true,"prefs":{"muted_channels":w.muted.join(",")}}),
        "users.channelSections.list" => w.sections(),
        "users.getPresence" => json!({"ok":true,"presence":if w.away { "away" } else { "active" },"manual_away":w.away}),
        "dnd.info" => json!({"ok":true,"snooze_enabled":w.snooze,"dnd_enabled":false}),
        "dnd.teamInfo" => {
            let t = w.t0 as i64;
            let users: serde_json::Map<String, Value> = get("users").split(',').filter(|u| !u.is_empty()).map(|u| {
                let d = if PAUSED.contains(&u) { json!({"dnd_enabled":true,"next_dnd_start_ts":t - 3600,"next_dnd_end_ts":t + 7200}) } else { json!({"dnd_enabled":false}) };
                (u.to_string(), d)
            }).collect();
            json!({"ok":true,"users":users})
        }
        "team.info" => json!({"ok":true,"team":{"id":"TKHOVUI","name":"Kho Vui","icon":{"image_default":true}}}),
        // Pictures of custom emoji would come from the internet.
        "emoji.list" => json!({"ok":true,"emoji":{}}),
        "usergroups.list" => json!({"ok":true,"usergroups":[{"id":"S01","handle":"dev-kho","name":"Đội dev kho","date_delete":0},{"id":"S02","handle":"kho-2","name":"Đội kho 2","date_delete":0}]}),
        "client.counts" => w.counts(),
        "client.getWebSocketURL" => json!({"ok":true,"primary_websocket_url":format!("{}/ws", w.base.replace("http", "ws"))}),
        "subscriptions.thread.getView" => {
            let (threads, n) = w.threads();
            let most = get("limit").parse::<usize>().unwrap_or(25);
            json!({"ok":true,"total_unread_replies":n,"threads":threads.into_iter().take(most).collect::<Vec<_>>()})
        }
        "conversations.history" if !w.known(&chat) => no("channel_not_found"),
        "conversations.history" => {
            let list: Vec<Value> = w.talk.get(&chat).into_iter().flatten().filter(|m| top(m)).cloned().collect();
            let (part, more) = window(&list, a);
            json!({"ok":true,"messages":part.iter().map(|m| w.shown(&chat, m)).collect::<Vec<_>>(),"has_more":more})
        }
        "conversations.replies" => {
            let root = get("ts");
            let list: Vec<Value> = w.talk.get(&chat).into_iter().flatten().filter(|m| m["ts"] == root.as_str() || m["thread_ts"] == root.as_str()).cloned().collect();
            if list.is_empty() {
                return no("thread_not_found");
            }
            let mine = list.iter().any(|m| m["user"] == "UME");
            let (mut part, _) = window(&list, a);
            part.reverse();
            let part: Vec<Value> = part.iter().map(|m| {
                let mut x = w.shown(&chat, m);
                if m["ts"] == root.as_str() {
                    x["subscribed"] = json!(mine);
                }
                x
            }).collect();
            json!({"ok":true,"messages":part,"has_more":false,"response_metadata":{"next_cursor":""}})
        }
        "conversations.info" => match w.chats.iter().find(|c| c["id"] == chat.as_str()) {
            Some(c) => {
                let mut c = c.clone();
                c["num_members"] = json!(w.members.get(&chat).map_or(0, Vec::len));
                (c["creator"], c["created"], c["is_archived"]) = (json!("UTHAO"), json!(w.t0 - 200 * 86_400), json!(false));
                json!({"ok":true,"channel":c})
            }
            None => no("channel_not_found"),
        },
        "conversations.members" => json!({"ok":true,"members":w.members.get(&chat).cloned().unwrap_or_default(),"response_metadata":{"next_cursor":""}}),
        "conversations.list" => {
            let mut list: Vec<Value> = w.chats.iter().filter(|c| c["is_channel"] == true && c["is_private"] != true)
                .map(|c| json!({"id":c["id"],"name":c["name"],"topic":c["topic"],"purpose":c["purpose"],"num_members":w.members.get(&s(c, "id")).map_or(0, Vec::len),"is_member":true})).collect();
            for (id, name, topic, n) in OUTSIDE.iter().filter(|x| !w.known(x.0)) {
                list.push(json!({"id":id,"name":name,"topic":{"value":topic},"purpose":{"value":""},"num_members":n,"is_member":false}));
            }
            json!({"ok":true,"channels":list,"response_metadata":{"next_cursor":""}})
        }
        "pins.list" => {
            let items: Vec<Value> = w.talk.get(&chat).into_iter().flatten().filter(|m| m["pinned_to"].as_array().is_some_and(|p| p.contains(&json!(chat)))).map(|m| json!({"type":"message","message":w.shown(&chat, m)})).collect();
            json!({"ok":true,"items":items})
        }
        "saved.list" => {
            let items: Vec<Value> = w.saved.iter().map(|x| json!({"item_id":x.0,"item_type":"message","ts":x.1,"state":x.2,"date_due":x.3})).collect();
            json!({"ok":true,"saved_items":items})
        }
        "files.list" => json!({"ok":true,"files":w.files(&chat, ""),"paging":{"page":1,"pages":1}}),
        "files.info" => {
            let id = get("file");
            let found = w.talk.iter().find_map(|(c, list)| list.iter().find_map(|m| m["files"].as_array()?.iter().find(|f| f["id"] == id.as_str()).map(|f| (c.clone(), s(m, "ts"), f.clone()))));
            match found {
                Some((c, ts, mut f)) => {
                    let mut at = serde_json::Map::new();
                    at.insert(c, json!([{"ts":ts}]));
                    f["shares"] = json!({"public":at});
                    json!({"ok":true,"file":f})
                }
                None => no("file_not_found"),
            }
        }
        "search.files" => json!({"ok":true,"files":{"matches":w.files("", &get("query").to_lowercase()),"paging":{"page":1,"pages":1}}}),
        "search.messages" => {
            let q = get("query");
            let words: Vec<String> = q.split_whitespace().filter(|x| !x.contains(':') || x.starts_with("<@")).map(str::to_lowercase).collect();
            let mut found: Vec<Value> = vec![];
            for (c, list) in w.talk.iter().filter(|(c, _)| w.known(c)) {
                for m in list.iter().filter(|m| !words.is_empty() && words.iter().all(|x| s(m, "text").to_lowercase().contains(x.as_str()))) {
                    let mut one = w.shown(c, m);
                    one["channel"] = json!({"id":c,"name":w.name(c)});
                    one["permalink"] = json!(w.link(c, &s(m, "ts")));
                    found.push(one);
                }
            }
            found.sort_by(|x, y| order(y, x));
            let total = found.len();
            found.truncate(40);
            json!({"ok":true,"messages":{"total":total,"paging":{"pages":1,"page":1,"total":total},"matches":found}})
        }
        "chat.getPermalink" => json!({"ok":true,"permalink":w.link(&chat, &get("message_ts"))}),
        "chat.scheduledMessages.list" => json!({"ok":true,"scheduled_messages":w.scheduled}),
        "chat.command" => json!({"ok":true,"response":"Đã hẹn nhắc. Đây là bản thử nên sẽ không nhắc thật."}),
        // Calls would need Amazon's servers, and the activity list is made from mentions and threads.
        "rooms.join" => no("not_allowed"),
        "activity.feed" => no("unknown_method"),
        _ => ok,
    }
}


/// Hùng sees the owner's message, types a few seconds and answers.
fn buddy(all: Shared) {
    tokio::spawn(async move {
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            all.lock().unwrap().tell(json!({"type":"user_typing","channel":BUDDY.0,"user":BUDDY.1}));
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut w = all.lock().unwrap();
        let said = SAYS[w.answered % SAYS.len()];
        w.answered += 1;
        let ts = w.now();
        w.put(BUDDY.0, json!({"type":"message","ts":ts,"user":BUDDY.1,"text":said}));
        w.tell(json!({"type":"message","channel":BUDDY.0,"channel_type":"im","user":BUDDY.1,"ts":ts,"text":said}));
    });
}

/// A message of the owner, with the files it carries, told over the line as Slack does.
#[allow(clippy::too_many_arguments)]
fn post(all: &Shared, w: &mut World, chat: &str, thread: &str, text: &str, mark: &str, also: bool, files: &[String]) -> Value {
    if !w.known(chat) {
        return no("channel_not_found");
    }
    if !thread.is_empty() && w.one(chat, thread).is_none() {
        return no("thread_not_found");
    }
    let ts = if thread.is_empty() {
        let ts = w.now();
        w.put(chat, json!({"type":"message","ts":ts,"user":"UME","text":text}))
    } else {
        w.reply(chat, thread, "UME", 0, text)
    };
    if !mark.is_empty() {
        w.with(chat, &ts, "client_msg_id", json!(mark));
    }
    if also {
        w.with(chat, &ts, "subtype", json!("thread_broadcast"));
    }
    if !files.is_empty() {
        let mut list: Vec<Value> = files.iter().map(|f| w.file(f, "UME", &ts)).collect();
        // As Slack does: a picture comes first without its small copy, which follows a moment later.
        let late: Vec<String> = list.iter_mut().filter(|f| f["thumb_360"].is_string()).map(|f| {
            for k in ["thumb_360", "thumb_360_w", "thumb_360_h"] {
                if let Some(o) = f.as_object_mut() {
                    o.remove(k);
                }
            }
            s(f, "id")
        }).collect();
        w.with(chat, &ts, "files", json!(list));
        w.with(chat, &ts, "subtype", json!("file_share"));
        if !late.is_empty() {
            let (all, chat, ts) = (all.clone(), chat.to_string(), ts.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                let mut w = all.lock().unwrap();
                let base = w.base.clone();
                if let Some(m) = w.one(&chat, &ts) {
                    for f in m["files"].as_array_mut().into_iter().flatten().filter(|f| late.contains(&s(f, "id"))) {
                        (f["thumb_360"], f["thumb_360_w"], f["thumb_360_h"]) = (json!(format!("{base}/f/{}", s(f, "name"))), json!(360), json!(270));
                    }
                }
                for id in late {
                    w.tell(json!({"type":"file_change","file_id":id,"file":{"id":id}}));
                }
            });
        }
    }
    if thread.is_empty() || also {
        w.read.insert(chat.into(), ts.clone());
    }
    let m = w.one(chat, &ts).cloned().unwrap_or_default();
    let mut news = m.clone();
    news["channel"] = json!(chat);
    if w.kind(chat) == "dm" {
        news["channel_type"] = json!("im");
    }
    w.tell(news);
    if !thread.is_empty() && let Some(root) = w.one(chat, thread).cloned() {
        w.tell(json!({"type":"message","subtype":"message_replied","channel":chat,"ts":ts,"message":root}));
    }
    if chat == BUDDY.0 && thread.is_empty() && w.answered < 12 {
        buddy(all.clone());
    }
    json!({"ok":true,"channel":chat,"ts":ts,"message":m})
}

/// What changes something. None for what only reads.
fn write(all: &Shared, w: &mut World, method: &str, a: &HashMap<String, String>) -> Option<Value> {
    let get = |k: &str| a.get(k).cloned().unwrap_or_default();
    let ok = json!({"ok":true});
    let (chat, ts) = (get("channel"), get("timestamp"));
    Some(match method {
        "users.prefs.setNotifications" => {
            let c = get("channel_ids");
            w.muted.retain(|x| *x != c);
            if get("prefs").contains(r#""value":"true""#) {
                w.muted.push(c);
            }
            ok
        }
        "subscriptions.thread.mark" => {
            w.seen.insert(get("thread_ts"), get("ts"));
            ok
        }
        "users.setPresence" => {
            w.away = get("presence") == "away";
            ok
        }
        "dnd.setSnooze" => {
            w.snooze = true;
            json!({"ok":true,"snooze_enabled":true})
        }
        "dnd.endSnooze" => {
            w.snooze = false;
            ok
        }
        "users.profile.set" => {
            let p: Value = serde_json::from_str(&get("profile")).unwrap_or_default();
            w.status = (s(&p, "status_text"), s(&p, "status_emoji"));
            ok
        }
        "chat.postMessage" => post(all, w, &chat, &get("thread_ts"), &get("text"), &get("client_msg_id"), get("reply_broadcast") == "true", &[]),
        "chat.update" => {
            let (at, now) = (get("ts"), w.now());
            let Some(m) = w.one(&chat, &at) else { return Some(no("message_not_found")) };
            if m["user"] != "UME" {
                return Some(no("cant_update_message"));
            }
            m["text"] = json!(get("text"));
            m["edited"] = json!({"user":"UME","ts":now});
            let m = m.clone();
            w.tell(json!({"type":"message","subtype":"message_changed","channel":chat,"ts":now,"message":m}));
            ok
        }
        "chat.delete" => {
            let (at, now) = (get("ts"), w.now());
            let Some(list) = w.talk.get_mut(&chat) else { return Some(no("channel_not_found")) };
            let n = list.len();
            list.retain(|m| !(m["ts"] == at.as_str() && m["user"] == "UME"));
            if list.len() == n {
                return Some(no("cant_delete_message"));
            }
            w.tell(json!({"type":"message","subtype":"message_deleted","channel":chat,"ts":now,"deleted_ts":at}));
            ok
        }
        "reactions.add" | "reactions.remove" => {
            let (name, on) = (get("name"), method == "reactions.add");
            let Some(m) = w.one(&chat, &ts) else { return Some(no("message_not_found")) };
            let mut marks = m["reactions"].as_array().cloned().unwrap_or_default();
            let i = marks.iter().position(|r| r["name"] == name.as_str());
            let had = i.is_some_and(|i| marks[i]["users"].as_array().is_some_and(|u| u.contains(&json!("UME"))));
            if on == had {
                return Some(no(if on { "already_reacted" } else { "no_reaction" }));
            }
            match i {
                Some(i) => {
                    let mut users = marks[i]["users"].as_array().cloned().unwrap_or_default();
                    if on {
                        users.push(json!("UME"));
                    } else {
                        users.retain(|u| u != "UME");
                    }
                    if users.is_empty() {
                        marks.remove(i);
                    } else {
                        marks[i]["count"] = json!(users.len());
                        marks[i]["users"] = json!(users);
                    }
                }
                None => marks.push(json!({"name":name,"count":1,"users":["UME"]})),
            }
            m["reactions"] = json!(marks);
            w.tell(json!({"type":if on { "reaction_added" } else { "reaction_removed" },"user":"UME","reaction":name,"item":{"type":"message","channel":chat,"ts":ts}}));
            ok
        }
        "conversations.mark" => {
            let at = get("ts");
            w.read.insert(chat.clone(), at.clone());
            let kind = match w.kind(&chat).as_str() {
                "dm" => "im_marked",
                "group" => "mpim_marked",
                "private" => "group_marked",
                _ => "channel_marked",
            };
            let n = w.calls(&chat, &at);
            w.tell(json!({"type":kind,"channel":chat,"ts":at,"mention_count":n}));
            ok
        }
        "pins.add" | "pins.remove" => {
            let on = method == "pins.add";
            let Some(m) = w.one(&chat, &ts) else { return Some(no("message_not_found")) };
            m["pinned_to"] = if on { json!([chat]) } else { json!([]) };
            ok
        }
        "saved.add" | "saved.delete" | "saved.update" => {
            let (c, at) = (get("item_id"), get("ts"));
            w.saved.retain(|x| method == "saved.update" || !(x.0 == c && x.1 == at));
            match method {
                "saved.add" => w.saved.insert(0, (c, at, "in_progress".into(), 0)),
                "saved.update" => {
                    for x in w.saved.iter_mut().filter(|x| x.0 == c && x.1 == at) {
                        x.2 = if get("mark") == "completed" { "completed" } else { "in_progress" }.into();
                    }
                }
                _ => {}
            }
            ok
        }
        "stars.add" | "stars.remove" => {
            w.stars.retain(|x| *x != chat);
            if method == "stars.add" {
                w.stars.push(chat);
            }
            ok
        }
        "chat.scheduleMessage" => {
            w.n += 1;
            let id = format!("Q{}", w.n);
            let at: u64 = get("post_at").parse().unwrap_or(0);
            w.scheduled.push(json!({"id":id,"channel_id":chat,"post_at":at,"text":get("text"),"date_created":w.t0}));
            json!({"ok":true,"scheduled_message_id":id,"post_at":at})
        }
        "chat.deleteScheduledMessage" => {
            let id = get("scheduled_message_id");
            w.scheduled.retain(|m| m["id"] != id.as_str());
            ok
        }
        "files.getUploadURLExternal" => {
            w.n += 1;
            let id = format!("FUP{}", w.n);
            w.uploads.insert(id.clone(), get("filename"));
            json!({"ok":true,"upload_url":format!("{}/up/{id}", w.base),"file_id":id})
        }
        "files.completeUploadExternal" => {
            let list: Value = serde_json::from_str(&get("files")).unwrap_or_default();
            let names: Vec<String> = list.as_array().into_iter().flatten().filter_map(|f| w.uploads.get(&s(f, "id")).cloned()).collect();
            post(all, w, &get("channel_id"), &get("thread_ts"), &get("initial_comment"), "", false, &names)
        }
        _ => return chats(w, method, a),
    })
}

/// Chats made, joined, opened, changed and left.
fn chats(w: &mut World, method: &str, a: &HashMap<String, String>) -> Option<Value> {
    let get = |k: &str| a.get(k).cloned().unwrap_or_default();
    let ok = json!({"ok":true});
    let chat = get("channel");
    Some(match method {
        "conversations.create" => {
            let name = get("name");
            if w.chats.iter().any(|c| c["name"] == name.as_str()) || OUTSIDE.iter().any(|x| x.1 == name) {
                return Some(no("name_taken"));
            }
            w.n += 1;
            let id = format!("CNEW{}", w.n);
            w.chats.push(channel(&id, &name, get("is_private") == "true", "", ""));
            w.members.insert(id.clone(), vec!["UME".into()]);
            w.read.insert(id.clone(), "0.000000".into());
            json!({"ok":true,"channel":{"id":id,"name":name}})
        }
        "conversations.invite" => {
            let list = w.members.entry(chat).or_default();
            for u in get("users").split(',').filter(|u| !u.is_empty()) {
                if !list.iter().any(|x| x == u) {
                    list.push(u.into());
                }
            }
            ok
        }
        "conversations.join" => {
            let Some((id, name, topic, _)) = OUTSIDE.iter().find(|x| x.0 == chat) else { return Some(no("channel_not_found")) };
            if !w.known(id) {
                w.chats.push(channel(id, name, false, topic, ""));
                w.members.insert(id.to_string(), PEOPLE.iter().filter(|p| p.0 != "UJIRA").take(8).map(|p| p.0.to_string()).collect());
                let hi = w.say(id, "UHA", 600, "Mọi người nhớ cập nhật ở đây mỗi sáng nha");
                w.read.insert(id.to_string(), hi);
            }
            json!({"ok":true,"channel":{"id":id,"name":name}})
        }
        "conversations.leave" | "conversations.archive" => {
            w.chats.retain(|c| c["id"] != chat.as_str());
            ok
        }
        "conversations.setTopic" => {
            let Some(c) = w.chats.iter_mut().find(|c| c["id"] == chat.as_str()) else { return Some(no("channel_not_found")) };
            c["topic"] = json!({"value":get("topic")});
            ok
        }
        "conversations.rename" => {
            let name = get("name");
            let Some(c) = w.chats.iter_mut().find(|c| c["id"] == chat.as_str()) else { return Some(no("channel_not_found")) };
            c["name"] = json!(name);
            json!({"ok":true,"channel":{"id":chat,"name":name}})
        }
        // One person is a direct chat, several a group, made the first time.
        "conversations.open" => {
            let mut users: Vec<String> = get("users").split(',').filter(|u| !u.is_empty() && *u != "UME").map(Into::into).collect();
            users.sort();
            if users.is_empty() || users.iter().any(|u| !PEOPLE.iter().any(|p| p.0 == u)) {
                return Some(no("user_not_found"));
            }
            let mut all = users.clone();
            all.push("UME".into());
            all.sort();
            let found = w.chats.iter().map(|c| s(c, "id")).find(|id| {
                let mut m = w.members.get(id).cloned().unwrap_or_default();
                m.sort();
                m == all && (users.len() > 1) == id.starts_with('G')
            });
            let id = match found {
                Some(id) => id,
                None => {
                    w.n += 1;
                    let id = if users.len() == 1 { format!("D{}", &users[0][1..]) } else { format!("GNEW{}", w.n) };
                    let c = if users.len() == 1 {
                        json!({"id":id,"is_im":true,"user":users[0]})
                    } else {
                        json!({"id":id,"name":format!("mpdm-tam--{}-1", users.iter().map(|u| login(u)).collect::<Vec<_>>().join("--")),"is_mpim":true})
                    };
                    w.chats.push(c);
                    w.members.insert(id.clone(), all);
                    w.read.insert(id.clone(), "0.000000".into());
                    id
                }
            };
            json!({"ok":true,"channel":{"id":id}})
        }
        _ => return None,
    })
}


fn decode(x: &str) -> String {
    let (b, mut out, mut i) = (x.as_bytes(), vec![], 0);
    while i < b.len() {
        match (b[i], x.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(n)) => { out.push(n); i += 3; }
            (b'+', _) => { out.push(b' '); i += 1; }
            (c, _) => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn respond(sock: &mut tokio::net::TcpStream, kind: &str, body: &[u8]) {
    let _ = sock.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).as_bytes()).await;
    let _ = sock.write_all(body).await;
}

/// The open line: what happens is told, and presence is answered when the page follows somebody.
async fn line(sock: tokio::net::TcpStream, all: Shared) {
    let mut news = all.lock().unwrap().news.subscribe();
    let Ok(mut ws) = tokio_tungstenite::accept_async(sock).await else { return };
    if ws.send(Message::text(r#"{"type":"hello"}"#)).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            x = news.recv() => match x {
                Ok(x) => if ws.send(Message::text(x)).await.is_err() { return },
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return,
            },
            x = ws.next() => match x {
                Some(Ok(Message::Text(t))) if t.as_str().contains("presence_sub") => {
                    let asked: Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                    let ids: Vec<String> = asked["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect();
                    let (away, on): (Vec<String>, Vec<String>) = ids.into_iter().partition(|u| AWAY.contains(&u.as_str()));
                    for (users, presence) in [(on, "active"), (away, "away")] {
                        if !users.is_empty() && ws.send(Message::text(json!({"type":"presence_change","presence":presence,"users":users}).to_string())).await.is_err() {
                            return;
                        }
                    }
                }
                Some(Ok(_)) => {}
                _ => return,
            },
        }
    }
}

/// This Slack on a port of this computer. Its address is the one the assistant signs in to.
async fn slack() -> (String, Shared) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let all: Shared = Arc::new(Mutex::new(World::new(base.clone(), broadcast::channel(256).0)));
    let world = all.clone();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l.accept().await {
            let all = world.clone();
            tokio::spawn(async move {
                let mut b = [0; 7];
                if sock.peek(&mut b).await.is_err() {
                    return;
                }
                if &b == b"GET /ws" {
                    return line(sock, all).await;
                }
                let mut buf = vec![];
                let (head, body) = loop {
                    let mut b = vec![0; 65536];
                    let k = sock.read(&mut b).await.unwrap_or(0);
                    if k == 0 {
                        return;
                    }
                    buf.extend(&b[..k]);
                    let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buf[..i]).to_string();
                    let len: usize = head.to_lowercase().lines().find_map(|x| x.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
                    if buf.len() >= i + 4 + len {
                        break (head, buf[i + 4..].to_vec());
                    }
                };
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                if path.starts_with("/up/") {
                    return respond(&mut sock, "text/plain", b"OK").await;
                }
                if let Some(name) = path.strip_prefix("/f/") {
                    use base64::Engine;
                    if name.ends_with(".png") {
                        let png = base64::engine::general_purpose::STANDARD.decode(PNG).unwrap();
                        return respond(&mut sock, "image/png", &png).await;
                    }
                    return respond(&mut sock, "application/octet-stream", "Bản thử: file này là dữ liệu giả.".as_bytes()).await;
                }
                let method = path.trim_start_matches("/api/").to_string();
                let text = String::from_utf8_lossy(&body).to_string();
                let args: HashMap<String, String> = text.split('&').filter_map(|x| x.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
                let v = answer(&all, &method, &args).to_string();
                respond(&mut sock, "application/json", v.as_bytes()).await;
            });
        }
    });
    (base, all)
}

// ---- a repository of the warehouse's code ----

const CODE: [(&str, &str); 26] = [
    (".gitignore", "node_modules/\ndist/\n__pycache__/\n*.log\n.env\n"),
    ("README.md", "# Kho Vui\n\nPhần mềm quản lý kho: nhập, xuất, tồn và kiểm kê.\n\n- `src/` máy chủ (TypeScript)\n- `web/` giao diện\n- `api/` dịch vụ quét mã (Go)\n- `tools/` công cụ nhập và báo cáo (Python)\n"),
    ("package.json", "{\n  \"name\": \"kho-vui\",\n  \"version\": \"2.8.9\",\n  \"private\": true,\n  \"scripts\": { \"start\": \"node dist/server.js\", \"test\": \"vitest run\" }\n}\n"),
    ("tsconfig.json", "{\n  \"compilerOptions\": { \"target\": \"es2022\", \"module\": \"nodenext\", \"strict\": true, \"outDir\": \"dist\" }\n}\n"),
    ("src/server.ts", "import { createServer } from 'node:http';\nimport { donHang } from './routes/don-hang.js';\nimport { tonKho } from './routes/ton-kho.js';\n\nconst routes = { '/don-hang': donHang, '/ton-kho': tonKho };\ncreateServer((req, res) => (routes[req.url ?? ''] ?? notFound)(req, res)).listen(8080);\n\nfunction notFound(_req, res) {\n  res.writeHead(404).end();\n}\n"),
    ("src/routes/don-hang.ts", "import { luuDon } from '../db/ket-noi.js';\n\nexport async function donHang(req, res) {\n  const don = await docJson(req);\n  await luuDon(don);\n  res.writeHead(200).end('ok');\n}\n\nasync function docJson(req) {\n  let s = '';\n  for await (const x of req) s += x;\n  return JSON.parse(s);\n}\n"),
    ("src/routes/ton-kho.ts", "import { tonTheoKho } from '../db/ket-noi.js';\n\nexport async function tonKho(_req, res) {\n  const rows = await tonTheoKho();\n  res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(rows));\n}\n"),
    ("src/db/ket-noi.ts", "import { readFileSync } from 'node:fs';\n\nconst TON = readFileSync(new URL('./truy-van.sql', import.meta.url), 'utf8');\n\nexport async function luuDon(don) {\n  return db.run('INSERT INTO don_hang(ma, ma_kho) VALUES(?, ?)', don.ma, don.maKho);\n}\n\nexport async function tonTheoKho() {\n  return db.all(TON);\n}\n"),
    ("src/db/truy-van.sql", "SELECT ma_kho, sum(so_luong) AS ton\nFROM ton_kho\nWHERE ngay >= date('now', '-30 day')\nGROUP BY ma_kho;\n"),
    ("src/lib/tien.ts", "/** 1500000 -> \"1.500.000 ₫\" */\nexport function tien(n: number): string {\n  return n.toLocaleString('vi-VN') + ' ₫';\n}\n"),
    ("src/lib/ngay.ts", "export function ngayVN(d: Date): string {\n  return d.toLocaleDateString('vi-VN');\n}\n"),
    ("web/index.html", "<!doctype html>\n<html lang=\"vi\">\n<head><meta charset=\"utf-8\"><title>Kho Vui</title><link rel=\"stylesheet\" href=\"style.css\"></head>\n<body>\n  <main id=\"app\"></main>\n  <script src=\"app.js\"></script>\n</body>\n</html>\n"),
    ("web/style.css", "body { font: 15px/1.5 system-ui, sans-serif; margin: 0; }\nmain { max-width: 960px; margin: 0 auto; padding: 16px; }\n.loi { color: #b42318; }\n"),
    ("web/app.js", "import { formLuu } from './kho/form-luu.js';\n\ndocument.getElementById('app').append(formLuu());\n"),
    ("web/kho/form-luu.js", "export function formLuu() {\n  const f = document.createElement('form');\n  f.addEventListener('submit', async (e) => {\n    e.preventDefault();\n    const ma = f.elements.ma.value;\n    await fetch('/don-hang', { method: 'POST', body: JSON.stringify({ ma }) });\n  });\n  return f;\n}\n"),
    ("api/go.mod", "module khovui/api\n\ngo 1.23\n"),
    ("api/main.go", "package main\n\nimport (\n\t\"log\"\n\t\"net/http\"\n\n\t\"khovui/api/kho\"\n)\n\nfunc main() {\n\thttp.HandleFunc(\"/quet\", kho.Quet)\n\tlog.Fatal(http.ListenAndServe(\":9090\", nil))\n}\n"),
    ("api/kho/kho.go", "package kho\n\nimport \"net/http\"\n\n// Quet nhận một mã vạch từ máy quét.\nfunc Quet(w http.ResponseWriter, r *http.Request) {\n\tma := r.URL.Query().Get(\"ma\")\n\tif ma == \"\" {\n\t\thttp.Error(w, \"thiếu mã\", http.StatusBadRequest)\n\t\treturn\n\t}\n\tw.Write([]byte(ma))\n}\n"),
    ("tools/nhap_csv.py", "\"\"\"Nhập hàng từ file CSV của nhà cung cấp.\"\"\"\nimport csv\n\n\ndef doc(path):\n    with open(path, encoding=\"utf-8\") as f:\n        return [dict(r) for r in csv.DictReader(f)]\n"),
    ("tools/bao_cao.py", "\"\"\"Báo cáo tồn kho theo tuần.\"\"\"\n\n\ndef tong(rows):\n    return sum(int(r[\"so_luong\"]) for r in rows)\n"),
    ("tools/requirements.txt", "openpyxl==3.1.5\n"),
    ("scripts/deploy.ps1", "param([string]$Ban = \"2.8.9\")\nWrite-Host \"Lên bản $Ban\"\nnpm run build\n"),
    ("scripts/backup.sh", "#!/bin/sh\nset -e\nsqlite3 kho.db \".backup kho-$(date +%F).db\"\n"),
    ("migrations/001_tao_bang.sql", "CREATE TABLE don_hang(ma TEXT PRIMARY KEY, ma_kho TEXT);\nCREATE TABLE ton_kho(ma_kho TEXT, ma_hang TEXT, so_luong INTEGER, ngay TEXT);\n"),
    ("tests/tien.test.ts", "import { expect, test } from 'vitest';\nimport { tien } from '../src/lib/tien.js';\n\ntest('viết tiền', () => expect(tien(1500000)).toBe('1.500.000 ₫'));\n"),
    ("docs/huong-dan.md", "# Hướng dẫn\n\n1. `npm install`\n2. `npm test`\n3. `npm start`, mở http://localhost:8080\n"),
];

/// The fix of KHO-12, on its own branch.
const FIX: [(&str, &str); 3] = [
    ("web/kho/form-luu.js", "export function formLuu(khoChon) {\n  const f = document.createElement('form');\n  f.addEventListener('submit', async (e) => {\n    e.preventDefault();\n    const ma = f.elements.ma.value;\n    // Kho chọn sẵn thì ô kho bị khoá và không gửi đi, nên lấy từ đây.\n    const maKho = f.elements.ma_kho?.value || khoChon;\n    if (!maKho) return hienLoi(f, 'Bạn chọn kho trước nhé');\n    await fetch('/don-hang', { method: 'POST', body: JSON.stringify({ ma, maKho }) });\n  });\n  return f;\n}\n\nfunction hienLoi(f, chu) {\n  const p = document.createElement('p');\n  p.className = 'loi';\n  p.textContent = chu;\n  f.append(p);\n}\n"),
    ("src/routes/don-hang.ts", "import { luuDon } from '../db/ket-noi.js';\n\nexport async function donHang(req, res) {\n  const don = await docJson(req);\n  if (!don.maKho) return res.writeHead(400).end('thiếu mã kho');\n  await luuDon(don);\n  res.writeHead(200).end('ok');\n}\n\nasync function docJson(req) {\n  let s = '';\n  for await (const x of req) s += x;\n  return JSON.parse(s);\n}\n"),
    ("tests/don-hang.test.ts", "import { expect, test } from 'vitest';\n\ntest('đơn thiếu mã kho bị trả về 400', async () => {\n  const r = await fetch('http://localhost:8080/don-hang', { method: 'POST', body: '{\"ma\":\"don_48213\"}' });\n  expect(r.status).toBe(400);\n});\n"),
];

/// Work on the Excel export, not committed yet.
const OPEN: [(&str, &str); 4] = [
    ("tools/bao_cao.py", "\"\"\"Báo cáo tồn kho theo tuần.\"\"\"\nfrom openpyxl import Workbook\n\n\ndef tong(rows):\n    return sum(int(r[\"so_luong\"]) for r in rows)\n\n\ndef xuat_excel(rows, path):\n    wb = Workbook()\n    ws = wb.active\n    ws.append([\"Mã kho\", \"Tồn\"])\n    for r in rows:\n        ws.append([r[\"ma_kho\"], r[\"ton\"]])\n    wb.save(path)\n"),
    ("src/routes/ton-kho.ts", "import { tonTheoKho } from '../db/ket-noi.js';\n\nexport async function tonKho(req, res) {\n  const rows = await tonTheoKho();\n  if (req.headers.accept?.includes('spreadsheet')) return guiExcel(res, rows);\n  res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(rows));\n}\n\nfunction guiExcel(res, rows) {\n  // TODO: gọi tools/bao_cao.py\n  res.writeHead(501).end();\n}\n"),
    ("web/app.js", "import { formLuu } from './kho/form-luu.js';\nimport { nutXuat } from './kho/xuat-excel.js';\n\ndocument.getElementById('app').append(formLuu(), nutXuat());\n"),
    ("web/kho/xuat-excel.js", "export function nutXuat() {\n  const b = document.createElement('button');\n  b.textContent = 'Xuất Excel';\n  b.addEventListener('click', () => { location.href = '/ton-kho?excel=1'; });\n  return b;\n}\n"),
];

fn git(dir: &Path, args: &[&str]) {
    let o = std::process::Command::new("git").current_dir(dir).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", dir.join(".no-global-config"))
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=nul", "-c", "core.autocrlf=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn files(dir: &Path, all: &[(&str, &str)]) {
    for (name, text) in all {
        let f = dir.join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
}

/// kho-vui: main, the branch of the fix in a worktree of its own, and the owner at work on another branch.
fn repository(top: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let (repo, lane) = (top.join("code/kho-vui"), top.join("lanes/kho-vui-kho-12"));
    std::fs::create_dir_all(&repo).unwrap();
    git(top, &["init", "-q", "--bare", "origin-kho-vui.git"]);
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "Tâm"]);
    git(&repo, &["config", "user.email", "tam@khovui.example"]);
    git(&repo, &["remote", "add", "origin", &top.join("origin-kho-vui.git").to_string_lossy()]);
    files(&repo, &CODE[..20]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "Khởi tạo kho-vui"]);
    files(&repo, &CODE[20..]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "Thêm script, migration và hướng dẫn"]);
    git(&repo, &["push", "-q", "origin", "main"]);
    git(&repo, &["switch", "-q", "-c", "fix/kho-12-luu-trong"]);
    files(&repo, &FIX);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "KHO-12: gửi mã kho khi kho được chọn sẵn"]);
    git(&repo, &["switch", "-q", "main"]);
    git(&repo, &["switch", "-q", "-c", "feat/xuat-excel"]);
    git(&repo, &["worktree", "add", "-q", &lane.to_string_lossy(), "fix/kho-12-luu-trong"]);
    files(&repo, &OPEN);
    git(&repo, &["add", "tools/bao_cao.py"]);
    (repo, lane)
}

// ---- the assistant's side ----

/// Claude's made-up answers. Nothing is changed and nothing is run.
fn think(prompt: &str, mode: Mode, _: &Path) -> Value {
    match mode {
        Mode::Read => {
            let who = if prompt.contains("Hùng") { "Hùng" } else if prompt.contains("Ny") { "Ny" } else { "" };
            json!({"kind":"reply","helper":"","title":format!("{} nhắn trong chat riêng", if who.is_empty() { "Có người" } else { who }),"summary":"Tin trả lời bình thường, chưa cần làm gì thêm.",
                "go":false,"session":"","plan":"","repo":"","draft":"ok em, cảm ơn em nha","to":who,"status":"","learn":"","events":[],"status_from":"","learn_from":"","auto":"",
                "send_after":false,"look":"","ended":false,"about":0,"question":"","priority":"thường: chỉ là trả lời"})
        }
        Mode::Learn => json!({"habits":[]}),
        Mode::Judge => json!({"allow":false,"why":"bản thử không chạy lệnh nào"}),
        _ => json!({"summary":"Bản thử: không làm gì thật.","draft":"","question":"","file":""}),
    }
}

/// A task as it would stand after a while of work.
#[derive(Default)]
struct Job<'a> {
    channel: &'a str,
    status: &'a str,
    kind: &'a str,
    title: &'a str,
    summary: &'a str,
    plan: &'a str,
    draft: &'a str,
    question: &'a str,
    report: &'a str,
    quote: &'a str,
    priority: &'a str,
    link: String,
    /// Minutes since it last changed.
    ago: i64,
}

fn job(db: &crate::store::Db, j: Job) -> i64 {
    let id = db.create(j.channel, j.channel).unwrap();
    db.0.execute("UPDATE tasks SET status=?1,kind=?2,title=?3,summary=?4,plan=?5,draft=?6,question=?7,report=?8,quote=?9,priority=?10,link=?11,target=?12,
        updated=unixepoch()-?13*60,started=unixepoch()-?13*60 WHERE id=?14",
        rusqlite::params![j.status, j.kind, j.title, j.summary, j.plan, j.draft, j.question, j.report, j.quote, j.priority, j.link, if j.draft.is_empty() { "" } else { j.channel }, j.ago, id]).unwrap();
    id
}

/// Slack's link to the last message of `user` in `chat`.
fn link_of(all: &Shared, chat: &str, user: &str) -> String {
    let w = all.lock().unwrap();
    let ts = w.talk.get(chat).and_then(|l| l.iter().rfind(|m| m["user"] == user)).map_or(String::new(), |m| s(m, "ts"));
    format!("slack://channel?team=TKHOVUI&id={chat}&message={ts}&thread_ts={ts}")
}

/// Tasks in each state, the talk with the assistant, people and their rights, the owner's ways, notes and the calendar.
async fn assistant(r: &crate::tests::Rig, repo: &Path, lane: &Path, all: &Shared) {
    let events = {
    let db = r.app.db();
    for (k, who) in [("demo-by-auto", "auto"), ("demo-by-ok", "ok"), ("demo-by-me", "me")] {
        db.sign(k, who).unwrap();
    }
    db.drop_repo("demo").unwrap();
    db.put_repo("kho-vui", repo, true).unwrap();

    job(&db, Job { channel: "Lan Vũ", status: "waiting", kind: "reply", title: "Lan cần file Excel báo cáo tồn tuần này",
        summary: "Lan nhờ xuất báo cáo tồn tuần này ra Excel, sếp cần trước 17h hôm nay.", draft: "dạ chị, em xuất xong gửi chị trước 4h chiều nay nha",
        quote: "báo cáo tồn tuần này em xuất giúp chị nha, sếp cần trước 5h 🙏", priority: "cao: sếp cần trước 17h", link: link_of(all, "DLAN", "ULAN"), ago: 110, ..Default::default() });
    let excel = job(&db, Job { channel: "Thảo", status: "fixing", kind: "session", title: "Thêm nút xuất Excel cho báo cáo tồn",
        summary: "Đang viết phần xuất Excel ở nhánh feat/xuat-excel: xong file Python, còn nối vào trang tồn kho.", plan: "1. Thêm xuat_excel vào tools/bao_cao.py\n2. Trang tồn kho trả file khi trình duyệt xin\n3. Thêm nút Xuất Excel",
        priority: "thường", link: link_of(all, "DTHAO", "UTHAO"), ago: 12, ..Default::default() });
    let ny = job(&db, Job { channel: "Ny", status: "fixed", kind: "session", title: "Sửa lệch tồn sau khi trả hàng (KHO-15)",
        summary: "⏳ Đã hỏi Ny, có trả lời là tôi làm tiếp.", plan: "Tìm chỗ trả hàng không cộng lại tồn", priority: "cao: lệch số tồn", link: link_of(all, "DNY", "UNY"), ago: 45, ..Default::default() });
    let fix = job(&db, Job { channel: "[BA] Minh", status: "fixed", kind: "fix", title: "Lưu bị trống ở kho 2 (KHO-12)",
        summary: "Form lưu không gửi mã kho khi kho được chọn sẵn, nên đơn lưu xong bị trống.", plan: "Lấy mã kho từ kho chọn sẵn, máy chủ trả 400 khi thiếu mã kho, thêm test.",
        draft: "dạ em sửa xong KHO-12 rồi anh, đợi anh duyệt PR nha", report: "🟢 Đã sửa 2 file, thêm 1 test. Test qua.",
        quote: "xem giúp anh lỗi KHO-12 • lưu xong bị trống • chỉ ở kho 2", priority: "gấp: kho 2 không lưu được đơn", link: link_of(all, "CDEV", "UMINH"), ago: 1380, ..Default::default() });
    let full = job(&db, Job { channel: "Thảo", status: "fixing", kind: "session", title: "Gửi chị Thảo tiến độ KHO-12 cuối tuần",
        summary: "Tôi lo hết việc này. Merge, deploy hay ghi database tôi vẫn hỏi bạn.", priority: "thường", link: link_of(all, "DTHAO", "UTHAO"), ago: 30, ..Default::default() });
    db.0.execute("UPDATE tasks SET repo='kho-vui' WHERE id IN (?1,?2,?3)", [excel, ny, fix]).unwrap();
    db.0.execute("UPDATE tasks SET branch='fix/kho-12-luu-trong',worktree=?1,committed=1 WHERE id=?2", rusqlite::params![lane.to_string_lossy().into_owned(), fix]).unwrap();
    db.set_meta(&format!("base:{fix}"), "main").unwrap();
    for (k, v) in [("full", "1"), ("waits", "Ny"), ("asks", "Ny ơi, lệch 2 thùng là ở lô A12 hay cả kho vậy em? Anh cần biết để sửa đúng chỗ.")] {
        db.set_meta(&format!("{k}:{ny}"), v).unwrap();
    }
    db.set_meta(&format!("full:{full}"), "1").unwrap();
    for (id, who, what, said) in [
        (fix, "trợ lý", "đọc tin", "Minh báo lỗi KHO-12 ở #kho-dev, cần sửa code ở kho-vui."),
        (fix, "chủ", "duyệt plan", "ok làm đi"),
        (fix, "trợ lý", "sửa code", "Sửa web/kho/form-luu.js và src/routes/don-hang.ts, thêm tests/don-hang.test.ts."),
        (excel, "trợ lý", "bắt đầu", "Mở phiên làm việc ở kho-vui, nhánh feat/xuat-excel."),
        (ny, "trợ lý", "hỏi", "Hỏi Ny lô nào bị lệch."),
    ] {
        db.log(id, who, what, said).unwrap();
    }
    // A talk with the assistant this morning.
    for (ago, v) in [
        (190, json!({"type":"me","cid":"demo-talk-1","text":"sáng nay có gì gấp không?"})),
        (189, json!({"type":"text","text":"Có 3 việc cần bạn:\n1. Lan cần file Excel báo cáo tồn trước 17h, tôi soạn sẵn câu trả lời.\n2. Minh hỏi chiều nay họp 15 phút về KHO-12.\n3. Khoa lên bản 2.8.9 lúc 21h, hỏi ai còn gì chưa merge."})),
        (120, json!({"type":"me","cid":"demo-talk-2","text":"KHO-12 sửa tới đâu rồi?"})),
        (119, json!({"type":"text","text":"Sửa xong ở nhánh fix/kho-12-luu-trong, test qua. Bạn xem code ở việc \"Lưu bị trống ở kho 2\", ổn thì bấm đẩy lên là tôi tạo PR."})),
        (60, json!({"type":"me","cid":"demo-talk-3","text":"ok, nhắc tôi họp với Minh nha"})),
        (59, json!({"type":"text","text":"📅 Đã thêm lịch họp nhanh KHO-12 với Minh, nhắc trước 10 phút."})),
    ] {
        db.feed(&v).unwrap();
        db.0.execute("UPDATE feed SET at=unixepoch()-?1*60 WHERE id=(SELECT max(id) FROM feed)", [ago]).unwrap();
    }
    let when = |shift: &str, form: &str| -> String { db.0.query_row(&format!("SELECT strftime('{form}','now','localtime','{shift}')"), [], |x| x.get(0)).unwrap() };
    [
        json!({"kind":"event","title":"Họp nhanh KHO-12 với Minh","start":when("+2 hours", "%Y-%m-%d %H:00"),"end":when("+2 hours", "%Y-%m-%d %H:15"),"people":"[BA] Minh","remind":[10]}),
        json!({"kind":"event","title":"Lên bản 2.8.9","start":when("+5 hours", "%Y-%m-%d %H:00"),"place":"Phòng máy chủ","note":"Khoa trực, Tâm theo dõi lỗi","remind":[30]}),
        json!({"kind":"event","title":"Kiểm kê cuối năm","start":when("+2 days", "%Y-%m-%d 08:00"),"end":when("+2 days", "%Y-%m-%d 17:00"),"all_day":true,"place":"Kho tổng và kho 2"}),
        json!({"kind":"event","title":"Tất niên công ty","start":when("+3 days", "%Y-%m-%d 18:00"),"end":when("+3 days", "%Y-%m-%d 21:00"),"place":"Nhà hàng Sen","remind":[60]}),
        json!({"kind":"todo","title":"Gửi chị Thảo tiến độ KHO-12"}),
        json!({"kind":"todo","title":"Xuất báo cáo tồn cho chị Lan","start":when("+0 hours", "%Y-%m-%d 17:00"),"remind":[30]}),
    ]
    };
    for (i, mut e) in events.into_iter().enumerate() {
        (e["type"], e["event"], e["rev"]) = (json!("event_save"), json!(0), json!(0));
        r.phone(&format!("demo-event-{i}"), e).await;
    }
    // People and what they may ask, the owner's ways of each kind, and notes.
    let person = |name: &str, how: &str, me: &str, them: &str, on: &[&str], repos: &[&str]| {
        let mut v = json!({"type":"person_save","name":name,"how":how,"call_me":me,"call_them":them,"about":"","repos":repos});
        for k in ["talk", "code", "data", "bug", "work", "full"] {
            v[k] = json!(on.contains(&k));
        }
        v
    };
    for (i, v) in [
        person("Lan Vũ", "kế toán kho, hay nhờ xuất báo cáo", "em", "chị", &["talk", "data"], &[]),
        person("[BA] Minh", "BA, giao việc và báo lỗi", "em", "anh", &["talk", "code", "bug"], &["kho-vui"]),
        person("Thảo", "quản lý dự án, sếp trực tiếp", "em", "chị", &["full"], &[]),
        json!({"type":"lore_save","n":0,"title":"Xưng hô","text":"Với chị Lan, chị Thảo: xưng em, gọi chị. Với Hùng, Bảo, Ny: xưng anh, gọi em.","kind":"talk","scope":[]}),
        json!({"type":"lore_save","n":0,"title":"Giọng nhắn","text":"Nhắn ngắn, thêm \"nha\", \"ạ\" với người lớn hơn. Nhiều nhất một emoji.","kind":"talk","scope":[]}),
        json!({"type":"lore_save","n":0,"title":"Tên nhánh và commit","text":"Nhánh sửa lỗi: fix/KHO-xx-mo-ta. Lời commit bắt đầu bằng mã KHO.","kind":"code","scope":["kho-vui"]}),
        json!({"type":"lore_save","n":0,"title":"Trước khi báo xong","text":"Chạy npm test, và go test ./... nếu có sửa thư mục api.","kind":"code","scope":[]}),
        json!({"type":"memory_save","n":0,"text":"Sếp trực tiếp của Tâm là chị Thảo"}),
        json!({"type":"memory_save","n":0,"text":"Báo cáo tồn gửi file Excel, không gửi ảnh chụp màn hình"}),
    ].into_iter().enumerate() {
        r.phone(&format!("demo-setup-{i}"), v).await;
    }
}

/// Somebody writes while the owner looks.
fn speak(all: &Shared, chat: &str, user: &str, text: &str) {
    let mut w = all.lock().unwrap();
    let ts = w.now();
    w.put(chat, json!({"type":"message","ts":ts,"user":user,"text":text}));
    let kind = if w.kind(chat) == "dm" { "im" } else { "channel" };
    w.tell(json!({"type":"message","channel":chat,"channel_type":kind,"user":user,"ts":ts,"text":text}));
}

/// The whole page with a made-up company behind it. Open the address it prints; it stays DEMO_FOR seconds, 60 when not set.
#[tokio::test]
#[ignore = "serves a page with made-up data, set DEMO_FOR to the seconds"]
async fn demo() {
    let mut r = rig("reply").await;
    let top = r.tmp.path().to_path_buf();
    let (repo, lane) = repository(&top);
    std::fs::create_dir_all(top.join("home")).unwrap();
    {
        let app = Arc::get_mut(&mut r.app).expect("nobody else has it yet");
        app.home = top.join("home");
        app.cfg.repo_roots = vec![top.join("code")];
        app.cfg.repos.clear();
        app.claude.fake = Some(Box::new(think));
        app.sessions.exe = "none".into();
        app.sessions.fake = Some(|_| "<tra_loi_slack>dạ em xem rồi, chiều nay em gửi ạ</tra_loi_slack>".into());
    }
    let (base, world) = slack().await;
    assistant(&r, &repo, &lane, &world).await;
    // The job of the Excel export at work, step by step, on its page.
    crate::tests_trace::demo(&r, &repo);
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-DEMO".into(), cookie: "xoxd-DEMO".into(), url: format!("{base}/") });
    let app = r.app.clone();
    tokio::spawn(async move { app.slack_live().await });
    soon("nối Slack", || r.app.slack.on()).await;

    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    println!("DEMO http://{}/{}/#{}", l.local_addr().unwrap(), crate::web::door(&crate::tests_web::KEY), crate::tests_web::KEY.text());
    let (app, to) = (r.app.clone(), r.app.clone());
    tokio::spawn(async move { crate::home::serve(app, &l, Arc::new(move |v| { tokio::spawn(to.clone().on_phone(v)); })).await });
    let secs = std::env::var("DEMO_FOR").ok().and_then(|x| x.parse::<u64>().ok()).unwrap_or(60);
    for n in 0..secs {
        tokio::time::sleep(Duration::from_secs(1)).await;
        match n {
            15 => speak(&world, "DNY", "UNY", "anh ơi bản test có chưa ạ, em đợi để test KHO-15 :pray:"),
            40 => speak(&world, "CKHO1", "UPHUC", "Xe thứ 4 vừa tới, khu B còn chỗ không mọi người?"),
            _ => {}
        }
    }
}
