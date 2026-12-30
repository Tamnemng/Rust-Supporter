//! Steps on this computer that need the owner's yes, such as Enter or Delete, asked on the phone. DeskDive asks through
//! a port that only it was told of, so neither Claude nor a web page on the screen can answer in the owner's place.
use crate::{
    flow::{App, card},
    phone::Key,
    sessions::{Paused, Waits},
    store::Task,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    collections::hash_map::Entry,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering::Relaxed}},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

/// Unlike a counter alone it is not given out again after a restart, when an old card may still be on the phone.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    crate::sessions::now() * 1000 + NEXT.fetch_add(1, Relaxed) % 1000
}

/// A step that waits for the owner.
pub struct Asking {
    pub id: u64,
    pub text: String,
    answer: oneshot::Sender<bool>,
}

/// Where DeskDive asks during one task. The question goes with it, however the task ends.
pub struct Desk<'a> {
    app: &'a App,
    task: i64,
    socket: TcpListener,
    secret: String,
    /// Time that is the owner's, not the run's.
    pub waits: Arc<Mutex<Waits>>,
}

impl<'a> Desk<'a> {
    pub async fn open(app: &'a App, task: i64) -> Result<Self> {
        Ok(Self { app, task, socket: TcpListener::bind("127.0.0.1:0").await?, secret: Key::generate().text(), waits: Default::default() })
    }

    /// For DeskDive alone.
    pub fn way(&self) -> Result<String> {
        Ok(format!("{}/{}", self.socket.local_addr()?, self.secret))
    }

    /// Never ends by itself.
    pub async fn listen(&self) -> Result<()> {
        loop {
            let (s, _) = self.socket.accept().await?;
            if let Err(e) = self.one(s).await {
                crate::log::note(format!("xác nhận trên điện thoại: {}", crate::log::brief(&e)));
            }
        }
    }

    async fn one(&self, mut s: TcpStream) -> Result<()> {
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(5), BufReader::new((&mut s).take(262_144)).read_line(&mut line)).await??;
        let v: Value = serde_json::from_str(&line)?;
        if v["secret"].as_str() != Some(&self.secret) {
            return Ok(());
        }
        let (shown, seconds) = (v["presentation"].as_u64().context("thiếu số")?, v["seconds"].as_u64().unwrap_or(60));
        let _wait = Paused::new(&self.waits);
        let (text, since) = (describe(&v), Instant::now());
        self.app.db().log(self.task, "trợ lý", "xin xác nhận", &text)?;
        let mut end = [0; 1];
        let (rx, asked) = tokio::select! {
            a = self.app.put(self.task, text) => a,
            // DeskDive gave up while the card still held another question.
            _ = s.read(&mut end) => return Ok(()),
        };
        let t = self.app.db().get(self.task)?;
        self.app.push(self.app.shown(&t)).await?;
        let (got, rested) = self.app.owner_answer(self.task, async {
            tokio::select! {
                a = rx => a.ok(),
                // DeskDive hangs up when it was answered on the computer or gave up.
                _ = s.read(&mut end) => None,
            }
        }).await;
        drop(asked);
        if let Some(yes) = got {
            s.write_all(format!("{} {shown}\n", if yes { "yes" } else { "no" }).as_bytes()).await?;
        }
        if rested {
            self.app.tell_beside(self.task);
        }
        let mut v = self.app.shown(&t);
        v["again"] = json!(true);
        self.app.push(v).await?;
        match got {
            Some(true) => self.app.say(&t, "✅ Bạn đã cho phép, tôi làm tiếp.").await,
            Some(false) => self.app.say(&t, "✋ Bạn không cho phép, tôi KHÔNG làm bước này và dừng lại.").await,
            None if since.elapsed().as_secs() + 3 >= seconds => self.app.say(&t, &format!("⌛ {} phút chưa thấy bạn trả lời nên tôi KHÔNG làm bước này.", seconds / 60)).await,
            None => Ok(()),
        }
    }
}

/// Takes the question off the task however the wait ends.
struct Asked<'a>(&'a App, i64, u64);

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        let mut all = self.0.asks.lock().unwrap();
        if all.get(&self.1).is_some_and(|a| a.id == self.2) {
            all.remove(&self.1);
        }
    }
}

