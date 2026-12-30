//! The rest of what Slack's own window does, asked for by the page. Names and arguments of Slack's methods are the ones
//! slaq (https://github.com/DangerBlack/slaq, MIT) uses with the same kind of sign-in, else the ones Slack documents.
//! Everything here is for the owner's own session and runs only because the owner asked on the page.
use crate::{
    flow::App,
    sessions::{new_id, now},
    slack::{KEEP, Refused, Slack, later, person, quiet, text, unreached},
};
use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::StreamExt;
use serde_json::{Map, Value, json};
use std::{
    cmp::Ordering,
    sync::Arc,
    time::{Duration, Instant},
};

/// What Slack's ids of chats and of people start with.
const CHAT: &str = "CDG";
const USER: &str = "UW";
const TWICE: &str = "việc này vừa gửi rồi, bạn xem trong Slack";
const MAYBE: &str = "mất nối giữa chừng, Slack CÓ THỂ đã nhận rồi, bạn xem lại trước khi làm lần nữa";

fn is_id(x: &str, first: &str) -> bool {
    (2..=24).contains(&x.len()) && x.starts_with(|c: char| first.contains(c)) && x.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

fn id<'a>(v: &'a Value, k: &str, first: &str) -> Result<&'a str> {
    let x = text(v, k);
    if !is_id(x, first) {
        bail!("mã không hợp lệ");
    }
    Ok(x)
}

/// A message's time: "1700000000.000100".
fn stamp<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    let x = text(v, k);
    match x.split_once('.') {
        Some((a, b)) if (1..=12).contains(&a.len()) && b.len() == 6 && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit()) => Ok(x),
        _ => bail!("mốc thời gian của tin không hợp lệ"),
    }
}

/// A thread, or none.
fn in_thread<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    if text(v, k).is_empty() { Ok("") } else { stamp(v, k) }
}

fn words<'a>(v: &'a Value, k: &str, most: usize) -> Result<&'a str> {
    let x = text(v, k);
    if x.chars().count() > most {
        bail!("chữ dài quá, tối đa {most} ký tự");
    }
    Ok(x)
}

fn cursor(v: &Value) -> Result<&str> {
    let x = text(v, "cursor");
    if x.len() > 500 || !x.bytes().all(|b| b.is_ascii_alphanumeric() || b"=-_+/:%.".contains(&b)) {
        bail!("trang không hợp lệ");
    }
    Ok(x)
}

fn page(v: &Value, k: &str) -> Result<u64> {
    let n = v[k].as_u64().or_else(|| if text(v, k).is_empty() { Some(1) } else { text(v, k).parse().ok() });
    n.filter(|n| (1..=1000).contains(n)).context("trang không hợp lệ")
}

/// People by their ids, each once.
fn people(v: &Value, most: usize) -> Result<Vec<String>> {
    let all = v.as_array().context("thiếu danh sách người")?;
    if all.len() > most {
        bail!("tối đa {most} người một lần");
    }
    let mut out: Vec<String> = vec![];
    for u in all {
        let u = u.as_str().filter(|u| is_id(u, USER)).context("mã người không hợp lệ")?;
        if !out.iter().any(|x| x == u) {
            out.push(u.into());
        }
    }
    Ok(out)
}

/// A channel name the way Slack takes it.
fn channel_name(v: &Value) -> Result<String> {
    let name = text(v, "name").trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
    if name.is_empty() || name.chars().count() > 80 || !name.chars().all(|c| c.is_alphanumeric() || "-_".contains(c)) {
        bail!("tên kênh chỉ gồm chữ thường, số, - và _, tối đa 80 ký tự");
    }
    Ok(name)
}

/// Fine also when Slack says it was so already.
fn done(r: Result<Value>, fine: &[&str]) -> Result<()> {
    match r {
        Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| fine.contains(&r.0.as_str())) => Ok(()),
        r => r.map(drop),
    }
}

/// The time just before, so that a message at `ts` counts as unread.
fn earlier(ts: &str) -> String {
    let (a, b) = ts.split_once('.').unwrap_or((ts, "0"));
    let n = (a.parse::<u64>().unwrap_or(0) * 1_000_000 + b.parse::<u64>().unwrap_or(0)).saturating_sub(1);
    format!("{}.{:06}", n / 1_000_000, n % 1_000_000)
}

fn newer(a: &Value, b: &Value) -> Ordering {
    let (x, y) = (text(a, "at"), text(b, "at"));
    if later(x, y) { Ordering::Less } else if later(y, x) { Ordering::Greater } else { Ordering::Equal }
}

