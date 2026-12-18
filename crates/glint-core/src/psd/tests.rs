use super::*;
use std::cell::Cell;
use std::io::Cursor;

const GRAY: u16 = 1;
const PALETTE: u16 = 2;
const RGB: u16 = 3;
const CMYK: u16 = 4;
const LAB: u16 = 9;

/// A document of `width` x `height`, whose channels are each written as their rows are in a file.
#[derive(Clone)]
struct Document {
    large: bool,
    packed: bool,
    width: u32,
    height: u32,
    depth: u16,
    mode: u16,
    /// What there is to the colors beside the channels.
    colors: Vec<u8>,
    resources: Vec<(u16, Vec<u8>)>,
    /// How many layers it says it has.
    layers: Option<i16>,
    channels: Vec<Vec<u8>>,
}

impl Document {
    fn new(mode: u16, width: u32, height: u32, channels: &[&[u8]]) -> Self {
        Self {
            large: false,
            packed: false,
            width,
            height,
            depth: 8,
            mode,
            colors: Vec::new(),
            resources: Vec::new(),
            layers: None,
            channels: channels.iter().map(|channel| channel.to_vec()).collect(),
        }
    }

    /// How long a part is, as the document has it.
    fn length(&self, length: usize) -> Vec<u8> {
        if self.large {
            (length as u64).to_be_bytes().to_vec()
        } else {
            u32::try_from(length).unwrap().to_be_bytes().to_vec()
        }
    }

    fn written(&self) -> Vec<u8> {
        let mut file = b"8BPS".to_vec();
        file.extend(if self.large { [0, 2] } else { [0, 1] });
        file.extend([0; 6]);
        file.extend(u16::try_from(self.channels.len()).unwrap().to_be_bytes());
        file.extend(self.height.to_be_bytes());
        file.extend(self.width.to_be_bytes());
        file.extend(self.depth.to_be_bytes());
        file.extend(self.mode.to_be_bytes());
        file.extend(u32::try_from(self.colors.len()).unwrap().to_be_bytes());
        file.extend(&self.colors);
        let mut resources = Vec::new();
        for (kind, data) in &self.resources {
            resources.extend(b"8BIM");
            resources.extend(kind.to_be_bytes());
            // A name of three letters, which its length makes an even number.
            resources.extend(b"\x03one");
            resources.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
            resources.extend(data);
            resources.extend(vec![0; data.len() % 2]);
        }
        file.extend(u32::try_from(resources.len()).unwrap().to_be_bytes());
        file.extend(resources);
        let layers = self.layers.map_or_else(Vec::new, |count| {
            // The layers themselves, of which nothing is read.
            let info = [&count.to_be_bytes()[..], &[7; 30]].concat();
            [self.length(info.len()), info, vec![7; 6]].concat()
        });
        file.extend(self.length(layers.len()));
        file.extend(layers);
        let rows = self.channels.iter();
        let rows: Vec<_> = rows
            .flat_map(|channel| channel.chunks(channel.len() / self.height as usize))
            .collect();
        if self.packed {
            let rows: Vec<_> = rows.into_iter().map(packed).collect();
            file.extend([0, 1]);
            for row in &rows {
                if self.large {
                    file.extend(u32::try_from(row.len()).unwrap().to_be_bytes());
                } else {
                    file.extend(u16::try_from(row.len()).unwrap().to_be_bytes());
                }
            }
            file.extend(rows.concat());
        } else {
            file.extend([0, 0]);
            file.extend(rows.concat());
        }
        file
    }

    /// Its picture, as [`read`] gives it.
    ///
    /// # Errors
    ///
    /// As [`read`].
    fn read(&self) -> Result<Flattened, Error> {
        of(self.written())
    }

    /// The pixels of its picture.
    fn pixels(&self) -> Vec<[u8; 4]> {
        match self.read() {
            Ok(Flattened::Pixels(pixels)) => {
                assert_eq!((pixels.width, pixels.height), (self.width, self.height));
                pixels.rgba.as_chunks().0.to_vec()
            }
            other => panic!("{other:?}"),
        }
    }
}

