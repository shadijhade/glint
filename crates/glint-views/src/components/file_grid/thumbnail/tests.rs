use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::testing::pictures::gzip;
use crate::testing::{self, Host, Scratch};
use glint_core::host::ipc::Channel;
use glint_core::thumbs::FolderIcon;
use glint_model::location::Location;
use glint_model::paths::THIS_PC;
use glint_model::store::WindowsIcons;
use glint_model::style::{Color, Drawing, Drawings, Style};
use std::cell::RefCell;

mod drawers;

/// The answer core sends: a picture of `width` x `height` pixels of one colour.
pub(crate) fn answer(width: u32, height: u32, bgra: [u8; 4], lasting: bool, from: Origin) -> Thumbnail {
    let pixels = glint_core::thumbs::Pixels {
        width,
        height,
        bgra: bgra
            .iter()
            .copied()
            .cycle()
            .take((width * height * 4) as usize)
            .collect(),
    };
    Thumbnail {
        pixels: Some(Arc::new(pixels)),
        lasting,
        from,
        ms: 1.5,
        shows: Shows::Contents,
    }
}

/// An answer saying the file has no thumbnail.
pub(crate) fn none(lasting: bool) -> Thumbnail {
    Thumbnail {
        pixels: None,
        lasting,
        from: Origin::Cache,
        ms: 0.0,
        shows: Shows::Contents,
    }
}

/// A cancel as the source saw it: the lane, the paths (None for all), the request number.
pub(crate) type Cancel = (String, Option<Vec<String>>, u32);

/// A source answering from a table, counting asks and cancels, and holding answers back on request.
#[derive(Default)]
pub(crate) struct Fake {
    pub answers: RefCell<HashMap<String, Thumbnail>>,
    pub asked: RefCell<Vec<Ask>>,
    pub cancelled: RefCell<Vec<Cancel>>,
    pub held_back: RefCell<HashSet<String>>,
    /// Every ask comes back cancelled.
    pub cancels_all: std::cell::Cell<bool>,
    /// Prefetches are never served (a service without the prefetch lane: the grid as it was).
    pub ignores_ahead: std::cell::Cell<bool>,
    /// The small pictures in photos.
    pub small: RefCell<HashMap<String, Thumbnail>>,
    /// The files whose small picture was asked for.
    pub asked_early: RefCell<Vec<String>>,
    /// The lanes whose prefetches were dropped.
    pub cancelled_ahead: RefCell<Vec<String>>,
    /// How many times it was told to let go of what nobody asked for.
    pub let_go: std::cell::Cell<usize>,
}

impl ThumbSource for Rc<Fake> {
    fn thumbnail(&self, ask: Ask) -> Fut<Result<Thumbnail, CallError>> {
        self.asked.borrow_mut().push(ask.clone());
        let answer = self.answers.borrow().get(&ask.path).cloned();
        let held = self.held_back.borrow().contains(&ask.path) || (ask.ahead && self.ignores_ahead.get());
        let cancelled = self.cancels_all.get();
        Box::pin(async move {
            if cancelled {
                return Err(CallError::Cancelled);
            }
            if held {
                // Never answers (until the test is over).
                std::future::pending::<()>().await;
            }
            Ok(answer.unwrap_or_else(|| none(true)))
        })
    }

    fn thumbnail_after(&self, ask: Ask, early: Channel<Thumbnail>) -> Fut<Result<Thumbnail, CallError>> {
        self.asked_early.borrow_mut().push(ask.path.clone());
        if let Some(small) = self.small.borrow().get(&ask.path) {
            early.send(small.clone()).expect("the service listens");
        }
        self.thumbnail(ask)
    }

    fn cancel(&self, lane: &str, paths: Option<Vec<String>>, up_to: u32) {
        self.cancelled.borrow_mut().push((lane.to_string(), paths, up_to));
    }

    fn cancel_ahead(&self, lane: &str) {
        self.cancelled_ahead.borrow_mut().push(lane.to_string());
    }

    fn let_go_unused(&self) {
        self.let_go.set(self.let_go.get() + 1);
    }
}

fn want(path: &str) -> Want {
    Want {
        path: path.into(),
        modified: 1,
        bytes: 2,
        cached_only: false,
        step: 96,
        square: 96.0,
        vector: false,
        is_here: true,
    }
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the thumbnail", done);
}

fn service(cx: &mut TestAppContext, fake: &Rc<Fake>) -> (VisualTestContext, Entity<Thumbnails>) {
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, FakeDisk::new().source()));
    let (visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let source: Rc<dyn ThumbSource> = Rc::new(fake.clone());
    let service = cx.update(|cx| init_with(cx, source));
    (visual, service)
}

#[test]
fn the_pixels_become_the_picture_gpui_draws_as_they_are() {
    let thumb = answer(3, 2, [10, 20, 30, 255], true, Origin::Made);
    let image = picture(thumb.pixels.as_deref().unwrap()).expect("a picture");
    assert_eq!(pixels_of(&image), (3, 2));
    let pixels = image.as_bytes(0).expect("one frame");
    // BGRA in, BGRA out: a 3 x 2 picture is 6 pixels of the same colour, opaque.
    assert_eq!(pixels.len(), 3 * 2 * 4);
    for pixel in pixels.as_chunks::<4>().0 {
        assert_eq!(*pixel, [10, 20, 30, 255]);
    }
    // Straight alpha stays straight.
    let half = answer(1, 1, [10, 20, 30, 128], true, Origin::Cache);
    let image = picture(half.pixels.as_deref().unwrap()).expect("a picture");
    assert_eq!(image.as_bytes(0), Some(&[10u8, 20, 30, 128][..]));
    // Pixels that don't fill the size they say make no picture.
    let short = glint_core::thumbs::Pixels {
        width: 2,
        height: 2,
        bgra: vec![0; 4],
    };
    assert!(picture(&short).is_none());
    assert_eq!(
        Header::of(&thumb),
        Header {
            lasting: true,
            shows: Shows::Contents,
            from: Origin::Made,
            ms: 1.5
        }
    );
}

#[test]
fn a_picture_that_one_sees_the_ground_around_is_no_sheet() {
    // A picture of 20 by 10 pixels, in which one sees what is in `is_there`.
    let is = |is_there: &dyn Fn(u32, u32) -> bool| {
        let (width, height) = (20, 10);
        let at = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let bgra = at.flat_map(|(x, y)| [0, 0, 0, if is_there(x, y) { 255 } else { 0 }]);
        let pixels = glint_core::thumbs::Pixels {
            width,
            height,
            bgra: bgra.collect(),
        };
        is_sheet(&picture(&pixels).expect("a picture"))
    };
    assert!(is(&|_, _| true), "a photo");
    assert!(
        is(&|x, y| !(matches!(x, 0 | 19) && matches!(y, 0 | 9))),
        "one with round corners"
    );
    assert!(is(&|x, y| x == 0 || y == 0 || x == 19 || y == 9), "a frame");
    assert!(!is(&|x, y| (5..15).contains(&x) && (2..8).contains(&y)), "a logo");
    assert!(
        !is(&|x, y| x * 9 == y * 19 || (9..11).contains(&x)),
        "a thing that reaches the edges"
    );
    assert!(!is(&|_, _| false));
}

