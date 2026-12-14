//! What is written on each page of a PDF, and where on it.
//!
//! pdf-extract reads the text: it runs a page's content and tells each character and its place. It reads plain pages
//! well and others not at all. It panics on a font or an operation it doesn't know, it loses the place and the fonts of
//! what is drawn as a form, and two of the operations that show text it passes over. So it is never given a page as it
//! is: each is first rewritten to its text alone ([`plain`]), with its fonts put right ([`fonts`]), and is then the only
//! page of the document. What still can't be read costs its own page, or its own font, and not the rest.

mod fonts;
mod plain;

use super::Error;
use glint_model::num::saturating_i64;
use glint_model::page_text::{Glyph, PageText, Vector};
use glint_win::locale::compatible;
use pdf_extract::content::Content;
use pdf_extract::{
    Dictionary, Document, LoadOptions, MediaBox, Object, ObjectId, OutputDev, OutputError, Stream, Transform,
    dictionary, output_doc_page,
};
use plain::{Plain, operation};
use std::collections::HashSet;
use std::iter;
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

/// Pages past this many aren't read.
const MAX_PAGES: usize = 100_000;
/// A page's characters past this many are left out. A page of small print has some ten thousand.
const MAX_CHARS: usize = 200_000;
/// A page's groups are a few levels deep. Those that go round in a circle end here.
const DEEPEST: usize = 64;

/// What is written on a page.
pub(super) struct Page {
    pub(super) text: PageText,
    /// Much of what is written on it couldn't be read: it ended in the middle, or a third of it has no known text.
    pub(super) broken: bool,
}

/// A PDF, whose pages are read one at a time.
pub(super) struct Pdf {
    document: Document,
    pages: Vec<ObjectId>,
    /// The one page of the document, as pdf-extract sees it.
    page: ObjectId,
    content: ObjectId,
    /// The fonts that can't be read, by their names in plain pages.
    unreadable: HashSet<Vec<u8>>,
}

impl Pdf {
    /// Opens the PDF at `path`, which needs `password` if it is locked. Many are locked only against changes, and open
    /// with an empty one.
    ///
    /// # Errors
    ///
    /// When the file can't be read, or is no PDF, a damaged one or one with another password.
    pub(super) fn open(path: &Path, password: &str) -> Result<Self, Error> {
        // Given later, it would come too late: a locked document loaded without it has no pages.
        let document = Document::load_mem_with_options(&std::fs::read(path)?, LoadOptions::with_password(password))
            .map_err(OutputError::from)?;
        Ok(Self::new(document))
    }

    fn new(mut document: Document) -> Self {
        let pages: Vec<ObjectId> = document.page_iter().take(MAX_PAGES).collect();
        fonts::mend(&mut document);
        let content = document.new_object_id();
        let page = document.new_object_id();
        let tree = document.add_object(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 });
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        document.trailer.set("Root", catalog);
        Self {
            document,
            pages,
            page,
            content,
            unreadable: HashSet::new(),
        }
    }

    /// All its pages, from the first on.
    pub(super) fn pages(&mut self) -> impl Iterator<Item = Page> {
        (0..self.pages.len()).filter_map(|n| self.page(n))
    }

    /// The page `n`, the first being 0.
    pub(super) fn page(&mut self, n: usize) -> Option<Page> {
        let page = *self.pages.get(n)?;
        let shown = Shown::of(&self.document, page);
        let mut plain = Plain::of(&self.document, page, &self.unreadable);
        let mut signs = self.run(&plain, &shown);
        if signs.broke_off && self.rule_out_fonts(&plain) {
            plain = Plain::of(&self.document, page, &self.unreadable);
            signs = self.run(&plain, &shown);
        }
        let unknown = signs.unknown + plain.left_out;
        Some(Page {
            broken: signs.broke_off || unknown * 2 > signs.glyphs.len(),
            text: PageText::written(signs.glyphs, shown.size()),
        })
    }

    /// Looks for the fonts of a page that can't be read, and returns whether there are any.
    fn rule_out_fonts(&mut self, page: &Plain) -> bool {
        let before = self.unreadable.len();
        for (name, font) in &page.fonts {
            let mut fonts = Dictionary::new();
            fonts.set(name.clone(), font.clone());
            let alone = Plain {
                operations: vec![operation("Tf", vec![Object::Name(name.clone()), 1.into()])],
                fonts,
                left_out: 0,
            };
            if self.run(&alone, &Shown::new(LETTER, 0)).broke_off {
                self.unreadable.insert(name.clone());
            }
        }
        self.unreadable.len() > before
    }

    /// The signs that pdf-extract finds on the page `plain`.
    fn run(&mut self, plain: &Plain, shown: &Shown) -> Signs {
        let mut signs = Signs::new(*shown);
        let operations = &plain.operations;
        let Ok(content) = (Content { operations }).encode() else {
            signs.broke_off = true;
            return signs;
        };
        self.document
            .set_object(self.content, Stream::new(Dictionary::new(), content));
        let page = dictionary! {
            "Type" => "Page",
            // pdf-extract asks for one. `shown` says where the signs are on the paper.
            "MediaBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
            "Resources" => dictionary! { "Font" => plain.fonts.clone() },
            "Contents" => self.content,
        };
        self.document.set_object(self.page, page);
        // pdf-extract only looks at the document, and what it has put into `signs` before a panic is whole.
        let run = catch_unwind(AssertUnwindSafe(|| output_doc_page(&self.document, &mut signs, 1)));
        signs.broke_off = !matches!(run, Ok(Ok(())));
        signs
    }
}

