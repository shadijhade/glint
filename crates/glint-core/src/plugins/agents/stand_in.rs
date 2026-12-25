//! An agent for the tests: their own program, which does what the lines of the wish say. No test starts a real agent, as
//! that would cost somebody something.

use super::kept::Kept;
use super::mcp::Server;
use super::pipe;
use super::table::{Agent, Aside, News, Order, Start, Way};
use super::worker::serve;
use crate::named_thread;
use glint_model::paths::into_text;
use glint_model::plugins::agents::Known;
use serde_json::{Value as Json, json};
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, PipeReader, PipeWriter, Read as _, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::process::{Command, exit};
use std::time::Duration;

/// What Glint gives the tests' program that it starts as an agent.
const AGENT: &str = "GLINT_TEST_AGENT";

/// The file that the stand-in looks for where it works.
pub(super) const HERE: &str = r".stand-in\settings.json";

/// What every process has in its environment, and the stand-in goes without.
const GONE: &str = "SystemDrive";

/// Those that the tests know: one that is there, and one that isn't.
pub(in super::super) static AGENTS: [Agent; 2] = [
    Agent {
        known: Known {
            id: "stand-in",
            name: "Stand-in",
        },
        finds: || std::env::current_exe().ok(),
        ways: &[WAY],
    },
    Agent {
        known: Known {
            id: "gone",
            name: "Nobody",
        },
        finds: || None,
        ways: &[WAY],
    },
];

pub(super) const WAY: Way = Way {
    is_for: None,
    settings: Vec::new,
    signed_out: &["no key"],
    starts,
    hears,
    asides,
};

fn starts(order: &Order) -> Start {
    let about = into_text(order.folder.join("about.md"));
    let given = json!({ "server": order.server.1, "goesOn": order.goes_on, "about": about });
    Start {
        args: Start::args(["--exact", "--ignored", "plugins::agents::stand_in::agent_process"]),
        env: Start::env([(AGENT, &*given.to_string())]),
        without: vec![GONE],
        files: vec![("about.md", order.about.into())],
        here: vec![(HERE, "{}".into())],
        input: order.wish.into(),
    }
}

/// Each line that it writes has one of the news there are, by its name.
fn hears(line: &Json) -> Vec<News> {
    let news = line.as_object().and_then(|line| line.iter().next());
    let Some((kind, what)) = news else {
        return Vec::new();
    };
    let text = what.as_str().unwrap_or_default().to_owned();
    vec![match &**kind {
        "is" => News::Is(text),
        "says" => News::Says(text),
        "more" => News::More(text),
        "does" => News::Does(what[0].as_str().unwrap_or_default().into(), what[1].clone()),
        "strays" => News::Strays(text),
        "wants" => News::Wants(text.clone(), text),
        "works" => News::Works(text),
        "fails" => News::Fails(text),
        "signs" => News::SignIn,
        "again" => {
            let after = Duration::from_secs(what[1].as_u64().unwrap_or_default());
            News::TriesAgain(what[0].as_str().unwrap_or_default().into(), after)
        }
        "ends" => News::Ends(text),
        _ => return Vec::new(),
    }]
}

/// Its log has lines that begin so, and a word for each that says something.
fn asides(line: &str) -> Aside {
    let Some(line) = line.strip_prefix("log ") else {
        return Aside::Words;
    };
    match line.split_once(' ') {
        Some(("again", why)) => Aside::TriesAgain(why.to_owned()),
        Some(("waits", why)) => Aside::Waits(why.to_owned()),
        _ => Aside::Log,
    }
}

/// The agent's process: not a test of its own, so it does nothing when run as one.
#[test]
#[ignore = "the agent that other tests start"]
fn agent_process() {
    let Ok(given) = std::env::var(AGENT) else {
        return;
    };
    let given: Json = serde_json::from_str(&given).expect("JSON");
    let mut wish = String::new();
    io::stdin().lock().read_to_string(&mut wish).expect("a wish");
    // The test runner has said something already.
    write("\n");
    tell(&json!({"is": given["goesOn"].as_str().unwrap_or("first")}));
    let word_of = |at: usize| given["server"][at].as_str().expect("a word");
    let mut client = None;
    for line in wish.lines() {
        let (does, rest) = line.split_once(' ').unwrap_or((line, ""));
        match does {
            "writes" => write(rest),
            "errs" => writeln!(io::stderr(), "{rest}").expect("Glint reads"),
            "exits" => exit(rest.parse().expect("a number")),
            "knows" => {
                let about = given["about"].as_str().expect("a path");
                tell(&json!({"says": fs::read_to_string(about).expect("it is there")}));
            }
            "looks" => tell(&json!({"says": around()})),
            // As one that has started something else, which has a file open. It would have it for longer than any test
            // waits for that to end.
            "holds" => {
                let mut ping = Command::new("ping");
                ping.args(["-n", "600", "127.0.0.1"]);
                // Nobody else can open the file or take it away meanwhile.
                let file = File::options()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .share_mode(0)
                    .open(rest);
                ping.stdout(file.expect("a file"));
                drop(ping.spawn().expect("Windows has it"));
            }
            "hangs" => hang(),
            "tools" | "uses" => {
                let client = client.get_or_insert_with(|| {
                    assert_eq!(word_of(0), "agent");
                    let mut client = Client::new(word_of(1), Some(word_of(2)), Kept::default());
                    client.begin("stand-in");
                    client
                });
                if does == "tools" {
                    tell(&json!({"says": client.tools().join(" ")}));
                    continue;
                }
                let (tool, input) = rest.split_once(' ').unwrap_or((rest, "{}"));
                let input = serde_json::from_str(input).expect("JSON");
                tell(&json!({"does": [tool, input]}));
                tell(&json!({"says": client.uses(tool, &input)}));
            }
            news => tell(&json!({ news: rest })),
        }
    }
    exit(0);
}

