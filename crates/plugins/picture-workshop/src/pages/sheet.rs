//! "Contact sheet…": many pictures with their names on a sheet, or on as many sheets as it takes.

use super::batch::{Failures, few_at_once, reason_of};
use crate::making::Size;
use crate::making::formats::{JPEG, PNG, can_be_seen_through};
use crate::making::layout::{Area, Layout, Paper, SheetFormat, SheetSettings, lay_out};
use crate::making::lettering::{Line, lettering};
use crate::making::plain::{ink_on, plain};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, now, say, store};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

const KEY: &str = "sheet";

/// The most pictures on a sheet. Glint does 200 steps with one at most: two for each picture, and three besides.
const MOST_ON_ONE: usize = 98;

/// The most columns, and the most rows.
const MOST_BESIDE: usize = 12;

/// How large the sheet on the page is on its longest side, and the most that a picture on it needs.
const LOOK_SIDE: f64 = 1200.0;
const LOOK_AREA: Area = Area {
    x: 0.0,
    y: 0.0,
    size: Size {
        width: 400.0,
        height: 400.0,
    },
};

/// The line around it there, as nobody sees where a white sheet ends on a white page.
const LINE: f64 = 3.0;
const LINE_COLOR: &str = "#b4b4b4";

/// The quality of a sheet, and that of the pictures for it, on which nobody should see that they were written twice.
const QUALITY: f64 = 92.0;
const SMALL_QUALITY: f64 = 95.0;

/// A picture that is no larger than its place on a sheet.
#[derive(Debug, Clone)]
struct Small {
    name: String,
    size: Size,
    bytes: Arc<[u8]>,
}

/// Small pictures, by the paths of what they are of.
type Smalls = RefCell<HashMap<String, Small>>;

struct Sheet {
    stay: Stay,
    settings: RefCell<SheetSettings>,
    /// Small pictures for the look at the first sheet.
    looks: Smalls,
    /// What is wrong with the pictures that can't be read.
    failures: RefCell<Failures>,
}

/// Opens it for the chosen pictures.
pub async fn sheet(stay: Stay) -> Done<Option<View>> {
    let this = Rc::new(Sheet {
        settings: RefCell::new(SheetSettings::read(&store::get(KEY).await?)),
        stay,
        looks: RefCell::default(),
        failures: RefCell::default(),
    });
    let shown = Rc::clone(&this);
    let view: View = Rc::new(move || shown.page());
    this.stay.show(Rc::clone(&view))?;
    this.look().await?;
    Ok(Some(view))
}

/// A sheet of this `size` with the `pictures` on it.
fn drawn(settings: &SheetSettings, size: Size, pictures: &[Small]) -> Done<Picture> {
    let Layout {
        areas,
        letters,
        head_letters,
        name_foot,
        head_foot,
    } = lay_out(settings, size, now::app().is_right_to_left);
    let mut lines = Vec::new();
    if !trimmed(&settings.heading).is_empty() {
        lines.push(Line {
            text: settings.heading.clone(),
            x: size.width / 2.0,
            y: head_foot,
            letters: head_letters,
            width: size.width * 0.9,
        });
    }
    let mut sheet = plain(size, &settings.ground)?;
    for (area, picture) in areas.into_iter().zip(pictures) {
        let Area { x, y, size } = area.for_picture(picture.size);
        let own = Picture::of_bytes(Arc::clone(&picture.bytes)).resize(size.width, size.height);
        sheet = sheet.put(&own, x, y, 100.0);
        if settings.has_names {
            lines.push(Line {
                text: picture.name.clone(),
                x: area.x + area.size.width / 2.0,
                y: y + size.height + name_foot,
                letters,
                width: area.size.width,
            });
        }
    }
    if lines.is_empty() {
        return Ok(sheet);
    }
    let words = lettering(size, &lines, ink_on(&settings.ground), "none");
    Ok(sheet.put(&Picture::of_bytes(words), 0.0, 0.0, 100.0))
}

