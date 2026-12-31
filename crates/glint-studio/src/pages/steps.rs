//! All looks that there were. One goes through them as through a film, has any of them again, keeps the best, and sees
//! any two beside each other.

use super::alone::alone;
use super::shelf::bytes_of;
use super::studio::{Side, Studio};
use super::work::Work;
use crate::does;
use crate::making::history::Moment;
use crate::making::ribbon::{bar_at, ribbon_of};
use crate::sdk::looks::{self, Shows};
use crate::sdk::now::app;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::{Picture, Seen};
use crate::sdk::run;
use crate::t;
use glint_model::format::{Dated, dated, in_order};
use glint_model::i18n;
use glint_model::num::saturating_i64;
use std::cell::Cell;
use std::rc::Rc;

/// How many looks there are to see at first, and how many more each time.
const MANY: usize = 12;

/// How many bytes they can have together: a page has 8 MB at most, and those that are compared are on it once more.
const MOST: usize = 6 << 20;

/// Some days, in milliseconds.
const DAYS: i64 = 3 * 86_400_000;

/// The page of all looks.
pub struct Steps {
    work: Work,
    /// The one that the others are compared with: the first, as long as the person takes no other.
    base: Cell<u64>,
    many: Cell<usize>,
}

/// The page of all looks.
#[must_use]
pub fn steps(studio: &Studio) -> Rc<Steps> {
    let work = studio.work().clone();
    Rc::new(Steps {
        base: Cell::new(work.first().id),
        many: Cell::new(MANY),
        work,
    })
}

fn seen(moment: &Moment) -> Seen {
    looks::picture(&moment.theme, moment.is_dark, Shows::List)
}

/// When a look was there. For one of today that is only the time.
fn when_was(moment: &Moment) -> String {
    let [at, now] = [moment.at, run::date()].map(saturating_i64);
    let when = match dated(at, now) {
        Some(Dated::Yesterday(_)) => dated(at, at + DAYS),
        other => other,
    };
    match when {
        Some(Dated::Today(text) | Dated::Yesterday(text) | Dated::Other(text)) => in_order(text, i18n::current()),
        None => String::new(),
    }
}

impl Steps {
    fn with_id(&self, id: u64) -> Option<Rc<Moment>> {
        let history = self.work.history();
        history.moments.iter().find(|moment| moment.id == id).cloned()
    }

    /// The two looks beside each other, and what they are.
    fn comparing(&self, now: &Moment) -> Vec<Block> {
        let was = self.with_id(self.base.get()).unwrap_or_else(|| self.work.first());
        if was.id == now.id {
            return vec![
                ui::picture(seen(now), now.label.clone()).into(),
                ui::text(t!("Choose another look to see it beside this one")),
            ];
        }
        // Two of the same name are told apart by when they were there.
        let [one, other] = [&*was, now].map(|one| {
            if was.label == now.label {
                when_was(one)
            } else {
                one.label.clone()
            }
        });
        let words = t!("From “{one}” to “{other}”", one = one, other = other);
        vec![ui::compare(seen(&was), seen(now), words.clone()), ui::plain(&words)]
    }

    /// The ribbon: who draws over it goes through all looks.
    fn ribbon(&self) -> Block {
        let (work, history, is_from_right) = (&self.work, self.work.history(), app().is_right_to_left);
        let drawn = ribbon_of(&history.moments, history.here, &work.seen(), is_from_right);
        ui::picture(Picture::of_bytes(drawn.into_bytes()), t!("All looks in a row"))
            .id("ribbon")
            .on_draw(does!(
                [work, history] | drawn | {
                    let Some((across, _)) = drawn.line.last() else {
                        return Ok(());
                    };
                    let at = bar_at(*across, history.moments.len(), is_from_right);
                    match history.moments.get(at) {
                        Some(moment) if moment.id != work.history().here => work.go_to(Some(moment.id)).await,
                        _ => Ok(()),
                    }
                }
            ))
            .into()
    }

