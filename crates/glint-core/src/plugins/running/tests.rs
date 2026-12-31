mod agents;
mod asks;
mod deno;
mod thumbnails;

use super::*;
use crate::host::async_runtime::block_on;
use crate::testing::Scratch;
use glint_model::i18n::speaking;
use glint_model::paths::into_text;
use glint_model::plugins::form::Held;
use glint_model::plugins::wire::{GREETING, Message, Said};
use glint_model::plugins::{Grant, Read, Write};
use std::io::Write as _;
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;

/// Whether the tests' own program is started as the code of a plugin, and what that is like.
const CODE: &str = "GLINT_TEST_PLUGIN";

/// The process that the tests below start: not a test of its own, so it does nothing when run as one.
#[test]
#[ignore = "the process other tests start"]
fn code_process() {
    let Ok(kind) = std::env::var(CODE) else {
        return;
    };
    let mut code = Code {
        from: io::stdin().lock(),
        to: io::stdout(),
        asked: 0,
        left: None,
        language: Json::Null,
    };
    // Not `eprintln!`, which the test runner keeps for itself.
    writeln!(io::stderr(), "The code is {kind}").expect("Glint reads");
    // The test runner has said something already.
    code.write(format!("\n{GREETING}\n").as_bytes());
    while let Some(message) = code.next() {
        if let Said::Tell { method, params } = &message.said {
            writeln!(io::stderr(), "told: {method} {params}").expect("Glint reads");
        }
        if let Said::Call { id, method, params } = message.said {
            let answer = match &*method {
                "start" if kind == "broken" => Err(Failure::Broken("x is not defined".into())),
                "start" if kind == "slow" => continue,
                "start" => {
                    code.language = params["language"].clone();
                    Ok(json!({}))
                }
                "ping" => Ok(json!({})),
                "closed" => code.closed(),
                "command" => code.command(id, &params),
                "press" => code.press(&params),
                "preview" | "place" if params["name"] == "copies" => {
                    let copied = code.ask("copy", json!({"page": id, "text": "a"}));
                    Ok(json!(if copied.is_ok() { "copied" } else { "refused" }))
                }
                "preview" if params["name"] == "wears" => code.asks(id, "wears", &Json::Null),
                "preview" | "place" => {
                    let name = |json: &Json| json["name"].as_str().expect("a name").to_owned();
                    Ok(json!(format!(
                        "{method} {} {}",
                        name(&params),
                        name(&params["items"][0])
                    )))
                }
                "found" => Ok(json!(format!("found by {} at {}", params["search"], params["at"]))),
                "columns" | "marks" | "search" => code.lists(&method, &params),
                "tool" | "agents" => {
                    code.serves(id, &method, &params);
                    continue;
                }
                "thumbnail" => {
                    code.draws(id, &params);
                    continue;
                }
                _ => panic!("no such method: {method}"),
            };
            if let Some(answer) = answer.transpose_none() {
                code.say(Said::Answer { id, answer });
            }
        }
    }
    std::process::exit(0);
}

/// Never does anything again.
fn hang() -> ! {
    loop {
        std::thread::park();
    }
}

/// An answer that never comes is `Ok("never")`.
trait Never {
    fn transpose_none(self) -> Option<Result<Json, Failure>>;
}

impl Never for Result<Json, Failure> {
    fn transpose_none(self) -> Option<Self> {
        (self != Ok(json!("never"))).then_some(self)
    }
}

/// The code's side of the conversation.
struct Code {
    from: io::StdinLock<'static>,
    to: io::Stdout,
    /// The number of its last call.
    asked: u64,
    /// The file that it still writes once its page is closed.
    left: Option<Json>,
    /// What it was told that Glint speaks.
    language: Json,
}

impl Code {
    fn write(&mut self, bytes: &[u8]) {
        let written = self.to.write_all(bytes).and_then(|()| self.to.flush());
        written.expect("Glint reads");
    }

