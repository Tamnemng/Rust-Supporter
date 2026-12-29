//! What another person on another computer needs: where the config is, questions that write it, and what is still missing.
use crate::{claude, config::{Config, locate}, home};
use anyhow::{Context, Result, bail};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

const NAME: &str = "config.toml";

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn beside() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// The owner's own config. Only names it, so that looking makes no folder.
pub fn home_config() -> Option<PathBuf> {
    Some(var("LOCALAPPDATA")?.join("deskdive-assistant").join(NAME))
}

/// Where `setup` writes: over the config that wins, or its answers would never be read.
pub fn goal(named: Option<PathBuf>, beside: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    locate(named, beside.as_slice()).or(home)
}

pub fn writes_to() -> Option<PathBuf> {
    goal(var("DESKDIVE_CONFIG"), beside().map(|d| d.join(NAME)), home_config())
}

/// The config in use. Last comes the folder this was built in, for a copy that runs from there.
pub fn current() -> Option<PathBuf> {
    let places: Vec<_> = beside().map(|d| d.join(NAME)).into_iter()
        .chain(home_config())
        .chain([PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(NAME)])
        .collect();
    locate(var("DESKDIVE_CONFIG"), &places)
}

/// DeskDive itself, for control of the screen.
pub fn deskdive() -> PathBuf {
    let built = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/release/deskdive.exe");
    beside().map(|d| d.join("deskdive.exe")).filter(|p| p.is_file()).unwrap_or(built)
}

/// What was found on this computer.
#[derive(Default)]
pub struct Facts {
    pub claude: Option<PathBuf>,
    pub cloudflared: Option<PathBuf>,
    pub deskdive: bool,
    pub git: bool,
    pub toasts: bool,
    /// None when nobody looked.
    pub paired: Option<bool>,
    pub repos: usize,
    pub folders: usize,
    pub lost: Vec<PathBuf>,
}

impl Facts {
    pub fn look(cfg: &Config, toasts: bool, paired: Option<bool>) -> Self {
        let (repos, folders): (Vec<_>, Vec<_>) = cfg.scan().into_iter().partition(|r| r.git());
        Self {
            claude: cfg.claude_path.clone().filter(|p| p.is_file()).or_else(|| claude::find().ok()),
            cloudflared: home::cloudflared(cfg),
            deskdive: deskdive().is_file(),
            git: std::env::var_os("PATH").is_some_and(|p| claude::in_path(&p, "git.exe").is_some()),
            toasts,
            paired,
            repos: repos.len(),
            folders: folders.len(),
            lost: cfg.repo_roots.iter().filter(|r| !r.is_dir()).cloned().collect(),
        }
    }

    pub fn words(&self, cfg: &Config) -> String {
        let mut out = String::new();
        let mut add = |mark: &str, text: String| out += &format!("{mark} {text}\n");
        match &self.claude {
            Some(p) => add("✅", format!("Claude Code: {}\n   Nếu chưa đăng nhập thì mở nó lên và đăng nhập một lần.", p.display())),
            None => add("➖", "Chưa có Claude Code: RSP chạy như Slack thường, chưa có trợ lý. Cài đặt vẫn xong được.\n   Muốn dùng trợ lý: mở PowerShell, chạy  irm https://claude.ai/install.ps1 | iex  rồi gõ claude để đăng nhập.\n   Hoặc cài tiện ích Claude Code trong VS Code.".into()),
        }
        if self.toasts {
            add("✅", "Đọc được thông báo Windows.".into());
        } else {
            add("❌", "Windows chưa cho đọc thông báo, nên tin mới không tới được.\n   Mở Cài đặt > Quyền riêng tư và bảo mật > Thông báo, bật lên cho ứng dụng.".into());
        }
        match &self.cloudflared {
            _ if !cfg.host => add("➖", "Không dùng đường hầm Cloudflare (host = false): mọi tin đi qua ntfy.sh, có giới hạn mỗi ngày.".into()),
            Some(p) => add("✅", format!("cloudflared: {}", p.display())),
            None => add("⚠️", "Thiếu cloudflared. Vẫn chạy được qua ntfy.sh, nhưng có giới hạn số tin mỗi ngày.\n   Cách cài: mở PowerShell, chạy  winget install --id Cloudflare.cloudflared".into()),
        }
        for r in &self.lost {
            add("⚠️", format!("Không thấy thư mục {}. Sửa repo_roots trong cấu hình.", r.display()));
        }
        if self.repos + self.folders == 0 {
            add("➖", "Không có thư mục làm việc nào. Nhắn tin, lịch, nhắc việc vẫn dùng đủ.".into());
        } else {
            add("✅", format!("Thư mục làm việc: {} thư mục code (git), {} thư mục thường.", self.repos, self.folders));
        }
        if self.repos > 0 && !self.git {
            add("⚠️", "Thiếu Git nên chưa sửa code trên nhánh riêng được. Cài:  winget install --id Git.Git".into());
        }
        if !self.deskdive {
            add("➖", "Không có deskdive.exe nên chưa điều khiển được màn hình. Cần thì chép nó vào cạnh file chạy của trợ lý.".into());
        }
        match self.paired {
            Some(true) => add("✅", "Đã ghép điện thoại.".into()),
            Some(false) => add("❌", "Chưa ghép điện thoại. Chạy: deskdive-assistant pair".into()),
            None => {}
        }
        out
    }
}

