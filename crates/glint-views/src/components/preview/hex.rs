//! A file's bytes as hex and text, virtualized.
//!
//! A row is three pieces of text (offset, hex, characters) drawn in the monospace font, so the columns line up
//! by themselves; each byte's color is a text run, and a click is turned into a byte by asking the text where
//! it was hit. The rows stay left to right in the Arabic interface, because bytes are not Arabic.
//!
//! A big file is read 64 KB at a time, a window as soon as a row of it is drawn, and only the 256 windows nearest the
//! rows on screen are kept. A page of rows is [`PAGE_ROWS`] long, because GPUI places rows with 32-bit pixels, which
//! are exact only up to 16 million of them, so a page can't be a million rows.

use super::details::size_and_bytes;
use super::on_core::{self, TaskError};
use super::previewer::Previewer;
use super::states::{Waiting, big_icon, empty};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::archive::ExtractPurpose;
use glint_model::entries::{FileEntry, is_archived};
use glint_model::format::{format_count, format_size};
use glint_model::hex::{ByteClass, byte_char, byte_class, hex, parse_offset};
use glint_model::paths::into_text;
use gpui_kit::{HighlightStyle, ScrollStrategy, StyledText, Task, TextLayout, UniformListScrollHandle};
use std::cell::Cell;
use std::collections::HashMap;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

/// How many bytes are read at a time (`WINDOW`).
pub const WINDOW: u64 = 64 * 1024;
/// How many rows a page holds, 2^18: 5 million pixels of rows, which 32-bit pixels place exactly.
pub const PAGE_ROWS: u64 = 1 << 18;
/// How many windows are kept: 16 MB of bytes.
const KEPT_WINDOWS: usize = 256;
/// A row's height (`LINE`, 20 px at the usual size).
const LINE: Rems = rems(1.25);
/// The width from which a row shows 16 bytes; narrower shows 8.
const WIDE: f32 = 540.;

/// A read of `len` bytes of a file from `offset`: the file's size, and the bytes.
pub type BytesSource = Arc<
    dyn Fn(
            String,
            u64,
            u32,
        ) -> Pin<Box<dyn Future<Output = Result<(u64, Vec<u8>), glint_core::filediff::Error>> + Send>>
        + Send
        + Sync,
>;

/// A copy on disk of a file in an archive or on a remote, to read the bytes of.
pub type CopySource = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<String, glint_core::archive::Error>> + Send>> + Send + Sync,
>;

