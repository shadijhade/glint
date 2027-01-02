//! Walks through repositories, as the script made them with a real Git: each is made again here, with the answers that Git
//! gave then. It has to show the same pages, and to ask Git for the same.

use crate::made::{Made, ended, may, without_settings};
use crate::plugin;
use glint_plugin::format::{self, Clock};
use glint_plugin::js;
use glint_plugin::serve::Times;
use glint_plugin::test::{At, File, Glint, Page, Played, Started, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// When each file was changed last.
const CHANGED: u64 = 1_760_000_000_000;

/// What every Git finds in its environment. It isn't written down with each.
const PLAIN: [(&str, &str); 5] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("SSH_ASKPASS_REQUIRE", "force"),
    ("GIT_EDITOR", ":"),
    ("GIT_SEQUENCE_EDITOR", ":"),
    ("GIT_OPTIONAL_LOCKS", "0"),
];

/// What the script has asked Git in a step and nobody has asked here yet, and what was asked here that it hasn't.
#[derive(Default)]
struct Calls {
    left: Vec<Json>,
    strange: Vec<String>,
}

/// A text, or bytes in base64.
fn bytes_of(written: &Json) -> Vec<u8> {
    match written["base64"].as_str() {
        Some(packed) => js::from_base64(packed).expect("bytes in base64"),
        None => written.as_str().unwrap_or_default().as_bytes().to_vec(),
    }
}

fn answer_to(calls: &mut Calls, started: &Started) -> Played {
    let mut env = started.env.clone();
    for (key, value) in PLAIN {
        assert_eq!(env.remove(key).as_deref(), Some(value), "{key} for {:?}", started.args);
    }
    let input = (!started.input.is_empty()).then(|| String::from_utf8_lossy(&started.input));
    let asked = json!({ "folder": started.folder, "args": started.args, "env": env, "input": input });
    let is_asked = |call: &Json| {
        let has_input = call["input"].as_str().unwrap_or_default() == asked["input"].as_str().unwrap_or_default();
        has_input && ["folder", "args", "env"].iter().all(|key| call[key] == asked[key])
    };
    let Some(at) = calls.left.iter().position(is_asked) else {
        calls.strange.push(asked.to_string());
        return Played {
            code: 1,
            ..Played::default()
        };
    };
    let call = calls.left.remove(at);
    Played {
        out: vec![bytes_of(&call["out"])],
        errors: bytes_of(&call["errors"]),
        code: call["code"].as_i64().unwrap_or(0),
    }
}

/// What a page is, with numbers in the place of the names that only the plugin knows.
fn tidied(value: &Json, names: &mut BTreeMap<String, usize>) -> Json {
    const NAMED: [&str; 7] = ["press", "change", "changed", "drag", "pan", "zoom", "order"];
    match value {
        Json::Array(list) => list.iter().map(|one| tidied(one, names)).collect(),
        Json::Object(pairs) => {
            let mut keys: Vec<&String> = pairs.keys().collect();
            keys.sort();
            let kept = keys.into_iter().filter(|key| {
                let value = &pairs[*key];
                !(*key == "off" && *value == json!(false) || *key == "without" && *value == json!([]))
            });
            let mut tidy = Map::new();
            for key in kept {
                let one = match &pairs[key] {
                    Json::String(name) if NAMED.contains(&&**key) => {
                        let next = names.len();
                        json!(format!("#{}", names.entry(name.clone()).or_insert(next)))
                    }
                    other => tidied(other, names),
                };
                tidy.insert(key.clone(), one);
            }
            Json::Object(tidy)
        }
        other => other.clone(),
    }
}

/// The page of a walk. A moment stands in it as a number in brackets, which the PC on which this runs writes in its own way.
fn dated(value: &Json) -> Json {
    match value {
        Json::String(text) if text.contains('⟨') => {
            let parts = text.split('⟨').map(|part| match part.split_once('⟩') {
                Some((when, rest)) => format!("{}{rest}", format::date(js::number(when), Clock::Minutes)),
                None => part.to_owned(),
            });
            Json::String(parts.collect())
        }
        Json::Array(list) => list.iter().map(dated).collect(),
        Json::Object(pairs) => pairs.iter().map(|(key, one)| (key.clone(), dated(one))).collect(),
        other => other.clone(),
    }
}

