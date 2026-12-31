//! All looks that there were, this time and the times before. It is a tree: who goes back and changes something
//! begins a branch, and what was ahead stays there. So nothing that came by chance is ever lost.

use super::js;
use super::theme::Theme;
use serde_json::Value as Json;
use std::rc::Rc;

/// A look that there was.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// What it is known by.
    pub id: u64,
    /// The one that it was made from. The first has none, nor has one that the studio found when it was opened.
    pub from: Option<u64>,
    /// The look.
    pub theme: Rc<Theme>,
    /// Whether it was the dark side that was seen.
    pub is_dark: bool,
    /// What was done, as the person reads it.
    pub label: String,
    /// When that was, in milliseconds since 1970.
    pub at: f64,
    /// What kind of change it was, for one that can go on.
    pub joins: Option<String>,
    /// Whether the person wants to have it kept.
    pub is_kept: Option<bool>,
    /// The one that "Undo" came from when it last led here.
    pub onward: Option<u64>,
}

impl Moment {
    /// As it is kept: an object with `id`, `from`, `theme`, `isDark`, `label`, `at`, `joins`, `isKept` and
    /// `onward`, without those that it doesn't have.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let whole = |number: Option<u64>| number.map(Json::from);
        Json::Object(js::object([
            ("theme", Some(Json::Object((*self.theme).clone()))),
            ("isDark", Some(Json::from(self.is_dark))),
            ("label", Some(Json::from(self.label.as_str()))),
            ("at", Some(js::num(self.at))),
            ("joins", self.joins.as_deref().map(Json::from)),
            ("from", whole(self.from)),
            ("id", whole(Some(self.id))),
            ("isKept", self.is_kept.map(Json::from)),
            ("onward", whole(self.onward)),
        ]))
    }

    /// The moment that was kept as `value`, if it is one.
    #[must_use]
    pub fn of_json(value: &Json) -> Option<Self> {
        let kept = value.as_object()?;
        let whole = |key: &str| kept.get(key).and_then(Json::as_u64);
        Some(Self {
            id: whole("id")?,
            from: whole("from"),
            theme: Rc::new(kept.get("theme")?.as_object()?.clone()),
            is_dark: kept.get("isDark")?.as_bool()?,
            label: kept.get("label")?.as_str()?.to_owned(),
            at: kept.get("at")?.as_f64()?,
            joins: kept.get("joins").and_then(Json::as_str).map(str::to_owned),
            is_kept: kept.get("isKept").and_then(Json::as_bool),
            onward: whole("onward"),
        })
    }
}

/// All of them, from the oldest to the newest.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    /// The moments. One that stays as it is through a change stays the same one.
    pub moments: Vec<Rc<Moment>>,
    /// The `id` of the one that is seen.
    pub here: u64,
}

/// What is new about a moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The look.
    pub theme: Rc<Theme>,
    /// Whether it is the dark side that is seen.
    pub is_dark: bool,
    /// What was done, as the person reads it.
    pub label: String,
    /// When that was, in milliseconds since 1970.
    pub at: f64,
    /// What kind of change it was, for one that can go on.
    pub joins: Option<String>,
}

/// What is otherwise about a moment. What it doesn't name stays as it is, and what it names as nothing is no longer
/// there.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Otherwise {
    /// The look.
    pub theme: Option<Rc<Theme>>,
    /// Whether it is the dark side that is seen.
    pub is_dark: Option<bool>,
    /// What was done, as the person reads it.
    pub label: Option<String>,
    /// When that was, in milliseconds since 1970.
    pub at: Option<f64>,
    /// What kind of change it was, for one that can go on.
    pub joins: Option<Option<String>>,
    /// Whether the person wants to have it kept.
    pub is_kept: Option<Option<bool>>,
    /// The one that "Undo" came from when it last led here.
    pub onward: Option<Option<u64>>,
}

impl From<Change> for Otherwise {
    fn from(change: Change) -> Self {
        Self {
            theme: Some(change.theme),
            is_dark: Some(change.is_dark),
            label: Some(change.label),
            at: Some(change.at),
            joins: Some(change.joins),
            ..Self::default()
        }
    }
}

/// How soon a change has to follow one of its kind to be the same change, in milliseconds.
const SOON: f64 = 1_500.0;

/// How many moments there are at most.
const MOST: usize = 100;

/// The moment that `change` is with this `id`, made from the one that is known by `from`.
fn moment_of(change: Change, id: u64, from: Option<u64>) -> Rc<Moment> {
    let Change {
        theme,
        is_dark,
        label,
        at,
        joins,
    } = change;
    Rc::new(Moment {
        id,
        from,
        theme,
        is_dark,
        label,
        at,
        joins,
        is_kept: None,
        onward: None,
    })
}

