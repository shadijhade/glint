use super::Entry;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic,
    FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, GetFileAttributesExW, GetFileExInfoStandard,
    WIN32_FILE_ATTRIBUTE_DATA, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

/// `path` as Windows' wide calls take it, NUL-terminated. Paths past `MAX_PATH` only work with the \\?\ prefix (the
/// app isn't long-path aware), so those get it.
pub fn wide(path: &Path) -> Vec<u16> {
    let starts_with =
        |units: &[u16], prefix: &str| prefix.encode_utf16().enumerate().all(|(i, u)| units.get(i) == Some(&u));
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    let mut wide: Vec<u16> = if units.len() < 248 || starts_with(&units, r"\\?\") {
        units
    } else if starts_with(&units, r"\\") {
        r"\\?\UNC".encode_utf16().chain(units.into_iter().skip(1)).collect()
    } else {
        r"\\?\".encode_utf16().chain(units).collect()
    };
    wide.push(0);
    wide
}

pub fn io_error(e: &windows::core::Error) -> io::Error {
    let code = e.code().0.cast_unsigned();
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF).cast_signed())
    } else {
        io::Error::other(e.message())
    }
}

fn unix_ms(time: FILETIME) -> i64 {
    let ticks = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    if ticks == 0 {
        0
    } else {
        (ticks / 10_000).cast_signed() - 11_644_473_600_000
    }
}

fn entry(name: OsString, attrs: u32, size_high: u32, size_low: u32, modified: FILETIME) -> Entry {
    let dir = attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let size = if dir {
        0
    } else {
        (u64::from(size_high) << 32) | u64::from(size_low)
    };
    Entry {
        name,
        path: None,
        dir,
        size,
        modified: unix_ms(modified),
        attrs,
    }
}

/// Glint's attributes for cloud files (OneDrive's, Dropbox's…), in bits Windows doesn't use: one that's
/// synced (a placeholder, or a file in a synced folder that's on its way), and one that isn't in sync
/// yet (changed here, or never uploaded). glint-model's `entries::attr` has them too.
pub const CLOUD: u32 = 0x0080_0000;
pub const CLOUD_PENDING: u32 = 0x0100_0000;

/// What tells cloud files' states (Windows 10 1709 and later), found once: a thread's placeholder
/// mode, and a placeholder's state from its attributes and reparse tag.
struct Placeholders {
    set_mode: unsafe extern "system" fn(i8) -> i8,
    state: unsafe extern "system" fn(u32, u32) -> u32,
}

type Found = unsafe extern "system" fn() -> isize;

static PLACEHOLDERS: std::sync::LazyLock<Option<Placeholders>> = std::sync::LazyLock::new(|| {
    // SAFETY: the two functions are looked up by their documented names in system DLLs that stay loaded for the life of
    // the process, and each is cast to its documented signature: `CHAR RtlSetThreadPlaceholderCompatibilityMode(CHAR)`
    // and `CF_PLACEHOLDER_STATE CfGetPlaceholderStateFromAttributeTag(DWORD, DWORD)`.
    unsafe {
        use windows::Win32::System::LibraryLoader::{
            GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        };
        use windows::core::{s, w};
        let set_mode = GetProcAddress(
            GetModuleHandleW(w!("ntdll.dll")).ok()?,
            s!("RtlSetThreadPlaceholderCompatibilityMode"),
        )?;
        let state = GetProcAddress(
            LoadLibraryExW(w!("cldapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?,
            s!("CfGetPlaceholderStateFromAttributeTag"),
        )?;
        Some(Placeholders {
            set_mode: std::mem::transmute::<Found, unsafe extern "system" fn(i8) -> i8>(set_mode),
            state: std::mem::transmute::<Found, unsafe extern "system" fn(u32, u32) -> u32>(state),
        })
    }
});

/// Windows hides cloud files' placeholders from a program unless its thread asks to see them (so that
/// they look like plain files): this thread sees them until this is dropped.
struct Exposed(Option<i8>);

impl Exposed {
    fn new() -> Self {
        const PHCM_EXPOSE_PLACEHOLDERS: i8 = 2;
        Exposed(
            PLACEHOLDERS
                .as_ref()
                // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in
                // `PLACEHOLDERS`; it takes the mode by value.
                .map(|p| unsafe { (p.set_mode)(PHCM_EXPOSE_PLACEHOLDERS) })
                .filter(|&before| before >= 0),
        )
    }
}

impl Drop for Exposed {
    fn drop(&mut self) {
        if let (Some(p), Some(before)) = (PLACEHOLDERS.as_ref(), self.0) {
            // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in `PLACEHOLDERS`;
            // it takes the mode by value.
            unsafe { (p.set_mode)(before) };
        }
    }
}

/// A search handle from `FindFirstFileExW`, closed with `FindClose` when it is dropped.
struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from `FindFirstFileExW` (that is the only way to make this guard) and is closed
        // once, here.
        unsafe {
            let _ = FindClose(self.0);
        }
    }
}

