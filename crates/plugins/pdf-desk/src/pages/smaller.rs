//! "Make smaller…": shows what takes the room, makes smaller PDFs as the person wishes, and says how much that saves.

use super::files::{Opened, open_all, plain_name, write_draft};
use super::shrink::{Change, shrink};
use super::{says, says_only};
use crate::pdf::document::{all_of, document_of};
use crate::pdf::draft::Draft;
use crate::pdf::file::Pdf;
use crate::pdf::room::{Room, room_in};
use crate::pdf::write::written_size;
use crate::picture::encoded;
use crate::picture::smaller::{Wishes, plain_in};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Says, apart, here};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// How many pixels the pictures have left for each inch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Density {
    Pixels(u32),
    /// All that they have.
    All,
    /// They stay as they are.
    Untouched,
}

impl std::fmt::Display for Density {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pixels(pixels) => write!(out, "{pixels}"),
            Self::All => out.write_str("0"),
            Self::Untouched => out.write_str("-1"),
        }
    }
}

/// A smaller PDF that isn't written yet.
#[derive(Clone)]
struct Smaller {
    pdf: Arc<Pdf>,
    draft: Arc<Draft>,
    size: f64,
    /// How a picture of it was, and how it is now.
    look: Option<(Picture, Picture)>,
}

/// The part of its bytes that a file may have left at most. For a few of them less, nobody wants another file.
const WORTH_WRITING: f64 = 0.99;

/// How large the pictures are that show the difference, in pixels, and how good they are.
const LOOK: f64 = 1600.0;
const LOOK_QUALITY: f64 = 95.0;

struct Held {
    density: Density,
    quality: f64,
    made: Option<Vec<Smaller>>,
}

struct Shrinks {
    stay: Stay,
    opened: Opened,
    /// What takes the room in all files together.
    room: Vec<(String, f64)>,
    held: RefCell<Held>,
}

/// Opens the chosen PDFs, and shows what takes the room in them.
pub async fn smaller(stay: Stay) -> Done<Option<View>> {
    let opened = open_all(&stay).await?;
    let room = room_in_all(&opened.pdfs, &stay).await?;
    let this = Rc::new(Shrinks {
        stay,
        opened,
        room,
        held: RefCell::new(Held {
            density: Density::Pixels(150),
            quality: 75.0,
            made: None,
        }),
    });
    Ok(ui::view(move || this.page()))
}

impl Shrinks {
    async fn make(&self) -> Done {
        let (density, quality) = {
            let held = self.held.borrow();
            (held.density, held.quality)
        };
        let density = match density {
            Density::Pixels(pixels) => Some(f64::from(pixels)),
            Density::All => Some(f64::INFINITY),
            Density::Untouched => None,
        };
        let wishes = density.map(|density| Wishes { density, quality });
        let mut all = Vec::new();
        for pdf in &self.opened.pdfs {
            let (own, says) = (Arc::clone(pdf), says(&self.stay, &pdf.item.name));
            all.push(apart(&says, move |_| smaller_of(own, wishes)).await?);
        }
        self.held.borrow_mut().made = Some(all);
        Ok(())
    }

    async fn save(&self, worth_it: Vec<Smaller>) -> Done {
        let (mut last, count) = (String::new(), worth_it.len());
        for Smaller { pdf, draft, .. } in worth_it {
            let name = plain_name(&say!("{name} (smaller)", name = pdf.item.stem()));
            let name = format!("{name}.pdf");
            let says = says_only(&self.stay, say!("Writing “{name}”", name = &name));
            let place = pdf.item.beside(&name)?;
            let write = move |_: &_| write_draft(&draft, &place, false, std::slice::from_ref(&pdf.item));
            last = apart(&says, write).await?.name;
        }
        self.stay.notify(&if count == 1 {
            say!("“{name}” is written", name = last)
        } else {
            say!("{n} files are written", n = count)
        });
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let held = self.held.borrow();
        held.made
            .as_ref()
            .map_or_else(|| self.settings(&held), |all| self.results(all))
    }

    fn settings(self: &Rc<Self>, held: &Held) -> Leaf {
        let this = self;
        let densities = [
            (Density::Pixels(300), say!("300 dpi, to print")),
            (Density::Pixels(150), say!("150 dpi, for the screen")),
            (Density::Pixels(96), say!("96 dpi, as small as can be")),
            (Density::All, say!("With all pixels they have")),
            (Density::Untouched, say!("Leave them as they are")),
        ];
        let density = ui::choices(say!("Pictures"), &held.density, densities).on_change(does!([this] | to: Density | {
            this.held.borrow_mut().density = to;
            Ok(())
        }));
        let quality = ui::slider(say!("Quality of the pictures"), held.quality)
            .min(30.0)
            .max(95.0)
            .step(5.0)
            .more("unit", "%")
            .more("off", held.density == Density::Untouched)
            .on_number(does!([this] | to: f64 | {
                this.held.borrow_mut().quality = to;
                Ok(())
            }));
        let room = self.room.iter().map(|(name, size)| (name.clone(), Cell::size(*size)));
        ui::page(
            say!("Make smaller"),
            vec![
                self.opened.notes(),
                ui::bars(room.collect(), None),
                density.into(),
                quality.into(),
                ui::button(say!("Show how small"), does!([this] || { this.make().await }))
                    .main()
                    .into(),
            ],
        )
    }

