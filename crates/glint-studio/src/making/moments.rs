//! The times of a day and the kinds of places at which a look is another than it mostly is: what it is like there, what
//! can't be read then, and what mends that.

use super::along::put;
use super::check::{Pair, faults, mended};
use super::modes::under_files;
use super::theme::{Seen, Sides, Theme, palette_of, side_key, style_of};
use super::times::{at_time, in_place, minute_at, places_of, times_of};
use crate::sdk::fault::Done;
use glint_model::style::PlaceKind;
use serde_json::{Map, Value as Json};

/// When or where a look is another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// So many minutes after midnight.
    At(u16),
    /// In a place of this kind.
    In(PlaceKind),
}

/// All times and places that `theme` says something for, in their order.
#[must_use]
pub fn moments_of(theme: &Theme) -> Vec<When> {
    let times = times_of(theme).into_iter().map(When::At);
    times.chain(places_of(theme).into_iter().map(When::In)).collect()
}

impl When {
    /// What `theme` is like then, in the light or in the dark.
    #[must_use]
    pub fn on(self, theme: &Theme, is_dark: bool) -> Theme {
        match self {
            Self::At(minute) => at_time(theme, is_dark, minute),
            Self::In(kind) => in_place(theme, is_dark, kind),
        }
    }

    /// What `theme` says its colors by for this moment, on one side: to be read, and to be changed.
    fn said(self, theme: &mut Theme, is_dark: bool) -> Option<&mut Map<String, Json>> {
        let style = theme.get_mut("style")?.as_object_mut()?;
        match self {
            Self::At(minute) => {
                let stops = style.get_mut("cycle")?.get_mut("stops")?.as_array_mut()?;
                let is_then = |stop: &&mut Json| {
                    let hour = stop.get("hour").and_then(Json::as_f64);
                    hour.is_some_and(|hour| minute_at(hour) == minute)
                };
                let stop = stops.iter_mut().find(is_then)?.as_object_mut()?;
                let side = stop
                    .entry(side_key(is_dark))
                    .or_insert_with(|| Json::Object(Map::new()));
                side.as_object_mut()
            }
            Self::In(kind) => style.get_mut("moods")?.get_mut(kind.slot())?.as_object_mut(),
        }
    }
}

/// The colors that a place can have for itself.
const OF_PLACES: [&str; 3] = ["accent", "glow", "head"];

/// Something that can't be read at one of those moments.
#[derive(Debug, Clone, PartialEq)]
pub struct Unread {
    /// When or where that is.
    pub when: When,
    /// Whether it is so on the dark side.
    pub is_dark: bool,
    /// What it is.
    pub pair: Pair,
}

/// What can't be read well in `theme` at `when`, though it can be read at most times: `mostly` are the colors that it
/// mostly has, and `then` those of that moment.
#[must_use]
pub fn unread(theme: &Theme, mostly: &Sides, when: When, then: &Sides) -> Vec<Unread> {
    let under = under_files(theme).first().copied().unwrap_or("sheet");
    let of_side = |is_dark: bool| {
        let known = faults(mostly.of(is_dark), under);
        let is_new = move |pair: &Pair| !known.iter().any(|one| one.id == pair.id);
        let all = faults(then.of(is_dark), under).into_iter().filter(is_new);
        all.map(move |pair| Unread { when, is_dark, pair })
    };
    [false, true].into_iter().flat_map(of_side).collect()
}

/// `theme` with colors for this moment that can be read on one side. `then` are those that it has there now.
#[must_use]
pub fn mended_at(theme: &Theme, when: When, is_dark: bool, then: &Seen) -> Theme {
    let worn = when.on(theme, is_dark);
    let better = mended(&worn, is_dark, then);
    let (was, is) = (palette_of(&worn, is_dark), palette_of(&better, is_dark));
    let changed = is.iter().filter(|(key, color)| was.get(key) != Some(*color));
    let changed: Vec<(String, String)> = changed.map(|(key, color)| (key.to_owned(), color.clone())).collect();
    let mut made = theme.clone();
    let Some(said) = when.said(&mut made, is_dark) else {
        return theme.clone();
    };
    for (key, color) in changed {
        match when {
            When::At(_) => put(said, &key, Some(&color)),
            When::In(_) if OF_PLACES.contains(&key.as_str()) => {
                said.insert(key, Json::from(color));
            }
            // A place has no words for any other.
            When::In(_) => {}
        }
    }
    made
}

/// The colors that `theme` has at `when`. `sides_of` asks Glint for those of a look.
pub async fn sides_then<F>(theme: &Theme, when: When, sides_of: &impl Fn(Theme) -> F) -> Done<Sides>
where
    F: Future<Output = Done<Sides>>,
{
    let light = sides_of(when.on(theme, false)).await?.light;
    let dark = sides_of(when.on(theme, true)).await?.dark;
    Ok(Sides { light, dark })
}

