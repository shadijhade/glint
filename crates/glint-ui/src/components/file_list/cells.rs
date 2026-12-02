//! One line of the list: a row of an item, or the header of a group. Built only for the lines on
//! screen.

use super::{FileList, Frame, InsideInfo, Track};
use crate::components::file_grid::thumbnail::thumbnail_square;
use crate::components::row_facts::{Media, MediaCells, media_cells};
use crate::dialogs::tags::{tag_color, tag_dots};
use crate::explorer::{HitLine, Line};
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use crate::{i18n, t};
use glint_model::columns::ColumnId;
use glint_model::entries::{
    CloudState, FileEntry, attr, cloud_state, is_archived, is_closed, is_hidden, is_locked, is_recycled,
};
use glint_model::file_types::{kind_of, push_type_label, type_label};
use glint_model::format::{format_count, format_date_shared, format_full_date, format_size};
use glint_model::groups::GroupHeader;
use glint_model::marks::{Label, Marks, comment_brief, shown};
use glint_model::num::{nearest_f32, nearest_f64, saturating_u32};
use glint_model::paths::parent_path;
use gpui_kit::{HighlightStyle, StyledText};
use std::collections::HashMap;

/// The height of a line, 1.875 rem (30 px at the usual size): a 28 px highlight with a pixel of air above and
/// below, so rows selected together read as rows, not as one slab.
pub const ROW_HEIGHT: Rems = rems(2.);
/// The air between a line's edge and its highlight, at the sides.
const INSET: Pixels = px(6.);
/// [`INSET`] for the list's tests, which measure the label's wash against it.
#[cfg(test)]
pub(super) const ROW_INSET: Pixels = INSET;
/// How far into its line a row's picture starts: past the inset, the highlight's border and its padding.
pub(super) const PICTURE_AT: Pixels = px(12.);
/// An item modified within the last hour gets a dot in its date.
const HOT_FOR_MS: i64 = 3_600_000;
/// A size bar only shows where it says something: 40% of the biggest here or more.
const BAR_FROM: f64 = 40.;
/// How many rows the biggest size is looked for in (`Math.min(rows.length, 4000)`).
pub const BIGGEST_OF: usize = 4000;

/// A folder's size: the index's total for a search result (or the Recycle Bin's, with `located`), else its size
/// measured here (`sizes`: the subfolders of the open folder, by name, from `Explorer::size_run`). A folder nobody has
/// measured has none.
pub fn size_of(entry: &FileEntry, located: bool, sizes: Option<&HashMap<String, u64>>) -> Option<u64> {
    if entry.dir {
        if located {
            (entry.size > 0).then_some(entry.size)
        } else {
            sizes.and_then(|sizes| sizes.get(&entry.name).copied())
        }
    } else {
        Some(entry.size)
    }
}

/// What the Size column says: the size, or "…" for a folder whose size is still being measured, else nothing.
pub fn size_words(entry: &FileEntry, size: Option<u64>, measuring: bool) -> String {
    match size {
        Some(size) => format_size(size),
        None if entry.dir && measuring => "…".to_string(),
        None => String::new(),
    }
}

/// A folder that files dragged in can be dropped on: not one in an archive (read-only), nor one Windows keeps
/// closed, nor one in the Recycle Bin. The drag part uses it to answer a drop over a row.
pub fn drop_path(entry: &FileEntry) -> Option<&str> {
    (entry.dir && !is_archived(entry) && !is_closed(entry) && !is_recycled(entry)).then_some(entry.path.as_str())
}

/// Why an item in an archive can't be opened, for its lock mark.
pub fn lock_reason(entry: &FileEntry) -> SharedString {
    if entry.attrs & attr::ENCRYPTED != 0 {
        t!("Password-protected")
    } else {
        t!("Compressed in a way Glint can't read")
    }
}

/// The size bar's share: whole percent of the biggest, or 0 below 40%.
pub fn size_percent(size: Option<u64>, max: u64) -> u32 {
    let Some(size) = size.filter(|&s| s > 0) else { return 0 };
    if max == 0 {
        return 0;
    }
    let share = nearest_f64(size) / nearest_f64(max) * 100.;
    if share >= BAR_FROM {
        // Math.round for positive values.
        saturating_u32((share + 0.5).floor())
    } else {
        0
    }
}

/// The biggest size among the first rows, which the bars are shares of.
pub fn biggest(rows: &crate::explorer::Rows, located: bool, sizes: Option<&HashMap<String, u64>>) -> u64 {
    (0..rows.len().min(BIGGEST_OF))
        .filter_map(|i| rows.get(i).and_then(|e| size_of(e, located, sizes)))
        .max()
        .unwrap_or(0)
}

/// The entries on the lines `lines` of the list (a group's header line has none), for asking what the rows say.
pub(super) fn entries_on(
    rows: &crate::explorer::Rows,
    lines: std::ops::Range<usize>,
) -> impl Iterator<Item = &FileEntry> + '_ {
    lines.filter_map(move |line| match rows.groups() {
        Some(groups) => groups
            .lines
            .get(line)
            .copied()
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| rows.get(at)),
        None => rows.get(line),
    })
}

/// File Explorer's words and marks for a cloud file's state.
fn cloud_mark(state: CloudState, t: &Tokens) -> (IconName, SharedString, Hsla) {
    match state {
        CloudState::Online => (IconName::Cloud, t!("Available when online"), sky(t)),
        CloudState::Local => (IconName::CircleCheck, t!("Available on this device"), t.success),
        CloudState::Kept => (IconName::CircleCheck, t!("Always available on this device"), t.success),
        CloudState::Pending => (IconName::RefreshCw, t!("Sync pending"), sky(t)),
    }
}

/// `text-sky-500`, the mark of a file that is not (or not yet) on this device.
fn sky(t: &Tokens) -> Hsla {
    theme::tailwind("sky-500").unwrap_or(t.tk_number)
}

impl FileList {
    /// The line `line` of the list: an item's row, or a group's header.
    pub(super) fn line_element(&self, frame: &Frame, t: &Tokens, line: usize, cx: &mut Context<Self>) -> AnyElement {
        match frame.rows.line(line) {
            Line::Row(i) => self.row_element(frame, t, i, cx),
            Line::Header(index, header) => match frame.rows.sections() {
                // A search's two parts: what it found by name, and inside files.
                Some(sections) => Self::section_header(frame, header, index, index == sections.inside, t, cx),
                None => group_header(header, index, t),
            },
            Line::Hit(at) => Self::hit_element(frame, t, line, at, cx),
            Line::Blank => div().h(ROW_HEIGHT).into_any_element(),
        }
    }