fn key(v: &Value) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

fn files(all: &Value) -> Vec<Value> {
    all.as_array().into_iter().flatten().filter(|f| text(f, "mode") != "tombstone").take(100).map(|f| {
        let chat = ["channels", "groups", "ims"].iter().find_map(|k| f[*k].as_array()?.first()?.as_str()).unwrap_or("");
        let thumb = ["thumb_360", "thumb_160", "thumb_80"].iter().map(|k| text(f, k)).find(|x| !x.is_empty()).unwrap_or("");
        let at = if f["timestamp"].is_null() { &f["created"] } else { &f["timestamp"] };
        json!({"id":text(f, "id"),"name":if text(f, "name").is_empty() { text(f, "title") } else { text(f, "name") },"kind":text(f, "mimetype"),"size":f["size"],
            "url":text(f, "url_private"),"thumb":thumb,"user":text(f, "user"),"ts":at,"chat":chat,"link":text(f, "permalink")})
    }).collect()
}

fn next(paging: &Value, page: u64) -> String {
    if paging["pages"].as_u64().is_some_and(|n| page < n) { (page + 1).to_string() } else { String::new() }
}

fn picture(got: Result<(String, Vec<u8>)>) -> String {
    got.map_or(String::new(), |(kind, data)| if kind.starts_with("image/") { format!("data:{kind};base64,{}", STANDARD.encode(data)) } else { String::new() })
}

impl Slack {
    /// A message by its time alone, also when it is a reply in a thread.
    async fn found(&self, chat: &str, ts: &str) -> Result<Value> {
        if let Ok(m) = self.message(chat, ts, "").await {
            return Ok(m);
        }
        let r = self.call("conversations.replies", &[("channel", chat), ("ts", ts), ("latest", ts), ("oldest", ts), ("inclusive", "true"), ("limit", "2")]).await?;
        r["messages"].as_array().into_iter().flatten().find(|m| m["ts"] == ts).cloned().context("tin này không còn trên Slack")
    }

    async fn link(&self, chat: &str, ts: &str) -> Result<String> {
        let r = self.call("chat.getPermalink", &[("channel", chat), ("message_ts", ts)]).await?;
        let url = text(&r, "permalink");
        if !url.starts_with("https://") {
            bail!("Slack không đưa đường dẫn của tin này");
        }
        Ok(url.into())
    }

    /// The workspace's user groups, kept a few minutes.
    async fn groups(&self) -> Result<Vec<(String, String, String)>> {
        let kept = self.state().groups.as_ref().filter(|x| x.0.elapsed() < KEEP).map(|x| x.1.clone());
        if let Some(x) = kept {
            return Ok(x);
        }
        let r = self.call("usergroups.list", &[("include_users", "false")]).await?;
        let all: Vec<(String, String, String)> = r["usergroups"].as_array().into_iter().flatten().filter(|g| g["date_delete"].as_i64().unwrap_or(0) == 0)
            .map(|g| (text(g, "id").to_string(), text(g, "handle").to_string(), text(g, "name").to_string()))
            .filter(|g| is_id(&g.0, "S") && !(g.1.is_empty() && g.2.is_empty())).take(2000).collect();
        self.state().groups = Some((Instant::now(), all.clone()));
        Ok(all)
    }
}

impl App {
    fn slack_one(&self, chat: &str, m: &Value) -> Value {
        let mut one = self.slack.state().slim(m);
        self.slack_sign(chat, m, &mut one);
        one
    }

    fn slack_changed(&self) {
        self.slack.tell(json!({"type":"chats"}));
        self.web.ring();
    }

    /// Something that sends is asked a second time after its answer got lost: it must not go twice.
    fn slack_once(&self, v: &Value) -> Result<()> {
        let id = text(v, "id");
        if !id.is_empty() {
            if id.len() < 16 || id.len() > 100 || !self.db().first_seen("slack-post", id)? {
                bail!(TWICE);
            }
            return Ok(());
        }
        let mut x = self.slack.state();
        x.once.retain(|_, t| t.elapsed() < Duration::from_secs(120));
        if x.once.insert(key(v), Instant::now()).is_some() {
            bail!(TWICE);
        }
        Ok(())
    }

