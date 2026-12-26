//! Another program's Open or Save As dialog with the look from before Vista: a list of places over the files, and no
//! tree of folders beside them. Windows still shows it to a program that listens in on its dialog, with or without
//! controls of its own in it. From outside, as the dialogs since Vista are: told by the windows in it, read, and
//! answered through its own box, as by hand.
//!
//! It takes the whole path of a file typed into its box, from whatever folder it shows, and several of them each in
//! quotes. Of the folder it shows it says what that one and the ones it is in are called, in its list of places, and
//! where it is is told by those names ([`OldDialog::folder`]).
//!
//! What its program put in it are plain controls in a part of their own, read as they are ([`OldDialog::controls`]).
//! The dialog that is older still, with its files and its folders in two lists side by side, is none of these and stays
//! Windows'.

use super::places::led_to;
use super::{
    Asks, Choice, Control, ControlKind, Group, MOST_PARTS, OPEN_KINDS, OPEN_NAME, Question, choose, chosen, control,
    is_on, lines, press_button, question_of, style_of, text_of, type_over,
};
use crate::error::CallError;
use crate::shell::indirect_string;
use crate::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::OnceLock;
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};

/// The number of the words over the files, before the list of places: "Look in", or "Save in".
const OVER_FILES: i32 = 0x443;
/// The number of the list of places, whose chosen line is the folder shown.
const PLACES: i32 = 0x471;
/// The number of the list that marks where the files go, which nobody sees.
const FILES_MARK: i32 = 0x460;
/// The number of the part the files are drawn in.
const FILES: i32 = 0x461;
/// The numbers of what Windows has in the dialog for a program that asks for it: the box that opens a file read-only,
/// and Help.
const ASKED_FOR: [i32; 2] = [0x410, 0x40E];
/// The number of the mark in a program's part that says where Windows' own controls go.
const WINDOWS_PART: i32 = 0x45F;
/// The class of a dialog box, which the part that a program lays out is too.
const DIALOG_BOX: &str = "#32770";
/// The numbers of what Windows writes in the dialog, among the strings of its `comdlg32.dll`: the words over the files
/// of one that saves, and the first button of one that saves and of one that opens.
const WRITTEN: [u32; 3] = [368, 369, 370];
/// The style of a list of files in which one alone is chosen (`LVS_SINGLESEL`).
const ONE_ONLY: isize = 0x4;
/// The style of the option that a run of them begins with (`WS_GROUP`).
const RUN_BEGINS: isize = 0x2_0000;

/// What Windows writes in a dialog ([`WRITTEN`]), in the language of this process. `None` for one that can't be read.
fn own_words() -> &'static [Option<String>; 3] {
    static WORDS: OnceLock<[Option<String>; 3]> = OnceLock::new();
    WORDS.get_or_init(|| {
        WRITTEN.map(|string| {
            indirect_string(&format!("@comdlg32.dll,-{string}"))
                .ok()
                .filter(|words| !words.is_empty())
        })
    })
}

/// Whether the dialog box `window` is laid out as an Open or Save As dialog of the older look.
pub(super) fn is_one(window: Hwnd) -> bool {
    let is = |id: i32, class: &str| window.dialog_item(id).is_some_and(|part| part.class_name() == class);
    is(OPEN_NAME, "ComboBoxEx32")
        && is(OPEN_KINDS, "ComboBox")
        && is(PLACES, "ComboBox")
        && is(OVER_FILES, "Static")
        && is(FILES_MARK, "ListBox")
}

/// What the dialog box `window` asks for, told by what Windows writes in it once it is seen. `None` where it says
/// something else there: its program wrote words of its own, or runs in another language than this process.
fn asks(window: Hwnd) -> Option<Asks> {
    let [save_in, save, open] = own_words();
    let says = |id: i32, words: &Option<String>| {
        let written = window.dialog_item(id).map(text_of).unwrap_or_default();
        words.as_ref().is_some_and(|words| written == words.as_str())
    };
    if says(OVER_FILES, save_in) || says(IDOK.0, save) {
        Some(Asks::Save)
    } else if says(IDOK.0, open) {
        Some(Asks::Open)
    } else {
        None
    }
}

/// An Open or Save As dialog of the older look that is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OldDialog {
    window: Hwnd,
    asks: Asks,
    /// The edit field for the name.
    name: Hwnd,
    /// The list of the kinds of file. It has no lines when the program gave none.
    kinds: Hwnd,
}

impl OldDialog {
    /// The dialog at `window`. `None` for any other window, for a dialog that isn't shown yet, for one that doesn't say
    /// in Windows' own words whether it opens or saves, and for one whose program took its name box or its first button
    /// from sight, as one does that has something else stand for them.
    #[must_use]
    pub fn at(window: Hwnd) -> Option<Self> {
        if super::look(window) != super::Look::OldDialog || !window.is_visible() {
            return None;
        }
        let name = window
            .dialog_item(OPEN_NAME)?
            .first_child_of_class("ComboBox")?
            .first_child_of_class("Edit")?;
        if !name.is_visible() || !window.dialog_item(IDOK.0)?.is_visible() {
            return None;
        }
        Some(Self {
            window,
            asks: asks(window)?,
            name,
            kinds: window.dialog_item(OPEN_KINDS)?,
        })
    }