/// Windows signs in to the server a path names, which tells the server who you are, and a folder's tiles are drawn
/// without a click.
#[test]
fn a_drawing_has_the_pictures_written_in_it_and_opens_none_it_names() {
    let dir = Scratch::new("vector");
    let red = dir.join("red.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
        .save(&red)
        .expect("a picture");
    let renderer = SvgRenderer::new(Arc::new(()));
    let drawn = |picture: &str| {
        let path = dir.join("drawing.svg");
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image href="{picture}" width="8" height="8"/></svg>"#
        );
        std::fs::write(&path, svg).expect("a drawing");
        let image = draw_vector(path.to_str().expect("a path in Unicode"), 8, &renderer).expect("it is drawn");
        image.as_bytes(0).expect("its pixels").iter().any(|byte| *byte != 0)
    };
    // The same picture in four pixels, as an SVG can hold it.
    let written = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    assert!(drawn(written), "a picture written in it is drawn");
    assert!(
        !drawn(red.to_str().expect("a path in Unicode")),
        "a file it names was opened"
    );
}

/// The fonts of this PC are read on several threads for that.
#[test]
fn the_words_in_a_drawing_are_in_the_font_that_it_names() {
    let dir = Scratch::new("vector-words");
    let path = dir.join("drawing.svg");
    let renderer = SvgRenderer::new(Arc::new(()));
    let reaches = |font: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="20"><text y="15" font-size="16" font-family="{font}">iiiiiiii</text></svg>"#
        );
        std::fs::write(&path, svg).expect("a drawing");
        let image = draw_vector(path.to_str().expect("a path in Unicode"), 100, &renderer).expect("it is drawn");
        let wide = usize::try_from(image.size(0).width.0).expect("a width");
        let (pixels, _) = image.as_bytes(0).expect("its pixels").as_chunks::<4>();
        let inked = pixels.iter().enumerate().filter(|(_, pixel)| pixel[3] != 0);
        inked.map(|(at, _)| at % wide).max().expect("there is something to see")
    };
    let (narrow, wide) = (reaches("Arial"), reaches("Courier New"));
    assert!(wide > narrow * 2, "{narrow} and {wide}");
}

#[test]
fn a_packed_drawing_is_drawn_as_the_others_are() {
    assert!(is_vector(&file("C:\\x", "drawing.svgz", 5, 1)));
    let dir = Scratch::new("packed-vector");
    let path = dir.join("drawing.svgz");
    let svg = gzip(br#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="8"/>"#);
    std::fs::write(&path, svg).expect("a drawing");
    let renderer = SvgRenderer::new(Arc::new(()));
    let tile = draw_vector(path.to_str().expect("a path in Unicode"), 32, &renderer).expect("it is drawn");
    assert_eq!(tile.size(0).map(|side| side.0), size(32, 16));
}

#[test]
fn a_picture_fits_its_square_without_being_blown_up() {
    // Smaller than the square: kept at its own size. Bigger: shrunk to fit, shape kept.
    assert_eq!(fit(40.0, 20.0, 96.0, 96.0, false), (40.0, 20.0));
    assert_eq!(fit(192.0, 96.0, 96.0, 96.0, false), (96.0, 48.0));
    // A stand-in that filled its square fills the new one, bigger or smaller.
    assert_eq!(fit(96.0, 48.0, 96.0, 128.0, true), (128.0, 64.0));
    assert_eq!(fit(96.0, 48.0, 96.0, 64.0, true), (64.0, 32.0));
    // A stand-in that didn't fill its square (a small picture) is kept at its size.
    assert_eq!(fit(30.0, 20.0, 96.0, 128.0, true), (30.0, 20.0));
    assert_eq!(fit(0.0, 0.0, 96.0, 96.0, false), (0.0, 0.0));
}

/// How much room Glint's own picture of a `folder` or a file leaves beside it and under it in a tile's square, and how wide
/// the picture's own square is.
fn room(folder: bool, square: f32, cx: &App) -> (f32, f32, f32) {
    let across = icon_across(folder, square, cx);
    let around = (square - across) / 2.;
    let under = around + across * crate::art::under(folder, cx) - f32::from(lowered(folder, square, across, cx));
    (around + across * crate::art::beside(folder, cx), under, across)
}

/// Issue #117.
#[gpui_kit::test]
fn a_file_has_windows_icon_where_its_type_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    // Windows has one for every type but this one.
    crate::art::read_types_with(|extension, size| {
        let pixels = usize::try_from(size * size).ok()?;
        (extension != "xyz").then(|| glint_core::thumbs::Pixels {
            width: size,
            height: size,
            bgra: [0, 0, 255, 255].repeat(pixels),
        })
    });
    let entries = [
        file("C:\\x", "a.docx", 1, 1),
        file("C:\\x", "b.ZIP", 1, 1),
        file("C:\\x", "c.xyz", 1, 1),
        file("C:\\x", "setup.exe", 1, 1),
        folder("C:\\x", "d.docx"),
    ];
    let with_icons = |on: bool, types: &[&str]| {
        let types = types.iter().map(ToString::to_string).collect();
        let icons = WindowsIcons {
            on,
            types,
            ..WindowsIcons::default()
        };
        cx.update(|cx| crate::state::update(cx, |s| s.windows_icons = icons));
        let has = |entry: &&FileEntry, cx: &App| Face::of(entry, px(48.), cx).is_of_windows();
        let names = |cx: &App| -> Vec<String> {
            let with = entries.iter().filter(|entry| has(entry, cx));
            with.map(|entry| entry.name.clone()).collect()
        };
        // They are read when they are asked for the first time.
        cx.read(names);
        cx.run_until_parked();
        cx.read(names)
    };
    assert_eq!(with_icons(false, &[]), Vec::<String>::new());
    assert_eq!(with_icons(true, &[]), ["a.docx", "b.ZIP"]);
    assert_eq!(with_icons(true, &["zip"]), ["b.ZIP"]);
    let by_its_name = |name: &str| cx.read(|cx| Face::named(name, px(48.), cx).is_of_windows());
    assert!(by_its_name("Another one.Zip") && !by_its_name("a.docx") && !by_its_name("zip"));
}

