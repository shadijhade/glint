//! Text and code, highlighted with the kit's Editor (read-only).
//!
//! The view is given the start of the file, read already ([`Start`]), and shows the first 2,000 lines of it, with a note
//! that says so. It reads the file again itself only to show it in another encoding.

use super::more::{self, OpenMore};
use super::on_core::{self, TaskError};
use super::previewer::Previewer;
use super::sources::read_text;
use super::states::only_the_start;
use crate::components::menus::kinds::on_disk;
use crate::components::menus::{Entry, Node};
use crate::dialogs::action_run::{self, CoreError, Fut};
use crate::explorer::UndoWhat;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{Editor, EditorState};
use crate::theme::Tailwind;
use crate::{actions, clipboard, core_bridge, i18n, state, t, theme};
use glint_core::actions::{Output, Report};
use glint_core::fsx::TextPreview as TextRead;
use glint_model::cut::Cut;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::paths::into_text;
use gpui_kit::Task;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How many lines of a file are shown.
pub const TEXT_LINES: usize = 2000;
/// How long the check mark of a copy stays.
const COPIED_FOR: Duration = Duration::from_millis(1400);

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
#[must_use]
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
#[must_use]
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

/// A row of the encoding menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EncodingRow {
    /// Converts the file to UTF-8.
    Convert,
    /// Reads the file as the encoding with this label (one of [`ENCODINGS`]).
    ReadAs(&'static str),
}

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
#[must_use]
pub fn encoding_name(label: &str) -> String {
    ENCODINGS
        .iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(label))
        .map_or_else(|| label.to_string(), |(_, name)| (*name).to_string())
}

/// A conversion to UTF-8: the files and the encoding to read them as (None: as detected). The app uses core's;
/// tests pass fakes through `init_convert_with`.
pub type Convert = Arc<dyn Fn(Vec<String>, Option<String>) -> Fut<Report, ConvertError> + Send + Sync>;

/// Why a conversion to UTF-8 made nothing.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    /// There is no main window or no core to run it.
    #[error(transparent)]
    Unavailable(#[from] CoreError),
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

/// Whether the encoding menu offers Convert to UTF-8 for `entry`, read as `encoding` (None for plain UTF-8). It does
/// for a file on disk, not in an archive, the Recycle Bin or a closed folder, that isn't UTF-8 already.
#[must_use]
pub fn can_convert_to_utf8(entry: &FileEntry, encoding: Option<&str>) -> bool {
    !entry.dir && on_disk(entry) && encoding.is_some_and(|label| !label.eq_ignore_ascii_case("utf-8"))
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
        let done = t!("Converted {files} to UTF-8", files = plural(made, "file"));
        action_run::offer_undo(&report, UndoWhat::ConvertToUtf8(made), done, window, cx);
    }
    if let Some((_, reason)) = report.failed.first() {
        let title = failure_title(made, report.failed.len());
        window.push_notification(Notification::error(reason.clone()).title(title), cx);
    }
    if let Some((_, reason)) = report.marks_left.first() {
        let files = plural(report.marks_left.len(), "file");
        window.push_notification(
            Notification::error(reason.clone()).title(t!("The marks of {files} didn't come along", files = files)),
            cx,
        );
    }
    made > 0
}

/// The title over why a conversion failed: how many files weren't converted when others were, or that it couldn't
/// be done at all.
fn failure_title(made: usize, failed: usize) -> SharedString {
    if made > 0 {
        t!("{files} not converted", files = plural(failed, "file"))
    } else {
        t!("Couldn't convert it to UTF-8")
    }
}

/// `px` from the reading direction's end edge, for something placed over a corner of its parent.
pub(super) fn at_end(element: Div, offset: Rems) -> Div {
    if i18n::is_rtl() {
        element.left(offset)
    } else {
        element.right(offset)
    }
}

/// The start of a text file, ready to show.
pub struct Start {
    /// All that was read, for Copy.
    text: SharedString,
    /// What the editor holds: the first [`TEXT_LINES`] lines, each ended by `\n` alone.
    lines: SharedString,
    /// The file goes on past `lines`.
    more: bool,
    /// What it was read as, when not plain UTF-8.
    encoding: Option<String>,
    /// Whether that was a guess.
    guessed: bool,
}

impl Start {
    /// Readies what was read. It goes over the whole text, which isn't work for the UI thread.
    #[must_use]
    pub fn of(read: TextRead) -> Self {
        let text = SharedString::from(read.text);
        // Where the last line shown ends, when another follows it.
        let end = text
            .match_indices('\n')
            .nth(TEXT_LINES - 1)
            .map(|(at, _)| at)
            .filter(|at| at + 1 < text.len());
        let shown = end.map_or(text.as_str(), |end| text.cut(..end));
        // Lines end with \n in the editor; the \r of a Windows file isn't a character to draw.
        let lines = if shown.contains('\r') {
            let shown = end.and_then(|_| shown.strip_suffix('\r')).unwrap_or(shown);
            shown.replace("\r\n", "\n").into()
        } else if end.is_some() {
            shown.to_owned().into()
        } else {
            text.clone()
        };
        Self {
            lines,
            more: end.is_some() || read.truncated,
            encoding: read.encoding,
            guessed: read.guessed,
            text,
        }
    }
}