    /// The dialog's window.
    #[must_use]
    pub fn window(&self) -> Hwnd {
        self.window
    }

    /// What it asks for: files that exist, or where to save one.
    #[must_use]
    pub fn asks(&self) -> Asks {
        self.asks
    }

    /// Its title. Empty when its program doesn't answer.
    #[must_use]
    pub fn title(&self) -> OsString {
        text_of(self.window)
    }

    /// What its first button says, such as `&Save`, with the mark of the letter for the keyboard. Empty when its program
    /// doesn't answer.
    #[must_use]
    pub fn button(&self) -> OsString {
        self.window.dialog_item(IDOK.0).map(text_of).unwrap_or_default()
    }

    /// What its name box holds.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn name(&self) -> Result<OsString, CallError> {
        self.name.text_within(crate::window::LONGEST_TEXT, super::ANSWER)
    }

    /// Types `name` over what its name box holds, as by hand.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn set_name(&self, name: &OsStr) -> Result<(), CallError> {
        type_over(self.name, name)
    }

    /// The kinds of file it offers, as its list says them. None when the program gave none.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn kinds(&self) -> Result<Vec<OsString>, CallError> {
        lines(self.kinds)
    }

    /// The kind of file chosen, counted from zero. `None` when the program gave no kinds.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn kind(&self) -> Result<Option<usize>, CallError> {
        chosen(self.kinds)
    }

    /// Chooses the kind of file `index`. The dialog then shows the files of that kind, and gives the name its extension
    /// where its program has it add one.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn choose_kind(&self, index: usize) -> Result<(), CallError> {
        choose(self.kinds, index)
    }

    /// Whether more than one file can be chosen, as the list of its files says. `None` while it has no list yet.
    #[must_use]
    pub fn takes_several(&self) -> Option<bool> {
        let list = self.window.dialog_item(FILES)?.first_child_of_class("SysListView32")?;
        Some(style_of(list) & ONE_ONLY == 0)
    }

    /// What its list of places calls the folder it shows, such as `Documents`. Empty when its program doesn't answer.
    #[must_use]
    pub fn place(&self) -> OsString {
        self.window.dialog_item(PLACES).map(text_of).unwrap_or_default()
    }

    /// Where the folder it shows is, told by what its list of places calls that one and the ones it is in. `None` for
    /// a place that is no folder on a disk, such as This PC, and when its program doesn't answer. COM should be
    /// initialized on the calling thread.
    #[must_use]
    pub fn folder(&self) -> Option<PathBuf> {
        let places = self.window.dialog_item(PLACES)?;
        let shown = chosen(places).ok()??;
        // What comes after the folder in the list is in it, or beside it.
        let down_to = lines(places).ok()?;
        led_to(down_to.get(..=shown)?)
    }

    /// The controls that the program put in the dialog, in the dialog's order, and after them the ones Windows has
    /// there because the program asked for them. None when there are none.
    #[must_use]
    pub fn controls(&self) -> Vec<Group> {
        let theirs = self.window.first_child_of_class(DIALOG_BOX);
        let mut groups = theirs.map(of_program).unwrap_or_default();
        let asked_for = ASKED_FOR
            .iter()
            .filter_map(|&id| self.window.dialog_item(id))
            .filter(|part| part.is_visible())
            .filter_map(control);
        groups.extend(asked_for.map(alone));
        groups
    }

    /// Presses its first button, such as Save. The dialog may then close, ask something ([`question`](Self::question))
    /// or go to the folder that was named.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or Windows won't send the press.
    pub fn accept(&self) -> Result<(), CallError> {
        press_button(self.window, IDOK.0)
    }

    /// Presses its Cancel.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or Windows won't send the press.
    pub fn cancel(&self) -> Result<(), CallError> {
        press_button(self.window, IDCANCEL.0)
    }

    /// The box in which the dialog, or its program, asks or says something now, in front of the dialog.
    #[must_use]
    pub fn question(&self) -> Option<Question> {
        question_of(self.window)
    }
}

/// What a window in the part that a program laid out is to the person who uses the dialog.
enum Part {
    /// Words, which say what the control after them is for.
    Words(Control),
    /// One of the options of which one is on. A run of them `begins` with one that says so.
    Option {
        choice: Choice,
        begins: bool,
        enabled: bool,
    },
    /// Any other control.
    Control(Control),
}

