//! Text and code, highlighted with the kit's Editor (read-only).
//!
//! - [`TextPreview::read`], through a [`TextSource`]: the file's text, in an encoding.
//! - [`TEXT_BYTES`], [`TEXT_LINES`], the note under the text: how much is read and shown.
//! - The kit's Editor, read-only, highlighted by syntect.
//! - [`language_for`]: the language by the file's extension.
//! - The toolbar at the top corner: the wrap, encoding and copy buttons.
//! - [`ENCODINGS`], [`encoding_name`], the encoding menu.
//! - A binary file gets a [`HexPreview`] in its place (Windows' own previewer is the frame's).
//! - [`waiting`], [`note_centered`], [`big_icon`]: the states (the other previewers use them).
//!
//! The file is read in the background (the first 256 KB, in its own encoding or the one chosen), and only
//! the first 2,000 lines are shown, with the note that says so.
//!
//! Convert to UTF-8: above the encoding list, for a file on this PC that isn't UTF-8. [`convert_to_utf8`] runs
//! glint-core's `text_to_utf8` (the file rewritten in its place, the original recycled) and offers Undo for 8 s as well
//! as Ctrl+Z, through the same step the other file actions leave (`action_run::offer_undo`); the palette's "Convert the
//! selected text files to UTF-8" calls it too. The action's progress is not shown.

use super::hex::HexPreview;
use super::more::{self, OpenMore};
use super::on_core::{self, TaskError};
use crate::components::menus::{Entry, Node};
use crate::dialogs::action_run::{self, Fut};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{Editor, EditorState};
use crate::{actions, core_bridge, i18n, state, t, theme};
use glint_core::actions::{Output, Report};
use glint_core::fsx::TextPreview as TextRead;
use gpui_kit::{ClipboardItem, ScrollHandle, Task, UniformListScrollHandle};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How much of a file is read for its text preview (`TEXT_BYTES`).
pub const TEXT_BYTES: usize = 256 * 1024;
/// How many lines of it are shown (`TEXT_LINES`).
pub const TEXT_LINES: usize = 2000;

/// How long a read may take before the spinner shows: a spinner is only for what takes a moment (`Waiting`).
#[cfg(not(test))]
pub(super) const SPINNER_DELAY: Duration = Duration::from_millis(300);
/// Tests show the spinner at once.
#[cfg(test)]
pub(super) const SPINNER_DELAY: Duration = Duration::ZERO;

/// The languages Glint highlights, by Prism's names: anything else previews as plain text.
#[cfg(test)]
const LANGUAGE_NAMES: [&str; 20] = [
    "bash",
    "c",
    "cpp",
    "csharp",
    "css",
    "go",
    "java",
    "javascript",
    "json",
    "jsx",
    "markdown",
    "markup",
    "powershell",
    "python",
    "rust",
    "sql",
    "toml",
    "tsx",
    "typescript",
    "yaml",
];

/// A file extension's language, by Prism's name: "text" for the rest.
pub fn language_for(ext: &str) -> &'static str {
    match ext {
        "sh" | "bash" => "bash",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        "cs" => "csharp",
        "css" | "scss" => "css",
        "go" => "go",
        "java" => "java",
        "js" | "mjs" | "cjs" => "javascript",
        "json" => "json",
        "jsx" => "jsx",
        "md" => "markdown",
        "html" | "htm" | "xml" | "svg" | "xaml" | "csproj" | "vue" => "markup",
        "ps1" => "powershell",
        "py" => "python",
        "rs" => "rust",
        "sql" => "sql",
        "toml" => "toml",
        "tsx" => "tsx",
        "ts" | "mts" => "typescript",
        "yml" | "yaml" => "yaml",
        _ => "text",
    }
}

/// The name the editor's highlighter (syntect's grammars) knows a Prism language by; None for plain text.
/// Syntect finds a grammar by file extension or by name, so these are the extensions the grammars list.
pub fn editor_language(prism: &str) -> Option<&'static str> {
    Some(match prism {
        "bash" => "sh",
        "c" => "c",
        "cpp" => "cpp",
        "csharp" => "cs",
        "css" => "css",
        "go" => "go",
        "java" => "java",
        "javascript" => "js",
        "json" => "json",
        "jsx" => "jsx",
        "markdown" => "md",
        "markup" => "html",
        "powershell" => "ps1",
        "python" => "py",
        "rust" => "rs",
        "sql" => "sql",
        "toml" => "toml",
        "tsx" => "tsx",
        "typescript" => "ts",
        "yaml" => "yaml",
        _ => return None,
    })
}

