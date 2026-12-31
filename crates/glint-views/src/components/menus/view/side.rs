//! Windows' own menu as a flyout of this one.
//!
//! For the rows, the pointer and the keyboard it is one more column of the menu. Nothing of it is drawn here: Windows
//! draws it, in a window of its own beside the row it hangs from, and runs what is chosen in it. It is read when it is
//! first asked for, which takes a moment, and is there for as long as this menu is.
//!
//! This window keeps the keyboard, so the keys meant for Windows' menu are handed on to it. The pointer's moves over it
//! are its own, and what comes back here is the pointer on one of this menu's rows, which closes it.
//!
//! A submenu of it that finds no room at the side lies over this menu. A press there takes the front from this window for a
//! moment, upon which GPUI looks where the pointer is and says that it is on the row underneath. So every row and button
//! asks [`MenuView::is_under_windows`] before it takes the pointer to be on it: closing the menu while the button is down
//! would leave nothing chosen. Nor does any of them light up meanwhile.

use super::{Level, MenuView, MenuViewEvent, OVERLAP, Stop};
use crate::components::menus::spec::{Node, Run};
use crate::components::menus::windows::{WindowsMenu, WindowsMenus, own_run};
use crate::i18n;
use crate::kit::prelude::*;
use glint_core::shellmenu::{Area, MenuKey, Place, Said, Subject};
use glint_model::num::{nearest_f32, nearest_f64};
use std::time::Duration;

/// How long it may take to be read before its row says that it is on its way.
pub(in crate::components::menus) const SAID_AFTER: Duration = Duration::from_millis(250);
/// How far Windows' menu reaches past its first and its last item, so that one of them is level with the row.
const PAST_ITEMS: Pixels = px(4.);

/// Windows' menu, for as long as this one is open.
pub(super) struct Side {
    /// What it is for.
    subject: Subject,
    menu: Box<dyn WindowsMenu>,
    stage: Stage,
    /// Waits to say that it is on its way.
    sign: Option<Task<()>>,
}

/// How far Windows' menu is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// It is being read.
    Reading,
    /// It is being read, and its row says so.
    Slow,
    /// It has been read: it is up, or will be as soon as it is asked for.
    Read,
}

/// `keystroke` as Windows' menu takes it: an arrow or the like, or the letter it types.
fn menu_key(keystroke: &Keystroke) -> Option<MenuKey> {
    Some(match keystroke.key.as_str() {
        "up" => MenuKey::Up,
        "down" => MenuKey::Down,
        "left" => MenuKey::Left,
        "right" => MenuKey::Right,
        "home" => MenuKey::Home,
        "end" => MenuKey::End,
        "enter" => MenuKey::Enter,
        "escape" => MenuKey::Escape,
        _ => {
            let typed = keystroke.key_char.as_deref()?.chars().next()?;
            return typed.is_alphanumeric().then_some(MenuKey::Letter(typed));
        }
    })
}

/// `area` as the window's bounds are.
fn bounds_of(area: &Area) -> Bounds<Pixels> {
    let pixels = |length: f64| px(nearest_f32(length));
    Bounds {
        origin: point(pixels(area.x), pixels(area.y)),
        size: size(pixels(area.width), pixels(area.height)),
    }
}

impl MenuView {
    /// Says where Windows' menus come from. Without this a row for one is a row like any other.
    pub fn windows_from(&mut self, menus: WindowsMenus) {
        self.windows = Some(menus);
    }

    /// Whether row `ix` of column `lv` is the one Windows' menu hangs from.
    pub(super) fn hangs_windows(&self, lv: usize, ix: usize) -> bool {
        self.windows.is_some() && self.windows_subject(lv, ix).is_some()
    }

    /// What Windows' menu is for at row `ix` of column `lv`.
    fn windows_subject(&self, lv: usize, ix: usize) -> Option<&Subject> {
        match self.levels.get(lv)?.nodes.get(ix)? {
            Node::Item(entry) if !entry.disabled => entry.windows_menu(),
            _ => None,
        }
    }

