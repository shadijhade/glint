use super::pipe::ToGlint;
use super::stand_in::Client;
use super::*;
use crate::host::async_runtime::block_on;
use crate::named_thread;
use crate::plugins::talk::{Doing, Hears};
use crate::testing::Scratch;
use glint_model::plugins::agents::Tool;
use glint_model::plugins::ask::{Ask, Word};
use glint_model::plugins::wire::{GREETING, Message, NoMessage, Said};
use glint_win::sync::NamedMutex;
use std::fs::File;
use std::io::{BufRead as _, BufReader, PipeReader, PipeWriter, Write as _, pipe};
use std::time::Instant;

/// A page's offer with tools that are called so.
fn offer(names: &[&str]) -> Offer {
    let tool = |name: &&str| Tool {
        name: (*name).into(),
        about: "It does something.".into(),
        takes: None,
        reads: true,
    };
    Offer {
        about: format!("It has {}.", names.join(" and ")),
        tools: names.iter().map(tool).collect(),
    }
}

/// A plugin with pages for agents, whose code the test plays in a thread.
struct Studio {
    agents: Arc<Agents>,
    heard: Arc<Mutex<Vec<String>>>,
    scratch: Scratch,
}

/// The code asks for nothing here.
struct Nobody;

impl Hears for Nobody {
    fn asked(self: Arc<Self>, ask: Ask, _: Arc<[u8]>) -> Doing {
        panic!("{ask:?}")
    }

    fn told(self: Arc<Self>, word: Word, _: Arc<[u8]>) {
        panic!("{word:?}")
    }

    fn misheard(&self, why: &Failure) {
        panic!("{why}")
    }

    fn ended(self: Arc<Self>, _: Result<(), NoMessage>) {}
}

impl Studio {
    /// `name` is one that no other test has.
    fn new(name: &str) -> Self {
        let (from, writes) = pipe().expect("a pipe");
        let (reads, to) = pipe().expect("a pipe");
        let talk = Talk::to(to);
        talk.hear(from, Arc::new(Nobody));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let notes = heard.clone();
        named_thread("test-studio", move || code(reads, writes, &notes));
        let scratch = Scratch::new(name);
        let may = Permission {
            grants: vec![Grant::Agents],
            reason: "To test".into(),
        };
        let about = About {
            name: "Studio".into(),
            kept: scratch.path().join("kept.json"),
            folder: scratch.path().join("agents"),
            known: &stand_in::AGENTS,
        };
        // Beside other tests of Glint, its pipes are its own.
        let id = format!("{name}-{}", std::process::id());
        Self {
            agents: Agents::new(&id, &[may], about, talk),
            heard,
            scratch,
        }
    }

