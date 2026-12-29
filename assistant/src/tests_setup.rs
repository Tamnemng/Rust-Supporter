//! Another person on another computer: the config, the questions, and what is found.
use crate::{claude, config::{Config, locate}, setup::*, tests::rig};
use serde_json::json;
use std::{ffi::OsStr, fs, io::Cursor, path::{Path, PathBuf}, sync::Arc};

fn put(p: PathBuf) -> PathBuf {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, "").unwrap();
    p
}

fn go(to: &Path, used: Option<&Path>, typed: &str) -> (anyhow::Result<bool>, String) {
    let mut out = vec![];
    let r = run(&mut Cursor::new(typed.as_bytes()), &mut out, to, used, |_| Facts::default());
    (r, String::from_utf8(out).unwrap())
}

#[test]
fn a_new_person_gets_a_config_by_answering() {
    let tmp = tempfile::tempdir().unwrap();
    let to = tmp.path().join("new/config.toml");
    let work = tmp.path().join("Tài liệu");
    fs::create_dir_all(&work).unwrap();
    let (r, said) = go(&to, None, &format!("\nNguyễn Lan\r\n\nkế toán \"trưởng\"\nC:\\khong-co\n{}\n25:00\n7h\nkhông\n", work.display()));
    assert!(r.unwrap(), "{said}");
    let c = Config::load(&to).unwrap();
    assert_eq!((c.owner.as_str(), c.names.clone(), c.job()), ("Nguyễn Lan", vec!["Nguyễn Lan".to_string()], Some("kế toán \"trưởng\"")));
    assert_eq!((c.repo_roots.clone(), c.brief.as_str(), c.digest.as_str()), (vec![work], "07:00", ""));
    for x in ["Cần có tên", "Không thấy thư mục C:\\khong-co", "Ghi giờ kiểu", "claude.ai/install.ps1", "winget install --id Cloudflare", "deskdive-assistant pair"] {
        assert!(said.contains(x), "{x}\n{said}");
    }
    assert!(!to.with_extension("new").exists());
}

#[test]
fn only_a_clear_yes_replaces_a_config_and_the_old_one_is_kept() {
    let tmp = tempfile::tempdir().unwrap();
    let to = tmp.path().join("config.toml");
    let first = "owner = \"A B\"\nhost = false\nignore = [\"#x\"]\n[repos.\"a/b\"]\ntest = \"t\"\n";
    fs::write(&to, first).unwrap();
    for typed in ["\n", "không\n", "ok\n", "có\nLan\n"] {
        let (r, _) = go(&to, Some(&to), typed);
        assert!(!r.unwrap_or(false));
        assert_eq!(fs::read_to_string(&to).unwrap(), first);
    }
    assert!(go(&to, None, "").0.is_err());
    assert!(go(&to, None, "có\n\n\n\n\n\n\n").0.unwrap());
    let c = Config::load(&to).unwrap();
    assert_eq!((c.owner.as_str(), c.host, c.ignore, c.repos["a/b"].test.as_deref()), ("A B", false, vec!["#x".to_string()], Some("t")));
    assert_eq!(c.job.as_deref(), Some(""));
    assert_eq!(fs::read_to_string(tmp.path().join("config.toml.bak")).unwrap(), first);
    let second = fs::read_to_string(&to).unwrap();
    assert!(go(&to, None, "có\nC\n\n\n\n\n\n").0.unwrap());
    assert_eq!(fs::read_to_string(tmp.path().join("config.toml.bak")).unwrap(), first);
    assert_eq!(fs::read_to_string(tmp.path().join("config.toml.2.bak")).unwrap(), second);

    // One in use elsewhere is asked about too, and stays as it is.
    let far = tmp.path().join("far/config.toml");
    assert!(!go(&far, Some(&to), "\n").0.unwrap() && !far.exists());
    assert!(go(&far, Some(&to), "có\n\n\n\n\n\n\n").0.unwrap());
    assert_eq!(Config::load(&far).unwrap().owner, "C");
    // A broken one is replaced as well, and kept.
    fs::write(&far, "owner = ").unwrap();
    assert!(go(&far, None, "có\nD\n\n\n\n\n\n").0.unwrap());
    assert_eq!(fs::read_to_string(far.with_file_name("config.toml.bak")).unwrap(), "owner = ");
}

