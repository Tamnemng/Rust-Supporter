//! The code workbench against real git repositories in a temporary folder.
use crate::desk::{Known, answer, guarded, open_args, secret, vscode_in};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}, process::Command};

fn g(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").current_dir(dir).args(["-c", "user.name=Người Thử", "-c", "user.email=thu@example.invalid", "-c", "core.quotepath=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

struct Kho {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    data: PathBuf,
    out: PathBuf,
    list: Vec<Known>,
}

/// A repository "kho" with a.txt committed on main, and a folder beside it that no question may reach.
fn kho() -> Kho {
    let tmp = tempfile::tempdir().unwrap();
    let (root, data, out) = (tmp.path().join("kho"), tmp.path().join("data"), tmp.path().join("ngoai"));
    for d in [&root, &data, &out] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(out.join("f.txt"), "bên ngoài").unwrap();
    g(&root, &["init", "-q", "-b", "main"]);
    // The computer's own setting must not turn line endings around under the tests.
    g(&root, &["config", "core.autocrlf", "false"]);
    g(&root, &["config", "user.name", "Người Thử"]);
    g(&root, &["config", "user.email", "thu@example.invalid"]);
    fs::write(root.join("a.txt"), "một\n").unwrap();
    g(&root, &["add", "-A"]);
    g(&root, &["commit", "-q", "-m", "đầu tiên"]);
    let list = vec![Known { name: "kho".into(), path: root.clone(), task: None }];
    Kho { _tmp: tmp, root, data, out, list }
}

impl Kho {
    fn ask(&self, mut v: Value) -> anyhow::Result<Value> {
        v["repo"] = json!("kho");
        answer(&self.list, &self.data, &v)
    }

    fn ok(&self, v: Value) -> Value {
        let q = v.to_string();
        self.ask(v).unwrap_or_else(|e| panic!("{q}: {e}"))
    }

    fn file(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel)).unwrap()
    }
}

#[test]
fn paths_that_lead_out_are_refused_for_every_question() {
    let r = kho();
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(r.root.join("jx")).arg(&r.out).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
    let far = r.out.join("f.txt").display().to_string();
    let head = g(&r.root, &["rev-parse", "HEAD"]).trim().to_string();
    let bad = vec![
        "..".to_string(), "...".into(), "../ngoai/f.txt".into(), "..\\ngoai\\f.txt".into(), "con/../../ngoai/f.txt".into(),
        far.clone(), format!("{}{}", &far[..2], &far[3..]), "/ngoai/f.txt".into(), "\\ngoai\\f.txt".into(),
        "\\\\localhost\\c$\\ngoai".into(), format!("\\\\?\\{far}"), "a.txt::$DATA".into(),
        ".git".into(), ".git/config".into(), "x/.GIT/y".into(), ".git./config".into(), ".git /HEAD".into(),
        "jx".into(), "jx/f.txt".into(), "jx/moi.txt".into(),
    ];
    for p in &bad {
        let asks = [
            json!({"what":"desk_tree","dir":p}),
            json!({"what":"desk_read","path":p,"sure":true}),
            json!({"what":"desk_write","path":p,"text":"x","stamp":""}),
            json!({"what":"desk_new","path":p}),
            json!({"what":"desk_new","path":p,"dir":true}),
            json!({"what":"desk_rename","path":p,"to":"b.txt"}),
            json!({"what":"desk_rename","path":"a.txt","to":p}),
            json!({"what":"desk_drop","path":p}),
            json!({"what":"desk_diff","path":p,"staged":false,"sure":true}),
            json!({"what":"desk_diff","path":p,"staged":true,"sure":true}),
            json!({"what":"desk_diff","path":"a.txt","from":p,"staged":true}),
            json!({"what":"desk_stage","paths":[p]}),
            json!({"what":"desk_unstage","paths":[p]}),
            json!({"what":"desk_discard","paths":["a.txt", p]}),
            json!({"what":"desk_log","path":p}),
            json!({"what":"desk_blame","path":p}),
            json!({"what":"desk_blame","path":p,"stash":"x\n"}),
            json!({"what":"desk_file_at","hash":head,"path":p}),
            json!({"what":"desk_diff","path":p,"rev":head}),
            json!({"what":"desk_diff","path":"a.txt","from":p,"rev":head}),
            json!({"what":"desk_bytes","path":p}),
            json!({"what":"desk_stat","paths":[p]}),
        ];
        for q in asks {
            assert!(r.ask(q.clone()).is_err(), "{q}");
        }
    }
    assert_eq!(fs::read_to_string(r.out.join("f.txt")).unwrap(), "bên ngoài");
    assert!(!r.out.join("moi.txt").exists() && !r.root.join("b.txt").exists());
    assert_eq!(r.file("a.txt"), "một\n");
    // A repository is named, never given as a path.
    let mut v = json!({"what":"desk_read","path":"a.txt"});
    v["repo"] = json!(r.root.display().to_string());
    assert!(answer(&r.list, &r.data, &v).is_err());
    // The junction itself is listed, as a link.
    let tree = r.ok(json!({"what":"desk_tree","dir":""}));
    assert!(tree.as_array().unwrap().iter().any(|e| e["name"] == "jx" && e["link"] == true), "{tree}");
}

