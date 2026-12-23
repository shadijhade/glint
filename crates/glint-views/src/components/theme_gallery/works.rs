//! What hangs in the gallery: a theme of the community, one that is kept here, or one that Glint has just thought of.
//! And the looks they are drawn in.

use crate::components::miniature::Look;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::format::plural;
use glint_model::store::{Settings, Theme};
use glint_model::style::{Listed, Parts, ThemeFile};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

/// How many looks are kept made, besides those that are in sight. One is about a hundred kilobytes.
const MOST_LOOKS: usize = 96;

/// What the look there is now is known by, and what the keys begin with of those that are saved here, of those that
/// were thought of and of those mixed.
pub(super) const WORN: &str = "worn:";
const SAVED: &str = "saved:";
const MADE: &str = "made:";
const MIXED: &str = "mixed:";

/// A theme that hangs in the gallery.
#[derive(Clone, Debug)]
pub(super) enum Work {
    /// One of the community's: the list it is in, and its place there.
    Listed(Rc<[Listed]>, usize),
    /// One that is here, and what it is known by among the works.
    Here(Rc<ThemeFile>, SharedString),
}

impl Work {
    /// The `nth` of the community's `themes`.
    pub(super) fn listed(themes: &Rc<[Listed]>, nth: usize) -> Self {
        Self::Listed(themes.clone(), nth)
    }

    /// One that is saved here.
    pub(super) fn saved(theme: &ThemeFile) -> Self {
        Self::Here(Rc::new(theme.clone()), format!("{SAVED}{}", theme.name).into())
    }

    /// The look there is now.
    pub(super) fn worn(theme: ThemeFile) -> Self {
        Self::Here(Rc::new(theme), WORN.into())
    }

    /// One that was thought of here, called `key` among those.
    pub(super) fn made(theme: ThemeFile, key: impl std::fmt::Display) -> Self {
        Self::Here(Rc::new(theme), format!("{MADE}{key}").into())
    }

    /// `theme`, which is `of` that work with other parts in it: the `nth` that was made of any.
    pub(super) fn mixed(theme: ThemeFile, nth: usize, of: &Self) -> Self {
        Self::Here(Rc::new(theme), format!("{MIXED}{nth}:{}", of.key()).into())
    }

    /// What the work is known by that the one called `key` is, or was mixed of.
    pub(super) fn unmixed(key: &str) -> &str {
        let of = key.strip_prefix(MIXED).and_then(|key| key.split_once(':'));
        of.map_or(key, |(_, of)| of)
    }

    /// Whether it is the look there is now.
    pub(super) fn is_worn(&self) -> bool {
        matches!(self, Self::Here(_, key) if key == WORN)
    }

    /// Whether it is a mix.
    pub(super) fn is_mixed(&self) -> bool {
        matches!(self, Self::Here(_, key) if key.starts_with(MIXED))
    }

    /// Whether it was made in the gallery, thought of or mixed: it is gone with that, unless it is saved.
    pub(super) fn is_made(&self) -> bool {
        self.is_mixed() || matches!(self, Self::Here(_, key) if key.starts_with(MADE))
    }

    /// What it is called among the themes that are saved here, if it is one of those.
    pub(super) fn saved_name(&self) -> Option<&str> {
        match self {
            Self::Here(_, key) => key.strip_prefix(SAVED),
            Self::Listed(..) => None,
        }
    }

    /// The theme.
    pub(super) fn theme(&self) -> &ThemeFile {
        static NONE: LazyLock<ThemeFile> = LazyLock::new(ThemeFile::default);
        match self {
            Self::Listed(themes, nth) => themes.get(*nth).map_or(&*NONE, |listed| &listed.theme),
            Self::Here(theme, _) => theme,
        }
    }

    /// What the community's list says of it.
    pub(super) fn entry(&self) -> Option<&Listed> {
        match self {
            Self::Listed(themes, nth) => themes.get(*nth),
            Self::Here(..) => None,
        }
    }

    /// How often it was kept, in all and lately. None before anybody did, and for one that isn't in the community's list.
    pub(super) fn downloads(&self) -> Option<SharedString> {
        let listed = self.entry().filter(|listed| listed.downloads > 0)?;
        let all = plural(usize::try_from(listed.downloads).unwrap_or(usize::MAX), "download");
        Some(if listed.week > 0 {
            t!("{downloads}, {n} this week", downloads = all, n = listed.week)
        } else {
            all.into()
        })
    }

