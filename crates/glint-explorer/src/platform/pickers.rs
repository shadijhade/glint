//! Windows' open and save pickers, with file-type filters, for every view.
//!
//! Each picker returns a future of the choice, `Ok(None)` or an empty list when the person cancels. A picker is modal
//! and pumps messages, so it runs from the UI thread's message pump ([`core_bridge::post_to_ui`]), never inside a GPUI
//! callback, and its answer comes back through a channel. With several filters the first is selected, and a save adds
//! its extension to a name typed without one.

use crate::kit::prelude::{Notification, WindowExt as _};
use crate::unheard::{Unheard, unheard};
use crate::{core_bridge, t};
use async_channel::RecvError;
use glint_core::thumbs::folder_icon::Place;
use glint_win::CallError;
use glint_win::dialogs::{FileType, Pick, Picker};
use glint_win::shell::choose_icon;
use glint_win::window::Hwnd;
use gpui_kit::AsyncWindowContext;
use std::ffi::OsStr;
use std::fmt::Display;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;

/// A future of the choice. It holds only the channel the posted picker answers on, so it is `Send`: callers
/// whose futures must be (Settings' backend) take it as it is.
pub type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a picker gave no answer. A cancel isn't one.
#[derive(Debug, thiserror::Error)]
pub enum PickerError {
    /// Windows couldn't make or show the picker. It reads as Windows' description of the error.
    #[error("{}", .0.message())]
    Windows(#[from] CallError),
    /// The posted picker was dropped before it answered.
    #[error("{}", t!("The picker was closed without an answer"))]
    Unanswered(#[from] RecvError),
}

/// A named kind of file in the picker's type list: `Filter::new("Text", &["txt", "md"])` is "Text
/// (*.txt;*.md)". Extensions come without a dot; a leading `.` or `*.` is dropped, and an empty one ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// What the list says (translate it with `t!`).
    pub name: String,
    /// Extensions without a dot. An empty list matches every file.
    pub extensions: Vec<String>,
}

impl Filter {
    /// A kind of file by its name and extensions.
    pub fn new(name: impl Into<String>, extensions: &[&str]) -> Self {
        Filter {
            name: name.into(),
            extensions: extensions
                .iter()
                .map(|e| e.trim().trim_start_matches("*.").trim_start_matches('.').to_string())
                .filter(|e| !e.is_empty())
                .collect(),
        }
    }

    /// Every file ("All files", `*.*`).
    #[cfg(test)]
    #[must_use]
    pub fn all_files() -> Self {
        Filter {
            name: t!("All files").to_string(),
            extensions: vec!["*".to_string()],
        }
    }