#[test]
fn a_write_over_an_old_stamp_changes_nothing() {
    let r = kho();
    let old = r.ok(json!({"what":"desk_read","path":"a.txt"}))["stamp"].as_str().unwrap().to_string();
    let w = r.ok(json!({"what":"desk_write","path":"a.txt","text":"hai\n","stamp":old}));
    assert!(w["stamp"].as_str().is_some_and(|s| s != old), "{w}");
    assert_eq!(r.ok(json!({"what":"desk_write","path":"a.txt","text":"ba\n","stamp":old})), json!({"changed":true}));
    assert_eq!(r.file("a.txt"), "hai\n");
    assert_eq!(r.ok(json!({"what":"desk_read","path":"a.txt"}))["stamp"], w["stamp"]);
    let left = fs::read_dir(&r.root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
    assert_eq!(left, 0);
}

#[test]
fn line_endings_and_bom_survive() {
    let r = kho();
    fs::write(r.root.join("win.cs"), b"\xEF\xBB\xBFclass A\r\n{\r\n}\r\n").unwrap();
    let v = r.ok(json!({"what":"desk_read","path":"win.cs"}));
    assert_eq!((&v["eol"], &v["bom"], &v["text"]), (&json!("crlf"), &json!(true), &json!("class A\r\n{\r\n}\r\n")));
    r.ok(json!({"what":"desk_write","path":"win.cs","text":"class B\n{\n  int x;\n}\n","stamp":v["stamp"]}));
    assert_eq!(fs::read(r.root.join("win.cs")).unwrap(), b"\xEF\xBB\xBFclass B\r\n{\r\n  int x;\r\n}\r\n");
    let v = r.ok(json!({"what":"desk_read","path":"a.txt"}));
    assert_eq!((&v["eol"], &v["bom"]), (&json!("lf"), &json!(false)));
    r.ok(json!({"what":"desk_write","path":"a.txt","text":"một\r\nhai\r\n","stamp":v["stamp"]}));
    assert_eq!(fs::read(r.root.join("a.txt")).unwrap(), "một\nhai\n".as_bytes());
    fs::write(r.root.join("anh.png"), [0x89, b'P', b'N', b'G', 0, 0, 1]).unwrap();
    assert_eq!(r.ok(json!({"what":"desk_read","path":"anh.png"}))["binary"], true);
}

#[test]
fn status_and_diff_of_new_changed_renamed_and_deleted_files() {
    let r = kho();
    fs::create_dir_all(r.root.join("thư mục")).unwrap();
    fs::write(r.root.join("thư mục/tệp một.txt"), "cũ\n").unwrap();
    fs::write(r.root.join("xoá đi.txt"), "sắp xoá\n").unwrap();
    fs::write(r.root.join("đổi tên.txt"), "nội dung giữ nguyên\nhai\nba\n").unwrap();
    g(&r.root, &["add", "-A"]);
    g(&r.root, &["commit", "-q", "-m", "thêm file"]);
    fs::write(r.root.join("thư mục/tệp một.txt"), "mới\n").unwrap();
    fs::remove_file(r.root.join("xoá đi.txt")).unwrap();
    g(&r.root, &["mv", "đổi tên.txt", "tên mới.txt"]);
    fs::write(r.root.join("mới tinh.txt"), "chào\n").unwrap();

    let c = r.ok(json!({"what":"desk_changes"}));
    assert_eq!((&c["branch"], &c["ahead"]), (&json!("main"), &json!(0)));
    let has = |c: &Value, list: &str, path: &str, state: &str| c[list].as_array().unwrap().iter().any(|e| e["path"] == path && e["state"] == state);
    assert!(has(&c, "open", "thư mục/tệp một.txt", "M"), "{c}");
    assert!(has(&c, "open", "xoá đi.txt", "D"), "{c}");
    assert!(has(&c, "open", "mới tinh.txt", "?"), "{c}");
    let moved = c["staged"].as_array().unwrap().iter().find(|e| e["state"] == "R").expect("rename");
    assert_eq!((&moved["path"], &moved["from"]), (&json!("tên mới.txt"), &json!("đổi tên.txt")));

    let d = |path: &str, from: &str, staged: bool| r.ok(json!({"what":"desk_diff","path":path,"from":from,"staged":staged}));
    let pair = |v: Value| (v["old"].as_str().unwrap().to_string(), v["new"].as_str().unwrap().to_string());
    assert_eq!(pair(d("thư mục/tệp một.txt", "", false)), ("cũ\n".into(), "mới\n".into()));
    assert_eq!(pair(d("xoá đi.txt", "", false)), ("sắp xoá\n".into(), String::new()));
    assert_eq!(pair(d("mới tinh.txt", "", false)), (String::new(), "chào\n".into()));
    let same = "nội dung giữ nguyên\nhai\nba\n".to_string();
    assert_eq!(pair(d("tên mới.txt", "đổi tên.txt", true)), (same.clone(), same));

    r.ok(json!({"what":"desk_stage","paths":["thư mục/tệp một.txt", "xoá đi.txt", "mới tinh.txt"]}));
    let c = r.ok(json!({"what":"desk_changes"}));
    assert!(has(&c, "staged", "thư mục/tệp một.txt", "M") && has(&c, "staged", "xoá đi.txt", "D") && has(&c, "staged", "mới tinh.txt", "A"), "{c}");
    assert_eq!(pair(d("thư mục/tệp một.txt", "", true)), ("cũ\n".into(), "mới\n".into()));
    r.ok(json!({"what":"desk_unstage","paths":["thư mục/tệp một.txt", "xoá đi.txt"]}));
    let c = r.ok(json!({"what":"desk_changes"}));
    assert!(has(&c, "open", "thư mục/tệp một.txt", "M") && has(&c, "open", "xoá đi.txt", "D") && has(&c, "staged", "mới tinh.txt", "A"), "{c}");

    r.ok(json!({"what":"desk_commit","message":"Thêm lời chào"}));
    assert!(g(&r.root, &["log", "-1", "--format=%s"]).contains("Thêm lời chào"));
    assert!(r.ask(json!({"what":"desk_commit","message":"  "})).is_err());
    let found = r.ok(json!({"what":"desk_find","q":"TINH"}));
    assert!(found["files"].as_array().unwrap().iter().any(|f| f == "mới tinh.txt"), "{found}");
    let found = r.ok(json!({"what":"desk_find","q":"chào"}));
    assert!(found["hits"].as_array().unwrap().iter().any(|h| h["path"] == "mới tinh.txt" && h["line"] == 1), "{found}");
}

#[test]
fn discard_keeps_a_copy_and_only_touches_tracked_files() {
    let r = kho();
    fs::write(r.root.join("a.txt"), "sửa dở\n").unwrap();
    let v = r.ok(json!({"what":"desk_discard","paths":["a.txt"]}));
    assert_eq!(r.file("a.txt"), "một\n");
    let kept = PathBuf::from(v["kept"].as_str().unwrap());
    assert!(kept.starts_with(&r.data));
    assert_eq!(fs::read_to_string(kept.join("a.txt")).unwrap(), "sửa dở\n");
    fs::write(r.root.join("mới.txt"), "chưa có trong git\n").unwrap();
    assert!(r.ask(json!({"what":"desk_discard","paths":["mới.txt"]})).is_err());
    assert_eq!(r.file("mới.txt"), "chưa có trong git\n");
}

#[test]
fn shared_branches_are_never_pushed() {
    let r = kho();
    let e = r.ask(json!({"what":"desk_push"})).unwrap_err().to_string();
    assert!(e.contains("nhánh chung"), "{e}");
    r.ok(json!({"what":"desk_new_branch","branch":"release/1.2"}));
    assert!(r.ask(json!({"what":"desk_push"})).unwrap_err().to_string().contains("nhánh chung"));
    // Its own name, but set to go to main.
    r.ok(json!({"what":"desk_new_branch","branch":"lam-rieng"}));
    g(&r.root, &["config", "branch.lam-rieng.merge", "refs/heads/main"]);
    assert!(r.ask(json!({"what":"desk_push"})).unwrap_err().to_string().contains("nhánh chung"));
    assert!(r.ask(json!({"what":"desk_new_branch","branch":"-x"})).is_err());
    assert_eq!(r.ok(json!({"what":"desk_branches"}))["current"], "lam-rieng");
    for b in ["main", "Master", "develop", "release", "release/2.0"] {
        assert!(guarded(b), "{b}");
    }
    assert!(!guarded("feature/main-menu"));
}

#[test]
fn secret_files_are_listed_but_opened_only_when_the_owner_is_sure() {
    let r = kho();
    fs::write(r.root.join(".env.local"), "MAT_KHAU=gia\n").unwrap();
    let tree = r.ok(json!({"what":"desk_tree","dir":""}));
    let all = tree.as_array().unwrap();
    assert!(all.iter().any(|e| e["name"] == ".env.local" && e["secret"] == true), "{tree}");
    assert!(all.iter().any(|e| e["name"] == ".git" && e["heavy"] == true && e["dir"] == true), "{tree}");
    assert_eq!(all[0]["dir"], true);
    assert_eq!(r.ok(json!({"what":"desk_read","path":".env.local"})), json!({"secret":true}));
    assert_eq!(r.ok(json!({"what":"desk_read","path":".env.local","sure":true}))["text"], "MAT_KHAU=gia\n");
    assert_eq!(r.ok(json!({"what":"desk_diff","path":".env.local","staged":false})), json!({"secret":true}));
    for s in [".env", ".env.production", "khoa.pfx", "kho.jks", "may.PEM", "id_rsa", "id_rsa.pub", "appsettings.Production.json"] {
        assert!(secret(s), "{s}");
    }
    for s in ["appsettings.json", "environment.ts", "pem.txt"] {
        assert!(!secret(s), "{s}");
    }
}


/// After kho(): two more commits on main, a branch "nhanh" by somebody else merged back, and a tag.
fn history() -> Kho {
    let r = kho();
    fs::write(r.root.join("a.txt"), "một\nhai\n").unwrap();
    g(&r.root, &["commit", "-q", "-am", "thêm dòng hai"]);
    g(&r.root, &["switch", "-q", "-c", "nhanh"]);
    fs::write(r.root.join("b.txt"), "bê\n").unwrap();
    g(&r.root, &["add", "-A"]);
    g(&r.root, &["commit", "-q", "-m", "thêm b", "--author=Bạn Khác <khac@example.invalid>"]);
    g(&r.root, &["switch", "-q", "main"]);
    fs::write(r.root.join("a.txt"), "một\nhai\nba\n").unwrap();
    g(&r.root, &["commit", "-q", "-am", "thêm dòng ba"]);
    g(&r.root, &["merge", "-q", "--no-ff", "-m", "gộp nhánh", "nhanh"]);
    g(&r.root, &["tag", "v1"]);
    r
}

fn subjects(v: &Value) -> Vec<String> {
    v["items"].as_array().unwrap().iter().map(|c| c["subject"].as_str().unwrap().to_string()).collect()
}

fn hash_of(r: &Kho, subject: &str) -> String {
    let log = r.ok(json!({"what":"desk_log","all":true}));
    log["items"].as_array().unwrap().iter().find(|c| c["subject"] == subject).unwrap()["hash"].as_str().unwrap().to_string()
}

#[test]
fn history_comes_newest_first_with_parents_refs_and_pages() {
    let r = history();
    let v = r.ok(json!({"what":"desk_log"}));
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 5, "{v}");
    assert_eq!((&items[0]["subject"], items[0]["parents"].as_array().unwrap().len()), (&json!("gộp nhánh"), 2));
    let refs = items[0]["refs"].as_array().unwrap();
    assert!(refs.iter().any(|x| x["kind"] == "branch" && x["name"] == "main" && x["head"] == true), "{v}");
    assert!(refs.iter().any(|x| x["kind"] == "tag" && x["name"] == "v1"), "{v}");
    let last = items.last().unwrap();
    assert_eq!((&last["subject"], last["parents"].as_array().unwrap().len()), (&json!("đầu tiên"), 0));
    assert!(last["time"].as_i64().unwrap() > 1_600_000_000 && last["author"] == "Người Thử", "{last}");
    assert_eq!(v["more"], false);
    // In pages, each a little longer than asked for to know whether there is more.
    let p1 = r.ok(json!({"what":"desk_log","n":2}));
    assert_eq!((p1["items"].as_array().unwrap().len(), &p1["more"]), (2, &json!(true)));
    let p2 = r.ok(json!({"what":"desk_log","n":2,"from":2}));
    assert_eq!(p2["items"][0]["hash"], items[2]["hash"]);
    // By words, by author, by file, by branch.
    assert_eq!(subjects(&r.ok(json!({"what":"desk_log","q":"BA"}))), ["thêm dòng ba"]);
    assert_eq!(subjects(&r.ok(json!({"what":"desk_log","author":"Khác"}))), ["thêm b"]);
    assert_eq!(subjects(&r.ok(json!({"what":"desk_log","path":"b.txt"}))), ["thêm b"]);
    assert_eq!(subjects(&r.ok(json!({"what":"desk_log","branch":"nhanh"})))[0], "thêm b");
    assert_eq!(subjects(&r.ok(json!({"what":"desk_log","q":"không có chữ này"}))), Vec::<String>::new());
    for b in ["-x", "--all", "khong-co", "main..nhanh", "main:a.txt", "HEAD@{1}"] {
        assert!(r.ask(json!({"what":"desk_log","branch":b})).is_err(), "{b}");
    }
}

