//! Glint's window in small, as a theme dresses it: its colors and what is behind them, its corners, its pictures of
//! folders and files, and where its parts stand. It is for a picture so small that nothing in it can be read: a line
//! stands for each name. A larger one is [`crate::components::miniature`].

use crate::art::{Lettering, Pose};
use crate::components::pane_head::cover::region;
use crate::components::pane_head::has_strip;
use crate::kit::prelude::*;
use crate::theme::{self, Dress, Inks, Region, Tokens};
use crate::{art, i18n};
use glint_model::num::saturating_i16;
use glint_model::style::{
    Address, BarAlign, BarEdge, BarShape, Buttons, Color, Corners as Round, Drawings, HeadAlign, HeadCover, HeadSize,
    Lines, Marks, Role as Tint, Rows, SheetShape, SidebarAt, StickOn, Sticker, Style, TabsAt,
};
use gpui_kit::base::StyledExt as _;

/// How big the picture is at its own size.
const SIZE: (f32, f32) = (144., 88.);
/// How wide the window is that it is a picture of, which stickers are placed in.
const WINDOW: f32 = 1080.;
/// How high the title bar is, and how wide the sidebar.
const TITLE: f32 = 11.;
const RAIL: f32 = 38.;
/// How high the row with the address is that is under a title bar with tabs in it, and the toolbar.
const ADDRESS: f32 = 10.;
const BAR: f32 = 10.;
/// The room round a card.
const GAP: f32 = 3.;
/// The round corners of the window, which are Windows' own.
const OUTER: Pixels = px(8.);
/// How wide the lines are that stand for the names of the files, and what each of them is: a folder where there is no color.
const FILES: [(f32, Option<Tint>); 7] = [
    (28., None),
    (44., None),
    (34., None),
    (48., Some(Tint::Blue)),
    (38., Some(Tint::Green)),
    (24., Some(Tint::Purple)),
    (42., Some(Tint::Orange)),
];

/// What a picture is drawn from.
struct Picture<'a> {
    dress: &'a Dress,
    style: &'a Style,
    inks: Inks,
    /// How many times its own size it is.
    times: f32,
}

/// Glint's window in the colors of `dress` and laid out as `style` says, `times` its own size.
pub(crate) fn window(dress: &Dress, style: &Style, times: f32, cx: &mut App) -> Div {
    let sheet = dress.of(Region::Sheet);
    let own = style.palette(sheet.dark).second();
    let second = own.unwrap_or_else(|| theme::as_color(sheet.folder));
    let picture = Picture {
        dress,
        style,
        inks: Inks::new(sheet, style, second),
        times,
    };
    art::dressed(style, sheet, second, || picture.draw(second, cx))
}

/// A layer over all of what it is in.
fn layer() -> Div {
    div().absolute().inset_0()
}

