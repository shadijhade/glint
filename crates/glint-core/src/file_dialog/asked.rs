//! What a program asks for, read from its dialog once the dialog is laid out.

use super::{Dialog, LOOK_EVERY, asking_program};
use glint_model::file_dialog::{FileKind, Label, Named, Wants, address};
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::file_dialog::{Asks, FileDialog, Group, OldDialog, TreeDialog};
use glint_win::shell::associations::program_title;
use glint_win::shell::{KnownFolder, ShellItem};
use glint_win::window::Hwnd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a dialog has to be laid out.
const LAID_OUT_WITHIN: Duration = Duration::from_secs(3);
/// How long its program has to answer what is asked of the name, the kinds and the list, all told. A dialog answers nothing
/// while it goes to its first folder, which on a busy PC can take longer than one question waits.
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
/// How long it has to show its folder, once it is laid out. It is read from the moment Windows tells of it, which is
/// 40 ms or more before it is hidden.
const IN_FOLDER_WITHIN: Duration = Duration::from_millis(300);
/// How long a dialog of the older look has to list its files, once it is seen. The list says whether more than one of
/// them can be chosen.
const LISTS_WITHIN: Duration = Duration::from_millis(500);

/// What a program asks for in a dialog of Windows'.
#[derive(Clone)]
pub struct Asked {
    /// The dialog, which takes the answer.
    pub dialog: Arc<dyn Dialog>,
    /// Its window.
    pub window: Hwnd,
    /// What it asks for.
    pub wants: Wants,
    /// The dialog's title, such as "Save As" or the program's own words.
    pub title: String,
    /// What its first button says, such as Save or Upload.
    pub button: Label,
    /// The name in its box. Empty when the program gives none.
    pub name: String,
    /// The kinds of file it offers, in its order. None when the program gives none.
    pub kinds: Vec<FileKind>,
    /// The kind chosen, counted from zero.
    pub kind: Option<usize>,
    /// The folder it shows. `None` for a place that isn't a folder, such as Home.
    pub folder: Option<PathBuf>,
    /// The program that asks.
    pub program: Option<PathBuf>,
    /// What that program calls itself, such as "Google Chrome". Empty when it isn't known.
    pub program_title: String,
    /// The controls that the program put in the dialog.
    pub controls: Vec<Group>,
}

impl Asked {
    /// Reads the dialog at `window`, and waits for it to be laid out first. `None` when it goes before that, takes too
    /// long, or isn't one. A program that doesn't answer a question leaves that part empty.
    #[must_use]
    pub fn read(window: Hwnd) -> Option<Self> {
        // Windows names its known folders, and tells what is in a dialog, through COM.
        glint_win::com::mta();
        let dialog = wait(LAID_OUT_WITHIN, || {
            if !window.is_window() {
                return Some(None);
            }
            let with_tree = || TreeDialog::at(window).map(Self::with_tree);
            let old = || OldDialog::at(window).map(Self::of_old);
            FileDialog::at(window)
                .map(Self::of)
                .or_else(with_tree)
                .or_else(old)
                .map(Some)
        })??;
        Some(dialog)
    }

    /// What `dialog` asks for.
    fn of(dialog: FileDialog) -> Self {
        let window = dialog.window();
        let since = Instant::now();
        let name = answer(window, since, || dialog.name()).unwrap_or_default();
        let kinds = answer(window, since, || dialog.kinds()).unwrap_or_default();
        let kind = answer(window, since, || dialog.kind()).flatten();
        let wants = match dialog.asks() {
            Asks::Open => Wants::Open {
                several: answer(window, since, || dialog.takes_several()).unwrap_or(false),
            },
            Asks::Folder => Wants::Folder,
            Asks::Save => Wants::Save,
        };
        let program = asking_program(window);
        Self {
            dialog: Arc::new(dialog),
            window,
            wants,
            title: into_text(dialog.title()),
            button: Label::read(&into_text(dialog.button())),
            name: into_text(name),
            kinds: kinds.into_iter().map(|kind| FileKind::read(&into_text(kind))).collect(),
            kind,
            folder: wait(IN_FOLDER_WITHIN, || folder_shown(&dialog)),
            program_title: program.as_deref().map(title_of).unwrap_or_default(),
            program,
            controls: dialog.controls().unwrap_or_default(),
        }
    }

