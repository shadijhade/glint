//! Another program's Open, Save As or folder dialog, from outside: told by the windows in it, read, and answered through
//! its own controls, as by hand. Nothing is loaded into the program, so this does for every one that doesn't run with
//! more rights.
//!
//! The look that Windows has given these dialogs since Vista is told here. An Open or Save As dialog that its program
//! listens in on, or put controls of its own in, has the look before it, and is told and answered in its own way
//! ([`OldDialog`]), as is the folder dialog from before Vista, which is a tree of folders ([`TreeDialog`]).

use crate::dialogs::is_dialog_box;
use crate::error::{CallError, Named};
use crate::window::{Hwnd, each_top_level};
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStringExt;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::REG_DWORD;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationSelectionPattern, IUIAutomationTreeWalker,
    UIA_SelectionPatternId,
};
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETLIMITTEXT, EM_SETSEL, TDM_CLICK_BUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_CLICK, BM_GETCHECK, CB_GETCOUNT, CB_GETCURSEL, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_SETCURSEL, CBN_SELCHANGE,
    CBN_SELENDOK, GWL_STYLE, GetWindowLongPtrW, IDCANCEL, IDNO, IDOK, IDYES, PostMessageW, WM_COMMAND,
};
use windows::core::{BSTR, create_instance};

/// How long a program has to answer a question about its dialog.
const ANSWER: Duration = Duration::from_secs(1);
/// The most lines read from one of a dialog's drop-down lists.
const MOST_LINES: usize = 500;
/// The most units of a line or a label read.
const LONGEST_LINE: usize = 1024;
/// The most things looked at in one part of a dialog.
const MOST_PARTS: usize = 200;

/// The class of the part of a dialog that holds its folder view, which no other dialog box has.
const VIEW: &str = "DUIViewWndClassName";
/// The class of the window around each control that a dialog has beside its folder view.
const SINK: &str = "FloatNotifySink";
/// The number of the box a file to open is named in.
const OPEN_NAME: i32 = 0x47C;
/// The number of the list of the kinds of file to open.
const OPEN_KINDS: i32 = 0x470;
/// The number of the box a folder is named in.
const FOLDER_NAME: i32 = 0x480;
/// The number of the toolbar that says which folder the dialog shows.
const ADDRESS: i32 = 0x3E9;

/// What a window is, as far as it can be told yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Not a dialog box.
    Other,
    /// A dialog box with nothing in it that tells, as one has that isn't laid out yet.
    Untold,
    /// An Open, Save As or folder dialog.
    FileDialog,
    /// A Browse For Folder dialog, which has a tree of folders, and a box to name one in ([`TreeDialog`]).
    TreeDialog,
    /// An Open or Save As dialog with the look from before Vista ([`OldDialog`]).
    OldDialog,
}

/// Looks whether `window` is an Open, Save As or folder dialog. That can be told before the dialog is laid out, and so
/// before it is seen.
#[must_use]
pub fn look(window: Hwnd) -> Look {
    if !is_dialog_box(window) {
        return Look::Other;
    }
    let mut found = Look::Untold;
    window.each_child(|child| {
        if child.class_name() != VIEW {
            return ControlFlow::Continue(());
        }
        found = Look::FileDialog;
        ControlFlow::Break(())
    });
    if found != Look::Untold {
        return found;
    }
    if tree::is_one(window) {
        Look::TreeDialog
    } else if old::is_one(window) {
        Look::OldDialog
    } else {
        Look::Untold
    }
}

/// Whether Windows hides the extensions of the types of file it knows, as it does unless told not to. An Open or Save
/// As dialog then shows a name without the extension its program gave it, and has that one in mind for as long as
/// nothing is typed into its name box: typed over, the same name is saved without it.
#[must_use]
pub fn hides_extensions() -> bool {
    /// Where File Explorer keeps its settings. Asked of the registry, since `SHGetSettings` would be one more thing
    /// that Windows has to find in shell32 before it starts Glint.
    const SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    let hides = crate::registry::get(SETTINGS, "HideFileExt");
    // They are hidden until the setting says zero.
    !hides.is_some_and(|hides| hides.kind == REG_DWORD && hides.data.iter().all(|&byte| byte == 0))
}

