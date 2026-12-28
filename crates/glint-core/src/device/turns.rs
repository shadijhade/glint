//! Whose turn it is at a device. It does one transfer at a time and refuses the second: a preview that is read during a
//! copy fails, and of two copies one stops with a question. So Glint's own wait for each other.

use super::name_of;
use glint_win::shell::device::is_on_device;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// What a device is held for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum For {
    /// A preview, which is over soon.
    Preview,
    /// A thumbnail, which lets all others go first.
    Thumbnail,
    /// A copy, which can take minutes and ask a question meanwhile.
    Copy,
}

/// A device, which is held for one transfer at a time.
#[derive(Default)]
struct Device {
    held: Mutex<Held>,
    /// Told whenever it is let go.
    free: Condvar,
}

#[derive(Default)]
struct Held {
    /// What for, while it is.
    by: Option<For>,
    /// How many previews and copies wait for it.
    waiting: usize,
}

/// Holds a device until it is dropped.
pub(super) struct Turn(&'static Device);

impl Device {
    /// The device that is called `name`, in lower case. There are a few in the life of the app, which stay.
    fn of(name: OsString) -> &'static Self {
        static DEVICES: Mutex<BTreeMap<OsString, &'static Device>> = Mutex::new(BTreeMap::new());
        let mut devices = DEVICES.lock().unwrap_or_else(PoisonError::into_inner);
        devices.entry(name).or_insert_with(|| Box::leak(Box::default()))
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until it is free, and holds it. None for a thumbnail while there is a copy, which it doesn't wait for.
    fn hold(&'static self, what_for: For) -> Option<Turn> {
        let mut held = self.held();
        if what_for == For::Thumbnail {
            let is_taken = |held: &mut Held| held.by.is_some_and(|by| by != For::Copy) || held.waiting > 0;
            held = self
                .free
                .wait_while(held, is_taken)
                .unwrap_or_else(PoisonError::into_inner);
            if held.by.is_some() {
                return None;
            }
        } else {
            held.waiting += 1;
            held = (self.free.wait_while(held, |held| held.by.is_some())).unwrap_or_else(PoisonError::into_inner);
            held.waiting -= 1;
        }
        held.by = Some(what_for);
        Some(Turn(self))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.held().by = None;
        self.0.free.notify_all();
    }
}

/// Waits until the devices that `paths` are on are free, and holds them. None for a thumbnail while there is a copy.
pub(super) fn turns<'a>(paths: impl IntoIterator<Item = &'a Path>, what_for: For) -> Option<Vec<Turn>> {
    let on_devices = paths.into_iter().filter(|path| is_on_device(path));
    // In one order, as two would wait for each other's otherwise.
    let devices: BTreeSet<OsString> = on_devices.filter_map(name_of).collect();
    devices
        .into_iter()
        .map(|name| Device::of(name).hold(what_for))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_thumbnail_waits_for_a_preview_and_not_for_a_copy() {
        let photo = Path::new(r"shell:Devices\Turns 1\DCIM\a.jpg");
        let other = Path::new(r"shell:Devices\Turns 2\DCIM\a.jpg");
        let hold = |path, what_for| turns([path], what_for);
        let copy = turns([photo, Path::new(r"C:\a.jpg")], For::Copy);
        assert_eq!(copy.as_ref().map(Vec::len), Some(1), "the disk isn't held");
        assert!(hold(photo, For::Thumbnail).is_none());
        assert!(hold(other, For::Thumbnail).is_some(), "each device by itself");
        drop(copy);

        let preview = hold(photo, For::Preview);
        let (tell, told) = channel();
        std::thread::spawn(move || tell.send(hold(photo, For::Thumbnail).is_some()));
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err(), "it waits");
        drop(preview);
        assert_eq!(told.recv_timeout(Duration::from_secs(10)), Ok(true));
    }
}
