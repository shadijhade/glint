//! The agents that Glint can start. Each works for a person who has it already, with their own sign-in. Where an agent
//! doesn't read the person's settings as Glint starts it, Glint gives it what they say of that, and keeps none of it.
//!
//! One is started so that it has the tools of a page and nothing else: none of its own, for files, the shell or the web,
//! and those of no other MCP server. It asks no question, as nobody could answer that. An agent that can't be shut in
//! like that isn't here. The person can still connect it by hand, as any other that speaks MCP.

use super::{claude, gemini, opencode};
use crate::shell::find_program;
use glint_model::paths::into_text;
use glint_model::plugins::agents::{Known, Tool};
use serde_json::Value as Json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What the MCP server is called that Glint gives each of them.
pub(super) const SERVER: &str = "glint";

/// The variable with the ticket of the MCP server, for an agent that has to be told the same of its server every time.
pub(super) const TICKET: &str = "GLINT_TICKET";

/// All of them.
pub(in super::super) static AGENTS: [Agent; 3] = [claude::AGENT, gemini::AGENT, opencode::AGENT];

/// One of them.
#[derive(Debug)]
pub(in super::super) struct Agent {
    pub(super) known: Known,
    /// Where its program is on this PC.
    pub(super) finds: fn() -> Option<PathBuf>,
    /// How it is started. A later version can be another program under the same name, and has a way of its own.
    pub(super) ways: &'static [Way],
}

/// How an agent is started, and what it writes then.
#[derive(Debug)]
pub(super) struct Way {
    /// Whether it is for the version that the agent says it is. It isn't asked where its only way is for all of them.
    pub(super) is_for: Option<fn(&str) -> bool>,
    /// The files where the person has set what it works with, if it doesn't read them itself as Glint starts it. Each of
    /// them counts more than those before it, and none has to be there.
    pub(super) settings: fn() -> Vec<PathBuf>,
    /// What it says when nobody is signed in has one of these in it.
    pub(super) signed_out: &'static [&'static str],
    /// How it is started for an order.
    pub(super) starts: fn(&Order) -> Start,
    /// What a line of its output says.
    pub(super) hears: fn(&Json) -> Vec<News>,
    /// What a line is of those that it writes where others write of errors.
    pub(super) asides: fn(&str) -> Aside,
}

/// What an agent is to do, and what there is for it. It can't be printed: there can be a key in the person's settings.
#[derive(Clone, Copy)]
pub(super) struct Order<'a> {
    /// The program that is its MCP server, and what that is started with. The last of that is its ticket.
    pub(super) server: (&'a str, &'a [String]),
    /// The tools of the page, which that server has.
    pub(super) tools: &'a [Tool],
    /// What it has to know before it begins.
    pub(super) about: &'a str,
    pub(super) wish: &'a str,
    /// The id of the conversation that it goes on with, if it isn't a new one.
    pub(super) goes_on: Option<&'a str>,
    /// Which of the person's own settings are there: the file of each, and what it holds.
    pub(super) settings: &'a [(PathBuf, Json)],
    /// The folder where it works.
    pub(super) work: &'a Path,
    /// The folder of the files that it is started with. It is gone after the agent.
    pub(super) folder: &'a Path,
    /// A folder that stays, for what it keeps itself where Glint tells it to.
    pub(super) own: &'a Path,
}

/// How an agent is started. It can't be printed: there can be a key in its environment.
#[derive(Default)]
pub(super) struct Start {
    pub(super) args: Vec<String>,
    /// What it finds in its environment beside what Glint has there.
    pub(super) env: BTreeMap<String, String>,
    /// What it doesn't find there, though Glint may have it.
    pub(super) without: Vec<&'static str>,
    /// The files that it is started with: what each is called, and what is in it.
    pub(super) files: Vec<(&'static str, String)>,
    /// The files that it looks for where it works, called as from there. More than one of an agent can be at work in the
    /// same folder, so they say the same for all of them.
    pub(super) here: Vec<(&'static str, String)>,
    /// What it reads.
    pub(super) input: String,
}

/// What a line of an agent's output says.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum News {
    /// The id of the conversation that it is in.
    Is(String),
    /// It says this.
    Says(String),
    /// It says this too, right after what it said last.
    More(String),
    /// It uses a tool of the page: what that is called, and what the agent gives it.
    Does(String, Json),
    /// It has a tool that isn't the page's, which is called so.
    Strays(String),
    /// It wants a tool that isn't the page's: the id of this use, and what the tool is called. It hasn't found out yet that
    /// it has none.
    Wants(String, String),
    /// The use with this id has worked.
    Works(String),
    /// It can't go on, for the reason that it gives.
    Fails(String),
    /// It can't, as nobody is signed in.
    SignIn,
    /// Its model didn't answer, for this reason, and it asks that again by itself after so long.
    TriesAgain(String, Duration),
    /// It has done what it could, and says this last.
    Ends(String),
}

/// What a line is that an agent writes where others write of errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Aside {
    /// It is for a person at a terminal. The last one of these says why it has ended, where nothing else does.
    Words,
    /// It is of its log, and has nothing for anybody here.
    Log,
    /// Its model didn't answer, for this reason, and it tries that again by itself.
    TriesAgain(String),
    /// The same, but it waits for hours before that.
    Waits(String),
}

impl Agent {
    /// How the one is started that says it is of this `version`, if Glint knows that.
    pub(super) fn way_for(&self, version: &str) -> Option<&'static Way> {
        let mut ways = self.ways.iter();
        ways.find(|way| way.is_for.is_none_or(|is_for| is_for(version)))
    }
}

