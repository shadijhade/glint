//! What a plugin has to do with the person's own agents, such as Claude Code (`"agents": true` in its `may`): what its code
//! asks for, what a page has for them, and what one says and does. How an agent comes to a page, and how one is started,
//! is for `glint_core::plugins` to say.

use super::wire::Failure;
use crate::text::shortened;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::HashSet;

/// The most tools that a page has for agents, and the most bytes of all that agents read of them.
const MOST_TOOLS: usize = 32;
const MOST_TEXT: usize = 100 << 10;

/// The most characters of what a tool is called.
const LONGEST_NAME: usize = 48;

/// What the code asks for. All of it but the first two is about one agent at work, and one that works does that for a page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum AgentAsk {
    /// A page has something for agents from now on: [`Door`].
    #[serde(rename = "agents.offer")]
    Offer {
        /// The page.
        page: u64,
        /// What it has, in the place of all that it had.
        #[serde(flatten)]
        offer: Offer,
    },
    /// The agents on this PC that Glint can start: [`Known`]s.
    #[serde(rename = "agents.found")]
    Found {},
    /// One of them does something. The answer is a number for it.
    #[serde(rename = "agents.ask", rename_all = "camelCase")]
    Ask {
        /// The page that it does it for, with the tools that the page has.
        page: u64,
        /// Which one: its id.
        agent: String,
        /// What it is to do.
        wish: String,
        /// The id of the conversation that it goes on with, if it isn't a new one.
        goes_on: Option<String>,
    },
    /// What it has said and done since this was asked for last, once there is something: [`Heard`].
    #[serde(rename = "agents.read")]
    Read {
        /// The agent's number.
        work: u64,
    },
    /// It stops.
    #[serde(rename = "agents.stop")]
    Stop {
        /// The agent's number.
        work: u64,
    },
}

/// What a page has for agents. They read all of it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Offer {
    /// What one has to know before it begins.
    pub about: String,
    /// What it can do there, and it can do nothing else.
    pub tools: Vec<Tool>,
}

/// Something that an agent can do on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    /// What it is called.
    pub name: String,
    /// What it does.
    pub about: String,
    /// The JSON schema of the object that it takes, if it takes something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes: Option<Map<String, Json>>,
    /// Whether it changes nothing.
    #[serde(default)]
    pub reads: bool,
}

impl Offer {
    /// Checks that agents can work with it.
    ///
    /// # Errors
    ///
    /// When it has too much in it or no tool at all, or a tool is called what none can be called, or as another is, or
    /// says nothing of what it does, or takes something else than an object.
    pub fn check(&self) -> Result<(), Failure> {
        let count = self.tools.len();
        if !(1..=MOST_TOOLS).contains(&count) {
            let why = format!("a page has 1 to {MOST_TOOLS} tools for agents, and not {count}");
            return Err(Failure::Broken(why));
        }
        let mut names = HashSet::new();
        for tool in &self.tools {
            let wrong = tool.wrong().or_else(|| {
                let is_other = names.insert(&tool.name);
                (!is_other).then_some("two are called so")
            });
            if let Some(wrong) = wrong {
                let name = shortened(&tool.name, LONGEST_NAME);
                return Err(Failure::Broken(format!("the tool \"{name}\" for agents: {wrong}")));
            }
        }
        let length = serde_json::to_vec(&(&self.about, &self.tools)).map_or(usize::MAX, |read| read.len());
        if length > MOST_TEXT {
            let why = format!("{length} bytes of what agents read about the tools: there can be {MOST_TEXT}");
            return Err(Failure::Broken(why));
        }
        Ok(())
    }
}

impl Tool {
    /// What is wrong with it by itself, if anything is.
    fn wrong(&self) -> Option<&'static str> {
        let of_a_name = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_';
        let takes = self.takes.as_ref().map(|takes| takes.get("type"));
        if !(1..=LONGEST_NAME).contains(&self.name.len()) || !self.name.bytes().all(of_a_name) {
            Some("a name has up to 48 small letters, digits and _")
        } else if self.about.trim().is_empty() {
            Some("it doesn't say what it does")
        } else if takes.is_some_and(|kind| kind.and_then(Json::as_str) != Some("object")) {
            Some("what it takes is no object")
        } else if self.takes.as_ref().is_some_and(has_odd_names) {
            Some("what it takes has names with something else in them than a to z, digits, _, . and -")
        } else {
            None
        }
    }
}