    /// What an Open or Save As `dialog` of the older look asks for.
    fn of_old(dialog: OldDialog) -> Self {
        let window = dialog.window();
        let since = Instant::now();
        let name = answer(window, since, || dialog.name()).unwrap_or_default();
        let kinds = answer(window, since, || dialog.kinds()).unwrap_or_default();
        let kind = answer(window, since, || dialog.kind()).flatten();
        let wants = match dialog.asks() {
            Asks::Save => Wants::Save,
            Asks::Open | Asks::Folder => Wants::Open {
                several: wait(LISTS_WITHIN, || dialog.takes_several()).unwrap_or(false),
            },
        };
        let program = asking_program(window);
        Self {
            window,
            wants,
            title: into_text(dialog.title()),
            button: Label::read(&into_text(dialog.button())),
            name: into_text(name),
            kinds: kinds.into_iter().map(|kind| FileKind::read(&into_text(kind))).collect(),
            kind,
            folder: dialog.folder(),
            program_title: program.as_deref().map(title_of).unwrap_or_default(),
            program,
            controls: dialog.controls(),
            dialog: Arc::new(dialog),
        }
    }

    /// What a Browse For Folder `dialog` asks for: a folder, with what its program wrote over the tree.
    fn with_tree(dialog: TreeDialog) -> Self {
        let window = dialog.window();
        let program = asking_program(window);
        Self {
            window,
            wants: Wants::Folder,
            title: into_text(dialog.title()),
            button: Label::read(&into_text(dialog.button())),
            name: String::new(),
            kinds: Vec::new(),
            kind: None,
            // What is selected in its tree has a name and no path.
            folder: None,
            program_title: program.as_deref().map(title_of).unwrap_or_default(),
            program,
            controls: Dialog::controls(&dialog),
            dialog: Arc::new(dialog),
        }
    }
}

/// What `program` calls itself, or its file's name when it says nothing.
fn title_of(program: &Path) -> String {
    program_title(program).unwrap_or_else(|| program.file_stem().map(into_text).unwrap_or_default())
}

/// Asks the dialog at `window` again until its program answers `question`, for as long as it has since `since`. `None`
/// when it doesn't, or the dialog has gone.
fn answer<T>(window: Hwnd, since: Instant, question: impl Fn() -> Result<T, CallError>) -> Option<T> {
    wait(ANSWERS_WITHIN.saturating_sub(since.elapsed()), || match question() {
        Ok(answer) => Some(Some(answer)),
        Err(_) if window.is_window() => None,
        Err(_) => Some(None),
    })
    .flatten()
}

/// Asks `there` until it gives something, for as long as `limit`.
fn wait<T>(limit: Duration, mut there: impl FnMut() -> Option<T>) -> Option<T> {
    let since = Instant::now();
    loop {
        if let Some(found) = there() {
            return Some(found);
        }
        if since.elapsed() >= limit {
            return None;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The folder that `dialog` shows now. `None` for a place that isn't a folder, and while it shows none yet.
pub(super) fn folder_shown(dialog: &FileDialog) -> Option<PathBuf> {
    let text = into_text(dialog.address()?);
    address(&text, &[])
        .or_else(|| address(&text, &known_folders()))
        .map(PathBuf::from)
}

/// Whether `dialog` shows `folder`.
pub(super) fn shows(dialog: &FileDialog, folder: &Path) -> bool {
    let Some(text) = dialog.address().map(into_text) else {
        return false;
    };
    let path = into_text(folder);
    // Windows calls some folders by a name of their own there, and any other by its path.
    let named: Vec<Named> = named(folder.to_path_buf()).into_iter().collect();
    address(&text, &named).is_some_and(|shown| shown.to_lowercase() == path.to_lowercase())
}

/// The folders that Windows calls by a name of their own in an address box, whatever folder they are in.
fn known_folders() -> Vec<Named> {
    let known = [
        KnownFolder::Desktop,
        KnownFolder::Documents,
        KnownFolder::Downloads,
        KnownFolder::Pictures,
        KnownFolder::Music,
        KnownFolder::Videos,
        KnownFolder::Profile,
    ]
    .into_iter()
    .filter_map(|folder| folder.path().ok());
    // OneDrive's own folder, the person's and the company's.
    let cloud = ["OneDriveConsumer", "OneDriveCommercial"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from);
    known.chain(cloud).filter_map(named).collect()
}

/// `folder` with what Windows calls it.
fn named(folder: PathBuf) -> Option<Named> {
    let name = ShellItem::from_path(&folder).ok()?.name()?;
    Some(Named {
        name: into_text(name),
        path: into_text(folder),
    })
}
