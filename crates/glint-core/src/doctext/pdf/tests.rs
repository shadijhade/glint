use super::*;
use pdf_extract::{EncryptionState, EncryptionVersion, Permissions};
use std::fmt::Write;

/// A PDF being written. Its pages are 600 wide and 800 high.
struct Draft {
    document: Document,
    tree: ObjectId,
    pages: Vec<Object>,
    lock: Option<EncryptionState>,
}

impl Draft {
    fn new() -> Self {
        let mut document = Document::with_version("1.7");
        let tree = document.new_object_id();
        Self {
            document,
            tree,
            pages: Vec::new(),
            lock: None,
        }
    }

    /// Adds a page that runs `content`, with `entries` besides the ones every page has.
    fn page(&mut self, content: &str, entries: &Dictionary) {
        let content = self.document.add_object(Stream::new(Dictionary::new(), content.into()));
        let mut page = dictionary! {
            "Type" => "Page",
            "Parent" => self.tree,
            "MediaBox" => array([0., 0., 600., 800.]),
            "Contents" => content,
        };
        page.extend(entries);
        let page = self.document.add_object(page);
        self.pages.push(page.into());
    }

    /// Adds a form that draws `content`, with `entries` of its own.
    fn form(&mut self, content: &str, entries: &Dictionary) -> ObjectId {
        let mut form = dictionary! { "Type" => "XObject", "Subtype" => "Form" };
        form.extend(entries);
        self.document.add_object(Stream::new(form, content.into()))
    }

    /// Adds a font with a sign for each of `signs`: two bytes each, from 1 on. `entries` are its widths.
    fn font(&mut self, signs: &[&str], entries: &Dictionary) -> ObjectId {
        let mut descendant = dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "Test",
            "FontDescriptor" => dictionary! { "Type" => "FontDescriptor", "FontName" => "Test" },
        };
        descendant.extend(entries);
        let descendant = self.document.add_object(descendant);
        let map = self.unicode_map(signs, 4);
        self.document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "Test",
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![descendant.into()],
            "ToUnicode" => map,
        })
    }

    /// Adds a list of what the signs from 1 on stand for, whose codes have so many digits.
    fn unicode_map(&mut self, signs: &[&str], digits: usize) -> ObjectId {
        let (first, last) = ("0".repeat(digits), "F".repeat(digits));
        let mut map = format!(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
             1 begincodespacerange <{first}> <{last}> endcodespacerange\n{} beginbfchar\n",
            signs.len()
        );
        for (n, sign) in signs.iter().enumerate() {
            let units: Vec<String> = sign.encode_utf16().map(|unit| format!("{unit:04X}")).collect();
            writeln!(map, "<{:0digits$X}> <{}>", n + 1, units.concat()).expect("a string takes any text");
        }
        map.push_str("endbfchar endcmap CMapName currentdict /CMap defineresource pop end end");
        self.document.add_object(Stream::new(Dictionary::new(), map.into()))
    }

    /// The PDF's bytes, which `password` opens.
    fn locked(mut self, password: &str) -> Vec<u8> {
        let id = Object::string_literal("a name of its own");
        self.document.trailer.set("ID", vec![id.clone(), id]);
        let lock = EncryptionVersion::V2 {
            document: &self.document,
            owner_password: "owner",
            user_password: password,
            key_length: 128,
            permissions: Permissions::all(),
        };
        let lock = EncryptionState::try_from(lock).expect("a password that can be used");
        self.lock = Some(lock);
        self.written()
    }

    /// The PDF's bytes.
    fn written(mut self) -> Vec<u8> {
        let count = i64::try_from(self.pages.len()).expect("a few pages");
        self.document.set_object(
            self.tree,
            dictionary! { "Type" => "Pages", "Kids" => self.pages, "Count" => count },
        );
        let catalog = self
            .document
            .add_object(dictionary! { "Type" => "Catalog", "Pages" => self.tree });
        self.document.trailer.set("Root", catalog);
        if let Some(lock) = self.lock {
            self.document.encrypt(&lock).expect("it isn't locked yet");
        }
        let mut bytes = Vec::new();
        self.document.save_to(&mut bytes).expect("a document is written");
        bytes
    }

    fn opened(self) -> Pdf {
        Pdf::new(Document::load_mem(&self.written()).expect("what was written"))
    }

    fn pages(self) -> Vec<Page> {
        self.opened().pages().collect()
    }

    /// The only page.
    fn only(self) -> Page {
        let mut pages = self.pages();
        assert_eq!(pages.len(), 1, "the document has one page");
        pages.remove(0)
    }
}

