//! A file's bytes as hex and text, virtualized.
//!
//! A row is three pieces of text (offset, hex, characters) drawn in the monospace font, so the columns line up
//! by themselves; each byte's color is a text run, and a click is turned into a byte by asking the text where
//! it was hit. The rows stay left to right in the Arabic interface, because bytes are not Arabic.
//!
//! A big file is read 64 KB at a time, a window as soon as a row of it is drawn, and only the 256 windows nearest the
//! rows on screen are kept. A page of rows is [`PAGE_ROWS`] long, because GPUI places rows with 32-bit pixels, which
//! are exact only up to 16 million of them, so a page can't be a million rows.

mod rows;
mod search;

use super::details::size_and_bytes;
use super::find::{FindCommand, FindStatus, Searched};
use super::on_core::{self, TaskError};
use super::previewer::{Previewer, type_over};
use super::states::{Waiting, empty};
use super::trouble::{Told, Trouble, cant_show};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::{i18n, t, theme};
use glint_core::archive::ExtractPurpose;
use glint_core::filediff;
use glint_model::entries::{FileEntry, is_archived};
use glint_model::format::{format_count, format_size};
use glint_model::hex::{ByteClass, hex, parse_offset};
use glint_model::paths::into_text;
use gpui_kit::{HighlightStyle, ScrollStrategy, StyledText, Task, TextLayout, UniformListScrollHandle};
use rows::{Rows, Run, byte_of_hex_char, hex_at};
use search::Search;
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

/// The room before the offsets. The scroll bar is there in Arabic.
fn before() -> Rems {
    space(if i18n::is_rtl() { 4. } else { 3. })
}

/// A read of `len` bytes of a file from `offset`: the file's size, and the bytes.
pub type BytesSource = Arc<
    dyn Fn(String, u64, u32) -> Pin<Box<dyn Future<Output = Result<(u64, Vec<u8>), filediff::Error>> + Send>>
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
    Read(#[from] filediff::Error),
}

impl From<&BytesError> for Trouble {
    fn from(error: &BytesError) -> Self {
        match error {
            BytesError::Task(error) => error.into(),
            BytesError::Copy(error) => error.into(),
            BytesError::Read(filediff::Error::Open { error, .. } | filediff::Error::Io(error)) => error.into(),
            BytesError::Read(filediff::Error::Task(error)) => error.into(),
        }
    }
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
        bytes: Arc::new(|path, offset, len| Box::pin(filediff::file_bytes(path.into(), offset, len))),
        copy: Arc::new(|path| Box::pin(glint_core::archive::archive_extract(path, ExtractPurpose::Preview))),
    }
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

/// A part of a row and the color under it: of its bytes, or of one of its texts.
type Ground = (Range<usize>, Hsla);

/// `grounds` of a row's bytes as those of one of its texts, which has each byte `at` its own place.
fn placed(grounds: &[Ground], at: impl Fn(usize) -> Range<usize>) -> Vec<Ground> {
    grounds
        .iter()
        .map(|(bytes, tone)| (at(bytes.start).start..at(bytes.end - 1).end, *tone))
        .collect()
}

/// How one of a row's texts is drawn: each run in its class's color, parted where one of the `grounds` begins or ends.
/// What is on a ground, the last one that has it, is in the color of text.
fn highlights(
    runs: &[Run],
    grounds: &[Ground],
    t: &theme::Tokens,
) -> impl Iterator<Item = (Range<usize>, HighlightStyle)> {
    runs.iter().flat_map(move |(run, class)| {
        let mut rest = run.clone();
        std::iter::from_fn(move || {
            let edges = grounds.iter().flat_map(|(ground, _)| [ground.start, ground.end]);
            let end = edges.filter(|&edge| edge > rest.start).fold(rest.end, usize::min);
            let part = std::mem::replace(&mut rest.start, end)..end;
            let ground = grounds.iter().rfind(|(ground, _)| ground.contains(&part.start));
            let style = HighlightStyle {
                color: Some(ground.map_or_else(|| class_color(*class, t), |_| t.foreground)),
                background_color: ground.map(|&(_, tone)| tone),
                ..Default::default()
            };
            (!part.is_empty()).then_some((part, style))
        })
    })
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
    /// It couldn't be made or read, and why.
    Failed(Trouble),
}

impl Readable {
    /// What the bytes of `entry` are read from: its file, or a copy of one in an archive, which `source` starts to make.
    fn of(entry: &FileEntry, source: &HexSource, cx: &mut Context<HexPreview>) -> Self {
        // glint-core takes the path as text.
        let path = into_text(entry.path.clone());
        if !is_archived(entry) {
            return Readable::Ready(path);
        }
        let copying = (source.copy)(path);
        Readable::Pending {
            _copy: cx.spawn(async move |this, cx| {
                let copied = on_core::try_run(copying).await;
                this.update(cx, |this, cx| this.copied(copied, cx)).ok();
            }),
        }
    }
}

