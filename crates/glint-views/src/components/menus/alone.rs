//! Windows' own menu alone, in place of a menu of Glint's.
//!
//! It is on its way until Windows has found what it is for and the button that asked for it is let go, and whatever is
//! pressed meanwhile calls it off. Windows draws it and runs what is chosen, on the UI thread but outside every GPUI callback.
//! What Glint does itself of it (`own_run`) comes back and is done here.

#[cfg(test)]
pub(crate) mod fake;

use super::running::{Connecting, slowest};
use super::windows::{always_extended, no_menu, own_run};
use super::{Awaited, MenuHost};
use crate::components::preview::Cover;
use crate::core_bridge::{self, Call};
use crate::kit::prelude::*;
use crate::t;
use glint_core::shell::Error;
use glint_core::shellmenu::{AloneMenu, Choice, Chose, Opening, Subject};
use glint_win::input;
use gpui_kit::AsyncWindowContext;
use std::time::Duration;

/// How long it takes at most to see that the button was let go.
pub(super) const LOOK_EVERY: Duration = Duration::from_millis(8);

/// Where Windows' menus that are shown alone come from: the engine, or a test.
pub trait MenusAlone: Send + Sync {
    /// Whether the mouse button that asks for a menu is down.
    fn has_button(&self) -> bool;
    /// The menu for `subject`, once Windows has found what that is. None when there is no window of Windows' to show it for.
    fn find(&self, subject: Subject, cx: &App) -> Option<Call<Box<dyn MenuAlone>, Error>>;
}

/// Windows' menu, ready to be shown alone: the engine's, or a test's.
pub trait MenuAlone: Send {
    /// Shows it until it closes, and gives what was chosen in it.
    fn show(self: Box<Self>, opening: Opening) -> Call<Option<Chose>, Error>;
}

impl MenuAlone for AloneMenu {
    fn show(self: Box<Self>, opening: Opening) -> Call<Option<Chose>, Error> {
        core_bridge::call(AloneMenu::show(*self, opening))
    }
}

/// The menus of glint-core.
pub(super) struct Engine;

impl MenusAlone for Engine {
    fn has_button(&self) -> bool {
        input::secondary_button_down()
    }

    fn find(&self, subject: Subject, cx: &App) -> Option<Call<Box<dyn MenuAlone>, Error>> {
        // A test without a fake of them gets none: it would show on the screen.
        if cfg!(any(test, feature = "test-support")) {
            return None;
        }
        let menu = AloneMenu::find(core_bridge::main_window(cx)?, subject);
        Some(core_bridge::call(async {
            let menu: Box<dyn MenuAlone> = Box::new(menu.await?);
            Ok(menu)
        }))
    }
}

/// Windows' menu alone, from when it is asked for until it has closed.
pub(super) struct Alone {
    /// Which asking it is.
    turn: u64,
    stage: Stage,
}

enum Stage {
    /// It is on its way.
    Coming {
        /// They hear what calls it off.
        _calls_off: [Subscription; 2],
        /// None once Windows has found what the menu is for.
        connecting: Option<Connecting>,
    },
    /// It is on screen, and closes by itself.
    Up { _cover: Cover },
}

impl Alone {
    /// Whether it isn't on screen yet, so that it can still be called off.
    pub(super) fn is_coming(&self) -> bool {
        matches!(self.stage, Stage::Coming { .. })
    }

    /// Windows has found what it is for, or can't.
    fn found(&mut self) {
        if let Stage::Coming { connecting, .. } = &mut self.stage {
            *connecting = None;
        }
    }
}

/// What was asked for with a menu of Windows'.
struct Asked {
    turn: u64,
    pane: usize,
    subject: Subject,
    /// What the menu of Glint's is for that it comes in place of.
    instead: Option<Awaited>,
    at: Point<Pixels>,
    /// Whether it has what File Explorer adds while Shift is held.
    extended: bool,
    /// What had the keyboard.
    focus: Option<FocusHandle>,
}

impl Asked {
    /// How the menu opens. One in place of Glint's ends with a row for that.
    fn opening(&self) -> Opening {
        Opening {
            x: f64::from(f32::from(self.at.x)),
            y: f64::from(f32::from(self.at.y)),
            extended: self.extended,
            last: self.instead.as_ref().map(|_| t!("Show Glint's menu").to_string()),
        }
    }
}

