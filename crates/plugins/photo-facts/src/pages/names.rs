//! "Name by date…": photos get the time at which they were taken for a name.

use super::dated::{Dated, Shot, dated_of, lenient_switch, shots_in, shown, shown_among, source_text};
use super::files::{Failures, done_of, no_photos};
use crate::photo::when::{ClockTime, clock_time_of, iso_text};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::plan::Step;
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, run, say};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

/// How a name is made of the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    Dots,
    Dashes,
    Digits,
    Count,
}

const PATTERNS: [Pattern; 4] = [Pattern::Dots, Pattern::Dashes, Pattern::Digits, Pattern::Count];

impl fmt::Display for Pattern {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::Dots => "dots",
            Self::Dashes => "dashes",
            Self::Digits => "digits",
            Self::Count => "count",
        })
    }
}

/// What stands behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Behind {
    Nothing,
    Old,
    Words,
}

impl fmt::Display for Behind {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::Nothing => "nothing",
            Self::Old => "old",
            Self::Words => "words",
        })
    }
}

/// A file, and what it will be called.
#[derive(Clone)]
struct Renamed {
    from: Item,
    to: String,
    dated: Dated,
}

/// The longest name without its number and its type. With them, Windows takes up to 255 letters.
const LONGEST: usize = 200;

/// What the person has chosen.
#[derive(Clone)]
struct Chosen {
    pattern: Pattern,
    behind: Behind,
    words: String,
    is_lenient: bool,
}

struct Names {
    stay: Stay,
    shots: Vec<Rc<Shot>>,
    failures: Failures,
    chosen: RefCell<Chosen>,
}

/// Shows what the chosen photos would be called.
pub async fn names(stay: Stay) -> Done<Option<View>> {
    let failures = Failures::default();
    let shots = shots_in(&stay, &failures).await?;
    if shots.is_empty() {
        return Err(no_photos(&stay.items));
    }
    let this = Rc::new(Names {
        stay,
        shots,
        failures,
        chosen: RefCell::new(Chosen {
            pattern: Pattern::Dots,
            behind: Behind::Nothing,
            words: String::new(),
            is_lenient: false,
        }),
    });
    Ok(ui::view(move || this.page()))
}

/// The part of a name that comes from the time. `count` is how many photos of the day there are up to this one.
fn start_of(pattern: Pattern, time: ClockTime, count: usize) -> String {
    let text = iso_text(time);
    match pattern {
        Pattern::Dots => text.replace(':', "."),
        Pattern::Dashes => text.replacen(' ', "_", 1).replace(':', "-"),
        Pattern::Digits => text.replacen(' ', "_", 1).replace(['-', ':'], ""),
        Pattern::Count => format!("{} {count:03}", js::first(&text, 10)),
    }
}

/// What the name of a file can't have.
fn is_forbidden(sign: char) -> bool {
    sign < ' ' || "\\/:*?\"<>|".contains(sign)
}

impl Chosen {
    /// The name of a shot that is number `count` of its day.
    fn name_of(&self, dated: &Dated, count: usize) -> String {
        let end = match self.behind {
            Behind::Nothing => String::new(),
            Behind::Words => self.words.chars().filter(|sign| !is_forbidden(*sign)).collect(),
            // A name that has the time already doesn't get it once more.
            Behind::Old => PATTERNS.iter().fold(dated.shot.stem.clone(), |name, pattern| {
                name.replacen(&start_of(*pattern, dated.time, count), "", 1)
            }),
        };
        let name = format!("{} {}", start_of(self.pattern, dated.time, count), trimmed(&end));
        trimmed(js::first(&name, LONGEST)).to_owned()
    }
}

