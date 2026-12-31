//! Signs for the window's own three buttons that are ready: to make it as small as can be, as large as can be, and to
//! close it. A theme has each as a drawing of its own.

use super::agent::names::{Use, named_by};
use super::drawn::dressed::Side;
use super::shown::{is_drawn_as, with_shown, without_shown};
use super::theme::{Theme, drawings_of, with_style};
use crate::english;
use serde_json::Value as Json;

/// What a theme calls the drawings for them, in the order that they stand in at the end of the title bar.
pub const BUTTONS: [&str; 3] = ["btn-min", "btn-max", "btn-close"];

/// Three signs that go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Set {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What is in each, on a ground of 14 by 14: as large as Glint draws them.
    drawn: [&'static str; 3],
}

/// Two lines that cross.
const CROSS: &str = "<path d='M3.5 3.5l7 7M10.5 3.5l-7 7' fill='none' stroke='@color' stroke-width='1.4' \
                     stroke-linecap='round'/>";

/// All that are ready.
pub static SETS: [Set; 12] = [
    Set {
        id: "round",
        // For translators: signs for the buttons of a window: thick lines with round ends.
        label: english!("Rounded strokes"),
        drawn: [
            "<path d='M3 7h8' fill='none' stroke='@color' stroke-width='2.2' stroke-linecap='round'/>",
            "<path d='M5 3h4a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z' fill='none' \
             stroke='@color' stroke-width='2.2'/>",
            "<path d='M3.5 3.5l7 7M10.5 3.5l-7 7' fill='none' stroke='@color' stroke-width='2.2' \
             stroke-linecap='round'/>",
        ],
    },
    Set {
        id: "arrows",
        label: english!("Arrows"),
        drawn: [
            "<path d='M7 2.5v8.7M3.4 7.6L7 11.2l3.6-3.6' fill='none' stroke='@color' stroke-width='1.4' \
             stroke-linecap='round' stroke-linejoin='round'/>",
            "<path d='M7 11.5V2.8M3.4 6.4L7 2.8l3.6 3.6' fill='none' stroke='@color' stroke-width='1.4' \
             stroke-linecap='round' stroke-linejoin='round'/>",
            CROSS,
        ],
    },
    Set {
        id: "rings",
        // For translators: signs for the buttons of a window: each in a circle.
        label: english!("Rings"),
        drawn: [
            "<path d='M12.3 7A5.3 5.3 0 1 1 1.7 7a5.3 5.3 0 0 1 10.6 0zM4.6 7h4.8' fill='none' stroke='@color' \
             stroke-width='1.2' stroke-linecap='round'/>",
            "<path d='M12.3 7A5.3 5.3 0 1 1 1.7 7a5.3 5.3 0 0 1 10.6 0zM4.6 7h4.8M7 4.6v4.8' fill='none' \
             stroke='@color' stroke-width='1.2' stroke-linecap='round'/>",
            "<path d='M12.3 7A5.3 5.3 0 1 1 1.7 7a5.3 5.3 0 0 1 10.6 0zM5.2 5.2l3.6 3.6M8.8 5.2L5.2 8.8' \
             fill='none' stroke='@color' stroke-width='1.2' stroke-linecap='round'/>",
        ],
    },
    Set {
        id: "signs",
        label: english!("Plus and minus"),
        drawn: [
            "<path d='M2.5 7h9' fill='none' stroke='@color' stroke-width='1.6'/>",
            "<path d='M2.5 7h9M7 2.5v9' fill='none' stroke='@color' stroke-width='1.6'/>",
            "<path d='M3.6 3.6l6.8 6.8M10.4 3.6l-6.8 6.8' fill='none' stroke='@color' stroke-width='1.6'/>",
        ],
    },
    Set {
        id: "corners",
        // For translators: signs for the buttons of a window: the corners of a window that go in and out.
        label: english!("Corners"),
        drawn: [
            "<path d='M5.8 2.2v3.6H2.2M8.2 11.8V8.2h3.6' fill='none' stroke='@color' stroke-width='1.4' \
             stroke-linecap='round' stroke-linejoin='round'/>",
            "<path d='M8.2 2.4h3.4V6M5.8 11.6H2.4V8' fill='none' stroke='@color' stroke-width='1.4' \
             stroke-linecap='round' stroke-linejoin='round'/>",
            CROSS,
        ],
    },
    Set {
        id: "pixels",
        label: english!("Pixels"),
        drawn: [
            "<path d='M2 8h10v2H2z' fill='@color'/>",
            "<path d='M2 2h10v10H2zM4 5v5h6V5z' fill='@color' fill-rule='evenodd'/>",
            "<path d='M2 2h2v2h2v2h2V4h2V2h2v2h-2v2H8v2h2v2h2v2h-2v-2H8V8H6v2H4v2H2v-2h2V8h2V6H4V4H2z' \
             fill='@color'/>",
        ],
    },
    Set {
        id: "deck",
        // For translators: signs for the buttons of a window: those of a machine that plays tapes.
        label: english!("Tape deck"),
        drawn: [
            "<path d='M3.6 2.6H6v8.8H3.6zM8 2.6h2.4v8.8H8z' fill='@color'/>",
            "<path d='M3.6 2.2L11.8 7l-8.2 4.8z' fill='@color'/>",
            "<path d='M7 2.2L12 8H2zM2 9.6h10v2H2z' fill='@color'/>",
        ],
    },
    Set {
        id: "suits",
        // For translators: signs for the buttons of a window: those on playing cards.
        label: english!("Playing cards"),
        drawn: [
            "<path d='M7 1.4L11.4 7 7 12.6 2.6 7z' fill='@red'/>",
            "<path d='M7 12.4C.6 8.2 1 2.6 4.2 2.6 5.9 2.6 7 4.4 7 4.4s1.1-1.8 2.8-1.8c3.2 0 3.6 5.6-2.8 9.8z' \
             fill='@red'/>",
            "<path d='M7 1.4c6 4.4 6.2 7.8 3.6 8.2-1.4.2-2.4-.5-2.9-1.2.1 1.6.6 3.1 1.5 4.2H4.8c.9-1.1 1.4-2.6 \
             1.5-4.2-.5.7-1.5 1.4-2.9 1.2C.8 9.2 1 5.8 7 1.4z' fill='@color'/>",
        ],
    },
    Set {
        id: "weather",
        label: english!("Weather"),
        drawn: [
            "<path d='M4.2 11.2a2.7 2.7 0 0 1-.4-5.4 3.4 3.4 0 0 1 6.5.6 2.4 2.4 0 0 1-.1 4.8z' fill='@color' \
             fill-opacity='.75'/>",
            "<circle cx='7' cy='7' r='2.7' fill='@yellow'/>\
             <path d='M7 1.4v1.5M7 11.1v1.5M1.4 7h1.5M11.1 7h1.5M3 3l1.1 1.1M9.9 9.9L11 11M11 3L9.9 4.1M4.1 9.9L3 11' \
             fill='none' stroke='@yellow' stroke-width='1.3' stroke-linecap='round'/>",
            "<path d='M8.6 1.2L2.8 7.8h3.4l-1 5 6-6.9H7.6z' fill='@orange'/>",
        ],
    },
    Set {
        id: "garden",
        label: english!("Garden"),
        drawn: [
            "<path d='M2.2 11.8C1.4 5.4 5.4 2 12 2c.2 6.8-3.4 10.4-8 8.8' fill='@green'/>\
             <path d='M2 12.4C3.6 8.8 5.8 6.6 9 5' fill='none' stroke='@green' stroke-width='1.1' \
             stroke-linecap='round'/>",
            "<g fill='@pink'><circle cx='7' cy='3.6' r='2.1'/><circle cx='10.2' cy='5.9' r='2.1'/>\
             <circle cx='9' cy='9.7' r='2.1'/><circle cx='5' cy='9.7' r='2.1'/><circle cx='3.8' cy='5.9' r='2.1'/></g>\
             <circle cx='7' cy='7' r='1.8' fill='@yellow'/>",
            "<path d='M4.9 3.5C5 2.2 9 2.2 9.1 3.5' fill='none' stroke='@color' stroke-width='1.8'/>\
             <circle cx='7' cy='8' r='4.6' fill='@red'/>\
             <path d='M7 3.6v8.8' fill='none' stroke='@dark' stroke-width='.9' stroke-opacity='.7'/>\
             <path d='M5.6 6.7a.9.9 0 1 1-1.8 0 .9.9 0 0 1 1.8 0zm.1 3.2a.8.8 0 1 1-1.6 0 .8.8 0 0 1 1.6 0z\
             m4.5-3.2a.9.9 0 1 1-1.8 0 .9.9 0 0 1 1.8 0zM10 9.9a.8.8 0 1 1-1.6 0 .8.8 0 0 1 1.6 0z' fill='@dark' \
             fill-opacity='.7'/>",
        ],
    },
    Set {
        id: "moons",
        // For translators: signs for the buttons of a window: the moon as it grows.
        label: english!("Moons"),
        drawn: [
            "<path d='M8.8 1.9a5.3 5.3 0 1 0 3.2 7.4A4.9 4.9 0 0 1 8.8 1.9z' fill='@color'/>",
            "<circle cx='7' cy='7' r='5.1' fill='@color'/>\
             <path d='M6.2 5a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0zm4.2 2.8a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0z\
             m-3.8 1.9a.8.8 0 1 1-1.6 0 .8.8 0 0 1 1.6 0z' fill='@window' fill-opacity='.4'/>",
            "<path d='M7 1.9v10.2A5.1 5.1 0 0 1 7 1.9z' fill='@color'/>\
             <circle cx='7' cy='7' r='4.7' fill='none' stroke='@color' stroke-width='.9'/>",
        ],
    },
    Set {
        id: "hand",
        // For translators: signs for the buttons of a window: as somebody would draw them with a pen.
        label: english!("Drawn by hand"),
        drawn: [
            "<path d='M2.2 7.7C5 6.5 9 7.9 11.8 6.6' fill='none' stroke='@color' stroke-width='1.4' \
             stroke-linecap='round'/>",
            "<path d='M2.9 3.5C5.6 2.6 8.6 3.3 11.3 2.7 10.8 5.6 11.5 8.4 11 11.3 8.4 10.8 5.4 11.6 2.7 11 3.2 8.2 \
             2.5 5.6 3.3 2.2' fill='none' stroke='@color' stroke-width='1.3' stroke-linecap='round' \
             stroke-linejoin='round'/>",
            "<path d='M2.8 2.6C5.4 5.6 8.8 8 11.4 11.5M11.2 2.4C8.4 5.4 5.6 8.2 2.5 11.7' fill='none' \
             stroke='@color' stroke-width='1.4' stroke-linecap='round'/>",
        ],
    },
];