/// All that can't be read well in `theme` at one of its times or in one of its places, though it mostly can. `mostly`
/// are the colors that it has else, and `sides_of` asks Glint for those of a look.
pub async fn all_unread<F>(theme: &Theme, mostly: &Sides, sides_of: impl Fn(Theme) -> F) -> Done<Vec<Unread>>
where
    F: Future<Output = Done<Sides>>,
{
    let mut all = Vec::new();
    for when in moments_of(theme) {
        let then = sides_then(theme, when, &sides_of).await?;
        all.extend(unread(theme, mostly, when, &then));
    }
    Ok(all)
}

/// `theme` with colors that can be read at all of its times and, as far as a place can say them, in all of its places.
pub async fn mended_everywhere<F>(theme: &Theme, mostly: &Sides, sides_of: impl Fn(Theme) -> F) -> Done<Theme>
where
    F: Future<Output = Done<Sides>>,
{
    let mut made = theme.clone();
    for when in moments_of(theme) {
        let then = sides_then(&made, when, &sides_of).await?;
        let hard = unread(&made, mostly, when, &then);
        for is_dark in [false, true] {
            if hard.iter().any(|one| one.is_dark == is_dark) {
                made = mended_at(&made, when, is_dark, then.of(is_dark));
            }
        }
    }
    Ok(made)
}

/// Whether `theme` is the same at all times and in all places.
#[must_use]
pub fn is_steady(theme: &Theme) -> bool {
    let style = style_of(theme);
    !style.contains_key("cycle") && !style.contains_key("moods")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::check::unknown;
    use crate::making::seen::seen_of;
    use crate::making::theme::{is_same, plain, with_style};
    use serde_json::json;

    fn theme() -> Theme {
        let style = json!({
            "dark": { "window": "#101820", "sheet": "#182028", "text": "#e8eef4", "accent": "#66aaff" },
            "light": { "window": "#f0f4f8", "sheet": "#ffffff", "text": "#101820", "accent": "#0066cc" },
            "cycle": { "stops": [
                { "hour": 6.5, "dark": { "sheet": "#a09080" } },
                { "hour": 18, "light": { "accent": "#ffee88" } },
            ] },
            "moods": { "music": { "accent": "#ffff66" }, "pictures": { "accent": "#0055aa" } },
        });
        let style = style.as_object().expect("a style").iter();
        with_style(
            &plain("Mine"),
            style.map(|(key, value)| (key.clone(), Some(value.clone()))),
        )
    }

    fn sides(theme: &Theme, when: Option<When>) -> Sides {
        let of = |is_dark: bool| {
            let theme = when.map_or_else(|| theme.clone(), |when| when.on(theme, is_dark));
            seen_of(&theme, is_dark)
        };
        Sides {
            light: of(false),
            dark: of(true),
        }
    }

    fn all_unread(theme: &Theme) -> Vec<(When, bool, &'static str)> {
        let own = sides(theme, None);
        let all = moments_of(theme).into_iter();
        let all = all.flat_map(|when| unread(theme, &own, when, &sides(theme, Some(when))));
        all.map(|one| (one.when, one.is_dark, one.pair.id)).collect()
    }

    #[test]
    fn what_cannot_be_read_at_one_time_or_in_one_place_is_found_and_mended_there_alone() {
        let theme = theme();
        let found = all_unread(&theme);
        let music = When::In(PlaceKind::Music);
        assert!(found.contains(&(When::At(390), true, "accent")), "{found:?}");
        assert!(found.contains(&(When::At(1080), false, "accent")), "{found:?}");
        assert!(found.contains(&(music, false, "accent")) && !found.contains(&(music, true, "accent")));
        let mut made = theme.clone();
        for when in moments_of(&theme) {
            for is_dark in [false, true] {
                let then = seen_of(&when.on(&made, is_dark), is_dark);
                made = mended_at(&made, when, is_dark, &then);
            }
        }
        let left = all_unread(&made);
        // A color of a place is there on both sides, so one that is read on the first can be too much for the other.
        assert!(left.iter().all(|(when, ..)| matches!(when, When::In(_))), "{left:?}");
        assert_eq!(unknown(&made), [""; 0]);
        let bare = |theme: &Theme| with_style(theme, [("cycle", None), ("moods", None)]);
        assert!(is_same(&bare(&made), &bare(&theme)), "all else stays");
    }

    #[test]
    fn a_look_that_is_the_same_everywhere_has_no_moments() {
        assert_eq!(moments_of(&plain("Mine")), []);
        assert!(is_steady(&plain("Mine")) && !is_steady(&theme()));
        assert_eq!(moments_of(&theme()).len(), 4);
    }
}
