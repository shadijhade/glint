//! The preview "Columns": what is in each column of a table, by its first rows or by all of them.

use super::cells::MOST_COLUMNS;
use super::choices::{Choice, Ready, choice_field, choices_of, first_of, open_in};
use super::files::{Opened, open_one, says_reading, watch_from};
use super::groups::in_groups;
use super::tallies::{Choose, bars_of, tallies_of, telling_of};
use super::{Growing, reason_of};
use crate::data::tally::{Counter, Tally};
use glint_num::{nearest_f64, usize_from_u64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many rows are counted unless the person asks for all.
const FIRST_ROWS: usize = 100_000;

/// For how long the page stays as it is while it goes on.
const PAUSE: Duration = Duration::from_secs(1);

/// What is known of the columns of a table by now.
#[derive(Default)]
struct Counted {
    tallies: Vec<Tally>,
    /// By how many rows that is known.
    rows: u64,
    /// How many columns the table has.
    width: usize,
    /// Whether all of its rows were counted.
    is_all: bool,
    fault: Option<String>,
    /// Whether there are enough rows to tell which column is worth a look.
    is_telling: bool,
}

/// A table whose values are being counted, or were.
struct Counting {
    choice: Arc<Choice>,
    counted: Arc<Growing<Counted>>,
    is_done: Cell<bool>,
    /// Whether the person has gone on to another table.
    is_left: Cell<bool>,
    /// The number of the column whose most frequent values are shown.
    column: Rc<Cell<Option<usize>>>,
}

impl Counting {
    fn of(choice: Arc<Choice>, column: Option<usize>) -> Rc<Self> {
        Rc::new(Self {
            choice,
            counted: Arc::default(),
            is_done: Cell::new(false),
            is_left: Cell::new(false),
            column: Rc::new(Cell::new(column)),
        })
    }

    /// Shows the column that says the most, if the person hasn't chosen one.
    fn chooses(&self) {
        if self.column.get().is_none() {
            self.column.set(telling_of(&self.counted.held().tallies));
        }
    }
}

/// A file with its tables and views.
type Source = (Opened, Vec<Arc<Choice>>);

struct Columns {
    stay: Stay,
    source: RefCell<Source>,
    counting: RefCell<Rc<Counting>>,
}

/// Shows what is in the columns of a table.
pub async fn columns(stay: Stay) -> Done<Option<View>> {
    let item = stay.item()?;
    let work = move |home: &Home| {
        let (file, asked) = open_one(&item, FIRST_ROWS, home)?;
        let choices = choices_of(&file.source, 0);
        let first = first_of(&choices, &[asked], &watch_from(home))?;
        Ok(((file, choices), first))
    };
    let (source, first) = apart(&says_reading(&stay), work).await?;
    let page = Rc::new(Columns {
        stay: stay.clone(),
        source: RefCell::new(source),
        counting: RefCell::new(Counting::of(first, None)),
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    page.count(FIRST_ROWS).await?;
    Ok(Some(view))
}

impl Columns {
    fn page(self: &Rc<Self>) -> Leaf {
        let (me, (file, choices), now) = (Rc::clone(self), &*self.source.borrow(), self.counting.borrow().clone());
        let notes: Vec<Block> = file.source.notes.iter().map(ui::note).collect();
        let change = does!([me] | choice: Arc<Choice> | {
            me.goes_to(Counting::of(choice, None));
            me.count(FIRST_ROWS).await
        });
        let counted = now.counted.held();
        let can_go_on = now.is_done.get() && !counted.is_all && counted.fault.is_none();
        let more = || ui::button(say!("Count all rows"), does!([me] || { me.count_all().await }));
        let blocks = vec![
            notes.into(),
            choice_field(choices, &now.choice, change),
            about(&now, &counted),
            can_go_on.then(more).into(),
        ];
        Leaf { title: None, blocks }
    }

    async fn count_all(&self) -> Done {
        let now = self.counting.borrow().clone();
        let item = self.source.borrow().0.item.clone();
        // In JSON, columns and tables can come that aren't in the first rows.
        let work = move |home: &Home| {
            let (file, _) = open_one(&item, usize::MAX, home)?;
            let choices = choices_of(&file.source, 0);
            Ok((file, choices))
        };
        let source = apart(&says_reading(&self.stay), work).await?;
        let same = source
            .1
            .iter()
            .find(|choice| choice.name == now.choice.name)
            .unwrap_or(&now.choice);
        let counting = Counting::of(Arc::clone(same), now.column.get());
        self.source.replace(source);
        self.goes_to(counting);
        self.count(usize::MAX).await
    }

    fn goes_to(&self, counting: Rc<Counting>) {
        self.counting.replace(counting).is_left.set(true);
    }

    /// Counts the table until there are so many rows.
    async fn count(&self, most: usize) -> Done {
        let now = self.counting.borrow().clone();
        let (file, choice, counted) = (
            self.source.borrow().0.clone(),
            Arc::clone(&now.choice),
            Arc::clone(&now.counted),
        );
        let work = move |home: &Home| {
            let files = [file.asked(home)];
            let end = open_in(&files, &choice, &watch_from(home)).and_then(|ready| {
                let count = Count {
                    home,
                    known: choice.count.get().copied(),
                    ready: &ready,
                    counted: &counted,
                    most: most as u64,
                };
                count.all()
            });
            if let Err(fault) = end {
                counted.held().fault = Some(reason_of(fault)?);
            }
            Ok(())
        };
        let end = apart(&self.says_counting(&now), work).await;
        if now.is_left.get() {
            return Ok(());
        }
        now.is_done.set(true);
        now.chooses();
        end?;
        self.stay.renew()
    }

    /// Says how many rows are counted, and shows what is known by then.
    fn says_counting(&self, now: &Rc<Counting>) -> Says {
        let (stay, now) = (self.stay.clone(), Rc::clone(now));
        Rc::new(move |done, of| {
            let (stay, now) = (stay.clone(), Rc::clone(&now));
            Box::pin(async move {
                if now.is_left.get() {
                    return Err(Fault::Stopped);
                }
                if now.counted.is_new() {
                    if now.counted.held().is_telling {
                        now.chooses();
                    }
                    stay.renew()?;
                }
                if of > 0.0 {
                    return stay.progress(Some((done, of)), None).await;
                }
                stay.progress(None, Some(&say!("{n} rows read", n = done))).await
            })
        })
    }
}

/// Counts the values of a table on another thread.
struct Count<'a> {
    home: &'a Home,
    /// How many rows the table has, if somebody knows.
    known: Option<u64>,
    ready: &'a Ready,
    counted: &'a Growing<Counted>,
    most: u64,
}

impl Count<'_> {
    fn all(&self) -> Done {
        let width = self.ready.columns.len();
        self.counted.held().width = width;
        let shown = width.min(MOST_COLUMNS);
        in_groups(self.ready.is_by_columns, shown, |group| self.group(&group, shown))?;
        let mut counted = self.counted.held();
        counted.is_all = counted.rows < self.most;
        Ok(())
    }

    /// Counts some of the columns, and adds what they have to what is known of those before them.
    fn group(&self, group: &Range<usize>, width: usize) -> Done {
        let (is_first, rows) = (group.start == 0, self.counted.held().rows);
        if !is_first {
            self.counted.is_to_be_seen();
        }
        let mut values = Counter::new(self.ready.columns.get(group.clone()).unwrap_or_default());
        let keep = |values: &Counter| {
            let tallies = values.tallies();
            let mut counted = self.counted.held();
            counted.tallies.truncate(group.start);
            counted.tallies.extend(tallies);
            counted.rows = values.rows();
        };
        // How many rows there are to count. Some files only tell once they were read.
        let all = if is_first {
            self.known.map(|known| known.min(self.most)).or_else(|| self.limit())
        } else {
            Some(rows)
        };
        let says = |n: u64| match all {
            Some(all) => {
                let before = nearest_f64(group.start) * nearest_f64(all);
                let done = before + nearest_f64(group.len()) * nearest_f64(n);
                self.home.says(done, nearest_f64(width) * nearest_f64(all))
            }
            None => self.home.says(nearest_f64(n), 0.0),
        };
        let mut drawn: Option<Instant> = None;
        let mut reads = || {
            let mut rows = self.ready.rows(&group.clone().collect::<Vec<_>>())?;
            while let Some(piece) = rows.next()? {
                values.add(&piece.part(0, usize_from_u64(self.most - values.rows())));
                says(values.rows())?;
                if values.rows() == self.most {
                    break;
                }
                // The next columns are only shown once they have as many rows as those before them.
                if !is_first || drawn.is_some_and(|drawn| drawn.elapsed() < PAUSE) {
                    continue;
                }
                keep(&values);
                // The first rows alone don't tell which column is worth a look.
                self.counted.held().is_telling = drawn.is_some();
                self.counted.is_to_be_seen();
                says(values.rows())?;
                drawn = Some(Instant::now());
            }
            Ok(())
        };
        let end = reads();
        if end.is_ok() || (is_first && end != Err(Fault::Stopped)) {
            keep(&values);
        }
        end
    }

    fn limit(&self) -> Option<u64> {
        (self.most < usize::MAX as u64).then_some(self.most)
    }
}

fn about(now: &Counting, counted: &Counted) -> Block {
    let Counted {
        tallies,
        rows,
        width,
        is_all,
        fault,
        ..
    } = counted;
    let fault = || fault.as_ref().map(|fault| ui::note_in(fault, "bad"));
    if *rows == 0 {
        let nothing = is_all.then(|| ui::text(say!("There are no rows in it.")));
        return vec![nothing.into(), fault().into()].into();
    }
    let column = Rc::clone(&now.column);
    let choose: Choose = Rc::new(move |at| column.set(Some(at)));
    let said = if *is_all {
        say!("All {n} rows are counted.", n = *rows)
    } else {
        say!("The first {n} rows are counted.", n = *rows)
    };
    let (shown, all) = (tallies.len(), *width);
    let note = || ui::note(say!("These are the first {n} of {all} columns", n = shown, all = all));
    vec![
        ui::text(said),
        fault().into(),
        (shown < all).then(note).into(),
        tallies_of(tallies, &now.choice.name, &choose),
        now.column.get().map(|column| bars_of(tallies, column, &choose)).into(),
    ]
    .into()
}
