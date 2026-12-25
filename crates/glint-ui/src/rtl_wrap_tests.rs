//! Right-to-left paragraphs that wrap, and Arabic lines that begin with a name in Latin letters, through GPUI's text
//! system with the real DirectWrite behind it.
//!
//! The headless test platform shapes with a stand-in that knows nothing of bidirectional text, so these tests start
//! the real platform once (no window is opened, as the text system is all they need), shape every paragraph inside
//! that one run, and keep plain numbers to check. Every `#[test]` reads from the same run.
//!
//! What they pin down (vendor/gpui-pre-0.3.12, `text_system/line_layout.rs`, `layout_rtl_rows`): the break points of
//! a right-to-left paragraph come in reading order, never inside a word; every row is laid out as a line of its own,
//! so it is as wide as its words and no wider than the wrap width; the row's first word is on its right; and the hit
//! testing (`index_for_position`, `closest_index_for_position`, `position_for_index`) agrees with what is drawn. A name
//! that has no room is cut where its last row is full, and its "…" is at the end of it (`truncate_rtl_text`).
//!
//! A paragraph of a Markdown file with code or a picture in it is broken into rows by `LineWrapper`, from pieces of its
//! text that are as wide as they are shaped (`wrap_pieces`; vendor/gpui-base-0.9.1, `text/inline_flow.rs`): such rows
//! are as full as those of a paragraph without.
//!
//! A drag over such text selects what is read from where it begins to where it ends (vendor/gpui-base-0.9.1,
//! `text/inline/drag.rs`).

use glint_model::cut::Cut as _;
use glint_model::num::nearest_f32;
use gpui_kit::base::text::DraggedText;
use gpui_kit::{
    Font, FontWeight, Hsla, IndentAdjustment, LineFragment, Pixels, Point, SharedString, TextAlign, TextRun,
    WindowTextSystem, WrappedLine, WrappedLineLayout, point, px,
};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

const LINE_HEIGHT: f32 = 20.;
const FONT_SIZE: f32 = 16.;

/// A long Arabic paragraph, ending in a full stop.
const ARABIC: &str = "هذا نص عربي طويل يحتوي على عدة كلمات لكي نختبر التفاف الأسطر عندما يكون العرض محدودا في معاينة المستندات وما شابه ذلك من العروض.";

/// An Arabic paragraph with English words and a file name inside it.
const MIXED: &str = "يمكنك فتح ملف Word أو ملف PDF مباشرة من Glint ثم قراءة الفقرة العربية الطويلة مع بعض الكلمات English words داخل النص لكي نختبر الاتجاه.";

/// An English paragraph with an Arabic phrase inside it.
const ENGLISH_WITH_ARABIC: &str = "Open the file report-final.docx and then read the فقرة عربية طويلة inside an English sentence that wraps over several lines.";

/// A plain English paragraph.
const ENGLISH: &str = "This is an English paragraph that is long enough to wrap onto several lines, and it has to wrap exactly the way it always did.";

/// A short Arabic sentence that fits in one row.
const SHORT: &str = "جملة قصيرة.";

/// What the status bar says of a search in Arabic. Who answered has no translation, so the line begins with a
/// right-to-left mark (`i18n::from_its_side`).
const SEARCHED: &str = "\u{200F}index · عُثر على 48 خلال \u{202A}2.7 ms\u{202C}";

/// The same line in an embedding in place of the mark.
const SEARCHED_EMBEDDED: &str = "\u{202B}index · عُثر على 48 خلال \u{202A}2.7 ms\u{202C}\u{202C}";

/// A notice that begins with a folder's name, which ends in a sign. A left-to-right mark holds it there (`i18n::put`).
const NAME_TAKEN: &str = "\u{200F}«Report (2)\u{200E}» موجود بالفعل.";

/// What the status bar says of a drive that is nearly full, its colon held in the same way.
const NEARLY_FULL: &str = "\u{200F}C:\u{200E} ممتلئ تقريبًا";

/// Facts with a mark behind each that a comma sets apart from the next (`i18n::join`). Three are in Latin letters, and
/// the last one is an Arabic part that begins with a number.
const FACTS: &str = "\u{200F}MJPEG\u{200F}، \u{202A}1800 × 1200\u{202C}\u{200F}، \u{202A}308 KB\u{202C}\u{200F}، \
                     \u{202B}\u{202A}24\u{202C} إطار/ث\u{202C}";

/// A folder's name with a shortcut in brackets behind it, set apart in the same way (`i18n::t`).
const SHORTCUT: &str = "رجوع إلى Downloads\u{200F} (Alt+Left)";

/// Latin words of a text itself with a sign at an edge, as the catalog has them.
const SIGNS: &str = "اكتب label:\u{200E} لتخطي \u{200E}.gitignore هنا";

/// An Arabic sentence that begins with an Arabic name, as `i18n::put` sets one apart.
const NAMED: &str = "\u{202B}تقرير الربع الأول\u{202C} موجود بالفعل في هذا المجلد.";

/// An English sentence that begins with one, and ends with a size.
const NAMED_IN_ENGLISH: &str = "\u{202B}تقرير\u{202C} has \u{202A}2 MB\u{202C}";

/// An Arabic sentence with another in quotation marks, which has its direction for itself as each value of a sentence.
const QUOTED: &str = "كتبت «\u{202B}اجعل الألوان أهدأ والخلفية أغمق قليلا مع لمسة من الذهب\u{202C}» قبل أن تغلق النافذة.";

/// An Arabic sentence with a long name in Latin letters that ends in a sign.
const LATIN_NAME: &str = "الملف \u{202A}The northern lights over the harbor, a field guide!\u{202C} موجود بالفعل.";

/// An English sentence with a long Arabic name that ends in a sign.
const ARABIC_NAME: &str = "The file \u{202B}الأضواء الشمالية فوق الميناء دليل ميداني كامل!\u{202C} is there already.";

/// A long name of a file in an isolate, as it is written in an English window (`kit::isolate`).
const NAME: &str = "\u{2067}عمرو دياب - أغنية الليلة من ألبوم 2019 الجديد كاملا بجودة عالية.mp3\u{2069}";

/// The same name in an embedding, as it is written in an Arabic window (`kit::rtl_line`).
const NAME_EMBEDDED: &str = "\u{202B}عمرو دياب - أغنية الليلة من ألبوم 2019 الجديد كاملا بجودة عالية.mp3\u{202C}";

/// A long name that begins with Latin letters, and has numbers between its Arabic words.
const NAME_AFTER_LATIN: &str = "The best of عمرو دياب 2019 أم كلثوم و فيروز 10 أغنيات كاملة بجودة عالية.mp3";

/// A narrow letter with two marks, which take no room of their own.
const MARKED: &str = "\u{0644}\u{0651}\u{0650}";

/// The end of an Arabic sentence with the name of a file in it.
const FILE_NAME: &str = "سطرا، وحفظته باسم report.docx في";

/// Words that end with marks, in Arabic and in Hebrew.
const MARKED_WORDS: &str = "كِتَابٌ جَدِيدٌ word שָׁלוֹם כָּל كَلِمَةٌ";

/// One glyph of a row: the text index it shows, and where it is on the (concatenated) line.
#[derive(Clone, Debug)]
struct Glyph {
    index: usize,
    x: f32,
}