/// A PDF that says one of `texts` on each page.
fn saying(texts: &[&str]) -> Draft {
    let mut draft = Draft::new();
    for text in texts {
        draft.page(&format!("BT /F 10 Tf 50 700 Td ({text}) Tj ET"), &in_helvetica());
    }
    draft
}

/// The bytes of a PDF that says one of `texts` on each page.
pub(in crate::doctext) fn written(texts: &[&str]) -> Vec<u8> {
    saying(texts).written()
}

/// The bytes of one that says so once `password` is given.
pub(in crate::doctext) fn locked(password: &str, texts: &[&str]) -> Vec<u8> {
    saying(texts).locked(password)
}

fn array(numbers: impl IntoIterator<Item = f32>) -> Vec<Object> {
    numbers.into_iter().map(Object::Real).collect()
}

/// The font that every reader has, whose letters `a`, `b` and `e` are 0.556 of its size wide.
fn helvetica() -> Dictionary {
    dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" }
}

/// A page's entry of resources, with `fonts` by their names.
fn with_fonts(fonts: Dictionary) -> Dictionary {
    dictionary! { "Resources" => dictionary! { "Font" => fonts } }
}

fn in_helvetica() -> Dictionary {
    with_fonts(dictionary! { "F" => helvetica() })
}

/// The text of a page that runs `content` in Helvetica.
fn text_of(content: &str) -> String {
    let mut draft = Draft::new();
    draft.page(content, &in_helvetica());
    draft.only().text.as_str().to_owned()
}

/// The left, top, right and bottom of `words` on a page that is shown this large, to a tenth.
fn place_of(page: &Page, words: &str, (width, height): (f32, f32)) -> [f32; 4] {
    let at = page.text.as_str().find(words).expect("the page has the words");
    let areas: Vec<_> = page.text.areas_of(iter::once(at..at + words.len())).flatten().collect();
    assert_eq!(areas.len(), 1, "the words are one stretch of a line");
    areas[0].on_page(width, height).map(|side| (side * 10.).round() / 10.)
}

#[test]
fn a_pages_text_is_where_the_page_shows_it() {
    let mut draft = Draft::new();
    draft.page("BT /F 100 Tf 50 700 Td (be) Tj 0 -120 Td (a) Tj ET", &in_helvetica());
    let page = draft.only();
    assert_eq!(page.text.as_str(), "be\na");
    assert!(!page.broken);
    // From the top: the baseline is at 100, and a line reaches 85 above it and 25 below.
    assert_eq!(place_of(&page, "be", (600., 800.)), [50., 15., 161.2, 125.]);
    assert_eq!(place_of(&page, "e", (600., 800.)), [105.6, 15., 161.2, 125.]);
    assert_eq!(place_of(&page, "a", (600., 800.)), [50., 135., 105.6, 245.]);
}

#[test]
fn text_stands_where_its_size_its_spacing_and_its_matrix_put_it() {
    let place = |content: &str| {
        let mut draft = Draft::new();
        draft.page(content, &in_helvetica());
        place_of(&draft.only(), "b", (600., 800.))
    };
    let plain = [105.6, 15., 161.2, 125.];
    assert_eq!(place("BT /F 100 Tf 50 700 Td (ab) Tj ET"), plain);
    assert_eq!(place("BT /F 1 Tf 100 0 0 100 50 700 Tm (ab) Tj ET"), plain);
    assert_eq!(place("2 0 0 2 0 0 cm BT /F 50 Tf 25 350 Td (ab) Tj ET"), plain);
    // A font that is upside down in a page that is.
    assert_eq!(
        place("1 0 0 -1 0 800 cm BT /F -100 Tf -1 0 0 1 50 100 Tm (ab) Tj ET"),
        plain
    );
    // Moved by 10 after each letter, squeezed to a half, raised by 20, and put nearer by a tenth of its size.
    assert_eq!(
        place("BT /F 100 Tf 10 Tc 50 700 Td (ab) Tj ET"),
        [115.6, 15., 181.2, 125.]
    );
    assert_eq!(
        place("BT /F 100 Tf 50 Tz 50 700 Td (ab) Tj ET"),
        [77.8, 15., 105.6, 125.]
    );
    assert_eq!(
        place("BT /F 100 Tf 20 Ts 50 700 Td (ab) Tj ET"),
        [105.6, 0., 161.2, 105.]
    );
    assert_eq!(
        place("BT /F 100 Tf 50 700 Td [(a) 100 (b)] TJ ET"),
        [95.6, 15., 151.2, 125.]
    );
}

