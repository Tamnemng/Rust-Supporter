//! Other AIs besides Claude Code: which one does what, the next one when the first fails, keys that never show, answers
//! held to their schema, plain http only on this computer, and a gate that opens with a Gemini key alone.
//! Programs and services are made up: the start of a process and the HTTPS request are functions put in their place.
use crate::{
    brains::{Conn, Kind, Post, Ran, Run, USES, Use, address, fit},
    claude::{Mode, RULES_END, schema},
    flow::App,
    gate::{Look, State, put, state},
    tests::{Rig, rig},
};
use anyhow::Result;
use futures::future::BoxFuture;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering::SeqCst},
    time::Duration,
};

const KEY: &str = "sk-test-ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const SOON: Duration = Duration::from_secs(20);

fn conn(id: &str, kind: Kind, uses: &[Use]) -> Conn {
    let mut c = Conn::new(id, kind);
    c.uses = uses.to_vec();
    c.model = "m-1".into();
    c
}

/// Something of the right shape for every field of a schema.
fn filled(s: &Value) -> Value {
    if let Some(e) = s["enum"].as_array() {
        return e[0].clone();
    }
    match s["type"].as_str() {
        Some("object") => Value::Object(s["properties"].as_object().unwrap().iter().map(|(k, p)| (k.clone(), filled(p))).collect()),
        Some("array") => json!([]),
        Some("string") => json!(""),
        Some("integer") => json!(0),
        Some("boolean") => json!(false),
        _ => Value::Null,
    }
}

fn gemini(text: &str) -> Value {
    json!({"candidates":[{"content":{"parts":[{"text":text}]}}],"usageMetadata":{"promptTokenCount":1000,"candidatesTokenCount":100}})
}

#[derive(Debug, Clone)]
struct Asked {
    debug: String,
    url: String,
    auth: Option<String>,
}

/// A made-up service. It answers by what it was asked, and keeps every request.
fn service(app: &App, answer: impl Fn(&Post) -> (u16, Value) + Send + Sync + 'static) -> Arc<Mutex<Vec<Asked>>> {
    let asked: Arc<Mutex<Vec<Asked>>> = Default::default();
    let a = asked.clone();
    app.claude.seen.brains.set_post(Arc::new(move |p: Post| -> BoxFuture<'static, Result<(u16, Value)>> {
        let got = answer(&p);
        a.lock().unwrap().push(Asked { debug: format!("{p:?}"), url: p.url.clone(), auth: p.auth.as_ref().map(|(h, k)| format!("{h}={}", k.expose())) });
        Box::pin(async move { Ok(got) })
    }));
    asked
}

#[derive(Debug, Clone)]
struct Started {
    args: Vec<String>,
    env: Vec<(String, String)>,
    cwd: PathBuf,
    input: String,
    debug: String,
}

/// Made-up programs: what they print is `answer`'s, and every start is kept.
fn programs(app: &App, answer: impl Fn(&Run) -> Ran + Send + Sync + 'static) -> Arc<Mutex<Vec<Started>>> {
    let seen: Arc<Mutex<Vec<Started>>> = Default::default();
    let s = seen.clone();
    app.claude.seen.brains.set_start(Arc::new(move |run: Run| -> BoxFuture<'static, Result<Ran>> {
        let got = answer(&run);
        s.lock().unwrap().push(Started {
            args: run.args.clone(),
            env: run.env.iter().map(|(k, v)| (k.to_string(), v.expose().to_string())).collect(),
            cwd: run.cwd.clone(),
            input: run.input.clone(),
            debug: format!("{run:?}"),
        });
        Box::pin(async move { Ok(got) })
    }));
    seen
}

/// Codex writes its last message to the file after -o.
fn codex_says(text: String) -> impl Fn(&Run) -> Ran + Send + Sync + 'static {
    move |run: &Run| {
        if let Some(i) = run.args.iter().position(|a| a == "-o") {
            std::fs::write(&run.args[i + 1], &text).unwrap();
        }
        Ran { code: Some(0), ..Default::default() }
    }
}