/// One row of a shaped paragraph.
#[derive(Clone, Debug)]
struct Row {
    /// The row's glyphs in the order they are painted, which is left to right on screen.
    glyphs: Vec<Glyph>,
    /// Where the row starts and ends on the line.
    left: f32,
    right: f32,
    /// The text it shows: from the lowest index on it to the next row's.
    start: usize,
    end: usize,
}

/// Where a click lands: `index_for_position`'s or `closest_index_for_position`'s answer.
type Hit = Result<usize, usize>;

/// A click on the middle of a glyph: (row, glyph's index, `index_for_position`, `closest_index_for_position`).
type Click = (usize, usize, Hit, Hit);

/// A click 5 px past each end of a row: (row, left, right), each `closest_index_for_position`.
type EdgeClick = (usize, Hit, Hit);

/// What a test wants to know about a shaped paragraph; plain numbers.
#[derive(Debug)]
struct Shaped {
    text: &'static str,
    wrap_width: f32,
    rows: Vec<Row>,
    /// `WrappedLine::width()` and `size(line_height)`.
    width: f32,
    height: f32,
    /// Every glyph of the paragraph shaped as one unwrapped line (`wrap_width` of `None`).
    unwrapped: Vec<Glyph>,
    /// `position_for_index` for every character boundary and the end.
    positions: Vec<(usize, Option<(f32, f32)>)>,
    /// A click on the middle of each glyph of each row.
    clicks: Vec<Click>,
    /// A click 5 px past each end of each row.
    edge_clicks: Vec<EdgeClick>,
}

impl Shaped {
    fn row_text(&self, row: &Row) -> &'static str {
        self.text.cut(row.start..row.end)
    }

    /// The glyphs of a row that show something: the spaces that hang at the end of a row have no width.
    fn content<'a>(&self, row: &'a Row) -> Vec<&'a Glyph> {
        row.glyphs
            .iter()
            .filter(|glyph| !self.text.cut(glyph.index..).starts_with(' '))
            .collect()
    }
}

fn run(font_weight: FontWeight, len: usize) -> TextRun {
    TextRun {
        len,
        font: Font {
            family: "Segoe UI".into(),
            weight: font_weight,
            ..Default::default()
        },
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// The text runs of a paragraph: one, or with the middle third in bold.
fn text_runs(text: &str, bold_middle: bool) -> Vec<TextRun> {
    if !bold_middle {
        return vec![run(FontWeight::NORMAL, text.len())];
    }
    let mut start = text.len() / 3;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let mut end = 2 * text.len() / 3;
    while !text.is_char_boundary(end) {
        end += 1;
    }
    vec![
        run(FontWeight::NORMAL, start),
        run(FontWeight::BOLD, end - start),
        run(FontWeight::NORMAL, text.len() - end),
    ]
}

/// The rows of a wrapped line: the glyphs between wrap boundaries, with where each row sits and what it shows.
fn shaped_rows(line: &WrappedLine, text_len: usize) -> Vec<Row> {
    let layout = &line.unwrapped_layout;
    let mut rows: Vec<Row> = Vec::new();
    let mut boundaries = line.wrap_boundaries.iter().peekable();
    let mut glyphs: Vec<Glyph> = Vec::new();
    for (run_ix, run) in layout.runs.iter().enumerate() {
        for (glyph_ix, glyph) in run.glyphs.iter().enumerate() {
            if boundaries
                .peek()
                .is_some_and(|b| b.run_ix == run_ix && b.glyph_ix == glyph_ix)
            {
                boundaries.next();
                rows.push(Row {
                    glyphs: std::mem::take(&mut glyphs),
                    left: 0.,
                    right: 0.,
                    start: 0,
                    end: 0,
                });
            }
            glyphs.push(Glyph {
                index: glyph.index,
                x: f32::from(glyph.position.x),
            });
        }
    }
    rows.push(Row {
        glyphs,
        left: 0.,
        right: 0.,
        start: 0,
        end: 0,
    });
    let total = f32::from(layout.width);
    let lefts: Vec<f32> = rows
        .iter()
        .enumerate()
        .map(|(ix, row)| if ix == 0 { 0. } else { row.glyphs[0].x })
        .collect();
    let starts: Vec<usize> = rows
        .iter()
        .enumerate()
        .map(|(ix, row)| {
            if ix == 0 {
                0
            } else {
                row.glyphs.iter().map(|glyph| glyph.index).min().unwrap()
            }
        })
        .collect();
    for (ix, row) in rows.iter_mut().enumerate() {
        row.left = lefts[ix];
        row.right = lefts.get(ix + 1).copied().unwrap_or(total);
        row.start = starts[ix];
        row.end = starts.get(ix + 1).copied().unwrap_or(text_len);
    }
    rows
}

/// Every glyph of the paragraph shaped as one unwrapped line.
fn unwrapped_glyphs(system: &WindowTextSystem, text: &'static str, runs: &[TextRun]) -> Vec<Glyph> {
    let lines = system
        .shape_text(SharedString::from(text), px(FONT_SIZE), runs, None, None)
        .expect("the paragraph shapes unwrapped");
    lines[0]
        .unwrapped_layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .map(|glyph| Glyph {
            index: glyph.index,
            x: f32::from(glyph.position.x),
        })
        .collect()
}

/// `position_for_index` for every character boundary of `text` and its end.
fn index_positions(line: &WrappedLine, text: &str) -> Vec<(usize, Option<(f32, f32)>)> {
    let line_height = px(LINE_HEIGHT);
    let mut positions = Vec::new();
    for (ix, _) in text.char_indices() {
        positions.push((
            ix,
            line.position_for_index(ix, line_height)
                .map(|p| (f32::from(p.x), f32::from(p.y))),
        ));
    }
    positions.push((
        text.len(),
        line.position_for_index(text.len(), line_height)
            .map(|p| (f32::from(p.x), f32::from(p.y))),
    ));
    positions
}

/// A click on the middle of each glyph of each row, and one 5 px past each end of each row.
fn row_clicks(line: &WrappedLine, rows: &[Row]) -> (Vec<Click>, Vec<EdgeClick>) {
    let line_height = px(LINE_HEIGHT);
    let mut clicks = Vec::new();
    let mut edge_clicks = Vec::new();
    for (row_ix, row) in rows.iter().enumerate() {
        let y = px(nearest_f32(row_ix) * LINE_HEIGHT + LINE_HEIGHT / 2.);
        // Spaces inside the row are glyphs to click on; the ones that hang at its end have no width
        // and are skipped below.
        let mut sorted: Vec<&Glyph> = row.glyphs.iter().collect();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
        for (ix, glyph) in sorted.iter().enumerate() {
            let next = sorted.get(ix + 1).map_or(row.right, |next| next.x);
            if next - glyph.x < 1. {
                continue;
            }
            let x = px(f32::midpoint(glyph.x, next) - row.left);
            clicks.push((
                row_ix,
                glyph.index,
                line.index_for_position(point(x, y), line_height),
                line.closest_index_for_position(point(x, y), line_height),
            ));
        }
        let width = row.right - row.left;
        edge_clicks.push((
            row_ix,
            line.closest_index_for_position(point(px(-5.), y), line_height),
            line.closest_index_for_position(point(px(width + 5.), y), line_height),
        ));
    }
    (clicks, edge_clicks)
}

/// Shapes `text` wrapped at `wrap_width` (in one run, or with the middle of it in bold) and keeps what
/// the tests need.
fn shape(
    system: &WindowTextSystem,
    text: &'static str,
    wrap_width: f32,
    line_clamp: Option<usize>,
    bold_middle: bool,
) -> Shaped {
    let runs = text_runs(text, bold_middle);
    let lines = system
        .shape_text(
            SharedString::from(text),
            px(FONT_SIZE),
            &runs,
            Some(px(wrap_width)),
            line_clamp,
        )
        .expect("the paragraph shapes");
    assert_eq!(lines.len(), 1, "one paragraph is one line of text");
    let line = &lines[0];
    let rows = shaped_rows(line, text.len());
    let (clicks, edge_clicks) = row_clicks(line, &rows);

    Shaped {
        text,
        wrap_width,
        rows,
        width: f32::from(line.width()),
        height: f32::from(line.size(px(LINE_HEIGHT)).height),
        unwrapped: unwrapped_glyphs(system, text, &runs),
        positions: index_positions(line, text),
        clicks,
        edge_clicks,
    }
}

/// `text`, which has Arabic letters, cut to `rows` rows of `width`.
fn cut(system: &WindowTextSystem, text: &str, rows: usize, width: f32, bold_middle: bool) -> String {
    let runs = text_runs(text, bold_middle);
    let (cut, runs) = system
        .truncate_rtl_text(&SharedString::new(text), px(FONT_SIZE), &runs, px(width), rows, "…")
        .expect("it has Arabic letters");
    assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), cut.len());
    cut.to_string()
}

