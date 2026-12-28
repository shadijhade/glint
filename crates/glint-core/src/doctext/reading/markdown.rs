//! The Markdown a document is turned into, as Glint's preview of Markdown shows it.
//!
//! How text looks is written with HTML's tags. Unlike Markdown's own signs, they mean the same wherever they are,
//! between two Chinese characters or in the middle of a word.

use super::Reading;
use std::borrow::Cow;
use std::iter;
use std::mem::take;

/// The largest number an item of a list can have in Markdown.
const MOST_NUMBER: usize = 999_999_999;

/// How some text looks.
#[expect(
    clippy::struct_excessive_bools,
    reason = "text can look in all of these ways at once"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underlined: bool,
    pub(super) struck: bool,
    pub(super) height: Height,
}

/// Where text is in its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Height {
    #[default]
    OnLine,
    /// Small and above it, as the 2 of m².
    Above,
    /// Small and below it, as the 2 of H₂O.
    Below,
}

impl Height {
    /// `text` with the small signs there are for it. As it is, where there isn't one for all of it.
    fn write(self, text: &str) -> Cow<'_, str> {
        const SIGNS: &str = "0123456789+-−=()n";
        let small = match self {
            Self::OnLine => return text.into(),
            Self::Above => "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁻⁼⁽⁾ⁿ",
            Self::Below => "₀₁₂₃₄₅₆₇₈₉₊₋₋₌₍₎ₙ",
        };
        let signs = text.chars().map(|c| {
            let at = SIGNS.chars().position(|sign| sign == c)?;
            small.chars().nth(at)
        });
        signs
            .collect::<Option<String>>()
            .map_or_else(|| text.into(), Cow::Owned)
    }
}

impl Look {
    pub(super) const PLAIN: Self = Self {
        bold: false,
        italic: false,
        underlined: false,
        struck: false,
        height: Height::OnLine,
    };

    /// The names of the tags that make text look like this, the outermost first.
    fn tags(self) -> impl DoubleEndedIterator<Item = &'static str> {
        let tags = [
            (self.bold, "b"),
            (self.italic, "i"),
            (self.underlined, "u"),
            (self.struck, "s"),
        ];
        tags.into_iter().filter_map(|(is, tag)| is.then_some(tag))
    }
}

/// What a style or a piece of text says of how it looks. None for what it doesn't say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Says {
    pub(super) bold: Option<bool>,
    pub(super) italic: Option<bool>,
    pub(super) underlined: Option<bool>,
    pub(super) struck: Option<bool>,
    pub(super) height: Option<Height>,
}

impl Says {
    /// The same, with what `other` says where it says nothing.
    pub(super) fn or(self, other: Self) -> Self {
        Self {
            bold: self.bold.or(other.bold),
            italic: self.italic.or(other.italic),
            underlined: self.underlined.or(other.underlined),
            struck: self.struck.or(other.struck),
            height: self.height.or(other.height),
        }
    }

    /// How text looks of which this is said. `is_heading`: it is in a heading, which is bold by itself.
    pub(super) fn look(self, is_heading: bool) -> Look {
        Look {
            bold: !is_heading && self.bold.unwrap_or_default(),
            italic: self.italic.unwrap_or_default(),
            underlined: self.underlined.unwrap_or_default(),
            struck: self.struck.unwrap_or_default(),
            height: self.height.unwrap_or_default(),
        }
    }
}

/// What is between two pieces of text.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    #[default]
    Nothing,
    Space,
    Break,
    /// An empty line as well.
    Breaks,
}

/// The text of a block, all of it in one line of Markdown.
#[derive(Default)]
pub(super) struct Line {
    text: String,
    look: Look,
    /// What is after the text, which is only written when more comes.
    gap: Gap,
}

impl Line {
    /// Adds `text`. Whatever white there is in it is a space.
    pub(super) fn push(&mut self, text: &str, look: Look) {
        let text = look.height.write(text);
        let look = Look {
            height: Height::OnLine,
            ..look
        };
        for (nth, word) in text.split(|c: char| c.is_ascii_whitespace()).enumerate() {
            if nth > 0 {
                self.gap = self.gap.max(Gap::Space);
            }
            if !word.is_empty() {
                self.begin(look);
                self.push_word(word);
            }
        }
    }

    /// Goes on in another line.
    pub(super) fn push_break(&mut self) {
        self.gap = if self.gap < Gap::Break { Gap::Break } else { Gap::Breaks };
    }

    /// Adds what is Markdown already, on a line of its own.
    pub(super) fn push_line(&mut self, markdown: &str) {
        if !markdown.is_empty() {
            self.gap = self.gap.max(Gap::Break);
            self.begin(Look::PLAIN);
            self.text.push_str(markdown);
        }
    }

