//! "Make icons…": one picture as an icon for Windows, and as the icons of a website.

use super::settings::picture_field;
use crate::making::ico::{IconPicture, bitmap, ico};
use crate::making::plain::{clear, plain};
use crate::making::website::{FAVICON_SIDES, HTML, WEB_ICONS, WebIcon, web_manifest};
use crate::making::{Size, one_of};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// All sizes in which Windows shows an icon, at each scale of the screen.
const WINDOWS_SIDES: [u16; 14] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256];

/// From this size on, a picture in an icon is a PNG.
const PNG_SIDE: u16 = 256;

/// Those that the page shows, which are as many as stand in one row.
const SHOWN_SIDES: [u16; 5] = [256, 96, 48, 32, 16];

/// What makes up for the sharpness that a picture loses when it becomes so small.
const SHARPNESS: f64 = 20.0;

/// With which quality a PNG is written. It has none.
const ANY_QUALITY: f64 = 85.0;

one_of! {
    /// What becomes of a picture that isn't square.
    Shape {
        /// All of it stays, with room beside it.
        Whole = "whole",
        /// Its edges are cut off.
        Cut = "cut",
    }
}

#[derive(Clone)]
struct State {
    item: Item,
    size: Size,
    shape: Shape,
    is_for_windows: bool,
    is_for_website: bool,
    /// What is behind the icons of phones.
    color: String,
    /// The folder with the icons of the website, once it is there.
    folder: Option<Item>,
}

struct Icons {
    stay: Stay,
    state: RefCell<State>,
}

/// Opens it for the chosen pictures.
pub async fn icons(stay: Stay) -> Done<Option<View>> {
    let item = stay.item()?;
    let state = State {
        size: item.picture().size().await?.into(),
        item,
        shape: Shape::Whole,
        is_for_windows: true,
        is_for_website: true,
        color: "#ffffff".into(),
        folder: None,
    };
    let this = Rc::new(Icons {
        stay,
        state: RefCell::new(state),
    });
    Ok(ui::view(move || this.page()))
}

/// What the folder for the icons of the website is called.
fn folder_for(item: &Item) -> String {
    say!("{name} icons", name = item.stem())
}

impl State {
    /// The picture as a square with so many pixels on a side.
    fn icon(&self, pixels: f64) -> Done<Picture> {
        let (picture, size) = (self.item.picture(), self.size);
        if self.shape == Shape::Cut {
            let edge = size.shortest();
            let (x, y) = (
                ((size.width - edge) / 2.0).floor(),
                ((size.height - edge) / 2.0).floor(),
            );
            let small = picture.crop(x, y, edge, edge).resize(pixels, pixels);
            return Ok(sharpened(small, pixels < edge));
        }
        let longest = size.longest();
        let inner = size.scaled(pixels / longest);
        let small = sharpened(picture.resize(inner.width, inner.height), pixels < longest);
        if size.width.total_cmp(&size.height).is_eq() {
            return Ok(small);
        }
        Ok(in_the_middle(
            &clear(Size::from((pixels, pixels)))?,
            pixels,
            &small,
            inner,
        ))
    }

    fn web_icon(&self, icon: WebIcon) -> Done<Picture> {
        let side = f64::from(icon.side);
        if !icon.is_solid {
            return self.icon(side);
        }
        let inner = (side * icon.part).floor();
        let ground = plain(Size::from((side, side)), &self.color)?;
        Ok(in_the_middle(
            &ground,
            side,
            &self.icon(inner)?,
            Size::from((inner, inner)),
        ))
    }

    /// An `.ico` with the picture in all these sizes.
    async fn ico(&self, sides: &[u16], stay: &Stay) -> Done<Vec<u8>> {
        let mut pictures = Vec::with_capacity(sides.len());
        for side in sides {
            let far = (nearest_f64(pictures.len()), nearest_f64(sides.len()));
            stay.progress(Some(far), None).await?;
            let icon = self.icon(f64::from(*side))?;
            let bytes = if *side < PNG_SIDE {
                bitmap(&icon.pixels().await?)
            } else {
                icon.encode("png", ANY_QUALITY).await?
            };
            pictures.push(IconPicture { side: *side, bytes });
        }
        Ok(ico(&pictures))
    }
}

fn sharpened(picture: Picture, is_smaller: bool) -> Picture {
    if is_smaller {
        picture.sharpen(SHARPNESS)
    } else {
        picture
    }
}

fn in_the_middle(ground: &Picture, pixels: f64, picture: &Picture, size: Size) -> Picture {
    let (x, y) = (
        ((pixels - size.width) / 2.0).floor(),
        ((pixels - size.height) / 2.0).floor(),
    );
    ground.put(picture, x, y, 100.0)
}

