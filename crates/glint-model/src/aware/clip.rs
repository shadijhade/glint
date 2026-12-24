//! What is on the clipboard, as far as a paste can use it.

use super::CopiedHash;

/// How files are on the clipboard, which decides what a paste does with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    /// Copied with Ctrl+C, so a paste copies them.
    Copy,
    /// Cut with Ctrl+X, so a paste moves them.
    Cut,
}

/// What is on the clipboard that a paste can use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Clip {
    /// Nothing a paste could use.
    #[default]
    Empty,
    /// Files and folders, copied or cut.
    Files {
        /// How many.
        count: usize,
        /// Copied or cut, which decides whether a paste copies or moves them.
        mode: ClipboardMode,
        /// The folder they are all in, when they share one.
        from: Option<String>,
        /// The first five names.
        names: Vec<String>,
    },
    /// Files that another program has no path for, and makes once they are pasted: attachments copied in Outlook, what was
    /// copied in a Remote Desktop window. How many isn't known, as that would take asking the program.
    Promised,
    /// A picture (a paste makes a file of it).
    Picture,
    /// A path copied as text, to something that is there. A paste makes a file of it, as of any other text.
    Path(String),
    /// Any other text (a paste makes a file of it), and the checksum it is, when it is one.
    Text(Option<CopiedHash>),
}