#[test]
fn every_operation_that_shows_text_is_read() {
    let shown = "BT /F 10 Tf 12 TL 50 700 Td (one) Tj (two) ' 1 2 (three ) \" [(fo) 20 (ur) -500 (five)] TJ ET";
    assert_eq!(text_of(shown), "one\ntwo\nthree four five");
}

#[test]
fn a_turned_page_has_its_text_where_it_is_shown() {
    let place = |turn: i64, (width, height)| {
        let mut draft = Draft::new();
        let mut entries = in_helvetica();
        entries.set("Rotate", turn);
        // The part of the paper that is shown is 400 wide and 600 high.
        entries.set("CropBox", array([100., 100., 500., 700.]));
        draft.page("BT /F 100 Tf 150 500 Td (a) Tj ET", &entries);
        place_of(&draft.only(), "a", (width, height))
    };
    let upright = [50., 115., 105.6, 225.];
    assert_eq!(place(0, (400., 600.)), upright);
    assert_eq!(place(360, (400., 600.)), upright);
    // The top is at the right: what was 115 from it is 115 from the right end.
    assert_eq!(place(90, (600., 400.)), [375., 50., 485., 105.6]);
    assert_eq!(place(180, (400., 600.)), [294.4, 375., 350., 485.]);
    assert_eq!(place(-90, (600., 400.)), [115., 294.4, 225., 350.]);
}

#[test]
fn a_page_has_what_the_pages_around_it_say() {
    let mut draft = Draft::new();
    draft.page("BT /F 100 Tf 100 100 Td (a) Tj ET", &Dictionary::new());
    let tree = draft.tree;
    let mut pdf = draft.opened();
    // What the group says goes for a page that doesn't say it itself.
    let group = pdf.document.get_dictionary_mut(tree).expect("the group of pages");
    group.extend(&in_helvetica());
    group.set("CropBox", array([0., 0., 300., 400.]));
    let page = pdf.page(0).expect("a page");
    assert_eq!(place_of(&page, "a", (300., 400.)), [100., 215., 155.6, 325.]);
}

#[test]
fn a_part_that_is_beside_the_paper_is_passed_over() {
    let mut draft = Draft::new();
    let mut entries = in_helvetica();
    entries.set("CropBox", array([700., 0., 900., 800.]));
    draft.page("BT /F 100 Tf 50 700 Td (a) Tj ET", &entries);
    assert_eq!(place_of(&draft.only(), "a", (600., 800.)), [50., 15., 105.6, 125.]);
}

#[test]
fn a_forms_text_is_where_the_form_is_drawn_and_in_its_own_fonts() {
    let mut draft = Draft::new();
    let theirs = draft.font(&["x", "y"], &dictionary! { "DW" => 500 });
    let mut entries = with_fonts(dictionary! { "F" => theirs });
    entries.set("Matrix", array([2., 0., 0., 2., 100., 100.]));
    // Its font has the name that the page's has, and what it sets for itself ends with it.
    let form = draft.form("q 5 Tc BT /F 50 Tf 0 100 Td <00010002> Tj ET", &entries);
    let resources =
        dictionary! { "Font" => dictionary! { "F" => helvetica() }, "XObject" => dictionary! { "X" => form } };
    let content = "BT /F 10 Tf 50 750 Td (before) Tj ET q 1 0 0 1 10 20 cm /X Do Q BT 50 20 Td (after) Tj ET";
    draft.page(content, &dictionary! { "Resources" => resources });
    let page = draft.only();
    assert_eq!(page.text.as_str(), "before\nxy\nafter");
    // Its baseline is at 20 + 100 + 2 * 100 from the bottom, its letters are 50 wide and 10 apart.
    assert_eq!(place_of(&page, "y", (600., 800.)), [170., 395., 230., 505.]);
    assert_eq!(place_of(&page, "a", (600., 800.)), [50., 771.5, 55.6, 782.5]);
}

