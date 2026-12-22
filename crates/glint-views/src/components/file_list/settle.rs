//! Rows on their way to their lines. The list has gained or lost a few items (a file made, pasted, renamed or
//! deleted), and the rows after them make room or close up instead of jumping: each is painted where it was and
//! glides to where it is laid out. A row that has just come is uncovered as the rows on its place move off it, and
//! one that went is covered as the rows under it come up over it (`gone.rs` paints it).
//!
//! Only a small change of the same list does this. Another folder, another order, a listing or a search still
//! coming in, and anything bigger are drawn as they are: the list is for reading, and it holds still while
//! much of it changes.

use super::gone::{Image, Painted};
use super::pointer::layout_rows;
use crate::explorer::{Line, Rows};
use crate::kit::prelude::*;
use crate::theme::motion;
use glint_model::num::nearest_f32;
use std::ops::Range;
use std::rc::Rc;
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

/// What of a list is told of as it changes.
pub(crate) struct View {
    /// The lines in view now, and the ones a turn of the wheel brings in before they are in their places.
    pub seen: Range<usize>,
    /// The lines of the list as it was that were drawn last.
    pub drawn: Range<usize>,
    /// How many lines the view is scrolled back by the change (a list at its end that has fewer lines now: what
    /// stays in view was that much higher up).
    pub back: f32,
}

/// A line that is there before and after the change, as far as a line that came or went needs to know of it: how
/// many lines from that line's top its nearer edge is laid out, and how many lines below its place it was.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cover {
    edge: f32,
    off: f32,
}

impl Cover {
    /// How far down the line that came or went the edge is, with `left` of the way to go.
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

/// A line that went, on its way out: it goes where the line over it goes, as if it were still under it, and the
/// line that was under it comes up over it.
#[derive(Clone)]
pub(crate) struct Gone {
    /// The line it was on.
    line: usize,
    /// How many lines below that it would rest now.
    rests: f32,
    /// How many lines below where it would rest it was.
    off: f32,
    /// What covers it: the line that was under it.
    under: Cover,
    /// What it painted last.
    pub(super) image: Option<Rc<Image>>,
}

impl Gone {
    /// How it is drawn `along` the way (see [`Settle::progress`]): how many lines below the one it was on, and how
    /// much of it shows, from its top.
    pub(crate) fn way(&self, along: f32) -> (f32, f32) {
        let left = 1. - along.clamp(0., 1.);
        (self.rests + self.off * left, self.under.at(left))
    }
}

/// The lines in view on their way to their places.
#[derive(Clone)]
pub(crate) struct Settle {
    began: Instant,
    /// The first line told of.
    from: usize,
    lines: Vec<Was>,
    /// The lines that went.
    gone: Vec<Gone>,
}

impl Settle {
    /// How the lines in `view` of `new` got there from `old`: None when nothing in view moved or went, and when
    /// too much did. `before` is what `old`'s lines were still on their way from: they go on from where they are
    /// drawn.
    ///
    /// A row is looked for near where the one before it was found, so a long list costs what a short one does.
    pub(super) fn between(old: &Rows, new: &Rows, view: &View, before: Option<&Settle>, now: Instant) -> Option<Self> {
        let count = layout_rows::line_count(new);
        let end = view.seen.end.min(count);
        if unlike(old, new) || view.seen.start >= end {
            return None;
        }
        let mut near = Near::default();
        let mut came = 0;
        let found: Vec<Option<usize>> = (view.seen.start..end)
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
        if came > MOST {
            return None;
        }
        Self::from_where(&found, view, (usize::MAX, count), before, now)
    }