fn item(list: &Value, id: &str) -> Value {
    list["items"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().unwrap()
}

fn said(r: &Rig) -> Vec<String> {
    r.got.lock().unwrap().iter().filter(|v| v["type"] == "text").filter_map(|v| v["text"].as_str().map(String::from)).collect()
}

async fn with_key(r: &Rig, id: &str) {
    let got = r.app.brain_ask("ai_key", &json!({"id":id,"key":KEY})).await.unwrap();
    assert!(got["no"].is_null(), "{got}");
}

#[tokio::test]
async fn each_use_goes_to_the_ai_chosen_for_it() {
    let r = rig("fix").await;
    let hub = &r.app.claude.seen.brains;
    hub.set_list(vec![conn("g", Kind::GeminiKey, &[Use::Read]), conn("claude", Kind::ClaudeCli, &USES)]);
    with_key(&r, "g").await;
    let mut answer = filled(&schema(Mode::Read));
    answer["title"] = json!("Lan asks about a bug");
    let text = answer.to_string();
    let asked = service(&r.app, move |_| (200, gemini(&text)));
    let dir = r.tmp.path();
    let v = r.app.claude.run(&format!("the rules{RULES_END}NEW MESSAGE"), dir, &[], Mode::Read, SOON, None, "").await.unwrap();
    assert_eq!(v["title"], "Lan asks about a bug");
    assert!(r.modes().is_empty(), "Claude did not read it");
    let a = asked.lock().unwrap().clone();
    assert_eq!(a.len(), 1);
    assert!(a[0].url.ends_with("/models/m-1:generateContent") && a[0].debug.contains("NEW MESSAGE") && a[0].debug.contains("the rules"));
    // Editing and the desktop stay with Claude.
    r.app.claude.run("x", dir, &[], Mode::Edit, SOON, None, "").await.unwrap();
    r.app.claude.run("x", dir, &[], Mode::Desktop, SOON, None, "").await.unwrap();
    assert_eq!(r.modes(), [Mode::Edit, Mode::Desktop]);
    // Nobody chosen for a use: refused in words, and nobody else does it.
    hub.set_list(vec![conn("g", Kind::GeminiKey, &[Use::Read])]);
    let e = r.app.claude.run("x", dir, &[], Mode::Edit, SOON, None, "").await.unwrap_err();
    assert!(e.to_string().contains("Kiểm lệnh"), "{e}");
    assert_eq!(r.modes().len(), 2);
    // An AI that only writes words is never offered editing: the switch is greyed with the reason.
    let list = r.app.brain_ask("ai_list", &json!({})).await.unwrap();
    assert!(item(&list, "g")["can"]["code"].as_str().unwrap().contains("không sửa được file"));
    let set = r.app.brain_ask("ai_set", &json!({"id":"g","uses":["read","code"]})).await.unwrap();
    assert_eq!(item(&set, "g")["uses"], json!(["read"]));
}

#[tokio::test]
async fn the_next_ai_stands_in_and_the_owner_hears_it_once_a_day() {
    let r = rig("fix").await;
    let hub = &r.app.claude.seen.brains;
    hub.set_list(vec![conn("g", Kind::GeminiKey, &[Use::Read]), conn("x", Kind::Codex, &[Use::Read, Use::Code])]);
    with_key(&r, "g").await;
    service(&r.app, |_| (500, json!({"error":{"message":"busy"}})));
    let mut answer = filled(&schema(Mode::Read));
    answer["title"] = json!("from codex");
    let ran = programs(&r.app, codex_says(answer.to_string()));
    let dir = r.tmp.path();
    for _ in 0..2 {
        let v = r.app.claude.run("x", dir, &[], Mode::Read, SOON, None, "").await.unwrap();
        assert_eq!(v["title"], "from codex");
        r.app.brains_tick().await.unwrap();
    }
    let first = ran.lock().unwrap()[0].clone();
    assert!(first.args.windows(2).any(|w| w == ["--sandbox", "read-only"]), "{:?}", first.args);
    let told: Vec<_> = said(&r).into_iter().filter(|t| t.contains("dùng tạm")).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Gemini") && told[0].contains("Codex"));

    // Editing is handed on only when nothing was begun: Claude out of allowance, then Codex, writing only in the job's folder.
    hub.set_list(vec![conn("claude", Kind::ClaudeCli, &USES), conn("x", Kind::Codex, &[Use::Code])]);
    r.spent.store(true, SeqCst);
    let job = r.tmp.path().join("job");
    std::fs::create_dir_all(&job).unwrap();
    let ran = programs(&r.app, codex_says(json!({"summary":"fixed","draft":"done","question":""}).to_string()));
    let v = r.app.claude.run("fix it", &job, &[], Mode::Edit, SOON, None, "").await.unwrap();
    assert_eq!(v["draft"], "done");
    let last = ran.lock().unwrap()[0].clone();
    assert!(last.args.windows(2).any(|w| w == ["--sandbox", "workspace-write"]) && last.cwd == job, "{last:?}");
    assert!(last.input.contains("fix it"));
    // A failure halfway is not handed on: the first one may have changed files.
    r.spent.store(false, SeqCst);
    hub.set_list(vec![conn("x", Kind::Codex, &[Use::Code]), conn("claude", Kind::ClaudeCli, &USES)]);
    programs(&r.app, |_| Ran { code: Some(1), err: "broke halfway".into(), ..Default::default() });
    let before = r.modes().len();
    let e = r.app.claude.run("fix it", &job, &[], Mode::Edit, SOON, None, "").await.unwrap_err();
    assert!(e.to_string().contains("broke halfway"), "{e}");
    assert_eq!(r.modes().len(), before);
}

#[tokio::test]
async fn a_key_never_shows_and_goes_only_into_a_header_or_an_environment() {
    let r = rig("fix").await;
    let hub = &r.app.claude.seen.brains;
    hub.set_vault(Arc::new(crate::brains::Memory::default()));
    let got = r.app.brain_ask("ai_add", &json!({"kind":"gemini_key"})).await.unwrap();
    let id = got["items"].as_array().unwrap().iter().find(|c| c["kind"] == "gemini_key").unwrap()["id"].as_str().unwrap().to_string();
    assert!(r.app.brain_ask("ai_key", &json!({"id":id,"key":"short"})).await.unwrap()["no"].is_string());
    let got = r.app.brain_ask("ai_key", &json!({"id":id,"key":KEY})).await.unwrap();
    assert!(!got.to_string().contains(KEY) && !got.to_string().contains(&KEY[..12]));
    assert_eq!(item(&got, &id)["key"], json!({"has":true,"last4":"WXYZ"}));
    assert!(!r.app.db().meta("ai_list").unwrap().unwrap().contains(KEY));
    assert!(!format!("{:?}", hub.list()).contains(KEY));

    r.app.brain_ask("ai_set", &json!({"id":id,"model":"m-1"})).await.unwrap();
    let asked = service(&r.app, |_| (200, gemini("{\"answer\":\"Hà Nội\"}")));
    let t = r.app.brain_ask("ai_test", &json!({"id":id})).await.unwrap();
    assert_eq!(t["answer"], "Hà Nội");
    assert!(t["ms"].is_u64());
    let a = asked.lock().unwrap()[0].clone();
    assert_eq!(a.auth.as_deref(), Some(format!("x-goog-api-key={KEY}").as_str()));
    assert!(!a.debug.contains(KEY) && !a.url.contains(KEY));
    // What a service says back about the key does not bring it to the page.
    service(&r.app, |_| (401, json!({"error":{"message":format!("Incorrect API key provided: {KEY}")}})));
    let t = r.app.brain_ask("ai_test", &json!({"id":id})).await.unwrap();
    assert!(t["no"].as_str().unwrap().contains("không nhận khoá") && !t.to_string().contains(KEY));

    // Claude by key: the same program, with the key in its environment only.
    let got = r.app.brain_ask("ai_add", &json!({"kind":"claude_key"})).await.unwrap();
    let ck = got["items"].as_array().unwrap().iter().find(|c| c["kind"] == "claude_key").unwrap()["id"].as_str().unwrap().to_string();
    with_key(&r, &ck).await;
    let out = json!({"type":"result","is_error":false,"structured_output":{"answer":"Hà Nội"},"usage":{"input_tokens":10,"output_tokens":3},"total_cost_usd":0.002}).to_string();
    let ran = programs(&r.app, move |_| Ran { code: Some(0), out: out.clone(), ..Default::default() });
    let t = r.app.brain_ask("ai_test", &json!({"id":ck})).await.unwrap();
    assert_eq!(t["answer"], "Hà Nội", "{t}");
    let s = ran.lock().unwrap().iter().find(|s| s.args.contains(&"--json-schema".to_string())).cloned().unwrap();
    assert!(!s.args.iter().any(|a| a.contains(KEY)) && !s.debug.contains(KEY) && !s.input.contains(KEY));
    assert_eq!(s.env, [("ANTHROPIC_API_KEY".to_string(), KEY.to_string())]);
    let list = r.app.brain_ask("ai_list", &json!({})).await.unwrap();
    assert_eq!(item(&list, &ck)["used"]["day"]["usd"], json!(0.002));
    assert!(!list.to_string().contains(KEY));
    // Gone with its connection.
    r.app.brain_ask("ai_drop", &json!({"id":ck})).await.unwrap();
    with_key(&r, &id).await;
    assert!(r.app.brain_ask("ai_key", &json!({"id":ck,"key":KEY})).await.unwrap()["no"].is_string());
}


#[test]
fn answers_are_brought_to_the_schema() {
    let judge = schema(Mode::Judge);
    assert_eq!(fit(&json!("```json\n{\"allow\":true,\"why\":\"ok\",\"extra\":1}\n```"), &judge), Ok(json!({"allow":true,"why":"ok"})));
    assert_eq!(fit(&json!("Here it is: {\"allow\":false,\"why\":\"no\"} hope it helps"), &judge), Ok(json!({"allow":false,"why":"no"})));
    assert!(fit(&json!("{\"allow\":\"yes\",\"why\":\"\"}"), &judge).unwrap_err().contains("allow"));
    assert!(fit(&json!({"why":"x"}), &judge).unwrap_err().contains("allow"));
    assert!(fit(&json!("nothing here"), &judge).is_err());
    let learn = schema(Mode::Learn);
    let v = fit(&json!({"habits":[{"text":"a","from":[1.0]},{"text":"b","from":[]},{"text":"c","from":[]},{"text":"d","from":[]}]}), &learn).unwrap();
    assert_eq!(v["habits"].as_array().unwrap().len(), 3);
    assert_eq!(v["habits"][0]["from"], json!([1]));
    let read = schema(Mode::Read);
    let mut a = filled(&read);
    assert_eq!(fit(&a, &read), Ok(a.clone()));
    a["kind"] = json!("anything");
    assert!(fit(&a, &read).unwrap_err().contains("kind"));
}

#[tokio::test]
async fn a_wrong_answer_is_asked_for_again_once() {
    let r = rig("fix").await;
    let hub = &r.app.claude.seen.brains;
    let c = conn("g", Kind::GeminiKey, &[Use::Read]);
    hub.set_list(vec![c.clone()]);
    with_key(&r, "g").await;
    let n: Arc<Mutex<usize>> = Default::default();
    let m = n.clone();
    let asked = service(&r.app, move |_| {
        let mut k = m.lock().unwrap();
        *k += 1;
        (200, gemini(if *k == 1 { "{\"allow\":\"yes\"}" } else { "{\"allow\":true,\"why\":\"fine\"}" }))
    });
    let v = hub.think_one(&r.app.claude, &c, "", "may I?", &schema(Mode::Judge), SOON).await.unwrap();
    assert_eq!(v, json!({"allow":true,"why":"fine"}));
    let a = asked.lock().unwrap().clone();
    assert_eq!(a.len(), 2);
    assert!(a[1].debug.contains("chưa đúng khuôn") && a[1].debug.contains("may I?"));
    // Wrong twice is an error, without a third try.
    let asked = service(&r.app, |_| (200, gemini("not json at all")));
    let e = hub.think_one(&r.app.claude, &c, "", "may I?", &schema(Mode::Judge), SOON).await.unwrap_err();
    assert!(e.to_string().contains("sai khuôn"), "{e}");
    assert_eq!(asked.lock().unwrap().len(), 2);
    // A key over its limit for the day is not used at all.
    let list = r.app.brain_ask("ai_set", &json!({"id":"g","day_usd":0.0})).await.unwrap();
    assert_eq!(item(&list, "g")["day_usd"], json!(0.0));
    let e = r.app.claude.run("x", r.tmp.path(), &[], Mode::Judge, SOON, None, "").await.unwrap_err();
    assert!(e.to_string().contains("Kiểm lệnh"), "judging goes with the code, which this key may not do: {e}");
    let e = hub.think(&r.app.claude, Use::Read, "", "x", &schema(Mode::Judge), SOON).await.unwrap_err();
    assert!(e.to_string().contains("USD"), "{e}");
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn plain_http_goes_only_to_this_computer() {
    for ok in ["https://api.example.invalid/v1", "http://127.0.0.1:11434/v1", "http://localhost:1234/v1"] {
        assert!(address(ok).is_ok(), "{ok}");
    }
    for bad in ["http://api.example.invalid/v1", "http://localhost.example.invalid/v1", "http://127.0.0.1@example.invalid/v1", "http://192.168.1.5:11434/v1", "ftp://127.0.0.1/", "file:///C:/x", "not an address"] {
        assert!(address(bad).is_err(), "{bad}");
    }
    let r = rig("fix").await;
    let got = r.app.brain_ask("ai_add", &json!({"kind":"openai_like"})).await.unwrap();
    let id = got["items"].as_array().unwrap().iter().find(|c| c["kind"] == "openai_like").unwrap()["id"].as_str().unwrap().to_string();
    let no = r.app.brain_ask("ai_set", &json!({"id":id,"base":"http://api.example.invalid/v1"})).await.unwrap();
    assert!(no["no"].as_str().unwrap().contains("https"), "{no}");
    // A model on this computer needs no key, and costs nothing.
    let asked = service(&r.app, |_| (200, json!({"choices":[{"message":{"content":"{\"answer\":\"Hà Nội\"}"}}],"usage":{"prompt_tokens":50000,"completion_tokens":9000}})));
    let got = r.app.brain_ask("ai_set", &json!({"id":id,"base":"http://127.0.0.1:11434/v1/","model":"m-1"})).await.unwrap();
    assert_eq!((item(&got, &id)["state"].as_str(), item(&got, &id)["local"].as_bool()), (Some("ready"), Some(true)));
    assert_eq!(r.app.brain_ask("ai_test", &json!({"id":id})).await.unwrap()["answer"], "Hà Nội");
    let a = asked.lock().unwrap()[0].clone();
    assert_eq!((a.url.as_str(), a.auth), ("http://127.0.0.1:11434/v1/chat/completions", None));
    assert_eq!(item(&r.app.brain_ask("ai_list", &json!({})).await.unwrap(), &id)["used"]["day"]["usd"], json!(0.0));
}

#[tokio::test]
async fn a_gemini_key_alone_opens_the_assistant_and_reads_messages() {
    let r = rig("fix").await;
    put(&r.app.db(), State::None).unwrap();
    let hub = &r.app.claude.seen.brains;
    hub.set_list(vec![conn("g", Kind::GeminiKey, &[Use::Read, Use::Reply, Use::Suggest])]);
    const MISSING: &str = "Chưa thấy Claude Code trên máy";
    assert_eq!(r.app.ai_seen(Look::Out(MISSING)).await.unwrap()["state"], "none", "no key yet");
    with_key(&r, "g").await;
    assert_eq!(r.app.ai_seen(Look::Out(MISSING)).await.unwrap()["state"], "ready");
    assert_eq!(state(&r.app.db()), State::Ready);
    let mut answer = filled(&schema(Mode::Read));
    for (k, v) in [("kind", "fyi"), ("title", "Lan says hello"), ("summary", "hello"), ("priority", "thường")] {
        answer[k] = json!(v);
    }
    let text = answer.to_string();
    let asked = service(&r.app, move |_| (200, gemini(&text)));
    r.toast("[w] Lan", "hello there").await;
    assert!(r.modes().is_empty(), "Claude Code was not used");
    assert!(!asked.lock().unwrap().is_empty(), "Gemini read the message");
    // Claude Code taken off reading, with nobody else: closed again after two clear looks.
    hub.set_list(vec![conn("claude", Kind::ClaudeCli, &[Use::Code])]);
    r.app.ai_seen(Look::In).await.unwrap();
    assert_eq!(r.app.ai_seen(Look::In).await.unwrap()["state"], "lost");
}