/// The three names, cut to one row and to two of a few widths.
fn cut_names(system: &WindowTextSystem) -> Vec<Shaped> {
    let mut cut_names = Vec::new();
    for name in [NAME, NAME_EMBEDDED, NAME_AFTER_LATIN] {
        for (rows, width) in [(1, 110.), (1, 150.), (1, 200.), (2, 110.), (2, 150.), (2, 200.)] {
            cut(system, name, rows, width, true);
            let name = cut(system, name, rows, width, false).leak();
            cut_names.push(shape(system, name, width, Some(rows), false));
        }
    }
    cut_names
}

/// A paragraph in the rows that `LineWrapper` breaks it into.
#[derive(Debug)]
struct Wrapped {
    wrap_width: f32,
    /// The rows, each with its width and that of the word after it.
    rows: Vec<(&'static str, f32, f32)>,
}

/// Breaks `text` into rows by its shaped pieces, or by the widths of its letters.
fn wrap(system: &WindowTextSystem, text: &'static str, wrap_width: f32, shaped: bool) -> Wrapped {
    let runs = text_runs(text, true);
    let line = system.shape_line(SharedString::from(text), px(FONT_SIZE), &runs, None);
    let pieces = line.wrap_pieces(text);
    let fragments: Vec<LineFragment> = if shaped {
        pieces
            .iter()
            .map(|piece| {
                let (text, width) = (text.cut(piece.range.clone()), piece.width);
                if piece.space {
                    LineFragment::text(text)
                } else {
                    LineFragment::Shaped { text, width }
                }
            })
            .collect()
    } else {
        vec![LineFragment::text(text)]
    };
    let mut wrapper = system.line_wrapper(run(FontWeight::NORMAL, 0).font, px(FONT_SIZE));
    let mut ends: Vec<usize> = wrapper
        .wrap_line(&fragments, px(wrap_width), IndentAdjustment::NoIndent)
        .map(|boundary| boundary.ix)
        .collect();
    ends.push(text.len());

    let width = |range: Range<usize>| -> f32 {
        pieces
            .iter()
            .filter(|piece| range.contains(&piece.range.start))
            .map(|piece| f32::from(piece.width))
            .sum()
    };
    let mut start = 0;
    let rows = ends
        .into_iter()
        .map(|end| {
            let next_word = text.cut(end..).find(' ').map_or(text.len(), |space| end + space + 1);
            let row = (text.cut(start..end), width(start..end), width(end..next_word));
            start = end;
            row
        })
        .collect();
    Wrapped { wrap_width, rows }
}

/// A part of a paragraph on one row, set in the direction of the paragraph.
#[derive(Debug)]
struct Part {
    text: &'static str,
    /// Where each character is, as its left and right edge.
    letters: Vec<(char, f32, f32)>,
    /// The characters that the middle of each of them is said to be.
    clicked: Vec<char>,
    width: f32,
}

impl Part {
    /// Where the first `letter` of the text is.
    fn left_of(&self, letter: char) -> f32 {
        self.letters.iter().find(|(c, ..)| *c == letter).unwrap().1
    }
}

/// Lays `text` out as part of a paragraph that reads from the right, or from the left.
fn part(system: &WindowTextSystem, text: &'static str, reads_from_right: bool) -> Part {
    let runs = text_runs(text, false);
    let lines = system
        .shape_text_reading(
            SharedString::from(text),
            px(FONT_SIZE),
            &runs,
            None,
            None,
            Some(reads_from_right),
        )
        .expect("the part shapes");
    let line = &lines[0];
    let letters: Vec<(char, f32, f32)> = text
        .char_indices()
        .map(|(ix, c)| {
            let places = line.unwrapped_layout.x_ranges_for_index_range(ix..ix + c.len_utf8());
            let place = places.first().expect("each character has a place");
            (c, f32::from(place.start), f32::from(place.end))
        })
        .collect();
    let clicked = letters
        .iter()
        .map(|(_, left, right)| {
            let middle = point(px(f32::midpoint(*left, *right)), px(1.));
            let index = line
                .index_for_position(middle, px(LINE_HEIGHT))
                .expect("it is on the text");
            text.cut(index..).chars().next().unwrap()
        })
        .collect();
    Part {
        text,
        letters,
        clicked,
        width: f32::from(line.width()),
    }
}

/// A paragraph to drag over.
struct Page {
    text: &'static str,
    line: Arc<WrappedLineLayout>,
    rows: Vec<Row>,
    width: f32,
    align: TextAlign,
    from_right: bool,
}

/// A letter with a glyph of its own.
#[derive(Debug)]
struct Letter {
    text: Range<usize>,
    row: usize,
    left: f32,
    right: f32,
    from_right: bool,
}

impl Letter {
    /// A point on the half of the letter that is read first, or on the other one.
    fn on_half(&self, first: bool) -> Point<Pixels> {
        let part = if first == self.from_right { 0.75 } else { 0.25 };
        let y = (nearest_f32(self.row) + 0.5) * LINE_HEIGHT;
        point(px(self.left + (self.right - self.left) * part), px(y))
    }
}

impl Page {
    fn new(system: &WindowTextSystem, text: &'static str, wrap_width: f32, align: TextAlign) -> Self {
        let runs = text_runs(text, false);
        let wrap = Some(px(wrap_width));
        let lines = system
            .shape_text(SharedString::from(text), px(FONT_SIZE), &runs, wrap, None)
            .expect("the paragraph shapes");
        Self {
            text,
            rows: shaped_rows(&lines[0], text.len()),
            line: Arc::clone(&lines[0]),
            width: wrap_width,
            align,
            from_right: text.starts_with(is_arabic),
        }
    }

