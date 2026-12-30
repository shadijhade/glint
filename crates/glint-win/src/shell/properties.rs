//! Items' properties, as Windows' property system reads them.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use std::path::Path;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyDescription, IPropertyDescriptionList, IPropertyStore, PDFF_DEFAULT, PDTF_ISGROUP,
    PSGetPropertyDescriptionListFromString, SHGetPropertyStoreFromParsingName,
};
use windows::core::{BSTR, GUID, HSTRING, Interface, PWSTR};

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
    /// How its pictures are compressed, as the number that four letters make, such as `H264` (`System.Video.FourCC`).
    pub const VIDEO_CODEC: Self = Self::of_a_video(44);
    /// How the sound of a song or a video is compressed, as the text of a GUID that begins with the number of a WAVE
    /// format (`System.Audio.Format`).
    pub const AUDIO_CODEC: Self = Self::of_a_song(2);
    /// How long a video or a song plays, in ten-millionths of a second (`System.Media.Duration`).
    pub const MEDIA_DURATION: Self = Self::of_a_song(3);

    /// The list of what Windows' own window tells of an item (`System.PropList.FullDetails`).
    const FULL_DETAILS: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0xc9944a21_a406_48fe_8225_aec7e24c211b),
        pid: 2,
    });

    /// One of the properties of a video's pictures.
    const fn of_a_video(pid: u32) -> Self {
        Self(PROPERTYKEY {
            fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
            pid,
        })
    }

    /// One of the properties of a sound.
    const fn of_a_song(pid: u32) -> Self {
        Self(PROPERTYKEY {
            fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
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

/// A group of the properties that Windows' own window tells of an item, such as `Image`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailGroup {
    /// The group's name for programs, such as `System.PropGroup.Image`. Empty for what stands before the first group.
    pub name: String,
    /// What Windows calls it, in its own language.
    pub label: String,
    /// Those of its properties that the item has.
    pub details: Vec<Detail>,
}

/// One of the properties that Windows' own window tells of an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// The property's name for programs, such as `System.Image.HorizontalSize`.
    pub name: String,
    /// What Windows calls it, in its own language.
    pub label: String,
    /// Its value as Windows writes it, such as `1920 pixels`.
    pub value: String,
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

    /// What Windows' own window tells of the item on its Details tab: the groups in their order, each with the properties
    /// that the item has. `wanted` is asked for the name of each group and of each property, and one that it doesn't want
    /// isn't read.
    ///
    /// # Errors
    ///
    /// When Windows can't read its list of them.
    pub fn details(&self, wanted: impl Fn(&str) -> bool) -> Result<Vec<DetailGroup>, CallError> {
        let Some(list) = self.text(PropertyKey::FULL_DETAILS) else {
            return Ok(Vec::new());
        };
        let mut made = std::ptr::null_mut();
        // SAFETY: the list is a NUL-terminated `HSTRING` that lives until the call returns, and `made` is a live local
        // that the call fills with an object of the class that is asked for.
        unsafe {
            PSGetPropertyDescriptionListFromString(&HSTRING::from(list), &IPropertyDescriptionList::IID, &raw mut made)
        }
        .named("PSGetPropertyDescriptionListFromString")?;
        // SAFETY: the call succeeded, so this is such an object, and nothing else releases it.
        let list = unsafe { IPropertyDescriptionList::from_raw(made) };
        // SAFETY: a method of a live object, without arguments.
        let count = unsafe { list.GetCount() }.named("IPropertyDescriptionList::GetCount")?;
        let mut groups = Vec::new();
        let mut group = Some(DetailGroup {
            name: String::new(),
            label: String::new(),
            details: Vec::new(),
        });
        for at in 0..count {
            // SAFETY: a method of a live object, given a number below its count.
            let Ok(property) = (unsafe { list.GetAt::<IPropertyDescription>(at) }) else {
                continue;
            };
            // SAFETY: a method of a live object, whose text is freed once, by `taken`.
            let name = unsafe { taken(property.GetCanonicalName()) };
            let is_wanted = wanted(&name);
            // SAFETY: a method of a live object, given a number.
            if unsafe { property.GetTypeFlags(PDTF_ISGROUP) }.is_ok_and(|flags| flags == PDTF_ISGROUP) {
                groups.extend(group.take());
                group = is_wanted.then(|| DetailGroup {
                    name,
                    label: label_of(&property),
                    details: Vec::new(),
                });
            } else if let Some(group) = group.as_mut().filter(|_| is_wanted)
                && let Some(value) = self.shown(&property)
            {
                let label = label_of(&property);
                group.details.push(Detail { name, label, value });
            }
        }
        groups.extend(group);
        groups.retain(|group| !group.details.is_empty());
        Ok(groups)
    }

    /// What Windows writes for the value of `property`. `None` when the item has none.
    fn shown(&self, property: &IPropertyDescription) -> Option<String> {
        let mut key = PROPERTYKEY::default();
        // SAFETY: methods of live objects, given a key that lives until each call returns, and the value that the item
        // has for it. The text is freed once, by `taken`.
        let text = unsafe {
            property.GetPropertyKey(&raw mut key).ok()?;
            let value = self.0.GetValue(&raw const key).ok()?;
            if value.is_empty() {
                return None;
            }
            taken(property.FormatForDisplay(&raw const value, PDFF_DEFAULT))
        };
        (!text.is_empty()).then_some(text)
    }
}

/// What Windows calls `property`, in its own language.
fn label_of(property: &IPropertyDescription) -> String {
    // SAFETY: a method of a live object, whose text is freed once, by `taken`.
    unsafe { taken(property.GetDisplayName()) }
}

/// The text that a method gave, without the blanks around it and the unseen marks that Windows puts into dates and sizes
/// for the direction of writing. Empty when it gave none.
///
/// # Safety
///
/// `text` must be null, or a string ending in a zero that `CoTaskMemAlloc` allocated and nothing else frees.
unsafe fn taken(text: windows::core::Result<PWSTR>) -> String {
    // SAFETY: by this function's contract.
    let text = text.map(|text| unsafe { CoTaskString::new(text) }.to_os_string());
    let text = text.ok().and_then(|text| text.into_string().ok()).unwrap_or_default();
    let is_mark = |c| matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}');
    text.replace(is_mark, "").trim().to_owned()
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

    /// A picture of 3 x 2 points, as a BMP file.
    fn picture() -> Vec<u8> {
        let mut file = vec![0; 54 + 2 * 12];
        file[..2].copy_from_slice(b"BM");
        for (at, number) in [
            (2, 78u32),
            (10, 54),
            (14, 40),
            (18, 3),
            (22, 2),
            (26, 0x0018_0001),
            (34, 24),
        ] {
            file[at..at + 4].copy_from_slice(&number.to_le_bytes());
        }
        file
    }

    #[test]
    fn the_details_of_windows_window_come_in_their_groups() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let folder = std::env::temp_dir().join(format!("glint-win-details-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("dots.bmp");
        std::fs::write(&file, picture()).expect("the file is written");
        let properties = Properties::of(&file).expect("a picture has properties");
        let all = properties.details(|_| true).expect("Windows has a list for it");
        let some = properties
            .details(|name| name != "System.PropGroup.FileSystem" && name != "System.Image.HorizontalSize")
            .expect("Windows has a list for it");
        drop(properties);
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        let value = |groups: &[DetailGroup], group: &str, name: &str| {
            let group = groups.iter().find(|one| one.name == group)?;
            assert_ne!(group.label, "");
            let detail = group.details.iter().find(|one| one.name == name)?;
            assert_ne!(detail.label, "");
            Some(detail.value.clone())
        };
        let (image, system) = ("System.PropGroup.Image", "System.PropGroup.FileSystem");
        let wide = value(&all, image, "System.Image.HorizontalSize").expect("it has a width");
        // "3 pixels" in Windows' language, without the marks around it.
        assert!(wide.starts_with('3'), "{wide:?}");
        assert!(value(&all, system, "System.ItemNameDisplay").is_some(), "{all:?}");
        assert!(value(&some, image, "System.Image.VerticalSize").is_some_and(|high| high.starts_with('2')));
        assert_eq!(value(&some, image, "System.Image.HorizontalSize"), None);
        assert_eq!(value(&some, system, "System.ItemNameDisplay"), None);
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
