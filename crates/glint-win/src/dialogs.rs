//! Windows' file pickers: the ones this process shows, and telling another app's Open and Save As dialogs by their
//! windows.

use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::shell::{ShellItem, display_name};
use crate::window::Hwnd;
use std::ffi::OsStr;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FILEOPENDIALOGOPTIONS, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT,
    FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IShellItem,
    SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface as _, PCWSTR, create_instance};

/// What a picker picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick<'a> {
    /// Existing files, of the kinds in `types` (the first selected, every file when there are none).
    Files {
        /// More than one may be picked.
        multiple: bool,
        /// The kinds of file the list offers.
        types: &'a [FileType<'a>],
    },
    /// Existing folders.
    Folders {
        /// More than one may be picked.
        multiple: bool,
    },
    /// Where to save a file, suggesting `file_name`. The picker asks before it replaces a file, and a name typed
    /// without an extension gets `default_extension`.
    Save {
        /// The name it suggests.
        file_name: &'a OsStr,
        /// The kinds of file the list offers.
        types: &'a [FileType<'a>],
        /// The extension, without its dot (`csv`), that a name typed without one gets.
        default_extension: Option<&'a str>,
    },
}

/// A named kind of file in a picker's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType<'a> {
    /// What the list says.
    pub name: &'a str,
    /// The patterns it matches, such as `*.txt;*.md`.
    pub pattern: &'a str,
}

/// A picker to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picker<'a> {
    /// What it picks.
    pub pick: Pick<'a>,
    /// The title. Windows' own when `None`.
    pub title: Option<&'a str>,
    /// The folder it opens in. A folder that is gone leaves the picker where Windows puts it.
    pub folder: Option<&'a Path>,
    /// The window it belongs to and stays in front of.
    pub owner: Option<Hwnd>,
}

impl Picker<'_> {
    /// Shows the picker and waits: the paths picked, or none when it was cancelled. An item without a file system path
    /// is left out.
    ///
    /// The picker runs a modal message loop on the calling thread, which it puts in a single-threaded apartment for
    /// the time it is shown.
    ///
    /// # Errors
    ///
    /// When the calling thread is in the multithreaded apartment, or the picker can't be made, shown or read.
    pub fn show(&self) -> Result<Vec<PathBuf>, CallError> {
        Sta::run(|| self.prepare()?.run(self.owner))
    }

    /// The picker, made and set up but not shown.
    ///
    /// # Errors
    ///
    /// When COM can't make the picker, or the picker refuses a setting.
    fn prepare(&self) -> Result<Prepared, CallError> {
        let (open, dialog) = match self.pick {
            Pick::Save { .. } => (
                None,
                create_instance::<IFileDialog>(&FileSaveDialog).named("CoCreateInstance")?,
            ),
            Pick::Files { .. } | Pick::Folders { .. } => {
                let open = create_instance::<IFileOpenDialog>(&FileOpenDialog).named("CoCreateInstance")?;
                let dialog = open.cast::<IFileDialog>().named("QueryInterface")?;
                (Some(open), dialog)
            }
        };
        let prepared = Prepared {
            open,
            dialog,
            multiple: self.pick.multiple(),
        };
        prepared.set_options(self.pick)?;
        if let Some(title) = self.title.filter(|title| !title.is_empty()) {
            // SAFETY: a method of the picker made above; the title lives until the call returns.
            unsafe { prepared.dialog.SetTitle(&HSTRING::from(title)) }.named("IFileDialog::SetTitle")?;
        }
        match self.pick {
            Pick::Files { types, .. } => prepared.set_types(types)?,
            Pick::Save {
                file_name,
                types,
                default_extension,
            } => {
                prepared.set_types(types)?;
                if let Some(extension) = default_extension {
                    // SAFETY: a method of the picker made above; the extension lives until the call returns.
                    unsafe { prepared.dialog.SetDefaultExtension(&HSTRING::from(extension)) }
                        .named("IFileDialog::SetDefaultExtension")?;
                }
                // SAFETY: a method of the picker made above; the name lives until the call returns.
                unsafe { prepared.dialog.SetFileName(&HSTRING::from(file_name)) }.named("IFileDialog::SetFileName")?;
            }
            Pick::Folders { .. } => {}
        }
        if let Some(folder) = self.folder {
            prepared.start_in(folder);
        }
        Ok(prepared)
    }
}

impl Pick<'_> {
    /// The options this kind of choice adds to the picker's own.
    fn options(self) -> FILEOPENDIALOGOPTIONS {
        let several = |multiple| {
            if multiple {
                FOS_ALLOWMULTISELECT
            } else {
                FILEOPENDIALOGOPTIONS(0)
            }
        };
        match self {
            Self::Files { multiple, .. } => FOS_FILEMUSTEXIST | several(multiple),
            Self::Folders { multiple } => FOS_PICKFOLDERS | several(multiple),
            Self::Save { .. } => FOS_OVERWRITEPROMPT,
        }
    }

    fn multiple(self) -> bool {
        matches!(
            self,
            Self::Files { multiple: true, .. } | Self::Folders { multiple: true }
        )
    }
}