#[test]
fn a_repository_without_commits_has_an_empty_history() {
    let tmp = tempfile::tempdir().unwrap();
    g(tmp.path(), &["init", "-q", "-b", "main"]);
    let list = vec![Known { name: "trong".into(), path: tmp.path().to_path_buf(), task: None }];
    let v = answer(&list, tmp.path(), &json!({"what":"desk_log","repo":"trong"})).unwrap();
    assert_eq!(v["items"], json!([]));
}

#[test]
fn a_commit_shows_its_words_and_files_and_old_versions() {
    let r = history();
    let (first, third) = (hash_of(&r, "đầu tiên"), hash_of(&r, "thêm dòng ba"));
    let c = r.ok(json!({"what":"desk_commit_show","hash":third}));
    assert_eq!((&c["message"], &c["author"], &c["email"]), (&json!("thêm dòng ba"), &json!("Người Thử"), &json!("thu@example.invalid")));
    let f = &c["files"][0];
    assert_eq!((&f["path"], &f["status"], &f["add"], &f["del"]), (&json!("a.txt"), &json!("M"), &json!(1), &json!(0)), "{c}");
    // The first commit, against nothing, by a short hash.
    let c = r.ok(json!({"what":"desk_commit_show","hash":&first[..8]}));
    assert_eq!((&c["hash"], &c["files"][0]["status"]), (&json!(first), &json!("A")));
    g(&r.root, &["mv", "b.txt", "bê.txt"]);
    g(&r.root, &["commit", "-q", "-m", "đổi tên b"]);
    let c = r.ok(json!({"what":"desk_commit_show","hash":hash_of(&r, "đổi tên b")}));
    let f = &c["files"][0];
    assert_eq!((&f["status"], &f["from"], &f["path"]), (&json!("R"), &json!("b.txt"), &json!("bê.txt")), "{c}");
    for bad in ["HEAD", "main", "-p", "abc", "ABCDEF12", "1234567 x", "0000000", "0123456789012345678901234567890123456789ab"] {
        assert!(r.ask(json!({"what":"desk_commit_show","hash":bad})).is_err(), "{bad}");
    }

    let d = |v: Value| {
        let x = r.ok(v);
        (x["old"].as_str().unwrap().to_string(), x["new"].as_str().unwrap().to_string())
    };
    assert_eq!(d(json!({"what":"desk_diff","path":"a.txt","rev":third})), ("một\nhai\n".into(), "một\nhai\nba\n".into()));
    assert_eq!(d(json!({"what":"desk_diff","path":"a.txt","rev":third,"base":first})), ("một\n".into(), "một\nhai\nba\n".into()));
    assert_eq!(d(json!({"what":"desk_diff","path":"a.txt","rev":first})), (String::new(), "một\n".into()));
    assert_eq!(d(json!({"what":"desk_diff","path":"bê.txt","from":"b.txt","rev":hash_of(&r, "đổi tên b")})), ("bê\n".into(), "bê\n".into()));
    assert!(r.ask(json!({"what":"desk_diff","path":"a.txt","rev":"main"})).is_err());
    assert_eq!(r.ok(json!({"what":"desk_file_at","hash":first,"path":"a.txt"}))["text"], "một\n");
    assert_eq!(r.ok(json!({"what":"desk_file_at","hash":first,"path":"b.txt"}))["gone"], true);

    let cmp = r.ok(json!({"what":"desk_compare","a":"v1","b":"main"}));
    assert!(cmp["files"].as_array().unwrap().iter().any(|f| f["path"] == "bê.txt" && f["status"] == "R"), "{cmp}");
    assert!(r.ask(json!({"what":"desk_compare","a":"main","b":"-x"})).is_err());
    let br = r.ok(json!({"what":"desk_branches"}));
    assert!(br["tags"].as_array().unwrap().iter().any(|t| t == "v1"), "{br}");
}


