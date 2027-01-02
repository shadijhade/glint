//! What is attached to a message, as files that a person can save and open.

use super::message::Attachment;
use crate::bytes::Shared;
use crate::bytes::names::{ending_of, file_name};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place, Writes};
use glint_plugin::say;

/// What the file is called that comes of it. Some programs leave out the type, and then Windows can't open it.
#[must_use]
pub fn name_of(file: &Attachment) -> String {
    let ending = ending_of(&file.kind);
    let plain = file_name(&file.name, &format!("{}.{ending}", say!("Attachment")));
    // What stands behind the last dot of "Offer 24.12" is no type.
    let has_type = plain.rsplit_once('.').is_some_and(|(_, kind)| {
        let is_type = (1..=8).contains(&kind.len()) && kind.bytes().all(|sign| sign.is_ascii_alphanumeric());
        is_type && kind.bytes().any(|sign| sign.is_ascii_alphabetic())
    });
    if has_type || ending == "bin" {
        plain
    } else {
        format!("{plain}.{ending}")
    }
}

/// Whether a name ends with one of these types.
#[must_use]
pub fn is_of_type(name: &str, types: &[&str]) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| types.iter().any(|own| own.eq_ignore_ascii_case(kind)))
}

/// Whether it is a picture that Glint can show.
#[must_use]
pub fn is_picture(file: &Attachment) -> bool {
    is_of_type(
        &name_of(file),
        &["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "svg"],
    )
}

const PROGRAMS: [&str; 24] = [
    "appx", "bat", "cmd", "com", "cpl", "exe", "hta", "jar", "js", "jse", "lnk", "msi", "msix", "msp", "pif", "ps1",
    "reg", "scr", "url", "vb", "vbe", "vbs", "wsf", "wsh",
];

/// Whether it does something on the PC as soon as somebody opens it. Such a file is only saved when somebody ticks it.
#[must_use]
pub fn is_program(file: &Attachment) -> bool {
    is_of_type(&name_of(file), &PROGRAMS)
}

/// What is in the file, or nothing when it can't be read: Outlook keeps only a link to some.
pub async fn bytes_in(file: &Attachment) -> Done<Option<Shared>> {
    match file.bytes().await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(fault) if fault.is_for_person() => Ok(None),
        Err(fault) => Err(fault),
    }
}

/// Writes the `bytes` to the place that `place_of` gives, which can make a folder for it. It isn't asked for one where the
/// file with this `name` can't be written anyway. The file is as old as the message, as that doesn't say more, and anybody
/// can have sent it: Windows is to know that.
pub async fn write(
    bytes: &[u8],
    name: &str,
    place_of: impl AsyncFnOnce() -> Done<Place>,
    sent: Option<f64>,
) -> Done<Item> {
    /// The most usual ones of what Glint lets no plugin write. Windows asks nobody before it starts or loads them.
    const REFUSED: [&str; 8] = ["com", "cpl", "dll", "exe", "lnk", "pif", "scr", "url"];
    let refused = || Fault::said(say!("Glint lets no plugin write files of this type"));
    if is_of_type(name, &REFUSED) {
        return Err(refused());
    }
    let writes = Writes {
        modified: sent,
        is_downloaded: true,
        ..Writes::default()
    };
    let written = put(&place_of().await?, bytes, writes).await;
    written.map_err(|fault| {
        if matches!(fault, Fault::Refused(_)) {
            refused()
        } else {
            fault
        }
    })
}

/// Writes the `bytes` to a place.
pub async fn put(place: &Place, bytes: &[u8], writes: Writes) -> Done<Item> {
    let mut writing = place.begin(writes).await?;
    writing.add(bytes).await?;
    writing.finish().await
}