/// The entry `key` of a page: its own, or the one it has from the groups of pages around it.
fn inherited<'a>(document: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    iter::successors(document.get_dictionary(page).ok(), |node| {
        node.get_deref(b"Parent", document).and_then(Object::as_dict).ok()
    })
    .take(DEEPEST)
    .find_map(|node| node.get_deref(key, document).ok())
}

/// The numbers that `object`, an array, has.
fn numbers(document: &Document, object: &Object) -> Option<Vec<f64>> {
    let number = |object| Some(f64::from(document.dereference(object).ok()?.1.as_float().ok()?));
    object.as_array().ok()?.iter().map(number).collect()
}

/// The left, bottom, right and top of a page that doesn't say how large it is.
const LETTER: [f64; 4] = [0., 0., 612., 792.];

/// Whether there is something between the left, bottom, right and top of a box.
fn has_room([left, bottom, right, top]: &[f64; 4]) -> bool {
    left < right && bottom < top
}

/// The part of a page's paper that is shown, and how it is turned.
#[derive(Clone, Copy)]
struct Shown {
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
    /// Quarter turns to the right, from 0 to 3.
    turns: i64,
}

impl Shown {
    fn of(document: &Document, page: ObjectId) -> Self {
        let sides = |key| {
            let sides = numbers(document, inherited(document, page, key)?)?;
            let [x1, y1, x2, y2] = sides[..] else { return None };
            Some([x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]).filter(has_room)
        };
        let paper = sides(b"MediaBox").unwrap_or(LETTER);
        let shown = sides(b"CropBox").and_then(|[left, bottom, right, top]| {
            // A part beside the paper is a mistake.
            Some([
                left.max(paper[0]),
                bottom.max(paper[1]),
                right.min(paper[2]),
                top.min(paper[3]),
            ])
            .filter(has_room)
        });
        let turn = inherited(document, page, b"Rotate").and_then(|turn| turn.as_float().ok());
        let turns = turn.map_or(0, |turn| (saturating_i64(turn) / 90).rem_euclid(4));
        Self::new(shown.unwrap_or(paper), turns)
    }

    fn new([left, bottom, right, top]: [f64; 4], turns: i64) -> Self {
        Self {
            left,
            bottom,
            right,
            top,
            turns,
        }
    }

    /// How wide and high the page is shown.
    fn size(&self) -> Vector {
        let (width, height) = (self.right - self.left, self.top - self.bottom);
        if self.turns % 2 == 0 {
            Vector::new(width, height)
        } else {
            Vector::new(height, width)
        }
    }

    /// Where a point of the paper is on the page as it is shown, from its top left corner.
    fn at(&self, x: f64, y: f64) -> Vector {
        match self.turns {
            0 => Vector::new(x - self.left, self.top - y),
            1 => Vector::new(y - self.bottom, x - self.left),
            2 => Vector::new(self.right - x, y - self.bottom),
            _ => Vector::new(self.top - y, self.right - x),
        }
    }
}

/// Takes the signs of a page from pdf-extract.
struct Signs {
    shown: Shown,
    glyphs: Vec<Glyph>,
    /// How many characters they have.
    chars: usize,
    /// The next sign stands where the page puts it, not where the one before it ends.
    begins: bool,
    /// How many have no known text.
    unknown: usize,
    /// The page ended in the middle.
    broke_off: bool,
}

impl Signs {
    fn new(shown: Shown) -> Self {
        Self {
            shown,
            glyphs: Vec::new(),
            chars: 0,
            begins: true,
            unknown: 0,
            broke_off: false,
        }
    }
}

impl OutputDev for Signs {
    fn begin_page(&mut self, _: u32, _: &MediaBox, _: Option<(f64, f64, f64, f64)>) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn output_character(
        &mut self,
        place: &Transform,
        width: f64,
        spacing: f64,
        size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        let text = typed(text);
        // After a sign that is left out, such as a blank without a text, there may be room for one.
        let begins = mem::replace(&mut self.begins, text.is_empty());
        if text.is_empty() {
            self.unknown += 1;
            return Ok(());
        }
        let at = |x: f64, y: f64| {
            let across = x * place.m11 + y * place.m21 + place.m31;
            let up = x * place.m12 + y * place.m22 + place.m32;
            self.shown.at(across, up)
        };
        let start = at(0., 0.);
        // Widths are in shares of the size, and what is added to them is not.
        let whole = at(size, 0.) - start;
        let length = whole.length();
        // One sign can stand for a text of any length.
        self.chars = self.chars.saturating_add(text.chars().count());
        if length > 0. && length.is_finite() && self.chars <= MAX_CHARS {
            self.glyphs.push(Glyph {
                text,
                at: start,
                along: whole * length.recip(),
                advance: (width + spacing / size) * length,
                up: at(0., size) - start,
                begins,
            });
        }
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.begins = true;
        Ok(())
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// `text` as it is typed. Fonts have signs of their own for some letters, "ﬁ" and each of an Arabic letter's forms in a
/// word, and a page's text can name those.
fn typed(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    if text.contains(|c| matches!(c, '\u{FB00}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFE}')) {
        // A mark without its letter has a blank in front, for something to stand on.
        compatible(&text).map_or(text, |plain| plain.trim_start().to_owned())
    } else {
        text
    }
}

#[cfg(test)]
pub(super) mod tests;
