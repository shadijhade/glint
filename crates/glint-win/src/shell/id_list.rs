//! ID lists, the shell's names for the items in its namespace.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use crate::shell::device;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{E_POINTER, HWND};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILClone, ILCombine, ILCreateFromPathW, ILFindLastID, ILIsEqual, ILIsParent, ILRemoveLastID, IShellFolder,
    IShellItem, SHBindToObject, SHGetDesktopFolder, SHGetIDListFromObject, SHGetNameFromIDList, SHParseDisplayName,
    SIGDN_FILESYSPATH,
};
use windows::core::HSTRING;

/// An ID list the shell allocated, freed when dropped.
pub(crate) struct IdList(*mut ITEMIDLIST);

// SAFETY: an ID list is a piece of memory without ties to the thread that allocated it, which any thread may free.
unsafe impl Send for IdList {}
// SAFETY: nothing writes to an ID list while more than one can read it: `InFolder::of` shortens one that it just made.
unsafe impl Sync for IdList {}

impl IdList {
    /// Takes an ID list a call allocated. `None` when it is null.
    ///
    /// # Safety
    ///
    /// `pidl` must be null, or an ID list allocated with `CoTaskMemAlloc` that nothing else frees.
    pub(crate) unsafe fn from_raw(pidl: *mut ITEMIDLIST) -> Option<IdList> {
        (!pidl.is_null()).then_some(IdList(pidl))
    }

