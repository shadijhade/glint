//! Thumbnails of JPEGs that are made of a small part of the file. Windows reads and decodes all of a photo for one of
//! more than 96 pixels, which is a second of a processor and 180 MB for a progressive one of 45 megapixels.
//!
//! - Many cameras save a preview of some 1600 pixels behind the photo, and an index of the pictures in the file (CIPA
//!   DC-007, the Multi-Picture Format).
//! - A progressive JPEG begins with the photo at an eighth of its size ([`scans`]).
//!
//! Every camera saves a picture of 160 pixels at the photo's beginning as well, in its EXIF. That is shown until the
//! thumbnail is there ([`at_a_glance`]).
//!
//! Windows makes the thumbnail of each of them. It turns it as the camera was held and shows it in the colors of a usual
//! display, as it does with a whole photo.

mod fields;
mod scans;
#[cfg(test)]
mod tests;

use super::Pixels;
use super::own::{self, Kind};
use fields::Fields;
use glint_model::num::{nearest_f64, saturating_u32, usize_from_u64};
use scans::{Averages, Codes, Scan};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read as _, Seek, SeekFrom};
use std::path::Path;

/// What JPEGs are called.
const EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "jpe", "jfif"];

/// The largest thumbnail that Windows makes of the small picture in a photo's EXIF, which is as quick.
const OF_EXIF: u32 = 96;

/// Whether the file at `path` is called a JPEG.
pub(super) fn is_called_one(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| EXTENSIONS.iter().any(|one| one.eq_ignore_ascii_case(extension)))
}

/// The JPEG at `path`, of which nothing is read yet.
fn photo_at(path: &Path) -> Option<Photo<BufReader<File>>> {
    let file = File::open(is_called_one(path).then_some(path)?).ok()?;
    Photo::open(BufReader::with_capacity(64 << 10, file))
}

/// The small picture in the EXIF of the JPEG at `path`, as large as the thumbnail of this `size` that is still to be made.
pub(super) fn at_a_glance(path: &Path, size: u32) -> Option<Pixels> {
    photo_at(path)?.at_a_glance(size)
}

/// The thumbnail of the JPEG at `path`, at most `size` pixels on its long side, if a part of the file is enough for it.
pub(super) fn of_a_part(path: &Path, size: u32) -> Option<Pixels> {
    let mut photo = photo_at(path)?;
    let first = photo.next_scan()?;
    if size <= OF_EXIF && photo.has_small_picture() {
        return None;
    }
    let sides = photo.frame.as_ref().map(|frame| (frame.width, frame.height))?;
    if let Some(preview) = photo.preview(size)
        && let Ok(pixels) = own::upright(&preview, Kind::Jpeg, sides, size)
    {
        return Some(pixels);
    }
    let eighth = photo.eighth(first, size)?;
    own::upright(&eighth, Kind::Tiff, sides, size).ok()
}

/// What a JPEG says of its picture.
#[derive(Clone, Debug)]
struct Frame {
    width: u32,
    height: u32,
    is_progressive: bool,
    parts: Vec<Part>,
}

/// One of the parts that a photo's colors are split into: how bright they are, and two for the rest.
#[derive(Clone, Debug)]
struct Part {
    id: u8,
    /// How many of its blocks are in a unit, across and down. The colors can have fewer than the brightness.
    blocks: (usize, usize),
    /// The table that has the steps of its numbers.
    steps: usize,
}

