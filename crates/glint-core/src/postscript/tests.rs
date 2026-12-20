use super::*;
use crate::archive::extract::testing::Scratch;
use std::cell::Cell;

/// A PNG of 40 x 20 pixels, all of one color: 200 red, 100 green and 50 blue.
const PNG: [u8; 93] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x28, 0x00, 0x00, 0x00, 0x14, 0x08, 0x02, 0x00, 0x00, 0x00, 0x70, 0x24, 0xE8, 0xEC, 0x00, 0x00, 0x00, 0x24, 0x49,
    0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x38, 0x91, 0x62, 0x34, 0x20, 0x88, 0x61, 0xD4, 0xE2, 0x51, 0x8B, 0x47, 0x2D,
    0x1E, 0xB5, 0x78, 0xD4, 0xE2, 0x51, 0x8B, 0x47, 0x2D, 0x1E, 0xB5, 0x78, 0xE4, 0x58, 0x0C, 0x00, 0xBA, 0xC0, 0x45,
    0xFD, 0x91, 0x19, 0x02, 0x2C, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Stands in for stet: it notes what it is told, then copies `picture.png` to what comes after `-o`.
const DRAWS: &str = r#"@echo off
echo %*>"%~dp0told.txt"
:next
if "%~1"=="" exit /b 1
if "%~1"=="-o" goto draw
shift /1
goto next
:draw
copy /y "%~dp0picture.png" "%~2" >nul
"#;
/// Stands in for a stet that never ends.
const NEVER_ENDS: &str = "@for /l %%n in (0, 0, 1) do @rem\n";

/// A folder with an EPS drawing of 40 by 20 points, a stand-in for stet that does what `script` says, and the folder
/// the stand-in works in.
struct Desk {
    dir: Scratch,
    work: PathBuf,
}

impl Desk {
    fn new(name: &str, script: &str) -> Self {
        let dir = Scratch::new(name);
        let work = dir.join("work");
        fs::create_dir(&work).expect("it is made");
        fs::write(dir.join("stet.cmd"), script.replace('\n', "\r\n")).expect("it is written");
        fs::write(dir.join("picture.png"), PNG).expect("it is written");
        let drawing = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 40 20\n";
        fs::write(dir.join("100% logo.eps"), drawing).expect("it is written");
        Self { dir, work }
    }

    fn drawing(&self) -> Drawing {
        Drawing::open(&self.dir.join("100% logo.eps")).expect("it is read")
    }

    /// The drawing, by the stand-in.
    ///
    /// # Errors
    ///
    /// Those of [`Drawing::drawn`].
    fn drawn(&self, scale: f64, limits: Limits, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
        let stet = Command::new(self.dir.join("stet.cmd"));
        self.drawing().drawn_by(stet, &self.work, scale, limits, wanted)
    }

    /// How many files the stand-in's folder has.
    fn left(&self) -> usize {
        fs::read_dir(&self.work).expect("it is there").count()
    }
}

#[test]
fn stet_is_told_what_to_draw_and_what_it_drew_is_read() {
    let desk = Desk::new("stet-draws", DRAWS);
    let drawn = desk.drawn(1.5, Limits::THUMBNAIL, || true).expect("it is drawn");
    assert_eq!((drawn.width, drawn.height), (40, 20));
    assert_eq!(drawn.bgra, [50, 100, 200, 255].repeat(800));
    let told = fs::read_to_string(desk.dir.join("told.txt")).expect("it was told");
    let (options, files) = told.split_once(" -o ").expect("it is told where to draw");
    assert_eq!(
        options,
        "--safer --device png --pages 1 --dpi 108 --max-page-size 14400 --threads 1 --max-vm 512"
    );
    let (picture, drawing) = files.split_once(' ').expect("the picture, then the drawing");
    let own = format!("{}-", std::process::id());
    assert!(picture.starts_with(&own) && is_picture(Path::new(picture)), "{picture}");
    assert!(drawing.contains("100% logo.eps"), "{drawing}");
    assert_eq!(desk.left(), 0, "its picture is gone once it is read");
}

#[test]
fn a_picture_larger_than_was_asked_for_is_made_smaller() {
    let desk = Desk::new("stet-large", DRAWS);
    let drawn = desk.drawn(0.5, Limits::THUMBNAIL, || true).expect("it is drawn");
    assert_eq!((drawn.width, drawn.height), (21, 11));
}

#[test]
fn a_page_larger_than_stet_takes_is_allowed_for() {
    let dir = Scratch::new("stet-page");
    let path = dir.join("banner.eps");
    fs::write(&path, b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 16000 200\n").expect("it is written");
    let drawing = Drawing::open(&path).expect("it is read");
    let told = drawing.arguments(0.01, Limits::PREVIEW).join(" ".as_ref());
    let told = told.to_str().expect("it is text");
    assert!(told.contains(" --max-page-size 16000 "), "{told}");
}

#[test]
fn a_drawing_stet_cant_draw_has_no_picture() {
    // It says that something went wrong, or it ends well and there is nothing.
    for script in ["@exit /b 3\n", "@exit /b 0\n"] {
        let desk = Desk::new("stet-fails", script);
        let drawn = desk.drawn(1., Limits::THUMBNAIL, || true);
        assert!(matches!(drawn, Err(Error::Failed)), "{drawn:?}");
        assert_eq!(desk.left(), 0);
    }
}

#[test]
fn a_drawing_is_stopped_once_nobody_waits_for_it_or_its_time_is_up() {
    let desk = Desk::new("stet-stops", NEVER_ENDS);
    let started = Instant::now();
    let looks = Cell::new(0);
    let stopped = desk.drawn(1., Limits::PREVIEW, || looks.replace(looks.get() + 1) < 3);
    assert!(matches!(stopped, Err(Error::Stopped)), "{stopped:?}");
    assert_eq!(looks.get(), 4);
    let brief = Limits {
        time: Duration::from_millis(50),
        ..Limits::PREVIEW
    };
    let late = desk.drawn(1., brief, || true);
    assert!(matches!(late, Err(Error::TooSlow)), "{late:?}");
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "neither waited for its end"
    );
}

#[test]
fn a_drawing_nobody_waits_for_is_never_begun() {
    let desk = Desk::new("stet-unwanted", DRAWS);
    let unwanted = desk.drawn(1., Limits::PREVIEW, || false);
    assert!(matches!(unwanted, Err(Error::Stopped)), "{unwanted:?}");
    assert!(!desk.dir.join("told.txt").exists());
}

#[test]
fn pictures_left_behind_are_swept_and_stets_list_of_fonts_is_not() {
    let dir = Scratch::new("stet-sweep");
    let fonts = dir.join(".cache");
    fs::create_dir(&fonts).expect("it is made");
    fs::write(dir.join("1-0.png"), PNG).expect("it is written");
    fs::write(dir.join("notes.txt"), "kept").expect("it is written");
    sweep(&dir, LEFT_BEHIND);
    assert!(dir.join("1-0.png").exists(), "one just drawn may be another Glint's");
    sweep(&dir, Duration::ZERO);
    assert!(!dir.join("1-0.png").exists());
    assert!(fonts.exists() && dir.join("notes.txt").exists());
}
