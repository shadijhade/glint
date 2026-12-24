//! What an agent and its MCP server say to each other (modelcontextprotocol.io): JSON-RPC 2.0, one message a line. The
//! server has tools and nothing else. They are those of a page that is open in Glint, and Glint does what they do.
//!
//! Here is what comes of each message. `worker` has the pipes that they go through.

use super::kept::Kept;
use super::lines::Line;
use super::pipe::{Answered, ToAgent, ToGlint};
use glint_model::plugins::Version;
use glint_model::plugins::agents::Tool;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};

/// The versions of the protocol in which all that is said here is the same, the newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The numbers that JSON-RPC has for what is wrong with a message.
const NO_JSON: i64 = -32_700;
const NO_MESSAGE: i64 = -32_600;
const NO_METHOD: i64 = -32_601;
const WRONG_PARAMS: i64 = -32_602;
/// One of those that everybody can have for their own.
const BUSY: i64 = -32_000;

/// The most that an agent waits for at once.
const MOST_WAITING: usize = 16;

/// The server of one agent.
#[derive(Debug)]
pub(super) struct Server {
    /// What there is of the plugin: what Glint says of it, or said last.
    kept: Kept,
    /// Whether Glint has started the agent, and so has told it already what the page is for.
    is_started: bool,
    glint: Glint,
    /// What the agent calls itself.
    name: String,
    /// Whether it wants to hear what is new.
    is_ready: bool,
    /// The tools that it knows. `None` when it doesn't know any, or knows that there are others now.
    known: Option<Vec<Tool>>,
    /// What it asked for that waits for Glint, with its own numbers for that.
    waiting: Vec<(Json, Asked)>,
    /// The calls that Glint is at: their numbers over there, and the agent's own.
    calls: Vec<(u64, Json)>,
    /// The number of the last one.
    last: u64,
}

/// Whether Glint is there, with a page that has something for agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glint {
    /// Nobody has looked yet.
    Unknown,
    /// Somebody looks.
    Sought,
    There,
    Away,
}

/// What an agent asks its server for.
#[derive(Debug)]
enum Asked {
    /// To begin, in this version of the protocol.
    Begin(String),
    /// What tools there are.
    Tools,
    /// To do something.
    Use { tool: String, input: Map<String, Json> },
}

/// What there is to do.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Deed {
    /// The agent is told this.
    Say(Json),
    /// Glint is.
    Tell(ToGlint),
    /// Glint is to be looked for at once, for the agent that calls itself so.
    Look(String),
}

/// A message of the agent.
#[derive(Deserialize)]
struct Message {
    id: Option<Json>,
    method: Option<String>,
    #[serde(default)]
    params: Json,
}

impl Server {
    /// The server of an agent that Glint `is_started`, or somebody else, while all that is known of the plugin is what is
    /// `kept`.
    pub(super) const fn new(kept: Kept, is_started: bool) -> Self {
        Self {
            kept,
            is_started,
            glint: Glint::Unknown,
            name: String::new(),
            is_ready: false,
            known: None,
            waiting: Vec::new(),
            calls: Vec::new(),
            last: 0,
        }
    }

    /// What comes of a `line` that the agent has written.
    pub(super) fn hear(&mut self, line: &Line) -> Vec<Deed> {
        let Line::Whole(line) = line else {
            return vec![wrong(&Json::Null, NO_JSON, "the line is too long")];
        };
        if line.trim_ascii().is_empty() {
            return Vec::new();
        }
        match serde_json::from_slice(line) {
            // One of the versions has more than one message in a line.
            Ok(Json::Array(all)) => all.into_iter().flat_map(|one| self.hear_one(one)).collect(),
            Ok(one) => self.hear_one(one),
            Err(error) => vec![wrong(&number_in(line), NO_JSON, &error.to_string())],
        }
    }

    fn hear_one(&mut self, message: Json) -> Vec<Deed> {
        let message = serde_json::from_value(message);
        let Ok(Message { id, method, params }) = message else {
            return vec![wrong(&Json::Null, NO_MESSAGE, "that is no message")];
        };
        match (id, method) {
            (Some(id @ (Json::String(_) | Json::Number(_))), Some(method)) => self.asked(id, &method, params),
            (None, Some(method)) => self.told(&method, &params),
            // An answer, though nothing was asked.
            (Some(_), None) => Vec::new(),
            _ => vec![wrong(&Json::Null, NO_MESSAGE, "that is no message")],
        }
    }