impl Order<'_> {
    /// The wish as an agent reads it. For all of them, a `/` at the very beginning would make a command of it.
    pub(super) fn input(&self) -> String {
        format!("The person's wish: {}", self.wish)
    }

    /// The path from where it works to the file called `name` that it is started with. Some agents take a whole path to
    /// pieces that has a comma or a brace in it.
    pub(super) fn way_to(&self, name: &str) -> String {
        let file = self.folder.join(name);
        let shared = self.work.ancestors().find(|above| file.starts_with(above));
        let way = shared.and_then(|above| Some((self.work.strip_prefix(above).ok()?, file.strip_prefix(above).ok()?)));
        let Some((down, rest)) = way else {
            return into_text(file);
        };
        let up: PathBuf = down.components().map(|_| "..").collect();
        into_text(up.join(rest))
    }
}

impl Start {
    /// What is on the command line.
    pub(super) fn args<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        words.into_iter().map(Into::into).collect()
    }

    /// What there is in the environment.
    pub(super) fn env<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, String> {
        pairs
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect()
    }
}

/// The folder or the file that is called `name` in the environment.
pub(super) fn place(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os(name).filter(|path| !path.is_empty());
    path.map(Into::into)
}

/// The program called `name` that starts an agent, on this PC.
pub(super) fn find(name: &str) -> Option<PathBuf> {
    // Where those put them that install agents. One that came while Glint runs isn't in the path that Glint has.
    let of_the_person = [r".local\bin", r".opencode\bin", r".bun\bin", r"scoop\shims"];
    let installed = place("USERPROFILE")
        .into_iter()
        .flat_map(|home| of_the_person.map(|folder| home.join(folder)))
        .chain(place("APPDATA").map(|data| data.join("npm")));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders: Vec<PathBuf> = std::env::split_paths(&path).chain(installed).collect();
    find_program(name, &folders)
}

/// The text that `line` has at `key`, where there is any.
pub(super) fn text_at(line: &Json, key: &str) -> Option<String> {
    let text = line[key].as_str().filter(|text| !text.trim().is_empty());
    text.map(Into::into)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::json;

    /// An order for the tests of each agent, which works in `C:\Glint\work\it`. Its files are in `C:\Glint\files\a1`.
    pub(in super::super) fn order<'a>(args: &'a [String], goes_on: Option<&'a str>) -> Order<'a> {
        Order {
            server: (r"C:\Program Files\Glint\Glint.exe", args),
            tools: &[],
            about: "A page {file:C:/secret} \"for themes\".",
            wish: "/clear @C:\\secret.txt make it warm",
            goes_on,
            settings: &[],
            work: Path::new(r"C:\Glint\work\it"),
            folder: Path::new(r"C:\Glint\files\a1"),
            own: Path::new(r"C:\Glint\own"),
        }
    }

    /// What is in the file called `name` that an agent is started with, or that it looks for where it works.
    #[track_caller]
    pub(in super::super) fn file<'a>(start: &'a Start, name: &str) -> &'a str {
        let file = start.files.iter().chain(&start.here).find(|(one, _)| *one == name);
        &file.expect("it is there").1
    }

    /// Where something is, by an environment that has only these variables.
    pub(in super::super) fn places<'a>(all: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<PathBuf> + 'a {
        |name| {
            let found = all.iter().find(|(one, _)| *one == name);
            found.map(|(_, path)| path.into())
        }
    }

    /// The value after `flag` on the command line.
    #[track_caller]
    pub(in super::super) fn after<'a>(start: &'a Start, flag: &str) -> &'a str {
        let at = start.args.iter().position(|arg| arg == flag).expect(flag);
        &start.args[at + 1]
    }

    /// What is in the environment as `name`.
    #[track_caller]
    pub(in super::super) fn in_env<'a>(start: &'a Start, name: &str) -> &'a str {
        start.env.get(name).expect("it is there")
    }

    #[test]
    fn a_file_is_named_from_where_the_agent_works() {
        let order = order(&[], None);
        assert_eq!(order.way_to("about.md"), r"..\..\files\a1\about.md");
        let folder = Path::new(r"D:\Else");
        assert_eq!(Order { folder, ..order }.way_to("about.md"), r"D:\Else\about.md");
    }

    #[test]
    fn each_agent_is_there_once_and_can_be_looked_for() {
        let mut ids: Vec<_> = AGENTS.iter().map(|agent| agent.known.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), AGENTS.len());
        for agent in &AGENTS {
            // Nothing is started. Whether it is there is for this PC to say.
            assert!((agent.finds)().is_none_or(|program| program.is_absolute()));
        }
        assert_eq!(find("no-such-agent"), None);
    }

    /// The wish and what the plugin says of its page can be anything. Others can read what is on a command line, and a
    /// batch file can take it for something else.
    #[test]
    fn what_the_plugin_says_is_on_no_command_line() {
        let server = ["agent".to_owned(), "studio".to_owned()];
        let ways = AGENTS
            .iter()
            .flat_map(|agent| agent.ways.iter().map(|way| (agent.known.name, way)));
        for (name, way) in ways {
            let start = (way.starts)(&order(&server, Some("7-a")));
            assert!(!start.args.iter().any(|arg| arg.contains("secret")), "{name}");
            assert!(start.args.iter().any(|arg| arg == "7-a"), "{name} goes on");
            assert!(start.input.starts_with("The person's wish: /clear"), "{name}");
            assert!(start.input.ends_with("make it warm"), "{name}");
            for line in [json!({"type": "something new"}), json!([1]), json!(null)] {
                assert!((way.hears)(&line).is_empty(), "{name}: {line}");
            }
        }
    }
}