    /// Where `text`, which is on `row`, is drawn.
    fn places(&self, row: usize, text: Range<usize>) -> Vec<(f32, f32)> {
        let left = f32::from(self.line.row_left(row, self.align, px(self.width))) - self.rows[row].left;
        let places = self.line.unwrapped_layout.x_ranges_for_index_range(text);
        places
            .iter()
            .map(|place| (f32::from(place.start) + left, f32::from(place.end) + left))
            .collect()
    }

    fn letters(&self) -> Vec<Letter> {
        let glyphs: Vec<usize> = self
            .rows
            .iter()
            .flat_map(|row| &row.glyphs)
            .map(|glyph| glyph.index)
            .collect();
        let has_glyph = |ix: usize| ix == self.text.len() || glyphs.contains(&ix);
        self.text
            .char_indices()
            .filter(|(_, c)| c.is_alphanumeric())
            .map(|(ix, c)| (ix..ix + c.len_utf8(), c))
            .filter(|(text, _)| has_glyph(text.start) && has_glyph(text.end))
            .map(|(text, c)| {
                let row = self.rows.iter().rposition(|row| row.start <= text.start).unwrap();
                let (left, right) = self.places(row, text.clone())[0];
                Letter {
                    text,
                    row,
                    left,
                    right,
                    from_right: is_arabic(c),
                }
            })
            .collect()
    }

    /// What a drag selects.
    fn drag(&self, from: Point<Pixels>, to: Point<Pixels>) -> &'static str {
        self.dragged().range(from, to).map_or("", |range| self.text.cut(range))
    }

    fn dragged(&self) -> DraggedText<'_> {
        DraggedText {
            text: self.text,
            lines: std::slice::from_ref(&self.line),
            row_height: px(LINE_HEIGHT),
            align: self.align,
            width: px(self.width),
            reads_from_right: None,
        }
    }
}

fn is_arabic(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}')
}

struct Paragraphs {
    arabic: Shaped,
    arabic_bold: Shaped,
    arabic_clamped: Shaped,
    arabic_wide: Shaped,
    mixed: Shaped,
    english_with_arabic: Shaped,
    english: Shaped,
    short: Shaped,
    searched: Shaped,
    searched_embedded: Shaped,
    name_taken: Shaped,
    nearly_full: Shaped,
    facts: Shaped,
    shortcut: Shaped,
    signs: Shaped,
    named: Shaped,
    named_in_english: Shaped,
    quoted: Shaped,
    latin_name: Shaped,
    arabic_name: Shaped,
    name: Shaped,
    name_after_latin: Shaped,
    cut_names: Vec<Shaped>,
    cut_arabic: String,
    cut_long: String,
    cut_marked: String,
    /// The Arabic paragraphs broken by their shaped pieces at a few widths, and the first by its letters.
    wrapped: Vec<Wrapped>,
    wrapped_by_letters: Wrapped,
    /// Parts of an Arabic paragraph with code in it, and one of an English paragraph.
    latin_first: Part,
    latin_only: Part,
    comma: Part,
    arabic_first: Part,
    /// An Arabic sentence with the name of a file in it, on one row.
    file_name: Page,
    /// Words with marks on their letters, the last one too.
    marked_words: Page,
    /// Paragraphs of several rows, each at the left, in the middle and at the right.
    pages: Vec<Page>,
}

/// Starts the real platform once, shapes every paragraph, and shuts it down again.
fn paragraphs() -> &'static Paragraphs {
    static PARAGRAPHS: OnceLock<Paragraphs> = OnceLock::new();
    PARAGRAPHS.get_or_init(|| {
        let result = Arc::new(std::sync::Mutex::new(None));
        let slot = result.clone();
        gpui_kit::application().run(move |cx| {
            let system = WindowTextSystem::new(cx.text_system().clone());
            *slot.lock().unwrap() = Some(Paragraphs {
                arabic: shape(&system, ARABIC, 200., None, false),
                arabic_bold: shape(&system, ARABIC, 200., None, true),
                // The layout cache's key has no line clamp, so a clamped layout needs a width of its own.
                arabic_clamped: shape(&system, ARABIC, 201., Some(2), false),
                arabic_wide: shape(&system, ARABIC, 2000., None, false),
                mixed: shape(&system, MIXED, 220., None, false),
                english_with_arabic: shape(&system, ENGLISH_WITH_ARABIC, 220., None, false),
                english: shape(&system, ENGLISH, 200., None, false),
                short: shape(&system, SHORT, 200., None, false),
                searched: shape(&system, SEARCHED, 2000., None, false),
                searched_embedded: shape(&system, SEARCHED_EMBEDDED, 2000., None, false),
                name_taken: shape(&system, NAME_TAKEN, 2000., None, false),
                nearly_full: shape(&system, NEARLY_FULL, 2000., None, false),
                facts: shape(&system, FACTS, 2000., None, false),
                shortcut: shape(&system, SHORTCUT, 2000., None, false),
                signs: shape(&system, SIGNS, 2000., None, false),
                named: shape(&system, NAMED, 180., None, false),
                named_in_english: shape(&system, NAMED_IN_ENGLISH, 2000., None, false),
                quoted: shape(&system, QUOTED, 300., None, false),
                latin_name: shape(&system, LATIN_NAME, 300., None, false),
                arabic_name: shape(&system, ARABIC_NAME, 300., None, false),
                name: shape(&system, NAME, 150., None, false),
                name_after_latin: shape(&system, NAME_AFTER_LATIN, 150., None, false),
                cut_names: cut_names(&system),
                cut_arabic: cut(&system, ARABIC, 2, 200., false),
                cut_long: cut(&system, &ARABIC.repeat(20), 2, 200., false),
                cut_marked: cut(&system, &MARKED.repeat(60), 1, 340., false),
                wrapped: [ARABIC, MIXED, ENGLISH_WITH_ARABIC]
                    .into_iter()
                    .flat_map(|text| [200., 220., 300., 420.].map(|width| wrap(&system, text, width, true)))
                    .collect(),
                wrapped_by_letters: wrap(&system, ARABIC, 200., false),
                latin_first: part(&system, "Visual ثم كتبت ", true),
                latin_only: part(&system, "Visual ", true),
                comma: part(&system, "، ", true),
                arabic_first: part(&system, "طويلة in the ", false),
                file_name: Page::new(&system, FILE_NAME, 2000., TextAlign::Left),
                marked_words: Page::new(&system, MARKED_WORDS, 2000., TextAlign::Left),
                pages: [ARABIC, MIXED, ENGLISH_WITH_ARABIC, ENGLISH]
                    .into_iter()
                    .flat_map(|text| {
                        [TextAlign::Left, TextAlign::Center, TextAlign::Right]
                            .map(|align| Page::new(&system, text, 220., align))
                    })
                    .collect(),
            });
            cx.quit();
        });
        let paragraphs = result.lock().unwrap().take();
        paragraphs.expect("the platform ran and shaped the paragraphs")
    })
}

/// Where the first character of `word` is drawn, among `glyphs` of the paragraph.
fn x_of(shaped: &Shaped, glyphs: &[Glyph], word: &str) -> f32 {
    let index = shaped.text.find(word).unwrap();
    glyphs.iter().find(|glyph| glyph.index == index).unwrap().x
}

