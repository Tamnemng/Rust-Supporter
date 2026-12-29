//! What only the real Claude can show, on made-up data in temporary folders.
use crate::{claude::Claude, tests::{Rig, rig}};
use serde_json::json;
use std::sync::Arc;

async fn real() -> Rig {
    let mut r = rig("fyi").await;
    let app = Arc::get_mut(&mut r.app).unwrap();
    app.claude = Claude { exe: std::env::var_os("CLAUDE_EXE").unwrap().into(), deskdive: "none".into(), seen: Default::default(), model: None, budget: 1.5, fake: None };
    r
}

async fn give(text: &str) -> (Rig, crate::store::Task) {
    let r = real().await;
    r.phone("1", json!({"type":"text","text":text})).await;
    let t = r.task();
    println!("== {text}\n[{}] {} | {} | {}\n{}\nplan: {}\nhỏi: {}\nfile: {}\ndraft: {}", t.kind, t.status, t.helper, t.title, t.summary, t.plan, t.question, t.report, t.draft);
    (r, t)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_team_takes_any_work() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("don-hang.csv");
    std::fs::write(&csv, "ngay,khach,tien\n2026-12-01,An,120\n2026-12-02,Binh,80\n2026-12-03,An,200\n").unwrap();
    let count = format!("xem file {} rồi cho biết khách nào mua nhiều tiền nhất, tổng bao nhiêu, làm luôn", csv.display());
    let ((_a, data), (_b, web), (_c, write), (_d, code), (_e, desk)) = tokio::join!(
        give(&count),
        give("tìm trên web giúp tôi bản Rust stable mới nhất là số mấy, ghi link nguồn, làm luôn đi"),
        give("giao cho Soạn thảo viết giúp tôi thư mời họp phụ huynh lớp 3A sáng thứ bảy tuần sau 8h, làm luôn"),
        give("sửa a.txt trong repo demo a-b thành a+b, cho tôi xem kế hoạch trước đã"),
        give("mở máy tính bỏ túi trên máy tôi rồi tính 12 cộng 30, cho xem kế hoạch trước"),
    );
    assert_eq!((data.kind.as_str(), data.status.as_str()), ("work", "fixed"));
    assert!(data.summary.contains("An") && data.summary.contains("320"));
    assert_eq!((web.kind.as_str(), web.status.as_str()), ("work", "fixed"));
    assert!(web.summary.contains("http"));
    assert_eq!((write.kind.as_str(), write.helper.as_str(), write.status.as_str()), ("work", "Soạn thảo", "fixed"));
    assert_eq!((code.kind.as_str(), code.status.as_str(), code.helper.as_str()), ("fix", "waiting", "Lập trình"));
    assert_eq!((desk.kind.as_str(), desk.status.as_str(), desk.helper.as_str()), ("desktop", "waiting", "Vận hành máy"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_habits_are_learnt() {
    let r = real().await;
    {
        let db = r.app.db();
        for (who, before, after) in [
            ("Lan Vu", "Vâng, tôi sẽ kiểm tra phiếu nhập và phản hồi lại cho bạn.", "dạ chị, em xem phiếu nhập rồi báo chị nha"),
            ("Lan Vu", "Tôi đã nhận được yêu cầu, xin cảm ơn.", "dạ em nhận rồi chị"),
            ("Lan Vu", "Bạn vui lòng gửi mã đơn hàng.", "chị gửi em mã đơn với ạ"),
            ("Lan Vu", "Tôi đã xử lý xong vấn đề của bạn.", "dạ em sửa xong rồi chị"),
        ] { db.signal("sửa câu", who, before, after).unwrap(); }
        for x in ["trả lời ngắn thôi, đừng dài dòng", "viết ngắn lại một câu", "dài quá, tóm lại 2 dòng", "ngắn gọn thôi"] { db.signal("dặn", "phone", "", x).unwrap(); }
    }
    r.app.learn().await.unwrap();
    let notes = r.app.db().notes().unwrap();
    println!("== học được\n{notes}\n{}", r.app.db().memory_json().unwrap()["use"]);
    assert!(notes.contains("chị") || notes.contains("ngắn"));
}

#[test]
#[ignore = "opens a COPY of a real database, set DB_COPY"]
fn real_database_is_upgraded() {
    let path = std::path::PathBuf::from(std::env::var_os("DB_COPY").unwrap());
    for _ in 0..2 {
        let db = crate::store::Db::open(&path).unwrap();
        println!("notes {} open {} helpers {} unknown dates {}", db.note_rows().unwrap().len(), db.open_tasks().unwrap().len(), db.helpers().unwrap().len(), db.memory_json().unwrap()["items"].as_array().unwrap().iter().filter(|x| x["at"] == 0).count());
    }
}

/// One private chat, some hours apart. Returns the tasks after it.
async fn chat(first: &str, then: &str, code: bool) -> (Rig, Vec<crate::store::Task>) {
    let mut r = real().await;
    Arc::get_mut(&mut r.app).unwrap().cfg.answer_questions = code;
    r.toast("Phi Vo", first).await;
    if !then.is_empty() {
        r.sql("UPDATE tasks SET updated=unixepoch()-3*3600");
        r.sql("UPDATE messages SET at=at-3*3600");
        r.toast("Phi Vo", then).await;
    }
    let (all, spent) = {
        let db = r.app.db();
        let n: i64 = db.0.query_row("SELECT count(*) FROM tasks", [], |x| x.get(0)).unwrap();
        let spent: Vec<(i64, i64)> = db.0.prepare("SELECT created,cached FROM spend").unwrap().query_map([], |x| Ok((x.get(0)?, x.get(1)?))).unwrap().map(Result::unwrap).collect();
        ((1..=n).map(|i| db.get(i).unwrap()).collect::<Vec<_>>(), spent)
    };
    println!("== {first} >> {then}\n(mới, dùng lại) {spent:?} gửi: {:?}", r.sent.lock().unwrap());
    for t in &all { println!("#{} {} {} | {} | look/hỏi: {} | {}", t.id, t.status, t.kind, t.title, t.question, t.draft); }
    (r, all)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_old_and_new_subjects_are_told_apart() {
    // First alone, so that the others can use what it left behind.
    let (_a, same) = chat("màn hình kết nối kênh thiếu nút xóa em ơi", "nút xóa đó nhớ hỏi lại xác nhận trước khi xóa nha", false).await;
    let ((_b, other), (_c, short), (_d, part)) = tokio::join!(
        chat("màn hình kết nối kênh thiếu nút xóa em ơi", "chiều mai em có đi họp với khách bên kho Bình Dương không", false),
        chat("em gửi anh báo cáo tồn kho tháng 11 nha", "xong chưa em", false),
        chat("em gửi anh báo cáo tồn kho tháng 11 nha", "à mà login app mobile sao cứ bị văng ra hoài vậy, em sửa giúp anh", false),
    );
    assert_eq!([same.len(), other.len(), short.len(), part.len()], [1, 2, 1, 2]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_code_questions_are_answered_and_the_rest_waits() {
    let (a, b) = tokio::join!(
        chat("em ơi trong repo demo file a.txt đang ghi công thức gì vậy", "", true),
        chat("file a.txt trong repo demo sai rồi, em sửa thành a+b giúp anh", "", true),
    );
    println!("{:?} {:?}", a.0.sent.lock().unwrap(), b.0.sent.lock().unwrap());
    assert!(b.0.sent.lock().unwrap().is_empty() && b.1[0].status != "closed");
}

/// What the owner typed one day, in the assistant's own chat. The answers of the first run are made up.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_words_in_the_chat_find_their_task() {
    async fn say(text: &str) -> (i64, Vec<String>) {
        let r = real().await;
        {
            let db = r.app.db();
            for (words, title, summary, question) in [
                ("ủa tôi thấy chị Duyên comment lại r á\n+ thêm chị Trân có nhắn oke r xem bả comment rep chưa", "Bạn nhờ xem chị Duyên Lê và chị Trân đã trả lời comment Jira chưa", "Cả hai đã trả lời. Chị Trân trả lời đủ 6 câu ở WEB-1040, WEB-1041. Chị Duyên trả lời ở WEB-1006.", "Bạn duyệt cho sửa WEB-1006 theo ý chị Duyên không?"),
                ("mở edge xem D-01 của a Trọng trên trang e2e", "Bạn nhờ mở Edge xem D-01 của anh Trọng trên trang E2E", "Chưa xem được, không thấy tab E2E nào trong Edge.", "Bạn mở sẵn trang E2E staging trong Edge rồi nhắn mình làm tiếp nha?"),
            ] {
                let id = db.create(crate::store::OWNER, "bạn").unwrap();
                db.save(&crate::store::Task { context: words.into(), title: title.into(), summary: summary.into(), question: question.into(), kind: "question".into(), status: "asking".into(), ..db.get(id).unwrap() }).unwrap();
            }
        }
        r.sql("UPDATE tasks SET status='asking'");
        r.phone("1", json!({"type":"text","text":text})).await;
        let db = r.app.db();
        let said: Vec<_> = (1..=2).map(|id| db.owner_did(id, "dặn").unwrap().join("|")).collect();
        let open = db.open_tasks().unwrap().len() as i64;
        println!("== {text}\nmở {open} | {said:?}\n{}", db.open_tasks().unwrap().iter().map(|t| format!("  #{} {} [{}] {}\n", t.id, t.title, t.kind, t.status)).collect::<String>());
        (open, said)
    }
    let ((_, a), (_, b), (c, cc), (_, d), (_, e)) = tokio::join!(
        say("ủa tôi thấy chị Duyên comment lại r á\n+ thêm chị Trân có nhắn oke r xem bả comment rep chưa r xử lí"),
        say("mở rồi đóa"),
        say("tạo cho tôi file ghi chú họp ngày mai 9h với chị Mai về lương"),
        say("chị duyên với c trân trả lời chưa v"),
        say("ủa cái D-01 sao rồi"),
    );
    assert!(!a[0].is_empty() && a[1].is_empty(), "{a:?}");
    assert!(b[0].is_empty() && !b[1].is_empty(), "{b:?}");
    assert!(cc.iter().all(String::is_empty) && c >= 2, "{cc:?}");
    assert!(!d[0].is_empty() && d[1].is_empty(), "{d:?}");
    assert!(e[0].is_empty() && !e[1].is_empty(), "{e:?}");
}

/// A channel: six messages about one list of errors became five tasks.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "calls the real Claude Code, set CLAUDE_EXE"]
async fn real_messages_of_a_channel_become_one_task() {
    async fn channel(said: &[&str]) -> Vec<crate::store::Task> {
        let r = real().await;
        for (i, text) in said.iter().enumerate() {
            r.toast_at("nhom-dev", text, &format!("slack://channel?team=T1&id=C1&message=5.{i}&thread_ts=5.{i}")).await;
        }
        let db = r.app.db();
        let all: Vec<_> = (1..=said.len() as i64).map(|i| db.get(i).unwrap()).collect();
        println!("==");
        for t in &all { println!("#{} {} {} | {} | {} | vào: {:?}", t.id, t.status, t.kind, t.title, t.question, db.meta(&format!("into:{}", t.id)).unwrap()); }
        all
    }
    let ask = "[TM] Huy Lý: @[DEV] Khang Lý @[DEV] Tum @[DEV] Bảo Long  check file này fix gấp mấy lỗi in phiếu nha , a thấy 1 số lỗi làm sai số lượng , fix sớm cho kịp bản tuần này luôn nha";
    let (file, marks) = ("[DEV] Khang Lý: TONG_HOP_LOI.md", "[DEV] Khang Lý: đánh dấu từ 1 => 15 ( 1 đã fix hôm trước rồi nha a a Tuấn )");
    let five = [ask, "[DEV] Khang Lý: đợi xíu e tổng hợp các issue lại rồi gửi lên cho mn xem rồi chia ra ai giải quyết issue nào nha", "[LEAD] Tuấn Lý: fix xong cái nào thì cập nhật lên giúp anh nha", file, marks];
    let (pair, apart) = ([file, marks], [ask, "[HR] Kim Lê: @[DEV] Tum em gửi chị giấy khám sức khoẻ trước thứ 6 nha"]);
    let (all, two, other) = tokio::join!(channel(&five), channel(&pair), channel(&apart));
    let open = |v: &[crate::store::Task]| v.iter().filter(|t| t.status != "closed").count();
    assert_eq!([open(&all), open(&two), open(&other)], [1, 1, 2]);
}
