//! The person's own agents: what a page has for them to work with, and what one of them does when it is asked.

use super::fault::{Done, Fault, Stop};
use super::now::{self, ask, even_so};
use super::run::{self, Later};
use super::schema::{check_schema, wrong_in};
use super::talk::{Answered, Going};
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;

/// The most tools that a page offers, and the most bytes of all that agents read of them. Glint takes no more.
const MOST_TOOLS: usize = 32;
const MOST_TEXT: usize = 100 << 10;

/// The most bytes of the text in an answer. Of a longer one an agent gets only a part.
const MOST_ANSWER: usize = 60_000;

/// The most bytes of the pictures in an answer. In base64 and with the text they fit into one line for the agent.
const MOST_PICTURES: usize = 5 << 20;

/// What a tool gives the agent: a text, and pictures that it can look at, each the bytes of a PNG, a JPEG or a WebP.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Told {
    /// What it says.
    pub text: String,
    /// What it shows.
    pub pictures: Vec<Vec<u8>>,
}

impl From<String> for Told {
    fn from(text: String) -> Self {
        Self {
            text,
            pictures: Vec::new(),
        }
    }
}

/// Who calls a tool.
#[derive(Debug, Clone)]
pub struct Caller {
    /// The agent, as Glint says it.
    pub agent: Json,
    /// Stops when the agent doesn't wait for the tool any more.
    pub signal: Stop,
}

/// What a tool does.
type DoesTool = Rc<dyn Fn(Json, Caller) -> Going<Done<Told>>>;

/// Something that an agent can do on a page.
#[derive(Clone)]
pub struct Tool {
    /// What agents call it: up to 48 small letters, digits and _.
    pub name: String,
    /// What it does, for the agent.
    pub about: String,
    /// What it takes, as a JSON schema of an object.
    pub takes: Option<Json>,
    /// Whether it only reads: it changes nothing then.
    pub reads: bool,
    does: DoesTool,
}

impl Tool {
    /// A tool that `does` something with what an agent gives it.
    pub fn new<F>(
        name: &str,
        about: impl Into<String>,
        takes: Option<Json>,
        does: impl Fn(Json, Caller) -> F + 'static,
    ) -> Self
    where
        F: Future<Output = Done<Told>> + 'static,
    {
        Self {
            name: name.to_owned(),
            about: about.into(),
            takes,
            reads: false,
            does: Rc::new(move |input, caller| Box::pin(does(input, caller))),
        }
    }

    /// One that only reads.
    #[must_use]
    pub fn reads(mut self) -> Self {
        self.reads = true;
        self
    }

    /// Has it do what it does.
    pub fn call(&self, input: Json, caller: Caller) -> Going<Done<Told>> {
        (self.does)(input, caller)
    }

    /// One that is called the same and takes the same, and does what `other` makes of what this one does.
    #[must_use]
    pub fn instead<F, G>(self, other: impl FnOnce(Self) -> G) -> Self
    where
        F: Future<Output = Done<Told>> + 'static,
        G: Fn(Json, Caller) -> F + 'static,
    {
        let does = other(self.clone());
        Self {
            does: Rc::new(move |input, caller| Box::pin(does(input, caller))),
            ..self
        }
    }
}

/// What a page offers to agents.
pub struct Offer {
    tools: HashMap<String, Tool>,
    /// What is called when other agents are here.
    pub changes: Option<Rc<dyn Fn(Json) -> Going<Done>>>,
    /// Who is here, as Glint last said it.
    pub here: RefCell<Option<Json>>,
}

/// What the pages offer, by their numbers.
pub type Offers = Rc<RefCell<HashMap<u64, Rc<Offer>>>>;

thread_local! {
    /// What the pages offer. [`super::serve::Served`] has the same.
    static OFFERS: RefCell<Offers> = RefCell::default();
}

/// From now on `offers` is what the pages offer.
pub fn connect(offers: Offers) {
    OFFERS.with(|held| *held.borrow_mut() = offers);
}