/// Why a file's bytes couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum BytesError {
    #[error(transparent)]
    Task(#[from] TaskError),
    /// A file in an archive couldn't be copied out to be read.
    #[error(transparent)]
    Copy(#[from] glint_core::archive::Error),
    #[error(transparent)]
    Read(#[from] glint_core::filediff::Error),
}

/// What the hex view reads from: glint-core in the app, a fake in tests.
#[derive(Clone)]
pub struct HexSource {
    /// `file_bytes`.
    pub bytes: BytesSource,
    /// `archive_extract` for a preview.
    pub copy: CopySource,
}

/// glint-core's `file_bytes` (at most 1 MB a read) and `archive_extract`.
#[must_use]
pub fn core_hex_source() -> HexSource {
    HexSource {
        bytes: Arc::new(|path, offset, len| Box::pin(glint_core::filediff::file_bytes(path.into(), offset, len))),
        copy: Arc::new(|path| Box::pin(glint_core::archive::archive_extract(path, ExtractPurpose::Preview))),
    }
}

/// A row of bytes as the text drawn, and which bytes are which class.
#[derive(Debug, PartialEq, Eq)]
pub struct RowText {
    /// The offset: eight hex digits.
    pub offset: String,
    /// The bytes in hex, a space after each, and one more after the eighth; missing bytes as blanks.
    pub hex: String,
    /// Each byte's two digits in `hex` (a UTF-8 byte range), by byte.
    pub hex_spans: Vec<(Range<usize>, ByteClass)>,
    /// The bytes as characters, one each (`byte_char`).
    pub chars: String,
    /// Each byte's character in `chars` (a UTF-8 byte range), by byte.
    pub char_spans: Vec<(Range<usize>, ByteClass)>,
}

/// The text of the row starting at `offset`: `cols` bytes wide, `row` holding the bytes there are.
#[must_use]
pub fn row_text(offset: u64, row: &[u8], cols: usize) -> RowText {
    let mut hex_text = String::new();
    let mut hex_spans = Vec::new();
    for k in 0..cols {
        if k == 8 {
            hex_text.push(' ');
        }
        match row.get(k) {
            Some(&byte) => {
                let start = hex_text.len();
                hex_text.push_str(&hex(u64::from(byte), 2));
                hex_spans.push((start..hex_text.len(), byte_class(byte)));
            }
            None => hex_text.push_str("  "),
        }
        if k + 1 < cols {
            hex_text.push(' ');
        }
    }
    let mut chars = String::new();
    let mut char_spans = Vec::new();
    for &byte in row.iter().take(cols) {
        let start = chars.len();
        chars.push(byte_char(byte));
        char_spans.push((start..chars.len(), byte_class(byte)));
    }
    RowText {
        offset: hex(offset, 8),
        hex: hex_text,
        hex_spans,
        chars,
        char_spans,
    }
}

/// Which byte of a row a character of its hex text belongs to (the gap before the ninth goes to the eighth).
fn byte_of_hex_char(index: usize) -> usize {
    let index = if index >= 24 { index.saturating_sub(1) } else { index };
    index / 3
}

/// The color of a class of byte: hexyl's, as the stylesheet had them (`.hx-*`).
fn class_color(class: ByteClass, t: &theme::Tokens) -> Hsla {
    match class {
        ByteClass::Null => t.muted_foreground.opacity(0.55),
        ByteClass::Text => t.tk_number,
        ByteClass::Space | ByteClass::Control => t.tk_tag,
        ByteClass::High => t.tk_attr,
    }
}

/// The text runs of a row's piece: each byte in its class's color, the selected one on a tinted ground.
fn highlights(
    spans: &[(Range<usize>, ByteClass)],
    selected: Option<usize>,
    t: &theme::Tokens,
) -> Vec<(Range<usize>, HighlightStyle)> {
    spans
        .iter()
        .enumerate()
        .map(|(k, (range, class))| {
            let mut style = HighlightStyle {
                color: Some(class_color(*class, t)),
                ..Default::default()
            };
            if selected == Some(k) {
                style.background_color = Some(t.primary.opacity(0.22));
                style.color = Some(t.foreground);
            }
            (range.clone(), style)
        })
        .collect()
}

/// A window of bytes: asked for, or read. One still asked for holds its read, which ends with it.
enum Chunk {
    Loading { _read: Task<()> },
    Loaded(Arc<Vec<u8>>),
}

/// What the bytes are read from.
enum Readable {
    /// A copy of a file in an archive, being made by the task.
    Pending { _copy: Task<()> },
    /// This path.
    Ready(String),
    /// It couldn't be made or read, with why.
    Failed(BytesError),
}

/// A file's bytes as hex and text, virtualized.
pub struct HexPreview {
    entry: FileEntry,
    source: HexSource,
    readable: Readable,
    waiting: Entity<Waiting>,
    size: Option<u64>,
    chunks: HashMap<u64, Chunk>,
    /// The selected byte (`at`).
    at: Option<u64>,
    /// The "Go to" box.
    typed: Entity<InputState>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// The list's size, measured as it is laid out.
    measured: Rc<Cell<Size<Pixels>>>,
    _typed_events: Subscription,
}

impl HexPreview {
    /// The bytes of `entry`'s file, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, core_hex_source(), window, cx)
    }

    /// [`HexPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source(entry: &FileEntry, source: HexSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Go to 0x1F00 or 8192")));
        let events = cx.subscribe_in(&typed, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.go(window, cx);
            }
        });
        // glint-core takes the path as text.
        let path = into_text(entry.path.clone());
        let archived = is_archived(entry);
        let readable = if archived {
            // In an archive, the bytes are read from a copy extracted for the preview.
            let copying = (source.copy)(path);
            Readable::Pending {
                _copy: cx.spawn(async move |this, cx| {
                    let copied = on_core::try_run(copying).await;
                    this.update(cx, |this, cx| this.copied(copied, cx)).ok();
                }),
            }
        } else {
            Readable::Ready(path)
        };
        let extracting = archived.then(|| t!("Extracting from the archive…"));
        let mut this = Self {
            entry: entry.clone(),
            source,
            readable,
            waiting: cx.new(|cx| Waiting::new(entry, extracting, cx)),
            size: None,
            chunks: HashMap::new(),
            at: None,
            typed,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            measured: Rc::new(Cell::new(Size::default())),
            _typed_events: events,
        };
        this.load(0, cx);
        this
    }

    /// The file shown.
    #[cfg(test)]
    #[must_use]
    pub fn entry(&self) -> &FileEntry {
        &self.entry
    }

    /// The selected byte's offset.
    #[cfg(test)]
    #[must_use]
    pub fn selected(&self) -> Option<u64> {
        self.at
    }

    /// The file's size, once the first window has been read.
    #[cfg(test)]
    #[must_use]
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// A read is under way: the archive's copy, or a window asked for. Once one fails, nothing more is read.
    #[cfg(test)]
    #[must_use]
    pub fn reading(&self) -> bool {
        match self.readable {
            Readable::Pending { .. } => true,
            Readable::Ready(_) => self.chunks.values().any(|chunk| matches!(chunk, Chunk::Loading { .. })),
            Readable::Failed(_) => false,
        }
    }

    /// The archive's copy is made, or couldn't be: its first window is asked for.
    fn copied(&mut self, copied: Result<String, BytesError>, cx: &mut Context<Self>) {
        match copied {
            Ok(copy) => {
                self.readable = Readable::Ready(copy);
                self.load(0, cx);
            }
            Err(error) => self.readable = Readable::Failed(error),
        }
        cx.notify();
    }

    /// Asks for window `n` unless it is asked for already, or there is nothing to read it from yet.
    fn load(&mut self, n: u64, cx: &mut Context<Self>) {
        let Readable::Ready(path) = &self.readable else {
            return;
        };
        if self.chunks.contains_key(&n) {
            return;
        }
        let reading = (self.source.bytes)(path.clone(), n * WINDOW, u32::try_from(WINDOW).unwrap_or(u32::MAX));
        let read = cx.spawn(async move |this, cx| {
            let result = on_core::try_run(reading).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((size, bytes)) => {
                        this.size = Some(size);
                        // The selection stays inside the file, which may have shrunk since the byte was selected.
                        if this.at.is_some_and(|at| at >= size) {
                            this.at = size.checked_sub(1);
                        }
                        this.chunks.insert(n, Chunk::Loaded(Arc::new(bytes)));
                        this.forget_far(n);
                    }
                    Err(error) => this.readable = Readable::Failed(error),
                }
                cx.notify();
            })
            .ok();
        });
        self.chunks.insert(n, Chunk::Loading { _read: read });
    }

    /// Keeps the windows nearest `near`, so a long scroll through a big file doesn't hold all of it.
    fn forget_far(&mut self, near: u64) {
        while self.chunks.len() > KEPT_WINDOWS {
            let far = self.chunks.keys().copied().max_by_key(|n| n.abs_diff(near));
            match far {
                Some(n) => self.chunks.remove(&n),
                None => break,
            };
        }
    }

    /// The byte at `offset`, if its window has been read.
    fn byte_at(&self, offset: u64) -> Option<u8> {
        match self.chunks.get(&(offset / WINDOW)) {
            Some(Chunk::Loaded(bytes)) => bytes.get(usize::try_from(offset % WINDOW).ok()?).copied(),
            _ => None,
        }
    }

    /// How many bytes a row shows: 16 when the list is wide, else 8.
    fn cols(&self) -> u64 {
        if f32::from(self.measured.get().width) >= WIDE || self.measured.get().width == px(0.) {
            16
        } else {
            8
        }
    }

    /// The first offset of the page `at` is on (`base`).
    fn base(&self) -> u64 {
        let page = PAGE_ROWS * self.cols();
        self.at.unwrap_or(0) / page * page
    }

    /// Selects `to`, kept inside the file, and scrolls to its row (`move`).
    pub fn select_at(&mut self, to: i128, cx: &mut Context<Self>) {
        let Some(size) = self.size.filter(|&size| size > 0) else {
            return;
        };
        // clamped into 0..size, which is a u64
        let to = u64::try_from(to.clamp(0, i128::from(size) - 1)).unwrap_or_default();
        let before = self.base();
        self.at = Some(to);
        // a page holds PAGE_ROWS rows, which fit
        let row = glint_model::num::usize_from_u64((to - self.base()) / self.cols());
        if self.base() == before {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        } else {
            self.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Enter in the box: go to the offset typed (`go`).
    pub fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(size) = self.size else { return };
        let text = self.typed.read(cx).value().to_string();
        match parse_offset(&text) {
            Some(offset) if offset < size => {
                self.select_at(i128::from(offset), cx);
                // Arrows then move from there.
                window.focus(&self.focus, cx);
            }
            found => {
                let message = if found.is_none() {
                    t!("Type an offset: 0x1F00, or 8192")
                } else {
                    t!("The file ends at 0x{end}", end = hex(size.saturating_sub(1), 8))
                };
                window.push_notification(Notification::error(message), cx);
            }
        }
    }

    /// The little-endian number of the `n` bytes from the selected one (`word`), if they're all read.
    fn word(&self, at: u64, n: u64) -> Option<u64> {
        let mut total = 0u64;
        for k in (0..n).rev() {
            total = total * 256 + u64::from(self.byte_at(at.checked_add(k)?)?);
        }
        Some(total)
    }

    /// The footer's pieces for the selected byte, each with the tooltip it has (the two numbers read little-endian
    /// say so), or nothing when no byte is selected (`status`).
    fn status_parts(&self) -> Option<Vec<(String, Option<SharedString>)>> {
        let (Some(at), Some(_)) = (self.at, self.size) else {
            return None;
        };
        let value = self.byte_at(at)?;
        let mut parts = vec![
            (
                format!(
                    "0x{} ({})",
                    hex(at, 8),
                    format_count(usize::try_from(at).unwrap_or(usize::MAX))
                ),
                None,
            ),
            (
                if value > 0x20 && value < 0x7f {
                    format!("{} = {value} = '{}'", hex(u64::from(value), 2), char::from(value))
                } else {
                    format!("{} = {value}", hex(u64::from(value), 2))
                },
                None,
            ),
        ];
        for (name, n) in [("u16", 2), ("u32", 4)] {
            if let Some(number) = self.word(at, n) {
                let tip = if n == 2 {
                    t!("The two bytes from here, little-endian")
                } else {
                    t!("The four bytes from here, little-endian")
                };
                parts.push((
                    format!("{name} {}", format_count(usize::try_from(number).unwrap_or(usize::MAX))),
                    Some(tip),
                ));
            }
        }
        Some(parts)
    }

    /// The footer: the selected byte as numbers, or what to do (`status`).
    #[must_use]
    pub fn status_line(&self) -> SharedString {
        match self.status_parts() {
            Some(parts) => parts
                .into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
                .join("   ")
                .into(),
            None => t!("Click a byte, or go to an offset"),
        }
    }

    /// The arrows, Page, Home and End move the selection.
    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(size) = self.size.filter(|&s| s > 0) else {
            return;
        };
        let cols = i128::from(self.cols());
        // With nothing selected the keys move from byte 0, so a first Right lands on byte 1.
        let from = i128::from(self.at.unwrap_or(0));
        let rows = (f32::from(self.measured.get().height) / (LINE.0 * f32::from(theme::rem_size(cx)))).floor();
        let page = if rows.is_finite() && rows >= 1. {
            i128::from(glint_model::num::saturating_i64(rows)) - 1
        } else {
            15
        }
        .max(1)
            * cols;
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        let to = match key {
            "right" => from + 1,
            "left" => from - 1,
            "down" => from + cols,
            "up" => from - cols,
            "pagedown" => from + page,
            "pageup" => from - page,
            "home" if ctrl => 0,
            "home" => from - from % cols,
            "end" if ctrl => i128::from(size) - 1,
            "end" => from - from % cols + cols - 1,
            _ => return,
        };
        self.select_at(to, cx);
        cx.stop_propagation();
    }

    /// The header: the "Go to" box, the size, and the buttons between pages (when the file is big).
    fn header(
        &self,
        size: u64,
        base: u64,
        page_bytes: u64,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let size_text = if size >= 1024 {
            size_and_bytes(size)
        } else {
            format_size(size).into()
        };
        let pages = (size > page_bytes).then(|| {
            let before = Button::new("hex-before")
                .ghost()
                .compact()
                .icon(IconName::ChevronLeft)
                .disabled(base == 0)
                .tooltip(t!("The part before"))
                .accessibility_label(t!("The part before"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.select_at(i128::from(base) - i128::from(page_bytes), cx)),
                );
            let after = Button::new("hex-after")
                .ghost()
                .compact()
                .icon(IconName::ChevronRight)
                .disabled(base + page_bytes >= size)
                .tooltip(t!("The part after"))
                .accessibility_label(t!("The part after"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.select_at(i128::from(base) + i128::from(page_bytes), cx)),
                );
            let range = format!(
                "{}–{}",
                hex(base, 8),
                hex(size.min(base + page_bytes).saturating_sub(1), 8)
            );
            align_row(0.5)
                .id("hex-pages")
                .role(Role::Group)
                .aria_label(t!("The part shown: {range}", range = range.clone()))
                .test_support()
                .flex_none()
                .ms(2.)
                .child(before)
                .child(div().font_family(theme::mono_font(cx)).child(range))
                .child(after)
        });
        row_start()
            .h(space(9.))
            .flex_none()
            .px(space(2.))
            .gap(space(2.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(
                div()
                    .w(space(40.))
                    .flex_none()
                    .on_key_down(clears_on_escape(&self.typed))
                    .child(
                        Input::new(&self.typed)
                            .small()
                            .aria_label(t!("Go to offset"))
                            .font_family(theme::mono_font(cx)),
                    ),
            )
            .child(
                div()
                    .id("hex-size")
                    .role(Role::Status)
                    .aria_label(size_text.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(size_text),
            )
            .children(pages)
    }

    /// One row of the list: bytes read, or the offset alone while its window is on its way.
    fn data_row(
        &mut self,
        index: usize,
        base: u64,
        cols: u64,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let offset = base + index as u64 * cols;
        let n = offset / WINDOW;
        let bytes = match self.chunks.get(&n) {
            Some(Chunk::Loaded(bytes)) => Some(bytes.clone()),
            _ => None,
        };
        let Some(bytes) = bytes else {
            self.load(n, cx);
            return div()
                .id(("hex-row", index))
                .role(Role::Row)
                .aria_label(hex(offset, 8))
                .test_support()
                .h(LINE)
                .px(space(3.))
                .text_color(t.muted_foreground.opacity(0.5))
                .child(hex(offset, 8))
                .into_any_element();
        };
        let from = usize::try_from(offset - n * WINDOW).unwrap_or(0).min(bytes.len());
        let width = glint_model::num::usize_from_u64(cols);
        let slice = bytes.get(from..(from + width).min(bytes.len())).unwrap_or_default();
        let text = row_text(offset, slice, width);
        let selected = self
            .at
            .filter(|&at| at >= offset && at < offset + slice.len() as u64)
            .map(|at| glint_model::num::usize_from_u64(at - offset));
        let label = format!(
            "{}: {}",
            text.offset,
            slice
                .iter()
                .map(|&b| hex(u64::from(b), 2))
                .collect::<Vec<_>>()
                .join(" ")
        );
        let hex_styled = StyledText::new(text.hex.clone()).with_highlights(highlights(&text.hex_spans, selected, t));
        let chars_styled =
            StyledText::new(text.chars.clone()).with_highlights(highlights(&text.char_spans, selected, t));
        let (hex_layout, chars_layout): (TextLayout, TextLayout) =
            (hex_styled.layout().clone(), chars_styled.layout().clone());
        let chars_text = text.chars.clone();
        let count = slice.len();
        row()
            .id(("hex-row", index))
            .role(Role::Row)
            .aria_label(label)
            .test_support()
            .h(LINE)
            .px(space(3.))
            .gap(space(3.))
            .whitespace_nowrap()
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let position = event.position();
                let byte = if let Ok(i) = hex_layout.index_for_position(position) {
                    Some(byte_of_hex_char(i))
                } else if let Ok(i) = chars_layout.index_for_position(position) {
                    Some(chars_text.get(..i).map_or(0, |head| head.chars().count()))
                } else {
                    None
                };
                if let Some(byte) = byte.filter(|&b| b < count) {
                    window.focus(&this.focus, cx);
                    this.select_at(i128::from(offset) + byte as i128, cx);
                }
            }))
            .child(
                div()
                    .flex_none()
                    .text_color(t.muted_foreground.opacity(0.7))
                    .child(text.offset),
            )
            .child(div().flex_none().child(hex_styled))
            .child(div().flex_none().child(chars_styled))
            .font_family(mono.clone())
            .into_any_element()
    }
}