/// A row never starts inside a word: the text before it ends in a space (or a hyphen).
fn assert_breaks_between_words(shaped: &Shaped) {
    for row in &shaped.rows[1..] {
        let before = shaped.text.cut(..row.start).chars().next_back().unwrap();
        assert!(
            before == ' ' || before == '-',
            "row {:?} starts inside a word (after {before:?}) in {:?}",
            shaped.row_text(row),
            shaped.text
        );
    }
}

/// The rows together are the paragraph, in order, nothing lost or twice.
fn assert_rows_cover_text(shaped: &Shaped) {
    assert_eq!(shaped.rows[0].start, 0);
    assert_eq!(shaped.rows.last().unwrap().end, shaped.text.len());
    for pair in shaped.rows.windows(2) {
        assert_eq!(pair[0].end, pair[1].start);
        assert!(pair[0].start < pair[0].end);
    }
    let joined: String = shaped.rows.iter().map(|row| shaped.row_text(row)).collect();
    assert_eq!(joined, shaped.text);
    // Every glyph belongs to the row that shows its text.
    for row in &shaped.rows {
        for glyph in &row.glyphs {
            assert!(
                (row.start..row.end).contains(&glyph.index),
                "glyph {} is not in row {}..{}",
                glyph.index,
                row.start,
                row.end
            );
        }
    }
}

/// Every row is as wide as its words and no wider than the wrap width.
fn assert_rows_fit(shaped: &Shaped) {
    for row in &shaped.rows {
        let width = row.right - row.left;
        assert!(
            width <= shaped.wrap_width + 0.1,
            "row {:?} is {width} px wide, the wrap width is {}",
            shaped.row_text(row),
            shaped.wrap_width
        );
        assert!(width > 1., "row {:?} has no width", shaped.row_text(row));
    }
}

/// Rows are laid out left to right: the first glyph painted is at the row's start, and glyphs go up.
fn assert_rows_are_left_to_right(shaped: &Shaped) {
    for row in &shaped.rows {
        assert!((row.glyphs[0].x - row.left).abs() < 0.5, "{row:?}");
        for pair in row.glyphs.windows(2) {
            assert!(pair[0].x <= pair[1].x + 0.01, "{pair:?} in {row:?}");
        }
        for glyph in &row.glyphs {
            assert!(
                glyph.x >= row.left - 0.5 && glyph.x <= row.right + 0.5,
                "{glyph:?} is outside the row {}..{}",
                row.left,
                row.right
            );
        }
    }
}

#[test]
fn a_long_arabic_paragraph_wraps_into_rows_between_words() {
    let shaped = &paragraphs().arabic;
    assert!(
        shaped.rows.len() >= 4,
        "{} rows for {} px of text",
        shaped.rows.len(),
        shaped.unwrapped.last().map_or(0., |glyph| glyph.x)
    );
    assert_eq!(shaped.height, nearest_f32(shaped.rows.len()) * LINE_HEIGHT);
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);
    // A wrapped paragraph is as wide as the room it was given.
    assert_eq!(shaped.width, shaped.wrap_width);
}

#[test]
fn the_first_row_holds_the_first_words_and_they_are_on_its_right() {
    let shaped = &paragraphs().arabic;
    let first = &shaped.rows[0];
    assert!(
        shaped.row_text(first).starts_with("هذا نص عربي"),
        "the first row is {:?}",
        shaped.row_text(first)
    );
    // In a right-to-left row the first character is at the right: it is the right-most glyph with a
    // width, and the row's last words are on the left.
    let content = shaped.content(first);
    let rightmost = content.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(rightmost.index, 0, "the first letter is not at the right end");
    let leftmost = content.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    let last_word_start = shaped.row_text(first).trim_end().rfind(' ').map(|ix| ix + 1).unwrap();
    assert!(
        leftmost.index >= last_word_start,
        "the left end of the row is {} but its last word starts at {last_word_start}",
        leftmost.index
    );
    // The same goes for every row: its first character is at its right end.
    for row in &shaped.rows {
        let content = shaped.content(row);
        let rightmost = content.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        assert_eq!(rightmost.index, row.start, "{:?}", shaped.row_text(row));
    }
}

#[test]
fn the_full_stop_ends_the_last_row_on_its_left() {
    let shaped = &paragraphs().arabic;
    let last = shaped.rows.last().unwrap();
    let full_stop = shaped.text.len() - 1;
    let content = shaped.content(last);
    let leftmost = content.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(leftmost.index, full_stop, "the full stop is not at the left end");
}

#[test]
fn a_short_arabic_sentence_stays_one_row_and_reads_from_the_right() {
    let shaped = &paragraphs().short;
    assert_eq!(shaped.rows.len(), 1);
    let content = shaped.content(&shaped.rows[0]);
    let rightmost = content.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(rightmost.index, 0);
    let leftmost = content.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(leftmost.index, shaped.text.len() - 1, "the full stop goes left");
    // Wrapping didn't change a thing about its width.
    assert!(shaped.width <= shaped.wrap_width);
    assert!((shaped.rows[0].right - shaped.width).abs() < 0.5);
}

/// Checks that each of `words` is drawn left of the one before it, whether the line may wrap or not.
fn assert_from_the_right(shaped: &Shaped, words: &[&str]) {
    for glyphs in [&shaped.unwrapped, &shaped.rows[0].glyphs] {
        let xs: Vec<f32> = words.iter().map(|word| x_of(shaped, glyphs, word)).collect();
        assert!(xs.windows(2).all(|pair| pair[0] > pair[1]), "{words:?} are at {xs:?}");
    }
}

/// Checks that each of `parts` is drawn right of the one before it, whether the line may wrap or not.
fn assert_from_the_left(shaped: &Shaped, parts: &[&str]) {
    for glyphs in [&shaped.unwrapped, &shaped.rows[0].glyphs] {
        let xs: Vec<f32> = parts.iter().map(|part| x_of(shaped, glyphs, part)).collect();
        assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "{parts:?} are at {xs:?}");
    }
}

#[test]
fn an_arabic_line_that_begins_with_a_latin_word_reads_from_the_right() {
    let searched = &paragraphs().searched;
    assert_from_the_right(searched, &["index", "عُثر", "على", "48", "خلال", "2.7"]);
    let name_taken = &paragraphs().name_taken;
    assert_from_the_right(name_taken, &["«", "Report", "» ", "موجود", "بالفعل"]);
    let leftmost = name_taken.unwrapped.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(
        leftmost.index,
        name_taken.text.len() - 1,
        "the full stop ends the line on its left"
    );
    let nearly_full = &paragraphs().nearly_full;
    assert_from_the_right(nearly_full, &["C:", "ممتلئ", "تقريبًا"]);
    // The mark that does it is never seen: the line is as wide as in an embedding.
    assert!((searched.width - paragraphs().searched_embedded.width).abs() < 0.5);
}

#[test]
fn latin_parts_that_only_signs_set_apart_stand_in_turn_in_an_arabic_line() {
    let all = paragraphs();
    assert_from_the_right(&all.facts, &["MJPEG", "،", "1800", "308", "24", "إطار"]);
    assert_from_the_left(&all.facts, &["1800", "×", "1200"]);
    assert_from_the_right(&all.shortcut, &["رجوع", "إلى", "Downloads", "(", "Alt", ")"]);
}

