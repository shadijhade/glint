//! The window in a picture: what is behind it, its title bar, the sheet the files are on with the tabs over it, and
//! what lies over everything. The parts in it have files of their own.

use super::Look;
use super::brush::{Area, Brush, Words};
use super::rail::ROOMY;
use super::world::World;
use crate::components::pane_head::SheetTop;
use crate::kit::joined::{JoinedTabs, part_fill, round_card, sheet_fill};
use crate::kit::prelude::*;
use crate::theme::glass::{Pane, is_glass};
use crate::theme::{self, Region, Tokens};
use crate::{art, i18n, t};
use glint_model::num::nearest_f32;
use glint_model::paths::KnownId;
use glint_model::style::{
    Address, BarEdge, BarShape, Color, Lines, SheetShape, SidebarAt, StickOn, Sticker, Style, TabsAt,
};

/// The title bar, the sidebar, and the room round a card, as Glint's own window has them.
pub(super) const TITLE: f32 = 48.;
const RAIL: f32 = 228.;
const GAP: f32 = 8.;
/// What the toolbar is in, and how high it is where it goes from side to side, or is flat and over the files.
const DOCK: f32 = 52.;
const FLAT: f32 = 44.;
/// The foot of the window while the toolbar is over the files, and only words are in it.
const FOOT: f32 = 36.;
/// How much room Windows' three buttons take at the end of the title bar.
const BUTTONS: f32 = 101.;
/// How wide a tab is, and how high in rems.
const TAB: f32 = 200.;
const TABS: f32 = 1.875;
/// How much of its strength the window's pattern has under the files, where it is drawn again, and how much its weather.
const PATTERN_UNDER_FILES: f32 = 0.55;
const WEATHER_UNDER_FILES: f32 = 0.6;
/// How large the window's sign is, in the title bar.
const SIGN: f32 = 20.;

/// How wide the sidebar is in a window that is so `wide`. In a narrow one it leaves the files more of it than they would
/// have, as they are what the picture is about.
fn rail_of(wide: f32) -> f32 {
    (RAIL - (700. - wide).max(0.) * 0.37).max(124.)
}

/// How wide each of the two tabs is in a row that is so `wide`, with the sign for another one at its end.
pub(super) fn tab_of(wide: f32) -> f32 {
    ((wide - 28.) / 2.).min(TAB)
}

/// Where the parts of the window are.
pub(super) struct Plan {
    /// Where the sidebar begins, how wide it is, and whether it is at the window's start.
    pub(super) rail: f32,
    pub(super) rail_wide: f32,
    pub(super) rail_first: bool,
    /// How round the corners of the window are.
    pub(super) outer: Pixels,
    pub(super) sheet: Area,
    /// The row of tabs, where there is one over the files.
    tabs: Option<Area>,
    /// Whether the open one of them is a part of the sheet.
    has_folder_tabs: bool,
    pub(super) bar: Area,
    pub(super) files: Area,
    /// The middle of the line that says what is there.
    pub(super) foot: f32,
}

