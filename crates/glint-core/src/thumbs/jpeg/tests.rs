use super::*;
use crate::host::async_runtime::channel;
use crate::host::ipc::Channel;
use crate::testing::Scratch;
use crate::thumbs::{Key, Outcome, Phase, Reply, Thumbnail, Thumbs, Waiter, glance, settle, win};
use std::sync::Arc;

type Pixel = [u8; 4];

/// The bits of a scan, as they are written.
#[derive(Default)]
struct Written {
    bytes: Vec<u8>,
    byte: u8,
    count: u8,
}

impl Written {
    fn put(&mut self, number: i32, bits: u32) {
        for bit in (0..bits).rev() {
            self.byte = (self.byte << 1) | u8::from((number >> bit) & 1 == 1);
            self.count += 1;
            if self.count == 8 {
                self.bytes.push(self.byte);
                if self.byte == 0xFF {
                    self.bytes.push(0);
                }
                (self.byte, self.count) = (0, 0);
            }
        }
    }

    /// The number as what it differs by from the last one: its length as a code of 4 bits, and then itself.
    fn put_difference(&mut self, difference: i32) {
        let length = 32 - difference.unsigned_abs().leading_zeros();
        self.put(length.cast_signed(), 4);
        let number = if difference < 0 { difference - 1 } else { difference };
        self.put(number, length);
    }

    /// Ends with ones, up to a whole byte.
    fn end(&mut self) {
        while self.count > 0 {
            self.put(1, 1);
        }
    }
}

/// A progressive JPEG that has the averages of its blocks and nothing more.
#[derive(Clone)]
struct Made {
    width: u16,
    height: u16,
    /// How many blocks of each part are in a unit, across and down.
    parts: Vec<(u8, u8)>,
    /// Whether each part has a scan of its own.
    is_apart: bool,
    restart: u16,
    left_out: u8,
    /// What comes before the picture: marker and content.
    segments: Vec<(u8, Vec<u8>)>,
}

impl Made {
    /// One of 150 x 90 pixels, whose colors have a quarter as many blocks as the brightness.
    fn new() -> Self {
        Self {
            width: 150,
            height: 90,
            parts: vec![(2, 2), (1, 1), (1, 1)],
            is_apart: false,
            restart: 0,
            left_out: 0,
            segments: Vec::new(),
        }
    }

    /// The file of it, in which `level` gives the average of each part at a place, given in hundredths of the sides.
    fn file(&self, level: impl Fn(usize, usize, usize) -> i32) -> Vec<u8> {
        let mut file = vec![0xFF, 0xD8];
        let mut put = |marker: u8, content: &[u8]| {
            file.extend([0xFF, marker]);
            file.extend(u16::try_from(content.len() + 2).unwrap().to_be_bytes());
            file.extend(content);
        };
        for (marker, content) in &self.segments {
            put(*marker, content);
        }
        // Steps of 8: a number is as large as the average is over 128.
        put(0xDB, &[&[0][..], &[8; 64]].concat());
        let count = u8::try_from(self.parts.len()).unwrap();
        let (width, height) = (self.width.to_be_bytes(), self.height.to_be_bytes());
        let mut frame = vec![8, height[0], height[1], width[0], width[1], count];
        frame.extend(
            (1..)
                .zip(&self.parts)
                .flat_map(|(id, part)| [id, (part.0 << 4) | part.1, 0]),
        );
        put(0xC2, &frame);
        // 12 codes of 4 bits.
        put(
            0xC4,
            b"\0\0\0\0\x0C\0\0\0\0\0\0\0\0\0\0\0\0\0\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0A\x0B",
        );
        put(0xDD, &self.restart.to_be_bytes());
        let all: Vec<usize> = (0..self.parts.len()).collect();
        let scans: Vec<&[usize]> = if self.is_apart {
            all.chunks(1).collect()
        } else {
            vec![&all]
        };
        let read = Frame::read(&frame, true).unwrap();
        for scan in scans {
            let mut heading = vec![u8::try_from(scan.len()).unwrap()];
            heading.extend(scan.iter().flat_map(|part| [u8::try_from(part + 1).unwrap(), 0]));
            heading.extend([0, 0, self.left_out]);
            file.extend([0xFF, 0xDA]);
            file.extend(u16::try_from(heading.len() + 2).unwrap().to_be_bytes());
            file.extend(heading);
            file.extend(self.scan(scan, &read, &level));
        }
        file.extend([0xFF, 0xD9]);
        file
    }