impl Frame {
    /// The frame that `bytes` are the heading of, if it has 8 bits for each number.
    fn read(bytes: &[u8], is_progressive: bool) -> Option<Self> {
        /// More pixels than any camera's.
        const MOST: u64 = 1 << 29;
        let (&[8, y0, y1, x0, x1, count], parts) = bytes.split_first_chunk()? else {
            return None;
        };
        let part = |[id, blocks, steps]: &[u8; 3]| {
            let blocks = (usize::from(blocks >> 4), usize::from(blocks & 15));
            let is_right = (1..=4).contains(&blocks.0) && (1..=4).contains(&blocks.1);
            is_right.then_some(Part {
                id: *id,
                blocks,
                steps: usize::from(*steps),
            })
        };
        let frame = Self {
            width: u16::from_be_bytes([x0, x1]).into(),
            height: u16::from_be_bytes([y0, y1]).into(),
            is_progressive,
            parts: parts.as_chunks().0.iter().map(part).collect::<Option<_>>()?,
        };
        let is_whole = frame.parts.len() == usize::from(count) && count > 0;
        let pixels = u64::from(frame.width) * u64::from(frame.height);
        (is_whole && (1..=MOST).contains(&pixels)).then_some(frame)
    }

    /// How many blocks a unit has at the most, across and down.
    fn most_blocks(&self) -> (usize, usize) {
        let most = |of: fn(&Part) -> usize| self.parts.iter().map(of).max().unwrap_or(1);
        (most(|part| part.blocks.0), most(|part| part.blocks.1))
    }

    /// How many units there are, across and down.
    fn units(&self) -> (usize, usize) {
        let most = self.most_blocks();
        let units = |side: u32, blocks: usize| usize_from_u64(side.into()).div_ceil(8 * blocks);
        (units(self.width, most.0), units(self.height, most.1))
    }

    /// How many blocks a part has that has so many in a unit, across and down, without those that are outside of the
    /// photo.
    fn blocks_of(&self, in_a_unit: (usize, usize)) -> (usize, usize) {
        let most = self.most_blocks();
        let blocks =
            |side: u32, own: usize, most: usize| (usize_from_u64(side.into()) * own).div_ceil(most).div_ceil(8);
        (
            blocks(self.width, in_a_unit.0, most.0),
            blocks(self.height, in_a_unit.1, most.1),
        )
    }

    /// Whether `other` has the same shape as far as two pictures of one photo do, whose sides were rounded.
    fn is_shaped_as(&self, other: &Self) -> bool {
        let (one, two) = (
            u64::from(self.width) * u64::from(other.height),
            u64::from(other.width) * u64::from(self.height),
        );
        one.abs_diff(two) * 50 <= one
    }
}

/// A JPEG, as far as it was read.
#[derive(Debug)]
struct Photo<R> {
    file: R,
    /// The marker behind the scan that was read last.
    next: Option<u8>,
    frame: Option<Frame>,
    /// The EXIF, with the mark that it begins with.
    exif: Option<Vec<u8>>,
    /// The parts of the color profile, each with its mark and its number.
    profile: Vec<Vec<u8>>,
    /// The index of the pictures in the file, and the place that it counts from.
    index: Option<(u64, Vec<u8>)>,
    /// Whether the colors are what they are called by, and not split into brightness and the rest.
    is_split: bool,
    codes: [Option<Codes>; 4],
    /// The first number of each table: the step that the averages are in.
    steps: [Option<i32>; 4],
    restart: usize,
}

/// What a file's EXIF, color profile, and index of pictures begin with.
const EXIF: &[u8] = b"Exif\0\0";
const PROFILE: &[u8] = b"ICC_PROFILE\0";
const INDEX: &[u8] = b"MPF\0";

impl<R: BufRead + Seek> Photo<R> {
    /// The JPEG that `file` is.
    fn open(mut file: R) -> Option<Self> {
        let mut start = [0; 2];
        file.read_exact(&mut start).ok()?;
        (start == [0xFF, 0xD8]).then(|| Self {
            file,
            next: None,
            frame: None,
            exif: None,
            profile: Vec::new(),
            index: None,
            is_split: true,
            codes: [const { None }; 4],
            steps: [None; 4],
            restart: 0,
        })
    }

    fn byte(&mut self) -> Option<u8> {
        let mut byte = [0];
        self.file.read_exact(&mut byte).ok()?;
        Some(byte[0])
    }