    /// Adds a picture, `width` pixels wide where that is known.
    pub(super) fn push_picture(&mut self, address: &str, name: &str, width: Option<u32>) {
        self.begin(Look::PLAIN);
        self.text.push_str("<img src=\"");
        self.push_quoted(address);
        self.text.push_str("\" alt=\"");
        self.push_quoted(name);
        self.text.push('"');
        if let Some(width) = width {
            self.text.push_str(" width=\"");
            self.text.push_str(&width.to_string());
            self.text.push('"');
        }
        self.text.push('>');
    }

    /// Adds the sign that leads to the note `number`.
    pub(super) fn push_note(&mut self, number: usize) {
        self.begin(Look::PLAIN);
        self.text.push_str(&note_sign(number));
    }

    /// Begins a link, which [`Line::end_link`] ends. Gives where it begins.
    pub(super) fn begin_link(&mut self) -> usize {
        self.begin(Look::PLAIN);
        let start = self.text.len();
        self.text.push('[');
        start
    }

    /// Ends the link that began at `start`, which leads to `address`.
    pub(super) fn end_link(&mut self, start: usize, address: &str) {
        self.plain();
        if self.text.len() == start + 1 {
            self.text.truncate(start);
            return;
        }
        self.text.push_str("](");
        for c in address.chars() {
            match c {
                ' ' => self.text.push_str("%20"),
                '(' => self.text.push_str("%28"),
                ')' => self.text.push_str("%29"),
                '<' => self.text.push_str("%3C"),
                '>' => self.text.push_str("%3E"),
                '\\' => self.text.push_str("%5C"),
                '|' => self.text.push_str("%7C"),
                '&' => self.text.push_str("&amp;"),
                c if c.is_control() => {}
                c => self.text.push(c),
            }
        }
        self.text.push(')');
    }

    /// The Markdown. Empty when there is nothing to see.
    pub(super) fn finish(mut self) -> String {
        self.plain();
        self.text
    }

    /// Gets ready for text that looks like `look`.
    fn begin(&mut self, look: Look) {
        let is_other = look != self.look;
        if is_other {
            self.plain();
        }
        let gap = take(&mut self.gap);
        if !self.text.is_empty() {
            self.text.push_str(match gap {
                Gap::Nothing => "",
                Gap::Space => " ",
                Gap::Break => "<br>",
                Gap::Breaks => "<br><br>",
            });
        }
        if is_other {
            for tag in look.tags() {
                self.push_tag("<", tag);
            }
            self.look = look;
        }
    }

    /// Ends what makes the text look other than plain.
    fn plain(&mut self) {
        for tag in take(&mut self.look).tags().rev() {
            self.push_tag("</", tag);
        }
    }

    fn push_tag(&mut self, start: &str, name: &str) {
        self.text.push_str(start);
        self.text.push_str(name);
        self.text.push('>');
    }

    /// Adds `word` as what it is, whatever Markdown has its signs for. An address isn't made a link, which it wasn't in
    /// the document either.
    fn push_word(&mut self, word: &str) {
        for c in word.chars() {
            let is_sign = match c {
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~' | '$' | '|' | '#' | '@' | ':' => true,
                '.' => {
                    let end = self.text.as_bytes().last_chunk::<3>();
                    end.is_some_and(|end| end.eq_ignore_ascii_case(b"www"))
                }
                _ => false,
            };
            if is_sign {
                self.text.push('\\');
            }
            self.text.push(c);
        }
    }

    /// Adds `text` as the value of an attribute.
    fn push_quoted(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '&' => self.text.push_str("&amp;"),
                '"' => self.text.push_str("&quot;"),
                '<' => self.text.push_str("&lt;"),
                '>' => self.text.push_str("&gt;"),
                // Ends a table's cell, wherever it is.
                '|' => self.text.push_str("&#124;"),
                c if c.is_control() => self.text.push(' '),
                c => self.text.push(c),
            }
        }
    }
}

/// What a note is known by.
fn note_sign(number: usize) -> String {
    format!("[^{number}]")
}

/// A block of a document, with its text as Markdown.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Block {
    /// A heading, and how far down it is: 1 for the highest.
    Heading(usize, String),
    Paragraph(String),
    /// An item of a list that is in as many others as is said.
    Item(usize, Marker, String),
    /// The cells of a table's rows. The first one has the names of its columns.
    Table(Vec<Vec<String>>),
    /// A line across.
    Rule,
}

