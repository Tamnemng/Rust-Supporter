//! The files of a task's conversation: safe names, the zip and XML readers, and fetching from a made-up Slack.
use crate::{
    files::{Bit, Scan, attr, block, folder, readable, safe_name, unescape, unique, words_of},
    slack::Creds,
    store::{OWNER, Task},
    tests::{Rig, rig, told_sessions},
};
use flate2::{Compression, write::DeflateEncoder};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, io::Write, sync::{Arc, Mutex}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener};

// ---- names ----

#[test]
fn names_stay_plain_names_in_one_folder() {
    for (from, want) in [
        ("../x", "x"),
        ("C:\\x", "x"),
        ("..\\..\\Windows\\win.ini", "win.ini"),
        ("con.docx", "_con.docx"),
        ("NUL", "_NUL"),
        ("Lpt1.tar.gz", "_Lpt1.tar.gz"),
        ("CON .txt", "_CON .txt"),
        ("a:b", "a_b"),
        ("a\u{7}b\nc.txt", "a_b_c.txt"),
        ("x<y>|z?*\".pdf", "x_y__z___.pdf"),
        ("báo cáo...", "báo cáo"),
        (" .x. ", "x"),
        ("...", "file"),
        ("", "file"),
        ("Báo cáo tháng 12 – Kho Hà Nội.xlsx", "Báo cáo tháng 12 – Kho Hà Nội.xlsx"),
    ] {
        assert_eq!(safe_name(from), want, "{from:?}");
    }
    let long = safe_name(&format!("{}.docx", "a".repeat(300)));
    assert!(long.chars().count() == 120 && long.ends_with("aaa.docx"), "{long}");
    let long = safe_name(&format!("{}.pptx", "ệ".repeat(300)));
    assert!(long.chars().count() == 120 && long.ends_with("ệ.pptx"), "{long}");
    // Cut where it ends in a dot or space: Windows would drop those.
    let cut = safe_name(&format!("{}. b.png", "a".repeat(114)));
    assert!(cut.chars().count() <= 120 && !cut.trim_end_matches(".png").ends_with(['.', ' ']), "{cut}");
}

#[test]
fn a_second_file_of_the_same_name_gets_a_number() {
    let taken: HashSet<String> = ["a.docx", "a-2.docx", "b"].map(String::from).into();
    assert_eq!(unique("a.docx", &taken), "a-3.docx");
    assert_eq!(unique("A.DOCX", &HashSet::from(["a.docx".to_string()])), "A-2.DOCX");
    assert_eq!(unique("b", &taken), "b-2");
    assert_eq!(unique("c.txt", &taken), "c.txt");
    let long = format!("{}.xlsx", "x".repeat(115));
    let again = unique(&long, &HashSet::from([long.to_lowercase()]));
    assert!(again.chars().count() <= 120 && again.ends_with("-2.xlsx"), "{again}");
}

// ---- zip and XML ----

/// A zip as Office writes it, stored or deflated. Times and checksums are left at 0: they are not read.
fn zip(parts: &[(&str, &str)], deflate: bool) -> Vec<u8> {
    let (mut out, mut central) = (vec![], vec![]);
    for (name, body) in parts {
        let raw = body.as_bytes();
        let data = if deflate {
            let mut e = DeflateEncoder::new(vec![], Compression::default());
            e.write_all(raw).unwrap();
            e.finish().unwrap()
        } else {
            raw.to_vec()
        };
        let (method, at) = (if deflate { 8u16 } else { 0 }, out.len() as u32);
        let sizes = |v: &mut Vec<u8>| {
            v.extend(0u32.to_le_bytes());
            v.extend((data.len() as u32).to_le_bytes());
            v.extend((raw.len() as u32).to_le_bytes());
            v.extend((name.len() as u16).to_le_bytes());
            v.extend(0u16.to_le_bytes());
        };
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0]);
        out.extend(method.to_le_bytes());
        out.extend([0; 4]);
        sizes(&mut out);
        out.extend(name.as_bytes());
        out.extend(&data);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0]);
        central.extend(method.to_le_bytes());
        central.extend([0; 4]);
        sizes(&mut central);
        // Comment, disk, inner and outer attributes.
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let (start, size, n) = (out.len() as u32, central.len() as u32, parts.len() as u16);
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    out
}

const DOC: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="w"><w:body>
<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t>Báo cáo</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve">tháng 12 &amp; Q4</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Tên</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Số</w:t></w:r></w:p></w:tc></w:tr>
<w:tr><w:tc><w:p><w:r><w:t>Kho &lt;2&gt;</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>&#49;&#x32;</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<!-- ghi chú > không phải chữ --><w:p><w:r><w:t><![CDATA[Hết & <hết>]]></w:t></w:r></w:p></w:body></w:document>"#;

