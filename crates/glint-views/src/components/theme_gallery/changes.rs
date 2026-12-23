//! What a theme changes, in words: everything it has otherwise than Glint comes, as the Studio calls it.

use crate::components::studio::knobs::{
    self, CORNERS, FILES, HEADER, ICONS, Kind, Knob, LAYOUT, LIGHT, Own, PARTS_COLORS, PATTERN, SCENE, SIGN_COLORS,
    SURFACES, TEXT_COLORS, TOOLBAR, WEATHER,
};
use crate::i18n::{self, Separator};
use crate::kit::{ltr_unit, prelude::*};
use crate::t;
use glint_model::format::{format_count, plural};
use glint_model::store::{Settings, TextWeight};
use glint_model::style::{Fill, Part, ThemeFile};
use glint_model::text::is_wide_letter;

/// One thing that is otherwise.
pub(super) struct Change {
    /// What it is called.
    pub(super) what: SharedString,
    /// How it is.
    pub(super) how: SharedString,
}

/// All that a theme says of one of its parts.
pub(super) struct Told {
    /// In a few words.
    pub(super) short: SharedString,
    /// One by one.
    pub(super) all: Vec<Change>,
    /// The colors it has, where those are what the part is, each with what is in it.
    pub(super) colors: Vec<(SharedString, Fill)>,
}

/// Everything that can be chosen in `part`, what is seen first before the rest.
const fn sections(part: Part) -> &'static [&'static knobs::Section] {
    const COLORS: &[&knobs::Section] = &[&PARTS_COLORS, &TEXT_COLORS, &SIGN_COLORS];
    const BACKGROUND: &[&knobs::Section] = &[&SCENE, &WEATHER, &PATTERN, &LIGHT];
    const SHAPES: &[&knobs::Section] = &[&CORNERS, &SURFACES];
    const OF_FILES: &[&knobs::Section] = &[&ICONS, &FILES];
    const BARS: &[&knobs::Section] = &[&HEADER, &TOOLBAR, &LAYOUT];
    match part {
        Part::Colors => COLORS,
        Part::Background => BACKGROUND,
        Part::Shapes => SHAPES,
        Part::Files => OF_FILES,
        Part::Bars => BARS,
        Part::Text | Part::Stickers => &[],
    }
}

/// The most letters that are said of a part in its row, a Chinese one for two.
const MOST: usize = 30;

/// Those of `words` that there is room for, one after the other, and how many there are besides.
fn few(words: &[String]) -> SharedString {
    let long = |word: &str| -> usize { word.chars().map(|c| if is_wide_letter(c) { 2 } else { 1 }).sum() };
    let counted = |named: String, more: usize| {
        // For translators: after the names of a few things that a theme changes, how many more there are: "Corners,
        // Lines +2".
        t!("{names} +{n}", names = named, n = more)
    };
    // In some languages it is a word that stands before how many there are besides.
    let room = MOST.saturating_sub(long(&counted(String::new(), words.len())));
    let mut letters = 0;
    let mut named = Vec::new();
    for word in words {
        let with = letters + long(word);
        if named.is_empty() || with <= room {
            named.push(word.as_str());
            letters = with + 2;
        }
    }
    let said = i18n::join(&named, Separator::Comma);
    match words.len() - named.len() {
        0 => said.into(),
        more => counted(said, more),
    }
}

/// How `s` has what `knob` chooses. `None` where that isn't said in words.
fn how(knob: &Knob, s: &Settings, dark: bool) -> Option<SharedString> {
    match &knob.kind {
        // It is for a window that is read from the right, whatever is in it.
        Kind::Pick(_) if knob.slot == "mirrors" => None,
        Kind::Pick(pick) => (pick.names)().into_iter().nth((pick.get)(s, dark)),
        // For translators: whether a theme has what is named before it: "Folder picture: Yes".
        Kind::Flag { get, .. } => Some(if get(s) { t!("Yes") } else { t!("No") }),
        Kind::Level { get, .. } => Some(ltr_unit(format!("{}%", get(s).get()))),
        Kind::Paint(_) => None,
        // For translators: of the toolbar's parts: the theme leaves out some of its buttons.
        Kind::Own(Own::BarParts) => Some(t!("Some left out")),
        // For translators: of the emblem in the window's corner or the sign on its folders: the theme has one of its own.
        Kind::Own(Own::Emblem | Own::FolderSign) => Some(t!("Its own")),
        // For translators: of the light and the dark mode: each has a scene and weather of its own.
        Kind::Own(Own::TwoSkies) => Some(t!("Each its own")),
    }
}

/// The fonts of `theme` and how heavy it writes.
fn of_text(theme: &ThemeFile) -> Vec<Change> {
    let font = |what: SharedString, font: &str| {
        (!font.is_empty()).then(|| Change {
            what,
            how: font.to_owned().into(),
        })
    };
    let weight = (theme.text_weight != TextWeight::default()).then(|| Change {
        what: t!("Text weight"),
        how: match theme.text_weight {
            TextWeight::Regular => t!("Regular"),
            TextWeight::Semibold => t!("Semibold"),
            TextWeight::Bold => t!("Bold"),
        },
    });
    let all = [
        font(t!("Font of titles"), &theme.head_font),
        font(t!("Font"), &theme.font),
        font(t!("Font for code"), &theme.code_font),
        weight,
    ];
    all.into_iter().flatten().collect()
}

