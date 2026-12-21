//! Rows on their way to their lines. The list has gained or lost a few items (a file made, pasted, renamed or
//! deleted), and the rows after them make room or close up instead of jumping: each is painted where it was and
//! glides to where it is laid out, and a row that has just come is uncovered as the rows on its place move off
//! it. What went is simply gone.
//!
//! Only a small change of the same list does this. Another folder, another order, a listing or a search still
//! coming in, and anything bigger are drawn as they are: the list is for reading, and it holds still while
//! much of it changes.

use super::pointer::layout_rows;
use crate::explorer::{Line, Rows};
use crate::kit::prelude::*;
use crate::theme::motion;
use glint_model::num::nearest_f32;
use std::ops::Range;
use std::time::Instant;

/// The most rows that may have come at once, and the furthest a row may have moved (in rows), for the list to
/// settle: past that it is another list, and is simply shown.
pub(crate) const MOST: usize = 8;

/// How a line is drawn while the list settles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Way {
    /// This many lines below its place (above it, when negative).
    Off(f32),
    /// It has just come: what shows of it, from this far down it to this far down it (0 its top, 1 its bottom).
    Shown(f32, f32),
}

/// A line that was there before the change, as far as a line that came needs to know of it: how many lines
/// from that line's top its nearer edge is laid out, and how many lines below its place it was.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cover {
    edge: f32,
    off: f32,
}

impl Cover {
    /// How far down the line that came the edge is, with `left` of the way to go.
    fn at(self, left: f32) -> f32 {
        (self.edge + self.off * left).clamp(0., 1.)
    }
}

/// Where a line was when the list changed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Was {
    /// This many lines below its place.
    Off(f32),
    /// Nowhere: it shows between the line over it and the line under it as they go to their places.
    Came { over: Cover, under: Cover },
}

/// The lines in view on their way to their places.
#[derive(Clone, Debug)]
pub(crate) struct Settle {
    began: Instant,
    /// The first line told of.
    from: usize,
    lines: Vec<Was>,
}

impl Settle {
    /// How the lines `seen` of `new` got there from `old`: None when nothing in view moved, and when too much
    /// did. `back` is how many lines the view is scrolled back by the change (a list at its end that has fewer
    /// lines now: what stays in view was that much higher up). `before` is what `old`'s lines were still on
    /// their way from: they go on from where they are drawn.
    ///
    /// A row is looked for near where the one before it was found, so a long list costs what a short one does.
    pub(super) fn between(
        old: &Rows,
        new: &Rows,
        seen: Range<usize>,
        back: f32,
        before: Option<&Settle>,
        now: Instant,
    ) -> Option<Self> {
        let end = seen.end.min(layout_rows::line_count(new));
        if unlike(old, new) || seen.start >= end {
            return None;
        }
        let mut near = Near::default();
        let mut came = 0;
        let found: Vec<Option<usize>> = (seen.start..end)
            .map(|line| match new.line(line) {
                Line::Row(row) => {
                    let was_on = near.line(old, new, row);
                    came += usize::from(was_on.is_none());
                    was_on
                }
                // A line under a row (what a search found inside the file) is as far under it as it was.
                Line::Hit(hit) => usize::try_from(hit.row).ok().and_then(|row| {
                    let under = line.checked_sub(layout_rows::line_of_row(new, row))?;
                    Some(near.line(old, new, row)? + under)
                }),
                Line::Header(_, header) => near.header(old, &header.label, line),
                Line::Blank => Some(line),
            })
            .collect();
        Self::from_where(&found, seen.start, came, back, before, now)
    }

    /// The same for a view in which every row has a place of its own, one after another (the grid's tiles):
    /// how the rows `seen` of `new` got to their places from `old`, a place counting as a line. `scrolled`
    /// says the view itself is moved by the change, which the view draws: that alone is a change to settle.
    pub(crate) fn of_rows(
        old: &Rows,
        new: &Rows,
        seen: Range<usize>,
        scrolled: bool,
        before: Option<&Settle>,
        now: Instant,
    ) -> Option<Self> {
        let end = seen.end.min(new.len());
        if unlike(old, new) || seen.start >= end {
            return None;
        }
        let mut near = Near::default();
        let found: Vec<Option<usize>> = (seen.start..end).map(|row| near.row(old, new, row)).collect();
        let came = found.iter().filter(|was_on| was_on.is_none()).count();
        let settle = Self::from_where(&found, seen.start, came, 0., before, now);
        // Nothing in view has another place, and the view is moved: every row is told, at rest.
        settle.or_else(|| {
            scrolled.then(|| Self {
                began: now.checked_sub(motion::HEAD_START).unwrap_or(now),
                from: seen.start,
                lines: vec![Was::Off(0.); found.len()],
            })
        })
    }