/// Issue #183.
#[gpui_kit::test]
fn a_folder_has_windows_icon_where_those_were_chosen_for_folders(cx: &mut TestAppContext) {
    fn square(size: u32) -> Option<glint_core::thumbs::Pixels> {
        let pixels = usize::try_from(size * size).ok()?;
        Some(glint_core::thumbs::Pixels {
            width: size,
            height: size,
            bgra: [0, 200, 255, 255].repeat(pixels),
        })
    }
    let _guard = testing::lock();
    cx.update(testing::init);
    let disk = FakeDisk::new();
    // One that a person gave a folder, and the one that Windows gave Contacts. The icon of all others is a small one here.
    testing::give_icon(&disk, "C:\\x\\mine");
    let of_windows = FolderIcon::in_file("C:\\icons.dll", 2).by_windows();
    disk.give_icon("C:\\x\\Contacts", Some(of_windows));
    crate::art::read_every_folder_with(|size| square(size / 2));
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    // How wide Windows' icon of an item of a listing is, or that of a place that is only named.
    let wide = |face: &dyn Fn(&App) -> Face, cx: &mut TestAppContext| {
        for _ in 0..3 {
            cx.read(|cx| face(cx).is_of_windows());
            cx.run_until_parked();
        }
        cx.read(|cx| face(cx).windows.map(|icon| f32::from(icon.size.width)))
    };
    let listed = |name: &'static str| move |cx: &App| Face::of(&testing::folder_with_icon("C:\\x", name), px(58.), cx);
    let named = |place: &'static str| move |cx: &App| Face::at(&Location::parse(place), px(58.), cx);
    let every: [&dyn Fn(&App) -> Face; 3] = [&listed("mine"), &listed("Contacts"), &listed("plain")];
    assert_eq!(every.map(|face| wide(face, cx)), [Some(48.), None, None]);
    assert_eq!(wide(&named("C:\\x"), cx), None);

    cx.update(|cx| crate::state::update(cx, |s| s.windows_icons.folders = true));
    assert_eq!(every.map(|face| wide(face, cx)), [Some(48.), Some(48.), Some(24.)]);
    for folder in [
        "C:\\x",
        "C:\\x\\a.zip\\in it",
        "\\\\server\\share\\x",
        "shell:Devices\\Pixel 8\\DCIM",
    ] {
        assert_eq!(wide(&named(folder), cx), Some(24.), "{folder}");
    }
    // These look like what they are.
    for other in [
        "C:\\",
        "C:\\x\\a.zip",
        "\\\\server",
        "\\\\server\\share",
        "shell:Devices\\Pixel 8",
        THIS_PC,
    ] {
        assert_eq!(wide(&named(other), cx), None, "{other}");
    }
    let file = file("C:\\x", "a.docx", 1, 1);
    assert_eq!(wide(&|cx: &App| Face::of(&file, px(58.), cx), cx), None);
}

/// Issue #60, and #139 for `wide_folders`.
#[gpui_kit::test]
fn a_folder_is_as_wide_as_a_photo_in_a_large_tile_or_in_every_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| {
        let rem = f32::from(theme::rem_size(cx));
        for rems in [4., 6., 8.] {
            let share = room(true, rem * rems, cx).0 / (rem * rems);
            assert!(
                (0.1..0.13).contains(&share),
                "{rems} rem: {share} of it is empty at either side"
            );
        }
        let is_as_wide = |rems: f32, cx: &App| {
            let (beside, under, _) = room(true, rem * rems, cx);
            assert!(
                (0.0..=rem * rems * 0.01).contains(&beside),
                "{rems} rem: {beside} at either side"
            );
            assert!((0.0..=rem + 1.).contains(&under), "{rems} rem: {under} under it");
        };
        for rems in [16., 24., 32.] {
            is_as_wide(rems, cx);
        }
        let widths: Vec<f32> = (16_u16..=140)
            .map(|quarters| icon_across(true, rem * f32::from(quarters) / 4., cx))
            .collect();
        assert!(widths.is_sorted(), "it grows with its tile: {widths:?}");
        crate::state::update(cx, |s| s.grid.wide_folders = true);
        for rems in [3., 4., 6., 8., 12., 16., 24., 32.] {
            is_as_wide(rems, cx);
        }
        assert_eq!(icon_across(false, 200., cx), 168.);
    });
}

/// It can be as high as it is wide, unlike Glint's own folder.
#[gpui_kit::test]
fn an_icon_that_a_folder_was_given_stays_in_its_tiles_square(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let disk = FakeDisk::new();
    testing::give_icon(&disk, "C:\\x\\trip");
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let folder = testing::folder_with_icon("C:\\x", "trip");
    let squares = (48_u16..=512).step_by(8).map(f32::from);
    for (square, wide_folders) in squares.flat_map(|square| [(square, false), (square, true)]) {
        cx.update(|cx| crate::state::update(cx, |s| s.grid.wide_folders = wide_folders));
        let across = cx.read(|cx| icon_across(true, square, cx));
        let face = |cx: &App| Face::in_tile(&folder, square, across, cx);
        // It is looked for when the folder is drawn for the first time, and read at each size.
        for _ in 0..2 {
            cx.read(|cx| face(cx).is_of_windows());
            cx.run_until_parked();
        }
        cx.read(|cx| {
            let face = face(cx);
            let size = face.windows.as_ref().expect("its icon was read").size;
            let foot =
                |lowered: Pixels| (square - across) / 2. + across * crate::art::under(true, cx) - f32::from(lowered);
            let glints = foot(lowered(true, square, across, cx));
            let foot = foot(face.lowered(square, across, cx));
            let (wide, high) = (f32::from(size.width), f32::from(size.height));
            // The nearest size icons are drawn for is within an eighth of that.
            let folders = across * (1. - 2. * crate::art::beside(true, cx));
            assert!(
                wide <= square && (wide - folders).abs() <= folders / 8. + 1.,
                "{square}: {wide} wide, a folder is {folders}"
            );
            assert!(
                foot >= -0.01 && foot + high <= square + 0.01,
                "{square}: {high} high, {foot} over its foot"
            );
            // Beside Glint's folders it stands on one line with them, unless it is too high for that.
            assert!(
                (foot - glints).abs() < 0.01 || (foot + high - square).abs() < 0.01,
                "{square}: {foot} over its foot, a folder is {glints}"
            );
        });
    }
}

#[gpui_kit::test]
fn marks_stand_on_the_picture_however_round_its_corners_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| {
        let rem = f32::from(theme::rem_size(cx));
        for (wide_folders, folder, rems) in [(false, true), (true, true), (false, false)]
            .into_iter()
            .flat_map(|(wide, folder)| [4., 8., 16., 24., 32.].map(|rems| (wide, folder, rems)))
        {
            crate::state::update(cx, |s| s.grid.wide_folders = wide_folders);
            let square = rem * rems;
            let (beside, under, across) = room(folder, square, cx);
            let corners = corners(&Look::Icon, folder, square, across, cx);
            let further = corners.side - beside;
            assert!((corners.foot - under - further).abs() < 0.01, "as far up as it is in");
            let small = if wide_folders { 4. } else { 8. };
            assert!(
                further >= 0. && (rems > small || further == 0.),
                "{rems} rem: {further}"
            );
            // The corner of a mark, which leaves a quarter of a rem beside it, is no further from the middle of the round
            // corner than the corner's edge.
            let round = across * look::ROUND;
            let from_the_middle = (round - further - rem / 4.).max(0.);
            assert!(from_the_middle * std::f32::consts::SQRT_2 <= round + 0.01, "{rems} rem");
        }
    });
}

#[gpui_kit::test]
fn a_themes_own_folder_stays_in_its_tiles_square(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| {
        for (shape, what) in [
            ("M0 0h24v24H0z", "a square"),
            ("M9 0h6v24H9z", "a high one"),
            ("M0 6h24v12H0z", "a wide one"),
        ] {
            let svg =
                format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{shape}"/></svg>"#);
            let drawing = Drawing::read(&svg).expect("it reads");
            let style = Style {
                drawings: Drawings::default().with(Drawings::FOLDER, Some(drawing)),
                ..Style::default()
            };
            let tokens = theme::tokens(cx).clone();
            let across = crate::art::dressed(&style, &tokens, Color::WHITE, || icon_across(true, 512., cx));
            assert_eq!(across, 512., "{what}");
        }
    });
}

