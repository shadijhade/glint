//! The window's own parts: the bar, the rail, the sheet and its panes, and how the window draws.

mod escape;
mod handlers;
mod layout;
mod staging;

use super::{
    ADDRESS_FIRST, BAR_START_LEAST, LIGHT_TURNS_IN, Light, MARK_MENU_GAP, MARK_MENU_UNPLACED, MARK_SIZE,
    TITLE_BAR_ENDS, TITLE_BAR_HEIGHT, Workspace,
};
use crate::components::address_bar::AddressBar;
use crate::components::command_bar::keys_of;
use crate::components::hop;
use crate::components::menus::{self, Entry, MenuHost, Node};
use crate::components::palette;
use crate::components::preview;
use crate::components::tab_strip::menu as tab_menu;
use crate::components::wallpaper;
use crate::explorer;
use crate::explorer::{Explorer, KnownFolder, Tab};
use crate::kit::prelude::*;
use crate::{actions, dialogs, state, t, theme};
use glint_model::location::Location;
use glint_model::paths::{KnownId, into_text};
use glint_model::store::ViewMode;
use std::sync::Arc;
use std::time::Instant;

impl Workspace {
    /// The bar: the kit's title bar (the window's buttons, the snap layouts, the drag area), taller for the address
    /// field and with no fill or rule of its own: it is chrome, like the rail.
    fn title_bar() -> TitleBar {
        TitleBar::new().h(TITLE_BAR_HEIGHT).bg(transparent_black()).border_b_0()
    }

    /// The color of the place the active pane shows: a special place's own, the nearest known folder's it is in
    /// (Documents, and everything under it), else the accent.
    pub(super) fn place_tone(&mut self, cx: &App) -> Hsla {
        use glint_model::location::Place;
        let explorer = explorer::explorer(cx).read(cx);
        let accent = theme::tokens(cx).primary;
        let Some(tab) = explorer.active_tab() else {
            return accent;
        };
        let place = match &tab.location {
            Location::Place(Place::ThisPc) => return accent,
            Location::Place(Place::RecycleBin) => theme::Place::RecycleBin,
            Location::Place(Place::Recent) => theme::Place::Recent,
            Location::Place(Place::Gallery) => theme::Place::Gallery,
            Location::Disk(_) | Location::Archive { .. } => {
                match self.known_place.of(&tab.location, explorer.known_folders()) {
                    Some(id) => theme::Place::Known(id),
                    None => return accent,
                }
            }
        };
        theme::place_tone(place, cx)
    }

