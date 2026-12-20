//! What an EPS file says and has in it besides its program: how large the drawing is, and the small pictures of it that
//! the program which saved it may have put in.

use memchr::memmem;
use std::io::{self, Read, Seek, SeekFrom};

/// What an EPS file that has more than the drawing in it starts with, before where each of its parts is.
const IN_PARTS: [u8; 4] = [0xC5, 0xD0, 0xD3, 0xC6];
/// The most bytes of a small picture.
const MAX_PICTURE: u64 = 64 << 20;
/// How much of a drawing's start, and of its end, has what it says of itself. It is as much as stet looks through.
const SAID_IN: u64 = 4096;
/// How much of a drawing's start its metadata is looked for in, where it says that it has some there: Illustrator's is
/// in the first 200 KB.
const METADATA_IN: u64 = 1 << 20;
/// The page of a drawing that doesn't say how large it is, in points: US Letter, which is stet's as well.
const LETTER: (f64, f64) = (612.0, 792.0);

/// Some of a file's bytes: where they start and how many they are.
#[derive(Clone, Copy, Debug)]
struct Part {
    start: u64,
    length: u64,
}

impl Part {
    /// Its first bytes, `most` of them at the most.
    fn first(self, most: u64) -> Self {
        Self {
            length: self.length.min(most),
            ..self
        }
    }

    /// Its last bytes, `most` of them at the most.
    fn last(self, most: u64) -> Self {
        let length = self.length.min(most);
        Self {
            start: self.start + (self.length - length),
            length,
        }
    }

    /// Its bytes, as many as the file has of them.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    fn of(self, file: &mut (impl Read + Seek)) -> io::Result<Vec<u8>> {
        file.seek(SeekFrom::Start(self.start))?;
        let mut bytes = Vec::new();
        file.take(self.length).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

/// Where the parts of an EPS file are.
struct Parts {
    drawing: Part,
    /// The small picture, if there may be one.
    tiff: Option<Part>,
}

impl Parts {
    /// Those of `file`, which is the drawing from its first byte to its last when it doesn't say that it has others.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    fn of(file: &mut (impl Read + Seek)) -> io::Result<Self> {
        // Where the drawing is and its length, then the same of a metafile and of a TIFF.
        let head = Part { start: 0, length: 28 }.of(file)?;
        let part = |start: [u8; 4], length: [u8; 4]| Part {
            start: u32::from_le_bytes(start).into(),
            length: u32::from_le_bytes(length).into(),
        };
        Ok(match head.as_chunks::<4>().0 {
            [IN_PARTS, drawing, its_length, _, _, tiff, tiffs_length] => Self {
                drawing: part(*drawing, *its_length),
                tiff: Some(part(*tiff, *tiffs_length)),
            },
            _ => Self {
                drawing: Part {
                    start: 0,
                    length: file.seek(SeekFrom::End(0))?,
                },
                tiff: None,
            },
        })
    }
}

/// The TIFF of the drawing that its file may have, which is for programs that can't draw it.
///
/// # Errors
///
/// When the file can't be read.
pub(crate) fn tiff(file: &mut (impl Read + Seek)) -> io::Result<Option<Vec<u8>>> {
    match Parts::of(file)?.tiff {
        Some(tiff) if (1..=MAX_PICTURE).contains(&tiff.length) => tiff.of(file).map(Some),
        _ => Ok(None),
    }
}

/// The small JPEG in the metadata that Illustrator writes into a drawing, with "Include Document Thumbnails" turned on.
///
/// # Errors
///
/// When the file can't be read.
pub(crate) fn jpeg(file: &mut (impl Read + Seek)) -> io::Result<Option<Vec<u8>>> {
    const HAS_METADATA: &[u8] = b"%ADO_ContainsXMP: MainFirst";
    const OPENS: &[u8] = b"<xmpGImg:image>";
    let drawing = Parts::of(file)?.drawing;
    // Most drawings have none, and no more is read of those.
    if memmem::find(&drawing.first(SAID_IN).of(file)?, HAS_METADATA).is_none() {
        return Ok(None);
    }
    let metadata = drawing.first(METADATA_IN).of(file)?;
    let picture = memmem::find(&metadata, OPENS).and_then(|at| metadata.get(at + OPENS.len()..));
    Ok(picture.and_then(|picture| {
        let end = memchr::memchr(b'<', picture)?;
        from_base64(picture.get(..end)?)
    }))
}