#[test]
fn a_form_without_resources_has_the_pages() {
    let mut draft = Draft::new();
    let form = draft.form("BT /F 10 Tf 50 700 Td (words) Tj ET", &Dictionary::new());
    let resources =
        dictionary! { "Font" => dictionary! { "F" => helvetica() }, "XObject" => dictionary! { "X" => form } };
    draft.page("/X Do", &dictionary! { "Resources" => resources });
    assert_eq!(draft.only().text.as_str(), "words");
}

#[test]
fn a_form_that_draws_itself_is_drawn_once() {
    let mut draft = Draft::new();
    let form = draft.form("BT /F 10 Tf 50 700 Td (once) Tj ET /X Do /X Do", &Dictionary::new());
    let resources =
        dictionary! { "Font" => dictionary! { "F" => helvetica() }, "XObject" => dictionary! { "X" => form } };
    draft.page("/X Do", &dictionary! { "Resources" => resources });
    assert_eq!(draft.only().text.as_str(), "once");
}

#[test]
fn a_pictures_data_is_no_text() {
    let mut draft = Draft::new();
    let data = "BT /F 10 Tf 50 700 Td (data) Tj ET";
    let picture = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image" }, data.into());
    let picture = draft.document.add_object(picture);
    let resources =
        dictionary! { "Font" => dictionary! { "F" => helvetica() }, "XObject" => dictionary! { "X" => picture } };
    draft.page(
        "/X Do BT /F 10 Tf 50 600 Td (words) Tj ET",
        &dictionary! { "Resources" => resources },
    );
    assert_eq!(draft.only().text.as_str(), "words");
}

#[test]
fn forms_are_drawn_in_forms_to_a_depth() {
    let mut draft = Draft::new();
    // A chain of twenty, each with a letter and the next one.
    let mut next = None;
    for letter in ('a'..='t').rev() {
        let content = format!("BT /F 10 Tf 50 700 Td ({letter}) Tj ET 1 0 0 1 0 -20 cm /X Do");
        let mut resources = dictionary! { "Font" => dictionary! { "F" => helvetica() } };
        if let Some(form) = next {
            resources.set("XObject", dictionary! { "X" => Object::Reference(form) });
        }
        next = Some(draft.form(&content, &dictionary! { "Resources" => resources }));
    }
    let first = next.expect("the first of the chain");
    let resources = dictionary! { "XObject" => dictionary! { "X" => first } };
    draft.page("/X Do", &dictionary! { "Resources" => resources });
    assert_eq!(draft.only().text.as_str().replace('\n', ""), "abcdefghijkl");
}

#[test]
fn operations_that_make_no_sense_are_passed_over() {
    // Text without a font, operands that are missing or of another kind, and a state that is restored but wasn't kept.
    let odd = "BT (lost) Tj ET Q Q 1 0 cm /F Tf (x) 2 Td Tj TJ /Nothing Do /Nothing gs BT /None 10 Tf (lost) Tj \
               /F 10 Tf 50 700 Td (kept) Tj 5 Tj [/Name (too)] TJ ET";
    assert_eq!(text_of(odd), "kepttoo");
    assert_eq!(text_of(""), "");
    assert_eq!(text_of("BT /F 10 Tf 50 700 Td (kept) Tj ET )) >> ]"), "kept");
}

#[test]
fn a_run_of_signs_with_one_width_has_that_width() {
    let mut draft = Draft::new();
    let widths = dictionary! {
        "DW" => 0,
        // The first sign's width in a list, and that of the next two once for both.
        "W" => vec![1.into(), Object::Array(array([400.])), 2.into(), 3.into(), 250.into()],
    };
    let font = draft.font(&["a", "b", "c", "d"], &widths);
    draft.page(
        "BT /F 100 Tf 0 700 Td <0001000200030001> Tj ET",
        &with_fonts(dictionary! { "F" => font }),
    );
    let page = draft.only();
    assert_eq!(page.text.as_str(), "abca");
    assert_eq!(place_of(&page, "b", (600., 800.)), [40., 15., 65., 125.]);
    assert_eq!(place_of(&page, "c", (600., 800.)), [65., 15., 90., 125.]);
}