#[test]
fn only_files_windows_can_make_thumbnails_of_are_asked_for() {
    assert!(Want::for_entry(&file("C:\\x", "a.jpg", 5, 1), 96.0, 1.0).is_some());
    let folder = folder("C:\\x", "dir");
    assert!(Want::for_entry(&folder, 96.0, 1.0).is_none());
    let asked = Want::for_entry(&file("C:\\x", "a.jpg", 5, 7), 96.0, 1.25).expect("a file");
    assert_eq!((asked.step, asked.modified, asked.bytes), (120, 7, 5));
    // A program is asked for its icon, but isn't unpacked from an archive for it, as a photo is for its picture.
    let inside = |name: &str| {
        let mut entry = file("C:\\x\\a.zip", name, 5, 1);
        entry.attrs |= glint_model::entries::attr::IN_ARCHIVE;
        entry
    };
    assert!(Want::for_entry(&file("C:\\x", "setup.exe", 5, 1), 96.0, 1.0).is_some());
    assert!(Want::for_entry(&inside("a.jpg"), 96.0, 1.0).is_some());
    assert!(Want::for_entry(&inside("setup.exe"), 96.0, 1.0).is_none());
}

#[test]
fn the_lru_evicts_the_oldest_that_is_not_kept() {
    let mut lru = Lru::new();
    for n in 0..4 {
        lru.insert(n, n * 10);
    }
    lru.touch(&0);
    // 1 is the oldest now; keep it, and 2 goes.
    assert_eq!(lru.pop_oldest(|k, _| *k == 1), Some((2, 20)));
    assert_eq!(lru.pop_oldest(|_, _| false), Some((1, 10)));
    assert_eq!(lru.len(), 2);
    assert_eq!(lru.pop_oldest(|_, _| true), None, "everything left is kept");
    assert_eq!(lru.insert(0, 1), Some(0));
    assert_eq!(lru.get(&0), Some(&1));
    // What was last used up to a moment is told oldest first: 3 was put in before that moment, and 0 after it.
    let mut lru = Lru::new();
    for n in 0..4 {
        lru.insert(n, n);
    }
    lru.touch(&1);
    let then = lru.now();
    lru.touch(&0);
    assert_eq!(lru.used_until(then).copied().collect::<Vec<_>>(), [2, 3, 1]);
    assert_eq!(lru.used_until(0).count(), 0);
}

#[gpui_kit::test]
fn asked_once_answered_decoded_and_drawn_instead_of_the_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.answers.borrow_mut().insert(
        "C:\\x\\a.jpg".into(),
        answer(48, 32, [9, 9, 9, 255], true, Origin::Cache),
    );
    let (mut visual, service) = service(cx, &fake);
    let entry = file("C:\\x", "a.jpg", 2, 1);
    let viewer = service.entity_id();

    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    // The icon stays until the picture is in.
    assert!(matches!(
        service.read_with(&visual, |t, _| t.look(&entry, 96.0, 1.0)),
        Look::Icon
    ));
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.held_count() == 1));
    match service.read_with(&visual, |t, _| t.look(&entry, 96.0, 1.0)) {
        Look::Picture(drawn) => assert_eq!((drawn.width, drawn.height), (48.0, 32.0)),
        _ => panic!("the picture should be drawn"),
    }
    // Showing the same set again asks nothing more.
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    assert_eq!(fake.asked.borrow().len(), 1);
    assert_eq!(fake.asked.borrow()[0].lane, "tab1");
    assert_eq!(fake.asked.borrow()[0].size, 96);
}

/// Issue #163: all of a photo is read for its thumbnail, which takes a hard disk a while.
#[gpui_kit::test]
fn a_photo_is_shown_by_its_small_picture_until_its_thumbnail_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let path = "C:\\x\\a.jpg";
    let picture = |blue: u8| answer(96, 64, [blue, 2, 3, 255], true, Origin::Made);
    fake.small.borrow_mut().insert(path.into(), picture(10));
    fake.answers.borrow_mut().insert(path.into(), picture(20));
    fake.held_back.borrow_mut().insert(path.into());
    let (mut visual, service) = service(cx, &fake);
    let entry = file("C:\\x", "a.jpg", 9 << 20, 1);
    let photo = Want::for_entry(&entry, 128., 1.).expect("it can have a thumbnail");
    let blue = |cx: &VisualTestContext| match service.read_with(cx, |t, _| t.look(&entry, 128., 1.)) {
        Look::Picture(drawn) => drawn.image.as_bytes(0).map(|pixels| pixels[0]),
        _ => None,
    };
    let show = |wants: Vec<Want>, cx: &mut VisualTestContext| {
        service.update(cx, |t, cx| t.show(EntityId::from(3u64), "tab1", wants, cx));
    };
    service.update(&mut visual, |t, cx| t.time("tab1", "scope", cx));
    show(vec![photo.clone()], &mut visual);
    settle(&mut visual, |cx| blue(cx) == Some(10));
    // It is no answer: the thumbnail is still to come.
    let run = service
        .read_with(&visual, |t, _| t.run("tab1").cloned())
        .expect("it is timed");
    assert_eq!((run.pending, run.found), (1, 0));
    show(vec![photo.clone()], &mut visual);
    assert_eq!(fake.asked.borrow().len(), 1);
    // Scrolled away before it came, and back: only the thumbnail is missing.
    show(Vec::new(), &mut visual);
    fake.held_back.borrow_mut().clear();
    show(vec![photo.clone()], &mut visual);
    assert_eq!(blue(&visual), Some(10));
    settle(&mut visual, |cx| blue(cx) == Some(20));
    show(Vec::new(), &mut visual);
    show(vec![photo], &mut visual);
    assert_eq!((fake.asked.borrow().len(), fake.asked_early.borrow().len()), (2, 1));
}

#[gpui_kit::test]
fn a_small_picture_is_only_asked_for_where_a_large_photo_has_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let (mut visual, service) = service(cx, &fake);
    let photo = |name: &str, bytes: u64, square: f32| {
        Want::for_entry(&file("C:\\x", name, bytes, 1), square, 1.).expect("it can have a thumbnail")
    };
    let large = |square| photo("a.jpg", 9 << 20, square);
    fake.answers
        .borrow_mut()
        .insert(large(128.).path, answer(96, 64, [1, 2, 3, 255], true, Origin::Cache));
    let online = Want {
        cached_only: true,
        is_here: false,
        ..photo("online.jpg", 9 << 20, 128.)
    };
    let others = [
        photo("little.jpg", 9 << 10, 128.),
        photo("drawn.png", 9 << 20, 128.),
        online,
    ];
    let show = |wants: Vec<Want>, cx: &mut VisualTestContext| {
        service.update(cx, |t, cx| t.show(EntityId::from(3u64), "tab1", wants, cx));
        settle(cx, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    };
    service.update(&mut visual, |t, cx| {
        t.prefetch("tab1", vec![photo("ahead.jpg", 9 << 20, 128.)], cx);
    });
    show([vec![large(128.)], others.to_vec()].concat(), &mut visual);
    // The picture of this size stands in for the larger one.
    show(vec![large(256.)], &mut visual);
    assert_eq!(fake.asked.borrow().len(), 6);
    assert_eq!(*fake.asked_early.borrow(), ["C:\\x\\a.jpg"]);
}