    /// The ID list, for a call that reads it while `self` lives.
    pub(crate) fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0.cast_const()
    }

    /// The ID list of `item`, down from the desktop.
    ///
    /// # Errors
    ///
    /// When the shell has none for it.
    pub(super) fn of(item: &IShellItem) -> Result<IdList, CallError> {
        // SAFETY: a live item. A successful call gives an ID list allocated for the caller to free, or null.
        unsafe { SHGetIDListFromObject(item).and_then(|ids| IdList::filled(ids)) }.named("SHGetIDListFromObject")
    }

    /// The ID list of the item right in the folder that it is in. `None` when memory runs out.
    pub(super) fn last(&self) -> Option<IdList> {
        // SAFETY: a valid ID list, of which the last part is one too, copied into one for the caller to free (or null).
        unsafe { IdList::from_raw(ILClone(ILFindLastID(self.0))) }
    }

    /// The ID list of `inside`, which goes down from this one. `None` when memory runs out.
    pub(super) fn with(&self, inside: &IdList) -> Option<IdList> {
        // SAFETY: two valid ID lists, joined in one for the caller to free (or null).
        unsafe { IdList::from_raw(ILCombine(Some(self.0), Some(inside.0))) }
    }

    /// The ID list of `path` down from its drive, as `ILCreateFromPath` makes it, or from the desktop for what is on a
    /// phone or a camera. `None` when the shell can't find the item.
    pub(crate) fn from_path(path: &Path) -> Option<IdList> {
        if device::is_on_device(path) {
            return IdList::of(device::item_at(path).ok()?.get()).ok();
        }
        // SAFETY: the path is a NUL-terminated string that outlives the call, which returns null or an ID list for the
        // caller to free.
        unsafe { IdList::from_raw(ILCreateFromPathW(&HSTRING::from(path.as_os_str()))) }
    }

    /// Every ID list an app may ask the shell's windows for `path` by. The shell has two for a folder in the user's
    /// profile: one under the known folder it is in (Documents, Downloads, the profile itself), and one down from
    /// its drive. Its window list holds them for different folders (`ILIsEqual`), so a stand-in under one isn't
    /// found by an app that asks with the other, and which one an app asks with is up to how it parsed the path:
    /// `SHParseDisplayName` and shell items give the first, `ILCreateFromPath` and the desktop folder's
    /// `ParseDisplayName` (Chromium and Electron, so Obsidian and VS Code) the second. Elsewhere the two are one.
    ///
    /// # Errors
    ///
    /// When the shell can't parse `path` either way.
    pub(crate) fn names(path: &Path) -> Result<Vec<IdList>, CallError> {
        match (IdList::parse(path), IdList::parse_plain(path)) {
            (Ok(known), Ok(plain)) if known.same(&plain) => Ok(vec![known]),
            (Ok(known), Ok(plain)) => Ok(vec![known, plain]),
            (Ok(one), Err(_)) | (Err(_), Ok(one)) => Ok(vec![one]),
            (Err(e), Err(_)) => Err(e),
        }
    }

    /// The ID list of `path` as the shell names it: under the known folder it is in, when it is in one.
    ///
    /// # Errors
    ///
    /// When the shell can't parse `path`, or find it on its phone or camera.
    pub(crate) fn parse(path: &Path) -> Result<IdList, CallError> {
        if device::is_on_device(path) {
            return IdList::of(device::item_at(path)?.get());
        }
        let name = HSTRING::from(path.as_os_str());
        let mut pidl = std::ptr::null_mut();
        // SAFETY: the name is a NUL-terminated string that outlives the call; `pidl` is a local the call fills with
        // an ID list that `IdList` frees.
        unsafe { SHParseDisplayName(&name, None::<&IBindCtx>, &raw mut pidl, 0, None) }
            .and_then(|()| {
                // SAFETY: a successful call leaves `pidl` null or an ID list allocated for the caller to free.
                unsafe { IdList::filled(pidl) }
            })
            .named("SHParseDisplayName")
    }

    /// The ID list of `path` down from its drive: the desktop folder parses it, which names no known folder unless
    /// asked to (`STR_PARSE_TRANSLATE_ALIASES`).
    ///
    /// # Errors
    ///
    /// When the desktop folder can't parse `path`.
    fn parse_plain(path: &Path) -> Result<IdList, CallError> {
        // SAFETY: no arguments.
        let desktop = unsafe { SHGetDesktopFolder() }.named("SHGetDesktopFolder")?;
        IdList::parse_in(&desktop, path.as_os_str())
    }

    /// The ID list down from `folder` of what `folder` calls `name`.
    ///
    /// # Errors
    ///
    /// When `folder` can't parse `name`.
    fn parse_in(folder: &IShellFolder, name: &OsStr) -> Result<IdList, CallError> {
        let name = HSTRING::from(name);
        let mut pidl = std::ptr::null_mut();
        // SAFETY: the name is a NUL-terminated string that outlives the call; `pidl` is a local the call fills with
        // an ID list that `IdList` frees; no window, bind context, count of parsed characters or attributes.
        unsafe {
            folder.ParseDisplayName(
                HWND::default(),
                None::<&IBindCtx>,
                &name,
                None,
                &raw mut pidl,
                std::ptr::null_mut(),
            )
        }
        .and_then(|()| {
            // SAFETY: a successful call leaves `pidl` null or an ID list allocated for the caller to free.
            unsafe { IdList::filled(pidl) }
        })
        .named("IShellFolder::ParseDisplayName")
    }

    /// Takes the ID list a call filled in, or fails with `E_POINTER` when the call left it null.
    ///
    /// # Safety
    ///
    /// `pidl` must be null, or an ID list allocated with `CoTaskMemAlloc` that nothing else frees.
    ///
    /// # Errors
    ///
    /// When `pidl` is null.
    unsafe fn filled(pidl: *mut ITEMIDLIST) -> windows::core::Result<IdList> {
        // SAFETY: the caller says the pointer is null or an allocated ID list that nothing else frees.
        unsafe { IdList::from_raw(pidl) }.ok_or_else(|| E_POINTER.into())
    }

    /// Whether the shell holds the two for one item, as its window list compares the folders it is asked for.
    pub(super) fn same(&self, other: &IdList) -> bool {
        // SAFETY: two valid ID lists.
        unsafe { ILIsEqual(self.0, other.0) }.as_bool()
    }

    /// Whether what `other` names is right in the folder that this one names.
    pub(crate) fn is_parent_of(&self, other: &IdList) -> bool {
        // SAFETY: two valid ID lists.
        unsafe { ILIsParent(self.0, other.0, true) }.as_bool()
    }

    /// Its path on disk.
    pub(crate) fn path(&self) -> Option<PathBuf> {
        // SAFETY: a valid ID list.
        let name = unsafe { SHGetNameFromIDList(self.0, SIGDN_FILESYSPATH) }.ok()?;
        // SAFETY: SHGetNameFromIDList allocates the string with CoTaskMemAlloc, for the caller to free.
        let name = unsafe { CoTaskString::new(name) };
        Some(name.to_os_string().into())
    }
}

impl Drop for IdList {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell with CoTaskMemAlloc (or null), freed once.
        unsafe { CoTaskMemFree(Some(self.0.cast_const().cast())) };
    }
}

/// A folder that is looked up once for many of its items: [`IdList::from_path`] goes down from the drive for each, and
/// for hundreds of files a person waits for that.
pub(super) struct InFolder {
    list: IdList,
    folder: IShellFolder,
}