/// The ids of the encoding menu's rows: Convert, and Read as + the encoding's name.
const CONVERT_ROW: &str = "convert";
const READ_AS: &str = "read-as:";

/// Encodings to read a text file as (`encoding_rs`'s names), with what people call them (`ENCODINGS`).
pub const ENCODINGS: [(&str, &str); 22] = [
    ("UTF-8", "Unicode (UTF-8)"),
    ("windows-1256", "Arabic (Windows-1256)"),
    ("ISO-8859-6", "Arabic (ISO-8859-6)"),
    ("windows-1252", "Western (Windows-1252)"),
    ("windows-1250", "Central European (Windows-1250)"),
    ("windows-1251", "Cyrillic (Windows-1251)"),
    ("KOI8-R", "Cyrillic (KOI8-R)"),
    ("IBM866", "Cyrillic (DOS 866)"),
    ("windows-1253", "Greek (Windows-1253)"),
    ("windows-1254", "Turkish (Windows-1254)"),
    ("windows-1255", "Hebrew (Windows-1255)"),
    ("windows-1257", "Baltic (Windows-1257)"),
    ("windows-1258", "Vietnamese (Windows-1258)"),
    ("windows-874", "Thai (Windows-874)"),
    ("Shift_JIS", "Japanese (Shift_JIS)"),
    ("EUC-JP", "Japanese (EUC-JP)"),
    ("gb18030", "Chinese, simplified (GB18030)"),
    ("GBK", "Chinese, simplified (GBK)"),
    ("Big5", "Chinese, traditional (Big5)"),
    ("EUC-KR", "Korean (EUC-KR)"),
    ("UTF-16LE", "Unicode (UTF-16)"),
    ("UTF-16BE", "Unicode (UTF-16, big-endian)"),
];

/// What an encoding is called: its entry in [`ENCODINGS`], or the label as it is.
pub fn encoding_name(label: &str) -> String {
    ENCODINGS
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(label))
        .map_or_else(|| label.to_string(), |(_, name)| (*name).to_string())
}

/// A file's extension as the listing keeps it: lowercase, without the dot, empty for a name that starts with
/// its only dot (`.gitignore`) or has none.
pub(super) fn ext_of(path: &str) -> String {
    let name = glint_model::paths::base_name(path);
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.get(dot + 1..).unwrap_or("").to_lowercase(),
        _ => String::new(),
    }
}

/// A file's name as the accessibility tree reads it.
pub(super) fn name_of(path: &str) -> SharedString {
    SharedString::from(glint_model::paths::base_name(path).to_string())
}

/// The listing's entry for a path we only know the name of, for the kind of file it is.
pub(super) fn entry_of(path: &str) -> glint_model::entries::FileEntry {
    glint_model::entries::with_details(
        glint_model::entries::RawEntry {
            name: glint_model::paths::base_name(path).into(),
            path: Some(path.into()),
            ..Default::default()
        },
        "",
    )
}

/// Whether the file is read out of an archive: its parent is in one. A zip file itself is a file like any other.
pub(super) fn is_archived_path(path: &str) -> bool {
    use glint_model::paths::{in_archive_path, parent_path};
    in_archive_path(&parent_path(path))
}

/// What is still being read (`Waiting`): nothing at first, a spinner once it has taken a moment.
pub(super) fn waiting(started: Instant, what: Option<SharedString>, cx: &App) -> AnyElement {
    if started.elapsed() < SPINNER_DELAY {
        return div().size_full().into_any_element();
    }
    let t = theme::tokens(cx);
    let label = what.clone().unwrap_or_else(|| t!("Loading…"));
    col()
        .id("preview-waiting")
        .role(Role::Status)
        .aria_label(label)
        .test_support()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(3.))
        .p(space(6.))
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        .child(Spinner::new().color(t.primary))
        .children(what.map(|what| div().text_center().child(what)))
        .into_any_element()
}

/// Redraws `view` once the spinner's delay has passed. Nothing in tests, where the spinner shows at once.
pub(super) fn redraw_after_delay<V: 'static>(cx: &mut Context<V>) {
    if SPINNER_DELAY.is_zero() {
        return;
    }
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(SPINNER_DELAY).await;
        this.update(cx, |_, cx| cx.notify()).ok();
    })
    .detach();
}

