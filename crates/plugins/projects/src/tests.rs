//! Walks through made-up folders and repositories, as the script went them: each is gone again here. It has to show the same
//! pages at each moment, to ask Git the same, and to keep the same.

use crate::{plugin, words};
use glint_plugin::js;
use glint_plugin::run;
use glint_plugin::test::walks::{difference, goes, tidied};
use glint_plugin::test::{File, Page, Played, Started, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the plugin may do, as its `plugin.json` says it.
pub(crate) fn may() -> Json {
    json!([{ "read": "picked" }, { "read": "chosen" }, { "plan": true }, { "run": ["git"] }])
}

/// What Git knows of each repository, by the paths of their folders.
type Repositories = Rc<RefCell<BTreeMap<String, Json>>>;

/// The texts of a list, each with an end as Git writes it where the names can have anything in them.
fn ended(texts: impl Iterator<Item = String>) -> Played {
    let mut all = Vec::new();
    for text in texts {
        all.extend_from_slice(text.as_bytes());
        all.push(0);
    }
    Played {
        out: vec![all],
        ..Played::default()
    }
}

fn failed(code: i64, text: &str, errors: &str) -> Played {
    Played {
        errors: errors.as_bytes().to_vec(),
        code,
        ..Played::from(text)
    }
}

/// What a made-up Git says to these arguments.
pub(crate) fn git_says(repositories: &BTreeMap<String, Json>, started: &Started) -> Played {
    let has = |arg: &str| started.args.iter().any(|own| own == arg);
    if has("--version") {
        return "git version 2.56.1.windows.2\n".into();
    }
    let folder = format!("{}\\", started.folder.as_deref().unwrap_or_default());
    let is_around = |path: &str| folder.to_lowercase().starts_with(&format!("{path}\\").to_lowercase());
    // Of several around a folder, it is in the innermost one.
    let around = repositories.iter().filter(|(path, _)| is_around(path));
    let Some((around, repository)) = around.max_by_key(|(path, _)| path.encode_utf16().count()) else {
        let none = "fatal: not a git repository (or any of the parent directories): .git\n";
        return failed(128, "", none);
    };
    let texts = |key: &str| {
        let texts = repository[key].as_array().cloned().unwrap_or_default();
        texts.into_iter().filter_map(|text| text.as_str().map(str::to_owned))
    };
    if let Some(refusal) = repository["refusal"].as_str()
        && !has("rev-parse")
    {
        return failed(128, "", refusal);
    }
    if let Some(fails) = repository["fails"].as_str()
        && has(fails)
    {
        let code = if fails == "ls-files" { 1 } else { 128 };
        return failed(code, "half\0", "fatal: it failed\n");
    }
    if has("rev-parse") {
        return "true\n".into();
    }
    if has("config") {
        let has_none = repository["settings"] == json!([]);
        return if has_none {
            failed(1, "", "")
        } else {
            ended(texts("settings"))
        };
    }
    if has("status") {
        return ended(texts("status"));
    }
    if has("rev-list") {
        return format!("{}\n", repository["ahead"]).as_str().into();
    }
    assert!(has("ls-files"), "nobody knows {:?}", started.args);
    let below = folder.get(around.len() + 1..).unwrap_or_default().replace('\\', "/");
    let below = below.trim_start_matches('/').to_lowercase();
    let kept = texts("keeps").filter(|file| file.to_lowercase().starts_with(&below));
    ended(kept.map(|file| file.get(below.len()..).unwrap_or_default().to_owned()))
}

/// What Glint was asked to start, as the walks have it: what somebody would type, where, and with which environment.
fn written(params: &Json) -> String {
    let args = params["args"].as_array().into_iter().flatten().filter_map(Json::as_str);
    let command: Vec<&str> = params["program"].as_str().into_iter().chain(args).collect();
    let mut parts = vec![command.join(" ")];
    parts.extend(params["folder"].as_str().map(str::to_owned));
    let mut env: Vec<String> = params["env"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| format!("{key},{}", value.as_str().unwrap_or_default()))
        .collect();
    env.sort();
    if !env.is_empty() {
        parts.push(env.join(" "));
    }
    parts.join(" | ")
}

/// A file as the walks have it.
pub(crate) fn file_of(about: &Json) -> File {
    let mut file = about["data"].as_str().map_or_else(File::folder, File::from);
    file.modified = about["modified"].as_u64();
    file.is_link = about["isLink"] == true;
    file.is_online = about["isOnline"] == true;
    file.fails = about["fails"].as_str().map(str::to_owned);
    file
}

struct Walk {
    window: Window,
    /// Whether Git is on the PC.
    has_git: bool,
    repositories: Repositories,
    page: Option<Page>,
    /// The calls that haven't ended yet, in the order in which they were begun.
    calls: Vec<u64>,
    /// Which steps of each plan the person agreed to.
    agreed: Vec<Vec<usize>>,
    /// How much was asked and told before this step.
    asked: usize,
    told: usize,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin(), &may(), about);
        run::stand_still(walk["now"].as_f64().expect("a time"));
        let mut files = window.around.files.borrow_mut();
        for (path, file) in walk["files"].as_object().into_iter().flatten() {
            files.add(path, file_of(file));
        }
        for path in walk["picked"].as_array().into_iter().flatten().filter_map(Json::as_str) {
            files.pick(path);
        }
        drop(files);
        let stored = walk["stored"].as_object().cloned().unwrap_or_default();
        window.glint.store.borrow_mut().extend(stored);
        let picks: Vec<Option<String>> = serde_json::from_value(walk["picks"].clone()).expect("folders");
        window.around.picks.borrow_mut().extend(picks);
        let repositories: BTreeMap<String, Json> =
            serde_json::from_value(walk["repositories"].clone()).expect("repositories");
        let repositories = Rc::new(RefCell::new(repositories));
        let mut programs = window.around.programs.borrow_mut();
        programs.are_held = true;
        if walk["hasGit"] == true {
            let repositories = Rc::clone(&repositories);
            programs.add("git", move |started, _| git_says(&repositories.borrow(), started));
        }
        drop(programs);
        Self {
            window,
            has_git: walk["hasGit"] == true,
            repositories,
            page: None,
            calls: Vec::new(),
            agreed: serde_json::from_value(walk["agreed"].clone()).expect("numbers"),
            asked: 0,
            told: 0,
        }
    }

    /// Does one step of the walk, and says where that isn't as it was.
    fn goes(&mut self, step: &Json) -> Option<String> {
        let does = &step["does"];
        let text = |at: usize| does[at].as_str().unwrap_or_default();
        let plans = self.window.around.plans.borrow().len();
        *self.window.around.agrees.borrow_mut() = Some(self.agreed.get(plans).cloned().unwrap_or_default());
        match text(0) {
            "search" => {
                let (_, found) = self.window.search("search", text(1)).expect("what was found");
                return difference(&json!(found), &step["found"], "what is found");
            }
            "add" => {
                let file = json!({ "data": text(2), "modified": does[3] });
                self.window.around.files.borrow_mut().add(text(1), file_of(&file));
                return None;
            }
            "remove" => {
                self.window.around.files.borrow_mut().remove(text(1));
                return None;
            }
            "repository" => {
                self.repositories
                    .borrow_mut()
                    .insert(text(1).to_owned(), does[2].clone());
                return None;
            }
            "Projects" => {
                let page = self.window.begin_place("projects");
                self.shows(page);
            }
            "Free up space…" => {
                let paths = does.as_array().into_iter().flatten().skip(1).filter_map(Json::as_str);
                let page = self.window.begin("freeUp", &paths.collect::<Vec<&str>>());
                self.shows(page);
            }
            "close" => self.page.as_ref().expect("a page is open").close(),
            "lets" => {
                let mut parts = text(1).split(" | ");
                let (command, folder) = (parts.next().unwrap_or_default(), parts.next());
                assert!(self.window.lets_in(folder, command, usize::MAX), "{command}");
            }
            _ => {
                let page = self.page.as_ref().expect("a page is open");
                self.calls.push(goes(&self.window, page, does));
            }
        }
        self.wrong_in(step)
    }

    fn shows(&mut self, page: Page) {
        self.calls.push(page.number);
        self.page = Some(page);
        self.told = 0;
    }

    /// How each of the calls ended, or that it goes on. Those that have ended are over with this.
    fn ends(&mut self) -> Json {
        let page = self.page.as_ref().expect("a page is open");
        let answered = self.window.glint.answered.borrow();
        let end_of = |call: &u64| match answered.get(call) {
            None => json!("goes on"),
            Some(Err(failure)) if *failure != Failure::Cancelled => json!(page.failed(*call).split('\n').next()),
            Some(_) => Json::Null,
        };
        let ends = self.calls.iter().map(end_of).collect();
        self.calls.retain(|call| !answered.contains_key(call));
        ends
    }

    fn wrong_in(&mut self, step: &Json) -> Option<String> {
        let ends = self.ends();
        let (glint, page) = (&self.window.glint, self.page.as_ref().expect("a page is open"));
        let asked = glint.asked.borrow();
        // One that isn't on the PC was never begun.
        let is_begun = |(method, _): &&(String, Json)| self.has_git && method == "run.start";
        let started = asked.iter().skip(self.asked).filter(is_begun);
        let mut started: Vec<String> = started.map(|(_, params)| written(params)).collect();
        started.sort();
        self.asked = asked.len();
        let told = glint.told.borrow();
        let own = told
            .iter()
            .filter(|(method, params)| method == "progress" && params["page"] == page.number);
        let progress: Vec<Json> = own
            .skip(self.told)
            .map(|(_, params)| {
                let mut far: Map<String, Json> = params.as_object().cloned().unwrap_or_default();
                far.remove("page");
                js::tidy(Json::Object(far))
            })
            .collect();
        self.told += progress.len();
        let gold = |key: &str| step.get(key).cloned().unwrap_or(json!([]));
        let plans = self.window.around.plans.borrow();
        let plans = plans
            .iter()
            .map(|(title, steps)| json!({ "title": title, "steps": steps }));
        let same = |own: &Json, gold: &Json, what: &str| difference(&tidied(own), &tidied(gold), what);
        let kept = Json::Object(glint.store.borrow().clone());
        let changed = |key: &str, own: Json, what: &str| step.get(key).and_then(|gold| same(&own, gold, what));
        difference(&ends, &step["ends"], "how it ended")
            .or_else(|| difference(&json!(started), &gold("asked"), "what Git is asked"))
            .or_else(|| same(&json!(progress), &gold("progress"), "what is under way"))
            .or_else(|| changed("page", page.shown(), "page"))
            .or_else(|| changed("stored", kept, "what is kept"))
            .or_else(|| changed("plans", plans.collect(), "the plans"))
            .or_else(|| changed("opened", json!(*self.window.around.opened.borrow()), "what is opened"))
    }
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let unpacked = unpack(WALKS, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 20, "{} walks", walks.len());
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