    /// The code of the next marker. `None` when something else is there.
    fn marker(&mut self) -> Option<u8> {
        if let Some(next) = self.next.take() {
            return Some(next);
        }
        (self.byte()? == 0xFF).then_some(())?;
        loop {
            // There can be any number of these in front of it.
            match self.byte()? {
                0xFF => {}
                code => return Some(code),
            }
        }
    }

    /// How many bytes the segment has whose marker was read.
    fn length(&mut self) -> Option<u16> {
        u16::from_be_bytes([self.byte()?, self.byte()?]).checked_sub(2)
    }

    /// What is in the segment whose marker was read.
    fn segment(&mut self) -> Option<Vec<u8>> {
        let mut segment = vec![0; self.length()?.into()];
        self.file.read_exact(&mut segment).ok()?;
        Some(segment)
    }

    /// Reads on to the next scan, whose heading it returns, and keeps what is said before it.
    fn next_scan(&mut self) -> Option<Scan> {
        loop {
            match self.marker()? {
                code @ 0xC0..=0xC2 => self.frame = Some(Frame::read(&self.segment()?, code == 0xC2)?),
                0xC4 => self.take_codes()?,
                0xDA => {
                    let heading = self.segment()?;
                    return Scan::read(&heading, self.frame.as_ref()?);
                }
                0xDB => self.take_steps()?,
                0xDD => self.restart = u16::from_be_bytes(*self.segment()?.first_chunk()?).into(),
                0xE1 => {
                    let segment = self.segment()?;
                    if segment.starts_with(EXIF) {
                        self.exif.get_or_insert(segment);
                    }
                }
                0xE2 => {
                    let segment = self.segment()?;
                    if segment.starts_with(PROFILE) {
                        // One more than there can be is enough to see that it isn't whole.
                        if self.profile.len() <= u8::MAX.into() {
                            self.profile.push(segment);
                        }
                    } else if let Some(index) = segment.strip_prefix(INDEX) {
                        let end = self.file.stream_position().ok()?;
                        let start = end.checked_sub(u64::try_from(index.len()).ok()?)?;
                        self.index.get_or_insert_with(|| (start, index.to_vec()));
                    }
                }
                // Adobe's programs say here how the colors are split.
                0xEE => {
                    let segment = self.segment()?;
                    self.is_split &= !segment.starts_with(b"Adobe") || segment.get(11) != Some(&0);
                }
                // The end, or the start of another picture.
                0xD8 | 0xD9 => return None,
                // Nothing is behind these.
                0x01 | 0xD0..=0xD7 => {}
                _ => {
                    let length = self.length()?;
                    self.file.seek_relative(length.into()).ok()?;
                }
            }
        }
    }

    /// Keeps the tables of codes that the next segment has, if they are for the averages.
    fn take_codes(&mut self) -> Option<()> {
        let segment = self.segment()?;
        let mut rest = segment.as_slice();
        while let Some(([place, counts @ ..], after)) = rest.split_first_chunk::<17>() {
            let count = counts.iter().copied().map(usize::from).sum();
            let (symbols, after) = after.split_at_checked(count)?;
            if place >> 4 == 0 {
                *self.codes.get_mut(usize::from(*place))? = Some(Codes::new(counts, symbols)?);
            }
            rest = after;
        }
        Some(())
    }

    /// Keeps the steps of the averages in the tables that the next segment has.
    fn take_steps(&mut self) -> Option<()> {
        let segment = self.segment()?;
        let mut rest = segment.as_slice();
        while let Some((place, table)) = rest.split_first() {
            let (first, after) = if place >> 4 == 0 {
                let (table, after) = table.split_first_chunk::<64>()?;
                (table[0].into(), after)
            } else {
                let (table, after) = table.split_first_chunk::<128>()?;
                (u16::from_be_bytes([table[0], table[1]]).into(), after)
            };
            *self.steps.get_mut(usize::from(place & 15))? = Some(first);
            rest = after;
        }
        Some(())
    }

