//! The notification area: an icon there for a window of this process's own, and what clicks on it ask for.

use crate::abi::size_u32;
use crate::icon::SharedIcon;
use crate::message::{AppMessage, Window};
use crate::text::fill;
use crate::window::{Hwnd, Point};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONUP};

/// The icon's id among its window's icons. A window has one.
const ICON_ID: u32 = 1;
/// Version 4's event for the icon chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// Explorer wouldn't show the icon. It gives no reason.
#[derive(Debug, thiserror::Error)]
#[error("Explorer wouldn't show the icon")]
pub struct Refused;

/// An icon in the notification area for a [`Window`], one per window. It is taken away when dropped.
///
/// Explorer tells the window about clicks on the icon with the message given to [`TrayIcon::new`], which [`click`]
/// reads.
#[derive(Debug)]
pub struct TrayIcon {
    window: Hwnd,
    message: AppMessage,
    icon: Option<SharedIcon>,
}

impl TrayIcon {
    /// An icon for `window` that shows `icon`, or no picture for `None`. It isn't shown yet.
    #[must_use]
    pub fn new(window: &Window, message: AppMessage, icon: Option<SharedIcon>) -> Self {
        Self {
            window: window.handle(),
            message,
            icon,
        }
    }

    /// Shows the icon, with `tip` when the pointer rests on it, cut short past 127 UTF-16 units. An icon Explorer
    /// still has for the window is replaced. Whether Explorer tells about clicks in version 4's format, which
    /// [`click`] needs to know.
    ///
    /// # Errors
    ///
    /// When Explorer won't show the icon.
    pub fn show(&self, tip: &str) -> Result<bool, Refused> {
        self.hide();
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = self.message.id();
        data.hIcon = self.icon.map(SharedIcon::get).unwrap_or_default();
        fill(&mut data.szTip, tip);
        // SAFETY: a whole NOTIFYICONDATAW with its size set, which the call reads.
        if !unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) }.as_bool() {
            return Err(Refused);
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: as above.
        Ok(unsafe { Shell_NotifyIconW(NIM_SETVERSION, &raw const data) }.as_bool())
    }

    /// Takes the icon away. One that isn't shown stays away.
    pub fn hide(&self) {
        let data = self.data();
        // SAFETY: a NOTIFYICONDATAW with its size set that names this icon. Taking away an icon that isn't there
        // fails and changes nothing.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
    }

    /// What names the icon: its window and its id.
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_u32::<NOTIFYICONDATAW>(),
            hWnd: self.window.get(),
            uID: ICON_ID,
            ..Default::default()
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.hide();
    }
}

/// What a click on the icon asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The icon was chosen, with the mouse or the keyboard.
    Open,
    /// The icon's menu, to show at the point given, or at the pointer for `None`.
    Menu(Option<Point>),
}

/// What the icon's message, sent with `wparam` and `lparam`, asks for: in version 4's format when `version4`, as
/// [`TrayIcon::show`] said, and otherwise in the older one. `None` for anything else, such as the pointer passing over.
#[must_use]
pub fn click(version4: bool, wparam: usize, lparam: isize) -> Option<Click> {
    // Both formats have the event in the low word of `lparam`.
    let [event_low, event_high, ..] = lparam.to_le_bytes();
    let event = u32::from(u16::from_le_bytes([event_low, event_high]));
    if !version4 {
        return match event {
            WM_LBUTTONUP => Some(Click::Open),
            WM_RBUTTONUP => Some(Click::Menu(None)),
            _ => None,
        };
    }
    match event {
        NIN_SELECT | NIN_KEYSELECT => Some(Click::Open),
        WM_CONTEXTMENU => {
            // Version 4 puts the point in `wparam`: x in the low word and y in the high one, both signed.
            let [x_low, x_high, y_low, y_high, ..] = wparam.to_le_bytes();
            Some(Click::Menu(Some(Point {
                x: i32::from(i16::from_le_bytes([x_low, x_high])),
                y: i32::from(i16::from_le_bytes([y_low, y_high])),
            })))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Procedure;
    use windows::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;

    /// Builds `lparam` with `event` in its low word and `id` in its high one, as version 4 does.
    fn lparam(event: u32, id: u16) -> isize {
        let [low, high, ..] = event.to_le_bytes();
        let [id_low, id_high] = id.to_le_bytes();
        isize::from_le_bytes([low, high, id_low, id_high, 0, 0, 0, 0])
    }

    #[test]
    fn clicks_are_read_in_both_formats() {
        assert_eq!(click(true, 0, lparam(NIN_SELECT, 1)), Some(Click::Open));
        assert_eq!(click(true, 0, lparam(NIN_KEYSELECT, 1)), Some(Click::Open));
        // A point left of and above the primary monitor, as on a second monitor there.
        let [x_low, x_high] = (-120_i16).to_le_bytes();
        let [y_low, y_high] = (-8_i16).to_le_bytes();
        let point = usize::from_le_bytes([x_low, x_high, y_low, y_high, 0, 0, 0, 0]);
        assert_eq!(
            click(true, point, lparam(WM_CONTEXTMENU, 1)),
            Some(Click::Menu(Some(Point { x: -120, y: -8 })))
        );
        assert_eq!(click(true, point, lparam(WM_MOUSEMOVE, 1)), None);

        assert_eq!(click(false, 0, lparam(WM_LBUTTONUP, 0)), Some(Click::Open));
        assert_eq!(click(false, 0, lparam(WM_RBUTTONUP, 0)), Some(Click::Menu(None)));
        assert_eq!(click(false, 0, lparam(NIN_SELECT, 0)), None);
    }

    struct Nothing;

    impl Procedure for Nothing {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    #[test]
    fn an_icon_that_was_never_shown_is_taken_away_without_harm() {
        let window = Window::hidden::<Nothing>("GlintWinTestTray", "tray").expect("a hidden window");
        let icon = TrayIcon::new(&window, AppMessage::app(1), SharedIcon::application().ok());
        let data = icon.data();
        assert_eq!((data.hWnd, data.uID), (window.handle().get(), ICON_ID));
        icon.hide();
        drop(icon);
    }
}
