//! The properties that Outlook keeps for a message, for each person in it and for each of its files (MS-OXPROPS). Each of
//! them has a number.

use super::{msg, tnef};
use crate::bytes::Shared;
use crate::bytes::longer_at;
use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::Done;
use std::rc::Rc;

/// The properties of something.
pub enum Properties {
    /// In a message that is a file of its own.
    InFile(msg::InFile),
    /// In a "winmail.dat".
    Packed(tnef::Values),
}

impl Properties {
    /// A text.
    pub async fn text(&self, id: u16) -> Done<Option<String>> {
        match self {
            Self::InFile(own) => own.text(id).await,
            Self::Packed(own) => Ok(own.text(id)),
        }
    }

    /// The same, and an empty text where there is none.
    pub async fn words(&self, id: u16) -> Done<String> {
        Ok(self.text(id).await?.unwrap_or_default())
    }

    /// Bytes.
    pub async fn bytes(&self, id: u16) -> Done<Option<Shared>> {
        match self {
            Self::InFile(own) => own.bytes(id).await,
            Self::Packed(own) => Ok(own.bytes(id)),
        }
    }

    /// A number, or a moment in milliseconds since 1970, or 1 and 0 for yes and no.
    #[must_use]
    pub fn number(&self, id: u16) -> Option<f64> {
        match self {
            Self::InFile(own) => own.number(id),
            Self::Packed(own) => own.number(id),
        }
    }

    /// How many bytes there are in a property.
    #[must_use]
    pub fn size_of(&self, id: u16) -> usize {
        match self {
            Self::InFile(own) => own.size_of(id),
            Self::Packed(own) => own.size_of(id),
        }
    }
}

/// A message with all that belongs to it.
pub enum Kept {
    /// In a file of its own.
    InFile(msg::Kept),
    /// In a "winmail.dat".
    Packed(tnef::Kept),
}

impl Kept {
    /// What is known of the message itself.
    #[must_use]
    pub const fn properties(&self) -> &Properties {
        match self {
            Self::InFile(own) => &own.properties,
            Self::Packed(own) => &own.properties,
        }
    }

    /// The number here of a property that is known by another one in a `set`, as those of appointments. It can be 0.
    pub async fn named(&self, set: u32, id: u32) -> Done<u16> {
        match self {
            Self::InFile(own) => own.named(set, id).await,
            Self::Packed(own) => Ok(own.named(set, id)),
        }
    }

    /// Everybody who gets it.
    pub async fn people(&self) -> Done<Vec<Properties>> {
        match self {
            Self::InFile(own) => own.people().await,
            Self::Packed(own) => Ok(own.people()),
        }
    }

    /// What is attached to it.
    pub async fn files(&self) -> Done<Vec<KeptFile>> {
        match self {
            Self::InFile(own) => own.files().await,
            Self::Packed(own) => Ok(own.files()),
        }
    }
}

/// A file in a message.
pub struct KeptFile {
    /// What is known of it.
    pub properties: Properties,
    /// The message that it is, if it is one.
    pub inside: Option<Inside>,
}

/// A message in another one, which isn't read yet.
pub enum Inside {
    /// In a file.
    InFile(Rc<super::compound::Storage>, Rc<msg::Names>),
    /// In a "winmail.dat".
    Packed(Shared),
}

impl Inside {
    /// The message.
    pub async fn open(&self) -> Done<Kept> {
        Ok(match self {
            Self::InFile(storage, names) => Kept::InFile(msg::Kept::inside(storage, names).await?),
            Self::Packed(bytes) => Kept::Packed(tnef::Kept::of(bytes)),
        })
    }
}

/// The kinds of values that stand behind a property.
pub mod value {
    /// A whole number of two bytes.
    pub const SHORT: u16 = 0x0002;
    /// One of four.
    pub const LONG: u16 = 0x0003;
    /// A number with a part behind the point.
    pub const DOUBLE: u16 = 0x0005;
    /// An amount of money.
    pub const PRICE: u16 = 0x0006;
    /// A day and a time, as Excel counts them.
    pub const DAY: u16 = 0x0007;
    /// Yes or no.
    pub const YES_OR_NO: u16 = 0x000b;
    /// Something of another program.
    pub const OBJECT: u16 = 0x000d;
    /// A whole number of eight bytes.
    pub const LONGER: u16 = 0x0014;
    /// A text in the code page of the message.
    pub const OLD_TEXT: u16 = 0x001e;
    /// A text.
    pub const TEXT: u16 = 0x001f;
    /// A moment.
    pub const MOMENT: u16 = 0x0040;
    /// The name of something that nobody reads.
    pub const GUID: u16 = 0x0048;
    /// Bytes.
    pub const BYTES: u16 = 0x0102;
}

