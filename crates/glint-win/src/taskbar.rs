//! A window's taskbar button, with its progress bar and the buttons under its preview.

use crate::error::{CallError, Named};
use crate::icon::Icon;
use crate::text::fill;
use crate::window::Hwnd;
use glint_num::size_u32;
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::UI::Shell::{
    ITaskbarList3, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_NORMAL, TBPF_PAUSED, TBPFLAG, THB_FLAGS, THB_ICON,
    THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx};
use windows::core::create_instance;

/// The state of a taskbar button's progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    /// No bar.
    None,
    /// A marquee, without a value.
    Indeterminate,
    /// Green, with a value.
    Normal,
    /// Yellow, with a value.
    Paused,
}

impl ProgressState {
    fn flag(self) -> TBPFLAG {
        match self {
            Self::None => TBPF_NOPROGRESS,
            Self::Indeterminate => TBPF_INDETERMINATE,
            Self::Normal => TBPF_NORMAL,
            Self::Paused => TBPF_PAUSED,
        }
    }
}

/// Flashes `window`'s taskbar button until the window comes to the front, which is how Windows shows that a program has
/// something to say. Nothing happens to a window without a button.
pub fn flash(window: Hwnd) {
    let info = FLASHWINFO {
        cbSize: size_u32::<FLASHWINFO>(),
        hwnd: window.get(),
        dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
        uCount: 0,
        dwTimeout: 0,
    };
    // SAFETY: the struct is a local that gives its own size, and Windows checks the handle in it.
    let _was_active = unsafe { FlashWindowEx(&raw const info) };
}

/// A button under a taskbar button's preview. Its click comes to the window as `WM_COMMAND`, with `THBN_CLICKED` in
/// the high word of WPARAM and the button's id in the low word.
#[derive(Clone, Copy, Debug)]
pub struct ThumbBarButton<'a> {
    /// The id in the click's `WM_COMMAND`.
    pub id: u32,
    /// The picture. The taskbar draws it from this icon for as long as the button shows it, so keep the icon until
    /// then.
    pub icon: Option<&'a Icon>,
    /// The tooltip, cut short past 259 UTF-16 units.
    pub tip: &'a str,
    /// Whether the button can be clicked.
    pub enabled: bool,
}

impl ThumbBarButton<'_> {
    fn native(&self) -> THUMBBUTTON {
        let mut button = THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: self.id,
            hIcon: self.icon.map(Icon::get).unwrap_or_default(),
            dwFlags: if self.enabled { THBF_ENABLED } else { THBF_DISABLED },
            ..Default::default()
        };
        fill(&mut button.szTip, self.tip);
        button
    }
}

/// The taskbar, for the buttons of this thread's windows.
///
/// It keeps the icons of the buttons it showed, as the taskbar draws from them for as long as the buttons show,
/// until a later call replaces those buttons or it is dropped.
#[derive(Clone, Debug)]
pub struct Taskbar {
    list: ITaskbarList3,
    /// The icons the taskbar draws from, by button id.
    icons: Rc<RefCell<Vec<(u32, Icon)>>>,
}

impl Taskbar {
    /// Connects to the taskbar.
    ///
    /// # Errors
    ///
    /// When COM isn't set up on this thread, or the taskbar won't connect.
    pub fn new() -> Result<Self, CallError> {
        let list: ITaskbarList3 = create_instance(&TaskbarList).named("CoCreateInstance")?;
        // SAFETY: a method of the interface just made, without arguments.
        unsafe { list.HrInit() }.named("ITaskbarList::HrInit")?;
        Ok(Self {
            list,
            icons: Rc::new(RefCell::new(Vec::new())),
        })
    }

    /// Puts `window`'s progress bar in `state`.
    ///
    /// # Errors
    ///
    /// When the window has no taskbar button.
    pub fn set_progress_state(&self, window: Hwnd, state: ProgressState) -> Result<(), CallError> {
        // SAFETY: the taskbar checks the handle, and the flag is one of the call's.
        unsafe { self.list.SetProgressState(window.get(), state.flag()) }.named("ITaskbarList3::SetProgressState")
    }

    /// Shows `completed` of `total` on `window`'s progress bar.
    ///
    /// # Errors
    ///
    /// When the window has no taskbar button.
    pub fn set_progress_value(&self, window: Hwnd, completed: u64, total: u64) -> Result<(), CallError> {
        // SAFETY: the taskbar checks the handle; the numbers are plain values.
        unsafe { self.list.SetProgressValue(window.get(), completed, total) }.named("ITaskbarList3::SetProgressValue")
    }