impl Facts {
    /// The same for the app's window. `cfg` is None before anything was set up.
    pub fn json(&self, cfg: Option<&Config>) -> serde_json::Value {
        serde_json::json!({"set":cfg.is_some(),"owner":cfg.map(|c| c.owner.clone()),"claude":self.claude.is_some(),"signed_in":self.claude.as_deref().is_some_and(signed_in),
            "cloudflared":self.cloudflared.is_some(),"git":self.git,"toasts":self.toasts,"deskdive":self.deskdive,"repos":self.repos,"remote":crate::remote::joined()})
    }
}

fn signed_in(exe: &Path) -> bool {
    auth(exe) == Some(true)
}

/// Whether Claude Code is signed in, as `claude auth status` says. Its files and tokens are never read here.
/// None when it gave no clear answer: it did not start, took too long, or said something else. Blocks.
pub fn auth(exe: &Path) -> Option<bool> {
    use std::{io::Read, os::windows::process::CommandExt, process::Stdio, time::{Duration, Instant}};
    let mut child = std::process::Command::new(exe).args(["auth", "status"]).creation_flags(claude::NO_WINDOW)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let read = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = out.take(1_000_000).read_to_end(&mut b);
        b
    });
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let said = read.join().ok()?;
    serde_json::from_slice::<serde_json::Value>(&said).ok()?["loggedIn"].as_bool()
}

/// Answers that were given all at once. They go through the same questions, so the same rules hold.
pub fn answers(v: &serde_json::Value, to: &Path, used: Option<&Path>) -> Result<()> {
    let one = |k: &str| v[k].as_str().unwrap_or("").split(['\r', '\n']).collect::<Vec<_>>().join(" ").trim().to_string();
    let owner = one("owner");
    if owner.is_empty() {
        bail!("Bạn chưa ghi tên.");
    }
    let roots: Vec<&str> = v["roots"].as_array().into_iter().flatten().filter_map(|r| r.as_str()).map(str::trim).filter(|r| !r.is_empty()).collect();
    if let Some(bad) = roots.iter().find(|r| !Path::new(r).is_absolute() || !Path::new(r).is_dir() || r.contains([';', '\n'])) {
        bail!("Không dùng được thư mục {bad}.");
    }
    let mut hours = vec![];
    for k in ["brief", "digest"] {
        let t = one(k);
        let t = if t.is_empty() { "không".into() } else { t };
        if time(&t).is_none() {
            bail!("Giờ phải ghi kiểu 07:30.");
        }
        hours.push(t);
    }
    let old = to.is_file() || used.is_some_and(Path::is_file);
    let roots = if roots.is_empty() && old { "không".into() } else { roots.join("; ") };
    let names = one("names");
    let lines = [if old { "có\n" } else { "" }.to_string(), owner.clone() + "\n", if names.is_empty() { owner } else { names } + "\n", one("job") + "\n", roots + "\n", hours[0].clone() + "\n", hours[1].clone() + "\n"].concat();
    run(&mut lines.as_bytes(), &mut std::io::sink(), to, used, |_| Facts::default()).map(|_| ())
}