impl Names {
    async fn rename(&self, files: &[Renamed]) -> Done {
        let steps = files.iter().map(|file| Step::Rename {
            from: file.from.path.clone(),
            to: file.to.clone(),
        });
        let steps: Vec<Step> = steps.collect();
        let count = done_of(&steps, |count| say!("Name {n} files by date", n = count)).await?;
        if count > 0 {
            self.stay.notify(&say!("{n} files are renamed", n = count));
            self.stay.close();
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, chosen) = (self, self.chosen.borrow().clone());
        let dated = dated_of(&self.shots, chosen.is_lenient);
        let files: Rc<Vec<Renamed>> = Rc::new(renamed(&self.shots, &dated, &chosen));
        let example = dated
            .first()
            .map_or_else(|| clock_time_of(run::date()), |first| first.time);
        let (count, shared) = (files.len(), shown_among(&self.shots));
        let patterns = PATTERNS.map(|pattern| (pattern, start_of(pattern, example, 1)));
        let pattern = ui::choices(say!("Name"), &chosen.pattern, patterns)
            .id("pattern")
            .on_change(does!([this] | pattern: Pattern | {
                this.chosen.borrow_mut().pattern = pattern;
                Ok(())
            }));
        let ends = [
            (Behind::Nothing, say!("Nothing")),
            (Behind::Old, say!("The old name")),
            (Behind::Words, say!("Other words")),
        ];
        let behind = ui::choices(say!("Behind it"), &chosen.behind, ends)
            .id("behind")
            .on_change(does!([this] | behind: Behind | {
                this.chosen.borrow_mut().behind = behind;
                Ok(())
            }));
        let words = (chosen.behind == Behind::Words).then(|| {
            ui::input(say!("Words"), chosen.words.clone())
                .id("words")
                .on_text(does!([this] | typed: String | {
                    this.chosen.borrow_mut().words = typed;
                    Ok(())
                }))
        });
        let lenient = lenient_switch(
            &self.shots,
            chosen.is_lenient,
            does!([this] | is_lenient: bool | {
                this.chosen.borrow_mut().is_lenient = is_lenient;
                Ok(())
            }),
        );
        let mut table = ui::table(files.to_vec())
            .column(say!("Now"), move |file: &Renamed| shown(&file.from, shared))
            .column(say!("Then"), |file| file.to.clone());
        if chosen.is_lenient {
            table = table.column(say!("Time from"), |file| source_text(file.dated.by));
        }
        let button = ui::button(
            say!("Rename {n} files", n = count),
            does!([this, files] || { this.rename(&files).await }),
        );
        let is_done = count == 0 && !dated.is_empty();
        ui::page(
            say!("Name by date"),
            vec![
                pattern.into(),
                behind.into(),
                words.into(),
                lenient,
                self.failures.table(),
                table.into(),
                is_done
                    .then(|| ui::note_in(say!("All of them have these names already"), "good"))
                    .into(),
                button.main().off(count == 0).into(),
            ],
        )
    }
}

/// The files that get another name. A number follows a name that another shot in the folder has.
fn renamed(shots: &[Rc<Shot>], dated: &[Dated], chosen: &Chosen) -> Vec<Renamed> {
    let path_of = |parent: &str, stem: &str| format!("{parent}\\{stem}").to_lowercase();
    // All are there until the last of them is renamed, so what they are called now is taken, too.
    let mut owners: HashMap<String, Rc<Shot>> = shots
        .iter()
        .map(|shot| (path_of(&shot.parent, &shot.stem), Rc::clone(shot)))
        .collect();
    let (mut days, mut files): (HashMap<String, usize>, Vec<Renamed>) = (HashMap::new(), Vec::new());
    // The last number behind each name.
    let mut numbers: HashMap<String, usize> = HashMap::new();
    for own in dated {
        let Shot {
            items, parent, stem, ..
        } = &*own.shot;
        let day = format!("{parent}\\{}", js::first(&iso_text(own.time), 10));
        let count = days.entry(day).or_default();
        *count += 1;
        let wanted = chosen.name_of(own, *count);
        // One that got its number the last time keeps it.
        if without_number(stem) == wanted {
            continue;
        }
        let is_free = |owners: &HashMap<String, Rc<Shot>>, name: &str| {
            let owner = owners.get(&path_of(parent, name));
            owner.is_none_or(|owner| Rc::ptr_eq(owner, &own.shot))
        };
        let mut name = wanted.clone();
        if !is_free(&owners, &name) {
            // Those before this one have all smaller numbers, unless one of these is its own: it is called so now, but for the
            // case of its letters.
            let last = numbers.entry(path_of(parent, &wanted)).or_insert(1);
            let mine = number_of(stem).filter(|number| (2..=*last).contains(number));
            let mine = mine.map(|number| format!("{wanted} ({number})"));
            name = mine.filter(|mine| is_free(&owners, mine)).unwrap_or_else(|| {
                loop {
                    *last += 1;
                    let next = format!("{wanted} ({last})");
                    if is_free(&owners, &next) {
                        break next;
                    }
                }
            });
        }
        owners.insert(path_of(parent, &name), Rc::clone(&own.shot));
        let all = items.iter().map(|from| Renamed {
            from: from.clone(),
            to: format!("{name}{}", from.name.get(stem.len()..).unwrap_or_default()),
            dated: own.clone(),
        });
        files.extend(all.filter(|file| file.from.name != file.to));
    }
    files
}

/// A name and the number that follows one which another file has: "2026-12-23 (2)".
fn numbered(stem: &str) -> Option<(&str, &str)> {
    let (name, digits) = stem.strip_suffix(')')?.rsplit_once(" (")?;
    let is_number = !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit());
    is_number.then_some((name, digits))
}

fn without_number(stem: &str) -> &str {
    numbered(stem).map_or(stem, |(name, _)| name)
}

fn number_of(stem: &str) -> Option<usize> {
    numbered(stem).and_then(|(_, digits)| digits.parse().ok())
}