/// A picker made and set up, not yet shown.
struct Prepared {
    /// The same picker as an open dialog, the only kind with `GetResults`.
    open: Option<IFileOpenDialog>,
    dialog: IFileDialog,
    /// Several items may be picked.
    multiple: bool,
}

impl Prepared {
    /// # Errors
    ///
    /// When the picker refuses the options.
    fn set_options(&self, pick: Pick<'_>) -> Result<(), CallError> {
        // SAFETY: a method of the picker this holds.
        let options = unsafe { self.dialog.GetOptions() }.named("IFileDialog::GetOptions")?;
        let options = options | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | pick.options();
        // SAFETY: a method of the picker this holds.
        unsafe { self.dialog.SetOptions(options) }.named("IFileDialog::SetOptions")
    }

    /// Offers the kinds of file in `types`, the first selected. With none, every file is offered.
    ///
    /// # Errors
    ///
    /// When the picker refuses the list.
    fn set_types(&self, types: &[FileType<'_>]) -> Result<(), CallError> {
        if types.is_empty() {
            return Ok(());
        }
        let text: Vec<(HSTRING, HSTRING)> = types
            .iter()
            .map(|kind| (HSTRING::from(kind.name), HSTRING::from(kind.pattern)))
            .collect();
        let specs: Vec<COMDLG_FILTERSPEC> = text
            .iter()
            .map(|(name, pattern)| COMDLG_FILTERSPEC {
                pszName: PCWSTR(name.as_ptr()),
                pszSpec: PCWSTR(pattern.as_ptr()),
            })
            .collect();
        // SAFETY: a method of the picker this holds; `specs` points into `text`, which outlives the call.
        unsafe { self.dialog.SetFileTypes(&specs) }.named("IFileDialog::SetFileTypes")?;
        // SAFETY: a method of the picker this holds. The index counts from 1.
        unsafe { self.dialog.SetFileTypeIndex(1) }.named("IFileDialog::SetFileTypeIndex")
    }

    /// Opens the picker in `folder`, when Windows can find it.
    fn start_in(&self, folder: &Path) {
        if let Ok(item) = ShellItem::from_path(folder) {
            // SAFETY: a method of the picker this holds, given an item made above. A refused folder leaves the
            // picker where Windows would open it.
            let _ = unsafe { self.dialog.SetFolder(item.get()) };
        }
    }

    /// Shows the picker and reads what was picked.
    ///
    /// # Errors
    ///
    /// When the picker can't be shown or read.
    fn run(&self, owner: Option<Hwnd>) -> Result<Vec<PathBuf>, CallError> {
        // SAFETY: a method of the picker this holds. Windows checks the owner's handle.
        let shown = unsafe { self.dialog.Show(owner.map(Hwnd::get)) };
        if shown
            .as_ref()
            .is_err_and(|error| error.code() == ERROR_CANCELLED.to_hresult())
        {
            return Ok(Vec::new());
        }
        shown.named("IFileDialog::Show")?;
        let several = self.open.as_ref().filter(|_| self.multiple);
        let Some(open) = several else {
            // SAFETY: a method of the picker this holds, after it was shown.
            let item = unsafe { self.dialog.GetResult() }.named("IFileDialog::GetResult")?;
            return Ok(path_of(&item).into_iter().collect());
        };
        // SAFETY: a method of the picker this holds, after it was shown.
        let items = unsafe { open.GetResults() }.named("IFileOpenDialog::GetResults")?;
        // SAFETY: a method of the list the picker gave.
        let count = unsafe { items.GetCount() }.named("IShellItemArray::GetCount")?;
        let mut chosen = Vec::new();
        for at in 0..count {
            // SAFETY: a method of the list the picker gave, with an index below its count.
            let item = unsafe { items.GetItemAt(at) }.named("IShellItemArray::GetItemAt")?;
            chosen.extend(path_of(&item));
        }
        Ok(chosen)
    }
}

/// An item's file system path. `None` for an item that has none.
fn path_of(item: &IShellItem) -> Option<PathBuf> {
    display_name(item, SIGDN_FILESYSPATH).map(PathBuf::from)
}

/// The window class of dialog boxes, which Open and Save As dialogs are.
const DIALOG_BOX: &str = "#32770";

/// Whether `window` is a dialog box, as another app's Open or Save As dialog is.
#[must_use]
pub fn is_dialog_box(window: Hwnd) -> bool {
    window.class_name() == DIALOG_BOX
}

/// Whether `window` is another app's Open or Save As dialog: a dialog box with a folder view and a file name box.
#[must_use]
pub fn is_file_dialog(window: Hwnd) -> bool {
    if !is_dialog_box(window) {
        return false;
    }
    let mut folder_view = false;
    window.each_child(|child| {
        folder_view = matches!(child.class_name().to_str(), Some("SHELLDLL_DefView" | "DirectUIHWND"));
        if folder_view {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    folder_view && file_name_box(window).is_some()
}

/// The file name box of the file dialog `dialog`: a shown edit field inside a combo box.
#[must_use]
pub fn file_name_box(dialog: Hwnd) -> Option<Hwnd> {
    let mut found = None;
    dialog.each_child(|child| {
        let in_combo_box = || {
            child
                .parent()
                .is_some_and(|parent| matches!(parent.class_name().to_str(), Some("ComboBox" | "ComboBoxEx32")))
        };
        if child.class_name() == "Edit" && child.is_visible() && in_combo_box() {
            found = Some(child);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::CoTaskString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::UI::WindowsAndMessaging::{
        CBS_DROPDOWN, CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::w;

    /// A window that is never shown, of a system class, destroyed at the end of the test.
    struct Made(Hwnd);

    impl Made {
        fn new(class: PCWSTR, style: WINDOW_STYLE, parent: Option<Hwnd>) -> Self {
            // SAFETY: a window of a system class, with static strings and no creation data, in a window of this thread
            // when it has a parent.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    class,
                    w!(""),
                    style,
                    0,
                    0,
                    200,
                    200,
                    parent.map(Hwnd::get),
                    None,
                    None,
                    None,
                )
            }
            .expect("Windows makes the window");
            Self(window.into())
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            // SAFETY: the window was made on this thread by `new`.
            let _ = unsafe { DestroyWindow(self.0.get()) };
        }
    }

    #[test]
    fn a_dialog_box_without_a_folder_view_is_no_file_dialog() {
        let window = Made::new(w!("STATIC"), WS_POPUP, None);
        assert!(!is_dialog_box(window.0));
        assert!(!is_file_dialog(window.0));
        let dialog = Made::new(w!("#32770"), WS_POPUP, None);
        assert!(is_dialog_box(dialog.0));
        assert!(!is_file_dialog(dialog.0));
    }

    #[test]
    fn a_file_name_box_is_an_edit_field_in_a_combo_box_that_is_shown() {
        let dialog = Made::new(w!("#32770"), WS_POPUP, None);
        // A drop-down combo box makes its own edit field.
        let combo_box = Made::new(
            w!("COMBOBOX"),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(CBS_DROPDOWN.cast_unsigned()),
            Some(dialog.0),
        );
        let mut fields = Vec::new();
        combo_box.0.each_child(|child| {
            fields.push(child.class_name());
            ControlFlow::Continue(())
        });
        assert_eq!(fields, ["Edit"]);
        assert_eq!(file_name_box(dialog.0), None, "the dialog isn't shown");
    }

    fn options(prepared: &Prepared) -> FILEOPENDIALOGOPTIONS {
        // SAFETY: a method of a picker the test made.
        unsafe { prepared.dialog.GetOptions() }.expect("the picker's options")
    }

    #[test]
    fn each_kind_of_picker_is_set_up_as_asked_without_being_shown() {
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        let types = [
            FileType {
                name: "Text",
                pattern: "*.txt;*.md",
            },
            FileType {
                name: "CSV",
                pattern: "*.csv",
            },
        ];
        // A folder every PC has, wherever Windows is.
        let start = std::env::temp_dir();
        let picker = |pick| Picker {
            pick,
            title: Some("Export"),
            folder: Some(&start),
            owner: None,
        };

        let files = picker(Pick::Files {
            multiple: true,
            types: &types,
        })
        .prepare()
        .expect("a file picker");
        let set = options(&files);
        assert!(set.contains(FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST));
        assert!(files.multiple);
        // SAFETY: a method of a picker the test made.
        assert_eq!(unsafe { files.dialog.GetFileTypeIndex() }.ok(), Some(1));

        let folders = picker(Pick::Folders { multiple: false })
            .prepare()
            .expect("a folder picker");
        assert!(options(&folders).contains(FOS_PICKFOLDERS));
        assert!(!folders.multiple);

        let save = picker(Pick::Save {
            file_name: OsStr::new("results.csv"),
            types: &types[1..],
            default_extension: Some("csv"),
        })
        .prepare()
        .expect("a save picker");
        assert!(options(&save).contains(FOS_OVERWRITEPROMPT));
        assert!(save.open.is_none());
        // SAFETY: a method of a picker the test made; the name it gives is freed by `CoTaskString`.
        let name = unsafe { CoTaskString::new(save.dialog.GetFileName().expect("the suggested name")) };
        assert_eq!(name.to_os_string(), "results.csv");
    }

    #[test]
    fn a_path_keeps_a_name_that_is_not_valid_unicode() {
        let _apartment = Sta::enter().expect("a test thread enters an apartment");
        // The temp folder's path can be a short one, such as C:\Users\RUNNER~1, and the shell returns the long one.
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("the temp folder exists");
        let temp = temp.to_str().expect("the temp folder's path is Unicode");
        let temp = Path::new(temp.trim_start_matches(r"\\?\"));
        let folder = temp.join(format!("glint-win-dialogs-{}", std::process::id()));
        let name = std::ffi::OsString::from_wide(&[0x0061, 0xD800, 0x0062]);
        let path = folder.join(&name);
        std::fs::create_dir_all(&path).expect("a folder with an unpaired surrogate in its name");
        let item = ShellItem::from_path(&path).expect("a shell item for the folder");
        assert_eq!(path_of(item.get()), Some(path));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
