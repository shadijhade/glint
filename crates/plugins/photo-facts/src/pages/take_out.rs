//! "Take out facts…": photos say less then, or nothing at all, and the pictures in them stay as they are.

use super::files::{Failures, Target, go_through, no_photos, strange_note, write_edited};
use super::groups::{Kind, groups_of};
use crate::photo::answers::Answers;
use crate::photo::changes::{says_place, without_all, without_place};
use crate::photo::found::RAW;
use crate::photo::photo_in;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{Cell as Held, RefCell};
use std::fmt;
use std::rc::Rc;

/// What goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// The place alone.
    Place,
    /// Everything.
    All,
}

impl fmt::Display for Way {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(match self {
            Self::Place => "place",
            Self::All => "all",
        })
    }
}

/// What there is to take out of a photo.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one thing that a photo has or hasn't"
)]
struct Found {
    item: Item,
    says_place: bool,
    is_raw: bool,
    /// Whether there is something behind the picture.
    has_more: bool,
    /// Whether there are parts in it that can't be read here.
    has_unread: bool,
    /// What it says of each kind, by its first fact.
    examples: Vec<(Kind, String)>,
}

impl Found {
    /// What it says of something, by one fact.
    fn example(&self, kind: Kind) -> Option<&str> {
        let own = self.examples.iter().find(|(own, _)| *own == kind);
        own.map(|(_, example)| example.as_str())
    }

    /// Whether there is something to take out of it. Of a raw file, all but the place is needed to develop it.
    fn can_lose(&self, way: Way) -> bool {
        match way {
            Way::Place => self.says_place,
            Way::All => !self.is_raw && (self.has_more || self.examples.iter().any(|(kind, _)| *kind != Kind::Picture)),
        }
    }
}

/// What a command has done, and with which files.
struct Written {
    are_copies: bool,
    files: Vec<Item>,
}

struct TakeOut {
    stay: Stay,
    photos: Vec<Found>,
    failures: Failures,
    /// How many of the files are something else.
    strange: usize,
    way: Held<Way>,
    done: RefCell<Option<Written>>,
}

/// Shows what there is to take out of the chosen photos.
pub async fn take_out(stay: Stay) -> Done<Option<View>> {
    let (failures, mut photos) = (Failures::default(), Vec::new());
    go_through(&stay.items, &stay, &failures, look, |_, photo| photos.extend(photo)).await?;
    if photos.is_empty() && failures.count() == 0 {
        return Err(no_photos(&stay.items));
    }
    let can_lose = |photo: &Found| photo.can_lose(Way::Place) || photo.can_lose(Way::All);
    if !photos.iter().any(can_lose) && failures.count() == 0 {
        return Err(Fault::said(say!("There is nothing to take out")));
    }
    let way = if photos.iter().any(|photo| photo.says_place) {
        Way::Place
    } else {
        Way::All
    };
    let this = Rc::new(TakeOut {
        strange: stay.items.len() - photos.len() - failures.count(),
        stay,
        photos,
        failures,
        way: Held::new(way),
        done: RefCell::default(),
    });
    Ok(ui::view(move || this.page()))
}

fn look(item: &Item) -> Done<Option<Found>> {
    let Some(photo) = photo_in(item, false)? else {
        return Ok(None);
    };
    let groups = groups_of(&photo, &Answers::of(&photo.said)?)?;
    let examples = groups.iter().filter_map(|group| {
        let fact = group.facts.first()?;
        let example = say!("{name}: {value}", name = &fact.name, value = fact.value.text());
        Some((group.kind, example))
    });
    Ok(Some(Found {
        says_place: says_place(&photo)?,
        is_raw: photo.format == RAW,
        has_more: photo.format_of_file.behind()?.is_some_and(|rest| rest.size > 0),
        has_unread: photo.unread > 0,
        examples: examples.collect(),
        item: item.clone(),
    }))
}

fn copy_name(item: &Item, way: Way) -> String {
    let stem = item.stem();
    let what = match way {
        Way::Place => say!("no place"),
        Way::All => say!("no facts"),
    };
    format!("{stem} ({what}){}", item.name.strip_prefix(stem).unwrap_or_default())
}

impl TakeOut {
    /// The photos that have something to lose.
    fn losing(&self) -> Vec<Item> {
        let own = self.photos.iter().filter(|photo| photo.can_lose(self.way.get()));
        own.map(|photo| photo.item.clone()).collect()
    }

