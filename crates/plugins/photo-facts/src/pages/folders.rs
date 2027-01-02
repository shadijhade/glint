//! "Sort into folders…": photos go into folders for the years, months or days in which they were taken.

use super::dated::{Dated, Shot, dated_of, lenient_switch, shots_in, shown, shown_among, sort_by, source_text};
use super::files::{Failures, done_of, no_photos};
use crate::photo::when::{ClockTime, clock_time_of, iso_text};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::plan::Step;
use glint_plugin::serve::Stay;
use glint_plugin::{does, run, say};
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

/// The folders for a time, by their paths below the one that the photo is in now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    YearAndMonth,
    YearAndFullMonth,
    YearAndDay,
    Month,
    Day,
}

const PATTERNS: [Pattern; 5] = [
    Pattern::YearAndMonth,
    Pattern::YearAndFullMonth,
    Pattern::YearAndDay,
    Pattern::Month,
    Pattern::Day,
];

impl fmt::Display for Pattern {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::YearAndMonth => "yearAndMonth",
            Self::YearAndFullMonth => "yearAndFullMonth",
            Self::YearAndDay => "yearAndDay",
            Self::Month => "month",
            Self::Day => "day",
        })
    }
}

/// The steps to the folder for a time.
fn steps_for(pattern: Pattern, time: ClockTime) -> Vec<String> {
    let text = iso_text(time);
    let mut parts = text.split(|sign: char| !sign.is_ascii_digit());
    let mut next = || parts.next().unwrap_or_default();
    let (year, month, day) = (next(), next(), next());
    let (full_month, full_day) = (format!("{year}-{month}"), format!("{year}-{month}-{day}"));
    match pattern {
        Pattern::YearAndMonth => vec![year.to_owned(), month.to_owned()],
        Pattern::YearAndFullMonth => vec![year.to_owned(), full_month],
        Pattern::YearAndDay => vec![year.to_owned(), full_day],
        Pattern::Month => vec![full_month],
        Pattern::Day => vec![full_day],
    }
}

/// A file, and the folder that it goes into.
#[derive(Clone)]
struct Moved {
    item: Item,
    folder: String,
    dated: Dated,
}

struct Folders {
    stay: Stay,
    shots: Vec<Rc<Shot>>,
    failures: Failures,
    pattern: Cell<Pattern>,
    is_lenient: Cell<bool>,
}

/// Shows into which folders the chosen photos would go.
pub async fn folders(stay: Stay) -> Done<Option<View>> {
    let failures = Failures::default();
    let shots = shots_in(&stay, &failures).await?;
    if shots.is_empty() {
        return Err(no_photos(&stay.items));
    }
    let this = Rc::new(Folders {
        stay,
        shots,
        failures,
        pattern: Cell::new(Pattern::YearAndMonth),
        is_lenient: Cell::new(false),
    });
    Ok(ui::view(move || this.page()))
}

impl Folders {
    async fn move_all(&self, files: &[Moved]) -> Done {
        let steps = files.iter().map(|file| {
            Ok(Step::Move {
                from: file.item.path.clone(),
                to: file.item.beside(&file.folder)?.path,
            })
        });
        let steps = steps.collect::<Done<Vec<Step>>>()?;
        let count = done_of(&steps, |count| say!("Sort {n} files into folders", n = count)).await?;
        if count > 0 {
            self.stay.notify(&say!("{n} files are moved", n = count));
            self.stay.close();
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, pattern, is_lenient) = (self, self.pattern.get(), self.is_lenient.get());
        let dated = dated_of(&self.shots, is_lenient);
        let mut files: Vec<Moved> = dated.iter().flat_map(|own| moves_of(own, pattern)).collect();
        sort_by(&mut files, |file| &file.folder);
        let (count, shared, files) = (files.len(), shown_among(&self.shots), Rc::new(files));
        let example = dated
            .first()
            .map_or_else(|| clock_time_of(run::date()), |first| first.time);
        // Each pattern is shown as the folder for one of the photos.
        let patterns = PATTERNS.map(|pattern| (pattern, steps_for(pattern, example).join("\\")));
        let choice = ui::choices(say!("Folders"), &pattern, patterns)
            .id("pattern")
            .on_change(does!([this] | pattern: Pattern | {
                this.pattern.set(pattern);
                Ok(())
            }));
        let lenient = lenient_switch(
            &self.shots,
            is_lenient,
            does!([this] | is_lenient: bool | {
                this.is_lenient.set(is_lenient);
                Ok(())
            }),
        );
        let mut table = ui::table(files.to_vec())
            .column(say!("File"), move |file: &Moved| shown(&file.item, shared))
            .column(say!("Taken"), |file| iso_text(file.dated.time));
        if is_lenient {
            table = table.column(say!("Time from"), |file| source_text(file.dated.by));
        }
        let button = ui::button(
            say!("Move {n} files", n = count),
            does!([this, files] || { this.move_all(&files).await }),
        );
        let is_done = count == 0 && !dated.is_empty();
        ui::page(
            say!("Sort into folders"),
            vec![
                choice.into(),
                lenient,
                self.failures.table(),
                table.group(|file| file.folder.clone()).into(),
                is_done
                    .then(|| ui::note_in(say!("All of them are in these folders already"), "good"))
                    .into(),
                button.main().off(count == 0).into(),
            ],
        )
    }
}

/// Moves for all files of a shot, or none when they are in the right folder.
fn moves_of(own: &Dated, pattern: Pattern) -> Vec<Moved> {
    let (steps, shot) = (steps_for(pattern, own.time), &own.shot);
    // Those in "2026" already only have to go into "05" there.
    let is_there = |count: &usize| shot.parent.ends_with(&format!("\\{}", steps[..*count].join("\\")));
    let there = (1..=steps.len()).rev().find(is_there).unwrap_or(0);
    let folder = steps[there..].join("\\");
    if folder.is_empty() {
        return Vec::new();
    }
    let moves = shot.items.iter().map(|item| Moved {
        item: item.clone(),
        folder: folder.clone(),
        dated: own.clone(),
    });
    moves.collect()
}
