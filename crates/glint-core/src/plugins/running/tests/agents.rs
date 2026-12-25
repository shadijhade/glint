//! The person's agents at work on a page: one that they have connected, and one that the code asks after a press. The code
//! has a process of its own in each of these, and so has the agent that is asked.

use super::*;
use crate::host::async_runtime::spawn_while_wanted;
use crate::plugins::agents::stand_in::Client;

impl Code {
    /// Has tools for agents on the page `page`. Gives how one gets to them, and who is there already.
    ///
    /// # Errors
    ///
    /// When Glint says no.
    pub(super) fn offers(&mut self, page: u64) -> Result<Json, Failure> {
        let tools = json!([
            {"name": "see", "about": "Shows how it is.", "reads": true},
            {"name": "set", "about": "Sets it.", "takes": {"type": "object"}},
        ]);
        let offer = json!({"page": page, "about": "It has colors.", "tools": tools});
        let door = self.ask("agents.offer", offer)?;
        let found = self.ask("agents.found", json!({}))?;
        Ok(json!(format!("{} {} {found}", door["args"][0], door["here"])))
    }

    /// Has the agent that `params` names do what they say, and shows all that comes of that.
    ///
    /// # Errors
    ///
    /// When Glint says no, or the agent can't.
    pub(super) fn asks_agent(&mut self, params: &Json) -> Result<Json, Failure> {
        let (page, fields) = (&params["page"], &params["fields"]);
        let ask = json!({"page": page, "agent": fields["agent"], "wish": fields["wish"]});
        let work = json!({"work": self.ask_and_serve("agents.ask", ask)?});
        let mut all = Vec::new();
        loop {
            let heard = self.ask_and_serve("agents.read", work.clone())?;
            all.extend(heard["said"].as_array().expect("a list").iter().map(Json::to_string));
            if !heard["end"].is_null() {
                all.push(heard["end"].to_string());
                self.tell("show", json!({"page": page, "shown": all.join("\n")}));
                return Ok(json!(null));
            }
        }
    }

    /// Has the agent do what `params` say, and fails as soon as that one has said something.
    ///
    /// # Errors
    ///
    /// When Glint says no, and in any case then.
    pub(super) fn asks_and_fails(&mut self, params: &Json) -> Result<Json, Failure> {
        let ask = json!({"page": params["page"], "agent": "stand-in", "wish": params["fields"]["wish"]});
        let work = self.ask_and_serve("agents.ask", ask)?;
        self.ask_and_serve("agents.read", json!({"work": work}))?;
        Err(Failure::Said("No more".into()))
    }

    /// As [`Self::ask`], and does meanwhile what agents want of the page.
    ///
    /// # Errors
    ///
    /// When Glint says no.
    fn ask_and_serve(&mut self, method: &str, params: Json) -> Result<Json, Failure> {
        self.asked += 1;
        let (id, method) = (self.asked, method.to_owned());
        self.say(Said::Call { id, method, params });
        loop {
            match self.next().expect("Glint is there").said {
                Said::Answer { id: of, answer } if of == id => return answer,
                Said::Call { id, method, params } => self.serves(id, &method, &params),
                _ => {}
            }
        }
    }

    /// Answers the call `id`: what a tool is used for, or who is here now.
    pub(super) fn serves(&mut self, id: u64, method: &str, params: &Json) {
        let answer = if method == "agents" {
            writeln!(io::stderr(), "here: {}", params["here"]).expect("Glint reads");
            Json::Null
        } else {
            json!({"text": format!("{} by {}", params["name"], params["agent"]), "pictures": [["image/webp", 0, 2]]})
        };
        let answer = Said::Answer { id, answer: Ok(answer) };
        let bytes: Arc<[u8]> = Arc::from(*b"hi");
        Message::with_bytes(answer, bytes)
            .write(&mut self.to)
            .expect("Glint reads");
    }
}

/// A plugin that may have to do with agents. `name` is one that no other test has.
fn played(name: &str) -> Played {
    let mut played = Played::new(&format!("{name}-{}", std::process::id()), "fine");
    played.may.push(Grant::Agents);
    played
}

impl Begun {
    /// The page of the command `offers` of a plugin, once it is there.
    fn offers(played: &Played) -> Self {
        let begun = played.run("offers");
        assert_eq!(begun.next(), Event::News);
        assert_eq!(
            begun.shown(),
            "\"agent\" [] [{\"id\":\"stand-in\",\"name\":\"Stand-in\"}]"
        );
        assert_eq!(begun.next(), Event::Done);
        begun
    }
}

/// A press that has the stand-in do what `wish` says.
fn asks(wish: &str) -> Press {
    let field = |id: &str, text: &str| (id.to_owned(), Held::Text(text.to_owned()));
    Press {
        press: "asks an agent".into(),
        fields: [field("agent", "stand-in"), field("wish", wish)].into(),
        ..Press::default()
    }
}