/// The history that begins with this.
#[must_use]
pub fn begun(change: Change) -> History {
    History {
        moments: vec![moment_of(change, 1, None)],
        here: 1,
    }
}

fn with_id(history: &History, id: Option<u64>) -> Option<&Rc<Moment>> {
    let id = id?;
    history.moments.iter().find(|moment| moment.id == id)
}

/// The one that is seen. Only a history without any moment has none.
#[must_use]
pub fn here_in(history: &History) -> Option<&Rc<Moment>> {
    with_id(history, Some(history.here)).or_else(|| history.moments.first())
}

/// The first of those that led to the one that is seen.
#[must_use]
pub fn first_in(history: &History) -> Option<&Rc<Moment>> {
    let (mut first, mut from) = (here_in(history)?, before(history));
    // No way back is longer than all moments together, unless it leads round in a ring.
    for _ in 0..history.moments.len() {
        let Some(earlier) = from else { break };
        (first, from) = (earlier, with_id(history, earlier.from));
    }
    Some(first)
}

/// Whether the one that is seen is the one with this `id`, or was made from that.
#[must_use]
pub fn comes_from(history: &History, id: u64) -> bool {
    let mut moment = here_in(history);
    for _ in 0..history.moments.len() {
        match moment {
            Some(one) if one.id != id => moment = with_id(history, one.from),
            _ => break,
        }
    }
    moment.is_some_and(|one| one.id == id)
}

/// The one that "Undo" leads to.
#[must_use]
pub fn before(history: &History) -> Option<&Rc<Moment>> {
    with_id(history, here_in(history)?.from)
}

/// The one that "Redo" leads to: the one that "Undo" came from, or the newest that was made from the one that is
/// seen.
#[must_use]
pub fn after(history: &History) -> Option<&Rc<Moment>> {
    let onward = here_in(history).and_then(|here| with_id(history, here.onward));
    onward.or_else(|| history.moments.iter().rfind(|moment| moment.from == Some(history.here)))
}

/// `history` with a change of what is seen. One that goes on with the change before takes its place.
#[must_use]
pub fn added(history: &History, change: Change) -> History {
    let Some(here) = here_in(history) else {
        return with_new(history, change, None);
    };
    let is_new = change.joins.is_none() || change.joins != here.joins || change.at - here.at > SOON;
    if is_new || here.is_kept == Some(true) || after(history).is_some() {
        return with_new(history, change, Some(here.id));
    }
    with_here(history, &change.into())
}

/// `history` with a look that was made of none that is there.
#[must_use]
pub fn anew(history: &History, change: Change) -> History {
    with_new(history, change, None)
}

fn with_new(history: &History, change: Change, from: Option<u64>) -> History {
    let newest = history.moments.iter().fold(0, |most, moment| most.max(moment.id));
    let id = newest.saturating_add(1);
    let mut moments = history.moments.clone();
    moments.push(moment_of(change, id, from));
    shortened(History { moments, here: id })
}

/// `history` where the one that is seen is otherwise.
#[must_use]
pub fn with_here(history: &History, change: &Otherwise) -> History {
    let changed = |moment: &Rc<Moment>| {
        Rc::new(Moment {
            id: moment.id,
            from: moment.from,
            theme: change.theme.as_ref().unwrap_or(&moment.theme).clone(),
            is_dark: change.is_dark.unwrap_or(moment.is_dark),
            label: change.label.as_ref().unwrap_or(&moment.label).clone(),
            at: change.at.unwrap_or(moment.at),
            joins: change.joins.as_ref().unwrap_or(&moment.joins).clone(),
            is_kept: change.is_kept.unwrap_or(moment.is_kept),
            onward: change.onward.unwrap_or(moment.onward),
        })
    };
    let moments = history.moments.iter().map(|moment| {
        if moment.id == history.here {
            changed(moment)
        } else {
            Rc::clone(moment)
        }
    });
    History {
        moments: moments.collect(),
        here: history.here,
    }
}

/// `history` where the moment with this `id` is seen.
#[must_use]
pub fn went_to(history: &History, id: u64) -> History {
    if with_id(history, Some(id)).is_none() {
        return history.clone();
    }
    let there = History {
        moments: history.moments.clone(),
        here: id,
    };
    if here_in(history).is_some_and(|here| here.from == Some(id)) {
        let onward = Otherwise {
            onward: Some(Some(history.here)),
            ..Otherwise::default()
        };
        return with_here(&there, &onward);
    }
    there
}

/// `history` where the moment with this `id` is kept, or no longer.
#[must_use]
pub fn keeping(history: &History, id: u64, is_kept: bool) -> History {
    let moments = history.moments.iter().map(|moment| {
        if moment.id == id {
            Rc::new(Moment {
                is_kept: Some(is_kept),
                ..Moment::clone(moment)
            })
        } else {
            Rc::clone(moment)
        }
    });
    History {
        moments: moments.collect(),
        here: history.here,
    }
}