fn docx(deflate: bool) -> Vec<u8> {
    zip(&[("[Content_Types].xml", "<Types/>"), ("word/document.xml", DOC)], deflate)
}

fn pptx(deflate: bool) -> Vec<u8> {
    let slide = |words: &str| format!("<p:sld xmlns:p=\"p\" xmlns:a=\"a\"><p:cSld><p:spTree><p:sp><p:txBody>{words}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>");
    let (one, two) = (slide("<a:p><a:r><a:t>Một</a:t></a:r></a:p>"), slide("<a:p><a:r><a:t>Hai</a:t></a:r></a:p><a:p><a:r><a:t>dòng hai</a:t></a:r></a:p>"));
    zip(&[
        ("ppt/presentation.xml", r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst><p:sldId id="257" r:id="rId3"/><p:sldId id="256" r:id="rId2"/></p:sldIdLst></p:presentation>"#),
        ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId2" Type="http://x/slide" Target="slides/slide1.xml"/><Relationship Id="rId3" Type="http://x/slide" Target="slides/slide2.xml"/><Relationship Id="rId9" Type="http://x/hyperlink" Target="https://x.vn" TargetMode="External"/></Relationships>"#),
        ("ppt/slides/slide1.xml", &one),
        ("ppt/slides/slide2.xml", &two),
        ("ppt/slides/_rels/slide2.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="http://x/notesSlide" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#),
        ("ppt/notesSlides/notesSlide1.xml", "<p:notes><a:p><a:r><a:t>Nói chậm</a:t></a:r></a:p></p:notes>"),
    ], deflate)
}

fn xlsx(deflate: bool) -> Vec<u8> {
    zip(&[
        ("xl/workbook.xml", r#"<workbook xmlns:r="r"><sheets><sheet name="Kho &amp; bãi" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="http://x/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://x/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#),
        ("xl/sharedStrings.xml", "<sst><si><t>Tên</t></si><si><r><t>Số </t></r><r><t>lượng</t></r><rPh><t>so</t></rPh></si></sst>"),
        ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Bút</t></is></c><c r="C2"><v>12</v></c></row><row r="3"/><row r="4"><c r="B4" t="s"><v>99</v></c></row></sheetData></worksheet>"#),
    ], deflate)
}

#[test]
fn office_files_give_their_words() {
    for deflate in [false, true] {
        assert_eq!(words_of("a.docx", &docx(deflate)).unwrap(), "Báo cáo\ttháng 12 & Q4\nTên | Số\nKho <2> | 12\nHết & <hết>\n");
        assert_eq!(words_of("B.PPTX", &pptx(deflate)).unwrap(), "--- Slide 1 ---\nHai\ndòng hai\nGhi chú:\nNói chậm\n--- Slide 2 ---\nMột\n");
        assert_eq!(words_of("c.xlsx", &xlsx(deflate)).unwrap(), "--- Sheet: Kho & bãi ---\nTên\tSố lượng\nBút\t\t12\n\n\n");
    }
    // Only these three, and only when they are what they say.
    assert!(words_of("a.pdf", &docx(true)).is_err() && words_of("a.docx", b"PK not a zip").is_err() && words_of("a.docx", &xlsx(true)).is_err());
}

#[test]
fn xml_pieces_and_entities() {
    let all: Vec<Bit> = Scan::new(r#"<?xml?><a x="1" y='&lt;2'>t&amp;<b/></a>"#).collect();
    assert_eq!(all, [Bit::Open("a", r#" x="1" y='&lt;2'"#), Bit::Text("t&amp;"), Bit::Alone("b", ""), Bit::Close("a")]);
    assert_eq!(attr(r#" x="1" y='&lt;2'"#, "y").as_deref(), Some("<2"));
    assert_eq!(attr(r#" xy="1""#, "y"), None);
    assert_eq!(unescape("&#7845;&#x1EA5;&bogus;&amp;&#xFFFFFFFF;&"), "ấấ&bogus;&&#xFFFFFFFF;&");
    let mut s = Scan::new("<a><b");
    assert!(s.by_ref().count() == 1 && s.bad);
}

/// Where the central directory of a zip made by `zip` begins.
fn central(z: &[u8]) -> usize {
    let end = z.len() - 22;
    u32::from_le_bytes(z[end + 16..end + 20].try_into().unwrap()) as usize
}

/// Where the directory has word/document.xml, the second entry of `docx`.
fn second(z: &[u8]) -> usize {
    central(z) + 46 + "[Content_Types].xml".len()
}

#[test]
fn a_zip_that_lies_or_is_cut_is_an_error() {
    let good = docx(false);
    // The directory says the entry is larger than the whole file.
    let mut lying = good.clone();
    let at = second(&lying) + 20;
    lying[at..at + 4].copy_from_slice(&0x7FFF_FFF0u32.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    // A name longer than what is left of the file, where the entry itself begins.
    let mut lying = good.clone();
    let local = u32::from_le_bytes(good[second(&good) + 42..][..4].try_into().unwrap()) as usize;
    lying[local + 26..local + 28].copy_from_slice(&0xFFFFu16.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    // An entry that begins past the end.
    let mut lying = good.clone();
    let at = second(&lying) + 42;
    lying[at..at + 4].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    // More entries than the directory holds, and an offset past the end.
    let mut lying = good.clone();
    let end = lying.len() - 22;
    lying[end + 10..end + 12].copy_from_slice(&900u16.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    let mut lying = good.clone();
    lying[end + 16..end + 20].copy_from_slice(&0x7FFF_0000u32.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    // Zip64 is not read.
    let mut lying = good.clone();
    lying[end + 10..end + 12].copy_from_slice(&0xFFFFu16.to_le_bytes());
    assert!(words_of("a.docx", &lying).is_err());
    for cut in [good.len() - 1, good.len() / 2, 21, 0] {
        assert!(words_of("a.docx", &good[..cut]).is_err(), "{cut}");
    }
    // Deflated data that stops halfway.
    let mut cut = docx(true);
    let at = second(&cut) + 20;
    let packed = u32::from_le_bytes(cut[at..at + 4].try_into().unwrap());
    cut[at..at + 4].copy_from_slice(&(packed / 2).to_le_bytes());
    assert!(words_of("a.docx", &cut).is_err());
}

/// xorshift: the same bytes on every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut d = Dice(0x9E37_79B9_7F4A_7C15);
    for _ in 0..3000 {
        let n = (d.next() % 600) as usize;
        let mut b: Vec<u8> = (0..n).map(|_| d.next() as u8).collect();
        // Now and then with the end of a zip, so that the directory is read too.
        if d.next().is_multiple_of(3) {
            b.extend(0x0605_4b50u32.to_le_bytes());
            b.extend((0..18).map(|_| (d.next() % 4) as u8));
        }
        for name in ["a.docx", "a.pptx", "a.xlsx"] {
            let _ = words_of(name, &b);
        }
    }
    for good in [docx(false), docx(true), pptx(false), pptx(true), xlsx(false), xlsx(true)] {
        for _ in 0..400 {
            let mut b = good.clone();
            for _ in 0..1 + d.next() % 4 {
                let i = (d.next() as usize) % b.len();
                b[i] = d.next() as u8;
            }
            for name in ["a.docx", "a.pptx", "a.xlsx"] {
                let _ = words_of(name, &b);
            }
        }
    }
    let marks = ["<", ">", "&", ";", "#", "x", "/", "\"", "'", "=", " ", "a", "ă", "é", "😀", "!", "-", "?", "[", "]", "CDATA", "t", "w:", "p"];
    for _ in 0..5000 {
        let s: String = (0..d.next() % 40).map(|_| marks[(d.next() as usize) % marks.len()]).collect();
        let _ = Scan::new(&s).count();
        let _ = unescape(&s);
        let _ = attr(&s, "a");
    }
}

// ---- fetching from a made-up Slack ----

const LINK: &str = "slack://channel?team=T1&id=C1&message=2.500000&thread_ts=1.500000";

struct Fake {
    base: String,
    /// Every address asked for, in order.
    asked: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn times(&self, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|p| *p == path).count()
    }
}

/// Slack with one thread: `messages` say what is in it, `files` what is at its addresses.
async fn fake(make: impl FnOnce(&str) -> (Value, HashMap<String, Vec<u8>>)) -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let (messages, files) = make(&base);
    let (messages, files, asked) = (Arc::new(messages), Arc::new(files), Arc::new(Mutex::new(vec![])));
    let f = Fake { base, asked: asked.clone() };
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = l.accept().await {
            let (messages, files, asked) = (messages.clone(), files.clone(), asked.clone());
            tokio::spawn(async move {
                let mut buf = vec![];
                let head = loop {
                    let mut b = [0; 8192];
                    let k = sock.read(&mut b).await.unwrap_or(0);
                    if k == 0 { return; }
                    buf.extend(&b[..k]);
                    let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&buf[..i]).to_string();
                    let len: usize = head.to_lowercase().lines().find_map(|x| x.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
                    if buf.len() >= i + 4 + len { break head; }
                };
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                asked.lock().unwrap().push(path.clone());
                let (status, kind, body) = match path.strip_prefix("/api/") {
                    Some("conversations.replies" | "conversations.history") => ("200 OK", "application/json", json!({"ok":true,"messages":*messages}).to_string().into_bytes()),
                    Some(_) => ("200 OK", "application/json", br#"{"ok":true}"#.to_vec()),
                    None => match files.get(&path) {
                        Some(b) => ("200 OK", "application/octet-stream", b.clone()),
                        None => ("404 Not Found", "text/plain", b"no".to_vec()),
                    },
                };
                let _ = sock.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = sock.write_all(&body).await;
            });
        }
    });
    f
}

/// Signed in to the made-up Slack, without its live line.
fn join(r: &Rig, f: &Fake) {
    *r.app.slack.creds.lock().unwrap() = Some(Creds { token: "xoxc-THU".into(), cookie: "xoxd-THU".into(), url: format!("{}/", f.base) });
    r.app.slack.state().on = true;
}

fn file(id: &str, name: &str, kind: &str, url: String) -> Value {
    json!({"id":id,"name":name,"mimetype":kind,"size":1000,"url_private":url})
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nkhong-phai-anh-that";

/// A thread with files of this matter, one of another, one on Drive, one elsewhere and one that Slack does not give.
fn thread(base: &str) -> (Value, HashMap<String, Vec<u8>>) {
    let messages = json!([
        {"ts":"1.500000","user":"UNY","text":"gửi file","files":[file("F1", "bao cao.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", format!("{base}/f/F1")), file("F2", "viec-khac.pdf", "application/pdf", format!("{base}/f/F2"))]},
        {"ts":"2.500000","user":"UNY","text":"thêm","files":[
            file("F3", "../x:y.png", "image/png", format!("{base}/f/F3")),
            {"id":"F4","name":"drive.gdoc","mimetype":"application/vnd.google-apps.document","is_external":true,"mode":"external","url_private":format!("{base}/f/F4")},
            file("F5", "xa.pdf", "application/pdf", "https://evil.example/f/F5".into()),
            file("F6", "hong.xlsx", "application/x", format!("{base}/f/MISSING")),
            {"id":"F7","name":"da-xoa.png","mode":"tombstone"},
        ]},
    ]);
    let files = HashMap::from([("/f/F1".to_string(), docx(true)), ("/f/F2".to_string(), b"%PDF".to_vec()), ("/f/F3".to_string(), PNG.to_vec()), ("/f/F4".to_string(), b"drive".to_vec())]);
    (messages, files)
}

const SAID: &str = "[A] Ny Le: gửi file [file: bao cao.docx]\n[A] Ny Le: thêm [ảnh: ../x:y.png] [file: drive.gdoc] [file: xa.pdf] [file: hong.xlsx] [ảnh: da-xoa.png]";

#[tokio::test]
async fn only_the_files_the_conversation_names_are_fetched_and_only_once() {
    let r = rig("session").await;
    let f = fake(thread).await;
    let t = Task { id: 7, channel: "du-an".into(), link: LINK.into(), context: SAID.into(), ..Default::default() };
    // Without Slack, and for the owner's own words, there is nothing to fetch.
    assert!(r.app.files_of(&t).await.unwrap().is_empty());
    join(&r, &f);
    assert!(r.app.files_of(&Task { channel: OWNER.into(), ..t.clone() }).await.unwrap().is_empty());
    assert!(r.app.files_of(&Task { link: String::new(), ..t.clone() }).await.unwrap().is_empty());
    assert!(f.asked.lock().unwrap().is_empty());

    let got = r.app.files_of(&t).await.unwrap();
    let seen: Vec<_> = got.iter().map(|g| (g.name.as_str(), g.path.is_some())).collect();
    assert_eq!(seen, [("../x:y.png", true), ("drive.gdoc", false), ("xa.pdf", false), ("hong.xlsx", false), ("bao cao.docx", true)]);
    let dir = folder(&r.app.data, 7);
    assert_eq!(got[0].path.as_deref(), Some(dir.join("x_y.png").as_path()));
    assert_eq!(std::fs::read(dir.join("x_y.png")).unwrap(), PNG);
    assert!(got[1].why.contains("ngoài Slack") && got[2].why.contains("không nằm trên Slack") && !got[3].why.is_empty(), "{got:?}");
    assert_eq!(got[4].text.as_deref(), Some(dir.join("bao cao.docx.txt").as_path()));
    assert!(std::fs::read_to_string(dir.join("bao cao.docx.txt")).unwrap().starts_with("Báo cáo\ttháng 12"));
    let mut there: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    there.sort();
    assert_eq!(there, ["bao cao.docx", "bao cao.docx.txt", "x_y.png"]);
    assert!(dir.with_file_name("files.json").is_file());
    // Other matters of the chat, Drive and other places are never asked for.
    assert_eq!((f.times("/f/F1"), f.times("/f/F3"), f.times("/f/F2"), f.times("/f/F4")), (1, 1, 0, 0));
    assert!(f.asked.lock().unwrap().iter().all(|p| !p.contains("F5") && !p.contains("F7")));
    assert_eq!(f.times("/api/conversations.replies"), 1);

    // Again: what is here stays, and only the one that failed is tried again.
    let again = r.app.files_of(&t).await.unwrap();
    assert_eq!(again.iter().map(|g| (&g.path, &g.text)).collect::<Vec<_>>(), got.iter().map(|g| (&g.path, &g.text)).collect::<Vec<_>>());
    assert_eq!((f.times("/f/F1"), f.times("/f/F3"), f.times("/f/MISSING")), (1, 1, 2));
    let (n, said): (i64, String) = r.app.db().0.query_row("SELECT count(*), max(detail) FROM log WHERE task=7 AND action='tải file từ Slack'", [], |x| Ok((x.get(0)?, x.get(1)?))).unwrap();
    assert!(n == 1 && said.contains("bao cao.docx") && !said.contains("http"), "{n} {said}");

    // What each kind of run is shown.
    let all = block(&got, None);
    assert!(all.contains(&dir.join("x_y.png").display().to_string()) && all.contains("(bản chữ: ") && all.contains("hong.xlsx: chưa tải được") && all.contains("không bao giờ chạy"), "{all}");
    let look = readable(&got);
    assert!(look.contains("bao cao.docx.txt") && look.contains("x_y.png") && !look.contains("hong.xlsx") && !look.contains("bao cao.docx (") , "{look}");
    let work = r.tmp.path().join("work-t7");
    let copied = crate::files::copy_into(&got, &work).unwrap();
    assert!(work.join("tu_slack/bao cao.docx.txt").is_file() && block(&copied, Some(work.as_path())).contains("- tu_slack\\x_y.png ("), "{}", block(&copied, Some(work.as_path())));
    assert!(crate::helpers::made(&work).is_empty());
}

#[tokio::test]
async fn the_session_is_told_where_the_files_are_and_what_is_missing() {
    let r = rig("session").await;
    let f = fake(thread).await;
    r.toast_at("du-an", "[A] Ny Le: gửi PR dùm MÃ-FILE-77 [file: bao cao.docx] [file: hong.xlsx]", LINK).await;
    join(&r, &f);
    r.phone("1", json!({"type":"text","task":1,"text":"nhờ claude tạo PR, LÀM LUÔN"})).await;
    let told = told_sessions("MÃ-FILE-77");
    let p = told.last().expect("phiên Claude chưa được giao");
    let dir = folder(&r.app.data, 1);
    assert!(p.contains("<file_kem_theo>") && p.contains(&dir.join("bao cao.docx").display().to_string()) && p.contains(&format!("(bản chữ: {})", dir.join("bao cao.docx.txt").display())), "{p}");
    assert!(p.contains("hong.xlsx: chưa tải được") && p.contains("KHÔNG BAO GIỜ nhờ ai gửi") && p.contains("can_hoi kèm lý do"), "{p}");
    // Only what this conversation names; and the session knows of them from now on.
    assert!(!p.contains("x_y.png") && f.times("/f/F3") == 0);
    let sid = r.app.db().meta("session:1").unwrap().unwrap();
    let filed = r.app.db().meta(&format!("filed:{sid}")).unwrap().unwrap_or_default();
    assert_eq!(filed.lines().collect::<Vec<_>>(), ["F6?", "F1"]);
}

/// Office files that programs really wrote: set OFFICE_DIR to a folder of them. Prints only how much was read.
#[test]
#[ignore = "reads the office files in OFFICE_DIR"]
fn real_office_files_give_their_words() {
    for e in std::fs::read_dir(std::env::var("OFFICE_DIR").unwrap()).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if e.path().is_file() && [".docx", ".pptx", ".xlsx"].iter().any(|x| name.to_lowercase().ends_with(x)) && !name.starts_with('~') {
            let got = crate::files::words_of(&name, &std::fs::read(e.path()).unwrap());
            println!("{} {}", &name[name.len() - 5..], got.map_or_else(|e| format!("KHÔNG ĐỌC ĐƯỢC: {e}"), |t| format!("{} chữ", t.chars().count())));
        }
    }
}