/// The code that a commit or a push is about, so that it can be read before saying yes.
async fn changes(command: &str, cwd: &std::path::Path) -> String {
    let words: Vec<_> = command.split_whitespace().map(|w| w.trim_matches(['"', '\''])).collect();
    let after = |w: &str| words.iter().position(|x| *x == w).and_then(|i| words.get(i + 1)).copied();
    let git = |what: &str| words.iter().position(|w| *w == "git" || w.ends_with("/git")).is_some_and(|i| words[i..].contains(&what));
    let (push, commit) = (git("push"), git("commit"));
    if !push && !commit {
        return String::new();
    }
    // Where the command goes to by itself: `git -C folder` or `cd folder && git`.
    let mut dir = cwd.to_path_buf();
    for to in [after("cd"), after("-C")].into_iter().flatten() {
        let to = to.trim_end_matches(';');
        // Git Bash writes C:\\x as /c/x.
        let b = to.as_bytes();
        dir.push(if b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' { format!("{}:{}", b[1] as char, &to[2..]) } else { to.into() });
    }
    let mut got = String::new();
    for range in if push { &["@{upstream}..HEAD", "origin/HEAD...HEAD", "origin/dev...HEAD", "origin/main...HEAD"][..] } else { &["HEAD"][..] } {
        if let Ok(x) = crate::flow::code(&dir, range).await && !x.is_empty() {
            got = x;
            break;
        }
    }
    if got.is_empty() { "\n\n⚠️ Tôi không lấy được phần code thay đổi để hiện ở đây.".into() } else { format!("\n\nCODE ĐÃ SỬA\n{got}") }
}

/// How long a Claude session waits for the owner's yes: four hours, with a reminder after the first and the third.
const PATIENCE: [Duration; 3] = [Duration::from_secs(3600), Duration::from_secs(7200), Duration::from_secs(3600)];

impl App {
    /// Asks the owner about each thing a session may not do by itself, one after another. Never ends by itself.
    pub async fn permits(&self, task: i64, mut asked: tokio::sync::mpsc::UnboundedReceiver<crate::sessions::Permit>) {
        while let Some(p) = asked.recv().await {
            // Another repo that is off is no place for this session, whoever would allow what.
            if let Some(name) = self.off_outside(&p) {
                let said = crate::sessions::cover(&format!("{}{}", p.command, p.path), false);
                let _ = self.db().log(task, "trợ lý", "không cho làm ở repo đang tắt", &format!("{name}: {said}"));
                *p.why.lock().unwrap() = format!("Bước này đụng tới repo {name}: repo đó đang tắt và nằm ngoài repo của phiên này, nên KHÔNG làm. Đừng làm bằng cách khác. Code cần sửa nằm ở đó thì dừng, không sửa gì, và ghi đường dẫn thư mục đó trong <repo_khac>…</repo_khac>.");
                let _ = p.answer.send(false);
                continue;
            }
            // Handed over from beginning to end, with these steps in it.
            let mut why = String::new();
            if self.full_id(task) {
                match self.judged(task, &p).await {
                    // It may have been taken back meanwhile.
                    Ok(said) if self.full_id(task) => {
                        if self.db().log(task, "trợ lý", "tự cho phép (chủ đã giao 100%)", &crate::sessions::cover(&format!("{said}\n{}", p.command), false)).is_ok() {
                            let _ = p.answer.send(true);
                        }
                        continue;
                    }
                    Ok(_) => {}
                    Err(x) => why = format!("Tôi không tự cho phép vì: {x}\n\n"),
                }
            }
            let code = changes(&p.command, &p.cwd).await;
            // While the owner decides, others may use the lane and the folder. With the answer it goes on at once.
            let (got, rested) = self.owner_answer(task, self.permit(task, format!("{why}{}{code}", p.text), PATIENCE)).await;
            match got {
                Ok(Some(yes)) => drop(p.answer.send(yes)),
                // Dropped without a word, which counts as a no.
                Ok(None) => {}
                Err(e) => crate::log::note(format!("xin phép trên điện thoại: {}", crate::log::brief(&e))),
            }
            if rested {
                self.tell_beside(task);
            }
        }
        std::future::pending().await
    }

    /// Puts a question on the card of a task. A card holds one, so a second waits until the first is settled.
    async fn put(&self, task: i64, text: String) -> (oneshot::Receiver<bool>, Asked<'_>) {
        let (id, (answer, rx)) = (next_id(), oneshot::channel());
        let mut new = Some(Asking { id, text, answer });
        loop {
            if let Entry::Vacant(e) = self.asks.lock().unwrap().entry(task) {
                e.insert(new.take().unwrap());
                return (rx, Asked(self, task, id));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub async fn permit(&self, task: i64, text: String, patience: [Duration; 3]) -> Result<Option<bool>> {
        self.db().log(task, "trợ lý", "xin phép", &text)?;
        let (mut rx, asked) = self.put(task, text).await;
        let t = self.db().get(task)?;
        self.push(self.shown(&t)).await?;
        let mut got = None;
        for (n, wait) in patience.into_iter().enumerate() {
            if let Ok(x) = tokio::time::timeout(wait, &mut rx).await {
                got = x.ok();
                break;
            }
            if n + 1 < patience.len() {
                self.say(&t, "🔔 Vẫn đang chờ bạn bấm Cho phép hoặc Không cho phép ở thẻ này. Tôi chờ tối đa 4 tiếng, chưa bấm thì bước này chưa chạy.").await?;
            }
        }
        drop(asked);
        let mut v = self.shown(&t);
        v["again"] = json!(true);
        self.push(v).await?;
        self.say(&t, match got {
            Some(true) => "✅ Bạn đã cho phép, Claude làm tiếp.",
            Some(false) => "✋ Bạn không cho phép, bước này KHÔNG chạy.",
            None => "⌛ 4 tiếng chưa thấy bạn bấm nên bước này KHÔNG chạy. Còn cần thì nhắn \"làm tiếp đi\", tôi hỏi lại.",
        }).await?;
        Ok(got)
    }

    /// The card of a task, with the step that waits for a yes in place of everything else.
    pub fn shown(&self, t: &Task) -> Value {
        let mut v = card(t);
        if let Some(a) = self.asks.lock().unwrap().get(&t.id).filter(|_| t.status == "fixing") {
            v["heading"] = json!("🔐 Cần bạn cho phép");
            v["body"] = json!(format!("CÂU HỎI\n{}", a.text));
            v["copy"] = json!("");
            // To the phone this is a card that waits, like any other question.
            v["status"] = json!("asking");
            v["priority"] = json!(4);
            v["since"] = json!(0);
            v["buttons"] = json!([[format!("allow:{}", a.id), "Cho phép"], [format!("deny:{}", a.id), "Không cho phép"], ["close", "Dừng và kết thúc việc"]]);
        }
        v
    }

    /// The owner's tap on such a card. None when the action is something else.
    pub async fn confirmed(&self, task: i64, action: &str) -> Option<Result<()>> {
        let (yes, id) = match action.split_once(':')? {
            ("allow", id) => (true, id),
            ("deny", id) => (false, id),
            _ => return None,
        };
        let taken = {
            let mut asks = self.asks.lock().unwrap();
            if asks.get(&task).is_some_and(|a| a.id.to_string() == id) { asks.remove(&task) } else { None }
        };
        Some(async {
            let t = self.db().get(task)?;
            if let Some(a) = taken {
                self.db().log(task, "chủ", if yes { "cho phép" } else { "không cho phép" }, &a.text)?;
                if a.answer.send(yes).is_ok() {
                    return Ok(());
                }
            }
            self.push(self.shown(&t)).await?;
            self.say(&t, "Bước này không còn chờ nữa (quá giờ, hoặc đã trả lời rồi), nên lần bấm vừa rồi KHÔNG có tác dụng.").await
        }.await)
    }
}

/// The step in the owner's language. What comes from the screen is quoted, not shortened without saying so.
pub fn describe(v: &Value) -> String {
    let cut = |x: &str, n: usize| {
        let all = x.chars().count();
        if all > n { format!("{}… (còn {} ký tự nữa)", x.chars().take(n).collect::<String>(), all - n) } else { x.to_string() }
    };
    // One line each, so that nothing on the screen can look like another part of the card.
    let word = |v: &Value, n| cut(&v.as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "), n);
    let (s, target) = (&v["step"], word(&v["step"]["target"], 2500));
    let more = &s["more"];
    let on = |what: &str| if target.is_empty() { what.to_string() } else { format!("{what}: {target}") };
    let mut out = vec![match s["kind"].as_str().unwrap_or("") {
        "key" => format!("Bấm phím {}", more.as_array().into_iter().flatten().filter_map(Value::as_str).map(|k| cut(k, 20)).collect::<Vec<_>>().join(" + ")),
        "text" => {
            let lines = v["lines"].as_u64().unwrap_or(0);
            let what = format!("Gõ {} ký tự{}", more, if lines > 1 { format!(", {lines} dòng (xuống dòng có thể là gửi luôn)") } else { String::new() });
            if target.is_empty() { format!("{what}, không xem được nội dung") } else { format!("{what}: {target}") }
        }
        "paste" => on("Dán"),
        "click" if more["count"].as_u64().unwrap_or(1) > 1 => on("Bấm chuột hai lần vào"),
        "click" => on("Bấm chuột vào"),
        "drag" => on("Kéo chuột"),
        "scroll" => on("Cuộn"),
        "move" => on("Đưa chuột tới"),
        "launch_app" => on("Mở ứng dụng"),
        "open_url" => on("Mở trang web"),
        "focus_window" => on("Chuyển sang cửa sổ"),
        other => on(&format!("Thao tác \"{}\"", cut(other, 40))),
    }];
    let (app, title, effect) = (word(&v["window"]["app"], 80), word(&v["window"]["title"], 160), word(&s["effect"], 300));
    if !app.is_empty() || !title.is_empty() {
        out.push(format!("Ở cửa sổ: {}", [title, app].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")));
    }
    if !effect.is_empty() {
        out.push(format!("Để: {effect}"));
    }
    out.join("\n")
}