impl MenuHost {
    /// Shows Windows' own menu alone for `subject`: File Explorer's "Show more options". It opens at `at`, or where the
    /// button that asked for it is let go. `instead` is what the menu of Glint's would be for that it comes in place of.
    pub(super) fn show_windows_menu(
        &mut self,
        pane: usize,
        subject: Subject,
        instead: Option<Awaited>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        let menus = self.sources.alone.clone();
        let Some(finding) = menus.find(subject.clone(), cx) else {
            window.push_notification(no_menu(t!("Windows didn't answer")), cx);
            return;
        };
        let turn = self.opening;
        self.alone = Some(Self::coming(turn, &subject, window, cx));
        // One that came while the button was held.
        window.dismiss_tooltips();
        cx.notify();
        let asked = Asked {
            turn,
            pane,
            subject,
            instead,
            at,
            extended: window.modifiers().shift || always_extended(cx),
            focus: window.focused(cx),
        };
        cx.spawn_in(window, async move |host, cx| {
            let found = finding.await;
            if let Err(error) = Self::follow(&host, asked, found, &*menus, cx).await {
                cx.update(|window, cx| window.push_notification(no_menu(error.to_string()), cx))
                    .ok();
            }
        })
        .detach();
    }

    /// The menu of `turn` for `subject` while it is on its way. A key that is pressed calls it off, and so does another window
    /// that comes to the front; the mouse does by what the host draws.
    fn coming(turn: u64, subject: &Subject, window: &mut Window, cx: &mut Context<Self>) -> Alone {
        let host = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, _, cx| {
            host.update(cx, Self::close).ok();
            // It did what Escape is for.
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
            }
        });
        let front = cx.observe_window_activation(window, |host, window, cx| {
            if !window.is_window_active() {
                host.close(cx);
            }
        });
        Alone {
            turn,
            stage: Stage::Coming {
                _calls_off: [keys, front],
                connecting: slowest(subject.paths()).map(|path| Connecting::to(&path, window, cx)),
            },
        }
    }

    /// Whether the menu of Windows' that was asked for in `turn` is still on its way.
    fn is_coming(&self, turn: u64) -> bool {
        self.alone
            .as_ref()
            .is_some_and(|alone| alone.turn == turn && alone.is_coming())
    }

    /// Shows the menu that was `asked` for and `found`, unless it is called off, and does what is chosen in it.
    ///
    /// # Errors
    ///
    /// When Windows didn't find what it is for, can't show it, or couldn't run what was chosen.
    async fn follow(
        host: &WeakEntity<Self>,
        mut asked: Asked,
        found: Result<Box<dyn MenuAlone>, Error>,
        menus: &dyn MenusAlone,
        cx: &mut AsyncWindowContext,
    ) -> Result<(), Error> {
        let turn = asked.turn;
        host.update(cx, |host, _| {
            host.alone.as_mut().filter(|alone| alone.turn == turn).map(Alone::found)
        })
        .ok();
        let is_coming = |cx: &AsyncWindowContext| host.read_with(cx, |host, _| host.is_coming(turn)).unwrap_or(false);
        // Windows' menu would take the release of a button that is still down for a choice. File Explorer's opens where the
        // button is let go, too.
        while is_coming(cx) && menus.has_button() {
            cx.background_executor().timer(LOOK_EVERY).await;
            asked.at = cx.update(|window, _| window.mouse_position()).unwrap_or(asked.at);
        }
        if !is_coming(cx) {
            return Ok(());
        }
        let ended = |host: &mut Self, cx: &mut Context<Self>| {
            host.alone.take_if(|alone| alone.turn == turn);
            cx.notify();
        };
        let menu = match found {
            Ok(menu) => menu,
            Err(error) => {
                host.update(cx, ended).ok();
                return Err(error);
            }
        };
        let shown = host.update(cx, |host, cx| {
            let stage = Stage::Up { _cover: Cover::new(cx) };
            host.alone = Some(Alone { turn, stage });
            cx.notify();
            menu.show(asked.opening())
        });
        let Ok(shown) = shown else { return Ok(()) };
        let chosen = shown.await;
        host.update(cx, ended).ok();
        let Some(chosen) = chosen? else { return Ok(()) };

        let Asked {
            pane,
            subject,
            instead,
            at,
            focus,
            ..
        } = asked;
        let glints = instead.filter(|_| chosen.choice == Choice::GlintsMenu);
        let own = own_run(chosen.choice.clone(), &subject);
        if glints.is_none() && own.is_none() {
            return chosen.ran().await;
        }
        host.update_in(cx, |host, window, cx| {
            if let Some(focus) = &focus {
                focus.focus(window, cx);
            }
            if let Some(what) = glints {
                host.open_own(pane, what, at, window, cx);
            }
            if let Some(run) = own {
                host.run_for(run, subject.chosen_item(), pane, at, window, cx);
            }
        })
        .ok();
        Ok(())
    }
}