/// What is before an item of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Marker {
    Bullet,
    /// A number, and how it is written with the signs around it.
    Number(usize, String),
    /// Anything else, as it is in the document.
    Label(String),
    /// Nothing: the text goes on with the last item.
    Nothing,
}

impl Block {
    /// The block as a part of a line, for a table's cell.
    pub(super) fn into_line(self) -> String {
        match self {
            Block::Heading(_, text) | Block::Paragraph(text) | Block::Item(_, Marker::Nothing, text) => text,
            Block::Item(_, Marker::Bullet, text) => format!("• {text}"),
            Block::Item(_, Marker::Number(_, label) | Marker::Label(label), text) => labelled(&label, &text),
            Block::Table(rows) => {
                let rows: Vec<_> = rows.iter().map(|row| row.join("\u{2003}")).collect();
                rows.join("<br>")
            }
            Block::Rule => String::new(),
        }
    }
}

/// What `blocks` say, as the text of a heading: without any breaks.
pub(super) fn heading(blocks: Vec<Block>) -> String {
    // The text has no such tag of its own: there it would be `\<br>`.
    one_line(blocks).replace("<br>", " ")
}

/// What `blocks` say, in one line.
pub(super) fn one_line(blocks: Vec<Block>) -> String {
    let mut line = Line::default();
    for block in blocks {
        line.push_line(&block.into_line());
    }
    line.finish()
}

/// The table of `rows`, each of which has its cells. One that is there to lay out a page is taken apart: what is in its
/// cells comes one after the other.
pub(super) fn table(mut rows: Vec<Vec<Vec<Block>>>) -> Vec<Block> {
    /// How many blocks a cell has at most, if it is one of a table to be read.
    const MOST: usize = 8;
    // Rows and columns with nothing in them only make room.
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
    let has_any = |column: usize| {
        rows.iter()
            .any(|row| row.get(column).is_some_and(|cell| !cell.is_empty()))
    };
    let are_used: Vec<bool> = (0..columns).map(has_any).collect();
    for row in &mut rows {
        let mut are_used = are_used.iter();
        row.retain(|_| are_used.next() == Some(&true));
    }
    let has_layout = |cell: &Vec<Block>| {
        let has_heading = cell.iter().any(|block| matches!(block, Block::Heading(..)));
        let has_table = cell.iter().any(|block| matches!(block, Block::Table(_)));
        cell.len() > MOST || has_table || (has_heading && cell.len() > 1)
    };
    if rows.iter().all(|row| row.len() < 2) || rows.iter().flatten().any(has_layout) {
        return rows.into_iter().flatten().flatten().collect();
    }
    let rows = rows.into_iter().map(|row| row.into_iter().map(one_line).collect());
    vec![Block::Table(rows.collect())]
}

/// `text`, which is Markdown, after `label`, which isn't.
pub(super) fn labelled(label: &str, text: &str) -> String {
    let mut line = Line::default();
    line.push(label, Look::PLAIN);
    let label = line.finish();
    let gap = if label.is_empty() { "" } else { " " };
    [&label, gap, text].concat()
}

/// `text` as a paragraph, also when it begins as an item of a list does.
fn paragraph(text: &str) -> Cow<'_, str> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at(digits);
    let is_item = if number.is_empty() {
        rest.starts_with(['-', '+'])
    } else {
        rest.starts_with(['.', ')'])
    };
    if is_item {
        format!("{number}\\{rest}").into()
    } else {
        text.into()
    }
}

/// A row of a table with `cells`.
fn table_row<'a>(cells: impl Iterator<Item = &'a str>) -> String {
    let mut row = "|".to_owned();
    for cell in cells {
        row.push(' ');
        row.push_str(cell);
        row.push_str(" |");
    }
    row
}

/// The list that an item that was written is of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Bullets,
    /// The number of the next item, and the sign after each.
    Numbers(usize, char),
}

/// An item that more can belong to.
struct Open {
    depth: usize,
    /// How far in what belongs to it is written.
    indent: usize,
    list: List,
}

/// Markdown that is being written, as much as there is room for.
pub(super) struct Markdown {
    text: String,
    most: usize,
    more: bool,
    /// The last item, after those it is in.
    items: Vec<Open>,
    /// Where each slide begins.
    slides: Vec<usize>,
}

impl Markdown {
    /// Nothing yet, and room for `most` bytes.
    pub(super) fn new(most: usize) -> Self {
        Self {
            text: String::new(),
            most,
            more: false,
            items: Vec::new(),
            slides: Vec::new(),
        }
    }

    /// Whether something was left out already. Nothing is added any more then.
    pub(super) fn is_full(&self) -> bool {
        self.more
    }

