//! Recipes made of real files, by Windows' codecs.

use super::*;
use crate::plugins::files::How;
use crate::testing::{Scratch, pdf_page};
use glint_model::custom::Target;
use glint_model::paths::into_text;
use glint_model::plugins::picture::{Flip, Seen};
use glint_model::plugins::{Grant, Permission, Read};
use std::fs::{self, File};
use std::path::PathBuf;

/// The blue, green, red and alpha of a pixel.
type Pixel = [u8; 4];

const RED: Pixel = [0, 0, 255, 255];
const GREEN: Pixel = [0, 255, 0, 255];
const BLUE: Pixel = [255, 0, 0, 255];
const BLACK: Pixel = [0, 0, 0, 255];
const WHITE: Pixel = [255; 4];

const fn size(width: u32, height: u32) -> Size {
    Size { width, height }
}

/// A folder of files that a plugin may read.
struct World {
    scratch: Scratch,
    files: Files,
    pictures: Pictures,
}

impl World {
    /// `name` is one that no other test has.
    fn new(name: &str) -> Self {
        glint_win::com::mta();
        let scratch = Scratch::new(name);
        fs::create_dir(scratch.path().join("chosen")).unwrap();
        let permission = Permission {
            grants: vec![Grant::Read(Read::Chosen)],
            reason: "To test".into(),
        };
        let files = Files::new(&[permission], &[], Vec::new());
        let target = Target {
            path: scratch.path().join("chosen"),
            is_folder: true,
        };
        files.give(1, How::Chosen, &[target]).expect("its name is text");
        Self {
            scratch,
            files,
            pictures: Pictures::new(),
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.scratch.path().join("chosen").join(name)
    }

    /// The picture that a new file has which is called `name` and consists of these `bytes`.
    fn file(&self, name: &str, bytes: &[u8]) -> Picture {
        fs::write(self.at(name), bytes).unwrap();
        seen(self.at(name))
    }

    /// All of `picture`.
    #[track_caller]
    fn whole(&self, picture: &Picture) -> Pixels {
        let made = Making::new(Some(&self.files), &|| true).make(picture, Use::Kept);
        let made = made.expect("it can be made");
        assert_eq!(
            (made.pixels.width, made.pixels.height),
            (made.size.width, made.size.height)
        );
        Arc::unwrap_or_clone(made.pixels)
    }

    /// `picture` as it is seen `within` so many pixels.
    #[track_caller]
    fn drawn(&self, picture: &Picture, within: Size) -> Pixels {
        self.drawn_in(picture, frame(within))
    }

    #[track_caller]
    fn drawn_in(&self, picture: &Picture, frame: Frame) -> Pixels {
        let drawn = self.pictures.drawn(&self.files, picture, frame, &|| true);
        Arc::unwrap_or_clone(drawn.expect("it can be made").pixels)
    }
}

/// So many pixels of a screen that has one for each of a picture's.
const fn frame(size: Size) -> Frame {
    Frame { size, density: 1.0 }
}

/// The picture that the file at `path` has.
fn seen(path: PathBuf) -> Picture {
    Picture {
        from: Source::Item(Seen {
            path: into_text(path),
            changed: 0,
            page: None,
            second: None,
        }),
        steps: vec![],
    }
}

fn with(picture: &Picture, steps: impl IntoIterator<Item = Step>) -> Picture {
    let mut picture = picture.clone();
    picture.steps.extend(steps);
    picture
}

/// A picture with this pixel at each place.
fn dots(width: u32, height: u32, pixel: impl Fn(u32, u32) -> Pixel) -> Pixels {
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    Pixels {
        width,
        height,
        bgra: places.flat_map(|(x, y)| pixel(x, y)).collect(),
    }
}

/// A photo of four quarters.
fn quarters(width: u32, height: u32) -> Pixels {
    dots(width, height, |x, y| match (x < width / 2, y < height / 2) {
        (true, true) => RED,
        (false, true) => GREEN,
        (true, false) => BLUE,
        (false, false) => BLACK,
    })
}

/// The pixel at a place, given in hundredths of the width and of the height.
fn pixel(picture: &Pixels, across: u32, down: u32) -> Pixel {
    let at = usize_from_u64(u64::from(
        picture.height * down / 100 * picture.width + picture.width * across / 100,
    ));
    picture.bgra.as_chunks::<4>().0[at]
}

#[track_caller]
fn is_like(pixel: Pixel, expected: Pixel) {
    let is_like = pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 40);
    assert!(is_like, "{pixel:?} instead of {expected:?}");
}