    fn results(self: &Rc<Self>, all: &[Smaller]) -> Leaf {
        let this = self;
        let worth_it = all.iter().filter(|one| one.size < one.pdf.item.size * WORTH_WRITING);
        let worth_it: Vec<Smaller> = worth_it.cloned().collect();
        let sizes = match all {
            [one] => ui::bars(
                vec![
                    (say!("Before"), Cell::size(one.pdf.item.size)),
                    (say!("After"), Cell::size(one.size)),
                ],
                None,
            ),
            all => table_of(all),
        };
        let look = worth_it.iter().find_map(|one| one.look.clone());
        let look = look.map(|(before, after)| {
            Block::from(vec![
                ui::text(say!("How the largest picture was, and how it will be:")),
                ui::compare(before, after, ""),
            ])
        });
        let back = does!(
            [this] || {
                this.held.borrow_mut().made = None;
                Ok(())
            }
        );
        let is_off = worth_it.is_empty();
        let note = (all.len() > worth_it.len())
            .then(|| ui::note(say!("A file that gets hardly any smaller this way isn't written")));
        ui::page(
            say!("Make smaller"),
            vec![
                sizes,
                note.into(),
                look.into(),
                ui::button(say!("Back"), back).icon("arrow-left").keys("Escape").into(),
                ui::button(say!("Save"), does!([this, worth_it] || { this.save(worth_it).await }))
                    .main()
                    .more("closes", true)
                    .icon("save")
                    .off(is_off)
                    .into(),
            ],
        )
    }
}

/// What takes the room in all files together, each with its name.
async fn room_in_all(pdfs: &[Arc<Pdf>], stay: &Stay) -> Done<Vec<(String, f64)>> {
    let (mut sum, count) = (Room::default(), nearest_f64(pdfs.len()));
    for (done, pdf) in pdfs.iter().enumerate() {
        let (named, done) = (says(stay, &pdf.item.name), nearest_f64(done));
        named(done, count).await?;
        let own = Arc::clone(pdf);
        let far: Says = Rc::new(move |_, _| named(done, count));
        let room = apart(&far, move |_| room_in(&document_of(&all_of(&own))?)).await?;
        sum.pictures += room.pictures;
        sum.fonts += room.fonts;
        sum.content += room.content;
    }
    let [pictures, fonts, content] = [sum.pictures, sum.fonts, sum.content].map(nearest_f64);
    let all: f64 = pdfs.iter().map(|pdf| pdf.item.size).sum();
    Ok(vec![
        (say!("Pictures"), pictures),
        (say!("Fonts"), fonts),
        (say!("Text and drawings"), content),
        (say!("Everything else"), (all - pictures - fonts - content).max(0.0)),
    ])
}

fn smaller_of(pdf: Arc<Pdf>, wishes: Option<Wishes>) -> Done<Smaller> {
    let (home, placed) = (here()?, all_of(&pdf));
    let draft = document_of(&placed)?;
    let pages: Vec<_> = placed.iter().map(|one| one.page.reference.clone()).collect();
    let change = shrink(&draft, &pages, wishes, &|done, of| home.says(done, of))?;
    Ok(Smaller {
        size: nearest_f64(written_size(&draft)?),
        look: change.map_or(Ok(None), |change| look_of(&change))?,
        draft: Arc::new(draft),
        pdf,
    })
}

/// A small copy of a picture before and after. The picture itself can have more pixels than should be kept for this.
fn look_of(change: &Change) -> Done<Option<(Picture, Picture)>> {
    let Some(plain) = plain_in(&change.before)? else {
        return Ok(None);
    };
    let small = encoded(&plain.picture.fit(LOOK, LOOK), "jpeg", LOOK_QUALITY)?;
    let after = Picture::of_bytes(change.after.bytes()?).fit(LOOK, LOOK);
    Ok(Some((Picture::of_bytes(small), after)))
}

fn table_of(all: &[Smaller]) -> Block {
    ui::table(all.to_vec())
        .column(say!("File"), |one: &Smaller| Cell::from(&one.pdf.item))
        .column(say!("Before"), |one| Cell::size(one.pdf.item.size))
        .column(say!("After"), |one| Cell::size(one.size))
        .into()
}