#[test]
fn a_latin_part_of_an_arabic_line_keeps_its_own_order() {
    let all = paragraphs();
    assert_from_the_left(&all.searched, &["2.7", "ms"]);
    assert_from_the_left(&all.name_taken, &["Report", "(", "2", ")"]);
    assert_from_the_left(&all.nearly_full, &["C", ":"]);
    // A sign stays at the edge of its word that a left-to-right mark holds it at.
    assert_from_the_left(&all.signs, &["label", ":"]);
    assert_from_the_left(&all.signs, &[".", "gitignore"]);
    assert_from_the_right(&all.signs, &["اكتب", "label", "لتخطي", "gitignore", "هنا"]);
}

#[test]
fn a_name_that_a_sentence_begins_with_says_nothing_of_its_side() {
    let named = &paragraphs().named;
    assert_from_the_right(named, &["تقرير", "الربع"]);
    let leftmost = |glyphs: &[Glyph]| glyphs.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap().index;
    let stop = named.text.len() - 1;
    assert_eq!(
        leftmost(&named.unwrapped),
        stop,
        "the full stop ends the line on its left"
    );
    assert!(named.rows.len() >= 2);
    assert_eq!(leftmost(&named.rows.last().unwrap().glyphs), stop);
    assert_from_the_left(&paragraphs().named_in_english, &["تقرير", "has", "2", "MB"]);
}

/// Checks that a part of `shaped`, which begins and ends with a direction of its own, wraps, and that of the row that it
/// ends in each of `words` is drawn beside the one before it: at its left if `is_from_the_right`.
fn assert_part_ends_in_turn(shaped: &Shaped, words: &[&str], is_from_the_right: bool) {
    let ends = shaped.text.find('\u{202C}').unwrap();
    let row = shaped
        .rows
        .iter()
        .find(|row| (row.start..row.end).contains(&ends))
        .unwrap();
    let begins = shaped.text.find(['\u{202A}', '\u{202B}']).unwrap();
    assert!(begins < row.start, "all of the part is in one row");
    let xs: Vec<f32> = words.iter().map(|word| x_of(shaped, &row.glyphs, word)).collect();
    let is_in_turn = xs.windows(2).all(|pair| (pair[0] > pair[1]) == is_from_the_right);
    assert!(is_in_turn, "{words:?} are at {xs:?} in {:?}", shaped.row_text(row));
}

#[test]
fn a_part_that_wraps_keeps_its_direction_and_that_of_what_comes_after_it() {
    let all = paragraphs();
    for shaped in [&all.quoted, &all.latin_name, &all.arabic_name] {
        assert_breaks_between_words(shaped);
        assert_rows_cover_text(shaped);
        assert_rows_fit(shaped);
        assert_rows_are_left_to_right(shaped);
    }
    assert_part_ends_in_turn(&all.quoted, &["الذهب", "»", "قبل"], true);
    assert_part_ends_in_turn(&all.latin_name, &["guide", "موجود", "بالفعل"], true);
    assert_part_ends_in_turn(&all.latin_name, &["guide", "!"], false);
    assert_part_ends_in_turn(&all.arabic_name, &["كامل", "!"], true);
    assert_part_ends_in_turn(&all.arabic_name, &["كامل", "is there"], false);
}

/// The space that a row was broken at is behind its last word: in the middle of a row that ends with a part read the other
/// way. It takes no room there, or the first word would reach over the end of the row.
#[test]
fn a_row_that_ends_with_a_part_read_the_other_way_closes_up() {
    let shaped = &paragraphs().latin_name;
    let row = &shaped.rows[0];
    assert!(shaped.row_text(row).ends_with(' '));
    let alef = row.right - x_of(shaped, &row.glyphs, "الملف");
    assert!((3. ..6.).contains(&alef), "its first letter has {alef} px");
}

#[test]
fn a_name_in_an_isolate_is_read_from_the_right_in_each_of_its_rows() {
    let shaped = &paragraphs().name;
    assert_from_the_right(shaped, &["عمرو", "دياب", "-", "أغنية"]);
    assert!(shaped.rows.len() >= 3);
    assert_breaks_between_words(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);
    // Its ending is at the left of the last row.
    let last = shaped.rows.last().unwrap();
    assert_eq!(last.glyphs[0].index, shaped.text.find("mp3").unwrap());
}

#[test]
fn a_row_with_a_number_between_arabic_words_begins_at_its_left_edge() {
    let shaped = &paragraphs().name_after_latin;
    assert!(shaped.rows.len() >= 3);
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);
}

#[test]
fn rows_broken_by_shaped_pieces_are_full_and_end_between_words() {
    for wrapped in &paragraphs().wrapped {
        let (last, rows) = wrapped.rows.split_last().unwrap();
        assert!(!rows.is_empty(), "{wrapped:?}");
        assert!(last.1 <= wrapped.wrap_width + 0.5, "{wrapped:?}");
        for (row, width, next_word) in rows {
            assert!(row.ends_with([' ', '-']), "{row:?} ends inside a word in {wrapped:?}");
            assert!(*width <= wrapped.wrap_width + 0.5, "{row:?} has no room in {wrapped:?}");
            assert!(
                width + next_word > wrapped.wrap_width - 0.5,
                "the word after {row:?} has room in {wrapped:?}"
            );
        }
    }
    // The widths of single letters say that a row is full long before it is.
    let by_letters = &paragraphs().wrapped_by_letters;
    assert!(
        by_letters
            .rows
            .iter()
            .any(|(_, width, next_word)| *next_word > 0. && width + next_word < by_letters.wrap_width - 5.),
        "{by_letters:?}"
    );
}

/// A row of a paragraph with code in it is laid out in parts, and each has the paragraph's direction.
#[test]
fn a_part_of_a_paragraph_is_read_the_way_the_paragraph_is() {
    let shaped = paragraphs();
    let Part { letters, width, .. } = &shaped.latin_first;
    assert!(
        shaped.latin_first.left_of('V') > shaped.latin_first.left_of('ث'),
        "{letters:?}"
    );
    assert!(
        (letters[5].2 - width).abs() < 0.5,
        "the Latin word is at the right end: {letters:?}"
    );
    // The space is behind the last word, which is at its left.
    for part in [&shaped.latin_first, &shaped.latin_only, &shaped.comma] {
        let (space, left, right) = *part.letters.last().unwrap();
        assert!(space == ' ' && left.abs() < 0.5 && right > 1., "{part:?}");
    }
    let english = &shaped.arabic_first;
    assert!(english.left_of('ط') < english.left_of('i'), "{english:?}");
    let (space, _, right) = *english.letters.last().unwrap();
    assert!(space == ' ' && (right - english.width).abs() < 0.5, "{english:?}");
}

#[test]
fn a_click_on_a_part_of_a_paragraph_finds_its_character() {
    let shaped = paragraphs();
    for part in [
        &shaped.latin_first,
        &shaped.latin_only,
        &shaped.comma,
        &shaped.arabic_first,
    ] {
        assert_eq!(part.clicked, part.text.chars().collect::<Vec<_>>(), "{part:?}");
    }
}