    fn next(&mut self) -> Option<Message> {
        Message::read(&mut self.from).expect("Glint sends messages")
    }

    fn say(&mut self, said: Said) {
        Message::new(said).write(&mut self.to).expect("Glint reads");
    }

    fn tell(&mut self, method: &str, params: Json) {
        let method = method.to_owned();
        self.say(Said::Tell { method, params });
    }

    /// Asks Glint for something, and waits until it answers.
    ///
    /// # Errors
    ///
    /// When Glint says no.
    fn ask(&mut self, method: &str, params: Json) -> Result<Json, Failure> {
        self.ask_all(method, params).map(|(answer, _)| answer)
    }

    /// As [`Self::ask`], with the bytes that come with the answer.
    ///
    /// # Errors
    ///
    /// When Glint says no.
    fn ask_all(&mut self, method: &str, params: Json) -> Result<(Json, Arc<[u8]>), Failure> {
        self.asked += 1;
        let (id, method) = (self.asked, method.to_owned());
        self.say(Said::Call { id, method, params });
        loop {
            let message = self.next().expect("Glint is there");
            if let Said::Answer { id: of, answer } = message.said {
                assert_eq!(of, id);
                return answer.map(|answer| (answer, message.bytes));
            }
        }
    }

    /// Does what the command of `params` says, which is on the page `page`.
    ///
    /// # Errors
    ///
    /// When that is to fail.
    fn command(&mut self, page: u64, params: &Json) -> Result<Json, Failure> {
        let item = params["items"][0]["path"].clone();
        match params["name"].as_str().expect("a name") {
            "quiet" => Ok(json!(null)),
            "answers" => Ok(json!({"title": "Answer", "blocks": [params["items"][0]["name"]]})),
            "shows" => {
                self.tell("progress", json!({"page": page, "done": 1, "of": 2}));
                self.tell("show", json!({"page": page, "version": 1, "shown": "first"}));
                self.tell("show", json!({"page": page, "version": 2, "shown": "second"}));
                self.tell("notify", json!({"page": page, "text": "Hello"}));
                Ok(json!(null))
            }
            "closes" => {
                self.tell("show", json!({"page": page, "shown": "first"}));
                self.tell("close", json!({"page": page}));
                Ok(json!(null))
            }
            "wrong" => Ok(json!({"blocks": [{"table": 5}]})),
            "says" => Err(Failure::Said("There are no tables in it".into())),
            "breaks" => Err(Failure::Broken("x is not defined".into())),
            "swells" => Err(Failure::Full),
            "exits" => std::process::exit(3),
            "fills" => {
                let last = "FATAL ERROR: Reached heap limit Allocation failed - JavaScript heap out of memory";
                writeln!(io::stderr(), "{last}\n----- Native stack trace -----").expect("Glint reads");
                std::process::exit(134)
            }
            "talks" => {
                self.write(b"Hello\n");
                Ok(json!("never"))
            }
            "waits" => Ok(json!("never")),
            "hangs" => hang(),
            "looks" => Ok(json!({"blocks": [{"text": self.ask("fs.stat", json!({"path": item}))?["name"]}]})),
            "writes" => {
                let path = json!({"path": format!("{}.new", item.as_str().expect("a path"))});
                self.ask("fs.create", path)?;
                self.tell("show", json!({"page": page, "shown": "begun"}));
                Ok(json!("never"))
            }
            "tidies" => {
                self.left = Some(json!({"path": format!("{}.tidied", item.as_str().expect("a path"))}));
                self.tell("show", json!({"page": page, "shown": "there"}));
                Ok(json!("never"))
            }
            "counts" => {
                let count = self.ask("store.get", json!({"key": "count"}))?.as_u64().unwrap_or(0) + 1;
                self.ask("store.set", json!({"key": "count", "value": count}))?;
                Ok(json!(count.to_string()))
            }
            "process" => Ok(json!(std::process::id().to_string())),
            "speaks" => Ok(self.language.clone()),
            "offers" => self.offers(page),
            "asks at once" => {
                self.offers(page)?;
                let ask = json!({"page": page, "agent": "stand-in", "wish": "ends Done"});
                let asked = self.ask("agents.ask", ask);
                Ok(json!(format!("{asked:?}")))
            }
            other => self.asks(page, other, &item),
        }
    }

