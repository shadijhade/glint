//! The flattened picture of a Photoshop document (`.psd`, and `.psb` for a large one).
//!
//! Beside its layers a document has the picture they add up to, for programs that know nothing of layers. That is what
//! is read here, in any color mode but Multichannel, and at any depth. The layers are passed over, so a file of
//! gigabytes takes no more memory than its picture does. A document saved without the picture (Photoshop's "Maximize
//! Compatibility" was off) still has a small JPEG of itself.
//!
//! The format is the one of Adobe's "Photoshop File Formats Specification".

use glint_model::num::{nearest_f32, saturating_u8, saturating_usize};
use std::io::{self, BufReader, Read, Seek};
use std::mem::take;
use std::{iter, vec};

/// The longest side a document can have.
const MAX_SIDE: u32 = 300_000;
/// The most bytes of a small JPEG. Photoshop's are of 160 x 160 pixels.
const MAX_THUMBNAIL: u64 = 4 << 20;

/// What there is to show of a document.
#[derive(Debug, PartialEq, Eq)]
pub enum Flattened {
    /// Its picture.
    Pixels(Pixels),
    /// The small JPEG of it, which is all there is.
    Thumbnail(Vec<u8>),
}

/// A document's flattened picture.
#[derive(Debug, PartialEq, Eq)]
pub struct Pixels {
    /// How large it is in the document, which can be more than is here of it.
    pub own: (u32, u32),
    /// How many pixels are here in each row.
    pub width: u32,
    /// How many rows there are.
    pub height: u32,
    /// Red, green, blue and how opaque for each pixel, row after row.
    pub rgba: Vec<u8>,
}

/// Why a document has no picture to show.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Its file couldn't be read.
    #[error(transparent)]
    Io(io::Error),
    /// It is broken, or of a kind that isn't read, or no Photoshop document at all.
    #[error("the file isn't a Photoshop document that can be read")]
    Broken,
    /// It was saved without its picture.
    #[error("the document was saved without its flattened picture")]
    NotFlattened,
    /// Nobody waits for the picture any more.
    #[error("the picture isn't wanted any more")]
    Unwanted,
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        // It ends before what it says is in it.
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Error::Broken
        } else {
            Error::Io(error)
        }
    }
}

/// Reads the picture of the document in `file`, within `most` bytes: of a larger one each block of pixels becomes one,
/// their average. `goes_on` is asked all the while, and the reading ends when it says no.
///
/// # Errors
///
/// When `file` can't be read or isn't such a document, it was saved without its picture, or `goes_on` said no.
pub fn read(file: impl Read + Seek, most: usize, goes_on: impl Fn() -> bool) -> Result<Flattened, Error> {
    let mut file = BufReader::with_capacity(1 << 16, file);
    let head = Head::read(&mut file)?;
    let colors = Colors::read(&mut file, head.mode)?;
    let Resources {
        thumbnail,
        is_flattened,
        clear,
    } = Resources::read(&mut file)?;
    let picture = match colors {
        _ if !is_flattened => Err(Error::NotFlattened),
        None => Err(Error::Broken),
        Some(colors) => passes_layers(&mut file, head.large)
            .and_then(|has_opacity| picture(&mut file, &head, &colors.with_clear(clear), has_opacity, most, goes_on)),
    };
    match (picture, thumbnail) {
        (Ok(picture), _) => Ok(Flattened::Pixels(picture)),
        (Err(Error::Broken | Error::NotFlattened), Some(jpeg)) => Ok(Flattened::Thumbnail(jpeg)),
        (Err(why), _) => Err(why),
    }
}

/// The small JPEG of the document in `file`, if it has one: 160 pixels on its long side, and there at once, however
/// large the document is.
///
/// # Errors
///
/// When `file` can't be read or isn't such a document.
pub fn small(file: impl Read + Seek) -> Result<Option<Vec<u8>>, Error> {
    let mut file = BufReader::with_capacity(1 << 16, file);
    let head = Head::read(&mut file)?;
    Colors::read(&mut file, head.mode)?;
    Ok(Resources::read(&mut file)?.thumbnail)
}

/// How wide and high the document in `file` is, in pixels.
///
/// # Errors
///
/// When `file` can't be read or isn't such a document.
pub fn size(mut file: impl Read) -> Result<(u32, u32), Error> {
    let head = Head::read(&mut file)?;
    Ok((head.width, head.height))
}

