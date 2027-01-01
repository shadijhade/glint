//! Glint's own icons for folders: a folder in a color, with a sign on it or none. Such an icon is a file in the folder that
//! has it, so it goes wherever the folder goes, and the file's name says how it looks.

use crate::shell::png_of;
use crate::thumbs::Pixels;
use std::fmt::Write as _;

/// How the names of these files begin and end.
const BEGINS: &str = ".glint-folder-";
const ENDS: &str = ".ico";
/// The most characters in the name of a sign.
const MOST: usize = 64;

/// How an icon of Glint's own for a folder looks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Drawn {
    /// The color of the folder, as `0xRRGGBB`.
    pub color: u32,
    /// What the sign on it is called in Lucide's set.
    pub sign: Option<String>,
}

impl Drawn {
    /// The one that the file called `name` is.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let look = name.strip_prefix(BEGINS)?.strip_suffix(ENDS)?;
        let (color, sign) = match look.split_once('-') {
            Some((color, sign)) => (color, Some(sign)),
            None => (look, None),
        };
        let is_color = color.len() == 6 && color.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        let is_sign = |sign: &str| {
            let is_in_one = |letter: u8| matches!(letter, b'a'..=b'z' | b'0'..=b'9' | b'-');
            (1..=MOST).contains(&sign.len()) && sign.bytes().all(is_in_one)
        };
        (is_color && sign.is_none_or(is_sign)).then_some(())?;
        Some(Self {
            color: u32::from_str_radix(color, 16).ok()?,
            sign: sign.map(str::to_owned),
        })
    }

    /// What its file is called.
    #[must_use]
    pub fn file_name(&self) -> String {
        let mut name = format!("{BEGINS}{:06x}", self.color & 0x00ff_ffff);
        if let Some(sign) = &self.sign {
            // Writing to a text can't fail.
            let _ = write!(name, "-{sign}");
        }
        name.push_str(ENDS);
        name
    }
}

/// The file of an icon with these `pictures` in it, each a square of 256 pixels at the most. They are PNGs, which Windows
/// reads at every size since Vista. `None` when one of them can't be in it.
#[must_use]
pub(super) fn icon_file(pictures: &[Pixels]) -> Option<Vec<u8>> {
    /// The bytes of the file's head, and of what it says of each picture.
    const HEAD: usize = 6;
    const EACH: usize = 16;
    let pngs = pictures.iter().map(|picture| {
        let (pixels, _) = picture.bgra.as_chunks();
        let rgba: Vec<u8> = pixels.iter().flat_map(|&[b, g, r, a]| [r, g, b, a]).collect();
        png_of(picture.width, picture.height, &rgba, png::Compression::High)
    });
    let pngs: Vec<Vec<u8>> = pngs.collect::<Option<_>>()?;
    let mut file = Vec::new();
    // Nothing, then that these are icons and not pointers, then how many.
    for word in [0, 1, u16::try_from(pngs.len()).ok()?] {
        file.extend(word.to_le_bytes());
    }
    let mut at = HEAD + EACH * pngs.len();
    for (picture, png) in pictures.iter().zip(&pngs) {
        // A side of 256 is written as 0.
        let side = |pixels: u32| (1..=256).contains(&pixels).then(|| pixels.to_le_bytes()[0]);
        file.extend([side(picture.width)?, side(picture.height)?, 0, 0]);
        // One plane, and 32 bits to a pixel.
        file.extend([1, 0, 32, 0]);
        for number in [png.len(), at] {
            file.extend(u32::try_from(number).ok()?.to_le_bytes());
        }
        at += png.len();
    }
    file.extend(pngs.into_iter().flatten());
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::super::super::file::{self, Which};
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_files_name_says_how_the_icon_looks() {
        for (color, sign, name) in [
            (0x003b_82f6, None, ".glint-folder-3b82f6.ico"),
            (0x0000_00ff, Some("star"), ".glint-folder-0000ff-star.ico"),
            (0x003b_82f6, Some("gamepad-2"), ".glint-folder-3b82f6-gamepad-2.ico"),
        ] {
            let drawn = Drawn {
                color,
                sign: sign.map(str::to_owned),
            };
            assert_eq!(drawn.file_name(), name);
            assert_eq!(Drawn::named(name), Some(drawn));
        }
        for other in [
            "folder.ico",
            ".glint-folder-.ico",
            ".glint-folder-3b82f.ico",
            ".glint-folder-3B82F6.ico",
            ".glint-folder-+3b82f.ico",
            ".glint-folder-3b82f6-.ico",
            r".glint-folder-3b82f6-..\a.ico",
            ".glint-folder-3b82f6-star.png",
        ] {
            assert_eq!(Drawn::named(other), None, "{other}");
        }
    }

    /// As Glint reads the icons of programs, and as Windows itself does.
    #[test]
    fn an_icon_is_read_again_at_every_size() {
        let square = |side: u32, bgra: [u8; 4]| Pixels {
            width: side,
            height: side,
            bgra: bgra.repeat(usize::try_from(side * side).expect("it is small")),
        };
        let colors = [(16, [0, 0, 255, 255]), (48, [0, 255, 0, 128]), (256, [255, 0, 0, 255])];
        let bytes = icon_file(&colors.map(|(side, bgra)| square(side, bgra))).expect("an icon");
        for (side, bgra) in colors {
            let read = file::read(Cursor::new(&bytes), Which::Place(0), side).ok().flatten();
            assert_eq!(read, Some(square(side, bgra)), "{side}");
        }
        assert_eq!(icon_file(&[square(257, [0; 4])]), None, "no icon has one so large");
    }
}
