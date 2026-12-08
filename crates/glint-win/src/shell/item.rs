//! Items in the shell's namespace, their names and their pictures.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use crate::gdi::Bitmap;
use std::ffi::OsString;
use std::ops::BitOr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::SIZE;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIGDN, SIGDN_FILESYSPATH, SIIGBF, SIIGBF_ICONONLY,
    SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY,
};
use windows::core::{HSTRING, Interface as _};

/// An item in the shell's namespace, such as a file, a folder or a drive.
#[derive(Clone, Debug)]
pub struct ShellItem(IShellItem);

impl ShellItem {
    /// The item at `path`.
    ///
    /// # Errors
    ///
    /// When Windows can't make an item of the path, as when nothing is there.
    pub fn from_path(path: &Path) -> Result<Self, CallError> {
        // SAFETY: the path lives until the call returns, and no bind context is passed.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>) }
            .map(Self)
            .named("SHCreateItemFromParsingName")
    }

    /// The item's path in the file system, with each folder's long name even when the item was made from a path with
    /// 8.3 names. `None` for an item outside the file system.
    #[must_use]
    pub fn file_system_path(&self) -> Option<PathBuf> {
        display_name(&self.0, SIGDN_FILESYSPATH).map(PathBuf::from)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn an_item_made_from_a_short_path_has_the_long_one() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        // Windows' setup names Program Files PROGRA~1 too, and the name stays where new files get no 8.3 names.
        let item = ShellItem::from_path(Path::new(r"C:\PROGRA~1")).expect("an item for Program Files");
        let path = item.file_system_path().expect("Program Files is in the file system");
        assert!(path.as_os_str().eq_ignore_ascii_case(r"C:\Program Files"), "{path:?}");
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