/// What is written in base64 in `text`, which is from XML: its lines end in a line break, or in one written as `&#xA;`.
/// None when anything else is in it.
fn from_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    // What was read and isn't a whole byte yet, and how many bits of it there are.
    let (mut read, mut bits) = (0_u32, 0_u32);
    let mut text = text.iter().copied();
    while let Some(letter) = text.next() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'&' => {
                text.by_ref().find(|letter| *letter == b';')?;
                continue;
            }
            _ if letter.is_ascii_whitespace() => continue,
            _ => return None,
        };
        read = (read << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            let [.., byte] = (read >> bits).to_be_bytes();
            bytes.push(byte);
        }
    }
    Some(bytes)
}

/// The boxes that a drawing says it fits in, each as where its left, its bottom, its right and its top are.
#[derive(Default)]
struct Boxes {
    /// The one in whole points.
    rough: Option<[f64; 4]>,
    /// The exact one, which newer programs write too.
    exact: Option<[f64; 4]>,
    /// They are at the drawing's end.
    at_its_end: bool,
}

impl Boxes {
    /// Takes in those in `text`, a part of the drawing. Of two of a kind the later one counts, as it does for stet.
    fn look_in(&mut self, text: &[u8]) {
        for line in text.split(|byte| matches!(byte, b'\n' | b'\r')) {
            if let Some(exact) = line.strip_prefix(b"%%HiResBoundingBox:") {
                self.exact = four_numbers(exact).or(self.exact);
            } else if let Some(rough) = line.strip_prefix(b"%%BoundingBox:") {
                self.at_its_end |= rough.trim_ascii() == b"(atend)";
                self.rough = four_numbers(rough).or(self.rough);
            }
        }
    }
}

/// The first four numbers in `line`.
fn four_numbers(line: &[u8]) -> Option<[f64; 4]> {
    let words = std::str::from_utf8(line).ok()?.split_whitespace();
    let mut numbers = words.filter_map(|word| word.parse().ok());
    Some([numbers.next()?, numbers.next()?, numbers.next()?, numbers.next()?])
}

/// How wide and high the drawing in `file` is, in points (72 to an inch), as it says itself. It is looked for where stet
/// looks for it, and one that says nothing there, or nothing that makes sense, is a page as it is for stet.
///
/// # Errors
///
/// When the file can't be read.
pub(super) fn size(file: &mut (impl Read + Seek)) -> io::Result<(f64, f64)> {
    let drawing = Parts::of(file)?.drawing;
    let mut boxes = Boxes::default();
    boxes.look_in(&drawing.first(SAID_IN).of(file)?);
    if boxes.at_its_end {
        boxes.look_in(&drawing.last(SAID_IN).of(file)?);
    }
    let size = boxes.exact.or(boxes.rough);
    let size = size.map(|[left, bottom, right, top]| (right - left, top - bottom));
    let is_one = |side: f64| side.is_finite() && side > 0.0;
    Ok(size
        .filter(|(width, height)| is_one(*width) && is_one(*height))
        .unwrap_or(LETTER))
}

#[cfg(test)]
pub(crate) mod testing {
    use super::IN_PARTS;

    /// An EPS file with `drawing` in it, and `tiff` as its small picture.
    pub(crate) fn in_parts(drawing: &[u8], tiff: &[u8]) -> Vec<u8> {
        let length = |bytes: &[u8]| u32::try_from(bytes.len()).expect("it is small");
        let mut file = IN_PARTS.to_vec();
        for word in [30, length(drawing), 0, 0, 30 + length(drawing), length(tiff)] {
            file.extend(word.to_le_bytes());
        }
        file.extend([0xFF, 0xFF]);
        file.extend(drawing);
        file.extend(tiff);
        file
    }