    pub(super) fn push(&mut self, block: Block) {
        if let Block::Item(depth, marker, text) = block {
            if !text.is_empty() {
                self.push_item(depth, marker, &text);
            }
            return;
        }
        self.items.clear();
        match block {
            Block::Heading(level, text) if !text.is_empty() => {
                self.add("\n\n", &format!("{} {text}", "#".repeat(level.clamp(1, 6))));
            }
            Block::Paragraph(text) if !text.is_empty() => {
                self.add("\n\n", &paragraph(&text));
            }
            Block::Table(rows) => self.push_table(&rows),
            Block::Rule if !self.text.is_empty() => {
                self.add("\n\n", "---");
            }
            _ => {}
        }
    }

    /// Begins the next slide of a presentation, which has this `title`.
    pub(super) fn begin_slide(&mut self, title: &str) {
        self.push(Block::Rule);
        let heading = format!("## {title}");
        if self.add("\n\n", &heading) {
            self.slides.push(self.text.len() - heading.len());
        }
    }

    /// Adds the text of the note `number`. There is as much room for all the notes as for the rest, since the signs
    /// that lead to them are there already.
    pub(super) fn push_note(&mut self, number: usize, text: &str) {
        self.items.clear();
        let has_room = self.text.len() + text.len() <= self.most * 2;
        self.more |= !has_room;
        self.text.push_str("\n\n");
        self.text.push_str(&note_sign(number));
        self.text.push_str(": ");
        self.text
            .push_str(if has_room && !text.is_empty() { text } else { "…" });
    }

    pub(super) fn finish(self) -> Reading {
        Reading {
            text: self.text,
            more: self.more,
            slides: self.slides,
        }
    }

    /// Adds `text` after `gap`, where there is room for both. Whether there was.
    fn add(&mut self, gap: &str, text: &str) -> bool {
        let gap = if self.text.is_empty() { "" } else { gap };
        self.more = self.more || self.text.len() + gap.len() + text.len() > self.most;
        if !self.more {
            self.text.push_str(gap);
            self.text.push_str(text);
        }
        !self.more
    }

    fn push_item(&mut self, depth: usize, marker: Marker, text: &str) {
        // What goes on with the last item is in it, and an item isn't in one as deep as itself.
        let is_in = |item: &Open| item.depth < depth + usize::from(marker == Marker::Nothing);
        let ended = self.items.iter().position(|item| !is_in(item));
        let before = ended.and_then(|at| self.items.drain(at..).next()).map(|item| item.list);
        let indent = self.items.last().map_or(0, |item| item.indent);
        let (sign, list) = match marker {
            Marker::Bullet => ("- ".to_owned(), List::Bullets),
            // A list in another one is numbered with letters by the preview, whatever numbers it has.
            Marker::Number(number, _) if self.items.is_empty() && number <= MOST_NUMBER => {
                // A list is numbered from its first item on, and another begins with the other sign.
                let sign = match before {
                    Some(List::Numbers(next, sign)) if (next == number) == (sign == '.') => '.',
                    Some(List::Numbers(..)) => ')',
                    _ => '.',
                };
                (format!("{number}{sign} "), List::Numbers(number + 1, sign))
            }
            marker => {
                let text = match &marker {
                    Marker::Number(_, label) | Marker::Label(label) => labelled(label, text),
                    _ => text.to_owned(),
                };
                self.add("\n\n", &format!("{:indent$}{}", "", paragraph(&text)));
                return;
            }
        };
        let goes_on = match (before, list) {
            (Some(List::Bullets), List::Bullets) => true,
            (Some(List::Numbers(next, before)), List::Numbers(after, sign)) => next + 1 == after && before == sign,
            (None, _) => !self.items.is_empty(),
            _ => false,
        };
        let gap = if goes_on { "\n" } else { "\n\n" };
        if self.add(gap, &format!("{:indent$}{sign}{}", "", paragraph(text))) {
            self.items.push(Open {
                depth,
                indent: indent + sign.len(),
                list,
            });
        }
    }

    fn push_table(&mut self, rows: &[Vec<String>]) {
        let columns = rows.iter().map(Vec::len).max().unwrap_or_default();
        for (nth, row) in rows.iter().enumerate() {
            let cells = row.iter().map(String::as_str).chain(iter::repeat(""));
            let mut text = table_row(cells.take(columns));
            if nth == 0 {
                text.push('\n');
                text.push_str(&table_row(iter::repeat_n("---", columns)));
            }
            if !self.add(if nth == 0 { "\n\n" } else { "\n" }, &text) {
                break;
            }
        }
    }
}