    /// The name of its file in the community's list. Empty for any other.
    pub(super) fn file(&self) -> &str {
        self.entry().map_or("", |listed| &listed.file)
    }

    /// What it is known by: no two have the same.
    pub(super) fn key(&self) -> SharedString {
        match self {
            Self::Listed(themes, nth) => match themes.get(*nth) {
                Some(listed) if !listed.file.is_empty() => listed.file.clone().into(),
                _ => format!("listed:{nth}").into(),
            },
            Self::Here(_, key) => key.clone(),
        }
    }

    /// Whether `settings` look like it.
    pub(super) fn is_on(&self, settings: &Settings) -> bool {
        self.entry()
            .map_or_else(|| self.theme().is_on(settings), |listed| listed.is_on(settings))
    }

    /// The modes it is made for.
    pub(super) fn modes(&self) -> Modes {
        match self.theme().mode {
            Some(Theme::Light) => Modes::Light,
            Some(Theme::Dark) => Modes::Dark,
            Some(Theme::System) | None => Modes::Both,
        }
    }
}

/// The modes a theme is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Modes {
    Light,
    Dark,
    Both,
}

impl Modes {
    /// Whether it is shown in the dark, where only one of the two can be. `now`: whether the window is.
    pub(super) const fn dark(self, now: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::Both => now,
        }
    }
}

/// Themes with all their drawings, by what they are known by.
pub(super) type Whole = HashMap<SharedString, Rc<ThemeFile>>;

/// The looks that were drawn in lately.
#[derive(Default)]
pub(super) struct Looks {
    /// Each with the last frame it was in.
    made: HashMap<(SharedString, bool), (Look, u64)>,
    /// Counts the frames.
    frame: u64,
    /// The themes the list left the drawings out of, with them.
    whole: Whole,
    /// The parts each says anything of.
    parts: HashMap<SharedString, Parts>,
    /// Windows' accent color as those here were made with it.
    accent: Option<Hsla>,
}

impl Looks {
    /// These, with all the drawings of the themes in `whole` from the start.
    pub(super) fn with(whole: Whole) -> Self {
        Self {
            whole,
            ..Self::default()
        }
    }

    /// The themes the list left the drawings out of, as far as they are here.
    pub(super) const fn whole(&self) -> &Whole {
        &self.whole
    }

    /// Another frame begins. What was in the last one stays made, however much that is, unless Windows has another
    /// accent color.
    pub(super) fn begin(&mut self, cx: &App) {
        self.frame += 1;
        let accent = theme::windows_accent(cx);
        if self.accent != accent {
            self.accent = accent;
            self.forget_here();
        }
    }

    /// The look of `work`, in the dark or in the light.
    pub(super) fn of(&mut self, work: &Work, dark: bool, cx: &mut App) -> Look {
        let key = (work.key(), dark);
        if let Some((look, last)) = self.made.get_mut(&key) {
            *last = self.frame;
            return look.clone();
        }
        let look = match self.whole.get(&key.0) {
            Some(whole) => Look::of(whole, dark, cx),
            None if work.is_worn() => Look::worn(work.theme(), dark, cx),
            None => Look::of(work.theme(), dark, cx),
        };
        if self.made.len() >= MOST_LOOKS {
            let frame = self.frame;
            self.made.retain(|_, (_, last)| *last + 1 >= frame);
        }
        self.made.insert(key, (look.clone(), self.frame));
        look
    }

    /// The look there is now, in the dark or in the light.
    pub(super) fn now(&mut self, dark: bool, cx: &mut App) -> Look {
        let key = SharedString::new_static("worn:as-it-is");
        if let Some((look, last)) = self.made.get_mut(&(key.clone(), dark)) {
            *last = self.frame;
            return look.clone();
        }
        let settings = state::settings(cx).clone();
        let look = Look::of_settings(&settings, crate::t!("As it is now"), dark, cx);
        self.made.insert((key, dark), (look.clone(), self.frame));
        look
    }

    /// The parts that `work` says anything of.
    pub(super) fn parts(&mut self, work: &Work) -> Parts {
        let key = work.key();
        if let Some(parts) = self.parts.get(&key) {
            return *parts;
        }
        let parts = self.theme(work).parts();
        self.parts.insert(key, parts);
        parts
    }

    /// The theme of `work` with all its drawings, as far as they are here.
    pub(super) fn theme(&self, work: &Work) -> Rc<ThemeFile> {
        match (self.whole.get(&work.key()), work) {
            (Some(whole), _) => whole.clone(),
            (None, Work::Here(theme, _)) => theme.clone(),
            (None, Work::Listed(..)) => Rc::new(work.theme().clone()),
        }
    }