    /// Waits until the code has heard this next.
    #[track_caller]
    fn hears(&self, what: &str) {
        let began = Instant::now();
        loop {
            let mut heard = self.heard.lock().expect("notes");
            if !heard.is_empty() {
                assert_eq!(heard.remove(0), what);
                return;
            }
            drop(heard);
            assert!(began.elapsed() < Duration::from_secs(60), "it never heard {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The page `page` has tools that are called so, and those are here already.
    #[track_caller]
    fn offers(&self, page: u64, tools: &[&str], here: &[&str]) {
        assert_eq!(
            self.agents.offers(page, offer(tools)),
            Ok(here.iter().map(|&name| name.into()).collect())
        );
    }

    /// An agent that the person has connected.
    fn by_hand(&self) -> Client {
        Client::by_hand(&self.agents.id)
    }

    /// Another program at its pipe, once there is one.
    fn stranger(&self) -> Stranger {
        let pipe = pipe::name(&self.agents.id, None).expect("Windows knows the user");
        let began = Instant::now();
        loop {
            if let Ok(file) = File::options().read(true).write(true).open(&pipe) {
                return Stranger(BufReader::new(file));
            }
            assert!(began.elapsed() < Duration::from_secs(60), "there is no pipe");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Another program at the pipe.
struct Stranger(BufReader<File>);

impl Stranger {
    /// Says these bytes. Whether anybody was there to hear them.
    fn says(&mut self, bytes: &[u8]) -> bool {
        self.0.get_mut().write_all(bytes).is_ok()
    }

    /// The next message that it hears, or `None` once nobody is there.
    fn hears(&mut self) -> Option<ToAgent> {
        let mut line = String::new();
        let read = self.0.read_line(&mut line).unwrap_or(0);
        (read > 0).then(|| serde_json::from_str(&line).expect("a message"))
    }
}

/// The code of the plugin: writes down what it `heard`, and answers what a tool is used for.
fn code(from: PipeReader, mut to: PipeWriter, heard: &Mutex<Vec<String>>) {
    let mut from = BufReader::new(from);
    writeln!(to, "{GREETING}").expect("Glint reads");
    let note = |what: String| heard.lock().expect("notes").push(what);
    while let Ok(Some(Message { said, .. })) = Message::read(&mut from) {
        let (id, method, params) = match said {
            Said::Call { id, method, params } => (id, method, params),
            Said::Tell { method, .. } => {
                note(method);
                continue;
            }
            Said::Answer { .. } => continue,
        };
        let page = &params["page"];
        if method == "agents" {
            note(format!("{page}: {}", params["here"]));
            let answer = Said::Answer {
                id,
                answer: Ok(Json::Null),
            };
            Message::new(answer).write(&mut to).expect("Glint reads");
            continue;
        }
        let name = params["name"].as_str().expect("a name").to_owned();
        note(format!("{page}: {name} {} {}", params["input"], params["agent"]));
        let answer = match &*name {
            "waits" => continue,
            "breaks" => Err(Failure::Broken("x is not defined".into())),
            "odd" => Ok(json!({"text": 5})),
            "full" => Ok(json!({"text": "a".repeat(MOST_TEXT)})),
            "long" => Ok(json!({"text": "a".repeat(MOST_TEXT + 1)})),
            "off" => Ok(json!({"text": "Look", "pictures": [["image/png", 3, 9]]})),
            _ => Ok(json!({"text": format!("{name} it is"), "pictures": [["image/png", 1, 2]]})),
        };
        let bytes: Arc<[u8]> = Arc::from(*b"-hi-");
        Message::with_bytes(Said::Answer { id, answer }, bytes)
            .write(&mut to)
            .expect("Glint reads");
    }
}

#[test]
fn an_agent_has_the_tools_of_the_page_that_offered_last() {
    let studio = Studio::new("agents-last");
    studio.offers(1, &["see", "set"], &[]);
    drop(studio.stranger());
    let mut agent = studio.by_hand();
    let begun = agent.begin("claude-code");
    assert_eq!(begun["instructions"], "It has see and set.");
    assert_eq!(begun["serverInfo"]["title"], "Studio");
    studio.hears("1: [\"Claude Code\"]");
    let door = studio.agents.door(1).expect("a door");
    assert_eq!(door.here, ["Claude Code"], "it came after the offer");
    assert_eq!(agent.tools(), ["see", "set"]);
    assert_eq!(agent.uses("see", &json!({"of": "all"})), "see it is, 1 pictures, false");
    studio.hears("1: see {\"of\":\"all\"} \"Claude Code\"");

    // Another page is there now, and the first one hears that nobody is with it any more.
    studio.offers(2, &["paint"], &["Claude Code"]);
    studio.hears("1: []");
    assert_eq!(agent.next()["method"], "notifications/tools/list_changed");
    assert_eq!(agent.tools(), ["paint"]);
    assert!(agent.uses("see", &json!({})).contains("There is no tool \"see\" now"));
    // The same page has something else.
    studio.offers(2, &["paint", "undo"], &["Claude Code"]);
    assert_eq!(agent.next()["method"], "notifications/tools/list_changed");
    assert_eq!(agent.tools(), ["paint", "undo"]);
    agent.uses("undo", &json!({}));
    studio.hears("2: undo {} \"Claude Code\"");

    studio.agents.closes(2);
    studio.hears("1: [\"Claude Code\"]");
    assert_eq!(agent.next()["method"], "notifications/tools/list_changed");
    assert_eq!(agent.tools(), ["see", "set"]);
    // Nothing is open any more. The agent knows what there was, and that it isn't there.
    studio.agents.closes(1);
    let closed = "Studio isn't open in Glint. Ask the person to open it, and call this again., 0 pictures, true";
    assert_eq!(agent.uses("see", &json!({})), closed);
    assert_eq!(agent.tools(), ["see", "set"]);
    studio.offers(3, &["see", "set"], &[]);
    drop(studio.stranger());
    assert_eq!(agent.uses("set", &json!({})), "set it is, 1 pictures, false");
    studio.hears("3: [\"Claude Code\"]");
    studio.hears("3: set {} \"Claude Code\"");
    assert_eq!(agent.told.len(), 3, "it heard of nothing else: {:?}", agent.told);
    drop(agent);
    studio.hears("3: []");
}

#[test]
fn a_tool_that_fails_says_why() {
    let studio = Studio::new("agents-fail");
    studio.offers(1, &["breaks", "odd", "off", "full", "long"], &[]);
    drop(studio.stranger());
    let mut agent = studio.by_hand();
    agent.begin("codex-mcp-client");
    studio.hears("1: [\"Codex\"]");
    assert_eq!(agent.uses("breaks", &json!({})), "x is not defined, 0 pictures, true");
    assert_eq!(
        agent.uses("odd", &json!({})),
        "The tool gave an answer that nobody can read, 0 pictures, true"
    );
    assert_eq!(
        agent.uses("off", &json!({})),
        "The tool gave a picture that isn't there, 0 pictures, true"
    );
    assert!(agent.uses("full", &json!({})).ends_with("a, 0 pictures, false"));
    assert_eq!(
        agent.uses("long", &json!({})),
        "60001 bytes of text: there can be 60000, 0 pictures, true"
    );
    studio.agents.end_all();
    assert!(agent.uses("off", &json!({})).starts_with("Studio isn't open in Glint."));
}

/// Several at once, one of which says nothing, one something that nobody understands, and one wants too much.
#[test]
fn one_at_the_pipe_is_no_trouble_for_the_others() {
    let studio = Studio::new("agents-odd");
    studio.offers(1, &["see", "waits"], &[]);
    let _silent = studio.stranger();
    let mut odd = studio.stranger();
    assert!(odd.says(b"{\"hello\": 5}\n"));
    assert_eq!(odd.hears(), None);
    let mut asks = studio.stranger();
    assert!(asks.says(&line_of(&ToGlint::Hello {
        name: "\u{202e}ask\n".into()
    })));
    assert!(matches!(asks.hears(), Some(ToAgent::Offer { plugin, .. }) if plugin == "Studio"));
    studio.hears("1: [\"MCP\"]");
    let call = |id: u64, tool: &str| {
        line_of(&ToGlint::Call {
            id,
            tool: tool.into(),
            input: Map::new(),
        })
    };
    assert!(asks.says(&call(1, "waits")));
    studio.hears("1: waits {} \"MCP\"");
    assert!(asks.says(&line_of(&ToGlint::Stop { id: 1 })));
    studio.hears("cancel");
    assert!(asks.says(&call(2, "steal")));
    assert!(matches!(asks.hears(), Some(ToAgent::Answer { id: 2, answer }) if answer.fails));
    let mut agent = studio.by_hand();
    agent.begin("opencode");
    studio.hears("1: [\"MCP\",\"opencode\"]");
    assert!(asks.says(b"no JSON\n"));
    assert_eq!(asks.hears(), None);
    studio.hears("1: [\"opencode\"]");
    assert_eq!(agent.uses("see", &json!({})), "see it is, 1 pictures, false");
}

/// What another program with the pipe's name could be there for.
#[test]
fn nobody_gets_in_under_the_name_of_another() {
    let studio = Studio::new("agents-name");
    let name = pipe::name(&studio.agents.id, None).expect("Windows knows the user");
    let other = HeldName::take(&name).expect("nobody has it");
    studio.offers(1, &["see"], &[]);
    let mut agent = studio.by_hand();
    assert!(
        agent.begin("claude-ai")["instructions"]
            .as_str()
            .is_some_and(|about| about.contains("isn't open"))
    );
    drop(other);
    let began = Instant::now();
    while agent.uses("see", &json!({})).contains("isn't open") {
        assert!(began.elapsed() < Duration::from_secs(60), "Glint never had it");
        std::thread::sleep(Duration::from_millis(50));
    }
    studio.hears("1: [\"Claude\"]");
}

#[test]
fn what_a_page_had_last_is_known_while_none_is_open() {
    let studio = Studio::new("agents-kept");
    let kept = studio.scratch.path().join("kept.json");
    studio.offers(1, &["see"], &[]);
    let door = studio.agents.door(1).expect("a door");
    assert_eq!(door.args, ["agent", &*studio.agents.id]);
    assert_eq!(door.here, Vec::<String>::new());
    assert!(PathBuf::from(door.command).is_absolute());
    studio.agents.closes(1);
    studio.agents.has_asked("stand-in".into());
    let mut agent = Client::new(&studio.agents.id, None, Kept::read(&kept));
    assert_eq!(agent.begin("claude-code")["instructions"], "It has see.");
    assert_eq!(agent.tools(), ["see"]);
    assert!(agent.uses("see", &json!({})).starts_with("Studio isn't open in Glint."));
    let found = studio.agents.found();
    assert_eq!(found, [stand_in::AGENTS[0].known], "the other one isn't on this PC");
}

#[test]
fn who_is_here_is_told_to_each_page_once() {
    let mut now = Now::default();
    let line = || Arc::from(*b"line");
    let (tell, _told) = channel(8);
    let come = |now: &mut Now, number, name: &str, page| {
        now.here.push(Here {
            number,
            name: name.into(),
            page,
            tell: tell.clone(),
            knows: Arc::from([]),
            over: Arc::new(Semaphore::new(0)),
        });
        now.settle();
    };
    let none = Vec::<String>::new();
    let no_news = Vec::<(u64, Vec<String>)>::new();
    assert_eq!(now.offers(1, Arc::default(), line()), none);
    assert_eq!(now.offers(2, Arc::default(), line()), none);
    assert_eq!(now.news(), no_news);
    come(&mut now, 1, "Codex", None);
    come(&mut now, 2, "Codex", None);
    assert_eq!(now.news(), [(2, vec!["Codex".to_owned()])]);
    assert_eq!(now.news(), no_news);
    // One at work for a page is with that one, before and after it comes to the pipe.
    let place = Place {
        page: 1,
        name: "Stand-in",
    };
    now.places.push((3, place));
    assert_eq!(now.news(), [(1, vec!["Stand-in".to_owned()])]);
    come(&mut now, 4, "Stand-in", Some(1));
    assert_eq!(now.news(), no_news);
    assert_eq!(now.offers(1, Arc::default(), line()), ["Codex", "Stand-in"]);
    assert_eq!(now.news(), [(2, none.clone())]);
    // It goes with its page. Those that the person has connected go to the one before.
    now.closes(1);
    let is_over = |now: &Now| now.here.iter().map(|one| one.over.is_closed()).collect::<Vec<_>>();
    assert_eq!(is_over(&now), [false, false, true]);
    assert_eq!(now.news(), [(2, vec!["Codex".to_owned()])]);
    now.closes(2);
    assert_eq!(is_over(&now), [true; 3]);
}

/// Only what the plugin may, with an agent that there is, and not too much of it.
#[test]
fn an_agent_is_asked_only_as_it_can_be() {
    let studio = Studio::new("agents-asked");
    let agents = &studio.agents;
    assert_eq!(agents.allows(), Ok(()));
    let other = Agents::new("other", &[], agents.about.clone(), agents.talk.clone());
    assert!(matches!(other.allows(), Err(Failure::Refused(why)) if why.contains("may")));
    let why = |asked: Result<u64, Failure>| match asked {
        Err(Failure::Broken(why)) => why,
        other => panic!("{other:?}"),
    };
    assert!(matches!(agents.has_offer(1), Err(Failure::Broken(_))));
    assert_eq!(
        agents.offers(1, Offer::default()),
        Err(offer(&[]).check().expect_err("it has no tool"))
    );
    studio.offers(1, &["see"], &[]);
    assert_eq!(agents.has_offer(1), Ok(()));
    assert!(why(agents.asks((1, 1), "claude", "Hi".into(), None)).contains("has the id \"claude\""));
    for id in ["-p", "a b", "--resume", "a\n", "ä", &"a".repeat(LONGEST_ID + 1)] {
        assert!(
            why(agents.asks((1, 1), "stand-in", "Hi".into(), Some(id.into()))).contains("no conversation"),
            "{id}"
        );
    }
    let ask = |press| agents.asks((1, press), "gone", "Hi".into(), Some(String::new()));
    let works: Vec<_> = (1..=4).map(|press| ask(press).expect("there is room")).collect();
    assert!(why(ask(5)).contains("over 4 of these"));
    let gone = Err(Failure::Said("Nobody isn't on this PC.".into()));
    assert_eq!(block_on(agents.heard(works[0])), gone);
    let stopped = Err(Failure::Cancelled);
    assert_eq!(block_on(agents.heard(works[0])), stopped);
    agents.stops(works[1]);
    assert_eq!(block_on(agents.heard(works[1])), stopped);
    agents.is_over(3);
    assert_eq!(block_on(agents.heard(works[2])), stopped);
    assert_eq!(block_on(agents.heard(works[3])), gone);
    assert!(ask(6).is_ok());
}

/// The updater asks that of each process that runs Glint's program.
#[test]
fn a_process_that_serves_an_agent_is_known_by_its_mark() {
    let me = std::process::id();
    assert!(!serves_an_agent(me));
    let mark = NamedMutex::create(&worker::mark_of(me)).expect("Windows has room for it");
    assert!(serves_an_agent(me));
    drop(mark);
    assert!(!serves_an_agent(me));
}

#[test]
fn no_two_agents_have_the_same_ticket() {
    let tickets = [ticket(), ticket()];
    assert!(tickets.iter().all(|ticket| ticket.len() == 32 && is_id(ticket)));
    assert_ne!(tickets[0], tickets[1]);
}
