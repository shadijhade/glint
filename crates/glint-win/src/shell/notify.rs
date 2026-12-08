//! Telling the shell about changes it doesn't watch for.

use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

/// Tells File Explorer that file associations changed.
pub fn associations_changed() {
    // SAFETY: with `SHCNE_ASSOCCHANGED` the call takes no items, and both are null.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