/// The next `N` bytes.
///
/// # Errors
///
/// When the file ends before them, or can't be read.
fn bytes<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// The next two bytes as a number.
///
/// # Errors
///
/// As [`bytes`].
fn short(file: &mut impl Read) -> io::Result<u16> {
    bytes(file).map(u16::from_be_bytes)
}

/// The next four bytes as a number.
///
/// # Errors
///
/// As [`bytes`].
fn long(file: &mut impl Read) -> io::Result<u32> {
    bytes(file).map(u32::from_be_bytes)
}

/// How long the next part is. A large document has eight bytes for it where another has four.
///
/// # Errors
///
/// As [`bytes`].
fn length(file: &mut impl Read, large: bool) -> io::Result<u64> {
    if large {
        bytes(file).map(u64::from_be_bytes)
    } else {
        long(file).map(u64::from)
    }
}

/// Passes over the next `by` bytes.
///
/// # Errors
///
/// When there can't be so many.
fn skip(file: &mut BufReader<impl Read + Seek>, by: u64) -> Result<(), Error> {
    let by = i64::try_from(by).map_err(|_| Error::Broken)?;
    Ok(file.seek_relative(by)?)
}

/// How the colors of a document are made up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Black, or not.
    Bitmap,
    /// Gray. The inks of a duotone are passed over, as the specification asks for.
    Gray,
    /// One of the 256 colors of a palette.
    Palette,
    Rgb,
    Cmyk,
    Lab,
    /// Channels that don't add up to a color.
    Other,
}

/// How much there is to each sample of a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Depth {
    Bit,
    Byte,
    Word,
    /// A floating-point number, of light as it is and not as it is seen.
    Float,
}

impl Depth {
    /// How many bytes a row of `width` samples takes.
    fn row(self, width: usize) -> usize {
        match self {
            Depth::Bit => width.div_ceil(8),
            Depth::Byte => width,
            Depth::Word => width * 2,
            Depth::Float => width * 4,
        }
    }
}

/// What a document begins with.
struct Head {
    /// It is a large document (`.psb`).
    large: bool,
    channels: usize,
    width: u32,
    height: u32,
    depth: Depth,
    mode: Mode,
}

impl Head {
    /// # Errors
    ///
    /// When it isn't the head of a Photoshop document, or can't be read.
    fn read(file: &mut impl Read) -> Result<Self, Error> {
        if bytes(file)? != *b"8BPS" {
            return Err(Error::Broken);
        }
        let large = match short(file)? {
            1 => false,
            2 => true,
            _ => return Err(Error::Broken),
        };
        let _reserved: [u8; 6] = bytes(file)?;
        let channels = usize::from(short(file)?);
        let (height, width) = (long(file)?, long(file)?);
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(Error::Broken);
        }
        let depth = match short(file)? {
            1 => Depth::Bit,
            8 => Depth::Byte,
            16 => Depth::Word,
            32 => Depth::Float,
            _ => return Err(Error::Broken),
        };
        let mode = match short(file)? {
            0 => Mode::Bitmap,
            // 8 is a duotone.
            1 | 8 => Mode::Gray,
            2 => Mode::Palette,
            3 => Mode::Rgb,
            4 => Mode::Cmyk,
            9 => Mode::Lab,
            _ => Mode::Other,
        };
        Ok(Self {
            large,
            channels,
            width,
            height,
            depth,
            mode,
        })
    }
}

/// What the samples of a pixel add up to.
enum Colors {
    Gray,
    /// The palette, and the one of its colors that is see-through.
    Palette(Vec<[u8; 3]>, Option<u8>),
    Rgb,
    Cmyk,
    Lab(Light),
}