    /// When a look was there, and which it was made from where that isn't the one before it.
    fn detail_of(&self, moment: &Moment, before: Option<&Rc<Moment>>) -> String {
        let parent = moment.from.and_then(|from| self.with_id(from));
        match parent {
            Some(parent) if before.is_none_or(|before| before.id != parent.id) => {
                t!("{time}, from “{name}”", time = when_was(moment), name = parent.label)
            }
            _ => when_was(moment),
        }
    }

    fn tiles(self: &Rc<Self>, id: &str, moments: Vec<Rc<Moment>>, now: &Rc<Moment>) -> Block {
        let (me, work, history) = (self, &self.work, self.work.history());
        let before = |moment: &Rc<Moment>| {
            let at = history.moments.iter().position(|one| one.id == moment.id)?;
            history.moments.get(at.checked_sub(1)?)
        };
        let tiles = ui::tiles(moments)
            .id(id)
            .size("medium")
            .pick(Pick::One)
            .picked(|moment| moment.id == now.id)
            .picture(|moment| seen(moment))
            .title(|moment| moment.label.clone())
            .detail(|moment| self.detail_of(moment, before(moment)))
            .on_change(does!([work] |moments: Vec<Rc<Moment>>| {
                work.go_to(moments.first().map(|moment| moment.id)).await
            }))
            .entry(
                t!("Keep it"),
                Some("pin"),
                |moment| moment.is_kept != Some(true),
                does!([work] |moment: Rc<Moment>| {
                    work.keep(moment.id, true);
                    Ok(())
                }),
            )
            .entry(
                t!("No longer keep it"),
                Some("pin-off"),
                |moment| moment.is_kept == Some(true),
                does!([work] |moment: Rc<Moment>| {
                    work.keep(moment.id, false);
                    Ok(())
                }),
            )
            .entry(
                t!("Compare others with it"),
                Some("columns-2"),
                |moment| moment.id != self.base.get(),
                does!([me] |moment: Rc<Moment>| {
                    me.base.set(moment.id);
                    Ok(())
                }),
            );
        alone(tiles, work, |moment| &moment.theme, || {}).into()
    }
}

