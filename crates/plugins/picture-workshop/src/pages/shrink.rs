//! "Make smaller…": how good and how large each picture can be so that its file stays below a size.

use super::batch::{Outcome, make_each};
use super::names::{About, fault_in, named, names_field};
use super::resize::pixels_of;
use crate::making::Size;
use crate::making::below::{best_below, largest_below};
use crate::making::formats::{JPEG, PNG, can_be_seen_through, can_have_several, is_seen_through};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, say, store};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const KEY: &str = "below";

/// Forms on the web count a kilobyte as a thousand bytes, or as 1,024. What is below the first is below both.
const KILOBYTE: f64 = 1_000.0;

/// No picture gets fewer pixels than this on its longest side. One that has fewer keeps them.
const LEAST_SIDE: f64 = 32.0;

/// How large the picture is in which see-through places are looked for.
const LOOK_SIDE: f64 = 256.0;

/// With which quality a PNG is written. It has none.
const ANY_QUALITY: f64 = 85.0;

/// A picture that is small enough now.
#[derive(Debug, Clone)]
struct Smaller {
    file: Item,
    size: Size,
    quality: Option<f64>,
    /// How many pictures there were in the file. Only the first is in the new one.
    pages: f64,
}

struct State {
    /// The most kilobytes of a file.
    below: f64,
    names: String,
    /// What the pictures became, by their paths.
    results: HashMap<String, Smaller>,
    outcome: Rc<RefCell<Outcome>>,
}

struct Shrink {
    stay: Stay,
    state: RefCell<State>,
}

/// Opens it for the chosen pictures.
pub async fn shrink(stay: Stay) -> Done<Option<View>> {
    let state = State {
        below: store::get(KEY).await?.as_f64().unwrap_or(500.0),
        names: say!("{name} small"),
        results: HashMap::new(),
        outcome: Rc::default(),
    };
    let this = Rc::new(Shrink {
        stay,
        state: RefCell::new(state),
    });
    Ok(ui::view(move || this.page()))
}

impl State {
    fn is_large(&self, item: &Item) -> bool {
        item.size > self.below * KILOBYTE
    }

    /// Whether a picture is still to become smaller.
    fn is_left(&self, item: &Item) -> bool {
        let is_known = self.results.contains_key(&item.path) || self.outcome.borrow().failures.of(item).is_some();
        self.is_large(item) && !is_known
    }

    /// How much smaller all files are together.
    fn saved(&self, items: &[Item]) -> Block {
        if self.results.is_empty() {
            return Block::Nothing;
        }
        let made = items
            .iter()
            .filter_map(|item| Some((item.size, self.results.get(&item.path)?.file.size)));
        let (before, after) = made.fold((0.0, 0.0), |(before, after), (was, is)| (before + was, after + is));
        ui::bars(
            vec![(say!("Before"), Cell::size(before)), (say!("After"), Cell::size(after))],
            None,
        )
    }

    /// What the table says of how a picture became smaller, or why it didn't.
    fn how(&self, item: &Item) -> Option<String> {
        let Some(Smaller {
            size, quality, pages, ..
        }) = self.results.get(&item.path)
        else {
            return if self.is_large(item) {
                self.outcome.borrow().failures.of(item).map(str::to_owned)
            } else {
                Some(say!("Is below that already"))
            };
        };
        let pixels = pixels_of(*size);
        let text = match quality {
            Some(quality) => say!("{pixels}, quality {quality}%", pixels = pixels, quality = *quality),
            None => pixels,
        };
        Some(if *pages < 2.0 || !can_have_several(&item.kind()) {
            text
        } else {
            say!("{how}, only the first of {n} pictures", how = text, n = *pages)
        })
    }
}