/// A message in the middle of the pane (`Centered`), named for screen readers by the message itself.
pub(super) fn note_centered(id: &'static str, text: SharedString, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    col()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(3.))
        .p(space(6.))
        .text_center()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        .child(text)
        .into_any_element()
}

/// The file's kind, large, with why it isn't shown. (The archive password form under a note asking for one is
/// `probe.rs`'s `Failed` body.)
pub(super) fn big_icon(path: &str, note: Option<SharedString>, cx: &App) -> AnyElement {
    let kind = glint_model::file_types::kind_of(&entry_of(path));
    let t = theme::tokens(cx);
    col()
        .id("preview-big-icon")
        .role(Role::Group)
        .aria_label(note.clone().unwrap_or_else(|| name_of(path)))
        .test_support()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(3.))
        .p(space(6.))
        .text_center()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        .child(crate::art::kind(kind, px(88.), cx))
        .children(note.map(|note| div().max_w(space(96.)).child(note)))
        .into_any_element()
}

/// A read of a file's start as text: the path and the encoding to read it as (None: as detected). `E` is why a read
/// failed: glint-core's error, or words (the README card's sources).
pub type TextSource<E = String> =
    Arc<dyn Fn(String, Option<String>) -> Pin<Box<dyn Future<Output = Result<TextRead, E>> + Send>> + Send + Sync>;

/// Why a file's text couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] glint_core::fsx::Error),
    /// A source that says why in words.
    #[error("{0}")]
    Told(String),
}

impl From<String> for TextError {
    fn from(reason: String) -> Self {
        TextError::Told(reason)
    }
}

/// `source` with its failures as [`TextError`]s.
pub(super) fn typed_source<E: Into<TextError> + Send + 'static>(source: TextSource<E>) -> TextSource<TextError> {
    Arc::new(move |path, encoding| {
        let read = source(path, encoding);
        Box::pin(async move { read.await.map_err(Into::into) })
    })
}

/// glint-core's `read_text_preview`, as a [`TextSource`] (the first [`TEXT_BYTES`] of the file).
pub fn core_text_source() -> TextSource<glint_core::fsx::Error> {
    Arc::new(|path, encoding| Box::pin(glint_core::fsx::read_text_preview(path, TEXT_BYTES, encoding)))
}

/// A conversion to UTF-8: the files and the encoding to read them as (None: as detected). The app uses core's;
/// tests pass fakes through `init_convert_with`.
pub type Convert = Arc<dyn Fn(Vec<String>, Option<String>) -> Fut<Report, ConvertError> + Send + Sync>;

/// Why a conversion to UTF-8 made nothing.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    /// There is no main window or no core to run it, in `action_run`'s words.
    #[error("{0}")]
    Unavailable(String),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Convert(#[from] glint_core::textenc::Error),
}

struct SharedConvert(Convert);

impl Global for SharedConvert {}

/// Sets the conversion in use (tests pass a fake). [`converter`] gives core's if this was never called.
#[cfg(test)]
pub fn init_convert_with(cx: &mut App, convert: Convert) {
    cx.set_global(SharedConvert(convert));
}

/// The conversion in use: glint-core's `text_to_utf8`, replacing the files, owned by the main window.
fn converter(cx: &App) -> Convert {
    if let Some(shared) = cx.try_global::<SharedConvert>() {
        return shared.0.clone();
    }
    match cx.try_global::<core_bridge::Core>() {
        Some(core) => {
            let app = core.app.clone();
            Arc::new(move |files, encoding| match action_run::main_window(&app) {
                Ok(window) => {
                    // The progress is not shown; the receiver goes, and core ignores a send that fails.
                    let (progress, _) = core_bridge::stream();
                    let converting = glint_core::textenc::text_to_utf8(
                        window,
                        files.into_iter().map(PathBuf::from).collect(),
                        encoding,
                        Output::Replace,
                        progress,
                    );
                    Box::pin(on_core::try_run(converting))
                }
                Err(reason) => Box::pin(async move { Err(ConvertError::Unavailable(reason)) }),
            })
        }
        None => Arc::new(|_, _| Box::pin(async { action_run::no_core().await.map_err(ConvertError::Unavailable) })),
    }
}

