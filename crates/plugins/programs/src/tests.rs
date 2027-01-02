//! Walks over a made-up PC, as the script went them: each is gone again here, with what winget and Scoop wrote then. It has to show
//! the same pages at each moment, and to tell both the same.

use crate::{plugin, words};
use glint_plugin::test::walks::{bytes_of, difference, goes, tidied};
use glint_plugin::test::{File, Files, Page, Played, Started, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the plugin may do, as its `plugin.json` says it.
pub(crate) fn may() -> Json {
    json!([{ "run": ["winget", "scoop"] }, { "write": "picked" }, { "read": "picked" }])
}

/// What a program that runs is going to say, by the command that began it.
type Says = Rc<RefCell<BTreeMap<String, Json>>>;

/// What the programs on the PC say: what is noted in `says`.
fn plays(name: &'static str, says: &Says) -> impl FnMut(&Started, &RefCell<Files>) -> Played + use<> {
    let says = Rc::clone(says);
    move |started, files| {
        let command = [&[name.to_owned()], &*started.args].concat().join(" ");
        let said = says.borrow_mut().remove(&command).expect("what it says");
        if let (Some(wrote), Some(path)) = (said["wrote"].as_str(), started.args.get(2)) {
            files.borrow_mut().writes(path, wrote.as_bytes());
        }
        Played {
            out: said["out"].as_array().into_iter().flatten().map(bytes_of).collect(),
            errors: bytes_of(&said["errors"]),
            code: said["code"].as_i64().unwrap_or(0),
        }
    }
}

/// Whether winget or Scoop change something with this command.
fn is_bit_by_bit(command: &str) -> bool {
    let looks = [
        "winget list",
        "winget show",
        "winget export",
        "winget search",
        "winget upgrade --include-unknown",
        "scoop export",
        "scoop status",
        "scoop search",
        "scoop info",
    ];
    !looks.iter().any(|look| command.starts_with(look))
}

struct Walk {
    window: Window,
    /// Which of both are on the PC.
    has: Vec<Json>,
    says: Says,
    page: Option<Page>,
    /// The call that hasn't ended yet, if there is one.
    call: Option<u64>,
    /// What both were told until now. The first command has the number 1.
    begun: Vec<String>,
    /// The commands that were stopped, as nobody wants to know any more what they say: when winget fails at one of two
    /// questions. The script let them run.
    stopped: Vec<String>,
    /// How much was asked and told before this step.
    asked: usize,
    told: usize,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin(), &may(), about);
        for (path, file) in walk["files"].as_object().into_iter().flatten() {
            let file = File::of_bytes(bytes_of(&file["text"]));
            window.around.files.borrow_mut().add(path, file);
        }
        window
            .glint
            .store
            .borrow_mut()
            .extend(walk["stored"].as_object().cloned().unwrap_or_default());
        let picks: Vec<Option<String>> = serde_json::from_value(walk["picks"].clone()).expect("folders");
        window.around.picks.borrow_mut().extend(picks);
        let says = Says::default();
        let mut programs = window.around.programs.borrow_mut();
        programs.are_held = true;
        let mut has = Vec::new();
        for name in ["winget", "scoop"] {
            if walk["has"][name] == true {
                has.push(json!(name));
                programs.add(name, plays(name, &says));
            }
        }
        drop(programs);
        Self {
            window,
            has,
            says,
            page: None,
            call: None,
            begun: Vec::new(),
            stopped: Vec::new(),
            asked: 0,
            told: 0,
        }
    }

    /// Does one step of the walk, and says where that isn't as it was.
    fn goes(&mut self, step: &Json) -> Option<String> {
        let does = &step["does"];
        match does[0].as_str() {
            Some("place") => {
                let page = self.window.begin_place("programs");
                self.call = Some(page.number);
                self.page = Some(page);
            }
            Some("lets") => self.lets(does[1].as_str().unwrap_or_default(), &step["says"]),
            _ => {
                let page = self.page.as_ref().expect("a page is open");
                self.call = Some(goes(&self.window, page, does));
            }
        }
        self.wrong_in(step)
    }

    /// Lets a program go on that was begun with this `command`. One that does something says it bit by bit.
    fn lets(&mut self, command: &str, said: &Json) {
        if let Some(at) = self.stopped.iter().position(|stopped| stopped == command) {
            self.stopped.remove(at);
            return;
        }
        for said in said.as_array().into_iter().flatten() {
            self.says.borrow_mut().insert(command.to_owned(), said.clone());
        }
        let later = [" (goes on)", " (ends)"];
        let plain = later.iter().find_map(|end| command.strip_suffix(end));
        let parts = if is_bit_by_bit(command) { 1 } else { usize::MAX };
        assert!(self.window.lets(plain.unwrap_or(command), parts), "{command}");
    }

    /// The commands that were begun in this step.
    fn begun(&mut self) -> Vec<String> {
        let asked = self.window.glint.asked.borrow();
        let before = self.begun.len();
        for (method, params) in asked.iter().skip(self.asked) {
            // One that isn't on the PC was never begun.
            if method == "run.start" && self.has.contains(&params["program"]) {
                let args = params["args"].as_array().into_iter().flatten().filter_map(Json::as_str);
                let command: Vec<&str> = params["program"].as_str().into_iter().chain(args).collect();
                self.begun.push(command.join(" "));
            } else if method == "run.stop" {
                let number = params["run"].as_u64().and_then(|number| usize::try_from(number).ok());
                self.stopped.push(self.begun[number.expect("a number") - 1].clone());
            }
        }
        self.asked = asked.len();
        self.begun.split_at(before).1.to_vec()
    }

    fn wrong_in(&mut self, step: &Json) -> Option<String> {
        let begun = self.begun();
        let (glint, page) = (&self.window.glint, self.page.as_ref().expect("a page is open"));
        let end = self.call.and_then(|call| glint.answered.borrow().get(&call).cloned());
        let goes_on = self.call.is_some() && end.is_none();
        let failed = match (&end, self.call) {
            (Some(Err(failure)), Some(call)) if *failure != Failure::Cancelled => {
                json!(page.failed(call).split('\n').next())
            }
            _ => Json::Null,
        };
        if end.is_some() {
            self.call = None;
        }
        let told = glint.told.borrow();
        let progress = told
            .iter()
            .skip(self.told)
            .filter(|(method, _)| method == "progress")
            .map(|(_, params)| &params["text"]);
        let progress: Vec<&Json> = progress.collect();
        self.told = told.len();
        let gold = |key: &str| step.get(key).cloned().unwrap_or(json!([]));
        let gold_progress: Vec<Json> = gold("progress")
            .as_array()
            .into_iter()
            .flatten()
            .map(|far| far["text"].clone())
            .collect();
        let kept = Json::Object(glint.store.borrow().clone());
        let files = || {
            let files = self.window.around.files.borrow();
            let own = files
                .paths()
                .into_iter()
                .filter(|path| path.starts_with("C:\\Out\\") && path.contains('.'));
            own.map(|path| (path.clone(), json!(String::from_utf8_lossy(&files.bytes(&path)))))
                .collect::<Json>()
        };
        difference(&failed, &step["failed"], "the failure")
            .or_else(|| {
                difference(
                    &json!(goes_on),
                    &json!(step["goesOn"] == true),
                    "whether it goes on still",
                )
            })
            .or_else(|| difference(&json!(begun), &gold("asked"), "what winget and Scoop are told"))
            .or_else(|| difference(&json!(progress), &json!(gold_progress), "what is under way"))
            .or_else(|| difference(&json!(page.notices()), &gold("notices"), "the notices"))
            .or_else(|| difference(&tidied(&page.shown()), &tidied(&step["page"]), "page"))
            .or_else(|| {
                step.get("stored")
                    .and_then(|gold| difference(&kept, gold, "what is kept"))
            })
            .or_else(|| {
                step.get("files")
                    .and_then(|gold| difference(&files(), gold, "the files"))
            })
    }
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let unpacked = unpack(WALKS, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 30, "{} walks", walks.len());
    let mut wrong = Vec::new();
    for walk in &walks {
        let mut own = Walk::begin(walk);
        for (number, step) in walk["steps"].as_array().into_iter().flatten().enumerate() {
            if let Some(how) = own.goes(step) {
                wrong.push(format!("walk {}, step {number} {}: {how}", walk["seed"], step["does"]));
                break;
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} walks:\n{}",
        wrong.len(),
        walks.len(),
        wrong.join("\n\n")
    );
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