/// The properties of a message.
pub mod of_message {
    /// What it is: "IPM.Note".
    pub const KIND: u16 = 0x001a;
    /// What it is about.
    pub const SUBJECT: u16 = 0x0037;
    /// When it was sent.
    pub const SUBMITTED: u16 = 0x0039;
    /// The name of who wrote it.
    pub const WRITTEN_BY: u16 = 0x0042;
    /// Their address.
    pub const WRITTEN_BY_ADDRESS: u16 = 0x0065;
    /// The head that it came with.
    pub const HEAD: u16 = 0x007d;
    /// The name of who sent it.
    pub const SENT_BY: u16 = 0x0c1a;
    /// Their address.
    pub const SENT_BY_ADDRESS: u16 = 0x0c1f;
    /// Whom it is to, in one line.
    pub const TO: u16 = 0x0e04;
    /// When it came.
    pub const DELIVERED: u16 = 0x0e06;
    /// What it says.
    pub const PLAIN: u16 = 0x1000;
    /// The same as RTF, packed.
    pub const RICH: u16 = 0x1009;
    /// The same as HTML.
    pub const HTML: u16 = 0x1013;
    /// The code page of the HTML.
    pub const WEB_PAGE: u16 = 0x3fde;
    /// The code page of all other texts.
    pub const PAGE: u16 = 0x3ffd;
    /// The address of who sent it, as mail knows it.
    pub const SENT_BY_MAIL: u16 = 0x5d01;
    /// The same of who wrote it.
    pub const WRITTEN_BY_MAIL: u16 = 0x5d02;
}

/// The properties of somebody who gets a message.
pub mod of_person {
    /// Whether it is to them, or a copy.
    pub const ROLE: u16 = 0x0c15;
    /// Their name.
    pub const NAME: u16 = 0x3001;
    /// Their address.
    pub const ADDRESS: u16 = 0x3003;
    /// Their address as mail knows it.
    pub const MAIL: u16 = 0x39fe;
}

/// The properties of a file in a message.
pub mod of_file {
    /// How many bytes it has.
    pub const SIZE: u16 = 0x0e20;
    /// What it is called in the text.
    pub const NAME: u16 = 0x3001;
    /// What is in it.
    pub const DATA: u16 = 0x3701;
    /// Its name as MS-DOS had it.
    pub const SHORT_NAME: u16 = 0x3704;
    /// How it is there.
    pub const METHOD: u16 = 0x3705;
    /// Its name.
    pub const LONG_NAME: u16 = 0x3707;
    /// What it is: "image/png".
    pub const TYPE: u16 = 0x370e;
    /// What the text calls it.
    pub const ID: u16 = 0x3712;
    /// Where it was on the web.
    pub const LOCATION: u16 = 0x3713;
    /// Whether the text shows it.
    pub const FLAGS: u16 = 0x3714;
    /// Whether nobody sees it in the list of files.
    pub const IS_HIDDEN: u16 = 0x7ffe;
}

/// The value of this `kind` that stands in 8 bytes at `at`, if it is one that fits in there.
#[must_use]
pub fn number_at(bytes: &[u8], at: usize, kind: u16) -> Option<f64> {
    let whole = longer_at(bytes, at)?;
    let [first, second, third, fourth, ..] = whole.to_le_bytes();
    match kind {
        value::SHORT => Some(f64::from(i16::from_le_bytes([first, second]))),
        value::LONG => Some(f64::from(i32::from_le_bytes([first, second, third, fourth]))),
        value::YES_OR_NO => Some(f64::from(u16::from_le_bytes([first, second]).min(1))),
        value::DOUBLE => Some(f64::from_bits(whole)),
        value::LONGER => Some(nearest_f64(whole.cast_signed())),
        value::MOMENT => moment_of(whole),
        _ => None,
    }
}

/// Moments are counted in tenths of a microsecond since 1601.
fn moment_of(ticks: u64) -> Option<f64> {
    /// For no moment, some programs write the first one that there is, and Outlook has one in 4501.
    const NEVER: f64 = 79_839_129_600_000.0;
    let time = nearest_f64(ticks / 10_000) - 11_644_473_600_000.0;
    (ticks > 0 && time < NEVER).then_some(time)
}

/// A number as that of a code page. One that can be none is 0.
#[must_use]
pub fn as_page(number: f64) -> u32 {
    if number.fract() == 0.0 {
        saturating_u32(number)
    } else {
        0
    }
}

/// A text up to the first zero in it.
#[must_use]
pub fn up_to_zero(mut text: String) -> String {
    if let Some(end) = text.find('\0') {
        text.truncate(end);
    }
    text
}