    fn scan(&self, scan: &[usize], frame: &Frame, level: impl Fn(usize, usize, usize) -> i32) -> Vec<u8> {
        let is_alone = scan.len() == 1;
        let units = if is_alone {
            frame.blocks_of(frame.parts[scan[0]].blocks)
        } else {
            frame.units()
        };
        let (mut bits, mut last) = (Written::default(), [0; 3]);
        for unit in 0..units.0 * units.1 {
            if self.restart > 0 && unit > 0 && unit % usize::from(self.restart) == 0 {
                bits.end();
                let number = unit / usize::from(self.restart) - 1;
                bits.bytes.extend([0xFF, 0xD0 + u8::try_from(number % 8).unwrap()]);
                last = [0; 3];
            }
            for part in scan {
                let all = frame.parts[*part].blocks;
                let blocks = if is_alone { (1, 1) } else { all };
                let across = frame.blocks_of(all);
                for block in 0..blocks.0 * blocks.1 {
                    let x = unit % units.0 * blocks.0 + block % blocks.0;
                    let y = unit / units.0 * blocks.1 + block / blocks.0;
                    let number = (level(*part, x * 100 / across.0, y * 100 / across.1) - 128) >> self.left_out;
                    bits.put_difference(number - last[*part]);
                    last[*part] = number;
                }
            }
        }
        bits.end();
        bits.bytes
    }
}

/// How bright, how blue and how red the four quarters of a photo are: red, green, blue and yellow.
fn quarters(part: usize, x: usize, y: usize) -> i32 {
    let levels = match (x < 50, y < 50) {
        (true, true) => [76, 85, 230],
        (false, true) => [150, 44, 40],
        (true, false) => [60, 220, 107],
        (false, false) => [210, 16, 146],
    };
    levels[part]
}

/// The first letters of the colors in the four quarters of `pixels`, as they are read.
fn seen(pixels: &Pixels) -> String {
    let at = |x: u32, y: u32| {
        let (x, y) = (pixels.width * x / 4, pixels.height * y / 4);
        let place = usize_from_u64(u64::from(y * pixels.width + x));
        letter(pixels.bgra.as_chunks::<4>().0[place])
    };
    [at(1, 1), at(3, 1), at(1, 3), at(3, 3)].iter().collect()
}

fn letter([blue, green, red, alpha]: Pixel) -> char {
    assert_eq!(alpha, 255);
    match (red > 128, green > 128, blue > 128) {
        (true, false, false) => 'r',
        (false, true, false) => 'g',
        (false, false, true) => 'b',
        (true, true, false) => 'y',
        _ => '?',
    }
}

fn opened(file: &[u8]) -> Photo<Cursor<&[u8]>> {
    Photo::open(Cursor::new(file)).unwrap()
}

/// The thumbnail of the first scans of `file`.
fn of_first_scans(file: &[u8], size: u32) -> Option<Pixels> {
    let mut photo = Photo::open(Cursor::new(file))?;
    let first = photo.next_scan()?;
    let sides = photo.frame.as_ref().map(|frame| (frame.width, frame.height))?;
    own::upright(&photo.eighth(first, size)?, Kind::Tiff, sides, size).ok()
}

/// How far the colors of two pictures are from each other at the most.
#[track_caller]
fn apart(one: &Pixels, two: &Pixels) -> u8 {
    assert_eq!((one.width, one.height), (two.width, two.height));
    let apart = one.bgra.iter().zip(&two.bgra).map(|(one, two)| one.abs_diff(*two));
    apart.max().unwrap()
}