#[test]
fn a_drag_over_part_of_a_latin_word_in_arabic_selects_that_part() {
    let page = &paragraphs().file_name;
    let letters = page.letters();
    let letter = |c: char| {
        letters
            .iter()
            .find(|letter| page.text.cut(letter.text.clone()).starts_with(c))
    };
    let (p, t) = (letter('p').unwrap(), letter('t').unwrap());
    assert_eq!(page.drag(p.on_half(true), t.on_half(false)), "port");
    assert_eq!(page.drag(t.on_half(false), p.on_half(true)), "port");
}

/// What is dragged over is what is read from the first letter to the last one, however the letters are read, whichever
/// rows they are on and wherever these are set.
#[test]
fn a_drag_selects_from_its_first_letter_to_its_last() {
    let shaped = paragraphs();
    for page in shaped.pages.iter().chain([&shaped.file_name]) {
        let letters = page.letters();
        assert!(letters.len() > 20, "{:?}", page.text);
        for (ix, first) in letters.iter().enumerate() {
            for last in &letters[ix..] {
                let (from, to) = (first.on_half(true), last.on_half(false));
                let expected = page.text.cut(first.text.start..last.text.end);
                assert_eq!(page.drag(from, to), expected, "{first:?} to {last:?}");
                assert_eq!(page.drag(to, from), expected, "{last:?} to {first:?}");
            }
        }
    }
}

/// A drag that goes on in another row takes its own row to the end, and that is at the left in Arabic.
#[test]
fn a_drag_over_rows_takes_each_to_the_side_where_it_is_read_on() {
    for page in &paragraphs().pages {
        let last = page.rows.len() - 1;
        let row_middle = |row: usize| {
            let places = page.places(row, page.rows[row].start..page.rows[row].end);
            let left = places.first().unwrap().0;
            let right = places.last().unwrap().1;
            f32::midpoint(left, right)
        };
        let at = |row: usize, x: f32| point(px(x), px((nearest_f32(row) + 0.5) * LINE_HEIGHT));
        // Beside a row is before it or after it.
        let (before, after) = if page.from_right {
            (1000., -1000.)
        } else {
            (-1000., 1000.)
        };
        let second = page.rows[1].start;
        assert_eq!(page.drag(at(0, before), at(last, after)), page.text);
        assert_eq!(page.drag(at(0, after), at(last, after)), page.text.cut(second..));
        assert_eq!(page.drag(at(0, before), at(1, before)), page.text.cut(..second));
        assert_eq!(page.drag(at(0, after), at(1, before)), "");
        // Above and below the text.
        let (above, below) = (point(px(5.), px(-5.)), point(px(5.), px(5000.)));
        assert_eq!(page.drag(above, at(1, before)), page.text.cut(..second));
        assert_eq!(page.drag(below, at(0, after)), page.text.cut(second..));
        // In the middle of the first row, down to the row below.
        let selected = page.drag(at(0, row_middle(0)), at(1, before));
        assert!(page.text.cut(..second).ends_with(selected), "{selected:?}");
        assert!(
            selected.len() > second / 5 && selected.len() < second * 4 / 5,
            "{selected:?}"
        );
    }
}

/// A drag that began with a double click on a word goes on from one end of it to one end of another word, or of the same
/// one, wherever the words stand in their rows.
#[test]
fn from_the_ends_of_a_word_that_word_is_selected() {
    let shaped = paragraphs();
    for page in shaped.pages.iter().chain([&shaped.file_name, &shaped.marked_words]) {
        let mut start = 0;
        let words: Vec<Range<usize>> = page
            .text
            .split(' ')
            .map(|word| {
                let range = start..start + word.len();
                start = range.end + 1;
                range
            })
            .collect();
        let ends = |word: &Range<usize>| page.dragged().ends(word).unwrap();
        for (ix, first) in words.iter().enumerate() {
            for last in &words[ix..] {
                let (from, to) = (ends(first).0, ends(last).1);
                let expected = page.text.cut(first.start..last.end);
                assert_eq!(page.drag(from, to), expected, "{from:?} to {to:?}");
                assert_eq!(page.drag(to, from), expected, "{to:?} to {from:?}");
            }
        }
    }
}

#[test]
fn a_name_is_cut_where_its_last_row_is_full() {
    for cut in &paragraphs().cut_names {
        assert_rows_fit(cut);
        let last = cut.rows.last().unwrap();
        let left_over = cut.wrap_width - (last.right - last.left);
        // A letter that has no room, and the " - " before it.
        assert!(
            left_over < 30.,
            "{left_over} px left of {} in {:?}",
            cut.wrap_width,
            cut.text
        );
    }
}

#[test]
fn the_dots_of_a_cut_name_are_at_its_end() {
    for cut in &paragraphs().cut_names {
        let mut last = cut.rows.last().unwrap().glyphs.clone();
        last.sort_by(|a, b| a.x.total_cmp(&b.x));
        let end = if cut.text.starts_with("The") {
            last.last()
        } else {
            last.first()
        };
        assert_eq!(end.unwrap().index, cut.text.len() - "…".len(), "{:?}", cut.text);
    }
}

#[test]
fn a_long_text_is_cut_where_its_beginning_is() {
    let all = paragraphs();
    assert!(all.cut_arabic.len() < ARABIC.len());
    assert_eq!(all.cut_long, all.cut_arabic);
}

#[test]
fn a_text_full_of_marks_is_whole_where_it_has_room() {
    assert_eq!(paragraphs().cut_marked, MARKED.repeat(60));
}

#[test]
fn a_paragraph_that_fits_is_not_split() {
    let shaped = &paragraphs().arabic_wide;
    assert_eq!(shaped.rows.len(), 1);
    assert_eq!(shaped.height, LINE_HEIGHT);
    assert_rows_cover_text(shaped);
}

#[test]
fn styled_runs_do_not_change_the_breaks_of_a_paragraph() {
    let shaped = &paragraphs().arabic_bold;
    assert!(shaped.rows.len() >= 4);
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);
    // Bold is wider, so there can only be as many rows or more.
    assert!(shaped.rows.len() >= paragraphs().arabic.rows.len());
}

#[test]
fn line_clamp_stops_the_breaks_where_it_does_for_left_to_right_text() {
    let shaped = &paragraphs().arabic_clamped;
    assert_eq!(shaped.rows.len(), 2, "a clamp of 2 lines is 2 rows");
    assert_rows_cover_text(shaped);
    assert_breaks_between_words(shaped);
    // The first row is the same as it is without the clamp.
    assert_eq!(shaped.rows[0].end, paragraphs().arabic.rows[0].end);
}

#[test]
fn a_mixed_arabic_and_english_paragraph_wraps_between_words() {
    let shaped = &paragraphs().mixed;
    assert!(shaped.rows.len() >= 3, "{} rows", shaped.rows.len());
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);

    // The first row has the first words, at its right.
    let first = &shaped.rows[0];
    assert!(
        shaped.row_text(first).starts_with("يمكنك فتح ملف"),
        "{:?}",
        shaped.row_text(first)
    );
    let content = shaped.content(first);
    let rightmost = content.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(rightmost.index, 0);

    // An English word keeps its place in the reading order of a right-to-left paragraph: in the row
    // that has "English words", it is to the right of the Arabic word that comes after it.
    let english = shaped.text.find("English").unwrap();
    let after = shaped.text.find("داخل").unwrap();
    let row = shaped
        .rows
        .iter()
        .find(|row| (row.start..row.end).contains(&english))
        .unwrap();
    // "داخل" may be on the next row; then there is nothing to compare, but the row is still in order.
    if (row.start..row.end).contains(&after) {
        let x_of = |index: usize| row.glyphs.iter().find(|glyph| glyph.index == index).unwrap().x;
        assert!(x_of(english) > x_of(after), "{:?}", shaped.row_text(row));
    }
    // And the Latin letters of a word run left to right.
    let word = shaped.text.cut(english..english + "English".len());
    let xs: Vec<f32> = (english..english + word.len())
        .filter_map(|index| {
            shaped
                .rows
                .iter()
                .flat_map(|row| &row.glyphs)
                .find(|glyph| glyph.index == index)
        })
        .map(|glyph| glyph.x)
        .collect();
    assert_eq!(xs.len(), "English".len());
    assert!(xs.windows(2).all(|pair| pair[0] < pair[1]), "{xs:?}");
}