/// Where two values differ, and how.
fn difference(own: &Json, gold: &Json, at: &str) -> Option<String> {
    match (own, gold) {
        (Json::Array(one), Json::Array(other)) if one.len() == other.len() => {
            let mut pairs = one.iter().zip(other).enumerate();
            pairs.find_map(|(number, (one, other))| difference(one, other, &format!("{at}[{number}]")))
        }
        (Json::Object(one), Json::Object(other)) if one.keys().eq(other.keys()) => {
            let mut pairs = one.iter().zip(other.values());
            pairs.find_map(|((key, one), other)| difference(one, other, &format!("{at}.{key}")))
        }
        (one, other) => (one != other).then(|| format!("{at}: {one}\nand the script had {other}")),
    }
}

/// An agent that does what the one did that the script had.
async fn works(at: At, used: Rc<RefCell<Vec<Json>>>) -> Result<String, String> {
    loop {
        let next = {
            let mut used = used.borrow_mut();
            if used.is_empty() { None } else { Some(used.remove(0)) }
        };
        let Some(next) = next else { return Ok(String::new()) };
        let tool = next[0].as_str().unwrap_or_default();
        if tool == "end" {
            return Ok(next[1].as_str().unwrap_or_default().to_owned());
        }
        let (said, gold) = (at.call(tool, next[1].clone()).await, &next[2]);
        let is_same = match &said {
            Ok(text) => gold == text,
            Err(why) => gold["failed"] == *why,
        };
        assert!(is_same, "{tool} {} says {said:?}\nand the script {gold}", next[1]);
    }
}

