//! The looks that there were, from one time to the next. Each is kept by a name of its own, so a step more is little to
//! write.

use crate::making::chance::hash_of;
use crate::making::history::{History, Moment};
use crate::making::js;
use crate::making::theme::{Theme, text_of_look};
use crate::sdk::fault::{Done, Stop};
use crate::sdk::now::tidy;
use crate::sdk::run::{self, Turns};
use crate::sdk::store;
use crate::sdk::talk::Going;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

/// The key of what all of them have in common.
const ALL: &str = "steps";

/// What the key of each one begins with.
const EACH: &str = "step ";

/// How many bytes they can have. A plugin can keep some more, for the drawing that one goes on with and what is written
/// now.
const MOST: usize = 8 << 20;

/// How long nothing more has to be done until they are written, in milliseconds.
const RESTS: f64 = 400.0;

/// What there was the last time.
#[derive(Debug, Clone, PartialEq)]
pub struct Last {
    /// All looks.
    pub history: History,
    /// Whether the window still has the look that it had at the end of that.
    pub is_on: bool,
}

/// The look of the window, as whoever changes it and the shelf both have it.
pub type Told = Rc<RefCell<Rc<Theme>>>;

thread_local! {
    /// What is being written. A studio that was closed just now may not be done when the next one is opened.
    static WRITES: Rc<Turns> = Rc::default();
    /// How many bytes each moment has, once somebody has asked for it, by where it is in memory.
    static BYTES: RefCell<HashMap<*const Moment, (Weak<Moment>, usize)>> = RefCell::default();
}

/// How many bytes `moment` has where it is kept, and on a page.
#[must_use]
pub fn bytes_of(moment: &Rc<Moment>) -> usize {
    let known = BYTES.with_borrow(|bytes| bytes.get(&Rc::as_ptr(moment)).map(|(_, many)| *many));
    known.unwrap_or_else(|| {
        let many = js::stringify(&moment.to_json()).len();
        knows(moment, many);
        many
    })
}

/// From now on `moment` is known to have so `many` bytes.
fn knows(moment: &Rc<Moment>, many: usize) {
    BYTES.with_borrow_mut(|bytes| {
        // As long as somebody knows it, no other one is where it is.
        bytes.retain(|_, (moment, _)| moment.strong_count() > 0);
        bytes.insert(Rc::as_ptr(moment), (Rc::downgrade(moment), many));
    });
}

/// Keeps the looks that there were.
#[derive(Clone, Default)]
pub struct Shelf(Rc<Held>);

#[derive(Default)]
struct Held {
    /// What is kept, by its `id`.
    written: RefCell<HashMap<u64, Rc<Moment>>>,
    /// What is to be written next.
    next: RefCell<Option<Next>>,
    rests: RefCell<Option<Stop>>,
}

struct Next {
    history: Rc<History>,
    /// The look that the window has then.
    seen: Told,
}

impl Shelf {
    /// What there was the last time, if there was one. `theme` is the look that the window has now.
    pub async fn last(&self, theme: &Theme) -> Done<Option<Last>> {
        let writes = WRITES.with(Rc::clone);
        drop(writes.turn().await);
        let kept = store::get(ALL).await?;
        let Some(each) = kept["each"].as_array() else {
            return Ok(None);
        };
        // The `id` of each one, and how many bytes it has.
        let each: Vec<(u64, usize)> = each
            .iter()
            .filter_map(|one| Some((one[0].as_u64()?, usize::try_from(one[1].as_u64()?).ok()?)))
            .collect();
        let gets = each.iter().map(|(id, _)| {
            let key = format!("{EACH}{id}");
            Box::pin(async move { store::get(&key).await }) as Going<Done<Json>>
        });
        let found = run::all(gets.collect()).await;
        let mut moments = Vec::new();
        for ((_, many), found) in each.iter().zip(found) {
            let Some(moment) = Moment::of_json(&found?).map(Rc::new) else {
                continue;
            };
            knows(&moment, *many);
            self.0.written.borrow_mut().insert(moment.id, Rc::clone(&moment));
            moments.push(moment);
        }
        if moments.is_empty() {
            return Ok(None);
        }
        let here = kept["here"].as_u64().unwrap_or(0);
        let is_there = moments.iter().any(|moment| moment.id == here);
        Ok(Some(Last {
            is_on: is_there && kept["look"].as_u64() == Some(look_of(theme)),
            history: History { moments, here },
        }))
    }