impl Colors {
    /// Reads what there is to the colors of `mode` beside their samples. None for a mode that isn't shown.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn read(file: &mut BufReader<impl Read + Seek>, mode: Mode) -> Result<Option<Self>, Error> {
        /// How many colors a palette has.
        const COLORS: usize = 256;
        let size = u64::from(long(file)?);
        if mode == Mode::Palette && size >= 3 * COLORS as u64 {
            // All the reds come first, then the greens and the blues.
            let planes: [[u8; COLORS]; 3] = [bytes(file)?, bytes(file)?, bytes(file)?];
            skip(file, size - 3 * COLORS as u64)?;
            let palette = (0..COLORS).map(|color| planes.map(|plane| plane[color])).collect();
            return Ok(Some(Colors::Palette(palette, None)));
        }
        skip(file, size)?;
        Ok(match mode {
            Mode::Bitmap | Mode::Gray => Some(Colors::Gray),
            Mode::Rgb => Some(Colors::Rgb),
            Mode::Cmyk => Some(Colors::Cmyk),
            Mode::Lab => Some(Colors::Lab(Light::new())),
            Mode::Palette | Mode::Other => None,
        })
    }

    /// The same, with the color `clear` of a palette see-through.
    fn with_clear(self, clear: Option<u8>) -> Self {
        match self {
            Colors::Palette(palette, _) => Colors::Palette(palette, clear),
            colors => colors,
        }
    }

    /// How many channels they take.
    fn channels(&self) -> usize {
        match self {
            Colors::Gray | Colors::Palette(..) => 1,
            Colors::Rgb | Colors::Lab(_) => 3,
            Colors::Cmyk => 4,
        }
    }

    /// The color that `samples` stand for, as they look on white, and how opaque it is.
    fn rgba(&self, samples: [u8; 4], opaque: u8) -> [u8; 4] {
        if opaque == 0 {
            return [0; 4];
        }
        let white = match self {
            Colors::Lab(_) => [255, 128, 128, 255],
            _ => [255; 4],
        };
        let [first, second, third, fourth] = [0, 1, 2, 3].map(|nth| off(white[nth], samples[nth], opaque));
        let [red, green, blue] = match self {
            Colors::Gray => [first; 3],
            Colors::Palette(palette, clear) => {
                if *clear == Some(first) {
                    return [0; 4];
                }
                palette.get(usize::from(first)).copied().unwrap_or_default()
            }
            Colors::Rgb => [first, second, third],
            Colors::Cmyk => printed([first, second, third], fourth),
            Colors::Lab(light) => light.seen([first, second, third]),
        };
        [red, green, blue, opaque]
    }
}

/// The color of inks on paper. `bare` is how much of the paper cyan, magenta and yellow leave bare, and `unblackened`
/// how much black does, which is how Photoshop keeps them.
///
/// Each ink, and each two or three of them over each other, have the color here that Photoshop shows for them in its
/// own CMYK (U.S. Web Coated), and what is between is as far between those. The plain sum, which makes cyan #00FFFF,
/// is far brighter than any print.
fn printed(bare: [u8; 3], unblackened: u8) -> [u8; 3] {
    /// The paper, then with yellow, with magenta, with both, with cyan, with cyan and yellow, with cyan and magenta,
    /// and with all three.
    const INKED: [[u8; 3]; 8] = [
        [255, 255, 255],
        [255, 242, 0],
        [236, 0, 140],
        [237, 28, 36],
        [0, 174, 239],
        [0, 166, 81],
        [46, 49, 146],
        [54, 54, 57],
    ];
    const BLACK: [u8; 3] = [35, 31, 32];
    let [cyan, magenta, yellow] = bare;
    [0, 1, 2].map(|part| {
        let mut colors = INKED.map(|color| color[part]);
        let mut left = colors.len();
        for bare in [yellow, magenta, cyan] {
            left /= 2;
            for at in 0..left {
                colors[at] = between(colors[at * 2 + 1], colors[at * 2], bare);
            }
        }
        let light = between(BLACK[part], u8::MAX, unblackened);
        mean(u64::from(colors[0]) * u64::from(light), 255)
    })
}

/// What is `far` of the way, of 255, from `from` to `to`.
fn between(from: u8, to: u8, far: u8) -> u8 {
    let far = u32::from(far);
    mean(u64::from(u32::from(from) * (255 - far) + u32::from(to) * far), 255)
}

/// `sum` shared by `of`, rounded.
pub(crate) fn mean(sum: u64, of: u64) -> u8 {
    u8::try_from((sum + of / 2) / of).unwrap_or(u8::MAX)
}

/// How bright a screen has to be told to be for an amount of light, in even steps from none to all of it.
struct Light(Vec<u8>);

impl Light {
    /// Enough for the darkest shades to be told apart.
    const STEPS: u16 = 4096;

    fn new() -> Self {
        let steps = (0..=Self::STEPS).map(|step| {
            let light = nearest_f32(step) / nearest_f32(Self::STEPS);
            // sRGB's own curve.
            let told = if light <= 0.003_130_8 {
                light * 12.92
            } else {
                1.055 * light.powf(1. / 2.4) - 0.055
            };
            saturating_u8((told * 255.).round())
        });
        Self(steps.collect())
    }