    /// A line under a file's row: a line of the file that matched the search (its number, or where it is in a
    /// document, then the line with the matches marked), or the count of the matching lines that aren't shown.
    /// Pressing it is pressing its file's row.
    fn hit_element(frame: &Frame, t: &Tokens, line: usize, at: HitLine, cx: &mut Context<Self>) -> AnyElement {
        let Some((entry, hit)) = frame.rows.hit(at) else {
            return div().h(ROW_HEIGHT).into_any_element();
        };
        let row = at.row as usize;
        let selected = frame.selected.contains(&entry.path);
        let rtl = i18n::is_rtl();
        let mono = theme::mono_font(cx);
        // Pressed, the line is what the preview of its file shows; double-pressed, it is where the editor opens.
        // A "more" line is for opening the rest of the lines instead.
        let spot = hit.line.filter(|_| at.more == 0).map(|line| (entry.path.clone(), line));
        let expands = (at.more > 0).then(|| entry.path.clone());
        // Under the name: past the row's inset, its padding, the icon and the gap after it.
        let indent = INSET + px(6.) + rems(1.).to_pixels(px(frame.box_px)) + px(8.);
        let (place, body, said) = hit_parts(hit, at.more, &mono, t);
        let fill = row_start()
            .id(("file-hit-fill", line))
            .size_full()
            .min_w_0()
            .gap(space(2.5))
            .pe(1.5)
            .rounded(theme::size::RADIUS_ROW)
            .text_size(theme::size::XS)
            .map(|fill| {
                if selected {
                    fill.bg(t.selected.opacity(0.5))
                } else {
                    let over = t.accent;
                    fill.hover(move |style| style.bg(over))
                }
            })
            .child(
                div()
                    .w(rems(2.75))
                    .flex_none()
                    .truncate()
                    .text_end()
                    .when(hit.label.is_none(), |d| d.font_family(mono))
                    .text_color(t.muted_foreground.opacity(0.6))
                    .child(place),
            )
            .child(body);
        // The line that ties a file's lines to its row, under the middle of its icon.
        let guide = div().absolute().top_0().bottom_0().w(px(1.)).bg(t.stroke).map(|guide| {
            let at = INSET + px(6.) + rems(0.5).to_pixels(px(frame.box_px));
            if rtl { guide.right(at) } else { guide.left(at) }
        });
        div()
            .id(("file-hit", line))
            .role(Role::Button)
            .aria_label(said)
            .aria_description(entry.name.clone())
            .relative()
            .w_full()
            .h(ROW_HEIGHT)
            .flex_none()
            .py(px(1.))
            .pe(1.5)
            .map(|line| if rtl { line.pr(indent) } else { line.pl(indent) })
            .child(guide)
            .child(fill)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.hit_down(row, event, spot.as_ref(), expands.as_deref(), window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(row, event, window, cx)),
            )
            .test_support()
            .into_any_element()
    }

    /// The header of one of a search's parts: "Names" with how many, "In comments" with how many (the files found
    /// by a comment or a tag), or "Inside files" with how many lines matched in how many files, a spinner and Stop
    /// while that is still being searched.
    fn section_header(
        frame: &Frame,
        header: &GroupHeader,
        index: usize,
        inside: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info: &InsideInfo = &frame.inside;
        let items = if header.count == 1 {
            t!("1 item")
        } else {
            t!("{n} items", n = format_count(header.count))
        };
        let in_comments = frame
            .rows
            .sections()
            .is_some_and(|sections| sections.comments == Some(index));
        let (glyph, name, counted): (IconName, SharedString, SharedString) = if in_comments {
            (IconName::MessageSquare, t!("In comments"), items)
        } else if inside {
            let lines = if info.matches == 1 {
                t!("1 line")
            } else {
                t!("{n} lines", n = format_count(info.matches))
            };
            let files = if info.files == 1 {
                t!("1 file")
            } else {
                t!("{n} files", n = format_count(info.files))
            };
            (
                IconName::TextSearch,
                t!("Inside files"),
                t!("{lines} in {files}", lines = lines, files = files),
            )
        } else {
            (IconName::Search, t!("Names"), items)
        };
        let tab = frame.tab;
        let running = inside && info.running;
        row_start()
            .id(("file-section", index))
            .role(Role::Group)
            .aria_label(name.clone())
            .aria_description(counted.clone())
            .w_full()
            .h(ROW_HEIGHT)
            .flex_none()
            .items_center()
            .gap(space(2.))
            .px(space(3.))
            .text_size(theme::size::XS)
            .child(icon(glyph).size(rems(0.875)).text_color(t.primary))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .child(name),
            )
            .child(div().text_color(t.muted_foreground).child(counted))
            .children((inside && info.limited).then(|| div().text_color(t.warning).child(t!("stopped at the limit"))))
            .children(running.then(|| {
                row_start()
                    .gap(space(1.5))
                    .child(
                        div()
                            .id("file-section-searching")
                            .role(Role::ProgressIndicator)
                            .aria_label(t!("Searching inside files"))
                            .child(Spinner::new().xsmall())
                            .test_support(),
                    )
                    .child(
                        Button::new("file-section-stop")
                            .ghost()
                            .xsmall()
                            .label(t!("Stop"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.explorer.update(cx, |explorer, cx| explorer.stop_inside(tab, cx));
                            })),
                    )
            }))
            // A hairline to the end edge, so the header reads as the start of a part.
            .child(div().flex_1().h(px(1.)).bg(t.stroke))
            .test_support()
            .into_any_element()
    }

    /// An item's row: its icon and name, then a cell for every column the list is wide enough for.
    fn row_element(&self, frame: &Frame, t: &Tokens, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = frame.rows.get(i) else {
            return div().h(ROW_HEIGHT).into_any_element();
        };
        let selected = frame.selected.contains(&entry.path);
        let focused = frame.focus_path.as_deref() == Some(entry.path.as_str());
        let flashed = frame.flashed.contains(&entry.path);
        let size = size_of(
            entry,
            frame.source.located(),
            frame.sizes.as_ref().map(|sizes| &*sizes.by_name),
        );
        let dropping = frame.drop_row.as_deref() == Some(entry.path.as_str());
        // A row selected just now eases its fill in (`calm::Eased`); one that was already selected, or dropped on, doesn't.
        let easing =
            !frame.fresh.is_empty() && selected && !dropping && !frame.inactive && frame.fresh.contains(&entry.path);
        let fill = if dropping {
            Fill::Dropping
        } else if easing {
            Fill::Easing
        } else {
            Fill::Plain
        };
        let row = RowCtx {
            frame,
            entry,
            i,
            t,
            selected,
            focused,
            fill,
        };
        // The date is the cache's own text, shared (the frame read the clock once); its full form, a tooltip's,
        // is made when the tooltip is shown.
        let date_text: SharedString = format_date_shared(entry.modified, frame.now, i18n::language()).into();
        let size_text = size_words(entry, size, frame.sizes.as_ref().is_some_and(|sizes| sizes.measuring));
        let text = RowText {
            percent: size_percent(size, frame.max_size),
            hot: !frame.source.recycled()
                && entry.modified > 0
                && (0..HOT_FOR_MS).contains(&(frame.now - entry.modified)),
            date_text,
            size_text,
        };
        let mut read = self.read_row(&row, cx);
        let name_cell = self.name_cell(&row, &mut read, cx);

        // The row's highlight: a rounded fill inside the line (hover, selection, the folder files will drop into),
        // holding the cells. The line around it is what is clicked, named and measured.
        let fill = row_start()
            .id(("file-row-fill", i))
            .relative()
            .size_full()
            .min_w_0()
            // With the line's inset and the border, text starts 12 px in: under the header's.
            .px(px(5.))
            .gap(space(3.))
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .text_size(theme::size::SM)
            .text_color(t.foreground)
            .when(row.fill == Fill::Easing, |fill| {
                fill.child(super::calm::easing_fill(
                    ("file-row-select", (frame.fresh_turn << 24) | i),
                    theme::selected_fill(cx, false),
                    theme::size::RADIUS_ROW,
                ))
            })
            .child(name_cell);
        let fill = track_cells(fill, &row, &read, &text);
        let fill = Self::lego_badge(fill, &row, cx);
        let fill = row_state(fill, &row, cx);
        let fill =
            if flashed {
                // The flash: the ring holds for the first fifth of 1.15 s, then fades out.
                let primary = t.primary;
                fill.with_animation(("file-row-flash", i), Animation::new(FLASH), move |fill, delta| {
                    match flash_strength(delta) {
                        strength if strength > 0. => fill
                            .bg(primary.opacity(0.25 * strength))
                            .border_color(primary.opacity(0.85 * strength)),
                        _ => fill,
                    }
                })
                .into_any_element()
            } else {
                fill.into_any_element()
            };

        let line = Self::row_line(&row, &read, &text, fill);
        Self::row_handlers(line, &row, cx).test_support().into_any_element()
    }

    /// The line a row is: named for a screen reader, dimmed when hidden, cut or being dragged, and holding the row's
    /// fill.
    fn row_line(row: &RowCtx, read: &RowRead, text: &RowText, fill: AnyElement) -> Stateful<Div> {
        let RowCtx {
            frame,
            entry,
            i,
            selected,
            focused,
            ..
        } = *row;
        // Hidden and cut items are dimmed; an item being dragged out is dimmer still (45%); a folder files are dragged
        // over (see `drop_path`) is tinted and outlined.
        let dim = is_dim(entry, frame.cut.contains(&entry.path));
        let dragged = frame.dragging.contains(&entry.path);
        let mut line = div()
            .id(("file-row", i))
            .role(Role::ListBoxOption)
            .aria_label(entry.name.clone())
            .when(frame.a11y_active, |line| {
                line.aria_description(describe_marked(
                    entry,
                    &text.size_text,
                    &text.date_text,
                    &read.media,
                    read.marked.as_ref(),
                ))
            })
            .aria_selected(selected)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(frame.rows.len())
            .w_full()
            .h(ROW_HEIGHT)
            .flex_none()
            .px(INSET)
            .py(px(1.))
            // The label's wash: a rounded fill inside the line, as the highlight is, and drawn before it, so the
            // pointer's fill lies over it. A selected row and the folder dropped on show their one fill alone:
            // their tints are fainter than a wash, which would read as the state (a label is not a state).
            .children(
                read.marked
                    .as_ref()
                    .and_then(|marked| marked.label.as_ref())
                    .filter(|_| !selected && row.fill != Fill::Dropping)
                    .map(|label| {
                        div()
                            .id(("file-row-wash", i))
                            .absolute()
                            .top(px(1.))
                            .bottom(px(1.))
                            .left(INSET)
                            .right(INSET)
                            .rounded(theme::size::RADIUS_ROW)
                            .bg(label.wash)
                            .test_support()
                    }),
            )
            .child(fill);
        if let Some(opacity) = dimness(dim, dragged) {
            line = line.opacity(opacity);
        }
        // Identical in both panes: dimmed (`opacity-60`, which wins over the other dimming) unless selected.
        if !selected && frame.same_as_other(entry) {
            line = line.opacity(super::diff::SAME_OPACITY);
        }
        if focused {
            line = line.aria_active_descendant();
        }
        line
    }

    /// What was read of an item: its marks (a label, tags, a comment: nothing is made for an item without any, or
    /// not read yet), and what it says of itself while a column of that is shown. Both are empty until read.
    fn read_row(&self, row: &RowCtx, cx: &App) -> RowRead {
        let RowCtx { frame, entry, i, .. } = *row;
        let facts = self.facts.read(cx);
        let marked = facts
            .marks_of(&frame.facts_key, &entry.path)
            .filter(|marks| !marks.is_empty())
            .map(|marks| row_marks(marks, &crate::state::settings(cx).labels, cx));
        // The Tags column says the tags; while it shows, the name's cell has no dots.
        let tags_column = marked.is_some()
            && frame
                .tracks
                .iter()
                .any(|track| matches!(track, Track::Column { id: ColumnId::Tags, .. }));
        let tag_dots = marked
            .as_ref()
            .filter(|_| !tags_column)
            .and_then(|marked| tag_dots(("file-list-tags", i), &marked.tags, cx))
            .map(IntoElement::into_any_element);
        let media = if frame.media == Media::None {
            MediaCells::default()
        } else {
            media_cells(entry, facts.media_of(&frame.facts_key, entry))
        };
        RowRead {
            marked,
            tag_dots,
            media,
        }
    }

    /// The name's cell: the item's icon (a picture's or a video's own small image once it is in), then the name, or
    /// the box it is renamed in, and what is said of the item after it.
    fn name_cell(&self, row: &RowCtx, read: &mut RowRead, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { frame, entry, i, t, .. } = *row;
        let kind = kind_of(entry);
        let renaming = frame.renaming.as_deref() == Some(entry.path.as_str());
        let mark = match self.look_of(frame, entry, cx) {
            Some(look) => thumbnail_square(&look, kind, frame.box_px, frame.box_px, false, cx).into_any_element(),
            None => match entry
                .dir
                .then(|| self.explorer.read(cx).known_id_of(&entry.path))
                .flatten()
            {
                Some(known) => crate::art::known_folder(known, px(frame.box_px), cx).into_any_element(),
                None => crate::art::kind(kind, px(frame.box_px), cx).into_any_element(),
            },
        };
        // The grid has just given way to the list: the picture is on its way from its tile.
        let flying = frame
            .morph
            .as_ref()
            .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
        let mark = match flying {
            Some((from, along)) => crate::stage::flown(mark, from, None, along).into_any_element(),
            None => mark,
        };
        // The name as drawn, which is also its tooltip's text (so one string serves both).
        let name_text = isolate(entry.name.clone());
        let name_tip = name_text.clone();
        let mut name_cell = row_start()
            .id(("file-list-name", i))
            .gap(space(2.))
            .flex_1()
            .min_w_0()
            .child(mark)
            .tooltip(move |window, cx| tooltip_under(name_tip.clone(), window, cx));
        name_cell = match self.rename.as_ref().filter(|_| renaming) {
            Some(rename) => name_cell.child(Self::rename_input(rename, cx)),
            None => name_cell.child(div().min_w_0().truncate().child(name_text)),
        };
        // A comment: a small note mark after the name, which gives way before the name does.
        if let Some(comment) = read.marked.as_ref().and_then(|marked| marked.comment.clone()) {
            name_cell = name_cell.child(note_mark(i, comment, t));
        }
        // How the item differs from its namesake in the other pane (compare panes).
        let diff = frame.diffs.as_ref().and_then(|diffs| diffs.status(entry));
        if let Some(badge) = diff.and_then(super::diff::diff_badge) {
            name_cell = name_cell.child(super::diff::badge_element(
                ("file-list-diff", i),
                &entry.name,
                &badge,
                cx,
            ));
        }
        if let Some(dots) = read.tag_dots.take() {
            name_cell = name_cell.child(dots);
        }
        name_cell = status_marks(name_cell, row);
        // What is in the folder, at the end of its name's column: there while the pointer is on the row, and on
        // the row the keyboard is on. The folder was read ahead when either came to it, so this is said before it
        // is opened.
        // Only a row that shows it builds it: a folder the pointer is not on, or the keyboard, has no cell.
        if let Some(peek) = entry
            .dir
            .then(|| shows_peek(frame, entry, row.focused))
            .filter(|&shows| shows)
            .and_then(|_| frame.peeks.iter().find(|peek| peek.path == entry.path))
        {
            name_cell = name_cell.child(div().flex_1().min_w_0()).child(peek_cell(i, peek, t));
        }
        name_cell
    }

    /// File Lego: the ring filling while the pointer dwells on this file, then the pill saying what the drop does.
    /// Over the row's end, not in its cells, so the badge never moves a name.
    fn lego_badge(fill: Stateful<Div>, row: &RowCtx, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { frame, entry, i, t, .. } = *row;
        let badge = match (&frame.lego_arming, &frame.drop_pill) {
            (Some((path, turn)), _) if *path == entry.path => {
                Some(super::lego::badge(("file-list-lego-pill", i), *turn, None, t, cx))
            }
            (_, Some((path, words))) if *path == entry.path => Some(super::lego::badge(
                ("file-list-lego-pill", i),
                0,
                Some(SharedString::from(words.clone())),
                t,
                cx,
            )),
            _ => None,
        };
        match badge {
            Some(badge) => fill.child(super::lego::row_overlay(badge)),
            None => fill,
        }
    }

    /// What the pointer does on a row: presses, and resting on it, which finds out what isn't known about its item
    /// (on a folder it also reads the folder ahead, and leaving it stops that). In hop mode (Alt+J) the row is a
    /// target, and a hint on it acts as a click on it.
    fn row_handlers(line: Stateful<Div>, row: &RowCtx, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { entry, i, .. } = *row;
        let folder = entry.dir.then(|| entry.path.clone());
        let line = line
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(i, event, window, cx)),
            );
        let line = line.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.rest_on_row(i, *hovered, cx);
            if let Some(path) = &folder {
                this.hover_folder_row(path, *hovered, cx);
                this.explorer.update(cx, |explorer, cx| {
                    if *hovered {
                        explorer.hover_folder(path, cx);
                    } else {
                        explorer.leave_folder();
                    }
                });
            }
        }));
        crate::components::hop::mark(line, || {
            let (list, path) = (cx.entity().downgrade(), entry.path.clone());
            crate::components::hop::Mark::new(
                crate::components::hop::Kind::Row,
                cx.entity_id().as_u64(),
                entry.name.clone(),
                move |window, cx| {
                    list.update(cx, |this, cx| {
                        this.row_down(i, &crate::components::hop::click(Point::default()), window, cx);
                        this.explorer.update(cx, |e, cx| e.select_only(Some(&path), cx));
                    })
                    .ok();
                },
            )
        })
    }
}