    /// The pattern Windows takes: `*.txt;*.md`. A filter with no extension matches every file.
    #[must_use]
    pub fn spec(&self) -> String {
        if self.extensions.is_empty() {
            return "*.*".to_string();
        }
        self.extensions
            .iter()
            .map(|e| format!("*.{e}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// What a picker is asked, besides what it picks. Build it with [`Options::new`] and the methods after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The picker's title (Windows' own when none).
    pub title: Option<String>,
    /// The folder it opens in. One that is gone leaves the picker where Windows puts it.
    pub start: Option<String>,
    /// The kinds of file offered, the first selected. None means every file. Folders take none.
    pub filters: Vec<Filter>,
    /// The window it is owned by, if any.
    pub owner: Option<Hwnd>,
}

impl Options {
    /// Options with no title, start folder, filter or owner.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the picker's title.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Sets the folder the picker opens in.
    #[must_use]
    pub fn start(mut self, folder: impl Into<String>) -> Self {
        self.start = Some(folder.into());
        self
    }

    /// Adds a kind of file to offer, after those already added.
    #[must_use]
    pub fn filter(mut self, filter: Filter) -> Self {
        self.filters.push(filter);
        self
    }

    /// Sets the window that owns the picker, as [`core_bridge::hwnd_of`] gives it (`None` while it has no handle).
    /// Take it while you still have the `Window`: the picker may show when you don't.
    #[must_use]
    pub fn owner(mut self, owner: Option<Hwnd>) -> Self {
        self.owner = owner;
        self
    }
}

/// What kind of choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Existing files to open.
    OpenFiles {
        /// True when the person may choose several.
        multiple: bool,
    },
    /// Existing folders to open.
    Folders {
        /// True when the person may choose several.
        multiple: bool,
    },
    /// A place to write a file.
    Save {
        /// The name suggested for the file.
        file_name: String,
    },
    /// An icon in a file, beginning with this one.
    Icon(Place),
}

/// A picker as asked: what [`pick`] shows. (Public so a test can see what a view asked for.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// What is chosen.
    pub kind: Kind,
    /// The title, start folder, filters and owner.
    pub options: Options,
}

/// One existing file, or `None` when cancelled.
pub fn open_file(options: Options) -> Fut<Result<Option<String>, PickerError>> {
    first(pick(Request {
        kind: Kind::OpenFiles { multiple: false },
        options,
    }))
}

/// Several existing files (one or more), or none when cancelled.
pub fn open_files(options: Options) -> Fut<Result<Vec<String>, PickerError>> {
    pick(Request {
        kind: Kind::OpenFiles { multiple: true },
        options,
    })
}

/// One folder, or `None` when cancelled.
pub fn open_folder(options: Options) -> Fut<Result<Option<String>, PickerError>> {
    first(pick(Request {
        kind: Kind::Folders { multiple: false },
        options,
    }))
}

/// An icon in a program, a library or an icon file, beginning with `now`, or `None` when cancelled: Windows' own window for
/// it, which *Change Icon* in File Explorer shows.
pub fn icon(owner: Option<Hwnd>, now: Place) -> Fut<Result<Option<Place>, PickerError>> {
    let chosen = first(pick(Request {
        kind: Kind::Icon(now),
        options: Options::new().owner(owner),
    }));
    Box::pin(async move { Ok(chosen.await?.as_deref().and_then(place)) })
}

/// The icon that `text` tells of, as the registry has it: the file, a comma and which one it is there.
fn place(text: &str) -> Option<Place> {
    let (file, index) = text.rsplit_once(',')?;
    Some(Place {
        file: file.into(),
        index: index.parse().ok()?,
    })
}

/// Several folders, or none when cancelled.
#[cfg(test)]
pub fn open_folders(options: Options) -> Fut<Result<Vec<String>, PickerError>> {
    pick(Request {
        kind: Kind::Folders { multiple: true },
        options,
    })
}

/// Where to write a file, suggesting `file_name`; the person is asked before an existing file is replaced.
/// `None` when cancelled.
pub fn save_file(options: Options, file_name: &str) -> Fut<Result<Option<String>, PickerError>> {
    first(pick(Request {
        kind: Kind::Save {
            file_name: file_name.to_string(),
        },
        options,
    }))
}

fn first(choice: Fut<Result<Vec<String>, PickerError>>) -> Fut<Result<Option<String>, PickerError>> {
    Box::pin(async move { Ok(choice.await?.into_iter().next()) })
}

/// The choice `picked` answers with, or `None` when the picker was cancelled or failed. A failure is said in a
/// notice in `cx`'s window, since a picker that never showed says nothing itself.
pub async fn chosen<T, E: Display>(
    picked: impl Future<Output = Result<Option<T>, E>>,
    cx: &mut AsyncWindowContext,
) -> Option<T> {
    match picked.await {
        Ok(choice) => choice,
        Err(error) => {
            let notice = Notification::error(error.to_string()).title(t!("Couldn't open the picker"));
            // A window closed meanwhile has no one to tell.
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
            None
        }
    }
}

/// Shows the picker and gives what was chosen (empty when cancelled). The picker runs on the UI thread's message
/// pump, not here.
pub fn pick(request: Request) -> Fut<Result<Vec<String>, PickerError>> {
    #[cfg(any(test, feature = "test-support"))]
    {
        if let Some(answer) = fake::answer(&request) {
            return Box::pin(async move { answer });
        }
    }
    let (answer, heard) = async_channel::bounded(1);
    // The one answer, to a caller that may have stopped waiting.
    core_bridge::post_to_ui(move || {
        unheard(answer.try_send(show(&request)), Unheard::Left);
    });
    Box::pin(async move { heard.recv().await? })
}

/// Shows the picker and waits. UI thread, from the message pump only.
///
/// # Errors
///
/// When Windows can't make or show the picker.
fn show(request: &Request) -> Result<Vec<String>, PickerError> {
    let Request { kind, options } = request;
    let specs: Vec<(&str, String)> = options.filters.iter().map(|f| (f.name.as_str(), f.spec())).collect();
    let types: Vec<FileType<'_>> = specs.iter().map(|(name, pattern)| FileType { name, pattern }).collect();
    let pick = match kind {
        Kind::OpenFiles { multiple } => Pick::Files {
            multiple: *multiple,
            types: &types,
        },
        Kind::Folders { multiple } => Pick::Folders { multiple: *multiple },
        Kind::Save { file_name } => Pick::Save {
            file_name: OsStr::new(file_name),
            types: &types,
            default_extension: default_extension(&options.filters),
        },
        Kind::Icon(Place { file, index }) => {
            let chosen = choose_icon(options.owner, file, *index)?;
            let told = chosen.and_then(|(file, index)| Some(format!("{},{index}", file.to_str()?)));
            return Ok(told.into_iter().collect());
        }
    };
    let picker = Picker {
        pick,
        title: options.title.as_deref(),
        folder: options.start.as_deref().filter(|s| !s.trim().is_empty()).map(Path::new),
        owner: options.owner,
    };
    let chosen = picker.show()?;
    // The views take text paths, which can't hold a name that isn't valid Unicode: such a path is left out.
    Ok(chosen
        .into_iter()
        .filter_map(|path| path.into_os_string().into_string().ok())
        .collect())
}

/// The extension a name typed without one gets: the first filter's first (not "everything").
fn default_extension(filters: &[Filter]) -> Option<&str> {
    filters
        .first()?
        .extensions
        .first()
        .map(String::as_str)
        .filter(|e| *e != "*")
}

/// What tests use instead of Windows' dialog: [`answer_with`] queues the answers the next pickers get (in
/// order, on this thread), [`asked`] says what they were asked. A picker with no queued answer is the real one,
/// which a headless test must not reach.
#[cfg(any(test, feature = "test-support"))]
pub mod fake {
    use super::{PickerError, Request};
    use std::cell::RefCell;
    use std::collections::VecDeque;