/// A listed item's attributes as Windows shows them to everyone else: a cloud file's placeholder
/// without its reparse point (nor offline and sparse, which only the placeholder is), with CLOUD, and
/// `CLOUD_PENDING` when it isn't in sync.
fn shown(attrs: u32, tag: u32) -> u32 {
    const REPARSE_POINT: u32 = 0x400;
    const PLACEHOLDER_ONLY: u32 = 0x1000 | REPARSE_POINT | 0x200;
    // IO_REPARSE_TAG_CLOUD, and _1 to _F in its 0xF000 bits.
    const CLOUD_TAG: u32 = 0x9000_001A;
    const IN_SYNC: u32 = 0x8;
    let Some(p) = PLACEHOLDERS
        .as_ref()
        .filter(|_| attrs & REPARSE_POINT != 0 && tag & 0xFFFF_0FFF == CLOUD_TAG)
    else {
        return attrs;
    };
    // SAFETY: the pointer is `CfGetPlaceholderStateFromAttributeTag`, found and typed in `PLACEHOLDERS`; it takes
    // two numbers and reads no memory of ours.
    let state = unsafe { (p.state)(attrs, tag) };
    let attrs = (attrs & !PLACEHOLDER_ONLY) | CLOUD;
    if state & IN_SYNC == 0 {
        attrs | CLOUD_PENDING
    } else {
        attrs
    }
}

/// In a synced folder (where anything is a placeholder), a file or folder that isn't one yet is on its
/// way: pending, as File Explorer shows it. Hidden system files (desktop.ini) never sync.
fn mark_pending(entries: &mut [Entry]) {
    const HIDDEN_SYSTEM: u32 = 0x2 | 0x4;
    if entries.iter().any(|e| e.attrs & CLOUD != 0) {
        for e in entries.iter_mut().filter(|e| e.attrs & (CLOUD | HIDDEN_SYSTEM) == 0) {
            e.attrs |= CLOUD | CLOUD_PENDING;
        }
    }
}

/// A name from the UTF-16 units Windows lists it in, every unit kept: a name may hold an unpaired surrogate, which
/// a `String` can't. Nearly every name is ASCII, and its units are its bytes: those are copied as they are, without
/// decoding each unit as a character. Other names are decoded as text, which `String::from_utf16` does faster than
/// `OsString::from_wide`, and only a name with an unpaired surrogate is read unit by unit.
pub(super) fn name_of(units: &[u16]) -> OsString {
    if units.iter().all(|&unit| unit < 0x80) {
        // `unit < 0x80` above, so the low byte is all of it.
        let bytes: Vec<u8> = units.iter().map(|&unit| unit.to_le_bytes()[0]).collect();
        // SAFETY: every byte is below 0x80, so the bytes are valid UTF-8.
        OsString::from(unsafe { String::from_utf8_unchecked(bytes) })
    } else {
        String::from_utf16(units).map_or_else(|_| OsString::from_wide(units), OsString::from)
    }
}

/// `FindFirstFileExW` with `FindExInfoBasic` (no 8.3 names) and `LARGE_FETCH`: 20–35% faster than `std::fs::read_dir`.
/// Cloud files come with their states (`shown`).
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub fn read_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    let pattern = wide(&dir.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    let exposed = Exposed::new();
    // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
    // structure `FindExInfoBasic` fills.
    let found = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let handle = match found {
        Ok(handle) => FindHandle(handle),
        // Drive roots have no "." and ".." entries, so an empty one finds nothing at all.
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && dir.is_dir() => return Ok(Vec::new()),
        Err(e) => return Err(io_error(&e)),
    };
    let mut entries = Vec::new();
    let result = loop {
        let len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = name_of(&data.cFileName[..len]);
        if name != "." && name != ".." {
            entries.push(entry(
                name,
                shown(data.dwFileAttributes, data.dwReserved0),
                data.nFileSizeHigh,
                data.nFileSizeLow,
                data.ftLastWriteTime,
            ));
        }
        // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
        if let Err(e) = unsafe { FindNextFileW(handle.0, &raw mut data) } {
            break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                Ok(())
            } else {
                Err(io_error(&e))
            };
        }
    };
    drop(handle);
    drop(exposed);
    mark_pending(&mut entries);
    result.map(|()| entries)
}

/// Counts folders, files, and total bytes in `dir` without allocating filenames or cloud-state queries.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub fn count_dir_raw(dir: &Path) -> io::Result<super::DirCounts> {
    let pattern = wide(&dir.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
    // structure `FindExInfoBasic` fills.
    let found = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let handle = match found {
        Ok(handle) => FindHandle(handle),
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && dir.is_dir() => {
            return Ok(super::DirCounts::default());
        }
        Err(e) => return Err(io_error(&e)),
    };
    let mut counts = super::DirCounts::default();
    let result = loop {
        let c0 = data.cFileName[0];
        let dot = (c0 == u16::from(b'.') && data.cFileName[1] == 0)
            || (c0 == u16::from(b'.') && data.cFileName[1] == u16::from(b'.') && data.cFileName[2] == 0);
        if !dot {
            let is_dir = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
            let size = if is_dir {
                0
            } else {
                (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)
            };
            counts.add(is_dir, size);
        }
        // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
        if let Err(e) = unsafe { FindNextFileW(handle.0, &raw mut data) } {
            break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                Ok(())
            } else {
                Err(io_error(&e))
            };
        }
    };
    drop(handle);
    result.map(|()| counts)
}

