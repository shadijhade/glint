//! What a file says of itself that a name can be made of: when a photo was taken, who plays a song, what a document
//! begins with, which program it is. The rename box offers such names ([`glint_model::better_names`]).

use crate::doctext::{self, PdfPages, READABLE};
use crate::fsx::{Listing, on_other_computer};
use crate::host::async_runtime::spawn_blocking;
use crate::sheet::extension;
use crate::{archive, media, shell, textenc};
use chrono::{Datelike as _, Local, TimeZone as _};
use glint_model::better_names::{Origin, Told};
use glint_model::file_types::NOTES;
use glint_model::markdown::markdown_title;
use glint_model::num::saturating_i64;
use glint_model::paths::into_text;
use glint_win::shell::{Properties, PropertyKey};
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The archives that are looked into. A compressed tar would have to be unpacked to its end for it, and RAR has a process
/// of its own.
const LISTED: &[&str] = &["zip", "7z"];
/// The presentations, in whose text a slide's title comes after its number.
const SLIDES: &[&str] = &["pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "odp", "otp"];
/// A document larger than this isn't read for its title: it would take a while, and is likely full of pictures.
const LARGEST_DOCUMENT: u64 = 64 << 20;
/// How much of a text file is read for its first words, in bytes.
const TEXT_READ: u64 = 64 << 10;
/// How many lines there can be before a text's title: comments and settings.
const TITLE_LINES: usize = 20;
/// What is longer than this, in characters, is a paragraph and no title.
const LONGEST_TITLE: usize = 120;
/// A camera or a program whose clock was never set says that it is 1904, 1970 or 1980.
const FIRST_YEAR: i32 = 1981;

/// Reads what the file at `path` says of itself. One that can't be read says nothing, and nor does one of a kind that
/// nothing is known of or one on another computer: nobody asked for it, so nothing is fetched over a network. Nothing
/// more is begun once `goes_on` says no, and a document is left in the middle.
pub async fn told(path: PathBuf, goes_on: impl Fn() -> bool + Send + 'static) -> Told {
    let extension = extension(&path);
    let extension = extension.as_str();
    let is_document = extension == "pdf" || READABLE.contains(&extension);
    let file = path.clone();
    let is_worth_it = spawn_blocking(move || {
        let is_small = || std::fs::metadata(&file).is_ok_and(|file| file.len() <= LARGEST_DOCUMENT);
        !on_other_computer(&into_text(&file)) && (!is_document || is_small())
    });
    if !is_worth_it.await.unwrap_or(false) {
        return Told::default();
    }
    if READABLE.contains(&extension) {
        let read = doctext::read_markdown(path, goes_on).await;
        let text = read.map(|reading| reading.text).unwrap_or_default();
        let title = markdown_title(&text);
        return if SLIDES.contains(&extension) {
            // A slide without a title has only its number, in words.
            titled(title.split_once(". ").map_or("", |(_, title)| title))
        } else {
            titled(&title)
        };
    }
    let read: fn(&Path) -> Option<Told> = match extension {
        "pdf" => {
            let read = spawn_blocking(move || PdfPages::new(path, None).read(0, goes_on));
            let page = read.await.ok().and_then(Result::ok);
            return said(Origin::Text, page.and_then(|page| page.title()));
        }
        "exe" => program,
        _ if NOTES.contains(&extension) => note,
        _ if LISTED.contains(&extension) => packed,
        _ if media::medium_of(extension).is_some() => recorded,
        _ => return Told::default(),
    };
    let read = spawn_blocking(move || goes_on().then(|| read(&path)).flatten());
    read.await.ok().flatten().unwrap_or_default()
}

/// One of `names` for each that is there.
fn said(origin: Origin, names: impl IntoIterator<Item = String>) -> Told {
    Told {
        names: names.into_iter().map(|name| (name, origin)).collect(),
        taken: None,
    }
}

/// What is written at the top of a text, when it is short enough for a title.
fn titled(title: &str) -> Told {
    let is_title = !title.is_empty() && title.chars().count() <= LONGEST_TITLE;
    said(Origin::Text, is_title.then(|| title.to_owned()))
}

/// The title of a text, or else its first line.
fn note(path: &Path) -> Option<Told> {
    let mut start = Vec::new();
    File::open(path).ok()?.take(TEXT_READ).read_to_end(&mut start).ok()?;
    let read = textenc::decode(&start, true);
    let mark = match extension(path).as_str() {
        "org" => "#+title:",
        "adoc" => "=",
        _ => "",
    };
    let marked = |line: &str| {
        let (before, title) = line.trim().split_once(' ')?;
        before.eq_ignore_ascii_case(mark).then(|| title.to_owned())
    };
    let title = read.text.lines().take(TITLE_LINES).find_map(marked);
    (!read.binary).then(|| titled(&title.unwrap_or_else(|| markdown_title(&read.text))))
}

/// When a photo or video was taken, and what a song's tags say: who plays it and its title, or its number and its title.
fn recorded(path: &Path) -> Option<Told> {
    let found = media::details_now(path)?;
    let title = found.title.as_deref();
    let played = found
        .artist
        .as_deref()
        .zip(title)
        .map(|(artist, title)| format!("{artist} - {title}"));
    let numbered = found
        .track
        .zip(title)
        .map(|(track, title)| format!("{track:02} {title}"));
    // A video says it in the time of no place, which this PC's stands for.
    let here = || Local.timestamp_millis_opt(saturating_i64(found.taken?)).earliest();
    let taken = found.clock.or_else(|| here().map(|taken| taken.naive_local()));
    let taken = taken.filter(|taken| taken.year() >= FIRST_YEAR);
    Some(Told {
        taken: taken.map(|taken| {
            (
                taken.format("%Y-%m-%d").to_string(),
                taken.format("%H.%M.%S").to_string(),
            )
        }),
        ..said(Origin::Tags, played.into_iter().chain(numbered))
    })
}

/// The one folder that an archive holds, and nothing beside it.
fn packed(path: &Path) -> Option<Told> {
    let Listing::Folder { entries, .. } = archive::list(&into_text(path), Instant::now())?.ok()? else {
        return None;
    };
    let [only] = entries.as_slice() else { return None };
    only.dir
        .then(|| said(Origin::Inside, only.name.to_str().map(str::to_owned)))
}

/// A program's name and version, as its maker wrote them into it.
fn program(path: &Path) -> Option<Told> {
    let path = path.to_owned();
    let read = move || {
        let properties = Properties::of(&path).ok()?;
        let name = properties.text(PropertyKey::PRODUCT_NAME)?;
        Some((name, properties.text(PropertyKey::PRODUCT_VERSION).unwrap_or_default()))
    };
    let (name, version) = shell::in_sta(read).ok()??;
    Some(said(Origin::Program, [format!("{name} {}", short_version(&version))]))
}

/// The numbers a version begins with, without the zeros that say nothing: "2.1" for "2.1.0.0", and "2.56.1" for
/// "2.56.1.windows.2".
fn short_version(version: &str) -> &str {
    let numbers = version
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()
        .unwrap_or("");
    let numbers = numbers.trim_end_matches('.');
    let mut short = numbers;
    while short.matches('.').count() > 1
        && let Some(shorter) = short.strip_suffix(".0")
    {
        short = shorter;
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::doctext::pdf::tests::written as pdf;
    use crate::host::async_runtime::block_on;

    /// The names that the file called `name` in `dir` says it has, and what each was made of.
    fn names(dir: &Path, name: &str) -> Vec<(String, Origin)> {
        block_on(told(dir.join(name), || true)).names
    }

    #[test]
    fn a_text_says_its_title_or_its_first_line() {
        let dir = Scratch::new("told-text");
        std::fs::write(dir.join("a.md"), "Some words before.\r\n\r\n# The *plan*\r\n").expect("written");
        std::fs::write(dir.join("b.txt"), "\r\n\r\nShopping list\r\nmilk\r\n").expect("written");
        std::fs::write(dir.join("c.txt"), "word ".repeat(60)).expect("written");
        std::fs::write(dir.join("d.txt"), [0, 1, 2, 3, 0, 255]).expect("written");
        std::fs::write(dir.join("e.rs"), "Shopping list").expect("written");
        std::fs::write(dir.join("f.org"), "# -*- mode: org -*-\n#+Title: The plan\n\n* First\n").expect("written");
        std::fs::write(dir.join("g.adoc"), "= The plan\nSomebody\n\nText.\n").expect("written");
        assert_eq!(names(&dir, "a.md"), [("The plan".to_owned(), Origin::Text)]);
        assert_eq!(names(&dir, "b.txt"), [("Shopping list".to_owned(), Origin::Text)]);
        for marked in ["f.org", "g.adoc"] {
            assert_eq!(names(&dir, marked), [("The plan".to_owned(), Origin::Text)], "{marked}");
        }
        for nothing in ["c.txt", "d.txt", "e.rs", "missing.txt"] {
            assert_eq!(names(&dir, nothing), [], "{nothing}");
        }
    }

    #[test]
    fn a_document_says_what_it_begins_with() {
        let dir = Scratch::new("told-documents");
        let body = "<w:body><w:p><w:r><w:t>Minutes of May</w:t></w:r></w:p></w:body>";
        doctext::tests::zip(&dir.join("a.docx"), &[("word/document.xml", body)]);
        assert_eq!(names(&dir, "a.docx"), [("Minutes of May".to_owned(), Origin::Text)]);
        // Its title goes on in a second line.
        let title = r#"<w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Quarterly</w:t><w:br/><w:t>report</w:t></w:r></w:p>"#;
        let body = format!("<w:body>{title}</w:body>");
        doctext::tests::zip(&dir.join("b.docx"), &[("word/document.xml", &body)]);
        assert_eq!(names(&dir, "b.docx"), [("Quarterly report".to_owned(), Origin::Text)]);
        // Nobody waits for it, or for a note.
        std::fs::write(dir.join("a.txt"), "Shopping list").expect("written");
        assert_eq!(names(&dir, "a.txt").len(), 1);
        for unwanted in ["a.docx", "a.txt"] {
            assert_eq!(
                block_on(told(dir.join(unwanted), || false)),
                Told::default(),
                "{unwanted}"
            );
        }
        // One line in one size is no title, and a larger one is. The page's text ends and goes on in another size here.
        let titled = "Dear reader, this is all there is) Tj ET BT /F 20 Tf 50 750 Td (The plan";
        for (name, text) in [("b.pdf", "one"), ("c.pdf", titled)] {
            std::fs::write(dir.join(name), pdf(&[text])).expect("written");
        }
        assert_eq!(names(&dir, "b.pdf"), []);
        assert_eq!(names(&dir, "c.pdf"), [("The plan".to_owned(), Origin::Text)]);
    }

    /// A second of silence that says which song it is.
    fn song(title: &str, artist: &str, track: &str) -> Vec<u8> {
        let part = |name: &[u8], content: Vec<u8>| {
            let size = u32::try_from(content.len()).expect("a short one").to_le_bytes();
            let filler = vec![0; content.len() % 2];
            [name.to_vec(), size.into(), content, filler].concat()
        };
        // Plain samples of one byte, 8000 a second, of one channel.
        let (plain, channels, rate) = (1_u16.to_le_bytes(), 1_u16.to_le_bytes(), 8000_u32.to_le_bytes());
        let kind = [
            &plain[..],
            &channels,
            &rate,
            &rate,
            &1_u16.to_le_bytes(),
            &8_u16.to_le_bytes(),
        ]
        .concat();
        let says = [(b"INAM", title), (b"IART", artist), (b"ITRK", track)];
        let says = says.map(|(name, text)| part(name, format!("{text}\0").into_bytes()));
        let says = [b"INFO".to_vec(), says.concat()].concat();
        let parts = [part(b"fmt ", kind), part(b"LIST", says), part(b"data", vec![128; 8000])];
        part(b"RIFF", [b"WAVE".to_vec(), parts.concat()].concat())
    }

    #[test]
    fn a_song_says_who_plays_it_and_its_place_on_the_album() {
        let dir = Scratch::new("told-song");
        std::fs::write(dir.join("a.wav"), song("Back in Black", "AC/DC", "6")).expect("written");
        assert_eq!(
            names(&dir, "a.wav"),
            [
                ("AC/DC - Back in Black".to_owned(), Origin::Tags),
                ("06 Back in Black".to_owned(), Origin::Tags),
            ]
        );
        std::fs::write(dir.join("b.wav"), song("", "", "")).expect("written");
        assert_eq!(names(&dir, "b.wav"), []);
    }

    #[test]
    fn a_presentation_says_the_title_of_its_first_slide() {
        let dir = Scratch::new("told-slides");
        let made = |name: &str, kind: &str| {
            let said = |tag: &str, text: &str| {
                let holder = format!("<p:nvSpPr><p:nvPr><p:ph {tag}/></p:nvPr></p:nvSpPr>");
                format!("<p:sp>{holder}<p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>")
            };
            let slide = [said(kind, "Our plans"), said(r#"idx="1""#, "for spring")].concat();
            let slide = format!("<p:sld><p:cSld><p:spTree>{slide}</p:spTree></p:cSld></p:sld>");
            let list = r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst></p:presentation>"#;
            let links =
                r#"<Relationships><Relationship Id="rId1" Type="slide" Target="slides/slide1.xml"/></Relationships>"#;
            let parts = [
                ("ppt/presentation.xml", list),
                ("ppt/_rels/presentation.xml.rels", links),
                ("ppt/slides/slide1.xml", &slide),
            ];
            doctext::tests::zip(&dir.join(name), &parts);
            names(&dir, name)
        };
        assert_eq!(
            made("a.pptx", r#"type="title""#),
            [("Our plans".to_owned(), Origin::Text)]
        );
        // One without a title is called after its number, which is no name.
        assert_eq!(made("b.pptx", r#"idx="2""#), []);
    }

    /// A picture in TIFF that says only when it was taken, and in which time zone.
    fn photo(date: &str, zone: &str) -> Vec<u8> {
        let entry = |tag: u16, kind: u16, count: u32, value: u32| {
            let numbers = [tag.to_le_bytes(), kind.to_le_bytes()].concat();
            [numbers, count.to_le_bytes().into(), value.to_le_bytes().into()].concat()
        };
        let table = |entries: &[Vec<u8>]| {
            let count = u16::try_from(entries.len()).expect("a few").to_le_bytes();
            [count.into(), entries.concat(), vec![0; 4]].concat()
        };
        // The pictures' table, the photo's own after it, and the texts that this one points to.
        let of_picture = table(&[entry(0x8769, 4, 1, 26)]);
        let of_photo = table(&[entry(0x9003, 2, 20, 56), entry(0x9011, 2, 7, 76)]);
        let texts = format!("{date}\0{zone}\0").into_bytes();
        // The reader takes no file under 128 bytes.
        let more = vec![0; 128];
        [b"II*\0\x08\0\0\0".to_vec(), of_picture, of_photo, texts, more].concat()
    }

    #[test]
    fn a_photo_says_when_it_was_taken_by_its_cameras_clock() {
        let dir = Scratch::new("told-photo");
        let taken = |date: &str, zone: &str| {
            std::fs::write(dir.join("a.tif"), photo(date, zone)).expect("written");
            block_on(told(dir.join("a.tif"), || true)).taken
        };
        // Wherever this PC is, one of these is in another time zone.
        for zone in ["+13:00", "-11:00"] {
            let said = Some(("2026-08-04".to_owned(), "06.30.00".to_owned()));
            assert_eq!(taken("2026:08:04 06:30:00", zone), said, "{zone}");
        }
        assert_eq!(taken("1980:01:01 06:30:00", "+13:00"), None, "its clock was never set");
    }

    #[test]
    fn an_archive_says_the_one_folder_in_it() {
        let dir = Scratch::new("told-archives");
        let zip = |name: &str, files: &[(&str, &str)]| doctext::tests::zip(&dir.join(name), files);
        zip("one.zip", &[("glint-1.6/a.txt", "a"), ("glint-1.6/b/c.txt", "c")]);
        zip("two.zip", &[("glint-1.6/a.txt", "a"), ("b.txt", "b")]);
        zip("file.zip", &[("a.txt", "a")]);
        assert_eq!(names(&dir, "one.zip"), [("glint-1.6".to_owned(), Origin::Inside)]);
        assert_eq!(names(&dir, "two.zip"), []);
        assert_eq!(names(&dir, "file.zip"), []);
    }

    #[test]
    fn a_program_says_its_name_and_version() {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .expect("Windows has a folder");
        let said = names(&windows, "regedit.exe");
        let [(name, Origin::Program)] = said.as_slice() else {
            panic!("{said:?}");
        };
        assert!(name.contains("Windows") && name.contains("10."), "{name}");
        let dir = Scratch::new("told-program");
        std::fs::write(dir.join("a.exe"), "no program").expect("written");
        assert_eq!(names(&dir, "a.exe"), []);
    }

    #[test]
    fn a_version_is_as_short_as_it_can_be() {
        for (long, short) in [
            ("2.56.1.windows.2", "2.56.1"),
            ("2.1.0.0", "2.1"),
            ("10.0.0", "10.0"),
            ("1.10.20", "1.10.20"),
            ("7", "7"),
            ("4.2-beta", "4.2"),
            ("", ""),
            ("beta", ""),
        ] {
            assert_eq!(short_version(long), short, "{long:?}");
        }
    }
}
