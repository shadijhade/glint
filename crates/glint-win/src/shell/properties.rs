//! Items' properties, as Windows' property system reads them.

use crate::error::{CallError, Named};
use std::path::Path;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName};
use windows::core::{BSTR, GUID, HSTRING};

/// A property, by its set and its number in the set.
#[derive(Clone, Copy, Debug)]
pub struct PropertyKey(PROPERTYKEY);

impl PropertyKey {
    /// A photo's orientation, from its EXIF data (`System.Photo.Orientation`).
    pub const PHOTO_ORIENTATION: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
        pid: 274,
    });
    /// The name of the product a program belongs to, as its maker wrote it into it (`System.Software.ProductName`).
    pub const PRODUCT_NAME: Self = Self::of_a_program(7);
    /// The version of that product (`System.Software.ProductVersion`).
    pub const PRODUCT_VERSION: Self = Self::of_a_program(8);

    /// How many pixels a video is wide (`System.Video.FrameWidth`).
    pub const VIDEO_WIDTH: Self = Self::of_a_video(3);
    /// How many it is high (`System.Video.FrameHeight`).
    pub const VIDEO_HEIGHT: Self = Self::of_a_video(4);
    /// How many pictures it shows in 1,000 seconds (`System.Video.FrameRate`).
    pub const VIDEO_RATE: Self = Self::of_a_video(6);
    /// How long a video or a song plays, in ten-millionths of a second (`System.Media.Duration`).
    pub const MEDIA_DURATION: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    });

    /// One of the properties of a video's pictures.
    const fn of_a_video(pid: u32) -> Self {
        Self(PROPERTYKEY {
            fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
            pid,
        })
    }

    /// One of the properties of a program's version resource.
    const fn of_a_program(pid: u32) -> Self {
        Self(PROPERTYKEY {
            fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee),
            pid,
        })
    }
}

/// An item's properties.
#[derive(Clone, Debug)]
pub struct Properties(IPropertyStore);

impl Properties {
    /// The properties of the item at `path`. COM must be initialized on this thread.
    ///
    /// # Errors
    ///
    /// When the item isn't there, or Windows has no properties for it.
    pub fn of(path: &Path) -> Result<Self, CallError> {
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns, and there is no bind
        // context.
        unsafe {
            SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(
                &HSTRING::from(path.as_os_str()),
                None::<&IBindCtx>,
                GPS_DEFAULT,
            )
        }
        .map(Self)
        .named("SHGetPropertyStoreFromParsingName")
    }

    /// The value of `key` as a 16-bit number, as Windows converts it, which makes a value the item lacks 0. `None` when
    /// the value can't be read or converted.
    #[must_use]
    pub fn u16(&self, key: PropertyKey) -> Option<u16> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        u16::try_from(&value).ok()
    }

    /// The same as a 64-bit number.
    #[must_use]
    pub fn u64(&self, key: PropertyKey) -> Option<u64> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        u64::try_from(&value).ok()
    }

    /// The value of `key` as text, without the blanks around it. `None` when the item has none.
    #[must_use]
    pub fn text(&self, key: PropertyKey) -> Option<String> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        let text = String::from_utf16(&BSTR::try_from(&value).ok()?).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn a_program_says_its_product() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let windows = std::env::var_os("SystemRoot").expect("Windows has a folder");
        let regedit = Properties::of(&Path::new(&windows).join("regedit.exe")).expect("a program has properties");
        let product = regedit.text(PropertyKey::PRODUCT_NAME).expect("it is of a product");
        let version = regedit.text(PropertyKey::PRODUCT_VERSION).expect("that has a version");
        assert!(
            product.contains("Windows") && version.starts_with("10."),
            "{product} {version}"
        );
    }

    #[test]
    fn an_orientation_a_file_lacks_reads_as_zero_and_a_missing_file_has_no_properties() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let folder = std::env::temp_dir().join(format!("glint-win-properties-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("words.txt");
        std::fs::write(&file, "no picture here").expect("the file is written");
        let words = Properties::of(&file).expect("a text file has properties");
        let orientation = words.u16(PropertyKey::PHOTO_ORIENTATION);
        let product = words.text(PropertyKey::PRODUCT_NAME);
        let length = words.u64(PropertyKey::MEDIA_DURATION);
        let missing = Properties::of(&folder.join("no such.txt"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        assert_eq!((orientation, product, length), (Some(0), None, Some(0)));
        assert!(missing.is_err());
    }
}
