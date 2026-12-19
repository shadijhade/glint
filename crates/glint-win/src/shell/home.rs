//! File Explorer's Home, or Quick access in Windows 10: the folders and files pinned there, and those used lately.

use crate::error::{CallError, Named};
use crate::shell::paths_in;
use std::path::PathBuf;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
use windows::core::w;

/// The path of each item that Home lists. An item without a path in the file system is left out. This takes about
/// 10 ms, and a pin on a share that doesn't answer holds nothing up.
///
/// # Errors
///
/// When the shell can't give the list, as on a thread without COM.
pub fn items() -> Result<Vec<PathBuf>, CallError> {
    // The list has no known folder's ID, only its class, which Windows 11 kept from Quick access.
    // SAFETY: the name is a literal, and no bind context is passed.
    let home: IShellItem =
        unsafe { SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None::<&IBindCtx>) }
            .named("SHCreateItemFromParsingName")?;
    paths_in(&home)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn home_gives_the_paths_of_what_it_lists() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let paths = items().expect("Home is listed");
        assert!(paths.iter().all(|path| path.is_absolute()));
    }
}
