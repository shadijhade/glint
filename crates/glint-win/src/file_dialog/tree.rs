//! Another program's Browse For Folder dialog, the one with a tree of folders that Windows had before Vista and still
//! shows to the programs that ask for it. From outside, as the dialogs since Vista are: told by the windows in it, and
//! answered through its own box, as by hand.
//!
//! The dialog takes the whole path of a folder that is typed into its box, once its button is pressed. One of the newer
//! make has that box even where its program asked for none: nobody sees it then, and the dialog reads it all the same.
//! One of the older make has it only where the program asked for it, and without it there is nothing to type into, so
//! that one is no [`TreeDialog`] and stays Windows'.
//!
//! What it can't find it doesn't refuse: one of the newer make then answers its program with whatever its tree has
//! selected, and one of the older make with nothing, as if it were cancelled. So nothing is typed into it but a folder
//! that is there ([`TreeDialog::takes`]), and nothing at all where its program has the tree begin at a place of its own,
//! in which alone a folder is looked up ([`TreeDialog::root`]).

use super::{ANSWER, Control, ControlKind, Question, Reader, ask, press_button, question_of, text_of};
use crate::error::{CallError, Named};
use crate::shell::ShellItem;
use crate::window::Hwnd;
use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Foundation::WPARAM;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomationLegacyIAccessiblePattern, TreeScope_Children, UIA_LegacyIAccessiblePatternId, UIA_NamePropertyId,
};
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETSEL};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};
use windows::core::BSTR;

/// The class of the part of a dialog of the newer make that holds its tree, which no other dialog box has.
const AROUND_TREE: &str = "SHBrowseForFolder ShellNameSpace Control";
/// The class of the tree.
const TREE: &str = "SysTreeView32";
/// The number of the tree in a dialog of the older make.
const OLD_TREE: i32 = 0x3741;
/// The number of the line that the program wrote over the tree.
const WORDS: i32 = 0x3742;
/// The number of the box a folder is named in.
const NAME: i32 = 0x3744;
/// The most units of a path that the dialog reads from its box, with the zero at their end (`MAX_PATH`).
const LONGEST_PATH: usize = 260;
/// The desktop, as the shell parses it.
const DESKTOP: &str = "shell:Desktop";
/// This PC, as the shell parses it.
const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
/// The network, as the shell parses it.
const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";
/// The libraries, as the shell parses them.
const LIBRARIES: &str = "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}";

/// Where the tree of a Browse For Folder dialog begins: as far up as its program lets one go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// At the desktop: every folder there is, those on other computers too.
    Desktop,
    /// At This PC: the drives, and the folders on them.
    ThisPc,
}

/// The drive Windows is on, which This PC always has.
fn windows_drive() -> PathBuf {
    let mut drive = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
    drive.push("\\");
    drive.into()
}

/// Whether `folder` is named by a whole path from its drive, or from its share where the tree that begins at `root` has
/// other computers.
pub(super) fn is_named_whole(root: Root, folder: &Path) -> bool {
    let Some(Component::Prefix(from)) = folder.components().next() else {
        return false;
    };
    let reached = match from.kind() {
        Prefix::Disk(_) => true,
        // Other computers are beside This PC, not in it.
        Prefix::UNC(..) => root == Root::Desktop,
        _ => false,
    };
    reached && folder.is_absolute()
}

/// Whether the dialog box `window` is a Browse For Folder dialog that has a box to name a folder in.
pub(super) fn is_one(window: Hwnd) -> bool {
    let is = |id: i32, class: &str| window.dialog_item(id).is_some_and(|part| part.class_name() == class);
    is(NAME, "Edit") && is(WORDS, "Static") && tree_of(window).is_some()
}

/// The tree of folders in the dialog box `window`.
fn tree_of(window: Hwnd) -> Option<Hwnd> {
    let old = window.dialog_item(OLD_TREE).filter(|tree| tree.class_name() == TREE);
    old.or_else(|| window.first_child_of_class(AROUND_TREE)?.first_child_of_class(TREE))
}

/// A Browse For Folder dialog that is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeDialog {
    window: Hwnd,
    /// The edit field for the folder, which can be hidden.
    name: Hwnd,
    tree: Hwnd,
}

impl TreeDialog {
    /// The dialog at `window`. `None` for any other window, and for a dialog that isn't shown yet.
    #[must_use]
    pub fn at(window: Hwnd) -> Option<Self> {
        if super::look(window) != super::Look::TreeDialog || !window.is_visible() {
            return None;
        }
        Some(Self {
            window,
            name: window.dialog_item(NAME)?,
            tree: tree_of(window)?,
        })
    }

    /// The dialog's window.
    #[must_use]
    pub fn window(&self) -> Hwnd {
        self.window
    }

    /// Its title, which is Windows' own unless the program changed it. Empty when its program doesn't answer.
    #[must_use]
    pub fn title(&self) -> OsString {
        text_of(self.window)
    }