impl Plan {
    pub(super) fn of(style: &Style, brush: &Brush<'_>, outer: Pixels) -> Self {
        let (wide, high) = (brush.wide, brush.high);
        let (shape, edge) = (style.bar.shape, style.bar.edge);
        let (rail_wide, rail_first) = (rail_of(wide), style.sidebar == SidebarAt::Start);
        let apart = style.sheet == SheetShape::Islands;
        let top = edge == BarEdge::Top;
        let (near, far) = match style.sheet {
            SheetShape::Islands => (GAP / 2., GAP),
            SheetShape::Card => (0., GAP),
            SheetShape::Joined | SheetShape::Open => (0., 0.),
        };
        let (x, right) = if rail_first {
            (rail_wide + near, wide - far)
        } else {
            (far, wide - rail_wide - near)
        };
        let air = if apart && shape == BarShape::Strip { GAP } else { 0. };
        let tall = match shape {
            BarShape::Strip => FLAT,
            BarShape::Flat if top => FLAT,
            BarShape::Flat | BarShape::Floating => DOCK,
        };
        let over = if top { tall + air } else { 0. };
        let under = if top { FOOT } else { tall + air * 2. };
        let tabs = style.tabs_at();
        let row = match tabs {
            TabsAt::Sidebar => 0.,
            TabsAt::Top => row_of(TABS) + 4.,
            TabsAt::Folder => row_of(TABS),
        };
        // A tab that is a part of the files' island is right over it.
        let bar_first = apart && tabs == TabsAt::Folder;
        let foot = high - if apart { 0. } else { far };
        let of_island = |more: f32| if apart { more } else { 0. };
        let on_sheet = |more: f32| if apart { 0. } else { more };
        let sheet = Area::new(x, TITLE + row + of_island(over), right, foot - of_island(under));
        let bar_at = if top {
            TITLE + if bar_first { 0. } else { row }
        } else {
            foot - under + air
        };
        Self {
            rail: if rail_first { 0. } else { wide - rail_wide },
            rail_wide,
            rail_first,
            outer,
            sheet,
            tabs: (tabs != TabsAt::Sidebar).then(|| {
                let start = if rail_first { rail_wide + near } else { 0. };
                let top = TITLE + if bar_first { over } else { 0. };
                Area::at((start, top), right - start, row_of(TABS))
            }),
            has_folder_tabs: tabs == TabsAt::Folder,
            bar: Area::at((x, bar_at), right - x, tall),
            files: Area::new(x, sheet.y + on_sheet(over), right, sheet.bottom - on_sheet(under)),
            foot: if top { foot - FOOT / 2. } else { bar_at + tall / 2. },
        }
    }
}

/// How high a row is that is `usual` rem high in Glint's own window.
pub(super) fn row_of(usual: f32) -> f32 {
    theme::size::Row::of(usual).to_pixels(px(16.)).into()
}

/// `round` at the corners that are the window's own and in `area`, and none at the others.
pub(super) fn at_the_corners(area: Area, window: Area, round: Pixels) -> Corners<Pixels> {
    let (left, right) = (area.x <= window.x, area.right >= window.right);
    let (top, bottom) = (area.y <= window.y, area.bottom >= window.bottom);
    let at = |there: bool| if there { round } else { px(0.) };
    Corners {
        top_left: at(top && left),
        top_right: at(top && right),
        bottom_right: at(bottom && right),
        bottom_left: at(bottom && left),
    }
}

/// Everything that is behind the window's parts.
pub(super) fn behind(brush: &mut Brush<'_>, plan: &Plan) {
    let (all, round) = (brush.all(), Corners::all(plan.outer));
    itself(brush, plan.rail_first, round, |brush, t| {
        if art::scene_is_in_head(brush.cx) {
            return None;
        }
        let (chosen, second) = (theme::scene(brush.cx), theme::second(brush.cx));
        let room = size(px(all.wide()), px(all.high()));
        art::scene_swatch(chosen, t, second, room, round, brush.cx)
    });
    if theme::stands_apart(Region::Rail, brush.cx) && theme::sheet(brush.cx) != SheetShape::Islands {
        let rail = Area::at((plan.rail, 0.), plan.rail_wide, all.high());
        Region::Rail.within(|| {
            let ground = brush.tokens().ground;
            brush.fill(rail, at_the_corners(rail, all, plan.outer), ground.paint());
        });
    }
    stuck(brush, all, StickOn::Window, round);
}

