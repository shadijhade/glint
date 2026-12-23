//! What stands at the window's end, beside all that is under the title bar: the page of a plugin that belongs there, or the
//! Theme Studio. What it lays over the rest of the window is here too.

use crate::components::menus::tooltip_under;
use crate::components::plugin_beside::{BesideEvent, PluginBeside};
use crate::components::settings;
use crate::components::studio::{Studio, StudioEvent};
use crate::explorer::{self, PageBeside};
use crate::kit::prelude::*;
use crate::workspace::Workspace;
use crate::{t, theme};
use glint_core::plugins::Shows;
use glint_model::plugins::Grant;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

/// What the panel leaves as, and what has its room is `uncovered` by it.
const DOCKED_OUT: &str = "docked-out";
/// How far off its place it starts when it comes.
const COMES_FROM: f32 = 24.;
/// What a window too narrow for the panel and the files shows of the files beside it.
const LEFT_OF_FILES: Pixels = px(48.);
/// How wide it is until somebody drags its edge, and how wide that makes it, in rems.
const WIDE: f32 = 22.;
const WIDTHS: RangeInclusive<f32> = 17.0..=60.0;
/// Where it leaves less than this beside it, in rems, it lies over the files.
const FILES_NEED: f32 = 36.;
/// How wide the strip over its edge is that drags it, and the mark in that.
const GRIP: Pixels = px(8.);
const PILL: Size<Pixels> = size(px(4.), px(36.));

/// What Settings' own section for making themes is called, which a secondary window has the main one open.
const SECTION: &str = "themes";
/// The plugin that has the Theme Studio, and what its page is called.
const STUDIO: (&str, &str) = ("theme-studio", "Theme Studio");

/// What is there now.
pub(in crate::workspace) struct Docked {
    panel: Panel,
    _heard: [Subscription; 2],
}

enum Panel {
    Page(Entity<PluginBeside>),
    Studio(Entity<Studio>),
}

impl Panel {
    fn drawn(&self) -> AnyElement {
        match self {
            Self::Page(page) => page.clone().into_any_element(),
            Self::Studio(studio) => studio.clone().into_any_element(),
        }
    }

    fn overlay(&self, cx: &App) -> Option<AnyElement> {
        match self {
            Self::Page(page) => page.read(cx).overlay(cx),
            Self::Studio(studio) => studio.read(cx).overlay(),
        }
    }
}

/// How wide the panel is.
#[derive(Default)]
pub(in crate::workspace) struct Wide {
    /// As its edge was dragged to, in rems.
    own: Option<f32>,
    /// Where the pointer took hold of the edge, and how wide the panel was then.
    drag: Option<(Pixels, Pixels)>,
}

