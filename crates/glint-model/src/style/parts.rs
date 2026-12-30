//! A theme taken apart: only its colors, or all of it but where the toolbar is, and the rest as it was.

use super::{Drawings, Emitter, Mote, Motif, Palette, Sticker, Style, ThemeFile, choice};
use crate::english;
use crate::store::Settings;
use serde::{Deserialize, Serialize};

choice! {
    /// A part of a look that can be taken from a theme by itself. Each is what the tab of its name has in the Studio.
    Part {
        /// The colors in the light and in the dark, and which of the two it is.
        Colors "colors" english!("Colors"),
        /// What is behind the window's parts, and what the whole window is seen through.
        Background "background" english!("Background"),
        /// Corners, lines, shadows, what the files lie on, motion, and the window's own buttons.
        Shapes "shapes" english!("Shapes"),
        /// The pictures of folders and files, their names, and the rows and tiles they are in.
        Files "files" english!("Files"),
        /// The head over the files, the toolbar, the tabs, the sidebar and the address.
        Bars "bars" english!("Header and bars"),
        /// The fonts, and how heavy text is.
        Text "text" english!("Text"),
        /// What is stuck on the window.
        Stickers "stickers" english!("Stickers"),
    } default Colors
}

/// Some of the parts of a look. None, to begin with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Parts(u8);

impl Parts {
    /// All of a look.
    pub const ALL: Self = Self((1 << Part::ALL.len()) - 1);

    /// `part` alone.
    #[must_use]
    pub const fn only(part: Part) -> Self {
        Self(1 << part as u8)
    }

    /// Whether `part` is among them.
    #[must_use]
    pub const fn has(self, part: Part) -> bool {
        self.0 & Self::only(part).0 != 0
    }

    /// These with `part` among them, or without it.
    #[must_use]
    pub const fn with(self, part: Part, there: bool) -> Self {
        let bit = Self::only(part).0;
        Self(if there { self.0 | bit } else { self.0 & !bit })
    }

    /// Whether there is none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Each of them, in the order they are shown in.
    pub fn iter(self) -> impl Iterator<Item = Part> {
        Part::ALL.iter().copied().filter(move |part| self.has(*part))
    }
}

impl FromIterator<Part> for Parts {
    fn from_iter<I: IntoIterator<Item = Part>>(all: I) -> Self {
        all.into_iter()
            .fold(Self::default(), |parts, part| parts.with(part, true))
    }
}

impl ThemeFile {
    /// `parts` of this theme, and all the rest as `base` has it. It is called what this one is.
    #[must_use]
    pub fn over(&self, base: &Self, parts: Parts) -> Self {
        let of = |part| if parts.has(part) { self } else { base };
        let (files, text) = (of(Part::Files), of(Part::Text));
        Self {
            name: self.name.clone(),
            author: self.author.clone(),
            about: self.about.clone(),
            tags: self.tags.clone(),
            // A theme that names none leaves it as it is.
            mode: of(Part::Colors).mode.or(base.mode),
            backdrop: of(Part::Background).backdrop.or(base.backdrop),
            font: text.font.clone(),
            head_font: text.head_font.clone(),
            code_font: text.code_font.clone(),
            number_font: text.number_font.clone(),
            text_weight: text.text_weight,
            stripes: files.stripes,
            style: self.style.over(&base.style, parts),
        }
    }

    /// `parts` of this theme, each of `others` in the part that is named with it, and all the rest as `base` has it. It is
    /// called what this one is.
    #[must_use]
    pub fn mixed<'a>(&self, base: &Self, parts: Parts, others: impl IntoIterator<Item = (Part, &'a Self)>) -> Self {
        let made = self.over(base, parts);
        let mixed = others
            .into_iter()
            .fold(made, |made, (part, other)| other.over(&made, Parts::only(part)));
        Self {
            name: self.name.clone(),
            author: self.author.clone(),
            about: self.about.clone(),
            tags: self.tags.clone(),
            ..mixed
        }
    }

    /// Whether `settings` look as it says in `parts` of it, whatever the others are.
    #[must_use]
    pub fn is_on_in(&self, settings: &Settings, parts: Parts) -> bool {
        self.over(&Self::of(settings, ""), parts).is_on(settings)
    }

    /// The parts it says anything of. In the others it is as Glint comes.
    #[must_use]
    pub fn parts(&self) -> Parts {
        let plain = Settings::default();
        let says = |part: &Part| !self.is_on_in(&plain, Parts::only(*part));
        Part::ALL.iter().copied().filter(says).collect()
    }
}

