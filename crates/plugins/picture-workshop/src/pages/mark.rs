//! "Mark…": a logo or some words on every picture.

use super::batch::{Outcome, make_each, reason_of};
use super::names::{About, fault_in, named, names_field};
use super::settings::{MOST_CHOICES, first_only, picture_field};
use crate::making::Size;
use crate::making::formats::format_for;
use crate::making::placing::{Placing, Where, corners_on, size_on};
use crate::making::stamps::Stamp;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, pick_folder, picked_folders};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, run, say, store};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const KEY: &str = "mark";

/// The types of the files in a picked folder that can be a logo.
const LOGO_TYPES: [&str; 7] = ["png", "svg", "webp", "gif", "jpg", "jpeg", "bmp"];

/// The quality of the new files. Nobody marks a picture to have a smaller one.
const QUALITY: f64 = 92.0;

/// How large the picture on the page is at most.
const LOOK_SIDE: f64 = 1600.0;

/// What the person has set.
#[derive(Debug, Clone)]
struct Settings {
    placing: Placing,
    /// The mark when there is no logo.
    words: String,
    names: String,
}

/// How the picture that is looked at is with the mark, or why that can't be seen. It is neither before that is known.
#[derive(Debug, Clone, Default)]
enum Look {
    #[default]
    Coming,
    Seen {
        picture: Picture,
        /// How many pictures are in its file.
        pages: f64,
    },
    Trouble(String),
}

struct State {
    settings: Settings,
    /// What can be a logo: those in the picked folders, and the chosen pictures.
    logos: Vec<Item>,
    logo: Option<Item>,
    /// The picture that is looked at.
    looked: Item,
    look: Rc<RefCell<Look>>,
    outcome: Rc<RefCell<Outcome>>,
}

struct Mark {
    stay: Stay,
    state: RefCell<State>,
}

/// Opens it for the chosen pictures.
pub async fn mark(stay: Stay) -> Done<Option<View>> {
    let kept = store::get(KEY).await?;
    let path = kept["logo"].as_str();
    let logos = logos_for(&stay.items, path).await?;
    let marks = marks_for(&stay.items, &logos);
    let known = marks.iter().find(|item| Some(item.path.as_str()) == path);
    let logo = known.or_else(|| likeliest(&marks)).cloned();
    let is_other = |item: &&Item| logo.as_ref().is_none_or(|logo| logo.path != item.path);
    let looked = stay
        .items
        .iter()
        .find(is_other)
        .cloned()
        .map_or_else(|| stay.item(), Ok)?;
    let state = State {
        settings: Settings::read(&kept),
        logos,
        logo,
        looked,
        look: Rc::default(),
        outcome: Rc::default(),
    };
    let this = Rc::new(Mark {
        stay,
        state: RefCell::new(state),
    });
    let shown = Rc::clone(&this);
    let view: View = Rc::new(move || shown.page());
    this.stay.show(Rc::clone(&view))?;
    this.look().await?;
    Ok(Some(view))
}

impl Settings {
    /// The settings that are kept as `kept`. What isn't there is as it is the first time.
    fn read(kept: &Json) -> Self {
        let number = |key: &str, first: f64| kept[key].as_f64().unwrap_or(first);
        let text = |key: &str, first: String| kept[key].as_str().map_or(first, str::to_owned);
        let (year, _, _) = js::day(run::date());
        Self {
            placing: Placing {
                place: kept["where"].as_str().and_then(Where::of).unwrap_or(Where::BottomRight),
                part: number("part", 25.0),
                distance: number("distance", 3.0),
                solid: number("solid", 70.0),
            },
            words: text("words", format!("© {year}")),
            names: text("names", say!("{name} marked")),
        }
    }

