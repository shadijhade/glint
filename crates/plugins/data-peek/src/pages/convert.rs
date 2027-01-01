//! "Convert…": the tables of files as CSV, JSON or TSV.

use super::choices::{Choice, choices_of, count_rows, open_in};
use super::files::{Failures, Opened, in_a_table, notes_of, open_files, says_opening, watch_from};
use super::formats::{format_field, usual_format, write_rows};
use super::{Growing, reason_of};
use crate::data::names::file_name;
use crate::data::write::Format;
use crate::sql::ask::Asked;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Place;
use glint_plugin::page::{Block, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// A table that can be converted, and whether its file has no other.
struct Convertible {
    choice: Arc<Choice>,
    is_alone: bool,
}

/// What came of the tables so far.
#[derive(Default)]
struct Outcome {
    made: usize,
    failures: Failures,
    /// The name of the table that is written now.
    name: String,
}

struct Convert {
    stay: Stay,
    files: Vec<Opened>,
    failures: Failures,
    all: Vec<Arc<Convertible>>,
    /// The numbers of those that are ticked, in their order.
    picked: RefCell<Vec<usize>>,
    format: Rc<Cell<Format>>,
    /// What came of so many tables the last time.
    outcome: RefCell<Option<(usize, Arc<Growing<Outcome>>)>>,
}

/// Converts the tables of the files that the person chose.
pub async fn convert(stay: Stay) -> Done<Option<View>> {
    let items = stay.items.clone();
    let work = move |home: &Home| open_files(&items, home).map(|(files, _, failures)| (files, failures));
    let (files, failures) = apart(&says_opening(&stay), work).await?;
    let all = files.iter().enumerate().flat_map(|(at, file)| {
        let choices = choices_of(&file.source, at);
        let is_alone = choices.len() == 1;
        choices
            .into_iter()
            .map(move |choice| Arc::new(Convertible { choice, is_alone }))
    });
    let all: Vec<Arc<Convertible>> = all.collect();
    let is_picked = |at: &usize| all.len() == 1 || all.get(*at).is_some_and(|one| !one.choice.is_view);
    let picked: Vec<usize> = (0..all.len()).filter(is_picked).collect();
    let kind = files.first().map(|file| file.item.kind()).unwrap_or_default();
    let page = Rc::new(Convert {
        stay: stay.clone(),
        files,
        failures,
        picked: RefCell::new(picked),
        format: Rc::new(Cell::new(usual_format(&kind).await?)),
        outcome: RefCell::default(),
        all,
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    if page.all.len() > 1 {
        let choices: Vec<Arc<Choice>> = page.ticked().iter().map(|one| Arc::clone(&one.choice)).collect();
        count_rows(&stay, &page.files, choices).await?;
    }
    Ok(Some(view))
}

impl Convert {
    fn page(self: &Rc<Self>) -> Leaf {
        let (me, ticked) = (Rc::clone(self), self.ticked());
        let outcome = self.outcome.borrow();
        let blocks = vec![
            notes_of(&self.files, &self.failures),
            (self.all.len() > 1).then(|| self.table()).into(),
            format_field(say!("Convert to"), &self.format),
            ui::text(place_of(&ticked)),
            outcome
                .as_ref()
                .map(|(count, outcome)| outcome_of(*count, &outcome.held()))
                .into(),
            ui::button(say!("Convert"), does!([me] || { me.run().await }))
                .main()
                .off(ticked.is_empty())
                .into(),
        ];
        Leaf { title: None, blocks }
    }

    fn ticked(&self) -> Vec<Arc<Convertible>> {
        self.picked
            .borrow()
            .iter()
            .filter_map(|at| self.all.get(*at).cloned())
            .collect()
    }

    /// All tables, for the person to tick some of them.
    fn table(self: &Rc<Self>) -> Block {
        let (me, picked) = (Rc::clone(self), self.picked.borrow());
        let choice = |at: &usize| self.all.get(*at).map(|one| &one.choice);
        let mut table = ui::table((0..self.all.len()).collect::<Vec<usize>>());
        table = table.column(say!("Table"), |at| choice(at).map(|choice| &choice.name));
        if self.files.len() > 1 {
            table = table.column(say!("File"), |at| {
                choice(at)
                    .and_then(|choice| self.files.get(choice.file))
                    .map(|file| &file.item)
            });
        }
        let counts = |at: &usize| choice(at).and_then(|choice| choice.count.get().copied());
        let change = does!([me] | picked: Vec<usize> | {
            let mut picked = picked;
            picked.sort_unstable();
            me.picked.replace(picked);
            Ok(())
        });
        let table = table.column_of("number", say!("Rows"), counts).pick(Pick::Many);
        table.picked(|at| picked.contains(at)).on_change(change).into()
    }

    async fn run(&self) -> Done {
        let (picked, files, format) = (self.ticked(), self.files.clone(), self.format.get());
        let (count, outcome) = (picked.len(), Arc::<Growing<Outcome>>::default());
        let tells = Arc::clone(&outcome);
        let work = move |home: &Home| {
            let converting = Converting {
                home,
                asked: files.iter().map(|file| file.asked(home)).collect(),
                files: &files,
                format,
                outcome: &tells,
                all: picked.iter().map(|one| one.choice.count.get().copied()).sum(),
                done: Cell::new(0),
            };
            converting.all(&picked)
        };
        let end = apart(&self.says_converting(&outcome), work).await;
        let (made, is_whole) = {
            let outcome = outcome.held();
            (outcome.made, outcome.failures.is_empty())
        };
        self.outcome.replace(Some((count, outcome)));
        end?;
        if is_whole {
            self.stay.notify(&say!("{n} files are made", n = made));
            self.stay.close();
        }
        Ok(())
    }

    /// Says how many rows are written, of all that there are if somebody knows that.
    fn says_converting(&self, outcome: &Arc<Growing<Outcome>>) -> Says {
        let (stay, outcome) = (self.stay.clone(), Arc::clone(outcome));
        Rc::new(move |done, of| {
            let (stay, name) = (stay.clone(), outcome.held().name.clone());
            Box::pin(async move {
                if of > 0.0 {
                    return stay.progress(Some((done, of)), Some(&name)).await;
                }
                stay.progress(None, Some(&say!("{name}: {n} rows", name = name, n = done)))
                    .await
            })
        })
    }
}

/// Says where the new files go.
fn place_of(picked: &[Arc<Convertible>]) -> String {
    if by_file(picked).any(|of_file| of_file.len() > 1) {
        return say!("The tables of a file go into a new folder beside it, each as a file of its own.");
    }
    say!("The {n} new files go beside the old ones.", n = picked.len())
}

/// The tables by their files.
fn by_file(picked: &[Arc<Convertible>]) -> impl Iterator<Item = &[Arc<Convertible>]> {
    picked.chunk_by(|one, other| one.choice.file == other.choice.file)
}

fn outcome_of(count: usize, outcome: &Outcome) -> Block {
    let Outcome { made, failures, .. } = outcome;
    let wrong = || in_a_table(say!("Table"), say!("What is wrong"), failures.clone());
    vec![
        ui::note_in(say!("{made} of {n} files are made", made = *made, n = count), "warn"),
        (!failures.is_empty()).then(wrong).into(),
    ]
    .into()
}

/// Converts tables on another thread.
struct Converting<'a> {
    home: &'a Home,
    files: &'a [Opened],
    asked: Vec<Rc<Asked>>,
    format: Format,
    outcome: &'a Arc<Growing<Outcome>>,
    /// How many rows all tables have, if that is known.
    all: Option<u64>,
    /// How many rows are written so far.
    done: Cell<u64>,
}

impl Converting<'_> {
    /// Converts the tables one after another. One that can't be read doesn't stop the others.
    fn all(&self, picked: &[Arc<Convertible>]) -> Done {
        for of_file in by_file(picked) {
            let file = of_file.first().and_then(|one| self.files.get(one.choice.file));
            let item = &file.ok_or_else(|| Fault::broken("There is no such file"))?.item;
            let folder = if of_file.len() > 1 {
                let place = item.beside(item.stem())?;
                Some(self.home.does(move || async move { place.make_folder().await })?)
            } else {
                None
            };
            for one in of_file {
                let (name, ending) = (&one.choice.name, self.format.ending());
                let place = match &folder {
                    Some(folder) => folder.inside(&format!("{}.{ending}", file_name(name))),
                    None if one.is_alone => item.beside(&format!("{}.{ending}", item.stem()))?,
                    None => item.beside(&format!("{} {}.{ending}", item.stem(), file_name(name)))?,
                };
                let end = self.one(&one.choice, &place);
                let reason = end.map_or_else(|fault| reason_of(fault).map(Some), |()| Ok(None))?;
                let mut outcome = self.outcome.held();
                match reason {
                    Some(reason) => outcome.failures.push((name.clone(), reason)),
                    None => outcome.made += 1,
                }
            }
        }
        Ok(())
    }

    fn one(&self, choice: &Choice, place: &Place) -> Done {
        self.outcome.held().name.clone_from(&choice.name);
        let ready = open_in(&self.asked, choice, &watch_from(self.home))?;
        let columns: Vec<usize> = (0..ready.columns.len()).collect();
        let mut rows = ready.rows(&columns)?;
        let (home, all, before) = (self.home.clone(), self.all.filter(|all| *all > 0), self.done.get());
        let done = Rc::new(Cell::new(before));
        let counts = Rc::clone(&done);
        let counted = move || {
            let piece = rows.next()?;
            if let Some(piece) = &piece {
                done.set(done.get() + piece.len() as u64);
                match all {
                    Some(all) => home.says(nearest_f64(done.get()), nearest_f64(all))?,
                    None => home.says(nearest_f64(done.get() - before), 0.0)?,
                }
            }
            Ok(piece)
        };
        let end = write_rows(self.home, place, self.format, &ready.columns, Box::new(counted));
        self.done.set(counts.get());
        end.map(drop)
    }
}