    /// The agent asks for what `method` is, with `params`, and has the number `id` for that.
    fn asked(&mut self, id: Json, method: &str, params: Json) -> Vec<Deed> {
        let asked = match method {
            "ping" => return vec![result(&id, json!({}))],
            "initialize" => {
                let client = &params["clientInfo"];
                let name = client["title"].as_str().or_else(|| client["name"].as_str());
                name.unwrap_or_default().clone_into(&mut self.name);
                Asked::Begin(params["protocolVersion"].as_str().unwrap_or_default().to_owned())
            }
            "tools/list" => Asked::Tools,
            "tools/call" => match used(params) {
                Some(asked) => asked,
                None => {
                    return vec![wrong(
                        &id,
                        WRONG_PARAMS,
                        "a call has a name, and an object as its arguments",
                    )];
                }
            },
            _ => return vec![wrong(&id, NO_METHOD, &format!("there is no method {method}"))],
        };
        if self.waiting.len() + self.calls.len() >= MOST_WAITING {
            return vec![wrong(&id, BUSY, "that is too much at once: wait for an answer first")];
        }
        let is_known = self.glint == Glint::There || self.glint == Glint::Away && !matches!(asked, Asked::Use { .. });
        if is_known {
            return vec![self.answer(id, asked)];
        }
        self.waiting.push((id, asked));
        if self.glint == Glint::Sought {
            return Vec::new();
        }
        self.glint = Glint::Sought;
        vec![Deed::Look(self.name.clone())]
    }

