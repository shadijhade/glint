//! Looks at small media of every kind, and goes through the pages as the script was gone through: both have to say the same.
//!
//! The media in `gold/media.z` are zeros but for what the readers look at, and each stands beside what the script said of it.

use crate::media::inspect::inspect;
use crate::media::types::Wanted;
use crate::{marks, plugin, reports, words};
use glint_plugin::js;
use glint_plugin::page::ui;
use glint_plugin::serve::{Plugin, Stay};
use glint_plugin::test::walks::{self, Walk, bytes_of, difference, sum_of};
use glint_plugin::test::{File, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use serde_json::{Value as Json, json};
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
                json!([cover.mime, bytes.len(), sum_of(bytes), cover.description])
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

/// Glint's issue 234: of the videos in a large folder only the first sixty had a badge.
#[test]
fn every_video_has_its_badge_and_a_large_folder_gives_them_in_parts() {
    let is_video = |medium: &&Medium| std::path::Path::new(&medium.name).extension() == Some("mp4".as_ref());
    let video = ALL.iter().find(is_video).expect("a video").bytes.as_slice();
    let add = |window: &Window, name: &str| {
        let path = format!("C:\\Videos\\{name}");
        window.around.files.borrow_mut().add(&path, File::of_bytes(video));
    };
    let whole = Window::open(plugin(), &may(), json!({}));
    for number in 0..200 {
        add(&whole, &format!("{number:03}.mp4"));
    }
    // All of them, and the folder.
    assert_eq!(whole.marks("badges", "C:\\Videos").expect("marks").len(), 201);

    // Without any time there is one more in each answer, and nothing to come after the last.
    let hurried = Plugin::default()
        .speaks(words::LANGUAGES)
        .marks_in_parts("badges", |folder, asks_again| {
            marks::marks_within(folder, asks_again, 0.0)
        });
    let window = Window::open(hurried, &may(), json!({}));
    for number in 0..3 {
        add(&window, &format!("part {number}.mp4"));
    }
    let names = |marks: serde_json::Map<String, Json>| marks.keys().cloned().collect::<Vec<String>>().join(" ");
    let parts: Vec<String> = (0..4)
        .map(|_| names(window.marks_so_far("badges", "C:\\Videos").expect("marks")))
        .collect();
    assert_eq!(
        parts,
        [
            "part 0.mp4 . *",
            "part 0.mp4 part 1.mp4 . *",
            "part 0.mp4 part 1.mp4 part 2.mp4 .",
            "part 0.mp4 part 1.mp4 part 2.mp4 .",
        ]
    );
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let media: BTreeMap<&str, &Medium> = ALL.iter().map(|medium| (medium.name.as_str(), medium)).collect();
    let bytes = |about: &Json| match about["media"].as_str() {
        Some(name) => media[name].bytes.clone(),
        None => bytes_of(about),
    };
    let wrong = walks::wrong(WALKS, |walk| Walk::begin(plugin(), &may(), walk, bytes));
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