/// Whether the encoding menu offers Convert to UTF-8 for the file at `path`, read as `encoding` (None: plain
/// UTF-8): a file on this PC (not in an archive, the Recycle Bin, a connection or a closed folder) that isn't
/// UTF-8 already.
pub fn can_convert_to_utf8(path: &str, encoding: Option<&str>) -> bool {
    let entry = entry_of(path);
    let local = !is_archived_path(path)
        && !glint_model::entries::is_recycled(&entry)
        && !glint_model::entries::is_closed(&entry);
    local && encoding.is_some_and(|label| !label.eq_ignore_ascii_case("utf-8"))
}

/// Convert to UTF-8: `paths` rewritten as UTF-8, read as `encoding` (None: as detected), the originals recycled. A
/// conversion offers Undo; one that fails says why. The task ends with whether anything was made.
pub fn convert_to_utf8(paths: Vec<String>, encoding: Option<String>, window: &mut Window, cx: &mut App) -> Task<bool> {
    let call = converter(cx)(paths, encoding);
    window.spawn(cx, async move |cx| {
        let outcome = call.await;
        cx.update(|window, cx| converted(outcome, window, cx)).unwrap_or(false)
    })
}

/// Tells the person how a conversion went; whether it made anything.
fn converted(outcome: Result<Report, ConvertError>, window: &mut Window, cx: &mut App) -> bool {
    let report = match outcome {
        Ok(report) => report,
        Err(error) => {
            window.push_notification(
                Notification::error(error.to_string()).title(t!("Couldn't convert it to UTF-8")),
                cx,
            );
            return false;
        }
    };
    let made = report.made.len();
    if made > 0 {
        let what = if made > 1 {
            t!("converting {count} files to UTF-8", count = made)
        } else {
            t!("converting it to UTF-8")
        };
        action_run::offer_undo(&report, &what, window, cx);
    }
    if let Some((_, reason)) = report.failed.first() {
        let title = if made > 0 {
            t!("{count} not converted", count = report.failed.len())
        } else {
            t!("Couldn't convert it to UTF-8")
        };
        window.push_notification(Notification::error(reason.clone()).title(title), cx);
    }
    made > 0
}

/// Scrolls a scroll handle's content a page (0.85 of what shows), as Page Down and Page Up do in Quick Look.
/// Returns whether it moved.
pub(super) fn page_scroll(handle: &ScrollHandle, down: bool) -> bool {
    let max = handle.max_offset().y;
    let viewport = handle.bounds().size.height;
    if max <= px(0.) {
        return false;
    }
    let offset = handle.offset();
    let step = viewport * 0.85;
    let top = if down { offset.y - step } else { offset.y + step }.clamp(-max, px(0.));
    if top == offset.y {
        return false;
    }
    handle.set_offset(point(offset.x, top));
    true
}

/// [`page_scroll`] for a `uniform_list`'s handle.
pub(super) fn page_list(handle: &UniformListScrollHandle, down: bool) -> bool {
    let base = handle.0.borrow().base_handle.clone();
    page_scroll(&base, down)
}

/// `px` from the reading direction's end edge, for something placed over a corner of its parent.
pub(super) fn at_end(element: Div, offset: Rems) -> Div {
    if i18n::is_rtl() {
        element.left(offset)
    } else {
        element.right(offset)
    }
}

/// What the previewer is showing.
enum Load {
    /// Still reading.
    Waiting,
    /// The read failed, with why.
    Failed(TextError),
    /// Not text: its bytes (Windows' previewer for it is the frame's to offer).
    Binary(Entity<HexPreview>),
    /// "This file is empty."
    Empty,
    /// The text, in the editor.
    Shown(Shown),
}

/// A file's text on screen.
struct Shown {
    editor: Entity<EditorState>,
    /// All that was read, for Copy (the editor holds the first [`TEXT_LINES`] lines).
    full_text: SharedString,
    /// The read stopped at [`TEXT_BYTES`].
    truncated: bool,
    /// More than [`TEXT_LINES`] lines were read.
    cut: bool,
    /// What it was read as, when not plain UTF-8.
    encoding: Option<String>,
    /// Whether that was a guess.
    guessed: bool,
}

