//! "Split…": makes several files of one, by numbers of pages, by its bookmarks, or by ranges that the person types.

use super::files::{Opened, open_all, plain_name, write_draft};
use super::parts::{
    Mark, Part, depth_of, levels_needed, marks_of, parts_by_bookmarks, parts_by_ranges, ranges_of_each,
};
use super::ranges::{ranges_in, ranges_of};
use super::{says, says_nothing};
use crate::pdf::document::document_of;
use crate::pdf::file::Pdf;
use crate::pdf::outline::bookmarks_of;
use crate::pdf::pages::Placed;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Says, apart};
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

/// What a file is split by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Each,
    Count,
    Bookmarks,
    Ranges,
}

impl fmt::Display for Way {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Each => "each",
            Self::Count => "count",
            Self::Bookmarks => "bookmarks",
            Self::Ranges => "ranges",
        })
    }
}

struct Split {
    stay: Stay,
    opened: Opened,
    /// The bookmarks of each file.
    marks: Vec<Vec<Mark>>,
    /// How many levels of them there are.
    deepest: usize,
    way: Cell<Way>,
    /// How many pages go into each file, and how many levels of bookmarks count.
    count: Cell<usize>,
    levels: Cell<usize>,
    typed: RefCell<String>,
}

/// Opens the chosen PDFs, and shows into what they can be split.
pub async fn split(stay: Stay) -> Done<Option<View>> {
    let opened = open_all(&stay).await?;
    let pdfs = opened.pdfs.clone();
    let says = says_nothing();
    let marks = apart(&says, move |_| {
        pdfs.iter()
            .map(|pdf| Ok(marks_of(pdf, &bookmarks_of(pdf)?)))
            .collect::<Done<Vec<_>>>()
    });
    let marks = marks.await?;
    let most = |each: fn(&[Mark]) -> usize| marks.iter().map(|marks| each(marks)).max().unwrap_or(0);
    let this = Rc::new(Split {
        stay,
        opened,
        deepest: most(depth_of),
        way: Cell::new(Way::Each),
        count: Cell::new(10),
        levels: Cell::new(most(levels_needed)),
        typed: RefCell::default(),
        marks,
    });
    Ok(ui::view(move || this.page()))
}

impl Split {
    /// The files that come of `pdf`, and what is wrong with the ranges for it.
    fn parts_of(&self, pdf: &Arc<Pdf>, marks: &[Mark]) -> (Vec<Part>, Option<String>) {
        let parts = match self.way.get() {
            Way::Each => parts_by_ranges(pdf, &ranges_of_each(pdf, 1)),
            Way::Count => parts_by_ranges(pdf, &ranges_of_each(pdf, self.count.get())),
            Way::Bookmarks => parts_by_bookmarks(pdf, marks, self.levels.get()),
            Way::Ranges => {
                let (ranges, problem) = ranges_in(&self.typed.borrow(), pdf.pages().len());
                return (parts_by_ranges(pdf, &ranges), problem);
            }
        };
        (parts, None)
    }

    async fn make(&self, parts: Vec<Part>) -> Done {
        let (mut done, count) = (0, nearest_f64(parts.len()));
        for own in parts.chunk_by(|one, other| Arc::ptr_eq(&one.pdf, &other.pdf)) {
            let Some(first) = own.first() else { continue };
            let item = &first.pdf.item;
            let name = plain_name(&say!("{name} (split)", name = item.stem()));
            let folder = item.beside(&name)?.make_folder().await?;
            for part in own {
                let (own, place, before) = (part.clone(), folder.inside(&part.name), nearest_f64(done));
                let named = says(&self.stay, &part.name);
                let far: Says = Rc::new(move |_, _| named(before, count));
                let write = move |_: &_| {
                    let Part { pdf, pages, .. } = own;
                    let placed = pages.into_iter().map(|page| Placed {
                        pdf: Arc::clone(&pdf),
                        page,
                        turn: 0,
                    });
                    let draft = document_of(&placed.collect::<Vec<Placed>>())?;
                    write_draft(&draft, &place, false, std::slice::from_ref(&pdf.item))
                };
                apart(&far, write).await?;
                done += 1;
            }
        }
        self.stay.notify(&say!("{n} files are written", n = done));
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, way) = (self, self.way.get());
        let pdfs = &self.opened.pdfs;
        let planned = pdfs
            .iter()
            .zip(&self.marks)
            .map(|(pdf, marks)| self.parts_of(pdf, marks));
        let (parts, problems): (Vec<Vec<Part>>, Vec<Option<String>>) = planned.unzip();
        let parts: Vec<Part> = parts.into_iter().flatten().collect();
        let mut seen = HashSet::new();
        let problems: Vec<String> = problems
            .into_iter()
            .flatten()
            .filter(|own| seen.insert(own.clone()))
            .collect();

        let mut ways = vec![
            (Way::Each, say!("Each page by itself")),
            (Way::Count, say!("Every so many pages")),
        ];
        if self.deepest > 0 {
            ways.push((Way::Bookmarks, say!("At the bookmarks")));
        }
        ways.push((Way::Ranges, say!("The pages I type")));
        let how = ui::choices(say!("How"), &way, ways).on_change(does!([this] | way: Way | {
            this.way.set(way);
            Ok(())
        }));
        let count = ui::number(say!("Pages in each file"), Some(nearest_f64(self.count.get())))
            .min(1.0)
            .on_amount(does!([this] | count: Option<f64> | {
                this.count.set(count.filter(|count| *count != 0.0).map_or(1, saturating_usize));
                Ok(())
            }));
        let levels = ui::slider(say!("Levels of bookmarks"), nearest_f64(self.levels.get()))
            .min(1.0)
            .max(nearest_f64(self.deepest))
            .on_number(does!([this] | levels: f64 | {
                this.levels.set(saturating_usize(levels));
                Ok(())
            }));
        let typed = ui::input(say!("Pages"), self.typed.borrow().as_str())
            .more("placeholder", "1-3, 5, 8-")
            .more("hint", say!("Each part between commas is a file of its own"))
            .on_text(does!([this] | typed: String | {
                *this.typed.borrow_mut() = typed;
                Ok(())
            }));
        let notes: Vec<Block> = problems
            .iter()
            .map(|problem| ui::note_in(problem.clone(), "warn"))
            .collect();
        let mut table = ui::table(parts.clone())
            .column(say!("New file"), |part: &Part| part.name.clone())
            .column(say!("Pages"), |part| {
                ranges_of(part.pages.iter().map(|page| page.number))
            });
        if pdfs.len() > 1 {
            table = table.group(|part| part.pdf.item.name.clone());
        }
        let is_off = parts.is_empty() || !problems.is_empty();
        let label = say!("Make {n} files", n = parts.len());
        let make = ui::button(label, does!([this, parts] || { this.make(parts).await }));
        ui::page(
            say!("Split"),
            vec![
                self.opened.notes(),
                how.into(),
                (way == Way::Count).then_some(count).into(),
                (way == Way::Bookmarks && self.deepest > 1).then_some(levels).into(),
                (way == Way::Ranges).then_some(typed).into(),
                notes.into(),
                table.into(),
                make.main().more("closes", true).off(is_off).into(),
            ],
        )
    }
}