    fn told(&self, light: f32) -> u8 {
        let step = saturating_usize((light.clamp(0., 1.) * nearest_f32(Self::STEPS)).round());
        self.0.get(step).copied().unwrap_or_default()
    }

    /// The color on a screen of one in Lab: how light it is, how far from green to magenta, and from blue to yellow.
    fn seen(&self, [lightness, green_magenta, blue_yellow]: [u8; 3]) -> [u8; 3] {
        let middle = (f32::from(lightness) * 100. / 255. + 16.) / 116.;
        let [x, y, z] = [
            middle + (f32::from(green_magenta) - 128.) / 500.,
            middle,
            middle - (f32::from(blue_yellow) - 128.) / 200.,
        ]
        .map(|root| {
            if root > 6. / 29. {
                root.powi(3)
            } else {
                (root - 16. / 116.) * 108. / 841.
            }
        });
        // Under the light Lab is measured in (D50), and as sRGB's red, green and blue add up to it.
        let (x, z) = (x * 0.964_22, z * 0.825_21);
        [
            3.133_856 * x - 1.616_866_7 * y - 0.490_614_6 * z,
            -0.978_768_4 * x + 1.916_141_5 * y + 0.033_454 * z,
            0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z,
        ]
        .map(|light| self.told(light))
    }
}

/// What a document says of itself beside its picture, as far as it is of use here.
struct Resources {
    /// The small JPEG.
    thumbnail: Option<Vec<u8>>,
    /// It has its flattened picture. Otherwise there is an empty one in its place.
    is_flattened: bool,
    /// The color of its palette that is see-through.
    clear: Option<u8>,
}

impl Resources {
    /// # Errors
    ///
    /// When the file can't be read, or ends in them.
    fn read(file: &mut BufReader<impl Read + Seek>) -> Result<Self, Error> {
        const CLEAR: u16 = 1047;
        const THUMBNAIL: u16 = 1036;
        const VERSION: u16 = 1057;
        /// What a resource takes at least.
        const LEAST: u64 = 12;
        let mut found = Self {
            thumbnail: None,
            is_flattened: true,
            clear: None,
        };
        let mut left = u64::from(long(file)?);
        while left >= LEAST {
            let (_signature, kind): ([u8; 4], _) = (bytes(file)?, short(file)?);
            // Its name, which takes an even number of bytes together with its length.
            let [name] = bytes(file)?;
            let name = u64::from(name | 1);
            skip(file, name)?;
            let size = u64::from(long(file)?);
            left = left.saturating_sub(LEAST - 1 + name);
            // As its name, it is filled up to an even number.
            let room = size + size % 2;
            if room > left {
                break;
            }
            left -= room;
            let taken = match kind {
                THUMBNAIL if size <= MAX_THUMBNAIL => {
                    found.thumbnail = thumbnail(file, size)?;
                    size
                }
                VERSION if size >= 5 => {
                    let [_, _, _, _, flattened] = bytes(file)?;
                    found.is_flattened = flattened != 0;
                    5
                }
                CLEAR if size >= 2 => {
                    found.clear = u8::try_from(short(file)?).ok();
                    2
                }
                _ => 0,
            };
            skip(file, room - taken)?;
        }
        skip(file, left)?;
        Ok(found)
    }
}

/// The JPEG in a thumbnail of `size` bytes, which are all read. None when it has its pixels in another way.
///
/// # Errors
///
/// When the file can't be read, or ends in it.
fn thumbnail(file: &mut impl Read, size: u64) -> io::Result<Option<Vec<u8>>> {
    /// What comes before the JPEG: that it is one, and how large it is.
    const HEAD: usize = 28;
    const IS_JPEG: [u8; 4] = [0, 0, 0, 1];
    let mut bytes = Vec::new();
    if file.by_ref().take(size).read_to_end(&mut bytes)? as u64 != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let jpeg = bytes.get(HEAD..).filter(|_| bytes.starts_with(&IS_JPEG));
    Ok(jpeg.map(<[u8]>::to_vec))
}

/// Passes over the layers. Whether the picture has a channel of how opaque it is, after those of its colors: without
/// it, what is there is a selection somebody saved.
///
/// Only the layers of 8 bits a sample say so here. What is see-through is white in the colors, so a picture of more
/// bits is shown on white.
///
/// # Errors
///
/// When the file can't be read, or ends in them.
fn passes_layers(file: &mut BufReader<impl Read + Seek>, large: bool) -> Result<bool, Error> {
    let mut left = length(file, large)?;
    let of_length = if large { 8 } else { 4 };
    let mut has_opacity = false;
    if left >= of_length + 2 {
        left -= of_length;
        if length(file, large)? >= 2 {
            left -= 2;
            // How many layers there are, as a negative number when there is such a channel.
            has_opacity = i16::from_be_bytes(bytes(file)?) < 0;
        }
    }
    skip(file, left)?;
    Ok(has_opacity)
}

