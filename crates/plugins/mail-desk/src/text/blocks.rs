//! What a text is made of here, whether it was HTML or plain: paragraphs, lists, quotes, tables and pictures.

/// How a piece of a text looks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "a text can have all of these looks at once"
)]
pub struct Look {
    /// **Bold**.
    pub is_bold: bool,
    /// *Italic*.
    pub is_italic: bool,
    /// ~~Struck~~.
    pub is_struck: bool,
    /// `Code`.
    pub is_code: bool,
    /// The address that it leads to.
    pub link: Option<String>,
}

/// A piece of a paragraph that looks the same from its start to its end.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    /// What it says. "\n" begins a new line in it.
    pub text: String,
    /// How that looks.
    pub look: Look,
}

impl Span {
    /// A text without a look.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            look: Look::default(),
        }
    }
}

/// A picture in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// What the text names as its source, as "cid:logo".
    pub source: String,
    /// What there is to see, as the text says it.
    pub alt: String,
    /// How wide the text wants it, in pixels.
    pub width: Option<u32>,
}

/// A part of a text that stands by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// What is said in one go.
    Paragraph(Vec<Span>),
    /// A title.
    Heading {
        /// From 1 for the largest one.
        level: usize,
        /// What it says.
        spans: Vec<Span>,
    },
    /// Points.
    List {
        /// The number of the first one, if they have numbers.
        first: Option<u32>,
        /// What is in each of them.
        items: Vec<Vec<Block>>,
    },
    /// What somebody else said.
    Quote(Vec<Block>),
    /// Rows of cells.
    Table(Vec<Vec<Vec<Span>>>),
    /// A text whose spaces matter.
    Code(String),
    /// A line between two parts.
    Line,
    /// A picture.
    Picture(Shown),
}

/// Quotes and lists can be in one another so many times. What is deeper is shown as if it were in the last of them.
pub const DEEPEST: usize = 8;

/// What the spans say.
#[must_use]
pub fn words_of(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// All that is said in the blocks, one after another.
#[must_use]
pub fn spans_in(blocks: &[Block]) -> Vec<Span> {
    let mut all = Vec::new();
    add_spans(blocks, &mut all);
    all
}

fn add_spans(blocks: &[Block], all: &mut Vec<Span>) {
    for block in blocks {
        match block {
            Block::Paragraph(spans) | Block::Heading { spans, .. } => all.extend_from_slice(spans),
            Block::List { items, .. } => items.iter().for_each(|item| add_spans(item, all)),
            Block::Quote(blocks) => add_spans(blocks, all),
            Block::Table(rows) => all.extend(rows.iter().flatten().flatten().cloned()),
            Block::Code(text) => all.push(Span::plain(text.as_str())),
            Block::Line | Block::Picture(_) => {}
        }
    }
}