    /// The same for a view in which every row has a place of its own, one after another, `across` of them side by
    /// side (the grid's tiles): how the rows in `view` of `new` got to their places from `old`, a place counting as
    /// a line. One that is in another row of the grid now went from the row it was in, and came into the other.
    /// `scrolled` says the view itself is moved by the change, which the view draws: that alone is a change to
    /// settle.
    pub(crate) fn of_rows(
        old: &Rows,
        new: &Rows,
        view: &View,
        (across, scrolled): (usize, bool),
        before: Option<&Settle>,
        now: Instant,
    ) -> Option<Self> {
        let from = view.seen.start;
        let end = view.seen.end.min(new.len());
        if unlike(old, new) || from >= end {
            return None;
        }
        let mut near = Near::default();
        let found: Vec<Option<usize>> = (from..end).map(|row| near.row(old, new, row)).collect();
        let came = found.iter().filter(|was_on| was_on.is_none()).count();
        let settle = (came <= MOST)
            .then(|| Self::from_where(&found, view, (across, new.len()), before, now))
            .flatten();
        // Nothing in view has another place, and the view is moved: every row is told, at rest.
        settle.or_else(|| {
            scrolled.then(|| Self {
                began: now.checked_sub(motion::HEAD_START).unwrap_or(now),
                from,
                lines: vec![Was::Off(0.); found.len()],
                gone: Vec::new(),
            })
        })
    }

    /// The lines in `view`, `found` saying where each was (None for one that came), of a list that has `across` of
    /// them side by side and `count` in all.
    fn from_where(
        found: &[Option<usize>],
        view: &View,
        (across, count): (usize, usize),
        before: Option<&Settle>,
        now: Instant,
    ) -> Option<Self> {
        let from = view.seen.start;
        let left = |line: usize| before.map_or(0., |before| before.left(line, now));
        let stayed: Vec<Stayed> = found
            .iter()
            .enumerate()
            .filter_map(|(nth, was)| {
                let (was, is) = ((*was)?, from + nth);
                let off = nearest_f32(was) - nearest_f32(is) - view.back + left(was);
                Some(Stayed { was, is, off })
            })
            .collect();
        let gone = gone(&stayed, view, (across, count), left);
        let still = stayed.len() == found.len() && stayed.iter().all(|line| line.was == line.is);
        if view.back == 0. && gone.is_empty() && still {
            // Something out of view changed: what is in view goes on as it was.
            return before.filter(|before| before.progress(now).is_some()).cloned();
        }
        let mut offs = vec![None; found.len()];
        for line in &stayed {
            offs[line.is - from] = Some(line.off);
        }
        Some(Self {
            began: now.checked_sub(motion::HEAD_START).unwrap_or(now),
            from,
            lines: uncovered(&offs),
            gone,
        })
    }

    /// It, with what the lines that went painted last, as `painted` has it: one that wasn't drawn is left out.
    pub(crate) fn with_images(mut self, painted: &Painted, window: &Window) -> Self {
        self.gone.retain_mut(|gone| {
            if gone.image.is_none() {
                gone.image = painted.image(gone.line, window).map(Rc::new);
            }
            gone.image.is_some()
        });
        self
    }