/// What a row is drawn from.
#[derive(Clone, Copy)]
struct RowCtx<'a> {
    frame: &'a Frame,
    entry: &'a FileEntry,
    i: usize,
    t: &'a Tokens,
    selected: bool,
    /// The item the keyboard is on.
    focused: bool,
    fill: Fill,
}

/// How the row's fill starts: a row selected just now eases its in, and the folder files are dropped on is tinted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Plain,
    Dropping,
    Easing,
}

/// What was read of an item.
struct RowRead {
    marked: Option<RowMarks>,
    tag_dots: Option<AnyElement>,
    media: MediaCells,
}

/// The words a row's cells say.
struct RowText {
    /// The date, as the cache words it.
    date_text: SharedString,
    size_text: String,
    /// The size as a share of the biggest, for the bar.
    percent: u32,
    /// Modified just now.
    hot: bool,
}

/// What follows an item's name when it says more: a cloud state, or why it can't be read.
fn status_marks(mut name_cell: Stateful<Div>, row: &RowCtx) -> Stateful<Div> {
    let RowCtx { entry, i, t, .. } = *row;
    if let Some(state) = cloud_state(entry) {
        let (name, label, color) = cloud_mark(state, t);
        name_cell = name_cell.child(
            div()
                .id(("file-list-cloud", i))
                .role(Role::Image)
                .aria_label(label)
                .flex_none()
                .child(icon(name).size(rems(0.875)).text_color(color))
                .test_support(),
        );
    }
    if is_locked(entry) {
        // A key for a password, a crossed-out file for what Glint can't read.
        let mark = if entry.attrs & attr::ENCRYPTED != 0 {
            IconName::KeyRound
        } else {
            IconName::FileX
        };
        let label = lock_reason(entry);
        name_cell = name_cell.child(
            div()
                .id(("file-list-lock", i))
                .role(Role::Image)
                .aria_label(label)
                .flex_none()
                .child(icon(mark).size(rems(0.875)).text_color(t.warning))
                .test_support(),
        );
    }
    name_cell
}