/// The picture in `item` as large as an `area` has room for it.
async fn small(item: &Item, area: Area) -> Done<Small> {
    let picture = item.picture();
    let size = area.for_picture(picture.size().await?.into()).size;
    let format = if can_be_seen_through(&item.kind()) { &PNG } else { &JPEG };
    let small = picture.resize(size.width, size.height);
    Ok(Small {
        name: item.name.clone(),
        size,
        bytes: small.encode(format.written_as, SMALL_QUALITY).await?.into(),
    })
}

impl Sheet {
    /// Reads the picture in `item` as large as an `area` has room for it, or notes what is wrong with it.
    async fn read(&self, item: Item, area: Area, into: &Smalls) -> Done {
        match small(&item, area).await {
            Ok(small) => {
                into.borrow_mut().insert(item.path, small);
            }
            Err(fault) => {
                let why = reason_of(fault)?;
                self.failures.borrow_mut().set(&item, why);
            }
        }
        Ok(())
    }

    /// Reads the pictures of the first sheet that aren't there yet. The page shows each row of them as it comes.
    async fn look(&self) -> Done {
        let (columns, on_one) = {
            let settings = self.settings.borrow();
            (settings.columns, settings.on_one())
        };
        let missing: Vec<Item> = {
            let (looks, failures) = (self.looks.borrow(), self.failures.borrow());
            let is_missing = |item: &&Item| !looks.contains_key(&item.path) && failures.of(item).is_none();
            self.stay
                .items
                .iter()
                .take(on_one)
                .filter(is_missing)
                .cloned()
                .collect()
        };
        for row in missing.chunks(columns) {
            few_at_once(row, |item, _| self.read(item, LOOK_AREA, &self.looks)).await?;
            self.stay.renew()?;
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, items, settings) = (self, &self.stay.items, self.settings.borrow());
        let paper = settings.paper.size();
        let size = paper.scaled(LOOK_SIDE / paper.longest());
        let looks = self.looks.borrow();
        let first = items
            .iter()
            .filter_map(|item| looks.get(&item.path))
            .take(settings.on_one());
        let first: Vec<Small> = first.cloned().collect();
        let lined = drawn(&settings, size, &first).map(|sheet| {
            let (width, height) = (size.width + 2.0 * LINE, size.height + 2.0 * LINE);
            ui::picture(sheet.on(width, height, LINE_COLOR), say!("The first sheet"))
        });
        let failures = self.failures.borrow();
        let count = items.len() - failures.count();
        let sheets = count.div_ceil(settings.on_one());
        let make = ui::button(
            say!("Make {n} sheets", n = sheets),
            does!([this] || { this.make_sheets().await }),
        );
        let facts = ui::facts(vec![
            (say!("Pictures"), Cell::from(nearest_f64(count))),
            (say!("Sheets"), Cell::from(nearest_f64(sheets))),
        ]);
        ui::page(
            say!("Contact sheet"),
            vec![
                failures.shown(),
                ui::columns(vec![vec![lined.ok().into(), facts], self.fields(&settings)]),
                make.main().off(count == 0).into(),
            ],
        )
    }

    /// Has other settings from now on, and looks at the sheet by them.
    async fn set(&self, change: impl FnOnce(&mut SheetSettings)) -> Done {
        change(&mut self.settings.borrow_mut());
        self.look().await
    }

