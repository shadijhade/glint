//! The window's parts below the bar: a pane, the sheet, the rail, the dock and the sidebar's handle.

use super::dragged_preview_width;
use crate::components::menus::tooltip_under;
use crate::components::mosaic::{MosaicEvent, TileIsland, TileZone, mosaic, shuts};
use crate::components::preview::PreviewPane;
use crate::components::shown::{Shown, shown_in};
use crate::components::tab_strip::TabStrip;
use crate::components::{frequent_folders, preview, wallpaper};
use crate::kit::prelude::*;
use crate::workspace::{
    ACTIVE_PANE_LINE, DOCK_HEIGHT, PaneViews, RAIL_FOOT, SIDEBAR, SIDEBAR_GRIP, SIDEBAR_GRIP_PILL, SIDEBAR_START,
    TITLE_BAR_HEIGHT, Workspace,
};
use glint_model::mosaic::{Mosaic, Side};

/// The copy queue's panel stands 40 px above the foot of what holds it: the window, over the dock. In a window that
/// answers a dialog the files hold it, in room that reaches this far below them, so that it ends 8 px above the strip.
const QUEUE_OVER_DOCK: Rems = Rems(2.);
/// How far off its place a pane that comes beside the files starts ([`Arrival::from`]).
const PANE_COMES_FROM: f32 = 10.;
/// What a pane, by its number, and the preview pane leave as (`leaves`): what has their room is `uncovered` by them.
const PANE_OUT: &str = "pane-out";
const PREVIEW_OUT: &str = "preview-out";
/// The files and the preview pane beside them, each in a panel of its own.
const FILES_AND_PREVIEW: &str = "files-preview";
use crate::{explorer, stage, state, t, theme};
use gpui_kit::base::ResizeHandleState;
use std::rc::Rc;