    /// Whether Windows' menu is open beside this one.
    #[must_use]
    pub fn has_windows_menu(&self) -> bool {
        self.windows_column().is_some()
    }

    /// Which column is Windows' menu, while it is open.
    pub(super) fn windows_column(&self) -> Option<usize> {
        self.levels.iter().position(|level| level.windows)
    }

    /// Whether Windows' menu is on its way for longer than nobody notices, and its row says so.
    pub(super) fn awaits_windows(&self) -> bool {
        self.side.as_ref().is_some_and(|side| side.stage == Stage::Slow) && self.windows_column().is_some()
    }

    /// Opens Windows' menu beside row `ix` of column `lv`. With `enter` its first item is selected, for the keyboard.
    pub(in crate::components::menus) fn open_windows(
        &mut self,
        lv: usize,
        ix: usize,
        enter: bool,
        cx: &mut Context<Self>,
    ) {
        let (Some(subject), Some(place)) = (self.windows_subject(lv, ix).cloned(), self.place_beside(lv, ix)) else {
            return;
        };
        self.close_beyond(lv + 1, cx);
        if self.side.as_ref().is_none_or(|side| side.subject != subject) {
            let Some(menu) = self.windows.clone().and_then(|menus| menus(subject.clone(), cx)) else {
                return;
            };
            self.side = Some(Side {
                subject,
                menu,
                stage: Stage::Reading,
                sign: None,
            });
        }
        let Some(side) = self.side.as_mut() else { return };
        side.menu.show(place, enter);
        if side.stage == Stage::Reading {
            side.sign = Some(Self::after(SAID_AFTER, cx, |this, cx| {
                if let Some(side) = this.side.as_mut().filter(|side| side.stage == Stage::Reading) {
                    side.stage = Stage::Slow;
                    cx.notify();
                }
            }));
        }
        self.flights += 1;
        self.levels.push(Level::of_windows(ix, self.flights));
        self.scrolls.push(ScrollHandle::new());
        self.pointer.trail = self.pointer.at.filter(|at| self.is_on_row(lv, ix, *at));
        cx.notify();
    }

    /// Where Windows' menu goes beside row `ix` of column `lv`, as this menu was last drawn.
    fn place_beside(&self, lv: usize, ix: usize) -> Option<Place> {
        let geometry = self.geometry.borrow();
        let (frame, row) = (geometry.frames.get(lv)?, geometry.rows.get(&(lv, ix))?);
        // Windows goes by the window that the menu belongs to.
        let in_owner = |area: &Bounds<Pixels>| match self.apart {
            Some(apart) => Bounds::from_corners(apart.in_owner(area.origin), apart.in_owner(area.bottom_right())),
            None => *area,
        };
        let (frame, row) = (in_owner(frame), in_owner(row));
        // It reaches over this menu as a flyout does. The frame is noted inside its hairline.
        let reach = px(OVERLAP - 1.);
        let length = |length: Pixels| nearest_f64(f32::from(length));
        Some(Place {
            beside: Area {
                x: length(frame.left() + reach),
                y: length(frame.top()),
                width: length(frame.size.width - reach * 2.),
                height: length(frame.size.height),
            },
            level: (length(row.top() - PAST_ITEMS), length(row.bottom() + PAST_ITEMS)),
            right_to_left: i18n::is_rtl(),
        })
    }

    /// Has Windows' menu close, as the column it is goes: one of those past the first `keep`.
    pub(super) fn close_windows_past(&mut self, keep: usize) {
        if self.windows_column().is_some_and(|column| column >= keep)
            && let Some(side) = self.side.as_mut()
        {
            side.sign = None;
            side.menu.hide();
        }
    }

