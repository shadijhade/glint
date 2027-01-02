//! "Title and author…": what PDFs say of themselves, to be changed or taken out.

use super::files::{Opened, open_all, write_draft};
use super::{says, says_nothing};
use crate::pdf::about::{About, WORDS, Words, about_of, change_about, drop_about};
use crate::pdf::document::{all_of, document_of};
use crate::pdf::file::Pdf;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::Place;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Field, Leaf, View, ui};
use glint_plugin::run;
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Says, apart};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// A file with what it says of itself.
type Known = (Arc<Pdf>, Rc<About>);

#[derive(Default)]
struct Held {
    /// What the person has typed, in the order in which they did.
    typed: Vec<(Words, String)>,
    takes_out: bool,
    /// The files that aren't written yet, by their numbers.
    left: Vec<usize>,
}

struct Said {
    stay: Stay,
    opened: Opened,
    known: Vec<Known>,
    held: RefCell<Held>,
}

/// Opens the chosen PDFs, and shows what they say of themselves.
pub async fn about(stay: Stay) -> Done<Option<View>> {
    let opened = open_all(&stay).await?;
    let pdfs = opened.pdfs.clone();
    let says = says_nothing();
    let all = apart(&says, move |_| {
        pdfs.iter().map(|pdf| about_of(pdf)).collect::<Done<Vec<About>>>()
    });
    let known = opened.pdfs.iter().cloned().zip(all.await?.into_iter().map(Rc::new));
    let this = Rc::new(Said {
        stay,
        known: known.collect(),
        held: RefCell::new(Held {
            left: (0..opened.pdfs.len()).collect(),
            ..Held::default()
        }),
        opened,
    });
    Ok(ui::view(move || this.page()))
}

impl Said {
    /// Whether a file would say something else than it does already, in one of the two places where that stands.
    fn is_new(&self, number: usize, held: &Held) -> bool {
        let Some((_, said)) = self.known.get(number) else {
            return false;
        };
        let mut typed = held.typed.iter();
        held.takes_out || typed.any(|(what, text)| said.is_mixed || text != said.word(*what))
    }

    /// Whether a file loses something when it is written anew. That should only happen in a copy.
    fn loses_something(&self) -> bool {
        let pdfs = &self.opened.pdfs;
        self.opened.is_signed || pdfs.iter().any(|pdf| pdf.is_locked() || pdf.is_broken())
    }

    async fn save(&self, is_copy: bool) -> Done {
        let (wanted, typed, takes_out) = {
            let held = self.held.borrow();
            let is_new = |number: &usize| self.is_new(*number, &held);
            // Beside copies of the others, there is also one of a file that says all of this already.
            let are_all = is_copy && (0..self.known.len()).any(|number| is_new(&number));
            let wanted: Vec<usize> = held
                .left
                .iter()
                .copied()
                .filter(|number| are_all || is_new(number))
                .collect();
            (wanted, held.typed.clone(), held.takes_out)
        };
        let count = nearest_f64(wanted.len());
        for (done, number) in wanted.iter().enumerate() {
            let Some((pdf, _)) = self.known.get(*number) else {
                continue;
            };
            let item = &pdf.item;
            let place = if is_copy {
                item.beside(&item.name)?
            } else {
                Place {
                    name: item.name.clone(),
                    path: item.path.clone(),
                }
            };
            let (own, typed, now) = (Arc::clone(pdf), typed.clone(), run::date());
            let (named, done) = (says(&self.stay, &item.name), nearest_f64(done));
            let far: Says = Rc::new(move |_, _| named(done, count));
            let write = move |_: &_| {
                let mut draft = document_of(&all_of(&own))?;
                if takes_out {
                    drop_about(&mut draft)?;
                } else {
                    change_about(&mut draft, &typed, now)?;
                }
                write_draft(&draft, &place, !is_copy, std::slice::from_ref(&own.item))
            };
            apart(&far, write).await?;
            // If the next one fails and the person tries again, this one is done.
            self.held.borrow_mut().left.retain(|other| other != number);
        }
        if !wanted.is_empty() {
            self.stay.notify(&if is_copy {
                say!("{n} copies are written", n = wanted.len())
            } else {
                say!("{n} files are changed", n = wanted.len())
            });
        }
        Ok(())
    }