    /// Reads to the end of the scan whose heading was read last. Returns what is in it, or nothing unless it `is_wanted`.
    fn scan(&mut self, is_wanted: bool) -> Option<Vec<u8>> {
        /// More than the averages of any photo.
        const MOST: usize = 64 << 20;
        let mut scan = Vec::new();
        let mut is_marked = false;
        while scan.len() <= MOST {
            let held = self.file.fill_buf().ok()?;
            let ends = |byte: &u8| {
                let is_end = is_marked && !matches!(byte, 0 | 0xD0..=0xD7 | 0xFF);
                is_marked = *byte == 0xFF;
                is_end
            };
            // A 0 behind an 0xFF makes that a number in the scan, and some markers are inside of it.
            let end = held.iter().position(ends);
            // The file is cut short when nothing is left.
            let read = end.or_else(|| held.len().checked_sub(1))?;
            if is_wanted {
                scan.extend(&held[..=read]);
            }
            self.next = end.map(|end| held[end]);
            self.file.consume(read + 1);
            if self.next.is_some() {
                scan.truncate(scan.len().saturating_sub(2));
                return Some(scan);
            }
        }
        None
    }

    /// The fields of its EXIF, and where the first of them are.
    fn fields(&self) -> Option<(Fields<'_>, usize)> {
        Fields::open(self.exif.as_ref()?.strip_prefix(EXIF)?)
    }

    /// Whether there is a small picture in its EXIF.
    fn has_small_picture(&self) -> bool {
        self.fields()
            .is_some_and(|(fields, first)| fields.next(first).is_some())
    }

    /// The small picture in its EXIF, as large as a thumbnail of this `size`. Nothing of the photo was read yet. A photo with
    /// other proportions is in the middle of that picture, and the rest is black. When the rest is something else, the
    /// photo was cut since.
    fn at_a_glance(&mut self, size: u32) -> Option<Pixels> {
        /// The ways to hold a camera on its side, as EXIF has them.
        const ON_ITS_SIDE: std::ops::RangeInclusive<u32> = 5..=8;
        /// Most of them are 160 pixels wide, and none is that wide or high.
        const TOO_LARGE: u32 = 1024;
        self.next_scan()?;
        let photo = self.frame.as_ref()?;
        let (fields, first) = self.fields()?;
        let picture = fields.small_picture(first)?;
        let mut small = Photo::open(Cursor::new(picture))?;
        small.next_scan()?;
        let small = small.frame.filter(|small| small.width.max(small.height) < TOO_LARGE)?;
        let shown = own::scaled(photo.width, photo.height, size);
        let longer = |side: u32, from: u32, to: u32| {
            saturating_u32((nearest_f64(side) * nearest_f64(to) / nearest_f64(from)).round())
        };
        let is_wider =
            u64::from(small.width) * u64::from(photo.height) > u64::from(photo.width) * u64::from(small.height);
        let whole = if small.is_shaped_as(photo) {
            shown
        } else if is_wider {
            (longer(shown.1, small.height, small.width), shown.1)
        } else {
            (shown.0, longer(shown.0, small.width, small.height))
        };
        // No camera saves one of which more is cut away than is left.
        if whole.0.max(whole.1) > shown.0.max(shown.1) * 2 {
            return None;
        }
        let is_on_its_side = fields
            .number(first, fields::ORIENTATION)
            .is_some_and(|held| ON_ITS_SIDE.contains(&held));
        let shown = if is_on_its_side { (shown.1, shown.0) } else { shown };
        let whole = own::upright(&self.said_of(picture)?, Kind::Jpeg, whole, whole.0.max(whole.1));
        without_bars(&whole.ok()?, shown)
    }