    thread_local! {
        /// The answers the next pickers get. Per thread, so that tests running in parallel keep their own.
        static ANSWERS: RefCell<VecDeque<Result<Vec<String>, PickerError>>> = const { RefCell::new(VecDeque::new()) };
        /// The requests answered since `answer_with`. Per thread, for the same reason as `ANSWERS`.
        static ASKED: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) };
    }

    /// The answers of the next pickers: `Ok(vec![])` is a cancel, `Ok(vec![path])` a choice, `Err` a failure.
    pub fn answer_with(answers: Vec<Result<Vec<String>, PickerError>>) {
        ANSWERS.with(|a| *a.borrow_mut() = answers.into());
        ASKED.with(|a| a.borrow_mut().clear());
    }

    /// Every picker asked since [`answer_with`].
    #[must_use]
    pub fn asked() -> Vec<Request> {
        ASKED.with(|a| a.borrow().clone())
    }

    pub(super) fn answer(request: &Request) -> Option<Result<Vec<String>, PickerError>> {
        let answer = ANSWERS.with(|a| a.borrow_mut().pop_front())?;
        ASKED.with(|a| a.borrow_mut().push(request.clone()));
        Some(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block<T>(future: Fut<T>) -> T {
        // The fake answers at once, so the future is ready at its first poll.
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        let mut future = future;
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("the fake picker answers at once"),
        }
    }

    #[test]
    fn a_filter_is_the_patterns_windows_takes_and_cleans_its_extensions() {
        assert_eq!(Filter::new("Text", &["txt", "md"]).spec(), "*.txt;*.md");
        assert_eq!(
            Filter::new("Pictures", &[".jpg", "*.png", " gif ", "", "."]).spec(),
            "*.jpg;*.png;*.gif"
        );
        assert_eq!(Filter::new("Everything", &[]).spec(), "*.*");
        assert_eq!(Filter::new("تقارير", &["csv"]).name, "تقارير");
        assert_eq!(Filter::all_files().spec(), "*.*");
    }

    #[test]
    fn a_save_adds_the_first_filters_first_extension_and_never_everything() {
        let csv = Filter::new("CSV", &["csv"]);
        let json = Filter::new("JSON", &["json"]);
        assert_eq!(default_extension(&[csv.clone(), json.clone()]), Some("csv"));
        assert_eq!(default_extension(&[json, csv]), Some("json"));
        assert_eq!(default_extension(&[Filter::all_files()]), None);
        assert_eq!(default_extension(&[]), None);
    }

    #[test]
    fn the_options_build_up_in_the_order_they_are_given() {
        let options = Options::new()
            .title("Export")
            .start("C:\\مجلد")
            .filter(Filter::new("CSV", &["csv"]))
            .filter(Filter::new("JSON", &["json"]))
            .owner(Some(Hwnd::from_raw(42)));
        assert_eq!(options.title.as_deref(), Some("Export"));
        assert_eq!(options.start.as_deref(), Some("C:\\مجلد"));
        assert_eq!(options.filters.len(), 2);
        assert_eq!(options.owner, Some(Hwnd::from_raw(42)));
        assert_eq!(Options::new().owner, None);
        assert_eq!(Options::new(), Options::default());
    }

    /// Bug: a picker that never answered said so in English, whatever the interface's language.
    #[test]
    fn a_picker_that_never_answered_says_so_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || PickerError::Unanswered(RecvError).to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert_eq!(
            speaking(Language::En, || PickerError::Unanswered(RecvError).to_string()),
            "The picker was closed without an answer"
        );
    }