/// What the drawing `name` is called for one side alone, or for both.
#[must_use]
pub fn name_on(name: &str, side: Option<Side>) -> String {
    side.map_or_else(|| name.to_owned(), |side| format!("{name}-{}", side.name()))
}

impl Set {
    /// Its drawings, in the order of [`BUTTONS`].
    #[must_use]
    pub fn drawings(&self) -> [String; 3] {
        self.drawn
            .map(|inside| format!("<svg viewBox='0 0 14 14'>{inside}</svg>"))
    }

    /// `theme` with these on its buttons, on one `side` or on both.
    #[must_use]
    pub fn on(&self, theme: &Theme, side: Option<Side>) -> Theme {
        let all = BUTTONS.iter().zip(self.drawings());
        all.fold(theme.clone(), |theme, (name, svg)| {
            with_shown(&theme, &name_on(name, side), &svg)
        })
    }

    /// Whether `theme` has all three of these.
    #[must_use]
    pub fn is_on(&self, theme: &Theme, side: Option<Side>) -> bool {
        let own = drawings_of(theme);
        let mut all = BUTTONS.iter().zip(self.drawings());
        all.all(|(name, svg)| {
            let own = own.get(&name_on(name, side)).and_then(Json::as_str);
            own.is_some_and(|own| is_drawn_as(own, &svg))
        })
    }
}