/// A file's bytes as hex and text, virtualized.
pub struct HexPreview {
    entry: FileEntry,
    source: HexSource,
    readable: Readable,
    waiting: Entity<Waiting>,
    size: Option<u64>,
    chunks: HashMap<u64, Chunk>,
    rows: Rows,
    /// The selected byte (`at`).
    at: Option<u64>,
    /// The "Go to" box.
    typed: Entity<InputState>,
    search: Option<Search>,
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
        let extracting = is_archived(entry).then(|| t!("Extracting from the archive…"));
        let mut this = Self {
            entry: entry.clone(),
            readable: Readable::of(entry, &source, cx),
            source,
            waiting: cx.new(|cx| Waiting::new(entry, extracting, cx)),
            size: None,
            chunks: HashMap::new(),
            rows: Rows::default(),
            at: None,
            typed,
            search: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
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

    /// Reads the file anew, from its start.
    fn again(&mut self, cx: &mut Context<Self>) {
        self.readable = Readable::of(&self.entry, &self.source, cx);
        self.size = None;
        self.chunks.clear();
        self.rows.forget();
        self.load(0, cx);
        cx.notify();
    }

    /// The archive's copy is made, or couldn't be: its first window is asked for.
    fn copied(&mut self, copied: Result<String, BytesError>, cx: &mut Context<Self>) {
        match copied {
            Ok(copy) => {
                self.readable = Readable::Ready(copy);
                self.load(0, cx);
            }
            Err(error) => self.readable = Readable::Failed(Trouble::from(&error)),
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
            let result: Result<_, BytesError> = on_core::try_run(reading).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok((size, bytes)) => {
                        if this.size.replace(size).is_none() {
                            this.run_search(cx);
                        }
                        // The selection stays inside the file, which may have shrunk since the byte was selected.
                        if this.at.is_some_and(|at| at >= size) {
                            this.at = size.checked_sub(1);
                        }
                        this.chunks.insert(n, Chunk::Loaded(Arc::new(bytes)));
                        this.rows.forget();
                        this.forget_far(n);
                    }
                    Err(error) => this.readable = Readable::Failed(Trouble::from(&error)),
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
                    .child(rtl_line(size_text)),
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
        let Some(Chunk::Loaded(bytes)) = self.chunks.get(&n) else {
            self.load(n, cx);
            return div()
                .id(("hex-row", index))
                .role(Role::Row)
                .aria_label(hex(offset, 8))
                .test_support()
                .h(LINE)
                .pl(before())
                .pr(space(3.))
                .text_color(t.muted_foreground.opacity(0.5))
                .child(hex(offset, 8))
                .into_any_element();
        };
        let from = usize::try_from(offset - n * WINDOW).unwrap_or(0).min(bytes.len());
        let width = glint_model::num::usize_from_u64(cols);
        let slice = bytes.get(from..(from + width).min(bytes.len())).unwrap_or_default();
        let text = self.rows.row(offset, slice, width);
        let count = slice.len();
        let grounds = self.grounds(offset, count, t);
        let in_hex = placed(&grounds, hex_at);
        let in_chars = placed(&grounds, |byte| text.char_at(byte));
        let hex_styled = StyledText::new(text.hex.clone()).with_highlights(highlights(&text.hex_runs, &in_hex, t));
        let chars_styled =
            StyledText::new(text.chars.clone()).with_highlights(highlights(&text.char_runs, &in_chars, t));
        let (hex_layout, chars_layout): (TextLayout, TextLayout) =
            (hex_styled.layout().clone(), chars_styled.layout().clone());
        let chars_text = text.chars.clone();
        row()
            .id(("hex-row", index))
            .role(Role::Row)
            .aria_label(text.label.clone())
            .test_support()
            .h(LINE)
            .pl(before())
            .pr(space(3.))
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
                    .child(text.offset.clone()),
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

    fn searched(&self, _: &App) -> Option<Searched> {
        (!matches!(self.readable, Readable::Failed(_))).then_some(Searched::ByBar)
    }

    fn find_with(&mut self, command: FindCommand, _: &mut Window, cx: &mut Context<Self>) {
        match command {
            FindCommand::Look(typed) => self.look_for(&typed, cx),
            FindCommand::Next => self.step_match(true, cx),
            FindCommand::Previous => self.step_match(false, cx),
        }
    }

    fn find_status(&self, _: &App) -> Option<FindStatus> {
        self.search.as_ref().map(Search::status)
    }

    /// The box for an offset is there once the file is known to have bytes.
    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_there = matches!(self.readable, Readable::Ready(_)) && self.size.is_some_and(|size| size > 0);
        if is_there {
            type_over(&self.typed, window, cx);
        }
        is_there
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col().id("hex-preview").size_full().min_h_0().text_start();
        match &self.readable {
            Readable::Pending { .. } => return root.child(self.waiting.clone()),
            Readable::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, _, cx| this.again(cx)));
                return root.child(cant_show(&self.entry, told, cx));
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
                    .on_key_down(cx.listener(Self::on_key_down))
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .text_size(theme::size::XS)
                    .py(space(1.))
                    .child(keeps_wheel(&self.scroll))
                    .child(measure)
                    .child(list)
                    .children(focus_ring(&self.focus, window, cx))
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
mod tests;