impl Shrink {
    fn page(self: &Rc<Self>) -> Leaf {
        let (this, state, items) = (self, self.state.borrow(), &self.stay.items);
        let left = items.iter().filter(|item| state.is_left(item)).count();
        let below = ui::number(say!("Below"), Some(state.below))
            .min(5.0)
            .max(100_000.0)
            .more("unit", say!("KB"))
            .on_amount(does!([this] | below: Option<f64> | {
                let mut state = this.state.borrow_mut();
                state.below = below.unwrap_or(state.below);
                (state.outcome, state.results) = (Rc::default(), HashMap::new());
                Ok(())
            }));
        let names = names_field(
            &state.names,
            does!([this] | names: String | {
                this.state.borrow_mut().names = names;
                Ok(())
            }),
        );
        let after = |item: &Item| state.results.get(&item.path).map(|smaller| smaller.file.size);
        let table = ui::table(items.clone())
            .column(say!("Picture"), |item| Cell::from(item))
            .column_of("size", say!("Before"), |item| item.size)
            .column_of("size", say!("After"), after)
            .column(say!("How"), |item| state.how(item));
        let button = if left == 0 && !state.results.is_empty() {
            ui::close(say!("Close")).main()
        } else {
            let label = say!("Make {n} pictures smaller", n = left);
            let make = ui::button(label, does!([this] || { this.shrink_all().await }));
            make.main().off(left == 0 || fault_in(&state.names).is_some())
        };
        ui::page(
            say!("Make smaller"),
            vec![
                below.into(),
                names.into(),
                state.saved(items),
                table.into(),
                button.into(),
            ],
        )
    }

    async fn shrink_all(&self) -> Done {
        let (items, below, names, outcome) = {
            let state = self.state.borrow();
            let items = self.stay.items.iter().filter(|item| state.is_large(item));
            let items: Vec<Item> = items.cloned().collect();
            (items, state.below, state.names.clone(), Rc::clone(&state.outcome))
        };
        store::set(KEY, &js::num(below)).await?;
        let of = items.len();
        make_each(&self.stay, &items, &outcome, |item, number| {
            let names = &names;
            async move {
                let (bytes, kind, smaller) = shrunk(&item, below * KILOBYTE).await?;
                let about = About {
                    name: item.stem(),
                    number: number + 1,
                    of,
                    size: smaller.size,
                };
                let name = format!("{}.{kind}", named(names, about));
                let file = item.beside(&name)?.write(&bytes, false).await?;
                let smaller = Smaller { file, ..smaller };
                self.state.borrow_mut().results.insert(item.path, smaller);
                match self.stay.renew() {
                    // The file is there, though nobody waits for the next one.
                    Err(Fault::Stopped) => Ok(()),
                    end => end,
                }
            }
        })
        .await
    }
}

/// The picture in an `item` with at most `most` bytes: as a JPEG, or as a PNG when one can see through it somewhere. Its bytes,
/// what their file ends in, and what there is to say of it.
async fn shrunk(item: &Item, most: f64) -> Done<(Vec<u8>, &'static str, Smaller)> {
    let picture = item.picture();
    let (size, pages) = picture.size_with_pages().await?;
    let size = Size::from(size);
    let least = LEAST_SIDE / size.longest();
    let can_be = can_be_seen_through(&item.kind());
    let is_see_through = can_be && is_seen_through(&picture.fit(LOOK_SIDE, LOOK_SIDE).pixels().await?);
    let picture = &picture;
    let found = if is_see_through {
        largest_below(most, least, |part| async move {
            resized(picture, size, part).encode(PNG.written_as, ANY_QUALITY).await
        })
        .await?
    } else {
        best_below(most, least, |part, quality| async move {
            resized(picture, size, part).encode(JPEG.written_as, quality).await
        })
        .await?
    };
    let found = found.ok_or_else(|| Fault::said(say!("It can't be that small")))?;
    let smaller = Smaller {
        file: Item::default(),
        size: size.scaled(found.part),
        quality: found.quality,
        pages,
    };
    Ok((found.bytes, if is_see_through { PNG.kind } else { JPEG.kind }, smaller))
}

fn resized(picture: &Picture, size: Size, part: f64) -> Picture {
    if part.total_cmp(&1.0).is_eq() {
        return picture.clone();
    }
    let Size { width, height } = size.scaled(part);
    picture.resize(width, height)
}
