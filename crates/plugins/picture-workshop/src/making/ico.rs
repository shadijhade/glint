//! Writes icons for Windows (.ico): one thing in several sizes. The small ones are bitmaps, which every program reads, and the
//! large one is a PNG, as Windows itself has it.

use glint_plugin::picture::Pixels;

/// The icon in one size, with its bytes as the file has them: those of a PNG, or a [`bitmap`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconPicture {
    /// How many pixels are on a side.
    pub side: u16,
    /// What the file has of it.
    pub bytes: Vec<u8>,
}

const FILE_HEAD: usize = 6;
const ENTRY: usize = 16;
const BITMAP_HEAD: u32 = 40;

/// A number in a file that has 4 bytes for it. An icon is never that large.
fn number(length: usize) -> [u8; 4] {
    u32::try_from(length).unwrap_or(u32::MAX).to_le_bytes()
}

/// The file with an icon in these sizes.
#[must_use]
pub fn ico(pictures: &[IconPicture]) -> Vec<u8> {
    let mut at = FILE_HEAD + pictures.len() * ENTRY;
    let mut file = Vec::with_capacity(at);
    // It holds icons. 2 would be cursors.
    file.extend([0, 0, 1, 0]);
    file.extend(u16::try_from(pictures.len()).unwrap_or(u16::MAX).to_le_bytes());
    for IconPicture { side, bytes } in pictures {
        // A byte has no 256, so that is a 0.
        let side = side.to_le_bytes()[0];
        // It has no list of colors, one plane, and 32 bits for a pixel.
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend(number(bytes.len()));
        file.extend(number(at));
        at += bytes.len();
    }
    for picture in pictures {
        file.extend_from_slice(&picture.bytes);
    }
    file
}

/// A picture as a bitmap in an icon: from the bottom row up, with blue first, and after it a mask of its gaps.
#[must_use]
pub fn bitmap(pixels: &Pixels) -> Vec<u8> {
    let Pixels { width, height, data } = pixels;
    let (width, height) = (*width, *height);
    // Each row of the mask has whole groups of four bytes.
    let mask_row = width.div_ceil(32) * 4;
    let length = (width * 4 + mask_row) * height;
    let mut file = Vec::with_capacity(BITMAP_HEAD as usize + length);
    file.extend(BITMAP_HEAD.to_le_bytes());
    file.extend(number(width));
    // With the mask.
    file.extend(number(height * 2));
    // One plane, 32 bits for a pixel, and nothing is packed.
    file.extend([1, 0, 32, 0, 0, 0, 0, 0]);
    file.extend(number(length));
    // What is said of a printer and of a list of colors, which it has not.
    file.extend([0; 16]);
    let rows = || data.chunks_exact((width * 4).max(1)).take(height).rev();
    for row in rows() {
        for [red, green, blue, solid] in row.as_chunks().0 {
            file.extend([blue, green, red, solid]);
        }
    }
    for row in rows() {
        let begin = file.len();
        file.resize(begin + mask_row, 0);
        for (x, [.., solid]) in row.as_chunks::<4>().0.iter().enumerate() {
            if *solid == 0 {
                file[begin + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    file
}