/// The core makes them in the order they are asked for, so the top of the view has its pictures first, whatever the
/// files are called.
#[gpui_kit::test]
fn thumbnails_are_asked_for_in_the_order_the_view_shows_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(2u64);
    let newest_first: Vec<String> = (1..=12).rev().map(|n| format!("C:\\x\\IMG_{n}.jpg")).collect();
    service.update(&mut visual, |t, cx| {
        // One that was asked for ahead takes its place among the others.
        t.prefetch("tab1", vec![want(&newest_first[5])], cx);
        t.show(viewer, "tab1", newest_first.iter().map(|path| want(path)).collect(), cx);
    });
    let asked: Vec<String> = fake
        .asked
        .borrow()
        .iter()
        .filter(|ask| !ask.ahead)
        .map(|ask| ask.path.clone())
        .collect();
    assert_eq!(asked, newest_first);
}

#[gpui_kit::test]
fn what_scrolled_away_is_cancelled_and_what_another_view_shows_is_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    for name in ["a", "b", "c"] {
        fake.held_back.borrow_mut().insert(format!("C:\\x\\{name}.jpg"));
    }
    let (mut visual, service) = service(cx, &fake);
    let (one, two) = (EntityId::from(1u64), EntityId::from(2u64));
    service.update(&mut visual, |t, cx| {
        t.show(one, "tab1", vec![want("C:\\x\\a.jpg"), want("C:\\x\\b.jpg")], cx);
        t.show(two, "tab2", vec![want("C:\\x\\b.jpg")], cx);
    });
    assert_eq!(fake.asked.borrow().len(), 2, "b is asked once for both views");
    // The first view scrolls on: a is let go of (cancelled), b is still shown by the second view, c is new.
    service.update(&mut visual, |t, cx| t.show(one, "tab1", vec![want("C:\\x\\c.jpg")], cx));
    let cancelled = fake.cancelled.borrow().clone();
    assert_eq!(cancelled.len(), 1);
    assert_eq!(cancelled[0].0, "tab1");
    assert_eq!(cancelled[0].1, Some(vec!["c:\\x\\a.jpg".to_string()]));
    assert_eq!(
        service.read_with(&visual, |t, _| t.pending_count()),
        2,
        "b and c are out"
    );
    // The last view letting go cancels the rest.
    service.update(&mut visual, |t, cx| {
        t.release(one, cx);
        t.release(two, cx);
    });
    assert_eq!(service.read_with(&visual, |t, _| t.pending_count()), 0);
    assert!(fake.cancelled.borrow().len() >= 3);
}

#[gpui_kit::test]
fn a_source_that_keeps_cancelling_is_asked_a_few_times_not_for_ever(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.cancels_all.set(true);
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(13u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    // The first ask and MAX_RETRIES more.
    assert_eq!(fake.asked.borrow().len(), 1 + usize::from(MAX_RETRIES));
}

#[gpui_kit::test]
fn a_tabs_folder_changing_cancels_all_it_waits_for_and_asks_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.held_back.borrow_mut().insert("C:\\x\\a.jpg".into());
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(7u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    service.update(&mut visual, |t, cx| t.forget_lane("tab1", cx));
    assert_eq!(
        fake.cancelled.borrow().last().map(|c| (c.0.clone(), c.1.clone())),
        Some(("tab1".into(), None))
    );
    assert_eq!(service.read_with(&visual, |t, _| t.pending_count()), 0);
    // The same set shown again is asked for again: the view started over.
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    assert_eq!(fake.asked.borrow().len(), 2);
}

#[gpui_kit::test]
fn a_prefetch_is_asked_in_its_own_lane_and_is_not_part_of_the_burst(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.held_back.borrow_mut().insert("C:\\x\\a.jpg".into());
    let (mut visual, service) = service(cx, &fake);
    service.update(&mut visual, |t, cx| {
        t.time("tab1", "C:\\x:grid", cx);
        t.prefetch("tab1", vec![want("C:\\x\\a.jpg"), want("C:\\x\\b.jpg")], cx);
    });
    let asked = fake.asked.borrow().clone();
    assert_eq!(asked.len(), 2);
    assert!(asked.iter().all(|ask| ask.ahead && ask.lane == "tab1"), "{asked:?}");
    let pending = service.read_with(&visual, |t, _| t.run("tab1").map(|run| run.pending));
    assert_eq!(pending, Some(0), "the status bar doesn't wait for what nobody sees yet");
    // Asked for again: asked already, so nothing goes out twice.
    service.update(&mut visual, |t, cx| {
        t.prefetch("tab1", vec![want("C:\\x\\a.jpg"), want("C:\\x\\b.jpg")], cx);
    });
    assert_eq!(fake.asked.borrow().len(), 2);
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.held_count() == 1));
}

#[gpui_kit::test]
fn showing_what_was_prefetched_asks_for_real_and_a_picture_comes_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.held_back.borrow_mut().insert("C:\\x\\a.jpg".into());
    fake.answers
        .borrow_mut()
        .insert("C:\\x\\a.jpg".into(), answer(8, 8, [1, 2, 3, 255], true, Origin::Cache));
    let (mut visual, service) = service(cx, &fake);
    service.update(&mut visual, |t, cx| t.prefetch("tab1", vec![want("C:\\x\\a.jpg")], cx));
    service.update(&mut visual, |t, cx| t.time("tab1", "scope", cx));
    let viewer = EntityId::from(7u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    let asked = fake.asked.borrow().clone();
    assert_eq!(
        (asked.len(), asked[0].ahead, asked[1].ahead),
        (2, true, false),
        "{asked:?}"
    );
    assert!(asked[1].seq > asked[0].seq);
    // The burst counts the real ask.
    assert_eq!(
        service.read_with(&visual, |t, _| t.run("tab1").map(|run| run.pending)),
        Some(1)
    );
}

#[gpui_kit::test]
fn cancelling_prefetches_leaves_the_real_asks_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    for name in ["a", "b"] {
        fake.held_back.borrow_mut().insert(format!("C:\\x\\{name}.jpg"));
    }
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(7u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
        t.prefetch("tab1", vec![want("C:\\x\\b.jpg")], cx);
    });
    assert_eq!(service.read_with(&visual, |t, _| t.pending_count()), 2);
    service.update(&mut visual, |t, _| t.cancel_prefetches("tab1"));
    assert_eq!(*fake.cancelled_ahead.borrow(), ["tab1"]);
    assert_eq!(service.read_with(&visual, |t, _| t.pending_count()), 1);
    // Nothing to drop: the source isn't bothered.
    service.update(&mut visual, |t, _| t.cancel_prefetches("tab1"));
    assert_eq!(fake.cancelled_ahead.borrow().len(), 1);
    // And a cancelled prefetch can be asked again.
    service.update(&mut visual, |t, cx| t.prefetch("tab1", vec![want("C:\\x\\b.jpg")], cx));
    assert_eq!(fake.asked.borrow().len(), 3);
}