/// `theme` with the buttons that Windows has, on one `side` or on both.
#[must_use]
pub fn without(theme: &Theme, side: Option<Side>) -> Theme {
    let all = BUTTONS.iter().map(|name| name_on(name, side));
    let made = all.fold(theme.clone(), |theme, name| without_shown(&theme, &name));
    if drawings_of(&made).keys().any(|name| named_by(name).used == Use::Button) {
        made
    } else {
        // They can be dots or plain shapes as well.
        with_style(&made, [("buttons", None)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::agent::drawing::checked;
    use crate::making::theme::{is_same, plain, style_of};
    use serde_json::json;

    #[test]
    fn every_sign_is_a_drawing_that_glint_reads() {
        for set in &SETS {
            for (name, svg) in BUTTONS.iter().zip(set.drawings()) {
                let checked = checked(&svg);
                assert_eq!(
                    (checked.wrong, checked.notes),
                    (Vec::new(), Vec::new()),
                    "{} {name}",
                    set.id
                );
            }
        }
    }

    #[test]
    fn three_signs_are_put_on_and_taken_away_together() {
        let theme = plain("Mine");
        for set in &SETS {
            for side in [None, Some(Side::Dark)] {
                let made = set.on(&theme, side);
                assert_eq!(style_of(&made).get("buttons"), Some(&json!("own")));
                assert_eq!(drawings_of(&made).len(), 3);
                let on: Vec<_> = SETS.iter().filter(|one| one.is_on(&made, side)).collect();
                assert_eq!(on, [set]);
                assert!(is_same(&without(&made, side), &theme));
            }
        }
        let one = with_shown(&theme, "btn-close", &SETS[0].drawings()[2]);
        assert!(!SETS[0].is_on(&one, None), "two are missing");
        let dots = with_style(&theme, [("buttons", Some(json!("dots")))]);
        assert!(is_same(&without(&dots, None), &theme));
    }
}