/// "7:5" is 07:05, "0" and "không" are never.
pub fn time(text: &str) -> Option<String> {
    let t = text.trim().to_lowercase();
    if matches!(t.as_str(), "0" | "không" | "khong" | "k") {
        return Some(String::new());
    }
    let (h, m) = t.split_once([':', 'h']).unwrap_or((&t, ""));
    let (h, m): (u8, u8) = (h.trim().parse().ok()?, if m.trim().is_empty() { 0 } else { m.trim().parse().ok()? });
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

fn list(text: &str, by: &[char]) -> Vec<String> {
    text.split(by).map(|x| x.trim().trim_matches('"').trim()).filter(|x| !x.is_empty()).map(String::from).collect()
}

/// One answer. The end of the input is not an answer, so nothing is written after it.
fn ask(input: &mut dyn BufRead, out: &mut dyn Write, what: &str, default: &str) -> Result<String> {
    let shown = if default.is_empty() { String::new() } else { format!(" [{default}]") };
    write!(out, "{what}{shown}: ")?;
    out.flush()?;
    let mut line = String::new();
    if input.read_line(&mut line).context("không đọc được chữ vừa gõ")? == 0 {
        bail!("dừng giữa chừng, chưa ghi gì");
    }
    let line = line.trim_start_matches('\u{feff}').trim();
    Ok(if line.is_empty() { default } else { line }.to_string())
}

fn yes(text: &str) -> bool {
    matches!(text.trim().to_lowercase().as_str(), "có" | "co" | "c" | "yes" | "y")
}

/// The old file under a name not used yet.
fn keep(file: &Path) -> Result<PathBuf> {
    let spare = (1..).map(|n| file.with_file_name(if n == 1 { format!("{NAME}.bak") } else { format!("{NAME}.{n}.bak") }))
        .find(|p| !p.exists()).unwrap();
    std::fs::copy(file, &spare)?;
    Ok(spare)
}

/// Asks, writes `to`, and says what is missing and what to do next. `used` is the config in use now, wherever it is.
/// Returns whether it wrote anything.
pub fn run(input: &mut dyn BufRead, out: &mut dyn Write, to: &Path, used: Option<&Path>, look: impl Fn(&Config) -> Facts) -> Result<bool> {
    let old = if to.is_file() { Some(to) } else { used.filter(|p| p.is_file()) };
    writeln!(out, "Cài đặt trợ lý DeskDive. Bấm Enter để lấy giá trị trong ngoặc vuông.\n")?;
    let mut table = toml::Table::new();
    if let Some(old) = old {
        if old == to {
            writeln!(out, "Đã có cấu hình ở {}.", old.display())?;
        } else {
            writeln!(out, "Trợ lý đang dùng cấu hình ở {}.\nFile mới ở {} sẽ được dùng thay nó; file cũ giữ nguyên.", old.display(), to.display())?;
        }
        if !yes(&ask(input, out, "Làm lại cấu hình? Gõ \"có\" để làm", "không")?) {
            writeln!(out, "Giữ nguyên, không đổi gì.")?;
            return Ok(false);
        }
        match std::fs::read_to_string(old).ok().and_then(|t| toml::from_str::<Config>(&t).ok().and(t.parse().ok())) {
            Some(t) => table = t,
            None => writeln!(out, "⚠️ File cũ sai cú pháp nên tôi không lấy lại được gì từ nó.")?,
        }
    }
    let had = |k: &str| table.get(k).and_then(toml::Value::as_str).map(String::from);
    let many = |k: &str, by: &str| table.get(k).and_then(toml::Value::as_array)
        .map(|a| a.iter().filter_map(toml::Value::as_str).collect::<Vec<_>>().join(by)).unwrap_or_default();

    let mut owner = had("owner").unwrap_or_default();
    loop {
        owner = ask(input, out, "Tên bạn", &owner)?;
        if !owner.is_empty() {
            break;
        }
        writeln!(out, "Cần có tên để trợ lý biết đang làm cho ai.")?;
    }
    let names = many("names", ", ");
    let names = list(&ask(input, out, "Tên bạn trên Slack, nhiều tên thì cách nhau bằng dấu phẩy", if names.is_empty() { &owner } else { &names })?, &[',', ';']);
    let job = ask(input, out, "Nghề hoặc việc chính, ví dụ: kế toán, bán hàng, lập trình viên (bỏ trống cũng được)", &had("job").unwrap_or_default())?;
    let mut roots = many("repo_roots", "; ");
    if !roots.is_empty() {
        writeln!(out, "Gõ \"không\" nếu không muốn dùng thư mục nào.")?;
    }
    let roots = loop {
        roots = ask(input, out, "Thư mục làm việc mà Claude được đọc, nhiều thư mục thì cách nhau bằng dấu chấm phẩy (bỏ trống nếu không có)", &roots)?;
        if matches!(roots.to_lowercase().as_str(), "không" | "khong") {
            break vec![];
        }
        let all = list(&roots, &[';']);
        let Some(bad) = all.iter().find(|r| !Path::new(r).is_absolute() || !Path::new(r).is_dir()) else { break all };
        writeln!(out, "Không thấy thư mục {bad}. Ghi đủ đường dẫn, ví dụ C:\\Users\\ban\\Documents")?;
        roots.clear();
    };
    let mut hour = |what: &str, default: String| loop {
        if let Some(t) = time(&ask(input, out, what, if default.is_empty() { "không" } else { &default })?) {
            return anyhow::Ok(t);
        }
        writeln!(out, "Ghi giờ kiểu 07:30, hoặc \"không\".")?;
    };
    let brief = hour("Giờ gửi tóm tắt buổi sáng (\"không\" = không gửi)", had("brief").unwrap_or("07:30".into()))?;
    let digest = hour("Giờ gửi tóm tắt cuối ngày (\"không\" = không gửi)", had("digest").unwrap_or("17:30".into()))?;

    let set = |k: &str, v: toml::Value| (k.to_string(), v);
    let asked = [
        ("tên bạn", set("owner", owner.into())),
        ("tên trên Slack: ai nhắc tên này trong nhóm là trợ lý hỏi bạn", set("names", names.into())),
        ("nghề hoặc việc chính", set("job", job.into())),
        ("thư mục Claude được đọc", set("repo_roots", roots.into())),
        ("giờ gửi tóm tắt buổi sáng, \"\" = không gửi", set("brief", brief.into())),
        ("giờ gửi tóm tắt cuối ngày, \"\" = không gửi", set("digest", digest.into())),
    ];
    let mut text = "# Cấu hình trợ lý DeskDive. Các mục khác xem trong README.\n".to_string();
    for (why, (k, v)) in asked {
        table.remove(&k);
        text += &format!("\n# {why}\n{}", toml::to_string(&toml::Table::from_iter([(k, v)]))?);
    }
    if !table.is_empty() {
        text += &format!("\n# giữ lại từ cấu hình trước\n{}", toml::to_string(&table)?);
    }
    let cfg: Config = toml::from_str(&text).context("cấu hình vừa tạo bị sai, chưa ghi gì")?;

    std::fs::create_dir_all(to.parent().context("đường dẫn cấu hình sai")?)?;
    if to.is_file() {
        writeln!(out, "\nBản cũ giữ ở {}", keep(to)?.display())?;
    }
    // Written beside it first, so that a full disk does not leave half a config.
    let new = to.with_extension("new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, to)?;
    writeln!(out, "\nĐã ghi {}\n\nKiểm tra máy này:", to.display())?;
    write!(out, "{}", look(&cfg).words(&cfg))?;
    writeln!(out, "\nLàm tiếp:\n  1. Cài những thứ còn thiếu ở trên (nếu có), rồi chạy: deskdive-assistant doctor\n  2. deskdive-assistant pair     ghép điện thoại bằng mã QR\n  3. deskdive-assistant start    chạy nền (đang chạy rồi thì stop trước)\n  4. deskdive-assistant autostart on    tuỳ chọn: tự chạy khi đăng nhập Windows")?;
    Ok(true)
}
