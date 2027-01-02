//! Walks through repositories, as the script made them with a real Git: each is made again here, with the answers that Git
//! gave then. It has to show the same pages, and to ask Git for the same.

use crate::made::{Made, ended, may, without_settings};
use crate::plugin;
use glint_plugin::format::{self, Clock};
use glint_plugin::js;
use glint_plugin::serve::Times;
use glint_plugin::test::walks::{self, Calls, bytes_of, difference};
use glint_plugin::test::{At, File, Glint, Page, Played, Started, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Value as Json, json};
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

fn answer_to(calls: &mut Calls, started: &Started) -> Played {
    let mut env = started.env.clone();
    for (key, value) in PLAIN {
        assert_eq!(env.remove(key).as_deref(), Some(value), "{key} for {:?}", started.args);
    }
    let input = (!started.input.is_empty()).then(|| String::from_utf8_lossy(&started.input));
    let asked = json!({ "folder": started.folder, "args": started.args, "env": env, "input": input });
    let Some(call) = calls.answer(&asked) else {
        return Played {
            code: 1,
            ..Played::default()
        };
    };
    Played {
        out: vec![bytes_of(&call["out"])],
        errors: bytes_of(&call["errors"]),
        code: call["code"].as_i64().unwrap_or(0),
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
        self.calls.replace(Calls::of(step));
        self.used.replace(step["used"].as_array().cloned().unwrap_or_default());
        let does = &step["does"];
        let text = |at: usize| does[at].as_str().unwrap_or_default();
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
            _ => {
                let page = self.page.clone().expect("a page is open");
                let call = walks::goes(&self.window, &page, does);
                self.compares(call, step)
            }
        };
        wrong.or_else(|| self.calls.borrow().wrong())
    }

    /// Compares what has come of a call with what it was then.
    fn compares(&self, call: u64, step: &Json) -> Option<String> {
        let page = self.page.as_ref()?;
        let mut step = step.clone();
        step["page"] = dated(&step["page"]);
        let copied = json!(*self.window.around.copied.borrow());
        walks::compares(&self.window, page, call, &step)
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