/// Never does anything again.
fn hang() -> ! {
    loop {
        std::thread::park();
    }
}

/// What there is around it: the folder, what is in it, and what it finds in its environment.
fn around() -> String {
    let folder = std::env::current_dir().expect("a folder");
    let count = fs::read_dir(&folder).expect("a folder").count();
    let name = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let has = |name: &str| std::env::var_os(name).is_some();
    format!("{name} {count} {} {}", has("NO_COLOR"), has(GONE))
}

/// Writes `text`. Not with `print!`, which the test runner keeps for itself.
fn write(text: &str) {
    let mut out = io::stdout();
    writeln!(out, "{text}").and_then(|()| out.flush()).expect("Glint reads");
}

fn tell(news: &Json) {
    write(&news.to_string());
}

/// An agent's end of its MCP server. That is the code of `Glint.exe agent`, in a thread.
pub(in super::super) struct Client {
    from: BufReader<PipeReader>,
    to: PipeWriter,
    /// The number of the last thing that it asked for.
    asked: u64,
    /// What it was told meanwhile.
    pub(in super::super) told: Vec<String>,
}

impl Client {
    /// One for the pages of the plugin with this `id`, of which there is what is `kept`. Glint has started its agent if
    /// there is a `ticket`.
    pub(super) fn new(id: &str, ticket: Option<&str>, kept: Kept) -> Self {
        let (reads, to) = io::pipe().expect("a pipe");
        let (from, writes) = io::pipe().expect("a pipe");
        let pipe = pipe::name(id, ticket).expect("Windows knows the user");
        let server = Server::new(kept, ticket.is_some());
        named_thread("agent-server", move || serve(reads, writes, server, pipe));
        Self {
            from: BufReader::new(from),
            to,
            asked: 0,
            told: Vec::new(),
        }
    }

    /// One that the person has connected, of a plugin of which nothing is known yet.
    pub(in super::super) fn by_hand(id: &str) -> Self {
        Self::new(id, None, Kept::default())
    }

    /// Asks for what `method` is, with these `params`.
    #[track_caller]
    pub(in super::super) fn ask(&mut self, method: &str, params: &Json) -> Json {
        self.asked += 1;
        let asked = json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params});
        writeln!(self.to, "{asked}").expect("the server reads");
        loop {
            let message = self.next();
            if message["id"] == json!(self.asked) {
                return message["result"].clone();
            }
        }
    }

    /// The next that it hears. What isn't an answer is noted.
    #[track_caller]
    pub(in super::super) fn next(&mut self) -> Json {
        let mut line = String::new();
        self.from.read_line(&mut line).expect("the server writes");
        let message: Json = serde_json::from_str(&line).expect("JSON");
        self.told.extend(message["method"].as_str().map(Into::into));
        message
    }

    /// Begins as the agent called `name`, and gives what the server says of itself.
    #[track_caller]
    pub(in super::super) fn begin(&mut self, name: &str) -> Json {
        let client = json!({"name": name, "version": "1"});
        let params = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client});
        let begun = self.ask("initialize", &params);
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        writeln!(self.to, "{ready}").expect("the server reads");
        begun
    }

    /// The names of the tools there are.
    #[track_caller]
    pub(in super::super) fn tools(&mut self) -> Vec<String> {
        let listed = self.ask("tools/list", &json!({}));
        let tools = listed["tools"].as_array().expect("a list").iter();
        tools
            .map(|tool| tool["name"].as_str().expect("a name").to_owned())
            .collect()
    }

    /// What the tool called `tool` says to this `input`, with how many pictures it shows and whether it failed.
    #[track_caller]
    pub(in super::super) fn uses(&mut self, tool: &str, input: &Json) -> String {
        let told = self.ask("tools/call", &json!({"name": tool, "arguments": input}));
        let content = told["content"].as_array().expect("a list");
        let text = content[0]["text"].as_str().expect("a text");
        format!("{text}, {} pictures, {}", content.len() - 1, told["isError"])
    }
}
