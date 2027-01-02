//! The files on both ends of a command: the PDFs that the person chose, and the new ones.

use super::says_nothing;
use crate::pdf::draft::Draft;
use crate::pdf::fields::signed_fields;
use crate::pdf::file::{Pdf, open_pdf};
use crate::pdf::write::write;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place, Writes};
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::page::{Block, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_plugin::threads::{apart, here};
use std::sync::Arc;

/// The PDFs that could be opened.
pub struct Opened {
    /// They, in their order.
    pub pdfs: Vec<Arc<Pdf>>,
    /// Whether somebody signed one of them.
    pub is_signed: bool,
    /// What the person should know: which files can't be read, and what a new file won't have. Beside each stands how much
    /// that matters.
    notes: Vec<(String, Option<&'static str>)>,
}

impl Opened {
    /// What the person should know.
    #[must_use]
    pub fn notes(&self) -> Block {
        let notes = self.notes.iter().map(|(note, tone)| match tone {
            Some(tone) => ui::note_in(note.clone(), tone),
            None => ui::note(note.clone()),
        });
        Block::from(notes.collect::<Vec<Block>>())
    }
}

/// Opens the PDFs among those that were chosen. When none of them can be read, it fails with what is wrong with the first.
pub async fn open_all(stay: &Stay) -> Done<Opened> {
    let (mut pdfs, mut signed, mut faults) = (Vec::new(), Vec::new(), Vec::new());
    let (count, says) = (nearest_f64(stay.items.len()), says_nothing());
    for (done, item) in stay.items.iter().enumerate() {
        stay.progress(Some((nearest_f64(done), count)), Some(&item.name))
            .await?;
        let own = item.clone();
        let opened = apart(&says, move |_| {
            Ok(match open_pdf(&own)? {
                Ok(pdf) => {
                    let is_signed = !signed_fields(&pdf)?.is_empty();
                    Ok((pdf, is_signed))
                }
                Err(why) => Err(why),
            })
        });
        match opened.await? {
            Ok((pdf, is_signed)) => {
                if is_signed {
                    signed.push(Arc::clone(&pdf));
                }
                pdfs.push(pdf);
            }
            Err(why) => faults.push(why),
        }
    }
    match faults.first() {
        Some(why) if pdfs.is_empty() => Err(Fault::said(why.clone())),
        _ => Ok(with_notes(pdfs, &signed, faults)),
    }
}

fn with_notes(pdfs: Vec<Arc<Pdf>>, signed: &[Arc<Pdf>], faults: Vec<String>) -> Opened {
    let mut notes: Vec<(String, Option<&'static str>)> = faults.into_iter().map(|why| (why, Some("bad"))).collect();
    for pdf in pdfs.iter().filter(|pdf| pdf.is_broken()) {
        let note = say!(
            "“{name}” is broken. A new file has only what is left of it",
            name = &pdf.item.name
        );
        notes.push((note, Some("warn")));
    }
    for pdf in signed {
        let note = say!(
            "“{name}” is signed. A new file can't have the signature",
            name = &pdf.item.name
        );
        notes.push((note, Some("warn")));
    }
    for pdf in pdfs.iter().filter(|pdf| pdf.is_locked()) {
        let note = say!(
            "“{name}” is locked against changes. A new file isn't locked",
            name = &pdf.item.name
        );
        notes.push((note, None));
    }
    Opened {
        pdfs,
        is_signed: !signed.is_empty(),
        notes,
    }
}

/// Writes `draft`, which is made of the files `from`, to a new place or `over` a file. Another thread does it, and the person can
/// stop it: what is written until then is thrown away.
pub fn write_draft(draft: &Draft, place: &Place, over: bool, from: &[Item]) -> Done<Item> {
    let home = here()?;
    let writes = Writes {
        over,
        ..Writes::default()
    };
    let mut writing = home.write(place, writes);
    write(draft, &mut |part| {
        home.says(0.0, 1.0)?;
        writing.add(part)
    })?;
    // The page may have been open for long, and what was read until now was as the files were then.
    for item in from {
        let now = home.item_at(&item.path)?;
        let is_same = now.is_some_and(|now| {
            let (now, then) = ([now.size, now.modified], [item.size, item.modified]);
            now.map(f64::to_bits) == then.map(f64::to_bits)
        });
        if !is_same {
            return Err(Fault::said(say!(
                "“{name}” has changed meanwhile. Open it here once more",
                name = &item.name
            )));
        }
    }
    writing.finish()
}

/// What the name of a file can't have.
fn is_forbidden(sign: char) -> bool {
    sign < ' ' || "\\/:*?\"<>|".contains(sign)
}

/// The name for a new PDF: what the person `typed`, or else the one that was `suggested`.
pub fn name_for(typed: &str, suggested: &str) -> Done<String> {
    let typed = trimmed(typed);
    let name = if typed.is_empty() { suggested } else { typed };
    if let Some(sign) = name.chars().find(|sign| is_forbidden(*sign)) {
        return Err(Fault::said(say!(
            "The name of a file can't have a {sign} in it",
            sign = sign.to_string()
        )));
    }
    let is_pdf = name.len() >= 4
        && name
            .get(name.len() - 4..)
            .is_some_and(|ending| ending.eq_ignore_ascii_case(".pdf"));
    Ok(if is_pdf { name.to_owned() } else { format!("{name}.pdf") })
}

/// A name for a PDF that is made of all `items`.
#[must_use]
pub fn name_of_all(items: &[&Item]) -> String {
    match items {
        [] => String::new(),
        [one] => one.stem().to_owned(),
        [first, second] => plain_name(&say!(
            "{first} and {second}",
            first = first.stem(),
            second = second.stem()
        )),
        [first, more @ ..] => plain_name(&say!("{first} and {n} more", first = first.stem(), n = more.len())),
    }
}

/// `text` without what the name of a file can't have.
#[must_use]
pub fn plain_name(text: &str) -> String {
    // A sentence that is read from the right has invisible signs in it, and around the names.
    let is_mark =
        |sign: &char| matches!(sign, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let (mut plain, mut is_after_space) = (String::with_capacity(text.len()), false);
    for sign in text.chars().filter(|sign| !is_mark(sign)) {
        let is_space = is_forbidden(sign) || is_space(sign);
        if !is_space {
            plain.push(sign);
        } else if !is_after_space {
            plain.push(' ');
        }
        is_after_space = is_space;
    }
    let plain = plain.strip_prefix(' ').unwrap_or(&plain);
    plain.trim_end_matches([' ', '.']).to_owned()
}