    /// Puts `buttons`, at most seven, under `window`'s preview. Later changes go through
    /// [`update_buttons`](Self::update_buttons), as the buttons can't be taken away.
    ///
    /// # Errors
    ///
    /// When the window has no taskbar button yet, which is the case until the taskbar sends it the message registered
    /// as `TaskbarButtonCreated`, or when the window has its buttons already.
    pub fn add_buttons(&self, window: Hwnd, buttons: &[ThumbBarButton<'_>]) -> Result<(), CallError> {
        let native: Vec<THUMBBUTTON> = buttons.iter().map(ThumbBarButton::native).collect();
        // SAFETY: the taskbar checks the handle, and reads the buttons, whose icons are alive, during the call.
        let added =
            unsafe { self.list.ThumbBarAddButtons(window.get(), &native) }.named("ITaskbarList3::ThumbBarAddButtons");
        if added.is_ok() {
            self.keep(buttons);
        }
        added
    }

    /// Changes the buttons under `window`'s preview that have the ids of `buttons`.
    ///
    /// # Errors
    ///
    /// When the window has no taskbar button, or not those buttons.
    pub fn update_buttons(&self, window: Hwnd, buttons: &[ThumbBarButton<'_>]) -> Result<(), CallError> {
        let native: Vec<THUMBBUTTON> = buttons.iter().map(ThumbBarButton::native).collect();
        // SAFETY: as for `add_buttons`.
        let updated = unsafe { self.list.ThumbBarUpdateButtons(window.get(), &native) }
            .named("ITaskbarList3::ThumbBarUpdateButtons");
        if updated.is_ok() {
            self.keep(buttons);
        }
        updated
    }

    /// Keeps the icons of `buttons`, which the taskbar now draws from, in place of the ones with their ids.
    fn keep(&self, buttons: &[ThumbBarButton<'_>]) {
        let mut kept = self.icons.borrow_mut();
        for button in buttons {
            let Some(icon) = button.icon else { continue };
            kept.retain(|(id, _)| *id != button.id);
            kept.push((button.id, Icon::clone(icon)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::gdi::tests::square;
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    #[test]
    fn a_button_becomes_what_the_taskbar_reads() {
        let icon = Icon::tinted(&square(16), 0).expect("an icon");
        let long = "x".repeat(300);
        let native = ThumbBarButton {
            id: 7,
            icon: Some(&icon),
            tip: &long,
            enabled: false,
        }
        .native();
        assert_eq!(native.iId, 7);
        assert_eq!(native.hIcon, icon.get());
        assert_eq!(native.dwFlags, THBF_DISABLED);
        assert_eq!(native.szTip[258], u16::from(b'x'));
        assert_eq!(native.szTip[259], 0, "cut short, and ending in a zero");
        let bare = ThumbBarButton {
            id: 8,
            icon: None,
            tip: "Up",
            enabled: true,
        }
        .native();
        assert!(bare.hIcon.is_invalid());
        assert_eq!(bare.dwFlags, THBF_ENABLED);
        assert_eq!(bare.szTip[..3], [u16::from(b'U'), u16::from(b'p'), 0]);
    }

    #[test]
    fn the_taskbar_keeps_the_icons_its_buttons_show() {
        let _apartment = Sta::enter().expect("a single-threaded apartment");
        let bar = Taskbar::new().expect("the taskbar");
        let icon = Icon::tinted(&square(16), 0).expect("an icon");
        let handle = icon.get();
        let buttons = [ThumbBarButton {
            id: 7,
            icon: Some(&icon),
            tip: "Up",
            enabled: true,
        }];
        let native = buttons[0].native();
        bar.keep(&buttons);
        drop(icon);
        assert_eq!(native.hIcon, handle);
        let mut info = ICONINFO::default();
        // SAFETY: `info` is a local the call writes, and the taskbar keeps `handle` alive.
        let still_there = unsafe { GetIconInfo(handle, &raw mut info) }.is_ok();
        assert!(still_there, "the taskbar keeps the icon while the button shows it");
    }

    #[test]
    fn the_taskbar_connects_from_a_single_threaded_apartment() {
        let _apartment = Sta::enter().expect("a single-threaded apartment");
        assert!(Taskbar::new().is_ok());
    }
}
