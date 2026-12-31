//! What a theme changes, in words: everything it has otherwise than Glint comes, as the Studio calls it.

use crate::components::style::knobs::{
    self, BACKDROP, CORNERS, EFFECTS, FILES, HEADER, ICONS, Kind, Knob, LAYOUT, LIGHT, Own, PARTS_COLORS, PATTERN,
    SCENE, SIGN_COLORS, SURFACES, TEXT_COLORS, TOOLBAR, WEATHER,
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
    const BACKGROUND: &[&knobs::Section] = &[&SCENE, &BACKDROP, &WEATHER, &PATTERN, &LIGHT, &EFFECTS];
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
        // What is none of the options is the theme's own: steps of its own for a backdrop, its own specks.
        Kind::Pick(pick) => {
            let named = (pick.names)().into_iter().nth((pick.get)(s, dark));
            Some(named.unwrap_or_else(|| t!("Its own")))
        }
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
        font(t!("Font of numbers"), &theme.number_font),
        font(t!("Font"), &theme.font),
        font(t!("Font for code"), &theme.code_font),
        weight,
    ];
    all.into_iter().flatten().collect()
}

/// What `theme` says of `part` that nothing in Settings chooses: the times of day it is another at, what it says
/// for kinds of places, and what the glass of single parts is made of.
fn beyond_knobs(theme: &ThemeFile, part: Part) -> Vec<Change> {
    let style = &theme.style;
    let mut all = Vec::new();
    match part {
        Part::Background => {
            if let Some(cycle) = &style.cycle {
                all.push(Change {
                    what: t!("Times of day"),
                    how: format_count(cycle.stops().len()).into(),
                });
            }
            if !style.moods.is_empty() {
                let places: Vec<String> = style
                    .moods
                    .iter()
                    .map(|(kind, _)| i18n::translate(kind.name()).to_string())
                    .collect();
                all.push(Change {
                    what: t!("Places with a look of their own"),
                    how: i18n::join(&places.iter().map(String::as_str).collect::<Vec<_>>(), Separator::Comma).into(),
                });
            }
        }
        Part::Shapes => {
            let numbers = glint_model::style::MaterialSpec {
                bevel_profile: None,
                finish: None,
                light_mode: None,
                ..style.material
            };
            if !numbers.is_empty() || !style.materials.is_empty() {
                all.push(Change {
                    what: t!("Glass"),
                    how: t!("Its own"),
                });
            }
        }
        Part::Colors | Part::Files | Part::Bars | Part::Text | Part::Stickers => {}
    }
    all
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
        all.extend(beyond_knobs(theme, part));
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

    /// What `theme` says of `part` in the light, each thing with how it is.
    fn said(theme: &ThemeFile, part: Part) -> Vec<(String, String)> {
        let told = Told::of(theme, part, false);
        let pair = |change: &Change| (change.what.to_string(), change.how.to_string());
        told.all.iter().map(pair).collect()
    }

    #[test]
    fn what_a_theme_carves_and_what_it_has_behind_and_over_everything_is_said_too() {
        use glint_model::style::{
            BackdropFx, BackdropPreset, BackdropSource, Bloom, CardGap, CornerShape, CrumbStyle, HeadEffect, LineStyle,
            MeterStyle, RailStyle, TabShape, TreeGuides,
        };

        let mut style = Style {
            shape: CornerShape::Chamfer,
            line_style: LineStyle::Dashed,
            meter: MeterStyle::Segmented,
            card_gap: CardGap::Airy,
            rail: RailStyle::Floating,
            guides: TreeGuides::Curved,
            tab_shape: TabShape::Pills,
            crumbs: CrumbStyle::Slashes,
            backdrop: Some(BackdropFx::new(BackdropSource::Preset(BackdropPreset::Nebula))),
            ..Style::default()
        };
        style.head.effect = HeadEffect::Glow;
        style.post.bloom = Some(Bloom::default());
        let theme = ThemeFile {
            style,
            ..ThemeFile::default()
        };
        let named = |part: Part| said(&theme, part).into_iter().map(|(what, _)| what).collect::<Vec<_>>();
        assert_eq!(
            named(Part::Shapes),
            ["Cut of the corners", "How lines are drawn", "Bars that fill up"]
        );
        assert_eq!(
            named(Part::Background),
            ["Living backdrop", "Light round what is bright"],
            "what is behind the window, and what is done to all of it"
        );
        assert_eq!(
            named(Part::Bars),
            [
                "Round the name's letters",
                "Shape of tabs",
                "How the sidebar stands",
                "Lines of the folder tree",
                "Room between the window's parts",
                "Between the folders of the address"
            ]
        );
        let how = |part: Part, what: &str| {
            let all = said(&theme, part);
            all.into_iter().find(|(name, _)| name == what).map(|(_, how)| how)
        };
        assert_eq!(how(Part::Background, "Living backdrop").as_deref(), Some("Nebula"));
        assert_eq!(
            how(Part::Background, "Light round what is bright").as_deref(),
            Some("Yes")
        );
        // A theme as it comes says none of it.
        for part in [Part::Shapes, Part::Background, Part::Bars] {
            assert_eq!(said(&ThemeFile::default(), part), [], "{part:?}");
        }
    }

    #[test]
    fn what_nothing_in_settings_chooses_is_said_as_the_themes_own() {
        use glint_model::style::{
            BackdropFx, BackdropPreset, BackdropSource, CycleStop, DayCycle, Emitter, MaterialSpec, MoodOverride, Mote,
            Motif, PlaceKind,
        };

        let steps = BackdropPreset::Aurora.program().clone();
        let mut style = Style {
            // Steps of its own for the backdrop, and specks that are a sign of its own.
            backdrop: Some(BackdropFx::new(BackdropSource::Custom(steps))),
            emitters: [Emitter::new(Mote::Motif(Motif::parse("cat").expect("a sign")))]
                .into_iter()
                .collect(),
            material: MaterialSpec {
                blur: Some(40),
                ..MaterialSpec::default()
            },
            ..Style::default()
        };
        let mood = MoodOverride {
            accent: Some(Fill::plain(Color([200, 30, 90]))),
            ..MoodOverride::default()
        };
        style.moods = style.moods.with(PlaceKind::Pictures, Some(mood.clone()));
        style.moods = style.moods.with(PlaceKind::Music, Some(mood));
        let at = |hour: u16| CycleStop {
            minute: hour * 60,
            ..CycleStop::default()
        };
        style.cycle = DayCycle::new([6, 12, 20].map(at)).map(Box::new);
        let theme = ThemeFile {
            style,
            ..ThemeFile::default()
        };
        let background = said(&theme, Part::Background);
        let how = |what: &str| {
            background
                .iter()
                .find(|(name, _)| name == what)
                .map(|(_, how)| how.as_str())
        };
        assert_eq!(how("Living backdrop"), Some("Its own"));
        assert_eq!(how("Drifting over the window"), Some("Its own"));
        assert_eq!(how("Times of day"), Some("3"));
        assert_eq!(how("Places with a look of their own"), Some("Pictures, Music"));
        assert_eq!(said(&theme, Part::Shapes), [("Glass".to_owned(), "Its own".to_owned())]);
    }
}
