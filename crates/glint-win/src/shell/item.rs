//! Items in the shell's namespace, their names and their pictures.

use crate::com::{CoTaskString, read_stream};
use crate::error::{CallError, Named};
use crate::gdi::Bitmap;
use crate::shell::device;
use crate::shell::id_list::IdList;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::ops::BitOr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::SIZE;
use windows::Win32::System::Com::{IBindCtx, IStream};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, BHID_Stream, IEnumShellItems, IShellItem, IShellItemImageFactory, SHCreateItemFromIDList,
    SHCreateItemFromParsingName, SHCreateItemFromRelativeName, SIGDN, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIIGBF,
    SIIGBF_ICONONLY, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
};
use windows::core::{HSTRING, Interface as _};

/// An item in the shell's namespace, such as a file, a folder or a drive.
#[derive(Clone, Debug)]
pub struct ShellItem(IShellItem);

impl ShellItem {
    /// The item at `path`, which may be on a phone or a camera ([`super::device`]).
    ///
    /// # Errors
    ///
    /// When Windows can't make an item of the path, as when nothing is there.
    pub fn from_path(path: &Path) -> Result<Self, CallError> {
        if device::is_on_device(path) {
            return device::item_at(path);
        }
        // SAFETY: the path lives until the call returns, and no bind context is passed.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>) }
            .map(Self)
            .named("SHCreateItemFromParsingName")
    }

    /// The item called `name` in this folder. Windows makes it from the folder's item without walking the folder's
    /// path down from the desktop again: in a tenth of a millisecond, where [`ShellItem::from_path`] takes two or
    /// three for a file ten folders deep.
    ///
    /// # Errors
    ///
    /// When Windows can't make an item of the name, as when nothing in the folder is called that.
    pub fn child(&self, name: &OsStr) -> Result<Self, CallError> {
        // SAFETY: the folder's item and the name live until the call returns, and no bind context is passed.
        unsafe { SHCreateItemFromRelativeName(&self.0, &HSTRING::from(name), None::<&IBindCtx>) }
            .map(Self)
            .named("SHCreateItemFromRelativeName")
    }

    /// The item that `ids` name.
    ///
    /// # Errors
    ///
    /// When Windows can't make an item of them.
    pub(crate) fn from_id_list(ids: &IdList) -> Result<Self, CallError> {
        // SAFETY: a valid ID list, which the item takes a copy of.
        unsafe { SHCreateItemFromIDList(ids.as_ptr()) }
            .map(Self)
            .named("SHCreateItemFromIDList")
    }

    /// What is in the item, a file, from its start.
    ///
    /// # Errors
    ///
    /// When the item can't be read, as a folder can't.
    pub fn contents(&self) -> Result<Contents, CallError> {
        // SAFETY: a method of the item, with no bind context and the handler's ID by reference.
        unsafe { self.0.BindToHandler(None::<&IBindCtx>, &BHID_Stream) }
            .map(Contents)
            .named("IShellItem::BindToHandler")
    }

    /// The item's path in the file system, with each folder's long name even when the item was made from a path with
    /// 8.3 names. `None` for an item outside the file system.
    #[must_use]
    pub fn file_system_path(&self) -> Option<PathBuf> {
        path_of(&self.0)
    }

    /// The item's path in the file system, or on a phone or a camera, as [`super::copy_engine::Done`] has it.
    #[must_use]
    pub fn path(&self) -> Option<PathBuf> {
        device::path_of(&self.0).or_else(|| self.file_system_path())
    }

    /// What File Explorer calls the item, in Windows' language, such as Documents.
    #[must_use]
    pub fn name(&self) -> Option<OsString> {
        display_name(&self.0, SIGDN_NORMALDISPLAY)
    }

    /// The item that this one is in. `None` for the desktop, which is in none.
    pub(crate) fn parent(&self) -> Option<Self> {
        // SAFETY: a method of a live item, which gives another.
        unsafe { self.0.GetParent() }.ok().map(Self)
    }

    /// What the first `most` items in this one are called, as the shell lists them, each with its path in the file
    /// system if it has one. None when the shell can't list it.
    pub(crate) fn listed(&self, most: usize) -> Vec<(OsString, Option<PathBuf>)> {
        let items = first_items_in(&self.0, most).unwrap_or_default();
        let called = |item: &IShellItem| Some((display_name(item, SIGDN_NORMALDISPLAY)?, path_of(item)));
        items.iter().filter_map(called).collect()
    }