    /// What to say when something that sends failed. When it surely did not reach Slack it may be tried again.
    fn slack_failed(&self, v: &Value, e: anyhow::Error) -> Value {
        if !(e.is::<Refused>() || unreached(&e)) {
            return json!({"no":MAYBE});
        }
        let id = text(v, "id");
        if id.is_empty() {
            self.slack.state().once.remove(&key(v));
        } else {
            let r = self.db().unsee("slack-post", id);
            if let Err(e) = r {
                crate::log::note(format!("Slack: {}", crate::log::brief(&e)));
            }
        }
        json!({"no":e.to_string()})
    }

    /// Without Slack's activity list: the owner's mentions, and new replies in the threads the owner follows.
    async fn slack_mentions(&self) -> Vec<Value> {
        let s = &self.slack;
        let me = s.state().me.clone();
        let q = format!("<@{me}>");
        let (what, most) = ([("query", q.as_str()), ("count", "30"), ("sort", "timestamp")], [("limit", "20")]);
        let (found, threads) = tokio::join!(s.call("search.messages", &what), s.call("subscriptions.thread.getView", &most));
        let (found, threads) = (found.unwrap_or_default(), threads.unwrap_or_default());
        let mut out = vec![];
        for m in found["messages"]["matches"].as_array().into_iter().flatten() {
            let (chat, ts) = (text(&m["channel"], "id"), text(m, "ts"));
            if chat.is_empty() || ts.is_empty() || m["user"] == me.as_str() {
                continue;
            }
            let (unread, who) = {
                let x = s.state();
                (x.chats.get(chat).is_some_and(|c| later(ts, &c.read)), x.author(m))
            };
            let mut one = self.slack_one(chat, m);
            if let Some(t) = text(m, "permalink").split_once("thread_ts=").map(|p| p.1.split('&').next().unwrap_or("")).filter(|t| !t.is_empty()) {
                one["thread"] = json!(t);
            }
            out.push(json!({"kind":"mention","chat":chat,"m":one,"at":ts,"unread":unread,"who":who,"emoji":""}));
        }
        for t in threads["threads"].as_array().into_iter().flatten() {
            let Some(m) = t["latest_replies"].as_array().and_then(|a| a.last()) else { continue };
            let chat = [text(&t["root_msg"], "channel"), text(m, "channel")].into_iter().find(|x| !x.is_empty()).unwrap_or("");
            if chat.is_empty() || m["user"] == me.as_str() {
                continue;
            }
            let who = s.state().author(m);
            let unread = t["unread_replies"].as_array().is_some_and(|a| !a.is_empty());
            out.push(json!({"kind":"reply","chat":chat,"m":self.slack_one(chat, m),"at":text(m, "ts"),"unread":unread,"who":who,"emoji":""}));
        }
        out
    }