    fn field(self: &Rc<Self>, what: Words, label: String, held: &Held) -> Field {
        let this = self;
        let only = self.only();
        let typed = held
            .typed
            .iter()
            .find(|(own, _)| *own == what)
            .map(|(_, text)| text.as_str());
        let own = only.map_or("", |(_, said)| said.word(what));
        let mut field = ui::input(label, typed.unwrap_or(own)).more("off", held.takes_out);
        if only.is_none() {
            field = field.more("placeholder", say!("Stays as it is"));
        }
        field.on_text(does!([this] | text: String | {
            let (text, is_one) = (trimmed(&text).to_owned(), this.only().is_some());
            let typed = &mut this.held.borrow_mut().typed;
            let before = typed.iter().position(|(own, _)| *own == what);
            match before {
                _ if !is_one && text.is_empty() => typed.retain(|(own, _)| *own != what),
                Some(before) => typed[before].1 = text,
                None => typed.push((what, text)),
            }
            Ok(())
        }))
    }

    /// The file, when there is only one.
    fn only(&self) -> Option<&Known> {
        if let [one] = &*self.known { Some(one) } else { None }
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, held, only) = (self, self.held.borrow(), self.only());
        let [title, author, subject, keywords] = WORDS;
        let hint = say!("Separate several with a semicolon");
        let takes = ui::switch(say!("Take all of this out"), held.takes_out)
            .more(
                "hint",
                say!("Also which program made it and when, and what its pictures say of themselves"),
            )
            .on_switch(does!([this] | to: bool | {
                this.held.borrow_mut().takes_out = to;
                Ok(())
            }));
        let is_new = |number: usize| self.is_new(number, &held);
        let (loses, is_any) = (self.loses_something(), (0..self.known.len()).any(is_new));
        let is_left = held.left.iter().any(|number| is_new(*number));
        let change = if only.is_some() {
            say!("Change the file")
        } else {
            say!("Change the files")
        };
        let copies = ui::button(say!("Save a copy"), does!([this] || { this.save(true).await }));
        let changes = ui::button(change, does!([this] || { this.save(false).await }));
        let (copies, changes) = if loses {
            (copies.main(), changes)
        } else {
            (copies, changes.main())
        };
        ui::page(
            say!("Title and author"),
            vec![
                self.opened.notes(),
                only.is_none().then(|| self.table()).into(),
                self.field(title, say!("Title"), &held).into(),
                self.field(author, say!("Author"), &held).more("hint", hint).into(),
                self.field(subject, say!("Subject"), &held).into(),
                self.field(keywords, say!("Keywords"), &held).into(),
                only.map(facts_of).into(),
                takes.into(),
                copies.more("closes", true).off(!is_any).into(),
                changes.more("closes", true).off(loses || !is_left).into(),
            ],
        )
    }

    fn table(&self) -> Block {
        ui::table(self.known.clone())
            .column(say!("File"), |(pdf, _): &Known| Cell::from(&pdf.item))
            .column(say!("Title"), |(_, said)| said.word(Words::Title).to_owned())
            .column(say!("Author"), |(_, said)| said.word(Words::Author).to_owned())
            .column_of("date", say!("Created"), |(_, said)| said.created.map(Cell::date))
            .into()
    }
}

fn facts_of((pdf, said): &Known) -> Block {
    let text = |text: &str| (!text.is_empty()).then(|| Cell::from(text));
    let facts = [
        (say!("Written with"), text(&said.program)),
        (say!("PDF made by"), text(&said.maker)),
        (say!("Created"), said.created.map(Cell::date)),
        (say!("Changed"), said.changed.map(Cell::date)),
        (say!("Pages"), Some(Cell::from(pdf.pages().len()))),
    ];
    let known = facts.into_iter().filter_map(|(name, value)| Some((name, value?)));
    ui::facts(known.collect())
}