    /// A picture of the item, at most `size` pixels on each side.
    ///
    /// # Errors
    ///
    /// When the item has no picture of that kind, or Windows can't make it.
    pub fn picture(&self, size: u16, kind: PictureKind) -> Result<Bitmap, CallError> {
        let factory: IShellItemImageFactory = self.0.cast().named("IUnknown::QueryInterface")?;
        let edge = i32::from(size);
        // SAFETY: a method of the item's factory, with a size and flags by value.
        let bitmap = unsafe { factory.GetImage(SIZE { cx: edge, cy: edge }, kind.0) }
            .named("IShellItemImageFactory::GetImage")?;
        // SAFETY: GetImage hands the bitmap over to the caller.
        Ok(unsafe { Bitmap::from_raw(bitmap) })
    }

    /// The item as windows-rs takes it.
    pub(crate) fn get(&self) -> &IShellItem {
        &self.0
    }
}

/// What is in a file, read through the shell, which gives it for a file outside the file system too.
#[derive(Debug)]
pub struct Contents(IStream);

impl Read for Contents {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        read_stream(&self.0, buf)
    }
}

/// Which picture of an item to ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureKind(SIIGBF);

impl PictureKind {
    /// Only what Windows' thumbnail cache has, at a smaller size when that is all it has.
    pub const IN_CACHE_ONLY: Self = Self(SIIGBF_INCACHEONLY);
    /// The item's icon, never a thumbnail.
    pub const ICON_ONLY: Self = Self(SIIGBF_ICONONLY);
    /// A thumbnail, never the item's icon.
    pub const THUMBNAIL_ONLY: Self = Self(SIIGBF_THUMBNAILONLY);
}

impl BitOr for PictureKind {
    type Output = Self;

    /// The picture that both kinds describe.
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// The name of kind `kind` that `item` has, with every unit of it, even an unpaired surrogate. `None` when the item has
/// no such name.
pub(crate) fn display_name(item: &IShellItem, kind: SIGDN) -> Option<OsString> {
    // SAFETY: a method of a live item. The name it gives is a string ending in a zero that `CoTaskMemAlloc` allocated
    // and hands over, which `CoTaskString` frees once.
    let name = unsafe { CoTaskString::new(item.GetDisplayName(kind).ok()?) };
    Some(name.to_os_string())
}

/// The path that `item` has in the file system, if it has one.
pub(crate) fn path_of(item: &IShellItem) -> Option<PathBuf> {
    display_name(item, SIGDN_FILESYSPATH).map(PathBuf::from)
}

/// The items in `folder`, as the shell lists them.
///
/// # Errors
///
/// When the shell can't list the folder.
pub(crate) fn items_in(folder: &IShellItem) -> Result<Vec<IShellItem>, CallError> {
    first_items_in(folder, usize::MAX)
}

/// The first `most` items in `folder`, or a few more, as the shell lists them.
///
/// # Errors
///
/// When the shell can't list the folder.
fn first_items_in(folder: &IShellItem, most: usize) -> Result<Vec<IShellItem>, CallError> {
    // SAFETY: a method of the item, with no bind context and the handler's ID by reference.
    let listing: IEnumShellItems =
        unsafe { folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems) }.named("IShellItem::BindToHandler")?;
    let mut items = Vec::new();
    loop {
        let mut batch: [Option<IShellItem>; 32] = Default::default();
        let mut fetched = 0u32;
        // SAFETY: `batch` goes as a slice, so `Next` fills no more than it holds, and `fetched` is a local it writes.
        unsafe { listing.Next(&mut batch, Some(&raw mut fetched)) }.named("IEnumShellItems::Next")?;
        if fetched == 0 || items.len() >= most {
            return Ok(items);
        }
        items.extend(batch.into_iter().take(fetched as usize).flatten());
    }
}

