//! The colors in the drawings of a look. Some go along with the theme that the drawings are worn with, and others stay
//! what they are: these can be bound to a color of the window.

use super::agent::names::{Use, named_by};
use super::color::{Lch, lch_of, way_round};
use super::theme::{Theme, drawings_of, with_style};
use glint_model::style::craft::pad::Dye;
use glint_model::style::{Color, Drawing, Role};
use serde_json::{Map, Value as Json};

/// Drawings that are for the same part of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Those of folders.
    Folders,
    /// Those of files, by their kinds and by what their names end in.
    Files,
    /// Those of places.
    Places,
    /// The frames.
    Frames,
    /// The window's own buttons.
    Buttons,
    /// What is behind the window and its parts.
    Background,
    /// All others, which stickers and signs show.
    Stickers,
}

/// All of them.
pub const GROUPS: [Group; 7] = [
    Group::Folders,
    Group::Files,
    Group::Places,
    Group::Frames,
    Group::Buttons,
    Group::Background,
    Group::Stickers,
];

impl Group {
    /// The one that the drawing `name` is of.
    #[must_use]
    pub fn of(name: &str) -> Self {
        match named_by(name).used {
            Use::Folder => Self::Folders,
            Use::File | Use::Ending => Self::Files,
            Use::Place => Self::Places,
            Use::Frame => Self::Frames,
            Use::Button => Self::Buttons,
            Use::Scene | Use::Head | Use::Pattern => Self::Background,
            Use::Sticker => Self::Stickers,
        }
    }

    /// What it is known by.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Folders => "folders",
            Self::Files => "files",
            Self::Places => "places",
            Self::Frames => "frames",
            Self::Buttons => "buttons",
            Self::Background => "background",
            Self::Stickers => "stickers",
        }
    }

    /// Whether what these are for has a color of its own, as each kind of files has.
    #[must_use]
    pub const fn has_own(self) -> bool {
        matches!(self, Self::Folders | Self::Files | Self::Places | Self::Frames)
    }
}

/// A color that stays what it is, and how much there is of it: 1 is all that is painted in such colors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fixed {
    /// The color.
    pub color: Color,
    /// How much.
    pub share: f64,
}

/// The drawings of `theme` that are of this `group`, or all, each with its name.
fn drawings_in(theme: &Theme, group: Option<Group>) -> impl Iterator<Item = (&str, Drawing)> {
    let all = drawings_of(theme).iter();
    let all = all.filter(move |(name, _)| group.is_none_or(|group| Group::of(name) == group));
    all.filter_map(|(name, svg)| Some((name.as_str(), Drawing::read(svg.as_str()?).ok()?)))
}

/// The groups of which `theme` has a drawing with a color that stays what it is.
#[must_use]
pub fn groups_in(theme: &Theme) -> Vec<Group> {
    let all: Vec<Group> = drawings_in(theme, None)
        .filter(|(_, drawing)| !drawing.shares().is_empty())
        .map(|(name, _)| Group::of(name))
        .collect();
    GROUPS.into_iter().filter(|group| all.contains(group)).collect()
}

/// The colors in the drawings of this `group`, or in all, that stay what they are. The one that there is most of is the
/// first.
#[must_use]
pub fn fixed_in(theme: &Theme, group: Option<Group>) -> Vec<Fixed> {
    let mut all: Vec<Fixed> = Vec::new();
    for (_, drawing) in drawings_in(theme, group) {
        for (color, share) in drawing.shares() {
            match all.iter_mut().find(|one| one.color == color) {
                Some(one) => one.share += share,
                None => all.push(Fixed { color, share }),
            }
        }
    }
    let sum: f64 = all.iter().map(|one| one.share).sum();
    if sum > 0.0 {
        for one in &mut all {
            one.share /= sum;
        }
    }
    all.sort_by(|one, other| other.share.total_cmp(&one.share));
    all
}

/// `theme` with each drawing of this `group` as `make` has it.
fn redrawn(theme: &Theme, group: Option<Group>, make: impl Fn(Group, &Drawing) -> Drawing) -> Theme {
    let mut drawings: Map<String, Json> = drawings_of(theme).clone();
    for (name, drawing) in drawings_in(theme, group) {
        let changed = make(Group::of(name), &drawing);
        if changed != drawing {
            drawings.insert(name.to_owned(), Json::from(&**changed.text()));
        }
    }
    with_style(theme, [("drawings", Some(Json::Object(drawings)))])
}

/// `theme` with `dye` wherever the drawings of this `group` have the color `from`.
#[must_use]
pub fn bound(theme: &Theme, group: Option<Group>, from: Color, dye: Dye) -> Theme {
    redrawn(theme, group, |_, drawing| drawing.dyed(from, dye))
}

/// How strong a color is at least that isn't a gray.
const CHROMATIC: f64 = 0.04;
/// How far two colors are from each other on the wheel at most that are the same one, lighter or darker.
const ALIKE: f64 = 40.0;
/// How much lighter or darker one is at least to be another one.
const APART: f64 = 0.05;

/// Where the colors of signs are on the wheel.
const SIGNS: [(Role, f64); 8] = [
    (Role::Red, 27.0),
    (Role::Orange, 52.0),
    (Role::Yellow, 92.0),
    (Role::Green, 148.0),
    (Role::Teal, 192.0),
    (Role::Blue, 255.0),
    (Role::Purple, 300.0),
    (Role::Pink, 350.0),
];