/// The rows of the picture: those of its first channel, then those of the next.
struct Rows<'a, R> {
    file: &'a mut BufReader<R>,
    depth: Depth,
    /// How many bytes each row is packed in. None when they aren't packed.
    packed: Option<vec::IntoIter<usize>>,
    light: Option<Light>,
    /// A row as it is packed, as it was before, and as a byte for each sample.
    raw: Vec<u8>,
    row: Vec<u8>,
    samples: Vec<u8>,
}

impl<'a, R: Read + Seek> Rows<'a, R> {
    /// The rows of the first `channels` channels of the picture that `head` is of, which begins in `file`.
    ///
    /// # Errors
    ///
    /// When they are packed in a way that isn't read, or can't be read.
    fn new(file: &'a mut BufReader<R>, head: &Head, channels: usize) -> Result<Self, Error> {
        let (width, height) = (head.width as usize, head.height as usize);
        let packed = match short(file)? {
            0 => None,
            1 => {
                let of_length = if head.large { 4 } else { 2 };
                let mut lengths = vec![0; channels * height * of_length];
                file.read_exact(&mut lengths)?;
                skip(file, ((head.channels - channels) * height * of_length) as u64)?;
                let lengths = lengths.chunks_exact(of_length);
                let lengths = lengths.map(|length| length.iter().fold(0, |sum, byte| (sum << 8) | usize::from(*byte)));
                Some(lengths.collect::<Vec<_>>().into_iter())
            }
            _ => return Err(Error::Broken),
        };
        Ok(Self {
            file,
            depth: head.depth,
            packed,
            light: (head.depth == Depth::Float).then(Light::new),
            raw: Vec::new(),
            row: vec![0; head.depth.row(width)],
            samples: vec![0; width],
        })
    }

    /// The next row, a byte for each sample. `of_color`: it is one of a color, and not of how opaque the picture is.
    ///
    /// # Errors
    ///
    /// When it can't be read, or isn't as long as the picture is wide.
    fn next_row(&mut self, of_color: bool) -> Result<&[u8], Error> {
        if let Some(packed) = &mut self.packed {
            let size = packed.next().ok_or(Error::Broken)?;
            // Packed as badly as can be, each byte takes two.
            if size > self.row.len() * 2 + 2 {
                return Err(Error::Broken);
            }
            self.raw.resize(size, 0);
            self.file.read_exact(&mut self.raw)?;
            if !unpack(&self.raw, &mut self.row) {
                return Err(Error::Broken);
            }
        } else {
            self.file.read_exact(&mut self.row)?;
        }
        let samples = self.samples.iter_mut();
        match self.depth {
            Depth::Bit => {
                for (samples, byte) in self.samples.chunks_mut(8).zip(&self.row) {
                    for (nth, sample) in samples.iter_mut().enumerate() {
                        // A bit is black.
                        *sample = if (byte << nth) & 0x80 == 0 { u8::MAX } else { 0 };
                    }
                }
            }
            Depth::Byte => return Ok(&self.row),
            Depth::Word => {
                for (sample, [high, _]) in samples.zip(self.row.as_chunks::<2>().0) {
                    *sample = *high;
                }
            }
            Depth::Float => {
                for (sample, float) in samples.zip(self.row.as_chunks::<4>().0) {
                    let float = f32::from_be_bytes(*float);
                    *sample = match &self.light {
                        Some(light) if of_color => light.told(float),
                        _ => saturating_u8((float.clamp(0., 1.) * 255.).round()),
                    };
                }
            }
        }
        Ok(&self.samples)
    }
}

/// The rows of a picture made smaller: each block of `by` x `by` samples is one, their average.
struct Blocks {
    by: usize,
    /// How many of a block's samples count each way, from its first.
    averaged: usize,
    /// The sum of each block's samples, and how many there are.
    sums: Vec<(u64, u64)>,
    averages: Vec<u8>,
}