/// What a dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    /// Files that exist.
    Open,
    /// A folder that exists.
    Folder,
    /// Where to save a file.
    Save,
}

/// An Open, Save As or folder dialog that is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileDialog {
    window: Hwnd,
    asks: Asks,
    /// The edit field for the name.
    name: Hwnd,
    /// The list of the kinds of file. It has no lines when the program gave none.
    kinds: Option<Hwnd>,
    /// The program put controls of its own in it.
    has_controls: bool,
}

/// A window in a dialog.
struct Part {
    window: Hwnd,
    class: OsString,
    parent: Option<Hwnd>,
}

impl FileDialog {
    /// The dialog at `window`. `None` for any other window, and for a dialog that isn't laid out and shown yet.
    #[must_use]
    pub fn at(window: Hwnd) -> Option<Self> {
        if look(window) != Look::FileDialog || !window.is_visible() {
            return None;
        }
        let mut parts: Vec<Part> = Vec::new();
        window.each_child(|child| {
            parts.push(Part {
                window: child,
                class: child.class_name(),
                parent: child.parent(),
            });
            ControlFlow::Continue(())
        });
        let (asks, name) = parts
            .iter()
            .filter(|part| part.class == "Edit" && part.window.is_visible())
            .find_map(|part| Some((name_box_of(window, part)?, part.window)))?;
        let sinks: Vec<Hwnd> = parts
            .iter()
            .filter(|part| part.class == SINK && part.window.is_visible())
            .map(|part| part.window)
            .collect();
        let mut own = sinks.len();
        let kinds = match asks {
            Asks::Open => window.dialog_item(OPEN_KINDS),
            Asks::Folder => None,
            Asks::Save => {
                // The name's box comes first, and the list of kinds after it, each in a window of its own. They go up to
                // the box and then the window around it.
                let around_name = name.parent().and_then(Hwnd::parent);
                let mut after = sinks
                    .iter()
                    .copied()
                    .skip_while(|&sink| Some(sink) != around_name)
                    .skip(1);
                let kinds = after.next().and_then(|sink| sink.first_child_of_class("ComboBox"));
                own = after.count();
                kinds
            }
        };
        Some(Self {
            window,
            asks,
            name,
            kinds,
            has_controls: own > 0,
        })
    }

    /// The dialog's window.
    #[must_use]
    pub fn window(&self) -> Hwnd {
        self.window
    }