    /// Has `history` written once nothing more is done for a while. `seen` says which look the window has then.
    pub fn keep(&self, history: Rc<History>, seen: &Told) {
        *self.0.next.borrow_mut() = Some(Next {
            history,
            seen: Rc::clone(seen),
        });
        let dropped = Stop::new();
        if let Some(before) = self.0.rests.replace(Some(dropped.clone())) {
            before.stop();
        }
        let this = self.clone();
        run::spawn(async move {
            let rested = async {
                run::sleep(RESTS).await;
                true
            };
            let is_newer = async {
                dropped.stopped().await;
                false
            };
            // Asked first: at the end of the time there may be something newer just before.
            if run::first_of(is_newer, rested).await {
                this.write();
            }
        });
    }

    /// Writes at once what isn't written yet.
    pub fn write(&self) {
        if let Some(rests) = self.0.rests.take() {
            rests.stop();
        }
        let this = self.clone();
        // Nobody stops it: neither who closes the studio, nor a press that ends the one before it. Where there is no
        // room for them, the studio goes on without: they aren't there the next time, and that is all.
        run::spawn(async move {
            let writes = WRITES.with(Rc::clone);
            let _turn = writes.turn().await;
            let _ = tidy(async move { this.writes().await }).await;
        });
    }

    async fn writes(&self) -> Done {
        let Some(Next { history, seen }) = self.0.next.take() else {
            return Ok(());
        };
        let stays = fitting(&history);
        for moment in &stays {
            let is_written = |written: &Rc<Moment>| Rc::ptr_eq(written, moment);
            if self.0.written.borrow().get(&moment.id).is_some_and(is_written) {
                continue;
            }
            store::set(&format!("{EACH}{}", moment.id), &moment.to_json()).await?;
            self.0.written.borrow_mut().insert(moment.id, Rc::clone(moment));
        }
        let each: Vec<(u64, usize)> = stays.iter().map(|moment| (moment.id, bytes_of(moment))).collect();
        let look = look_of(&Rc::clone(&seen.borrow()));
        store::set(ALL, &json!({ "here": history.here, "each": each, "look": look })).await?;
        let ids: HashSet<u64> = stays.iter().map(|moment| moment.id).collect();
        let gone: Vec<u64> = {
            let written = self.0.written.borrow();
            written.keys().copied().filter(|id| !ids.contains(id)).collect()
        };
        for id in gone {
            store::set(&format!("{EACH}{id}"), &Json::Null).await?;
            self.0.written.borrow_mut().remove(&id);
        }
        Ok(())
    }
}

/// Those that there is room for. The one that is seen comes first, then those that are kept, and then the newest.
fn fitting(history: &History) -> Vec<Rc<Moment>> {
    let rank_of = |moment: &Moment| {
        if moment.id == history.here {
            2
        } else {
            u8::from(moment.is_kept.unwrap_or(false))
        }
    };
    let mut sorted: Vec<&Rc<Moment>> = history.moments.iter().collect();
    sorted.sort_by_key(|moment| Reverse((rank_of(moment), moment.id)));
    let mut left = Some(MOST);
    let fits: HashSet<u64> = sorted
        .into_iter()
        .filter(|moment| {
            left = left.and_then(|left| left.checked_sub(bytes_of(moment)));
            left.is_some()
        })
        .map(|moment| moment.id)
        .collect();
    let stays = history.moments.iter().filter(|moment| fits.contains(&moment.id));
    stays.cloned().collect()
}

