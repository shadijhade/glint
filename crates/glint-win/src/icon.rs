//! Icons that Windows loads once and shares, and icons drawn here or shown for a file type, which are destroyed when
//! dropped, and their pixels.

use crate::error::{CallError, Named};
use crate::gdi::{Bitmap, Coverage, Pixels, Surface};
use crate::text::wide;
use glint_num::size_u32;
use std::ffi::{OsStr, c_void};
use std::rc::Rc;
use windows::Win32::Foundation::{MAX_PATH, S_OK};
use windows::Win32::Graphics::Gdi::CreateBitmap;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    PathParseIconLocationW, SHDefExtractIconW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    SHGetFileInfoW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetIconInfo, GetSystemMetrics, HICON, ICONINFO, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR,
    LR_SHARED, LoadIconW, LoadImageW, SM_CXSMICON, SM_CYSMICON,
};
use windows::core::{HSTRING, Owned, PCWSTR, PWSTR};

/// The longest side of an icon, in pixels.
const LARGEST_ICON: u32 = 256;

/// An icon that Windows loads once and keeps for the rest of the run, so it is never destroyed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedIcon(isize);

impl SharedIcon {
    /// Icon resource `id` of this program's file, at the size of a small icon.
    ///
    /// # Errors
    ///
    /// When the file has no such icon.
    pub fn small_resource(id: u16) -> Result<Self, CallError> {
        // SAFETY: no arguments. The handle of the program's own module is never released.
        let module = unsafe { GetModuleHandleW(None) }.named("GetModuleHandleW")?;
        // SAFETY: the resource's id stands in for its name, as Windows allows (MAKEINTRESOURCE). With LR_SHARED,
        // Windows keeps the icon, which is never destroyed.
        let icon = unsafe {
            LoadImageW(
                Some(module.into()),
                PCWSTR(std::ptr::without_provenance(usize::from(id))),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR | LR_SHARED,
            )
        }
        .named("LoadImageW")?;
        Ok(Self(icon.0 as isize))
    }

    /// Windows' stock icon for a program.
    ///
    /// # Errors
    ///
    /// When Windows won't load it.
    pub fn application() -> Result<Self, CallError> {
        // SAFETY: a stock icon, which Windows shares and never needs released.
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.named("LoadIconW")?;
        Ok(Self(icon.0 as isize))
    }

    /// The icon as windows-rs takes it.
    pub(crate) fn get(self) -> HICON {
        HICON(self.0 as *mut c_void)
    }
}

/// An icon made here or shown for a file type, destroyed when the last copy is dropped.
#[derive(Clone, Debug)]
pub struct Icon(Rc<Owned<HICON>>);

impl Icon {
    /// An icon of one color, `color` (0xRRGGBB), as opaque in each pixel as `coverage` says.
    ///
    /// # Errors
    ///
    /// When GDI can't make the icon or its bitmaps.
    pub fn tinted(coverage: &Coverage, color: u32) -> Result<Self, CallError> {
        let [blue, green, red, _] = color.to_le_bytes();
        let size = i32::from(coverage.size());
        let mut colors = Surface::new(coverage.size())?;
        for (pixel, &alpha) in colors
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(coverage.alpha())
        {
            *pixel = [blue, green, red, alpha];
        }
        // SAFETY: plain values. Without bits the mask's pixels are undefined, and an icon with an alpha channel doesn't
        // read them.
        let mask = unsafe { CreateBitmap(size, size, 1, 1, None) };
        if mask.is_invalid() {
            return Err(CallError::last("CreateBitmap"));
        }
        // SAFETY: a bitmap just made, which nothing else owns or deletes.
        let mask = unsafe { Owned::new(mask) };
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: *mask,
            hbmColor: colors.bitmap(),
            ..Default::default()
        };
        // SAFETY: the record and both bitmaps are alive for the call, which copies the bitmaps.
        let icon = unsafe { CreateIconIndirect(&raw const info) }.named("CreateIconIndirect")?;
        // SAFETY: an icon just made, which nothing else owns or destroys.
        Ok(Self(Rc::new(unsafe { Owned::new(icon) })))
    }

    /// The large icon File Explorer shows for files with the extension `extension`, such as `.docx`. `None` when
    /// Windows has none.
    #[must_use]
    pub fn of_file_type(extension: &OsStr) -> Option<Self> {
        let mut info = SHFILEINFOW::default();
        // SAFETY: the extension is a NUL-terminated `HSTRING` that lives until the call returns; `info` is a local of
        // the size passed.
        let found = unsafe {
            SHGetFileInfoW(
                &HSTRING::from(extension),
                FILE_ATTRIBUTE_NORMAL,
                Some(&raw mut info),
                size_u32::<SHFILEINFOW>(),
                SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
            )
        };
        if found == 0 || info.hIcon.is_invalid() {
            return None;
        }
        // SAFETY: with `SHGFI_ICON` the icon is the caller's to destroy, and nothing else destroys it.
        Some(Self(Rc::new(unsafe { Owned::new(info.hIcon) })))
    }

    /// The icon at `location`, `size` pixels on a side: a program, a library or a file of icons, with the icon's place in
    /// it or its resource's number below zero after a comma, such as `C:\Windows\notepad.exe,-2`. `None` when there is
    /// none.
    #[must_use]
    pub fn at(location: &OsStr, size: u16) -> Option<Self> {
        let mut file = wide(location);
        // The call below is told of no length, and expects room for a path.
        file.resize(file.len().max(MAX_PATH as usize), 0);
        // SAFETY: a text ending in a zero, with the room that the call expects. It cuts the text short in place.
        let place = unsafe { PathParseIconLocationW(PWSTR(file.as_mut_ptr())) };
        let mut icon = HICON::default();
        // SAFETY: the text ends in a zero and outlives the call, and `icon` is a local it writes.
        let found = unsafe {
            SHDefExtractIconW(
                PCWSTR(file.as_ptr()),
                place,
                0,
                Some(&raw mut icon),
                None,
                u32::from(size),
            )
        };
        if found != S_OK || icon.is_invalid() {
            return None;
        }
        // SAFETY: the icon is the caller's to destroy, and nothing else destroys it.
        Some(Self(Rc::new(unsafe { Owned::new(icon) })))
    }

    /// The icon's pixels: its colors with their alpha, or for an old icon without alpha, with its mask's. `None` when
    /// GDI can't read them, or for an icon larger than 256 pixels.
    #[must_use]
    pub fn pixels(&self) -> Option<Pixels> {
        let mut info = ICONINFO::default();
        // SAFETY: the icon is this value's, alive while it is borrowed, and `info` is a local the call writes.
        unsafe { GetIconInfo(self.get(), &raw mut info) }.ok()?;
        // SAFETY: GetIconInfo made both bitmaps for the caller to delete, and nothing else deletes them.
        let (color, mask) = unsafe { (Bitmap::from_raw(info.hbmColor), Bitmap::from_raw(info.hbmMask)) };
        let colors = color.pixels(LARGEST_ICON)?;
        let mask = colors
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 0)
            .then(|| mask.pixels(LARGEST_ICON))
            .flatten()
            .filter(|mask| (mask.width, mask.height) == (colors.width, colors.height));
        Some(with_mask(colors, mask.as_ref()))
    }

    /// The icon as windows-rs takes it.
    pub(crate) fn get(&self) -> HICON {
        **self.0
    }
}