/// Text and code, highlighted with the kit's Editor (read-only).
pub struct TextPreview {
    path: String,
    source: TextSource<TextError>,
    state: Load,
    started: Instant,
    /// The encoding picked from the menu (None: as detected).
    encoding: Option<String>,
    wrap: bool,
    copied: bool,
    /// The encoding menu while it is open.
    menu: Option<OpenMore>,
    /// Which read is current: an answer for an older one is dropped.
    generation: u64,
    read: Keep<Task<()>>,
    convert: Keep<Task<()>>,
    copied_reset: Keep<Task<()>>,
    _settings: Subscription,
    /// A search's line pressed in the list is shown here when it is this file's (`preview::Spot`).
    _spot: Subscription,
}

impl TextPreview {
    /// The previewer for the file at `path`. Reading happens in the background; the view shows its loading state
    /// until then.
    pub fn new(path: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(path, core_text_source(), window, cx)
    }

    /// [`TextPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source<E: Into<TextError> + Send + 'static>(
        path: String,
        source: TextSource<E>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = cx.observe_global_in::<state::UiState>(window, TextPreview::apply_settings);
        let spot = cx.observe_global::<super::Spot>(TextPreview::show_spot);
        let mut this = Self {
            path,
            source: typed_source(source),
            state: Load::Waiting,
            started: Instant::now(),
            encoding: None,
            wrap: false,
            copied: false,
            menu: None,
            generation: 0,
            read: Keep::default(),
            convert: Keep::default(),
            copied_reset: Keep::default(),
            _settings: settings,
            _spot: spot,
        };
        this.read(window, cx);
        this
    }

    /// Shows the line a search's result named, if it is a line of this file and nobody has shown it yet: the
    /// editor scrolls to it and selects it. The keyboard stays where it is (in the list).
    fn show_spot(&mut self, cx: &mut Context<Self>) {
        let Load::Shown(shown) = &self.state else { return };
        let line = match cx.try_global::<super::Spot>() {
            Some(spot) if !spot.shown && glint_model::paths::same_path(&spot.path, &self.path) => spot.line,
            _ => return,
        };
        let editor = shown.editor.clone();
        // Marked first: marking it tells every previewer again, and this one must not answer twice.
        cx.global_mut::<super::Spot>().shown = true;
        editor.update(cx, |editor, cx| {
            editor.reveal_line(usize::try_from(line.saturating_sub(1)).unwrap_or(0), cx);
        });
        cx.notify();
    }

    /// Whether the text is read (shown, or why not): not still waiting for the first read.
    pub fn is_ready(&self) -> bool {
        !matches!(self.state, Load::Waiting)
    }

    /// Scrolls the text a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        match &self.state {
            Load::Shown(shown) => shown.editor.update(cx, |editor, cx| {
                let offset = editor.scroll_offset();
                let step = editor.input_bounds().size.height * 0.85;
                let y = (if down { offset.y - step } else { offset.y + step }).min(px(0.));
                if y == offset.y {
                    return false;
                }
                editor.set_scroll_offset(point(offset.x, y), cx);
                true
            }),
            Load::Binary(hex) => hex.update(cx, |hex, cx| hex.page(down, cx)),
            _ => false,
        }
    }

    /// Whether long lines wrap (off at first).
    #[cfg(test)]
    pub fn wrapping(&self) -> bool {
        self.wrap
    }

    /// Wraps long lines or scrolls them sideways.
    pub fn set_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap = wrap;
        if let Load::Shown(shown) = &self.state {
            shown
                .editor
                .update(cx, |editor, cx| editor.set_soft_wrap(wrap, window, cx));
        }
        cx.notify();
    }

    /// Reads the file as `label` says (an encoding's name from [`ENCODINGS`]).
    pub fn set_encoding(&mut self, label: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding = label;
        self.menu = None;
        self.read(window, cx);
    }

    /// What the file was read as, when it isn't plain UTF-8, and whether that was a guess.
    #[cfg(test)]
    pub fn encoding_read(&self) -> Option<(&str, bool)> {
        match &self.state {
            Load::Shown(shown) => shown.encoding.as_deref().map(|e| (e, shown.guessed)),
            _ => None,
        }
    }

    /// The lines on screen, when there are some.
    #[cfg(test)]
    pub fn shown_text(&self, cx: &App) -> Option<SharedString> {
        match &self.state {
            Load::Shown(shown) => Some(shown.editor.read(cx).value()),
            _ => None,
        }
    }

    /// Convert to UTF-8: the file read as `read_as` is rewritten in its place; when that made it, it is read again as
    /// detected (UTF-8 now).
    fn convert(&mut self, read_as: String, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let task = convert_to_utf8(vec![self.path.clone()], Some(read_as), window, cx);
        self.convert.hold(cx.spawn_in(window, async move |this, cx| {
            if task.await {
                this.update_in(cx, |this, window, cx| this.set_encoding(None, window, cx))
                    .ok();
            }
        }));
        cx.notify();
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.state = Load::Waiting;
        self.started = Instant::now();
        let read = (self.source)(self.path.clone(), self.encoding.clone());
        self.read.hold(cx.spawn_in(window, async move |this, cx| {
            let result = on_core::try_run(read).await;
            this.update_in(cx, |this, window, cx| {
                if this.generation == generation {
                    this.arrived(result, window, cx);
                }
            })
            .ok();
        }));
        redraw_after_delay(cx);
        cx.notify();
    }

    /// The read has an answer.
    fn arrived(&mut self, result: Result<TextRead, TextError>, window: &mut Window, cx: &mut Context<Self>) {
        self.state = match result {
            Err(error) => Load::Failed(error),
            Ok(read) if read.binary => {
                let path = self.path.clone();
                Load::Binary(cx.new(|cx| HexPreview::new(path, window, cx)))
            }
            Ok(read) if read.text.is_empty() => Load::Empty,
            Ok(read) => Load::Shown(self.show(read, window, cx)),
        };
        // A search's line was pressed for this file while it was being read.
        self.show_spot(cx);
        cx.notify();
    }

    /// The editor for a read.
    fn show(&self, read: TextRead, window: &mut Window, cx: &mut Context<Self>) -> Shown {
        let lines = read.text.split('\n').count();
        let cut = lines > TEXT_LINES;
        // Lines end with \n in the editor; the \r of a Windows file isn't a character to draw.
        let shown: String = if cut {
            read.text.split('\n').take(TEXT_LINES).collect::<Vec<_>>().join("\n")
        } else {
            read.text.clone()
        };
        let shown = shown.replace("\r\n", "\n");
        let language = editor_language(language_for(&ext_of(&self.path)));
        let numbers = state::settings(cx).text_search.show_line_numbers;
        let wrap = self.wrap;
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .line_number(numbers)
                .soft_wrap(wrap)
                .searchable(false)
                .folding(false);
            if let Some(language) = language {
                editor = editor.language(language);
            }
            editor.default_value(shown)
        });
        editor.update(cx, |editor, cx| editor.set_readonly(true, cx));
        Shown {
            editor,
            full_text: read.text.into(),
            truncated: read.truncated,
            cut,
            encoding: read.encoding,
            guessed: read.guessed,
        }
    }

    /// A setting changed: the line numbers follow `showLineNumbers`.
    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = state::settings(cx).text_search.show_line_numbers;
        if let Load::Shown(shown) = &self.state {
            shown
                .editor
                .update(cx, |editor, cx| editor.set_line_number(numbers, window, cx));
        }
        cx.notify();
    }

    /// Copy: all the text that was read, to the clipboard, with a check mark for a moment.
    fn copy_text(&mut self, cx: &mut Context<Self>) {
        let Load::Shown(shown) = &self.state else { return };
        cx.write_to_clipboard(ClipboardItem::new_string(shown.full_text.to_string()));
        self.copied = true;
        cx.notify();
        if SPINNER_DELAY.is_zero() {
            // Tests: no timer; the mark stays so it can be looked at.
            return;
        }
        self.copied_reset.hold(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1400)).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The encoding menu's rows: Convert to UTF-8 when the file isn't UTF-8, then what it can be read as.
    fn encoding_nodes(&self) -> Vec<Node> {
        let Load::Shown(shown) = &self.state else {
            return Vec::new();
        };
        let current = shown.encoding.clone().unwrap_or_default();
        let mut nodes = Vec::new();
        if can_convert_to_utf8(&self.path, shown.encoding.as_deref()) {
            nodes.push(Node::Item(more::row_of(
                CONVERT_ROW,
                t!("Convert to UTF-8"),
                IconName::FileCheck,
            )));
            nodes.push(Node::Separator);
        }
        nodes.push(Node::Heading(t!("Read as")));
        for (label, name) in ENCODINGS {
            let mut row = Entry::new(
                name.into(),
                IconName::Languages,
                more::pick(&format!("{READ_AS}{label}")),
            );
            row.icon = None;
            nodes.push(Node::Item(row.checked(label.eq_ignore_ascii_case(&current))));
        }
        nodes
    }

    /// Opens the encoding menu below the click.
    fn open_encoding_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Load::Shown(shown) = &self.state else { return };
        let read_as = shown.encoding.clone().unwrap_or_default();
        self.menu = more::open(
            self.encoding_nodes(),
            t!("Text encoding"),
            at,
            window,
            cx,
            move |this, id, window, cx| {
                this.menu = None;
                cx.notify();
                match id.as_deref() {
                    Some(CONVERT_ROW) => this.convert(read_as.clone(), window, cx),
                    Some(id) => {
                        if let Some(label) = id.strip_prefix(READ_AS) {
                            this.set_encoding(Some(label.to_string()), window, cx);
                        }
                    }
                    None => {}
                }
            },
        );
        cx.notify();
    }

    /// The buttons over the text's corner: encoding, wrap, copy.
    fn toolbar(&self, shown: &Shown, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let encoding = shown.encoding.as_ref().map(|label| {
            let name = encoding_name(label);
            let tip = if shown.guessed {
                t!("Detected as {name}: choose another", name = name)
            } else {
                t!("Read as {name}: choose another", name = name)
            };
            Button::new("text-encoding")
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(t.muted.opacity(0.))
                        .foreground(
                            theme::tailwind(if t.dark { "amber-400" } else { "amber-700" }).unwrap_or(t.foreground),
                        )
                        .hover(t.muted)
                        .active(t.muted),
                )
                .compact()
                .icon(IconName::Languages)
                .label(isolate(name))
                .tooltip(tip.clone())
                .accessibility_label(tip)
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    let at = event.position() + point(px(0.), px(16.));
                    this.open_encoding_menu(at, window, cx);
                }))
        });
        let wrap = self.wrap;
        let wrap_tip = if wrap {
            t!("Unwrap lines (scroll horizontally)")
        } else {
            t!("Wrap long lines")
        };
        let wrap_button = Button::new("text-wrap")
            .ghost()
            .compact()
            .icon(IconName::TextWrap)
            .selected(wrap)
            .tooltip(wrap_tip.clone())
            .accessibility_label(wrap_tip)
            .on_click(cx.listener(|this, _, window, cx| {
                let wrap = !this.wrap;
                this.set_wrap(wrap, window, cx);
            }));
        let copy_tip = t!("Copy text to clipboard");
        let copy_button = Button::new("text-copy")
            .ghost()
            .compact()
            .icon(if self.copied { IconName::Check } else { IconName::Copy })
            .tooltip(copy_tip.clone())
            .accessibility_label(copy_tip)
            .on_click(cx.listener(|this, _, _, cx| this.copy_text(cx)));
        row_start()
            .id("text-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Text tools"))
            .test_support()
            .occlude()
            .gap(space(0.5))
            .p(space(0.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .bg(t.card.opacity(0.9))
            .children(encoding)
            .child(wrap_button)
            .child(copy_button)
    }
}

