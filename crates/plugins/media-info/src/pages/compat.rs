//! Where each file plays, and why not.

use super::gather::{Entry, Looks, gather};
use super::one::One;
use crate::compat::{Status, Target, Verdict};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{self, RefCell};
use std::rc::Rc;

/// A file that was opened from a list, and what the person has chosen there.
pub type Opened = Option<(Entry, Rc<One>)>;

/// The files, and what the person has chosen.
struct Check {
    stay: Stay,
    entries: Vec<Entry>,
    /// Only this one, if it isn't all.
    target: cell::Cell<Option<Target>>,
    opened: RefCell<Opened>,
}

/// A file and one target.
#[derive(Clone)]
pub struct Judged {
    /// The file.
    pub entry: Entry,
    target: Target,
    verdict: Verdict,
}

/// Each file with each target.
#[must_use]
pub fn judged(entries: &[Entry], targets: &[Target]) -> Vec<Judged> {
    let each = entries.iter().flat_map(|entry| {
        targets.iter().map(|target| Judged {
            entry: entry.clone(),
            target: *target,
            verdict: target.judge(&entry.report),
        })
    });
    each.collect()
}

/// The table of what each file is good for.
#[must_use]
pub fn table<F>(id: &str, rows: Vec<Judged>, opens: impl Fn(Judged) -> F + 'static) -> Block
where
    F: Future<Output = Done> + 'static,
{
    ui::table(rows)
        .id(id)
        .column(say!("File"), |row: &Judged| Cell::from(&row.entry.item))
        .column(say!("Target"), |row| row.target.label())
        .column(say!("Status"), |row| row.verdict.status.chip())
        .column(say!("Details"), |row| row.verdict.reasons.join("; "))
        .on_open(opens)
        .into()
}

/// The page of a file that was opened from a list, with a button that goes back there.
#[must_use]
pub fn opened_page(stay: &Stay, entry: &Entry, one: &Rc<One>, back: impl Fn() + Clone + 'static) -> Vec<Block> {
    let goes = move || {
        back();
        async { Ok(()) }
    };
    let back = ui::button(say!("Back"), goes).icon("arrow-left").keys("Escape");
    one.with_back(stay, &entry.item, &entry.report, Some(back))
}

/// Shows where the files play that the command is for.
pub async fn show(stay: Stay) -> Done<Option<View>> {
    let looks = Looks {
        for_cover: Some(false),
        for_sidecars: Some(false),
    };
    let entries = gather(&stay, looks).await?.entries;
    let check = Rc::new(Check {
        stay,
        entries,
        target: cell::Cell::new(None),
        opened: RefCell::new(None),
    });
    Ok(ui::view(move || check.page()))
}

impl Check {
    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        if let Some((entry, one)) = &*self.opened.borrow() {
            let back = {
                let this = Rc::clone(self);
                move || *this.opened.borrow_mut() = None
            };
            return ui::page(&entry.item.name, opened_page(&self.stay, entry, one, back));
        }
        let target = self.target.get();
        let rows = judged(
            &self.entries,
            target.as_ref().map_or(Target::ALL.as_slice(), std::slice::from_ref),
        );
        let count = |status: Status| rows.iter().filter(|row| row.verdict.status == status).count();
        let counted = |status: Status, tone: &str| match count(status) {
            0 => Cell::from(0),
            count => Cell::chip(count.to_string()).tone(tone),
        };
        let facts = vec![
            (say!("Ready"), Cell::chip(count(Status::Pass).to_string()).tone("good")),
            (say!("Caution"), counted(Status::Warn, "warn")),
            (say!("Incompatible"), counted(Status::Fail, "bad")),
        ];
        let mut of = vec![("all".to_owned(), say!("All targets"))];
        of.extend(
            Target::ALL
                .iter()
                .map(|target| (target.id().to_owned(), target.label())),
        );
        let chooses = does!([this] | id: String | {
            this.target.set(Target::ALL.into_iter().find(|target| target.id() == id));
            Ok(())
        });
        let opens = does!([this] | row: Judged | {
            *this.opened.borrow_mut() = Some((row.entry, Rc::default()));
            Ok(())
        });
        ui::page(
            say!("Playback compatibility"),
            vec![
                ui::choice(say!("Target"), target.map_or("all", Target::id), of)
                    .id("compat-target")
                    .on_text(chooses)
                    .into(),
                ui::facts(facts),
                table("compat-table", rows, opens),
                ui::close(say!("Close")).into(),
            ],
        )
    }
}