    /// The settings as they are kept, with the path of the logo.
    fn written(&self, logo: Option<&Item>) -> Json {
        let Placing {
            place,
            part,
            distance,
            solid,
        } = self.placing;
        let mut written = json!({
            "words": self.words,
            "names": self.names,
            "where": place.to_string(),
            "part": js::num(part),
            "distance": js::num(distance),
            "solid": js::num(solid),
        });
        if let Some(logo) = logo {
            written["logo"] = json!(logo.path);
        }
        written
    }
}

/// What can be a logo: all pictures in the picked folders, and one of several that are chosen. These can be more than a field
/// has room for. So the logo at this `path` comes first, or what is in the folder there, and among them what is called a logo.
async fn logos_for(items: &[Item], path: Option<&str>) -> Done<Vec<Item>> {
    let mut groups = Vec::new();
    for folder in picked_folders().await? {
        match folder.list().await {
            Ok(mut all) => {
                all.retain(|item| LOGO_TYPES.contains(&&*item.kind()));
                groups.push(all);
            }
            // It can be on a drive that isn't there today. Then the logo isn't offered, and that is all.
            Err(fault) => drop(reason_of(fault)?),
        }
    }
    if items.len() > 1 {
        groups.push(items.to_vec());
    }
    // A folder with thousands of photos comes last, so that it leaves no logo out. One choice is for words.
    groups.sort_by_key(Vec::len);
    let all = groups.concat();
    let is_wanted = |item: &&Item| path.is_some_and(|path| item.path == path || item.parent() == path);
    let wanted: Vec<&Item> = all.iter().filter(is_wanted).collect();
    let all: Vec<&Item> = all.iter().collect();
    let mut seen = HashSet::new();
    let in_order = [wanted, all].into_iter().flat_map(|some| {
        let (called, others): (Vec<&Item>, Vec<&Item>) = some.into_iter().partition(|item| is_called_logo(item));
        called.into_iter().chain(others)
    });
    let logos = in_order
        .filter(|item| seen.insert(item.path.clone()))
        .take(MOST_CHOICES - 1);
    Ok(logos.cloned().collect())
}

/// Those of the `logos` that can mark the `items`. A picture that is chosen alone is there to be marked itself.
fn marks_for(items: &[Item], logos: &[Item]) -> Vec<Item> {
    let can_mark = |logo: &&Item| match items {
        [alone] => alone.path != logo.path,
        _ => true,
    };
    logos.iter().filter(can_mark).cloned().collect()
}

fn is_called_logo(item: &Item) -> bool {
    let stem = item.stem().to_ascii_lowercase();
    stem.contains("logo") || stem.contains("watermark")
}

/// The logo among these pictures, if one of them is called so.
fn likeliest(logos: &[Item]) -> Option<&Item> {
    logos.iter().find(|item| is_called_logo(item))
}

/// The picture in `item` with the stamp on it.
async fn with_stamp(item: &Item, stamp: &Stamp, placing: Placing) -> Done<Picture> {
    let picture = item.picture();
    let size = picture.size().await?.into();
    let own = size_on(size, stamp.size, placing.part);
    let drawn = stamp.drawn(own).await?;
    let corners = corners_on(size, own, placing);
    Ok(corners
        .into_iter()
        .fold(picture, |marked, (x, y)| marked.put(&drawn, x, y, placing.solid)))
}

async fn stamp_of(logo: Option<&Item>, words: &str) -> Done<Stamp> {
    match logo {
        Some(logo) => Stamp::of_logo(logo).await,
        None => Ok(Stamp::of_words(words)),
    }
}

impl State {
    /// The pictures that get the mark: all but the logo.
    fn to_mark(&self, items: &[Item]) -> Vec<Item> {
        let is_logo = |item: &Item| self.logo.as_ref().is_some_and(|logo| logo.path == item.path);
        items.iter().filter(|item| !is_logo(item)).cloned().collect()
    }
}

