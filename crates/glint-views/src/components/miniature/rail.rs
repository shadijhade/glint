//! The sidebar in a picture of the window: the open tabs where they are in it, the places, the drives and the tags.

use super::Look;
use super::brush::{Area, Brush, To, Words};
use super::window::{Plan, at_the_corners, card, on_icon, on_open_tab, row_of, stuck};
use super::world::{Drive, TAGS, World};
use crate::kit::prelude::*;
use crate::theme::{self, Place, Region, Tokens};
use crate::{art, t};
use glint_model::paths::KnownId;
use glint_model::style::{SheetShape, StickOn, TabsAt};

/// The room round the sidebar's own card.
const GAP: f32 = 8.;
/// How large a place's picture is.
const PICTURE: f32 = 16.;
/// How wide it is at the least with its places in two columns, and a tab with what closes it.
pub(super) const ROOMY: f32 = 180.;

/// The places in their two columns.
const PLACES: [[Known; 2]; 4] = [
    [Known::Recent, Known::Gallery],
    [Known::Folder(KnownId::Home), Known::Folder(KnownId::Desktop)],
    [Known::Folder(KnownId::Documents), Known::Folder(KnownId::Downloads)],
    [Known::Folder(KnownId::Pictures), Known::Folder(KnownId::Music)],
];

#[derive(Clone, Copy)]
enum Known {
    Recent,
    Gallery,
    Folder(KnownId),
}

impl Known {
    fn name(self) -> SharedString {
        match self {
            Self::Recent => t!("Recent"),
            Self::Gallery => t!("Gallery"),
            Self::Folder(KnownId::Home) => t!("Home"),
            Self::Folder(KnownId::Desktop) => t!("Desktop"),
            Self::Folder(KnownId::Documents) => t!("Documents"),
            Self::Folder(KnownId::Downloads) => t!("Downloads"),
            Self::Folder(KnownId::Pictures) => t!("Pictures"),
            Self::Folder(KnownId::Music) => t!("Music"),
            Self::Folder(KnownId::Videos) => t!("Videos"),
        }
    }

    fn picture(self, cx: &App) -> Div {
        let (emblem, place) = match self {
            Self::Recent => (art::Emblem::Recent, Place::Recent),
            Self::Gallery => (art::Emblem::Gallery, Place::Gallery),
            Self::Folder(id) => (art::Emblem::for_known(id), Place::Known(id)),
        };
        art::emblem(emblem, px(PICTURE), theme::place_tone(place, cx), false, cx)
    }
}

/// The sidebar, from its top down.
struct Rail {
    /// Its sides.
    x: f32,
    right: f32,
    /// How far down it is drawn.
    y: f32,
    t: Tokens,
}

/// The sidebar: a part of the window, or a card of its own.
pub(super) fn rail(brush: &mut Brush<'_>, plan: &Plan, look: &Look) {
    let is_card = theme::sheet(brush.cx) == SheetShape::Islands;
    let (first, last) = if plan.rail_first {
        (GAP, GAP / 2.)
    } else {
        (GAP / 2., GAP)
    };
    let (x, right) = if is_card {
        (plan.rail + first, plan.rail + plan.rail_wide - last)
    } else {
        (plan.rail, plan.rail + plan.rail_wide)
    };
    let (top, bottom) = (plan.over, brush.high - GAP);
    Region::Rail.within(|| {
        if is_card {
            card(brush, Area::new(x, top, right, bottom), None);
        }
        let mut rail = Rail {
            x,
            right,
            y: top + if is_card { 6. } else { 0. },
            t: brush.tokens(),
        };
        let has_tabs = look.style().tabs == TabsAt::Sidebar;
        // It ends where the window does, or its card.
        let seen = Area::new(x, top, right, if is_card { bottom } else { brush.high });
        let round = if is_card {
            Corners::all(theme::size::RADIUS_SHEET.now())
        } else {
            at_the_corners(seen, brush.all(), plan.outer)
        };
        stuck(brush, seen, StickOn::Sidebar, round);
        let large = size(px(seen.wide()), px(seen.high()));
        let (above, under) = art::kept_clear(theme::stickers(brush.cx), large, brush.cx);
        rail.y += f32::from(above);
        let seen = Area::new(x, top, right, seen.bottom - f32::from(under));
        brush.inside(seen, |brush| {
            if has_tabs {
                rail.tabs(brush, look);
            } else if !is_card {
                rail.y += 6.;
            }
            rail.places(brush);
            rail.drives(brush);
            rail.tags(brush, seen.bottom);
            rail.foot(brush, seen.bottom);
        });
    });
}