impl Workspace {
    /// Opens the Studio. When it is open it closes, unless a dialog that was over it asks for it (Settings, which has a
    /// button for it).
    pub(super) fn toggle_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_studio = |docked: &Docked| match &docked.panel {
            Panel::Page(page) => page.read(cx).plugin() == STUDIO.0,
            Panel::Studio(_) => true,
        };
        if self.docked.as_ref().is_some_and(is_studio) && !crate::dialogs::was_handed_over(cx) {
            self.close_docked(window, cx);
        } else {
            self.open_studio(window, cx);
        }
    }

    /// Opens the Studio: the plugin's, where that is here.
    pub(super) fn open_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (plugin, label) = STUDIO;
        let explorer = explorer::explorer(cx);
        if explorer.read(cx).plugins().iter().any(|here| here.id == plugin) {
            let page = PageBeside {
                plugin: plugin.to_owned(),
                shows: (Shows::Place, label.to_owned()),
                targets: Arc::default(),
            };
            self.open_page(page, window, cx);
        } else {
            self.open_old_studio(window, cx);
        }
    }

    /// Shows `page` beside the files. One that changes how Glint looks is the main window's, as Settings are.
    pub(in crate::workspace) fn open_page(&mut self, page: PageBeside, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = explorer::explorer(cx);
        let mut plugins = explorer.read(cx).plugins().iter();
        let plugin = plugins.find(|plugin| plugin.id == page.plugin);
        let is_of_look = plugin.is_some_and(|plugin| plugin.may.iter().any(|may| may.grants.contains(&Grant::Looks)));
        if self.dialog.is_some() || is_of_look && settings::handed_to_main(window, cx, Some(SECTION)) {
            return;
        }
        self.drop_gallery();
        cx.notify();
        if let Some(Docked {
            panel: Panel::Page(there),
            ..
        }) = &self.docked
            && there.read(cx).is_of(&page)
        {
            let there = there.clone();
            return there.update(cx, |there, cx| there.focus(window, cx));
        }
        let panel = cx.new(|cx| PluginBeside::new(page, window, cx));
        let heard = cx.subscribe_in(&panel, window, |this, _, event: &BesideEvent, window, cx| match event {
            BesideEvent::Closed => {
                this.close_docked(window, cx);
            }
        });
        // What it lays over the window is the window's to draw.
        let drawn = cx.observe(&panel, |_, _, cx| cx.notify());
        self.docked = Some(Docked {
            panel: Panel::Page(panel),
            _heard: [heard, drawn],
        });
    }

    /// The Studio of before the plugin, opened if it isn't. None in a window that has none: one that answers a dialog, and a
    /// secondary one, whose main window is asked for its Settings instead.
    fn open_old_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<Studio>> {
        if self.dialog.is_some() || settings::handed_to_main(window, cx, Some(SECTION)) {
            return None;
        }
        self.drop_gallery();
        cx.notify();
        if let Some(Docked {
            panel: Panel::Studio(there),
            ..
        }) = &self.docked
        {
            let there = there.clone();
            there.focus_handle(cx).focus(window, cx);
            return Some(there);
        }
        let panel = cx.new(|cx| Studio::new(window, cx));
        let heard = cx.subscribe_in(&panel, window, |this, _, event: &StudioEvent, window, cx| match event {
            StudioEvent::Closed => {
                this.close_docked(window, cx);
            }
        });
        let drawn = cx.observe(&panel, |_, _, cx| cx.notify());
        self.docked = Some(Docked {
            panel: Panel::Studio(panel.clone()),
            _heard: [heard, drawn],
        });
        Some(panel)
    }

    /// Opens the Studio with the colors of the picture at `path`.
    pub(in crate::workspace) fn theme_from_picture(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.open_old_studio(window, cx) {
            panel.update(cx, |panel, cx| panel.from_picture(path, window, cx));
        }
    }

    /// Closes what is there and gives the keyboard back to the files; whether there was anything.
    pub(super) fn close_docked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.docked_wide.drag = None;
        let was_open = self.docked.take().is_some();
        if was_open {
            self.focus_files(window, cx);
            cx.notify();
        }
        was_open
    }

    /// How much of the window the panel has at its end.
    pub(super) fn docked_width(&self, window: &Window) -> Pixels {
        if self.docked.is_none() {
            return px(0.);
        }
        let own = rems(self.docked_wide.own.unwrap_or(WIDE)).to_pixels(window.rem_size());
        own.min(window.viewport_size().width - LEFT_OF_FILES)
    }

    /// Whether the panel lies over what is in the window, which is too narrow for both.
    pub(super) fn docked_lies_over(&self, window: &Window) -> bool {
        let files = window.viewport_size().width - self.docked_width(window);
        files < rems(FILES_NEED).to_pixels(window.rem_size())
    }

    /// `body`, which is all that is under the title bar, with the panel beside it, or over its end in a window that is too
    /// narrow for both.
    pub(super) fn with_docked(&self, body: AnyElement, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rtl = crate::i18n::is_rtl();
        let row = div().relative().size_full().flex().flex_row();
        // In the place it has beside the panel, so that what is drawn in it stays what it is.
        let body = div().flex_1().min_w_0().h_full().child(body);
        let Some(docked) = &self.docked else {
            return uncovered(DOCKED_OUT, row.child(body)).into_any_element();
        };
        let t = theme::tokens(cx);
        let (width, over) = (self.docked_width(window), self.docked_lies_over(window));
        let away = if rtl { -COMES_FROM } else { COMES_FROM };
        let panel = div()
            .id("docked-place")
            .test_support()
            .size_full()
            .border_color(t.stroke)
            .border_t_1()
            .map(|panel| if rtl { panel.border_r_1() } else { panel.border_l_1() })
            .when(over, |panel| panel.shadow(theme::elevation::floating(cx)))
            .child(docked.panel.drawn());
        let panel = arrives("docked-in", panel, Arrival::from(away, 0.).over(theme::motion::BASE));
        let panel = leaves(DOCKED_OUT, panel).shuts(rtl);
        let place = div().flex_none().h_full().w(width);
        let place = match (over, rtl) {
            (false, _) => place.relative(),
            (true, false) => place.absolute().top_0().right_0(),
            (true, true) => place.absolute().top_0().left_0(),
        };
        let place = place.child(panel).child(self.docked_handle(cx));
        // The end of the window is its left in Arabic.
        let row = if rtl && !over {
            row.child(place).child(body)
        } else {
            row.child(body).child(place)
        };
        let is_dragged = self.docked_wide.drag.is_some();
        row.when(is_dragged, |row| row.child(Self::docked_drag_layer(cx)))
            .into_any_element()
    }

    /// The panel's edge: a strip over the seam that drags its width (a double-click puts it back).
    fn docked_handle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let is_dragged = self.docked_wide.drag.is_some();
        let pill = div()
            .w(PILL.width)
            .h(PILL.height)
            .rounded_full()
            .when(is_dragged, |pill| pill.bg(t.primary))
            .when(!is_dragged, move |pill| {
                pill.bg(t.muted_foreground.opacity(0.))
                    .group_hover("docked-grip", |pill| pill.bg(t.muted_foreground.opacity(0.35)))
            });
        let at = -GRIP / 2.;
        div()
            .id("docked-resize")
            .group("docked-grip")
            .role(Role::Splitter)
            .aria_label(t!("Resize the panel"))
            .test_support()
            .tooltip(|w, cx| tooltip_under(t!("Drag to resize · Double-click to reset"), w, cx))
            .absolute()
            .top_0()
            .bottom_0()
            .w(GRIP)
            .flex()
            .items_center()
            .justify_center()
            .map(|handle| {
                if crate::i18n::is_rtl() {
                    handle.right(at)
                } else {
                    handle.left(at)
                }
            })
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.docked_wide = if window.clicks_on("docked-resize", event.click_count) >= 2 {
                        Wide::default()
                    } else {
                        Wide {
                            drag: Some((event.position.x, this.docked_width(window))),
                            ..this.docked_wide
                        }
                    };
                    cx.notify();
                }),
            )
            .child(pill)
    }

    /// While the edge is held, a layer over the window takes the pointer: the drag follows it wherever it goes and ends when
    /// the button is let go.
    fn docked_drag_layer(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ends = |this: &mut Self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.docked_wide.drag = None;
            cx.notify();
        };
        div()
            .id("docked-resizing")
            .absolute()
            .inset_0()
            .occlude()
            .cursor_col_resize()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if let Some((from, width)) = this.docked_wide.drag {
                    let moved = event.position.x - from;
                    let wanted = if crate::i18n::is_rtl() {
                        width + moved
                    } else {
                        width - moved
                    };
                    let wanted = (wanted / window.rem_size()).clamp(*WIDTHS.start(), *WIDTHS.end());
                    if this.docked_wide.own != Some(wanted) {
                        this.docked_wide.own = Some(wanted);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(ends))
            .on_mouse_up_out(MouseButton::Left, cx.listener(ends))
    }

    /// `layer` over all of the window but the panel.
    pub(super) fn beside_docked(&self, layer: AnyElement, window: &Window) -> Div {
        let beside = div().absolute().top_0().bottom_0().child(layer);
        let width = self.docked_width(window);
        if crate::i18n::is_rtl() {
            beside.right_0().left(width)
        } else {
            beside.left_0().right(width)
        }
    }

    /// What the panel lays over the window: the outline of the part that is pointed at, or the handles of the stickers.
    pub(super) fn docked_overlay(&self, window: &Window, cx: &App) -> Option<Div> {
        let overlay = self.docked.as_ref()?.panel.overlay(cx)?;
        // The title bar over the panel keeps the window's own buttons.
        Some(self.beside_docked(overlay, window))
    }
}