#[test]
fn hours_as_people_write_them() {
    for (a, b) in [("7:30", Some("07:30")), ("17h30", Some("17:30")), ("8", Some("08:00")), ("0", Some("")), ("Không", Some("")), ("24:00", None), ("7:60", None), ("sáng", None)] {
        assert_eq!(time(a).as_deref(), b, "{a}");
    }
}

#[test]
fn the_first_config_found_is_used() {
    let tmp = tempfile::tempdir().unwrap();
    let all: Vec<_> = ["exe", "home", "built"].map(|d| tmp.path().join(d).join("config.toml")).into();
    assert_eq!(locate(None, &all), None);
    for p in all.iter().rev() {
        put(p.clone());
        assert_eq!(locate(None, &all).as_ref(), Some(p));
    }
    let named = tmp.path().join("typo.toml");
    assert_eq!(locate(Some(named.clone()), &all), Some(named));
}

#[test]
fn claude_is_found_without_vs_code() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let bin = home.join("bin");
    let path = std::env::join_paths([Path::new("relative"), &home.join("none"), &bin]).unwrap();
    let find = || claude::find_in(home, &path);
    assert!(find().is_err() && claude::find_in(home, OsStr::new("")).is_err());
    let p = put(bin.join("claude.exe"));
    assert_eq!(find().unwrap(), p);
    let p = put(home.join(".local/bin/claude.exe"));
    assert_eq!(find().unwrap(), p);
    let ext = |v: &str| home.join(format!(".vscode/extensions/anthropic.claude-code-{v}-win32-x64/resources/native-binary/claude.exe"));
    put(ext("2.9.1"));
    let p = put(ext("2.10.0"));
    assert_eq!(find().unwrap(), p);
    // Gone after an update: the next one takes its place.
    fs::remove_file(&p).unwrap();
    assert_eq!(claude::current(&p, find), ext("2.9.1"));
}

#[test]
fn who_the_owner_is_comes_from_the_config() {
    let c = |t: &str| toml::from_str::<Config>(t).unwrap();
    // A config from before `job`: the same words as ever.
    let old = c("repo_roots = ['C:\\x']\nowner = \"Thiện Tâm\"\nnames = [\"Tum\", \"Thiện Tâm\"]");
    assert_eq!((old.job(), old.called().as_str()), (Some("lập trình viên"), "Tum / Thiện Tâm, có khi gọi tắt là Tâm"));
    let mine = Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("config.example.toml")).unwrap();
    assert_eq!((mine.job(), mine.called().as_str()), (Some("lập trình viên"), "An Nguyen / Văn An, có khi gọi tắt là An"));
    assert_eq!(c("repo_roots = ['C:\\x']\njob = \"\"").job(), None);
    assert_eq!(c("").job(), None);
    assert_eq!(c("owner = \"Lan\"\nnames = [\"Lan\"]").called(), "Lan");
}

#[test]
fn a_folder_without_git_stands_for_itself() {
    let tmp = tempfile::tempdir().unwrap();
    let (papers, code) = (tmp.path().join("Giấy tờ"), tmp.path().join("code"));
    fs::create_dir_all(papers.join("2026")).unwrap();
    fs::create_dir_all(code.join("web/.git")).unwrap();
    let cfg = Config { repo_roots: vec![papers, code, tmp.path().join("gone")], ..Default::default() };
    let found: Vec<_> = cfg.scan().iter().map(|r| (r.name.clone(), r.git())).collect();
    assert_eq!(found, [("Giấy tờ".to_string(), false), ("web".to_string(), true)]);
    let f = Facts::look(&cfg, true, Some(false));
    assert_eq!((f.repos, f.folders, f.lost.len()), (1, 1, 1));
    let said = f.words(&cfg);
    assert!(said.contains("Không thấy thư mục") && said.contains("1 thư mục code (git), 1 thư mục thường") && said.contains("Chưa ghép điện thoại"), "{said}");
}