/// A Type 3 font, whose signs are drawn as the page is, with a unit of its own: `a` is half its size wide.
fn drawn_font(widths: Vec<Object>) -> Dictionary {
    dictionary! {
        "Type" => "Font",
        "Subtype" => "Type3",
        "FontMatrix" => array([0.01, 0., 0., 0.01, 0., 0.]),
        "FirstChar" => 97,
        "LastChar" => 97,
        "Widths" => widths,
        "Encoding" => dictionary! { "Differences" => vec![97.into(), "a".into(), "b".into()] },
    }
}

#[test]
fn a_drawn_fonts_widths_are_in_its_own_unit() {
    let mut draft = Draft::new();
    let fonts = with_fonts(dictionary! { "F" => draft.document.add_object(drawn_font(array([50.]))) });
    draft.page("BT /F 100 Tf 50 700 Td (aa) Tj ET", &fonts);
    // The font says no width for `b`.
    draft.page("BT /F 100 Tf 50 700 Td (ab) Tj ET", &fonts);
    let pages = draft.pages();
    assert_eq!(place_of(&pages[0], "aa", (600., 800.)), [50., 15., 150., 125.]);
    assert_eq!(pages[1].text.as_str(), "ab");
}

#[test]
fn a_font_with_more_or_fewer_widths_than_it_says_is_read() {
    for widths in [vec![500.], vec![500.; 3]] {
        let mut draft = Draft::new();
        let mut font = helvetica();
        font.set("FirstChar", 97);
        font.set("LastChar", 98);
        font.set("Widths", array(widths));
        let font = draft.document.add_object(font);
        draft.page(
            "BT /F 100 Tf 50 700 Td (ab) Tj ET",
            &with_fonts(dictionary! { "F" => font }),
        );
        let page = draft.only();
        assert_eq!((page.text.as_str(), page.broken), ("ab", false));
    }
}

#[test]
fn a_character_that_a_font_leaves_out_of_its_list_is_read_by_its_code() {
    let mut draft = Draft::new();
    let map = draft.unicode_map(&["x"], 2);
    let font = draft.document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Test",
        "FirstChar" => 97,
        "LastChar" => 97,
        "Widths" => array([500.]),
        "ToUnicode" => map,
    });
    draft.page(
        "BT /F 100 Tf 50 700 Td <0161> Tj ET",
        &with_fonts(dictionary! { "F" => font }),
    );
    assert_eq!(draft.only().text.as_str(), "xa");
}

/// A font whose signs are told apart in a way that pdf-extract doesn't know, as many old Chinese ones are.
fn unreadable(draft: &mut Draft) -> ObjectId {
    let font = draft.font(&["x"], &Dictionary::new());
    let entries = draft.document.get_dictionary_mut(font).expect("the font");
    entries.set("Encoding", "GBK-EUC-H");
    font
}

#[test]
fn a_font_that_cant_be_read_costs_only_its_own_words() {
    let mut draft = Draft::new();
    let fonts = with_fonts(dictionary! { "F" => helvetica(), "G" => unreadable(&mut draft) });
    draft.page(
        "BT /F 10 Tf 50 700 Td (some words) Tj /G 10 Tf 0 -20 Td <0001> Tj ET",
        &fonts,
    );
    draft.page(
        "BT /F 10 Tf 50 700 Td (12) Tj /G 10 Tf 0 -20 Td <000100010001> Tj ET",
        &fonts,
    );
    draft.page("BT /F 10 Tf 50 700 Td (the last) Tj ET", &fonts);
    let pages = draft.pages();
    let texts: Vec<(&str, bool)> = pages.iter().map(|page| (page.text.as_str(), page.broken)).collect();
    // Of the second page's text it leaves too much out to stand for it.
    assert_eq!(texts, [("some words", false), ("12", true), ("the last", false)]);
}