    /// What it asks for.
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
        self.name.text_within(crate::window::LONGEST_TEXT, ANSWER)
    }

    /// Types `name` over what its name box holds, as by hand: the dialog takes what is typed for the answer, and not
    /// what is put there some other way right after the kind of file was changed.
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
        self.kinds.map_or_else(|| Ok(Vec::new()), lines)
    }

    /// The kind of file chosen, counted from zero. `None` when the program gave no kinds.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn kind(&self) -> Result<Option<usize>, CallError> {
        self.kinds.map_or(Ok(None), chosen)
    }

    /// Chooses the kind of file `index`. The dialog then shows the files of that kind and gives the name its extension.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn choose_kind(&self, index: usize) -> Result<(), CallError> {
        self.kinds.map_or(Ok(()), |kinds| choose(kinds, index))
    }

    /// What its address bar calls itself, such as `Address: D:\Work`. `None` while the bar isn't there.
    #[must_use]
    pub fn address(&self) -> Option<OsString> {
        let mut bar = None;
        self.window.each_child(|child| {
            if child.control_id() != ADDRESS || child.class_name() != "ToolbarWindow32" {
                return ControlFlow::Continue(());
            }
            bar = Some(child);
            ControlFlow::Break(())
        });
        bar?.text_within(crate::window::LONGEST_TEXT, ANSWER).ok()
    }

    /// Whether more than one file can be chosen, as its list of files says.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn takes_several(&self) -> Result<bool, CallError> {
        let mut list = None;
        self.window.each_child(|child| {
            let in_view = || {
                child
                    .parent()
                    .is_some_and(|parent| parent.class_name() == "SHELLDLL_DefView")
            };
            if child.class_name() != "DirectUIHWND" || !in_view() {
                return ControlFlow::Continue(());
            }
            list = Some(child);
            ControlFlow::Break(())
        });
        let Some(list) = list else { return Ok(false) };
        let list = Reader::new()?.at(list)?;
        // SAFETY: a method of the element read above.
        let pattern: IUIAutomationSelectionPattern = unsafe { list.GetCurrentPatternAs(UIA_SelectionPatternId) }
            .named("IUIAutomationElement::GetCurrentPatternAs")?;
        // SAFETY: a method of the pattern the element gave.
        let several = unsafe { pattern.CurrentCanSelectMultiple() }
            .named("IUIAutomationSelectionPattern::CurrentCanSelectMultiple")?;
        Ok(several.as_bool())
    }

    /// The controls that the program put in the dialog, in the dialog's order and by the groups the program made. None
    /// when there are none.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn controls(&self) -> Result<Vec<Group>, CallError> {
        if !self.has_controls {
            return Ok(Vec::new());
        }
        let Some(view) = self
            .window
            .first_child_of_class(VIEW)
            .and_then(|view| view.first_child_of_class("DirectUIHWND"))
        else {
            return Ok(Vec::new());
        };
        let reader = Reader::new()?;
        // They are drawn below the folder view, in the part that holds both.
        let theirs = ["FolderLayoutContainer", "AppControlsModuleInner"]
            .iter()
            .try_fold(reader.at(view)?, |part, id| reader.child(&part, id));
        let Some(theirs) = theirs else { return Ok(Vec::new()) };
        let mut groups = Vec::new();
        for part in reader.children(&theirs) {
            let (name, controls) = match window_of(&part) {
                Some(window) => (OsString::new(), control(window).into_iter().collect()),
                // A group is drawn, and the controls in it have windows.
                None => (
                    name_of(&part),
                    reader
                        .children(&part)
                        .iter()
                        .filter_map(|part| control(window_of(part)?))
                        .collect::<Vec<_>>(),
                ),
            };
            if !controls.is_empty() {
                groups.push(Group { name, controls });
            }
        }
        Ok(groups)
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

    /// The box in which the dialog, or its program, asks or says something now, in front of the dialog. There is one a
    /// moment before it is seen ([`Question::is_shown`]).
    #[must_use]
    pub fn question(&self) -> Option<Question> {
        question_of(self.window)
    }
}

/// The box in front of the dialog at `dialog`, in which it or its program asks or says something now.
fn question_of(dialog: Hwnd) -> Option<Question> {
    let mut found = None;
    each_top_level(|window| {
        if window.owner() != Some(dialog) || !is_dialog_box(window) {
            return ControlFlow::Continue(());
        }
        found = Some(Question(window));
        ControlFlow::Break(())
    });
    found
}

/// What the edit field `part` of the dialog `dialog` names, when it is the name box.
fn name_box_of(dialog: Hwnd, part: &Part) -> Option<Asks> {
    let parent = part.parent?;
    if parent == dialog {
        return (part.window.control_id() == FOLDER_NAME).then_some(Asks::Folder);
    }
    if parent.class_name() != "ComboBox" {
        return None;
    }
    let around = parent.parent()?;
    if around.class_name() == SINK {
        return Some(Asks::Save);
    }
    (around.parent() == Some(dialog) && around.control_id() == OPEN_NAME).then_some(Asks::Open)
}

/// The controls of a program that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// What the program wrote before them. Empty for a control that is in no group.
    pub name: OsString,
    /// The controls, at least one.
    pub controls: Vec<Control>,
}

/// A control that a program put in its dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// Its window.
    pub window: Hwnd,
    /// What kind of control it is, and how it stands.
    pub kind: ControlKind,
    /// Whether it can be used now.
    pub enabled: bool,
}

/// The kinds of control a program can put in its dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// A box to tick.
    Check {
        /// What is written beside it.
        label: OsString,
        /// Whether it is ticked.
        on: bool,
    },
    /// A button.
    Button {
        /// What is written on it.
        label: OsString,
    },
    /// A list to choose one line of.
    List {
        /// The lines.
        lines: Vec<OsString>,
        /// The line chosen, counted from zero.
        chosen: Option<usize>,
    },
    /// Buttons of which one is on.
    Options(Vec<Choice>),
    /// A field for text.
    Field {
        /// What it holds.
        text: OsString,
    },
    /// Words of the program.
    Words(OsString),
    /// Anything else, such as a menu, which only the dialog itself can show.
    Other,
}