#[tokio::test]
async fn an_owner_without_any_folder_can_use_the_rest() {
    let mut r = rig("fix").await;
    {
        let cfg = &mut Arc::get_mut(&mut r.app).unwrap().cfg;
        (cfg.repo_roots, cfg.owner, cfg.names, cfg.job) = (vec![], "Trần Mai".into(), vec!["Mai Tran".into()], Some("kế toán".into()));
    }
    r.app.db().drop_repo("demo").unwrap();
    r.toast("Lan Vu", "bảng lương sai").await;
    let p = r.last_prompt();
    assert!(p.contains("trợ lý của một kế toán (gọi là chủ)") && p.contains("không có thư mục nào: đừng chọn fix") && p.contains("Mai Tran, có khi gọi tắt là Mai."), "{p}");
    assert!(!p.contains("lập trình viên") && !p.contains("Đức") && !p.contains("gọi tắt là Tâm"));
    // Even a wrong answer from Claude only leads to a question.
    assert_eq!((r.task().kind.as_str(), r.task().status.as_str()), ("question", "asking"));
    // The owner's own words still reach the calendar.
    r.phone("a", json!({"type":"text","text":"nhắc gọi Ny"})).await;
    assert!(r.last_prompt().contains("<lich>") && r.app.db.lock().unwrap().agenda_lines().unwrap().contains("gọi Ny"));
}

#[tokio::test]
async fn other_people_are_not_led_into_folders_of_papers() {
    let mut r = rig("fix").await;
    let papers = r.tmp.path().join("Sổ sách");
    fs::create_dir_all(&papers).unwrap();
    // Found after the first start, so off until the owner switches it on.
    r.app.db().put_repo("Sổ sách", &papers, true).unwrap();
    Arc::get_mut(&mut r.app).unwrap().cfg.repo_roots.push(papers);
    r.toast("Lan Vu", "xem giúp chị").await;
    assert!(r.last_prompt().contains("- demo |") && !r.last_prompt().contains("Sổ sách"));
    r.phone("a", json!({"type":"text","text":"xem sổ giúp tôi"})).await;
    assert!(r.last_prompt().contains("- Sổ sách |") && r.last_prompt().contains("không có git, đừng chọn fix ở đây"));
}

#[test]
fn the_app_hands_over_all_answers_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("nha/config.toml");
    let work = dir.path().to_string_lossy().into_owned();
    let say = |v: serde_json::Value| answers(&v, &to, None);
    assert!(say(serde_json::json!({"owner":" "})).is_err());
    assert!(say(serde_json::json!({"owner":"Minh","roots":["C:/khong/co/dau"]})).unwrap_err().to_string().contains("C:/khong/co/dau"));
    assert!(say(serde_json::json!({"owner":"Minh","brief":"sáng"})).is_err() && !to.exists());
    say(serde_json::json!({"owner":"Minh\nhost = false","names":"minh, Minh Lê","job":"kế toán","roots":[work],"brief":"07:30","digest":""})).unwrap();
    let c = Config::load(&to).unwrap();
    assert_eq!((c.owner.as_str(), c.names.len(), c.job.as_deref(), c.repo_roots.len(), c.brief.as_str(), c.digest.as_str(), c.host), ("Minh host = false", 2, Some("kế toán"), 1, "07:30", "", true));
    // Once more, over the first: what is left empty is empty now, and the earlier file is kept.
    say(serde_json::json!({"owner":"Lan","roots":[]})).unwrap();
    let c = Config::load(&to).unwrap();
    assert_eq!((c.owner.as_str(), c.names[0].as_str(), c.repo_roots.len(), to.with_file_name("config.toml.bak").exists()), ("Lan", "Lan", 0, true));
}

#[test]
fn work_that_a_restart_would_cut_off_is_seen() {
    let all = |n: &str, up: u32| vec![(1, 0, "deskdive-assistant.exe".to_string()), (2, up, n.to_string())];
    assert!(crate::sender::under(&all("claude.exe", 1)) && !crate::sender::under(&all("claude.exe", 9)) && !crate::sender::under(&all("cloudflared.exe", 1)));
}