    /// The questions of the page that came after the first ones.
    pub(crate) async fn slack_more(self: &Arc<Self>, what: &str, v: &Value) -> Result<Value> {
        let s = &self.slack;
        let ok = json!({"ok":true});
        Ok(match what {
            "presence" => {
                let ids = people(&v["users"], 60)?;
                let changed = {
                    let mut x = s.state();
                    let changed = x.subbed != ids;
                    x.subbed = ids.clone();
                    changed
                };
                // Slack follows only the last list it was given, and answers with a snapshot and then the changes.
                if changed && !ids.is_empty() {
                    s.put(json!({"type":"presence_sub","ids":ids}));
                }
                let old: Vec<String> = { let x = s.state(); ids.iter().filter(|u| x.dnd.get(*u).is_none_or(|d| d.1.elapsed() > KEEP)).cloned().collect() };
                if !old.is_empty() && let Ok(r) = s.call("dnd.teamInfo", &[("users", &old.join(","))]).await {
                    let at = now() as i64 / 1000;
                    let mut x = s.state();
                    for u in &old {
                        x.dnd.insert(u.clone(), (quiet(&r["users"][u.as_str()], at), Instant::now()));
                    }
                }
                let x = s.state();
                let items: Map<String, Value> = ids.iter().map(|u| {
                    let p = x.people.get(u);
                    (u.clone(), json!({"on":x.presence.get(u).copied().unwrap_or(false),"dnd":x.dnd.get(u).is_some_and(|d| d.0),"text":p.map_or("", |p| p.text.as_str()),"emoji":p.map_or("", |p| p.emoji.as_str())}))
                }).collect();
                json!({"items":items})
            }
            "typing" => {
                let (chat, thread) = (id(v, "chat", CHAT)?, in_thread(v, "thread")?);
                let at = format!("{chat}:{thread}");
                let go = {
                    let mut x = s.state();
                    x.typed.retain(|_, t| t.elapsed() < Duration::from_secs(60));
                    let go = x.typed.get(&at).is_none_or(|t| t.elapsed() >= Duration::from_secs(3));
                    if go {
                        x.typed.insert(at, Instant::now());
                    }
                    go
                };
                let mut m = json!({"type":"typing","channel":chat});
                if !thread.is_empty() {
                    m["thread_ts"] = json!(thread);
                }
                json!({"ok":go && s.put(m)})
            }
            "custom_emoji" => {
                let kept = s.state().emoji.as_ref().filter(|x| x.0.elapsed() < KEEP).map(|x| x.1.clone());
                let all = match kept {
                    Some(x) => x,
                    None => {
                        let r = s.call("emoji.list", &[]).await?;
                        let all: Map<String, Value> = r["emoji"].as_object().into_iter().flatten()
                            .filter(|(_, u)| u.as_str().is_some_and(|u| u.starts_with("https://") || u.starts_with("alias:"))).take(10_000).map(|(k, u)| (k.clone(), u.clone())).collect();
                        let all = Value::Object(all);
                        s.state().emoji = Some((Instant::now(), all.clone()));
                        all
                    }
                };
                json!({"items":all})
            }
            "groups" => {
                let all = s.groups().await?;
                json!({"items":all.iter().map(|g| json!({"id":g.0,"handle":g.1,"name":g.2})).collect::<Vec<_>>()})
            }
            "person" => {
                let user = id(v, "user", USER)?;
                let kept = s.state().profiles.get(user).filter(|x| x.0.elapsed() < KEEP).map(|x| x.1.clone());
                if let Some(x) = kept {
                    return Ok(x);
                }
                let r = s.call("users.info", &[("user", user)]).await?;
                let (u, p) = (&r["user"], &r["user"]["profile"]);
                let one = person(u);
                let url = ["image_192", "image_72", "image_48"].iter().map(|k| text(p, k)).find(|x| !x.is_empty()).unwrap_or("");
                let face = if url.is_empty() { String::new() } else { picture(s.file(url).await) };
                let x = json!({"name":one.name,"real":one.real,"title":text(p, "title"),"email":text(p, "email"),"phone":text(p, "phone"),"tz":text(u, "tz"),"text":one.text,"emoji":one.emoji,"face":face});
                {
                    let mut st = s.state();
                    if st.profiles.len() > 300 {
                        st.profiles.clear();
                    }
                    st.profiles.insert(user.into(), (Instant::now(), x.clone()));
                    st.people.insert(user.into(), one);
                }
                x
            }
            "members" => {
                let (chat, at) = (id(v, "chat", CHAT)?, cursor(v)?);
                let mut args = vec![("channel", chat), ("limit", "200")];
                if !at.is_empty() {
                    args.push(("cursor", at));
                }
                let r = s.call("conversations.members", &args).await?;
                json!({"items":r["members"].as_array().cloned().unwrap_or_default(),"next":text(&r["response_metadata"], "next_cursor")})
            }
            "info" => {
                let chat = id(v, "chat", CHAT)?;
                let r = s.call("conversations.info", &[("channel", chat), ("include_num_members", "true")]).await?;
                let c = &r["channel"];
                let members = c["num_members"].as_i64();
                let mut x = s.state();
                let (topic, purpose) = (x.readable(text(&c["topic"], "value")), x.readable(text(&c["purpose"], "value")));
                if let Some(k) = x.chats.get_mut(chat) {
                    (k.topic, k.purpose) = (topic.clone(), purpose.clone());
                    k.members = members.or(k.members);
                }
                json!({"topic":topic,"purpose":purpose,"creator":text(c, "creator"),"created":c["created"],"members":members,"private":c["is_private"] == true,"archived":c["is_archived"] == true})
            }
            "pins" => {
                let chat = id(v, "chat", CHAT)?;
                let r = s.call("pins.list", &[("channel", chat)]).await?;
                let all: Vec<Value> = r["items"].as_array().into_iter().flatten().filter(|i| i["message"].is_object()).take(100).map(|i| self.slack_one(chat, &i["message"])).collect();
                json!({"items":all})
            }
            "pin" => {
                let (chat, ts) = (id(v, "chat", CHAT)?, stamp(v, "ts")?);
                let how = if v["on"] == true { "pins.add" } else { "pins.remove" };
                done(s.call(how, &[("channel", chat), ("timestamp", ts)]).await, &["already_pinned", "no_pin"])?;
                ok
            }
            "saved" => {
                let r = s.call("saved.list", &[("count", "50")]).await?;
                let want: Vec<(String, String, bool, Option<i64>)> = r["saved_items"].as_array().into_iter().flatten()
                    .filter(|i| text(i, "item_type") == "message" && text(i, "state") != "archived" && is_id(text(i, "item_id"), CHAT)).take(50)
                    .map(|i| (text(i, "item_id").to_string(), text(i, "ts").to_string(), text(i, "state") == "completed", i["date_due"].as_i64().filter(|d| *d > 0))).collect();
                // Made first, because the compiler cannot follow a closure that borrows inside the stream.
                let each: Vec<_> = want.into_iter().map(|(chat, ts, done, due)| async move {
                    let m = s.found(&chat, &ts).await.ok()?;
                    Some(json!({"chat":chat,"m":self.slack_one(&chat, &m),"done":done,"due":due}))
                }).collect();
                let all: Vec<Value> = futures::stream::iter(each).buffered(4).collect::<Vec<_>>().await.into_iter().flatten().collect();
                json!({"items":all})
            }
            "save" => {
                let (chat, ts) = (id(v, "chat", CHAT)?, stamp(v, "ts")?);
                let how = if v["on"] == true { "saved.add" } else { "saved.delete" };
                done(s.call(how, &[("item_type", "message"), ("item_id", chat), ("ts", ts)]).await, &["already_saved", "not_saved", "item_not_found"])?;
                ok
            }
            "save_done" => {
                let (chat, ts) = (id(v, "chat", CHAT)?, stamp(v, "ts")?);
                s.call("saved.update", &[("item_type", "message"), ("item_id", chat), ("ts", ts), ("mark", if v["on"] == true { "completed" } else { "uncompleted" })]).await?;
                ok
            }
            "files" => {
                let chat = text(v, "chat");
                if !chat.is_empty() && !is_id(chat, CHAT) {
                    bail!("mã không hợp lệ");
                }
                let n = page(v, "cursor")?;
                let p = n.to_string();
                let mut args = vec![("count", "40"), ("page", p.as_str())];
                if !chat.is_empty() {
                    args.push(("channel", chat));
                }
                let r = s.call("files.list", &args).await?;
                let mut items = files(&r["files"]);
                items.sort_by_key(|f| std::cmp::Reverse(f["ts"].as_i64()));
                json!({"items":items,"next":next(&r["paging"], n)})
            }
            "find_files" => {
                let q = words(v, "text", 1000)?;
                if q.trim().is_empty() {
                    bail!("bạn gõ chữ cần tìm nhé");
                }
                let n = page(v, "page")?;
                let r = s.call("search.files", &[("query", q), ("count", "40"), ("page", &n.to_string()), ("sort", "timestamp")]).await?;
                json!({"items":files(&r["files"]["matches"]),"next":next(&r["files"]["paging"], n)})
            }
            "activity" => {
                let feed = s.call("activity.feed", &[("limit", "30"), ("types", "thread_v2,message_reaction,at_user,at_user_group,at_channel,at_everyone,keyword,bot_dm_bundle"), ("mode", "chrono_reads_and_unreads")]).await.ok();
                let mut items: Vec<Value> = match feed.as_ref().and_then(|r| r["items"].as_array()) {
                    Some(list) => {
                        let want: Vec<(&'static str, String, String, Value)> = list.iter().take(30).filter_map(|i| {
                            let (it, m) = (&i["item"], &i["item"]["message"]);
                            let (chat, ts) = (text(m, "channel"), text(m, "ts"));
                            let kind = match text(it, "type") {
                                "at_user" | "at_user_group" | "at_channel" | "at_everyone" | "keyword" => "mention",
                                "thread_v2" => "reply",
                                "message_reaction" => "react",
                                _ => "app",
                            };
                            (is_id(chat, CHAT) && !ts.is_empty()).then(|| (kind, chat.to_string(), ts.to_string(), i.clone()))
                        }).collect();
                        let each: Vec<_> = want.into_iter().map(|(kind, chat, ts, i)| async move {
                            let m = s.found(&chat, &ts).await.ok()?;
                            let r = &i["item"]["reaction"];
                            let who = {
                                let x = s.state();
                                if kind == "react" { x.called(text(r, "user")) } else { x.author(&m) }
                            };
                            let at = if text(&i, "feed_ts").is_empty() { ts.clone() } else { text(&i, "feed_ts").to_string() };
                            Some(json!({"kind":kind,"chat":chat,"m":self.slack_one(&chat, &m),"at":at,"unread":i["is_unread"] == true,"who":who,"emoji":text(r, "name")}))
                        }).collect();
                        futures::stream::iter(each).buffered(4).collect::<Vec<_>>().await.into_iter().flatten().collect()
                    }
                    None => self.slack_mentions().await,
                };
                items.sort_by(newer);
                json!({"items":items})
            }
            "link" => {
                let (chat, ts) = (id(v, "chat", CHAT)?, stamp(v, "ts")?);
                json!({"url":s.link(chat, ts).await?})
            }
            // Slack's own "share" is not open to other programs, so the link goes in a message, and Slack shows the
            // message under it.
            "forward" => {
                let (chat, ts, to) = (id(v, "chat", CHAT)?, stamp(v, "ts")?, id(v, "to", "CDGUW")?);
                let said = words(v, "text", 4000)?;
                let link = s.link(chat, ts).await?;
                let to = if is_id(to, USER) { s.open(to).await? } else { to.to_string() };
                let said = s.state().said(said, v["mention_all"] == true);
                let body = if said.trim().is_empty() { link } else { format!("{said}\n{link}") };
                self.slack_once(v)?;
                let mark = new_id();
                self.db().sign(&mark, "me")?;
                match s.post(&to, "", &body, &mark, false).await {
                    Ok(ts) => json!({"ok":true,"chat":to,"ts":ts}),
                    Err(e) => self.slack_failed(v, e),
                }
            }
            "command" => {
                let (chat, thread) = (id(v, "chat", CHAT)?, in_thread(v, "thread")?);
                let all = words(v, "text", 4000)?.trim();
                let (name, rest) = all.split_once(char::is_whitespace).unwrap_or((all, ""));
                let name = name.to_lowercase();
                if !(2..=40).contains(&name.len()) || !name.starts_with('/') || !name[1..].bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
                    bail!("lệnh Slack bắt đầu bằng dấu /, ví dụ /remind");
                }
                let rest = s.state().said(rest.trim(), v["mention_all"] == true);
                self.slack_once(v)?;
                let mut args = vec![("command", name.as_str()), ("text", rest.as_str()), ("channel", chat)];
                if !thread.is_empty() {
                    args.push(("thread_ts", thread));
                }
                match s.call("chat.command", &args).await {
                    Ok(r) => {
                        let said = s.state().readable(text(&r, "response"));
                        json!({"ok":true,"said":said})
                    }
                    Err(e) => self.slack_failed(v, e),
                }
            }
            "star" => {
                let (chat, on) = (id(v, "chat", CHAT)?, v["on"] == true);
                done(s.call(if on { "stars.add" } else { "stars.remove" }, &[("channel", chat)]).await, &["already_starred", "not_starred"])?;
                s.state().star(chat, on);
                self.slack_changed();
                ok
            }
            "mute" => {
                let (chat, on) = (id(v, "chat", CHAT)?, v["on"] == true);
                let word = if on { "true" } else { "false" };
                let prefs = json!([{"name":"muted","value":word,"sync":false}]).to_string();
                // As Slack's own page asks now, then as it did before. Slack may say yes to a form it does not read, so
                // what counts is what it says afterwards.
                let new = [("global", "false"), ("channel_ids", chat), ("prefs", prefs.as_str()), ("sync", "true"), ("_x_reason", "prefs-store/setMultiChannelNotificationOverride")];
                let old = [("name", "muted"), ("value", word), ("channel_id", chat), ("global", "false"), ("sync", "false")];
                let mut done = false;
                for form in [&new, &old] {
                    match s.call("users.prefs.setNotifications", form).await {
                        Ok(_) => {}
                        Err(e) if e.is::<crate::slack::Refused>() => continue,
                        Err(e) => return Err(e),
                    }
                    let now = crate::slack::muted(&s.call("users.prefs.get", &[]).await?["prefs"]);
                    done = now.contains(chat) == on;
                    s.state().muted = now;
                    if done {
                        break;
                    }
                }
                if !done {
                    self.slack_changed();
                    bail!("Slack chưa nhận việc {} thông báo của chat này", if on { "tắt" } else { "bật lại" });
                }
                self.slack_changed();
                ok
            }
            "unread" => {
                let (chat, ts) = (id(v, "chat", CHAT)?, stamp(v, "ts")?);
                let before = earlier(ts);
                s.call("conversations.mark", &[("channel", chat), ("ts", &before)]).await?;
                if let Some(c) = s.state().chats.get_mut(chat) {
                    (c.read, c.unread) = (before.clone(), true);
                }
                s.tell(json!({"type":"read","chat":chat,"ts":before}));
                self.web.ring();
                ok
            }
            "thread_read" => {
                let (chat, root, last) = (id(v, "chat", CHAT)?, stamp(v, "ts")?, stamp(v, "last")?);
                s.call("subscriptions.thread.mark", &[("channel", chat), ("thread_ts", root), ("ts", last), ("read", "1")]).await?;
                s.state().threads_at = None;
                ok
            }
            "create" => {
                let name = channel_name(v)?;
                let r = s.call("conversations.create", &[("name", &name), ("is_private", if v["private"] == true { "true" } else { "false" })]).await?;
                let chat = text(&r["channel"], "id").to_string();
                if !is_id(&chat, CHAT) {
                    bail!("Slack chưa tạo được kênh");
                }
                s.learn(&chat).await;
                self.slack_changed();
                json!({"chat":chat})
            }
            "invite" => {
                let (chat, all) = (id(v, "chat", CHAT)?, people(&v["users"], 100)?);
                if all.is_empty() {
                    bail!("bạn chọn ít nhất một người");
                }
                done(s.call("conversations.invite", &[("channel", chat), ("users", &all.join(","))]).await, &["already_in_channel"])?;
                ok
            }
            "join" => {
                let chat = id(v, "chat", CHAT)?;
                s.call("conversations.join", &[("channel", chat)]).await?;
                s.learn(chat).await;
                self.slack_changed();
                ok
            }
            "leave_chat" | "archive" => {
                let chat = id(v, "chat", CHAT)?;
                let how = if what == "archive" { "conversations.archive" } else { "conversations.leave" };
                done(s.call(how, &[("channel", chat)]).await, &["already_archived", "not_in_channel"])?;
                s.state().chats.remove(chat);
                self.slack_changed();
                ok
            }
            "topic" => {
                let chat = id(v, "chat", CHAT)?;
                let said = s.state().said(words(v, "text", 250)?, false);
                s.call("conversations.setTopic", &[("channel", chat), ("topic", &said)]).await?;
                {
                    let mut x = s.state();
                    let topic = x.readable(&said);
                    if let Some(c) = x.chats.get_mut(chat) {
                        c.topic = topic;
                    }
                }
                self.slack_changed();
                ok
            }
            "rename" => {
                let (chat, name) = (id(v, "chat", CHAT)?, channel_name(v)?);
                let r = s.call("conversations.rename", &[("channel", chat), ("name", &name)]).await?;
                let got = match text(&r["channel"], "name") {
                    "" => name,
                    x => x.to_string(),
                };
                if let Some(c) = s.state().chats.get_mut(chat) {
                    c.name = got;
                }
                self.slack_changed();
                ok
            }
            "group" => {
                let all = people(&v["users"], 8)?;
                if all.is_empty() {
                    bail!("bạn chọn ít nhất một người");
                }
                let r = s.call("conversations.open", &[("users", &all.join(","))]).await?;
                let chat = text(&r["channel"], "id").to_string();
                if !is_id(&chat, CHAT) {
                    bail!("Slack chưa mở được nhóm này");
                }
                s.learn(&chat).await;
                self.slack_changed();
                json!({"chat":chat})
            }
            "browse" => {
                let q = words(v, "q", 80)?.trim().trim_start_matches('#').to_lowercase();
                let mut at = cursor(v)?.to_string();
                let mut items = vec![];
                // A few pages, so that a word finds something in a large workspace.
                for _ in 0..5 {
                    let r = {
                        let mut args = vec![("types", "public_channel"), ("exclude_archived", "true"), ("limit", "200")];
                        if !at.is_empty() {
                            args.push(("cursor", at.as_str()));
                        }
                        s.call("conversations.list", &args).await?
                    };
                    {
                        let x = s.state();
                        for c in r["channels"].as_array().into_iter().flatten() {
                            let topic = x.readable(text(&c["topic"], "value"));
                            if !q.is_empty() && !text(c, "name").contains(&q) && !topic.to_lowercase().contains(&q) && !text(&c["purpose"], "value").to_lowercase().contains(&q) {
                                continue;
                            }
                            items.push(json!({"id":text(c, "id"),"name":text(c, "name"),"topic":topic,"members":c["num_members"],"in":c["is_member"] == true || x.chats.contains_key(text(c, "id"))}));
                        }
                    }
                    at = text(&r["response_metadata"], "next_cursor").to_string();
                    if at.is_empty() || q.is_empty() || items.len() >= 30 {
                        break;
                    }
                }
                json!({"items":items,"next":at})
            }
            "status" => {
                let said = words(v, "text", 100)?.trim();
                let e = text(v, "emoji").trim().trim_matches(':');
                if e.len() > 100 || !e.chars().all(|c| c.is_alphanumeric() || "_+-':".contains(c)) {
                    bail!("biểu tượng không hợp lệ");
                }
                let emoji = if e.is_empty() { String::new() } else { format!(":{e}:") };
                let until = v["until"].as_i64().unwrap_or(0);
                if until < 0 {
                    bail!("giờ hết hạn không hợp lệ");
                }
                let p = json!({"status_text":said,"status_emoji":emoji,"status_expiration":until}).to_string();
                s.call("users.profile.set", &[("profile", &p)]).await?;
                {
                    let mut x = s.state();
                    let me = x.me.clone();
                    if let Some(p) = x.people.get_mut(&me) {
                        (p.text, p.emoji) = (said.to_string(), emoji);
                    }
                }
                self.slack_changed();
                ok
            }
            "away" => {
                let on = v["on"] == true;
                s.call("users.setPresence", &[("presence", if on { "away" } else { "auto" })]).await?;
                s.state().away = on;
                self.slack_changed();
                ok
            }
            "dnd" => {
                let n = v["minutes"].as_u64().or_else(|| text(v, "minutes").parse().ok()).filter(|n| *n <= 7 * 1440).context("số phút không hợp lệ")?;
                if n == 0 {
                    done(s.call("dnd.endSnooze", &[]).await, &["snooze_not_active"])?;
                } else {
                    s.call("dnd.setSnooze", &[("num_minutes", &n.to_string())]).await?;
                }
                {
                    let mut x = s.state();
                    (x.snoozed, x.snoozed_until) = (n > 0, if n > 0 { crate::sessions::now() as i64 / 1000 + n as i64 * 60 } else { 0 });
                }
                self.slack_changed();
                ok
            }
            "schedule" => {
                let (chat, thread) = (id(v, "chat", CHAT)?, in_thread(v, "thread")?);
                let said = words(v, "text", 40_000)?;
                if said.trim().is_empty() {
                    bail!("tin không có chữ nào");
                }
                let mut at = v["at"].as_i64().or_else(|| text(v, "at").parse().ok()).context("thiếu giờ gửi")?;
                // Seconds, as Slack has them; milliseconds from a page are taken too.
                if at > 100_000_000_000 {
                    at /= 1000;
                }
                let now = now() as i64 / 1000;
                if at < now + 10 {
                    bail!("giờ hẹn đã qua rồi");
                }
                if at > now + 120 * 86_400 {
                    bail!("giờ hẹn xa quá, tối đa 120 ngày");
                }
                let said = s.state().said(said, v["mention_all"] == true);
                let at = at.to_string();
                let mut args = vec![("channel", chat), ("text", said.as_str()), ("post_at", at.as_str())];
                if !thread.is_empty() {
                    args.push(("thread_ts", thread));
                }
                self.slack_once(v)?;
                match s.call("chat.scheduleMessage", &args).await {
                    Ok(r) => json!({"id":text(&r, "scheduled_message_id")}),
                    Err(e) => self.slack_failed(v, e),
                }
            }
            "scheduled" => {
                let r = s.call("chat.scheduledMessages.list", &[("limit", "100")]).await?;
                let x = s.state();
                let all: Vec<Value> = r["scheduled_messages"].as_array().into_iter().flatten()
                    .map(|m| json!({"id":text(m, "id"),"chat":text(m, "channel_id"),"text":x.readable(text(m, "text")),"at":m["post_at"]})).collect();
                json!({"items":all})
            }
            "unschedule" => {
                let (chat, id) = (id(v, "chat", CHAT)?, id(v, "id", "Q")?);
                s.call("chat.deleteScheduledMessage", &[("channel", chat), ("scheduled_message_id", id)]).await?;
                ok
            }
            _ => bail!("không có lệnh này"),
        })
    }
}