/// Offers `tools` to the agents that the person has connected, on the page that somebody looks at. `about` tells them
/// what the page is for, and `changes` is called with who is here whenever that changes. The answer says how agents
/// get here, and who is here now.
///
/// # Errors
///
/// When a tool isn't one, or Glint doesn't take them.
pub async fn offer<F>(about: &str, tools: Vec<Tool>, changes: Option<impl Fn(Json) -> F + 'static>) -> Done<Json>
where
    F: Future<Output = Done> + 'static,
{
    let number = now::page()?;
    let written = tools.iter().map(written_of).collect::<Done<Vec<Json>>>()?;
    check_offer(about, &written)?;
    // Glint wouldn't hear of what a function offers that was stopped, and agents go on with what there was before.
    now::check()?;
    let offers = OFFERS.with(|offers| Rc::clone(&offers.borrow()));
    let is_first = !offers.borrow().contains_key(&number);
    // It is here before Glint has it, as an agent may call a tool at once.
    let offer = Rc::new(Offer {
        tools: tools.into_iter().map(|tool| (tool.name.clone(), tool)).collect(),
        changes: changes.map(|changes| {
            let changes: Rc<dyn Fn(Json) -> Going<Done>> = Rc::new(move |here| Box::pin(changes(here)));
            changes
        }),
        here: RefCell::new(None),
    });
    offers.borrow_mut().insert(number, Rc::clone(&offer));
    let params = json!({ "page": number, "about": about, "tools": written });
    let mut answer = ask("agents.offer", params).await?.answer;
    // Another agent may have come or gone since, and `changes` was told of that.
    let told = offer.here.borrow().clone().filter(|_| is_first);
    if let (Some(told), Some(answer)) = (told, answer.as_object_mut())
        && !told.is_null()
    {
        answer.insert("here".into(), told);
    }
    Ok(answer)
}

/// The agents that the person has on this computer, as Glint finds them.
///
/// # Errors
///
/// When Glint can't say.
pub async fn found() -> Done<Json> {
    Ok(ask("agents.found", json!({})).await?.answer)
}

/// A tool as Glint gets it: all but its function.
fn written_of(tool: &Tool) -> Done<Json> {
    let Tool {
        name,
        about,
        takes,
        reads,
        ..
    } = tool;
    let is_name = (1..=48).contains(&name.len())
        && name
            .bytes()
            .all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'_');
    if !is_name {
        return Err(Fault::broken(format!(
            "A tool can't be called \"{name}\": it has up to 48 small letters, digits and _"
        )));
    }
    if about.trim().is_empty() {
        return Err(Fault::broken(format!("The tool \"{name}\" doesn't say what it does")));
    }
    let mut written = Map::new();
    written.insert("name".into(), json!(name));
    written.insert("about".into(), json!(about));
    if let Some(takes) = takes {
        let at = format!("{name}.takes");
        check_schema(takes, &at)?;
        // Some agents take no tool at all when one of them has a choice there.
        if takes.get("type").and_then(Json::as_str) != Some("object") || takes.get("enum").is_some() {
            return Err(Fault::broken(format!(
                "{at}: it has to be {{ type: \"object\", properties: {{ … }} }}"
            )));
        }
        // Nor one with something else in the name of what it takes, and nobody is told of that.
        let is_key = |key: &str| {
            (1..=64).contains(&key.len())
                && key
                    .bytes()
                    .all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, b'_' | b'.' | b'-'))
        };
        let properties = takes.get("properties").and_then(Json::as_object);
        if let Some(odd) = properties.and_then(|properties| properties.keys().find(|key| !is_key(key))) {
            return Err(Fault::broken(format!(
                "{at}: \"{odd}\" can't be a name there: it has up to 64 letters of a to z, digits, _, . and -"
            )));
        }
        written.insert("takes".into(), takes.clone());
    }
    written.insert("reads".into(), json!(reads));
    Ok(Json::Object(written))
}

fn check_offer(about: &str, tools: &[Json]) -> Done {
    if tools.is_empty() || tools.len() > MOST_TOOLS {
        let count = tools.len();
        return Err(Fault::broken(format!(
            "A page offers 1 to {MOST_TOOLS} tools, and not {count}"
        )));
    }
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool.get("name").and_then(Json::as_str))
        .collect();
    let twice = names
        .iter()
        .enumerate()
        .find(|(at, name)| names.iter().position(|other| other == *name) != Some(*at));
    if let Some((_, twice)) = twice {
        return Err(Fault::broken(format!("Two tools are called \"{twice}\"")));
    }
    let length = json!([about, tools]).to_string().len();
    if length > MOST_TEXT {
        return Err(Fault::broken(format!(
            "{length} bytes of what agents read about the tools: there can be {MOST_TEXT}"
        )));
    }
    Ok(())
}