/// A cell for every column the list is wide enough for, after the name's.
fn track_cells(mut fill: Stateful<Div>, row: &RowCtx, read: &RowRead, text: &RowText) -> Stateful<Div> {
    let RowCtx { frame, entry, i, t, .. } = *row;
    let (media, marked) = (&read.media, read.marked.as_ref());
    for track in &frame.tracks {
        fill = match *track {
            Track::Name => fill,
            Track::Where => {
                let place = match (&frame.where_of, frame.source.recycled()) {
                    (_, true) => entry.origin.clone().unwrap_or_default(),
                    (Some(relative), false) => relative(&entry.path),
                    (None, false) => String::new(),
                };
                // Its title was the folder it is in (where it was deleted from, in the Recycle Bin).
                let title = isolate(if frame.source.recycled() {
                    entry.origin.clone().unwrap_or_default()
                } else {
                    parent_path(&entry.path)
                });
                fill.child(
                    where_track(div().id(("file-list-where-cell", i)))
                        .truncate()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(isolate(place))
                        .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx)),
                )
            }
            Track::Column { id, width } => fill.child(match id {
                ColumnId::Modified => date_cell(
                    i,
                    width,
                    text.date_text.clone(),
                    (entry.modified, frame.source.recycled()),
                    text.hot,
                    t,
                ),
                ColumnId::Type => text_cell(width, type_label(entry), false, t),
                // What photos, videos and songs say about themselves, empty until read.
                ColumnId::Taken => taken_cell(i, width, media, t),
                ColumnId::Dimensions => text_cell(width, media.dimensions.clone(), false, t),
                ColumnId::Duration => text_cell(width, media.duration.clone(), true, t),
                ColumnId::Artist => said_cell(("file-list-artist", i), width, media.artist.clone(), t),
                ColumnId::Album => said_cell(("file-list-album", i), width, media.album.clone(), t),
                ColumnId::Size => size_cell(width, text.size_text.clone(), text.percent, t),
                // The marks', drawn only for an item whose marks are read and not empty.
                ColumnId::Label => label_cell(i, width, marked, t),
                // `box_px` is 1.25 rem: the text size's rem, for the chips' estimated widths.
                ColumnId::Tags => tags_cell(i, width, marked, frame.box_px / 1.25, t),
                ColumnId::Comment => comment_cell(i, width, marked, t),
            }),
        };
    }
    fill
}