    /// Nobody has its page any more.
    ///
    /// # Errors
    ///
    /// When there is something left to do, and that can't be done.
    fn closed(&mut self) -> Result<Json, Failure> {
        if let Some(path) = self.left.take() {
            std::thread::sleep(Duration::from_millis(200));
            let file = self.ask("fs.create", path)?["file"].clone();
            self.ask("fs.finish", json!({ "file": file }))?;
        }
        Ok(json!(null))
    }

    /// Does what was pressed.
    ///
    /// # Errors
    ///
    /// When that is to fail.
    fn press(&mut self, params: &Json) -> Result<Json, Failure> {
        let page = &params["page"];
        match params["press"].as_str().expect("a function") {
            "echo" => {
                let said = format!(
                    "{} {} {} {}",
                    params["version"], params["fields"]["name"], params["picked"]["0"], params["row"]
                );
                self.tell("show", json!({"page": page, "shown": said}));
                Ok(json!(null))
            }
            "open" => self.ask("open", json!({"page": page, "path": params["fields"]["path"]})),
            "copies" => {
                for _ in 0..=MOST_OPENED {
                    self.ask("copy", json!({"page": page, "text": "a"}))?;
                }
                Ok(json!(null))
            }
            "asks an agent" => self.asks_agent(params),
            "asks an agent and fails" => self.asks_and_fails(params),
            "says" => Err(Failure::Said("Not now".into())),
            "exits" => std::process::exit(3),
            other => panic!("no such function: {other}"),
        }
    }
}

/// A plugin of one test's own, whose code the tests' program plays.
struct Played {
    scratch: Scratch,
    engine: Engine,
    parts: Vec<Part>,
    may: Vec<Grant>,
    id: String,
    /// What in its folder all is done with.
    chosen: &'static str,
}

impl Drop for Played {
    fn drop(&mut self) {
        // When nothing is left to do, its process rests for a while, and has files of `scratch` open.
        end_all(&self.id);
    }
}

/// A command that was begun.
struct Begun {
    session: Session,
    events: mpsc::Receiver<Event>,
}

impl Played {
    fn new(id: &str, kind: &str) -> Self {
        let scratch = Scratch::new(id);
        std::fs::write(scratch.path().join("a.txt"), "text").unwrap();
        let test = ["--exact", "--ignored", "plugins::running::tests::code_process"];
        Self {
            engine: Engine {
                program: std::env::current_exe().unwrap(),
                arguments: test.map(OsString::from).into(),
                environment: vec![(CODE.into(), kind.into())],
                // Beside hundreds of other tests, a program can take longer to start than anybody would wait for it.
                patience: Patience {
                    start: Duration::from_mins(5),
                    ..Patience::default()
                },
                _held: None,
            },
            parts: Vec::new(),
            may: vec![Grant::Read(Read::Chosen), Grant::Write(Write::Beside)],
            id: id.to_owned(),
            chosen: "a.txt",
            scratch,
        }
    }

    fn code(&self) -> super::Code {
        super::Code {
            id: self.id.clone(),
            parts: self.parts.clone(),
            may: vec![Permission {
                grants: self.may.clone(),
                reason: "To test".into(),
            }],
            own: Vec::new(),
            kept: self.scratch.path().join("kept"),
            thumbnails: self.scratch.path().join("thumbnails"),
            given: self.scratch.path().join("given.json"),
            agents: crate::plugins::agents::About {
                name: "Studio".into(),
                kept: self.scratch.path().join("agents.json"),
                folder: self.scratch.path().join("agents"),
                known: &crate::plugins::agents::stand_in::AGENTS,
            },
        }
    }