    /// The lines from `from` on, `found` saying where each was (None for one that came, of which there are
    /// `came` rows).
    fn from_where(
        found: &[Option<usize>],
        from: usize,
        came: usize,
        back: f32,
        before: Option<&Settle>,
        now: Instant,
    ) -> Option<Self> {
        if came > MOST {
            return None;
        }
        let stayed = |(nth, was_on): (usize, &Option<usize>)| *was_on == Some(from + nth);
        if back == 0. && found.iter().enumerate().all(stayed) {
            // Something out of view changed: what is in view goes on as it was.
            return before.filter(|before| before.progress(now).is_some()).cloned();
        }
        let offs: Vec<Option<f32>> = found
            .iter()
            .enumerate()
            .map(|(nth, was_on)| {
                let was_on = (*was_on)?;
                let off = nearest_f32(was_on) - nearest_f32(from + nth) - back;
                Some(off + before.map_or(0., |before| before.left(was_on, now)))
            })
            .collect();
        Some(Self {
            began: now.checked_sub(motion::HEAD_START).unwrap_or(now),
            from,
            lines: uncovered(&offs),
        })
    }

    /// How far along it is at `now` (0 to 1, eased), or None once every line is in its place.
    pub(crate) fn progress(&self, now: Instant) -> Option<f32> {
        let gone = now.saturating_duration_since(self.began).as_secs_f32();
        let t = gone / (motion::BASE.as_secs_f32() * motion::slowed()).max(0.001);
        (t < 1.).then(|| motion::glide(t))
    }

    /// How line `line` is drawn `along` the way (see [`Settle::progress`]), or None when it is in its place.
    pub(crate) fn way(&self, line: usize, along: f32) -> Option<Way> {
        let left = 1. - along.clamp(0., 1.);
        match *self.lines.get(line.checked_sub(self.from)?)? {
            Was::Off(off) => Some(off * left).filter(|off| *off != 0.).map(Way::Off),
            Was::Came { over, under } => {
                let top = over.at(left);
                Some(Way::Shown(top, under.at(left).max(top)))
            }
        }
    }

    /// How many lines below its place `line` is still drawn at `now`.
    fn left(&self, line: usize, now: Instant) -> f32 {
        match self.progress(now).and_then(|along| self.way(line, along)) {
            Some(Way::Off(off)) => off,
            _ => 0.,
        }
    }
}

/// `line`, a line of the list `row` high, drawn `way`. A line on its way is only painted there: it is laid out,
/// and pressed, where it rests. A line that came is cut to what shows of it.
pub(super) fn drawn(line: AnyElement, way: Way, row: Pixels) -> AnyElement {
    match way {
        Way::Off(off) => div()
            .w_full()
            .paint_offset(px(0.), row * off)
            .child(line)
            .into_any_element(),
        Way::Shown(from, to) => {
            let cut = div()
                .absolute()
                .left_0()
                .right_0()
                .top(row * from)
                .h(row * (to - from))
                .overflow_hidden()
                .child(div().absolute().left_0().right_0().top(-(row * from)).child(line));
            div().relative().w_full().h(row).child(cut).into_any_element()
        }
    }
}

/// Whether `new` is too unlike `old` to have come of it by a few rows coming or going.
fn unlike(old: &Rows, new: &Rows) -> bool {
    old.is_empty() || new.is_empty() || old.len().abs_diff(new.len()) > MOST
}

/// Where the row found last was, for the next line to be looked for there.
#[derive(Default)]
struct Near {
    /// How many rows further on in the old rows than in the new ones it was (fewer, when negative).
    rows: isize,
    /// And how many lines.
    lines: isize,
}

impl Near {
    /// Which of `old`'s rows the row `row` of `new` was: looked for [`MOST`] rows either side of where the row
    /// found last says it would be.
    fn row(&mut self, old: &Rows, new: &Rows, row: usize) -> Option<usize> {
        let path = new.get(row)?.path.as_os_str();
        let around = row.checked_add_signed(self.rows).unwrap_or(0);
        let last = around.saturating_add(MOST).min(old.len().saturating_sub(1));
        let at = (around.saturating_sub(MOST)..=last)
            .find(|&at| old.get(at).is_some_and(|entry| entry.path.as_os_str() == path))?;
        self.rows = signed(at) - signed(row);
        Some(at)
    }