#[gpui_kit::test]
fn a_file_without_a_thumbnail_keeps_its_icon_and_is_only_asked_again_when_it_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    // "None yet" (not lasting) for a, "none for good" for b.
    fake.answers.borrow_mut().insert("C:\\x\\a.txt".into(), none(false));
    fake.answers.borrow_mut().insert("C:\\x\\b.txt".into(), none(true));
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(3u64);
    let both = || vec![want("C:\\x\\a.txt"), want("C:\\x\\b.txt")];
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", both(), cx));
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    assert_eq!(
        service.read_with(&visual, |t, _| t.held_count()),
        1,
        "only the lasting none is remembered"
    );
    // Still shown: nothing is asked again however often the view redraws.
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", both(), cx));
    assert_eq!(fake.asked.borrow().len(), 2);
    // Scrolled away and back: a (none yet) is asked again, b (none for good) is not.
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", vec![], cx));
    service.update(&mut visual, |t, cx| t.show(viewer, "tab1", both(), cx));
    assert_eq!(fake.asked.borrow().len(), 3);
    assert_eq!(fake.asked.borrow()[2].path, "C:\\x\\a.txt");
}

/// While something is copied from a phone, it gives no thumbnails. Those in sight are asked for again once that is over.
#[gpui_kit::test]
fn a_phone_is_asked_again_for_what_it_had_none_of_once_an_operation_is_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let (mut cx, service) = service(cx, &fake);
    let on_phone = [
        r"shell:Devices\Phone\Storage\a.jpg",
        r"shell:Devices\Phone\Storage\b.jpg",
    ];
    let on_disk = r"C:\x\c.jpg";
    let picture = || answer(8, 4, [1, 2, 3, 255], true, Origin::Made);
    fake.answers.borrow_mut().extend([
        (on_phone[0].to_owned(), none(false)),
        (on_phone[1].to_owned(), picture()),
        (on_disk.to_owned(), none(false)),
    ]);
    let wants = [on_phone[0], on_phone[1], on_disk].map(want).to_vec();
    service.update(&mut cx, |thumbs, cx| thumbs.show(EntityId::from(3u64), "1", wants, cx));
    let settled = |cx: &mut VisualTestContext| {
        settle(cx, |cx| service.read_with(cx, |thumbs, _| thumbs.pending_count() == 0));
        std::mem::take(&mut *fake.asked.borrow_mut())
            .into_iter()
            .map(|ask| ask.path)
            .collect::<Vec<_>>()
    };
    assert_eq!(settled(&mut cx).len(), 3);

    fake.answers.borrow_mut().insert(on_phone[0].to_owned(), picture());
    let ends = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| explorer::explorer(cx).update(cx, |_, cx| cx.emit(ExplorerEvent::ListAgain)));
        cx.run_until_parked();
    };
    ends(&mut cx);
    assert_eq!(settled(&mut cx), [on_phone[0]]);
    ends(&mut cx);
    assert_eq!(settled(&mut cx), [""; 0], "it has them all");
}

/// Without stet such a file has no picture for good, and is not asked about again and again. Once stet is installed it
/// is, and at once where it shows.
#[gpui_kit::test]
fn drawings_without_a_picture_are_asked_for_again_once_stet_is_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let (mut cx, service) = service(cx, &fake);
    let (logo, photo, other) = ("C:\\a\\Logo.eps", "C:\\a\\photo.jpg", "C:\\a\\other.eps");
    for path in [logo, photo, other] {
        fake.answers.borrow_mut().insert(path.into(), none(true));
    }
    let viewer = cx.update(|_, cx| cx.new(|_| ()).entity_id());
    let show = |cx: &mut VisualTestContext, wants: Vec<Want>| {
        service.update(cx, |thumbs, cx| thumbs.show(viewer, "1", wants, cx));
        settle(cx, |cx| service.read_with(cx, |thumbs, _| thumbs.pending_count() == 0));
    };
    let asked = || {
        std::mem::take(&mut *fake.asked.borrow_mut())
            .into_iter()
            .map(|ask| ask.path)
            .collect::<Vec<_>>()
    };
    show(&mut cx, vec![want(other)]);
    show(&mut cx, vec![want(logo), want(photo)]);
    show(&mut cx, vec![want(other), want(logo), want(photo)]);
    show(&mut cx, vec![want(logo), want(photo)]);
    assert_eq!(asked(), [other, logo, photo], "each once");
    let bytes = service.read_with(&cx, |thumbs, _| thumbs.held_bytes());

    for path in [logo, photo, other] {
        let picture = answer(8, 4, [1, 2, 3, 255], true, Origin::Made);
        fake.answers.borrow_mut().insert(path.into(), picture);
    }
    cx.update(|_, cx| ask_for_undrawn(cx));
    settle(&mut cx, |cx| {
        service.read_with(cx, |thumbs, _| thumbs.pending_count() == 0)
    });
    assert_eq!(asked(), [logo], "the drawing that shows");
    let of_logo = 8 * 4 * 4 - NONE_COST;
    assert_eq!(service.read_with(&cx, |thumbs, _| thumbs.held_bytes()), bytes + of_logo);
    show(&mut cx, vec![want(other), want(logo), want(photo)]);
    assert_eq!(asked(), [other]);
    // They all have what there is of them now.
    cx.update(|_, cx| ask_for_undrawn(cx));
    assert_eq!(asked(), [""; 0]);
}

#[gpui_kit::test]
fn another_sizes_picture_stands_in_while_a_zoom_comes_and_is_dropped_when_far_smaller(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.answers.borrow_mut().insert(
        "C:\\x\\a.jpg".into(),
        answer(96, 64, [1, 2, 3, 255], true, Origin::Cache),
    );
    let (mut visual, service) = service(cx, &fake);
    let entry = file("C:\\x", "a.jpg", 2, 1);
    let viewer = EntityId::from(5u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.held_count() == 1));
    // The tile grows to 128: this size isn't in, the 96 one stands in, filling the new square.
    match service.read_with(&visual, |t, _| t.look(&entry, 128.0, 1.0)) {
        Look::StandIn(drawn) => assert_eq!((drawn.width, drawn.height), (128.0, 128.0 * 64.0 / 96.0)),
        _ => panic!("the 96 px picture should stand in"),
    }
    // A square more than four times the size gets the icon instead.
    assert!(matches!(
        service.read_with(&visual, |t, _| t.look(&entry, 400.0, 1.0)),
        Look::Icon
    ));
}

#[gpui_kit::test]
fn a_shortcut_to_a_folder_is_a_folder_at_every_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let mut folder = none(true);
    folder.shows = Shows::Folder;
    fake.answers.borrow_mut().insert("C:\\x\\work.lnk".into(), folder);
    let (mut visual, service) = service(cx, &fake);
    let entry = file("C:\\x", "work.lnk", 2, 1);
    let viewer = EntityId::from(13u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\work.lnk")], cx);
    });
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.held_count() == 1));
    // The one of 400 hasn't come: there is no picture that could be too small for it.
    for square in [96.0, 400.0] {
        let look = service.read_with(&visual, |t, _| t.look(&entry, square, 1.0));
        assert!(matches!(look, Look::Folder(_)), "in a tile of {square}");
    }
}

