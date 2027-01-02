//! The window's parts below the bar: a pane, the sheet, the rail, the dock and the sidebar's handle.

use super::dragged_preview_width;
use super::sheet::{Sheet, card, stuck};
use super::slim::PLACE;
use crate::components::command_bar::ISLAND_EDGE;
use crate::components::command_bar::beside::bar_at;
use crate::components::menus::tooltip_under;
use crate::components::mosaic::{MosaicEvent, TileIsland, TileZone, mosaic, shuts};
use crate::components::preview::PreviewPane;
use crate::components::shown::{Shown, shown_in};
use crate::components::sidebar::foot_buttons;
use crate::components::slim;
use crate::components::status_bar::Ends;
use crate::components::tab_strip::TabStrip;
use crate::components::{frequent_folders, pane_head, preview, wallpaper};
use crate::kit::joined::{JoinedTabs, least_aside, part_fill};
use crate::kit::parts::{Part, probe};
use crate::kit::prelude::*;
use crate::workspace::{
    ACTIVE_PANE_LINE, DOCK_HEIGHT, PaneViews, RAIL_FOOT, SIDEBAR, SIDEBAR_GRIP, SIDEBAR_GRIP_PILL, SIDEBAR_START,
    Workspace,
};
use glint_model::mosaic::{Mosaic, Rect, Room, Side};
use glint_model::style::{BarAlign, BarAt, BarShape, SheetShape, SidebarAt, StickOn, TabsAt};

/// The copy queue's panel stands 40 px above the foot of what holds it: the window, over the dock. In a window that
/// answers a dialog the files hold it, in room that reaches this far below them, so that it ends 8 px above the strip.
const QUEUE_OVER_DOCK: Rems = Rems(2.);
/// The dock's height while the commands are over the files or hidden, and only the status bar's words are in it.
const WORDS_HEIGHT: Pixels = px(36.);
/// The height of the commands over the files where they are a part of the window and no island.
pub(super) const FLAT_BAR_HEIGHT: Pixels = px(44.);
/// How far off its place a pane that comes beside the files starts ([`Arrival::from`]).
const PANE_COMES_FROM: f32 = 10.;
/// What a pane, by its number, and the preview pane leave as (`leaves`): what has their room is `uncovered` by them.
const PANE_OUT: &str = "pane-out";
const PREVIEW_OUT: &str = "preview-out";
use crate::theme::{self, Region, region};
use crate::{explorer, stage, state, t};
use gpui_kit::base::ResizeHandleState;
use std::rc::Rc;

/// The files and the preview pane beside them, each in a panel of its own. The kit keeps their widths by their places from
/// the left, and a window that another language mirrors has them the other way round.
const fn files_and_preview(rtl: bool) -> &'static str {
    if rtl { "preview-files" } else { "files-preview" }
}