    /// What its first button says. Empty when its program doesn't answer.
    #[must_use]
    pub fn button(&self) -> OsString {
        self.window.dialog_item(IDOK.0).map(text_of).unwrap_or_default()
    }

    /// What the program wrote over the tree, such as what the folder is for. `None` when it wrote nothing.
    #[must_use]
    pub fn words(&self) -> Option<Control> {
        let window = self.window.dialog_item(WORDS)?;
        let words = text_of(window);
        (!words.is_empty()).then_some(Control {
            window,
            kind: ControlKind::Words(words),
            enabled: true,
        })
    }

    /// Where its tree begins, if that is a place in which a folder is found by its path. A program can have it begin
    /// anywhere, and then asks for something in that place alone, which can be a computer or a printer and no folder at
    /// all: `None` for those.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn root(&self) -> Result<Option<Root>, CallError> {
        let reader = Reader::new()?;
        let tree = reader.at(self.tree)?;
        // All that is seen in the tree is right below it, with how deep it is in what the old interface calls its value:
        // where the tree begins is 0 deep. A place is looked for by what it is called, and the first so called is found.
        let deep = |place: &Path| -> Result<Option<BSTR>, CallError> {
            let Some(name) = ShellItem::from_path(place).ok().and_then(|place| place.name()) else {
                return Ok(None);
            };
            let name = VARIANT::from(BSTR::from_wide(&name.encode_wide().collect::<Vec<_>>()));
            // SAFETY: a method of the reader, given a property's number and a value that it copies.
            let named = unsafe { reader.automation.CreatePropertyCondition(UIA_NamePropertyId, &name) }
                .named("IUIAutomation::CreatePropertyCondition")?;
            // SAFETY: a method of the element read above, given the condition made above. It fails where nothing is
            // found.
            let Ok(found) = (unsafe { tree.FindFirst(TreeScope_Children, &named) }) else {
                return Ok(None);
            };
            // SAFETY: a method of the element found above.
            let old: IUIAutomationLegacyIAccessiblePattern =
                unsafe { found.GetCurrentPatternAs(UIA_LegacyIAccessiblePatternId) }
                    .named("IUIAutomationElement::GetCurrentPatternAs")?;
            // SAFETY: a method of the pattern the element gave.
            let deep = unsafe { old.CurrentValue() }.named("IUIAutomationLegacyIAccessiblePattern::CurrentValue")?;
            Ok(Some(deep))
        };
        let is = |deep: &Option<BSTR>, wanted: &str| deep.as_ref().is_some_and(|deep| *deep == wanted);
        // A folder can be called what the desktop or This PC is called, and can have one in it that is called as the
        // other. So more than one name is asked for, and a drive's is no folder's.
        let this_pc = deep(Path::new(THIS_PC))?;
        if is(&this_pc, "0") {
            return Ok(is(&deep(&windows_drive())?, "1").then_some(Root::ThisPc));
        }
        if !is(&this_pc, "1") || !is(&deep(Path::new(DESKTOP))?, "0") {
            return Ok(None);
        }
        for beside in [NETWORK, LIBRARIES] {
            if is(&deep(Path::new(beside))?, "1") {
                return Ok(Some(Root::Desktop));
            }
        }
        Ok(None)
    }

    /// Whether a dialog whose tree begins at `root` can be given `folder`: a folder that is there and in the tree, by a
    /// whole path that is no longer than Windows' older calls take, and that the shell finds, as the dialog looks it up
    /// there.
    #[must_use]
    pub fn takes(root: Root, folder: &Path) -> bool {
        let fits = folder.as_os_str().encode_wide().count() < LONGEST_PATH;
        is_named_whole(root, folder) && fits && folder.is_dir() && {
            crate::com::mta();
            ShellItem::from_path(folder).is_ok()
        }
    }

    /// Types `folder` over what its box holds, as by hand. Whether the box holds it then: one that the dialog can't be
    /// given ([`Self::takes`]) isn't typed.
    ///
    /// # Errors
    ///
    /// When the dialog has gone, or its program doesn't answer.
    pub fn set_folder(&self, folder: &Path) -> Result<bool, CallError> {
        if !self.root()?.is_some_and(|root| Self::takes(root, folder)) {
            return Ok(false);
        }
        ask(self.name, EM_SETSEL, 0, -1)?;
        // SAFETY: the message takes a text that ends in a zero, which the window reads, and a flag: the typing can be
        // undone.
        unsafe {
            self.name
                .send_text_within(EM_REPLACESEL, WPARAM(1), folder.as_os_str(), ANSWER)
        }?;
        Ok(self.name.text_within(LONGEST_PATH, ANSWER)? == folder.as_os_str())
    }

    /// Presses its first button. The dialog then closes with the folder in its box, or its program says something
    /// ([`question`](Self::question)).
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

    /// The box in which the dialog's program asks or says something now, in front of the dialog.
    #[must_use]
    pub fn question(&self) -> Option<Question> {
        question_of(self.window)
    }
}
