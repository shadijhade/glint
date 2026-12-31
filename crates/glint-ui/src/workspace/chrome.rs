//! The window's own parts: the bar, the rail, the sheet and its panes, and how the window draws.

mod behind;
mod docked;
mod escape;
mod gallery;
mod handlers;
mod layout;
mod one_row;
mod paste;
mod sheet;
mod slim;
mod staging;
mod titled;

pub(super) use behind::Light;
pub(super) use docked::{Docked, Wide};
pub(super) use gallery::Open as Gallery;
pub(super) use one_row::OneRow;
pub(super) use slim::SlimRail;

use super::{ADDRESS_FIRST, BAR_START_LEAST, MARK_MENU_GAP, MARK_MENU_UNPLACED, MARK_SIZE, TITLE_BAR_ENDS, Workspace};
use crate::components::address_bar::AddressBar;
use crate::components::hop;
use crate::components::keyed::keys_of;
use crate::components::menus::{Entry, MenuHost, Node};
use crate::components::palette;
use crate::components::preview;
use crate::components::style::turn_over;
use crate::components::tab_strip::menu as tab_menu;
use crate::components::theme_gallery::{Presses, Trial};
use crate::explorer;
use crate::explorer::{Explorer, Tab};
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::theme::{Ground, Region, region};
use crate::{actions, dialogs, state, t, theme};
use glint_model::store::ViewMode;
use glint_model::style::{SidebarAt, StickOn};
use std::sync::Arc;

impl Workspace {
    /// The bar: the kit's title bar (the window's buttons, the snap layouts, the drag area), taller for the address
    /// field or the tabs and with no fill or rule of its own: it is chrome, like the rail.
    fn title_bar(&self, cx: &App) -> TitleBar {
        let own = theme::stands_apart(Region::Title, cx);
        let ground = Region::Title.within(|| theme::tokens(cx).ground);
        TitleBar::new()
            .h(self.title_high(cx))
            .bg(if own {
                ground
            } else {
                Ground::plain(transparent_black())
            })
            .border_b_0()
            .text_color(theme::tokens(cx).foreground)
            .dots(theme::button_dots(cx))
            .signs(crate::art::window_signs(cx))
    }