/// The row's state: the folder files will go into is tinted and outlined, a selected row takes the selection's fill
/// (a quiet gray in the pane the keyboard isn't in), and the keyboard's place is ringed when the selection doesn't
/// say it.
fn row_state(fill: Stateful<Div>, row: &RowCtx, cx: &App) -> Stateful<Div> {
    let RowCtx {
        frame,
        t,
        selected,
        focused,
        ..
    } = *row;
    // The item the keyboard is on, in the pane the keyboard is in.
    let current = focused && !frame.inactive;
    let mut fill = if row.fill == Fill::Dropping {
        // The folder the files will go into: tinted and outlined.
        fill.bg(t.primary.opacity(0.20)).border_color(t.primary)
    } else if selected {
        if frame.inactive {
            // The pane the keyboard isn't in: a quiet gray, as an unfocused window shows it.
            fill.bg(t.selected_inactive)
        } else {
            let over = theme::selected_fill(cx, true);
            if row.fill == Fill::Easing {
                // Just selected: its fill (drawn first, under the text) fades in rather than switching on.
                fill.hover(move |style| style.bg(over))
            } else {
                fill.bg(theme::selected_fill(cx, false))
                    .hover(move |style| style.bg(over))
            }
        }
    } else {
        let over = t.accent;
        fill.hover(move |style| style.bg(over))
    };
    // The keyboard's place when it isn't plain from the selection: on an item that isn't selected, or on
    // one of several that are.
    if current && (!selected || frame.selected.len() > 1) {
        fill = fill.border_color(t.primary.opacity(0.7));
    }
    fill
}

/// Whether the row of the folder `entry` says what the folder holds: while the pointer is on it, and on the row the
/// keyboard is on (`focused`, in the pane the keyboard is in).
pub(super) fn shows_peek(frame: &Frame, entry: &FileEntry, focused: bool) -> bool {
    (focused && !frame.inactive) || frame.hovered_folder.as_deref() == Some(entry.path.as_str())
}

/// What a folder holds, said in its row ([`super::Peek`]): its words, then its make-up as a small band. Built only
/// for a row that shows it ([`shows_peek`]); it gives way before the name does when the column is narrow.
fn peek_cell(i: usize, peek: &super::Peek, t: &Tokens) -> impl IntoElement {
    let band = row_start()
        .flex_none()
        .w(rems(2.5))
        .h(px(3.))
        .gap(px(1.))
        .children(peek.band.iter().map(|(color, share)| {
            div()
                .h_full()
                .flex_shrink(1.)
                .w(relative(*share))
                .rounded_full()
                .bg(*color)
        }));
    row_start()
        .id(("file-list-peek", i))
        .role(Role::Note)
        .aria_label(peek.words.clone())
        .min_w_0()
        .flex_shrink(1000.)
        .overflow_hidden()
        .gap(space(2.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::kit::rtl_line(peek.words.clone())),
        )
        .child(band)
        .test_support()
}

/// How long a flash lasts (`glint-flash`'s 1.15 s).
pub(super) const FLASH: std::time::Duration = std::time::Duration::from_millis(1150);

/// How strong the flash's ring is `delta` (0 to 1) of the way through [`FLASH`]: full until a fifth of the way,
/// then easing out to nothing (the keyframes' `cubic-bezier(0.22, 1, 0.36, 1)` between them, close enough as a quint).
pub(super) fn flash_strength(delta: f32) -> f32 {
    const HOLD: f32 = 0.2;
    if delta <= HOLD {
        return 1.;
    }
    let along = ((delta - HOLD) / (1. - HOLD)).clamp(0., 1.);
    (1. - along).powi(5)
}

/// Whether a row is dimmed: hidden items, and items cut to the clipboard.
pub(super) fn is_dim(entry: &FileEntry, cut: bool) -> bool {
    is_hidden(entry) || cut
}

/// How dim a row is drawn: hidden and cut items to 55%, an item being dragged out to 45% (`opacity-55`,
/// `opacity-45`); None for a plain row.
pub(super) fn dimness(dim: bool, dragged: bool) -> Option<f32> {
    if dragged {
        Some(0.45)
    } else if dim {
        Some(0.55)
    } else {
        None
    }
}

/// Where an item is takes a little less of the free width than the name does (`minmax(0, 0.9fr)` against
/// `minmax(0, 1fr)`).
pub(super) fn where_track<E: Styled>(cell: E) -> E {
    let mut cell = cell.flex_1().min_w_0();
    cell.style().flex_grow = Some(0.9);
    cell
}

/// "Document, 12 KB, Today 9:31 PM": what a row says besides its name, for a screen reader: its kind, size and date,
/// then what its file says of itself, in the columns of that (a screen reader hears them as the cells are drawn).
/// Written into one string, as it is made for every visible row on every frame.
#[cfg(test)]
fn describe_row(entry: &FileEntry, size: &str, date: &str, media: &MediaCells) -> SharedString {
    describe_marked(entry, size, date, media, None)
}

/// [`describe_row`] and then the item's label, tags and comment (its first line), when it has them.
pub(super) fn describe_marked(
    entry: &FileEntry,
    size: &str,
    date: &str,
    media: &MediaCells,
    marked: Option<&RowMarks>,
) -> SharedString {
    let mut out = String::with_capacity(64);
    push_type_label(entry, &mut out);
    for part in [
        size,
        date,
        media.taken.as_str(),
        media.dimensions.as_str(),
        media.duration.as_str(),
        media.artist.as_str(),
        media.album.as_str(),
    ] {
        if !part.is_empty() {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(part);
        }
    }
    if let Some(marked) = marked {
        let mut say = |words: SharedString| {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(&words);
        };
        if let Some(label) = &marked.label {
            say(t!("label {name}", name = label.name));
        }
        if !marked.tags.is_empty() {
            say(t!("tags {list}", list = marked.tags.join(", ")));
        }
        if let Some(first) = marked
            .comment
            .as_deref()
            .map(first_line)
            .filter(|first| !first.is_empty())
        {
            say(t!("comment: {first}", first = first));
        }
    }
    out.into()
}