#[gpui_kit::test]
fn a_files_own_icon_keeps_its_size_and_is_no_thumbnail(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    // An icon in a tile of 96 is 64 across, if the program has one that large.
    let names = ["large.exe", "small.exe"];
    for (name, across) in names.into_iter().zip([64, 32]) {
        let mut icon = answer(across, across, [9, 9, 9, 255], true, Origin::Made);
        icon.shows = Shows::Icon;
        fake.answers.borrow_mut().insert(format!("C:\\x\\{name}"), icon);
    }
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(12u64);
    service.update(&mut visual, |t, cx| {
        t.time("tab1", "dir:C:\\x:grid", cx);
        let wants = names.map(|name| want(&format!("C:\\x\\{name}")));
        t.show(viewer, "tab1", wants.to_vec(), cx);
    });
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.held_count() == 2));
    let drawn = |name: &str, square: f32| {
        let look = service.read_with(&visual, |t, _| t.look(&file("C:\\x", name, 2, 1), square, 1.0));
        match look {
            Look::Picture(drawn) | Look::StandIn(drawn) => (drawn.icon, drawn.width, drawn.height),
            Look::Icon | Look::Folder(_) => panic!("{name} has no icon in a tile of {square}"),
        }
    };
    assert_eq!(drawn("large.exe", 96.0), (true, 64.0, 64.0));
    assert_eq!(drawn("small.exe", 96.0), (true, 32.0, 32.0));
    // In a tile of 128 it is 96 across: until that one comes, the one there is takes its place.
    assert_eq!(drawn("large.exe", 128.0), (true, 96.0, 96.0));
    assert_eq!(drawn("small.exe", 128.0), (true, 32.0, 32.0));
    let run = service.read_with(&visual, |t, _| t.run("tab1").cloned());
    assert_eq!(run.map(|run| (run.pending, run.found)), Some((0, 0)));
}