/// The commit that wrote `line` (from 1) by a blame answer, and its hash.
fn who(b: &Value, line: u64) -> (String, Value) {
    for x in b["lines"].as_array().unwrap() {
        let (s, n, h) = (x[0].as_u64().unwrap(), x[1].as_u64().unwrap(), x[2].as_str().unwrap());
        if (s..s + n).contains(&line) {
            return (h.to_string(), b["commits"][h].clone());
        }
    }
    panic!("line {line} not in {b}")
}

#[test]
fn blame_names_who_wrote_each_line_also_before_saving() {
    let r = history();
    let b = r.ok(json!({"what":"desk_blame","path":"a.txt"}));
    assert_eq!(who(&b, 1).1["summary"], "đầu tiên");
    assert_eq!(who(&b, 2).1["summary"], "thêm dòng hai");
    let (h, c) = who(&b, 3);
    assert_eq!((&c["summary"], &c["author"], &c["path"]), (&json!("thêm dòng ba"), &json!("Người Thử"), &json!("a.txt")), "{b}");
    assert!(c["time"].as_i64().unwrap() > 1_600_000_000 && c["prev"].as_str().is_some(), "{c}");
    assert_eq!(h, hash_of(&r, "thêm dòng ba"));
    // What the editor holds, a line above the rest: that line is nobody's yet and the others move down.
    let b = r.ok(json!({"what":"desk_blame","path":"a.txt","stash":"mới\nmột\nhai\nba\n"}));
    assert!(who(&b, 1).0.bytes().all(|x| x == b'0'), "{b}");
    assert_eq!(who(&b, 2).1["summary"], "đầu tiên");
    assert_eq!(who(&b, 4).1["summary"], "thêm dòng ba");
    assert_eq!(fs::read_dir(r.data.join("desk-blame")).unwrap().count(), 0);
    // At an older commit.
    let b = r.ok(json!({"what":"desk_blame","path":"a.txt","rev":hash_of(&r, "thêm dòng hai")}));
    assert_eq!(b["lines"].as_array().unwrap().iter().map(|x| x[1].as_u64().unwrap()).sum::<u64>(), 2);
    fs::write(r.root.join("chua.txt"), "chưa có trong git\n").unwrap();
    assert_eq!(r.ok(json!({"what":"desk_blame","path":"chua.txt"}))["none"], true);
    fs::write(r.root.join(".env"), "MAT_KHAU=gia\n").unwrap();
    assert_eq!(r.ok(json!({"what":"desk_blame","path":".env"})), json!({"secret":true}));
    assert!(r.ask(json!({"what":"desk_blame","path":"a.txt","rev":"main"})).is_err());
}