    /// Whether the list left the drawings of `work` out, and they aren't here yet.
    pub(super) fn lacks(&self, work: &Work) -> bool {
        work.entry().is_some_and(|listed| listed.partial) && !self.whole.contains_key(&work.key())
    }

    /// `work` is drawn as `theme` from now on, which has all of it.
    pub(super) fn is_whole(&mut self, work: &Work, theme: ThemeFile) {
        let key = work.key();
        self.made.retain(|(made, _), _| *made != key);
        self.parts.remove(&key);
        self.whole.insert(key, Rc::new(theme));
    }

    /// Forgets all that was made of a theme of the `old` list that isn't in the `new` one, or is another there.
    pub(super) fn forget_changed(&mut self, old: &[Listed], new: &[Listed]) {
        let new: HashMap<&str, &ThemeFile> = new.iter().map(|one| (one.file.as_str(), &one.theme)).collect();
        let is_another = |one: &&Listed| new.get(one.file.as_str()).is_none_or(|theme| **theme != one.theme);
        let changed: HashSet<&str> = old.iter().filter(is_another).map(|one| one.file.as_str()).collect();
        // One without a file is known by its place, which is another's now.
        let is_gone = |key: &SharedString| key.starts_with("listed:") || changed.contains(key.as_ref());
        self.made.retain(|(key, _), _| !is_gone(key));
        self.parts.retain(|key, _| !is_gone(key));
        self.whole.retain(|key, _| !is_gone(key));
    }

    /// Forgets the looks of what was thought of, once others are there.
    pub(super) fn forget_made(&mut self) {
        self.made.retain(|(key, _), _| !key.starts_with(MADE));
        self.parts.retain(|key, _| !key.starts_with(MADE));
    }

    /// Forgets the looks of what is here, which may have changed: what is saved, and the look there is.
    pub(super) fn forget_here(&mut self) {
        let is_here = |key: &SharedString| key.starts_with(SAVED) || key.starts_with(WORN);
        self.made.retain(|(key, _), _| !is_here(key));
        self.parts.retain(|key, _| !is_here(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn what_is_in_sight_stays_made_however_much_it_is(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            let works: Vec<Work> = (0..MOST_LOOKS + 24)
                .map(|nth| Work::made(ThemeFile::default(), nth))
                .collect();
            let mut looks = Looks::default();
            for _ in 0..3 {
                looks.begin(cx);
                for work in &works {
                    looks.of(work, true, cx);
                }
                assert_eq!(looks.made.len(), works.len());
            }
            // Fewer are in sight, and then others: what was out of sight goes.
            for _ in 0..2 {
                looks.begin(cx);
                looks.of(&works[0], true, cx);
            }
            looks.of(&works[0], false, cx);
            assert_eq!(looks.made.len(), 2);
        });
    }

    #[gpui_kit::test]
    fn what_is_here_is_made_anew_once_windows_has_another_accent(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            let theme = ThemeFile::default;
            let works = [Work::worn(theme()), Work::saved(&theme()), Work::made(theme(), 0)];
            let mut looks = Looks::default();
            looks.begin(cx);
            for work in &works {
                looks.of(work, true, cx);
            }
            looks.begin(cx);
            assert_eq!(looks.made.len(), 3);
            looks.accent = Some(theme::tokens(cx).primary);
            looks.begin(cx);
            let left: Vec<SharedString> = looks.made.into_keys().map(|(key, _)| key).collect();
            assert_eq!(left, [works[2].key()]);
        });
    }

    #[test]
    fn only_what_changed_in_the_list_is_forgotten() {
        let listed = |file: &str, name: &str| Listed {
            file: file.to_owned(),
            theme: ThemeFile {
                name: name.to_owned(),
                ..ThemeFile::default()
            },
            ..Listed::default()
        };
        let old = [listed("a.json", "A"), listed("b.json", "B"), listed("c.json", "C")];
        let mut counted = listed("a.json", "A");
        counted.downloads = 7;
        let whole = old.iter().map(|one| (one.file.clone().into(), Rc::default()));
        let mut looks = Looks::with(whole.collect());
        looks.forget_changed(&old, &[listed("c.json", "Other"), counted]);
        let left: Vec<&str> = looks.whole.keys().map(AsRef::as_ref).collect();
        assert_eq!(left, ["a.json"]);
    }
}