/// Lists only subdirectories of `dir`, skipping UTF-16 filename allocation for all files and hidden entries.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub fn read_subdirs(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    use windows::Win32::Storage::FileSystem::FindExSearchLimitToDirectories;
    let pattern = wide(&dir.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
    // structure `FindExInfoBasic` fills.
    let found = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchLimitToDirectories,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let handle = match found {
        Ok(handle) => FindHandle(handle),
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && dir.is_dir() => return Ok(Vec::new()),
        Err(e) => return Err(io_error(&e)),
    };
    let mut entries = Vec::new();
    let result = loop {
        let attrs = data.dwFileAttributes;
        if attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && (hidden || attrs & 0x6 == 0) {
            let c0 = data.cFileName[0];
            let dot = (c0 == u16::from(b'.') && data.cFileName[1] == 0)
                || (c0 == u16::from(b'.') && data.cFileName[1] == u16::from(b'.') && data.cFileName[2] == 0);
            if !dot {
                let len = data
                    .cFileName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(data.cFileName.len());
                let name = name_of(&data.cFileName[..len]);
                entries.push(entry(name, attrs, 0, 0, data.ftLastWriteTime));
            }
        }
        // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
        if let Err(e) = unsafe { FindNextFileW(handle.0, &raw mut data) } {
            break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                Ok(())
            } else {
                Err(io_error(&e))
            };
        }
    };
    drop(handle);
    result.map(|()| entries)
}

/// Whether `dir` has a folder in it (a hidden or system one only when `hidden`), from its first 512
/// entries: None when those are all files, or it can't be listed.
#[must_use]
pub fn has_subfolder(dir: &Path, hidden: bool) -> Option<bool> {
    use windows::Win32::Storage::FileSystem::FindExSearchLimitToDirectories;
    let pattern = wide(&dir.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
    // structure `FindExInfoBasic` fills.
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchLimitToDirectories,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let handle = match handle {
        Ok(handle) => FindHandle(handle),
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Some(false),
        Err(_) => return None,
    };
    let mut found = None;
    for _ in 0..512 {
        let len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = &data.cFileName[..len];
        let dot = name == [u16::from(b'.')] || name == [u16::from(b'.'), u16::from(b'.')];
        if !dot
            && data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
            && (hidden || data.dwFileAttributes & 0x6 == 0)
        {
            found = Some(true);
            break;
        }
        // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
        if unsafe { FindNextFileW(handle.0, &raw mut data) }.is_err() {
            found = Some(false);
            break;
        }
    }
    drop(handle);
    found
}

/// Whether `read_dir` can list `dir`, from its first entry only, and why not.
///
/// # Errors
///
/// When `dir` can't be opened or its first entry can't be read.
pub fn probe(dir: &Path) -> io::Result<()> {
    let pattern = wide(&dir.join("*"));
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
    // structure `FindExInfoBasic` fills.
    let found = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&raw mut data).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_FLAGS::default(),
        )
    };
    match found {
        Ok(handle) => {
            drop(FindHandle(handle));
            Ok(())
        }
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && dir.is_dir() => Ok(()),
        Err(e) => Err(io_error(&e)),
    }
}

/// Metadata without opening the file (`GetFileAttributesExW`), so it's cheap and never triggers a cloud download.
#[must_use]
pub fn stat(path: &Path) -> Option<Entry> {
    stat_sized(path).map(|(entry, _)| entry)
}

/// `stat`, and the size Windows gives the item itself: for a folder, which `stat` sizes as 0, its own
/// entry (its index of names: none for the smallest on NTFS, 4 KB and up for the rest).
#[must_use]
pub fn stat_sized(path: &Path) -> Option<(Entry, u64)> {
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    let wide = wide(path);
    // SAFETY: `wide` is NUL-terminated and outlives the call; `data` is a `WIN32_FILE_ATTRIBUTE_DATA`, the
    // structure `GetFileExInfoStandard` fills.
    unsafe { GetFileAttributesExW(PCWSTR(wide.as_ptr()), GetFileExInfoStandard, (&raw mut data).cast()) }.ok()?;
    let size = (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow);
    Some((
        entry(
            OsString::new(),
            data.dwFileAttributes,
            data.nFileSizeHigh,
            data.nFileSizeLow,
            data.ftLastWriteTime,
        ),
        size,
    ))
}