impl Blocks {
    /// The next `tall` of `rows` as one.
    ///
    /// # Errors
    ///
    /// As [`Rows::next_row`].
    fn next_line(
        &mut self,
        rows: &mut Rows<'_, impl Read + Seek>,
        tall: usize,
        of_color: bool,
    ) -> Result<&[u8], Error> {
        self.sums.fill((0, 0));
        for nth in 0..tall {
            let samples = rows.next_row(of_color)?;
            if nth < self.averaged {
                for ((sum, count), block) in self.sums.iter_mut().zip(samples.chunks(self.by)) {
                    let block = &block[..block.len().min(self.averaged)];
                    *sum += block.iter().map(|sample| u64::from(*sample)).sum::<u64>();
                    *count += block.len() as u64;
                }
            }
        }
        for (average, (sum, count)) in iter::zip(&mut self.averages, &self.sums) {
            *average = mean(*sum, *count);
        }
        Ok(&self.averages)
    }
}

/// Unpacks `packed` (`PackBits`) into `row`. Whether that filled it.
fn unpack(mut packed: &[u8], mut row: &mut [u8]) -> bool {
    while let Some((&head, rest)) = packed.split_first().filter(|_| !row.is_empty()) {
        packed = rest;
        let head = usize::from(head);
        // So many bytes as they are and one more, or the next one over and over.
        let is_run = head > 128;
        let count = match head {
            0..128 => (head + 1).min(packed.len()),
            128 => continue,
            _ => 257 - head,
        };
        let count = count.min(row.len());
        let (now, later) = take(&mut row).split_at_mut(count);
        row = later;
        let Some((these, rest)) = packed.split_at_checked(if is_run { 1 } else { now.len() }) else {
            return false;
        };
        packed = rest;
        match these {
            [byte] if is_run => now.fill(*byte),
            these => now.copy_from_slice(these),
        }
    }
    row.is_empty()
}

/// The picture that begins in `file`, as [`read`] says.
///
/// # Errors
///
/// As [`read`].
fn picture(
    file: &mut BufReader<impl Read + Seek>,
    head: &Head,
    colors: &Colors,
    has_opacity: bool,
    most: usize,
    goes_on: impl Fn() -> bool,
) -> Result<Pixels, Error> {
    let of_colors = colors.channels();
    if head.channels < of_colors {
        return Err(Error::Broken);
    }
    let channels = of_colors + usize::from(has_opacity && head.channels > of_colors);
    let (across, down) = (head.width as usize, head.height as usize);
    let is_within = |by: &usize| across.div_ceil(*by) * down.div_ceil(*by) * 4 <= most;
    let by = (1..=across.max(down)).find(is_within).ok_or(Error::Broken)?;
    let (width, height) = (across.div_ceil(by), down.div_ceil(by));
    let mut blocks = Blocks {
        by,
        // Colors of a palette have no average: the first of a block's is taken.
        averaged: if matches!(colors, Colors::Palette(..)) { 1 } else { by },
        sums: vec![(0, 0); width],
        averages: vec![0; width],
    };
    let mut rows = Rows::new(file, head, channels)?;
    let mut pixels = vec![[0; 4]; width * height];
    let mut opacity = (channels > of_colors).then(|| vec![0; width * height]);
    for channel in 0..channels {
        let is_color = channel < of_colors;
        for line in 0..height {
            if !goes_on() {
                return Err(Error::Unwanted);
            }
            let here = line * width;
            let samples = if by == 1 {
                rows.next_row(is_color)?
            } else {
                blocks.next_line(&mut rows, by.min(down - line * by), is_color)?
            };
            match &mut opacity {
                Some(opacity) if !is_color => opacity[here..here + width].copy_from_slice(samples),
                _ => {
                    for (pixel, sample) in iter::zip(&mut pixels[here..], samples) {
                        pixel[channel] = *sample;
                    }
                }
            }
        }
    }
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let opaque = opacity.as_ref().map_or(u8::MAX, |opacity| opacity[at]);
        *pixel = colors.rgba(*pixel, opaque);
    }
    Ok(Pixels {
        own: (head.width, head.height),
        width: u32::try_from(width).map_err(|_| Error::Broken)?,
        height: u32::try_from(height).map_err(|_| Error::Broken)?,
        rgba: pixels.into_flattened(),
    })
}

/// The sample of a color that is `opaque`, which isn't nothing, from how it looks on one that is `white`.
fn off(white: u8, sample: u8, opaque: u8) -> u8 {
    let through = u64::from(u8::MAX - opaque) * u64::from(white);
    mean((u64::from(sample) * 255).saturating_sub(through), u64::from(opaque))
}

#[cfg(test)]
mod tests;