    /// The agent tells something, which it wants no answer to.
    fn told(&mut self, method: &str, params: &Json) -> Vec<Deed> {
        match method {
            "notifications/initialized" => {
                self.is_ready = true;
                self.news().into_iter().collect()
            }
            "notifications/cancelled" => {
                let id = &params["requestId"];
                self.waiting.retain(|(one, _)| one != id);
                let call = self.calls.iter().position(|(_, one)| one == id);
                let call = call.map(|at| self.calls.swap_remove(at).0);
                call.map(|id| Deed::Tell(ToGlint::Stop { id })).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// What comes of what Glint says.
    pub(super) fn hear_glint(&mut self, said: ToAgent) -> Vec<Deed> {
        match said {
            ToAgent::Offer { plugin, offer } => {
                (self.kept.name, self.kept.offer) = (plugin, offer);
                self.glint = Glint::There;
                let mut deeds = self.go_on();
                deeds.extend(self.news());
                deeds
            }
            ToAgent::Answer { id, answer } => {
                let call = self.calls.iter().position(|(one, _)| *one == id);
                let call = call.map(|at| self.calls.swap_remove(at).1);
                call.map(|id| answered(&id, answer)).into_iter().collect()
            }
        }
    }

    /// Glint isn't there, or not any more.
    pub(super) fn lose_glint(&mut self) -> Vec<Deed> {
        self.glint = Glint::Away;
        let mut deeds = self.go_on();
        let calls = std::mem::take(&mut self.calls);
        deeds.extend(calls.iter().map(|(_, id)| answered(id, self.closed())));
        deeds
    }

    /// Answers all that waited until it was certain whether Glint is there.
    fn go_on(&mut self) -> Vec<Deed> {
        let waiting = std::mem::take(&mut self.waiting);
        waiting.into_iter().map(|(id, asked)| self.answer(id, asked)).collect()
    }

    /// Answers what was `asked` with the number `id`, or has Glint do that.
    fn answer(&mut self, id: Json, asked: Asked) -> Deed {
        match asked {
            Asked::Begin(version) => {
                let version = VERSIONS.iter().find(|known| **known == version).unwrap_or(&VERSIONS[0]);
                let mut begun = json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": true } },
                    "serverInfo": {
                        "name": "glint",
                        "title": self.kept.name,
                        "version": Version::of_glint().to_string(),
                    },
                });
                if !self.is_started {
                    begun["instructions"] = self.about().into();
                }
                result(&id, begun)
            }
            Asked::Tools => {
                let tools: Vec<Json> = self.kept.offer.tools.iter().map(written).collect();
                self.known = Some(self.kept.offer.tools.clone());
                result(&id, json!({ "tools": tools }))
            }
            Asked::Use { tool, input } if self.glint == Glint::There => {
                self.last += 1;
                self.calls.push((self.last, id));
                Deed::Tell(ToGlint::Call {
                    id: self.last,
                    tool,
                    input,
                })
            }
            Asked::Use { .. } => answered(&id, self.closed()),
        }
    }

    /// That there are other tools than those that the agent knows, if it wants to hear that.
    fn news(&mut self) -> Option<Deed> {
        let is_new = self.known.as_ref().is_some_and(|known| *known != self.kept.offer.tools);
        (self.is_ready && is_new).then(|| {
            // It asks for them if it wants them, and hears it once until then.
            self.known = None;
            Deed::Say(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
        })
    }

    /// What the agent has to know before it begins.
    fn about(&self) -> String {
        let Kept { name, offer, .. } = &self.kept;
        if offer.tools.is_empty() {
            return format!("{name} isn't open in Glint. It has tools once the person has opened it.");
        }
        offer.about.clone()
    }

    /// What a tool says when there is no page that it is for.
    fn closed(&self) -> Answered {
        let name = &self.kept.name;
        Answered::failed(format!(
            "{name} isn't open in Glint. Ask the person to open it, and call this again."
        ))
    }
}

/// The number of what the agent asks in a `line` that can't be read, such as one with half of a character in it. It waits
/// for an answer with that number.
fn number_in(line: &[u8]) -> Json {
    #[derive(Deserialize)]
    struct Numbered {
        id: Json,
    }
    serde_json::from_slice(line).map_or(Json::Null, |Numbered { id }| id)
}

/// What a call of a tool with these `params` is for. `None` when they are none for one.
fn used(params: Json) -> Option<Asked> {
    let Json::Object(mut params) = params else {
        return None;
    };
    let input = match params.remove("arguments") {
        Some(Json::Object(input)) => input,
        Some(Json::Null) | None => Map::new(),
        Some(_) => return None,
    };
    let tool = params.get("name")?.as_str()?.to_owned();
    Some(Asked::Use { tool, input })
}

/// The longest answer of a tool that Claude Code gives the model as it is, in characters. It is more than Glint lets
/// through. Without a word of that, a shorter one would go to a file, which an agent without tools of its own can't read.
const MOST_TOLD: usize = 100_000;

/// `tool` as an agent hears of it.
fn written(tool: &Tool) -> Json {
    let mut takes = tool.takes.clone().unwrap_or_default();
    takes.entry("type").or_insert_with(|| "object".into());
    // Some agents want to hear that there is nothing in it.
    takes.entry("properties").or_insert_with(|| json!({}));
    json!({
        "name": tool.name,
        "description": tool.about,
        "inputSchema": takes,
        "annotations": { "readOnlyHint": tool.reads },
        "_meta": { "anthropic/maxResultSizeChars": MOST_TOLD },
    })
}

/// The answer to the call `id` of a tool.
fn answered(id: &Json, answer: Answered) -> Deed {
    let Answered { text, pictures, fails } = answer;
    let text = json!({ "type": "text", "text": text });
    let pictures = pictures.into_iter();
    let pictures = pictures.map(|(kind, data)| json!({ "type": "image", "data": data, "mimeType": kind }));
    let content: Vec<Json> = [text].into_iter().chain(pictures).collect();
    result(id, json!({ "content": content, "isError": fails }))
}

/// The answer to what was asked with the number `id`.
fn result(id: &Json, result: Json) -> Deed {
    let mut answer = json!({ "jsonrpc": "2.0", "id": id });
    // Not a copy: there can be pictures in it.
    answer["result"] = result;
    Deed::Say(answer)
}

/// That something is wrong with what was asked with the number `id`.
fn wrong(id: &Json, code: i64, why: &str) -> Deed {
    Deed::Say(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": why } }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::plugins::agents::{Kind, Offer};

    /// What a page has that these `tools` are of.
    fn offer(tools: &[&str]) -> Offer {
        let tool = |name: &&str| json!({"name": name, "about": format!("Does {name}."), "reads": *name == "see"});
        let tools: Vec<Json> = tools.iter().map(tool).collect();
        serde_json::from_value(json!({"about": "A page.", "tools": tools})).expect("an offer")
    }

    fn says(offer: Offer) -> ToAgent {
        let plugin = "Theme Studio".into();
        ToAgent::Offer { plugin, offer }
    }

    fn hears(server: &mut Server, message: &Json) -> Vec<Deed> {
        server.hear(&Line::Whole(message.to_string().into_bytes()))
    }

    fn call(id: impl Into<Json>, method: &str, params: &Json) -> Json {
        json!({"jsonrpc": "2.0", "id": id.into(), "method": method, "params": params})
    }

    /// What the agent is told, which is all that there is to do.
    fn said(deeds: Vec<Deed>) -> Json {
        match <[Deed; 1]>::try_from(deeds) {
            Ok([Deed::Say(said)]) => said,
            other => panic!("{other:?}"),
        }
    }

    /// A server whose agent has begun, while Glint is there with `tools`.
    fn begun(tools: &[&str]) -> Server {
        let mut server = Server::new(Kept::default(), false);
        let params = json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-code"}});
        assert_eq!(
            hears(&mut server, &call(0, "initialize", &params)),
            [Deed::Look("claude-code".into())]
        );
        said(server.hear_glint(says(offer(tools))));
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert_eq!(hears(&mut server, &ready), []);
        server
    }

    #[test]
    fn an_agent_begins_with_what_the_page_is_for() {
        let mut server = Server::new(Kept::default(), false);
        let client = json!({"name": "claude-code", "title": "Claude Code", "version": "2.1"});
        let params = json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client});
        let begins = hears(&mut server, &call("a", "initialize", &params));
        assert_eq!(begins, [Deed::Look("Claude Code".into())], "it waits for Glint");
        let answer = said(server.hear_glint(says(offer(&["see"]))));
        assert_eq!((&answer["id"], &answer["jsonrpc"]), (&json!("a"), &json!("2.0")));
        let begun = &answer["result"];
        assert_eq!(begun["protocolVersion"], "2025-06-18");
        assert_eq!(begun["capabilities"], json!({"tools": {"listChanged": true}}));
        assert_eq!(begun["serverInfo"]["title"], "Theme Studio");
        assert_eq!(begun["instructions"], "A page.");
    }

    #[test]
    fn an_agent_that_glint_started_knows_what_the_page_is_for() {
        let mut server = Server::new(Kept::default(), true);
        // A version that nobody knows here gets the newest that is.
        hears(
            &mut server,
            &call(1, "initialize", &json!({"protocolVersion": "2031-01-01"})),
        );
        let answer = said(server.hear_glint(says(offer(&["see"]))));
        assert_eq!(answer["result"]["protocolVersion"], VERSIONS[0]);
        assert!(answer["result"].get("instructions").is_none());
    }

    #[test]
    fn the_tools_are_those_of_the_page() {
        let mut server = begun(&["see", "set"]);
        let list = said(hears(&mut server, &call(1, "tools/list", &json!({}))));
        let nothing = json!({"type": "object", "properties": {}});
        let see = json!({
            "name": "see", "description": "Does see.", "inputSchema": nothing, "annotations": {"readOnlyHint": true},
            "_meta": {"anthropic/maxResultSizeChars": 100_000},
        });
        assert_eq!(list["result"]["tools"][0], see);
        assert_eq!(list["result"]["tools"][1]["annotations"]["readOnlyHint"], false);
        let takes = json!({"type": "object", "properties": {"color": {"type": "string"}}, "required": ["color"]});
        let tool = json!({"name": "set", "about": "Sets it.", "takes": takes});
        let tool: Tool = serde_json::from_value(tool).expect("a tool");
        assert_eq!(written(&tool)["inputSchema"], takes);
    }

    #[test]
    fn a_tool_is_used_in_glint_and_its_answer_goes_back() {
        let mut server = begun(&["see", "set"]);
        let uses = json!({"name": "set", "arguments": {"color": "blue"}});
        let asked = hears(&mut server, &call("one", "tools/call", &uses));
        let input = Map::from_iter([("color".to_owned(), json!("blue"))]);
        let tool = "set".to_owned();
        assert_eq!(asked, [Deed::Tell(ToGlint::Call { id: 1, tool, input })]);
        let asked = hears(&mut server, &call(7, "tools/call", &json!({"name": "see"})));
        let (tool, input) = ("see".to_owned(), Map::new());
        assert_eq!(asked, [Deed::Tell(ToGlint::Call { id: 2, tool, input })]);
        // The second is done first.
        let answer = Answered {
            text: "Look".into(),
            pictures: vec![(Kind::Png, "aGk=".into())],
            fails: false,
        };
        let seen = said(server.hear_glint(ToAgent::Answer { id: 2, answer }));
        let content = json!([
            {"type": "text", "text": "Look"},
            {"type": "image", "data": "aGk=", "mimeType": "image/png"},
        ]);
        assert_eq!(
            seen,
            json!({"jsonrpc": "2.0", "id": 7, "result": {"content": content, "isError": false}})
        );
        let answer = Answered::failed("There is no blue");
        let failed = said(server.hear_glint(ToAgent::Answer { id: 1, answer }));
        assert_eq!(
            (&failed["id"], &failed["result"]["isError"]),
            (&json!("one"), &json!(true))
        );
        // Nobody waits for one that is told twice.
        let answer = Answered::default();
        assert_eq!(server.hear_glint(ToAgent::Answer { id: 1, answer }), []);
    }

    #[test]
    fn an_agent_can_give_up_a_call() {
        let mut server = begun(&["see"]);
        hears(&mut server, &call(5, "tools/call", &json!({"name": "see"})));
        let cancels = |id: i32| json!({"method": "notifications/cancelled", "params": {"requestId": id}});
        assert_eq!(hears(&mut server, &cancels(4)), []);
        assert_eq!(hears(&mut server, &cancels(5)), [Deed::Tell(ToGlint::Stop { id: 1 })]);
        let answer = Answered::default();
        assert_eq!(server.hear_glint(ToAgent::Answer { id: 1, answer }), []);
        // One that waits for Glint is given up as well.
        server.lose_glint();
        hears(&mut server, &call(6, "tools/call", &json!({"name": "see"})));
        assert_eq!(hears(&mut server, &cancels(6)), []);
        assert_eq!(server.lose_glint(), []);
    }

    #[test]
    fn without_glint_an_agent_has_what_there_was_last() {
        let kept = Kept {
            name: "Theme Studio".into(),
            offer: offer(&["see"]),
            asked: None,
        };
        let mut server = Server::new(kept, false);
        hears(&mut server, &call(1, "initialize", &json!({})));
        let begun = said(server.lose_glint());
        assert_eq!(begun["result"]["instructions"], "A page.");
        let list = said(hears(&mut server, &call(2, "tools/list", &json!({}))));
        assert_eq!(list["result"]["tools"][0]["name"], "see");
        // For a call somebody looks again, and once for all that wait.
        let look = Deed::Look(String::new());
        assert_eq!(
            hears(&mut server, &call(3, "tools/call", &json!({"name": "see"}))),
            [look]
        );
        assert_eq!(hears(&mut server, &call(4, "tools/call", &json!({"name": "see"}))), []);
        let answers = server.lose_glint();
        assert_eq!(answers.len(), 2);
        let answer = said(vec![answers.into_iter().next_back().expect("two of them")]);
        let text = "Theme Studio isn't open in Glint. Ask the person to open it, and call this again.";
        assert_eq!(answer["id"], 4);
        assert_eq!(
            answer["result"],
            json!({"content": [{"type": "text", "text": text}], "isError": true})
        );
    }

    #[test]
    fn a_plugin_that_was_never_open_says_so() {
        let kept = Kept {
            name: "Theme Studio".into(),
            ..Kept::default()
        };
        let mut server = Server::new(kept, false);
        hears(&mut server, &call(1, "initialize", &json!({})));
        let begun = said(server.lose_glint());
        let about = begun["result"]["instructions"].as_str().expect("a text");
        assert!(about.starts_with("Theme Studio isn't open in Glint."), "{about}");
        let list = said(hears(&mut server, &call(2, "tools/list", &json!({}))));
        assert_eq!(list["result"], json!({"tools": []}));
    }

    #[test]
    fn an_agent_hears_once_that_there_are_other_tools() {
        let mut server = begun(&["see"]);
        assert_eq!(server.hear_glint(says(offer(&["set"]))), [], "it hasn't asked for any");
        hears(&mut server, &call(1, "tools/list", &json!({})));
        assert_eq!(server.hear_glint(says(offer(&["set"]))), [], "they are the same");
        let news = json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"});
        assert_eq!(said(server.hear_glint(says(offer(&["see", "set"])))), news);
        assert_eq!(server.hear_glint(says(offer(&["see"]))), [], "it knows that already");
        let list = said(hears(&mut server, &call(2, "tools/list", &json!({}))));
        assert_eq!(list["result"]["tools"].as_array().map(Vec::len), Some(1));
        // The page is closed, and its tools stay what they were.
        assert_eq!(server.lose_glint(), []);
        assert_eq!(said(server.hear_glint(says(offer(&[])))), news);
    }

    #[test]
    fn a_call_ends_when_the_page_is_closed() {
        let mut server = begun(&["see"]);
        hears(&mut server, &call(5, "tools/call", &json!({"name": "see"})));
        let answer = said(server.lose_glint());
        assert_eq!((&answer["id"], &answer["result"]["isError"]), (&json!(5), &json!(true)));
        assert_eq!(server.lose_glint(), []);
    }

    #[test]
    fn whatever_an_agent_writes_has_an_answer_or_none() {
        let mut server = begun(&["see"]);
        let code = |deeds| said(deeds)["error"]["code"].as_i64();
        let line = |text: &str| Line::Whole(text.into());
        assert_eq!(code(server.hear(&Line::TooLong)), Some(NO_JSON));
        assert_eq!(code(server.hear(&line("{"))), Some(NO_JSON));
        assert_eq!(code(server.hear(&line("\u{FEFF}{}"))), Some(NO_JSON));
        let half = said(server.hear(&line(r#"{"id":7,"method":"tools/call","params":{"name":"\ud83c"}}"#)));
        assert_eq!((&half["id"], &half["error"]["code"]), (&json!(7), &json!(NO_JSON)));
        for wrong in [
            "5",
            "null",
            "{}",
            "{\"id\":true,\"method\":\"ping\"}",
            "{\"method\":5}",
            "[[]]",
        ] {
            assert_eq!(code(server.hear(&line(wrong))), Some(NO_MESSAGE), "{wrong}");
        }
        for unknown in ["resources/list", "server/discover", "", "tools"] {
            let answer = said(hears(&mut server, &call(1, unknown, &json!({}))));
            assert_eq!(answer["error"]["code"], NO_METHOD, "{unknown}");
        }
        for params in [
            json!({}),
            json!([]),
            json!(null),
            json!("see"),
            json!(["see", {}]),
            json!({"name": "see", "arguments": [1]}),
        ] {
            let answer = said(hears(&mut server, &call(1, "tools/call", &params)));
            assert_eq!(answer["error"]["code"], WRONG_PARAMS);
        }
        for quiet in [
            "",
            " \r",
            "[]",
            "{\"id\":1,\"result\":{}}",
            "{\"method\":\"notifications/cancelled\"}",
        ] {
            assert_eq!(server.hear(&line(quiet)), [], "{quiet}");
        }
        assert_eq!(
            said(hears(&mut server, &call(9, "ping", &json!(null))))["result"],
            json!({})
        );
        let both = json!([call(1, "ping", &json!({})), call(2, "ping", &json!({}))]);
        assert_eq!(hears(&mut server, &both).len(), 2);
    }

    #[test]
    fn an_agent_waits_for_so_much_and_no_more() {
        let mut server = begun(&["see"]);
        let see = |id: usize| call(id, "tools/call", &json!({"name": "see"}));
        for id in 0..MOST_WAITING {
            assert!(matches!(&hears(&mut server, &see(id))[..], [Deed::Tell(_)]));
        }
        let answer = said(hears(&mut server, &see(MOST_WAITING)));
        assert_eq!(answer["error"]["code"], BUSY);
        assert_eq!(said(hears(&mut server, &call(99, "ping", &json!({}))))["id"], 99);
    }
}
