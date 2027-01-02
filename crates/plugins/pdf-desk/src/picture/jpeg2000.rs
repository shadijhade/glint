//! What a JPEG 2000 says of itself beside its picture. It is made of boxes: how long one is, its name, and what it has.

use crate::bytes::{number_at, part};
use crate::pdf::objects::place_in;

/// The boxes with any words, with what a camera wrote (EXIF, XMP), and with addresses, rights and labels.
const SAYING: [&[u8]; 5] = [b"xml ", b"uuid", b"uinf", b"jp2i", b"asoc"];

/// A JPEG 2000 without the boxes that only say something of it.
#[must_use]
pub fn bare_jpeg2000(bytes: &[u8]) -> Vec<u8> {
    let (mut kept, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let (size, name) = (number_at(bytes, at, 4), part(bytes, at + 4, at + 8));
        // With a 1, the length stands behind the name. The last box can have a 0, and goes on to the end.
        let length = match size {
            0.0 => bytes.len() - at,
            1.0 => place_in(number_at(bytes, at + 8, 8)).unwrap_or(0),
            size => place_in(size).unwrap_or(0),
        };
        // Where there are no boxes at all, this is no length, and the picture is all there is.
        let end = Some(at.saturating_add(length)).filter(|end| length >= 8 && *end <= bytes.len());
        let is_saying = SAYING.contains(&name);
        // An `ftbl` says where in the file the picture's pieces are, and a picture can follow behind a wrong length.
        if name == b"ftbl" || (is_saying && end.is_none()) {
            return bytes.to_vec();
        }
        let end = end.unwrap_or(bytes.len());
        if !is_saying {
            kept.extend_from_slice(part(bytes, at, end));
        }
        at = end;
    }
    kept
}