    /// A drawing as Illustrator writes it, with `base64` as the small picture in its metadata.
    pub(crate) fn with_metadata(base64: &str) -> Vec<u8> {
        let mut drawing = b"%!PS-Adobe-3.1 EPSF-3.0\r%ADO_DSC_Encoding: Windows Roman\r".to_vec();
        drawing.extend(b"%ADO_ContainsXMP: MainFirst\r%%BoundingBox: 0 0 40 20\r%%EndComments\r");
        // Its fonts and the like come first.
        drawing.extend(b"% procset\r".repeat(10_000));
        drawing.extend(b"<xmpGImg:format>JPEG</xmpGImg:format>\n<xmpGImg:image>");
        drawing.extend(base64.as_bytes());
        drawing.extend(b"</xmpGImg:image>\n");
        drawing
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{in_parts, with_metadata};
    use super::*;
    use std::io::Cursor;

    fn size_of(file: &[u8]) -> (f64, f64) {
        size(&mut Cursor::new(file)).expect("it is read")
    }

    fn jpeg_in(file: &[u8]) -> Option<Vec<u8>> {
        jpeg(&mut Cursor::new(file)).expect("it is read")
    }

    #[test]
    fn a_drawing_is_as_large_as_the_box_it_says_it_fits_in() {
        let of = |lines: &str| size_of(format!("%!PS-Adobe-3.0 EPSF-3.0\n{lines}\n").as_bytes());
        assert_eq!(of("%%BoundingBox: 0 0 200 100"), (200.0, 100.0));
        assert_eq!(of("%%BoundingBox: -10 20 30 25 % by hand"), (40.0, 5.0));
        assert_eq!(
            of("%%HiResBoundingBox: 0.5 0.25 100.75 50.5\n%%BoundingBox: 0 0 101 51"),
            (100.25, 50.25),
            "the exact one counts"
        );
        assert_eq!(of("%%BoundingBox: 0 0 1 1\r%%BoundingBox: 0 0 7 9\r"), (7.0, 9.0));
        // One that can't be is none, as for stet.
        for none in [
            "",
            "%%BoundingBox: 0 0 200",
            "%%BoundingBox: 5 5 5 5",
            "%%BoundingBox: 9 9 0 0",
            "%%BoundingBox: 0 0 inf 10",
            "%%BoundingBox: \u{e9} 0 0",
        ] {
            assert_eq!(of(none), LETTER, "{none:?}");
        }
    }

    #[test]
    fn a_drawing_may_say_its_size_at_its_end() {
        let mut drawing = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: (atend)\n".to_vec();
        drawing.extend(b"newpath\n".repeat(2000));
        assert_eq!(size_of(&drawing), LETTER);
        drawing.extend(b"%%Trailer\n%%BoundingBox: 0 0 30 40\n%%EOF\n");
        assert_eq!(size_of(&drawing), (30.0, 40.0));
        // Of one that has other parts too, the end is where the drawing's own is.
        assert_eq!(size_of(&in_parts(&drawing, &[b'\n'; 9000])), (30.0, 40.0));
    }

    #[test]
    fn a_small_tiff_is_read_where_the_file_says_it_is() {
        let inside = |bytes: &[u8]| tiff(&mut Cursor::new(bytes)).expect("it is read");
        let drawing = b"%!PS-Adobe-3.0 EPSF-3.0\n";
        assert_eq!(inside(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\n"), None);
        assert_eq!(
            inside(b"%!PS"),
            None,
            "shorter than the start of one that has a picture"
        );
        assert_eq!(inside(&in_parts(drawing, &[])), None);
        assert_eq!(inside(&in_parts(drawing, b"II*")), Some(b"II*".to_vec()));
        let mut huge = in_parts(drawing, b"II*");
        huge[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(inside(&huge), None, "it says it has 4 GB of it");
    }

    #[test]
    fn a_small_jpeg_is_read_from_the_drawings_metadata() {
        let drawing = with_metadata("/9j/&#xA;4AAQ&#xA;\n SkY=");
        let picture = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46];
        assert_eq!(jpeg_in(&drawing).as_deref(), Some(&picture[..]));
        assert_eq!(jpeg_in(&in_parts(&drawing, b"II*")).as_deref(), Some(&picture[..]));
        for broken in ["/9j/*", "/9j/&#xA"] {
            assert_eq!(jpeg_in(&with_metadata(broken)), None, "{broken}");
        }
        // Nothing is looked for in one that doesn't say it has metadata.
        let said = memmem::find(&drawing, b"MainFirst").expect("it says so");
        let mut without = drawing;
        without[said..said + 4].copy_from_slice(b"None");
        assert_eq!(jpeg_in(&without), None);
    }
}