#[test]
fn the_viewer_gets_bytes_in_pieces_but_never_secrets() {
    let r = kho();
    let piece = 3 * 1024 * 1024;
    let all: Vec<u8> = (0..piece + 10).map(|i| (i % 251) as u8).collect();
    fs::write(r.root.join("anh.png"), &all).unwrap();
    let a = r.ok(json!({"what":"desk_bytes","path":"anh.png"}));
    assert_eq!((&a["size"], &a["more"], &a["name"], &a["at"]), (&json!(all.len()), &json!(true), &json!("anh.png"), &json!(0)));
    let b = r.ok(json!({"what":"desk_bytes","path":"anh.png","at":piece}));
    assert_eq!(b["more"], false);
    let mut got = STANDARD.decode(a["data"].as_str().unwrap()).unwrap();
    got.extend(STANDARD.decode(b["data"].as_str().unwrap()).unwrap());
    assert_eq!(got, all);
    assert!(r.ask(json!({"what":"desk_bytes","path":"anh.png","at":piece + 11})).is_err());
    fs::create_dir_all(r.root.join(".ssh")).unwrap();
    for s in [".env", ".env.local", "secrets.json", "khoa.pem", "appsettings.json", "id_rsa", ".ssh/may"] {
        fs::write(r.root.join(s), "x").unwrap();
        assert!(r.ask(json!({"what":"desk_bytes","path":s})).is_err(), "{s}");
    }
    assert!(r.ask(json!({"what":"desk_bytes","path":""})).is_err());
}