#[test]
fn the_first_scans_show_what_windows_makes_of_the_whole_file() {
    let layouts = [
        vec![(1, 1); 3],
        vec![(2, 2), (1, 1), (1, 1)],
        vec![(2, 1), (1, 1), (1, 1)],
        vec![(1, 1)],
    ];
    // Windows blends the colors between blocks that have fewer than the brightness, so these change slowly.
    let slope = |part: usize, x: usize, y: usize| {
        let (x, y) = (i32::try_from(x).unwrap(), i32::try_from(y).unwrap());
        [40 + x + y / 2, 110 + y / 8, 150 - x / 8][part]
    };
    for parts in layouts {
        for (is_apart, restart, left_out) in [(false, 0, 0), (true, 0, 0), (false, 3, 1), (true, 7, 0)] {
            // Whole blocks, but not whole units.
            let (width, height) = (152, 88);
            let parts = parts.clone();
            let file = Made {
                width,
                height,
                parts,
                is_apart,
                restart,
                left_out,
                ..Made::new()
            }
            .file(slope);
            let ours = of_first_scans(&file, 19).unwrap();
            let theirs = own::upright(&file, Kind::Jpeg, (152, 88), 19).unwrap();
            assert_eq!((ours.width, ours.height), (19, 11));
            let apart = apart(&ours, &theirs);
            assert!(apart <= 8, "{apart} in {is_apart}, {restart}, {left_out}");
        }
    }
    assert_eq!(seen(&of_first_scans(&Made::new().file(quarters), 19).unwrap()), "rgby");
}

#[test]
fn an_eighth_is_not_enough_for_a_large_thumbnail() {
    let file = Made::new().file(quarters);
    assert!(of_first_scans(&file, 19).is_some());
    assert!(of_first_scans(&file, 20).is_none());
}

/// Of all that isn't as it is understood here, Windows makes the thumbnail.
#[test]
fn a_damaged_file_is_left_to_windows() {
    let made = Made {
        restart: 5,
        ..Made::new()
    };
    let file = made.file(quarters);
    for end in 0..file.len() - 2 {
        assert!(of_first_scans(&file[..end], 19).is_none(), "{end}");
    }
    // Whatever is in it, it is read to an end.
    for at in 0..file.len() {
        for byte in [0, 1, 0x7F, 0xD9, 0xFF] {
            let mut file = file.clone();
            file[at] = byte;
            let _ = of_first_scans(&file, 19);
        }
    }
    // The largest steps there can be, of 16 bits.
    let steps = file.windows(2).position(|two| two == [0xFF, 0xDB]).unwrap();
    let largest = [&[0xFF, 0xDB, 0, 131, 0x10][..], &[0xFF; 128]].concat();
    let mut file = file;
    file.splice(steps..steps + 69, largest);
    assert_eq!(seen(&of_first_scans(&file, 19).unwrap()).len(), 4);
    let inks = Made {
        parts: vec![(1, 1); 4],
        ..Made::new()
    };
    let frame = [8, 0, 90, 0, 150, 4, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 4, 0x11, 0];
    assert_eq!(Frame::read(&frame, true).unwrap().parts.len(), inks.parts.len());
    assert!(Frame::read(&frame[..15], true).is_none());
}

/// An EXIF whose first list has these fields: tag, 3 for a number of 2 bytes or 4 for one of 4, and the number.
fn exif(fields: &[(u16, u16, u32)], has_more: bool) -> Vec<u8> {
    let mut exif = b"Exif\0\0MM\0\x2A\0\0\0\x08".to_vec();
    exif.extend(u16::try_from(fields.len()).unwrap().to_be_bytes());
    for (tag, kind, number) in fields {
        exif.extend(tag.to_be_bytes());
        exif.extend(kind.to_be_bytes());
        exif.extend(1_u32.to_be_bytes());
        let number = if *kind == 3 { number << 16 } else { *number };
        exif.extend(number.to_be_bytes());
    }
    exif.extend(u32::from(has_more).to_be_bytes());
    exif
}