/// The picture of the document whose file is `file`.
///
/// # Errors
///
/// As [`read`].
fn of(file: Vec<u8>) -> Result<Flattened, Error> {
    read(Cursor::new(file), 1 << 20, || true)
}

/// `row` in `PackBits`: what there are three or more of as a run, with the byte that means nothing after each.
fn packed(row: &[u8]) -> Vec<u8> {
    let mut packed = Vec::new();
    for run in row.chunk_by(|a, b| a == b) {
        for run in run.chunks(128) {
            let count = u8::try_from(run.len()).unwrap();
            if count > 2 {
                packed.extend([(257 - u16::from(count)).to_le_bytes()[0], run[0], 128]);
            } else {
                packed.push(count - 1);
                packed.extend(run);
            }
        }
    }
    packed
}

/// What Photoshop says of the JPEG it keeps, and the JPEG.
fn thumbnail_of(jpeg: &[u8]) -> (u16, Vec<u8>) {
    (1036, [&[0, 0, 0, 1][..], &[0; 24], jpeg].concat())
}

/// That the document has no flattened picture.
const NOT_FLATTENED: [u8; 9] = [0, 0, 0, 1, 0, 0, 0, 0, 0];

#[test]
fn a_picture_is_read_packed_or_not_from_a_document_of_either_size() {
    let mut document = Document::new(
        RGB,
        3,
        2,
        &[&[255, 0, 0, 9, 9, 9], &[0, 255, 0, 9, 9, 9], &[0, 0, 255, 9, 9, 9]],
    );
    let pixels = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    let pixels = [pixels, [[9, 9, 9, 255]; 3]].concat();
    for (large, packed, layers) in [
        (false, false, None),
        (false, true, Some(2)),
        (true, false, Some(1)),
        (true, true, None),
    ] {
        document = Document {
            large,
            packed,
            layers,
            ..document
        };
        assert_eq!(document.pixels(), pixels, "large: {large}, packed: {packed}");
    }
}

#[test]
fn every_color_mode_is_shown_as_the_screen_has_it() {
    let shown = |document: &Document| {
        document
            .pixels()
            .iter()
            .map(|&[r, g, b, _]| [r, g, b])
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&Document::new(GRAY, 2, 1, &[&[0, 200]])), [[0; 3], [200; 3]]);
    // A duotone, as the gray it is made of. Its inks are between.
    let duotone = Document {
        colors: vec![1; 500],
        ..Document::new(8, 2, 1, &[&[0, 200]])
    };
    assert_eq!(shown(&duotone), [[0; 3], [200; 3]]);
    // A set bit is black, and each row begins with a byte of its own.
    let bitmap = Document {
        depth: 1,
        ..Document::new(0, 9, 2, &[&[0b1000_0000, 0b1000_0000, 0, 0]])
    };
    let mut bits = vec![[255; 3]; 18];
    bits[0] = [0; 3];
    bits[8] = [0; 3];
    assert_eq!(shown(&bitmap), bits);
    let palette = |color| (0..=255_u8).map(move |at| if at == 7 { color } else { 0 });
    let indexed = Document {
        colors: palette(10).chain(palette(20)).chain(palette(30)).collect(),
        ..Document::new(PALETTE, 2, 1, &[&[7, 8]])
    };
    assert_eq!(shown(&indexed), [[10, 20, 30], [0; 3]]);
    // Photoshop keeps how much paper an ink leaves bare: none but the cyan, the magenta, the black, and all of them.
    let inks = Document::new(
        CMYK,
        5,
        1,
        &[
            &[255, 0, 255, 255, 0],
            &[255, 255, 0, 255, 0],
            &[255, 255, 255, 255, 0],
            &[255, 255, 255, 0, 0],
        ],
    );
    let shown_inks = shown(&inks);
    assert_eq!(
        shown_inks[..4],
        [[255, 255, 255], [0, 174, 239], [236, 0, 140], [35, 31, 32]]
    );
    assert!(shown_inks[4].iter().all(|light| *light < 10), "{:?}", shown_inks[4]);
    // White, black, and sRGB's own red, which is (54.3, 80.8, 69.9) in Lab.
    let lab = Document::new(LAB, 3, 1, &[&[255, 0, 138], &[128, 128, 209], &[128, 128, 198]]);
    for (shown, color) in iter::zip(shown(&lab), [[255, 255, 255], [0, 0, 0], [255, 0, 0]]) {
        let far = iter::zip(shown, color)
            .map(|(shown, color)| shown.abs_diff(color))
            .max();
        assert!(far <= Some(3), "{shown:?} for {color:?}");
    }
}