struct Walk {
    window: Window,
    calls: Rc<RefCell<Calls>>,
    used: Rc<RefCell<Vec<Json>>>,
    page: Option<Page>,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": language == "ar" });
        let window = Window::open(plugin(), &may(), about);
        let (calls, used) = (Rc::<RefCell<Calls>>::default(), Rc::<RefCell<Vec<Json>>>::default());
        let asked = Rc::clone(&calls);
        window
            .around
            .programs
            .borrow_mut()
            .add("git", move |started, _| answer_to(&mut asked.borrow_mut(), started));
        for (id, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
            if id == "claude" || walk["agents"] == 2 {
                let used = Rc::clone(&used);
                window
                    .glint
                    .agents
                    .add(id, name, move |_, at| works(at, Rc::clone(&used)));
            }
        }
        let begun = Self {
            window,
            calls,
            used,
            page: None,
        };
        begun.changes(&json!({ "D:\\Site\\.git\\": null }));
        begun.changes(&walk["files"]);
        begun
    }

    /// What somebody has done with the files meanwhile, Git among them.
    fn changes(&self, files: &Json) {
        let mut all = self.window.around.files.borrow_mut();
        for (path, file) in files.as_object().into_iter().flatten() {
            match file {
                Json::Bool(_) => all.remove(path),
                Json::Null => all.add(path.trim_end_matches('\\'), File::folder()),
                file => all.add(path, File::of_bytes(bytes_of(file)).changed_at(CHANGED)),
            }
        }
    }

    /// Does one step of the walk, and says where that isn't as it was.
    fn goes(&mut self, step: &Json) -> Option<String> {
        self.changes(&step["files"]);
        self.calls.borrow_mut().left = step["calls"].as_array().cloned().unwrap_or_default();
        self.used.replace(step["used"].as_array().cloned().unwrap_or_default());
        let does = &step["does"];
        let text = |at: usize| does[at].as_str().unwrap_or_default();
        let rows = |at: usize| -> Vec<usize> { serde_json::from_value(does[at].clone()).unwrap_or_default() };
        let row = |at: usize| usize::try_from(does[at].as_u64().unwrap_or(0)).unwrap_or(0);
        let wrong = match text(0) {
            "elsewhere" => return None,
            "marks" => {
                let marks = self.window.marks("marks", text(1)).expect("marks");
                difference(&Json::Object(marks), &step["comes"], "marks")
            }
            "columns" => {
                let values = self.window.columns(&["lastCommit", "changedBy"], &[text(1)]);
                difference(&json!(values[0]), &step["comes"], "columns")
            }
            "run" => {
                let paths: Vec<String> = serde_json::from_value(does[2].clone()).expect("paths");
                let paths: Vec<&str> = paths.iter().map(|path| &**path).collect();
                let page = self.window.begin(text(1), &paths);
                let call = page.number;
                self.page = Some(page);
                self.compares(call, step)
            }
            what => {
                let page = self.page.clone().expect("a page is open");
                // The first table with which the person can do this.
                let id = |can: &str| {
                    let blocks = page.blocks();
                    let table = blocks.iter().find(|block| !block["table"][can].is_null());
                    let id = table.and_then(|block| block["id"].as_str());
                    id.unwrap_or_default().to_owned()
                };
                let call = match what {
                    "press" => page.starts(text(1)),
                    "fill" => page.fills(text(1), does[2].clone()),
                    "open" => page.list(&id("open")).opening(row(1)),
                    "choose" => page.list(&id("menu")).choosing(text(1), row(2)),
                    "tick" | "untick" => {
                        let id = id("pick");
                        let is_one = page.blocks().iter().any(|block| block["table"]["pick"] == "one");
                        let (rows, ticked) = (rows(1), page.list(&id).ticked());
                        let mut numbers: Vec<usize> = match (what, is_one) {
                            ("tick", true) => rows.last().copied().into_iter().collect(),
                            ("tick", false) => [rows, ticked].concat(),
                            _ => ticked.into_iter().filter(|number| !rows.contains(number)).collect(),
                        };
                        numbers.sort_unstable();
                        numbers.dedup();
                        self.window.glint.tick(page.number, &id, &numbers)
                    }
                    other => panic!("nobody does this: {other}"),
                };
                self.compares(call, step)
            }
        };
        let calls = self.calls.borrow();
        let wrong = wrong.or_else(|| {
            calls
                .strange
                .first()
                .map(|asked| format!("the script hasn't asked Git {asked}"))
        });
        wrong.or_else(|| {
            calls
                .left
                .first()
                .map(|left| format!("nobody has asked Git {}", left["args"]))
        })
    }

    /// Compares what has come of a call with what it was then.
    fn compares(&self, call: u64, step: &Json) -> Option<String> {
        let page = self.page.as_ref()?;
        let answered = self.window.glint.answered.borrow().get(&call).cloned();
        let failed = match answered.expect("it has ended") {
            Ok(_) => Json::Null,
            Err(_) => json!(page.failed(call).split('\n').next()),
        };
        let told = self.window.glint.told.borrow();
        let is_closed = told
            .iter()
            .any(|(method, params)| method == "close" && params["page"] == page.number);
        let is_shown = self.window.glint.shown.borrow().contains_key(&page.number);
        let gold = dated(&step["page"]);
        let shown = || difference(&tidied(&page.shown(), &mut BTreeMap::new()), &gold, "page");
        let copied = json!(*self.window.around.copied.borrow());
        difference(&failed, &step["failed"], "the failure")
            .or_else(|| difference(&json!(is_shown && !is_closed), &step["isOpen"], "whether it is open"))
            .or_else(|| if step["isOpen"] == true { shown() } else { None })
            .or_else(|| difference(&json!(page.notices()), &step["notices"], "the notices"))
            .or_else(|| difference(&copied, &step["copied"], "what was copied"))
    }
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let unpacked = unpack(WALKS, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 20, "{} walks", walks.len());
    let mut wrong = Vec::new();
    for walk in &walks {
        let mut begun = Walk::begin(walk);
        for (number, step) in walk["steps"].as_array().into_iter().flatten().enumerate() {
            if let Some(why) = begun.goes(step) {
                wrong.push(format!(
                    "{} {}, step {number} {}: {why}",
                    walk["seed"], walk["kind"], step["does"]
                ));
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

/// A Git with a repository in `D:\Site`, where a file is staged. Commits go into the `done` ones, and with the first nothing
/// is staged any more.
fn with_a_staged_file(made: &Made, done: &Rc<RefCell<Vec<String>>>) {
    let done = Rc::clone(done);
    made.git(move |args, started| {
        let is_committed = !done.borrow().is_empty();
        match args {
            ["rev-parse", ..] => "true\n\n".into(),
            ["status", ..] => {
                let change = "1 M. N... 100644 100644 100644 aa bb a.txt";
                let head = [
                    "# branch.oid 0f2e9a0f",
                    "# branch.head main",
                    "# branch.upstream origin/main",
                ];
                let all = if is_committed {
                    head.to_vec()
                } else {
                    [&head[..], &[change]].concat()
                };
                (&*ended(&all)).into()
            }
            ["cat-file", "--batch-check"] => "a missing\nb missing\nc missing\nd missing\ne missing\n".into(),
            ["remote"] => "origin\n".into(),
            ["for-each-ref", ..] => "".into(),
            ["commit", ..] => {
                done.borrow_mut()
                    .push(String::from_utf8_lossy(&started.input).into_owned());
                "".into()
            }
            ["aloud", "push", ..] => Played {
                out: vec![
                    b"Counting objects:  50% (2/4)\rCounting objects: 100% (4/4), done.\n".to_vec(),
                    b"To a\n".to_vec(),
                ],
                ..Played::default()
            },
            other => panic!("git {other:?}"),
        }
    });
}

#[test]
fn whoever_stops_a_push_still_has_the_commit() {
    let (made, done) = (Made::with(&["a.txt"]), Rc::default());
    with_a_staged_file(&made, &done);
    let page = made.window.run("commit", &["D:\\Site"]);
    page.fill("title", " Fix it ");
    page.fill("more", "As it was wrong");
    made.window.glint.stops_at(1.0);
    let call = page.starts("Commit and push");
    let answered = made.window.glint.answered.borrow().get(&call).cloned();
    assert_eq!(answered, Some(Err(Failure::Cancelled)));
    assert_eq!(*done.borrow(), ["Fix it\n\nAs it was wrong"]);
    assert_eq!(
        page.texts()[..2],
        [
            "“Fix it” is committed",
            "Nothing has changed here since the last commit"
        ]
    );
    assert_eq!((page.held("title"), page.can("Commit and push")), (json!(""), false));

    // Nobody stops the next one.
    done.borrow_mut().clear();
    let page = made.window.run("commit", &["D:\\Site"]);
    page.fill("title", "Fix it");
    page.press("Commit and push");
    assert_eq!(page.notices(), ["“Fix it” is committed", "“main” is pushed"]);
}

#[test]
fn without_git_the_person_reads_where_to_get_it() {
    let made = Made::with(&["a.txt"]);
    for command in ["commit", "history", "stash", "branches"] {
        let page = made.window.begin(command, &["D:\\Site"]);
        assert_eq!(
            page.failed(page.number),
            "Git isn't on this PC. Get it from git-scm.com"
        );
    }
    let marks = made
        .window
        .marks("marks", "D:\\Site")
        .expect_err("nothing to mark with");
    assert!(format!("{marks:?}").contains("Git isn't on this PC"), "{marks:?}");
}

#[test]
fn a_history_that_is_too_long_gives_what_it_has_after_seven_seconds() {
    let glint = Glint::start_with(plugin(), Times::default(), json!({}));
    // Git says something of the last commit, and then nothing more.
    let (next, commands) = (Cell::new(0), RefCell::new(BTreeMap::new()));
    glint.answers(move |method, params, _| {
        let plainly = |answer: Json| Some(Ok((answer, Vec::new())));
        let run = params["run"].as_u64().unwrap_or(0);
        match method {
            "run.start" => {
                next.set(next.get() + 1);
                let args: Vec<String> = serde_json::from_value(params["args"].clone()).expect("arguments");
                let command = without_settings(&args).first().map(|command| (*command).to_owned());
                commands.borrow_mut().insert(next.get(), command.unwrap_or_default());
                plainly(json!(next.get()))
            }
            "run.read" => {
                let command = commands.borrow_mut().insert(run, String::new()).unwrap_or_default();
                let says = match &*command {
                    "rev-parse" => "0f2e9a0f\n".to_owned(),
                    "ls-tree" => ended(&["a.txt", "b.txt"]),
                    "log" => ended(&["\u{1}Ada", "100", "\na.txt"]),
                    _ if run == 3 => return None,
                    _ => return plainly(json!({ "out": 0, "code": 0 })),
                };
                Some(Ok((json!({ "out": says.len(), "code": null }), says.into_bytes())))
            }
            _ => plainly(Json::Null),
        }
    });
    let item = |name: &str| json!({ "path": format!("D:\\Site\\{name}"), "name": name, "isFolder": false });
    let items = [item("a.txt"), item("b.txt")];
    let call = glint.call("columns", json!({ "names": ["changedBy"], "items": items }));
    glint.pass(6_900.0);
    assert!(!glint.answered.borrow().contains_key(&call), "it still looks");
    glint.pass(200.0);
    let answer = glint.answered.borrow().get(&call).cloned();
    assert_eq!(answer, Some(Ok(json!([["Ada"], [null]]))));
    assert!(
        glint.asked.borrow().iter().any(|(method, _)| method == "run.stop"),
        "Git goes on"
    );
}

#[test]
fn a_picture_that_was_empty_before_is_shown_as_it_is_now() {
    let made = Made::with(&["a.png"]);
    made.git(|args, _| match args {
        ["rev-parse", ..] => "true\n\n".into(),
        ["status", ..] => (&*ended(&["# branch.oid 0f2e9a0f", "1 .M N... 100644 100644 100644 aa aa a.png"])).into(),
        ["ls-files", "-z"] => "a.png\0".into(),
        ["diff", ..] => "Binary files a/a.png and b/a.png differ\n".into(),
        _ => "".into(),
    });
    let page = made.window.run("changes", &["D:\\Site\\a.png"]);
    let picture = &page.blocks()[0];
    assert_eq!(picture["picture"]["file"], "D:\\Site\\a.png", "{picture}");
}