    /// Closes Windows' menu, if it is open: what it hangs from has moved, or gives way to what is typed.
    pub fn close_windows_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(column) = self.windows_column() {
            self.close_beyond(column, cx);
        }
    }

    /// Windows' menu says how it goes.
    pub fn hear_windows_menu(&mut self, said: &Said, cx: &mut Context<Self>) {
        match said {
            Said::Read => {
                if let Some(side) = self.side.as_mut() {
                    side.stage = Stage::Read;
                    side.sign = None;
                    cx.notify();
                }
            }
            Said::Shown(area) => {
                if let Some(column) = self.windows_column() {
                    let area = bounds_of(area);
                    let area = match self.apart {
                        Some(apart) => {
                            Bounds::from_corners(apart.in_sheet(area.origin), apart.in_sheet(area.bottom_right()))
                        }
                        None => area,
                    };
                    let mut geometry = self.geometry.borrow_mut();
                    geometry.frames.resize(column, Bounds::default());
                    geometry.frames.push(area);
                }
            }
            Said::Closed => self.back_from_windows(cx),
            Said::Chose(choice) => {
                let own = self
                    .side
                    .as_ref()
                    .and_then(|side| own_run(choice.clone(), &side.subject));
                cx.emit(MenuViewEvent::Chose(own.unwrap_or(Run::Nothing)));
            }
            Said::Failed(_) => {}
        }
    }

    /// Windows' menu couldn't be shown: it is asked for afresh the next time. Returns whether it was being waited for.
    pub fn lose_windows_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let waited = self.windows_column().is_some();
        self.back_from_windows(cx);
        self.side = None;
        waited
    }

    /// Windows' menu is gone, and the keyboard is on the row it hung from.
    fn back_from_windows(&mut self, cx: &mut Context<Self>) {
        let Some(column) = self.windows_column() else { return };
        let row = self.levels[column].from;
        self.close_beyond(column, cx);
        self.active = column - 1;
        self.stand_on(column - 1, row);
        self.by_keys = true;
        cx.notify();
    }

    /// Puts the keyboard's place in column `lv` on row `ix`.
    fn stand_on(&mut self, lv: usize, ix: usize) {
        if let Some(level) = self.levels.get_mut(lv) {
            level.at = level.stops().iter().position(|stop| *stop == Stop::Row(ix));
        }
    }

    /// Whether Windows' menu is open and the pointer is on it, or on a submenu of it.
    pub(super) fn windows_has_pointer(&self) -> bool {
        self.has_windows_menu() && self.side.as_ref().is_some_and(|side| side.menu.has_pointer())
    }

    /// Whether the pointer is on Windows' menu and not on the row or button underneath, whatever GPUI takes it to be on.
    pub(super) fn is_under_windows(&mut self) -> bool {
        let under = self.windows_has_pointer();
        if under {
            self.opening = None;
            // Nor does GPUI tell the row once the pointer really gets to it.
            self.pointer.was_away = true;
        }
        under
    }

    /// Whether the pointer has got to the Windows' menu that is column `lv`. The rows it crossed on its way are left for
    /// the one the menu hangs from.
    pub(super) fn reached_windows(&mut self, lv: usize, cx: &mut Context<Self>) -> bool {
        let reached = self.windows_column() == Some(lv) && self.windows_has_pointer();
        if reached {
            let row = self.levels[lv].from;
            self.stand_on(lv - 1, row);
            cx.notify();
        }
        reached
    }

    /// Windows' menu is open already and the keyboard goes into it: its first item is selected.
    pub(super) fn enter_windows(&self, lv: usize) {
        if self.windows_column() == Some(lv)
            && let Some(side) = &self.side
        {
            side.menu.press(MenuKey::Down);
        }
    }

    /// Hands `keystroke` on to Windows' menu when it is meant for it: the keyboard was sent there, or the pointer is on it.
    /// Returns whether it was. While the menu is still being read there is nothing to hand a key to.
    pub(super) fn hand_to_windows(&self, keystroke: &Keystroke) -> bool {
        let Some((column, side)) = self.windows_column().zip(self.side.as_ref()) else {
            return false;
        };
        if side.stage != Stage::Read || !(self.active == column || side.menu.has_pointer()) {
            return false;
        }
        if let Some(key) = menu_key(keystroke) {
            side.menu.press(key);
        }
        true
    }
}
