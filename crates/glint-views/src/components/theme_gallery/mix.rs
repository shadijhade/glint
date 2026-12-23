//! What is taken of a theme: all of it, or only some of its parts. A part can be another theme's instead, or stay as it
//! is now.

use super::works::{Looks, Work};
use glint_model::style::{Part, Parts, ThemeFile};

/// What is taken of a theme.
#[derive(Clone, Debug)]
pub(super) struct Mix {
    parts: Parts,
    /// The parts that are another theme's, with that one.
    others: Vec<(Part, Work)>,
}

impl Default for Mix {
    /// All of it.
    fn default() -> Self {
        Self {
            parts: Parts::ALL,
            others: Vec::new(),
        }
    }
}

impl Mix {
    /// Whether it is the theme, as it was made.
    pub(super) fn is_all(&self) -> bool {
        self.parts == Parts::ALL && self.others.is_empty()
    }

    /// Whether `part` doesn't stay as it is now.
    pub(super) fn takes(&self, part: Part) -> bool {
        self.parts.has(part) || self.from(part).is_some()
    }

    /// The other theme that `part` is taken from.
    pub(super) fn from(&self, part: Part) -> Option<&Work> {
        let from = self.others.iter().find(|(other, _)| *other == part);
        from.map(|(_, work)| work)
    }

    /// `part` is the theme's own, or stays as it is now.
    pub(super) fn take(&mut self, part: Part, takes: bool) {
        self.others.retain(|(other, _)| *other != part);
        self.parts = self.parts.with(part, takes);
    }

    /// `part` is the one that `other` has.
    pub(super) fn take_from(&mut self, part: Part, other: Work) {
        self.take(part, false);
        self.others.push((part, other));
    }

    /// The themes that parts are taken from.
    pub(super) fn others_mut(&mut self) -> impl Iterator<Item = &mut Work> {
        self.others.iter_mut().map(|(_, work)| work)
    }

    /// The themes, each once, that parts are taken from which can have drawings. `own` is the one that is mixed.
    pub(super) fn drawn_from(&self, own: &Work) -> Vec<Work> {
        let mut works: Vec<Work> = Vec::new();
        for part in Part::ALL.iter().copied().filter(|part| part.has_drawings()) {
            let from = self.from(part).or_else(|| self.parts.has(part).then_some(own));
            if let Some(from) = from
                && !works.iter().any(|work| work.key() == from.key())
            {
                works.push(from.clone());
            }
        }
        works
    }

    /// `theme` mixed so, over the look there is `now`.
    pub(super) fn made(&self, theme: &ThemeFile, now: &ThemeFile, looks: &Looks) -> ThemeFile {
        let others: Vec<_> = self
            .others
            .iter()
            .map(|(part, work)| (*part, looks.theme(work)))
            .collect();
        let others = others.iter().map(|(part, theme)| (*part, theme.as_ref()));
        theme.mixed(now, self.parts, others)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_the_themes_anothers_or_as_it_is_now() {
        let mut mix = Mix::default();
        assert!(mix.is_all() && mix.takes(Part::Text));
        mix.take(Part::Text, false);
        assert!(!mix.is_all() && !mix.takes(Part::Text));
        let theme = |name: &str, font: &str| ThemeFile {
            name: name.to_owned(),
            font: font.to_owned(),
            ..ThemeFile::default()
        };
        let (own, now, other) = (theme("Own", "Arial"), theme("", "Tahoma"), theme("Other", "Georgia"));
        let looks = Looks::default();
        assert_eq!(mix.made(&own, &now, &looks).font, "Tahoma");
        mix.take_from(Part::Text, Work::saved(&other));
        assert!(mix.takes(Part::Text));
        let made = mix.made(&own, &now, &looks);
        assert_eq!((made.name.as_str(), made.font.as_str()), ("Own", "Georgia"));
        // Its fonts have no drawings, and only those that have some are waited for.
        let (own_work, other_work) = (Work::saved(&own), Work::saved(&other));
        let drawn_from = |mix: &Mix| mix.drawn_from(&own_work).iter().map(Work::key).collect::<Vec<_>>();
        assert_eq!(drawn_from(&mix), [own_work.key()]);
        mix.take_from(Part::Files, other_work.clone());
        mix.take_from(Part::Bars, other_work.clone());
        assert_eq!(drawn_from(&mix), [own_work.key(), other_work.key()]);
        for part in [Part::Files, Part::Bars] {
            mix.take(part, true);
        }
        // The theme's own again, whatever it was before.
        mix.take(Part::Text, true);
        assert!(mix.is_all());
        assert_eq!(mix.made(&own, &now, &looks).font, "Arial");
    }
}