    pub(super) fn mark_nodes() -> Vec<Node> {
        vec![
            MarkItem::Settings.row(),
            MarkItem::Themes.row(),
            MarkItem::Plugins.row(),
            MarkItem::Studio.row(),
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
                cx.notify();
                let Some(item) = chose else {
                    return;
                };
                // The menu had it. What opens now gives it back to whatever has it.
                this.take_keyboard(window, cx);
                match item {
                    MarkItem::Settings => Self::open_settings(window, cx),
                    MarkItem::Themes => this.toggle_gallery(window, cx),
                    MarkItem::Plugins => window.dispatch_action(Box::new(actions::OpenPlugins), cx),
                    MarkItem::Studio => this.toggle_studio(window, cx),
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
            .child(match Self::emblem(cx) {
                Some(emblem) => emblem,
                None => img(MARK.with(Clone::clone))
                    .size(MARK_SIZE)
                    .flex_none()
                    .into_any_element(),
            })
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
            .child(parts::probe(Part::Mark))
            .child(button)
    }

    /// What the theme has in the place of Glint's mark, in a square as large.
    fn emblem(cx: &App) -> Option<AnyElement> {
        let color = theme::tokens(cx).primary;
        let (drawn, _) = crate::art::motif(theme::emblem(cx)?, MARK_SIZE, crate::art::Pose::UPRIGHT, color, cx)?;
        let place = row_start().flex_none().h(MARK_SIZE).min_w(MARK_SIZE).justify_center();
        Some(place.child(drawn).into_any_element())
    }

    /// The start of the bar, over the rail: Glint's mark, and beside it nothing at all. That empty room is the title
    /// bar's drag area at any size of the window (#24): the address field takes all the room it is given, and it and
    /// everything else in the bar take the pointer. A window that answers a dialog has the program that asks there,
    /// and its dialog's title, which take no pointer either.
    fn bar_start(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let at_start = state::settings(cx).style.sidebar == SidebarAt::Start;
        let width = self.bar_start_wide(window, cx);
        let start = row_start().id("bar-start").test_support().flex_none();
        // Tabs begin beside the mark.
        let start = if self.has_tabs_in_title(cx) {
            start
        } else {
            start.w(px(width))
        };
        if let Some(dialog) = &self.dialog {
            // Its icon where the mark's picture is, inside the mark's button.
            return start.ps(1.5).pe(3.).child(dialog.asking.clone());
        }
        // One column with the icons of a sidebar that is a strip under it.
        let middle = TITLE_BAR_ENDS.0 + f32::from(space(2.).to_pixels(theme::rem_size(cx)) + MARK_SIZE / 2.);
        let strip = self.slim_now().filter(|_| at_start && !crate::i18n::is_rtl());
        let aside = strip.map(|strip| strip.middle - px(middle));
        start.child(div().when_some(aside, Styled::ml).child(self.mark(cx)))
    }

    /// The end of the bar, before the window's own buttons: Update while a newer Glint is ready, and the switch between
    /// the light and the dark. Empty most of the time.
    fn bar_end(&self, cx: &mut Context<Self>) -> impl IntoElement {
        row_start()
            .id("bar-end")
            // Pressing these never drags the window.
            .occlude()
            .relative()
            .flex_none()
            .gap(space(0.5))
            .px(space(1.))
            // 'Update' while a newer Glint is ready (a spinner while it downloads).
            .children(crate::updater::update_button(cx))
            // Last, so that it stays where it is while Update comes and goes.
            .children(self.mode_switch(cx))
            .child(self.end_probe(cx))
    }

    /// The switch between the light and the dark, for whoever has it in the bar. A theme that is only tried on stays so:
    /// it is turned as its own bar does that, where it has another side.
    fn mode_switch(&self, cx: &mut Context<Self>) -> Option<Button> {
        if self.dialog.is_some() || !state::settings(cx).title_bar.mode_switch {
            return None;
        }
        let (sign, name) = if theme::is_dark(cx) {
            (IconName::Sun, t!("Switch to light theme"))
        } else {
            (IconName::Moon, t!("Switch to dark theme"))
        };
        let has_other = self.trial().is_none_or(|trial| trial.read(cx).turns_over());
        let switch = Button::new("mode-switch")
            .ghost()
            .small()
            .icon(sign)
            .accessibility_label(name.clone())
            .tooltip(name)
            .disabled(!has_other);
        Some(
            switch.on_click(cx.listener(|this, _, _, cx| match this.trial().cloned() {
                Some(trial) => trial.update(cx, Trial::turn_over),
                None => turn_over(cx),
            })),
        )
    }

    /// The bar: the mark and the room that moves the window at the start edge (before the address in English, after it in
    /// Arabic), the address or the tabs, then what the window has to say at the end.
    ///
    /// They are laid over the title bar's drag area, not in it: the kit's area is as wide as what is in it asks, and a long
    /// path asked for more than the window, pushing the window's own buttons out of it. Its start is over the rail, and on
    /// the rail's color where that has one and the bar has none; at the window's right so are the window's own buttons.
    fn bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = theme::stands_apart(Region::Title, cx);
        let over_rail = Self::rail_stands_apart(cx) && !own && !self.has_tabs_in_title(cx);
        let part = |on_rail: bool| if on_rail { Region::Rail } else { Region::Title };
        let at_start = state::settings(cx).style.sidebar == SidebarAt::Start;
        let start = region::on(part(over_rail && at_start), || self.bar_start(window, cx));
        let middle = region::on(Region::Title, || {
            if self.has_tabs_in_title(cx) {
                self.tabs_in_title(cx).into_any_element()
            } else {
                match self.bar_beside(cx) {
                    Some(bar) => {
                        let row = row_start().flex_1().min_w_0().h_full();
                        row.child(self.address.clone()).child(bar).into_any_element()
                    }
                    None => self.address.clone().into_any_element(),
                }
            }
        });
        let end = region::on(Region::Title, || self.bar_end(cx));
        region::on(part(over_rail && Self::rail_is_right(cx)), || {
            let over = div()
                .absolute()
                .inset_0()
                .flex()
                .flex_row()
                .items_center()
                .child(parts::probe(Part::Title));
            self.title_bar(cx).child(if crate::i18n::is_rtl() {
                over.child(end).child(middle).child(start)
            } else {
                over.child(start).child(middle).child(end)
            })
        })
    }
}

impl Workspace {
    /// Tells the theme what kind of place the pane with the keyboard shows, for one that is another in some: the
    /// window in front does, and the others are as that one is.
    fn follow_place(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() {
            return;
        }
        let explorer = explorer::explorer(cx).read(cx);
        let kind = explorer
            .active_tab()
            .and_then(|tab| self.known_place.kind(tab, explorer.known_folders()));
        if theme::place(cx) != kind {
            // Once this frame is drawn: the theme is not to change under it.
            cx.defer(move |cx| theme::set_place(cx, kind));
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("workspace");
        parts::begin(window);
        self.cue_stages(window, cx);
        self.follow_active_pane(cx);
        self.follow_place(window, cx);
        self.follow_slim(window, cx);
        // Its room changes with the window's width and with what else is in it.
        self.sync_preview(window, cx);
        // Pictures of previews that are gone leave memory and the GPU's atlas here too: a preview's own frame does
        // it, but with the pane hidden, the picture a closed Quick Look showed (a photo is hundreds of MB decoded)
        // stayed until the next preview was drawn.
        preview::picture::release_retired(window);
        release_images(window, crate::art::take_evicted());
        // What a closed gallery drew goes two frames after it, and a window that rests draws none by itself.
        if crate::art::lets_go() {
            window.request_animation_frame();
        }
        // Pixels in a rem follow the text-size setting; rem-based sizes (the type scale, `space`) scale with it.
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        if let Some(gallery) = self.gallery_over(cx) {
            // Nor is the copy queue's panel there, which they stand above.
            cx.defer(|cx| theme::set_notices_above(cx, px(0.)));
            return gallery;
        }
        let t = theme::tokens(cx).clone();
        let in_dialog = self.dialog.is_some();
        let fills = self.has_tabs_in_title(cx);
        self.address.update(cx, |address, cx| address.fill(fills, cx));
        self.place_bar(window, cx);
        let root = col()
            .id("workspace")
            // The keys of a dialog's window are bound in its own context.
            .key_context(if in_dialog { "Workspace FileDialog" } else { "Workspace" })
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .ground(theme::window_ground(cx), Corners::default())
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            // Text starts at the reading direction's start edge (text alignment is inherited by everything below).
            .text_start()
            .children(self.presses.as_ref().map(Presses::in_window))
            // The window is chrome all over (over Mica, the material with a veil); the sheet lies on it. Under everything:
            // the wallpaper, or the light, a scene and a pattern.
            .child(self.behind(window, cx));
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
        let root = Self::paste_fallback(root, cx);
        let root = self.trial_keys(root, cx);
        root.child(self.bar(window, cx))
            // Under tabs in the bar, the address and what else is over all of the window.
            .children(self.rows_under_title(cx))
            .child({
                let body = self.body(window, cx).into_any_element();
                div().flex_1().min_h_0().child(self.with_docked(body, window, cx))
            })
            // The room of the bar that a theme is tried on with.
            .child(div().flex_none().h(self.trial_high(cx)))
            // Over everything: the copy queue (in a dialog's window, over the files, clear of the strip and of the bar
            // that a theme is tried on with), then any open menu above it.
            .when(!in_dialog, |root| {
                let over = div().absolute().inset_0().bottom(self.trial_high(cx));
                root.child(over.child(self.queue.clone()))
            })
            .child(self.menus.clone())
            .when_some(self.mark_menu.as_ref(), |root, menu| root.child(menu.element()))
            // Above all of it: hop mode's badges, while the mode is on.
            .child(self.hop.clone())
            // What has just closed, on its way out.
            .child(afterimages())
            // What is stuck over everything, and last, what the window is seen through.
            .children(
                crate::art::stickers(theme::stickers(cx), StickOn::Top, Corners::default(), cx)
                    .map(|stuck| self.beside_docked(stuck, window).bottom(self.trial_high(cx))),
            )
            .children(
                crate::art::emitters(theme::emitters(cx), StickOn::Top, cx)
                    .map(|specks| self.beside_docked(specks, window).bottom(self.trial_high(cx))),
            )
            .children(crate::art::film(theme::film(cx), Corners::default(), cx))
            // What is done to the picture of the whole window, and what has its glass lit from where the pointer is.
            .children(crate::art::post_effects(cx))
            .children(theme::glass::follows_pointer(cx))
            .children(self.docked_overlay(window, cx))
            .children(self.trial_bar(cx))
            .into_any_element()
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

/// What the menu under Glint's mark offers. A row carries its item, which comes back when the row is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MarkItem {
    Settings,
    Themes,
    Plugins,
    Studio,
    Palette,
    Shortcuts,
    NewWindow,
}

impl MarkItem {
    /// The item's row, with the keys of the action it does.
    fn row(self) -> Node {
        let (label, icon, action): (SharedString, IconName, &dyn Action) = match self {
            Self::Settings => (t!("Settings"), IconName::Settings, &actions::OpenSettings),
            Self::Themes => (t!("Themes"), IconName::Palette, &actions::OpenThemes),
            Self::Plugins => (t!("Plugins"), IconName::Blocks, &actions::OpenPlugins),
            Self::Studio => (t!("Theme Studio"), IconName::Paintbrush, &actions::OpenStudio),
            Self::Palette => (t!("Command palette"), IconName::Command, &actions::CommandPalette),
            Self::Shortcuts => (t!("Keyboard shortcuts"), IconName::Keyboard, &actions::ShowShortcuts),
            Self::NewWindow => (t!("New window"), IconName::AppWindow, &actions::NewWindow),
        };
        let mut entry = Entry::pick(label, icon, self);
        entry.hint = keys_of(action);
        Node::Item(entry)
    }
}

/// What a dragged preview pane's width is saved as, never narrower than [`preview::MIN_WIDTH`].
pub(super) fn dragged_preview_width(width: f32) -> f64 {
    f64::from(width.max(preview::MIN_WIDTH))
}