#[test]
fn samples_of_more_bits_are_shown_in_eight() {
    let word = Document {
        depth: 16,
        ..Document::new(GRAY, 2, 1, &[&[0x80, 0xFF, 0xFF, 0xFF]])
    };
    assert_eq!(word.pixels(), [[0x80, 0x80, 0x80, 255], [255; 4]]);
    // Light as it is: a fifth of it looks half as bright. There can be more than a screen has, and no number at all.
    let light: Vec<u8> = [0., 0.2159, 1., 40., -1., f32::NAN]
        .iter()
        .flat_map(|light: &f32| light.to_be_bytes())
        .collect();
    let mut float = Document {
        depth: 32,
        ..Document::new(GRAY, 6, 1, &[&light])
    };
    for packed in [false, true] {
        float.packed = packed;
        let seen: Vec<_> = float.pixels().iter().map(|pixel| pixel[0]).collect();
        assert_eq!(seen, [0, 128, 255, 255, 0, 0]);
    }
}

#[test]
fn what_is_see_through_is_taken_off_the_white_it_is_on() {
    // Red, half of it, and nothing: the colors are as they look on white.
    let mut document = Document::new(
        RGB,
        3,
        1,
        &[&[255, 255, 255], &[0, 127, 255], &[0, 127, 255], &[255, 128, 0]],
    );
    document.layers = Some(-1);
    assert_eq!(document.pixels(), [[255, 0, 0, 255], [255, 0, 0, 128], [0; 4]]);
    // With as many layers as it says, the channel after the colors is a selection that was saved.
    document.layers = Some(1);
    assert_eq!(
        document.pixels(),
        [[255, 0, 0, 255], [255, 127, 127, 255], [255, 255, 255, 255]]
    );
    // In Lab white is no more yellow than blue. This is half a gray.
    let lab = Document {
        layers: Some(-1),
        ..Document::new(LAB, 1, 1, &[&[191], &[128], &[128], &[128]])
    };
    let [[red, green, blue, 128]] = lab.pixels()[..] else {
        panic!("{:?}", lab.pixels());
    };
    assert!(
        red == green && green == blue && red.abs_diff(119) < 3,
        "{red} {green} {blue}"
    );
    let indexed = Document {
        colors: vec![9; 768],
        resources: vec![(1047, vec![0, 3])],
        ..Document::new(PALETTE, 2, 1, &[&[3, 4]])
    };
    assert_eq!(indexed.pixels(), [[0; 4], [9, 9, 9, 255]]);
}