/// The path of each item in `folder`, as the shell lists them. An item without a path in the file system is left out.
///
/// # Errors
///
/// When the shell can't list the folder.
pub(crate) fn paths_in(folder: &IShellItem) -> Result<Vec<PathBuf>, CallError> {
    Ok(items_in(folder)?.iter().filter_map(path_of).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use std::os::windows::ffi::OsStringExt as _;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;

    /// `path`'s 8.3 form, or `path` itself where its volume makes no 8.3 names.
    fn short_path(path: &Path) -> PathBuf {
        let long = HSTRING::from(path.as_os_str());
        let mut short = vec![0u16; 32_768];
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; the output goes as a slice,
        // with its length.
        let len = unsafe { GetShortPathNameW(&long, Some(&mut short)) };
        let short = short
            .get(..len as usize)
            .filter(|short| !short.is_empty())
            .expect("the short path");
        PathBuf::from(OsString::from_wide(short))
    }

    #[test]
    fn an_item_made_from_a_short_path_has_the_long_one() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        // A folder of the test's own, its name too long for 8.3, by its long path, as the shell gives paths back. Where
        // its volume makes 8.3 names it has one; elsewhere its short path is the long one.
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("the temp folder exists");
        let temp = temp.to_str().expect("the temp folder's path is Unicode");
        let temp = Path::new(temp.trim_start_matches(r"\\?\"));
        let folder = temp.join(format!("glint-win a folder with a long name {}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let item = ShellItem::from_path(&short_path(&folder)).map(|item| item.file_system_path());
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        let path = item
            .expect("an item for the folder")
            .expect("the folder is in the file system");
        assert!(path.as_os_str().eq_ignore_ascii_case(folder.as_os_str()), "{path:?}");
    }

    #[test]
    fn a_folder_gives_the_paths_of_what_is_in_it() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("the temp folder exists");
        let temp = temp.to_str().expect("the temp folder's path is Unicode");
        let folder =
            Path::new(temp.trim_start_matches(r"\\?\")).join(format!("glint-win paths {}", std::process::id()));
        // More than the shell is asked for at once.
        let mut names: Vec<PathBuf> = (10..50).map(|number| folder.join(format!("file {number}"))).collect();
        names.push(folder.join("folder"));
        std::fs::create_dir_all(folder.join("folder")).expect("the folder is made");
        for file in names.iter().take(40) {
            std::fs::write(file, "").expect("the file is made");
        }
        let found = ShellItem::from_path(&folder).and_then(|item| paths_in(item.get()));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        let mut found = found.expect("the folder is listed");
        found.sort();
        assert_eq!(found, names);
    }

    #[test]
    fn a_folder_s_item_gives_the_item_of_a_file_in_it() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("the temp folder exists");
        let temp = temp.to_str().expect("the temp folder's path is Unicode");
        let folder =
            Path::new(temp.trim_start_matches(r"\\?\")).join(format!("glint-win a child {}", std::process::id()));
        let file = folder.join("a photo.jpg");
        std::fs::create_dir_all(&folder).expect("the folder is made");
        std::fs::write(&file, "").expect("the file is made");
        let item = ShellItem::from_path(&folder).expect("an item for the folder");
        let child = item
            .child(OsStr::new("a photo.jpg"))
            .map(|child| child.file_system_path());
        let whole = ShellItem::from_path(&file).map(|whole| whole.file_system_path());
        let missing = item.child(OsStr::new("no photo.jpg")).is_err();
        // Neither item keeps the folder open: it goes by another name, and what was in it is not found by the old one.
        let moved = folder.with_extension("moved");
        let renamed = std::fs::rename(&folder, &moved);
        let gone = item.child(OsStr::new("a photo.jpg")).is_err();
        std::fs::remove_dir_all(&moved).expect("the folder is removed");
        let child = child
            .expect("an item for the file")
            .expect("the file is in the file system");
        assert!(child.as_os_str().eq_ignore_ascii_case(file.as_os_str()), "{child:?}");
        assert_eq!(Some(child), whole.expect("an item for the file's path"));
        assert!(missing, "nothing in the folder is called that");
        renamed.expect("a folder whose item is held is renamed");
        assert!(gone, "the folder has another name now");
    }

    #[test]
    fn a_folder_gives_its_icon() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let item = ShellItem::from_path(&windows).expect("an item for Windows' folder");
        let icon = item.picture(32, PictureKind::ICON_ONLY).expect("the folder's icon");
        let pixels = icon.pixels(256).expect("the icon's pixels");
        assert!((1..=32).contains(&pixels.width) && (1..=32).contains(&pixels.height));
        assert_eq!(pixels.bgra.len(), pixels.width * pixels.height * 4);
    }
}