impl Told {
    /// What `theme` says of `part`, in the `dark` or in the light.
    pub(super) fn of(theme: &ThemeFile, part: Part, dark: bool) -> Self {
        let mut s = Settings::default();
        theme.put_on(&mut s);
        let changed = sections(part)
            .iter()
            .flat_map(|section| section.knobs)
            .filter(|knob| knob.is_changed(&s, dark));
        let mut all: Vec<Change> = match part {
            Part::Text => of_text(theme),
            _ => changed
                .clone()
                .filter_map(|knob| {
                    Some(Change {
                        what: knob.name(),
                        how: how(knob, &s, dark)?,
                    })
                })
                .collect(),
        };
        let palette = theme.style.palette(dark);
        let mut colors: Vec<(SharedString, Fill)> = Vec::new();
        for knob in changed {
            let Kind::Paint(paint) = &knob.kind else { continue };
            let Some(fill) = paint.chosen(palette) else { continue };
            // A color that is there already is that of one thing more.
            match colors.iter_mut().find(|(_, there)| *there == fill) {
                Some((names, _)) => {
                    *names = i18n::join(&[names.to_string(), knob.name().to_string()], Separator::Comma).into();
                }
                None => colors.push((knob.name(), fill)),
            }
        }
        let of_part = |(name, _): &(&str, _)| Part::of_drawing(name) == part;
        let drawings = theme.style.drawings.iter().filter(of_part).count();
        let short = match part {
            Part::Colors => {
                let shades = theme.shades();
                let named = shades.iter().map(|shade| i18n::translate(shade.name()).to_string());
                few(&named.collect::<Vec<_>>())
            }
            // The fonts say it themselves.
            Part::Text => {
                let mut fonts: Vec<String> = all.iter().map(|change| change.how.to_string()).collect();
                fonts.dedup();
                few(&fonts)
            }
            Part::Stickers => match theme.style.stickers.len() {
                0 => SharedString::default(),
                many => plural(many, "sticker").into(),
            },
            _ => {
                let own = (drawings > 0).then(|| plural(drawings, "drawing"));
                let named = all.iter().map(|change| change.what.to_string());
                few(&own.into_iter().chain(named).collect::<Vec<_>>())
            }
        };
        if drawings > 0 && part != Part::Stickers {
            all.insert(
                0,
                Change {
                    what: t!("Drawings of its own"),
                    how: format_count(drawings).into(),
                },
            );
        }
        Self { short, all, colors }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::{Color, Corners, Lines, Palette, Style};

    #[test]
    fn what_there_is_no_room_for_is_counted() {
        let said = |words: &[&str]| few(&words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>());
        assert_eq!(said(&[]), "");
        assert_eq!(said(&["Corners", "Lines"]), "Corners, Lines");
        assert_eq!(said(&["Corners", "Lines", "Shadows"]), "Corners, Lines, Shadows");
        let many = ["Corners", "What the files lie on", "Lines", "Shadows", "Motion"];
        assert_eq!(
            said(&many),
            "Corners, Lines, Shadows +2",
            "the long one is left out for two others"
        );
        assert_eq!(
            said(&["What the files lie on in the window", "Motion"]),
            "What the files lie on in the window +1"
        );
        // Chinese says as much in fewer letters, each of which is as wide as two.
        assert_eq!(
            said(&["标题的字体样式", "窗口的背景", "图标"]),
            "标题的字体样式, 窗口的背景 +1"
        );
    }

    #[test]
    fn a_part_says_what_is_otherwise_as_the_studio_calls_it() {
        let accent = Fill::plain(Color([200, 30, 90]));
        let theme = ThemeFile {
            head_font: "Georgia".to_owned(),
            font: "Georgia".to_owned(),
            style: Style {
                corners: Corners::Square,
                lines: Lines::Bold,
                light: Palette {
                    accent: Some(accent),
                    ..Palette::default()
                },
                ..Style::default()
            },
            ..ThemeFile::default()
        };
        let shapes = Told::of(&theme, Part::Shapes, false);
        assert_eq!(shapes.short, "Corners, Lines");
        let said: Vec<_> = shapes
            .all
            .iter()
            .map(|change| (change.what.as_ref(), change.how.as_ref()))
            .collect();
        assert_eq!(said, [("Corners", "Square"), ("Lines", "Strong")]);
        assert_eq!(Told::of(&theme, Part::Text, false).short, "Georgia");
        let colors = Told::of(&theme, Part::Colors, false);
        assert_eq!(colors.colors.len(), 1);
        assert_eq!(colors.colors[0].1, accent);
        // In the dark it has none.
        assert_eq!(Told::of(&theme, Part::Colors, true).colors.len(), 0);
        // Of what it says nothing of, nothing is said.
        let bars = Told::of(&theme, Part::Bars, false);
        assert_eq!((bars.short.as_ref(), bars.all.len()), ("", 0));
    }
}