    fn target(&self) -> Target {
        let path = self.scratch.path().join(self.chosen);
        Target {
            is_folder: path.is_dir(),
            path,
        }
    }

    fn run(&self, function: &str) -> Begun {
        self.shows(Shows::Command, function)
    }

    fn shows(&self, shows: Shows, function: &str) -> Begun {
        Begun::by(|events| open(&self.engine, self.code(), (shows, function), &[self.target()], events))
    }

    /// Asks the code for what has no page.
    fn asks(&self, method: &'static str, params: impl FnOnce(Vec<Item>) -> Json) -> Call {
        ask(&self.engine, self.code(), method, &[self.target()], params).expect("it starts")
    }

    /// What the command `function` leaves on its page when it has ended.
    fn page_of(&self, function: &str) -> String {
        let begun = self.run(function);
        let mut shown = String::new();
        loop {
            match begun.next() {
                Event::News => shown = begun.shown(),
                Event::Done => return shown,
                other => panic!("{other:?}"),
            }
        }
    }

    /// The names of what is in its folder.
    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.scratch.path()).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Begun {
    /// What `opens` opens.
    fn by(opens: impl FnOnce(Channel<Event>) -> Result<Session, Error>) -> Self {
        let (sends, events) = mpsc::channel();
        let sends = Channel::new(move |event| {
            // Nobody may listen any more.
            let _ = sends.send(event);
            Ok(())
        });
        Self {
            session: opens(sends).expect("it starts"),
            events,
        }
    }

    fn next(&self) -> Event {
        self.events
            .recv_timeout(Duration::from_secs(60))
            .expect("something comes of it")
    }

    /// The text that is new on its page.
    fn shown(&self) -> String {
        let page = self.session.news().page.expect("a page");
        match &page.blocks[..] {
            [
                Block {
                    what: What::Text(text) | What::Note(Tone::Bad, text),
                    ..
                },
            ] => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// Why it came to nothing.
    fn stopped(&self) -> Stopped {
        loop {
            match self.next() {
                Event::Over(Err(stopped)) => return stopped,
                Event::News => {}
                other => panic!("{other:?}"),
            }
        }
    }

    /// What comes of pressing `press`, with a page's fields.
    ///
    /// # Errors
    ///
    /// Why it came to nothing.
    fn press(&self, press: &str, fields: &[(&str, &str)]) -> Result<(), Stopped> {
        let held = |&(id, text): &(&str, &str)| (id.to_owned(), Held::Text(text.to_owned()));
        block_on(self.session.press(Press {
            press: press.into(),
            version: 2,
            fields: fields.iter().map(held).collect(),
            picked: [("0".to_owned(), vec![2, 5])].into(),
            ..Press::default()
        }))
    }
}

/// Waits until `is_so`, which it soon is.
#[track_caller]
fn until(mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < Duration::from_secs(60), "it never came to that");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// With these, what the code writes looks as Glint's own does.
#[test]
fn the_code_is_told_how_numbers_are_written_here() {
    let start = start(Language::En);
    assert_eq!((&*start.decimal, &*start.group), (".", ","));
    let is_region = !start.region.is_empty() && !start.region.contains('_');
    assert!(is_region, "{}", start.region);
    assert_eq!(
        (start.protocol, start.glint),
        (PROTOCOL, Version::of_glint().to_string())
    );
}

#[test]
fn a_command_without_a_page_is_over_when_its_function_ends() {
    let played = Played::new("run-quiet", "fine");
    let begun = played.run("quiet");
    assert_eq!(begun.next(), Event::Over(Ok(())));
    assert_eq!(begun.session.news(), News::default());
    assert_eq!(begun.press("echo", &[]), Ok(()), "there is nothing to press any more");
}

#[test]
fn what_a_command_answers_and_shows_is_on_its_page() {
    let played = Played::new("run-shows", "fine");
    let begun = played.run("answers");
    assert_eq!(begun.next(), Event::News);
    let page = begun.session.news().page.expect("a page");
    assert_eq!(page.title.as_deref(), Some("Answer"));
    assert!(matches!(&page.blocks[0].what, What::Text(text) if text == "a.txt"));
    assert_eq!(begun.next(), Event::Done);

    let begun = played.run("shows");
    // One word for all that is new until somebody looks.
    let mut news = News::default();
    loop {
        match begun.next() {
            Event::News => {
                let new = begun.session.news();
                news.page = new.page.or(news.page);
                news.progress = new.progress.or(news.progress);
                news.notice = new.notice.or(news.notice);
            }
            Event::Done => break,
            other => panic!("{other:?}"),
        }
    }
    let page = news.page.expect("a page");
    assert!(matches!(&page.blocks[0].what, What::Text(text) if text == "second"));
    assert_eq!(page.version, 2);
    assert_eq!(news.progress.expect("it said how far").part(), Some(0.5));
    assert_eq!(news.notice.as_deref(), Some("Hello"));
}

#[test]
fn a_press_goes_to_the_code_with_what_is_on_the_page() {
    let played = Played::new("run-press", "fine");
    let begun = played.run("shows");
    while begun.next() != Event::Done {}
    let _ = begun.session.news();
    assert_eq!(begun.press("echo", &[("name", "Anna")]), Ok(()));
    assert_eq!(begun.next(), Event::News);
    assert_eq!(begun.shown(), "2 \"Anna\" [2,5] null");
    assert_eq!(begun.press("says", &[]), Err(Stopped::Said("Not now".into())));
    let path = into_text(played.scratch.path().join("a.txt"));
    assert_eq!(begun.press("open", &[("path", &path)]), Ok(()));
    let opened = Event::Open {
        path: path.into(),
        is_folder: false,
    };
    assert_eq!(begun.next(), opened);
    assert!(matches!(
        begun.press("open", &[("path", r"C:\Windows")]),
        Err(Stopped::Broken(_))
    ));
    assert!(
        matches!(begun.press("copies", &[]), Err(Stopped::Broken(_))),
        "that is too much"
    );
    assert_eq!(begun.next(), Event::Copy("a".into()));
    assert_eq!(begun.press("exits", &[]), Err(Stopped::Ended));
    assert_eq!(begun.stopped_after_copies(), Stopped::Ended);
}

impl Begun {
    /// As [`Self::stopped`], once the texts for the clipboard are through.
    fn stopped_after_copies(&self) -> Stopped {
        loop {
            match self.next() {
                Event::Over(Err(stopped)) => return stopped,
                Event::Copy(_) => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn it_is_known_whether_beginning_again_would_do_something_twice() {
    let played = Played::new("run-acts", "fine");
    let begun = played.run("looks");
    assert!(matches!(begun.next(), Event::News));
    assert!(!begun.session.has_acted());
    let begun = played.run("writes");
    assert!(matches!(begun.next(), Event::News));
    assert!(begun.session.has_acted());
}

#[test]
fn a_function_that_goes_on_is_stopped_and_leaves_its_page() {
    let played = Played::new("run-stop", "fine");
    let begun = played.run("writes");
    assert_eq!(begun.next(), Event::News);
    assert_eq!(begun.shown(), "begun");
    begun.session.stop();
    assert_eq!(begun.next(), Event::Done);
    assert_eq!(begun.press("echo", &[("name", "still here")]), Ok(()));
    assert!(begun.shown().contains("still here"));
}

#[test]
fn the_person_has_an_item_of_a_page_opened_where_the_code_could() {
    let played = Played::new("run-items", "fine");
    let begun = played.run("shows");
    let path = played.target().path;
    let does = |path: &Path, act| block_on(begun.session.item(into_text(path), act));
    let folder = Path::new(r"C:\Windows");
    assert_eq!(
        [&path, folder].map(|path| begun.session.reaches(&into_text(path))),
        [true, false]
    );
    for act in [Act::Open, Act::Reveal] {
        assert_eq!(does(&path, act), Ok((path.clone(), false)));
        let refused = does(folder, act);
        assert!(matches!(refused, Err(Stopped::Broken(_))), "{refused:?}");
    }
    std::fs::remove_file(&path).unwrap();
    let gone = does(&path, Act::Reveal);
    assert!(matches!(gone, Err(Stopped::Said(_))), "{gone:?}");
}

/// A preview comes with a look at a file, and what else has a page with a press on something.
#[test]
fn a_preview_does_nothing_in_the_window_before_it_is_pressed() {
    let played = Played::new("run-preview", "fine");
    let preview = played.shows(Shows::Preview, "copies");
    assert_eq!(preview.next(), Event::News);
    assert_eq!(preview.shown(), "refused");
    assert_eq!(preview.next(), Event::Done);
    let path = played.target().path;
    let text = path.to_str().expect("a name that is text");
    assert_eq!(preview.press("open", &[("path", text)]), Ok(()));
    let opened = Event::Open {
        path: path.clone(),
        is_folder: false,
    };
    assert_eq!(preview.next(), opened);

    let place = played.shows(Shows::Place, "copies");
    assert_eq!(place.next(), Event::Copy("a".into()));
    assert_eq!(place.next(), Event::News);
    assert_eq!(place.shown(), "copied");
}

#[test]
fn a_page_that_the_plugin_closes_is_over() {
    let played = Played::new("run-closes", "fine");
    let begun = played.run("closes");
    assert_eq!(begun.next(), Event::News);
    assert_eq!(begun.next(), Event::Over(Ok(())));
}

#[test]
fn why_a_command_came_to_nothing_is_told() {
    let played = Played::new("run-fails", "fine");
    assert_eq!(
        played.run("says").stopped(),
        Stopped::Said("There are no tables in it".into())
    );
    assert_eq!(
        played.run("breaks").stopped(),
        Stopped::Broken("x is not defined".into())
    );
    assert_eq!(played.run("swells").stopped(), Stopped::Full);
    assert!(played.page_of("wrong").contains("blocks[0].table"));
    // What the code writes itself comes through a pipe of its own.
    until(|| log("run-fails").join("\n").contains("The code is fine"));
    let logged = log("run-fails").join("\n");
    assert!(logged.contains("x is not defined"), "{logged}");
    assert!(logged.contains("blocks[0].table"), "{logged}");
    assert_eq!(played.run("exits").stopped(), Stopped::Ended);
    assert_eq!(played.run("fills").stopped(), Stopped::Full);
    // The next command has a new process, and the log goes on.
    let talked = played.run("talks").stopped();
    assert!(matches!(talked, Stopped::Broken(_)), "{talked:?}");
    let logged = log("run-fails").join("\n");
    assert!(
        logged.contains("exit code: 3") && logged.contains("x is not defined"),
        "{logged}"
    );
    assert_eq!(log("run-unknown"), Vec::<String>::new());
}

#[test]
fn code_that_cannot_start_says_why() {
    let broken = Played::new("run-broken", "broken");
    assert_eq!(
        broken.run("quiet").stopped(),
        Stopped::Broken("x is not defined".into())
    );
    let mut slow = Played::new("run-slow", "slow");
    slow.engine.patience.start = Duration::from_millis(50);
    assert_eq!(slow.run("waits").stopped(), Stopped::Slow);
    let mut gone = Played::new("run-gone", "fine");
    gone.engine.program = gone.scratch.path().join("none.exe");
    let events = Channel::new(|_| Ok(()));
    let started = open(&gone.engine, gone.code(), (Shows::Command, "quiet"), &[], events);
    assert!(matches!(started, Err(Error::Start(_))), "{started:?}");
}

#[test]
fn the_code_gets_what_was_chosen_and_keeps_what_it_likes() {
    let played = Played::new("run-asks", "fine");
    assert_eq!(played.page_of("looks"), "a.txt");
    assert_eq!(played.page_of("counts"), "1");
    assert_eq!(played.page_of("counts"), "2");
}

#[test]
fn one_process_has_a_plugins_commands_until_its_files_change() {
    let mut played = Played::new("run-again", "fine");
    let first = played.page_of("process");
    assert_eq!(played.page_of("process"), first);
    let still = played.run("shows");
    while still.next() != Event::Done {}
    let _ = still.session.news();
    played.parts.push(Part {
        path: "new.js".into(),
        size: 1,
        written: 1,
    });
    let second = played.page_of("process");
    assert_ne!(second, first);
    // Whoever still looks at a page of the old one can go on with it.
    assert_eq!(still.press("echo", &[("name", "Ben")]), Ok(()));
    let old = still.session.process.clone();
    assert_eq!(old.now().stage, Stage::Old);
    drop(still);
    until(|| old.now().stage == Stage::Ended);
    assert_eq!(played.page_of("process"), second);
}

#[test]
fn another_language_starts_a_process_that_is_told_it() {
    let played = Played::new("run-speaks", "fine");
    let german = |function: &str| speaking(Language::De, || played.page_of(function));
    let first = played.page_of("process");
    assert_eq!(played.page_of("speaks"), "en");
    assert_eq!(german("speaks"), "de");
    let second = german("process");
    assert_ne!(second, first);
    assert_eq!(german("process"), second);
    assert_eq!(played.page_of("speaks"), "en");
}

#[test]
fn a_process_with_nothing_to_do_ends_after_a_while() {
    let mut played = Played::new("run-rest", "fine");
    played.engine.patience.rest = Duration::from_millis(50);
    let begun = played.run("shows");
    let process = begun.session.process.clone();
    while begun.next() != Event::Done {}
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(process.now().stage, Stage::Serving, "somebody looks at its page");
    drop(begun);
    until(|| process.now().stage == Stage::Ended);
    let logged = log("run-rest").join("\n");
    assert!(!logged.contains("Glint:"), "that is nothing to tell of: {logged}");
    assert_eq!(played.run("quiet").next(), Event::Over(Ok(())), "another one is there");
}

#[test]
fn code_that_hears_nothing_any_more_is_ended_and_other_code_is_not() {
    let mut played = Played::new("run-hears", "fine");
    // Long enough for an answer on a PC that has much to do.
    played.engine.patience.stop = Duration::from_mins(5);
    let waits = played.run("waits");
    let process = waits.session.process.clone();
    drop(waits);
    until(|| process.now().pages.is_empty());
    block_on(process.clone().stop());
    assert_eq!(process.now().stage, Stage::Serving, "it answers");
    let mut played = Played::new("run-hangs", "fine");
    played.engine.patience.stop = Duration::from_millis(500);
    let begun = played.run("quiet");
    let process = begun.session.process.clone();
    assert_eq!(begun.next(), Event::Over(Ok(())));
    drop(begun);
    drop(played.run("hangs"));
    until(|| process.now().stage == Stage::Ended);
}

/// As one that was in the middle of something, and has to leave it as it should be.
#[test]
fn a_function_puts_something_right_after_its_page_is_closed() {
    let mut played = Played::new("run-tidies", "fine");
    played.engine.patience.rest = Duration::ZERO;
    let begun = played.run("tidies");
    assert_eq!(begun.next(), Event::News);
    let process = begun.session.process.clone();
    drop(begun);
    until(|| process.now().stage == Stage::Ended);
    assert_eq!(played.names(), ["a.txt", "a.txt.tidied"]);
}

#[test]
fn what_a_command_had_begun_to_write_goes_with_it() {
    let played = Played::new("run-writes", "fine");
    let begun = played.run("writes");
    assert_eq!(begun.next(), Event::News);
    assert_eq!(played.names().len(), 2);
    drop(begun);
    until(|| played.names().len() == 1);
    assert_eq!(played.names(), ["a.txt"]);
}