/// Whether an object with this schema `takes` something that some agents would leave the whole tool out for, without a word:
/// they know only names with up to 64 plain letters, digits, `_`, `.` and `-`.
fn has_odd_names(takes: &Map<String, Json>) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte);
    let is_odd = |name: &String| !(1..=64).contains(&name.len()) || !name.bytes().all(is_plain);
    let names = takes.get("properties").and_then(Json::as_object);
    names.is_some_and(|names| names.keys().any(is_odd))
}

/// How an agent that Glint doesn't start gets to the pages of a plugin, and who is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Door {
    /// The program that the agent runs as its MCP server.
    pub command: String,
    /// What is on that program's command line.
    pub args: Vec<String>,
    /// What the agents are called that work with the page now.
    pub here: Vec<String>,
}

/// An agent on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Known {
    /// What the code asks for it by.
    pub id: &'static str,
    /// What the person calls it.
    pub name: &'static str,
}

/// Something that an agent says or does.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Said {
    /// It says something, in Markdown.
    Says {
        /// What it says.
        says: String,
    },
    /// It uses a tool of the page.
    Does {
        /// What the tool is called.
        does: String,
        /// What the agent gives it.
        input: Json,
    },
}

/// What an agent has said and done since somebody asked last.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Heard {
    /// All that is new, in its order.
    pub said: Vec<Said>,
    /// How it ended, if that is all.
    pub end: Option<End>,
}

/// How an agent ended that has done what it could.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct End {
    /// The conversation, for one that goes on with it.
    pub id: String,
    /// The last that it said.
    pub text: String,
}

/// What a tool tells the agent that used it. The bytes of the pictures come beside it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Told {
    /// What there is to say.
    pub text: String,
    /// The pictures to look at: what each is, where it begins in the bytes, and how many of them it has.
    #[serde(default)]
    pub pictures: Vec<(Kind, usize, usize)>,
    /// Whether nothing came of it, for the reason that the text says.
    #[serde(default)]
    pub fails: bool,
}

/// The kinds of pictures that agents look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// PNG.
    #[serde(rename = "image/png")]
    Png,
    /// JPEG.
    #[serde(rename = "image/jpeg")]
    Jpeg,
    /// WebP.
    #[serde(rename = "image/webp")]
    WebP,
}

#[cfg(test)]
mod tests {
    use super::super::ask::Ask;
    use super::*;
    use serde_json::json;

    /// An offer with these `tools`.
    fn offer(tools: &Json) -> Offer {
        serde_json::from_value(json!({ "about": "A page.", "tools": tools })).expect("an offer")
    }

    #[test]
    fn what_the_module_glint_asks_for_is_understood() {
        let read = |method: &str, params| match Ask::read(method, params) {
            Ok(Ask::Agent(ask)) => ask,
            other => panic!("{method}: {other:?}"),
        };
        let takes = json!({"type": "object", "properties": {"color": {"type": "string"}}});
        let tools = json!([
            {"name": "set_accent", "about": "Sets it.", "takes": takes, "reads": false},
            {"name": "see", "about": "Shows it.", "reads": true},
        ]);
        let offered = read("agents.offer", json!({"page": 3, "about": "A page.", "tools": tools}));
        let AgentAsk::Offer { page: 3, offer } = offered else {
            panic!("{offered:?}")
        };
        assert_eq!(offer.check(), Ok(()));
        assert_eq!(offer.tools[0].takes.clone().map(Json::from), Some(takes));
        assert!(offer.tools[1].reads && offer.tools[1].takes.is_none());
        assert_eq!(read("agents.found", json!({})), AgentAsk::Found {});
        let ask = |goes_on: Option<&str>| AgentAsk::Ask {
            page: 3,
            agent: "claude".into(),
            wish: "Make it warmer".into(),
            goes_on: goes_on.map(Into::into),
        };
        let params = json!({"page": 3, "agent": "claude", "wish": "Make it warmer"});
        assert_eq!(read("agents.ask", params), ask(None));
        let params = json!({"page": 3, "agent": "claude", "wish": "Make it warmer", "goesOn": "7-a"});
        assert_eq!(read("agents.ask", params), ask(Some("7-a")));
        assert_eq!(read("agents.read", json!({"work": 5})), AgentAsk::Read { work: 5 });
        assert_eq!(read("agents.stop", json!({"work": 5})), AgentAsk::Stop { work: 5 });
        for (method, params) in [
            ("agents.offer", json!({"page": 3, "about": "A page."})),
            ("agents.offer", json!({"about": "A page.", "tools": []})),
            ("agents.ask", json!({"page": 3, "agent": "claude"})),
            ("agents.steal", json!({})),
        ] {
            assert!(Ask::read(method, params).is_err(), "{method}");
        }
    }