/// `history` without its oldest moments, where there are too many. The one that is seen stays, with the first of
/// those that led to it, and so do those that are kept.
fn shortened(mut history: History) -> History {
    while history.moments.len() > MOST {
        let first = first_in(&history);
        let goes = history.moments.iter().find(|moment| {
            let is_first = first.is_some_and(|first| Rc::ptr_eq(moment, first));
            moment.is_kept != Some(true) && !is_first && moment.id != history.here
        });
        let Some(goes) = goes.cloned() else { break };
        history.moments.retain(|moment| !Rc::ptr_eq(moment, &goes));
        for moment in &mut history.moments {
            if moment.from == Some(goes.id) {
                *moment = Rc::new(Moment {
                    from: goes.from,
                    ..Moment::clone(moment)
                });
            }
        }
    }
    history
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use crate::making::theme::plain;
    use glint_model::num::{nearest_f64, saturating_u64};

    fn change(label: &str, at: f64, joins: Option<&str>) -> Change {
        Change {
            theme: Rc::new(plain(label)),
            is_dark: false,
            label: label.to_owned(),
            at,
            joins: joins.map(str::to_owned),
        }
    }

    fn labels(history: &History) -> Vec<&str> {
        history.moments.iter().map(|moment| moment.label.as_str()).collect()
    }

    fn label_of(moment: Option<&Rc<Moment>>) -> Option<&str> {
        moment.map(|moment| moment.label.as_str())
    }

    #[test]
    fn one_goes_back_and_on_again() {
        let mut history = begun(change("First", 0.0, None));
        assert_eq!(before(&history), None);
        history = added(&added(&history, change("Red", 10.0, None)), change("Blue", 20.0, None));
        assert_eq!(label_of(before(&history)), Some("Red"));
        history = went_to(&history, before(&history).expect("a moment before").id);
        assert_eq!(label_of(here_in(&history)), Some("Red"));
        assert_eq!(label_of(after(&history)), Some("Blue"));
    }

    #[test]
    fn what_was_ahead_is_still_there_after_a_change() {
        let first = begun(change("First", 0.0, None));
        let mut history = added(&added(&first, change("Red", 10.0, None)), change("Blue", 20.0, None));
        history = added(&went_to(&history, 1), change("Green", 30.0, None));
        assert_eq!(labels(&history), ["First", "Red", "Blue", "Green"]);
        assert_eq!(label_of(before(&history)), Some("First"));
        assert_eq!(label_of(after(&went_to(&history, 1))), Some("Green"));
    }

    #[test]
    fn one_goes_on_to_where_one_went_back_from_not_to_what_is_newest() {
        let mut history = added(&begun(change("First", 0.0, None)), change("Red", 10.0, None));
        history = added(&went_to(&history, 1), change("Green", 20.0, None));
        history = went_to(&went_to(&history, 2), 1);
        assert_eq!(label_of(after(&history)), Some("Red"));
        assert_eq!(label_of(after(&went_to(&went_to(&history, 3), 1))), Some("Green"));
    }

    #[test]
    fn a_drag_is_one_change() {
        let mut history = begun(change("First", 0.0, None));
        for at in [100.0, 200.0, 1_500.0, 2_900.0] {
            history = added(&history, change(&format!("Turned {at}"), at, Some("turn")));
        }
        assert_eq!(labels(&history), ["First", "Turned 2900"]);
        assert_eq!(label_of(before(&history)), Some("First"));
        // A while later it is another one, and so is one of another kind.
        history = added(&history, change("Turned again", 9_000.0, Some("turn")));
        history = added(&history, change("Lighter", 9_100.0, Some("light")));
        assert_eq!(labels(&history), ["First", "Turned 2900", "Turned again", "Lighter"]);
    }

    #[test]
    fn the_oldest_go_but_for_the_first_and_those_that_are_kept() {
        let mut history = begun(change("First", 0.0, None));
        history = keeping(&added(&history, change("Kept", 1.0, None)), 2, true);
        for at in 2..400_u32 {
            history = added(&history, change(&at.to_string(), f64::from(at), None));
        }
        assert_eq!(history.moments.len(), 100);
        assert_eq!(labels(&history).get(..2), Some(&["First", "Kept"][..]));
        // From the newest one still gets to the first.
        let mut steps = 0;
        while let Some(id) = before(&history).map(|moment| moment.id) {
            history = went_to(&history, id);
            steps += 1;
        }
        assert_eq!(label_of(here_in(&history)), Some("First"));
        assert_eq!(steps, 99);
    }

    #[test]
    fn a_moment_is_kept_and_read_as_it_was() {
        let mut history = added(&begun(change("First", 0.0, None)), change("Turned", 1.5, Some("turn")));
        history = went_to(&keeping(&history, 2, false), 1);
        let kept: Vec<String> = history
            .moments
            .iter()
            .map(|moment| js::stringify(&moment.to_json()))
            .collect();
        let first = concat!(
            r#"{"theme":{"glint":"theme","version":1,"name":"First"},"isDark":false,"label":"First","at":0,"#,
            r#""id":1,"onward":2}"#
        );
        let turned = concat!(
            r#"{"theme":{"glint":"theme","version":1,"name":"Turned"},"isDark":false,"label":"Turned","at":1.5,"#,
            r#""joins":"turn","from":1,"id":2,"isKept":false}"#
        );
        assert_eq!(kept, [first, turned]);
        for (moment, kept) in history.moments.iter().zip(&kept) {
            let read = Moment::of_json(&serde_json::from_str(kept).expect("JSON"));
            assert_eq!(read.as_ref(), Some(&**moment));
        }
        assert_eq!(
            Moment::of_json(&serde_json::json!({ "id": 1, "label": "No look" })),
            None
        );
    }

    #[test]
    fn a_way_back_that_leads_round_in_a_ring_comes_to_an_end() {
        let mut history = added(&begun(change("First", 0.0, None)), change("Red", 10.0, None));
        history.moments[0] = Rc::new(Moment {
            from: Some(2),
            ..Moment::clone(&history.moments[0])
        });
        assert!(first_in(&history).is_some());
        assert!(!comes_from(&history, 7));
        assert!(comes_from(&history, 1));
        assert_eq!(first_in(&History::default()), None);
        assert_eq!(added(&History::default(), change("First", 0.0, None)).here, 1);
    }

    fn id_of(moment: Option<&Rc<Moment>>) -> String {
        moment.map_or_else(|| "none".to_owned(), |moment| moment.id.to_string())
    }

    /// One of the things that can be done to a history, and what there is of it afterwards.
    fn step(history: &History, throws: &mut Dice, label: &str, at: &mut f64) -> (History, String) {
        let kinds = [None, Some("turn"), Some("light")];
        let most = nearest_f64(history.moments.iter().fold(0, |most, moment| most.max(moment.id)));
        // The id of a moment, or one that no moment has.
        let any = |throws: &mut Dice| saturating_u64(throws.whole(0.0, most + 1.0));
        let what = throws.place(10);
        *at += throws.one(&[10.0, 100.0, 1_000.0, 2_000.0]);
        let next = match what {
            0..=3 => added(history, change(label, *at, throws.one(&kinds))),
            4 => anew(history, change(label, *at, throws.one(&kinds))),
            5 | 6 => went_to(history, any(throws)),
            7 => {
                let id = any(throws);
                keeping(history, id, throws.does(0.7))
            }
            8 => {
                let otherwise = Otherwise {
                    is_dark: Some(throws.does(0.5)),
                    joins: Some(throws.one(&kinds).map(str::to_owned)),
                    ..Otherwise::default()
                };
                with_here(history, &otherwise)
            }
            _ => before(history).map_or_else(|| history.clone(), |back| went_to(history, back.id)),
        };
        let asked = any(throws);
        let all: Vec<String> = next
            .moments
            .iter()
            .map(|moment| js::stringify(&moment.to_json()))
            .collect();
        let bytes: usize = all.iter().map(String::len).sum();
        let (here, first) = (id_of(here_in(&next)), id_of(first_in(&next)));
        let (back, on) = (id_of(before(&next)), id_of(after(&next)));
        let (count, comes) = (next.moments.len(), comes_from(&next, asked));
        let fingerprint = hash_of(&all.join("\n"));
        let line = format!(
            "{what} {} {count} {here} {first} {back} {on} {asked} {comes} {bytes} {fingerprint}",
            next.here
        );
        (next, line)
    }

    #[test]
    fn a_history_goes_as_the_script_has_it() {
        let gold = include_str!("gold/basey_history.txt").trim().replace("\r\n", "\n");
        let mut wanted = gold.lines();
        let mut throws = dice(5.0);
        let mut at = 0.0;
        let mut history = begun(change("First", at, None));
        for number in 0..1500 {
            let (next, line) = step(&history, &mut throws, &format!("Step {number}"), &mut at);
            history = next;
            assert_eq!(Some(line.as_str()), wanted.next(), "step {number}");
            // Now and then all of it, as the script keeps it: each moment is read as the one that it is here.
            if number % 300 == 7 {
                let kept: Vec<Json> = serde_json::from_str(wanted.next().expect("the moments")).expect("JSON");
                let read: Vec<Option<Moment>> = kept.iter().map(Moment::of_json).collect();
                let own = history.moments.iter().map(|moment| Some(Moment::clone(moment)));
                assert_eq!(read, own.collect::<Vec<_>>(), "step {number}");
            }
        }
        assert_eq!(wanted.next(), None);
    }
}
