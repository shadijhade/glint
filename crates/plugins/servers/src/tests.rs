//! Walks through made-up servers, as the script went them: each is gone again here, with what the servers and `ssh` answered
//! then. It has to ask them the same, and to show the same pages.

use crate::made::{Disk, some, target, window_behind_ssh, window_with};
use crate::plugin;
use glint_plugin::js;
use glint_plugin::test::walks::{self, bytes_of, difference};
use glint_plugin::test::{Asked, File, Page, Replied, Started, Talks, Window};
use glint_plugin::unpack::{MOST, Wrapped, crc32, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// When each file was changed of which the walks say nothing.
const CHANGED: u64 = 1_767_225_600_000;

/// What the plugin may do, as its `plugin.json` says it.
pub(crate) fn may() -> Json {
    json!([
        { "reach": "added" }, { "run": ["ssh"] }, { "read": "chosen" }, { "write": "picked" },
        { "read": ["%USERPROFILE%/.ssh/config"] },
    ])
}

/// What belongs to one time only, as something else: a moment, and a name that nobody can foresee.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    for (number, part) in text.split(".glint-").enumerate() {
        if let Some(rest) = part.get(8..).filter(|_| number > 0) {
            plain.push_str(".glint-#");
            plain.push_str(rest);
        } else {
            plain.push_str(part);
        }
    }
    for name in ["X-Amz-Date=", "X-Amz-Signature="] {
        if let Some((before, rest)) = plain.split_once(name) {
            let rest = rest
                .split_once('&')
                .map(|(_, rest)| format!("&{rest}"))
                .unwrap_or_default();
            plain = format!("{before}{name}#{rest}");
        }
    }
    let is_day =
        |part: &&str| part.len() == 8 && part.starts_with("20") && part.bytes().all(|digit| digit.is_ascii_digit());
    for apart in ["%2F", "/"] {
        let day = plain.split(apart).find(is_day).map(str::to_owned);
        if let Some(day) = day {
            plain = plain.replace(&format!("{apart}{day}{apart}"), &format!("{apart}#{apart}"));
        }
    }
    plain
}

/// A value with "id" in the place of each id that was made by chance.
fn unnamed(value: &Json) -> Json {
    let text = value.to_string();
    let (mut plain, mut rest) = (String::new(), text.as_str());
    while let Some(letter) = rest.chars().next() {
        let id = rest.get(..36).filter(|id| {
            let parts: Vec<usize> = id.split('-').map(str::len).collect();
            parts == [8, 4, 4, 4, 12] && id.bytes().all(|sign| sign == b'-' || sign.is_ascii_hexdigit())
        });
        let taken = if id.is_some() {
            "id"
        } else {
            rest.split_at(letter.len_utf8()).0
        };
        plain += taken;
        rest = rest.split_at(id.map_or_else(|| letter.len_utf8(), str::len)).1;
    }
    serde_json::from_str(&plain).expect("it is JSON still")
}

/// What is kept, in an order that doesn't hang on the ids.
fn listed(all: impl Iterator<Item = (String, Json)>) -> Json {
    let mut all: Vec<Json> = all.map(|one| unnamed(&json!(one))).collect();
    all.sort_by_key(ToString::to_string);
    json!(all)
}

/// A request, as it was written down.
fn described(asked: &Asked) -> String {
    const NAMES: [&str; 8] = [
        "content-type",
        "range",
        "if-none-match",
        "depth",
        "destination",
        "overwrite",
        "x-oc-mtime",
        "x-amz-copy-source",
    ];
    let header = |name: &str| {
        let header = asked.headers.iter().find(|(own, _)| own == name);
        header.map(|(_, value)| value.as_str())
    };
    let mut headers: Vec<String> = NAMES
        .iter()
        .filter_map(|name| Some(format!("{name}={}", header(name)?)))
        .collect();
    let length = asked.body.len();
    if length > 0 || matches!(asked.method.as_str(), "PUT" | "POST") {
        headers.push(format!("content-length={length}"));
    }
    let way = header("authorization")
        .and_then(|said| said.split(' ').next())
        .unwrap_or_default();
    let body = if length > 0 {
        format!("{:x} {length}", crc32(&asked.body))
    } else {
        String::new()
    };
    plain(&format!(
        "{} {} {} {way} {body}",
        asked.method,
        asked.url,
        headers.join(" ")
    ))
}

