//! The Theme Studio at the window's end, and what it lays over the rest of the window.

use crate::components::settings;
use crate::components::studio::{Studio, StudioEvent};
use crate::kit::prelude::*;
use crate::theme;
use crate::workspace::Workspace;
use std::path::PathBuf;

/// What the panel leaves as, and what has its room is `uncovered` by it.
const STUDIO_OUT: &str = "studio-out";
/// How far off its place it starts when it comes.
const COMES_FROM: f32 = 24.;
/// What a window too narrow for the panel and the files shows of the files beside it.
const LEFT_OF_FILES: Pixels = px(48.);

/// The Studio while it is open.
pub(in crate::workspace) struct Open {
    panel: Entity<Studio>,
    _heard: Subscription,
}

/// What Settings' own section for making themes is called, which a secondary window has the main one open.
const SECTION: &str = "themes";

impl Workspace {
    /// Opens the Studio, and closes a dialog that is over the window (Settings, which has a button for it). When it is open
    /// it closes, unless a dialog was over it.
    pub(super) fn toggle_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under_a_dialog = window.has_active_dialog(cx);
        if under_a_dialog {
            window.close_all_dialogs(cx);
        }
        if self.studio.is_some() && !under_a_dialog {
            self.close_studio(window, cx);
        } else {
            self.open_studio(window, cx);
        }
    }

    /// The Studio, opened if it isn't. None in a window that has none: one that answers a dialog, and a secondary one, whose
    /// main window is asked for its Settings instead.
    pub(super) fn open_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<Studio>> {
        if self.dialog.is_some() || settings::handed_to_main(window, cx, Some(SECTION)) {
            return None;
        }
        if let Some(open) = &self.studio {
            let panel = open.panel.clone();
            panel.focus_handle(cx).focus(window, cx);
            return Some(panel);
        }
        let panel = cx.new(|cx| Studio::new(window, cx));
        let heard = cx.subscribe_in(&panel, window, |this, _, event: &StudioEvent, window, cx| match event {
            StudioEvent::Closed => {
                this.close_studio(window, cx);
            }
        });
        // What it lays over the window is the window's to draw.
        let drawn = cx.observe(&panel, |_, _, cx| cx.notify());
        drawn.detach();
        self.studio = Some(Open {
            panel: panel.clone(),
            _heard: heard,
        });
        cx.notify();
        Some(panel)
    }

    /// Opens the Studio with the colors of the picture at `path`.
    pub(in crate::workspace) fn theme_from_picture(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.open_studio(window, cx) {
            panel.update(cx, |panel, cx| panel.from_picture(path, window, cx));
        }
    }

    /// Closes the Studio and gives the keyboard back to the files; whether it was open.
    pub(super) fn close_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_open = self.studio.take().is_some();
        if was_open {
            self.focus_files(window, cx);
            cx.notify();
        }
        was_open
    }

    /// How much of the window the Studio has at its end.
    pub(super) fn studio_width(&self, window: &Window) -> Pixels {
        if self.studio.is_none() {
            return px(0.);
        }
        let own = Studio::width().to_pixels(window.rem_size());
        own.min(window.viewport_size().width - LEFT_OF_FILES)
    }

    /// `body`, which is all that is under the title bar, with the Studio beside it, or over its end in a window that is too
    /// narrow for both.
    pub(super) fn with_studio(&self, body: AnyElement, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rtl = crate::i18n::is_rtl();
        let row = div().relative().size_full().flex().flex_row();
        let Some(open) = &self.studio else {
            // In the place it has beside the panel, so that what is drawn in it stays what it is.
            let body = div().flex_1().min_w_0().h_full().child(body);
            return uncovered(STUDIO_OUT, row.child(body)).into_any_element();
        };
        let t = theme::tokens(cx);
        let (width, over) = (self.studio_width(window), Studio::lies_over(window));
        let away = if rtl { -COMES_FROM } else { COMES_FROM };
        let panel = div()
            .id("studio-place")
            .test_support()
            .size_full()
            .border_color(t.stroke)
            .border_t_1()
            .map(|panel| if rtl { panel.border_r_1() } else { panel.border_l_1() })
            .when(over, |panel| panel.shadow(theme::elevation::floating(cx)))
            .child(open.panel.clone());
        let panel = arrives("studio-in", panel, Arrival::from(away, 0.).over(theme::motion::BASE));
        let panel = leaves(STUDIO_OUT, panel).shuts(rtl);
        let place = div().flex_none().h_full().w(width);
        let place = match (over, rtl) {
            (false, _) => place,
            (true, false) => place.absolute().top_0().right_0(),
            (true, true) => place.absolute().top_0().left_0(),
        };
        let place = place.child(panel);
        let body = div().flex_1().min_w_0().h_full().child(body);
        // The end of the window is its left in Arabic.
        if rtl && !over {
            row.child(place).child(body).into_any_element()
        } else {
            row.child(body).child(place).into_any_element()
        }
    }

    /// `layer` over all of the window but the Studio's panel.
    pub(super) fn beside_studio(&self, layer: AnyElement, window: &Window) -> Div {
        let beside = div().absolute().top_0().bottom_0().child(layer);
        let width = self.studio_width(window);
        if crate::i18n::is_rtl() {
            beside.right_0().left(width)
        } else {
            beside.left_0().right(width)
        }
    }

    /// What the Studio lays over the window: the outline of the part that is pointed at, or the handles of the stickers.
    pub(super) fn studio_overlay(&self, window: &Window, cx: &App) -> Option<Div> {
        let overlay = self.studio.as_ref()?.panel.read(cx).overlay()?;
        // The title bar over the panel keeps the window's own buttons.
        Some(self.beside_studio(overlay, window))
    }
}