impl Previewer for HexPreview {
    fn is_ready(&self, _: &App) -> bool {
        match self.readable {
            Readable::Pending { .. } => false,
            Readable::Ready(_) => self.size.is_some(),
            Readable::Failed(_) => true,
        }
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        crate::kit::page_view(&self.scroll, page, cx)
    }
}

impl HexPreview {
    /// The canvas under the list that measures it: the list's size decides how many bytes a row holds.
    fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let measured = self.measured.clone();
        let this = cx.weak_entity();
        canvas(
            move |bounds, window, _| {
                let was = measured.get();
                if (f32::from(was.width) - f32::from(bounds.size.width)).abs() > 0.5
                    || (f32::from(was.height) - f32::from(bounds.size.height)).abs() > 0.5
                {
                    measured.set(bounds.size);
                    window.on_next_frame(move |_, cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The status line under the bytes: where the selection is and what it reads as.
    fn footer(&self, cx: &App) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        div()
            .id("hex-status")
            .role(Role::Status)
            .aria_label(self.status_line())
            .test_support()
            .h(space(8.))
            .flex_none()
            .px(space(3.))
            .flex()
            .items_center()
            .gap(space(3.))
            .truncate()
            .border_t_1()
            .border_color(t.border)
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .children(match self.status_parts() {
                Some(parts) => parts
                    .into_iter()
                    .enumerate()
                    .map(|(i, (text, tip))| {
                        let part = div().id(("hex-status-part", i)).child(text);
                        match tip {
                            Some(tip) => part
                                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                                .into_any_element(),
                            None => part.into_any_element(),
                        }
                    })
                    .collect::<Vec<_>>(),
                None => vec![self.status_line().into_any_element()],
            })
    }
}

impl Render for HexPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col().id("hex-preview").size_full().min_h_0().text_start();
        match &self.readable {
            Readable::Pending { .. } => return root.child(self.waiting.clone()),
            Readable::Failed(error) => {
                return root.child(big_icon(&self.entry, Some(error.to_string().into()), None, cx));
            }
            Readable::Ready(_) => {}
        }
        let Some(size) = self.size else {
            return root.child(self.waiting.clone());
        };
        if size == 0 {
            return root.child(empty(cx));
        }
        let cols = self.cols();
        let page_bytes = PAGE_ROWS * cols;
        let base = self.base();
        // At most PAGE_ROWS.
        let rows = glint_model::num::usize_from_u64(size.saturating_sub(base).min(page_bytes).div_ceil(cols));

        let measure = self.measure(cx);

        let list = uniform_list(
            "hex-rows",
            rows,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let t = theme::tokens(cx).clone();
                let mono = theme::mono_font(cx);
                range
                    .map(|index| this.data_row(index, base, cols, &t, &mono, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();

        let footer = self.footer(cx);

        root.child(self.header(size, base, page_bytes, &t, cx))
            .child(
                div()
                    .id("hex-bytes")
                    .role(Role::Table)
                    .aria_label(t!("Bytes"))
                    .test_support()
                    .track_focus(&self.focus)
                    .tab_stop(true)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .text_size(theme::size::XS)
                    .py(space(1.))
                    .child(measure)
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
            .child(footer)
    }
}

impl Focusable for HexPreview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::choose::View;
    use crate::components::preview::tests::{Env, setup as preview_setup};
    use crate::testing::{self, entry_of, has};
    use glint_model::cut::Cut;
    use glint_model::entries::attr;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// The paths a fake source was asked for, in order.
    type PathLog = Arc<Mutex<Vec<String>>>;

    /// A file of `size` bytes whose byte at `i` is `pattern(i)`, the paths it was read from, and the paths a copy
    /// was asked for.
    fn fake(size: u64, pattern: fn(u64) -> u8) -> (HexSource, PathLog, PathLog) {
        let read_log = Arc::new(Mutex::new(Vec::new()));
        let copy_log = Arc::new(Mutex::new(Vec::new()));
        let (reads, copies) = (read_log.clone(), copy_log.clone());
        let source = HexSource {
            bytes: Arc::new(move |path, offset, len| {
                if let Ok(mut log) = reads.lock() {
                    log.push(path);
                }
                let end = size.min(offset + u64::from(len));
                let bytes: Vec<u8> = (offset.min(size)..end).map(pattern).collect();
                Box::pin(async move { Ok((size, bytes)) })
            }),
            copy: Arc::new(move |path| {
                if let Ok(mut log) = copies.lock() {
                    log.push(path.clone());
                }
                Box::pin(async move { Ok(format!("C:\\temp\\copy-of-{}", glint_model::paths::base_name(&path))) })
            }),
        };
        (source, read_log, copy_log)
    }

    /// `source` with every read held until the returned sender is closed: a read under way is then a state the test
    /// looks at for as long as it likes, however soon core's threads would answer.
    fn held(source: HexSource) -> (HexSource, async_channel::Sender<()>) {
        let (release, released) = async_channel::bounded::<()>(1);
        let bytes = source.bytes.clone();
        let held = HexSource {
            bytes: Arc::new(move |path, offset, len| {
                let (asked, released) = (bytes(path, offset, len), released.clone());
                Box::pin(async move {
                    // Nothing is ever sent: the wait ends when the channel closes.
                    released.recv().await.unwrap_or(());
                    asked.await
                })
            }),
            ..source
        };
        (held, release)
    }

    fn counting(i: u64) -> u8 {
        i.to_le_bytes()[0]
    }

    fn open(cx: &mut TestAppContext, path: &str, source: HexSource) -> (Entity<HexPreview>, VisualTestContext) {
        open_entry(cx, entry_of(path), source)
    }

    /// [`open`] for an entry as its listing has it.
    fn open_entry(
        cx: &mut TestAppContext,
        entry: FileEntry,
        source: HexSource,
    ) -> (Entity<HexPreview>, VisualTestContext) {
        cx.update(testing::init);
        let (visual, view) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| HexPreview::with_source(&entry, source, window, cx))
        });
        (view, visual)
    }

    fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
        testing::settle(cx, "the bytes", done);
    }