/// The JPEG `bytes` of a camera that was held as `orientation` says (the tag of EXIF's with that name).
fn held(bytes: &[u8], orientation: u8) -> Vec<u8> {
    let exif = [
        &b"\xFF\xE1\x00\x22Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0"[..],
        &[orientation],
        b"\0\0\0\0\0\0",
    ];
    [&bytes[..2], &exif.concat(), &bytes[2..]].concat()
}

#[test]
fn a_photo_is_upright_however_the_camera_was_held() {
    let world = World::new("pictures-held");
    let photo = quarters(64, 32);
    let jpeg = written::written(photo.clone(), Format::Jpeg, 100.0).expect("a JPEG");
    let ways: [&[Step]; 8] = [
        &[],
        &[Step::Flip(Flip::Sideways)],
        &[Step::Turn(2)],
        &[Step::Flip(Flip::UpsideDown)],
        &[Step::Turn(1), Step::Flip(Flip::Sideways)],
        &[Step::Turn(1)],
        &[Step::Turn(3), Step::Flip(Flip::Sideways)],
        &[Step::Turn(3)],
    ];
    for (way, orientation) in ways.iter().zip(1..) {
        let upright = Picture {
            from: Source::Pixels {
                size: size(64, 32),
                bytes: photo.bgra.clone().into(),
            },
            steps: way.to_vec(),
        };
        // Red and blue changed places, as a plugin has them the other way around.
        let upright = world.whole(&upright);
        let taken = world.file(&format!("{orientation}.jpg"), &held(&jpeg, orientation));
        assert_eq!(
            super::size(&world.files, &taken, &|| true),
            Ok((size(upright.width, upright.height), 1))
        );
        for made in [world.whole(&taken), world.drawn(&taken, size(16, 16))] {
            let is_wide = made.width > made.height;
            assert_eq!(is_wide, upright.width > upright.height, "{orientation}");
            for (across, down) in [(25, 25), (75, 25), (25, 75), (75, 75)] {
                let [red, green, blue, alpha] = pixel(&upright, across, down);
                is_like(pixel(&made, across, down), [blue, green, red, alpha]);
            }
        }
        let small = world.drawn(&taken, size(16, 16));
        assert_eq!(small.width.max(small.height), 16);
    }
}

#[test]
fn a_file_has_the_picture_that_was_written() {
    let world = World::new("pictures-written");
    let clear = dots(40, 30, |x, y| {
        let part = |of: u32| u8::try_from(of * 6).expect("a small one");
        // What can't be seen at all has no color to keep.
        if x == 0 {
            [0; 4]
        } else {
            [part(x), part(y), 200, part(x)]
        }
    });
    for (format, name) in [(Format::Png, "a.png"), (Format::Tiff, "a.tif")] {
        let bytes = written::written(clear.clone(), format, 85.0).expect("a file");
        assert_eq!(world.whole(&world.file(name, &bytes)), clear, "{name}");
    }
    // There is nothing see-through in these.
    for (format, name) in [(Format::Bmp, "a.bmp"), (Format::Jpeg, "a.jpg")] {
        let bytes = written::written(clear.clone(), format, 95.0).expect("a file");
        let made = world.whole(&world.file(name, &bytes));
        is_like(pixel(&made, 0, 0), WHITE);
        is_like(pixel(&made, 99, 99), [235, 176, 203, 255]);
    }
    let gif = written::written(quarters(40, 30), Format::Gif, 85.0).expect("a GIF");
    let gif = world.whole(&world.file("a.gif", &gif));
    is_like(pixel(&gif, 25, 25), RED);
    is_like(pixel(&gif, 75, 25), GREEN);
    // What is better is larger.
    let rough = dots(64, 64, |x, y| {
        [u8::try_from(x * y % 251).expect("a small one"), 90, 120, 255]
    });
    let [good, bad] = [100.0, 20.0].map(|quality| written::written(rough.clone(), Format::Jpeg, quality));
    assert!(good.expect("a JPEG").len() > 2 * bad.expect("a JPEG").len());
}

