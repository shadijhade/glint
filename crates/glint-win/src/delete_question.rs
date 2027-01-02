//! The dialog box in which Windows asks before a program deletes files, read and answered from outside.
//!
//! Windows asks all of its older questions about files in one dialog box. It has a part for everything that any of them
//! says, and what a question doesn't need is hidden in it. One is taken for a delete's here by its title, and only when it is
//! answered by Yes or No and has nothing else to choose, such as a box to tick.

use crate::dialogs::is_dialog_box;
use crate::error::{CallError, Named as _};
use crate::shell::indirect_string;
use crate::window::Hwnd;
use std::ffi::OsString;
use std::ops::ControlFlow;
use std::sync::OnceLock;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, GUITHREADINFO, GetGUIThreadInfo, IDCANCEL, IDYES, PostMessageW, WM_COMMAND,
};

/// The sign before the question, by its number in the dialog box.
const SIGN: i32 = 0x3009;
/// The question itself.
const TEXT: i32 = 0x418B;
/// The parts that the dialog box has whatever it asks.
pub(crate) const PARTS: [i32; 2] = [SIGN, TEXT];
/// The parts that say what one item is have no number: its picture, its name, and the rest of what Windows knows of it.
const OF_THE_ITEM: i32 = 0;

/// How long the dialog box has to say what is in a part of it.
const ANSWER: Duration = Duration::from_secs(1);
/// The most that is read of a part.
const LONGEST: usize = 4096;

/// What is to be deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    /// One file.
    File,
    /// One folder.
    Folder,
    /// One item of another kind, such as a shortcut.
    Item,
    /// More than one.
    Several,
}

/// The titles that the dialog box has for a delete, by their numbers among the texts of shell32.
const TITLES: [(u32, About); 6] = [
    (16877, About::File),
    (16884, About::Folder),
    (16793, About::Item),
    (16934, About::Item),
    (16792, About::Several),
    (16979, About::Several),
];

/// The titles in Windows' language, which are read once.
fn titles() -> &'static [(String, About)] {
    static READ: OnceLock<Vec<(String, About)>> = OnceLock::new();
    READ.get_or_init(|| {
        let read = |(number, about)| Some((indirect_string(&format!("@shell32.dll,-{number}")).ok()?, about));
        TITLES.into_iter().filter_map(read).collect()
    })
}

/// How the question can be answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It is deleted.
    Yes,
    /// Nothing is.
    No,
}

impl Answer {
    /// The number of its button, which is what Esc and the title bar's own button press for No.
    fn button(self) -> i32 {
        match self {
            Self::Yes => IDYES.0,
            Self::No => IDCANCEL.0,
        }
    }

    fn of(button: i32) -> Option<Self> {
        [Self::Yes, Self::No].into_iter().find(|one| one.button() == button)
    }
}

/// Whether `window` is the dialog box that Windows asks its older questions about files in, whichever that is. Nothing is sent
/// to the window for it, so this doesn't wait.
#[must_use]
pub fn is_question_box(window: Hwnd) -> bool {
    is_dialog_box(window) && PARTS.into_iter().all(|part| window.dialog_item(part).is_some())
}

/// What is to be deleted, if `window` asks before a delete, and Yes and No are all there is to choose in it. Nothing is sent
/// to the window for it, so this doesn't wait.
#[must_use]
pub fn about(window: Hwnd) -> Option<About> {
    if !is_dialog_box(window) {
        return None;
    }
    let (mut parts, mut has_another) = (0, false);
    window.each_child(|child| {
        match child.control_id() {
            _ if !child.is_shown_in_parent() => {}
            TEXT => parts += 1,
            button if Answer::of(button).is_some() => parts += 1,
            SIGN => {}
            OF_THE_ITEM if child.class_name() == "Static" => {}
            _ => has_another = true,
        }
        ControlFlow::Continue(())
    });
    if parts != 3 || has_another {
        return None;
    }
    let title = window.title();
    titles().iter().find(|(of, _)| title == **of).map(|(_, about)| *about)
}

/// What the dialog box says, all of it in Windows' words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Such as "Delete File".
    pub title: OsString,
    /// Such as "Are you sure you want to permanently delete this file?".
    pub text: OsString,
    /// What the one item is called. Empty when there are several.
    pub item: OsString,
    /// What Windows knows of it, in lines such as "Size: 195 KB".
    pub details: OsString,
    /// What is on the button for [`Answer::Yes`], with a `&` before its key.
    pub yes: OsString,
    /// The same for [`Answer::No`].
    pub no: OsString,
}

/// Reads the dialog box `window`, of which [`about`] has said that it asks before a delete.
///
/// # Errors
///
/// When it has gone, or its program doesn't answer.
pub fn read(window: Hwnd) -> Result<Said, CallError> {
    let text = |part: Hwnd| part.text_within(LONGEST, ANSWER);
    let part = |number: i32| window.dialog_item(number).map_or_else(|| Ok(OsString::new()), text);
    let mut of_the_item = Vec::new();
    window.each_child(|child| {
        if child.control_id() == OF_THE_ITEM && child.is_shown_in_parent() {
            of_the_item.push(child);
        }
        ControlFlow::Continue(())
    });
    // The picture says nothing.
    let said: Result<Vec<OsString>, CallError> = of_the_item.into_iter().map(text).collect();
    let mut said = said?.into_iter().filter(|text| !text.is_empty());
    Ok(Said {
        title: window.title(),
        text: part(TEXT)?,
        item: said.next().unwrap_or_default(),
        details: said.next().unwrap_or_default(),
        yes: part(Answer::Yes.button())?,
        no: part(Answer::No.button())?,
    })
}

/// Which button of the dialog box `window` has the keyboard. `None` when neither does.
#[must_use]
pub fn keyboard_on(window: Hwnd) -> Option<Answer> {
    let mut info = GUITHREADINFO {
        cbSize: glint_num::size_u32::<GUITHREADINFO>(),
        ..Default::default()
    };
    // SAFETY: `info` is a local with its size set, which the call fills, and the thread is a number.
    unsafe { GetGUIThreadInfo(window.thread_id(), &raw mut info) }.ok()?;
    let focus = Hwnd::from(info.hwndFocus);
    (focus.parent() == Some(window)).then(|| Answer::of(focus.control_id()))?
}

/// Presses the button of `answer` in the dialog box `window`, which hears of it as of any press.
///
/// # Errors
///
/// When the dialog box has gone.
pub fn give(window: Hwnd, answer: Answer) -> Result<(), CallError> {
    let id = answer.button();
    let button = window.dialog_item(id).map_or(0, Hwnd::raw);
    // The upper half says that it was pressed, which is zero.
    const { assert!(BN_CLICKED == 0) };
    let pressed = usize::try_from(id).unwrap_or_default();
    // SAFETY: Windows checks the handle. The message says which button was pressed, by its number and its handle.
    unsafe { PostMessageW(Some(window.get()), WM_COMMAND, WPARAM(pressed), LPARAM(button)) }.named("PostMessageW")
}

#[cfg(test)]
mod tests;
