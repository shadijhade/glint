//! Drives and phones that come and go. Windows tells the window, and the drives are listed again.

use crate::explorer::Explorer;
use crate::unheard::{Unheard, unheard};
use glint_win::shell::device::{self, DeviceNews};
use glint_win::subclass::{self, Message, Next, Subclass};
use glint_win::window::Hwnd;
use gpui_kit::{App, Entity};
use std::cell::RefCell;
use std::time::Duration;
use windows::Win32::UI::WindowsAndMessaging::{DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, WM_DEVICECHANGE};

/// How long to wait for more messages: Windows sends one for each volume, and one stick can have several.
const SETTLE: Duration = Duration::from_millis(250);

/// What a window that is followed has, for as long as it is there.
struct Followed {
    /// Tells the task that lists the drives.
    changed: async_channel::Sender<()>,
    /// Has Windows tell the window of phones too, as it tells only of what has a letter unasked.
    _news: Option<DeviceNews>,
}

thread_local! {
    static FOLLOWED: RefCell<Option<Followed>> = const { RefCell::new(None) };
}

/// Lists `explorer`'s drives again whenever Windows tells `window`, one of this thread's, that a drive or a phone came or
/// went.
pub fn follow(window: Hwnd, explorer: &Entity<Explorer>, cx: &mut App) {
    if let Err(error) = subclass::add::<DriveMessages>(window) {
        glint_core::crash::note(format_args!("drives that come and go aren't seen: {error}"));
        return;
    }
    let news = DeviceNews::to(window);
    if let Err(error) = &news {
        glint_core::crash::note(format_args!("phones that come and go aren't seen: {error}"));
    }
    let (sender, changed) = async_channel::bounded(1);
    FOLLOWED.set(Some(Followed {
        changed: sender,
        _news: news.ok(),
    }));
    let explorer = explorer.downgrade();
    cx.spawn(async move |cx| {
        while changed.recv().await.is_ok() {
            cx.background_executor().timer(SETTLE).await;
            while changed.try_recv().is_ok() {}
            device::forget();
            let Ok(listing) = explorer.update(cx, Explorer::refresh_drives) else {
                return;
            };
            listing.await;
        }
    })
    .detach();
}

/// Hears the window's messages about drives. It runs inside the window procedure, so it only passes the word on.
struct DriveMessages;

impl Subclass for DriveMessages {
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        let change = u32::try_from(message.wparam());
        if message.id() == WM_DEVICECHANGE && matches!(change, Ok(DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE)) {
            FOLLOWED.with_borrow(|followed| {
                if let Some(followed) = followed {
                    unheard(followed.changed.try_send(()), Unheard::Skippable);
                }
            });
        }
        next.pass()
    }

    fn destroyed(_: Hwnd) {
        FOLLOWED.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::ExplorerEvent;
    use crate::explorer::fake::explorer_on_disk;
    use glint_win::message::{AppMessage, Procedure, Window, send_device_change};
    use gpui_kit::TestAppContext;
    use windows::Win32::UI::WindowsAndMessaging::DBT_DEVNODES_CHANGED;

    /// Leaves every message to Windows.
    struct Quiet;

    impl Procedure for Quiet {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    /// Bug: a USB stick wasn't in the sidebar or on This PC until the drives were listed for another reason.
    #[gpui_kit::test]
    fn the_drives_are_listed_once_after_one_came_or_went(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let window = Window::hidden::<Quiet>("GlintDriveEventsTest", "drive events test").expect("a hidden window");
        cx.update(|cx| follow(window.handle(), &explorer, cx));
        let listed_after = |changes: &[u32], wait: Duration| {
            for &change in changes {
                send_device_change(window.handle(), change);
            }
            cx.run_until_parked();
            cx.executor().advance_clock(wait);
            cx.run_until_parked();
            let told = std::mem::take(&mut *events.borrow_mut());
            told.iter()
                .filter(|event| **event == ExplorerEvent::DrivesChanged)
                .count()
        };
        // Any device at all sends this one, a keyboard too.
        assert_eq!(listed_after(&[DBT_DEVNODES_CHANGED], SETTLE), 0);
        assert_eq!(
            listed_after(&[DBT_DEVICEARRIVAL, DBT_DEVICEARRIVAL], SETTLE / 2),
            0,
            "more may come"
        );
        assert_eq!(listed_after(&[DBT_DEVICEARRIVAL], SETTLE), 1);
        assert_eq!(listed_after(&[DBT_DEVICEREMOVECOMPLETE], SETTLE), 1);
        assert_eq!(listed_after(&[], SETTLE), 0);
        drop(window);
        assert!(FOLLOWED.with_borrow(Option::is_none));
    }
}