impl Render for TextPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col().id("text-preview").size_full().min_h_0();
        let body = match &self.state {
            Load::Waiting => waiting(self.started, None, cx),
            Load::Failed(error) => big_icon(&self.path, Some(error.to_string().into()), cx),
            Load::Binary(hex) => hex.clone().into_any_element(),
            Load::Empty => note_centered("text-empty", t!("This file is empty."), cx),
            Load::Shown(shown) => {
                let toolbar = at_end(
                    div().absolute().top(space(2.)).child(self.toolbar(shown, &t, cx)),
                    space(3.),
                );
                let note = (shown.cut || shown.truncated).then(|| {
                    let text = t!("Preview shows the beginning of the file. Open it to see the rest.");
                    div()
                        .id("text-shows-start")
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .test_support()
                        .px(space(4.))
                        .pb(space(3.))
                        .pt(space(1.))
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(text)
                });
                col()
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                Editor::new(&shown.editor)
                                    .readonly(true)
                                    .appearance(false)
                                    .bordered(false)
                                    .aria_label(name_of(&self.path))
                                    .text_size(rems(0.8125))
                                    .size_full(),
                            )
                            .child(toolbar),
                    )
                    .children(note)
                    .into_any_element()
            }
        };
        let menu = self.menu.as_ref().map(more::element);
        root.text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollDown, _, cx| {
                this.page(true, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(false, cx);
            }))
            .child(body)
            .children(menu)
    }
}

#[cfg(test)]
mod tests;