/// The window itself, whose corners are `round`: its color, the light on it, the scene that `scene` makes, its pattern
/// and its weather.
pub(super) fn itself(
    brush: &mut Brush<'_>,
    rail_first: bool,
    round: Corners<Pixels>,
    scene: impl FnOnce(&mut Brush<'_>, &Tokens) -> Option<AnyElement>,
) {
    let all = brush.all();
    Region::Window.within(|| {
        let t = theme::settled(brush.cx).clone();
        brush.fill(all, round, theme::window_ground(brush.cx).paint());
        let glow = theme::glow(brush.cx);
        // What comes from a corner is fullest over the sidebar, whatever side that is at.
        let right = rail_first == brush.mirrored;
        if let Some(light) = art::Light::of(glow, theme::glow_colors(brush.cx), t.primary, &t, right) {
            brush.put(all, light.over_all(round));
        }
        if let Some(scene) = scene(brush, &t) {
            brush.put(all, scene);
        }
        on_the_window(brush, all, round, (1., 1.));
    });
}

/// The window's pattern and its weather over all of `area`, so much of each as `share` says.
fn on_the_window(brush: &mut Brush<'_>, area: Area, round: Corners<Pixels>, share: (f32, f32)) {
    let (ink, t) = (theme::texture_color(brush.cx), theme::settled(brush.cx).clone());
    let texture = theme::texture(brush.cx);
    if let Some(pattern) = art::pattern(texture, ink, &t, share.0, brush.turned(round), brush.cx) {
        brush.put(area, pattern);
    }
    if let Some(weather) = art::weather(theme::sky(brush.cx), share.1, brush.cx) {
        // It is drawn for a window, and seen in what it is drawn on.
        let within = |brush: &mut Brush<'_>| brush.put(area, weather);
        brush.inside(area, within);
    }
}

/// What the theme has stuck `on` a part of the window, which is `area`.
pub(super) fn stuck(brush: &mut Brush<'_>, area: Area, on: StickOn, round: Corners<Pixels>) {
    let stuck = art::stickers(theme::stickers(brush.cx), on, brush.turned(round), brush.cx);
    put_in(brush, area, stuck);
}

/// What of `all` is stuck on a head, which is `area`, behind the `lines` that are written there.
pub(super) fn stuck_on_head(
    brush: &mut Brush<'_>,
    all: &[Sticker],
    area: Area,
    lines: art::Lines,
    round: Corners<Pixels>,
) {
    let stuck = art::stickers_on_head(all, lines, brush.turned(round), brush.cx);
    put_in(brush, area, stuck);
}

/// What of `all` is stuck `on` a part of the window, which is `area`.
pub(super) fn stuck_of(brush: &mut Brush<'_>, all: &[Sticker], area: Area, on: StickOn, round: Corners<Pixels>) {
    let stuck = art::stickers(all, on, brush.turned(round), brush.cx);
    put_in(brush, area, stuck);
}

/// Puts `made` over all of `area`, and shows nothing of it beyond.
fn put_in(brush: &mut Brush<'_>, area: Area, made: Option<AnyElement>) {
    if let Some(made) = made {
        brush.inside(area, |brush| brush.put(area, made));
    }
}

/// What lies over everything: what is stuck there, the film, and the line Windows draws round a window.
pub(super) fn over(brush: &mut Brush<'_>, plan: &Plan, look: &Look) {
    let (all, round) = (brush.all(), Corners::all(plan.outer));
    stuck(brush, all, StickOn::Top, round);
    if let Some(film) = art::film(theme::film(brush.cx), round, brush.cx) {
        brush.put(all, film);
    }
    if let Some(line) = Region::Window.within(|| edge(look.style().lines, brush.cx)) {
        brush.lined(all, round, transparent_black(), line);
    }
}

/// The line round the window: Windows' own, or one as plain as the theme's lines are.
fn edge(lines: Lines, cx: &App) -> Option<Hsla> {
    let t = theme::tokens(cx);
    let chrome = theme::as_color(t.chrome);
    match lines {
        Lines::None => None,
        Lines::Clear | Lines::Bold => Some(t.chrome.blend(t.stroke)),
        Lines::Soft if chrome.contrast(Color::WHITE) > 3. => Some(white().opacity(0.14)),
        Lines::Soft => Some(black().opacity(0.16)),
    }
}

/// The title bar: Glint's mark, the way back and the address.
pub(super) fn title_bar(brush: &mut Brush<'_>, plan: &Plan, look: &Look) {
    let bar = Area::new(0., 0., brush.wide, TITLE);
    let apart = theme::stands_apart(Region::Title, brush.cx);
    let rail_apart = theme::stands_apart(Region::Rail, brush.cx) && theme::sheet(brush.cx) != SheetShape::Islands;
    // What is over the sidebar's own color goes with that, while the title bar has none.
    let on = |over_rail: bool| {
        if over_rail && rail_apart && !apart {
            Region::Rail
        } else {
            Region::Title
        }
    };
    // Windows has its buttons at the right in every language.
    let (before, after) = if brush.mirrored { (BUTTONS, 0.) } else { (0., BUTTONS) };
    let start = if plan.rail_first {
        plan.rail_wide + 15.
    } else {
        before + if brush.is_narrow() { 60. } else { 143. }
    };
    let all = brush.all();
    if apart {
        Region::Title.within(|| {
            let ground = brush.tokens().ground;
            brush.fill(bar, at_the_corners(bar, all, plan.outer), ground.paint());
        });
    }
    on(plan.rail_first).within(|| emblem(brush, before + 18., start - 16.));
    let of_buttons = if brush.mirrored {
        plan.rail_first
    } else {
        !plan.rail_first
    };
    on(of_buttons).within(|| buttons(brush));
    Region::Title.within(|| {
        let t = brush.tokens();
        let (shown, field) = beside_the_signs(start, brush.wide - after - 8.);
        let signs = [back_icon(), forward_icon(), IconName::ArrowUp, IconName::RotateCw];
        for (nth, sign) in signs.into_iter().enumerate().take(shown) {
            // There is nothing to go forward to.
            let color = if nth == 1 {
                t.foreground.opacity(0.4)
            } else {
                t.foreground
            };
            brush.sign(sign, (start + nearest_f32(nth) * 32., TITLE / 2.), 16., color);
        }
        address(brush, field, look, &t);
    });
}

/// How many of the signs before the address there is room for from `start` on, and where the address is then, which ends at
/// `end`.
pub(super) fn beside_the_signs(start: f32, end: f32) -> (usize, Area) {
    /// How wide the address is at the least, while a sign can give way to it.
    const LEAST: f32 = 120.;
    let from = |signs: usize| start + nearest_f32(signs) * 32. - 10.;
    let signs = (2..=4).rev().find(|signs| end - from(*signs) >= LEAST).unwrap_or(1);
    (signs, Area::new(from(signs), 7., end, 41.))
}

/// What stands for the window at its corner: Glint's mark, or what the theme has in its place, up to `end`.
fn emblem(brush: &mut Brush<'_>, x: f32, end: f32) {
    let middle = TITLE / 2.;
    let color = brush.tokens().primary;
    let own = theme::emblem(brush.cx).and_then(|own| art::motif(own, px(SIGN), art::Pose::UPRIGHT, color, brush.cx));
    let Some((own, room)) = own else {
        let logo = art::logo(px(SIGN), brush.cx);
        return brush.put(Area::at((x, middle - SIGN / 2.), SIGN, SIGN), logo);
    };
    let (wide, high) = (f32::from(room.width), f32::from(room.height));
    let place = Area::round((x + wide.max(SIGN) / 2., middle), wide, high);
    brush.inside(Area::new(x, 0., end, TITLE), |brush| brush.put(place, own));
}

/// Windows' three buttons, or the dots the theme has in their place. They are at the right in every language.
fn buttons(brush: &mut Brush<'_>) {
    const DOT: f32 = 13.;
    let places = [84.8, 51.2, 17.6].map(|off| if brush.mirrored { off } else { brush.wide - off });
    let t = brush.tokens();
    if let Some(dots) = theme::button_dots(brush.cx) {
        for (x, color) in places.into_iter().zip([dots.minimize, dots.maximize, dots.close]) {
            // Round whatever the corners of the others are.
            brush.fill(Area::round((x, TITLE / 2.), DOT, DOT), px(DOT / 2.), color);
        }
        return;
    }
    let signs = [
        IconName::WindowMinimize,
        IconName::WindowMaximize,
        IconName::WindowClose,
    ];
    for (x, sign) in places.into_iter().zip(signs) {
        brush.sign(sign, (x, TITLE / 2.), 14., t.foreground);
    }
}

/// The address and what searches in it.
fn address(brush: &mut Brush<'_>, field: Area, look: &Look, t: &Tokens) {
    /// How much wider than its name a folder is in an address.
    const STEP: f32 = 32.;
    /// How narrow it is with the folder alone in it.
    const NARROW: f32 = 220.;
    let middle = TITLE / 2.;
    let round = match theme::address(brush.cx) {
        Address::Box => Some(theme::size::RADIUS_FIELD.now()),
        Address::Pill => Some(theme::size::RADIUS_PILL.now()),
        Address::Line | Address::Plain => None,
    };
    if let Some(round) = round {
        if !brush.glass(field, round, Pane::Field, t.glass) {
            brush.lined(field, round, t.glass, t.stroke);
        }
    } else if theme::address(brush.cx) == Address::Line {
        brush.rule((field.x, field.bottom - 1.), field.wide(), t.input);
    }
    let quiet = Words::of(t.muted_foreground);
    let (name, open) = (look.folder(), Words::of(t.foreground).heavy(FontWeight::MEDIUM));
    let drive = World::now().drives[1].name.clone();
    // What is searched for has a third of the field at least, or no more than its word needs, and the address the rest:
    // with the drive as long as there is room for the folder's whole name beside it.
    let (search, word) = (t!("Search {folder}", folder = look.folder()), t!("Search"));
    let usual = field.x + field.wide() * 0.62;
    let least = field.right - brush.measured(word.clone(), &quiet) - 48.;
    let folder = brush.measured(name.clone(), &open) + STEP;
    let both = field.x + 19. + brush.measured(drive.clone(), &quiet) + STEP + folder + 40.;
    let is_narrow = field.wide() < NARROW;
    let part = if is_narrow {
        field.right + 20.
    } else if both > usual {
        usual.max(least)
    } else {
        usual
    };
    let drive = (both <= part && !is_narrow).then_some((drive, quiet.clone()));
    let mut x = field.x + 19.;
    brush.sign(IconName::Monitor, (x, middle), 16., t.muted_foreground);
    for (text, words) in drive.into_iter().chain([(name, open)]) {
        x += 24.;
        brush.sign(on_icon(), (x, middle), 12., t.muted_foreground.opacity(0.8));
        x += 14.;
        x += brush.say(text, (x, middle), &words.within((part - x - 30.).max(24.))) - 6.;
    }
    if is_narrow {
        return;
    }
    brush.sign(on_icon(), (x + 24., middle), 12., t.muted_foreground.opacity(0.8));
    let part = part.max(x + 40.);
    brush.post((part, 15.), 18., t.stroke);
    brush.sign(IconName::Search, (part + 18., middle), 16., t.muted_foreground);
    let room = field.right - part - 40.;
    let search = if brush.measured(search.clone(), &quiet) > room {
        word
    } else {
        search
    };
    brush.say(search, (part + 32., middle), &quiet.within(room));
}

/// The arrow between a folder and what is in it.
pub(super) fn on_icon() -> IconName {
    if i18n::is_rtl() {
        IconName::ChevronLeft
    } else {
        IconName::ChevronRight
    }
}

/// How round the sheet is at each of its corners.
pub(super) fn corners(brush: &Brush<'_>, plan: &Plan) -> Corners<Pixels> {
    let round = theme::size::RADIUS_SHEET.now();
    match theme::sheet(brush.cx) {
        SheetShape::Card | SheetShape::Islands => Corners::all(round),
        SheetShape::Open => Corners::default(),
        // Part of the window, it has one round corner: where the title bar and the sidebar meet. Those at the window's
        // foot are the window's own.
        SheetShape::Joined if plan.rail_first => Corners {
            top_left: round,
            bottom_right: plan.outer,
            ..Corners::default()
        },
        SheetShape::Joined => Corners {
            top_right: round,
            bottom_left: plan.outer,
            ..Corners::default()
        },
    }
}

/// How round what is at the top of the files is at its corners: as the sheet is, while the toolbar isn't over it.
pub(super) fn top_corners(brush: &Brush<'_>, plan: &Plan) -> Corners<Pixels> {
    if plan.files.y > plan.sheet.y {
        return Corners::default();
    }
    Corners {
        bottom_left: px(0.),
        bottom_right: px(0.),
        ..corners(brush, plan)
    }
}

/// The sheet the files are on.
pub(super) fn sheet(brush: &mut Brush<'_>, plan: &Plan) {
    let (sheet, round) = (plan.sheet, corners(brush, plan));
    match theme::sheet(brush.cx) {
        SheetShape::Card | SheetShape::Islands => card(brush, sheet, open_tab(brush, plan)),
        SheetShape::Joined => {
            let fill = sheet_fill(brush.cx);
            if !brush.glass(sheet, round, Pane::Sheet, fill) {
                brush.fill(sheet, round, fill);
                grounds(brush, sheet, round);
            }
        }
        // The files are on the window itself.
        SheetShape::Open => {}
    }
    stuck(brush, sheet, StickOn::Files, round);
}

/// The tabs over the sheet, and the line round it, which is open where the open tab is a part of it.
pub(super) fn sheet_line(brush: &mut Brush<'_>, plan: &Plan, look: &Look) {
    let round = corners(brush, plan);
    let tab = open_tab(brush, plan);
    let widths = match theme::sheet(brush.cx) {
        SheetShape::Card | SheetShape::Islands => Some(Edges::all(px(1.))),
        // It goes on past the window's edges, where it has no line.
        SheetShape::Joined => Some(Edges {
            top: px(1.),
            left: px(if plan.rail_first { 1. } else { 0. }),
            right: px(if plan.rail_first { 0. } else { 1. }),
            bottom: px(0.),
        }),
        // A tab that belongs to the files says where they begin.
        SheetShape::Open => tab.map(|_| Edges {
            top: px(1.),
            ..Edges::default()
        }),
    };
    // Glass has an edge of its own.
    if let Some(widths) = widths.filter(|_| !is_glass(Pane::Sheet, brush.cx)) {
        outlined(brush, plan.sheet, widths, round, tab);
    }
    if let Some(row) = plan.tabs {
        tabs(brush, row, tab, look);
    }
}

/// Where the open tab is, where that is a part of the sheet under it. No tab is over a round corner of the sheet.
fn open_tab(brush: &Brush<'_>, plan: &Plan) -> Option<Area> {
    let row = plan.tabs.filter(|_| plan.has_folder_tabs)?;
    let round = f32::from(theme::size::RADIUS_SHEET.now());
    let aside = if round > 0. { round + 4. } else { 0. };
    let after = f32::from(corners(brush, plan).top_left);
    let start = (row.x + aside).max(plan.sheet.x + after);
    Some(Area::at((start, row.y), tab_of(row.right - start), row.high()))
}

/// The line round a sheet, open where a tab is that is a part of it.
fn outlined(brush: &mut Brush<'_>, sheet: Area, widths: Edges<Pixels>, round: Corners<Pixels>, tab: Option<Area>) {
    let line = brush.tokens().stroke;
    let Some(tab) = tab else {
        return brush.edged(sheet, round, transparent_black(), widths, line);
    };
    let tabs = JoinedTabs::of([brush.place(tab)]);
    let line = tabs.line(brush.turned_edges(widths), brush.turned(round), brush.thin(line));
    brush.put(sheet, line);
}

/// A card that lies on the window, in the colors of the part of it that is being drawn. A `tab` can be a part of it.
pub(super) fn card(brush: &mut Brush<'_>, area: Area, tab: Option<Area>) {
    let (part, round) = (Region::now(), theme::size::RADIUS_SHEET.now());
    let pane = if part == Region::Sheet {
        Pane::Sheet
    } else {
        Pane::Panel
    };
    let fill = part_fill(brush.cx);
    if brush.glass(area, round, pane, fill.middle()) {
        return;
    }
    let tabs = tab.map(|tab| JoinedTabs::of([brush.place(tab)]));
    let shadow = round_card(round, tabs, brush.cx);
    brush.put(area, shadow);
    brush.fill(area, round, fill.paint());
    if part == Region::Sheet || !theme::stands_apart(part, brush.cx) {
        grounds(brush, area, Corners::all(round));
    }
}

/// What is on a sheet under everything else: the window's pattern and its weather once more. The more is seen through the
/// sheet, the more of them is.
fn grounds(brush: &mut Brush<'_>, area: Area, round: Corners<Pixels>) {
    let through = theme::glow(brush.cx).through.share() * 2.;
    let share = |usual: f32| (usual * through).min(1.);
    on_the_window(
        brush,
        area,
        round,
        (share(PATTERN_UNDER_FILES), share(WEATHER_UNDER_FILES)),
    );
}

/// The tabs in their `row` over the files. Where the open one is a part of the sheet, it is `joined`.
fn tabs(brush: &mut Brush<'_>, row: Area, joined: Option<Area>, look: &Look) {
    let start = row.x + 6.;
    let open = joined.unwrap_or_else(|| Area::at((start, row.y), tab_of(row.right - start), row.high()));
    if let Some(tab) = joined {
        joined_tab(brush, tab, look);
    }
    Region::Window.within(|| {
        if joined.is_none() {
            let place = Area::new(open.x + 1., open.y, open.right - 1., open.bottom);
            let mark = theme::tab_mark(brush.cx);
            brush.mark(place, theme::size::RADIUS_TAB.now(), mark, LineAt::Foot);
            on_open_tab(brush.cx).within(|| tab_words(brush, open, look));
        }
        let t = brush.tokens();
        let middle = open.middle() - if joined.is_some() { 2. } else { 0. };
        let downloads = art::known_folder(KnownId::Downloads, px(18.), brush.cx);
        brush.put(Area::at((open.right + 11., middle - 9.), 18., 18.), downloads);
        let words = Words::of(t.muted_foreground).within(open.wide() - 43.);
        brush.say(t!("Downloads"), (open.right + 35., middle), &words);
        let more = open.right + open.wide() + 14.;
        brush.sign(IconName::Plus, (more, middle), 14., t.muted_foreground);
    });
}

/// The part of the window whose colors has what is on something that is marked.
pub(super) fn marked(cx: &App) -> Region {
    on_mark(theme::marks_are_solid(cx))
}

/// The same for what is on the open tab.
pub(super) fn on_open_tab(cx: &App) -> Region {
    on_mark(theme::tabs_are_solid(cx))
}

/// The part whose colors has what is on a mark, which is the whole color or not.
fn on_mark(is_solid: bool) -> Region {
    if is_solid { Region::Mark } else { Region::now() }
}

/// What is on the open tab. A narrow one has nothing to close it with, so that more of its name is seen.
fn tab_words(brush: &mut Brush<'_>, tab: Area, look: &Look) {
    let (t, middle) = (brush.tokens(), tab.middle());
    let folder = art::folder(px(18.), theme::folder_tone(brush.cx), None, brush.cx);
    brush.put(Area::at((tab.x + 11., middle - 9.), 18., 18.), folder);
    let closes = tab.wide() >= ROOMY;
    let words = Words::of(t.foreground).heavy(FontWeight::MEDIUM);
    let room = tab.wide() - if closes { 66. } else { 43. };
    brush.say(look.folder(), (tab.x + 35., middle), &words.within(room));
    if closes {
        brush.sign(IconName::X, (tab.right - 16., middle), 12., t.muted_foreground);
    }
}

/// The open tab where it is a part of the sheet, which goes on in it.
fn joined_tab(brush: &mut Brush<'_>, tab: Area, look: &Look) {
    let round = theme::size::RADIUS_TAB_JOINED.now().min(px(tab.high() / 2.));
    let top = Corners {
        top_left: round,
        top_right: round,
        ..Corners::default()
    };
    let t = brush.tokens();
    let head = SheetTop::with(look.style(), true, || None, brush.cx);
    // On the window itself it is a part of that.
    if theme::sheet(brush.cx) != SheetShape::Open || head.region != Region::Sheet {
        brush.fill(tab, top, head.fill);
    }
    if let Some(wash) = head.wash {
        brush.fill(tab, top, wash);
    }
    let sides = Edges {
        bottom: px(0.),
        ..Edges::all(px(1.))
    };
    brush.edged(tab, top, transparent_black(), sides, t.stroke);
    head.region.within(|| {
        let mark = theme::tab_mark(brush.cx);
        if let Some(line) = mark.line {
            brush.edge_line(tab, line, LineAt::Head);
        }
        tab_words(brush, tab, look);
    });
}
