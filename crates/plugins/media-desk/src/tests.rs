//! Walks through made-up videos, as the script went them: each is gone again here, with what ffmpeg and ffprobe said then. It
//! has to show the same pages, and to tell ffmpeg the same.

use crate::made::{Comes, Desk, film, may, picture, rows, sound, value_of};
use crate::{plugin, words};
use glint_plugin::test::walks::{self, Calls, bytes_of, difference};
use glint_plugin::test::{File, Page, Played, Started, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use glint_plugin::wire::Failure;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// The walks, packed with zlib.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// When each file was changed last.
const CHANGED: u64 = 1_760_000_000_000;

/// An argument without the number of a file that isn't whole yet: `D:\Films\~12 a.mp4`.
fn plain(arg: &str) -> String {
    let parts = arg.split_once("\\~").and_then(|(folder, rest)| {
        let (number, name) = rest.split_once(' ')?;
        number
            .bytes()
            .all(|digit| digit.is_ascii_digit())
            .then(|| format!("{folder}\\~ {name}"))
    });
    parts.unwrap_or_else(|| arg.to_owned())
}

struct Walk {
    window: Window,
    calls: Rc<RefCell<Calls>>,
    page: Option<Page>,
}

impl Walk {
    fn begin(walk: &Json) -> Self {
        let language = walk["language"].as_str().unwrap_or("en");
        let about = json!({ "language": language, "isRightToLeft": matches!(language, "ar" | "he") });
        let window = Window::open(plugin(), &may(), about);
        for (path, file) in walk["files"].as_object().into_iter().flatten() {
            let (text, size) = (file[0].as_str().unwrap_or_default(), file[1].as_u64().unwrap_or(0));
            let file = File::from(text).as_large_as(size).changed_at(CHANGED);
            window.around.files.borrow_mut().add(path, file);
        }
        let stored = walk["stored"].as_object().cloned().unwrap_or_default();
        window.glint.store.borrow_mut().extend(stored);
        let calls = Rc::<RefCell<Calls>>::default();
        // On some PCs there is only one of them, or none.
        let there: &[&str] = match walk["mode"].as_str() {
            Some("none") => &[],
            Some("half") => &["ffmpeg"],
            _ => &["ffmpeg", "ffprobe"],
        };
        for name in there.iter().copied() {
            let asked = Rc::clone(&calls);
            let plays =
                move |started: &Started, files: &RefCell<_>| answer_to(&mut asked.borrow_mut(), name, started, files);
            window.around.programs.borrow_mut().add(name, plays);
        }
        Self {
            window,
            calls,
            page: None,
        }
    }

    /// Does one step of the walk, and says where that isn't as it was.
    fn goes(&mut self, step: &Json) -> Option<String> {
        self.calls.replace(Calls::of(step));
        let does = &step["does"];
        let (page, call) = if does[0] == "run" {
            let paths: Vec<String> = serde_json::from_value(does[2].clone()).expect("paths");
            let paths: Vec<&str> = paths.iter().map(|path| &**path).collect();
            let page = self.window.begin(does[1].as_str().unwrap_or_default(), &paths);
            self.page = Some(page.clone());
            let number = page.number;
            (page, number)
        } else {
            let page = self.page.clone().expect("a page is open");
            let call = walks::goes(&self.window, &page, does);
            (page, call)
        };
        let wrong = walks::compares(&self.window, &page, call, step);
        let wrong = wrong.or_else(|| self.calls.borrow().wrong());
        let kept = Json::Object(self.window.glint.store.borrow().clone());
        wrong
            .or_else(|| {
                step.get("stored")
                    .and_then(|gold| difference(&kept, gold, "what is kept"))
            })
            .or_else(|| {
                let all = self.window.around.files.borrow().paths();
                let files: Vec<&String> = all.iter().filter(|path| path.contains('.')).collect();
                step.get("paths").and_then(|gold| {
                    let mut gold: Vec<String> = serde_json::from_value(gold.clone()).expect("paths");
                    gold.retain(|path| path.contains('.'));
                    gold.sort_by_key(|path| path.to_lowercase());
                    difference(&json!(files), &json!(gold), "the files")
                })
            })
    }
}

fn answer_to(
    calls: &mut Calls,
    program: &str,
    started: &Started,
    files: &RefCell<glint_plugin::test::Files>,
) -> Played {
    let args: Vec<String> = started.args.iter().map(|arg| plain(arg)).collect();
    let mut asked = json!({ "program": program, "args": args, "input": String::from_utf8_lossy(&started.input) });
    if !started.env.is_empty() {
        asked["env"] = json!(started.env);
    }
    let Some(call) = calls.answer(&asked) else {
        return Played {
            code: 1,
            ..Played::default()
        };
    };
    if let (Some(wrote), Some(path)) = (call["wrote"].as_str(), started.args.last()) {
        files.borrow_mut().writes(path, wrote.as_bytes());
    }
    Played {
        out: vec![bytes_of(&call["out"])],
        errors: bytes_of(&call["errors"]),
        code: call["code"].as_i64().unwrap_or(0),
    }
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let unpacked = unpack(WALKS, Wrapped::Zlib, MOST);
    let walks: Vec<Json> = serde_json::from_slice(&unpacked.bytes).expect("the walks");
    assert!(walks.len() > 50, "{} walks", walks.len());
    let mut wrong = Vec::new();
    for walk in &walks {
        let mut begun = Walk::begin(walk);
        for (number, step) in walk["steps"].as_array().into_iter().flatten().enumerate() {
            if let Some(why) = begun.goes(step) {
                wrong.push(format!("{}, step {number} {}: {why}", walk["seed"], step["does"]));
                break;
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} walks are others now:\n{}",
        wrong.len(),
        wrong.join("\n\n")
    );
}

#[test]
fn every_sentence_is_in_every_language() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}

/// As ffprobe 9 wrote it, of six seconds that `ffmpeg -f lavfi -i testsrc2 -f lavfi -i sine` made to look like a phone's.
const PHONE: &str = include_str!("gold/phone.json");

#[test]
fn a_phones_video_is_told_in_plain_names_and_copied_without_them() {
    let phone: Json = serde_json::from_str(PHONE).expect("what ffprobe said");
    let desk = Desk::with(&[("C:\\phone.mov", phone)], |_| Comes::Seconds(6.0));
    let page = desk.window.run("about", &["C:\\phone.mov"]);
    assert_eq!(
        (page.title(), page.fact("Length")),
        ("phone.mov".into(), json!("0:06.006"))
    );
    assert_eq!(
        rows(&page, 0),
        [
            json!([
                "Picture",
                "H.265",
                "1080 × 1920, 29.97 pictures a second, 10 bits, HLG",
                "3,865 kbit/s"
            ]),
            json!(["Sound", "AAC", "Mono, 44.1 kHz", "70 kbit/s"]),
        ]
    );
    assert_eq!(rows(&page, 1)[1], json!(["Place", "52.5163, 13.3777", "Place"]));
    assert!(page.says("It says where it was recorded"));
    page.press("Save a copy without tags");
    // Its H.265 has to keep the name by which Apple's players and Windows' know it.
    let asked = desk.asked.borrow();
    assert_eq!(
        (value_of(&asked[0], "-tag:v:0"), value_of(&asked[0], "-map_metadata:g")),
        ("hvc1", "-1")
    );
    assert_eq!(page.notices(), ["The file is made"]);
}

#[test]
fn after_a_stop_what_is_done_stays_and_only_the_rest_is_made() {
    let minute = film(&[picture(), sound()], 60.0);
    let files = ["C:\\a.mkv", "C:\\b.mkv", "C:\\c.mkv"];
    let desk = Desk::with(&files.map(|path| (path, minute.clone())), |_| Comes::Seconds(60.0));
    let page = desk.window.run("convert", &files);
    // The person stops it when the second one is half made.
    desk.window.glint.stops_at(61.0);
    let call = page.starts("Convert");
    let answer = || desk.window.glint.answered.borrow().get(&call).cloned();
    // ffmpeg can hold what it has written for a moment after it was ended.
    let is_there = || desk.paths().iter().any(|path| path.contains('~'));
    assert_eq!((answer(), is_there()), (None, true));
    desk.window.pass(400.0);
    assert_eq!((answer(), is_there()), (Some(Err(Failure::Cancelled)), false));
    let told = desk.window.glint.told.borrow().clone();
    let far: Vec<&Json> = told
        .iter()
        .filter(|(what, _)| what == "progress")
        .map(|(_, far)| far)
        .collect();
    let texts: Vec<&str> = far.iter().filter_map(|far| far["text"].as_str()).collect();
    assert_eq!(
        texts[texts.len() - 3..],
        ["a.mkv, 0:04 left", "b.mkv", "b.mkv, 0:02 left"]
    );
    assert!(page.says("1 of 3 files are made"), "{:?}", page.texts());
    assert_eq!(desk.paths(), ["C:\\a.mkv", "C:\\a.mp4", "C:\\b.mkv", "C:\\c.mkv"]);
    page.press("Convert");
    let asked = desk.asked.borrow();
    let made: Vec<&str> = asked.iter().map(|args| value_of(args, "-i")).collect();
    assert_eq!(made, ["C:\\a.mkv", "C:\\b.mkv", "C:\\b.mkv", "C:\\c.mkv"]);
    assert_eq!(page.notices(), ["3 files are made"]);
}

#[test]
fn a_part_stays_as_it_was_when_nobody_can_tell_what_it_would_begin_with() {
    let desk = Desk::with(&[("C:\\a.mp4", film(&[picture(), sound()], 60.0))], |_| {
        Comes::Seconds(60.0)
    });
    desk.keys.replace(vec![0, 8, 16]);
    let page = desk.window.run("cut", &["C:\\a.mp4"]);
    page.fill("from time", "10");
    let note = "Without loss, a video can only begin with certain pictures. This one begins at 0:08, 2 s earlier";
    assert!(page.says(note), "{:?}", page.texts());
    let before = page.blocks();
    desk.keys.borrow_mut().clear();
    let call = page.fills("from time", "20");
    let why = "It is broken, or only a part of it is there, as after a download that was cut off";
    assert_eq!(page.failed(call), why);
    assert_eq!(page.blocks(), before);
}

#[test]
fn nothing_is_cut_when_the_last_change_has_left_nothing() {
    let desk = Desk::with(&[("C:\\a.mp4", film(&[picture()], 60.0))], |_| Comes::Seconds(60.0));
    let page = desk.window.run("cut", &["C:\\a.mp4"]);
    page.fill("keeps", "rest");
    // All behind it is left, but there is no picture from which that could begin.
    page.fill("to time", "59");
    assert!(!page.can("Cut"));
    page.fill("to time", "0:30");
    page.fill("from time", "0:20");
    page.press("Cut");
    let asked = desk.asked.borrow();
    assert_eq!((asked.len(), value_of(&asked[0], "-c:v:0")), (1, "copy"));
}

#[test]
fn more_chapters_than_ffmpeg_can_be_told_of_are_lost_which_the_person_hears_before() {
    let mut book = film(&[sound()], 60.0);
    let chapters = (0..600).map(|at| {
        let time = |at: i32| format!("{}", f64::from(at) / 10.0);
        json!({ "start_time": time(at), "end_time": time(at + 1), "tags": { "title": format!("Page {at}") } })
    });
    book["chapters"] = chapters.collect();
    let desk = Desk::with(&[("C:\\a.m4b", book)], |_| Comes::Seconds(60.0));
    let page = desk.window.run("cut", &["C:\\a.m4b"]);
    let lost = "There are too many chapters for a new file. It gets none of them";
    assert!(page.says(lost));
    page.fill("to time", "10");
    assert!(!page.says(lost));
    page.fill("to time", "59");
    page.press("Cut");
    let asked = desk.asked.borrow();
    let cut = asked.last().expect("a cut");
    assert_eq!(value_of(cut, "-map_chapters"), "-1");
}

#[test]
fn a_broken_file_is_named_and_the_others_are_made() {
    let minute = film(&[picture(), sound()], 60.0);
    let files = [
        ("C:\\a.mkv", minute.clone()),
        ("C:\\b.mkv", json!("no video")),
        ("C:\\c.mkv", minute),
    ];
    let desk = Desk::with(&files, |args| match value_of(args, "-i") {
        "C:\\a.mkv" => Comes::Fault("[mp4 @ 0a1b] [x] It rains\nThen more"),
        _ => Comes::Seconds(20.0),
    });
    let page = desk.window.run("convert", &["C:\\a.mkv", "C:\\b.mkv", "C:\\c.mkv"]);
    page.press("Convert");
    let wrong: Vec<Json> = [rows(&page, 1), rows(&page, 2)].concat();
    let wrong: Vec<&str> = wrong.iter().filter_map(|row| row[1].as_str()).collect();
    assert_eq!(
        wrong,
        [
            "It is broken, or only a part of it is there, as after a download that was cut off",
            "ffmpeg can't do it: It rains",
            // ffmpeg doesn't say a word when a file ends too early.
            "Only 0:20 of 1:00 could be made. The file breaks off, as after a download that was cut off",
        ]
    );
    assert!(page.says("0 of 2 files are made"));
}

#[test]
fn without_ffmpeg_it_says_how_to_get_it() {
    let window = Window::open(plugin(), &may(), json!({}));
    window.around.files.borrow_mut().add("C:\\a.mp4", "a");
    let page = window.begin("about", &["C:\\a.mp4"]);
    assert_eq!(
        page.failed(page.number),
        "This needs ffmpeg. Glint's Settings have it under Tools, with one click"
    );
}