#[test]
fn a_picture_larger_than_there_is_room_for_is_made_smaller() {
    let made = |document: &Document, most| match read(Cursor::new(document.written()), most, || true) {
        Ok(Flattened::Pixels(pixels)) => pixels,
        other => panic!("{other:?}"),
    };
    let gray = Document::new(GRAY, 3, 3, &[&[0, 100, 10, 100, 200, 30, 6, 8, 77]]);
    assert_eq!(made(&gray, 36).rgba.len(), 36);
    let smaller = made(&gray, 35);
    assert_eq!((smaller.own, smaller.width, smaller.height), ((3, 3), 2, 2));
    let shades: Vec<_> = smaller.rgba.chunks(4).map(|pixel| pixel[0]).collect();
    assert_eq!(
        shades,
        [100, 20, 7, 77],
        "the blocks at the edges are what is left of them"
    );
    // Colors of a palette aren't averaged: 1 and 3 don't make 2.
    let indexed = Document {
        colors: (0..768_u16).map(|at| at.to_le_bytes()[0]).collect(),
        ..Document::new(PALETTE, 2, 2, &[&[1, 3, 3, 3]])
    };
    assert_eq!(made(&indexed, 4).rgba, [1, 1, 1, 255]);
    assert!(
        read(Cursor::new(gray.written()), 3, || true).is_err(),
        "there is no room"
    );
}

#[test]
fn the_small_jpeg_stands_in_for_a_picture_that_isnt_there() {
    let jpeg = b"\xFF\xD8\xFF and so on";
    let mut document = Document::new(RGB, 1, 1, &[&[255], &[255], &[255]]);
    document.resources = vec![thumbnail_of(jpeg)];
    assert_eq!(document.pixels(), [[255; 4]], "not while there is the picture");
    document.resources.push((1057, NOT_FLATTENED.to_vec()));
    assert_eq!(document.read().unwrap(), Flattened::Thumbnail(jpeg.to_vec()));
    document.resources.remove(0);
    assert!(matches!(document.read(), Err(Error::NotFlattened)));
    // Multichannel, and one that ends in the middle of its picture.
    let multichannel = Document {
        resources: vec![thumbnail_of(jpeg)],
        ..Document::new(7, 1, 1, &[&[255]])
    };
    assert_eq!(multichannel.read().unwrap(), Flattened::Thumbnail(jpeg.to_vec()));
    let mut cut = Document {
        mode: RGB,
        channels: vec![vec![1]; 3],
        ..multichannel
    }
    .written();
    cut.pop();
    assert_eq!(of(cut).unwrap(), Flattened::Thumbnail(jpeg.to_vec()));
    // One whose pixels aren't a JPEG is none.
    document.resources.push((1036, vec![0; 40]));
    assert!(matches!(document.read(), Err(Error::NotFlattened)));
}

#[test]
fn a_broken_document_is_refused_wherever_it_is_broken() {
    let documents = [(false, false), (false, true), (true, true)].map(|(large, packed)| Document {
        large,
        packed,
        layers: Some(-1),
        colors: vec![1; 768],
        resources: vec![(1057, vec![1; 9]), thumbnail_of(b"\xFF\xD8\xFF")],
        ..Document::new(RGB, 4, 2, &[&[1; 8], &[2; 8], &[3; 8], &[4; 8]])
    });
    for file in documents.map(|document| document.written()) {
        for end in 0..file.len() {
            // Cut short, it is shown by its small JPEG at most.
            assert!(!matches!(of(file[..end].to_vec()), Ok(Flattened::Pixels(_))), "{end}");
        }
        for at in 0..file.len() {
            for byte in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut file = file.clone();
                file[at] = byte;
                // Whatever comes of it, it comes to an end.
                of(file).ok();
            }
        }
    }
    assert!(matches!(of(b"8BPX".to_vec()), Err(Error::Broken)));
    assert!(matches!(of(Vec::new()), Err(Error::Broken)));
}

#[test]
fn a_picture_nobody_waits_for_isnt_read_to_its_end() {
    let file = Document::new(GRAY, 1, 100, &[&[5; 100]]).written();
    let asked = Cell::new(0);
    let goes_on = || {
        asked.set(asked.get() + 1);
        asked.get() < 3
    };
    assert!(matches!(
        read(Cursor::new(file), 1 << 20, goes_on),
        Err(Error::Unwanted)
    ));
    assert_eq!(asked.get(), 3);
}