#[test]
fn a_page_of_a_pdf_is_as_sharp_as_it_is_large() {
    let world = World::new("pictures-pdf");
    // Its left half is blue.
    let pdf = pdf_page((200, 100), "0 0 1 rg 0 0 100 100 re f");
    let page = world.file("a.pdf", pdf.as_bytes());
    assert_eq!(super::size(&world.files, &page, &|| true), Ok((size(267, 133), 1)));
    let large = Frame {
        size: size(2000, 2000),
        density: 10.0,
    };
    let large = world.drawn_in(&page, large);
    assert_eq!(large.width, 2000);
    let row = &large.bgra.as_chunks::<4>().0[..2000];
    let between = row.iter().filter(|pixel| **pixel != BLUE && **pixel != WHITE).count();
    assert!(between <= 2, "{between} pixels between the halves");
    let small = with(&page, [Step::Fit(size(100, 100)), Step::Turn(1)]);
    let small = world.whole(&small);
    assert_eq!((small.width, small.height), (50, 100));
    is_like(pixel(&small, 50, 20), BLUE);
    let mut second = page;
    if let Source::Item(seen) = &mut second.from {
        seen.page = Some(2);
    }
    let missing = super::size(&world.files, &second, &|| true);
    assert_eq!(missing, Err(Failure::Broken("no page 2: there are 1".into())));
}

#[test]
fn a_gif_has_a_page_for_each_of_its_pictures() {
    let world = World::new("pictures-gif");
    let colors = [0xFF, 0, 0, 0, 0xFF, 0];
    // One pixel each: the first color, and then the second one.
    let [first, second] = [0x44, 0x4C].map(|pixel| [&b",\0\0\0\0\x01\0\x01\0\0\x02\x02"[..], &[pixel, 1, 0]].concat());
    let gif = [&b"GIF89a\x01\0\x01\0\x80\0\0"[..], &colors, &first, &second, b";"].concat();
    let picture = world.file("a.gif", &gif);
    assert_eq!(super::size(&world.files, &picture, &|| true), Ok((size(1, 1), 2)));
    let mut next = picture.clone();
    if let Source::Item(seen) = &mut next.from {
        seen.page = Some(2);
    }
    assert_eq!(world.whole(&picture), dots(1, 1, |_, _| RED));
    assert_eq!(world.whole(&next), dots(1, 1, |_, _| GREEN));
}

/// A drawing that is all green.
#[derive(Debug)]
struct Green;

impl Drawing for Green {
    fn size(&self) -> (f32, f32) {
        (10.0, 20.0)
    }

    fn at(&self, size: Size) -> Option<Pixels> {
        Some(dots(size.width, size.height, |_, _| GREEN))
    }
}

#[test]
fn an_svg_is_drawn_by_who_said_so() {
    let world = World::new("pictures-svg");
    let text = b"<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    read_svgs_by(|bytes| {
        let is_svg = bytes.windows(4).any(|part| part == b"<svg");
        is_svg.then(|| Box::new(Green) as Box<dyn Drawing>)
    });
    let given = Picture {
        from: Source::File(text.to_vec().into()),
        steps: vec![],
    };
    for picture in [given, world.file("a.svg", text)] {
        assert_eq!(world.whole(&picture), dots(10, 20, |_, _| GREEN));
        assert_eq!(world.drawn(&picture, size(100, 100)), dots(10, 20, |_, _| GREEN));
        for (density, width, height) in [(2.0, 20, 40), (9.0, 50, 100)] {
            let frame = Frame {
                size: size(100, 100),
                density,
            };
            assert_eq!(world.drawn_in(&picture, frame), dots(width, height, |_, _| GREEN));
        }
    }
    let broken = super::size(&world.files, &world.file("b.svg", b"nothing"), &|| true);
    assert!(matches!(broken, Err(Failure::Broken(_))), "{broken:?}");
}

#[test]
fn a_photo_is_read_once_for_a_page() {
    let world = World::new("pictures-kept");
    let png = written::written(quarters(400, 200), Format::Png, 85.0).expect("a PNG");
    let photo = world.file("a.png", &png);
    let brighter = |brightness| Step::Adjust {
        brightness,
        contrast: 0.0,
        saturation: 0.0,
    };
    let place = size(100, 100);
    let first = world.drawn(&with(&photo, [brighter(0.1)]), place);
    assert_eq!((first.width, first.height), (100, 50));
    let path = world.at("a.png");
    let changed = fs::metadata(&path).and_then(|found| found.modified()).unwrap();
    fs::write(&path, "nothing").unwrap();
    let set = |time| {
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    };
    set(changed);
    is_like(pixel(&world.drawn(&with(&photo, [brighter(0.2)]), place), 25, 25), RED);
    // Another size of it isn't there, and a file that changed is another one.
    let draw = |within| world.pictures.drawn(&world.files, &photo, frame(within), &|| true);
    assert!(draw(size(50, 50)).is_err());
    assert!(draw(place).is_ok());
    set(changed + std::time::Duration::from_secs(5));
    assert!(draw(place).is_err());
}

