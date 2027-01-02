//! "Set the clock right…": a camera whose clock was wrong has written wrong times into all of its photos.

use super::files::{Failures, Target, go_through, write_edited};
use crate::photo::changes::with_taken;
use crate::photo::photo_in;
use crate::photo::summary::summary_of;
use crate::photo::when::{ClockTime, iso_text, typed_time_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Field, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// A photo with its time.
struct Timed {
    item: Item,
    taken: ClockTime,
    camera: String,
}

/// How much later a photo was taken than it says. Only days, hours and minutes have a field, which can be empty.
#[derive(Clone, Copy)]
struct Shift {
    days: Option<f64>,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: f64,
}

/// How many milliseconds there are in each.
const DAY: f64 = 24.0 * HOUR;
const HOUR: f64 = 60.0 * MINUTE;
const MINUTE: f64 = 60.0 * SECOND;
const SECOND: f64 = 1_000.0;

/// No field takes more. These are 270 years in days, and a time in a photo has only four digits for its year.
const MOST: f64 = 99_999.0;

/// The longest side of the picture on the page.
const PICTURE: f64 = 480.0;

impl Shift {
    /// A time as days, hours and so on. All of them are less than 0 when it is.
    fn of(time: f64) -> Self {
        // A little less than nothing is -0, which a field would show.
        let whole = |number: f64| number.trunc() + 0.0;
        Self {
            days: Some(whole(time / DAY)),
            hours: Some(whole(time % DAY / HOUR)),
            minutes: Some(whole(time % HOUR / MINUTE)),
            seconds: whole(time % MINUTE / SECOND),
        }
    }

    fn length(self) -> f64 {
        let Self {
            days,
            hours,
            minutes,
            seconds,
        } = self;
        let part = |number: Option<f64>, unit: f64| number.unwrap_or(0.0) * unit;
        part(days, DAY) + part(hours, HOUR) + part(minutes, MINUTE) + seconds * SECOND
    }
}

/// A field of the page for a part of the shift.
#[derive(Clone, Copy)]
enum Unit {
    Days,
    Hours,
    Minutes,
}

struct State {
    /// The photo whose right time the person knows, by its number.
    known: usize,
    /// What they have typed for it.
    typed: Option<String>,
    shift: Shift,
    /// The camera whose photos are changed. It is empty for all of them.
    camera: String,
    changed: Option<Vec<Item>>,
}

struct Clock {
    stay: Stay,
    /// The photos in the order of their times.
    photos: Vec<Rc<Timed>>,
    failures: Failures,
    /// How many of the files don't say when they were taken.
    untimed: usize,
    state: RefCell<State>,
}

/// Shows the chosen photos, and what they will say.
pub async fn clock(stay: Stay) -> Done<Option<View>> {
    let (failures, mut photos) = (Failures::default(), Vec::new());
    go_through(&stay.items, &stay, &failures, timed_of, |_, photo| {
        photos.extend(photo.map(Rc::new));
    })
    .await?;
    if photos.is_empty() {
        let why = failures.first();
        return Err(Fault::said(
            why.unwrap_or_else(|| say!("None of them says when it was taken")),
        ));
    }
    photos.sort_by(|one, other| one.taken.total_cmp(&other.taken));
    let this = Rc::new(Clock {
        untimed: stay.items.len() - photos.len() - failures.count(),
        stay,
        photos,
        failures,
        state: RefCell::new(State {
            known: 0,
            typed: None,
            shift: Shift::of(0.0),
            camera: String::new(),
            changed: None,
        }),
    });
    Ok(ui::view(move || this.page()))
}

/// A photo with its time. There is none when it doesn't say one.
fn timed_of(item: &Item) -> Done<Option<Timed>> {
    let summary = summary_of(item, false)?;
    Ok(summary.and_then(|summary| {
        Some(Timed {
            item: item.clone(),
            taken: summary.taken?,
            camera: summary.camera,
        })
    }))
}

/// Writes into the file of a photo that it was taken `by` milliseconds later than it says.
fn set_taken(item: &Item, by: f64) -> Done<Item> {
    let (photo, timed) = (photo_in(item, false)?, timed_of(item)?);
    if let (Some(photo), Some(timed)) = (photo, timed) {
        let edits = with_taken(&photo, timed.taken, timed.taken + by)?;
        if !edits.is_empty() {
            return write_edited(&photo, edits, Target::Over);
        }
    }
    Err(Fault::said(say!("Its time can't be changed")))
}

impl State {
    /// Whether what the person has typed is no time.
    fn is_wrong(&self) -> bool {
        self.typed.as_ref().is_some_and(|typed| typed_time_in(typed).is_none())
    }
}

impl Clock {
    /// The photos that are changed.
    fn meant(&self, camera: &str) -> Vec<Rc<Timed>> {
        let own = self
            .photos
            .iter()
            .filter(|photo| camera.is_empty() || photo.camera == camera);
        own.cloned().collect()
    }

    /// Changes the photos. Those that are done stay so when the person stops this halfway.
    async fn change(&self) -> Done {
        // The person can have filled in something right before they pressed the button. The page doesn't show it yet.
        let (from, by) = {
            let state = self.state.borrow();
            let from: Vec<Item> = self
                .meant(&state.camera)
                .iter()
                .map(|photo| photo.item.clone())
                .collect();
            let by = if state.is_wrong() { 0.0 } else { state.shift.length() };
            (from, by)
        };
        if by == 0.0 {
            return Ok(());
        }
        let mut changed = Vec::new();
        self.failures.clear();
        let works = move |item: &Item| set_taken(item, by);
        let end = go_through(&from, &self.stay, &self.failures, works, |_, item| changed.push(item)).await;
        if !changed.is_empty() || self.failures.count() > 0 {
            self.state.borrow_mut().changed = Some(changed);
        }
        end
    }

    fn types(&self, text: String) {
        let mut state = self.state.borrow_mut();
        if let (Some(right), Some(known)) = (typed_time_in(&text), self.photos.get(state.known)) {
            // Many cameras write parts of a second, too. Nobody sees or types them, and they stay as they are.
            state.shift = Shift::of(right - (known.taken / SECOND).floor() * SECOND);
        }
        state.typed = Some(text);
    }

    fn chooses(&self, photo: &Rc<Timed>) {
        let mut state = self.state.borrow_mut();
        if let Some(number) = self.photos.iter().position(|own| Rc::ptr_eq(own, photo)) {
            state.known = number;
        }
        state.typed = None;
    }

    fn later(self: &Rc<Self>, unit: Unit, label: String, hint: Option<String>) -> Block {
        let (this, shift) = (self, self.state.borrow().shift);
        let (id, value) = match unit {
            Unit::Days => ("days", shift.days),
            Unit::Hours => ("hours", shift.hours),
            Unit::Minutes => ("minutes", shift.minutes),
        };
        let mut field: Field = ui::number(label, value).id(id).min(-MOST).max(MOST);
        if let Some(hint) = hint {
            field = field.more("hint", hint);
        }
        field
            .on_amount(does!([this] | number: Option<f64> | {
                let mut state = this.state.borrow_mut();
                match unit {
                    Unit::Days => state.shift.days = number,
                    Unit::Hours => state.shift.hours = number,
                    Unit::Minutes => state.shift.minutes = number,
                }
                state.typed = None;
                Ok(())
            }))
            .into()
    }

    /// Lets the person choose one of the cameras, where there are several.
    fn camera_choice(self: &Rc<Self>, camera: &String) -> Block {
        let this = self;
        let mut cameras: Vec<String> = Vec::new();
        for photo in &self.photos {
            if !photo.camera.is_empty() && !cameras.contains(&photo.camera) {
                cameras.push(photo.camera.clone());
            }
        }
        if cameras.len() < 2 {
            return Block::Nothing;
        }
        let all = (String::new(), say!("All cameras"));
        let each = cameras.into_iter().map(|camera| (camera.clone(), camera));
        ui::choices(say!("Photos of"), camera, std::iter::once(all).chain(each))
            .id("camera")
            .on_change(does!([this] | chosen: String | {
                this.state.borrow_mut().camera = chosen;
                Ok(())
            }))
            .into()
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (this, state) = (self, self.state.borrow());
        if let Some(changed) = &state.changed {
            return self.done_page(changed);
        }
        let (photos, by) = (self.meant(&state.camera), state.shift.length());
        let (known, is_wrong, count) = (&self.photos[state.known], state.is_wrong(), photos.len());
        let says = iso_text(known.taken);
        let typed = state.typed.clone().unwrap_or_else(|| iso_text(known.taken + by));
        let right = ui::input(say!("Right time of “{name}”", name = &known.item.name), typed)
            .id("right")
            .more("hint", say!("It says {time}", time = &says))
            .on_text(does!([this] | text: String | {
                this.types(text);
                Ok(())
            }));
        let picture = ui::picture(known.item.picture().fit(PICTURE, PICTURE), known.item.name.clone());
        let wrong = is_wrong.then(|| ui::note_in(say!("Type it like this: {time}", time = &says), "warn"));
        let change = ui::button(
            say!("Change {n} photos", n = count),
            does!([this] || { this.change().await }),
        );
        let fields = vec![
            right.into(),
            wrong.into(),
            self.later(Unit::Days, say!("Days later"), Some(say!("Less than 0 is earlier"))),
            self.later(Unit::Hours, say!("Hours later"), None),
            self.later(Unit::Minutes, say!("Minutes later"), None),
            self.camera_choice(&state.camera),
        ];
        let untimed = (self.untimed > 0).then(|| {
            ui::note(say!(
                "{n} files don't say when they were taken, and stay as they are",
                n = self.untimed
            ))
        });
        ui::page(
            say!("Set the clock right"),
            vec![
                ui::text(say!(
                    "Choose a photo whose right time you know, such as one of a clock, and type that time."
                )),
                ui::columns(vec![vec![picture.into()], fields]),
                self.table(photos, by, known),
                untimed.into(),
                self.failures.table(),
                change.main().off(by == 0.0 || is_wrong).into(),
            ],
        )
    }

    fn table(self: &Rc<Self>, photos: Vec<Rc<Timed>>, by: f64, known: &Rc<Timed>) -> Block {
        let (this, known) = (self, Rc::clone(known));
        ui::table(photos)
            .column(say!("Photo"), |photo: &Rc<Timed>| Cell::from(&photo.item))
            .column(say!("Says now"), |photo| iso_text(photo.taken))
            .column(say!("Will say"), move |photo| iso_text(photo.taken + by))
            .column(say!("Camera"), |photo| photo.camera.clone())
            .pick(Pick::One)
            .picked(move |photo| Rc::ptr_eq(photo, &known))
            .on_change(does!([this] | picked: Vec<Rc<Timed>> | {
                if let Some(photo) = picked.first() {
                    this.chooses(photo);
                }
                Ok(())
            }))
            .into()
    }

    /// Names the photos, as those that are changed a second time would be wrong again.
    fn done_page(&self, changed: &[Item]) -> Leaf {
        let count = changed.len();
        let done = (count > 0).then(|| {
            let table = ui::table(changed.to_vec()).column(say!("Photo"), |photo: &Item| Cell::from(photo));
            vec![
                ui::note_in(say!("{n} photos are changed", n = count), "good"),
                table.into(),
            ]
        });
        ui::page(
            say!("Set the clock right"),
            vec![done.into(), self.failures.table(), ui::close(say!("Close")).into()],
        )
    }
}