    /// Writes them. What is written stays when the person stops this halfway.
    async fn write(&self, are_copies: bool) -> Done {
        // The person can have chosen the other way right before they pressed the button.
        let (from, way) = (self.losing(), self.way.get());
        let mut files = Vec::new();
        self.failures.clear();
        let works = move |item: &Item| {
            let Some(photo) = photo_in(item, false)? else {
                return Ok(None);
            };
            let edits = match way {
                Way::Place => without_place(&photo)?,
                Way::All => without_all(&photo)?,
            };
            if edits.is_empty() {
                return Ok(None);
            }
            let target = if are_copies {
                Target::Beside(copy_name(item, way))
            } else {
                Target::Over
            };
            write_edited(&photo, edits, target).map(Some)
        };
        let end = go_through(&from, &self.stay, &self.failures, works, |_, file| files.extend(file)).await;
        if end.is_ok() || !files.is_empty() || self.failures.count() > 0 {
            *self.done.borrow_mut() = Some(Written { are_copies, files });
        }
        end
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, way) = (self, self.way.get());
        if let Some(done) = &*self.done.borrow() {
            return self.done_page(done);
        }
        let count = self.losing().len();
        let ways = [
            (Way::Place, say!("Only the place")),
            (Way::All, say!("Everything but the picture")),
        ];
        let choice = ui::choices(say!("Take out"), &way, ways)
            .id("way")
            .on_change(does!([this] | chosen: Way | {
                this.way.set(chosen);
                Ok(())
            }));
        let copies = ui::button(
            say!("Save {n} copies", n = count),
            does!([this] || { this.write(true).await }),
        );
        let changes = ui::button(
            say!("Change {n} files", n = count),
            does!([this] || { this.write(false).await }),
        );
        ui::page(
            say!("Take out facts"),
            vec![
                choice.into(),
                facts_table(&self.photos, way),
                notes_on(&self.photos, way),
                (count == 0)
                    .then(|| ui::note(say!("There is nothing to take out")))
                    .into(),
                strange_note(self.strange),
                self.failures.table(),
                copies.main().off(count == 0).into(),
                changes.danger().off(count == 0).into(),
            ],
        )
    }

    fn done_page(self: &Rc<Self>, done: &Written) -> Leaf {
        let (this, count) = (self, done.files.len());
        let note = if done.are_copies {
            say!("{n} copies are written", n = count)
        } else {
            say!("{n} files are changed", n = count)
        };
        let table = ui::table(done.files.clone())
            .column(say!("File"), |file: &Item| Cell::from(file))
            .on_open(does!([this] | file: Item | { this.stay.open(&file.path).await }));
        let is_any = count > 0;
        ui::page(
            say!("Take out facts"),
            vec![
                is_any.then(|| ui::note_in(note, "good")).into(),
                is_any.then_some(table).into(),
                (!is_any && self.failures.count() == 0)
                    .then(|| ui::note(say!("There is nothing to take out")))
                    .into(),
                self.failures.table(),
                ui::close(say!("Close")).into(),
            ],
        )
    }
}

/// A row of the table: something that photos say, how many of them do, an example, and whether it goes.
#[derive(Clone)]
struct Row {
    title: String,
    count: usize,
    example: Option<String>,
    goes: bool,
}

/// What the photos say, by kinds, and what becomes of each.
fn facts_table(photos: &[Found], way: Way) -> Block {
    let kinds = [
        (say!("Where it was taken"), Kind::Where),
        (say!("When it was taken"), Kind::When),
        (say!("Titles, keywords, people, author"), Kind::Words),
        (say!("Camera, lens, numbers, programs"), Kind::Camera),
        (say!("Exposure and other settings"), Kind::Settings),
        (
            say!("Notes of the camera, earlier steps, a small picture"),
            Kind::Others,
        ),
    ];
    let mut rows: Vec<Row> = kinds
        .into_iter()
        .map(|(title, kind)| {
            let mut examples = photos.iter().filter_map(|photo| photo.example(kind));
            Row {
                title,
                count: examples.clone().count(),
                example: examples.next().map(str::to_owned),
                goes: way == Way::All || kind == Kind::Where,
            }
        })
        .collect();
    rows.push(Row {
        title: say!("Behind the picture: a video, or its brightness for HDR"),
        count: photos.iter().filter(|photo| photo.has_more).count(),
        example: Some(String::new()),
        goes: way == Way::All,
    });
    rows.retain(|row| row.count > 0);
    ui::table(rows)
        .column(say!("What photos say"), |row: &Row| row.title.clone())
        .column_of("number", say!("Photos"), |row| row.count)
        .column(say!("For example"), |row| row.example.clone())
        .column(say!("Then"), |row| {
            if row.goes {
                Cell::chip(say!("Goes")).tone("warn")
            } else {
                Cell::chip(say!("Stays")).tone("good")
            }
        })
        .into()
}

/// What else there is to know before that is done.
fn notes_on(photos: &[Found], way: Way) -> Block {
    if way == Way::All {
        let raws = photos.iter().filter(|photo| photo.is_raw).count();
        let note = (raws > 0).then(|| ui::note(say!("{n} raw photos can only lose the place", n = raws)));
        return note.into();
    }
    let unread = photos.iter().filter(|photo| photo.has_unread).count();
    let behind = photos.iter().any(|photo| photo.has_more).then(|| {
        let note = say!("A video behind the picture can say the place too. It goes with everything");
        ui::note_in(note, "warn")
    });
    let parts = (unread > 0).then(|| {
        ui::note(say!(
            "{n} photos have parts that can't be read here. They go with everything",
            n = unread
        ))
    });
    vec![behind.into(), parts.into()].into()
}