impl InFolder {
    /// The folder that `item` is in. `None` when the shell can't open it.
    pub(super) fn of(item: &IdList) -> Option<Self> {
        // SAFETY: a valid ID list, copied into one for the caller to free (or null).
        let list = unsafe { IdList::from_raw(ILClone(item.0)) }?;
        // SAFETY: the copy, which nothing else reads or writes.
        if !unsafe { ILRemoveLastID(Some(list.0)) }.as_bool() {
            return None;
        }
        // SAFETY: a valid ID list down from the desktop, which is what no folder means, and no bind context.
        let folder = unsafe { SHBindToObject(None::<&IShellFolder>, list.0, None::<&IBindCtx>) }.ok()?;
        Some(Self { list, folder })
    }

    /// The ID list of the item called `name` in it, down from its drive. `None` when the folder doesn't know it.
    pub(super) fn item(&self, name: &OsStr) -> Option<IdList> {
        self.list.with(&IdList::parse_in(&self.folder, name).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    /// The names a folder is registered under are the folder's own, each once, and every way an app parses the
    /// folder's path gives one of them, which is how the shell's windows are found. Windows' own folder has one;
    /// a folder in the user's profile has two wherever the shell names it under a known folder.
    #[test]
    fn a_folder_is_named_once_by_each_of_its_id_lists() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        assert_eq!(IdList::names(&windows).expect("Windows' folder parses").len(), 1);

        let profile = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE is set"));
        for folder in [windows, profile] {
            let shown = folder.display();
            let names = IdList::names(&folder).expect("the folder parses");
            assert!((1..=2).contains(&names.len()), "{shown}");
            let paths: Vec<PathBuf> = names.iter().map(|name| name.path().expect("a path on disk")).collect();
            assert!(
                paths.iter().all(|path| path.as_os_str().eq_ignore_ascii_case(&folder)),
                "{shown}: {paths:?}"
            );
            if let [known, plain] = names.as_slice() {
                assert!(!known.same(plain), "{shown}");
            }
            // As apps come by the ID list they ask with: `SHParseDisplayName`, the desktop folder's
            // `ParseDisplayName` (Chromium, Electron), `ILCreateFromPath` (most others).
            let created = IdList::from_path(&folder).expect("the shell finds the folder");
            let asked = [
                (
                    "SHParseDisplayName",
                    IdList::parse(&folder).expect("the shell parses it"),
                ),
                (
                    "ParseDisplayName",
                    IdList::parse_plain(&folder).expect("the desktop folder parses it"),
                ),
                ("ILCreateFromPath", created),
            ];
            for (how, with) in &asked {
                assert!(names.iter().any(|name| name.same(with)), "{shown} by {how}");
            }
        }

        assert!(IdList::names(Path::new(r"C:\no-such-folder-here\at-all")).is_err());
    }

    #[test]
    fn a_folder_is_the_parent_of_what_is_right_in_it() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let ids = |path: &Path| IdList::parse(path).expect("the folder parses");
        let (folder, system) = (ids(&windows), windows.join("System32"));
        assert!(folder.is_parent_of(&ids(&system)));
        assert!(!folder.is_parent_of(&ids(&system.join("drivers"))));
        assert!(!folder.is_parent_of(&folder));
        assert!(!ids(&system).is_parent_of(&folder));
    }

    /// A call that succeeded but left no ID list is an error, not an empty one.
    #[test]
    fn a_call_that_left_no_id_list_is_an_error() {
        // SAFETY: null is allowed, and there is no ID list to free.
        let error = unsafe { IdList::filled(std::ptr::null_mut()) }
            .err()
            .map(|error| error.code());
        assert_eq!(error, Some(E_POINTER));
    }

    /// Windows allows an unpaired surrogate in a name, which a path keeps.
    #[test]
    fn a_name_that_isnt_valid_unicode_comes_back_whole() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let dir = std::env::temp_dir().join(format!("glint-win-id-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        let name = OsString::from_wide(&[u16::from(b'a'), 0xD800, u16::from(b'b')]);
        let file = dir.join(&name);
        std::fs::write(&file, "hi").expect("a file with the name");
        let path = IdList::parse_plain(&file).map(|id_list| id_list.path());
        let _ = std::fs::remove_dir_all(&dir);
        let path = path.expect("the desktop folder parses the path");
        assert_eq!(path.as_deref().and_then(Path::file_name), Some(name.as_os_str()));
    }
}