// ---- The marks: a label, tags, a comment --------------------------------------------------

/// The most chips the Tags column draws, whatever the width.
const MOST_CHIPS: usize = 16;

/// What a row draws of its item's marks, made only for an item whose marks are read and not empty: a row
/// without marks makes none of this.
pub(super) struct RowMarks {
    pub label: Option<LabelLook>,
    /// The tags to draw: the item's, less the one drawn as its label (a 0.16 color tag).
    pub tags: Vec<String>,
    /// The comment, lines kept (`comment_brief`: a long one's start).
    pub comment: Option<SharedString>,
}

/// A label as a row draws it: its name, its own color, and the wash that color makes.
pub(super) struct LabelLook {
    pub name: String,
    pub tone: Hsla,
    pub wash: Hsla,
}

/// What `marks` are drawn as, with the labels this PC has. A label this PC lacks is drawn in `tag_color` of its
/// name, as strongly washed as any label is (`theme::label_wash`).
pub(super) fn row_marks(marks: &Marks, labels: &[Label], cx: &App) -> RowMarks {
    let shown = shown(labels, marks);
    let label = shown.label.map(|name| {
        if let Some(own) = shown.place.and_then(|at| labels.get(at)) {
            LabelLook {
                tone: theme::label_tone(own.color),
                wash: theme::label_wash(own.color, cx),
                name,
            }
        } else {
            let tone = tag_color(&name);
            LabelLook {
                wash: Hsla {
                    a: theme::label_wash(0, cx).a,
                    ..tone
                },
                tone,
                name,
            }
        }
    });
    RowMarks {
        label,
        tags: shown.tags,
        comment: marks
            .comment
            .as_deref()
            .filter(|comment| !comment.trim().is_empty())
            .map(|comment| SharedString::from(comment_brief(comment).into_owned())),
    }
}

/// A comment's first line (the first that says something), for a cell and for a screen reader.
pub(super) fn first_line(comment: &str) -> &str {
    comment.lines().find(|line| !line.trim().is_empty()).unwrap_or("")
}

/// How many of `tags` the Tags column draws as chips in `width` pixels, a rem being `rem` pixels: all of them when
/// they fit, else as many as fit with room for "+N" after them (never fewer than one, never more than
/// `MOST_CHIPS`). The width of a chip is estimated from its characters: text is not measured on the UI thread
/// for every row.
pub(super) fn chips_fit(tags: &[String], width: f32, rem: f32) -> usize {
    // A chip: its dot, the gap after it and its letters; the gap between chips; what "+N" takes.
    const BETWEEN: f32 = 0.375;
    const MORE: f32 = 1.75;
    let chip = |tag: &String| 1. + 0.45 * nearest_f32(tag.chars().count());
    let room = if rem > 0. { width / rem } else { 0. };
    let all: f32 = tags.iter().map(chip).sum::<f32>() + BETWEEN * nearest_f32(tags.len().saturating_sub(1));
    if all <= room && tags.len() <= MOST_CHIPS {
        return tags.len();
    }
    let mut used = MORE;
    let mut fit = 0;
    for tag in tags.iter().take(MOST_CHIPS) {
        used += chip(tag) + BETWEEN;
        if used > room {
            break;
        }
        fit += 1;
    }
    fit.max(1).min(tags.len())
}

/// The note mark after a name: a stroke icon in the muted color, the comment as its tooltip. It gives way before
/// the name does, as the folder's peek does.
fn note_mark(i: usize, comment: SharedString, t: &Tokens) -> impl IntoElement {
    let tip = comment.clone();
    div()
        .id(("file-list-note", i))
        .role(Role::Image)
        .aria_label(t!("Comment"))
        .aria_description(comment)
        .min_w_0()
        .flex_shrink(1000.)
        .overflow_hidden()
        .child(
            icon(IconName::StickyNote)
                .size(rems(0.875))
                .text_color(t.muted_foreground),
        )
        .tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
        .test_support()
}

/// The Label column: a pill with the label's name on its wash, a dot of its color at its start; empty for none.
fn label_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, t: &Tokens) -> AnyElement {
    let Some(label) = marked.and_then(|marked| marked.label.as_ref()) else {
        return text_cell(width, String::new(), false, t);
    };
    let name = SharedString::from(label.name.clone());
    row_start()
        .id(("file-list-label", i))
        .role(Role::Note)
        .aria_label(name.clone())
        .w(width)
        .flex_none()
        .overflow_hidden()
        .text_size(theme::size::XS)
        .child(
            row_start()
                .id(("file-list-label-pill", i))
                .items_center()
                .min_w_0()
                .gap(space(1.5))
                .px(space(2.))
                .h(rems(1.25))
                .rounded_full()
                .bg(label.wash)
                .text_color(t.foreground)
                .child(
                    div()
                        .id(("file-list-label-dot", i))
                        .flex_none()
                        .size(rems(0.5))
                        .rounded_full()
                        .bg(label.tone)
                        .test_support(),
                )
                .child(div().min_w_0().truncate().child(isolate(name)))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// The Tags column: a chip for each tag (its dot in `tag_color`, its name) as many as fit, then "+N"; all of them
/// in the tooltip.
fn tags_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, rem: f32, t: &Tokens) -> AnyElement {
    let Some(marked) = marked.filter(|marked| !marked.tags.is_empty()) else {
        return text_cell(width, String::new(), false, t);
    };
    let tags = &marked.tags;
    let fit = chips_fit(tags, f32::from(width), rem);
    let all = SharedString::from(tags.join(", "));
    let tip = all.clone();
    let more = tags.len() - fit;
    row_start()
        .id(("file-list-tags-cell", i))
        .role(Role::Group)
        .aria_label(t!("Tags: {tags}", tags = all))
        .w(width)
        .flex_none()
        .overflow_hidden()
        .items_center()
        .gap(space(1.5))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .children(tags.iter().take(fit).enumerate().map(|(n, tag)| {
            row_start()
                .id(("file-list-tag-chip", i * MOST_CHIPS + n))
                .items_center()
                .min_w_0()
                .gap(space(1.))
                .child(
                    div()
                        .flex_none()
                        .size(space(2.))
                        .rounded_full()
                        .bg(tag_color(tag))
                        .border_1()
                        .border_color(t.background),
                )
                .child(div().min_w_0().truncate().child(isolate(tag.clone())))
                .test_support()
        }))
        .children((more > 0).then(|| {
            let words = t!("+{n}", n = more);
            div()
                .id(("file-list-tag-more", i))
                .role(Role::Note)
                .aria_label(words.clone())
                .flex_none()
                .child(words)
                .test_support()
        }))
        .tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
        .test_support()
        .into_any_element()
}

/// The Comment column: the comment's first line, cut with an ellipsis; the whole comment is the tooltip.
fn comment_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, t: &Tokens) -> AnyElement {
    let Some(comment) = marked.and_then(|marked| marked.comment.clone()) else {
        return text_cell(width, String::new(), false, t);
    };
    let first = SharedString::from(first_line(&comment).to_string());
    let tip = comment.clone();
    div()
        .id(("file-list-comment", i))
        .role(Role::Note)
        .aria_label(first.clone())
        .aria_description(comment)
        .w(width)
        .flex_none()
        .truncate()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(isolate(first))
        .tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
        .test_support()
        .into_any_element()
}