impl Style {
    /// [`ThemeFile::over`] for all that a style has.
    fn over(&self, base: &Self, parts: Parts) -> Self {
        let of = |part| if parts.has(part) { self } else { base };
        let (colors, behind, shapes) = (of(Part::Colors), of(Part::Background), of(Part::Shapes));
        let (files, bars, stuck) = (of(Part::Files), of(Part::Bars), of(Part::Stickers));
        let own = |style: &Self, there: bool| {
            let all = style
                .drawings
                .iter()
                .filter(|(name, _)| parts.has(Part::of_drawing(name)) == there);
            all.map(|(name, drawing)| (name.into(), drawing.clone()))
                .collect::<Vec<_>>()
        };
        let mut drawings: Drawings = own(self, true).into_iter().chain(own(base, false)).collect();
        // A sign can be one of the drawings, which are those of another theme by now.
        let folder_sign = files.folder_sign.as_ref();
        let folder_sign = folder_sign.map(|sign| drawings.take_in(sign, &files.drawings));
        let emblem = bars.emblem.as_ref().map(|sign| drawings.take_in(sign, &bars.drawings));
        let stickers = stuck.stickers.iter().map(|sticker| Sticker {
            draw: drawings.take_in(&sticker.draw, &stuck.drawings),
            frames: {
                let frames = sticker.frames.iter();
                frames.map(|frame| drawings.take_in(frame, &stuck.drawings)).collect()
            },
            ..sticker.clone()
        });
        let stickers = stickers.collect();
        // What falls can be one of the drawings too, and so can what a place has behind its head.
        let shed = |drawings: &mut Drawings, emitter: &Emitter| {
            let draw = match &emitter.draw {
                Mote::Motif(motif) => Mote::Motif(drawings.take_in(motif, &behind.drawings)),
                speck @ Mote::Speck(_) => speck.clone(),
            };
            Emitter {
                draw,
                ..emitter.clone()
            }
        };
        let emitters = behind.emitters.iter().map(|emitter| shed(&mut drawings, emitter));
        let emitters = emitters.collect();
        let moods =
            behind.moods.with_drawings(
                |name| match drawings.take_in(&Motif::Own(name.into()), &behind.drawings) {
                    Motif::Own(name) => name,
                    _ => name.into(),
                },
            );
        let apart = self.apart.over(&base.apart, parts);
        let apart = apart.with_signs(|sign, part| drawings.take_in(sign, &of(part).drawings));
        Self {
            light: colors.light.before(&behind.light),
            dark: colors.dark.before(&behind.dark),
            accent: colors.accent,
            glow: behind.glow,
            texture: behind.texture,
            scene: behind.scene,
            sky: behind.sky,
            film: behind.film,
            mirrors: behind.mirrors,
            corners: shapes.corners,
            round: shapes.round,
            lines: shapes.lines,
            depth: shapes.depth,
            glass: shapes.glass,
            sheet: shapes.sheet,
            motion: shapes.motion,
            buttons: shapes.buttons,
            marks: files.marks,
            rows: files.rows,
            tiles: files.tiles,
            drawn: files.drawn,
            folder_sign,
            head: bars.head,
            tabs: bars.tabs,
            tab_marks: bars.tab_marks,
            sidebar: bars.sidebar,
            bar: bars.bar,
            address: bars.address,
            density: bars.density,
            emblem,
            stickers,
            drawings,
            shape: shapes.shape,
            shapes: shapes.shapes,
            line_style: shapes.line_style,
            line_width: shapes.line_width,
            card_gap: shapes.card_gap,
            meter: shapes.meter,
            material: shapes.material,
            materials: shapes.materials,
            rail: bars.rail,
            guides: bars.guides,
            tab_shape: bars.tab_shape,
            crumbs: bars.crumbs,
            backdrop: behind.backdrop.clone(),
            post: behind.post,
            emitters,
            moods,
            cycle: colors.cycle.clone(),
            apart,
        }
    }
}

impl Palette {
    /// These colors, with what `behind` has behind the window.
    const fn before(&self, behind: &Self) -> Self {
        Self {
            glow: behind.glow,
            pattern_color: behind.pattern_color,
            weather_color: behind.weather_color,
            scene: behind.scene,
            pattern: behind.pattern,
            weather: behind.weather,
            ..*self
        }
    }
}

impl Part {
    /// The one that the drawing called `name` is of. A drawing without a use of its own is there for stickers.
    #[must_use]
    pub fn of_drawing(name: &str) -> Self {
        let name = Drawings::of_both(name);
        if Drawings::is_of_ending(name) {
            return Self::Files;
        }
        if !Drawings::uses().contains(&name) {
            return Self::Stickers;
        }
        match name.split('-').next() {
            Some(Drawings::SCENE | Drawings::PATTERN) => Self::Background,
            Some(Drawings::HEAD) => Self::Bars,
            Some("frame" | "btn") => Self::Shapes,
            _ => Self::Files,
        }
    }

    /// Whether a theme can have drawings for it.
    #[must_use]
    pub const fn has_drawings(self) -> bool {
        matches!(
            self,
            Self::Background | Self::Shapes | Self::Files | Self::Bars | Self::Stickers
        )
    }
}

impl Drawings {
    /// `motif` as it is called among these, once they have its drawing too where it is one of `from`, with its versions for one
    /// mode. A name that is another drawing's here, or that has a use, is changed: nothing else is to look different for it.
    fn take_in(&mut self, motif: &Motif, from: &Self) -> Motif {
        let Motif::Own(name) = motif else {
            return motif.clone();
        };
        let versions = |name: &str| ["", "-dark", "-light"].map(|end| format!("{name}{end}"));
        let own = versions(name);
        let is_known = own.iter().all(|name| from.get(name) == self.get(name));
        if is_known || own.iter().all(|name| from.get(name).is_none()) {
            return motif.clone();
        }
        let is_free = |name: &String| {
            let is_one = |name: &String| self.get(name).is_some();
            Part::of_drawing(name) == Part::Stickers && !versions(name).iter().any(is_one)
        };
        let others = (2..=u8::MAX).map(|nth| format!("own-{nth}"));
        let free = std::iter::once(name.to_string()).chain(others).find(is_free);
        let free = free.unwrap_or_else(|| name.to_string());
        for (name, own) in versions(&free).iter().zip(&own) {
            if let Some(drawing) = from.get(own) {
                *self = self.with(name, Some(drawing.clone()));
            }
        }
        Motif::Own(free.into())
    }
}