#[test]
fn a_page_that_cant_be_read_costs_only_itself() {
    let mut draft = Draft::new();
    // A picture that is part of the content and doesn't say its colors, on which the parser panics.
    draft.page(
        "BT /F 10 Tf 50 700 Td (lost) Tj ET BI /W 1 /H 1 /BPC 8 ID x EI",
        &in_helvetica(),
    );
    draft.page("BT /F 10 Tf 50 700 Td (kept) Tj ET", &in_helvetica());
    let pages = draft.pages();
    let texts: Vec<(&str, bool)> = pages.iter().map(|page| (page.text.as_str(), page.broken)).collect();
    assert_eq!(texts, [("", true), ("kept", false)]);
}

#[test]
fn a_stream_that_unpacks_past_the_cap_doesnt_take_the_page_with_it() {
    let mut draft = Draft::new();
    let kept = draft.document.add_object(Stream::new(
        Dictionary::new(),
        "BT /F 10 Tf 50 700 Td (kept) Tj ET".into(),
    ));
    // A zlib stream far smaller than what it unpacks to.
    let mut bomb = Stream::new(Dictionary::new(), vec![0u8; 17 << 20]);
    bomb.compress().expect("zeros compress");
    assert!(
        bomb.content.len() < 17 << 20,
        "the stream is smaller than what it unpacks to"
    );
    let bomb = draft.document.add_object(bomb);
    draft.page("", &in_helvetica());
    let page = draft.pages[0].as_reference().expect("the page is a reference");
    draft
        .document
        .get_dictionary_mut(page)
        .expect("the page is there")
        .set("Contents", vec![kept.into(), bomb.into()]);
    assert_eq!(draft.only().text.as_str(), "kept");
}

#[test]
fn a_stream_with_a_damaged_checksum_still_shows_its_text() {
    let mut draft = Draft::new();
    let text = b"BT /F 10 Tf 50 700 Td (kept) Tj ET";
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, text).expect("the text compresses");
    let mut compressed = encoder.finish().expect("the text compresses");
    // The adler32 at the end damaged, as some PDFs are written: the data is whole, the check fails.
    let len = compressed.len();
    for byte in &mut compressed[len - 4..] {
        *byte ^= 0xFF;
    }
    let mut stream = Stream::new(Dictionary::new(), compressed);
    stream.dict.set("Filter", "FlateDecode");
    let content = draft.document.add_object(stream);
    draft.page("", &in_helvetica());
    let page = draft.pages[0].as_reference().expect("the page is a reference");
    draft
        .document
        .get_dictionary_mut(page)
        .expect("the page is there")
        .set("Contents", vec![content.into()]);
    assert_eq!(draft.only().text.as_str(), "kept");
}

#[test]
fn a_stream_behind_a_header_that_isnt_zlib_still_shows_its_text() {
    let mut draft = Draft::new();
    let text = b"BT /F 10 Tf 50 700 Td (kept) Tj ET";
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, text).expect("the text compresses");
    let deflated = encoder.finish().expect("the text compresses");
    // Two bytes that aren't a zlib header before the deflate data, which the library then reads from after them.
    let mut stream = Stream::new(Dictionary::new(), [&[0xFF, 0xFF][..], &deflated].concat());
    stream.dict.set("Filter", "FlateDecode");
    let content = draft.document.add_object(stream);
    draft.page("", &in_helvetica());
    let page = draft.pages[0].as_reference().expect("the page is a reference");
    draft
        .document
        .get_dictionary_mut(page)
        .expect("the page is there")
        .set("Contents", vec![content.into()]);
    assert_eq!(draft.only().text.as_str(), "kept");
}

/// `bytes` in ASCII85, as a PDF holds them.
fn ascii85(bytes: &[u8]) -> Vec<u8> {
    let mut written = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut group = [0u8; 4];
        group[..chunk.len()].copy_from_slice(chunk);
        let mut number = u32::from_be_bytes(group);
        let mut digits = [b'!'; 5];
        for digit in digits.iter_mut().rev() {
            *digit += u8::try_from(number % 85).expect("under 85");
            number /= 85;
        }
        written.extend_from_slice(&digits[..=chunk.len()]);
    }
    written.extend_from_slice(b"~>");
    written
}