#[test]
fn a_photo_is_upright_however_the_camera_was_held() {
    let ways = ["rgby", "gryb", "ybgr", "byrg", "rbgy", "bryg", "ygbr", "gyrb"];
    let folder = Scratch::new("thumbs-jpeg-held");
    let path = folder.path().join("photo.jpg");
    for (way, seen_so) in (1..).zip(ways) {
        let held = exif(&[(fields::ORIENTATION, 3, way)], false);
        let made = Made {
            segments: vec![(0xE1, held)],
            ..Made::new()
        };
        std::fs::write(&path, made.file(quarters)).unwrap();
        let ours = of_a_part(&path, 19).unwrap();
        assert_eq!(seen(&ours), seen_so, "{way}");
        // Upright, it is higher than wide.
        assert_eq!(ours.width < ours.height, way > 4, "{way}");
        assert_eq!(seen(&win::from_cache(&path, 19, HERE).unwrap()), seen_so, "{way}");
    }
}

/// Made by Windows' own provider, in this process, and not kept.
const HERE: glint_win::shell::Making = glint_win::shell::Making {
    here: true,
    kept: false,
};

#[test]
fn what_windows_shows_as_quickly_or_in_other_colors_is_left_to_it() {
    let folder = Scratch::new("thumbs-jpeg-left");
    let is_taken = |name: &str, segments: Vec<(u8, Vec<u8>)>, size: u32| {
        let path = folder.path().join(name);
        let made = Made {
            segments,
            ..Made::new()
        };
        std::fs::write(&path, made.file(quarters)).unwrap();
        of_a_part(&path, size).is_some()
    };
    assert!(is_taken("a.jpg", Vec::new(), 19) && is_taken("a.JFIF", Vec::new(), 19));
    assert!(!is_taken("a.png", Vec::new(), 19));
    assert!(is_taken("without.jpg", vec![(0xE1, exif(&[], false))], 19));
    assert!(!is_taken("with a small picture.jpg", vec![(0xE1, exif(&[], true))], 19));
    // The second list is where the first field leads to: 8 bytes, a count, one field and the end.
    let mut adobe = exif(&[(0x8769, 4, 26)], false);
    adobe.extend(&exif(&[(0xA001, 3, 2)], false)[14..]);
    assert!(!is_taken("adobe.jpg", vec![(0xE1, adobe)], 19));
    assert!(!is_taken(
        "not split.jpg",
        vec![(0xEE, b"Adobe\0\x64\0\0\0\0\0".to_vec())],
        19
    ));
    assert!(is_taken(
        "split.jpg",
        vec![(0xEE, b"Adobe\0\x64\0\0\0\0\x01".to_vec())],
        19
    ));
    assert!(!is_taken(
        "half a profile.jpg",
        vec![(0xE2, b"ICC_PROFILE\0\x01\x02half".to_vec())],
        19
    ));
}