    /// The preview in the file that is just large enough for a thumbnail of this `size`, as a JPEG that says the same of
    /// itself as the photo does.
    fn preview(&mut self, size: u32) -> Option<Vec<u8>> {
        /// Larger than any preview.
        const MOST: u32 = 32 << 20;
        /// More than any camera saves in a photo.
        const MOST_OF_THEM: usize = 8;
        let (start, index) = self.index.as_ref()?;
        let back = self.file.stream_position().ok()?;
        let previews: Vec<_> = fields::previews(index)?
            .into_iter()
            .filter(|(_, length)| *length <= MOST)
            .take(MOST_OF_THEM)
            .map(|(place, length)| (start + u64::from(place), length))
            .collect();
        let frame = self.frame.clone()?;
        let found = previews.into_iter().find_map(|(place, length)| {
            self.file.seek(SeekFrom::Start(place)).ok()?;
            let mut bytes = Vec::new();
            self.file.by_ref().take(length.into()).read_to_end(&mut bytes).ok()?;
            let mut preview = Photo::open(Cursor::new(&bytes))?;
            preview.next_scan()?;
            let own = preview.frame?;
            let is_enough = own.width.max(own.height) >= size && own.is_shaped_as(&frame);
            is_enough.then(|| self.said_of(&bytes))?
        });
        self.file.seek(SeekFrom::Start(back)).ok()?;
        found
    }

    /// The JPEG `picture` with this photo's EXIF and color profile in place of its own.
    fn said_of(&self, picture: &[u8]) -> Option<Vec<u8>> {
        let (start, mut rest) = picture.split_first_chunk::<2>()?;
        let mut whole = start.to_vec();
        let mut put = |marker: u8, segment: &[u8]| {
            let length = u16::try_from(segment.len() + 2).ok()?;
            whole.extend([0xFF, marker]);
            whole.extend(length.to_be_bytes());
            whole.extend(segment);
            Some(())
        };
        if let Some(exif) = &self.exif {
            put(0xE1, exif)?;
        }
        for part in &self.profile {
            put(0xE2, part)?;
        }
        while let [0xFF, marker @ 0xE0..=0xEF, high, low, after @ ..] = rest {
            let length = usize::from(u16::from_be_bytes([*high, *low]).checked_sub(2)?);
            let (segment, after) = after.split_at_checked(length)?;
            if !matches!(marker, 0xE1 | 0xE2) {
                put(*marker, segment)?;
            }
            rest = after;
        }
        whole.extend(rest);
        Some(whole)
    }

    /// The photo at an eighth of its size, as a TIFF, if that is enough for a thumbnail of this `size`. The scan whose
    /// heading is `next` is the first one.
    fn eighth(&mut self, next: Scan, size: u32) -> Option<Vec<u8>> {
        /// What EXIF says of colors that have no profile and aren't a usual display's: Adobe RGB.
        const ADOBE_RGB: u32 = 2;
        let frame = self.frame.clone()?;
        let (width, height) = (frame.width.div_ceil(8), frame.height.div_ceil(8));
        let is_enough = frame.is_progressive && width.max(height) >= size;
        let (turned, colors) = self.fields().map_or((None, None), |(fields, first)| {
            (fields.number(first, fields::ORIENTATION), fields.colors(first))
        });
        // Grays have a profile of their own kind.
        let is_known = match frame.parts.as_slice() {
            [_] => self.profile.is_empty(),
            [red, _, _] => self.is_split && red.id != b'R',
            _ => false,
        };
        (is_enough && is_known && colors != Some(ADOBE_RGB)).then_some(())?;
        let mut found = vec![None; frame.parts.len()];
        let mut scan = next;
        loop {
            let is_wanted = scan.has_averages();
            let data = self.scan(is_wanted)?;
            if is_wanted {
                scans::read(&data, &scan, &frame, &self.codes, self.restart, &mut found)?;
            }
            if found.iter().all(Option::is_some) {
                break;
            }
            scan = self.next_scan()?;
        }
        let found: Vec<Averages> = found.into_iter().flatten().collect();
        let steps = frame.parts.iter().map(|part| *self.steps.get(part.steps)?);
        let steps = steps.collect::<Option<Vec<i32>>>()?;
        let rgb = colors_of(&frame, &found, &steps, (width, height));
        fields::tiff((width, height), &rgb, turned.unwrap_or(1), &self.whole_profile()?)
    }

