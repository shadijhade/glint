//! "Photo facts…": all that one photo says of itself, or the main facts of several in a table.

use super::files::{Failures, go_through, no_photos, strange_note};
use super::groups::{Group, Kind, groups_of};
use super::{says_nothing, size_text};
use crate::photo::answers::Answers;
use crate::photo::bytes::find;
use crate::photo::photo_in;
use crate::photo::place::{Place, coordinates, map_of, place_of};
use crate::photo::source::{Source, has_text};
use crate::photo::summary::{Summary, summary_of};
use crate::photo::when::date_of;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Button, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::apart;
use glint_plugin::{does, format, say};
use std::cell::RefCell;
use std::rc::Rc;

/// A photo that is looked at.
struct Opened {
    item: Item,
    groups: Vec<Group>,
    place: Option<Place>,
    /// What is behind the picture. It is empty when there is nothing.
    behind: String,
}

/// The longest side of the picture on the page.
const PICTURE: f64 = 640.0;

/// How many facts can stand under one title on a page. A program can write as many comments into a photo as it likes.
const MOST_FACTS: usize = 5_000;

/// What most videos say of their kind, behind the name of the box that they begin with.
const VIDEOS: [&[u8]; 7] = [b"mp4", b"iso", b"qt", b"avc", b"M4V", b"3g", b"MSNV"];

/// A row of the table.
#[derive(Clone)]
struct Listed {
    item: Rc<Item>,
    summary: Rc<Summary>,
}

struct Facts {
    stay: Stay,
    photos: Vec<Listed>,
    failures: Failures,
    /// How many of the files are something else.
    strange: usize,
    opened: RefCell<Option<Rc<Opened>>>,
}

/// Shows what the chosen photos say.
pub async fn facts(stay: Stay) -> Done<Option<View>> {
    if let [item] = &stay.items[..] {
        let opened = Rc::new(open(item).await?);
        return Ok(ui::view(move || one_page(&opened, &stay, None)));
    }
    let (failures, mut photos) = (Failures::default(), Vec::new());
    let items = stay.items.clone();
    go_through(
        &items,
        &stay,
        &failures,
        |item| summary_of(item, false),
        |number, summary| {
            photos.extend(summary.map(|summary| Listed {
                item: Rc::new(items[number].clone()),
                summary: Rc::new(summary),
            }));
        },
    )
    .await?;
    if photos.is_empty() && failures.count() == 0 {
        return Err(no_photos(&items));
    }
    let this = Rc::new(Facts {
        strange: items.len() - photos.len() - failures.count(),
        stay,
        photos,
        failures,
        opened: RefCell::default(),
    });
    Ok(ui::view(move || this.page()))
}

/// Reads all that a photo says.
async fn open(item: &Item) -> Done<Opened> {
    let item = item.clone();
    let read = move |_: &_| {
        let Some(photo) = photo_in(&item, false)? else {
            return Err(no_photos(std::slice::from_ref(&item)));
        };
        let answers = Answers::of(&photo.said)?;
        Ok(Opened {
            groups: groups_of(&photo, &answers)?,
            place: place_of(&photo.said, &answers.properties)?,
            behind: behind_text(photo.format_of_file.behind()?)?,
            item,
        })
    };
    apart(&says_nothing(), read).await
}

fn behind_text(behind: Option<Source>) -> Done<String> {
    let Some(rest) = behind.filter(|rest| rest.size > 0) else {
        return Ok(String::new());
    };
    let size = format::size(nearest_f64(rest.size));
    Ok(if has_text(&rest, is_video)? {
        say!("Behind the picture there is a video ({size})", size = size)
    } else {
        say!("Behind the picture there is something else ({size})", size = size)
    })
}

/// Whether a video begins here.
fn is_video(bytes: &[u8]) -> bool {
    const BOX: &[u8] = b"ftyp";
    let mut at = 0;
    while let Some(found) = find(bytes, BOX, at) {
        at = found + BOX.len();
        let kind = bytes.get(at..).unwrap_or_default();
        if VIDEOS.iter().any(|video| kind.starts_with(video)) {
            return true;
        }
    }
    false
}