/// The segments of a color profile in which red and blue have changed places.
fn swapped() -> Vec<(u8, Vec<u8>)> {
    let xyz = |x: u32, y: u32, z: u32| [b"XYZ \0\0\0\0".to_vec(), [x, y, z].map(u32::to_be_bytes).concat()].concat();
    let (red, green, blue) = (
        xyz(0x6FA2, 0x38F5, 0x0390),
        xyz(0x6299, 0xB785, 0x18DA),
        xyz(0x24A0, 0x0F84, 0xB6CF),
    );
    // Each number is the light to the power of 2.2.
    let curve = b"curv\0\0\0\0\0\0\0\x01\x02\x33\0\0".to_vec();
    let text = b"text\0\0\0\0none\0\0\0\0".to_vec();
    let name = [&b"desc\0\0\0\0\0\0\0\x05swap\0"[..], &[0; 79]].concat();
    let tags = [
        (b"desc", name),
        (b"cprt", text),
        (b"wtpt", xyz(0xF6D6, 0x1_0000, 0xD32D)),
        (b"rXYZ", blue),
        (b"gXYZ", green),
        (b"bXYZ", red),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let start = 128 + 4 + tags.len() * 12;
    let (mut table, mut content) = (u32::try_from(tags.len()).unwrap().to_be_bytes().to_vec(), Vec::new());
    for (tag, bytes) in tags {
        table.extend(tag);
        table.extend(u32::try_from(start + content.len()).unwrap().to_be_bytes());
        table.extend(u32::try_from(bytes.len()).unwrap().to_be_bytes());
        content.extend(bytes);
        content.resize(content.len().next_multiple_of(4), 0);
    }
    let size = u32::try_from(start + content.len()).unwrap().to_be_bytes();
    let head = [
        &size[..],
        b"\0\0\0\0\x02\x10\0\0mntrRGB XYZ ",
        &[0; 12],
        b"acsp",
        &[0; 28],
        &[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D],
    ];
    let mut profile = head.concat();
    profile.resize(128, 0);
    profile.extend(table);
    profile.extend(content);
    // In two parts, the second one first.
    let (one, two) = profile.split_at(200);
    let part = |number: u8, bytes: &[u8]| (0xE2, [PROFILE, &[number, 2], bytes].concat());
    vec![part(2, two), part(1, one)]
}

#[test]
fn a_photo_is_shown_in_the_colors_of_its_profile() {
    let folder = Scratch::new("thumbs-jpeg-profile");
    let path = folder.path().join("photo.jpg");
    let made = Made {
        segments: swapped(),
        ..Made::new()
    };
    std::fs::write(&path, made.file(quarters)).unwrap();
    let ours = of_a_part(&path, 19).unwrap();
    let theirs = win::from_cache(&path, 19, HERE).unwrap();
    assert_eq!(seen(&theirs), "bgr?", "Windows reads the profile");
    assert_eq!(seen(&ours), "bgr?");
}

/// The index of the pictures in a file, with their kinds, places from the start of the index, and lengths.
fn index(pictures: &[(u32, u32, u32)]) -> Vec<u8> {
    let mut index = b"MPF\0II\x2A\0\x08\0\0\0\x01\0\x02\xB0\x07\0".to_vec();
    index.extend(u32::try_from(pictures.len() * 16).unwrap().to_le_bytes());
    index.extend(26_u32.to_le_bytes());
    index.extend([0; 4]);
    for (kind, place, length) in pictures {
        index.extend([*kind, *length, *place, 0].map(u32::to_le_bytes).concat());
    }
    index
}

/// The kind of a camera's large preview.
const LARGE: u32 = 0x01_0002;

/// A preview, whose colors are the photo's the other way round here.
fn preview(width: u16, height: u16, segments: &[(u8, Vec<u8>)]) -> (Vec<u8>, u32) {
    let made = Made {
        width,
        height,
        segments: segments.to_vec(),
        ..Made::new()
    };
    let file = made.file(|part, x, y| quarters(part, 99_usize.saturating_sub(x), y));
    let length = u32::try_from(file.len()).unwrap();
    (file, length)
}

/// Saves a photo of 1200 x 800 pixels, which the camera was `held` for in this way, with `previews` behind it. `listed`
/// says of them what is in the index, by the place where they begin.
fn save(path: &Path, held: u32, previews: &[u8], listed: impl Fn(u32) -> Vec<(u32, u32, u32)>) {
    let made = |start| Made {
        width: 1200,
        height: 800,
        segments: vec![
            (0xE1, exif(&[(fields::ORIENTATION, 3, held)], false)),
            (0xE2, index(&listed(start))),
        ],
        ..Made::new()
    };
    // The places are counted from behind the mark of the index: 2 bytes, the EXIF, and 8 more before it.
    let before = 2 + made(0).segments[0].1.len() + 4 + 8;
    let length = made(0).file(quarters).len();
    let mut file = made(u32::try_from(length - before).unwrap()).file(quarters);
    assert_eq!(file.len(), length);
    file.extend(previews);
    std::fs::write(path, file).unwrap();
}

#[test]
fn a_photo_shows_the_preview_that_the_camera_saved_in_it() {
    let folder = Scratch::new("thumbs-jpeg-preview");
    let path = folder.path().join("photo.jpg");
    // It says of itself that the camera was held in another way.
    let own = [
        (0xE1, exif(&[(fields::ORIENTATION, 3, 3)], false)),
        (0xEE, b"Adobe\0\x64\0\0\0\0\x01".to_vec()),
    ];
    let (file, length) = preview(300, 200, &own);
    for (held, sides, colors) in [(1, (256, 171), "gryb"), (6, (171, 256), "ygbr")] {
        save(&path, held, &file, |start| {
            vec![(0x2003_0000, 0, 9), (LARGE, start, length)]
        });
        let made = of_a_part(&path, 256).unwrap();
        assert_eq!(
            ((made.width, made.height), seen(&made).as_str()),
            (sides, colors),
            "{held}"
        );
        assert!(of_a_part(&path, 301).is_none(), "nothing is large enough");
    }
}

#[test]
fn the_smallest_preview_that_is_enough_is_taken_if_it_shows_the_same() {
    let folder = Scratch::new("thumbs-jpeg-previews");
    let path = folder.path().join("photo.jpg");
    let ((small, of_small), (large, of_large)) = (preview(300, 200, &[]), preview(600, 400, &[]));
    let widths = |sizes: [u32; 4]| sizes.map(|size| of_a_part(&path, size).map(|pixels| pixels.width));
    save(&path, 1, &[&large[..], &small].concat(), |start| {
        vec![(LARGE, start, of_large), (LARGE - 1, start + of_large, of_small)]
    });
    assert_eq!(widths([256, 301, 600, 601]), [Some(256), Some(301), Some(600), None]);
    // A map of how bright it is, another cut of it, and places where nothing is.
    let (square, of_square) = preview(300, 300, &[]);
    save(&path, 1, &small, |start| vec![(0x05_0000, start, of_small)]);
    assert_eq!(widths([256; 4]), [None; 4]);
    save(&path, 1, &square, |start| vec![(LARGE, start, of_square)]);
    assert_eq!(widths([256; 4]), [None; 4]);
    save(&path, 1, &small, |start| {
        vec![
            (LARGE, start + 7, of_small),
            (LARGE, u32::MAX, 9),
            (LARGE, start, u32::MAX),
        ]
    });
    // Its first scans show it where they are enough.
    assert_eq!(widths([256, 151, 150, 20]), [None, None, Some(150), Some(20)]);
}

/// An EXIF with this `small` picture, of a photo that the camera was `held` for in this way.
fn exif_with(small: &[u8], held: u32) -> Vec<u8> {
    // A list of one field, the place of the next list, that list of two fields, and the picture.
    let (next, picture) = (26_u32, 56_u32);
    let mut whole = exif(&[(fields::ORIENTATION, 3, held)], false);
    whole.truncate(whole.len() - 4);
    whole.extend(next.to_be_bytes());
    let length = u32::try_from(small.len()).unwrap();
    whole.extend(&exif(&[(0x0201, 4, picture), (0x0202, 4, length)], false)[14..]);
    whole.extend(small);
    whole
}

/// The small picture of 160 x `height` pixels in a photo, whose colors are the photo's the other way round here, and black
/// where `is_bar` says.
fn small_picture(height: u16, is_bar: impl Fn(usize, usize) -> bool) -> Vec<u8> {
    let made = Made {
        width: 160,
        height,
        parts: vec![(1, 1); 3],
        ..Made::new()
    };
    made.file(|part, x, y| {
        if is_bar(x, y) {
            [0, 128, 128][part]
        } else {
            quarters(part, 99_usize.saturating_sub(x), y)
        }
    })
}

/// Saves a photo with these sides and this EXIF.
fn save_with(path: &Path, (width, height): (u16, u16), exif: Vec<u8>) {
    let photo = Made {
        width,
        height,
        segments: vec![(0xE1, exif)],
        ..Made::new()
    };
    std::fs::write(path, photo.file(quarters)).unwrap();
}

#[test]
fn a_photo_is_shown_at_once_by_the_small_picture_in_it() {
    let folder = Scratch::new("thumbs-jpeg-glance");
    let path = folder.path().join("photo.jpg");
    let shown = |sides: (u16, u16), exif: Vec<u8>| {
        save_with(&path, sides, exif);
        let small = at_a_glance(&path, 256)?;
        Some(((small.width, small.height), seen(&small)))
    };
    let of = |width, height, colors: &str| Some(((width, height), colors.to_owned()));
    let none = |_, _| false;
    // It is as large as the thumbnail, and turned like that.
    assert_eq!(
        shown((1200, 800), exif_with(&small_picture(107, none), 1)),
        of(256, 171, "gryb")
    );
    assert_eq!(
        shown((1200, 800), exif_with(&small_picture(107, none), 6)),
        of(171, 256, "ygbr")
    );
    // Most cameras save one that is 4 by 3, with black bars where the photo is another shape.
    let (above, beside) = (|_, y| !(6..93).contains(&y), |x, _| !(15..85).contains(&x));
    assert_eq!(
        shown((1200, 800), exif_with(&small_picture(120, above), 1)),
        of(256, 171, "gryb")
    );
    assert_eq!(
        shown((1200, 800), exif_with(&small_picture(120, above), 8)),
        of(171, 256, "rbgy")
    );
    assert_eq!(
        shown((800, 800), exif_with(&small_picture(120, beside), 1)),
        of(256, 256, "gryb")
    );
    // One that was cut since still has the small picture of what it was.
    assert_eq!(shown((1200, 800), exif_with(&small_picture(120, none), 1)), None);
    assert_eq!(shown((800, 1200), exif_with(&small_picture(107, none), 1)), None);
    // One that is a line would be made endlessly long for the photo to be in its middle.
    assert_eq!(shown((1200, 800), exif_with(&small_picture(1, none), 1)), None);
    // There is none, or it isn't where it is said to be.
    assert_eq!(shown((1200, 800), exif(&[(fields::ORIENTATION, 3, 1)], false)), None);
    let mut cut = exif_with(&small_picture(107, none), 1);
    cut.truncate(cut.len() - 9);
    assert_eq!(shown((1200, 800), cut), None);
    std::fs::rename(&path, folder.path().join("photo.png")).unwrap();
    assert!(at_a_glance(&folder.path().join("photo.png"), 256).is_none());
}

#[test]
fn the_small_picture_is_sent_before_the_thumbnail_is_made() {
    let folder = Scratch::new("thumbs-jpeg-early");
    let path = folder.path().join("photo.jpg");
    save_with(&path, (1200, 800), exif_with(&small_picture(107, |_, _| false), 1));
    let path = path.to_str().unwrap();
    let (sent, shown) = std::sync::mpsc::channel();
    let early = Channel::new(move |small: Thumbnail| sent.send(small).map_err(|_| crate::host::Error::Gone));
    let (thumb, mut answer) = channel(1);
    let waiter = Waiter {
        lane: "t".into(),
        seq: 1,
        ahead: false,
        glances: true,
        reply: Reply {
            thumb,
            early: Some(early),
        },
    };
    // Its threads begin with the first request, and here there is none.
    let Thumbs(shared) = Thumbs::default();
    shared.lock().want(Key::of(path, 256, 1, 2), path.into(), false, waiter);
    let next = || shared.lock().next(true).unwrap();
    settle(&shared, &next().key, || Outcome::NotCached);
    glance(&shared, &next());
    let small = shown.try_recv().unwrap().pixels.unwrap();
    assert_eq!((small.width, small.height), (256, 171));
    assert!(answer.try_recv().is_err());
    let make = next();
    assert_eq!(make.phase, Phase::Make);
    settle(&shared, &make.key, || Outcome::Nothing { lasting: false });
    assert!(Arc::ptr_eq(answer.try_recv().unwrap().pixels.as_ref().unwrap(), &small));
}

#[test]
fn a_photo_begins_as_one() {
    assert!(Photo::open(Cursor::new(b"\x89PNG")).is_none());
    assert!(opened(&Made::new().file(quarters)).next_scan().is_some());
}