impl Icons {
    fn page(self: &Rc<Self>) -> Leaf {
        let state = self.state.borrow();
        if let Some(folder) = &state.folder {
            return self.made_for_website(folder);
        }
        let this = self;
        let item = &state.item;
        let choose = does!([this] | item: Item | {
            let size = item.picture().size().await?;
            let mut state = this.state.borrow_mut();
            (state.size, state.item) = (size.into(), item);
            Ok(())
        });
        let longest = state.size.longest();
        let soft = (longest < f64::from(PNG_SIDE)).then(|| {
            ui::note(say!(
                "It has only {n} pixels on its longest side, so the large icons are soft",
                n = longest
            ))
        });
        let shown = SHOWN_SIDES
            .iter()
            .filter_map(|side| Some((*side, state.icon(f64::from(*side)).ok()?)));
        let tiles = ui::tiles(shown.collect::<Vec<(u16, Picture)>>())
            .picture(|(_, icon)| icon.clone())
            .title(|(side, _)| format!("{side} × {side}"));
        let is_square = state.size.width.total_cmp(&state.size.height).is_eq();
        let shape = (!is_square).then(|| {
            let shapes = [
                (Shape::Whole, say!("Leave room beside it")),
                (Shape::Cut, say!("Cut off the edges")),
            ];
            ui::choices(say!("It isn't square"), &state.shape, shapes).on_change(does!([this] | shape: Shape | {
                this.state.borrow_mut().shape = shape;
                Ok(())
            }))
        });
        let sizes = say!(
            "“{name}.ico” with {n} sizes",
            name = item.stem(),
            n = WINDOWS_SIDES.len()
        );
        let for_windows = ui::switch(say!("Icon for Windows"), state.is_for_windows)
            .more("hint", sizes)
            .on_switch(does!([this] | is_on: bool | {
                this.state.borrow_mut().is_for_windows = is_on;
                Ok(())
            }));
        let folder = say!(
            "A folder “{name}” with what browsers and phones look for",
            name = folder_for(item)
        );
        let for_website = ui::switch(say!("Icons for a website"), state.is_for_website)
            .more("hint", folder)
            .on_switch(does!([this] | is_on: bool | {
                this.state.borrow_mut().is_for_website = is_on;
                Ok(())
            }));
        let color = state.is_for_website.then(|| {
            ui::color(say!("Color behind them on phones"), &state.color).on_text(does!([this] | color: String | {
                this.state.borrow_mut().color = color;
                Ok(())
            }))
        });
        let make = ui::button(say!("Make the icons"), does!([this] || { this.make().await }));
        ui::page(
            say!("Icons of “{name}”", name = &item.name),
            vec![
                picture_field(&self.stay.items, item, choose),
                soft.into(),
                tiles.into(),
                shape.into(),
                for_windows.into(),
                for_website.into(),
                color.into(),
                make.main().off(!state.is_for_windows && !state.is_for_website).into(),
            ],
        )
    }

    /// What to do with the icons of the website, which are in this `folder`.
    fn made_for_website(&self, folder: &Item) -> Leaf {
        let (stay, path) = (self.stay.clone(), folder.path.clone());
        let copy = ui::button(say!("Copy the lines"), does!([stay] || { stay.copy(HTML).await }));
        let open = ui::button(
            say!("Open the folder"),
            does!([stay, path] || { stay.open(&path).await }),
        );
        Leaf {
            title: None,
            blocks: vec![
                ui::note_in(say!("The icons are in “{name}”", name = &folder.name), "good"),
                ui::text(say!(
                    "Put the files into the top folder of the website, and these lines into the head of its pages:"
                )),
                ui::code(HTML, "html"),
                copy.main().icon("copy").into(),
                open.icon("folder-open").into(),
            ],
        }
    }

    async fn make(&self) -> Done {
        let state = self.state.borrow().clone();
        if state.is_for_windows {
            let bytes = state.ico(&WINDOWS_SIDES, &self.stay).await?;
            let place = state.item.beside(&format!("{}.ico", state.item.stem()))?;
            let file = place.write(&bytes, false).await?;
            self.stay.notify(&say!("“{name}” is made", name = &file.name));
        }
        if state.is_for_website {
            let folder = self.make_website(&state).await?;
            self.state.borrow_mut().folder = Some(folder);
        } else {
            self.stay.close();
        }
        Ok(())
    }

    async fn make_website(&self, state: &State) -> Done<Item> {
        let item = &state.item;
        let folder = item.beside(&folder_for(item))?.make_folder().await?;
        let favicon = state.ico(&FAVICON_SIDES, &self.stay).await?;
        folder.inside("favicon.ico").write(&favicon, false).await?;
        for icon in WEB_ICONS {
            self.stay.progress(None, Some(icon.name)).await?;
            let bytes = state.web_icon(icon)?.encode("png", ANY_QUALITY).await?;
            folder.inside(icon.name).write(&bytes, false).await?;
        }
        let manifest = web_manifest(item.stem(), &state.color);
        folder
            .inside("site.webmanifest")
            .write(manifest.as_bytes(), false)
            .await?;
        Ok(folder)
    }
}
