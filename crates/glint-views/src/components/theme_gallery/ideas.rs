//! The looks that Glint thinks up itself: by chance, or of what is typed and chosen. None of them was there before, and
//! none comes again.

use super::works::Work;
use super::{Gallery, Section};
use crate::components::studio::keep;
use crate::kit::prelude::*;
use crate::t;
use glint_model::style::make::{self, Asked};
use glint_model::style::{Shade, Sought, ThemeFile};
use std::rc::Rc;
use std::time::Duration;

/// How many are thought of at once: one that hangs open, and those round it.
const AT_ONCE: usize = 13;
/// How long nothing more is typed before they are thought of.
const PAUSE: Duration = Duration::from_millis(260);

/// The ideas that hang there.
#[derive(Default)]
pub(super) struct Ideas {
    pub(super) works: Rc<[Work]>,
    /// What they were thought of from.
    of: Option<Sought>,
    /// The next ones are on their way.
    pub(super) thinking: Option<Task<()>>,
}

/// What is `sought`, in words that the maker of themes understands.
fn words_of(sought: &Sought) -> String {
    let words = [
        Some(sought.typed.trim()),
        sought.tag.as_deref(),
        sought.shade.map(Shade::name),
    ];
    let words: Vec<&str> = words.into_iter().flatten().filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// What is `sought` with those `words`, as the maker of themes is asked for it.
const fn asked<'a>(sought: &Sought, words: &'a str) -> Asked<'a> {
    Asked {
        words,
        dark: sought.dark,
        moves: sought.moves,
    }
}

/// So `many` themes that answer what is `sought`, thrown with `seed`, each with a name of its own. Where none can be of a
/// color as well as of the words, the words are what counts.
fn think(sought: &Sought, seed: u64, many: usize) -> Vec<ThemeFile> {
    let words = words_of(sought);
    let asked = asked(sought, &words);
    let is_of_it = |theme: &ThemeFile| sought.shade.is_none_or(|shade| theme.shades().contains(&shade));
    let mut themes = asked.several(seed, many, is_of_it);
    if themes.len() < many {
        themes.extend(asked.several(seed.wrapping_add(1), many - themes.len(), |_| true));
    }
    make::call_apart(&mut themes, seed);
    themes
}

impl Gallery {
    /// Thinks of others, of what is sought now.
    pub(super) fn think_again(&mut self, cx: &mut Context<Self>) {
        self.think_after(Duration::ZERO, cx);
    }

    /// Thinks of some, unless those there were thought of from the same.
    pub(super) fn think_if_other(&mut self, cx: &mut Context<Self>) {
        if self.section != Section::Ideas || self.ideas.of.as_ref() == Some(&self.sought) {
            return;
        }
        let pause = if self.ideas.works.is_empty() {
            Duration::ZERO
        } else {
            PAUSE
        };
        self.think_after(pause, cx);
    }

    fn think_after(&mut self, pause: Duration, cx: &mut Context<Self>) {
        let (sought, seed) = (self.sought.clone(), keep::seed());
        let of = sought.clone();
        self.ideas.thinking = Some(cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let themes = cx.background_spawn(async move { think(&sought, seed, AT_ONCE) }).await;
            this.update(cx, |this, cx| {
                cx.notify();
                // It was taken back meanwhile, for what those that hang there are of.
                if this.sought != of {
                    this.ideas.thinking = None;
                    return;
                }
                let works = themes.into_iter().enumerate();
                let works = works.map(|(nth, theme)| Work::made(theme, format_args!("{seed}-{nth}")));
                this.ideas = Ideas {
                    works: works.collect(),
                    of: Some(of),
                    thinking: None,
                };
                this.looks.forget_made();
                if this.section == Section::Ideas {
                    this.starts_anew();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Makes the poster at the end of the community's wall, which is anybody's: what Glint thinks of for what is sought.
    pub(super) fn invite(&mut self, cx: &mut Context<Self>) {
        let words = words_of(&self.sought);
        let asked = asked(&self.sought, &words);
        let mode = match asked.dark {
            None => "",
            Some(false) => " light",
            Some(true) => " dark",
        };
        let key = format!("invite-{words}{mode}{}", if asked.moves { " moving" } else { "" });
        let theme = asked.theme(u64::try_from(self.day).unwrap_or_default());
        let theme = ThemeFile {
            // For translators: the name on a poster that has no theme yet. Whoever presses it makes one.
            name: t!("Make your own").to_string(),
            author: String::new(),
            about: t!("Glint can think of some for you. Keep the one you like, or change it in the Studio.")
                .to_string(),
            ..theme
        };
        self.invites = Some(Work::made(theme, key));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::Facts;
    use std::collections::HashSet;

    /// What is typed with those choices.
    fn sought(typed: &str, shade: Option<Shade>, dark: Option<bool>, moves: bool) -> Sought {
        Sought {
            typed: typed.to_owned(),
            shade,
            dark,
            moves,
            ..Sought::default()
        }
    }

    #[test]
    fn what_is_chosen_is_what_is_thought_of() {
        let harbor = sought(" rainy harbor ", Some(Shade::Blue), Some(true), false);
        assert_eq!(words_of(&harbor), "rainy harbor Blue");
        assert_eq!(words_of(&Sought::default()), "");
        let is_of = |theme: &ThemeFile, sought: &Sought| {
            let facts = Facts::of(theme, str::to_owned);
            let is_in_it = |dark: bool| if dark { facts.by_night } else { facts.by_day };
            sought.dark.is_none_or(is_in_it) && (!sought.moves || facts.moves_in(sought.dark))
        };
        for sought in [
            harbor,
            sought("", None, None, true),
            // Nothing falls in any theme that these words lead to, or all that they lead to are of the other mode.
            sought("", Some(Shade::Yellow), None, true),
            sought("jazz", None, None, true),
            sought("night", None, Some(false), false),
            sought("bright summer", None, Some(true), true),
        ] {
            let themes = think(&sought, 3, AT_ONCE);
            assert_eq!(themes.len(), AT_ONCE, "{sought:?}");
            assert!(themes.iter().all(|theme| is_of(theme, &sought)), "{sought:?}");
            let names: HashSet<&str> = themes.iter().map(|theme| theme.name.as_str()).collect();
            assert_eq!(names.len(), AT_ONCE, "{names:?}");
        }
        let blue = think(&sought("", Some(Shade::Blue), None, false), 4, 6);
        assert!(blue.iter().all(|theme| theme.shades().contains(&Shade::Blue)));
    }
}