    /// A picker's failure is said in a notice, and a choice or a cancel says nothing.
    #[gpui_kit::test]
    fn a_failed_picker_is_said_in_a_notice_and_a_cancel_is_not(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use std::cell::Cell;
        use std::rc::Rc;
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let (mut window, _) = crate::testing::open_window(cx, |_, cx| cx.new(|_| glint_kit::testing::Host));
        let mut answer = |picked: Result<Option<&'static str>, PickerError>| {
            let got = Rc::new(Cell::new(None));
            let put = got.clone();
            window.update(|window, cx| {
                window
                    .spawn(cx, async move |cx| {
                        put.set(chosen(std::future::ready(picked), cx).await);
                    })
                    .detach();
            });
            window.run_until_parked();
            let notices = window.update(|window, cx| window.notifications(cx).len());
            (got.take(), notices)
        };
        assert_eq!(answer(Ok(Some("C:\\a"))), (Some("C:\\a"), 0));
        assert_eq!(answer(Ok(None)), (None, 0));
        assert_eq!(answer(Err(PickerError::Unanswered(RecvError))), (None, 1));
    }

    #[test]
    fn each_kind_of_picker_asks_what_it_says_and_gives_the_first_choice() {
        fake::answer_with(vec![
            Ok(vec!["C:\\a\\تقرير.pdf".into()]),
            Ok(vec!["C:\\a\\1.txt".into(), "C:\\a\\2.txt".into()]),
            Ok(vec![]),
            Ok(vec!["C:\\out\\ملف.csv".into()]),
            Err(PickerError::Unanswered(RecvError)),
        ]);
        let options = Options::new().filter(Filter::new("PDF", &["pdf"]));
        assert_eq!(
            block(open_file(options.clone())).expect("a choice"),
            Some("C:\\a\\تقرير.pdf".to_string())
        );
        assert_eq!(
            block(open_files(options.clone())).expect("two choices"),
            vec!["C:\\a\\1.txt".to_string(), "C:\\a\\2.txt".to_string()]
        );
        assert_eq!(block(open_folder(Options::new())).expect("a cancel"), None, "cancelled");
        assert_eq!(
            block(save_file(Options::new().start("C:\\out"), "ملف.csv")).expect("a choice"),
            Some("C:\\out\\ملف.csv".to_string())
        );
        let failed = block(open_folders(Options::new()));
        assert!(matches!(failed, Err(PickerError::Unanswered(_))), "{failed:?}");

        let asked = fake::asked();
        assert_eq!(asked.len(), 5);
        assert_eq!(asked[0].kind, Kind::OpenFiles { multiple: false });
        assert_eq!(asked[0].options, options);
        assert_eq!(asked[1].kind, Kind::OpenFiles { multiple: true });
        assert_eq!(asked[2].kind, Kind::Folders { multiple: false });
        assert_eq!(
            asked[3].kind,
            Kind::Save {
                file_name: "ملف.csv".into()
            }
        );
        assert_eq!(asked[3].options.start.as_deref(), Some("C:\\out"));
        assert_eq!(asked[4].kind, Kind::Folders { multiple: true });
    }
}
