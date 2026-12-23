//! The person's own: the look there is now, the themes that are saved here, the favorites, and what was worn lately.

use super::poster::{Opening, Why, like_words};
use super::wall::Hanging;
use super::works::Work;
use super::{Gallery, Section};
use crate::components::studio::keep;
use crate::kit::prelude::*;
use crate::{persistence, state};
use glint_model::format;
use glint_model::store::ThemeMemory;
use glint_model::style::{Listed, ThemeFile, make};
use std::collections::HashSet;
use std::rc::Rc;

/// Where fewer than this hang beside the look there is now, a poster among them says how to come by more.
const FEW: usize = 4;

/// Which of them hang there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    All,
    Saved,
    Favorites,
    Worn,
}

/// The person's own themes, and why each is there.
pub(super) struct Own {
    pub(super) now: (ThemeFile, Option<i64>),
    pub(super) saved: Vec<Work>,
    pub(super) favorites: Vec<Work>,
    pub(super) worn: Vec<(Work, i64)>,
}

/// The look there is now, as the theme that it is where it is one of `themes` or of those saved here, and else as it is.
pub(super) fn look_now(themes: &[Listed], cx: &App) -> ThemeFile {
    let s = state::settings(cx);
    let saved = s.themes.iter().find(|theme| theme.is_on(s));
    let known = saved.or_else(|| Some(&themes.iter().find(|listed| listed.is_on(s))?.theme));
    match known {
        Some(theme) => ThemeFile {
            name: theme.name.clone(),
            author: theme.author.clone(),
            about: theme.about.clone(),
            tags: theme.tags.clone(),
            ..ThemeFile::of(s, "")
        },
        None if keep::plain().is_on(s) => ThemeFile {
            name: keep::plain().name,
            ..ThemeFile::of(s, "")
        },
        None => ThemeFile::of(s, ""),
    }
}

impl Gallery {
    /// All that is the person's.
    pub(super) fn own(&self, cx: &App) -> Own {
        let (themes, s) = (self.shelf.themes(), state::settings(cx));
        let ThemeMemory { favorites, worn, .. } = persistence::theme_memory(cx);
        let now = look_now(themes, cx);
        let since = worn
            .first()
            .filter(|last| last.name == now.name && !now.name.is_empty());
        let saved = s.themes.iter().map(Work::saved).collect();
        let liked = favorites.iter().filter_map(|file| self.shelf.place(file));
        let favorites = liked.map(|nth| Work::listed(themes, nth)).collect();
        let known = |name: &str| {
            let kept = s.themes.iter().find(|theme| theme.is_named(name)).map(Work::saved);
            kept.or_else(|| {
                let nth = themes.iter().position(|listed| listed.theme.is_named(name))?;
                Some(Work::listed(themes, nth))
            })
        };
        let lately = worn.iter().filter(|last| last.name != now.name);
        let mut there = HashSet::new();
        Own {
            now: (now.clone(), since.map(|last| last.since)),
            saved,
            favorites,
            worn: lately
                .filter_map(|last| Some((known(&last.name)?, last.since)))
                // One that was worn more than once is there since the last time.
                .filter(|(work, _)| there.insert(work.key()))
                .collect(),
        }
    }

    /// The person's own on the wall: the look there is now hangs open. The way home is among them: Glint as it comes.
    pub(super) fn yours(&self, cx: &App) -> Hanging {
        let Own {
            now: (now, since),
            saved,
            favorites,
            worn,
        } = self.own(cx);
        let kind = self.kind;
        let some = |of: Kind| kind == Kind::All || kind == of;
        let mut others: Vec<(Work, Why)> = Vec::new();
        let mut hang = |work: Work, why: Why| {
            if !others.iter().any(|(there, _)| there.key() == work.key()) {
                others.push((work, why));
            }
        };
        if some(Kind::Saved) {
            for work in saved {
                hang(work, Why::Saved);
            }
        }
        if some(Kind::Favorites) {
            for work in favorites {
                hang(work, Why::Favorite);
            }
        }
        if some(Kind::Worn) {
            for (work, since) in worn {
                hang(work, Why::Worn(since));
            }
        }
        let home = keep::plain();
        if kind == Kind::All && !home.is_on(state::settings(cx)) {
            hang(Work::Here(Rc::new(home), "home:".into()), Why::Saved);
        }
        let words = make::telling(&self.sought.typed);
        others.retain(|(work, _)| work.theme().has(&words));
        let all = words.is_empty() && kind == Kind::All;
        if all && others.len() < FEW {
            others.extend(self.invites.iter().cloned().map(|work| (work, Why::Invites)));
        }
        let open = all.then(|| (Work::worn(now), Opening::Now(since)));
        Hanging { open, others }
    }

    /// Whether the community's theme `work` is one of the favorites.
    pub(super) fn is_favorite(&self, work: &Work) -> bool {
        !work.file().is_empty() && self.liked.iter().any(|file| file == work.file())
    }

    /// Makes `work` a favorite, or no longer one.
    pub(super) fn like(&mut self, work: &Work, cx: &mut Context<Self>) {
        let file = work.file().to_owned();
        let hang = |this: &Self, cx: &App| {
            let is_seen = this.section == Section::Yours && this.room.is_none();
            is_seen.then(|| this.works(cx).iter().map(Work::key).collect::<Vec<_>>())
        };
        let before = hang(self, cx);
        persistence::change_theme_memory(cx, |memory| memory.toggle_favorite(&file));
        self.liked = persistence::theme_memory(cx).favorites;
        if hang(self, cx) != before {
            self.presses.begin_anew();
        }
        cx.notify();
    }

    /// What a press of the heart of `work` does.
    pub(super) fn like_words(&self, work: &Work) -> SharedString {
        like_words(self.is_favorite(work))
    }

    /// Saves the look there is now among the person's own.
    pub(super) fn save_look(&mut self, cx: &mut Context<Self>) {
        keep::keep(&look_now(self.shelf.themes(), cx), cx);
        self.section = Section::Yours;
        // The button goes, and another is in its place.
        self.presses.begin_anew();
        cx.notify();
    }
}

/// How long ago the day `since` was, as a date.
pub(super) fn date(since: i64) -> SharedString {
    isolate(format::format_day_number(since, crate::i18n::language()))
}