    /// The line the row `row` of `new` was on in `old`.
    fn line(&mut self, old: &Rows, new: &Rows, row: usize) -> Option<usize> {
        let was_on = layout_rows::line_of_row(old, self.row(old, new, row)?);
        self.lines = signed(was_on) - signed(layout_rows::line_of_row(new, row));
        Some(was_on)
    }

    /// The line the header that says `label`, on line `line` now, was on.
    fn header(&self, old: &Rows, label: &str, line: usize) -> Option<usize> {
        let around = line.checked_add_signed(self.lines).unwrap_or(0);
        (around.saturating_sub(MOST + 1)..=around.saturating_add(MOST + 1))
            .find(|&at| matches!(old.line(at), Line::Header(_, header) if header.label == label))
    }
}

fn signed(count: usize) -> isize {
    isize::try_from(count).unwrap_or(isize::MAX)
}

/// Each line as it is drawn from, `found` saying how far below its place each was (None for one that came). A
/// line that came is under the line over it and the line under it for as long as they are on it. Where the
/// lines that came run to the end of what is in view, a line that followed the one over them would be under
/// them: they are uncovered as if it went down off them.
fn uncovered(found: &[Option<f32>]) -> Vec<Was> {
    let count = found.len();
    // The line over the lines that came (how far below its place it was, and the line after it).
    let (mut over_off, mut run) = (0., 0);
    found
        .iter()
        .enumerate()
        .map(|(at, line)| {
            if let Some(off) = *line {
                (over_off, run) = (off, at + 1);
                return Was::Off(off);
            }
            let under = found[at + 1..]
                .iter()
                .enumerate()
                .find_map(|(gap, line)| line.map(|off| (gap + 1, off)));
            let (gap, off) = under.unwrap_or_else(|| (count - at, over_off - nearest_f32(count - run)));
            Was::Came {
                over: Cover {
                    edge: -nearest_f32(at - run),
                    off: over_off,
                },
                under: Cover {
                    edge: nearest_f32(gap),
                    off,
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::file;
    use crate::explorer::{RowSpec, build_rows};
    use glint_model::entries::FileEntry;
    use glint_model::groups::GroupBy;
    use std::sync::Arc;
    use std::time::Duration;

    fn entries(names: &[&str]) -> Arc<[FileEntry]> {
        Arc::from(
            names
                .iter()
                .map(|name| file("C:\\x", name, 1, 0))
                .collect::<Vec<FileEntry>>(),
        )
    }

    fn rows(names: &[&str]) -> Rows {
        Rows::identity(entries(names))
    }

    fn many(count: usize) -> Vec<String> {
        (0..count).map(|i| format!("f{i:05}.txt")).collect()
    }

    fn named(names: &[String]) -> Rows {
        rows(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// The ways of the lines `seen` as a settle from `old` to `new` begins.
    fn ways(old: &Rows, new: &Rows, seen: Range<usize>) -> Option<Vec<Option<Way>>> {
        let settle = Settle::between(old, new, seen.clone(), 0., None, Instant::now())?;
        Some(seen.map(|line| settle.way(line, 0.)).collect())
    }

    #[test]
    fn rows_under_one_that_went_come_up_from_where_they_were() {
        let old = rows(&["a", "b", "c", "d", "e"]);
        let new = rows(&["a", "c", "d", "e"]);
        assert_eq!(
            ways(&old, &new, 0..4),
            Some(vec![None, Some(Way::Off(1.)), Some(Way::Off(1.)), Some(Way::Off(1.))])
        );
        // The row went under what is seen: nothing in view moved.
        assert_eq!(ways(&old, &new, 0..1), None);
    }

    #[test]
    fn rows_under_one_that_came_go_down_and_uncover_it() {
        let old = rows(&["a", "c", "d"]);
        let new = rows(&["a", "b", "c", "d"]);
        let settle = Settle::between(&old, &new, 0..4, 0., None, Instant::now()).expect("a row came");
        assert_eq!(settle.way(0, 0.), None);
        // Nothing of it shows while the row that was there is still on it; then as much as that row has left.
        assert_eq!(settle.way(1, 0.), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(2, 0.), Some(Way::Off(-1.)));
        assert_eq!(settle.way(1, 0.25), Some(Way::Shown(0., 0.25)));
        assert_eq!(settle.way(2, 0.25), Some(Way::Off(-0.75)));
        assert_eq!(settle.way(1, 1.), Some(Way::Shown(0., 1.)));
        assert_eq!(settle.way(2, 1.), None);
        // Past what was in view the lines are where they are laid out.
        assert_eq!(settle.way(9, 0.), None);
    }

    #[test]
    fn rows_that_came_together_are_uncovered_one_after_another() {
        let old = rows(&["a", "d"]);
        let new = rows(&["a", "b", "c", "d"]);
        let settle = Settle::between(&old, &new, 0..4, 0., None, Instant::now()).expect("rows came");
        assert_eq!(settle.way(3, 0.), Some(Way::Off(-2.)));
        // Half way the row under them is a line down: the first shows whole, the second not yet.
        assert_eq!(settle.way(1, 0.5), Some(Way::Shown(0., 1.)));
        assert_eq!(settle.way(2, 0.5), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(2, 0.75), Some(Way::Shown(0., 0.5)));
    }

    #[test]
    fn rows_that_came_last_are_uncovered_as_if_a_row_went_down_off_them() {
        let old = rows(&["a", "b"]);
        let new = rows(&["a", "b", "c", "d"]);
        let settle = Settle::between(&old, &new, 0..4, 0., None, Instant::now()).expect("rows came");
        assert_eq!(settle.way(1, 0.), None);
        assert_eq!(settle.way(2, 0.), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(3, 0.), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(2, 0.5), Some(Way::Shown(0., 1.)));
        assert_eq!(settle.way(3, 0.5), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(3, 1.), Some(Way::Shown(0., 1.)));
    }

    #[test]
    fn a_renamed_row_goes_and_comes_where_it_sorts_and_the_rows_between_move_a_line() {
        // "b" is "e" now, and sorts last: the rows that come up are on its place until they have left it.
        let old = rows(&["a", "b", "c", "d"]);
        let new = rows(&["a", "c", "d", "e"]);
        let settle = Settle::between(&old, &new, 0..4, 0., None, Instant::now()).expect("a row was renamed");
        assert_eq!(settle.way(0, 0.), None);
        assert_eq!(settle.way(1, 0.), Some(Way::Off(1.)));
        assert_eq!(settle.way(2, 0.), Some(Way::Off(1.)));
        assert_eq!(settle.way(3, 0.), Some(Way::Shown(1., 1.)));
        assert_eq!(settle.way(3, 0.75), Some(Way::Shown(0.25, 1.)));
        assert_eq!(settle.way(3, 1.), Some(Way::Shown(0., 1.)));
    }

    #[test]
    fn too_much_at_once_and_another_order_are_no_settle() {
        let old = named(&many(40));
        // Nine came: another list.
        let mut more = many(40);
        more.splice(3..3, (0..9).map(|i| format!("e{i}.txt")));
        assert!(Settle::between(&old, &named(&more), 0..30, 0., None, Instant::now()).is_none());
        // The same rows the other way round: hardly one is near where it was.
        let mut back = many(40);
        back.reverse();
        assert!(Settle::between(&old, &named(&back), 0..30, 0., None, Instant::now()).is_none());
        // Nothing to compare with.
        assert!(Settle::between(&rows(&[]), &old, 0..30, 0., None, Instant::now()).is_none());
        assert!(Settle::between(&old, &rows(&[]), 0..30, 0., None, Instant::now()).is_none());
    }

    #[test]
    fn a_row_far_down_a_long_list_is_found_near_where_it_was() {
        let names = many(5000);
        let old = named(&names);
        // Three went far over what is in view, and one in it.
        let mut fewer = names.clone();
        fewer.drain(10..13);
        fewer.remove(4000);
        let got = ways(&old, &named(&fewer), 3990..4020).expect("rows went");
        assert_eq!(got[0], Some(Way::Off(3.)));
        assert_eq!(got[9], Some(Way::Off(3.)));
        assert_eq!(got[10], Some(Way::Off(4.)));
        assert_eq!(got[29], Some(Way::Off(4.)));
    }

    #[test]
    fn a_change_while_rows_are_on_their_way_goes_on_from_where_they_are() {
        let first = rows(&["a", "b", "c", "d", "e"]);
        let second = rows(&["a", "c", "d", "e"]);
        let began = Instant::now();
        let settle = Settle::between(&first, &second, 0..4, 0., None, began).expect("a row went");
        // Part of the way there, another goes.
        let later = began + motion::BASE.mul_f32(0.4);
        let along = settle.progress(later).expect("still on its way");
        let Some(Way::Off(left)) = settle.way(2, along) else {
            panic!("the row is still off its place");
        };
        assert!(left > 0. && left < 1., "{left}");
        let next = Settle::between(&second, &rows(&["a", "d", "e"]), 0..3, 0., Some(&settle), later).expect("another");
        // "d" was on line 2, drawn `left` below it, and is laid out on line 1 now.
        assert_eq!(next.way(1, 0.), Some(Way::Off(1. + left)));
        // Something changed out of view: what is in view goes on.
        let longer = rows(&["a", "c", "d", "e", "f"]);
        let same = Settle::between(&second, &longer, 0..3, 0., Some(&settle), later).expect("still on its way");
        assert_eq!(same.way(2, along), Some(Way::Off(left)));
        // Once it is over there is nothing to go on with.
        let over = began + motion::BASE + Duration::from_millis(50);
        assert!(settle.progress(over).is_none());
        assert!(Settle::between(&second, &longer, 0..3, 0., Some(&settle), over).is_none());
    }

    #[test]
    fn at_the_lists_end_the_rows_over_one_that_went_come_down() {
        // Scrolled to its end, the list is scrolled back a line as it loses one: the rows under the one that
        // went are where they were, and the rows over it were a line higher up.
        let old = named(&many(40));
        let mut fewer = many(40);
        fewer.remove(35);
        let settle = Settle::between(&old, &named(&fewer), 29..39, 1., None, Instant::now()).expect("a row went");
        assert_eq!(settle.way(30, 0.), Some(Way::Off(-1.)));
        assert_eq!(settle.way(34, 0.), Some(Way::Off(-1.)));
        assert_eq!(settle.way(35, 0.), None);
        assert_eq!(settle.way(38, 0.), None);
    }

    #[test]
    fn rows_with_places_of_their_own_go_from_the_place_each_had() {
        // The grid's tiles: one went, and the ones after it come a place nearer.
        let old = named(&many(12));
        let mut fewer = many(12);
        fewer.remove(3);
        let now = Instant::now();
        let settle = Settle::of_rows(&old, &named(&fewer), 0..11, false, None, now).expect("a tile went");
        assert_eq!(settle.way(2, 0.), None);
        assert_eq!(settle.way(3, 0.), Some(Way::Off(1.)));
        assert_eq!(settle.way(10, 0.), Some(Way::Off(1.)));
        // One came: it is uncovered as the one on its place goes a place on.
        let mut more = many(12);
        more.insert(5, "f00004a.txt".to_string());
        let settle = Settle::of_rows(&old, &named(&more), 0..13, false, None, now).expect("a tile came");
        assert_eq!(settle.way(5, 0.), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(6, 0.), Some(Way::Off(-1.)));
        // Nothing in view has another place: there is nothing to settle, unless the view itself is moved.
        assert!(Settle::of_rows(&old, &named(&fewer), 0..3, false, None, now).is_none());
        let moved = Settle::of_rows(&old, &named(&fewer), 0..3, true, None, now).expect("the view is moved");
        assert_eq!(moved.way(1, 0.), None);
        assert!(moved.progress(now).is_some());
    }

    #[test]
    fn a_groups_header_stays_where_it_was_and_goes_with_what_is_over_it() {
        let spec = RowSpec {
            group: GroupBy::Type,
            ..RowSpec::default()
        };
        let old = build_rows(&entries(&["a.md", "b.md", "c.txt", "d.txt"]), &spec, 0);
        assert!(old.groups().is_some(), "the rows are grouped");
        // A row of the first group went: the second group's header comes up with its rows.
        let new = build_rows(&entries(&["a.md", "c.txt", "d.txt"]), &spec, 0);
        let got = ways(&old, &new, 0..layout_rows::line_count(&new)).expect("a row went");
        assert_eq!(&got[..2], [None; 2]);
        assert_eq!(&got[2..], [Some(Way::Off(1.)); 3]);
        // A row came first in the second group: its header was there, and stays.
        let new = build_rows(&entries(&["a.md", "b.md", "b.txt", "c.txt", "d.txt"]), &spec, 0);
        let got = ways(&old, &new, 0..layout_rows::line_count(&new)).expect("a row came");
        assert_eq!(&got[..4], [None; 4]);
        assert_eq!(got[4], Some(Way::Shown(0., 0.)));
        assert_eq!(&got[5..], [Some(Way::Off(-1.)); 2]);
        // A group came with its one row: the header comes as the row does.
        let new = build_rows(&entries(&["a.md", "b.md", "b.png", "c.txt", "d.txt"]), &spec, 0);
        let got = ways(&old, &new, 0..layout_rows::line_count(&new)).expect("a group came");
        let came = got.iter().filter(|way| matches!(way, Some(Way::Shown(..)))).count();
        assert_eq!(came, 2, "{got:?}");
    }
}
