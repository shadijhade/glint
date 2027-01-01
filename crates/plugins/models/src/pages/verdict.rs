//! What a check for printing says of a model in words.

use crate::check::faults::Counts;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::words::say;
use glint_plugin::{say, sentence};

/// Whether nothing at all is wrong.
const fn is_fine(counts: &Counts) -> bool {
    counts.is_sound() && !counts.is_mendable()
}

/// What the person should know first.
#[must_use]
pub fn verdict_of(counts: &Counts) -> Block {
    if is_fine(counts) {
        ui::note_in(say!("A printer can make it as it is"), "good")
    } else if counts.is_sound() {
        let text = say!("A printer can make it. Repair takes out the triangles that aren't needed");
        ui::note_in(text, "good")
    } else if counts.is_mendable() {
        let text = say!("A printer will have trouble with it. Repair writes a mended copy next to it");
        ui::note_in(text, "warn")
    } else {
        let text = say!("Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right");
        ui::note_in(text, "warn")
    }
}

/// The same in a word or two.
#[must_use]
pub fn result_of(counts: &Counts) -> Cell {
    let (text, tone) = if is_fine(counts) {
        (say!("Ready"), "good")
    } else if counts.is_sound() {
        (say!("Nearly ready"), "good")
    } else if counts.is_mendable() {
        (say!("Needs repair"), "warn")
    } else {
        (say!("Shared edges"), "warn")
    };
    Cell::chip(text).tone(tone)
}

/// A kind of fault: what it is called, and how many there are of it.
type Kind = (&'static str, fn(&Counts) -> usize);

const KINDS: [Kind; 5] = [
    (sentence!("Holes"), |counts| counts.holes),
    (sentence!("Triangles facing inwards"), |counts| counts.turned),
    (sentence!("Shared edges"), |counts| counts.crowded),
    (sentence!("Triangles there twice"), |counts| counts.doubles),
    (sentence!("Triangles without an area"), |counts| counts.empty),
];

/// How many of each there are, without those that there are none of.
#[must_use]
pub fn faults_facts(counts: &Counts) -> Vec<(String, Cell)> {
    let facts = KINDS
        .iter()
        .map(|(name, count)| (say(name), Some(count(counts)).filter(|count| *count > 0)));
    facts.map(|(name, count)| (name, count.into())).collect()
}

/// What a repair has done: the faults `before` and `after` it.
#[must_use]
pub fn compared_faults(before: Counts, after: Counts) -> Block {
    let is_there = |(_, count): &Kind| count(&before) + count(&after) > 0;
    ui::table(KINDS.into_iter().filter(is_there).collect())
        .column(say!("Fault"), |(name, _)| say(name))
        .column(say!("Before"), |(_, count)| count(&before))
        .column(say!("After"), |(_, count)| count(&after))
        .into()
}
