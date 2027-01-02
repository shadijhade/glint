//! Looks at small media of every kind, and goes through the pages as the script was gone through: both have to say the same.
//!
//! The media in `gold/media.z` are zeros but for what the readers look at, and each stands beside what the script said of it.

use crate::media::inspect::inspect;
use crate::media::types::Wanted;
use crate::{plugin, reports, words};
use glint_plugin::js;
use glint_plugin::page::ui;
use glint_plugin::serve::{Plugin, Stay};
use glint_plugin::test::walks::{difference, goes, tidied};
use glint_plugin::test::{File, Page, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The media, packed with zlib.
const MEDIA: &[u8] = include_bytes!("gold/media.z");

/// The walks through the pages, packed in the same way.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([{ "read": "shown" }, { "read": "chosen" }, { "read": "beside" }, { "write": "beside" }, { "plan": true }])
}

/// A file of every kind.
struct Medium {
    name: String,
    bytes: Vec<u8>,
    /// What the script says of it when somebody looks at it.
    whole: Json,
    /// What it says for a column.
    quick: Json,
}

/// One as it is packed: its name, its length, what isn't zero in it by where that is, and what the script says of it.
type Packed = (String, usize, Vec<(usize, String)>, Json, Json);

static ALL: LazyLock<Vec<Medium>> = LazyLock::new(|| {
    let unpacked = unpack(MEDIA, Wrapped::Zlib, MOST);
    let all: Vec<Packed> = serde_json::from_slice(&unpacked.bytes).expect("the media");
    let media = all.into_iter().map(|(name, length, parts, whole, quick)| {
        let mut bytes = vec![0; length];
        for (at, part) in parts {
            let part = js::from_base64(&part).expect("base64");
            bytes[at..at + part.len()].copy_from_slice(&part);
        }
        Medium {
            name,
            bytes,
            whole,
            quick,
        }
    });
    media.collect()
});

fn hash(bytes: &[u8]) -> u32 {
    let one = |hash: u32, byte: &u8| (hash ^ u32::from(*byte)).wrapping_mul(16_777_619);
    bytes.iter().fold(2_166_136_261, one)
}

/// A plugin whose page says what its file says of itself, as the script's was written down.
fn reader(is_quick: bool) -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("read", move |stay: Stay| async move {
            let wanted = Wanted {
                is_quick,
                has_cover: !is_quick,
                has_sidecars: false,
            };
            let report = inspect(&stay.item()?, wanted).await?;
            let own: Json = serde_json::from_str(&reports::json(&[&report], true)).expect("JSON");
            let cover = report.cover.as_ref().map(|cover| {
                let bytes = &cover.bytes;
                json!([cover.mime, bytes.len(), hash(bytes), cover.description])
            });
            let mut said = json!({ "report": own, "cover": cover });
            if !is_quick {
                said["text"] = reports::text(&report, true).into();
            }
            Ok(ui::view(move || ui::page(said.to_string(), Vec::new())))
        })
}

