//! Frames that are ready to be put round a part of the window. A theme has them as drawings of its own, and Glint keeps
//! their corners as large as they are drawn: so each has a large version for what has much room, and nearly all have a
//! small one for what is as low as a row.

mod art;
#[cfg(test)]
mod tests;

pub use self::art::FRAMES;
use super::agent::names::named_by;
use super::js;
use super::shown::{is_drawn_as, with_shown, without_shown};
use super::theme::{Theme, drawings_of, style_of, with_style};
use crate::english;
use serde_json::Value as Json;

/// A part of the window that can have a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// What the files are on.
    Sheet,
    /// The header over the files.
    Head,
    /// A tile that is a card.
    Card,
    /// What is selected.
    Selected,
    /// The toolbar.
    Bar,
    /// Menus and dialogs.
    Panel,
    /// A field to write in.
    Field,
    /// A button.
    Button,
}

/// All of them, in the order they are offered in.
pub const PARTS: [Part; 8] = [
    Part::Sheet,
    Part::Head,
    Part::Card,
    Part::Selected,
    Part::Bar,
    Part::Panel,
    Part::Field,
    Part::Button,
];

impl Part {
    /// What a theme calls the drawing for it.
    #[must_use]
    pub const fn drawing(self) -> &'static str {
        match self {
            Self::Sheet => "frame-sheet",
            Self::Head => "frame-head",
            Self::Card => "frame-card",
            Self::Selected => "frame-selected",
            Self::Bar => "frame-bar",
            Self::Panel => "frame-panel",
            Self::Field => "frame-field",
            Self::Button => "frame-button",
        }
    }

    /// The one that a drawing of this name is for, on both sides or on one.
    #[must_use]
    pub fn of(drawing: &str) -> Option<Self> {
        let base = named_by(drawing).base;
        PARTS.into_iter().find(|part| part.drawing() == base)
    }

    /// What it is called, in English.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            // For translators: what a frame goes round: the part of the window that the files are on.
            Self::Sheet => english!("Around the files"),
            Self::Head => english!("Folder header"),
            Self::Card => english!("Tiles"),
            // For translators: what a frame goes round: the files that are selected.
            Self::Selected => english!("What is selected"),
            Self::Bar => english!("Toolbar"),
            Self::Panel => english!("Menus and dialogs"),
            Self::Field => english!("Address bar"),
            Self::Button => english!("Buttons"),
        }
    }

    /// Whether it can be as low as a row, so that large corners would have no room.
    #[must_use]
    pub const fn is_low(self) -> bool {
        matches!(self, Self::Selected | Self::Bar | Self::Field | Self::Button)
    }

    /// The option that says how round its corners are, if there is one for it alone.
    const fn corners(self) -> Option<&'static str> {
        match self {
            Self::Sheet => Some("cornerSheet"),
            Self::Card | Self::Selected => Some("cornerRows"),
            Self::Bar => Some("cornerBar"),
            Self::Panel => Some("cornerPanels"),
            Self::Field | Self::Button => Some("cornerControls"),
            // The header has those of what it lies on.
            Self::Head => None,
        }
    }
}

/// Where that goes which is there several times along an edge.
#[derive(Debug, Clone, Copy, PartialEq)]
enum On {
    /// Along each edge, turned with it. It is drawn for the upper one.
    Each,
    /// Along each edge, so far from it, and upright on all of them. It is drawn round the point 0, 0.
    Upright(f64),
}

/// A drawing of a frame. It is as wide as it is high.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    /// How wide it is.
    side: f64,
    /// Where its middle begins on each side. So large are its corners.
    begins: f64,
    /// The first corner and the upper edge, which are there four times, turned round the middle.
    quarter: &'static str,
    /// Whether its edges and its middle are there as often as they have room. Else they are drawn out.
    is_repeated: bool,
    /// What there is along the edges, how far one is from the next, and where it goes.
    along: Option<(&'static str, f64, On)>,
    /// What is there once.
    whole: &'static str,
}

/// A frame that is ready.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ready {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// How round the corners are of what it fits round, as an option says that.
    corners: &'static str,
    /// For what has much room.
    large: Drawn,
    /// For what is as low as a row.
    small: Option<Drawn>,
    /// The way round the ground that the small one has where nothing else says what is selected.
    ground: &'static str,
}