/// A stream written in ASCII85 over zlib, as programs that keep a PDF to seven bits write it, is unpacked by the
/// library as it always was: the read that stops at the page's room is for zlib by itself.
#[test]
fn a_stream_behind_two_filters_still_shows_its_text() {
    let mut draft = Draft::new();
    let text = b"BT /F 10 Tf 50 700 Td (kept) Tj ET";
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut encoder, text).expect("the text compresses");
    let compressed = encoder.finish().expect("the text compresses");
    let mut stream = Stream::new(Dictionary::new(), ascii85(&compressed));
    stream.dict.set(
        "Filter",
        vec![Object::from("ASCII85Decode"), Object::from("FlateDecode")],
    );
    let content = draft.document.add_object(stream);
    draft.page("", &in_helvetica());
    let page = draft.pages[0].as_reference().expect("the page is a reference");
    draft
        .document
        .get_dictionary_mut(page)
        .expect("the page is there")
        .set("Contents", vec![content.into()]);
    assert_eq!(draft.only().text.as_str(), "kept");
}

#[test]
fn a_page_with_signs_of_unknown_text_is_broken() {
    let mut draft = Draft::new();
    let font = draft.font(&["a", "b"], &dictionary! { "DW" => 500 });
    let fonts = with_fonts(dictionary! { "F" => font });
    // The blank between two words has no text: there is room for it.
    draft.page("BT /F 10 Tf 50 700 Td <0001000200090002000100010002> Tj ET", &fonts);
    draft.page("BT /F 10 Tf 50 700 Td <0001000700080009> Tj ET", &fonts);
    let pages = draft.pages();
    let texts: Vec<(&str, bool)> = pages.iter().map(|page| (page.text.as_str(), page.broken)).collect();
    assert_eq!(texts, [("ab baab", false), ("a", true)]);
}

#[test]
fn arabic_is_read_as_it_is_typed() {
    let mut draft = Draft::new();
    // "ملف 12 الآن" as a browser prints it: from the left, in the forms that the letters have in a word.
    let signs = [
        "\u{FEE5}", "\u{FEF5}", "\u{FE8D}", " ", "1", "2", "\u{FED2}", "\u{FEE0}", "\u{FEE3}",
    ];
    let font = draft.font(&signs, &dictionary! { "DW" => 500 });
    let codes = "<0001000200030004000500060004000700080009>";
    draft.page(
        &format!("BT /F 10 Tf 50 700 Td {codes} Tj ET"),
        &with_fonts(dictionary! { "F" => font }),
    );
    let page = draft.only();
    assert_eq!(page.text.as_str(), "ملف 12 الآن");
    // The word read first is the one at the right.
    assert_eq!(place_of(&page, "ملف", (600., 800.)), [85., 91.5, 100., 102.5]);
}

#[test]
fn letters_drawn_as_one_sign_are_read_one_by_one() {
    let mut draft = Draft::new();
    let font = draft.font(&["o", "\u{FB03}", "ce"], &dictionary! { "DW" => 600 });
    draft.page(
        "BT /F 100 Tf 0 700 Td <000100020003> Tj ET",
        &with_fonts(dictionary! { "F" => font }),
    );
    let page = draft.only();
    assert_eq!(page.text.as_str(), "office");
    assert_eq!(place_of(&page, "fi", (600., 800.)), [80., 15., 120., 125.]);
}

#[test]
fn a_file_is_opened_or_says_why_not() {
    let dir = std::env::temp_dir().join(format!("glint-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("not.pdf");
    std::fs::write(&path, "only words").unwrap();
    let (not_a_pdf, missing) = (
        Pdf::open(&path, "").err(),
        Pdf::open(&dir.join("missing.pdf"), "").err(),
    );
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(matches!(not_a_pdf, Some(Error::Pdf(_))), "{not_a_pdf:?}");
    assert!(matches!(missing, Some(Error::Io(_))), "{missing:?}");
}

#[test]
fn a_documents_lines_say_which_page_they_are_on() {
    let dir = std::env::temp_dir().join(format!("glint-pdf-lines-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two.pdf");
    let mut draft = Draft::new();
    draft.page("BT /F 10 Tf 50 700 Td (one) Tj 0 -20 Td (two) Tj ET", &in_helvetica());
    draft.page("BT /F 10 Tf 50 700 Td (three) Tj ET", &in_helvetica());
    std::fs::write(&path, draft.written()).unwrap();
    let lines = super::super::read(&path);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        lines.unwrap(),
        [("p. 1", "one"), ("p. 1", "two"), ("p. 2", "three")].map(|(a, b)| (a.into(), b.into()))
    );
}