#[test]
fn every_kind_of_media_is_read_as_the_script_reads_it() {
    assert!(ALL.len() > 200, "{} files", ALL.len());
    let mut wrong = Vec::new();
    for is_quick in [false, true] {
        let window = Window::open(reader(is_quick), &may(), json!({}));
        for medium in ALL.iter() {
            let path = format!("C:\\Media\\{}", medium.name);
            let file = File::of_bytes(medium.bytes.as_slice());
            window.around.files.borrow_mut().add(&path, file);
            let page = window.run("read", &[&path]);
            let own: Json = serde_json::from_str(&page.title()).expect("JSON");
            let gold = if is_quick { &medium.quick } else { &medium.whole };
            if let Some(how) = difference(&own, gold, "it") {
                wrong.push(format!("{} (for a column: {is_quick}): {how}", medium.name));
            }
            page.close();
        }
    }
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Whether a button only closes the page, which Glint does by itself.
fn closes(window: &Window, page: &Page, label: &str) -> bool {
    let buttons = window.glint.buttons(page.number);
    buttons
        .iter()
        .any(|button| button["label"] == label && button["press"].is_null())
}

/// A text as Glint shows it where there is room for so many signs: with a sign in the place of what is left out.
fn shortened(text: &str, most: usize) -> String {
    let signs: Vec<char> = text.chars().collect();
    if signs.len() <= most {
        return text.to_owned();
    }
    let end = (most - 1) * 2 / 5;
    let begins: String = signs[..most - 1 - end].iter().collect();
    let ends: String = signs[signs.len() - end..].iter().collect();
    format!("{}…{}", begins.trim_end(), ends.trim_start())
}

/// Somebody who goes through the pages.
struct Walk {
    window: Window,
    page: Option<Page>,
    /// The numbers of the steps that they agree to, for each plan that they are shown.
    agreed: Vec<Vec<usize>>,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin(), &may(), about);
        let media: BTreeMap<&str, &Medium> = ALL.iter().map(|medium| (medium.name.as_str(), medium)).collect();
        for (path, about) in walk["files"].as_object().into_iter().flatten() {
            let mut file = match (about["media"].as_str(), about["text"].as_str()) {
                (Some(name), _) => File::of_bytes(media[name].bytes.as_slice()),
                (_, Some(text)) => File::from(text),
                _ => File::folder(),
            };
            file.modified = about["modified"].as_u64();
            file.is_online = about["isOnline"] == true;
            window.around.files.borrow_mut().add(path.trim_end_matches('\\'), file);
        }
        Self {
            window,
            page: None,
            agreed: serde_json::from_value(walk["agreed"].clone()).expect("numbers"),
        }
    }

    /// Does one step, and says where that isn't as it was with the script.
    fn goes(&mut self, step: &Json) -> Option<String> {
        let does = step["does"].as_array().expect("a step");
        let text = |at: usize| does.get(at).and_then(Json::as_str).unwrap_or_default();
        let number = |at: usize| usize::try_from(does[at].as_u64().unwrap_or(0)).unwrap_or(0);
        let paths: Vec<&str> = does.iter().skip(1).filter_map(Json::as_str).collect();
        let plans = self.window.around.plans.borrow().len();
        *self.window.around.agrees.borrow_mut() = self.agreed.get(plans).cloned();
        let begins = matches!(text(0), "inspect" | "compare" | "compat" | "organize" | "exportReport");
        if begins || matches!(text(0), "preview" | "columns" | "marks" | "place") {
            // Only one page is open at a time.
            if let Some(page) = self.page.take() {
                page.close();
            }
        }
        let call = match text(0) {
            "columns" => return self.columns(text(1), &step["came"]),
            "marks" => {
                let mut marks = self.window.marks("badges", text(1)).expect("the marks");
                for (name, mark) in &mut marks {
                    let most = if name == "." { 40 } else { 12 };
                    mark["text"] = shortened(mark["text"].as_str().unwrap_or_default(), most).into();
                }
                return difference(&Json::Object(marks), &step["came"], "the marks");
            }
            what if begins => self.shows(self.window.begin(what, &paths)),
            "preview" => self.shows(self.window.begin_preview("info", text(1))),
            "place" => self.shows(self.window.begin_place("workbench")),
            what => {
                let page = self.page.as_ref().expect("a page is open");
                if what == "press" && closes(&self.window, page, text(1)) {
                    page.close();
                    return None;
                }
                match what {
                    "tab" => page.goes_to(text(1)),
                    "drop" => page.drops(&paths),
                    "open" => page.list(text(1)).opening(number(2)),
                    "choose" => page.list(text(1)).choosing(text(2), number(3)),
                    _ => goes(&self.window, page, &step["does"]),
                }
            }
        };
        self.wrong_in(call, step)
    }

    fn shows(&mut self, page: Page) -> u64 {
        let number = page.number;
        self.page = Some(page);
        number
    }

    fn columns(&self, path: &str, came: &Json) -> Option<String> {
        let gold = came.as_object().cloned().unwrap_or_default();
        let names: Vec<&str> = gold.keys().map(String::as_str).collect();
        let values = self.window.columns(&names, &[path]).swap_remove(0);
        let own: Map<String, Json> = names.iter().map(|name| (*name).to_owned()).zip(values).collect();
        difference(&Json::Object(own), came, "the columns")
    }

    fn wrong_in(&self, call: u64, step: &Json) -> Option<String> {
        let (glint, around) = (&self.window.glint, &self.window.around);
        let page = self.page.as_ref().expect("a page is open");
        let failed = match glint.answered.borrow().get(&call).expect("it has ended") {
            Err(failure) if *failure != Failure::Cancelled => json!(page.failed(call).split('\n').next()),
            _ => Json::Null,
        };
        let told = glint.told.borrow();
        let of_page = |method: &str| {
            let own = told
                .iter()
                .filter(|(own, params)| own == method && params["page"] == page.number);
            own.map(|(_, params)| params.clone()).collect::<Vec<Json>>()
        };
        let is_open = glint.shown.borrow().contains_key(&page.number) && of_page("close").is_empty();
        let far = of_page("progress").into_iter().map(|mut far| {
            far.as_object_mut().and_then(|far| far.remove("page"));
            js::tidy(far)
        });
        let plans = around.plans.borrow();
        let plans = plans
            .iter()
            .map(|(title, steps)| json!({ "title": title, "steps": steps }));
        let (mut paths, mut own) = (around.files.borrow().paths(), Map::new());
        paths.sort_by(|one, other| js::order(one, other));
        own.insert("notices".into(), json!(page.notices()));
        own.insert("progress".into(), far.collect());
        own.insert("copied".into(), json!(*around.copied.borrow()));
        own.insert("opened".into(), json!(*around.opened.borrow()));
        own.insert("revealed".into(), json!(*around.revealed.borrow()));
        own.insert("plans".into(), plans.collect());
        own.insert("paths".into(), json!(paths));
        if is_open {
            own.insert("page".into(), tidied(&page.shown()));
        }
        difference(&failed, &step["failed"], "the failure")
            .or_else(|| difference(&json!(is_open), &step["isOpen"], "whether it is open"))
            .or_else(|| {
                own.iter().find_map(|(key, own)| {
                    let gold = step.get(key)?;
                    let gold = if key == "page" { &tidied(gold) } else { gold };
                    difference(own, gold, key)
                })
            })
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
