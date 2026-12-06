//! What is on the clipboard, as a file explorer cares about it.

/// What is on the clipboard, as far as a file explorer cares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Clip {
    /// Nothing a paste could use.
    #[default]
    Empty,
    /// Files and folders, copied or cut.
    Files {
        /// How many.
        count: usize,
        /// Cut rather than copied: a paste moves them.
        cut: bool,
        /// The folder they are all in, when they share one.
        from: Option<String>,
        /// The first five names.
        names: Vec<String>,
    },
    /// A picture (a paste makes a file of it).
    Picture,
    /// Text (a paste makes a file of it).
    Text,
}