/// Has a tool that is `offered` do what an agent calls it for, and gives what Glint tells the agent. What the agent
/// did wrong is no error of the studio's, so that is an answer too.
///
/// # Errors
///
/// When the tool fails, or gives more than an agent can take.
pub async fn used(offered: Option<Rc<Offer>>, params: &Json, signal: &Stop) -> Done<Answered> {
    let name = params.get("name").and_then(Json::as_str).unwrap_or_default();
    let input = params.get("input").cloned().unwrap_or(Json::Null);
    let tool = offered.as_ref().and_then(|offered| offered.tools.get(name));
    let wrong = match tool {
        Some(tool) => wrong_in(tool.takes.as_ref().unwrap_or(&json!({})), &input),
        None => format!("There is no tool \"{name}\" now"),
    };
    let Some(tool) = tool.filter(|_| wrong.is_empty()) else {
        return Ok(Answered::of(json!({ "text": wrong, "pictures": [], "fails": true })));
    };
    let caller = Caller {
        agent: params.get("agent").cloned().unwrap_or(Json::Null),
        signal: signal.clone(),
    };
    let Told { text, pictures } = (tool.does)(input, caller).await?;
    if text.len() > MOST_ANSWER {
        let length = text.len();
        return Err(Fault::broken(format!(
            "{length} bytes of text for an agent: there can be {MOST_ANSWER}"
        )));
    }
    let mut bytes = Vec::new();
    let mut places = Vec::new();
    for picture in &pictures {
        places.push(json!([kind_of(picture)?, bytes.len(), picture.len()]));
        bytes.extend_from_slice(picture);
    }
    if bytes.len() > MOST_PICTURES {
        let length = bytes.len();
        return Err(Fault::broken(format!(
            "{length} bytes of pictures for an agent: there can be {MOST_PICTURES}"
        )));
    }
    Ok(Answered {
        answer: json!({ "text": text, "pictures": places }),
        bytes: bytes.into(),
    })
}

/// Which kind of picture these bytes are.
fn kind_of(bytes: &[u8]) -> Done<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        return Ok("image/png");
    }
    if bytes.starts_with(b"\xff\xd8\xff") {
        return Ok("image/jpeg");
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Ok("image/webp");
    }
    Err(Fault::broken("An agent can only look at a PNG, a JPEG or a WebP"))
}

/// An agent at work. It begins at once, while Glint knows that the person has pressed something.
#[derive(Clone)]
pub struct Asked {
    held: Rc<AskedHeld>,
}

struct AskedHeld {
    /// All that it has said and done so far, and whether that is all.
    said: RefCell<Vec<Json>>,
    is_over: Cell<bool>,
    /// Whom to tell of more.
    waits: Later<()>,
    /// What it ends with, or why it failed.
    end: Later<Done<Json>>,
    stops: Stop,
}

/// Has the `agent` do what the `wish` says. With `goes_on` it goes on with the talk that has this id.
#[must_use]
pub fn asked(agent: &Json, wish: &str, goes_on: Option<&Json>) -> Asked {
    let held = Rc::new(AskedHeld {
        said: RefCell::default(),
        is_over: Cell::new(false),
        waits: Later::new(),
        end: Later::new(),
        stops: Stop::new(),
    });
    let call = now::call().map(|call| (*call).clone()).unwrap_or_default();
    let signals: Vec<Stop> = call.signal.iter().cloned().chain([held.stops.clone()]).collect();
    let works = Rc::clone(&held);
    let mut params = Map::new();
    params.insert("agent".into(), agent.clone());
    params.insert("wish".into(), json!(wish));
    if let Some(goes_on) = goes_on {
        params.insert("goesOn".into(), goes_on.clone());
    }
    let within = now::Call {
        signal: Some(Stop::any(&signals)),
        ..call
    };
    // Glint begins one only while the function runs that the person has called with a press.
    run::spawn_at_once(now::within(within, async move {
        let end = works.works(params).await;
        works.is_over.set(true);
        works.waits.wake();
        works.end.give(end);
    }));
    Asked { held }
}

impl AskedHeld {
    async fn works(&self, mut params: Map<String, Json>) -> Done<Json> {
        // A tool that waits for an agent would keep all others waiting, and with them that agent.
        if !now::call().is_some_and(|call| call.is_press) {
            return Err(Fault::broken(
                "that is for a function after a press on a button, and not for a tool",
            ));
        }
        params.insert("page".into(), json!(now::page()?));
        // Not given up halfway: an agent that nobody knows of would go on by itself.
        let work = even_so(ask("agents.ask", Json::Object(params))).await?.answer;
        loop {
            let read = ask("agents.read", json!({ "work": work })).await;
            let answer = match read {
                Ok(answered) => answered.answer,
                Err(fault) => {
                    let stops = even_so(ask("agents.stop", json!({ "work": work })));
                    run::spawn(async move {
                        let _ = stops.await;
                    });
                    return Err(fault);
                }
            };
            if let Some(said) = answer.get("said").and_then(Json::as_array) {
                self.said.borrow_mut().extend(said.iter().cloned());
            }
            self.waits.wake();
            if let Some(end) = answer.get("end").filter(|end| !end.is_null()) {
                return Ok(end.clone());
            }
        }
    }
}