/// What `color` goes along with the best, in a drawing whose own color is `main`. A gray stays what it is.
fn match_of(color: Lch, main: Option<Lch>) -> Option<Dye> {
    if color.c < CHROMATIC {
        return None;
    }
    let far = |h: f64| way_round(h, color.h).abs();
    if let Some(main) = main.filter(|main| far(main.h) <= ALIKE) {
        let lighter = color.l - main.l;
        return Some(match lighter {
            _ if lighter > APART => Dye::LIGHT,
            _ if lighter < -APART => Dye::DARK,
            _ => Dye::OWN,
        });
    }
    let nearest = SIGNS
        .iter()
        .min_by(|(_, one), (_, other)| far(*one).total_cmp(&far(*other)));
    nearest.map(|(role, _)| Dye::of(*role))
}

/// `theme` with all colors in the drawings of this `group` bound to what each of them goes along with the best: the main
/// one of an icon to that of its kind, a lighter and a darker one to that one lighter and darker, and the others to the
/// colors of signs. Black, white and grays stay.
#[must_use]
pub fn matched(theme: &Theme, group: Option<Group>) -> Theme {
    redrawn(theme, group, |of, drawing| {
        let colors: Vec<(Color, Lch)> = drawing
            .shares()
            .into_iter()
            .map(|(color, _)| (color, lch_of(&color.hex())))
            .collect();
        let main = colors.iter().map(|(_, lch)| *lch).find(|lch| lch.c >= CHROMATIC);
        let main = main.filter(|_| of.has_own());
        colors.iter().fold(drawing.clone(), |drawing, (color, lch)| {
            match_of(*lch, main).map_or_else(|| drawing.clone(), |dye| drawing.dyed(*color, dye))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{is_same, plain};
    use serde_json::json;

    /// Boxes of these widths and colors beside each other, each as high as the drawing.
    fn boxes(all: &[(f64, &str)]) -> String {
        let mut x = 0.0;
        let each = all.iter().map(|(wide, color)| {
            let one = format!("<rect x='{x}' y='0' width='{wide}' height='48' fill='{color}'/>");
            x += wide;
            one
        });
        let each: String = each.collect();
        format!("<svg viewBox='0 0 48 48'>{each}</svg>")
    }

    fn with(drawings: &Json) -> Theme {
        with_style(&plain("Mine"), [("drawings", Some(drawings.clone()))])
    }

    fn color(text: &str) -> Color {
        Color::parse(text).expect("a color")
    }

    #[test]
    fn the_color_that_there_is_most_of_is_the_first() {
        let theme = with(&json!({
            "folder": boxes(&[(30.0, "#ffcc00"), (12.0, "#ffffff"), (6.0, "@accent")]),
            "file": boxes(&[(24.0, "#ffffff"), (24.0, "#0055ff")]),
            "moon": boxes(&[(48.0, "@text")]),
        }));
        let said = |group| -> Vec<(String, f64)> {
            let all = fixed_in(&theme, group).into_iter();
            all.map(|one| (one.color.hex(), (one.share * 100.0).round())).collect()
        };
        let named = |all: &[(&str, f64)]| {
            all.iter()
                .map(|(color, much)| ((*color).to_owned(), *much))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            said(None),
            named(&[("#ffffff", 40.0), ("#ffcc00", 33.0), ("#0055ff", 27.0)])
        );
        assert_eq!(
            said(Some(Group::Folders)),
            named(&[("#ffcc00", 71.0), ("#ffffff", 29.0)])
        );
        assert_eq!(said(Some(Group::Stickers)), []);
        assert_eq!(groups_in(&theme), [Group::Folders, Group::Files]);
    }

    #[test]
    fn a_color_is_bound_in_all_drawings_or_in_those_of_a_group() {
        let theme = with(&json!({
            "folder": boxes(&[(40.0, "#ffcc00"), (8.0, "#112233")]),
            "scene": boxes(&[(48.0, "#ffcc00")]),
        }));
        let made = bound(&theme, Some(Group::Background), color("#ffcc00"), Dye::of(Role::Blue));
        assert_eq!(drawings_of(&made)["folder"], drawings_of(&theme)["folder"]);
        assert!(drawings_of(&made)["scene"].as_str().unwrap().contains("@blue"));
        let all = bound(&theme, None, color("#ffcc00"), Dye::OWN);
        assert_eq!(fixed_in(&all, None).len(), 1);
        assert!(is_same(&bound(&theme, None, color("#abcdef"), Dye::OWN), &theme));
    }

    #[test]
    fn all_colors_find_what_they_go_along_with() {
        let folder = boxes(&[
            (20.0, "#f5b400"),
            (8.0, "#ffdc7a"),
            (8.0, "#b37d00"),
            (6.0, "#ffffff"),
            (6.0, "#2255ee"),
        ]);
        let theme = with(&json!({ "folder-music": folder, "cat": folder }));
        let made = matched(&theme, None);
        let inks = |name: &str| -> Vec<String> {
            let svg = drawings_of(&made)[name].as_str().expect("a drawing").to_owned();
            let fills = svg.split("fill=\"").skip(1).filter_map(|rest| rest.split('"').next());
            fills.map(str::to_owned).collect()
        };
        assert_eq!(inks("folder-music"), ["@color", "@light", "@dark", "#ffffff", "@blue"]);
        assert_eq!(inks("cat"), ["@yellow", "@yellow", "@yellow", "#ffffff", "@blue"]);
    }
}
