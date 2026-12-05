//! The window's own parts: the bar, the rail, the sheet and its panes, and how the window draws.

use super::{
    DOCK_HEIGHT, LIGHT_TURNS_IN, Light, RAIL_FOOT, SHEET_EDGE, SIDEBAR, SIDEBAR_START, Showing, Shown,
    TITLE_BAR_HEIGHT, Workspace,
};
use crate::components::address_bar::AddressBar;
use crate::components::command_bar::keys_of;
use crate::components::frequent_folders;
use crate::components::hop;
use crate::components::menus::{MenuHost, Node};
use crate::components::palette;
use crate::components::preview;
use crate::components::tab_strip::{PaneDropZone, menu as tab_menu};
use crate::explorer;
use crate::explorer::{Explorer, Tab};
use crate::kit::prelude::*;
use crate::platform::haptics::{self, HapticCue};
use crate::{actions, dialogs, stage, state, t, theme};
use glint_model::paths::same_path;
use glint_model::store::ViewMode;
use std::rc::Rc;
use std::time::Instant;

impl Workspace {
    // ---- The window's parts -----------------------------------------------------------------------------------

    /// The bar: the kit's title bar (the window's buttons, the snap layouts, the drag area), taller for the address
    /// field and with no fill or rule of its own: it is chrome, like the rail.
    fn title_bar() -> TitleBar {
        TitleBar::new()
            .h(TITLE_BAR_HEIGHT)
            .bg(gpui_kit::transparent_black())
            .border_b_0()
    }

    /// The color of the place the active pane shows: a special place's own, the nearest known folder's it is in
    /// (Documents, and everything under it), else the accent.
    pub(super) fn place_tone(cx: &App) -> Hsla {
        use glint_model::paths::{GALLERY, RECENT, is_recycle_bin};
        let explorer = explorer::explorer(cx).read(cx);
        let accent = theme::tokens(cx).primary;
        let Some(tab) = explorer.active_tab() else {
            return accent;
        };
        let path = tab.path.as_str();
        if tab.is_this_pc() {
            return accent;
        }
        if is_recycle_bin(path) {
            return theme::place_tone(theme::Place::RecycleBin, cx);
        }
        if same_path(path, RECENT) {
            return theme::place_tone(theme::Place::Recent, cx);
        }
        if same_path(path, GALLERY) {
            return theme::place_tone(theme::Place::Gallery, cx);
        }
        // The deepest known folder the path is, or is in.
        let lower = path.to_lowercase();
        explorer
            .known_folders()
            .iter()
            .filter(|known| {
                let base = known.path.to_lowercase();
                let base = base.trim_end_matches('\\');
                lower == base || lower.strip_prefix(base).is_some_and(|rest| rest.starts_with('\\'))
            })
            .max_by_key(|known| known.path.len())
            .map_or(accent, |known| theme::place_tone(theme::Place::Known(known.id), cx))
    }

    /// The light behind the window: a wash of the place's color from the top, fullest over the rail, under
    /// everything (the sheet is a veil over it, so nothing cuts it off). When the place changes the light turns to
    /// its color; while another window is in front it dims.
    fn light(&mut self, window: &Window, cx: &App) -> impl IntoElement {
        use gpui_kit::{Animation, AnimationExt as _};
        crate::art::set_scale(window.scale_factor());
        let (dark, rtl) = (theme::tokens(cx).dark, crate::i18n::is_rtl());
        let hue = Self::place_tone(cx).h;
        match self.light.hue {
            // A few degrees is the same light (pictures are shared within 3°), wrapping cleanly across red (0 / 1).
            Some(now) => {
                let d = (now - hue).rem_euclid(1.);
                if d.min(1. - d) >= 0.008 {
                    self.light = Light {
                        hue: Some(hue),
                        from: Some(now),
                        turn: self.light.turn + 1,
                        turned_at: Some(Instant::now()),
                        was_active: self.light.was_active,
                        active_turn: self.light.active_turn,
                    };
                }
            }
            None => self.light.hue = Some(hue),
        }
        // Drop the leaving layer once the transition completes so at rest only a single aurora image is drawn.
        if self.light.from.is_some() && self.light.turned_at.is_some_and(|at| at.elapsed() >= LIGHT_TURNS_IN) {
            self.light.from = None;
            self.light.turned_at = None;
        }
        let active = window.is_window_active();
        if matches!(self.light.was_active, Some(prev) if prev != active) {
            self.light.active_turn += 1;
        }
        self.light.was_active = Some(active);

        let picture = |hue: f32| {
            img(crate::art::aurora(hue, dark, rtl))
                .size_full()
                .object_fit(gpui_kit::ObjectFit::Fill)
        };
        let layer = || div().absolute().inset_0();
        let turn = self.light.turn;
        let lights = match self.light.from.filter(|_| !cx.reduce_motion()) {
            // Turning: the old light goes as the new one comes.
            Some(from) => layer()
                .child(layer().child(picture(from)).with_animation(
                    ("light-going", turn),
                    Animation::new(LIGHT_TURNS_IN).with_easing(gpui_kit::ease_in_out),
                    |old, delta| old.opacity(1. - delta),
                ))
                .child(layer().child(picture(hue)).with_animation(
                    ("light-coming", turn),
                    Animation::new(LIGHT_TURNS_IN).with_easing(gpui_kit::ease_in_out),
                    Styled::opacity,
                )),
            None => layer().child(picture(hue)),
        };
        let target = if active { 1. } else { 0.5 };
        if self.light.active_turn > 0 && !cx.reduce_motion() {
            let from = if active { 0.5 } else { 1. };
            lights
                .with_animation(
                    ("light-active", self.light.active_turn),
                    Animation::new(theme::motion::BASE).with_easing(gpui_kit::ease_in_out),
                    move |el, delta| el.opacity(from + (target - from) * delta),
                )
                .into_any_element()
        } else {
            lights.opacity(target).into_any_element()
        }
    }