impl Workspace {
    /// Pane `pane` of `laid_out`: the view its tab asks for, under its head.
    fn pane(&self, pane: usize, laid_out: &Mosaic<usize>, cx: &App) -> AnyElement {
        let Some((slot, views)) = self.panes.get(pane).and_then(|slot| Some((slot, slot.views.as_ref()?))) else {
            return div().size_full().into_any_element();
        };
        let view: AnyElement = match shown_in(pane, cx) {
            Some(Shown::ThisPc) => views.this_pc.clone().into_any_element(),
            Some(Shown::Plugin) => {
                let plugin_tab = self.plugin_pages.read(cx).in_pane(pane, cx).cloned();
                div().size_full().children(plugin_tab).into_any_element()
            }
            Some(Shown::DiskUsage) => views.usage.clone().into_any_element(),
            Some(Shown::TimeMachine) => views.time_machine.clone().into_any_element(),
            Some(Shown::Columns) => views.columns.clone().into_any_element(),
            Some(Shown::Grid) => views.grid.clone().into_any_element(),
            Some(Shown::List) | None => views.list.clone().into_any_element(),
        };
        let (recent, gallery) = {
            let explorer = explorer::explorer(cx);
            let explorer = explorer.read(cx);
            let tab = explorer.pane_tab(pane);
            (
                tab.is_some_and(frequent_folders::shown_for),
                tab.is_some_and(|tab| tab.location.is_gallery()),
            )
        };
        let shows_rows = matches!(shown_in(pane, cx), Some(Shown::List | Shown::Grid) | None);
        // The Gallery's months at the end edge (they draw nothing when narrow or with one month).
        let view = if gallery && shows_rows {
            row_start()
                .size_full()
                .child(div().flex_1().min_w_0().h_full().child(view))
                .child(div().h_full().flex_none().child(views.months.clone()))
                .into_any_element()
        } else {
            view
        };
        // The README above the folder's files (it draws nothing for an empty or binary one).
        let view = match (&slot.readme, shows_rows) {
            (Some((_, card)), true) => col()
                .size_full()
                .child(div().flex_none().child(card.clone()))
                .child(div().flex_1().min_h_0().child(view))
                .into_any_element(),
            _ => view,
        };
        // The folders used most above Recent's list (nothing drawn when there are none).
        let view = if recent && shows_rows {
            col()
                .size_full()
                .child(div().flex_none().child(views.frequent.clone()))
                .child(div().flex_1().min_h_0().child(view))
                .into_any_element()
        } else {
            view
        };
        // The search and closed-folder bars, then the compare bar while panes are compared, on top of everything else in
        // the pane (each draws nothing when it has nothing to say).
        // Over them all, the head: the folder's name and what is in it (nothing for This PC, the map, or a search, but
        // while there are several panes a line to carry each by). A window that answers a dialog keeps that room for
        // the files: its address says where they are.
        let several = laid_out.count() > 1;
        let shows_items = shows_rows || matches!(shown_in(pane, cx), Some(Shown::Columns));
        let headed = (shows_items || several) && self.dialog.is_none();
        let head = headed.then(|| self.head(pane, several, views, cx).into_any_element());
        let (path, bars, compare) = (views.path.clone(), views.bars.clone(), views.compare.clone());
        // The bar for one file selected in each pane is under the files, which stay where they are as it comes and goes.
        let compared = explorer::explorer(cx).read(cx).compared_side(pane).is_some();
        let (over, under) = if compared {
            (Some(compare), None)
        } else {
            (None, Some(compare))
        };
        let told = views.head.read(cx).told();
        let round = if views.path.read(cx).shows(cx) {
            Corners::default()
        } else {
            self.top_corners(pane, laid_out, cx)
        };
        // Made once the pane has its box, so that the head is told how wide it is in this frame before it is
        // drawn: it is as wide as its pane.
        let view = fitted(move |bounds, _, _| {
            told.say(bounds.size.width, round);
            col()
                .size_full()
                .child(div().flex_none().child(path))
                .children(head)
                .child(div().flex_none().child(bars))
                .children(over.map(|bar| div().flex_none().child(bar)))
                .child(div().flex_1().min_h_0().child(view))
                .children(under.map(|bar| div().flex_none().child(bar)))
                .into_any_element()
        })
        .size_full();
        // On its stage: going into a folder, out of one, or anywhere else flies there.
        let view = stage::stage(&slot.stage.hand, slot.stage.cue.clone(), view);
        let framed = div()
            .id(("pane", pane))
            .test_support()
            .relative()
            .size_full()
            .min_w_0()
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), move |_, _, cx| {
                cx.stop_propagation();
                Self::side_button(Some(pane), NavigationDirection::Back, cx);
            })
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), move |_, _, cx| {
                cx.stop_propagation();
                Self::side_button(Some(pane), NavigationDirection::Forward, cx);
            })
            .child(probe(Part::Files))
            .child(view)
            .children(self.active_line(pane, laid_out, cx));
        Self::comes_and_goes(pane, slot.came, framed, laid_out)
    }

    /// How round pane `pane` of `laid_out` is at its top corners: as the sheet is, where nothing of the sheet is between.
    fn top_corners(&self, pane: usize, laid_out: &Mosaic<usize>, cx: &App) -> Corners<Pixels> {
        /// A room to ask in where in it a pane is.
        const WHOLE: f32 = 1000.;
        let sheet = self.sheet(cx);
        let islands = sheet.shape == SheetShape::Islands;
        let barred = bar_at(cx) == Some(BarAt::OverFiles) && self.dialog.is_none();
        if barred && !islands {
            return Corners::default();
        }
        let rtl = crate::i18n::is_rtl();
        let room = Room {
            rect: Rect::new(0., 0., WHOLE, WHOLE),
            gap: 0.,
            least: 0.,
            rtl,
        };
        let alone = laid_out.zoomed() == Some(pane);
        let (left, right) = match laid_out.laid(&room).rect_of(pane) {
            Some(at) if !alone => (at.y < 1. && at.x < 1., at.y < 1. && at.x + at.w > WHOLE - 1.),
            _ => (true, true),
        };
        // The preview beside the files has the corner at its side, unless each is on a card of its own.
        let beside = !islands && self.preview_beside(cx).is_some();
        sheet.top_corners(left && !(beside && rtl), right && (rtl || !beside))
    }

    /// Pane `pane` as it comes and goes. One that a person opens (`came`: which arrival it is) comes from the side it is
    /// at, and one that would go under the window's edge (`shuts`) slides out there when it is closed. Any other is
    /// covered by the rest of them as they take its room, which is the mosaic's to do.
    fn comes_and_goes(
        pane: usize,
        came: Option<usize>,
        drawn: impl IntoElement + Styled + 'static,
        laid_out: &Mosaic<usize>,
    ) -> AnyElement {
        let rtl = crate::i18n::is_rtl();
        let side = laid_out.along(pane).unwrap_or(Side::End);
        let drawn = match came {
            Some(arrival) => arrives(("pane-in", arrival), drawn, Self::from_the_side(side, rtl)),
            None => drawn.into_any_element(),
        };
        if shuts(laid_out, pane) {
            let to_the_left = (side == Side::End) == rtl;
            leaves((PANE_OUT, pane), drawn).shuts(to_the_left).into_any_element()
        } else {
            drawn
        }
    }

    /// Pane `pane`'s head. While there are `several` the pane is carried to another place by it.
    fn head(&self, pane: usize, several: bool, views: &PaneViews, cx: &App) -> impl IntoElement + use<> {
        let head = div()
            .id(("pane-grip", pane))
            .relative()
            .flex_none()
            .child(probe(Part::Header))
            .child(views.head.clone());
        if !several {
            return head.test_support();
        }
        let explorer = explorer::explorer(cx).read(cx);
        let name = explorer.pane_tab(pane).map(|tab| explorer.tab_name(&tab.location));
        self.mosaic.grip(pane, name.unwrap_or_default(), head).test_support()
    }

    /// How a pane comes that the person opened at `side` of the files: the last pixels from that side.
    fn from_the_side(side: Side, rtl: bool) -> Arrival {
        let (across, down) = match side {
            Side::Start => (-PANE_COMES_FROM, 0.),
            Side::End => (PANE_COMES_FROM, 0.),
            Side::Top => (0., -PANE_COMES_FROM),
            Side::Bottom => (0., PANE_COMES_FROM),
        };
        let across = if rtl { -across } else { across };
        Arrival::from(across, down).over(theme::motion::BASE)
    }

    /// Notes the pane the keyboard is in, and the one it left when it changed panes with both on show.
    pub(super) fn follow_active_pane(&mut self, cx: &App) {
        let explorer = explorer::explorer(cx).read(cx);
        let over = explorer.is_split().then(|| explorer.active_pane());
        let line = &mut self.active_line;
        if line.over == over {
            return;
        }
        // A pane that opens or closes takes the line nowhere: it comes and goes with its pane. Nor does another tab
        // that comes in front with panes of its own.
        let there = |pane: &usize| explorer.is_on_screen(*pane) && !self.tiled.new.contains(pane);
        let stay = over.is_some_and(|over| there(&over));
        line.left = line.over.filter(|left| stay && there(left));
        line.turns += 1;
        line.over = over;
    }

    /// The line over the pane the keyboard is in, as pane `pane` of `laid_out` draws it. When the keyboard has changed
    /// panes it runs out of the pane it left, toward the other, and into that one from the same side: one line going
    /// across, each pane drawing the part that is over it. Between panes that lie one above the other it has
    /// nowhere to run: it clears over the one as it comes over the other.
    fn active_line(&self, pane: usize, laid_out: &Mosaic<usize>, cx: &App) -> Option<AnyElement> {
        use gpui_kit::{Animation, AnimationExt as _};
        let line = self.active_line;
        let (here, leaving) = (line.over == Some(pane), line.left == Some(pane));
        let goes = line.left.is_some() && !cx.reduce_motion();
        // Drawn by the pane it is over, and for the time it takes by the one it leaves.
        let drawn = here || (leaving && goes);
        if !drawn {
            return None;
        }
        // The side of this pane that the other one is at, when they are beside each other.
        let other = if here { line.left } else { line.over };
        let side = other.and_then(|other| laid_out.across_from(pane, other));
        let bar = div()
            .id(("pane-active-line", pane))
            .test_support()
            .h_full()
            .rounded_full()
            .bg(theme::tokens(cx).primary);
        let bar = if goes {
            let over = theme::motion::BASE.mul_f32(theme::motion::slowed());
            let across = Animation::new(over).with_easing(theme::motion::glide);
            bar.with_animation(
                SharedString::from(format!("pane-active-line-{}-{pane}", line.turns)),
                across,
                move |bar, along| {
                    let part = if here { along } else { 1. - along };
                    if side.is_some() {
                        bar.w(relative(part))
                    } else {
                        bar.w_full().opacity(part)
                    }
                },
            )
            .into_any_element()
        } else {
            bar.w_full().into_any_element()
        };
        let track = div()
            .id(("pane-active-rail", pane))
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .mx(space(4.))
            .h(ACTIVE_PANE_LINE)
            .flex();
        // Its part is kept against the side the other pane is on: the right for the pane at the start, in English.
        let track = if (side == Some(Side::Start)) == crate::i18n::is_rtl() {
            track.justify_end()
        } else {
            track.justify_start()
        };
        Some(track.child(bar).into_any_element())
    }

    /// How a pane comes that the person opened beside the files: from the window's end edge, where it is.
    fn from_the_end(rtl: bool) -> Arrival {
        let away = if rtl { -PANE_COMES_FROM } else { PANE_COMES_FROM };
        Arrival::from(away, 0.).over(theme::motion::BASE)
    }

    pub(super) fn body(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = self.sheet(cx);
        let rail_right = sheet.rail_right;
        let rail = self.rail(sheet, window, cx);
        // Those in the title bar are a part of the rows under that.
        let joined = self.tabs.read(cx).joined(cx);
        let joined = joined.filter(|_| self.dialog.is_none() && !self.has_tabs_in_title(cx));
        let files = self.panes(cx);
        let files = self.with_preview(files, sheet.shape, joined.as_ref(), window, cx);
        // A window that answers a dialog has the strip in the dock's place.
        let (files, foot) = match &self.dialog {
            Some(dialog) => (self.with_queue(files), dialog.strip.clone().into_any_element()),
            None => (files, self.dock(sheet, window, cx)),
        };
        let bar = self.bar_over_files(sheet, cx);
        let tabs = self.tabs_over_files(sheet, joined.is_some(), cx);
        let files = div().flex_1().min_h_0().child(files);
        let beside = col().flex_1().min_w_0().h_full();
        let beside = if sheet.shape == SheetShape::Islands {
            // The cards are on the window, and so is what is over them and under them.
            let (near, far) = if rail_right {
                (theme::card_gap(cx), theme::card_gap(cx) / 2.)
            } else {
                (theme::card_gap(cx) / 2., theme::card_gap(cx))
            };
            let beside = beside.pl(near).pr(far);
            // A tab that is a part of the files' card is right over it.
            let beside = if joined.is_some() {
                beside.children(bar).children(tabs)
            } else {
                beside.children(tabs).children(bar)
            };
            beside.child(files).child(foot)
        } else {
            let on_sheet = col().size_full().children(bar).child(files).child(foot);
            let on_sheet = sheet.holding(on_sheet, joined, &self.files_at, cx);
            let room = div().flex_1().min_h_0().child(on_sheet);
            let room = match sheet.shape {
                SheetShape::Card if rail_right => room.pb(theme::card_gap(cx)).pl(theme::card_gap(cx)),
                SheetShape::Card => room.pb(theme::card_gap(cx)).pr(theme::card_gap(cx)),
                SheetShape::Joined | SheetShape::Islands | SheetShape::Open => room,
            };
            // The tabs, when they are over the files, are on the chrome the sheet starts under.
            beside.children(tabs).child(room)
        };
        let beside = beside.relative().children(self.out_of_head(cx));
        let row = row_start().relative().size_full();
        let row = match self.slim_now() {
            Some(drawn) => row.child(self.over_files(drawn, rail, beside.into_any_element(), sheet, cx)),
            None if state::settings(cx).style.sidebar == SidebarAt::End => row.child(beside).child(rail),
            None => row.child(rail).child(beside),
        };
        let handle = self
            .rail_is_whole()
            .then(|| Region::Window.within(|| self.sidebar_handle(rail_right, cx)));
        row.children(handle)
            // While the edge is held, a layer over the window takes the pointer.
            .when(self.sidebar_drag.is_some(), |body| {
                body.child(Self::sidebar_drag_layer(rail_right, cx))
            })
    }

    /// What goes out over the top of the head over the files, where there is one head.
    fn out_of_head(&self, cx: &App) -> Option<AnyElement> {
        let panes = explorer::explorer(cx).read(cx).mosaic().panes();
        match panes[..] {
            [pane] if self.dialog.is_none() => pane_head::out_of_head(pane, cx),
            _ => None,
        }
    }

    /// Whether the rail is at the window's right: where reading starts, or the other side when it was put there.
    pub(super) fn rail_is_right(cx: &App) -> bool {
        crate::i18n::is_rtl() != (state::settings(cx).style.sidebar == SidebarAt::End)
    }

    /// The tabs in a row over the files, when Settings puts them there. A pane that is carried by its head to the row
    /// has a tab of its own there. The row's empty room is the window's caption, as the bar's is. The one shown can be
    /// `joined` to the sheet.
    fn tabs_over_files(&self, sheet: Sheet, joined: bool, cx: &App) -> Option<impl IntoElement + use<>> {
        let over = state::settings(cx).style.tabs.are_over_files() && self.dialog.is_none();
        let (left, right, foot) = if joined {
            // A card ends before the row does, at the side where the window does.
            let gap = if sheet.shape == SheetShape::Card {
                theme::card_gap(cx)
            } else {
                px(0.)
            };
            let (left, right) = if sheet.rail_right { (gap, px(0.)) } else { (px(0.), gap) };
            (least_aside() + left, least_aside() + right, px(0.))
        } else {
            let [aside, foot] = [1.5, 1.].map(|of| space(of).to_pixels(theme::rem_size(cx)));
            (aside, aside, foot)
        };
        over.then(|| {
            region::on(Region::Window, || {
                TabStrip::takes_panes(&self.tabs, div().id("tabs-over-files"))
                    .test_support()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_none()
                    .w_full()
                    .pl(left)
                    .pr(right)
                    .pb(foot)
                    .text_color(theme::tokens(cx).foreground)
                    .relative()
                    .child(probe(Part::Tabs))
                    .child(self.tabs.clone())
            })
        })
    }

    /// The commands over the files, when Settings puts them there.
    fn bar_over_files(&self, sheet: Sheet, cx: &App) -> Option<AnyElement> {
        let settings = state::settings(cx);
        let (style, over) = (&settings.style, bar_at(cx) == Some(BarAt::OverFiles));
        (over && self.dialog.is_none()).then(|| {
            region::on(Region::of_bar(style, cx), || {
                let over = div()
                    .id("bar-over-files")
                    .test_support()
                    .window_control_area(WindowControlArea::Drag)
                    .flex_none()
                    .w_full()
                    .text_color(theme::tokens(cx).foreground);
                let bar = self.command_bar.clone();
                match style.bar.shape {
                    BarShape::Floating => over.h(DOCK_HEIGHT).child(bar),
                    BarShape::Flat => over.h(FLAT_BAR_HEIGHT).child(bar),
                    BarShape::Strip => {
                        let (under, frame) = sheet.strip_layers(true, cx);
                        let strip = sheet.strip(over.h(FLAT_BAR_HEIGHT), true, cx).relative();
                        strip.children(under).child(bar).children(frame)
                    }
                }
            })
            .into_any_element()
        })
    }

    /// `files` with the copy queue's panel over their foot, which in a window that answers a dialog is the top of the
    /// strip. (In every other window the panel stands over the dock.)
    fn with_queue(&self, files: AnyElement) -> AnyElement {
        div()
            .relative()
            .size_full()
            .child(files)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom(-QUEUE_OVER_DOCK)
                    .child(self.queue.clone()),
            )
            .into_any_element()
    }

    /// The panes the sheet shows, each where their mosaic lays it, and over them what takes a tab or a folder that is
    /// dragged there, to be tiled among them.
    fn panes(&self, cx: &mut Context<Self>) -> AnyElement {
        let (laid_out, fronts) = {
            let explorer = explorer::explorer(cx).read(cx);
            (explorer.mosaic().clone(), Self::fronts(explorer))
        };
        let mut drawn = mosaic(&self.mosaic, &laid_out, |event, _, cx| Self::rearrange(event, cx))
            .shows(fronts.into_iter().map(|tab| u64::from(tab.0)));
        for pane in laid_out.panes() {
            drawn = drawn.pane(pane, self.pane(pane, &laid_out, cx));
        }
        // Only one that would go under the window's edge does: nothing slides out of a pane that is there still, that is
        // carried, or that went some other way.
        let stay = laid_out.panes().into_iter().filter(|&pane| !shuts(&laid_out, pane));
        let gone = self.mosaic.carried().into_iter().chain(self.tiled.gone.iter().copied());
        let still = stay.chain(gone).map(|pane| leaves((PANE_OUT, pane), div()));
        let drawn = div()
            .relative()
            .size_full()
            .child(drawn)
            .children(still)
            // A window that answers a dialog has one pane.
            .when(self.dialog.is_none(), |panes| {
                panes
                    .child(TileZone::new(&self.mosaic))
                    .child(TileIsland::new(&self.mosaic))
            });
        match self.tiled.closed.filter(|_| laid_out.count() == 1) {
            Some(closed) => uncovered((PANE_OUT, closed), drawn).into_any_element(),
            None => drawn.into_any_element(),
        }
    }

    /// Does to the panes what a person did to their mosaic.
    fn rearrange(event: MosaicEvent, cx: &mut App) {
        Self::explorer(cx, |explorer, cx| match event {
            MosaicEvent::SeamDragged { seam, to, room } => explorer.drag_seam(&seam, to, &room, cx),
            MosaicEvent::SeamReleased => explorer.seam_released(cx),
            MosaicEvent::SeamEvened(seam) => explorer.even_out_seam(&seam, cx),
            MosaicEvent::Rearranged(mosaic) => {
                explorer.set_mosaic(mosaic, cx);
            }
        });
    }

    /// The preview pane when its place is beside the files.
    pub(super) fn preview_beside(&self, cx: &App) -> Option<&Entity<PreviewPane>> {
        self.preview.as_ref().filter(|_| !preview::is_in_sidebar(cx))
    }

    /// How wide the room is that the files and the preview pane beside them share, and how much of it the pane has.
    pub(super) fn preview_room(&self, window: &Window, cx: &App) -> (f32, f32) {
        let container = self.room_of_files(window);
        let rem = f32::from(theme::rem_size(cx));
        let width = preview::pane_width(state::settings(cx).preview_width, container, rem, false);
        (container, width)
    }

    /// How wide the room is that is left for the files, with the preview pane if it is beside them. A panel that lies over
    /// them takes nothing of it.
    fn room_of_files(&self, window: &Window) -> f32 {
        let docked = if self.docked_lies_over(window) {
            px(0.)
        } else {
            self.docked_width(window)
        };
        f32::from((window.viewport_size().width - self.rail_room() - docked).max(px(0.)))
    }

    /// Whether the preview pane has room where it is. Beside the files of a narrow window it has none.
    pub(in crate::workspace) fn has_room_for_preview(&self, window: &Window, cx: &App) -> bool {
        preview::is_in_sidebar(cx) || preview::has_room(self.room_of_files(window), f32::from(theme::rem_size(cx)))
    }

    /// `files` with the preview pane at the end edge, its width kept in the settings. Each is on a card of its own where the
    /// sheet is `shape`d so.
    fn with_preview(
        &self,
        files: AnyElement,
        shape: SheetShape,
        tabs: Option<&JoinedTabs>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rtl = crate::i18n::is_rtl();
        let islands = shape == SheetShape::Islands;
        let files = div().relative().size_full().child(self.files_at.here()).child(files);
        let files = files.into_any_element();
        // At the seam each card keeps half of the room between them.
        let on_card = |content: AnyElement, files: bool, at_left: Option<bool>, cx: &App| {
            if !islands {
                return content;
            }
            let room = div().size_full();
            let room = match at_left {
                None => room,
                Some(true) => room.pr(theme::card_gap(cx) / 2.),
                Some(false) => room.pl(theme::card_gap(cx) / 2.),
            };
            let on = files.then_some(StickOn::Files);
            room.child(card(content, tabs.cloned(), on, cx)).into_any_element()
        };
        match self.preview_beside(cx) {
            None => {
                // In the place the files have in the window's tree beside the preview pane: the two's group,
                // then their own panel in it, each under its component's name. What is drawn in the panes is
                // kept by that place, and whatever arrived there would arrive again each time the preview pane
                // came or went.
                use gpui_kit::component::{ResizablePanel, ResizablePanelGroup};
                let place: [ElementId; 4] = [
                    ("resizable-panel", usize::from(rtl)).into(),
                    std::any::type_name::<ResizablePanel>().into(),
                    files_and_preview(rtl).into(),
                    std::any::type_name::<ResizablePanelGroup>().into(),
                ];
                let files = on_card(files, true, None, cx);
                let files = place.into_iter().fold(files, |files, name| {
                    div().id(name).size_full().child(files).into_any_element()
                });
                uncovered(PREVIEW_OUT, files).into_any_element()
            }
            Some(pane) => {
                // At the end edge, its width kept in the settings: a drag of its handle saves the new width back to
                // `preview_width`. The two keep their proportions as the window's width changes, but for the pane's limits.
                let (container, width) = self.preview_room(window, cx);
                let (least, most) = preview::pane_limits(container, f32::from(theme::rem_size(cx)), false);
                let shown = resizable_panel().child(on_card(files, true, Some(!rtl), cx));
                let pane = region::on(Region::Preview, || {
                    let own = theme::stands_apart(Region::Preview, cx) && !islands;
                    div()
                        .relative()
                        .size_full()
                        .child(probe(Part::Preview))
                        .when(own, |pane| pane.bg(theme::tokens(cx).ground))
                        .text_color(theme::tokens(cx).foreground)
                        .child(on_card(pane.clone().into_any_element(), false, Some(rtl), cx))
                });
                let pane = div().size_full().child(pane);
                let pane = if self.beside.preview_came {
                    arrives("preview-in", pane, Self::from_the_end(rtl))
                } else {
                    pane.into_any_element()
                };
                let pane = leaves(PREVIEW_OUT, pane).shuts(rtl);
                let side = resizable_panel()
                    .size(px(width))
                    .size_range(px(least)..px(most))
                    .child(pane);
                // The preview is the last panel from the start, or the first when the window is mirrored.
                let side_index = usize::from(!rtl);
                let group = h_resizable(files_and_preview(rtl)).on_resize(move |sizes, _, cx| {
                    // Where there is room for one width alone nothing was dragged, and the width kept is for more room.
                    if least < most
                        && let Some(width) = sizes.read(cx).sizes().get(side_index)
                    {
                        // The group's own number goes past the limits.
                        let saved = dragged_preview_width(f32::from(*width).clamp(least, most));
                        state::update(cx, |settings| settings.preview_width = Some(saved));
                    }
                });
                // Between two cards there is no line to drag.
                let group = if islands {
                    group.with_handle_appearance(Rc::new(|handle, _, cx| {
                        Some(Self::seam_grip(handle.state(), true, cx))
                    }))
                } else {
                    group
                };
                let group = if rtl {
                    group.child(side).child(shown)
                } else {
                    group.child(shown).child(side)
                };
                div().size_full().child(group).into_any_element()
            }
        }
    }

    /// The rail at the start edge (left in English, right in Arabic): on the chrome, or on a card of its own.
    fn rail(&self, sheet: Sheet, window: &Window, cx: &App) -> AnyElement {
        if sheet.rail_is_card() {
            let (outer, inner) = (theme::card_gap(cx), theme::card_gap(cx) / 2.);
            let (left, right) = if sheet.rail_right {
                (inner, outer)
            } else {
                (outer, inner)
            };
            let slim = self.slim_now();
            let rail = region::on(Region::Rail, || {
                let rail = self.rail_itself(None, sheet, window, cx).pt(space(1.5));
                let rail = rail.text_color(theme::tokens(cx).foreground);
                let rail = match slim {
                    Some(drawn) => slim::uncovered(drawn.slim, rail).into_any_element(),
                    None => rail.w_full().into_any_element(),
                };
                card(rail, None, Some(StickOn::Sidebar), cx)
            });
            return div()
                .flex_none()
                .h_full()
                .w(slim.map_or(self.sidebar_width, |drawn| drawn.now))
                .pl(left)
                .pr(right)
                .pb(theme::card_gap(cx))
                .child(rail)
                .into_any_element();
        }
        // Its color is painted at the window's edge, where the panel is that stands at that side.
        let aside = sheet.rail_right != crate::i18n::is_rtl()
            && self.docked.is_some()
            && !self.docked_lies_over(window)
            && Self::rail_stands_apart(cx);
        region::on(Region::Rail, || {
            let t = theme::tokens(cx);
            let rail = self
                .rail_itself(stuck(StickOn::Sidebar, Corners::default(), cx), sheet, window, cx)
                .when(aside, |rail| rail.bg(t.ground))
                .text_color(t.foreground);
            match self.slim_now() {
                Some(drawn) => slim::uncovered(drawn.slim, rail).into_any_element(),
                None => rail.w(self.sidebar_width).into_any_element(),
            }
        })
        .into_any_element()
    }

    /// How much of the rail's top and of its foot nothing is to be on but a sticker.
    fn kept_clear(&self, sheet: Sheet, window: &Window, cx: &App) -> (Pixels, Pixels) {
        let high = window.viewport_size().height - self.over_body(cx);
        // As large as the card is, where it has one of its own.
        let gap = theme::card_gap(cx);
        let large = if sheet.rail_is_card() {
            size(self.sidebar_width - gap * 1.5, high - gap)
        } else {
            size(self.sidebar_width, high)
        };
        crate::art::kept_clear(theme::stickers(cx), large, cx)
    }

    /// What is in the rail, over what is `stuck` there: the open tabs, then the places under them, the preview when Settings
    /// puts it there, and at its foot the button that opens Settings.
    fn rail_itself(
        &self,
        stuck: Option<AnyElement>,
        sheet: Sheet,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement + Styled + use<> {
        let (above, under) = self.kept_clear(sheet, window, cx);
        let places = div().size_full().min_h_0().child(self.sidebar.clone());
        let preview = self.preview.as_ref().filter(|_| preview::is_in_sidebar(cx));
        let places = match preview {
            Some(preview) => self.over_preview(places, preview.clone(), cx),
            None => places.into_any_element(),
        };
        let tabbed = self.dialog.is_none() && state::settings(cx).style.tabs == TabsAt::Sidebar;
        let rail = col().id("sidebar").key_context(PLACE);
        let rail = if tabbed {
            TabStrip::takes_panes(&self.tabs, rail)
        } else {
            rail
        };
        rail.test_support()
            .relative()
            .flex_none()
            .h_full()
            .children(stuck)
            .child(probe(Part::Sidebar))
            .pb(under.max(RAIL_FOOT))
            .when(above > px(0.), |rail| rail.child(div().flex_none().h(above)))
            .child({
                // The foot stays in the window however low that is, and what is over it ends there.
                let over_foot = col().flex_1().min_h_0().overflow_y_hidden();
                // A window that answers a dialog has one tab, which its address names.
                let over_foot = over_foot.when(tabbed, |over_foot| {
                    let tabs = div().relative().flex_none().px(space(2.));
                    let tabs = tabs.child(probe(Part::Tabs)).child(self.tabs.clone());
                    over_foot.child(match self.slim_now() {
                        // As wide as the sidebar is: a tab is where it is seen, for what is dragged over it.
                        Some(drawn) => row_start().flex_none().w_full().child(tabs.w(drawn.slim.now)),
                        None => tabs,
                    })
                });
                let room = div().relative().flex_1().min_h_0().child(places);
                over_foot.child(room.when(tabbed, |room| {
                    room.child(TabStrip::grows_over(&self.tabs, &self.sidebar))
                }))
            })
            // Glint's own window keeps Plugins, Themes and Settings.
            .when(self.dialog.is_none(), |rail| {
                rail.children(foot_buttons(&self.sidebar, preview.is_none(), cx))
            })
    }

    /// The sidebar's `places` over the preview pane, a card on the chrome, fitted to the exact room between the tabs
    /// and the footer buttons. The line between them drags the card's height, which the settings keep. A card that the
    /// person has just asked for comes up from the rail's foot. In a window that is too low for it, it isn't there.
    fn over_preview(&self, places: Div, preview: Entity<PreviewPane>, cx: &App) -> AnyElement {
        let card = region::on(Region::Preview, || {
            let t = theme::tokens(cx);
            let card = div()
                .id("sidebar-preview")
                .test_support()
                .size_full()
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.stroke)
                .bg(part_fill(cx))
                .text_color(t.foreground)
                .overflow_hidden()
                .relative()
                .child(probe(Part::Preview))
                .children(wallpaper::pane(cx))
                .child(preview);
            if self.beside.preview_came {
                let rising = Arrival::from(0., PANE_COMES_FROM).over(theme::motion::BASE);
                arrives("sidebar-preview-in", card, rising)
            } else {
                card.into_any_element()
            }
        });
        // Hidden, or moved beside the files, it goes where it was, back toward the foot it came from.
        let card = leaves("sidebar-preview-out", card).toward((0.5, 1.));
        let tabs = self.tabs.clone();
        fitted(move |bounds, window, cx| {
            // What the tabs take past their first few is the places' room, not the card's.
            let taken = f32::from(tabs.read(cx).taken(window));
            let left = f32::from(bounds.size.height).max(0.);
            // The tabs give up all they can for the card, so it doesn't come and go with how many are shown.
            let at_most = left + f32::from(tabs.read(cx).over_least(window));
            if !preview::has_room_in_sidebar(at_most, f32::from(theme::rem_size(cx))) {
                return places.into_any_element();
            }
            let available = left + taken;
            let places_min = (0.3 * available).min(100.);
            let most = (available - places_min).min(0.7 * available).clamp(0., left);
            let least = preview::MIN_HEIGHT.min(most);
            let height = preview::pane_height(
                state::settings(cx).preview_height,
                available,
                f32::from(theme::rem_size(cx)),
            )
            .clamp(least, most);
            // As tall as it is while a tab comes or goes over the places: the room is theirs.
            let foot = resizable_panel()
                .size(px(height))
                .fixed()
                .size_range(px(least)..px(most))
                .child(div().size_full().px(space(2.)).pt(space(1.5)).child(card));
            let both = v_resizable("sidebar-preview-split")
                .with_handle_appearance(Rc::new(|handle, _, cx| {
                    Some(Self::seam_grip(handle.state(), false, cx))
                }))
                .on_resize(|sizes, _, cx| {
                    if let Some(height) = sizes.read(cx).sizes().get(1) {
                        let saved = f64::from(f32::from(*height));
                        state::update(cx, |settings| settings.preview_height = Some(saved));
                    }
                })
                .child(
                    resizable_panel()
                        .size_range(px((places_min - taken).max(0.))..Pixels::MAX)
                        .child(places),
                )
                .child(foot);
            div().size_full().overflow_hidden().child(both).into_any_element()
        })
        .size_full()
        .into_any_element()
    }

    /// What shows where the room of a card is dragged, between two that are beside each other (`upright`) or one over the
    /// other: nothing until the pointer is there, then the pill that the sidebar's edge has too. The card's own edge is line
    /// enough.
    fn seam_grip(state: ResizeHandleState, upright: bool, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let tone = match state {
            ResizeHandleState::Idle => None,
            ResizeHandleState::Hovered => Some(t.muted_foreground.opacity(0.35)),
            ResizeHandleState::Pressed | ResizeHandleState::Dragging => Some(t.primary),
        };
        let (across, along) = (SIDEBAR_GRIP_PILL.width, SIDEBAR_GRIP_PILL.height);
        let pill = tone.map(|tone| div().flex_none().rounded_full().bg(tone));
        let seam = div().flex_none().flex();
        if upright {
            let pill = pill.map(|pill| pill.w(across).h(along));
            seam.h_full().w(px(1.)).items_center().justify_center().children(pill)
        } else {
            let pill = pill.map(|pill| pill.w(along).h(across));
            seam.w_full().h(px(1.)).items_start().justify_center().children(pill)
        }
        .into_any_element()
    }

    /// The dock at the foot of the sheet: the status bar's words at its two ends, and the commands' island
    /// over its middle. Each end is told the room it has beside the island (as last drawn), so it says what
    /// fits there and nothing of it runs under the island. Where the island isn't between them they may meet
    /// ([#208](https://github.com/shadijhade/glint/issues/208)).
    ///
    /// The dock's empty room is the window's caption, as the bar's is (#15): it moves the window, snaps it and a
    /// double-click maximizes it. What the status bar says and the island take the pointer themselves (they occlude
    /// the dock), so pressing them never moves the window.
    ///
    /// With the island at one end of the dock the words are beside it, and with it over the files they have the dock
    /// to themselves, which is then as low as they are. So they do while the toolbar is hidden, until something is in the
    /// basket: its pill is what is left of the toolbar. Where that is a strip, the dock is the strip.
    fn dock(&self, sheet: Sheet, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rem = f32::from(theme::rem_size(cx));
        let (bar_width, island) = self.command_bar.read(cx).widths(rem);
        let settings = state::settings(cx);
        let (bar, at) = (settings.style.bar, bar_at(cx));
        // The toolbar under the address is as wide as the window, or has a place beside it, and the dock is as wide as the
        // files are.
        let dock_width = if matches!(at, Some(BarAt::Rows | BarAt::BesideAddress)) {
            self.room_of_files(window)
        } else {
            bar_width
        };
        let docked = matches!(at, Some(BarAt::UnderFiles) | None);
        // What of the dock the words don't have.
        let taken = if !docked || island <= 0. {
            0.
        } else if bar.align == BarAlign::Center {
            island
        } else {
            island + f32::from(ISLAND_EDGE)
        };
        let beside = if dock_width > 0. && (island > 0. || at.is_none()) {
            ((dock_width - taken) / 2. - rem * 1.5).max(1.)
        } else {
            0.
        };
        let meet = taken <= 0. || bar.align != BarAlign::Center;
        self.status.read(cx).ends().set(Ends { each: beside, meet });
        let at_left = (bar.align == BarAlign::Start) != crate::i18n::is_rtl();
        let words = div().absolute().inset_0().child(self.status.clone());
        let words = match bar.align {
            _ if !docked => words,
            BarAlign::Center => words,
            BarAlign::Start | BarAlign::End if at_left => words.left(px(taken)),
            BarAlign::Start | BarAlign::End => words.right(px(taken)),
        };
        let strip = at == Some(BarAt::UnderFiles) && bar.shape == BarShape::Strip;
        let bars = Region::of_bar(&settings.style, cx);
        // On the sheet, on the window between its cards, or on the strip.
        let on = match sheet.shape {
            _ if strip => bars,
            SheetShape::Islands => Region::Window,
            SheetShape::Joined | SheetShape::Card | SheetShape::Open => Region::Sheet,
        };
        // The pill that is left of a hidden toolbar is on what the words are on.
        let bars = if at.is_none() { on } else { bars };
        region::on(on, || {
            let (under, frame) = if strip {
                sheet.strip_layers(false, cx)
            } else {
                (None, None)
            };
            let dock = div()
                .id("dock")
                .test_support()
                .window_control_area(WindowControlArea::Drag)
                .relative()
                .flex_none()
                .w_full()
                .text_color(theme::tokens(cx).foreground)
                .children(under)
                .child(words)
                .when(docked, |dock| {
                    let bar = region::on(bars, || self.command_bar.clone());
                    dock.child(div().absolute().inset_0().child(bar))
                })
                .children(frame);
            match at {
                Some(BarAt::UnderFiles) if strip => sheet.strip(dock.h(FLAT_BAR_HEIGHT), false, cx),
                Some(BarAt::UnderFiles) => dock.h(DOCK_HEIGHT),
                // The words beside the pill can take two lines.
                None if island > 0. => dock.h(DOCK_HEIGHT),
                Some(BarAt::Rows | BarAt::OverFiles | BarAt::BesideAddress) | None => dock.h(WORDS_HEIGHT),
            }
        })
        .into_any_element()
    }

    /// The sidebar's edge: a strip over the seam that drags its width (a double-click puts it back).
    fn sidebar_handle(&self, rail_right: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let at = self.sidebar_width - SIDEBAR_GRIP / 2.;
        let dragging_sidebar = self.sidebar_drag.is_some();
        let pill = div()
            .w(SIDEBAR_GRIP_PILL.width)
            .h(SIDEBAR_GRIP_PILL.height)
            .rounded_full()
            .when(dragging_sidebar, |p| p.bg(t.primary))
            .when(!dragging_sidebar, move |p| {
                p.bg(t.muted_foreground.opacity(0.))
                    .group_hover("sidebar-grip", |p| p.bg(t.muted_foreground.opacity(0.35)))
            });
        div()
            .id("sidebar-resize")
            .group("sidebar-grip")
            .role(Role::Splitter)
            .aria_label(t!("Resize sidebar"))
            .tooltip(|w, cx| tooltip_under(t!("Drag to resize · Double-click to reset"), w, cx))
            .absolute()
            .top(theme::size::RADIUS_SHEET.now())
            .bottom_0()
            .w(SIDEBAR_GRIP)
            .flex()
            .items_center()
            .justify_center()
            .map(|handle| if rail_right { handle.right(at) } else { handle.left(at) })
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    if window.clicks_on("sidebar-resize", event.click_count) >= 2 {
                        this.sidebar_width = SIDEBAR_START;
                        this.sidebar_drag = None;
                        state::update(cx, |settings| settings.sidebar_width = None);
                    } else {
                        this.sidebar_drag = Some((event.position.x, this.sidebar_width));
                    }
                    cx.notify();
                }),
            )
            .child(pill)
    }

    /// While the edge is held, a layer over the window takes the pointer: the drag follows it wherever it
    /// goes and ends when the button is let go.
    fn sidebar_drag_layer(rail_right: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-resizing")
            .absolute()
            .inset_0()
            .occlude()
            .cursor_col_resize()
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let Some((from, width)) = this.sidebar_drag {
                    let moved = event.position.x - from;
                    let wanted = if rail_right { width - moved } else { width + moved };
                    let next = wanted.clamp(SIDEBAR.start, SIDEBAR.end);
                    if next != this.sidebar_width {
                        this.sidebar_width = next;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_sidebar_go))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::let_sidebar_go))
    }

    /// The sidebar's edge is let go of: the width it was dragged to is kept.
    fn let_sidebar_go(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self
            .sidebar_drag
            .take()
            .is_some_and(|(_, was)| was != self.sidebar_width)
        {
            let width = f64::from(f32::from(self.sidebar_width));
            state::update(cx, |settings| settings.sidebar_width = Some(width));
        }
        cx.notify();
    }
}
