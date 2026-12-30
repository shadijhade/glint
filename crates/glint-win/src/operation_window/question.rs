//! The questions in the tile of an operation of which it is certain what they ask and what each answer does: about names
//! that are taken in the destination, and about a file or a folder that a program has open.
//!
//! Windows asks much else in the same place, some of it with the same buttons. So a question is known by its text too, and
//! only when there is nothing in the tile that isn't known here.

use super::{Seen, TITLE};
use crate::shell::indirect_string;
use crate::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::ops::RangeInclusive;
use std::sync::OnceLock;

/// What the parts of a tile that asks are called. The text about taken names has an id of its own, and any other this one.
const TAKEN: &str = "eltConflictInterruptDescription";
const TEXT: &str = "eltInterruptDescription";
const ITEM: &str = "eltItemName";
const DETAILS: &str = "eltItemProps";
pub(super) const FOR_ALL: &str = "eltInterruptDoForAll";

/// How a question is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// What has the name in the destination is replaced.
    Replace,
    /// What the question is about is left out.
    Skip,
    /// Windows shows the files with the same name beside each other, to choose among them.
    Compare,
    /// The same is tried once more.
    TryAgain,
    /// The operation is cancelled.
    Cancel,
}

/// The buttons of the questions, by what they are called.
const BUTTONS: [(&str, Answer); 6] = [
    ("IdTileKeepSource", Answer::Replace),
    ("IdTileKeepDest", Answer::Skip),
    ("IdTileDecideForEach", Answer::Compare),
    ("eltInterruptRetryBtn", Answer::TryAgain),
    ("eltInterruptSkipBtn", Answer::Skip),
    ("eltInterruptCancelBtn", Answer::Cancel),
];

/// The answer that the button called `id` gives.
pub(super) fn answer_of(id: &str) -> Option<Answer> {
    let button = BUTTONS.iter().find(|(button, _)| *button == id);
    button.map(|(_, answer)| *answer)
}

/// What Windows asks about an operation, in its own words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    /// What the operation is called, such as "Copying 3 items from Pictures to Backup". Where the tile doesn't say that,
    /// what the question is, such as "File In Use".
    pub title: OsString,
    /// Such as "The destination has 3 files with the same names".
    pub text: OsString,
    /// What the item is called that it is about. Empty when the text says it.
    pub item: OsString,
    /// What Windows knows of that item, in lines such as "Size: 195 KB".
    pub details: OsString,
    /// Whether that item is a folder.
    pub is_folder: bool,
    /// The answers that there are, in the order of their buttons.
    pub answers: Vec<Answer>,
    /// Whether one answer can be given for everything that the same will be asked about.
    pub for_all: bool,
}

/// The titles of a window with one operation in it that asks, by their numbers among the texts of shell32: about taken
/// names, about a file in use and about a folder in use.
const TITLES: [u32; 3] = [33163, FILE_IN_USE, FOLDER_IN_USE];
const FILE_IN_USE: u32 = 16706;
const FOLDER_IN_USE: u32 = 16707;
/// The title before the first operation has got anywhere, "Progress".
const NOTHING_YET: u32 = 33155;
/// What is said of a file in use, and of a folder. In a program's place they have `%1`.
const OF_FILES: RangeInclusive<u32> = 16811..=16814;
const OF_FOLDERS: RangeInclusive<u32> = 16815..=16818;

/// Those of Windows' texts that a question is known by, in Windows' language. One that can't be read is left out.
struct Texts {
    titles: Vec<String>,
    nothing_yet: Option<String>,
    in_use: Vec<InUse>,
}

/// What Windows says of something in use.
struct InUse {
    text: String,
    /// The title that goes with it.
    title: String,
    is_folder: bool,
}

impl Texts {
    /// They are read once.
    fn get() -> &'static Self {
        static READ: OnceLock<Texts> = OnceLock::new();
        READ.get_or_init(|| {
            let text = |number: u32| indirect_string(&format!("@shell32.dll,-{number}")).ok();
            let in_use = |number: u32| {
                let is_folder = OF_FOLDERS.contains(&number);
                Some(InUse {
                    text: text(number)?,
                    title: text(if is_folder { FOLDER_IN_USE } else { FILE_IN_USE })?,
                    is_folder,
                })
            };
            Texts {
                titles: TITLES.into_iter().filter_map(text).collect(),
                nothing_yet: text(NOTHING_YET),
                in_use: OF_FILES.chain(OF_FOLDERS).filter_map(in_use).collect(),
            }
        })
    }
}

/// What the title of an operation window says of what is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Titled {
    /// How far it is, such as "23% complete", or how many operations there are, such as "2 Running Actions". One of
    /// several can ask something, whatever that is.
    Progress,
    /// The only operation in it asks what [`Tiles::read`](super::Tiles::read) knows.
    Question,
    /// Something else, such as another question.
    Other,
}

/// What the title of the operation window `window` says. This doesn't wait for its program.
#[must_use]
pub fn titled(window: Hwnd) -> Titled {
    let texts = Texts::get();
    let title = window.title();
    let is = |text: &String| title == **text;
    let has_number = title.to_str().is_some_and(|title| title.contains(char::is_numeric));
    if texts.titles.iter().any(is) {
        Titled::Question
    } else if has_number || title.is_empty() || texts.nothing_yet.as_ref().is_some_and(is) {
        Titled::Progress
    } else {
        Titled::Other
    }
}

/// What is asked in the tile that has these `parts` in it. `None` when that isn't one of the questions known here, or
/// when it says or offers anything more than they do.
pub(super) fn asked(parts: &[Seen]) -> Option<Question> {
    let mut question = Question::default();
    let mut is_about_names = false;
    for Seen { id, name, is_enabled } in parts {
        match id.as_str() {
            id if TITLE.contains(&id) => question.title.push(name),
            TAKEN | TEXT if question.text.is_empty() => {
                is_about_names = id == TAKEN;
                question.text.clone_from(name);
            }
            ITEM => question.item.clone_from(name),
            DETAILS => question.details.clone_from(name),
            FOR_ALL if *is_enabled => question.for_all = true,
            "" if name.is_empty() => {}
            id => question.answers.push(answer_of(id).filter(|_| *is_enabled)?),
        }
    }
    let is_known = if is_about_names {
        let says_more = !question.item.is_empty() || !question.details.is_empty() || question.for_all;
        !question.text.is_empty() && !says_more && question.answers == [Answer::Replace, Answer::Skip, Answer::Compare]
    } else {
        let known = in_use(&question.text)?;
        question.is_folder = known.is_folder;
        if question.title.is_empty() {
            question.title = known.title.as_str().into();
        }
        question.answers == [Answer::TryAgain, Answer::Cancel]
            || question.answers == [Answer::TryAgain, Answer::Skip, Answer::Cancel]
    };
    is_known.then_some(question)
}

/// The one of the known texts that `text` is, when that is what Windows says of something in use.
fn in_use(text: &OsStr) -> Option<&'static InUse> {
    let text = text.to_str()?;
    Texts::get().in_use.iter().find(|known| is_made_of(&known.text, text))
}

/// Whether `text` is `template` with something in the place of its `%1`. They can differ in what is between the words, as
/// Windows ends its lines in either way.
fn is_made_of(template: &str, text: &str) -> bool {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (template, text) = (words(template), words(text));
    let Some((before, after)) = template.split_once("%1") else {
        return text == template;
    };
    let rest = text.strip_prefix(before).and_then(|rest| rest.strip_suffix(after));
    rest.is_some_and(|program| !program.is_empty())
}