#[test]
fn an_english_paragraph_with_arabic_in_it_wraps_between_words_and_reads_left_to_right() {
    let shaped = &paragraphs().english_with_arabic;
    assert!(shaped.rows.len() >= 3);
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    assert_rows_are_left_to_right(shaped);
    // The first row starts at the left with the first letter.
    let content = shaped.content(&shaped.rows[0]);
    let leftmost = content.iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
    assert_eq!(leftmost.index, 0);
}

#[test]
fn an_english_paragraph_wraps_exactly_as_before() {
    let shaped = &paragraphs().english;
    assert!(shaped.rows.len() >= 3);
    assert_breaks_between_words(shaped);
    assert_rows_cover_text(shaped);
    assert_rows_fit(shaped);
    // Left-to-right text keeps the one line's layout: the wrapped glyphs sit exactly where they do
    // in the unwrapped line, and the rows are cut out of it at the words.
    let wrapped: Vec<(usize, f32)> = shaped
        .rows
        .iter()
        .flat_map(|row| row.glyphs.iter().map(|glyph| (glyph.index, glyph.x)))
        .collect();
    let unwrapped: Vec<(usize, f32)> = shaped.unwrapped.iter().map(|glyph| (glyph.index, glyph.x)).collect();
    assert_eq!(wrapped.len(), unwrapped.len());
    for (a, b) in wrapped.iter().zip(&unwrapped) {
        assert_eq!(a.0, b.0);
        assert!((a.1 - b.1).abs() < 0.01, "{a:?} against {b:?}");
    }
    // Rows fill: each one would not have fitted the next word.
    for pair in shaped.rows.windows(2) {
        // Left-to-right wrapping counts the space after a word with it.
        let next_word_end = pair[1].start
            + shaped
                .row_text(&pair[1])
                .find(' ')
                .map_or(pair[1].end - pair[1].start, |space| space + 1);
        let first_x = |index: usize| shaped.unwrapped.iter().find(|glyph| glyph.index >= index).unwrap().x;
        let end_x = shaped
            .unwrapped
            .iter()
            .find(|glyph| glyph.index >= next_word_end)
            .map_or_else(|| shaped.rows.last().unwrap().right, |glyph| glyph.x);
        assert!(
            end_x - first_x(pair[0].start) > shaped.wrap_width,
            "row {:?} had room for {:?}",
            shaped.row_text(&pair[0]),
            shaped.text.cut(pair[1].start..next_word_end)
        );
    }
}

#[test]
fn the_caret_is_where_the_text_is_drawn() {
    for shaped in [&paragraphs().arabic, &paragraphs().mixed] {
        for (index, position) in &shaped.positions {
            let (x, y) = position.unwrap_or_else(|| panic!("no position for {index}"));
            let row_ix = glint_model::num::saturating_usize(y / LINE_HEIGHT);
            let row = &shaped.rows[row_ix];
            // The index is on the row it is shown on...
            assert!(
                (row.start..row.end).contains(index) || *index == shaped.text.len(),
                "index {index} on row {row_ix} ({}..{})",
                row.start,
                row.end
            );
            // ... and within it, from the row's left edge.
            assert!(
                x >= -0.5 && x <= row.right - row.left + 0.5,
                "index {index}: x {x} is outside the row (0..{})",
                row.right - row.left
            );
        }
        // The start of a right-to-left row is its right edge; the end of the text is the last row's
        // left edge.
        for row_ix in 0..shaped.rows.len() {
            let row = &shaped.rows[row_ix];
            let (x, y) = shaped
                .positions
                .iter()
                .find(|(index, _)| *index == row.start)
                .unwrap()
                .1
                .unwrap();
            assert_eq!(y, nearest_f32(row_ix) * LINE_HEIGHT);
            // A row that starts with an Arabic letter starts at its right edge (one that starts with
            // an English word starts at the left edge of that word).
            let first = shaped.text.cut(row.start..).chars().next().unwrap();
            if ('\u{0600}'..='\u{06FF}').contains(&first) {
                assert!(
                    (x - (row.right - row.left)).abs() < 1.5,
                    "row {row_ix} starts at x {x}, its right edge is {}",
                    row.right - row.left
                );
            }
        }
        let (x_end, y_end) = shaped.positions.last().unwrap().1.unwrap();
        assert_eq!(y_end, nearest_f32(shaped.rows.len() - 1) * LINE_HEIGHT);
        assert!(x_end < 1.5, "the end of the text is at x {x_end}");
    }
}

#[test]
fn a_click_on_a_glyph_finds_its_character() {
    for shaped in [
        &paragraphs().arabic,
        &paragraphs().arabic_bold,
        &paragraphs().mixed,
        &paragraphs().english_with_arabic,
        &paragraphs().name,
        &paragraphs().name_after_latin,
    ] {
        assert_ne!(shaped.clicks.len(), 0);
        for (row, glyph_index, found, closest) in &shaped.clicks {
            assert_eq!(
                found,
                &Ok(*glyph_index),
                "row {row}: a click on the glyph of {glyph_index} in {:?}",
                shaped.text
            );
            // The closest caret to the middle of a glyph is one of its two edges.
            let glyph_end = shaped
                .text
                .cut(*glyph_index..)
                .chars()
                .next()
                .map_or(*glyph_index, |c| glyph_index + c.len_utf8());
            let closest = closest.unwrap_or_else(|e| e);
            assert!(
                closest == *glyph_index || closest == glyph_end,
                "row {row}: a click on {glyph_index} chose the caret at {closest}"
            );
        }
    }
}

#[test]
fn a_click_past_the_end_of_a_row_chooses_the_caret_at_that_end() {
    let shaped = &paragraphs().arabic;
    for (row_ix, left, right) in &shaped.edge_clicks {
        let row = &shaped.rows[*row_ix];
        // Right-to-left: the row's start is on its right, its end is on its left.
        assert_eq!(right, &Err(row.start), "row {row_ix} at its right edge");
        let on_the_left = (*left).unwrap_or_else(|e| e);
        // The caret at the left edge follows the row's last letter: the trailing space on a row that
        // ends in one, the next row's start only for the last row (the end of the text).
        let end_of_visible = shaped.row_text(row).trim_end_matches(' ').len() + row.start;
        assert!(
            on_the_left == end_of_visible || (*row_ix + 1 == shaped.rows.len() && on_the_left == shaped.text.len()),
            "row {row_ix}: the left edge chose {on_the_left}, the row's text ends at {end_of_visible}"
        );
    }
}