#[test]
fn repos_come_at_once_and_then_with_their_state_side_by_side() {
    let r = kho();
    fs::write(r.root.join("moi.txt"), "x").unwrap();
    let list: Vec<Known> = (0..6).map(|i| Known { name: format!("kho{i}"), path: r.root.clone(), task: None }).collect();
    let q = answer(&list, &r.data, &json!({"what":"desk_repos","quick":true})).unwrap();
    assert_eq!(q.as_array().unwrap().len(), 6);
    assert!(q[0]["branch"].is_null() && q[5]["name"] == "kho5", "{q}");
    let v = answer(&list, &r.data, &json!({"what":"desk_repos"})).unwrap();
    for (i, e) in v.as_array().unwrap().iter().enumerate() {
        assert_eq!((&e["name"], &e["branch"], &e["changed"]), (&json!(format!("kho{i}")), &json!("main"), &json!(1)), "{v}");
    }
}

#[test]
fn stat_tells_size_and_time_so_only_changed_files_are_read_again() {
    let r = kho();
    let read = r.ok(json!({"what":"desk_read","path":"a.txt"}));
    let s = r.ok(json!({"what":"desk_stat","paths":["a.txt", "khong.txt"]}));
    assert_eq!((&s[0]["size"], &s[0]["mtime"]), (&read["size"], &read["mtime"]), "{s}");
    assert_eq!(s[1]["gone"], true);
    // Larger than 2 MB opens only when asked for, as text without the heavy parts of the editor.
    fs::write(r.root.join("lon.txt"), "x".repeat(3 * 1024 * 1024)).unwrap();
    assert_eq!(r.ok(json!({"what":"desk_read","path":"lon.txt"}))["big"], true);
    assert_eq!(r.ok(json!({"what":"desk_read","path":"lon.txt","large":true}))["size"], 3 * 1024 * 1024);
}