fn one_page(opened: &Rc<Opened>, stay: &Stay, back: Option<Button>) -> Leaf {
    let Opened {
        item,
        groups,
        place,
        behind,
    } = &**opened;
    let blocks_of = |group: &Group| -> Block {
        let count = group.facts.len();
        let shown = if count > MOST_FACTS { MOST_FACTS - 1 } else { count };
        let facts = group.facts.iter().take(shown);
        let facts = facts.map(|fact| (fact.name.clone(), fact.value.cell()));
        let left = (count > shown).then(|| ("…".to_owned(), Cell::number(nearest_f64(count - shown))));
        let map = place.as_ref().filter(|_| group.kind == Kind::Where).map(|place| {
            let label = say!("Show it on OpenStreetMap");
            ui::text(format!("[{label}]({})", map_of(place)))
        });
        vec![
            ui::text(format!("#### {}", group.title)),
            ui::facts(facts.chain(left).collect()),
            map.into(),
        ]
        .into()
    };
    // These stand beside the picture. All others are below it.
    let (beside, below): (Vec<&Group>, Vec<&Group>) = groups
        .iter()
        .partition(|group| matches!(group.kind, Kind::When | Kind::Where | Kind::Camera));
    let picture = ui::picture(item.picture().fit(PICTURE, PICTURE), item.name.clone());
    let says_nothing = !groups.iter().any(|group| group.kind != Kind::Picture);
    let copies = {
        let (this, stay) = (Rc::clone(opened), stay.clone());
        ui::button(
            say!("Copy all as text"),
            does!([this, stay] || { stay.copy(&text_of(&this.groups)).await }),
        )
    };
    let copies_place = place.as_ref().map(|place| {
        let (text, stay) = (coordinates(place, 6), stay.clone());
        let button = ui::button(
            say!("Copy the coordinates"),
            does!([text, stay] || { stay.copy(&text).await }),
        );
        button.icon("map-pin")
    });
    ui::page(
        item.name.clone(),
        vec![
            ui::columns(vec![vec![picture.into()], beside.into_iter().map(blocks_of).collect()]),
            says_nothing
                .then(|| ui::note(say!("It says nothing but how its picture is stored")))
                .into(),
            below.into_iter().map(blocks_of).collect::<Vec<Block>>().into(),
            (!behind.is_empty()).then(|| ui::note(behind.clone())).into(),
            back.into(),
            copies_place.into(),
            copies.icon("copy").into(),
        ],
    )
}

/// The facts as they are pasted into a letter or a list.
fn text_of(groups: &[Group]) -> String {
    let parts = groups.iter().map(|group| {
        let facts = group
            .facts
            .iter()
            .map(|fact| format!("\n{}: {}", fact.name, fact.value.text()));
        format!("{}{}", group.title, facts.collect::<String>())
    });
    parts.collect::<Vec<String>>().join("\n\n")
}

impl Facts {
    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        if let Some(opened) = &*self.opened.borrow() {
            let back = ui::button(
                say!("Back to all photos"),
                does!(
                    [this] || {
                        *this.opened.borrow_mut() = None;
                        Ok(())
                    }
                ),
            );
            return one_page(opened, &self.stay, Some(back.icon("arrow-left").keys("Escape")));
        }
        let table = ui::table(self.photos.clone())
            .column(say!("Name"), |photo: &Listed| Cell::from(&*photo.item))
            .column_of("date", say!("Taken"), |photo| {
                photo.summary.taken.map(date_of).map(Cell::date)
            })
            .column(say!("Camera"), |photo| photo.summary.camera.clone())
            .column(say!("Lens"), |photo| photo.summary.lens.clone())
            .column(say!("Exposure"), |photo| photo.summary.exposure.clone())
            .column(say!("Pixels"), |photo| photo.summary.size.as_ref().map(size_text))
            .column(say!("Place"), |photo| {
                photo.summary.place.as_ref().map(|place| coordinates(place, 4))
            })
            .on_open(does!([this] | photo: Listed | {
                let opened = open(&photo.item).await?;
                *this.opened.borrow_mut() = Some(Rc::new(opened));
                Ok(())
            }));
        ui::page(
            say!("Photo facts"),
            vec![
                ui::text(say!("Double-click a photo to see all that it says.")),
                table.into(),
                strange_note(self.strange),
                self.failures.table(),
            ],
        )
    }
}