    /// The light behind the window: a wash of the place's color from the top, fullest over the rail, under
    /// everything (the sheet is a veil over it, so nothing cuts it off). When the place changes the light turns to
    /// its color; while another window is in front it dims.
    fn light(&mut self, window: &Window, cx: &App) -> impl IntoElement {
        use gpui_kit::{Animation, AnimationExt as _};
        crate::art::set_scale(window.scale_factor());
        let (dark, rtl) = (theme::tokens(cx).dark, crate::i18n::is_rtl());
        let hue = self.place_tone(cx).h;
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
        let active = window.is_window_active() || menus::has_windows_menu(cx);
        if matches!(self.light.was_active, Some(prev) if prev != active) {
            self.light.active_turn += 1;
        }
        self.light.was_active = Some(active);

        let picture = |hue: f32| {
            img(crate::art::aurora(hue, dark, rtl))
                .size_full()
                .object_fit(ObjectFit::Fill)
        };
        let layer = || div().absolute().inset_0();
        let turn = self.light.turn;
        let lights = match self.light.from.filter(|_| !cx.reduce_motion()) {
            // Turning: the old light goes as the new one comes.
            Some(from) => layer()
                .child(layer().child(picture(from)).with_animation(
                    ("light-going", turn),
                    Animation::new(LIGHT_TURNS_IN).with_easing(ease_in_out),
                    |old, delta| old.opacity(1. - delta),
                ))
                .child(layer().child(picture(hue)).with_animation(
                    ("light-coming", turn),
                    Animation::new(LIGHT_TURNS_IN).with_easing(ease_in_out),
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
                    Animation::new(theme::motion::BASE).with_easing(ease_in_out),
                    move |el, delta| el.opacity(from + (target - from) * delta),
                )
                .into_any_element()
        } else {
            lights.opacity(target).into_any_element()
        }
    }

    pub(super) fn mark_nodes() -> Vec<Node> {
        vec![
            MarkItem::Settings.row(),
            MarkItem::Palette.row(),
            MarkItem::Shortcuts.row(),
            Node::Separator,
            MarkItem::NewWindow.row(),
        ]
    }

    /// Opens or closes the app's own menu under Glint's logo mark using
    /// [`MenuView`](crate::components::menus::MenuView).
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
            point(if rtl { b.right() } else { b.left() }, b.bottom() + MARK_MENU_GAP)
        } else {
            MARK_MENU_UNPLACED
        };
        self.mark_menu = tab_menu::Popup::show(
            Self::mark_nodes(),
            t!("Glint: settings and more"),
            at,
            window,
            cx,
            |this, chose: Option<MarkItem>, window, cx| {
                this.mark_menu = None;
                this.mark_dismissed = Some(Instant::now());
                cx.notify();
                let Some(item) = chose else {
                    return;
                };
                match item {
                    MarkItem::Settings => Self::open_settings(window, cx),
                    MarkItem::Palette => palette::toggle(window, cx),
                    MarkItem::Shortcuts => dialogs::shortcuts::open(window, cx),
                    MarkItem::NewWindow => Self::explorer(cx, |e, cx| e.open_in_new_window(None, cx)),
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
            // The picture is built once and shared by every redraw of the bar.
            static MARK: Arc<Image> = {
                // The drawing is 1024 units square; asked for at 40 px it is sharp at 20 px on any screen.
                let svg = include_str!("../../../glint/installer/logo.svg")
                    .replacen("width=\"1024\" height=\"1024\"", "width=\"40\" height=\"40\"", 1);
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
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
            .child(img(MARK.with(Clone::clone)).size(MARK_SIZE).flex_none())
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

    /// The start of the bar, over the rail: Glint's mark, and beside it nothing at all. That empty room is the title
    /// bar's drag area at any size of the window (#24): the address field takes all the room it is given, and it and
    /// everything else in the bar take the pointer. A window that answers a dialog has the program that asks there,
    /// and its dialog's title, which take no pointer either.
    fn bar_start(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = bar_start_width(
            f32::from(window.viewport_size().width),
            f32::from(self.sidebar_width),
            f32::from(theme::rem_size(cx)),
            crate::i18n::is_rtl(),
            title_bar_ends(window),
        );
        let start = row_start().id("bar-start").test_support().flex_none().w(px(width));
        match &self.dialog {
            // Its icon where the mark's picture is, inside the mark's button.
            Some(dialog) => start.ps(1.5).pe(3.).child(dialog.asking.clone()),
            None => start.child(self.mark(cx)),
        }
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
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("workspace");
        self.cue_stages(window, cx);
        // Pictures of previews that are gone leave memory and the GPU's atlas here too: a preview's own frame does
        // it, but with the pane hidden, the picture a closed Quick Look showed (a photo is hundreds of MB decoded)
        // stayed until the next preview was drawn.
        preview::picture::release_retired(window);
        release_images(window, crate::art::take_evicted());
        let t = theme::tokens(cx).clone();
        // The window is chrome all over (over Mica, the material with a veil); the sheet lies on it.
        let fill = theme::window_fill(cx);
        // Pixels in a rem follow the text-size setting; rem-based sizes (the type scale, `space`) scale with it.
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        let in_dialog = self.dialog.is_some();
        let root = col()
            .id("workspace")
            // The keys of a dialog's window are bound in its own context.
            .key_context(if in_dialog { "Workspace FileDialog" } else { "Workspace" })
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(fill)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            // Text starts at the reading direction's start edge (text alignment is inherited by everything below).
            .text_start()
            // Under everything: the wallpaper, when one shows, and else the light, in the color of the place shown. A
            // picture is the window's light: the place's color over it would only muddy it.
            .child({
                let light = self.light(window, cx).into_any_element();
                wallpaper::backdrop(window, cx).unwrap_or(light)
            });
        let root = Self::window_actions(root, cx);
        let root = Self::tab_actions(root, cx);
        let root = Self::moving_actions(root, cx);
        let root = Self::view_actions(root, cx);
        let root = Self::file_actions(root, cx);
        let root = Self::mark_actions(root, cx);
        // What answers no program's dialog: the tools that open over the files, the basket, editing the sidebar.
        let root = if in_dialog {
            Self::dialog_actions(root, cx)
        } else {
            Self::tool_actions(root, cx)
        };
        let root = Self::escape_fallback(root, cx);
        root
            // The bar: the mark and the room that moves the window at the start edge (before the address in English,
            // after it in Arabic), the address, then what the window has to say at the end.
            // They are laid over the title bar's drag area, not in it: the kit's area is as wide as what is in it
            // asks, and a long path asked for more than the window, pushing the window's own buttons out of it.
            .child({
                let over = div().absolute().inset_0().flex().flex_row().items_center();
                Self::title_bar().child(if crate::i18n::is_rtl() {
                    over.child(Self::bar_end(cx))
                        .child(self.address.clone())
                        .child(self.bar_start(window, cx))
                } else {
                    over.child(self.bar_start(window, cx))
                        .child(self.address.clone())
                        .child(Self::bar_end(cx))
                })
            })
            // The window's content stands back while a dialog, the palette or Quick Look is over it.
            .child({
                let behind = window.has_active_dialog(cx);
                div().flex_1().min_h_0().child(self.body(&t, window, cx)).with_spring(
                    "workspace-depth",
                    SpringAnimation::new(theme::motion::DEPTH_SPRING)
                        .to(if behind { theme::motion::RECEDE } else { 1. })
                        .with_epsilon(0.0005),
                    |body, scale: f32| body.paint_scale(scale),
                )
            })
            // Over everything: the copy queue (in a dialog's window, over the files, clear of the strip), then any open
            // menu above it.
            .when(!in_dialog, |root| root.child(self.queue.clone()))
            .child(self.menus.clone())
            .when_some(self.mark_menu.as_ref(), |root, menu| root.child(menu.element()))
            // Above all of it: hop mode's badges, while the mode is on.
            .child(self.hop.clone())
            // And last, what has just closed, on its way out.
            .child(afterimages())
    }
}

/// How wide the bar's start is in a window `window` wide with a rail of `rail`: as far as the rail's edge, so the
/// address begins where the sheet does. A narrow window's address needs that room more, and the start gives way to it,
/// down to [`BAR_START_LEAST`]. `ends` are what the kit's title bar keeps at its two ends ([`title_bar_ends`]).
pub(super) fn bar_start_width(window: f32, rail: f32, rem: f32, rtl: bool, ends: (f32, f32)) -> f32 {
    let (left, right) = ends;
    // The rail is at the window's right in Arabic, where the window's buttons are too.
    let to_the_rail = rail - if rtl { right } else { left };
    let spare = window - left - right - ADDRESS_FIRST * rem;
    to_the_rail.min(spare).max(BAR_START_LEAST)
}

/// [`TITLE_BAR_ENDS`] in `window`: a window that can't be minimized has no button for it.
fn title_bar_ends(window: &Window) -> (f32, f32) {
    let (start, buttons) = TITLE_BAR_ENDS;
    if window.is_minimizable() {
        (start, buttons)
    } else {
        (start, buttons * 2. / 3.)
    }
}

/// The deepest known folder a folder is, or is in, kept until the folder or the list of known folders changes. The
/// light asks on every frame, and each answer compares the folder with every known folder's path.
#[derive(Default)]
pub(super) struct KnownPlace {
    /// The folder and the list the answer is for. Holding the list keeps its allocation from being reused by a
    /// newer list, which would then look like this one.
    asked: Option<(Location, Arc<[KnownFolder]>)>,
    answer: Option<KnownId>,
}

impl KnownPlace {
    /// The deepest of `known` that `folder` is, or is in.
    pub(super) fn of(&mut self, folder: &Location, known: &Arc<[KnownFolder]>) -> Option<KnownId> {
        let fresh = self
            .asked
            .as_ref()
            .is_some_and(|(asked, list)| asked == folder && Arc::ptr_eq(list, known));
        if !fresh {
            self.answer = deepest_known(folder, known);
            self.asked = Some((folder.clone(), Arc::clone(known)));
        }
        self.answer
    }
}

/// The deepest of `known` that `folder` is, or is in.
fn deepest_known(folder: &Location, known: &[KnownFolder]) -> Option<KnownId> {
    // The known folders are compared with the folder's text, in any case.
    let lower = folder.text().to_lowercase();
    known
        .iter()
        .filter(|known| {
            let base = into_text(&known.path).to_lowercase();
            let base = base.trim_end_matches('\\');
            lower == base || lower.strip_prefix(base).is_some_and(|rest| rest.starts_with('\\'))
        })
        .max_by_key(|known| known.path.as_os_str().len())
        .map(|known| known.id)
}

/// What the menu under Glint's mark offers. A row carries its item, which comes back when the row is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MarkItem {
    Settings,
    Palette,
    Shortcuts,
    NewWindow,
}

impl MarkItem {
    /// The item's row, with the keys of the action it does.
    fn row(self) -> Node {
        let (label, icon, action): (SharedString, IconName, &dyn Action) = match self {
            Self::Settings => (t!("Settings"), IconName::Settings, &actions::OpenSettings),
            Self::Palette => (t!("Command palette"), IconName::Command, &actions::CommandPalette),
            Self::Shortcuts => (t!("Keyboard shortcuts"), IconName::Keyboard, &actions::ShowShortcuts),
            Self::NewWindow => (t!("New window"), IconName::AppWindow, &actions::NewWindow),
        };
        let mut entry = Entry::pick(label, icon, self);
        entry.hint = keys_of(action).map(SharedString::from);
        Node::Item(entry)
    }
}

/// What a dragged preview pane's width is saved as, never narrower than [`preview::MIN_WIDTH`].
pub(super) fn dragged_preview_width(width: f32) -> f64 {
    f64::from(width.max(preview::MIN_WIDTH))
}