#[gpui_kit::test]
fn pictures_over_the_budget_go_oldest_first_and_the_ones_shown_stay(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    for name in ["a", "b", "c"] {
        fake.answers.borrow_mut().insert(
            format!("C:\\x\\{name}.jpg"),
            answer(16, 16, [1, 2, 3, 255], true, Origin::Cache),
        );
    }
    let (mut visual, service) = service(cx, &fake);
    // Room for two 16 x 16 pictures (1,024 bytes each).
    service.update(&mut visual, |t, _| t.set_budget(2 * 1024));
    let viewer = EntityId::from(9u64);
    for name in ["a", "b", "c"] {
        let path = format!("C:\\x\\{name}.jpg");
        service.update(&mut visual, |t, cx| t.show(viewer, "tab1", vec![want(&path)], cx));
        settle(&mut visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    }
    // c is shown: a (the oldest) went, and b is still there.
    let entry = |name: &str| file("C:\\x", name, 2, 1);
    assert!(matches!(
        service.read_with(&visual, |t, _| t.look(&entry("c.jpg"), 96.0, 1.0)),
        Look::Picture(_)
    ));
    assert!(service.read_with(&visual, |t, _| t.held_bytes() <= 2 * 1024));
    assert_eq!(service.read_with(&visual, |t, _| t.held_count()), 2);
    // What went is handed over to be freed from the GPU's atlas.
    let evicted = service.update(&mut visual, |t, _| t.take_evicted());
    assert_eq!(evicted.len(), 1);
}

/// A folder of photos left behind kept its pictures, here, in glint-core and in the GPU's atlas, for as long as Glint
/// ran.
#[gpui_kit::test]
fn a_picture_that_no_view_shows_is_let_go_of_after_a_while(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    for name in ["a", "b"] {
        fake.answers.borrow_mut().insert(
            format!("C:\\x\\{name}.jpg"),
            answer(16, 16, [1, 2, 3, 255], true, Origin::Cache),
        );
    }
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(9u64);
    let show = |visual: &mut VisualTestContext, names: &[&str]| {
        let wants = names.iter().map(|name| want(&format!("C:\\x\\{name}.jpg")));
        service.update(visual, |t, cx| t.show(viewer, "tab1", wants.collect(), cx));
        settle(visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    };
    let rest = |visual: &mut VisualTestContext| {
        visual.background_executor.advance_clock(REST);
        visual.run_until_parked();
    };
    let held = |visual: &mut VisualTestContext| service.read_with(visual, |t, _| (t.held_count(), t.held_bytes()));
    let has = |visual: &mut VisualTestContext, name: &str| {
        let look = service.read_with(visual, |t, _| t.look(&file("C:\\x", name, 2, 1), 96.0, 1.0));
        matches!(look, Look::Picture(_))
    };

    show(&mut visual, &["a", "b"]);
    // What is shown stays, however long: the source lets go of its own copies meanwhile.
    for _ in 0..3 {
        rest(&mut visual);
    }
    assert_eq!(held(&mut visual), (2, 2 * 1024));
    assert_eq!(fake.let_go.get(), 3);

    // b scrolls away: it stays for the rest of this round and for the next one, as it was shown since the last.
    show(&mut visual, &["a"]);
    rest(&mut visual);
    assert!(has(&mut visual, "b.jpg"), "shown one round ago at the most");
    // Shown again in time, it stays, and nothing is asked for.
    show(&mut visual, &["a", "b"]);
    show(&mut visual, &["a"]);
    rest(&mut visual);
    assert!(has(&mut visual, "b.jpg"));
    assert_eq!(fake.asked.borrow().len(), 2);
    // Not shown for a whole round: it goes, with what it cost. a is on screen and stays.
    rest(&mut visual);
    assert!(!has(&mut visual, "b.jpg") && has(&mut visual, "a.jpg"));
    assert_eq!(held(&mut visual), (1, 1024));
    // It is not left for a view to free, as none may draw for a long time.
    assert_eq!(service.update(&mut visual, |t, _| t.take_evicted()).len(), 0);
    // The view that comes back to it asks for it again.
    show(&mut visual, &["a", "b"]);
    assert_eq!(fake.asked.borrow().len(), 3);
    assert!(has(&mut visual, "b.jpg"));

    // The folder is left: both go, and the rounds end two after that, when the source has let go of the last.
    show(&mut visual, &[]);
    rest(&mut visual);
    assert_eq!(held(&mut visual).0, 2);
    rest(&mut visual);
    assert_eq!(held(&mut visual), (0, 0));
    let told = fake.let_go.get();
    for _ in 0..4 {
        rest(&mut visual);
    }
    assert_eq!(fake.let_go.get(), told + 1, "one more round, and then none");
    // A picture that comes later starts them again.
    show(&mut visual, &["a"]);
    rest(&mut visual);
    assert_eq!(fake.let_go.get(), told + 2);
    assert!(has(&mut visual, "a.jpg"));
}

/// A file whose picture at the size asked for is not there yet (it is online only, or its handler took too long) is
/// drawn with the one of another size for as long as it is in sight.
#[gpui_kit::test]
fn the_picture_that_stands_in_for_one_that_never_comes_stays_while_its_file_is_in_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    let path = "C:\\x\\a.jpg";
    let picture = answer(96, 96, [1, 2, 3, 255], true, Origin::Cache);
    fake.answers.borrow_mut().insert(path.into(), picture);
    let (mut visual, service) = service(cx, &fake);
    let viewer = EntityId::from(9u64);
    let show = |visual: &mut VisualTestContext, step: Option<u16>| {
        let wants = step.map(|step| Want {
            step: step.into(),
            square: step.into(),
            ..want(path)
        });
        service.update(visual, |t, cx| t.show(viewer, "tab1", wants.into_iter().collect(), cx));
        settle(visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    };
    let rest = |visual: &mut VisualTestContext| {
        visual.background_executor.advance_clock(REST);
        visual.run_until_parked();
    };
    let look = |visual: &mut VisualTestContext| {
        service.read_with(visual, |t, _| t.look(&file("C:\\x", "a.jpg", 2, 1), 128.0, 1.0))
    };
    show(&mut visual, Some(96));
    // Zoomed, and the bigger one does not come: nothing is held for that size.
    fake.answers.borrow_mut().insert(path.into(), none(false));
    show(&mut visual, Some(128));
    assert!(matches!(look(&mut visual), Look::StandIn(_)));
    for _ in 0..4 {
        rest(&mut visual);
    }
    assert!(
        matches!(look(&mut visual), Look::StandIn(_)),
        "no view shows that size, and it is all there is"
    );
    // The file is out of sight: it goes like any other.
    show(&mut visual, None);
    rest(&mut visual);
    rest(&mut visual);
    assert_eq!(service.read_with(&visual, |t, _| t.held_count()), 0);
}

/// At the biggest sizes a screenful is over the budget by itself, and a zoom must not turn its pictures into icons.
#[gpui_kit::test]
fn a_picture_stays_over_the_budget_while_it_stands_in_for_one_to_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    for name in ["a", "b", "c"] {
        fake.answers.borrow_mut().insert(
            format!("C:\\x\\{name}.jpg"),
            answer(16, 16, [1, 2, 3, 255], true, Origin::Cache),
        );
    }
    let (mut visual, service) = service(cx, &fake);
    // Room for one 16 x 16 picture.
    service.update(&mut visual, |t, _| t.set_budget(1024));
    let viewer = EntityId::from(9u64);
    let mut show = |names: &[&str], step: u16, coming: usize| {
        let wants = names.iter().map(|name| Want {
            step: step.into(),
            square: step.into(),
            ..want(&format!("C:\\x\\{name}.jpg"))
        });
        service.update(&mut visual, |t, cx| t.show(viewer, "tab1", wants.collect(), cx));
        settle(&mut visual, |cx| {
            service.read_with(cx, |t, _| t.pending_count() == coming)
        });
        let photo = file("C:\\x", "a.jpg", 2, 1);
        service.read_with(&visual, |t, _| t.look(&photo, 128.0, 1.0))
    };
    show(&["a"], 96, 0);
    // Zoomed: b's bigger picture is in before a's.
    fake.held_back.borrow_mut().insert("C:\\x\\a.jpg".into());
    assert!(matches!(show(&["a", "b"], 128, 1), Look::StandIn(_)));
    // Nobody waits for a's once it has scrolled away.
    assert!(matches!(show(&["b", "c"], 128, 0), Look::Icon));
}

#[gpui_kit::test]
fn a_burst_is_timed_from_its_first_ask_to_its_last_answer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Rc::new(Fake::default());
    fake.answers
        .borrow_mut()
        .insert("C:\\x\\a.jpg".into(), answer(8, 8, [1, 2, 3, 255], true, Origin::Made));
    let (mut visual, service) = service(cx, &fake);
    service.update(&mut visual, |t, cx| t.time("tab1", "dir:C:\\x:grid", cx));
    let viewer = EntityId::from(11u64);
    service.update(&mut visual, |t, cx| {
        t.show(viewer, "tab1", vec![want("C:\\x\\a.jpg")], cx);
    });
    assert_eq!(
        service.read_with(&visual, |t, _| t.run("tab1").map(|r| r.pending)),
        Some(1)
    );
    settle(&mut visual, |cx| service.read_with(cx, |t, _| t.pending_count() == 0));
    let run = service
        .read_with(&visual, |t, _| t.run("tab1").cloned())
        .expect("a run");
    assert_eq!((run.found, run.made, run.pending), (1, 1, 0));
    assert!((run.made_ms - 1.5).abs() < 1e-6 && run.elapsed_ms >= 0.0);
    // The same scope again keeps the burst; another starts a new one.
    service.update(&mut visual, |t, cx| t.time("tab1", "dir:C:\\x:grid", cx));
    assert_eq!(
        service.read_with(&visual, |t, _| t.run("tab1").map(|r| r.found)),
        Some(1)
    );
    service.update(&mut visual, |t, cx| t.time("tab1", "dir:C:\\y:grid", cx));
    assert_eq!(
        service.read_with(&visual, |t, _| t.run("tab1").map(|r| r.found)),
        Some(0)
    );
}

/// A key built from a mixed-case, non-ASCII path in a reused buffer finds the key `Want::key` made, with
/// nothing allocated for the lookup: the buffer keeps its place in memory from one lookup to the next.
#[test]
fn a_tile_is_found_by_a_borrowed_key_without_allocating() {
    let path = r"C:\Users\Ünï\Photos\IMG_0001.JPG";
    let mut want = want(path);
    want.modified = 7;
    want.bytes = 9;
    let mut held: Lru<Key, u32> = Lru::new();
    held.insert(want.key(), 42);

    let mut buffer = String::new();
    let lookup = |path: &str, step: u32, buffer: &mut String| {
        lower_into(path, buffer);
        let key = KeyRef {
            path: buffer,
            step,
            modified: 7,
            bytes: 9,
            cloud: false,
        };
        held.get_by::<dyn KeyParts>(&key).copied()
    };
    assert_eq!(lookup(path, want.step, &mut buffer), Some(42));
    // Another case of the same path is the same file; another size is not.
    assert_eq!(lookup(&path.to_uppercase(), want.step, &mut buffer), Some(42));
    assert_eq!(lookup(path, want.step + 1, &mut buffer), None);
    // The buffer grew for the first path and was only rewritten since.
    let (at, capacity) = (buffer.as_ptr(), buffer.capacity());
    for _ in 0..100 {
        assert_eq!(lookup(path, want.step, &mut buffer), Some(42));
    }
    assert_eq!((buffer.as_ptr(), buffer.capacity()), (at, capacity));
}

/// `Thumbnails::look` ignores the case of a path as the keys do, and the stand-in for a path is found by its
/// lowercase path too.
#[test]
fn the_lowering_a_key_and_a_lookup_share_keeps_greek_and_ascii_alike() {
    for path in [r"C:\A\B.PNG", r"C:\ΟΔΟΣ\Σ.png", r"C:\İstanbul\ß.JPG"] {
        let mut buffer = String::new();
        lower_into(path, &mut buffer);
        assert_eq!(want(path).key().path, buffer, "{path}");
    }
}