/// How plain the color is that is laid under what is selected.
const LAID: f64 = 0.16;

impl Drawn {
    /// It as an SVG, with `ground` under it.
    fn svg(&self, ground: &str) -> String {
        let t = js::text;
        let Self {
            side,
            begins,
            quarter,
            is_repeated,
            along,
            whole,
        } = *self;
        let (inside, half) = (t(side - 2.0 * begins), t(side / 2.0));
        let repeated = if is_repeated { " data-repeat='tile'" } else { "" };
        let mut pieces = String::new();
        let mut around = String::new();
        if let Some((piece, step, on)) = along {
            let mut at = begins;
            while at < side - begins {
                let mut put = |x: f64, y: f64| {
                    let placed = format!("<g transform='translate({} {})'>{piece}</g>", t(x), t(y));
                    if on == On::Each { &mut pieces } else { &mut around }.push_str(&placed);
                };
                match on {
                    On::Each => put(at, 0.0),
                    On::Upright(off) => {
                        let middle = at + step / 2.0;
                        for (x, y) in [(middle, off), (middle, side - off), (off, middle), (side - off, middle)] {
                            put(x, y);
                        }
                    }
                }
                at += step;
            }
        }
        let turned = [0.0, 90.0, 180.0, 270.0].map(|turn| {
            if quarter.is_empty() && pieces.is_empty() {
                String::new()
            } else {
                format!("<g transform='rotate({} {half} {half})'>{quarter}{pieces}</g>", t(turn))
            }
        });
        [
            format!(
                "<svg viewBox='0 0 {0} {0}'><rect id='slice' x='{1}' y='{1}' width='{inside}' height='{inside}'{repeated}/>",
                t(side),
                t(begins),
            ),
            ground.to_owned(),
            turned.concat(),
            around,
            whole.to_owned(),
            "</svg>".to_owned(),
        ]
        .concat()
    }
}

impl Ready {
    /// Its drawing for `part`, or nothing where it has none that is small enough.
    #[must_use]
    pub fn drawing(&self, part: Part) -> Option<String> {
        if !part.is_low() {
            return Some(self.large.svg(""));
        }
        let ground = match part {
            Part::Selected => format!(
                "<path d='{}' fill='@color' fill-opacity='{}'/>",
                self.ground,
                js::text(LAID)
            ),
            _ => String::new(),
        };
        Some(self.small?.svg(&ground))
    }

    /// `theme` with it round `part`, whose corners fit then. The drawing is called `name`, which can be for one side.
    #[must_use]
    pub fn on(&self, theme: &Theme, part: Part, name: &str) -> Theme {
        let Some(svg) = self.drawing(part) else {
            return theme.clone();
        };
        let made = with_shown(theme, name, &svg);
        match part.corners() {
            Some(key) => with_style(&made, [(key, Some(Json::from(self.corners)))]),
            None => made,
        }
    }
}

/// Those that are ready for `part`.
pub fn ready_for(part: Part) -> impl Iterator<Item = &'static Ready> {
    FRAMES
        .iter()
        .filter(move |ready| !part.is_low() || ready.small.is_some())
}

/// The one that `theme` has as its drawing `name`, if that is still as it was.
#[must_use]
pub fn ready_in(theme: &Theme, part: Part, name: &str) -> Option<&'static Ready> {
    let own = drawings_of(theme).get(name).and_then(Json::as_str)?;
    ready_for(part).find(|ready| ready.drawing(part).is_some_and(|svg| is_drawn_as(own, &svg)))
}

/// `theme` without the frame that is its drawing `name`, and without the corners that a ready one brought along.
#[must_use]
pub fn without(theme: &Theme, part: Part, name: &str) -> Theme {
    let brought = ready_in(theme, part, name).zip(part.corners());
    let made = without_shown(theme, name);
    match brought {
        Some((ready, key)) if style_of(theme).get(key).and_then(Json::as_str) == Some(ready.corners) => {
            with_style(&made, [(key, None)])
        }
        _ => made,
    }
}