/// What was asked in a step and answered, and what was asked here that it wasn't.
#[derive(Default)]
struct Answers {
    net: Vec<Json>,
    sftp: Vec<Json>,
    calls: Vec<Json>,
    strange: Vec<String>,
}

impl Answers {
    fn of(step: &Json) -> Self {
        let list = |key: &str| step[key].as_array().cloned().unwrap_or_default();
        Self {
            net: list("net"),
            sftp: list("sftp"),
            calls: list("calls"),
            strange: Vec::new(),
        }
    }

    fn take(&mut self, of: fn(&mut Self) -> &mut Vec<Json>, asks: &Json, key: &str) -> Option<Json> {
        let all = of(self);
        let at = all.iter().position(|one| one[key] == *asks);
        let found = at.map(|at| all.remove(at));
        if found.is_none() {
            self.strange.push(format!("the script hasn't asked {asks}"));
        }
        found
    }

    fn wrong(&self) -> Option<String> {
        let left = self.net.iter().chain(&self.sftp).chain(&self.calls).next();
        let left = left.map(|left| {
            let asks = if left["asks"].is_null() {
                &left["args"]
            } else {
                &left["asks"]
            };
            let asks = asks.as_str().and_then(js::from_base64).map_or_else(
                || asks.to_string(),
                |packet| {
                    packet
                        .iter()
                        .map(|byte| char::from(*byte))
                        .collect::<String>()
                        .escape_debug()
                        .to_string()
                },
            );
            format!("nobody has asked {asks}")
        });
        self.strange.first().cloned().or(left)
    }
}

/// `ssh`, with what it said then and what a server answered behind it.
struct Ssh {
    answers: Rc<RefCell<Answers>>,
    call: Json,
    heard: Vec<u8>,
}

impl Ssh {
    fn packet(kind_and_rest: &[u8], id: &[u8]) -> Vec<u8> {
        let (kind, rest) = kind_and_rest.split_at(1);
        let length = u32::try_from(kind_and_rest.len() + id.len()).expect("a packet");
        [&length.to_be_bytes(), kind, id, rest].concat()
    }

    fn answer(&self, packet: &[u8]) -> Vec<u8> {
        let (head, rest) = packet.split_at(5);
        let (kind, id) = head.split_at(1);
        if kind == [1] {
            let extensions = self.call["version"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str);
            let mut version = vec![2, 0, 0, 0, 3];
            for text in extensions.flat_map(|name| [name, "1"]) {
                version.extend_from_slice(&u32::try_from(text.len()).expect("a name").to_be_bytes());
                version.extend_from_slice(text.as_bytes());
            }
            return Self::packet(&version, &[]);
        }
        let mut asks = [kind, rest].concat();
        let chance = asks
            .windows(7)
            .enumerate()
            .filter(|(_, part)| part == b".glint-")
            .map(|(at, _)| at + 7);
        for at in chance.collect::<Vec<_>>() {
            asks[at..at + 8].fill(b'#');
        }
        let found = self
            .answers
            .borrow_mut()
            .take(|all| &mut all.sftp, &json!(js::to_base64(&asks)), "asks");
        let says = found.and_then(|found| js::from_base64(found["says"].as_str()?));
        Self::packet(&says.unwrap_or_else(|| vec![101, 0, 0, 0, 4]), id)
    }
}

impl Talks for Ssh {
    fn hears(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.heard.extend_from_slice(bytes);
        let mut said = Vec::new();
        while let Some((length, rest)) = self.heard.split_first_chunk::<4>() {
            let length = u32::from_be_bytes(*length) as usize;
            let Some(packet) = rest.get(..length) else { break };
            said.extend(self.answer(packet));
            self.heard.drain(..4 + length);
        }
        vec![said]
    }

    fn ended(&self) -> Option<(Vec<u8>, i64)> {
        (self.call["talks"] != true).then(|| (bytes_of(&self.call["errors"]), self.call["code"].as_i64().unwrap_or(0)))
    }
}