/// The date's title: the full date and time ("Deleted …" in the Recycle Bin).
fn full_date_title(modified: i64, recycled: bool) -> SharedString {
    if recycled {
        t!("Deleted {date}", date = format_full_date(modified))
    } else {
        format_full_date(modified).into()
    }
}

/// A hit line's number or label, its text, and what a screen reader says of it. A "more" line (`more` above zero)
/// has the count of the matching lines that aren't shown instead.
fn hit_parts(
    hit: &crate::explorer::Hit,
    more: u32,
    mono: &SharedString,
    t: &Tokens,
) -> (SharedString, AnyElement, SharedString) {
    if more > 0 {
        let words = if more == 1 {
            t!("1 more matching line")
        } else {
            t!("{n} more matching lines", n = more)
        };
        return (
            SharedString::default(),
            div()
                .text_color(t.muted_foreground.opacity(0.8))
                .child(words.clone())
                .into_any_element(),
            words,
        );
    }
    let place: SharedString = hit
        .label
        .clone()
        .or_else(|| hit.line.map(|n| n.to_string()))
        .unwrap_or_default()
        .into();
    let plain: String = hit.parts.iter().map(|part| part.text.as_str()).collect();
    let said = match (&hit.label, hit.line) {
        (Some(label), _) => format!("{label}: {plain}"),
        (None, Some(n)) => t!("Line {n}: {text}", n = n, text = plain).to_string(),
        (None, None) => plain,
    };
    // A document's passage is prose, in the list's own font; a file's line is code.
    let prose = hit.label.is_some();
    (
        place,
        div()
            .min_w_0()
            .truncate()
            .when(!prose, |d| d.font_family(mono.clone()))
            .text_color(t.muted_foreground)
            .child(hit_text(hit, t))
            .into_any_element(),
        said.into(),
    )
}

/// A line that matched a search, with the matches marked. The matches' places are byte offsets into the text
/// that is drawn; a line that starts right to left is isolated first, which moves them past the mark.
fn hit_text(hit: &crate::explorer::Hit, t: &Tokens) -> StyledText {
    let mut joined = String::new();
    let mut ranges: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    for part in &hit.parts {
        let start = joined.len();
        joined.push_str(&part.text);
        if part.hit {
            ranges.push((
                start..joined.len(),
                HighlightStyle {
                    color: Some(t.foreground),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    background_color: Some(t.primary.opacity(0.28)),
                    ..Default::default()
                },
            ));
        }
    }
    let shown = isolate(joined.clone());
    let shift = if shown.len() == joined.len() {
        0
    } else {
        '\u{2067}'.len_utf8()
    };
    let ranges = ranges
        .into_iter()
        .map(|(range, style)| (range.start + shift..range.end + shift, style))
        .collect::<Vec<_>>();
    StyledText::new(shown).with_highlights(ranges)
}

/// A group's header line: its name, how many items it has and their size.
fn group_header(header: &GroupHeader, index: usize, t: &Tokens) -> AnyElement {
    let count = if header.count == 1 {
        t!("{n} item", n = header.count)
    } else {
        t!("{n} items", n = header.count)
    };
    let counted = if header.size > 0 {
        format!("{count} · {}", format_size(header.size))
    } else {
        count.to_string()
    };
    // Named groups, so a screen reader hears which kind the rows after one belong to.
    row_start()
        .id(("file-group", index))
        .role(Role::Group)
        .aria_label(header.label.clone())
        .aria_description(counted.clone())
        .w_full()
        .h(ROW_HEIGHT)
        .flex_none()
        .items_end()
        .gap(space(2.))
        .px(space(3.))
        .pb(space(1.))
        .border_b_1()
        .border_color(t.border.opacity(0.7))
        .text_size(theme::size::XS)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.foreground)
                .child(isolate(header.label.clone())),
        )
        .child(div().text_color(t.muted_foreground).child(counted))
        .test_support()
        .into_any_element()
}

/// A plain column cell: a clipped line of small muted text; numbers that compare by their ends sit at the end.
fn text_cell(width: Pixels, text: String, end: bool, t: &Tokens) -> AnyElement {
    let cell = div()
        .w(width)
        .flex_none()
        .truncate()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground);
    let cell = if end { cell.text_end() } else { cell.text_start() };
    cell.child(isolate(text)).into_any_element()
}

/// When it was taken: the date the file says in text close to the foreground's, else (for a picture or video that
/// doesn't say) its modified date, dimmer. The tooltip says which.
fn taken_cell(i: usize, width: Pixels, media: &MediaCells, t: &Tokens) -> AnyElement {
    let color = if media.taken_says {
        t.foreground.opacity(0.8)
    } else {
        t.muted_foreground.opacity(0.7)
    };
    let cell = div()
        .id(("file-list-taken", i))
        .w(width)
        .flex_none()
        .truncate()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(color)
        .child(isolate(media.taken.clone()));
    match media.taken_title.clone().filter(|_| !media.taken.is_empty()) {
        Some(title) => {
            let title: SharedString = title.into();
            cell.tooltip(move |window, cx| tooltip_under(title.clone(), window, cx))
                .test_support()
                .into_any_element()
        }
        None => cell.test_support().into_any_element(),
    }
}

/// A plain text a file says (its artist, its album), with the text itself as its tooltip for when it is cut.
fn said_cell(id: (&'static str, usize), width: Pixels, text: String, t: &Tokens) -> AnyElement {
    let cell = div()
        .id(id)
        .w(width)
        .flex_none()
        .truncate()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground);
    if text.is_empty() {
        return cell.test_support().into_any_element();
    }
    let title: SharedString = text.clone().into();
    cell.child(isolate(text))
        .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx))
        .test_support()
        .into_any_element()
}

/// The date: small and muted, with a green dot when it changed in the last hour. Its tooltip is the full date.
/// The tooltip is made when it is shown, from `title` (modified, recycled).
fn date_cell(i: usize, width: Pixels, text: SharedString, title: (i64, bool), hot: bool, t: &Tokens) -> AnyElement {
    row_start()
        .id(("file-list-date", i))
        .w(width)
        .flex_none()
        .gap(space(1.5))
        .overflow_hidden()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .when(hot, |this| {
            this.child(
                div()
                    .id("file-list-hot")
                    .role(Role::Image)
                    .aria_label(t!("Modified within the last hour"))
                    .size(rems(0.375))
                    .flex_none()
                    .rounded_full()
                    .bg(t.success),
            )
        })
        .child(div().min_w_0().truncate().child(text))
        .tooltip(move |window, cx| tooltip_under(full_date_title(title.0, title.1), window, cx))
        .into_any_element()
}

