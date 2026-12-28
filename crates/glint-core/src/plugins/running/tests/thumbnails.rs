//! What the code draws for a file in the list, and what is kept of that.

use super::*;
use crate::plugins::thumbnails::{Drawer, There};
use crate::thumbs::{ThumbFrom, Thumbnail};
use glint_model::entries::attr::OFFLINE;
use glint_win::files::set_attributes;
use std::path::Path;

/// How many pixels the code is asked for.
const ASKED: u32 = 256;

impl Code {
    /// Answers the call `id` for a thumbnail.
    pub(super) fn draws(&mut self, id: u64, params: &Json) {
        let (item, size) = (&params["item"], &params["size"]);
        let (answer, bytes) = match params["name"].as_str().expect("a name") {
            // It is twice as large as it is asked for, and half as high as wide.
            "draws" => {
                let width = size.as_u64().expect("a number") * 2;
                let pixels = [255, 0, 0, 255].repeat(usize::try_from(width * width / 2).expect("few"));
                let picture = json!({"bytes": [0, pixels.len()], "width": width, "height": width / 2});
                (picture, pixels)
            }
            "seen" => (json!({"file": item["path"], "changed": 0}), Vec::new()),
            "seen beside" => {
                let beside = Path::new(item["path"].as_str().expect("a path")).with_file_name("a.mtl");
                self.ask("fs.stat", json!({"path": beside})).expect("it may look there");
                (json!({"file": item["path"], "changed": 0}), Vec::new())
            }
            "nothing" => (Json::Null, Vec::new()),
            "wrong" => (json!({"title": "A page"}), Vec::new()),
            other => panic!("no such function: {other}"),
        };
        let answer = Said::Answer { id, answer: Ok(answer) };
        let written = Message::with_bytes(answer, bytes.into()).write(&mut self.to);
        written.expect("Glint reads");
    }
}

impl Played {
    /// What there is of the thumbnail of what was chosen, when the plugin is made of the file `part`.
    pub(super) fn there(&self, part: &str) -> Option<There> {
        let part = Part {
            path: part.into(),
            size: 1,
            written: 1,
        };
        There::of(&self.code().thumbnails, &[part], &self.target().path, ASKED)
    }

    /// What the function `name` draws of that for a tile with `side` pixels, unless it is `there` already.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub(super) fn drawn(
        &self,
        there: Option<There>,
        name: &'static str,
        side: u32,
    ) -> Result<Option<Thumbnail>, Error> {
        let asks = async {
            let call = self.asks(
                "thumbnail",
                |items| json!({"name": name, "item": items[0], "size": ASKED}),
            );
            Ok(Some(call))
        };
        let there = there.expect("a file that can be drawn");
        block_on(there.thumbnail((ASKED, side), &Drawer::of(&self.id), asks))
    }
}

/// How large it is, whether it was drawn just now, and its first pixel.
pub(super) fn seen(drawn: Result<Option<Thumbnail>, Error>) -> (u32, u32, bool, Vec<u8>) {
    let drawn = drawn.expect("it can be drawn").expect("a picture");
    let pixels = drawn.pixels.expect("some pixels");
    let first = pixels.bgra.iter().copied().take(4).collect();
    (pixels.width, pixels.height, drawn.from == ThumbFrom::Made, first)
}

#[test]
fn a_thumbnail_is_drawn_once_for_a_file_and_a_plugin_as_they_are() {
    let mut played = Played::new("run-thumbnails", "fine");
    played.may = vec![Grant::Read(Read::Shown)];
    let red = vec![0, 0, 255, 255];
    let draws = |played: &Played, part: &str, side: u32| seen(played.drawn(played.there(part), "draws", side));
    let is_kept = |played: &Played, part: &str| played.there(part).expect("a file").kept.is_some();
    assert_eq!(draws(&played, "main.ts", 100), (100, 50, true, red.clone()));
    until(|| is_kept(&played, "main.ts"));
    // What is kept has as many pixels as were asked for.
    assert_eq!(draws(&played, "main.ts", 100), (100, 50, false, red.clone()));
    assert_eq!(draws(&played, "main.ts", ASKED), (256, 128, false, red.clone()));

    std::fs::write(played.target().path, "another text").unwrap();
    assert!(!is_kept(&played, "main.ts"));
    assert_eq!(draws(&played, "main.ts", ASKED), (256, 128, true, red.clone()));
    until(|| is_kept(&played, "main.ts"));

    // What another version drew isn't kept beside it.
    assert!(!is_kept(&played, "other.ts"));
    assert_eq!(draws(&played, "other.ts", ASKED), (256, 128, true, red));
    until(|| is_kept(&played, "other.ts"));
    assert!(!is_kept(&played, "main.ts"));
}

#[test]
fn what_there_is_to_see_in_a_file_is_a_thumbnail_too() {
    let mut played = asks::played_with_a_picture("run-thumbnail-seen");
    // Each function is another version of the plugin, so none is given what one before it drew.
    let drawn = |played: &Played, name| played.drawn(played.there(name), name, 100);
    // What was chosen is no more in front of somebody than any other file.
    let refused = drawn(&played, "seen");
    assert!(matches!(refused, Ok(None)), "{refused:?}");
    played.id = "run-thumbnail-shown".into();
    played.may = vec![Grant::Read(Read::Shown)];
    // It has two pixels, and doesn't get more.
    assert_eq!(seen(drawn(&played, "seen")), (2, 1, true, vec![0, 0, 255, 255]));
    assert!(matches!(drawn(&played, "nothing"), Ok(None)));
    let wrong = drawn(&played, "wrong");
    assert!(matches!(wrong, Err(Error::Stopped(Stopped::Broken(_)))), "{wrong:?}");
}

/// Glint doesn't see when another file is another, such as the picture on a model.
#[test]
fn what_other_files_are_in_too_isnt_kept() {
    let mut played = asks::played_with_a_picture("run-thumbnail-beside");
    played.may = vec![Grant::Read(Read::Shown), Grant::Read(Read::Beside)];
    let lasts = |name| {
        let drawn = played.drawn(played.there("main.ts"), name, 100);
        drawn.expect("it can be drawn").expect("a picture").lasting
    };
    assert!(!lasts("seen beside"));
    assert!(lasts("seen"));
}

#[test]
fn all_is_drawn_anew_once_the_plugin_draws_it_in_another_way() {
    let mut played = Played::new("run-thumbnails-anew", "fine");
    played.may = vec![Grant::Read(Read::Shown)];
    let there = || played.there("main.ts");
    let is_kept = || there().expect("a file").kept.is_some();
    seen(played.drawn(there(), "draws", 100));
    until(is_kept);
    let begun = played.run("renews");
    assert_eq!(begun.next(), Event::Renew);
    assert_eq!(begun.ends_with(), "null");
    assert!(!is_kept());
}

#[test]
fn nothing_is_drawn_of_what_isnt_there() {
    let mut played = Played::new("run-thumbnail-away", "fine");
    assert!(played.there("main.ts").is_some());
    set_attributes(&played.target().path, OFFLINE).unwrap();
    assert!(played.there("main.ts").is_none(), "to read it is to fetch it");
    for chosen in ["b.txt", ""] {
        played.chosen = chosen;
        assert!(played.there("main.ts").is_none(), "{chosen}");
    }
}