impl Workspace {
    /// Pane `pane` of `laid_out`: the view its tab asks for, under its head.
    fn pane(&self, pane: usize, laid_out: &Mosaic<usize>, cx: &App) -> AnyElement {
        let Some((slot, views)) = self.panes.get(pane).and_then(|slot| Some((slot, slot.views.as_ref()?))) else {
            return div().size_full().into_any_element();
        };
        let view: AnyElement = match shown_in(pane, cx) {
            Some(Shown::ThisPc) => views.this_pc.clone().into_any_element(),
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
        // The search and closed-folder bars, then the compare bar, on top of everything else in the pane (each draws
        // nothing when it has nothing to say).
        // Over them all, the head: the folder's name and what is in it (nothing for This PC, the map, or a search, but
        // while there are several panes a line to carry each by). A window that answers a dialog keeps that room for
        // the files: its address says where they are.
        let several = laid_out.count() > 1;
        let shows_items = shows_rows || matches!(shown_in(pane, cx), Some(Shown::Columns));
        let headed = (shows_items || several) && self.dialog.is_none();
        let head = headed.then(|| self.head(pane, several, views, cx).into_any_element());
        let (path, bars, compare) = (views.path.clone(), views.bars.clone(), views.compare.clone());
        let told = views.head.read(cx).told();
        // Made once the pane has its box, so that the head is told how wide it is in this frame before it is
        // drawn: it is as wide as its pane.
        let view = fitted(move |bounds, _, _| {
            told.set(f32::from(bounds.size.width));
            col()
                .size_full()
                .child(div().flex_none().child(path))
                .children(head)
                .child(div().flex_none().child(bars))
                .child(div().flex_none().child(compare))
                .child(div().flex_1().min_h_0().child(view))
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
            .child(view)
            .children(self.active_line(pane, laid_out, cx));
        Self::comes_and_goes(pane, slot.came, framed, laid_out)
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
        let head = div().id(("pane-grip", pane)).flex_none().child(views.head.clone());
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

    pub(super) fn body(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = crate::i18n::is_rtl();
        let rail = self.rail(window, cx);
        let files = self.panes(cx);
        let files = self.with_preview(files, window, rtl, cx);
        // A window that answers a dialog has the strip in the dock's place.
        let (files, foot) = match &self.dialog {
            Some(dialog) => (self.with_queue(files), dialog.strip.clone().into_any_element()),
            None => (files, self.dock(cx).into_any_element()),
        };
        let sheet = Self::sheet(t, rtl, wallpaper::pane(cx), files, foot);
        row_start()
            .relative()
            .size_full()
            .child(rail)
            .child(sheet)
            .child(self.sidebar_handle(t, rtl, cx))
            // While the edge is held, a layer over the window takes the pointer.
            .when(self.sidebar_drag.is_some(), |body| {
                body.child(Self::sidebar_drag_layer(rtl, cx))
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
    fn preview_beside(&self, cx: &App) -> Option<&Entity<PreviewPane>> {
        self.preview.as_ref().filter(|_| !preview::is_in_sidebar(cx))
    }

    /// `files` with the preview pane at the end edge, its width kept in the settings.
    fn with_preview(&self, files: AnyElement, window: &Window, rtl: bool, cx: &mut Context<Self>) -> AnyElement {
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
                    FILES_AND_PREVIEW.into(),
                    std::any::type_name::<ResizablePanelGroup>().into(),
                ];
                let files = place.into_iter().fold(files, |files, name| {
                    div().id(name).size_full().child(files).into_any_element()
                });
                uncovered(PREVIEW_OUT, files).into_any_element()
            }
            Some(pane) => {
                // At the end edge, its width kept in the settings: a drag of its handle saves the new width back to
                // `preview_width`.
                let rem = f32::from(theme::rem_size(cx));
                let container = (f32::from(window.viewport_size().width) - f32::from(self.sidebar_width)).max(0.);
                let width = preview::pane_width(state::settings(cx).preview_width, container, rem, false);
                let shown = resizable_panel().child(files);
                let pane = div().size_full().child(pane.clone());
                let pane = if self.beside.preview_came {
                    arrives("preview-in", pane, Self::from_the_end(rtl))
                } else {
                    pane.into_any_element()
                };
                let pane = leaves(PREVIEW_OUT, pane).shuts(rtl);
                let side = resizable_panel().size(px(width)).child(pane);
                // The preview is the last panel from the start, or the first when the window is mirrored.
                let side_index = usize::from(!rtl);
                let group = h_resizable(FILES_AND_PREVIEW).on_resize(move |sizes, _, cx| {
                    if let Some(width) = sizes.read(cx).sizes().get(side_index) {
                        let saved = dragged_preview_width(f32::from(*width));
                        state::update(cx, |settings| settings.preview_width = Some(saved));
                    }
                });
                let group = if rtl {
                    group.child(side).child(shown)
                } else {
                    group.child(shown).child(side)
                };
                div().size_full().child(group).into_any_element()
            }
        }
    }

    /// The rail on the chrome, at the start edge (left in English, right in Arabic): the open tabs, then the
    /// places under them, and the preview at its foot when Settings puts it there.
    fn rail(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let places = div().size_full().min_h_0().child(self.sidebar.clone());
        let preview = self.preview.as_ref().filter(|_| preview::is_in_sidebar(cx));
        let places = match preview {
            Some(preview) => Self::over_preview(places, preview.clone(), self.beside.preview_came, window, cx),
            None => places.into_any_element(),
        };
        TabStrip::takes_panes(&self.tabs, col().id("sidebar"))
            .test_support()
            .flex_none()
            .h_full()
            .w(self.sidebar_width)
            .pb(RAIL_FOOT)
            // A window that answers a dialog has one tab, which its address names.
            .when(self.dialog.is_none(), |rail| {
                rail.child(div().flex_none().px(space(2.)).child(self.tabs.clone()))
            })
            .child(div().flex_1().min_h_0().child(places))
    }

    /// The sidebar's `places` over the preview pane, a card on the chrome. The line between them drags its height, which
    /// the settings keep. `came`: the person has just asked for the card, and it comes up from the rail's foot.
    fn over_preview(places: Div, preview: Entity<PreviewPane>, came: bool, window: &Window, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let tall = f32::from(window.viewport_size().height - TITLE_BAR_HEIGHT);
        let height = preview::pane_height(state::settings(cx).preview_height, tall, f32::from(theme::rem_size(cx)));
        let card = div()
            .id("sidebar-preview")
            .test_support()
            .size_full()
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .bg(t.sheet)
            .overflow_hidden()
            .children(wallpaper::pane(cx))
            .child(preview);
        let card = if came {
            let rising = Arrival::from(0., PANE_COMES_FROM).over(theme::motion::BASE);
            arrives("sidebar-preview-in", card, rising)
        } else {
            card.into_any_element()
        };
        // Hidden, or moved beside the files, it goes where it was, back toward the foot it came from.
        let card = leaves("sidebar-preview-out", card).toward((0.5, 1.));
        let foot = resizable_panel()
            .size(px(height))
            .size_range(px(preview::MIN_HEIGHT)..px(0.7 * tall))
            .child(div().size_full().px(space(2.)).pt(space(1.5)).child(card));
        v_resizable("sidebar-preview-split")
            .with_handle_appearance(Rc::new(|handle, _, cx| Some(Self::preview_grip(handle.state(), cx))))
            .on_resize(|sizes, _, cx| {
                if let Some(height) = sizes.read(cx).sizes().get(1) {
                    let saved = f64::from(f32::from(*height));
                    state::update(cx, |settings| settings.preview_height = Some(saved));
                }
            })
            .child(resizable_panel().child(places))
            .child(foot)
            .into_any_element()
    }

    /// What shows where the preview's height is dragged: nothing until the pointer is there, then the pill that the
    /// sidebar's edge has too. The card's own edge is line enough.
    fn preview_grip(state: ResizeHandleState, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let tone = match state {
            ResizeHandleState::Idle => None,
            ResizeHandleState::Hovered => Some(t.muted_foreground.opacity(0.35)),
            ResizeHandleState::Pressed | ResizeHandleState::Dragging => Some(t.primary),
        };
        div()
            .flex_none()
            .w_full()
            .h(px(1.))
            .flex()
            .items_start()
            .justify_center()
            .children(tone.map(|tone| {
                div()
                    .flex_none()
                    .w(SIDEBAR_GRIP_PILL.height)
                    .h(SIDEBAR_GRIP_PILL.width)
                    .rounded_full()
                    .bg(tone)
            }))
            .into_any_element()
    }

    /// The dock at the foot of the sheet: the status bar's words at its two ends, and the commands' island
    /// over its middle. Each end is told the room it has beside the island (as last drawn), so it says what
    /// fits there and nothing of it runs under the island.
    ///
    /// The dock's empty room is the window's caption, as the bar's is (#15): it moves the window, snaps it and a
    /// double-click maximizes it. What the status bar says and the island take the pointer themselves (they occlude
    /// the dock), so pressing them never moves the window.
    fn dock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = f32::from(theme::rem_size(cx));
        let (dock_width, island) = self.command_bar.read(cx).widths(rem);
        let beside = if dock_width > 0. && island > 0. {
            ((dock_width - island) / 2. - rem * 1.5).max(1.)
        } else {
            0.
        };
        self.status.read(cx).beside().set(beside);
        div()
            .id("dock")
            .test_support()
            .window_control_area(WindowControlArea::Drag)
            .relative()
            .flex_none()
            .w_full()
            .h(DOCK_HEIGHT)
            .child(self.status.clone())
            .child(div().absolute().inset_0().child(self.command_bar.clone()))
    }

    /// The sheet: the files and the dock, a step forward of the chrome and part of the window: it runs to
    /// the window's end and bottom edges, and where it meets the bar and the rail it has a hairline and one
    /// rounded corner. No shadow and no gap round it: it is the window's own floor, not a card lying on it.
    /// `frost` is what blurs a wallpaper under it, when one shows.
    fn sheet(
        t: &theme::Tokens,
        rtl: bool,
        frost: Option<AnyElement>,
        files: AnyElement,
        dock: impl IntoElement,
    ) -> impl IntoElement {
        let sheet = div()
            .id("content")
            .role(Role::Main)
            .test_support()
            .relative()
            .size_full()
            // A veil, so the window's light runs on under it unbroken.
            .bg(t.sheet)
            .border_color(t.stroke)
            .border_t_1()
            .map(|sheet| {
                if rtl {
                    sheet.border_r_1().rounded_tr(theme::size::RADIUS_SHEET)
                } else {
                    sheet.border_l_1().rounded_tl(theme::size::RADIUS_SHEET)
                }
            })
            .overflow_hidden()
            .children(frost)
            .child(
                col()
                    .size_full()
                    .child(div().flex_1().min_h_0().child(files))
                    .child(dock),
            );
        div().flex_1().min_w_0().h_full().child(sheet)
    }

    /// The sidebar's edge: a strip over the seam that drags its width (a double-click puts it back).
    fn sidebar_handle(&self, t: &theme::Tokens, rtl: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let at = self.sidebar_width - SIDEBAR_GRIP / 2.;
        let dragging_sidebar = self.sidebar_drag.is_some();
        let pill = div()
            .w(SIDEBAR_GRIP_PILL.width)
            .h(SIDEBAR_GRIP_PILL.height)
            .rounded_full()
            .when(dragging_sidebar, |p| p.bg(t.primary))
            .when(!dragging_sidebar, |p| {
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
            .top(theme::size::RADIUS_SHEET)
            .bottom_0()
            .w(SIDEBAR_GRIP)
            .flex()
            .items_center()
            .justify_center()
            .map(|handle| if rtl { handle.right(at) } else { handle.left(at) })
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    if event.click_count >= 2 {
                        this.sidebar_width = SIDEBAR_START;
                        this.sidebar_drag = None;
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
    fn sidebar_drag_layer(rtl: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sidebar-resizing")
            .absolute()
            .inset_0()
            .cursor_col_resize()
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if let Some((from, width)) = this.sidebar_drag {
                    let moved = event.position.x - from;
                    let wanted = if rtl { width - moved } else { width + moved };
                    let next = wanted.clamp(SIDEBAR.start, SIDEBAR.end);
                    if next != this.sidebar_width {
                        this.sidebar_width = next;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.sidebar_drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _, cx| {
                    this.sidebar_drag = None;
                    cx.notify();
                }),
            )
    }
}