/// What `window` is. `None` for one that shows nothing: it isn't seen, only frames the others, or has gone.
fn part(window: Hwnd) -> Option<Part> {
    if !window.is_visible() || window.control_id() == WINDOWS_PART {
        return None;
    }
    let style = style_of(window);
    let enabled = window.is_enabled();
    let other = || {
        Some(Part::Control(Control {
            window,
            kind: ControlKind::Other,
            enabled,
        }))
    };
    let as_it_is = || control(window).map(Part::Control);
    let words = || {
        let words = text_of(window);
        let said = !words.is_empty();
        said.then_some(Part::Words(Control {
            window,
            kind: ControlKind::Words(words),
            enabled,
        }))
    };
    match window.class_name().to_str()? {
        // By the kind of button (`BS_TYPEMASK`).
        "Button" => match style & 0xF {
            // One to press and a box to tick: `BS_PUSHBUTTON`, `BS_DEFPUSHBUTTON`, `BS_CHECKBOX`, `BS_AUTOCHECKBOX`,
            // `BS_3STATE` and `BS_AUTO3STATE`.
            0..=3 | 5 | 6 => as_it_is(),
            // `BS_RADIOBUTTON` and `BS_AUTORADIOBUTTON`.
            4 | 9 => Some(Part::Option {
                choice: Choice {
                    window,
                    label: text_of(window),
                    on: is_on(window),
                },
                begins: style & RUN_BEGINS != 0,
                enabled,
            }),
            // A frame around others, with what they are for written into it (`BS_GROUPBOX`).
            7 => words(),
            // One that its program draws, and the kinds that came later.
            _ => other(),
        },
        // By the kind of static (`SS_TYPEMASK`).
        "Static" => match style & 0x1F {
            // Text: `SS_LEFT`, `SS_CENTER`, `SS_RIGHT`, `SS_SIMPLE` and `SS_LEFTNOWORDWRAP`.
            0..=2 | 11 | 12 => words(),
            // A picture, or what the program draws itself, as a preview is: `SS_ICON`, `SS_OWNERDRAW`, `SS_BITMAP` and
            // `SS_ENHMETAFILE`.
            3 | 13..=15 => other(),
            // Frames and lines.
            _ => None,
        },
        "ComboBox" => {
            // A list alone, with no box to type in (`CBS_DROPDOWNLIST`).
            let listed = style & 0x3 == 0x3;
            // One that its program draws (`CBS_OWNERDRAWFIXED`, `CBS_OWNERDRAWVARIABLE`) has text in its lines only with
            // `CBS_HASSTRINGS`.
            let read = style & 0x30 == 0 || style & 0x200 != 0;
            if listed && read { as_it_is() } else { other() }
        }
        // A field of several lines, and one that hides what is typed (`ES_MULTILINE`, `ES_PASSWORD`).
        "Edit" if style & 0x24 != 0 => other(),
        // A field that can't be typed into shows something (`ES_READONLY`).
        "Edit" if style & 0x800 != 0 => words(),
        "Edit" => as_it_is(),
        _ => other(),
    }
}

/// A group that is `control` alone, with no name.
fn alone(control: Control) -> Group {
    Group {
        name: OsString::new(),
        controls: vec![control],
    }
}

/// The controls in the part `theirs` of a dialog, which its program laid out, in its order. Each is a group of its own. A
/// list, a field and a run of options say nothing of what they are for, so the words before one are its group's name.
fn of_program(theirs: Hwnd) -> Vec<Group> {
    let mut parts = Vec::new();
    theirs.each_child(|child| {
        // What is inside a control is that control's own.
        if child.parent() == Some(theirs) {
            parts.extend(part(child));
        }
        if parts.len() < MOST_PARTS {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    let said = |words: Option<Control>| match words.map(|words| words.kind) {
        Some(ControlKind::Words(said)) => said,
        _ => OsString::new(),
    };
    let mut groups: Vec<Group> = Vec::new();
    // The words that may name the control after them, and whether the last group is a run of options that goes on.
    let mut words: Option<Control> = None;
    let mut run = false;
    for part in parts {
        match part {
            Part::Words(control) => {
                groups.extend(words.replace(control).map(alone));
                run = false;
            }
            Part::Option {
                choice,
                begins,
                enabled,
            } => {
                let last = groups.last_mut().and_then(|group| group.controls.last_mut());
                if let Some(Control {
                    kind: ControlKind::Options(choices),
                    enabled: all,
                    ..
                }) = last.filter(|_| run && !begins)
                {
                    choices.push(choice);
                    // One that can't be chosen now is pressed all the same by a press that is sent to it.
                    *all &= enabled;
                } else {
                    groups.push(Group {
                        name: said(words.take()),
                        controls: vec![Control {
                            window: choice.window,
                            kind: ControlKind::Options(vec![choice]),
                            enabled,
                        }],
                    });
                }
                run = true;
            }
            Part::Control(control) => {
                if matches!(control.kind, ControlKind::List { .. } | ControlKind::Field { .. }) {
                    groups.push(Group {
                        name: said(words.take()),
                        controls: vec![control],
                    });
                } else {
                    groups.extend(words.take().map(alone));
                    groups.push(alone(control));
                }
                run = false;
            }
        }
    }
    groups.extend(words.map(alone));
    groups
}