    fn fields(self: &Rc<Self>, settings: &SheetSettings) -> Vec<Block> {
        let this = self;
        let papers = [
            (Paper::A4, say!("A4 upright")),
            (Paper::A4Across, say!("A4 across")),
            (Paper::Letter, say!("Letter upright")),
            (Paper::LetterAcross, say!("Letter across")),
            (Paper::Screen, say!("Screen")),
        ];
        let formats = [
            (SheetFormat::Jpeg, JPEG.title.to_owned()),
            (SheetFormat::Png, PNG.title.to_owned()),
        ];
        // How many there can be beside so many of the others.
        let most = |others: usize| nearest_f64((MOST_ON_ONE / others).min(MOST_BESIDE));
        let fields = [
            ui::choices(say!("Sheet"), &settings.paper, papers)
                .on_change(does!([this] | paper: Paper | { this.set(|own| own.paper = paper).await })),
            ui::slider(say!("Columns"), nearest_f64(settings.columns))
                .min(1.0)
                .max(most(settings.rows))
                .on_number(does!([this] | columns: f64 | {
                    this.set(|own| own.columns = saturating_usize(columns).max(1)).await
                })),
            ui::slider(say!("Rows"), nearest_f64(settings.rows))
                .min(1.0)
                .max(most(settings.columns))
                .on_number(does!([this] | rows: f64 | {
                    this.set(|own| own.rows = saturating_usize(rows).max(1)).await
                })),
            ui::slider(say!("Room between them"), settings.space)
                .max(5.0)
                .step(0.5)
                .more("unit", "%")
                .on_number(does!([this] | space: f64 | { this.set(|own| own.space = space).await })),
            ui::color(say!("Ground"), &settings.ground)
                .on_text(does!([this] | ground: String | { this.set(|own| own.ground = ground).await })),
            ui::switch(say!("Names below the pictures"), settings.has_names)
                .on_switch(does!([this] | is_on: bool | { this.set(|own| own.has_names = is_on).await })),
            ui::input(say!("Heading"), &settings.heading)
                .on_text(does!([this] | heading: String | { this.set(|own| own.heading = heading).await })),
            ui::choices(say!("Format"), &settings.format, formats)
                .on_change(does!([this] | format: SheetFormat | { this.set(|own| own.format = format).await })),
        ];
        fields.map(Block::from).into()
    }

    async fn make_sheets(&self) -> Done {
        let (items, settings) = (&self.stay.items, self.settings.borrow().clone());
        store::set(KEY, &settings.written()).await?;
        let is_right_to_left = now::app().is_right_to_left;
        let areas = lay_out(&settings, settings.paper.size(), is_right_to_left).areas;
        let left: Vec<Item> = {
            let failures = self.failures.borrow();
            items
                .iter()
                .filter(|item| failures.of(item).is_none())
                .cloned()
                .collect()
        };
        let (all, is_one) = (nearest_f64(left.len()), left.len() <= settings.on_one());
        let (mut made, mut waiting) = (0, Vec::new());
        for (number, next) in left.chunks(areas.len()).enumerate() {
            let (found, begun, area) = (Smalls::default(), number * areas.len(), areas[0]);
            few_at_once(next, |item, _| {
                let found = &found;
                async move {
                    let far = nearest_f64(begun + found.borrow().len());
                    self.stay.progress(Some((far, all)), Some(&item.name)).await?;
                    self.read(item, area, found).await
                }
            })
            .await?;
            let mut found = found.into_inner();
            // One that can't be read leaves no gap: the next takes its place.
            waiting.extend(next.iter().filter_map(|item| found.remove(&item.path)));
            if waiting.len() >= areas.len() {
                made += 1;
                let sheet: Vec<Small> = waiting.drain(..areas.len()).collect();
                self.write(&settings, &sheet, (!is_one).then_some(made)).await?;
            }
        }
        if !waiting.is_empty() {
            made += 1;
            self.write(&settings, &waiting, (!is_one).then_some(made)).await?;
        }
        if made > 0 {
            self.stay.notify(&say!("{n} sheets are made", n = made));
        }
        if self.failures.borrow().count() == 0 {
            self.stay.close();
        }
        Ok(())
    }

    /// Writes a sheet with these pictures, with its `number` where there are several.
    async fn write(&self, settings: &SheetSettings, pictures: &[Small], number: Option<usize>) -> Done {
        let format = match settings.format {
            SheetFormat::Png => &PNG,
            SheetFormat::Jpeg => &JPEG,
        };
        let sheet = drawn(settings, settings.paper.size(), pictures)?;
        let bytes = sheet.encode(format.written_as, QUALITY).await?;
        let name = match number {
            Some(number) => format!("{} {number}.{}", say!("Contact sheet"), format.kind),
            None => format!("{}.{}", say!("Contact sheet"), format.kind),
        };
        self.stay.item()?.beside(&name)?.write(&bytes, false).await?;
        Ok(())
    }
}
