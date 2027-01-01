//! What came of a question: the first rows of its answer, or what is wrong with it.

use super::Growing;
use super::cells::Keeper;
use super::rows::{OpenRow, Shown, rows_of};
use crate::sql::ask::{Answer, Asked, answer_to};
use crate::sql::mistake::{Mistake, Understood};
use crate::sql::plan::Watch;
use glint_num::nearest_f64;
use glint_plugin::page::{Block, ui};
use glint_plugin::threads::Home;
use glint_plugin::{format, js, say};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many rows of an answer are shown. The others are only counted.
const MOST_ROWS: usize = 1000;

/// For how long the page stays as it is while rows are counted.
const PAUSE: Duration = Duration::from_millis(500);

/// How many letters are shown before and after a mistake. They have to fit into a line, as the arrow stands below the place.
const AROUND: usize = 26;

/// An answer as far as it is there.
#[derive(Default)]
pub struct Grown {
    shown: Shown,
    /// How many rows it has.
    pub count: u64,
    seconds: f64,
    is_all: bool,
}

/// An answer on the page.
#[derive(Clone)]
pub struct Answered {
    /// No other answer has it, so that none is sorted as the one before was.
    id: String,
    /// What is there of it.
    pub grown: Arc<Growing<Grown>>,
    opened: OpenRow,
}

impl Answered {
    /// One with this `id`, of which nothing is there yet.
    #[must_use]
    pub fn new(id: String) -> Self {
        Self {
            id,
            grown: Arc::default(),
            opened: OpenRow::default(),
        }
    }

    /// How many rows it has, how long it took, and the first of them.
    #[must_use]
    pub fn page(&self) -> Block {
        let grown = self.grown.held();
        let Grown {
            shown,
            count,
            seconds,
            is_all,
        } = &*grown;
        let said = if *is_all {
            let time = format::number(*seconds, if *seconds < 1.0 { 3 } else { 1 });
            say!("{n} rows in {time} s", n = *count, time = time)
        } else {
            say!("More than {n} rows", n = *count)
        };
        vec![
            ui::text(said),
            rows_of(shown, &self.opened, self.id.clone(), Some(*count)),
        ]
        .into()
    }
}

/// Hears of the rows that are read for a question, and says how many they are by now.
#[must_use]
pub fn counting(home: &Home) -> Watch {
    let (home, read) = (home.clone(), Cell::new(0));
    Rc::new(move |more| {
        read.set(read.get() + more as u64);
        home.says(nearest_f64(read.get()), 0.0)
    })
}

/// Reads the answer to a question on another thread. `grown` gets its first rows, then more of it, and at the end all.
pub fn read(question: &str, files: &[Rc<Asked>], home: &Home, grown: &Growing<Grown>) -> Understood {
    let (begun, watch) = (Instant::now(), counting(home));
    let Answer { columns, mut rows } = answer_to(question, files, &watch)?;
    grown.held().shown.columns = columns;
    let (mut keeper, mut count) = (Keeper::new(MOST_ROWS), 0);
    let mut drawn: Option<Instant> = None;
    while let Some(piece) = rows.next()? {
        keeper.add(&piece);
        count += piece.len() as u64;
        if count == 0 || drawn.is_some_and(|drawn| drawn.elapsed() < PAUSE) {
            continue;
        }
        let first = keeper.rows().to_vec();
        {
            let mut grown = grown.held();
            grown.shown.rows = first;
            grown.count = count;
        }
        grown.is_to_be_seen();
        watch(0)?;
        drawn = Some(Instant::now());
    }
    let mut grown = grown.held();
    grown.shown.rows = keeper.into_rows();
    grown.count = count;
    grown.seconds = begun.elapsed().as_secs_f64().max(0.001);
    grown.is_all = true;
    Ok(())
}

/// What is wrong in a question, and the place.
#[must_use]
pub fn mistake_in(question: &str, mistake: &Mistake) -> Block {
    let before = question.get(..mistake.at).unwrap_or(question);
    let number = before.split('\n').count();
    let place = js::length(before.rsplit('\n').next().unwrap_or_default());
    let line = question.split('\n').nth(number - 1).unwrap_or_default();
    let from = place.saturating_sub(AROUND);
    // A tab stays one, so that the arrow stands below the place.
    let space = part(line, from, place).chars().map(|letter| match letter {
        '\t' => "\t",
        letter if letter.len_utf16() > 1 => "  ",
        _ => " ",
    });
    vec![
        ui::note_in(&mistake.words, "bad"),
        ui::text(say!(
            "Line {line}, character {place}:",
            line = number,
            place = place + 1
        )),
        ui::code(
            &format!("{}\n{}^", part(line, from, place + AROUND), space.collect::<String>()),
            "sql",
        ),
    ]
    .into()
}

/// The letters of a text from one place to another, both counted as JavaScript counts.
fn part(text: &str, from: usize, to: usize) -> &str {
    let before = js::first(text, from).len();
    js::first(text, to).get(before..).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(question: &str, at: usize) -> Vec<String> {
        let Block::Many(blocks) = mistake_in(question, &Mistake::new(at, "Wrong".into())) else {
            panic!("there are some")
        };
        let texts = blocks.into_iter().filter_map(|block| match block {
            Block::Text(text) => Some(text),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_mistake_has_its_line_with_an_arrow_below_the_place() {
        let question = "SELECT 1\n\tFROM x\nWHERE y";
        let at = question.find('x').expect("it is there");
        assert_eq!(
            shown(question, at),
            ["Line 2, character 7:", "```sql\n\tFROM x\n\t     ^\n```"]
        );
        // Only what is around it is shown of a long line.
        let long = format!("SELECT '{}', {}", "😀".repeat(50), "a, ".repeat(50));
        let [place, code] = &shown(&long, long.find("a,").expect("it is there"))[..] else {
            panic!("there are two")
        };
        assert_eq!(place, "Line 1, character 112:");
        let lines: Vec<&str> = code.lines().collect();
        assert!(lines[1].starts_with("😀") && lines[1].ends_with("a, a,"));
        // An emoji that is half in is in.
        assert_eq!(js::length(lines[1]), 2 * AROUND + 1);
        assert_eq!(
            js::length(lines[2]),
            js::length(lines[1].split_once('a').expect("it is there").0) + 1
        );
        assert_eq!(shown("", 0), ["Line 1, character 1:", "```sql\n\n^\n```"]);
    }
}
