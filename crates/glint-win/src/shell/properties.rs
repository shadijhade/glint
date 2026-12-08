//! Items' properties, as Windows' property system reads them.

use crate::error::{CallError, Named};
use std::path::Path;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName};
use windows::core::{GUID, HSTRING};

/// A property, by its set and its number in the set.
#[derive(Clone, Copy, Debug)]
pub struct PropertyKey(PROPERTYKEY);

impl PropertyKey {
    /// A photo's orientation, from its EXIF data (`System.Photo.Orientation`).
    pub const PHOTO_ORIENTATION: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
        pid: 274,
    });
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn an_orientation_a_file_lacks_reads_as_zero_and_a_missing_file_has_no_properties() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let folder = std::env::temp_dir().join(format!("glint-win-properties-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("words.txt");
        std::fs::write(&file, "no picture here").expect("the file is written");
        let orientation = Properties::of(&file).map(|properties| properties.u16(PropertyKey::PHOTO_ORIENTATION));
        let missing = Properties::of(&folder.join("no such.txt"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        assert_eq!(orientation.expect("a text file has properties"), Some(0));
        assert!(missing.is_err());
    }
}
