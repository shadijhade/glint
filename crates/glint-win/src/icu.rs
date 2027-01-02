//! ICU, which knows languages, the order of words and the names of servers as browsers do. Windows has it in `icuuc.dll` and
//! `icuin.dll` since Windows 10 1703, and in `icu.dll` too since 1903. Its functions are looked up when first needed rather
//! than linked.

use crate::com;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCSTR, PCWSTR, w};

/// A function that was found. Whoever asked for it casts it to its documented signature, by C's calling convention.
pub(crate) type Found = unsafe extern "system" fn() -> isize;

/// Which of the two older DLLs has a function.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Older {
    /// Languages and the names of servers.
    Common,
    /// The order of words, and dates.
    Words,
}

impl Older {
    pub(crate) const fn dll(self) -> PCWSTR {
        match self {
            Self::Common => w!("icuuc.dll"),
            Self::Words => w!("icuin.dll"),
        }
    }
}

/// ICU's function called `name`. Its DLL stays loaded for the life of the process.
pub(crate) fn function(name: PCSTR, older: Older) -> Option<Found> {
    function_in(w!("icu.dll"), name).or_else(|| {
        // The older DLLs need COM in the thread that calls them.
        com::mta();
        function_in(older.dll(), name)
    })
}

/// The same, out of the one `dll`.
pub(crate) fn function_in(dll: PCWSTR, name: PCSTR) -> Option<Found> {
    // SAFETY: both names are literals of this crate that end in a zero. The DLL is one of Windows' own, and nothing unloads it.
    unsafe {
        let dll = LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(dll, name)
    }
}