    #[test]
    fn a_page_has_only_what_agents_can_work_with() {
        let tool = |name: &str| json!({"name": name, "about": "It does something."});
        let many = |count| (0..count).map(|nth| tool(&format!("tool_{nth}"))).collect::<Json>();
        assert_eq!(offer(&many(MOST_TOOLS)).check(), Ok(()));
        let long = "a".repeat(LONGEST_NAME);
        assert_eq!(offer(&json!([tool(&long)])).check(), Ok(()));
        let wrong = |tools: Json| match offer(&tools).check() {
            Err(Failure::Broken(why)) => why,
            other => panic!("{other:?}"),
        };
        assert!(wrong(many(0)).ends_with("and not 0"));
        assert!(wrong(many(MOST_TOOLS + 1)).ends_with("and not 33"));
        for name in ["", "See", "see it", "sée", "see\"it", &format!("{long}a")] {
            assert!(wrong(json!([tool(name)])).contains("small letters"), "{name}");
        }
        assert!(wrong(json!([tool("see"), tool("set"), tool("see")])).contains("two are called so"));
        assert!(wrong(json!([{"name": "see", "about": " "}])).contains("what it does"));
        for takes in [json!({}), json!({"type": "string"}), json!({"type": ["object"]})] {
            let tool = json!({"name": "see", "about": "It.", "takes": takes});
            assert!(wrong(json!([tool])).contains("no object"), "{takes}");
        }
        let taking = |name: &str| {
            let takes = json!({"type": "object", "properties": {name: {"type": "number"}}});
            json!([{"name": "see", "about": "It.", "takes": takes}])
        };
        for name in ["", "Größe", "font size", "a:b", &"a".repeat(65)] {
            assert!(wrong(taking(name)).contains("has names with something else"), "{name}");
        }
        assert_eq!(offer(&taking("Font_size-2.x")).check(), Ok(()));
    }

    #[test]
    fn agents_are_not_given_more_than_they_can_read() {
        let with = |length: usize| offer(&json!([{"name": "see", "about": "a".repeat(length)}]));
        // What stands around the text: both names, the brackets and that it changes something.
        let around = serde_json::to_vec(&("A page.", &with(1).tools)).expect("JSON").len() - 1;
        assert_eq!(with(MOST_TEXT - around).check(), Ok(()));
        let long = with(MOST_TEXT - around + 1).check();
        assert!(
            matches!(&long, Err(Failure::Broken(why)) if why.contains("102401 bytes")),
            "{long:?}"
        );
    }

    #[test]
    fn what_the_code_hears_is_as_the_module_glint_has_it() {
        let heard = Heard {
            said: vec![
                Said::Says { says: "Well".into() },
                Said::Does {
                    does: "see".into(),
                    input: json!({}),
                },
            ],
            end: None,
        };
        let written = json!({"said": [{"says": "Well"}, {"does": "see", "input": {}}], "end": null});
        assert_eq!(serde_json::to_value(heard).expect("JSON"), written);
        let end = End {
            id: "7-a".into(),
            text: "Done".into(),
        };
        assert_eq!(
            serde_json::to_value(end).expect("JSON"),
            json!({"id": "7-a", "text": "Done"})
        );
        let door = Door {
            command: r"C:\Glint\Glint.exe".into(),
            args: vec!["agent".into(), "studio".into()],
            here: vec!["Claude Code".into()],
        };
        let written = json!({"command": r"C:\Glint\Glint.exe", "args": ["agent", "studio"], "here": ["Claude Code"]});
        assert_eq!(serde_json::to_value(door).expect("JSON"), written);
    }

    #[test]
    fn what_a_tool_tells_can_have_pictures() {
        let told = |told| serde_json::from_value::<Told>(told);
        let plain = told(json!({"text": "It is blue"})).expect("it tells something");
        assert_eq!(
            (&*plain.text, plain.pictures.len(), plain.fails),
            ("It is blue", 0, false)
        );
        let seen = told(json!({
            "text": "Look", "fails": false,
            "pictures": [["image/png", 0, 5], ["image/jpeg", 5, 9], ["image/webp", 14, 1]],
        }));
        let pictures = vec![(Kind::Png, 0, 5), (Kind::Jpeg, 5, 9), (Kind::WebP, 14, 1)];
        assert_eq!(seen.expect("it tells something").pictures, pictures);
        assert!(told(json!({"text": "Look", "pictures": [["image/svg+xml", 0, 5]]})).is_err());
        assert!(told(json!({"pictures": []})).is_err());
    }
}