/// One of the buttons of which one is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Its window.
    pub window: Hwnd,
    /// What is written beside it.
    pub label: OsString,
    /// Whether it is the one that is on.
    pub on: bool,
}

/// The control at `window`. `None` once it has gone.
fn control(window: Hwnd) -> Option<Control> {
    /// The kinds of button (`BS_TYPEMASK`) that are ticked: `BS_CHECKBOX`, `BS_AUTOCHECKBOX`, `BS_3STATE` and
    /// `BS_AUTO3STATE`.
    const TICKED: [isize; 4] = [2, 3, 5, 6];
    let kind = match window.class_name().to_str()? {
        "Button" => {
            let label = text_of(window);
            if TICKED.contains(&(style_of(window) & 0xF)) {
                ControlKind::Check {
                    label,
                    on: is_on(window),
                }
            } else {
                ControlKind::Button { label }
            }
        }
        "ComboBox" => ControlKind::List {
            lines: lines(window).ok()?,
            chosen: chosen(window).ok()?,
        },
        "Edit" => ControlKind::Field { text: text_of(window) },
        "Static" => ControlKind::Words(text_of(window)),
        "RadioButtonList" => {
            let mut options = Vec::new();
            window.each_child(|option| {
                options.push(Choice {
                    window: option,
                    label: text_of(option),
                    on: is_on(option),
                });
                if options.len() < MOST_PARTS {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            });
            ControlKind::Options(options)
        }
        "" => return None,
        _ => ControlKind::Other,
    };
    Some(Control {
        window,
        kind,
        enabled: window.is_enabled(),
    })
}

/// Presses the button, the box to tick or the option at `button`, without waiting for what its program does.
///
/// # Errors
///
/// When it has gone, or Windows won't send the press.
pub fn press(button: Hwnd) -> Result<(), CallError> {
    // SAFETY: Windows checks the handle, and the message carries nothing.
    unsafe { PostMessageW(Some(button.get()), BM_CLICK, WPARAM(0), LPARAM(0)) }.named("PostMessageW")
}

/// Chooses the line `index` of the drop-down list `list`, and tells the window it is in, as a pick by hand does.
///
/// # Errors
///
/// When the list has gone, or its program doesn't answer.
pub fn choose(list: Hwnd, index: usize) -> Result<(), CallError> {
    ask(list, CB_SETCURSEL, index, 0)?;
    let Some(around) = list.parent() else { return Ok(()) };
    let id = usize::from(u16::try_from(list.control_id() & 0xFFFF).unwrap_or(0));
    // Windows' dialogs go by the first, and a program's own code by the second.
    for what in [CBN_SELENDOK, CBN_SELCHANGE] {
        let what = usize::try_from(what).unwrap_or(0);
        ask(around, WM_COMMAND, (what << 16) | id, list.raw())?;
    }
    Ok(())
}

/// Writes `text` into the program's own field `field`.
///
/// # Errors
///
/// When the field has gone, or its program doesn't answer.
pub fn write(field: Hwnd, text: &OsStr) -> Result<(), CallError> {
    field.set_text_within(text, ANSWER)
}

/// A box in front of a dialog, in which the dialog or its program asks or says something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question(Hwnd);

impl Question {
    /// The box's window.
    #[must_use]
    pub fn window(self) -> Hwnd {
        self.0
    }

    /// Whether it is on the screen yet.
    #[must_use]
    pub fn is_shown(self) -> bool {
        self.0.is_visible()
    }

    /// Whether it is answered with Yes or No, as Windows' question whether a file is to be replaced.
    #[must_use]
    pub fn is_yes_or_no(self) -> bool {
        let Ok(reader) = Reader::new() else { return false };
        // A message box of the program has its buttons in itself, and none of the names asked for here.
        let Some(root) = self
            .0
            .first_child_of_class("DirectUIHWND")
            .and_then(|page| reader.at(page).ok())
        else {
            return false;
        };
        let ids: Vec<BSTR> = reader.children(&root).iter().map(id_of).collect();
        [IDYES, IDNO]
            .iter()
            .all(|button| ids.iter().any(|id| *id == format!("CommandButton_{}", button.0)))
    }

    /// Answers it with Yes or No, which closes it.
    ///
    /// # Errors
    ///
    /// When the box has gone, or its program doesn't answer.
    pub fn answer(self, yes: bool) -> Result<(), CallError> {
        let button = if yes { IDYES } else { IDNO };
        ask(
            self.0,
            TDM_CLICK_BUTTON.0.cast_unsigned(),
            usize::try_from(button.0).unwrap_or(0),
            0,
        )
        .map(|_| ())
    }
}

/// Sends `window` a message that carries only numbers, and gives its answer.
///
/// # Errors
///
/// When the window has gone, or its program doesn't answer.
fn ask(window: Hwnd, message: u32, wparam: usize, lparam: isize) -> Result<usize, CallError> {
    // SAFETY: the messages of this module that come through here carry numbers and window handles, and no pointer.
    unsafe { window.send_within(message, WPARAM(wparam), LPARAM(lparam), ANSWER) }
}

/// Presses the button `id` of the dialog box `dialog`, without waiting for what it does.
///
/// # Errors
///
/// When the dialog has gone, or Windows won't send the press.
fn press_button(dialog: Hwnd, id: i32) -> Result<(), CallError> {
    let button = dialog.dialog_item(id).map_or(0, Hwnd::raw);
    let id = WPARAM(usize::try_from(id).unwrap_or(0));
    // SAFETY: Windows checks the handle, and the message carries a number and a window handle.
    unsafe { PostMessageW(Some(dialog.get()), WM_COMMAND, id, LPARAM(button)) }.named("PostMessageW")
}

/// The text of `window`, such as what is written on a button. Empty when its program doesn't answer.
fn text_of(window: Hwnd) -> OsString {
    window.text_within(LONGEST_LINE, ANSWER).unwrap_or_default()
}

/// The style of `window`, in which the kind of a control is. Nothing for a window that has gone.
fn style_of(window: Hwnd) -> isize {
    // SAFETY: Windows checks the handle, and the index is a number.
    unsafe { GetWindowLongPtrW(window.get(), GWL_STYLE) }
}

/// Types `text` over what the edit field `field` of a dialog holds, as by hand.
///
/// # Errors
///
/// When the field has gone, or its program doesn't answer.
fn type_over(field: Hwnd, text: &OsStr) -> Result<(), CallError> {
    // The box takes no more than the 259 units of a path from the keyboard, which the names of a few files are past.
    ask(field, EM_SETLIMITTEXT, 0, 0)?;
    ask(field, EM_SETSEL, 0, -1)?;
    // SAFETY: the message takes a text that ends in a zero, which the window reads, and a flag: the typing can be
    // undone.
    unsafe { field.send_text_within(EM_REPLACESEL, WPARAM(1), text, ANSWER) }
}

/// Whether the box to tick or the option at `button` is on.
fn is_on(button: Hwnd) -> bool {
    ask(button, BM_GETCHECK, 0, 0).is_ok_and(|state| state == 1)
}

/// The line chosen in the drop-down list `list`, counted from zero.
///
/// # Errors
///
/// When the list has gone, or its program doesn't answer.
fn chosen(list: Hwnd) -> Result<Option<usize>, CallError> {
    // `CB_ERR`, for none, is -1 in 32 bits or in 64.
    ask(list, CB_GETCURSEL, 0, 0).map(|line| Some(line).filter(|&line| line < MOST_LINES))
}

/// The lines of the drop-down list `list`.
///
/// # Errors
///
/// When the list has gone, or its program doesn't answer.
fn lines(list: Hwnd) -> Result<Vec<OsString>, CallError> {
    let count = ask(list, CB_GETCOUNT, 0, 0)?.min(MOST_LINES);
    (0..count).map(|line| line_of(list, line)).collect()
}

/// The line `line` of the drop-down list `list`.
///
/// # Errors
///
/// When the list has gone, or its program doesn't answer.
fn line_of(list: Hwnd, line: usize) -> Result<OsString, CallError> {
    // `CB_ERR`, for a line that has gone since they were counted, is far past any length.
    let length = ask(list, CB_GETLBTEXTLEN, line, 0)?;
    if length > crate::window::LONGEST_TEXT {
        return Ok(OsString::new());
    }
    // A program can change the line between the two messages, so there is room for a longer one.
    let mut text = vec![0u16; length.max(LONGEST_LINE) + 1];
    let pointer = LPARAM(text.as_mut_ptr() as isize);
    // SAFETY: the buffer has room for the line's length with its zero, and is kept below while the window may still
    // write to it.
    match unsafe { list.send_within(CB_GETLBTEXT, WPARAM(line), pointer, ANSWER) } {
        Ok(copied) => {
            text.truncate(if copied < text.len() { copied } else { 0 });
            Ok(OsString::from_wide(&text))
        }
        Err(error) => {
            // A window of this process that answers late still writes to the buffer, so then it is never freed.
            if list.process_id() == std::process::id() {
                std::mem::forget(text);
            }
            Err(error)
        }
    }
}

/// Reads what another program's windows say to assistive technology, where they have no windows for it.
struct Reader {
    automation: IUIAutomation2,
    walker: IUIAutomationTreeWalker,
}

impl Reader {
    /// # Errors
    ///
    /// When Windows can't start reading.
    fn new() -> Result<Self, CallError> {
        crate::com::mta();
        let automation: IUIAutomation2 = create_instance(&CUIAutomation8).named("CoCreateInstance")?;
        let answer = u32::try_from(ANSWER.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: methods of the reader made above, given numbers.
        unsafe {
            automation
                .SetConnectionTimeout(answer)
                .named("IUIAutomation2::SetConnectionTimeout")?;
            automation
                .SetTransactionTimeout(answer)
                .named("IUIAutomation2::SetTransactionTimeout")?;
        }
        // SAFETY: as above.
        let walker = unsafe { automation.RawViewWalker() }.named("IUIAutomation::RawViewWalker")?;
        Ok(Self { automation, walker })
    }

    /// What `window` says.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    fn at(&self, window: Hwnd) -> Result<IUIAutomationElement, CallError> {
        // SAFETY: a method of the reader this holds. Windows checks the handle.
        unsafe { self.automation.ElementFromHandle(window.get()) }.named("IUIAutomation::ElementFromHandle")
    }

    /// The parts right below `of`, as many as answer.
    fn children(&self, of: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        // SAFETY: methods of the walker this holds, given the elements it and the reader gave. Past the last part they
        // fail, as they give no element then.
        let first = unsafe { self.walker.GetFirstChildElement(of) }.ok();
        std::iter::successors(first, |part| {
            // SAFETY: as above.
            unsafe { self.walker.GetNextSiblingElement(part) }.ok()
        })
        .take(MOST_PARTS)
        .collect()
    }

    /// The part right below `of` that the program calls `id`.
    fn child(&self, of: &IUIAutomationElement, id: &str) -> Option<IUIAutomationElement> {
        self.children(of).into_iter().find(|part| id_of(part) == id)
    }
}

/// What the program calls `part`, for other programs to find it. Empty when the program doesn't answer.
fn id_of(part: &IUIAutomationElement) -> BSTR {
    // SAFETY: a method of an element the reader gave.
    unsafe { part.CurrentAutomationId() }.unwrap_or_default()
}

/// What `part` is called for people. Empty when the program doesn't answer.
fn name_of(part: &IUIAutomationElement) -> OsString {
    // SAFETY: a method of an element the reader gave.
    let name = unsafe { part.CurrentName() }.unwrap_or_default();
    OsString::from_wide(&name)
}

/// The window of `part`, when it has one of its own.
fn window_of(part: &IUIAutomationElement) -> Option<Hwnd> {
    // SAFETY: a method of an element the reader gave.
    let window = unsafe { part.CurrentNativeWindowHandle() }.ok()?;
    (!window.0.is_null()).then(|| window.into())
}

mod old;
mod places;
mod tree;

pub use old::OldDialog;
pub use tree::{Root, TreeDialog};

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