    /// The lines that went.
    pub(crate) fn gone(&self) -> &[Gone] {
        &self.gone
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

/// Where `gone`, a line that went, is drawn `along` the way, and what shows of it there. `place` is the box it was
/// in, the list scrolled as it is now.
pub(super) fn going(gone: &Gone, along: f32, place: Bounds<Pixels>) -> (Point<Pixels>, Bounds<Pixels>) {
    let (below, shown) = gone.way(along);
    let high = place.size.height;
    let at = point(place.origin.x, place.origin.y + high * below);
    (at, Bounds::new(at, size(place.size.width, high * shown)))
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

/// A line that is there before and after the change: where it was, where it is, and how many lines below that it is
/// drawn at first.
#[derive(Clone, Copy)]
struct Stayed {
    was: usize,
    is: usize,
    off: f32,
}

/// The lines drawn last that are not in their row now, `stayed` being the ones that are still in the list and `left`
/// saying how far below its place each was drawn. The list has `across` lines side by side and `count` in all.
///
/// They go where the line over them goes. Where nothing is under them, they are covered as if a line that was
/// there came up over them; and where other lines came in their place, those are there at once, and they are not.
fn gone(stayed: &[Stayed], view: &View, (across, count): (usize, usize), left: impl Fn(usize) -> f32) -> Vec<Gone> {
    let row_of = |line: usize| line / across;
    let mut places: Vec<(usize, usize)> = stayed.iter().map(|line| (line.was, line.is)).collect();
    places.sort_unstable();
    let still = |line: usize| {
        let at = places.binary_search_by_key(&line, |(was, _)| *was);
        at.is_ok_and(|at| row_of(places[at].1) == row_of(line))
    };
    let mut gone = Vec::new();
    let mut lines = view.drawn.clone();
    while let Some(first) = lines.find(|&line| !still(line)) {
        let row = row_of(first);
        let end = (first..view.drawn.end)
            .find(|&line| still(line) || row_of(line) != row)
            .unwrap_or(view.drawn.end);
        lines.start = end;
        let mut in_row = stayed.iter().filter(|line| row_of(line.is) == row);
        let over = in_row.clone().rfind(|line| line.was < first);
        let under = in_row.find(|line| line.was >= end);
        let next = over.map_or(row * across, |over| over.is + 1);
        let closed = under.map_or_else(|| next >= count || row_of(next) != row, |under| under.is == next);
        if !closed {
            continue;
        }
        let rests = over.map_or(-view.back, |over| nearest_f32(over.is) - nearest_f32(over.was));
        gone.extend((first..end).map(|line| {
            let off = left(line) - view.back - rests;
            let under = match under {
                Some(under) => Cover {
                    edge: nearest_f32(under.is) - nearest_f32(line) - rests,
                    off: under.off - off,
                },
                None => Cover {
                    edge: -nearest_f32(line - first),
                    off: nearest_f32(end - first),
                },
            };
            Gone {
                line,
                rests,
                off,
                under,
                image: None,
            }
        }));
    }
    gone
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

    /// The lines `lines` in view, before the change and after it.
    fn view(lines: Range<usize>) -> View {
        View {
            seen: lines.clone(),
            drawn: lines,
            back: 0.,
        }
    }

    /// The ways of the lines `seen` as a settle from `old` to `new` begins.
    fn ways(old: &Rows, new: &Rows, seen: Range<usize>) -> Option<Vec<Option<Way>>> {
        let settle = Settle::between(old, new, &view(seen.clone()), None, Instant::now())?;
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
        let settle = Settle::between(&old, &new, &view(0..4), None, Instant::now()).expect("a row came");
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
        let settle = Settle::between(&old, &new, &view(0..4), None, Instant::now()).expect("rows came");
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
        let settle = Settle::between(&old, &new, &view(0..4), None, Instant::now()).expect("rows came");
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
        let settle = Settle::between(&old, &new, &view(0..4), None, Instant::now()).expect("a row was renamed");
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
        assert!(Settle::between(&old, &named(&more), &view(0..30), None, Instant::now()).is_none());
        // The same rows the other way round: hardly one is near where it was.
        let mut back = many(40);
        back.reverse();
        assert!(Settle::between(&old, &named(&back), &view(0..30), None, Instant::now()).is_none());
        // Nothing to compare with.
        assert!(Settle::between(&rows(&[]), &old, &view(0..30), None, Instant::now()).is_none());
        assert!(Settle::between(&old, &rows(&[]), &view(0..30), None, Instant::now()).is_none());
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
        let settle = Settle::between(&first, &second, &view(0..4), None, began).expect("a row went");
        // Part of the way there, another goes.
        let later = began + motion::BASE.mul_f32(0.4);
        let along = settle.progress(later).expect("still on its way");
        let Some(Way::Off(left)) = settle.way(2, along) else {
            panic!("the row is still off its place");
        };
        assert!(left > 0. && left < 1., "{left}");
        let next =
            Settle::between(&second, &rows(&["a", "d", "e"]), &view(0..3), Some(&settle), later).expect("another");
        // "d" was on line 2, drawn `left` below it, and is laid out on line 1 now.
        assert_eq!(next.way(1, 0.), Some(Way::Off(1. + left)));
        // Something changed out of view: what is in view goes on.
        let longer = rows(&["a", "c", "d", "e", "f"]);
        let same = Settle::between(&second, &longer, &view(0..3), Some(&settle), later).expect("still on its way");
        assert_eq!(same.way(2, along), Some(Way::Off(left)));
        // Once it is over there is nothing to go on with.
        let over = began + motion::BASE + Duration::from_millis(50);
        assert!(settle.progress(over).is_none());
        assert!(Settle::between(&second, &longer, &view(0..3), Some(&settle), over).is_none());
    }

    #[test]
    fn at_the_lists_end_the_rows_over_one_that_went_come_down() {
        // Scrolled to its end, the list is scrolled back a line as it loses one: the rows under the one that
        // went are where they were, and the rows over it were a line higher up.
        let old = named(&many(40));
        let mut fewer = many(40);
        fewer.remove(35);
        let at_the_end = View {
            seen: 29..39,
            drawn: 30..40,
            back: 1.,
        };
        let settle = Settle::between(&old, &named(&fewer), &at_the_end, None, Instant::now()).expect("a row went");
        assert_eq!(settle.way(30, 0.), Some(Way::Off(-1.)));
        assert_eq!(settle.way(34, 0.), Some(Way::Off(-1.)));
        assert_eq!(settle.way(35, 0.), None);
        assert_eq!(settle.way(38, 0.), None);
        // The one that went is where it was, a line higher up as the list is scrolled now, and goes down under the
        // row under it with the rows over it.
        let [gone] = settle.gone() else { panic!("one row went") };
        assert_eq!(gone.way(0.), (-1., 1.));
        assert_eq!(gone.way(0.75), (-0.25, 0.25));
        assert_eq!(gone.way(1.), (0., 0.));
    }

    /// The lines that went as `old` became `new`, with the lines `seen` of both in view.
    fn gone_from(old: &Rows, new: &Rows, seen: Range<usize>) -> Vec<Gone> {
        let settle = Settle::between(old, new, &view(seen), None, Instant::now());
        settle.map_or(Vec::new(), |settle| settle.gone().to_vec())
    }

    #[test]
    fn a_row_that_went_is_covered_by_the_row_under_it() {
        let old = rows(&["a", "b", "c", "d"]);
        let new = rows(&["a", "c", "d"]);
        let settle = Settle::between(&old, &new, &view(0..4), None, Instant::now()).expect("a row went");
        let [gone] = settle.gone() else { panic!("one row went") };
        assert_eq!(gone.line, 1);
        for along in [0., 0.25, 0.75] {
            // It stays, and shows down to where the row under it has come.
            let Some(Way::Off(off)) = settle.way(1, along) else {
                panic!("the row under it is on its way");
            };
            assert_eq!(gone.way(along), (0., off));
        }
        assert_eq!(gone.way(1.), (0., 0.));
        // Another one further down goes up with the row over it, and is covered by the row under it as well.
        let two = gone_from(&rows(&["a", "b", "c", "d", "e"]), &rows(&["a", "c", "e"]), 0..5);
        let [first, second] = two.as_slice() else {
            panic!("two rows went")
        };
        assert_eq!((first.line, second.line), (1, 3));
        assert_eq!((first.way(0.), second.way(0.)), ((0., 1.), (0., 1.)));
        assert_eq!((first.way(0.5), second.way(0.5)), ((0., 0.5), (-0.5, 0.5)));
        assert_eq!((first.way(1.), second.way(1.)), ((0., 0.), (-1., 0.)));
    }

    #[test]
    fn rows_that_went_together_are_covered_from_the_last_one_up() {
        let old = rows(&["a", "b", "c", "d"]);
        // Under a row that comes up over both, and as the last ones, with nothing under them.
        for (old, new) in [(&old, rows(&["a", "d"])), (&rows(&["a", "b", "c"]), rows(&["a"]))] {
            let both = gone_from(old, &new, 0..old.len());
            let [first, second] = both.as_slice() else {
                panic!("two rows went")
            };
            assert_eq!((first.way(0.), second.way(0.)), ((0., 1.), (0., 1.)));
            assert_eq!((first.way(0.25), second.way(0.25)), ((0., 1.), (0., 0.5)));
            assert_eq!((first.way(0.5), second.way(0.5)), ((0., 1.), (0., 0.)));
            assert_eq!((first.way(0.75), second.way(0.75)), ((0., 0.5), (0., 0.)));
            assert_eq!((first.way(1.), second.way(1.)), ((0., 0.), (0., 0.)));
        }
        // The first ones: the row under them comes up to the top.
        let first = gone_from(&old, &rows(&["b", "c", "d"]), 0..4);
        assert_eq!(first.iter().map(|gone| gone.way(0.5)).collect::<Vec<_>>(), [(0., 0.5)]);
    }

    #[test]
    fn a_row_another_one_took_the_place_of_is_gone_at_once() {
        // "b" is "bb" now, and sorts where it was: it is there, whole, and nothing of the old one with it.
        let old = rows(&["a", "b", "c", "d"]);
        assert!(gone_from(&old, &rows(&["a", "bb", "c", "d"]), 0..4).is_empty());
        assert!(gone_from(&old, &rows(&["a", "b", "c", "dd"]), 0..4).is_empty());
        // It is "e", and sorts last: the rows after it come up over its place.
        assert_eq!(gone_from(&old, &rows(&["a", "c", "d", "e"]), 0..4).len(), 1);
        // A row out of view goes: nothing of it was there to see.
        assert!(gone_from(&old, &rows(&["a", "b", "c"]), 0..3).is_empty());
    }

    #[test]
    fn a_row_that_goes_while_it_is_on_its_way_goes_on_from_where_it_is_drawn() {
        let (first, second) = (rows(&["a", "b", "c", "d"]), rows(&["a", "c", "d"]));
        let began = Instant::now();
        let settle = Settle::between(&first, &second, &view(0..4), None, began).expect("a row went");
        let later = began + motion::BASE.mul_f32(0.4);
        let along = settle.progress(later).expect("still on its way");
        let Some(Way::Off(left)) = settle.way(1, along) else {
            panic!("the row is still off its place");
        };
        // "c" goes, drawn `left` of a line below its place: it goes on to that, under "d", which is as far below.
        let next = Settle::between(&second, &rows(&["a", "d"]), &view(0..3), Some(&settle), later).expect("another");
        let [gone] = next.gone() else { panic!("one row went") };
        assert_eq!(gone.way(0.), (left, 1.));
        assert_eq!(gone.way(1.), (0., 0.));
    }

    #[test]
    fn a_group_goes_with_its_header() {
        let spec = RowSpec {
            group: GroupBy::Type,
            ..RowSpec::default()
        };
        let old = build_rows(&entries(&["a.md", "b.png", "c.txt"]), &spec, 0);
        let new = build_rows(&entries(&["a.md", "c.txt"]), &spec, 0);
        let lines = layout_rows::line_count(&old);
        assert_eq!((lines, layout_rows::line_count(&new)), (6, 4));
        let gone = gone_from(&old, &new, 0..lines);
        let [header, row] = gone.as_slice() else {
            panic!("a header and its row went")
        };
        assert_eq!(header.line + 1, row.line);
        assert_eq!((header.way(0.25), row.way(0.25)), ((0., 1.), (0., 0.5)));
    }

    #[test]
    fn rows_with_places_of_their_own_go_from_the_place_each_had() {
        // The grid's tiles: one went, and the ones after it come a place nearer.
        let old = named(&many(12));
        let mut fewer = many(12);
        fewer.remove(3);
        let now = Instant::now();
        let settle = Settle::of_rows(&old, &named(&fewer), &view(0..11), (100, false), None, now).expect("a tile went");
        assert_eq!(settle.way(2, 0.), None);
        assert_eq!(settle.way(3, 0.), Some(Way::Off(1.)));
        assert_eq!(settle.way(10, 0.), Some(Way::Off(1.)));
        // One came: it is uncovered as the one on its place goes a place on.
        let mut more = many(12);
        more.insert(5, "f00004a.txt".to_string());
        let settle = Settle::of_rows(&old, &named(&more), &view(0..13), (100, false), None, now).expect("a tile came");
        assert_eq!(settle.way(5, 0.), Some(Way::Shown(0., 0.)));
        assert_eq!(settle.way(6, 0.), Some(Way::Off(-1.)));
        // Nothing in view has another place: there is nothing to settle, unless the view itself is moved.
        assert!(Settle::of_rows(&old, &named(&fewer), &view(0..3), (100, false), None, now).is_none());
        let moved =
            Settle::of_rows(&old, &named(&fewer), &view(0..3), (100, true), None, now).expect("the view is moved");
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