/// A window with two projects, each in a folder that is picked, and with a Git that says this of the one in `D:\Code`. What it
/// says waits until the test lets it come.
fn two_folders(shop: Json) -> Window {
    let window = Window::open(plugin(), &may(), json!({}));
    let mut files = window.around.files.borrow_mut();
    for path in [
        "D:\\Code\\shop\\go.mod",
        "D:\\Code\\shop\\.git\\HEAD",
        "D:\\Code\\shop\\vendor\\modules.txt",
        "\\\\nas\\share\\Cargo.toml",
        "\\\\nas\\share\\target\\app.exe",
    ] {
        files.add(path, path);
    }
    for path in ["D:\\Code", "\\\\nas\\share"] {
        files.pick(path);
    }
    drop(files);
    let repositories = BTreeMap::from([("D:\\Code\\shop".to_owned(), shop)]);
    let mut programs = window.around.programs.borrow_mut();
    programs.are_held = true;
    programs.add("git", move |started, _| git_says(&repositories, started));
    drop(programs);
    window
}

/// Lets all come that Git has to say, until it isn't asked anything more.
fn lets_all(window: &Window) {
    let mut seen = 0;
    loop {
        let asked = window.glint.asked.borrow().clone();
        let started: Vec<&Json> = asked
            .iter()
            .skip(seen)
            .filter(|(method, _)| method == "run.start")
            .map(|(_, params)| params)
            .collect();
        if started.is_empty() {
            return;
        }
        seen = asked.len();
        for params in started {
            let command = written(params);
            let mut parts = command.split(" | ");
            let (command, folder) = (parts.next().unwrap_or_default(), parts.next());
            window.lets_in(folder, command, usize::MAX);
        }
    }
}