impl Picture<'_> {
    fn px(&self, at: f32) -> Pixels {
        px(at * self.times)
    }

    fn of(&self, region: Region) -> &Tokens {
        self.dress.of(region)
    }

    /// The radius of a corner that is `usual` where corners are Glint's own, and `own` where these have others.
    fn corner(&self, usual: f32, own: Option<Round>) -> Pixels {
        self.px(usual * own.unwrap_or(self.style.corners).times())
    }

    fn rail_is_left(&self) -> bool {
        (self.style.sidebar == SidebarAt::Start) != i18n::is_rtl()
    }

    /// A line of text.
    fn line(&self, wide: f32, high: f32, color: Hsla) -> Div {
        div()
            .flex_none()
            .h(self.px(high))
            .w(self.px(wide))
            .rounded_full()
            .bg(color)
    }

    fn draw(&self, second: Color, cx: &mut App) -> Div {
        let room = size(self.px(SIZE.0), self.px(SIZE.1));
        let stroke = self.of(Region::Window).stroke;
        div()
            .relative()
            .flex_none()
            .w(room.width)
            .h(room.height)
            .rounded(OUTER)
            .overflow_hidden()
            .bg(self.dress.window().paint())
            .children(self.behind(second, room, cx))
            .child(self.body(room, cx))
            .children(self.stickers(StickOn::Top, room, cx))
            .children(art::film(self.style.film, Corners::all(OUTER), cx).map(|film| film.opacity(0.7)))
            .child(layer().rounded(OUTER).border_1().border_color(stroke))
    }

    /// What is behind the window's parts: the light, the scene, the pattern, the sidebar's own color and stickers.
    fn behind(&self, second: Color, room: Size<Pixels>, cx: &mut App) -> Vec<AnyElement> {
        let (t, dark) = (self.of(Region::Window), self.is_dark());
        let palette = self.style.palette(dark);
        let accent = theme::as_color(self.of(Region::Sheet).primary);
        let right = !self.rail_is_left();
        let light = art::Light::of(self.style.glow, palette.glow_or(accent), t.primary, t, right);
        let light = light.map(|light| layer().child(light.over_all(Corners::all(OUTER))).into_any_element());
        let mut under: Vec<AnyElement> = light.into_iter().collect();
        if self.cover() != HeadCover::Scene || self.has_head_drawing() {
            let scene = self.style.scene_in(dark);
            under.extend(art::scene_swatch(scene, t, second, room, Corners::all(OUTER), cx));
        }
        let texture = self.style.texture_in(dark);
        let pattern = art::pattern(texture, palette.pattern_color, t, 1., Corners::all(OUTER), cx);
        under.extend(pattern.map(IntoElement::into_any_element));
        if self.dress.has(Region::Title) {
            let ground = self.of(Region::Title).ground.paint();
            let strip = div().absolute().top_0().left_0().right_0().h(self.px(TITLE));
            under.push(strip.rounded_t(OUTER).bg(ground).into_any_element());
        }
        if self.dress.has(Region::Rail) && self.style.sheet != SheetShape::Islands {
            let ground = self.of(Region::Rail).ground.paint();
            let rail = div().absolute().top_0().bottom_0().w(self.px(RAIL)).bg(ground);
            let rail = if right {
                rail.right_0().rounded_r(OUTER)
            } else {
                rail.left_0().rounded_l(OUTER)
            };
            under.push(rail.into_any_element());
        }
        under.extend(self.stickers(StickOn::Window, room, cx));
        under
    }

    /// The stickers that are on `on`, in a part of the picture that has `room`.
    fn stickers(&self, on: StickOn, room: Size<Pixels>, cx: &App) -> Vec<AnyElement> {
        let small = self.px(SIZE.0) / px(WINDOW);
        let sides = |of: Size<Pixels>| (f32::from(of.width), f32::from(of.height));
        let near = |off: i16| saturating_i16(f64::from(f32::from(off) * small));
        let one = |sticker: &Sticker| {
            let high = px(f32::from(sticker.size) * small);
            let color = theme::of_color(self.inks.color(sticker.ink));
            let (drawn, own) = art::motif(&sticker.draw, high, sticker.into(), color, cx)?;
            let placed = Sticker {
                x: near(sticker.x),
                y: near(sticker.y),
                ..sticker.clone()
            };
            let (x, y) = placed.place(sides(room), sides(own));
            let stuck = div()
                .absolute()
                .top(px(y))
                .opacity(sticker.strength.share())
                .child(drawn);
            let stuck = if i18n::is_rtl() {
                stuck.right(px(x))
            } else {
                stuck.left(px(x))
            };
            Some(stuck.into_any_element())
        };
        let here = self.style.stickers.iter().filter(|sticker| sticker.is_on(on));
        here.filter_map(one).collect()
    }

    fn body(&self, room: Size<Pixels>, cx: &mut App) -> Div {
        let over = self
            .style
            .tabs
            .are_over_files()
            .then(|| self.tabs(self.of(Region::Window)));
        let wide = room.width - self.px(RAIL);
        let joined = self.style.sheet == SheetShape::Joined;
        let gap = self.px(if joined { 0. } else { GAP });
        let sheet = self.sheet(size(wide, room.height - self.px(self.over_files())), cx);
        let files = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .children(over)
            .child(col().flex_1().min_h_0().w_full().px(gap).pb(gap).child(sheet))
            .into_any_element();
        let rail = self.rail(cx);
        let parts = match self.style.sidebar {
            SidebarAt::Start => [rail, files],
            SidebarAt::End => [files, rail],
        };
        col()
            .relative()
            .size_full()
            .child(self.title_bar(cx))
            .children(self.rows(cx))
            .child(row_start().items_start().flex_1().min_h_0().w_full().children(parts))
    }

    /// How much of the window is over the sidebar and the files.
    fn over_files(&self) -> f32 {
        if self.style.tabs != TabsAt::Title {
            return TITLE;
        }
        let bar = if self.style.bar_is_under_address() { BAR } else { 0. };
        let under = if self.has_card_of_rows() { GAP } else { 0. };
        TITLE + ADDRESS + bar + under
    }

    /// Whether the rows under a title bar with tabs in it are on a card, as the files are.
    fn has_card_of_rows(&self) -> bool {
        self.style.tabs_are_joined() && matches!(self.style.sheet, SheetShape::Card | SheetShape::Islands)
    }

    /// The rows under a title bar with tabs in it: the address, and the toolbar where it is one of them.
    fn rows(&self, cx: &App) -> Option<Div> {
        if self.style.tabs != TabsAt::Title {
            return None;
        }
        let of_bar = has_strip(self.style, Some(self.style.bar_at())) && self.dress.has(Region::Bar);
        let t = self.of(if of_bar { Region::Bar } else { Region::Sheet });
        let address = row_start().flex_none().w_full().h(self.px(ADDRESS)).px(self.px(4.));
        let rows = col()
            .flex_none()
            .child(address.child(self.address(t).flex_1()))
            .children(self.style.bar_is_under_address().then(|| self.bar(cx)));
        if !self.style.tabs_are_joined() {
            return Some(rows.w_full());
        }
        let rows = rows.bg(self.fill_of_rows()).border_color(self.line_of(t));
        Some(if self.has_card_of_rows() {
            let round = self.corner(5., self.style.round.sheet);
            rows.mx(self.px(GAP))
                .mb(self.px(GAP))
                .rounded(round)
                .border_1()
                .overflow_hidden()
        } else {
            rows.w_full().border_t_1().border_b_1()
        })
    }

    /// What the rows under a title bar with tabs in it are filled with, and so the tab that is a part of them.
    fn fill_of_rows(&self) -> Background {
        let sheet = self.of(Region::Sheet);
        match (
            has_strip(self.style, Some(self.style.bar_at())),
            self.dress.has(Region::Bar),
        ) {
            (true, true) => self.of(Region::Bar).ground.paint(),
            (true, false) => sheet.popover.into(),
            (false, _) => sheet.background.into(),
        }
    }

    /// The lines round the window's parts, in one that has the colors `t`.
    fn line_of(&self, t: &Tokens) -> Hsla {
        if self.style.lines == Lines::None {
            t.stroke.opacity(0.)
        } else {
            t.stroke
        }
    }

    /// The bar at the window's top: Glint's mark or the theme's, the address or the tabs, and the window's own buttons.
    fn title_bar(&self, cx: &App) -> Div {
        let t = self.of(Region::Title);
        let mark = self.style.emblem.as_ref().and_then(|emblem| {
            let color = theme::of_color(self.inks.of(Tint::Accent));
            Some(art::motif(emblem, self.px(7.), Pose::UPRIGHT, color, cx)?.0)
        });
        let mark = mark.unwrap_or_else(|| {
            let round = self.corner(1.5, self.style.round.controls);
            div().size(self.px(5.)).rounded(round).bg(t.primary).into_any_element()
        });
        let dots = match self.style.buttons {
            Buttons::Dots => [Tint::Yellow, Tint::Green, Tint::Red].map(|tint| {
                let color = theme::of_color(self.inks.of(tint));
                div().size(self.px(2.5)).rounded_full().bg(color)
            }),
            // A line, a square and a dot for the diamond: so small, that is what is seen of them.
            Buttons::Geometric => {
                let ink = t.foreground.opacity(0.5);
                [
                    self.line(2.5, 1., ink),
                    div().size(self.px(2.5)).border_1().border_color(ink),
                    div().size(self.px(2.5)).rounded(self.px(0.8)).bg(ink),
                ]
            }
            Buttons::Windows | Buttons::Own => {
                [2.5, 2.5, 2.5].map(|wide| self.line(wide, 1., t.foreground.opacity(0.4)))
            }
        };
        let has_tabs = self.style.tabs == TabsAt::Title;
        let middle = if has_tabs {
            self.tabs(t).h_full().flex_1()
        } else {
            self.address(t).w(self.px(52.))
        };
        row_start()
            .flex_none()
            .w_full()
            .h(self.px(TITLE))
            .px(self.px(5.))
            .when(!has_tabs, Styled::justify_between)
            .child(mark)
            .child(middle)
            .child(row_start().gap(self.px(3.)).children(dots))
    }

    /// The address, on a part of the window that has the colors `t`.
    fn address(&self, t: &Tokens) -> Div {
        let words = self.line(16., 1.5, t.foreground.opacity(0.4));
        let field = row_start().h(self.px(6.)).px(self.px(3.)).child(words);
        let round = self.corner(2., self.style.round.controls);
        match self.style.address {
            Address::Box => field.rounded(round).bg(t.glass).border_1().border_color(t.stroke),
            Address::Pill => field.rounded_full().bg(t.glass).border_1().border_color(t.stroke),
            Address::Line => field.border_b_1().border_color(t.foreground.opacity(0.35)),
            Address::Plain => field,
        }
    }

    /// The row of tabs, on a part of the window that has the colors `t`.
    fn tabs(&self, t: &Tokens) -> Div {
        let joined = self.style.tabs_are_joined();
        let front_fill = if self.style.tabs == TabsAt::Title {
            self.fill_of_rows()
        } else {
            self.of(Region::Sheet).background.into()
        };
        let round = self.corner(2.5, self.style.round.tabs);
        let tab = |front: bool| {
            let line = self.line(13., 2., t.foreground.opacity(if front { 0.6 } else { 0.28 }));
            let tab = row_start().flex_none().px(self.px(4.)).child(line);
            match (joined, front) {
                (true, true) => tab.h(self.px(8.)).rounded_t(round).bg(front_fill),
                (true, false) => tab.h(self.px(8.)),
                (false, true) => tab.h(self.px(7.)).rounded(round).bg(t.current),
                (false, false) => tab.h(self.px(7.)),
            }
        };
        row_start()
            .flex_none()
            .h(self.px(9.))
            .px(self.px(5.))
            .gap(self.px(2.))
            .when(joined, Styled::items_end)
            .children([tab(true), tab(false), tab(false)])
    }

    /// The sidebar: the tab that is open, where it lists them, and places.
    fn rail(&self, cx: &App) -> AnyElement {
        let t = self.of(Region::Rail);
        let round = self.corner(2., self.style.round.rows);
        let tints = [
            Tint::Accent,
            Tint::Blue,
            Tint::Teal,
            Tint::Purple,
            Tint::Orange,
            Tint::Green,
        ];
        let places = tints.into_iter().zip([13., 17., 11., 15., 12., 16.]).enumerate();
        let places = places.map(|(nth, (tint, wide))| {
            let here = nth == 0;
            let color = theme::of_color(self.inks.of(tint));
            let sign = div()
                .flex_none()
                .size(self.px(3.5))
                .rounded(self.corner(1., None))
                .bg(color);
            let place = row_start()
                .flex_none()
                .h(self.px(7.5))
                .px(self.px(3.))
                .gap(self.px(3.))
                .rounded(round)
                .child(sign)
                .child(self.line(wide, 2., t.foreground.opacity(if here { 0.7 } else { 0.35 })));
            if here { self.marked(place, t.current, t) } else { place }
        });
        let tab = (self.style.tabs == TabsAt::Sidebar).then(|| {
            row_start()
                .flex_none()
                .h(self.px(9.))
                .px(self.px(2.))
                .gap(self.px(2.5))
                .child(art::folder(self.px(6.), t.folder, None, cx))
                .child(self.line(14., 2.5, t.foreground.opacity(0.55)))
        });
        let high = SIZE.1 - self.over_files();
        let large = size(self.px(RAIL), self.px(high));
        let under = self.stickers(StickOn::Sidebar, large, cx);
        let small = self.px(SIZE.0) / px(WINDOW);
        let (above, _) = art::kept_clear(&self.style.stickers, large.map(|side| side / small), cx);
        let rail = col()
            .relative()
            .flex_none()
            .w(self.px(RAIL))
            .h_full()
            .px(self.px(3.))
            .pt(self.px(2.) + above * small)
            .gap(self.px(1.5))
            .overflow_hidden()
            .children(under)
            .children(tab)
            .children(places);
        if self.style.sheet != SheetShape::Islands {
            return rail.into_any_element();
        }
        let (left, right) = if self.rail_is_left() { (GAP, 0.) } else { (0., GAP) };
        rail.w(self.px(RAIL - GAP))
            .h(self.px(high - GAP))
            .ml(self.px(left))
            .mr(self.px(right))
            .rounded(self.corner(4., self.style.round.sheet))
            .bg(t.ground.paint())
            .border_1()
            .border_color(t.stroke)
            .into_any_element()
    }

    /// `row` as what is chosen among others is marked, where a fill does it with `fill`.
    fn marked(&self, row: Div, fill: Hsla, t: &Tokens) -> Div {
        match self.style.marks {
            Marks::Fill | Marks::Glow => row.bg(fill),
            Marks::Solid => row.bg(self.of(Region::Mark).ground.paint()),
            Marks::Outline | Marks::Brackets | Marks::Frame => row.border_1().border_color(t.primary),
            Marks::Line => {
                let line = div().absolute().top(self.px(1.)).bottom(self.px(1.)).w(self.px(1.5));
                let line = line.rounded_full().bg(t.primary);
                let line = if i18n::is_rtl() { line.right_0() } else { line.left_0() };
                row.relative().bg(fill.opacity(0.55)).child(line)
            }
        }
    }

    /// Whether the window is in the dark. A part of it can be dark in the light all the same.
    fn is_dark(&self) -> bool {
        self.of(Region::Sheet).dark
    }

    /// What is behind the head. One that has a color of its own is a block of it, where nothing else is chosen.
    fn cover(&self) -> HeadCover {
        let own = self.style.palette(self.is_dark()).head.is_some();
        match self.style.head.cover {
            HeadCover::None if own => HeadCover::Block,
            cover => cover,
        }
    }

    /// Whether the theme has a drawing for the head alone, so that the scene stays behind the window.
    fn has_head_drawing(&self) -> bool {
        self.style.drawings.in_mode(Drawings::HEAD, self.is_dark()).is_some()
    }

    /// The head over the files, `wide` across, where what is behind it is as `round` as the sheet is there.
    fn head(&self, wide: Pixels, round: Corners<Pixels>, cx: &mut App) -> Option<Div> {
        /// How wide the folder's name is.
        const NAME: f32 = 36.;
        let head = &self.style.head;
        let (picture, name) = match head.size {
            HeadSize::Hidden => return None,
            HeadSize::Small => (0., 2.5),
            HeadSize::Regular => (8., 3.),
            HeadSize::Large => (11., 4.),
            HeadSize::Huge => (15., 6.),
            HeadSize::Poster => (17., 9.),
        };
        let (cover, scene) = (self.cover(), self.style.scene_in(self.is_dark()));
        let t = self.of(region(cover, !scene.is_none() || self.has_head_drawing()));
        let pictured = (head.picture && picture > 0.).then(|| art::folder(self.px(picture), t.folder, None, cx));
        let facts = (head.size != HeadSize::Small).then(|| self.line(22., 1.5, t.foreground.opacity(0.3)));
        let stuck = (head.size != HeadSize::Small).then(|| self.stickers(StickOn::Head, size(wide, self.px(26.)), cx));
        let words = col()
            .min_w_0()
            .gap(self.px(1.5))
            .child(self.line(NAME, name, t.foreground.opacity(0.75)))
            .children(facts);
        let taken = self.px(NAME + if pictured.is_some() { picture + 4. } else { 0. }) / wide.max(px(1.));
        let words_on = match head.align {
            HeadAlign::Start => Lettering::over(head.align, taken + self.px(6.) / wide.max(px(1.))),
            HeadAlign::Center => Lettering::over(head.align, taken / 2.),
        };
        let row = row_start()
            .relative()
            .min_w_0()
            .gap(self.px(4.))
            .when(head.align == HeadAlign::Center, Styled::justify_center)
            .children(pictured)
            .child(words);
        let band = div().relative().flex_none().w_full().px(self.px(4.)).py(self.px(3.));
        // What is stuck there is over what is behind the head, and under what is written on it.
        let written = move |band: Div| band.children(stuck.into_iter().flatten()).child(row);
        Some(match cover {
            HeadCover::None => written(band.pb(self.px(1.))),
            HeadCover::Wash => {
                let (from, to) = (t.primary.opacity(0.28), t.primary.opacity(0.));
                let wash = linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
                written(band.corner_radii(round).bg(wash))
            }
            HeadCover::Block => written(band.corner_radii(round).bg(t.ground.paint())),
            HeadCover::Card => {
                let round = self.corner(3., self.style.round.panels);
                let card = written(band.rounded(round).bg(t.ground.paint()));
                div().flex_none().w_full().p(self.px(3.)).child(card)
            }
            HeadCover::Scene => {
                let picture = art::banner(scene, words_on, t, self.inks.of(Tint::Second), round, cx);
                let band = band.h(self.px(26.)).flex().flex_col().justify_end();
                written(band.children(picture))
            }
        })
    }

    fn files(&self, cx: &App) -> Vec<Div> {
        let t = self.of(Region::Sheet);
        // The rows are as far apart as the density says, for their size here.
        let high = 10. * self.style.density.row(2.) / 2.;
        let round = self.corner(2.5, self.style.round.rows);
        let row = |(nth, (wide, kind)): (usize, &(f32, Option<Tint>))| {
            let picture = self.px(6.5);
            let picture = match kind {
                None => art::folder(picture, t.folder, None, cx),
                Some(kind) => art::page(picture, theme::of_color(self.inks.of(*kind)), None, cx),
            };
            let chosen = nth == 1;
            let line = match (chosen, self.style.marks) {
                (true, Marks::Solid) => self.of(Region::Mark).foreground,
                (true, _) => t.foreground.opacity(0.8),
                (false, _) => t.foreground.opacity(0.4),
            };
            let row = row_start()
                .flex_none()
                .w_full()
                .h(self.px(high))
                .px(self.px(3.))
                .gap(self.px(3.5))
                .child(picture)
                .child(self.line(*wide, 2.25, line))
                .child(div().flex_1())
                .child(self.line(9., 1.75, t.foreground.opacity(0.18)));
            let row = match self.style.rows {
                Rows::Plain => row.rounded(round),
                Rows::Ruled => row.border_b_1().border_color(t.border),
                Rows::Cards => {
                    let card = self.of(Region::Card).card;
                    row.rounded(round).bg(card).border_1().border_color(t.border)
                }
            };
            if chosen { self.marked(row, t.selected, t) } else { row }
        };
        FILES.iter().enumerate().map(row).collect()
    }

    /// The toolbar, over the files or along their edge.
    fn bar(&self, cx: &App) -> Div {
        let bar = &self.style.bar;
        let t = self.of(Region::Bar);
        let fill = if self.dress.has(Region::Bar) {
            t.ground.paint()
        } else {
            t.popover.into()
        };
        let buttons = (0..5).map(|nth| {
            let color = if nth == 0 {
                t.primary
            } else {
                t.foreground.opacity(0.45)
            };
            let round = self.corner(1.25, self.style.round.controls);
            div().flex_none().size(self.px(3.5)).rounded(round).bg(color)
        });
        let island = row_start()
            .flex_none()
            .h(self.px(BAR))
            .px(self.px(5.))
            .gap(self.px(4.))
            .when(bar.shape == BarShape::Floating, |island| {
                island
                    .rounded(self.corner(4., self.style.round.bar))
                    .bg(fill)
                    .border_1()
                    .border_color(t.stroke)
                    .shadow(theme::elevation::raised(cx))
            })
            .children(buttons);
        let row = div().flex().flex_none().w_full().px(self.px(5.));
        // `flex_row` is the same way round in every language here, so the ends are told apart by hand.
        let at_left = (bar.align == BarAlign::Start) != i18n::is_rtl();
        let row = match bar.align {
            BarAlign::Center => row.justify_center(),
            _ if at_left => row.justify_start(),
            _ => row.justify_end(),
        };
        row.when(bar.shape == BarShape::Strip, |row| row.bg(fill)).child(island)
    }

    /// How round the sheet's corners are: one that is a corner of the window too is that window's.
    fn round_sheet(&self) -> Corners<Pixels> {
        let (own, none) = (self.corner(5., self.style.round.sheet), px(0.));
        // The corner by the title bar and the rail is the round one, unless there are rows between that it goes on from.
        let joined = if self.style.tabs == TabsAt::Title { none } else { own };
        match self.style.sheet {
            SheetShape::Card | SheetShape::Islands => Corners::all(own),
            SheetShape::Joined if self.rail_is_left() => Corners {
                top_left: joined,
                bottom_right: OUTER,
                ..Corners::all(none)
            },
            SheetShape::Joined => Corners {
                top_right: joined,
                bottom_left: OUTER,
                ..Corners::all(none)
            },
            SheetShape::Open => Corners::all(none),
        }
    }

    /// What the files are on, with all that is on it.
    fn sheet(&self, room: Size<Pixels>, cx: &mut App) -> Div {
        let t = self.of(Region::Sheet);
        let bar = &self.style.bar;
        let round = self.round_sheet();
        let line = self.line_of(t);
        let sheet = col()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .corner_radii(round);
        let sheet = match self.style.sheet {
            SheetShape::Joined => {
                let sheet = sheet.bg(t.sheet).border_color(line);
                let has_rows = self.style.tabs == TabsAt::Title && self.style.tabs_are_joined();
                let sheet = if has_rows { sheet } else { sheet.border_t_1() };
                if self.rail_is_left() {
                    sheet.border_l_1()
                } else {
                    sheet.border_r_1()
                }
            }
            SheetShape::Card | SheetShape::Islands => sheet.bg(t.sheet).border_1().border_color(line),
            SheetShape::Open => sheet,
        };
        // What goes from side to side at the sheet's head and at its foot is as round there, inside the line round it.
        let within = round.map(|round| (*round - px(1.)).max(px(0.)));
        let at_head = Corners {
            bottom_left: px(0.),
            bottom_right: px(0.),
            ..within
        };
        let at_foot = Corners {
            top_left: px(0.),
            top_right: px(0.),
            ..within
        };
        let is_first = bar.edge != BarEdge::Top;
        let head = self.head(room.width, if is_first { at_head } else { Corners::default() }, cx);
        let list = col()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .p(self.px(4.))
            .gap(self.px(if self.style.rows == Rows::Cards { 1.5 } else { 0.5 }))
            .children(self.files(cx));
        let sheet = sheet.children(self.stickers(StickOn::Files, room, cx));
        if self.style.bar_is_under_address() {
            return sheet.children(head).child(list);
        }
        let toolbar = self.bar(cx);
        match (bar.edge, bar.shape) {
            (BarEdge::Top, BarShape::Floating) => sheet
                .child(toolbar.relative().pt(self.px(3.)))
                .children(head)
                .child(list),
            (BarEdge::Top, _) => sheet
                .child(toolbar.relative().corner_radii(at_head))
                .children(head)
                .child(list),
            (BarEdge::Bottom, BarShape::Floating) => sheet
                .children(head)
                .child(list)
                .child(toolbar.absolute().left_0().right_0().bottom(self.px(4.))),
            (BarEdge::Bottom, _) => sheet
                .children(head)
                .child(list)
                .child(toolbar.relative().corner_radii(at_foot)),
        }
    }
}