struct Walk {
    window: Window,
    answers: Rc<RefCell<Answers>>,
    page: Option<Page>,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin(), &may(), about);
        let around = &window.around;
        for (path, file) in walk["files"].as_object().into_iter().flatten() {
            if file["isLink"] == true {
                let link = File::link_to_folder();
                around.files.borrow_mut().add(path.trim_end_matches('\\'), link);
                continue;
            }
            let bytes = match serde_json::from_value::<(usize, u64)>(file["some"].clone()) {
                Ok((length, state)) => some(length, state),
                Err(_) => bytes_of(&file["text"]),
            };
            let file = File::of_bytes(bytes).changed_at(file["modified"].as_u64().unwrap_or(CHANGED));
            around.files.borrow_mut().add(path, file);
        }
        let texts = |key: &str| -> Vec<Option<String>> { serde_json::from_value(walk[key].clone()).expect("texts") };
        around.picks.borrow_mut().extend(texts("picks"));
        let pairs = |key: &str| walk[key].as_object().cloned().unwrap_or_default();
        window.glint.store.borrow_mut().extend(pairs("stored"));
        let secrets = pairs("secrets").into_iter();
        around
            .secrets
            .borrow_mut()
            .extend(secrets.map(|(key, secret)| (key, secret.as_str().unwrap_or_default().to_owned())));
        let answers = Rc::<RefCell<Answers>>::default();
        {
            let mut others = around.others.borrow_mut();
            others.servers.extend(texts("servers").into_iter().flatten());
            others.is_turned_down = walk["agrees"] == false;
            let asked_for = Rc::clone(&answers);
            others.answer(move |asked| {
                let asks = json!(described(asked));
                let Some(answer) = asked_for.borrow_mut().take(|all| &mut all.net, &asks, "asks") else {
                    return Err("nobody has asked for it before".into());
                };
                if let Some(failed) = answer["failed"].as_str() {
                    return Err(failed.to_owned());
                }
                let headers: Vec<(String, String)> =
                    serde_json::from_value(answer["headers"].clone()).expect("headers");
                Ok(Replied {
                    status: answer["status"]
                        .as_u64()
                        .and_then(|status| u16::try_from(status).ok())
                        .unwrap_or(0),
                    headers,
                    body: bytes_of(&answer["body"]),
                })
            });
        }
        let asked_for = Rc::clone(&answers);
        around.programs.borrow_mut().add_live("ssh", move |started: &Started| {
            let call = asked_for
                .borrow_mut()
                .take(|all| &mut all.calls, &json!(started.args), "args");
            let mut ssh = Ssh {
                answers: Rc::clone(&asked_for),
                call: call.unwrap_or_default(),
                heard: Vec::new(),
            };
            if let Some(says) = ssh.call["says"].as_str().map(str::to_owned) {
                // It says that before it hears anything, and ends.
                ssh.call["errors"] = json!("");
                return Box::new(Chatty(says)) as Box<dyn Talks>;
            }
            Box::new(ssh) as Box<dyn Talks>
        });
        Self {
            window,
            answers,
            page: None,
        }
    }

    /// Does one step of the walk, and says where that isn't as it was.
    fn goes(&mut self, step: &Json) -> Option<String> {
        self.answers.replace(Answers::of(step));
        let (does, window) = (&step["does"], &self.window);
        let (page, call) = match does[0].as_str() {
            Some("place") => {
                let page = window.begin_place("servers");
                let number = page.number;
                (page, number)
            }
            Some("send") => {
                let paths: Vec<String> = serde_json::from_value(does[1].clone()).expect("paths");
                let page = window.begin("send", &paths.iter().map(|path| &**path).collect::<Vec<_>>());
                let number = page.number;
                (page, number)
            }
            _ => {
                let page = self.page.clone().expect("a page is open");
                let call = walks::goes(window, &page, does);
                (page, call)
            }
        };
        self.page = Some(page.clone());
        if step["waits"] == true {
            window.pass(700.0);
        }
        let mut step = step.clone();
        for (key, without) in [("failed", Json::Null), ("notices", json!([]))] {
            if step.get(key).is_none() {
                step[key] = without;
            }
        }
        let same = |key: &str, own: Json| step.get(key).and_then(|gold| difference(&own, gold, key));
        let around = &window.around;
        walks::compares(window, &page, call, &step)
            .or_else(|| self.answers.borrow().wrong())
            .or_else(|| {
                let stored = window.glint.store.borrow().clone();
                same("stored", listed(stored.into_iter()))
            })
            .or_else(|| {
                let secrets = around.secrets.borrow().clone().into_iter();
                same("secrets", listed(secrets.map(|(key, secret)| (key, json!(secret)))))
            })
            .or_else(|| same("servers", json!(around.others.borrow().servers)))
            .or_else(|| {
                same(
                    "copied",
                    around.copied.borrow().iter().map(|text| plain(text)).collect(),
                )
            })
            .or_else(|| {
                let is_file = |path: &String| path.rsplit('\\').next().is_some_and(|name| name.contains('.'));
                let mut own = around.files.borrow().paths();
                own.retain(is_file);
                own.sort();
                let mut gold: Vec<String> = serde_json::from_value(step.get("paths")?.clone()).expect("paths");
                gold.retain(is_file);
                difference(&json!(own), &json!(gold), "the files")
            })
    }
}