/// The size: at the end of its cell, over a bar showing its share of the biggest here.
fn size_cell(width: Pixels, text: String, percent: u32, t: &Tokens) -> AnyElement {
    let bar = (percent > 0).then(|| {
        let bar = div()
            .absolute()
            .top(space(0.5))
            .bottom(space(0.5))
            .w(relative(nearest_f32(percent) / 100.))
            .rounded(theme::size::RADIUS_SM)
            // A meter, not a mark: the hover's own gray, so the accent stays for what is selected.
            .bg(t.accent);
        // The bar grows from the end edge.
        if i18n::is_rtl() { bar.left_0() } else { bar.right_0() }
    });
    row_start()
        .relative()
        .w(width)
        .flex_none()
        .h(rems(1.25))
        .justify_end()
        .overflow_hidden()
        .rounded(theme::size::RADIUS_SM)
        .px(space(1.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .children(bar)
        .child(div().relative().truncate().child(text))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};

    #[test]
    fn the_flash_holds_then_fades_to_nothing() {
        assert_eq!(flash_strength(0.), 1.);
        assert_eq!(flash_strength(0.2), 1.);
        let (a, b, c) = (flash_strength(0.3), flash_strength(0.5), flash_strength(0.9));
        assert!(1. > a && a > b && b > c && c > 0., "{a} {b} {c}");
        assert_eq!(flash_strength(1.), 0.);
        assert_eq!(flash_strength(2.), 0.);
    }

    #[test]
    fn a_folder_has_a_size_only_where_the_index_gave_one() {
        let dir = folder("C:\\x", "docs");
        assert_eq!(
            size_of(&dir, false, None),
            None,
            "a folder in a plain listing has none until it is measured"
        );
        assert_eq!(size_of(&dir, true, None), None, "fd's results come without a size (0)");
        let mut sized = folder("C:\\x", "docs");
        sized.size = 4096;
        assert_eq!(size_of(&sized, true, None), Some(4096));
        assert_eq!(size_of(&file("C:\\x", "a.txt", 10, 0), false, None), Some(10));
        // A folder measured here has the size measured, and a search result keeps the index's.
        let measured = HashMap::from([("docs".to_string(), 7_000u64)]);
        assert_eq!(size_of(&dir, false, Some(&measured)), Some(7_000));
        assert_eq!(size_of(&dir, true, Some(&measured)), None);
        assert_eq!(size_of(&sized, true, Some(&measured)), Some(4096));
        assert_eq!(size_of(&folder("C:\\x", "other"), false, Some(&measured)), None);
    }

    #[test]
    fn a_folder_being_measured_says_so_until_it_has_a_size() {
        let dir = folder("C:\\x", "docs");
        assert_eq!(size_words(&dir, None, true), "…");
        assert_eq!(size_words(&dir, None, false), "");
        assert_eq!(
            size_words(&dir, Some(2048), true),
            "2.0 KB",
            "a measured folder keeps its size"
        );
        let a_file = file("C:\\x", "a.txt", 10, 0);
        assert_eq!(size_words(&a_file, Some(10), true), "10 B");
    }

    #[test]
    fn only_a_folder_that_can_take_files_is_a_drop_target() {
        let plain = folder("C:\\x", "docs");
        assert_eq!(drop_path(&plain), Some("C:\\x\\docs"));
        let mut closed = folder("C:\\x", "locked");
        closed.attrs |= attr::CLOSED;
        let mut archived = folder("C:\\x", "inside");
        archived.attrs |= attr::IN_ARCHIVE;
        let mut recycled = folder("C:\\x", "gone");
        recycled.attrs |= attr::RECYCLED;
        for no in [closed, archived, recycled, file("C:\\x", "a.txt", 1, 0)] {
            assert_eq!(drop_path(&no), None, "{}", no.name);
        }
    }

    #[test]
    fn a_bar_shows_only_from_forty_percent_of_the_biggest() {
        assert_eq!(size_percent(Some(100), 100), 100);
        assert_eq!(size_percent(Some(40), 100), 40);
        assert_eq!(size_percent(Some(39), 100), 0);
        assert_eq!(size_percent(Some(0), 100), 0);
        assert_eq!(size_percent(None, 100), 0);
        assert_eq!(size_percent(Some(5), 0), 0);
        // Halves round up, as Math.round does.
        assert_eq!(size_percent(Some(405), 1000), 41);
    }

    #[test]
    fn hidden_and_cut_items_are_dimmed() {
        let plain = file("C:\\x", "a.txt", 1, 0);
        assert!(!is_dim(&plain, false));
        assert!(is_dim(&plain, true), "cut");
        let mut hidden = file("C:\\x", ".secret", 1, 0);
        hidden.attrs |= attr::HIDDEN;
        assert!(is_dim(&hidden, false));
    }

    #[test]
    fn what_a_file_says_of_itself_is_added_to_its_rows_description() {
        let plain = MediaCells::default();
        let txt = file("C:\\x", "a.txt", 1, 0);
        assert_eq!(describe_row(&txt, "1 B", "", &plain), "TXT file, 1 B");
        let said = MediaCells {
            taken: "Mar 3".into(),
            dimensions: "10 × 20".into(),
            duration: "3:05".into(),
            artist: "Nour".into(),
            ..MediaCells::default()
        };
        let mp3 = file("C:\\x", "a.mp3", 3_000_000, 0);
        assert_eq!(
            describe_row(&mp3, "3 MB", "", &said),
            "MP3 audio, 3 MB, Mar 3, 10 × 20, 3:05, Nour"
        );
    }

    #[test]
    fn the_entries_on_some_lines_are_the_rows_there() {
        use crate::explorer::Rows;
        let rows = Rows::identity(vec![file("C:\\x", "a", 1, 0), file("C:\\x", "b", 1, 0)].into());
        let names = |lines: std::ops::Range<usize>| -> Vec<String> {
            entries_on(&rows, lines).map(|e| e.name.clone()).collect()
        };
        assert_eq!(names(0..2), ["a", "b"]);
        assert_eq!(names(1..9), ["b"], "past the end is left out");
    }

    #[test]
    fn a_row_is_described_by_what_it_has() {
        let none = MediaCells::default();
        assert_eq!(
            describe_row(&file("C:\\x", "a.pdf", 12_000, 0), "12 KB", "Today 9:31 PM", &none),
            "PDF document, 12 KB, Today 9:31 PM"
        );
        assert_eq!(
            describe_row(&folder("C:\\x", "docs"), "", "Today 9:31 PM", &none),
            "File folder, Today 9:31 PM"
        );
        assert_eq!(describe_row(&folder("C:\\x", "docs"), "", "", &none), "File folder");
    }

    #[test]
    fn the_date_titles_are_made_for_the_tooltip_only() {
        assert_eq!(full_date_title(0, false), "");
        let ms = 1_700_000_000_000;
        assert_eq!(full_date_title(ms, false).as_ref(), format_full_date(ms));
        assert!(
            full_date_title(ms, true).starts_with("Deleted "),
            "the Recycle Bin's title says so"
        );
    }
}