impl Mark {
    /// Puts the mark on the picture that is looked at.
    async fn look(&self) -> Done {
        // When the person changes something before this is there, another one takes its place, and nobody sees it any more.
        let coming = Rc::new(RefCell::new(Look::Coming));
        let (looked, logo, settings) = {
            let mut state = self.state.borrow_mut();
            state.look = Rc::clone(&coming);
            (state.looked.clone(), state.logo.clone(), state.settings.clone())
        };
        let seen = async {
            let stamp = stamp_of(logo.as_ref(), &settings.words).await?;
            let picture = with_stamp(&looked, &stamp, settings.placing).await?;
            let (_, pages) = looked.picture().size_with_pages().await?;
            Ok((picture.fit(LOOK_SIDE, LOOK_SIDE), pages))
        };
        let look = match seen.await {
            Ok((picture, pages)) => Look::Seen { picture, pages },
            Err(fault) => Look::Trouble(reason_of(fault)?),
        };
        *coming.borrow_mut() = look;
        Ok(())
    }

    /// Has other settings from now on, with which nothing is made yet.
    fn follow(&self, change: impl FnOnce(&mut Settings)) {
        let mut state = self.state.borrow_mut();
        change(&mut state.settings);
        state.outcome = Rc::default();
    }

    /// The same, and looks at the picture with them.
    async fn set(&self, change: impl FnOnce(&mut Settings)) -> Done {
        self.follow(change);
        self.look().await
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, state) = (self, self.state.borrow());
        let State {
            settings,
            logo,
            looked,
            outcome,
            ..
        } = &*state;
        let items = state.to_mark(&self.stay.items);
        let has_mark = logo.is_some() || !trimmed(&settings.words).is_empty();
        let names = names_field(
            &settings.names,
            does!([this] | names: String | {
                this.follow(|settings| settings.names = names);
                Ok(())
            }),
        );
        let choose = does!([this] | item: Item | {
            this.state.borrow_mut().looked = item;
            this.look().await
        });
        let look = match &*state.look.borrow() {
            Look::Coming => ui::progress(&looked.name),
            Look::Trouble(why) => ui::note_in(why, "bad"),
            Look::Seen { picture, pages } => Block::Many(vec![
                first_only(looked, *pages),
                ui::picture(picture.clone(), &looked.name).into(),
            ]),
        };
        let left = outcome.borrow().left_of(&items);
        let mark = ui::button(
            say!("Mark {n} pictures", n = left),
            does!([this] || { this.mark_all().await }),
        );
        ui::page(
            say!("Mark {n} pictures", n = items.len()),
            vec![
                outcome.borrow().shown(),
                ui::columns(vec![
                    vec![picture_field(&items, looked, choose), look, names.into()],
                    vec![self.logo_fields(&state), self.placing_fields(settings.placing)],
                ]),
                mark.main()
                    .off(items.is_empty() || !has_mark || fault_in(&settings.names).is_some())
                    .into(),
            ],
        )
    }

    /// Marks with this logo from now on, or with words.
    async fn use_logo(&self, logo: Option<Item>) -> Done {
        {
            let mut state = self.state.borrow_mut();
            (state.logo, state.outcome) = (logo, Rc::default());
            let is_logo = state.logo.as_ref().is_some_and(|logo| logo.path == state.looked.path);
            if is_logo && let Some(other) = state.to_mark(&self.stay.items).into_iter().next() {
                state.looked = other;
            }
        }
        self.look().await
    }

    /// Has the person pick a folder with their logo.
    async fn pick(&self) -> Done {
        let Some(folder) = pick_folder(&say!("The folder with your logo")).await? else {
            return Ok(());
        };
        let items = &self.stay.items;
        let logos = logos_for(items, Some(&folder.path)).await?;
        let in_it: Vec<Item> = logos
            .iter()
            .filter(|item| item.parent() == folder.path)
            .cloned()
            .collect();
        let Some(first) = in_it.first() else {
            return Err(Fault::said(say!(
                "There are no pictures in “{name}”",
                name = &folder.name
            )));
        };
        self.state.borrow_mut().logos = logos;
        let marks = marks_for(items, &in_it);
        let logo = likeliest(&marks).or_else(|| marks.first()).unwrap_or(first);
        self.use_logo(Some(logo.clone())).await
    }

    fn logo_fields(self: &Rc<Self>, state: &State) -> Block {
        let (this, State { logos, logo, .. }) = (self, state);
        let which = (!logos.is_empty()).then(|| {
            let mut choices = vec![(String::new(), say!("Words"))];
            choices.extend(logos.iter().map(|item| (item.path.clone(), item.name.clone())));
            let own = logo.as_ref().map_or("", |logo| &logo.path);
            ui::choice(say!("Mark with"), own, choices).on_text(does!([this] | path: String | {
                let logo = this.state.borrow().logos.iter().find(|item| item.path == path).cloned();
                this.use_logo(logo).await
            }))
        });
        let words = logo.is_none().then(|| {
            ui::input(say!("Words"), &state.settings.words).on_text(does!([this] | words: String | {
                this.set(|settings| settings.words = words).await
            }))
        });
        let pick = ui::button(
            say!("Pick a folder with your logo…"),
            does!([this] || { this.pick().await }),
        );
        Block::Many(vec![which.into(), words.into(), pick.icon("folder-open").into()])
    }

    fn placing_fields(self: &Rc<Self>, placing: Placing) -> Block {
        let this = self;
        let places = [
            (Where::TopLeft, say!("Top left")),
            (Where::TopRight, say!("Top right")),
            (Where::BottomLeft, say!("Bottom left")),
            (Where::BottomRight, say!("Bottom right")),
            (Where::Middle, say!("In the middle")),
            (Where::AllOver, say!("All over")),
        ];
        let place = ui::choices(say!("Where"), &placing.place, places)
            .on_change(does!([this] | place: Where | { this.set(|own| own.placing.place = place).await }));
        let part = ui::slider(say!("Size"), placing.part)
            .min(5.0)
            .more("unit", "%")
            .on_number(does!([this] | part: f64 | { this.set(|own| own.placing.part = part).await }));
        let distance = (placing.place != Where::Middle).then(|| {
            let label = if placing.place == Where::AllOver {
                say!("Room between them")
            } else {
                say!("Distance from the edge")
            };
            ui::slider(label, placing.distance)
                .id("distance")
                .max(30.0)
                .more("unit", "%")
                .on_number(does!([this] | distance: f64 | {
                    this.set(|own| own.placing.distance = distance).await
                }))
        });
        let solid = ui::slider(say!("How solid it is"), placing.solid)
            .min(5.0)
            .more("unit", "%")
            .on_number(does!([this] | solid: f64 | { this.set(|own| own.placing.solid = solid).await }));
        Block::Many(vec![place.into(), part.into(), distance.into(), solid.into()])
    }

    async fn mark_all(&self) -> Done {
        let (items, settings, logo, outcome) = {
            let state = self.state.borrow();
            let items = state.to_mark(&self.stay.items);
            (
                items,
                state.settings.clone(),
                state.logo.clone(),
                Rc::clone(&state.outcome),
            )
        };
        store::set(KEY, &settings.written(logo.as_ref())).await?;
        let stamp = stamp_of(logo.as_ref(), &settings.words).await?;
        let of = items.len();
        make_each(&self.stay, &items, &outcome, |item, number| {
            let (stamp, settings) = (&stamp, &settings);
            async move {
                let picture = with_stamp(&item, stamp, settings.placing).await?;
                let format = format_for(&item.kind(), None);
                let about = About {
                    name: item.stem(),
                    number: number + 1,
                    of,
                    size: Size::from(picture.size().await?),
                };
                let bytes = picture.encode(format.written_as, QUALITY).await?;
                let name = format!("{}.{}", named(&settings.names, about), format.kind);
                item.beside(&name)?.write(&bytes, false).await?;
                Ok(())
            }
        })
        .await?;
        outcome.borrow().close_when_all_are_made(&self.stay);
        Ok(())
    }
}