/// Text and code, highlighted with the kit's Editor (read-only).
pub struct TextPreview {
    /// The file as its listing has it, whose attributes say whether it can be rewritten where it is.
    entry: FileEntry,
    start: Start,
    editor: Entity<EditorState>,
    wrap: bool,
    copied: bool,
    /// The encoding menu while it is open.
    menu: Option<OpenMore>,
    /// The file being read again, in another encoding.
    read: Keep<Task<()>>,
    convert: Keep<Task<()>>,
    copied_reset: Keep<Task<()>>,
    _settings: Subscription,
    /// A search's line pressed in the list is shown here when it is this file's (`preview::Spot`).
    _spot: Subscription,
}

impl TextPreview {
    /// The text of `entry`'s file, whose start has been read.
    pub fn new(entry: &FileEntry, start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.observe_global_in::<state::UiState>(window, TextPreview::apply_settings);
        let spot = cx.observe_global::<super::Spot>(TextPreview::show_spot);
        let numbers = state::settings(cx).text_search.show_line_numbers;
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .line_number(numbers)
                .soft_wrap(false)
                .searchable(false)
                .folding(false);
            if let Some(language) = editor_language(language_for(entry.ext())) {
                editor = editor.language(language);
            }
            editor.default_value(start.lines.clone())
        });
        editor.update(cx, |editor, cx| editor.set_readonly(true, cx));
        let mut this = Self {
            entry: entry.clone(),
            start,
            editor,
            wrap: false,
            copied: false,
            menu: None,
            read: Keep::default(),
            convert: Keep::default(),
            copied_reset: Keep::default(),
            _settings: settings,
            _spot: spot,
        };
        // A search's line was pressed for this file while it was being read.
        this.show_spot(cx);
        this
    }

    /// Shows the line a search's result named, if it is a line of this file and nobody has shown it yet: the
    /// editor scrolls to it and selects it. The keyboard stays where it is (in the list).
    fn show_spot(&mut self, cx: &mut Context<Self>) {
        let line = match cx.try_global::<super::Spot>() {
            Some(spot) if !spot.shown && glint_model::paths::same_path(&spot.path, &self.path()) => spot.line,
            _ => return,
        };
        // Marked first: marking it tells every previewer again, and this one must not answer twice.
        cx.global_mut::<super::Spot>().shown = true;
        self.editor.update(cx, |editor, cx| {
            editor.reveal_line(usize::try_from(line.saturating_sub(1)).unwrap_or(0), cx);
        });
        cx.notify();
    }

    /// Whether long lines wrap (off at first).
    #[cfg(test)]
    #[must_use]
    pub fn wrapping(&self) -> bool {
        self.wrap
    }

    /// Wraps long lines or scrolls them sideways.
    pub fn set_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap = wrap;
        self.editor
            .update(cx, |editor, cx| editor.set_soft_wrap(wrap, window, cx));
        cx.notify();
    }

    /// What the file was read as, when it isn't plain UTF-8, and whether that was a guess.
    #[cfg(test)]
    #[must_use]
    pub fn encoding_read(&self) -> Option<(&str, bool)> {
        self.start.encoding.as_deref().map(|label| (label, self.start.guessed))
    }

    /// The lines on screen.
    #[cfg(test)]
    pub fn shown_text(&self, cx: &App) -> SharedString {
        self.editor.read(cx).value()
    }

    /// The file's path as glint-core takes it, which is text.
    fn path(&self) -> String {
        into_text(self.entry.path.clone())
    }

    /// Convert to UTF-8: the file read as `read_as` is rewritten in its place; when that made it, it is read again as
    /// detected (UTF-8 now).
    fn convert(&mut self, read_as: String, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let task = convert_to_utf8(vec![self.path()], Some(read_as), window, cx);
        self.convert.hold(cx.spawn_in(window, async move |this, cx| {
            if task.await {
                this.update_in(cx, |this, window, cx| this.read_as(None, window, cx))
                    .ok();
            }
        }));
        cx.notify();
    }

    /// Reads the file again as `encoding` (a name from [`ENCODINGS`]; None: as detected). The text on screen stays
    /// until the new one is in, and for good if the file can't be read, which a notice then says.
    pub fn read_as(&mut self, encoding: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let ready = |read: TextRead| (!read.binary).then(|| Start::of(read));
        let reading = read_text(&self.entry.path, encoding, ready, cx);
        self.read.hold(cx.spawn_in(window, async move |this, cx| {
            let reason = match reading.await {
                Ok(Some(start)) => {
                    this.update_in(cx, |this, window, cx| this.show(start, window, cx)).ok();
                    return;
                }
                Ok(None) => t!("It isn't a text file").to_string(),
                Err(error) => error.to_string(),
            };
            this.update_in(cx, |_, window, cx| {
                let notice = Notification::error(reason).title(t!("Couldn't read the text"));
                window.push_notification(notice, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Shows `start` in place of what was read before.
    fn show(&mut self, start: Start, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |editor, cx| editor.set_value(start.lines.clone(), window, cx));
        self.start = start;
        cx.notify();
    }

    /// A setting changed: the line numbers follow `showLineNumbers`.
    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = state::settings(cx).text_search.show_line_numbers;
        self.editor
            .update(cx, |editor, cx| editor.set_line_number(numbers, window, cx));
        cx.notify();
    }

    /// Copy: all the text that was read, to the clipboard, with a check mark for a moment, or says in `window` that
    /// it wasn't copied.
    fn copy_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copied = clipboard::copy_text(cx, self.start.text.to_string()).is_ok();
        cx.notify();
        if !self.copied {
            // No mark from an earlier copy stays to say otherwise.
            window.push_notification(clipboard::not_copied(t!("Couldn't copy the text")), cx);
            return;
        }
        self.copied_reset.hold(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The encoding menu's rows: Convert to UTF-8 when the file isn't UTF-8, then what it can be read as.
    fn encoding_nodes(&self) -> Vec<Node> {
        let current = self.start.encoding.as_deref().unwrap_or_default();
        let mut nodes = Vec::new();
        if can_convert_to_utf8(&self.entry, self.start.encoding.as_deref()) {
            nodes.push(Node::Item(Entry::pick(
                t!("Convert to UTF-8"),
                IconName::FileCheck,
                EncodingRow::Convert,
            )));
            nodes.push(Node::Separator);
        }
        nodes.push(Node::Heading(t!("Read as")));
        for (label, name) in ENCODINGS {
            let mut row = Entry::pick(name.into(), IconName::Languages, EncodingRow::ReadAs(label));
            row.icon = None;
            nodes.push(Node::Item(row.checked(label.eq_ignore_ascii_case(current))));
        }
        nodes
    }

    /// Opens the encoding menu below the click.
    fn open_encoding_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let read_as = self.start.encoding.clone().unwrap_or_default();
        self.menu = more::open(
            self.encoding_nodes(),
            t!("Text encoding"),
            at,
            window,
            cx,
            move |this, row, window, cx| {
                this.menu = None;
                cx.notify();
                match row {
                    Some(EncodingRow::Convert) => this.convert(read_as.clone(), window, cx),
                    Some(EncodingRow::ReadAs(label)) => this.read_as(Some(label.to_string()), window, cx),
                    None => {}
                }
            },
        );
        cx.notify();
    }

    /// The buttons over the text's corner: encoding, wrap, copy.
    fn toolbar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let encoding = self.start.encoding.as_ref().map(|label| {
            let name = encoding_name(label);
            let tip = if self.start.guessed {
                t!("Detected as {name}: choose another", name = name)
            } else {
                t!("Read as {name}: choose another", name = name)
            };
            Button::new("text-encoding")
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(t.muted.opacity(0.))
                        .foreground(if t.dark { Tailwind::Amber400 } else { Tailwind::Amber700 }.hsla())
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
            .on_click(cx.listener(|this, _, window, cx| this.copy_text(window, cx)));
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

impl Previewer for TextPreview {
    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.editor.update(cx, |editor, cx| {
            let offset = editor.scroll_offset();
            let step = editor.input_bounds().size.height * 0.85;
            let y = page.moved(offset.y, step).min(px(0.));
            if y == offset.y {
                return false;
            }
            editor.set_scroll_offset(point(offset.x, y), cx);
            true
        })
    }
}

impl Render for TextPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let toolbar = at_end(div().absolute().top(space(2.)).child(self.toolbar(&t, cx)), space(3.));
        col()
            .id("text-preview")
            .size_full()
            .min_h_0()
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollDown, _, cx| {
                this.page(Page::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(Page::Up, cx);
            }))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        Editor::new(&self.editor)
                            .readonly(true)
                            .appearance(false)
                            .bordered(false)
                            .aria_label(self.entry.name.clone())
                            .text_size(rems(0.8125))
                            .size_full(),
                    )
                    .child(toolbar),
            )
            .children(self.start.more.then(|| only_the_start(cx)))
            .children(self.menu.as_ref().map(more::element))
    }
}

#[cfg(test)]
mod tests;