#[test]
fn a_picture_lies_over_another_at_every_size() {
    let world = World::new("pictures-over");
    let png = |pixels| written::written(pixels, Format::Png, 85.0).expect("a PNG");
    let ground = world.file("ground.png", &png(dots(400, 200, |_, _| WHITE)));
    let mark = world.file("mark.png", &png(quarters(100, 100)));
    // Its red quarter is all that is left of it, in the lower right corner.
    let mark = with(
        &mark,
        [Step::Crop {
            x: 0,
            y: 0,
            size: size(50, 50),
        }],
    );
    let both = with(
        &ground,
        [Step::Put {
            picture: Box::new(mark),
            x: 300,
            y: 100,
            solid: 1.0,
        }],
    );
    for made in [world.whole(&both), world.drawn(&both, size(100, 100))] {
        assert_eq!(made.width, made.height * 2);
        is_like(pixel(&made, 78, 60), RED);
        is_like(pixel(&made, 85, 70), RED);
        for (across, down) in [(70, 60), (92, 60), (80, 40), (80, 80)] {
            is_like(pixel(&made, across, down), WHITE);
        }
    }
    assert_eq!(world.drawn(&both, size(100, 100)).width, 100);
}

#[test]
fn what_nobody_waits_for_and_what_is_too_large_is_not_made() {
    let world = World::new("pictures-not-made");
    let png = written::written(quarters(40, 20), Format::Png, 85.0).expect("a PNG");
    let photo = world.file("a.png", &png);
    let place = frame(size(10, 10));
    let unwanted = world.pictures.drawn(&world.files, &photo, place, &|| false);
    assert_eq!(unwanted, Err(Failure::Cancelled));
    let large = with(&photo, [Step::Resize(size(20_000, 20_000)), Step::Fit(size(10, 10))]);
    assert_eq!(
        world.whole(&large).width,
        10,
        "what is made smaller at once is never that large"
    );
    let large = with(&photo, [Step::Resize(size(20_000, 20_000)), Step::Turn(1)]);
    let made = Making::new(Some(&world.files), &|| true).make(&large, Use::Kept);
    assert_eq!(made, Err(too_large()));
    // On a page it is as small as its place.
    let small = world.drawn(&large, size(10, 10));
    assert_eq!((small.width, small.height), (10, 10));
    let given = pixels(&world.files, &with(&photo, [Step::Resize(size(5000, 5000))]), &|| true);
    assert!(matches!(given, Err(Failure::Broken(_))), "{given:?}");
}

#[test]
fn a_picture_is_only_of_what_the_plugin_may_read() {
    let world = World::new("pictures-refused");
    let elsewhere = world.scratch.path().join("elsewhere.png");
    let png = written::written(quarters(40, 20), Format::Png, 85.0).expect("a PNG");
    fs::write(&elsewhere, &png).unwrap();
    let inside = world.file("a.png", &png);
    let place = frame(size(10, 10));
    let over = Step::Put {
        picture: Box::new(seen(elsewhere.clone())),
        x: 0,
        y: 0,
        solid: 1.0,
    };
    for picture in [seen(elsewhere), with(&inside, [over])] {
        let drawn = world.pictures.drawn(&world.files, &picture, place, &|| true);
        assert!(matches!(drawn, Err(Failure::Refused(_))), "{drawn:?}");
    }
    let missing = seen(world.at("b.png"));
    assert!(world.pictures.drawn(&world.files, &missing, place, &|| true).is_err());
    // One that is no plugin's is of no file at all.
    assert_eq!(block_on(draw(inside, place)), None);
    let bytes = Picture {
        from: Source::File(png.into()),
        steps: vec![],
    };
    let drawn = block_on(draw(bytes, place)).expect("it can be made");
    assert_eq!((drawn.pixels.width, drawn.size), (10, size(40, 20)));
    let text = world.file("a.png", b"no picture at all");
    let why = super::size(&world.files, &text, &|| true).expect_err("it is a text");
    assert!(matches!(why, Failure::Said(_)), "{why:?}");
}

#[test]
fn a_large_file_comes_piece_by_piece() {
    assert_eq!(Rest::of(vec![7; PIECE], None).0.len(), PIECE);
    assert!(Rest::of(vec![7; PIECE], None).1.is_none());
    let bytes: Vec<u8> = (0..=u8::MAX).cycle().take(2 * PIECE + 3).collect();
    let (mut all, rest) = Rest::of(bytes.clone(), None);
    let rest = rest.expect("there is more");
    let (second, is_last) = rest.next();
    assert!(!is_last);
    all.extend(second);
    let (last, is_last) = rest.next();
    assert!(is_last);
    all.extend(last);
    assert!(all == bytes, "every byte in its place");
}