impl Rail {
    /// Whether it isn't narrow.
    fn is_roomy(&self) -> bool {
        self.right - self.x >= ROOMY
    }

    /// The words over a part of it, whose middle is `off` further down.
    fn heading(&self, brush: &mut Brush<'_>, text: SharedString, off: f32) {
        let words = Words::of(self.t.muted_foreground)
            .sized(12.)
            .heavy(FontWeight::SEMIBOLD);
        brush.say(text, (self.x + 16., self.y + off), &words);
    }

    /// Words as its rows have them: what isn't shown at the moment stands back a little.
    fn usual(&self) -> Words {
        Words::of(self.t.foreground.opacity(0.9))
    }

    fn tabs(&mut self, brush: &mut Brush<'_>, look: &Look) {
        self.heading(brush, t!("Open tabs"), 14.);
        self.y += 28.;
        let high = row_of(1.75);
        let open = Area::at((self.x + 8., self.y), self.right - self.x - 16., high);
        let mark = theme::tab_mark(brush.cx);
        brush.mark(open, theme::size::RADIUS_TAB.now(), mark, LineAt::Start);
        on_open_tab(brush.cx).within(|| {
            let (t, middle) = (brush.tokens(), open.middle());
            let folder = art::folder(px(PICTURE), theme::folder_tone(brush.cx), None, brush.cx);
            put_picture(brush, self.x + 18., middle, folder);
            let words = Words::of(t.foreground).heavy(FontWeight::MEDIUM);
            let room = self.right - self.x - if self.is_roomy() { 74. } else { 54. };
            brush.say(look.folder(), (self.x + 42., middle), &words.within(room));
            if self.is_roomy() {
                brush.sign(IconName::X, (self.right - 21., middle), 12., t.muted_foreground);
            }
        });
        self.y += high + 2.;
        let middle = self.y + high / 2.;
        let downloads = Known::Folder(KnownId::Downloads);
        let picture = art::known_folder(KnownId::Downloads, px(PICTURE), brush.cx);
        put_picture(brush, self.x + 18., middle, picture);
        let words = Words::of(self.t.muted_foreground).within(self.right - self.x - 54.);
        brush.say(downloads.name(), (self.x + 42., middle), &words);
        self.y += high + 9.;
        brush.rule((self.x + 8., self.y), self.right - self.x - 16., self.t.border);
        self.y += 9.;
    }

    fn places(&mut self, brush: &mut Brush<'_>) {
        self.heading(brush, t!("Quick access"), 12.);
        self.y += 25.;
        let (row, second) = (row_of(2.), f32::midpoint(self.x, self.right));
        if !self.is_roomy() {
            for place in PLACES.into_iter().flatten() {
                let (x, middle) = (self.x + 18., self.y + row / 2.);
                put_picture(brush, x, middle, place.picture(brush.cx));
                let words = self.usual().within(self.right - self.x - 54.);
                brush.say(place.name(), (x + 24., middle), &words);
                self.y += row;
            }
            return;
        }
        for both in PLACES {
            let middle = self.y + row / 2.;
            for (place, x) in both.into_iter().zip([self.x + 14., second + 6.]) {
                let picture = place.picture(brush.cx);
                put_picture(brush, x, middle, picture);
                let room = (self.right - self.x) / 2. - 42.;
                brush.say(place.name(), (x + 22., middle), &self.usual().within(room));
            }
            self.y += row;
        }
    }

    fn drives(&mut self, brush: &mut Brush<'_>) {
        self.y += 10.;
        self.heading(brush, t!("This PC"), 9.);
        self.y += 22.;
        for drive in &World::now().drives {
            self.drive(brush, drive);
        }
        let row = row_of(2.);
        let middle = self.y + row / 2.;
        let tone = theme::place_tone(Place::RecycleBin, brush.cx);
        let bin = art::emblem(art::Emblem::RecycleBin, px(PICTURE), tone, false, brush.cx);
        put_picture(brush, self.x + 33., middle, bin);
        brush.say(t!("Recycle Bin"), (self.x + 58., middle), &self.usual());
        self.y += row + 10.;
    }