impl Asked {
    /// What it has said or done as number `at`, once it has. `None` when it ended before it came so far.
    pub async fn said(&self, at: usize) -> Option<Json> {
        loop {
            if let Some(said) = self.held.said.borrow().get(at) {
                return Some(said.clone());
            }
            if self.held.is_over.get() {
                return None;
            }
            let waits = self.held.waits.clone();
            std::future::poll_fn(|context| {
                let has_more = self.held.said.borrow().len() > at || self.held.is_over.get();
                if has_more {
                    return std::task::Poll::Ready(());
                }
                waits.poll_taken(context)
            })
            .await;
        }
    }

    /// What it ends with.
    ///
    /// # Errors
    ///
    /// Why it failed, or [`Fault::Stopped`].
    pub async fn end(&self) -> Done<Json> {
        self.held.end.seen().await
    }

    /// Stops it.
    pub fn stop(&self) {
        self.held.stops.stop();
    }

    /// Whether this is the very same as the `other`.
    #[must_use]
    pub fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.held, &other.held)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, takes: Option<Json>) -> Tool {
        Tool::new(name, "Says it back", takes, |input, _| async move {
            match input.get("say").and_then(Json::as_str) {
                Some("picture") => Ok(Told {
                    text: "Look".into(),
                    pictures: vec![b"\x89PNG..".to_vec(), b"RIFF0000WEBP".to_vec()],
                }),
                Some("gif") => Ok(Told {
                    text: "Look".into(),
                    pictures: vec![b"GIF89a".to_vec()],
                }),
                Some(said) => Ok(Told::from(said.to_owned())),
                None => Err(Fault::Said("Nothing to say".into())),
            }
        })
    }

    #[test]
    fn a_tool_is_written_for_glint_unless_it_is_none() {
        let takes = json!({"type": "object", "properties": {"say": {"type": "string"}}});
        assert_eq!(
            written_of(&tool("say_back", Some(takes.clone())).reads()),
            Ok(json!({"name": "say_back", "about": "Says it back", "takes": takes, "reads": true}))
        );
        assert!(written_of(&tool("Say", None)).is_err());
        assert!(written_of(&tool("say", Some(json!({"type": "string"})))).is_err());
        assert!(written_of(&tool("say", Some(json!({"type": "object", "properties": {"a b": {}}})))).is_err());
        let two = [json!({"name": "a"}), json!({"name": "a"})];
        assert_eq!(
            check_offer("About", &two),
            Err(Fault::broken("Two tools are called \"a\""))
        );
        assert!(check_offer("About", &[]).is_err());
        assert_eq!(
            check_offer("About", &[json!({"name": "a"}), json!({"name": "b"})]),
            Ok(())
        );
    }

    #[test]
    fn a_tool_answers_the_agent_also_with_what_it_did_wrong() {
        run::stand_still(0.0);
        let takes = json!({"type": "object", "properties": {"say": {"type": "string"}}, "required": ["say"]});
        let offer = Rc::new(Offer {
            tools: [("say".to_owned(), tool("say", Some(takes)))].into(),
            changes: None,
            here: RefCell::new(None),
        });
        let ends = Rc::new(RefCell::new(Vec::new()));
        for (name, input) in [
            ("say", json!({"say": "hello"})),
            ("say", json!({})),
            ("sing", json!({})),
            ("say", json!({"say": "picture"})),
            ("say", json!({"say": "gif"})),
        ] {
            let (offer, ends) = (Rc::clone(&offer), Rc::clone(&ends));
            run::spawn(async move {
                let params = json!({"name": name, "input": input, "agent": {"id": 1}});
                let end = used(Some(offer), &params, &Stop::new()).await;
                ends.borrow_mut().push(end);
            });
        }
        run::until_idle();
        let ends = ends.borrow();
        assert_eq!(ends[0], Ok(Answered::of(json!({"text": "hello", "pictures": []}))));
        let fails = |text: &str| Ok(Answered::of(json!({"text": text, "pictures": [], "fails": true})));
        assert_eq!(ends[1], fails("say: this is missing"));
        assert_eq!(ends[2], fails("There is no tool \"sing\" now"));
        assert_eq!(
            ends[3]
                .as_ref()
                .map(|answered| (&answered.answer, answered.bytes.len())),
            Ok((
                &json!({"text": "Look", "pictures": [["image/png", 0, 6], ["image/webp", 6, 12]]}),
                18
            ))
        );
        assert!(matches!(&ends[4], Err(Fault::Broken(_))));
    }
}
