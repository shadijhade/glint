//! A menu of the shell's that a test plays: its items are the test's, and so is what comes of running one. Windows draws
//! it as any other, so a test that shows it does so where nobody sees it
//! ([`leave_the_screen`](crate::desktop::leave_the_screen)).

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::ContextMenu;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, S_OK};
use windows::Win32::UI::Shell::{CMINVOKECOMMANDINFO, GCS_VERBW, IContextMenu, IContextMenu_Impl};
use windows::Win32::UI::WindowsAndMessaging::{HMENU, InsertMenuW, MF_BYPOSITION, MF_STRING};
use windows::core::{HRESULT, HSTRING, PSTR, Result, implement};

/// An item of a played menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    /// What it says.
    pub name: &'static str,
    /// Its verb, as the shell names it in every language. Empty when it has none.
    pub verb: &'static str,
}

/// A menu of `items`. Each one that runs is told to `ran` by its name, and fails when it is called "Fails".
#[must_use]
pub fn menu(items: &[Item], ran: Sender<&'static str>) -> ContextMenu {
    let played = Played {
        items: items.to_vec(),
        ran,
    };
    ContextMenu {
        handler: played.into(),
        folder: None,
    }
}

#[implement(IContextMenu)]
struct Played {
    items: Vec<Item>,
    ran: Sender<&'static str>,
}

impl IContextMenu_Impl for Played_Impl {
    fn QueryContextMenu(&self, menu: HMENU, at: u32, first: u32, _last: u32, _flags: u32) -> HRESULT {
        let mut count: u16 = 0;
        for item in &self.items {
            let offset = u32::from(count);
            // SAFETY: the menu is the caller's, which keeps it while it fills it, and the text lives until the call
            // returns.
            let added = unsafe {
                InsertMenuW(
                    menu,
                    at + offset,
                    MF_BYPOSITION | MF_STRING,
                    (first + offset) as usize,
                    &HSTRING::from(item.name),
                )
            };
            if let Err(error) = added {
                return error.code();
            }
            count += 1;
        }
        // A success that says how many ids were used, as the method's documentation asks.
        HRESULT(S_OK.0 | i32::from(count))
    }

    fn InvokeCommand(&self, info: *const CMINVOKECOMMANDINFO) -> Result<()> {
        // SAFETY: the caller's structure, which lives until this returns.
        let verb = unsafe { info.as_ref() }.ok_or(E_INVALIDARG)?.lpVerb;
        // The item's offset, as a number where a verb's name could be.
        let item = self.items.get(verb.0.addr()).ok_or(E_INVALIDARG)?;
        // The test may have all it wanted.
        let _ = self.ran.send(item.name);
        if item.name == "Fails" {
            Err(E_NOTIMPL.into())
        } else {
            Ok(())
        }
    }

    fn GetCommandString(&self, item: usize, kind: u32, _: *const u32, name: PSTR, room: u32) -> Result<()> {
        let verb = self.items.get(item).ok_or(E_INVALIDARG)?.verb;
        if kind != GCS_VERBW || verb.is_empty() || verb.len() >= room as usize {
            return Err(E_NOTIMPL.into());
        }
        let text: Vec<u8> = verb.encode_utf16().chain([0]).flat_map(u16::to_ne_bytes).collect();
        // SAFETY: for this kind the caller's buffer holds `room` UTF-16 units, at least as many as the verb, which is
        // ASCII, has with its zero, and it is none of this function's memory.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), name.0, text.len()) };
        Ok(())
    }
}