    pub(super) fn mark_nodes() -> Vec<Node> {
        let item = |label: SharedString, icon: IconName, tag: &str, action: &dyn gpui_kit::Action| {
            let mut entry = tab_menu::row(label, icon, tag, "");
            entry.hint = keys_of(action).map(SharedString::from);
            Node::Item(entry)
        };
        vec![
            item(t!("Settings"), IconName::Settings, "settings", &actions::OpenSettings),
            item(
                t!("Command palette"),
                IconName::Command,
                "palette",
                &actions::CommandPalette,
            ),
            item(
                t!("Keyboard shortcuts"),
                IconName::Keyboard,
                "shortcuts",
                &actions::ShowShortcuts,
            ),
            Node::Separator,
            item(t!("New window"), IconName::AppWindow, "new-window", &actions::NewWindow),
        ]
    }

    /// Opens or closes the app's own menu under Glint's logo mark using [`MenuView`].
    fn toggle_mark_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mark_menu.take().is_some() {
            cx.notify();
            return;
        }
        if self
            .mark_dismissed
            .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(300))
        {
            return;
        }
        self.menus.update(cx, MenuHost::close);
        let b = self.mark_bounds.get();
        let rtl = crate::i18n::is_rtl();
        let at = if b.size.width > px(0.) && b.size.height > px(0.) {
            point(if rtl { b.right() } else { b.left() }, b.bottom() + px(4.))
        } else {
            point(px(12.), TITLE_BAR_HEIGHT)
        };
        self.mark_menu = tab_menu::Popup::open(
            Self::mark_nodes(),
            t!("Glint: settings and more"),
            at,
            window,
            cx,
            |this, chose, window, cx| {
                this.mark_menu = None;
                this.mark_dismissed = Some(Instant::now());
                cx.notify();
                let Some(chose) = chose else {
                    return;
                };
                match chose.tag.as_str() {
                    "settings" => Self::open_settings(window, cx),
                    "palette" => palette::toggle(window, cx),
                    "shortcuts" => dialogs::shortcuts::open(window, cx),
                    "new-window" => Self::explorer(cx, |e, cx| e.open_in_new_window(None, cx)),
                    _ => {}
                }
            },
        );
        cx.notify();
    }

    /// Glint's mark (the folder with the glint on its corner) at the start of the bar: the installer's logo, drawn
    /// small, made once. It is a button: the app's own menu opens under it (Settings, the palette, the shortcut
    /// sheet, another window), so those have a place to be found that isn't a key.
    fn mark(&self, cx: &mut Context<Self>) -> impl IntoElement {
        thread_local! {
            static MARK: std::sync::Arc<Image> = {
                // The drawing is 1024 units square; asked for at 40 px it is sharp at 20 px on any screen.
                let svg = include_str!("../../../glint/installer/logo.svg")
                    .replacen("width=\"1024\" height=\"1024\"", "width=\"40\" height=\"40\"", 1);
                std::sync::Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            };
        }
        let open = self.mark_menu.is_some();
        let name = t!("Glint: settings and more");
        let button = Button::new("glint-mark")
            .ghost()
            .small()
            .selected(open)
            .accessibility_label(name.clone())
            .when(!open, |b| b.tooltip(name))
            .child(img(MARK.with(Clone::clone)).size(px(20.)).flex_none())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_mark_menu(window, cx)));
        let bounds = self.mark_bounds.clone();
        let measure = canvas(move |box_bounds, _, _| bounds.set(box_bounds), |_, (), _, _| {})
            .absolute()
            .inset_0();
        // Pressing it never drags the window.
        div()
            .id("glint-mark-place")
            .occlude()
            .relative()
            .flex_none()
            .me(1.)
            .child(measure)
            .child(button)
    }

    /// The end of the bar, before the window's own buttons: what is being shared, and Update while a newer Glint
    /// is ready. Empty most of the time.
    fn bar_end(cx: &mut Context<Self>) -> impl IntoElement {
        row_start()
            .id("bar-end")
            // Pressing these never drags the window.
            .occlude()
            .flex_none()
            .gap(space(0.5))
            .px(space(1.))
            // 'Update' while a newer Glint is ready (a spinner while it downloads).
            .children(crate::updater::update_button(cx))
    }

    /// What pane `pane` shows, as its stage tells one view from the next.
    fn showing(pane: usize, cx: &App) -> Option<Showing> {
        let shown = Self::shown_in(pane, cx)?;
        let tab = explorer::explorer(cx).read(cx).pane_tab(pane)?;
        Some(Showing {
            tab: tab.id,
            key: tab.view_key(),
            path: tab.path.clone(),
            find: tab.find.is_some(),
            shown: Some(shown),
            ready: tab.ready,
        })
    }

    /// Each pane that shows something else than at the last frame gets its stage's cue: into a folder, out of
    /// one, the list for the grid, or over to somewhere else. Called at the start of a frame, before the views
    /// have drawn the new place: they still know where they drew the old one's rows.
    fn cue_stages(&mut self, window: &Window, cx: &mut Context<Self>) {
        for pane in 0..2 {
            let now = Self::showing(pane, cx);
            let before = std::mem::replace(&mut self.stages[pane].showing, now.clone());
            // Where the zoom asked the next view to be: for the view this frame brings, or nobody.
            let anchor = self.anchors[pane].take();
            let (Some(before), Some(now)) = (before, now) else {
                continue;
            };
            // Nothing flies from a tab that had nothing to show yet (the window's first folder simply appears).
            if before == now || !before.ready {
                continue;
            }
            if let Some(plan) = self.plan(pane, &before, &now, window, cx) {
                if matches!(plan, stage::Plan::Morph) {
                    self.morph(pane, now.shown == Some(Shown::Grid), anchor, window, cx);
                }
                self.cue(pane, plan);
            }
        }
    }

    /// Pane `pane`'s list has given way to its grid (`to_grid`) or its grid to its list, in the same folder: the
    /// view that arrives shows the same items (`anchor`: the one the zoom was over and how far down the view it
    /// was; else the first one the old view showed), and flies each from where the old view drew it.
    fn morph(
        &mut self,
        pane: usize,
        to_grid: bool,
        anchor: Option<stage::Anchor>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(views) = &self.panes[pane] else {
            return;
        };
        let (list, grid) = (views.list.clone(), views.grid.clone());
        // Under reduced motion the place is kept and nothing flies.
        let flies = !cx.reduce_motion();
        let now = cx.background_executor().now();
        if to_grid {
            let anchor = anchor.or_else(|| list.read(cx).anchor_at(None, window));
            let (from, rem) = (list.clone(), window.rem_size());
            let morph = flies.then(|| stage::Morph::new(move |path, cx| from.read(cx).picture_of(path, rem), now));
            grid.update(cx, |grid, cx| grid.arrive(anchor, morph, cx));
        } else {
            let anchor = anchor.or_else(|| grid.read(cx).anchor_at(None));
            let from = grid.clone();
            let morph = flies.then(|| stage::Morph::new(move |path, cx| from.read(cx).picture_of(path), now));
            list.update(cx, |list, cx| list.arrive(anchor, morph, cx));
        }
    }

    /// The zoom in pane `pane` goes from the list to the grid's smallest tiles (`to_grid`) or from those back to
    /// the list: the tab's view changes, and the view that comes is asked to show `anchor` where it was.
    pub(super) fn zoom_view(
        &mut self,
        pane: usize,
        to_grid: bool,
        anchor: Option<stage::Anchor>,
        cx: &mut Context<Self>,
    ) {
        haptics::trigger(
            HapticCue::ZoomDetent,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        let tab = explorer::explorer(cx).read(cx).pane_tab_id(pane);
        self.anchors[pane] = anchor;
        if to_grid {
            // The grid begins where the list leaves off: a notch back is the list again.
            if let Some(smallest) = glint_model::grid::TILE_SIZES.first().map(|spec| spec.size)
                && state::settings(cx).tile_size != smallest
            {
                state::update(cx, |settings| settings.tile_size = smallest);
            }
        }
        let view = if to_grid { ViewMode::Grid } else { ViewMode::List };
        Self::explorer(cx, |e, cx| e.set_view(view, Some(tab), cx));
    }

    /// Pane `pane`'s stage flies `plan`.
    fn cue(&mut self, pane: usize, plan: stage::Plan) {
        crate::perf::say(|| format!("cue pane={pane} plan={}", plan.name()));
        let staged = &mut self.stages[pane];
        staged.cues += 1;
        staged.cue = Some(stage::Cue {
            serial: staged.cues,
            plan,
        });
    }

    /// [`Self::bump`], for the self-test's tour of how panes move.
    pub(crate) fn nudge(&mut self, pane: usize, inward: bool, window: &Window, cx: &mut Context<Self>) {
        self.bump(pane, inward, window, cx);
    }

    /// The zoom has nowhere to go in pane `pane`: its view gives a little about the pointer and comes back.
    pub(super) fn bump(&mut self, pane: usize, inward: bool, window: &Window, cx: &mut Context<Self>) {
        haptics::trigger(
            HapticCue::BumpLimit,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        self.cue(
            pane,
            stage::Plan::Bump {
                inward,
                pivot: Some(window.mouse_position()),
            },
        );
        cx.notify();
    }

    /// How pane `pane`'s view gives way, going from what it showed to what it shows now.
    fn plan(&self, pane: usize, before: &Showing, now: &Showing, window: &Window, cx: &App) -> Option<stage::Plan> {
        use stage::Plan;
        let views = self.panes[pane].as_ref()?;
        if before.tab != now.tab {
            return Some(Plan::Swap);
        }
        if before.key != now.key {
            if before.find || now.find {
                return Some(Plan::Swap);
            }
            // Into a folder the old view showed (or one inside it): from its row or tile.
            if let Some(step) = stage::step_toward(&before.path, &now.path) {
                let spot = match before.shown {
                    Some(Shown::List | Shown::Columns) => views.list.read(cx).spot_of(&step, window),
                    Some(Shown::Grid) => views.grid.read(cx).spot_of(&step),
                    // This PC has a tile for the folder itself (Documents) or for its drive.
                    Some(Shown::ThisPc) => {
                        let this_pc = views.this_pc.read(cx);
                        this_pc.spot_of(&now.path).or_else(|| this_pc.spot_of(&step))
                    }
                    _ => None,
                };
                return Some(Plan::Dive(spot));
            }
            // Out to a folder above: onto the row or tile of the one left, once the new view has placed it.
            if let Some(step) = stage::step_toward(&now.path, &before.path) {
                let (list, grid, this_pc) = (views.list.clone(), views.grid.clone(), views.this_pc.clone());
                let (shown, left) = (now.shown, before.path.clone());
                let spot: stage::Spot = Rc::new(move |window, cx| match shown {
                    Some(Shown::List | Shown::Columns) => list.read(cx).spot_of(&step, window),
                    Some(Shown::Grid) => grid.read(cx).spot_of(&step),
                    Some(Shown::ThisPc) => {
                        let this_pc = this_pc.read(cx);
                        this_pc.spot_of(&left).or_else(|| this_pc.spot_of(&step))
                    }
                    _ => None,
                });
                return Some(Plan::Rise(Some(spot)));
            }
            return Some(Plan::Swap);
        }
        // The same place seen another way. Between the list and the grid its items fly from the one's places to
        // the other's; the map and the columns give way where they are. The tiles' sizes are the grid's own to
        // zoom between.
        match (before.shown, now.shown) {
            (before, now) if before == now => None,
            (Some(Shown::List), Some(Shown::Grid)) | (Some(Shown::Grid), Some(Shown::List)) => Some(Plan::Morph),
            _ => Some(Plan::Swap),
        }
    }

    /// Pane `pane`: the view its tab asks for, and the zone a dragged tab can be dropped on.
    fn pane(&self, pane: usize, cx: &App) -> AnyElement {
        let Some(views) = &self.panes[pane] else {
            return div().size_full().into_any_element();
        };
        let view: AnyElement = match Self::shown_in(pane, cx) {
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
                tab.is_some_and(|tab| glint_model::paths::is_gallery(&tab.path)),
            )
        };
        let shows_rows = matches!(Self::shown_in(pane, cx), Some(Shown::List | Shown::Grid) | None);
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
        let view = match (&self.readmes[pane], shows_rows) {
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
        // Over them all, the head: the folder's name and what is in it (nothing for This PC, the map, or a search).
        let headed = shows_rows || matches!(Self::shown_in(pane, cx), Some(Shown::Columns));
        let view = col()
            .size_full()
            .when(headed, |view| view.child(div().flex_none().child(views.head.clone())))
            .child(div().flex_none().child(views.bars.clone()))
            .child(div().flex_none().child(views.compare.clone()))
            .child(div().flex_1().min_h_0().child(view));
        // On its stage: going into a folder, out of one, or anywhere else flies there.
        let view = stage::stage(&self.stages[pane].hand, self.stages[pane].cue.clone(), view);
        let explorer = explorer::explorer(cx).read(cx);
        let active_rail = explorer.is_dual() && explorer.active_pane() == pane;
        div()
            .id(("pane", pane))
            .test_support()
            .relative()
            .size_full()
            .min_w_0()
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), move |_, _, cx| {
                cx.stop_propagation();
                Self::side_button(Some(pane), true, cx);
            })
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), move |_, _, cx| {
                cx.stop_propagation();
                Self::side_button(Some(pane), false, cx);
            })
            .child(view)
            .when(active_rail, |pane_el| {
                pane_el.child(
                    div()
                        .id(("pane-active-rail", pane))
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .mx(space(4.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(theme::tokens(cx).primary),
                )
            })
            .child(PaneDropZone::new(pane))
            .into_any_element()
    }

    fn body(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = crate::i18n::is_rtl();
        let rem = f32::from(theme::rem_size(cx));
        let preview_w = if self.preview.is_some() {
            let preview_container = (f32::from(window.viewport_size().width) - f32::from(self.sidebar_width)).max(0.);
            preview::pane_width(state::settings(cx).preview_width, preview_container, rem, false)
        } else {
            0.
        };
        let files = self.panes(window, preview_w, rtl, cx);
        let files = self.with_preview(files, window, rtl, cx);
        let sheet = Self::sheet(t, rtl, files, self.dock(cx));
        row_start()
            .relative()
            .size_full()
            .child(self.rail())
            .child(sheet)
            .child(self.sidebar_handle(t, rtl, cx))
            // While the edge is held, a layer over the window takes the pointer.
            .when(self.sidebar_drag.is_some(), |body| {
                body.child(Self::sidebar_drag_layer(rtl, cx))
            })
    }

    /// The pane or the two panes side by side, which the sheet shows.
    fn panes(&self, window: &Window, preview_w: f32, rtl: bool, cx: &mut Context<Self>) -> AnyElement {
        let dual = explorer::explorer(cx).read(cx).is_dual();
        if dual {
            // The first pane at the start edge, the second beside it, the divider between them draggable.
            let container = (f32::from(window.viewport_size().width)
                - f32::from(self.sidebar_width)
                - f32::from(SHEET_EDGE)
                - preview_w)
                .max(0.);
            let share = state::settings(cx).dual_split.map(|s| s.clamp(0.2, 0.8));
            let (first, second) = match share.filter(|_| container > 0.) {
                Some(share) => (
                    resizable_panel()
                        .size(px(container * glint_model::num::nearest_f32(share)))
                        .child(self.pane(0, cx)),
                    resizable_panel()
                        .size(px(container * glint_model::num::nearest_f32(1. - share)))
                        .child(self.pane(1, cx)),
                ),
                None => (
                    resizable_panel().child(self.pane(0, cx)),
                    resizable_panel().child(self.pane(1, cx)),
                ),
            };
            let first_idx = usize::from(rtl);
            let second_idx = 1 - first_idx;
            let seen = self.dual_split_seen.clone();
            let group = h_resizable(("panes", self.dual_split_gen)).on_resize(move |sizes, _, cx| {
                let sizes = sizes.read(cx).sizes();
                if let (Some(w_first), Some(w_second)) = (sizes.get(first_idx), sizes.get(second_idx)) {
                    let first = f64::from(f32::from(*w_first));
                    let total = first + f64::from(f32::from(*w_second));
                    if total > 0. {
                        let share = (first / total).clamp(0.2, 0.8);
                        seen.set(Some(share));
                        state::update(cx, |s| s.dual_split = Some(share));
                    }
                }
            });
            let group = if rtl {
                group.child(second).child(first)
            } else {
                group.child(first).child(second)
            };
            div().size_full().child(group).into_any_element()
        } else {
            self.pane(0, cx)
        }
    }

    /// `files` with the preview pane at the end edge, its width kept in the settings.
    fn with_preview(&self, files: AnyElement, window: &Window, rtl: bool, cx: &mut Context<Self>) -> AnyElement {
        match &self.preview {
            None => files,
            Some(pane) => {
                // At the end edge, its width kept in the settings: a drag of its handle saves the new width back to
                // `preview_width`.
                let rem = f32::from(theme::rem_size(cx));
                let container = (f32::from(window.viewport_size().width) - f32::from(self.sidebar_width)).max(0.);
                let width = preview::pane_width(state::settings(cx).preview_width, container, rem, false);
                let shown = resizable_panel().child(files);
                let side = resizable_panel()
                    .size(px(width))
                    .child(div().id("preview-pane").size_full().child(pane.clone()));
                // The preview is the last panel from the start, or the first when the window is mirrored.
                let side_index = usize::from(!rtl);
                let group = h_resizable("files-preview").on_resize(move |sizes, _, cx| {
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
    /// places under them.
    fn rail(&self) -> impl IntoElement {
        col()
            .id("sidebar")
            .test_support()
            .flex_none()
            .h_full()
            .w(self.sidebar_width)
            .pb(RAIL_FOOT)
            .child(div().flex_none().px(space(2.)).child(self.tabs.clone()))
            .child(div().flex_1().min_h_0().child(self.sidebar.clone()))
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
    fn sheet(t: &theme::Tokens, rtl: bool, files: AnyElement, dock: impl IntoElement) -> impl IntoElement {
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
        let grip = px(8.);
        let at = self.sidebar_width - grip / 2.;
        let dragging_sidebar = self.sidebar_drag.is_some();
        let pill = div()
            .w(px(2.))
            .h(px(40.))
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
            .w(grip)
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

/// The notice that an archived item has no Properties.
struct ArchivePropertiesToast;

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("workspace");
        self.cue_stages(window, cx);
        // Pictures of previews that are gone leave memory and the GPU's atlas here too: a preview's own frame does
        // it, but with the pane hidden, the picture a closed Quick Look showed (a photo is hundreds of MB decoded)
        // stayed until the next preview was drawn.
        crate::components::preview::picture::release_retired(window);
        for image in crate::art::take_evicted() {
            window.drop_image(image).ok();
        }
        let t = theme::tokens(cx).clone();
        // The window is chrome all over (over Mica, the material with a veil); the sheet lies on it.
        let fill = theme::window_fill(cx);
        // Pixels in a rem follow the text-size setting; rem-based sizes (the type scale, `space`) scale with it.
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        let root = col()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(fill)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            // Text starts at the reading direction's start edge (text alignment is inherited by everything below).
            .text_start()
            // Under everything: the light, in the color of the place shown.
            .child(self.light(window, cx));
        let root = Self::window_actions(root, cx);
        let root = Self::tab_actions(root, cx);
        let root = Self::moving_actions(root, cx);
        let root = Self::view_actions(root, cx);
        let root = Self::file_actions(root, cx);
        let root = Self::mark_actions(root, cx);
        root
            // The bar: the mark at the start edge (before the address in English, after it in Arabic), the
            // address, then what the window has to say at the end.
            // They are laid over the title bar's drag area, not in it: the kit's area is as wide as what is in it
            // asks, and a long path asked for more than the window, pushing the window's own buttons out of it.
            .child({
                let over = div().absolute().inset_0().flex().flex_row().items_center();
                Self::title_bar().child(if crate::i18n::is_rtl() {
                    over.child(Self::bar_end(cx))
                        .child(self.address.clone())
                        .child(self.mark(cx))
                } else {
                    over.child(self.mark(cx))
                        .child(self.address.clone())
                        .child(Self::bar_end(cx))
                })
            })
            // The window's content stands back while a dialog, the palette or Quick Look is over it.
            .child({
                let behind = window.has_active_dialog(cx);
                div().flex_1().min_h_0().child(self.body(&t, window, cx)).with_spring(
                    "workspace-depth",
                    gpui_kit::SpringAnimation::new(theme::motion::DEPTH_SPRING)
                        .to(if behind { theme::motion::RECEDE } else { 1. })
                        .with_epsilon(0.0005),
                    |body, scale: f32| body.paint_scale(scale),
                )
            })
            // Over everything: the copy queue, then any open menu above it.
            .child(self.queue.clone())
            .child(self.menus.clone())
            .when_some(self.mark_menu.as_ref(), |root, menu| root.child(menu.element()))
            // Above all of it: hop mode's badges, while the mode is on.
            .child(self.hop.clone())
    }
}

impl Workspace {
    /// The actions of the window itself: dialogs, the palette and new windows.
    fn window_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_action(cx.listener(|_, _: &actions::ShowShortcuts, window, cx| dialogs::shortcuts::open(window, cx)))
            .on_action(cx.listener(|_, action: &actions::ShowHistory, window, cx| {
                dialogs::history::open(window, cx, &action.query);
            }))
            .on_action(cx.listener(|_, _: &actions::OpenSettings, window, cx| Self::open_settings(window, cx)))
            // Ctrl+N: another window on the folder shown.
            .on_action(cx.listener(|_, _: &actions::NewWindow, _, cx| {
                Self::explorer(cx, |e, cx| e.open_in_new_window(None, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::CommandPalette, window, cx| palette::toggle(window, cx)))
            .on_action(cx.listener(|this, _: &actions::HopMode, window, cx| hop::toggle(&this.hop, window, cx)))
    }

    /// The mouse's side buttons, and the actions on tabs and panes.
    fn tab_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // The mouse's side buttons anywhere outside a pane (the panes answer for themselves).
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), |_, _, cx| {
                Self::side_button(None, true, cx);
            })
            .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), |_, _, cx| {
                Self::side_button(None, false, cx);
            })
            // Tabs and panes.
            .on_action(cx.listener(|_, _: &actions::NewTab, _, cx| Self::explorer(cx, |e, cx| e.new_tab(None, cx))))
            .on_action(cx.listener(|_, _: &actions::CloseTab, _, cx| Self::explorer(cx, |e, cx| e.close_tab(None, cx))))
            .on_action(
                cx.listener(|_, _: &actions::ReopenClosedTab, _, cx| Self::explorer(cx, Explorer::reopen_closed_tab)),
            )
            .on_action(cx.listener(|_, _: &actions::NextTab, _, cx| Self::explorer(cx, |e, cx| e.cycle_tab(1, cx))))
            .on_action(
                cx.listener(|_, _: &actions::PreviousTab, _, cx| Self::explorer(cx, |e, cx| e.cycle_tab(-1, cx))),
            )
            .on_action(cx.listener(|_, action: &actions::GoToTab, _, cx| {
                let index = action.index;
                Self::explorer(cx, |e, cx| e.select_tab(index + 1, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::DualPane, _, cx| Self::explorer(cx, Explorer::toggle_dual)))
            .on_action(cx.listener(|_, _: &actions::OtherPane, _, cx| Self::explorer(cx, Explorer::switch_pane)))
            .on_action(cx.listener(|_, _: &actions::SwapPanes, _, cx| Self::explorer(cx, Explorer::swap_panes)))
    }

    /// The actions that move around: back, forward, up, the address and the search box.
    fn moving_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // Moving around.
            .on_action(cx.listener(|_, _: &actions::Back, _, cx| Self::explorer(cx, |e, cx| e.go_back(cx).detach())))
            .on_action(
                cx.listener(|_, _: &actions::BackOrUp, _, cx| Self::explorer(cx, |e, cx| e.go_back_or_up(cx).detach())),
            )
            .on_action(
                cx.listener(|_, _: &actions::Forward, _, cx| Self::explorer(cx, |e, cx| e.go_forward(cx).detach())),
            )
            .on_action(cx.listener(|_, _: &actions::Up, _, cx| Self::explorer(cx, |e, cx| e.go_up(cx).detach())))
            .on_action(cx.listener(|this, _: &actions::Refresh, _, cx| this.address.update(cx, AddressBar::refresh)))
            .on_action(cx.listener(|this, _: &actions::FocusAddress, window, cx| {
                this.address.update(cx, |bar, cx| bar.focus(window, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::SearchHere, window, cx| {
                this.address.update(cx, |bar, cx| bar.focus_search(window, cx));
            }))
    }

    /// The actions that change the view: its kind, the grid's size, hidden items and the tools.
    fn view_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // The view.
            .on_action(cx.listener(|_, _: &actions::ListView, _, cx| Self::choose_view(ViewMode::List, cx)))
            .on_action(cx.listener(|_, _: &actions::GridView, _, cx| Self::choose_view(ViewMode::Grid, cx)))
            .on_action(cx.listener(|_, _: &actions::ColumnsView, _, cx| Self::choose_view(ViewMode::Columns, cx)))
            .on_action(cx.listener(|_, _: &actions::FlatView, _, cx| {
                Self::explorer(cx, |e, cx| e.toggle_flat_view(cx).detach());
            }))
            .on_action(
                cx.listener(|_, _: &actions::GridLarger, _, cx| Self::explorer(cx, |_, cx| Explorer::zoom_grid(1, cx))),
            )
            .on_action(cx.listener(|_, _: &actions::GridSmaller, _, cx| {
                Self::explorer(cx, |_, cx| Explorer::zoom_grid(-1, cx));
            }))
            .on_action(
                cx.listener(|_, _: &actions::GridReset, _, cx| Self::explorer(cx, |_, cx| Explorer::zoom_grid(0, cx))),
            )
            .on_action(cx.listener(|_, _: &actions::ToggleHidden, _, cx| {
                state::update(cx, |settings| settings.show_hidden = !settings.show_hidden);
            }))
            .on_action(cx.listener(|_, _: &actions::CompareFiles, window, cx| Self::compare_selected(window, cx)))
            .on_action(
                cx.listener(|_, _: &actions::ComparePanes, _, cx| Self::explorer(cx, Explorer::toggle_compare_panes)),
            )
            .on_action(cx.listener(|_, _: &actions::DiskUsage, _, cx| Self::toggle_disk_usage(cx)))
            .on_action(cx.listener(|_, _: &actions::ToggleTimeMachine, _, cx| Self::toggle_time_machine(cx)))
            .on_action(
                cx.listener(|_, _: &actions::FreezeOrder, _, cx| Self::explorer(cx, |e, cx| e.toggle_frozen(None, cx))),
            )
    }

    /// File operations, on the active tab's selection.
    fn file_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // File operations, on the active tab's selection.
            .on_action(cx.listener(|_, _: &actions::Copy, _, cx| {
                let paths = Self::selection(cx);
                Self::explorer(cx, |e, cx| e.copy_to_clipboard(paths, false, cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::Cut, _, cx| {
                let paths = Self::selection(cx);
                Self::explorer(cx, |e, cx| e.copy_to_clipboard(paths, true, cx).detach());
            }))
            .on_action(
                cx.listener(|_, _: &actions::Paste, _, cx| Self::explorer(cx, |e, cx| e.paste(None, cx).detach())),
            )
            .on_action(cx.listener(|this, _: &actions::ToggleBasket, window, cx| {
                this.command_bar.update(cx, |bar, cx| bar.toggle_basket(window, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::AddToBasket, _, cx| {
                let paths = Self::selection(cx);
                Self::explorer(cx, |e, cx| e.add_to_basket(paths, cx));
            }))
            .on_action(cx.listener(|_, _: &actions::CopyPath, window, cx| Self::copy_paths(window, cx)))
            .on_action(cx.listener(|_, _: &actions::Delete, _, cx| Self::delete_selection(false, cx)))
            .on_action(cx.listener(|_, _: &actions::DeletePermanently, _, cx| Self::delete_selection(true, cx)))
            .on_action(
                cx.listener(|_, _: &actions::Rename, _, cx| Self::explorer(cx, |e, cx| e.begin_rename(None, cx))),
            )
            .on_action(cx.listener(|_, _: &actions::BatchRename, window, cx| {
                // Several items: the batch rename dialog; one: its rename box (begin_rename asks for the dialog itself
                // when several are selected and archives or the Recycle Bin say no).
                let paths = Self::selection(cx);
                if paths.len() > 1 {
                    dialogs::batch_rename::open(window, cx, &paths);
                } else {
                    Self::explorer(cx, |e, cx| e.begin_rename(None, cx));
                }
            }))
            .on_action(cx.listener(|_, _: &actions::Undo, _, cx| Self::explorer(cx, |e, cx| e.undo(None, cx).detach())))
            .on_action(cx.listener(|_, _: &actions::NewFolder, _, cx| {
                Self::explorer(cx, |e, cx| e.new_item(true, cx).detach());
            }))
            .on_action(cx.listener(|_, _: &actions::Properties, window, cx| {
                Self::properties_of_selection(window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::QuickLook, window, cx| preview::quick_look::toggle(window, cx)))
    }

    /// Marks: the keys act on the selection of the pane the keyboard is in.
    fn mark_actions(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root
            // Marks: the keys act on the selection of the pane the keyboard is in.
            .on_action(cx.listener(|_, label: &actions::LabelSelection, window, cx| {
                crate::marking::label_selection(label.index, window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::ClearLabel, window, cx| crate::marking::clear_label(window, cx)))
            .on_action(cx.listener(|_, _: &actions::EditTags, window, cx| crate::marking::edit_tags(window, cx)))
            .on_action(cx.listener(|_, _: &actions::EditComment, window, cx| crate::marking::edit_comment(window, cx)))
            .on_action(cx.listener(|_, _: &actions::TogglePreview, _, cx| preview::toggle_pane(cx)))
    }

    /// Properties of the first selected item, or of the folder shown.
    fn properties_of_selection(window: &mut Window, cx: &mut App) {
        // Properties are File Explorer's, for files on disk: an archived item's details are in the preview
        // pane, and the Recycle Bin says what its items can do.
        let (archived, in_bin) = {
            let explorer = explorer::explorer(cx).read(cx);
            (
                explorer.archive_of(None).is_some(),
                explorer.active_tab().is_some_and(Tab::is_recycle_bin),
            )
        };
        if archived {
            window.push_notification(
                Notification::info(t!(
                    "For something inside an archive, the preview pane (Alt+P) shows its details."
                ))
                .title(t!("Properties are for files on disk"))
                .id::<ArchivePropertiesToast>(),
                cx,
            );
        } else if in_bin {
            Self::explorer(cx, |_, cx| Explorer::recycled_notice(cx));
        } else {
            let path = Self::selection(cx)
                .into_iter()
                .next()
                .unwrap_or_else(|| explorer::explorer(cx).read(cx).current_path().to_string());
            Self::show_properties(path, cx);
        }
    }
}

/// What a dragged preview pane's width is saved as: the handle never leaves it narrower than the pane's least
/// (`Math.max(256, width)`).
pub(super) fn dragged_preview_width(width: f32) -> f64 {
    f64::from(width.max(preview::MIN_WIDTH))
}