fn names(page: &Page) -> Vec<Json> {
    let blocks = page.blocks();
    let rows = blocks
        .iter()
        .filter_map(|block| block["table"]["rows"].as_array())
        .flatten();
    rows.map(|row| row[0].clone()).collect()
}

#[test]
fn a_folder_can_be_taken_off_the_list_while_it_is_looked_through() {
    let window = two_folders(json!({ "status": ["# branch.head main"], "settings": [], "keeps": [] }));
    let page = window.begin_place("projects");
    window.lets("git --version", usize::MAX);
    assert_eq!(names(&page), ["shop", "share"]);
    page.press("Folders…");
    let removes = page.list("table").choosing("Remove from the list", 0);
    lets_all(&window);
    // What was under way goes on with the other folder, and nobody hears of an error.
    for call in [page.number, removes] {
        assert!(
            matches!(window.glint.answered.borrow().get(&call), Some(Ok(_))),
            "{call}"
        );
    }
    assert_eq!(names(&page), ["share"]);
    let kept = window.kept("projects");
    assert_eq!(
        kept.as_object().map(|kept| kept.keys().collect::<Vec<_>>()),
        Some(vec![&"\\\\nas\\share".to_owned()])
    );
}

#[test]
fn what_is_in_a_repository_that_git_does_not_know_as_one_is_left_out() {
    // That is what it says of one whose files are damaged, in which `vendor` can well be kept.
    let refusal = "fatal: not a git repository (or any of the parent directories): .git\n";
    let window = two_folders(json!({ "refusal": refusal }));
    let page = window.begin_place("projects");
    lets_all(&window);
    page.press("Free up space…");
    assert_eq!(names(&page), ["share"]);
    assert!(
        page.says("Git can't read these projects, so they are left out. “git status” there says why: D:\\Code\\shop")
    );
}

#[test]
fn what_lies_at_the_top_of_a_share_is_a_project_too() {
    let window = two_folders(json!({ "status": ["# branch.head main"], "settings": [], "keeps": [] }));
    let page = window.begin_place("projects");
    lets_all(&window);
    let kept = window.kept("projects");
    let share = &kept["\\\\nas\\share"][0];
    assert_eq!(
        (&share["path"], &share["kinds"]),
        (&json!("\\\\nas\\share"), &json!(["Rust"]))
    );
    page.press("Free up space…");
    assert_eq!(names(&page), ["D:\\Code\\shop", "\\\\nas\\share"]);
}