/// A number that stands for what `theme` looks like, whichever side of it is seen.
fn look_of(theme: &Theme) -> u64 {
    let mut both = theme.clone();
    both.shift_remove("mode");
    u64::from(hash_of(&text_of_look(&both)))
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{Theme, plain, with_colors, with_style};
    use crate::pages::begun::{begun, called};
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::{Map, Value as Json, json};

    fn accented(accent: &str) -> Theme {
        with_colors(&plain(""), false, [("accent", Some(accent.into()))])
    }

    fn reef() -> Theme {
        called("Reef", &accented("#1c7f8a"))
    }

    fn moss() -> Theme {
        called("Moss", &with_style(&reef(), [("corners", Some(json!("round")))]))
    }

    fn plum() -> Theme {
        called("Plum", &with_style(&moss(), [("icons", Some(json!("line")))]))
    }

    /// The studio opened again, and the names on "All steps".
    fn steps_in(window: &Window) -> (Page, Vec<String>) {
        let page = window.place("studio");
        page.press("All steps");
        let names = page.titles();
        (page, names)
    }

    #[test]
    fn who_opens_the_studio_again_goes_on_where_they_were() {
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        window.wear(&reef(), None);
        window.wear(&moss(), None);
        page.close();
        let again = window.place("studio");
        again.press("Undo");
        assert_eq!(window.at("/style/corners"), Json::Null);
        assert_eq!(window.at("/style/light/accent"), "#1c7f8a");
        again.close();
        // What was gone back to is where the next time begins.
        let (last, names) = steps_in(&window);
        assert_eq!(names, ["Moss", "Reef", "As it was"]);
        last.press("Redo");
        assert_eq!(window.at("/style/corners"), "round");
    }

    #[test]
    fn a_look_that_came_from_elsewhere_begins_anew_and_the_others_are_still_there() {
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        window.wear(&reef(), None);
        page.press("All steps");
        page.press("Keep it");
        page.close();
        window.wear(&plum(), None);
        let (again, names) = steps_in(&window);
        // The one that is kept has tiles of its own, before all others.
        assert_eq!(names, ["Reef"]);
        assert!(!again.can("Undo"));
        again.first("pick").tick(0);
        assert_eq!(window.at("/style/icons"), Json::Null);
        assert_eq!(window.at("/style/light/accent"), "#1c7f8a");
    }

    #[test]
    fn a_look_is_known_again_by_whatever_side_is_seen_with_its_name_and_who_made_it() {
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        let mut theme = reef();
        theme.insert("author".into(), json!("Ada"));
        window.wear(&theme, None);
        page.close();
        // Glint has no name for what isn't a theme just as it is, and says which side its own option has.
        let mut nameless = called("", &reef());
        nameless.insert("mode".into(), json!("dark"));
        window.wear(&nameless, Some(true));
        let again = window.place("studio");
        again.tab("Save and share");
        assert_eq!(again.field("Made by")["hint"], "It began as “Reef” by Ada");
        again.press("Undo");
        assert_eq!(window.at("/style/light/accent"), Json::Null);
    }

    #[test]
    fn where_there_is_no_room_for_all_the_oldest_are_not_there_the_next_time() {
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        let shapes = r#"<path d="M0 0h1"/>"#.repeat(3_000);
        let shapes = format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{shapes}</svg>"#);
        let drawings: Map<String, Json> = ["a", "b", "c", "d", "e", "f", "g"]
            .into_iter()
            .map(|name| (name.to_owned(), json!(shapes)))
            .collect();
        // One change of another kind after another, so that each is a step of its own.
        for step in 0..30 {
            let theme = accented(&format!("#1c7f{}", 10 + step / 2));
            let mut theme = with_style(&theme, [("drawings", Some(json!(drawings)))]);
            theme.insert("stripes".into(), json!((step + 1) % 4 > 1));
            window.wear(&theme, None);
        }
        page.close();
        let again = window.place("studio");
        let kept = window.glint.store.borrow();
        let bytes: usize = kept.values().map(|value| value.to_string().len()).sum();
        drop(kept);
        assert!(bytes > 7 << 20 && bytes < 9 << 20, "{bytes} bytes");
        again.press("Undo");
        assert_eq!(window.at("/style/light/accent"), "#1c7f24");
    }
}
