//! The gallery of themes, which has all of the window while it is open, but for a theme that is tried on: then the
//! window is there as ever, with a bar under it.

use crate::actions;
use crate::art;
use crate::components::settings;
use crate::components::shown::show_files;
use crate::components::theme_gallery::{self, Gallery, GalleryEvent, Presses, Trial, TrialEvent};
use crate::dialogs;
use crate::kit::prelude::*;
use crate::theme;
use crate::workspace::Workspace;

/// What it comes as, and the bar.
const GALLERY_IN: &str = "gallery-in";
const TRIAL_IN: &str = "gallery-trial-in";
/// What Settings' own section for themes is called, which a secondary window has the main one open.
const SECTION: &str = "themes";

/// The gallery while it is open.
pub(in crate::workspace) struct Open {
    view: Entity<Gallery>,
    trial: Option<Tried>,
    /// When it opened: the pictures drawn since are its own.
    since: art::Moment,
    _heard: Subscription,
}

impl Drop for Open {
    /// The pictures of a hundred themes are tens of megabytes, which the files have no use for.
    fn drop(&mut self) {
        art::let_go_since(self.since);
    }
}

/// A theme that is tried on.
struct Tried {
    bar: Entity<Trial>,
    _heard: [Subscription; 2],
}

impl Workspace {
    /// Opens the gallery. When it is open it closes, but for somebody who is on the way to a theme in it.
    pub(super) fn toggle_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Settings can lie over it, and leads to it as it is.
        let is_led_to = dialogs::was_handed_over(cx) && !theme_gallery::is_asked_for(cx);
        if is_led_to && self.focus_gallery(window, cx) {
            return;
        }
        let was_open = self.take_off(window, cx) || self.close_gallery(window, cx);
        if theme_gallery::is_asked_for(cx) || !was_open {
            self.open_gallery(window, cx);
        }
    }

    /// Opens the gallery. A window that answers a program's dialog has none, and a secondary one asks the main window
    /// for its Settings instead.
    fn open_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() || settings::handed_to_main(window, cx, Some(SECTION)) {
            return;
        }
        let view = cx.new(|cx| Gallery::new(window, cx));
        let heard = cx.subscribe_in(&view, window, |this, _, event: &GalleryEvent, window, cx| match event {
            GalleryEvent::Closed => {
                this.close_gallery(window, cx);
            }
            GalleryEvent::Tries(bar) => this.try_on(bar, window, cx),
            GalleryEvent::Studio => {
                this.open_studio(window, cx);
            }
        });
        self.gallery = Some(Open {
            view,
            trial: None,
            since: art::now(),
            _heard: heard,
        });
        cx.notify();
    }

    /// Gives the window to the theme that `bar` tries on, and the keyboard to the bar.
    fn try_on(&mut self, bar: &Entity<Trial>, window: &mut Window, cx: &mut Context<Self>) {
        // What is changed in a Studio that is open would go with the theme. One that is opened from now on keeps the
        // look first.
        self.clears_for_trial(window, cx);
        self.presses = Some(Presses::default());
        let ended = cx.subscribe_in(bar, window, |this, bar, event: &TrialEvent, window, cx| match event {
            TrialEvent::Kept => {
                let had_keyboard = bar.focus_handle(cx).contains_focused(window, cx);
                (this.gallery, this.presses) = (None, Some(Presses::default()));
                // The Studio or Settings has it where that is what ended this, and there it stays.
                if had_keyboard {
                    this.focus_files(window, cx);
                }
                cx.notify();
            }
            TrialEvent::Gallery(key) => {
                let Some(open) = &mut this.gallery else {
                    return;
                };
                open.trial = None;
                open.view
                    .update(cx, |gallery, cx| gallery.is_back(Some(key.clone()), window, cx));
                cx.notify();
            }
        });
        // How high it is, is the window's too.
        let drawn = cx.observe(bar, |_, _, cx| cx.notify());
        if let Some(open) = &mut self.gallery {
            open.trial = Some(Tried {
                bar: bar.clone(),
                _heard: [ended, drawn],
            });
        }
        self.focus_trial(window, cx);
        cx.notify();
    }

    /// Whether the open copy queue is on screen. The gallery takes its place, and the window of a program's dialog has none.
    pub(in crate::workspace) fn shows_queue(&self, cx: &App) -> bool {
        self.dialog.is_none() && self.gallery_in_front().is_none() && self.queue.read(cx).is_open()
    }

    /// The gallery, while it has all of the window.
    pub(super) fn gallery_in_front(&self) -> Option<&Entity<Gallery>> {
        let open = self.gallery.as_ref().filter(|open| open.trial.is_none())?;
        Some(&open.view)
    }

    /// Gives the keyboard to the gallery, if it has all of the window.
    pub(in crate::workspace) fn focus_gallery(&self, window: &mut Window, cx: &mut App) -> bool {
        let gallery = self.gallery_in_front();
        if let Some(gallery) = gallery {
            window.focus(&gallery.focus_handle(cx), cx);
        }
        gallery.is_some()
    }

    /// Gives the keyboard to the bar of the theme that is tried on, if one is.
    pub(in crate::workspace) fn focus_trial(&self, window: &mut Window, cx: &mut App) -> bool {
        let bar = self.trial();
        if let Some(bar) = bar {
            window.focus(&bar.focus_handle(cx), cx);
        }
        bar.is_some()
    }

    /// Has the files in the window again, which are to be seen now: another program opened a folder in it, whose tab can
    /// have been there with its map on. A theme that is tried on stays on.
    pub(crate) fn uncover_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        show_files(cx);
        if self.gallery_in_front().is_some() {
            self.close_gallery(window, cx);
        }
    }

    /// The gallery gives way to what comes to the window, but for the bar of a theme that is tried on.
    pub(super) fn drop_gallery(&mut self) {
        if !self.is_trying() && self.gallery.take().is_some() {
            self.presses = Some(Presses::default());
        }
    }

    /// The bar of the theme that is tried on.
    pub(super) fn trial(&self) -> Option<&Entity<Trial>> {
        self.gallery.as_ref()?.trial.as_ref().map(|tried| &tried.bar)
    }

    /// Whether a theme is tried on.
    pub(super) fn is_trying(&self) -> bool {
        self.trial().is_some()
    }

    /// Takes off a theme that is tried on, which brings the gallery back; whether one was.
    pub(super) fn take_off(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let bar = self.trial().cloned();
        if let Some(bar) = &bar {
            bar.update(cx, Trial::take_off);
        }
        bar.is_some()
    }

    /// Closes the gallery and gives the keyboard back to the files; whether it was open.
    pub(super) fn close_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_open = self.gallery.take().is_some();
        if was_open {
            self.presses = Some(Presses::default());
            self.focus_files(window, cx);
            cx.notify();
        }
        was_open
    }

    /// The gallery in the place of everything else the window has, while it is open and nothing is tried on.
    pub(super) fn gallery_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = div().size_full().child(self.gallery_in_front()?.clone());
        let view = arrives(GALLERY_IN, view, Arrival::from(0., 12.).over(theme::motion::BASE));
        Some(
            div()
                .id("workspace")
                .size_full()
                .bg(theme::window_ground(cx))
                // What Settings asks for, which another window can open over it.
                .on_action(cx.listener(|this, _: &actions::OpenThemes, window, cx| this.toggle_gallery(window, cx)))
                .on_action(cx.listener(|this, _: &actions::OpenStudio, window, cx| this.toggle_studio(window, cx)))
                .on_action(
                    cx.listener(|_, _: &actions::ShowShortcuts, window, cx| dialogs::shortcuts::open(window, cx)),
                )
                .on_action(cx.listener(|this, _: &actions::EditSidebar, window, cx| {
                    this.close_gallery(window, cx);
                    this.sidebar.update(cx, |sidebar, cx| sidebar.edit(window, cx));
                }))
                .on_action(cx.listener(|this, _: &actions::AddExplorersPins, window, cx| {
                    this.close_gallery(window, cx);
                    this.sidebar
                        .update(cx, |sidebar, cx| sidebar.add_explorers_pins(window, cx));
                }))
                .child(view)
                .into_any_element(),
        )
    }

    /// How much of the window the bar has at its foot while a theme is tried on.
    pub(super) fn trial_high(&self, cx: &App) -> Pixels {
        self.trial().map_or(px(0.), |bar| bar.read(cx).high())
    }

    /// The bar over the window's foot. It is over whatever a theme has there.
    pub(super) fn trial_bar(&self, cx: &App) -> Option<AnyElement> {
        let bar = div()
            .shadow(theme::elevation::floating(cx))
            .child(self.trial()?.clone());
        let bar = arrives(TRIAL_IN, bar, Arrival::from(0., 24.).over(theme::motion::SLOW));
        Some(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .child(bar)
                .into_any_element(),
        )
    }

    /// F8 and F9 of the window while a theme is tried on, wherever the keyboard is.
    pub(super) fn trial_keys(&self, root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.is_trying() {
            return root;
        }
        root.on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
            let (Some(bar), false) = (this.trial().cloned(), event.is_held) else {
                return;
            };
            if event.keystroke.modifiers.modified() {
                return;
            }
            match event.keystroke.key.as_str() {
                "f8" => bar.update(cx, Trial::see_before),
                "f9" => bar.update(cx, Trial::fold),
                _ => return,
            }
            cx.stop_propagation();
        }))
    }
}