impl Side for Steps {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let history = self.work.history();
        let now = self.with_id(history.here).unwrap_or_else(|| self.work.first());
        let all: Vec<Rc<Moment>> = history.moments.iter().rev().cloned().collect();
        if all.len() == 1 {
            return vec![
                ui::picture(seen(&now), now.label.clone()).into(),
                ui::text(t!("Every look you try is kept here, so you can come back to it")),
            ];
        }
        let (kept, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|moment| moment.is_kept == Some(true));
        let mut left = Some(MOST);
        let mut fits = |moment: &Rc<Moment>| {
            left = left.and_then(|left| left.checked_sub(bytes_of(moment)));
            left.is_some()
        };
        let (many, is_kept, is_other) = (self.many.get(), !kept.is_empty(), !others.is_empty());
        let has_more = others.len() > many;
        let best: Vec<_> = kept.into_iter().filter(&mut fits).collect();
        let latest: Vec<_> = others.into_iter().take(many).filter(&mut fits).collect();
        let is_full = latest.len() == many;
        let (me, work, is_now_kept) = (&self, &self.work, now.is_kept == Some(true));
        let (label, icon) = if is_now_kept {
            (t!("Kept"), "check")
        } else {
            (t!("Keep it"), "pin")
        };
        let id = now.id;
        vec![
            self.comparing(&now).into(),
            self.ribbon(),
            ui::button(
                label,
                does!(
                    [work] || {
                        work.keep(id, !is_now_kept);
                        Ok(())
                    }
                ),
            )
            .icon(icon)
            .into(),
            ui::button(
                t!("Compare others with it"),
                does!(
                    [me] || {
                        me.base.set(id);
                        Ok(())
                    }
                ),
            )
            .icon("columns-2")
            .off(self.base.get() == id)
            .into(),
            is_kept
                .then(|| vec![ui::text(format!("### {}", t!("Kept"))), self.tiles("kept", best, &now)])
                .into(),
            (is_kept && is_other)
                .then(|| ui::text(format!("### {}", t!("All others"))))
                .into(),
            self.tiles("steps", latest, &now),
            (has_more && is_full)
                .then(|| {
                    let more = does!(
                        [me] || {
                            me.many.set(me.many.get() + MANY);
                            Ok(())
                        }
                    );
                    vec![
                        ui::button(t!("Earlier ones"), more).icon("chevron-down").into(),
                        ui::text(t!(
                            "After 100 looks the oldest ones go, but never the first one or those you keep"
                        )),
                    ]
                })
                .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{Theme, plain, with_colors, with_style};
    use crate::pages::begun::{begun, called};
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::{Value as Json, json};

    /// Looks of which each differs from the one before it in something else, as one goes on with the same change.
    fn three() -> [Theme; 3] {
        let reef = called(
            "Reef",
            &with_colors(&plain(""), false, [("accent", Some("#1c7f8a".into()))]),
        );
        let moss = called("Moss", &with_style(&reef, [("corners", Some(json!("round")))]));
        let plum = called("Plum", &with_style(&moss, [("icons", Some(json!("line")))]));
        [reef, moss, plum]
    }

    /// All steps after these looks were worn, one after another.
    fn steps_of(themes: &[Theme]) -> (Window, Page) {
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        for theme in themes {
            window.wear(theme, None);
        }
        page.press("All steps");
        (window, page)
    }

    #[test]
    fn a_look_is_beside_the_first_one_until_another_is_taken_for_that() {
        let (_, page) = steps_of(&three());
        assert!(page.says("From “As it was” to “Plum”"));
        page.list("steps").tick(2);
        page.press("Compare others with it");
        page.list("steps").tick(1);
        assert!(page.says("From “Reef” to “Moss”"));
    }

    #[test]
    fn who_draws_over_the_row_of_all_looks_goes_through_them() {
        let (window, page) = steps_of(&three());
        page.draw(&[(0.05, 0.5)]);
        assert_eq!(window.at("/style/light/accent"), Json::Null);
        page.draw(&[(0.05, 0.5), (0.3, 0.5), (0.6, 0.5)]);
        assert_eq!(window.at("/style/corners"), "round");
        assert_eq!(window.at("/style/icons"), Json::Null);
    }

    #[test]
    fn what_is_kept_stands_before_all_others() {
        let (_, page) = steps_of(&three());
        page.list("steps").tick(2);
        page.press("Keep it");
        assert_eq!(page.titles(), ["Reef"]);
        page.press("Kept");
        assert_eq!(page.titles(), ["Plum", "Moss", "Reef", "As it was"]);
    }

    #[test]
    fn a_right_click_keeps_a_look_and_compares_others_with_it_while_another_one_is_on() {
        let (window, page) = steps_of(&three());
        let has = |list: &str, number: usize, entry: &str| page.list(list).menu(number).iter().any(|one| one == entry);
        assert!(!has("steps", 2, "No longer keep it"));
        page.list("steps").choose("Keep it", 2);
        assert_eq!(page.list("kept").titles(), ["Reef"]);
        page.list("kept").choose("Compare others with it", 0);
        assert!(page.says("From “Reef” to “Plum”"));
        assert!(!has("kept", 0, "Compare others with it"));
        page.list("kept").choose("Only its shapes", 0);
        assert_eq!(window.at("/style/corners"), Json::Null);
        assert_eq!(window.at("/style/icons"), "line");
        page.list("kept").choose("No longer keep it", 0);
        assert!(!page.says("### Kept"));
    }

    #[test]
    fn a_look_says_what_it_was_made_from_where_that_isnt_the_one_before_it() {
        let [reef, moss, plum] = three();
        let (window, page) = begun(Look::default(), Some(Tab::Files));
        window.wear(&reef, None);
        window.wear(&moss, None);
        page.press("Undo");
        window.wear(&plum, None);
        page.press("All steps");
        let tiles = page.list("steps").tiles();
        let details: Vec<&str> = tiles.iter().filter_map(|tile| tile["detail"].as_str()).collect();
        assert_eq!(details.len(), 4);
        assert!(details[0].ends_with("from “Reef”"), "{details:?}");
        assert!(
            details[1..].iter().all(|detail| !detail.contains("from")),
            "{details:?}"
        );
    }
}