#[test]
fn an_agent_that_a_press_asks_has_the_tools_of_the_page() {
    let played = played("run-agent");
    let begun = Begun::offers(&played);
    let pressed = begun
        .session
        .press(asks("tools\nuses see\nuses steal {\"of\":\"all\"}\nends Done"));
    assert_eq!(block_on(pressed), Ok(()));
    let shown = [
        r#"{"says":"see set"}"#,
        r#"{"does":"see","input":{}}"#,
        r#"{"says":"\"see\" by \"Stand-in\", 1 pictures, false"}"#,
        r#"{"does":"steal","input":{"of":"all"}}"#,
        r#"{"says":"There is no tool \"steal\" now, 0 pictures, true"}"#,
        r#"{"id":"first","text":"Done"}"#,
    ];
    assert_eq!(begun.shown(), shown.join("\n"));
    // Its failure is that of the function that asked it.
    let failed = block_on(begun.session.press(asks("errs no key\nexits 1")));
    let why = "Stand-in isn't signed in. Open it once in a terminal and sign in.";
    assert_eq!(failed, Err(Stopped::Said(why.into())));
    let logged = log(&played.id).join("\n");
    assert!(
        logged.contains("here: [\"Stand-in\"]") && logged.contains("here: []"),
        "{logged}"
    );
}

#[test]
fn an_agent_that_the_person_has_connected_comes_and_goes() {
    let played = played("run-connected");
    let begun = Begun::offers(&played);
    let mut agent = Client::by_hand(&played.id);
    agent.begin("claude-code");
    // The door may have opened a moment after it looked.
    until(|| log(&played.id).join("\n").contains("here: [\"Claude Code\"]"));
    until(|| agent.tools() == ["see", "set"]);
    assert_eq!(
        agent.uses("set", &json!({})),
        "\"set\" by \"Claude Code\", 1 pictures, false"
    );
    drop(begun);
    let closed = "Studio isn't open in Glint. Ask the person to open it, and call this again., 0 pictures, true";
    until(|| agent.uses("set", &json!({})) == closed);
}

#[test]
fn the_code_hears_whether_its_page_is_seen() {
    let played = played("run-sight");
    let begun = Begun::offers(&played);
    for is_in_sight in [false, true] {
        begun.session.comes_into_sight(is_in_sight);
        let heard = format!("\"isInSight\":{is_in_sight}");
        until(|| {
            let log = log(&played.id);
            log.last()
                .is_some_and(|last| last.contains("told: sight") && last.contains(&heard))
        });
    }
}

/// Whatever the code says, as it isn't the one who pays.
#[test]
fn no_agent_works_that_the_person_did_not_ask() {
    let mut played = played("run-unasked");
    let at_once = played.run("asks at once");
    assert_eq!(at_once.next(), Event::News);
    assert!(at_once.shown().contains("a press on a button"), "{}", at_once.shown());
    let begun = Begun::offers(&played);
    let in_passing = Press {
        in_passing: true,
        ..asks("ends Done")
    };
    let refused = block_on(begun.session.press(in_passing));
    assert!(
        matches!(&refused, Err(Stopped::Broken(why)) if why.contains("a press on a button")),
        "{refused:?}"
    );
    // One without the right gets nowhere at all.
    played.id.push_str("-at-all");
    played.may.pop();
    let refused = played.run("offers").stopped();
    assert!(
        matches!(&refused, Stopped::Broken(why) if why.contains("\"may\"")),
        "{refused:?}"
    );
}

/// By the person, by a fault of the function that has asked it, and by the end of its page. What the agent has started
/// ends too, which has a file open here.
#[test]
fn an_agent_ends_with_all_that_it_started() {
    let played = played("run-agent-stops");
    let file = played.scratch.path().join("held.txt");
    let wish = format!("holds {}\nsays It is open\nhangs", file.display());
    let begins = |begun: &Begun| {
        let pressed = spawn_while_wanted(begun.session.press(asks(&wish)));
        until(|| file.exists());
        assert!(std::fs::remove_file(&file).is_err(), "somebody has it open");
        pressed
    };
    let begun = Begun::offers(&played);
    assert_eq!(begun.session.at_work(), None);
    let pressed = begins(&begun);
    assert_eq!(begun.session.at_work(), Some("Stand-in"));
    drop(pressed);
    until(|| std::fs::remove_file(&file).is_ok());
    until(|| begun.session.at_work().is_none());
    let fails = Press {
        press: "asks an agent and fails".into(),
        ..asks(&wish)
    };
    assert_eq!(
        block_on(begun.session.press(fails)),
        Err(Stopped::Said("No more".into()))
    );
    assert!(file.exists(), "it was at work");
    until(|| std::fs::remove_file(&file).is_ok());
    let pressed = begins(&begun);
    drop(begun);
    until(|| std::fs::remove_file(&file).is_ok());
    drop(pressed);
}