    fn drive(&mut self, brush: &mut Brush<'_>, drive: &Drive) {
        let t = &self.t;
        let (high, full) = (row_of(2.375), drive.used >= 0.9);
        let middle = self.y + high / 2. - 3.;
        brush.sign(on_icon(), (self.x + 20., middle), 12., t.muted_foreground.opacity(0.8));
        let emblem = art::Emblem::Drive {
            letter: Some(drive.letter),
            system: drive.letter == 'C',
            nearly_full: full,
        };
        let tone = if full {
            t.destructive
        } else {
            theme::place_tone(Place::Drive, brush.cx)
        };
        let picture = art::emblem(emblem, px(PICTURE), tone, false, brush.cx);
        put_picture(brush, self.x + 33., middle + 1., picture);
        let name = self.usual().within(self.right - self.x - 74.);
        brush.say(drive.name.clone(), (self.x + 58., middle), &name);
        let bar = Area::at((self.x + 58., middle + 12.), self.right - self.x - 74., 4.);
        let taken = Area::at((bar.x, bar.y), bar.wide() * drive.used, 4.);
        let color = if full {
            t.destructive
        } else {
            t.muted_foreground.opacity(0.7)
        };
        brush.fill(bar, px(2.), t.foreground.opacity(0.12));
        brush.fill(taken, px(2.), color);
        self.y += high;
    }

    fn tags(&mut self, brush: &mut Brush<'_>, bottom: f32) {
        // Half of them would be more in the way than none.
        if self.y + 46. >= bottom {
            return;
        }
        let t = self.t.clone();
        self.heading(brush, t!("Tags"), 8.);
        self.y += 20.;
        let middle = self.y + 12.;
        let mut x = self.x + 14.;
        for (tag, count, color) in TAGS {
            let name = Words::of(t.foreground).sized(12.);
            let wide = 40. + brush.measured(tag, &name);
            if x + wide > self.right - 6. {
                break;
            }
            // A tag has the shape and the color it has everywhere.
            brush.lined(
                Area::at((x, self.y), wide, 24.),
                px(12.),
                t.stroke.opacity(0.),
                t.stroke,
            );
            brush.fill(Area::round((x + 12., middle), 8., 8.), px(4.), theme::label_tone(color));
            brush.say(tag, (x + 20., middle), &name);
            let count = glint_model::format::format_count(count);
            let words = Words::of(t.muted_foreground).sized(12.).to(To::End);
            brush.say(count, (x + wide - 9., middle), &words);
            x += wide + 6.;
        }
        self.y += 24.;
    }

    /// Plugins, Themes and Settings at its foot: stacked rows when there is room, a single compact icon row when only
    /// one row fits, and none otherwise.
    fn foot(&self, brush: &mut Brush<'_>, bottom: f32) {
        let high = row_of(2.);
        let items = [
            (art::Emblem::Plugins, t!("Plugins")),
            (art::Emblem::Themes, t!("Themes")),
            (art::Emblem::Settings, t!("Settings")),
        ];
        let full_top = bottom - GAP - high * 3.;
        let compact_top = bottom - GAP - high;
        if self.y + 6. <= full_top {
            brush.rule((self.x + 8., full_top - 4.), self.right - self.x - 16., self.t.border);
            for (ix, (emblem, label)) in items.into_iter().enumerate() {
                let top = full_top + high * glint_model::num::nearest_f32(ix);
                let middle = top + high / 2.;
                let picture = art::emblem(emblem, px(PICTURE), self.t.primary, false, brush.cx);
                put_picture(brush, self.x + 18., middle, picture);
                brush.say(label, (self.x + 42., middle), &Words::of(self.t.muted_foreground));
            }
        } else if self.y + 6. <= compact_top {
            brush.rule(
                (self.x + 8., compact_top - 4.),
                self.right - self.x - 16.,
                self.t.border,
            );
            let middle = compact_top + high / 2.;
            let width = self.right - self.x - 16.;
            let step = width / 3.;
            for (ix, (emblem, _)) in items.into_iter().enumerate() {
                let center_x = self.x + 8. + step * (glint_model::num::nearest_f32(ix) + 0.5);
                let picture = art::emblem(emblem, px(PICTURE), self.t.primary, false, brush.cx);
                put_picture(brush, center_x - PICTURE / 2., middle, picture);
            }
        }
    }
}

/// Draws the `picture` of a place from `x` on.
fn put_picture(brush: &mut Brush<'_>, x: f32, middle: f32, picture: Div) {
    brush.put(Area::at((x, middle - PICTURE / 2.), PICTURE, PICTURE), picture);
}