/// A server on which something writes a text where it should speak SFTP.
struct Chatty(String);

impl Talks for Chatty {
    fn hears(&mut self, _: &[u8]) -> Vec<Vec<u8>> {
        vec![std::mem::take(&mut self.0).into_bytes()]
    }

    fn ended(&self) -> Option<(Vec<u8>, i64)> {
        self.0.is_empty().then(|| (Vec::new(), 0))
    }
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let unpacked = unpack(WALKS, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 30, "{} walks", walks.len());
    let mut wrong = Vec::new();
    for walk in &walks {
        let mut begun = Walk::begin(walk);
        for (number, step) in walk["steps"].as_array().into_iter().flatten().enumerate() {
            if let Some(why) = begun.goes(step) {
                wrong.push(format!("{}, step {number} {}: {why}", walk["seed"], step["does"]));
                break;
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} walks are others now:\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}

/// What the store has noted of what lies on the server.
fn left(window: &Window) -> Json {
    window.kept("left on a")
}

#[test]
fn after_a_stop_half_of_a_file_is_removed_and_the_connection_goes_on() {
    let (disk, big) = (Rc::new(Disk::default()), some(5_000_000, 7));
    let window = window_behind_ssh(&disk, &[("C:\\big.bin", big.clone())]);
    let page = target(&window, &["C:\\big.bin"]);
    // As soon as the first block is there.
    window.glint.stops_at(1.0);
    let call = page.starts("Send here");
    assert_eq!(window.glint.answered.borrow()[&call], Err(Failure::Cancelled));
    assert_eq!(page.title(), "Not all is there yet");
    assert!(page.says("Files that are done: 0 of 1."), "{:?}", page.texts());
    // A moment later nothing is left of it, and nothing is noted any more.
    let half = disk
        .paths()
        .into_iter()
        .find(|path| path.contains(".glint-"))
        .expect("half of it");
    assert_eq!(left(&window), json!([half]));
    window.pass(500.0);
    assert_eq!((disk.paths(), left(&window)), (vec!["/home".into()], Json::Null));
    page.press("Try the rest again");
    assert_eq!(disk.files.borrow()["/home/big.bin"].as_deref(), Some(&*big));
    assert_eq!(page.notices(), ["1 file sent to “Mine”"]);
    assert_eq!(disk.visits.get(), 1);
}

#[test]
fn what_a_lost_connection_has_left_is_removed_before_the_next_file() {
    let (disk, big) = (Rc::new(Disk::default()), some(5_000_000, 9));
    let window = window_behind_ssh(&disk, &[("C:\\big.bin", big.clone())]);
    let page = target(&window, &["C:\\big.bin"]);
    disk.breaks_after.set(Some(20));
    assert_eq!(page.fails("Send here"), "The server has hung up");
    window.pass(1_000.0);
    // Nobody could remove it, but it is noted.
    let half = disk.paths().pop().expect("half of it");
    assert!(half.contains(".glint-") && left(&window) == json!([half]), "{half}");
    page.press("Try the rest again");
    assert_eq!(disk.paths(), ["/home", "/home/big.bin"]);
    assert_eq!(disk.files.borrow()["/home/big.bin"].as_deref(), Some(&*big));
    assert_eq!((disk.visits.get(), left(&window)), (2, Json::Null));
}

#[test]
fn a_server_hangs_up_when_the_page_is_closed() {
    let disk = Rc::new(Disk::default());
    let window = window_behind_ssh(&disk, &[]);
    let page = window.place("servers");
    page.list("table").open(0);
    assert!(page.says("There is nothing in it."));
    let running = || window.around.programs.borrow().running();
    assert_eq!(running(), 1);
    page.close();
    assert_eq!(running(), 0);
}

/// What is there of a file, by what of it was sent.
type Keeps = fn(&[u8]) -> Vec<u8>;

/// The files on a server, by their names.
type Files = Rc<RefCell<BTreeMap<String, Vec<u8>>>>;

/// A WebDAV server that `keeps` something of a file when the connection breaks off while that is sent.
fn dav(big: &[u8], keeps: Keeps) -> (Window, Page, Files) {
    let access = json!({ "kind": "webdav", "address": "https://example.com/f/", "user": "me" });
    let window = window_with(&access, "pw", &[("C:\\big.bin", big.to_vec())]);
    let files = Files::default();
    let (there, is_first) = (Rc::clone(&files), Cell::new(true));
    window.around.others.borrow_mut().answer(move |asked| {
        let mut there = there.borrow_mut();
        let name = asked.url.rsplit('/').next().unwrap_or_default().to_owned();
        let header = |name: &str| {
            asked
                .headers
                .iter()
                .find(|(own, _)| own == name)
                .map(|(_, value)| &**value)
        };
        let answer = |status, body: Vec<u8>| {
            let length = vec![("content-length".to_owned(), body.len().to_string())];
            Ok(Replied {
                status,
                headers: length,
                body,
            })
        };
        match asked.method.as_str() {
            "PROPFIND" if name.is_empty() => answer(207, b"<d:multistatus xmlns:d=\"DAV:\"/>".to_vec()),
            "PROPFIND" => answer(if there.contains_key(&name) { 207 } else { 404 }, Vec::new()),
            "PUT" if is_first.replace(false) => {
                there.insert(name, keeps(&asked.body));
                Err("The connection was lost".into())
            }
            "PUT" if header("if-none-match").is_some() && there.contains_key(&name) => answer(412, Vec::new()),
            "PUT" => {
                there.insert(name, asked.body.clone());
                answer(201, Vec::new())
            }
            "DELETE" => {
                there.remove(&name);
                answer(204, Vec::new())
            }
            _ => {
                let Some(whole) = there.get(&name) else {
                    return answer(404, Vec::new());
                };
                let range = header("range").and_then(|range| range.strip_prefix("bytes=")?.split_once('-'));
                let part = range.and_then(|(from, to)| {
                    let (from, to): (usize, usize) = (from.parse().ok()?, to.parse().ok()?);
                    whole.get(from..=to)
                });
                answer(if part.is_some() { 206 } else { 200 }, part.unwrap_or(whole).to_vec())
            }
        }
    });
    let page = target(&window, &["C:\\big.bin"]);
    (window, page, files)
}

#[test]
fn the_half_of_a_file_that_a_server_keeps_is_removed_when_it_is_the_persons_own() {
    for length in [3_000_000, 12_000_000] {
        let big = some(length, 3);
        let (window, page, files) = dav(&big, |sent| sent[..sent.len() * 3 / 4].to_vec());
        assert_eq!(page.fails("Send here"), "The connection was lost");
        assert_eq!(files.borrow()["big.bin"].len(), length * 3 / 4);
        window.pass(500.0);
        assert!(files.borrow().is_empty());
        page.press("Try the rest again");
        assert_eq!(files.borrow()["big.bin"], big);
    }
}

#[test]
fn what_somebody_else_has_put_there_meanwhile_stays() {
    let taken = "There is something with this name already";
    // Another file, one that is the same only at its beginning, and one whose end is another one.
    let others: [Keeps; 3] = [
        |_| b"theirs".to_vec(),
        |sent| [&sent[..sent.len() / 2], b"theirs"].concat(),
        |sent| [&sent[..sent.len() - 1], b"?"].concat(),
    ];
    for (theirs, length) in others.into_iter().zip([3_000_000, 3_000_000, 12_000_000]) {
        let big = some(length, 5);
        let (window, page, files) = dav(&big, theirs);
        page.fails("Send here");
        window.pass(500.0);
        page.press("Try the rest again");
        let blocks = page.blocks();
        let table = blocks
            .iter()
            .find(|block| block["table"].is_object())
            .expect("what failed");
        assert_eq!(table["table"]["rows"], json!([["big.bin", taken]]));
        assert_eq!(files.borrow()["big.bin"], theirs(&big));
    }
}

/// A service that speaks S3 and has nothing yet. It notes what it is asked for, and what is sent along.
fn s3(window: &Window) -> Rc<RefCell<Vec<(String, usize)>>> {
    let asked_for = Rc::<RefCell<Vec<(String, usize)>>>::default();
    let notes = Rc::clone(&asked_for);
    window.around.others.borrow_mut().answer(move |asked| {
        let query = asked.url.split_once('?').map_or("", |(_, query)| query);
        let body = match asked.method.as_str() {
            "GET" => "<ListBucketResult/>",
            "POST" if query == "uploads=" => "<Begun><UploadId>an upload</UploadId></Begun>",
            "POST" => "<Done/>",
            _ => "",
        };
        if asked.method != "GET" {
            notes
                .borrow_mut()
                .push((format!("{} {query}", asked.method), asked.body.len()));
        }
        Ok(Replied {
            status: 200,
            headers: vec![("ETag".into(), format!("\"{}\"", asked.body.len()))],
            body: body.into(),
        })
    });
    asked_for
}

#[test]
fn a_large_file_goes_to_s3_in_parts_which_are_thrown_away_after_a_stop() {
    const PART: usize = 8 << 20;
    let access = json!({ "kind": "s3", "address": "https://s3.example.com", "region": "", "bucket": "b", "isOneBucket": false,
        "keyId": "K" });
    let window = window_with(&access, "secret", &[("C:\\big.bin", some(2 * PART + 5, 3))]);
    let asked = s3(&window);
    let page = target(&window, &["C:\\big.bin"]);
    window.glint.stops_at(1.0);
    page.starts("Send here");
    assert_eq!(left(&window), json!(["[\"b/big.bin\",\"an upload\"]"]));
    window.pass(500.0);
    assert_eq!(asked.take().pop(), Some(("DELETE uploadId=an%20upload".into(), 0)));
    assert_eq!(left(&window), Json::Null);
    page.press("Try the rest again");
    let mut asked = asked.take();
    // Several are on their way at once, so any of them can be there first.
    asked.get_mut(1..4).expect("three parts").sort_unstable();
    let whole = "<CompleteMultipartUpload><Part><PartNumber>1</PartNumber><ETag>\"8388608\"</ETag></Part><Part><PartNumber>2\
                 </PartNumber><ETag>\"8388608\"</ETag></Part><Part><PartNumber>3</PartNumber><ETag>\"5\"</ETag></Part>\
                 </CompleteMultipartUpload>";
    let part = |number: usize, length| (format!("PUT partNumber={number}&uploadId=an%20upload"), length);
    let complete = ("POST uploadId=an%20upload".to_owned(), whole.len());
    assert_eq!(
        asked,
        [
            ("POST uploads=".to_owned(), 0),
            part(1, PART),
            part(2, PART),
            part(3, 5),
            complete
        ]
    );
    assert_eq!(page.notices(), ["1 file sent to “Mine”"]);
}

#[test]
fn a_service_that_never_comes_to_the_end_of_a_list_is_not_asked_for_ever() {
    let access = json!({ "kind": "s3", "address": "https://s3.example.com", "region": "", "bucket": "b", "isOneBucket": false,
        "keyId": "" });
    let window = window_with(&access, "", &[]);
    window.around.others.borrow_mut().answer(|_| {
        let list = "<ListBucketResult><NextContinuationToken>a</NextContinuationToken></ListBucketResult>";
        Ok(Replied {
            status: 200,
            body: list.into(),
            ..Replied::default()
        })
    });
    let page = window.place("servers");
    let call = page.list("table").opening(0);
    assert_eq!(page.failed(call), "The server's answer can't be read");
}

#[test]
fn a_picture_without_a_byte_looks_like_any_empty_file() {
    let disk = Rc::new(Disk::default());
    disk.files
        .borrow_mut()
        .insert("/home/empty.png".into(), Some(Vec::new()));
    let window = window_behind_ssh(&disk, &[]);
    let page = window.place("servers");
    page.list("table").open(0);
    page.list("table").open(0);
    assert_eq!(page.title(), "empty.png");
    assert!(page.texts().contains(&"```\n\n```".to_owned()), "{:?}", page.texts());
}