#[test]
fn vs_code_opens_only_a_file_inside_a_known_repo_and_only_from_this_computer() {
    let r = kho();
    fs::create_dir_all(r.root.join("src")).unwrap();
    fs::write(r.root.join("src/b.rs"), "fn b() {}\n").unwrap();
    let ask = |v: Value| open_args(&r.list, &v);
    let got = ask(json!({"here":true,"repo":"kho","path":"src/b.rs","line":7})).unwrap();
    assert_eq!(got[0], "-g");
    assert!(got[1].ends_with(r"kho\src\b.rs:7") && !got[1].starts_with(r"\\?\"), "{got:?}");
    // The line is a number in reach, also when the page sends none or a silly one.
    assert!(ask(json!({"here":true,"repo":"kho","path":"a.txt"})).unwrap()[1].ends_with(":1"));
    assert!(ask(json!({"here":true,"repo":"kho","path":"a.txt","line":0})).unwrap()[1].ends_with(":1"));
    // Not from the phone, the tunnel or another computer.
    for v in [json!({"repo":"kho","path":"a.txt"}), json!({"here":false,"repo":"kho","path":"a.txt"}), json!({"here":"true","repo":"kho","path":"a.txt"})] {
        assert!(ask(v.clone()).unwrap_err().to_string().contains("chính máy tính này"), "{v}");
    }
    // A repo it does not know.
    assert!(ask(json!({"here":true,"repo":"khac","path":"a.txt"})).unwrap_err().to_string().contains("không biết repo"));
    // Out of the repo, by dots, by a full path, by a link, into .git, or nothing there.
    let far = r.out.join("f.txt").display().to_string();
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(r.root.join("jx")).arg(&r.out).output().unwrap();
    assert!(made.status.success());
    let inner = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(r.root.join("js")).arg(r.root.join("src")).output().unwrap();
    assert!(inner.status.success());
    for p in ["..", "../ngoai/f.txt", "..\\ngoai\\f.txt", "src/../../ngoai/f.txt", far.as_str(), "/ngoai/f.txt", "\\\\localhost\\c$\\x", "jx/f.txt", "js/b.rs", ".git/config", "src", "khong-co.txt", "a.txt:1"] {
        assert!(ask(json!({"here":true,"repo":"kho","path":p})).is_err(), "{p}");
    }
    // Only Code.exe itself, never the .cmd beside it.
    let tmp = tempfile::tempdir().unwrap();
    let (user, all) = (tmp.path().join("u"), tmp.path().join("p"));
    fs::create_dir_all(user.join("Microsoft VS Code/bin")).unwrap();
    fs::write(user.join("Microsoft VS Code/bin/code.cmd"), "@echo off").unwrap();
    assert_eq!(vscode_in(&[Some(user.clone()), Some(all.clone()), None]), None);
    fs::create_dir_all(all.join("Microsoft VS Code")).unwrap();
    fs::write(all.join("Microsoft VS Code/Code.exe"), "").unwrap();
    assert_eq!(vscode_in(&[Some(user), Some(all.clone())]), Some(all.join("Microsoft VS Code").join("Code.exe")));
}

#[test]
fn only_a_browser_on_this_computer_counts_as_here() {
    use crate::web::asked_here;
    let h = |pairs: &[(&str, &str)]| {
        let mut m = hyper::HeaderMap::new();
        for (k, v) in pairs {
            m.insert(hyper::header::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        asked_here(&m)
    };
    assert!(h(&[("host", "127.0.0.1:47615")]) && h(&[("host", "localhost:47615")]) && h(&[("host", "[::1]:47615")]));
    // Through the tunnel, from another computer of the owner's, or with nothing said.
    assert!(!h(&[("host", "abc-def.trycloudflare.com")]) && !h(&[("host", "rsp")]) && !h(&[]));
    assert!(!h(&[("host", "127.0.0.1:47615"), ("cf-connecting-ip", "1.2.3.4")]) && !h(&[("host", "127.0.0.1"), ("x-forwarded-for", "1.2.3.4")]));
}