    /// Frames until the rows on screen have their bytes: a frame asks for the windows its rows need, and the next
    /// comes once they are read.
    fn frames(visual: &mut VisualTestContext, view: &Entity<HexPreview>) {
        loop {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
            if !view.read_with(visual, |v, _| v.reading()) {
                return;
            }
            settle(visual, |cx| !view.read_with(cx, |v, _| v.reading()));
        }
    }

    /// Waits for the first rows to be on screen.
    fn ready(view: &Entity<HexPreview>, visual: &mut VisualTestContext) {
        settle(visual, |cx| view.read_with(cx, |v, _| v.size().is_some()));
        frames(visual, view);
    }

    fn press(visual: &mut VisualTestContext, view: &Entity<HexPreview>, key: &str) {
        visual.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            window.press(key, cx);
        });
        frames(visual, view);
    }

    fn selected(visual: &VisualTestContext, view: &Entity<HexPreview>) -> Option<u64> {
        view.read_with(visual, |v, _| v.selected())
    }

    #[test]
    fn a_row_is_offset_hex_and_characters_in_hexyls_classes() {
        let row = row_text(0x1F00, b"Hi\0\x01 \xFF", 16);
        assert_eq!(row.offset, "00001F00");
        // Three characters a byte, one more between the eighth and ninth, none after the last.
        assert_eq!(row.hex.len(), 48);
        assert!(row.hex.starts_with("48 69 00 01 20 FF "));
        assert_eq!(row.hex_spans.len(), 6);
        assert_eq!(row.hex.cut(row.hex_spans[1].0.clone()), "69");
        assert_eq!(row.chars, "Hi⋄• ×");
        assert_eq!(
            row.char_spans.iter().map(|(_, class)| *class).collect::<Vec<_>>(),
            [
                ByteClass::Text,
                ByteClass::Text,
                ByteClass::Null,
                ByteClass::Control,
                ByteClass::Space,
                ByteClass::High
            ]
        );
        // The spans are byte ranges of the text: ⋄ is three bytes.
        assert_eq!(row.chars.cut(row.char_spans[2].0.clone()), "⋄");
        assert_eq!(row.chars.cut(row.char_spans[5].0.clone()), "×");
        // Eight to a row, when the pane is narrow: no gap in the middle.
        let narrow = row_text(0, &[1, 2, 3, 4, 5, 6, 7, 8], 8);
        assert_eq!(narrow.hex, "01 02 03 04 05 06 07 08");
        // A whitespace byte other than the space shows as an underscore, as hexyl draws it.
        assert_eq!(row_text(0, b"\n", 8).chars, "_");
    }

    #[test]
    fn a_click_on_the_hex_text_finds_its_byte() {
        for (character, byte) in [
            (0, 0),
            (1, 0),
            (2, 0),
            (3, 1),
            (23, 7),
            (24, 7),
            (25, 8),
            (26, 8),
            (28, 9),
            (46, 15),
        ] {
            assert_eq!(byte_of_hex_char(character), byte, "character {character}");
        }
    }

    #[gpui_kit::test]
    fn the_two_and_four_byte_readings_say_they_are_little_endian(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, _, _) = fake(100_000, counting);
        let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
        ready(&view, &mut visual);
        assert!(
            view.read_with(&visual, |v, _| v.status_parts()).is_none(),
            "no byte, no readings"
        );
        view.update_in(&mut visual, |v, _, cx| v.select_at(2, cx));
        frames(&mut visual, &view);
        let parts = view
            .read_with(&visual, |v, _| v.status_parts())
            .unwrap_or_default()
            .into_iter()
            .map(|(text, tip)| (text, tip.map(|tip| tip.to_string())))
            .collect::<Vec<_>>();
        assert_eq!(parts.len(), 4, "offset, byte, u16, u32");
        assert_eq!(parts[0].1, None);
        assert_eq!(parts[1].1, None);
        assert!(parts[2].0.starts_with("u16 "));
        assert_eq!(parts[2].1.as_deref(), Some("The two bytes from here, little-endian"));
        assert!(parts[3].0.starts_with("u32 "));
        assert_eq!(parts[3].1.as_deref(), Some("The four bytes from here, little-endian"));
    }

    #[gpui_kit::test]
    fn the_first_rows_show_their_bytes_and_arrows_move_the_selection(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, reads, _) = fake(100_000, counting);
        let (source, release) = held(source);
        let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
        // Reading is under way, so there is no size yet, and nothing is selected.
        assert!(view.read_with(&visual, |v, _| v.reading()
            && v.size().is_none()
            && v.selected().is_none()));
        release.close();
        ready(&view, &mut visual);
        assert_eq!(
            reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
            Some("C:\\data\\blob.bin")
        );
        let size_text = format!("{} ({} bytes)", format_size(100_000), format_count(100_000));
        assert!(has(&mut visual, &size_text), "the size, in full");
        assert!(has(
            &mut visual,
            "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        ));
        assert!(has(
            &mut visual,
            "00000010: 10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F"
        ));
        assert!(has(&mut visual, "Click a byte, or go to an offset"));
        // The arrows start from the first byte and move one, a row, a page.
        press(&mut visual, &view, "right");
        // The first arrow moves from byte 0, not onto it.
        assert_eq!(selected(&visual, &view), Some(1));
        press(&mut visual, &view, "right");
        assert_eq!(selected(&visual, &view), Some(2));
        let expected = format!(
            "0x00000002 (2)   02 = 2   u16 {}   u32 {}",
            format_count(0x0302),
            format_count(0x0504_0302)
        );
        assert!(has(&mut visual, &expected), "{expected}");
        press(&mut visual, &view, "down");
        assert_eq!(selected(&visual, &view), Some(18));
        press(&mut visual, &view, "left");
        assert_eq!(selected(&visual, &view), Some(17));
        press(&mut visual, &view, "home");
        assert_eq!(selected(&visual, &view), Some(16));
        press(&mut visual, &view, "end");
        assert_eq!(selected(&visual, &view), Some(31));
        press(&mut visual, &view, "up");
        press(&mut visual, &view, "up");
        assert_eq!(selected(&visual, &view), Some(0), "the first byte is the start");
        // A printable byte is shown as its character too.
        view.update_in(&mut visual, |v, _, cx| v.select_at(0x41, cx));
        frames(&mut visual, &view);
        let printable = format!(
            "0x00000041 (65)   41 = 65 = 'A'   u16 {}   u32 {}",
            format_count(0x4241),
            format_count(0x4443_4241)
        );
        assert!(has(&mut visual, &printable), "{printable}");
        // A file longer than a window: the last byte's window is read when it's reached; past the end stays inside.
        view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(u64::MAX), cx));
        assert_eq!(selected(&visual, &view), Some(99_999), "kept inside the file");
        frames(&mut visual, &view);
        let last = format!(
            "0x0001869F ({})   {} = {}",
            format_count(99_999),
            hex(99_999 % 256, 2),
            99_999 % 256
        );
        assert!(has(&mut visual, &last), "{last}");
    }

    #[gpui_kit::test]
    fn page_down_and_page_up_scroll_the_rows_for_quick_look(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, _, _) = fake(100_000, counting);
        let (view, mut visual) = open(cx, "C:\\data\\blob.bin", source);
        ready(&view, &mut visual);
        assert!(
            !view.update_in(&mut visual, |v, _, cx| v.page(Page::Up, cx)),
            "already at the top"
        );
        assert!(
            view.update_in(&mut visual, |v, _, cx| v.page(Page::Down, cx)),
            "a long file scrolls"
        );
        frames(&mut visual, &view);
        // The rows after the first page are the ones on screen now.
        assert!(!has(
            &mut visual,
            "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        ));
        assert!(view.update_in(&mut visual, |v, _, cx| v.page(Page::Up, cx)));
        frames(&mut visual, &view);
        assert!(has(
            &mut visual,
            "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        ));
    }

    #[gpui_kit::test]
    fn in_quick_look_the_arrows_move_the_byte_and_a_space_is_typed_in_the_go_to_box(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut env = preview_setup(cx);
        let bytes: Vec<u8> = (0..=255).cycle().take(4096).collect();
        env.open_files("data", &[("a.txt", &bytes), ("b.txt", &bytes)]);
        env.select("a.txt");
        env.show_as(View::Hex);
        env.look();
        let hex = env.looked_as::<HexPreview>();
        let at = |env: &Env| hex.read_with(&env.visual, |hex, _| hex.selected());
        env.focus(&hex);
        env.press("right");
        let first = at(&env).expect("a byte is chosen");
        env.press("right");
        env.press("down");
        assert_eq!(env.looked_at().as_deref(), Some("a.txt"), "the same file");
        assert!(
            at(&env).is_some_and(|now| now > first + 1),
            "the byte moved: {:?}",
            at(&env)
        );
        let typed = hex.read_with(&env.visual, |hex, _| hex.typed.clone());
        env.focus(&typed);
        env.type_in("0x 10");
        assert_eq!(
            typed.read_with(&env.visual, |typed, _| typed.value().to_string()),
            "0x 10"
        );
        env.press("escape");
        assert_eq!(typed.read_with(&env.visual, |typed, _| typed.value().to_string()), "");
        assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
        env.press("escape");
        assert_eq!(env.looked_at(), None);
    }

    #[gpui_kit::test]
    fn go_to_takes_hex_and_decimal_and_says_what_is_wrong(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, _, _) = fake(4096, counting);
        let (view, mut visual) = open(cx, "C:\\data\\small.bin", source);
        ready(&view, &mut visual);
        let go = |visual: &mut VisualTestContext, text: &str| {
            let text = text.to_string();
            visual.update(|window, cx| {
                view.update(cx, |v, cx| {
                    v.typed.update(cx, |input, cx| input.set_value(text, window, cx));
                    v.go(window, cx);
                });
            });
            visual.run_until_parked();
        };
        go(&mut visual, "0x20");
        assert_eq!(selected(&visual, &view), Some(32));
        go(&mut visual, "256");
        assert_eq!(selected(&visual, &view), Some(256));
        // Not an offset, and past the end: the selection stays, and a notification says why.
        go(&mut visual, "zzz");
        assert_eq!(selected(&visual, &view), Some(256));
        go(&mut visual, "4096");
        assert_eq!(selected(&visual, &view), Some(256));
        go(&mut visual, "FFh");
        assert_eq!(selected(&visual, &view), Some(255));
        // The box is named.
        assert!(has(&mut visual, "Go to offset"));
    }

    #[gpui_kit::test]
    fn a_huge_file_is_shown_a_page_at_a_time(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let five_gib = 5u64 << 30;
        let (source, _, _) = fake(five_gib, |i| (i.wrapping_mul(7) % 251) as u8);
        let (view, mut visual) = open(cx, "D:\\images\\disk.img", source);
        ready(&view, &mut visual);
        assert!(has(&mut visual, "The part before"));
        assert!(has(&mut visual, "The part after"));
        let page = PAGE_ROWS * 16;
        assert!(has(
            &mut visual,
            &format!("The part shown: {}–{}", hex(0, 8), hex(page - 1, 8))
        ));
        // Going into the third page moves to it: the rows are that page's, read from where they are.
        let target = 2 * page + 5;
        view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(target), cx));
        frames(&mut visual, &view);
        assert!(has(
            &mut visual,
            &format!("The part shown: {}–{}", hex(2 * page, 8), hex(3 * page - 1, 8))
        ));
        let bytes: Vec<String> = (0..16u64)
            .map(|k| hex((2 * page + k).wrapping_mul(7) % 251, 2))
            .collect();
        assert!(
            has(&mut visual, &format!("{}: {}", hex(2 * page, 8), bytes.join(" "))),
            "the page's first row"
        );
        // The buttons step by a page, from the page's start.
        visual.update(|window, cx| window.click("hex-before", cx));
        visual.run_until_parked();
        assert_eq!(selected(&visual, &view), Some(page));
        // Only the windows near the rows on screen are kept.
        assert!(view.read_with(&visual, |v, _| v.chunks.len()) <= KEPT_WINDOWS);
    }

    /// When a file is cut short while a later page is shown, the next window read finds it shorter, and the selection
    /// and the rows stay inside what is left.
    #[gpui_kit::test]
    fn a_file_cut_short_keeps_the_selection_inside_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let page = PAGE_ROWS * 16;
        let size = Arc::new(AtomicU64::new(3 * page));
        let now = size.clone();
        let source = HexSource {
            bytes: Arc::new(move |_, offset, len| {
                let size = now.load(Ordering::SeqCst);
                let end = size.min(offset + u64::from(len));
                let bytes: Vec<u8> = (offset.min(size)..end).map(counting).collect();
                Box::pin(async move { Ok((size, bytes)) })
            }),
            copy: Arc::new(|path| Box::pin(async move { Ok(path) })),
        };
        let (view, mut visual) = open(cx, "D:\\logs\\service.log", source);
        ready(&view, &mut visual);
        view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(2 * page + 5), cx));
        frames(&mut visual, &view);
        size.store(100, Ordering::SeqCst);
        // Reading a window not read yet finds the file shorter.
        view.update_in(&mut visual, |v, _, cx| v.select_at(i128::from(page + 5), cx));
        frames(&mut visual, &view);
        assert_eq!(view.read_with(&visual, |v, _| v.size()), Some(100));
        assert_eq!(selected(&visual, &view), Some(99));
        let first: Vec<String> = (0..16u64).map(|k| hex(k, 2)).collect();
        assert!(
            has(&mut visual, &format!("{}: {}", hex(0, 8), first.join(" "))),
            "the first page's rows"
        );
    }

    #[gpui_kit::test]
    fn empty_failed_and_archived_files_each_say_what_they_are(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, _, _) = fake(0, counting);
        let (view, mut visual) = open(cx, "C:\\data\\empty.bin", source);
        settle(&mut visual, |cx| view.read_with(cx, |v, _| v.size() == Some(0)));
        assert!(has(&mut visual, "This file is empty."));

        let failing = HexSource {
            bytes: Arc::new(|_, _, _| {
                let denied =
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)");
                Box::pin(async { Err(denied.into()) })
            }),
            copy: Arc::new(|path| Box::pin(async move { Ok(path) })),
        };
        let (view, mut visual) = open(cx, "C:\\data\\locked.bin", failing);
        settle(&mut visual, |cx| {
            view.read_with(cx, |v, _| matches!(v.readable, Readable::Failed(_)))
        });
        assert!(has(&mut visual, "Access is denied. (os error 5)"));

        // In an archive, the bytes come from a copy made for the preview.
        let (source, reads, copies) = fake(300, counting);
        let mut inside = entry_of("C:\\backup\\old.zip\\inside\\data.bin");
        inside.attrs |= attr::IN_ARCHIVE;
        let (view, mut visual) = open_entry(cx, inside, source);
        ready(&view, &mut visual);
        assert_eq!(
            copies.lock().map(|c| c.clone()).unwrap_or_default(),
            ["C:\\backup\\old.zip\\inside\\data.bin"]
        );
        assert_eq!(
            reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
            Some("C:\\temp\\copy-of-data.bin")
        );
        assert!(has(
            &mut visual,
            "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        ));
        // A zip file itself is read where it is.
        let (source, reads, copies) = fake(300, counting);
        let (view, mut visual) = open(cx, "C:\\backup\\old.zip", source);
        ready(&view, &mut visual);
        assert!(copies.lock().is_ok_and(|c| c.is_empty()));
        assert_eq!(
            reads.lock().ok().and_then(|r| r.first().cloned()).as_deref(),
            Some("C:\\backup\\old.zip")
        );
    }

    #[gpui_kit::test]
    fn the_arabic_interface_names_the_parts_and_keeps_the_bytes_left_to_right(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(true);
        let (source, _, _) = fake(2000, counting);
        let (view, mut visual) = open(cx, "C:\\مستندات\\ملف.bin", source);
        ready(&view, &mut visual);
        assert!(has(&mut visual, &t!("Go to offset")));
        assert!(has(&mut visual, &t!("Bytes")));
        assert!(has(
            &mut visual,
            "00000000: 00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F"
        ));
        assert!(has(&mut visual, &t!("Click a byte, or go to an offset")));
        testing::set_rtl(false);
    }

    #[test]
    fn every_icon_the_hex_views_draw_is_embedded() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        for name in [IconName::ChevronLeft, IconName::ChevronRight] {
            let path = name.path();
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }
}
