//! Whether Windows has anything to ask about before files go to a drive that keeps no streams, such as a USB stick's. It asks
//! about each one that has some, as they stay behind there. Glint's marks are kept beside the file all the same
//! ([`Going`](crate::marks::going::Going)), so where a file has nothing else in streams, nothing is lost.

use super::move_by_rename::ELSEWHERE;
use crate::fsx::{self, on_other_computer};
use crate::marks::streams::{Named, named};
use crate::recycle::is_shared;
use glint_model::entries::attr::{ENCRYPTED, SYSTEM};
use glint_model::paths::into_text;
use glint_win::files::ExposedPlaceholders;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The longest that this may take, and the most files and folders looked at. Where there are more, Windows asks.
const MOST_TIME: Duration = Duration::from_secs(2);
const MOST_ITEMS: usize = 20_000;

/// Whether some of `items`, or of what is in them, have marks, and nothing but marks stays behind on a drive without streams.
/// `moves` says that they are moved there. Where Windows may have something else to ask about, the answer is no.
pub(super) fn only_marks_stay(items: &[&PathBuf], moves: bool) -> bool {
    look(items, moves, MOST_ITEMS, Instant::now() + MOST_TIME).unwrap_or(false)
}

/// [`only_marks_stay`] for at most so many items, until `until`. `None` as soon as Windows has something to ask about.
fn look(items: &[&PathBuf], moves: bool, most: usize, until: Instant) -> Option<bool> {
    // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
    let _exposed = ExposedPlaceholders::on_this_thread();
    let mut waiting = Vec::with_capacity(items.len());
    for &item in items {
        let found = fsx::stat(item)?;
        // It warns before a system file is moved, or a folder that is shared.
        if on_other_computer(&into_text(item)) || (moves && found.dir && is_shared(item)) {
            return None;
        }
        waiting.push((item.clone(), found));
    }
    let (mut any, mut seen) = (false, 0);
    while let Some((path, found)) = waiting.pop() {
        seen += 1;
        let is_system = found.attrs & SYSTEM != 0 && !found.name.eq_ignore_ascii_case("desktop.ini");
        if seen > most || Instant::now() >= until || found.attrs & (ELSEWHERE | ENCRYPTED) != 0 || (moves && is_system)
        {
            return None;
        }
        match named(&path)? {
            Named::Nothing => {}
            Named::Marks => any = true,
            Named::Others => return None,
        }
        if found.dir {
            let inside = fsx::read_dir(&path).ok()?;
            waiting.extend(inside.into_iter().map(|found| (path.join(&found.name), found)));
        }
    }
    Some(any)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::{Marks, caps, streams};
    use crate::testing::Scratch;
    use glint_win::files::{make_junction, set_attributes};
    use std::fs;

    #[test]
    fn windows_is_left_to_ask_where_more_than_marks_would_stay_behind() {
        let dir = Scratch::new("without-streams");
        if !caps::has_streams(dir.path()) {
            return;
        }
        let at = |name: &str| dir.path().join(name);
        fs::create_dir_all(at(r"album\disc")).unwrap();
        for name in ["plain", r"album\disc\song", "system", "other"] {
            fs::write(at(name), "text").unwrap();
        }
        let far = || Instant::now() + Duration::from_secs(60);
        let look = |name: &str, moves| look(&[&at(name)], moves, 100, far());
        assert_eq!(look("album", true), Some(false), "it has nothing to ask about");

        let red = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        for name in [r"album\disc\song", "plain", "system", "other"] {
            streams::write(&at(name), &red).unwrap();
        }
        // The mark of a download goes without a question.
        fs::write(at("plain:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        for name in ["album", "plain"] {
            assert_eq!([false, true].map(|moves| look(name, moves)), [Some(true); 2], "{name}");
        }
        assert_eq!(
            super::look(&[&at("album")], false, 2, far()),
            None,
            "there is more in it"
        );
        assert_eq!(
            super::look(&[&at("album")], false, 100, Instant::now()),
            None,
            "it takes long"
        );
        assert_eq!(look("gone", false), None);

        fs::write(at("other:author"), "somebody").unwrap();
        assert_eq!(look("other", false), None);
        set_attributes(&at("system"), SYSTEM).unwrap();
        assert_eq!([false, true].map(|moves| look("system", moves)), [Some(true), None]);
        make_junction(&at(r"album\link"), &at("album")).unwrap();
        assert_eq!(look("album", false), None);
    }
}