    /// The color profile, put together from its parts. `None` when some of it isn't there.
    fn whole_profile(&self) -> Option<Vec<u8>> {
        let part = |segment: &Vec<u8>| {
            let (&[number, count], part) = segment.strip_prefix(PROFILE)?.split_first_chunk()?;
            (usize::from(count) == self.profile.len()).then(|| (number, part.to_vec()))
        };
        let mut parts = self.profile.iter().map(part).collect::<Option<Vec<_>>>()?;
        parts.sort_by_key(|(number, _)| *number);
        Some(parts.into_iter().flat_map(|(_, part)| part).collect())
    }
}

/// The middle of a `picture`, so many pixels wide and high, if the rest is black.
fn without_bars(picture: &Pixels, (width, height): (u32, u32)) -> Option<Pixels> {
    /// The colors of black, as a small JPEG has it.
    const DARK: std::ops::Range<u8> = 0..64;
    let [wide, across, down] = [picture.width, width, height].map(|side| usize_from_u64(side.into()));
    let left = usize_from_u64((picture.width.checked_sub(width)? / 2).into());
    let top = usize_from_u64((picture.height.checked_sub(height)? / 2).into());
    // The edge of the bars isn't sharp.
    let edge = across.max(down) / 48;
    let (columns, rows) = (
        left.saturating_sub(edge)..left + across + edge,
        top.saturating_sub(edge)..top + down + edge,
    );
    let mut middle = Vec::with_capacity(across * down * 4);
    for (y, row) in picture.bgra.chunks_exact(wide * 4).enumerate() {
        let pixels = row.as_chunks::<4>().0;
        let is_dark = |[blue, green, red, _]: &[u8; 4]| [blue, green, red].iter().all(|color| DARK.contains(color));
        let is_bar = |x: usize| !rows.contains(&y) || !columns.contains(&x);
        if !pixels.iter().enumerate().all(|(x, pixel)| !is_bar(x) || is_dark(pixel)) {
            return None;
        }
        if (top..top + down).contains(&y) {
            middle.extend(row.get(left * 4..(left + across) * 4)?);
        }
    }
    Some(Pixels {
        width,
        height,
        bgra: middle,
    })
}

/// The pixels that the averages of a photo's parts make, three bytes for each.
fn colors_of(frame: &Frame, parts: &[Averages], steps: &[i32], (width, height): (u32, u32)) -> Vec<u8> {
    /// Far above what 8 bits can be. A damaged file could have anything.
    const MOST: i32 = 1024;
    let most = frame.most_blocks();
    let (width, height) = (usize_from_u64(width.into()), usize_from_u64(height.into()));
    let mut colors = Vec::with_capacity(width * height * 3);
    for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
        // From 0 in the middle. A block's number is 8 times its average.
        let mut levels = [0; 3];
        for (((level, averages), part), step) in levels.iter_mut().zip(parts).zip(&frame.parts).zip(steps) {
            let (across, down) = (x * part.blocks.0 / most.0, y * part.blocks.1 / most.1);
            let number = averages.numbers.get(down * averages.blocks_across + across);
            let number = i32::from(number.copied().unwrap_or(0)) * step;
            *level = ((number + 4) >> 3).clamp(-MOST, MOST);
        }
        let [bright, blue, red] = levels;
        // JFIF's parts for each color, in 65536ths.
        let color = |of_blue: i32, of_red: i32| {
            let level = bright + 128 + ((of_blue * blue + of_red * red + (1 << 15)) >> 16);
            u8::try_from(level.clamp(0, 255)).unwrap_or(u8::MAX)
        };
        colors.extend([color(0, 91_881), color(-22_554, -46_802), color(116_130, 0)]);
    }
    colors
}