/// `colors` with their alpha, or where `mask` is given, opaque where the mask is black and clear elsewhere.
fn with_mask(mut colors: Pixels, mask: Option<&Pixels>) -> Pixels {
    if let Some(mask) = mask {
        let masks = mask.bgra.as_chunks::<4>().0;
        for (pixel, masked) in colors.bgra.as_chunks_mut::<4>().0.iter_mut().zip(masks) {
            pixel[3] = if masked[0] == 0 { 255 } else { 0 };
        }
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_icon_loads_and_a_missing_resource_does_not() {
        let stock = SharedIcon::application().expect("Windows' stock icon");
        assert_eq!(SharedIcon::application().ok(), Some(stock), "shared, so loaded once");
        // A test program has no icon resources.
        assert!(SharedIcon::small_resource(1).is_err());
    }

    #[test]
    fn a_glyph_becomes_an_icon_of_its_size() {
        let coverage = crate::gdi::tests::square(16);
        let icon = Icon::tinted(&coverage, 0x0012_3456).expect("an icon");
        assert!(!icon.get().is_invalid());
        let pixels = icon.pixels().expect("the icon's pixels");
        assert_eq!((pixels.width, pixels.height), (16, 16));
        let expected: Vec<u8> = coverage
            .alpha()
            .iter()
            .flat_map(|&alpha| [0x56, 0x34, 0x12, alpha])
            .collect();
        assert_eq!(pixels.bgra, expected);
    }

    #[test]
    fn a_mask_makes_an_icon_without_alpha_opaque_where_it_is_black() {
        let colors = Pixels {
            width: 2,
            height: 1,
            bgra: vec![1, 2, 3, 0, 4, 5, 6, 0],
        };
        let mask = Pixels {
            width: 2,
            height: 1,
            bgra: vec![0, 0, 0, 0, 255, 255, 255, 0],
        };
        assert_eq!(with_mask(colors.clone(), Some(&mask)).bgra, [1, 2, 3, 255, 4, 5, 6, 0]);
        assert_eq!(with_mask(colors.clone(), None), colors);
    }

    #[test]
    fn an_icon_is_found_by_its_place_and_by_its_number_in_the_size_asked_for() {
        // Every Windows has shell32's icons. An app may name its file with slashes.
        for location in [
            "shell32.dll",
            "shell32.dll,3",
            "shell32.dll,-4",
            "%SystemRoot%/System32/shell32.dll,3",
        ] {
            let location = location.replace("%SystemRoot%", &std::env::var("SystemRoot").expect("SystemRoot is set"));
            for size in [16, 20, 32] {
                let icon = Icon::at(OsStr::new(&location), size).expect("the icon");
                let pixels = icon.pixels().expect("its pixels");
                assert_eq!((pixels.width, pixels.height), (size.into(), size.into()), "{location}");
            }
        }
        for missing in ["", "shell32.dll,-64000", r"C:\glint-no-such-program.exe,-2"] {
            assert!(Icon::at(OsStr::new(missing), 16).is_none(), "{missing}");
        }
    }

    #[test]
    fn a_file_type_has_the_icon_file_explorer_shows() {
        let icon = Icon::of_file_type(OsStr::new(".txt")).expect("a text file's icon");
        let pixels = icon.pixels().expect("its pixels");
        assert!(pixels.width == pixels.height && (16..=256).contains(&pixels.width));
        assert!(
            pixels.bgra.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0),
            "it shows something"
        );
    }
}
