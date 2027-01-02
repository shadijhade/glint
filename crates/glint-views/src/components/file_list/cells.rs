//! One line of the list: a row of an item, or the header of a group. Built only for the lines on
//! screen.

use super::layout::Dates;
use super::name_line::name_line;
use super::{Added, FileList, Frame, InsideInfo, NameClick, Sizes, Track};
use crate::components::dragged_mark;
use crate::components::file_grid::labeled_folder;
use crate::components::file_grid::thumbnail::{Face, thumbnail_square};
use crate::components::held_files::spring_bar;
use crate::components::menus::kinds::in_shell;
use crate::components::menus::{tooltip_if_cut, tooltip_under};
use crate::components::preview::Found;
use crate::components::row_facts::{Media, MediaCells, media_cells};
use crate::components::shown_name::shown_name;
use crate::dialogs::tags::{label_color, tag_dots};
use crate::explorer::{Explorer, HitLine, Line};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::plugins::draw::{sign, sign_words};
use crate::theme::{self, Region, Tailwind, Tokens, region};
use crate::{i18n, t};
use glint_model::columns::ColumnId;
use glint_model::entries::{CloudState, FileEntry, attr, cloud_state, is_archived, is_hidden, is_link, is_locked};
use glint_model::file_types::{kind_of, push_type_label, type_label};
use glint_model::format::{format_date_shared, format_day_shared, format_full_date, format_size, plural};
use glint_model::groups::GroupHeader;
use glint_model::marks::{Label, Marks, comment_brief, shown};
use glint_model::num::{nearest_f32, nearest_f64, saturating_u32};
use glint_model::paths::{into_text, parent_path};
use glint_model::plugins::value::Value;
use glint_model::style;
use gpui_kit::{HighlightStyle, StyledText};
use std::collections::HashMap;
use std::path::Path;

mod marks;
mod values;

#[cfg(test)]
use marks::describe_row;
use marks::{RowMarks, comment_cell, ghost_name, label_cell, note_mark, tags_cell};
#[cfg(test)]
pub(super) use marks::{chips_fit, first_line};
pub(super) use marks::{describe_marked, row_marks};
pub(crate) use values::header_count;
use values::{
    added_cell, date_cell, found_at, hit_parts, number_cell, place_of, said_cell, size_cell, taken_cell, text_cell,
};

/// The height of a line, 2 rem (32 px at the usual size): a 30 px highlight with a pixel of air above and below, so rows
/// selected together read as rows, not as one slab. A line that is a card is higher, by the gap to the next.
pub const ROW_HEIGHT: theme::size::Row = theme::size::Row::of_file(2.);
/// The air between a line's edge and its highlight, at the sides.
const INSET: Pixels = px(6.);
/// [`INSET`] for the list's tests, which measure the label's wash against it.
#[cfg(test)]
pub(super) const ROW_INSET: Pixels = INSET;
/// The air above a line's highlight, and under it: what sets rows apart that are selected together, or each on a card.
fn air(apart: style::Rows) -> Pixels {
    if apart == style::Rows::Cards { px(2.) } else { px(1.) }
}

/// How far into its line a row's picture starts: past the inset, the highlight's border and its padding.
pub(super) const PICTURE_AT: Pixels = px(12.);
/// An item modified within the last hour gets a dot in its date.
const HOT_FOR_MS: i64 = 3_600_000;
/// A size bar only shows where it says something: 40% of the biggest here or more.
const BAR_FROM: f64 = 40.;
/// How many rows, from the first, the biggest size is looked for in.
pub(super) const BIGGEST_OF: usize = 4000;

/// A folder's size: the index's total for a search result (or the Recycle Bin's, with `located`), else its size
/// measured here (`sizes`: the subfolders of the open folder, by name, from `Explorer::size_run`). A folder nobody has
/// measured has none.
pub(super) fn size_of(entry: &FileEntry, located: bool, sizes: Option<&HashMap<String, u64>>) -> Option<u64> {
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

/// What a file or folder takes up on the disk, where that is known: a file's comes with its folder's listing, a folder's with
/// the `sizes` measured here.
pub(super) fn on_disk_of(entry: &FileEntry, sizes: Option<&Sizes>) -> Option<u64> {
    if entry.dir {
        sizes.and_then(|sizes| sizes.on_disk.as_ref()?.get(&entry.name).copied())
    } else {
        entry.on_disk.bytes()
    }
}

/// What the Size column says: the size, or "…" for a folder whose size is still being measured, else nothing.
pub(super) fn size_words(entry: &FileEntry, size: Option<u64>, measuring: bool) -> String {
    match size {
        Some(size) => format_size(size),
        None if entry.dir && measuring => "…".to_string(),
        None => String::new(),
    }
}

/// A folder that files dragged in can be dropped on: not one Windows keeps closed, nor one in the Recycle Bin or in an
/// archive that takes no files. The drag part uses it to answer a drop over a row.
#[must_use]
pub fn drop_path<'a>(entry: &'a FileEntry, explorer: &Explorer) -> Option<&'a Path> {
    let takes = || in_shell(entry) || (is_archived(entry) && explorer.adds_to_archive(&entry.path));
    (entry.dir && takes()).then_some(entry.path.as_path())
}

/// Why an item in an archive can't be opened, for its lock mark.
pub(super) fn lock_reason(entry: &FileEntry) -> SharedString {
    if entry.attrs & attr::ENCRYPTED != 0 {
        t!("Password-protected")
    } else {
        t!("Compressed in a way Glint can't read")
    }
}

/// What the mark of a symbolic link, a junction or a drive mounted in a folder says.
pub(crate) fn link_words(entry: &FileEntry) -> SharedString {
    if entry.dir {
        t!("A link to another folder or drive")
    } else {
        t!("A link to another file")
    }
}

/// The size bar's share: whole percent of the biggest, or 0 below 40%.
pub(super) fn size_percent(size: Option<u64>, max: u64) -> u32 {
    let Some(size) = size.filter(|&s| s > 0) else { return 0 };
    if max == 0 {
        return 0;
    }
    let share = nearest_f64(size) / nearest_f64(max) * 100.;
    if share >= BAR_FROM {
        // To the nearest whole percent, halves up.
        saturating_u32((share + 0.5).floor())
    } else {
        0
    }
}

/// The biggest size among the first rows, which the bars are shares of.
pub(super) fn biggest(rows: &crate::explorer::Rows, located: bool, sizes: Option<&HashMap<String, u64>>) -> u64 {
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

/// How many lines matched in how many files, for the "Inside files" header: each count in its language's form for
/// that number.
fn lines_in_files(lines: usize, files: usize) -> SharedString {
    t!(
        "{lines} in {files}",
        lines = plural(lines, "line"),
        files = plural(files, "file")
    )
}

/// File Explorer's words and marks for a cloud file's state.
fn cloud_mark(state: CloudState, t: &Tokens) -> (IconName, SharedString, Hsla) {
    match state {
        CloudState::Online => (IconName::Cloud, t!("Available when online"), Tailwind::Sky500.hsla()),
        CloudState::Local => (IconName::CircleCheck, t!("Available on this device"), t.success),
        CloudState::Kept => (IconName::CircleCheck, t!("Always available on this device"), t.success),
        CloudState::Pending => (IconName::RefreshCw, t!("Sync pending"), Tailwind::Sky500.hsla()),
    }
}

impl FileList {
    /// The line `line` of the list: an item's row, or a group's header.
    pub(super) fn line_element(&self, frame: &Frame, t: &Tokens, line: usize, cx: &mut Context<Self>) -> AnyElement {
        match frame.rows.line(line) {
            Line::Row(i) => self.row_element(frame, t, i, cx),
            Line::Header(index, header) => match frame.rows.sections() {
                // A search's two parts: what it found by name, and inside files.
                Some(sections) => Self::section_header(frame, header, index, index == sections.inside, t, cx),
                None => Self::group_title(frame, header, index, t, cx),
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
        // A "more" line is for opening the rest of the lines instead. The search inside files names files by
        // their paths as text, and so do these.
        let (path, is_more) = (into_text(entry.path.clone()), at.more > 0);
        let hits = frame.rows.hits(row).filter(|_| !is_more).cloned();
        // Under the name: past the row's inset, its padding, the icon and the gap after it.
        let indent = INSET + px(6.) + rems(1.).to_pixels(px(frame.box_px)) + px(8.);
        let (place, body, said) = hit_parts(hit, at.more, &mono, t);
        // The place that takes the most room is most often the last one's. With it in each of them, the lines of a file
        // all begin under each other.
        let last = frame.rows.hits(row).and_then(|hits| hits.last());
        let last = last.map(place_of).unwrap_or_default();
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
                col()
                    .id(("file-hit-place", line))
                    .flex_none()
                    .min_w(rems(2.75))
                    .max_w(relative(0.5))
                    .text_end()
                    .when(hit.label.is_none(), |d| d.font_family(mono))
                    .text_color(t.muted_foreground.opacity(0.6))
                    .test_support()
                    .child(div().truncate().child(place))
                    .child(div().h_0().truncate().child(last)),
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
                    let found = hits.as_ref().and_then(|hits| found_at(hits, at.hit as usize));
                    let spot = found.map(|at| Found { path: path.clone(), at });
                    let expands = is_more.then_some(path.as_str());
                    this.hit_down(row, event, spot.as_ref(), expands, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_down(row, event, window, cx)),
            )
            .window_control_area(WindowControlArea::DragOut)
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
        let items: SharedString = header_count(header.count, None).into();
        let in_comments = frame
            .rows
            .sections()
            .is_some_and(|sections| sections.comments == Some(index));
        let (glyph, name, counted): (IconName, SharedString, SharedString) = if in_comments {
            (IconName::MessageSquare, t!("In comments"), items)
        } else if inside {
            (
                IconName::TextSearch,
                t!("Inside files"),
                lines_in_files(info.matches, info.files),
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
            .children((inside && info.limited).then(|| {
                let ink = theme::Tone::Amber.bar_text(t.dark);
                div().text_color(ink).child(t!("stopped at the limit"))
            }))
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

    /// An item's row. One that is marked with a whole color is made in the colors that go with that.
    fn row_element(&self, frame: &Frame, t: &Tokens, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = frame.rows.get(i) else {
            return div().h(ROW_HEIGHT).into_any_element();
        };
        let on_mark = theme::marks_are_solid(cx)
            && !frame.inactive
            && frame.selected.contains(&entry.path)
            && frame.drop_row.as_deref() != Some(entry.path.as_path());
        if on_mark {
            return region::on(Region::Mark, || {
                let t = theme::tokens(cx).clone();
                self.item_row(frame, &t, (i, entry), cx)
            })
            .into_any_element();
        }
        if frame.apart == style::Rows::Cards && theme::on_card(cx) == Region::Card {
            return region::on(Region::Card, || {
                let t = theme::tokens(cx).clone();
                self.item_row(frame, &t, (i, entry), cx)
            })
            .into_any_element();
        }
        self.item_row(frame, t, (i, entry), cx)
    }

    /// An item's row: its icon and name, then a cell for every column the list is wide enough for.
    fn item_row(
        &self,
        frame: &Frame,
        t: &Tokens,
        (i, entry): (usize, &FileEntry),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = frame.selected.contains(&entry.path);
        let focused = frame.focus_path.as_deref() == Some(entry.path.as_path());
        let flashed = frame.flashed.contains(&entry.path);
        let dropping = frame.drop_row.as_deref() == Some(entry.path.as_path());
        // A row selected just now eases its fill in (`calm::Eased`); one that was already selected, or dropped on,
        // doesn't.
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
        let text = RowText::of(frame, entry);
        let mut read = self.read_row(&row, cx);
        let name_cell = self.name_cell(&row, &mut read, cx);
        // The box of a long name lies over columns, which aren't drawn then.
        let under_box = if row.is_renamed() { frame.under_box } else { 0 };
        let across = frame.across.filter(|_| under_box == 0);
        let name_cell = match across {
            None => name_cell,
            Some(across) => across.named(name_cell),
        };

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
            .cut_as(theme::Cornered::Rows, cx)
            .border_1()
            .border_color(hsla(0., 0., 0., 0.))
            .text_size(theme::size::SM)
            .text_color(t.foreground)
            .when(row.fill == Fill::Easing, |fill| {
                fill.child(super::calm::easing_fill(
                    ("file-row-select", (frame.fresh_turn << 24) | i),
                    theme::selected_mark(false, cx).fill,
                    theme::size::RADIUS_ROW.now(),
                ))
            })
            .children(dragged_mark::light(
                ("file-row-mark", i),
                (entry, selected),
                frame.onto.as_ref(),
                theme::size::RADIUS_ROW.now(),
                cx,
            ))
            .child(name_cell);
        let fill = match across {
            None => track_cells(fill, &row, &read, &text, under_box, cx),
            Some(across) => {
                let strip = across.strip(("file-row-columns", i));
                fill.child(across.window(track_cells(strip, &row, &read, &text, 0, cx)))
            }
        };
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

        let line = Self::row_line(&row, &read, &text, fill, cx);
        Self::row_handlers(line, &row, cx).test_support().into_any_element()
    }

    /// The line a row is: named for a screen reader, dimmed when hidden, cut or being dragged, and holding the row's
    /// fill.
    fn row_line(row: &RowCtx, read: &RowRead, text: &RowText, fill: AnyElement, cx: &App) -> Stateful<Div> {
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
        let air = air(frame.apart);
        let mut line = div()
            .id(("file-row", i))
            .role(Role::ListBoxOption)
            .aria_label(shown_name(entry, cx).to_owned())
            .when(frame.a11y_active, |line| {
                line.aria_description(described(row, read, text))
            })
            .aria_selected(selected)
            .aria_position_in_set(i)
            .w_full()
            .h(ROW_HEIGHT)
            .flex_none()
            .px(INSET)
            .py(air)
            // Ruled, as a ledger is: a hairline under each.
            .when(frame.apart == style::Rows::Ruled, |line| {
                line.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(INSET)
                        .right(INSET)
                        .h(px(1.))
                        .bg(theme::ruling(row.t)),
                )
            })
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
                            .top(air)
                            .bottom(air)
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
            .map(|marks| row_marks(marks, &crate::state::settings(cx).labels));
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
        let columns = self.columns.read(cx);
        let value = |added: &Added| {
            let value = columns.value(&frame.facts_key, added.of, &entry.path);
            value.cloned().unwrap_or(Value::Nothing)
        };
        RowRead {
            marked,
            tag_dots,
            media,
            added: frame.added.iter().map(value).collect(),
        }
    }

    /// The name's cell: the item's icon (a picture's or a video's own small image, a program's own icon, once it is in),
    /// then the name and what is said of the item after it, or the box it is renamed in.
    fn name_cell(&self, row: &RowCtx, read: &mut RowRead, cx: &mut Context<Self>) -> Stateful<Div> {
        let RowCtx { frame, entry, i, t, .. } = *row;
        let known = entry
            .dir
            .then(|| self.explorer.read(cx).known_id_of(&entry.path))
            .flatten();
        let across = px(frame.box_px);
        let face = Face::of(entry, across, cx);
        let mark = match (self.look_of(frame, entry, cx), known) {
            (Some(look), _) => thumbnail_square(&look, &face, frame.box_px, frame.box_px, false, cx),
            // A folder has the icon it was given in Windows, before any color of its own.
            (None, _) if !entry.dir || face.is_of_windows() => face.drawn(across, false, cx),
            (None, Some(known)) => crate::art::known_folder(known, across, cx),
            // A folder is in the color of its label.
            (None, None) => {
                let label = read.marked.as_ref().and_then(|marked| marked.label.as_ref());
                labeled_folder(label.map(|label| label.tone), &[], across, cx)
            }
        }
        .into_any_element();
        // The grid has just given way to the list: the picture is on its way from its tile.
        let flying = frame
            .morph
            .as_ref()
            .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
        let mark = match flying {
            Some((from, along)) => crate::stage::flown(mark, from, None, along).into_any_element(),
            None => mark,
        };
        let list = cx.entity();
        let name_cell = row_start().id(("file-list-name", i)).gap(space(2.)).flex_1().min_w_0();
        // The box has all of the cell: what is said of the item after its name is back once that is typed.
        if let Some(rename) = self.rename.as_ref().filter(|_| row.is_renamed()) {
            return name_cell.child(mark).child(Self::rename_input(rename, cx));
        }
        let (name, tip) = name_line(
            entry,
            move |cx, away| list.read(cx).frame.rows.get(i.checked_add_signed(away)?),
            cx,
        );
        let name = name
            .when_some(theme::name_tone(kind_of(entry), cx), Styled::text_color)
            .when(row.alone(), |name| NameClick::on(&self.name_click, &entry.path, name));
        let ghost = frame.rest.as_ref().and_then(|rest| rest.name_of(&entry.path));
        let held = Self::held_by(mark, name, cx);
        // The name Do the rest offers it, after the one it has.
        let mut name_cell = name_cell
            .tooltip(tip)
            .child(held)
            .children(ghost.map(|name| ghost_name(i, name, t)));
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
        let signs = frame.signs.on(&entry.name).into_iter().enumerate();
        name_cell = name_cell.children(signs.map(|(nth, mark)| {
            let id = SharedString::from(format!("file-list-sign-{i}-{nth}"));
            sign(id.into(), mark, rems(0.625), t)
        }));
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
            .and_then(|_| frame.peeks.iter().find(|peek| peek.is_for(&entry.path)))
        {
            name_cell = name_cell.child(div().flex_1().min_w_0()).child(peek_cell(i, peek, t));
        }
        name_cell
    }

    /// The icon and the name, by which an unselected item is dragged. That is the name itself with a few pixels around it,
    /// which take no room of the cell's, and not the rest of its column. The press comes here before the row hears of it.
    fn held_by(mark: AnyElement, name: Div, cx: &mut Context<Self>) -> Div {
        row_start()
            .gap(space(2.))
            .min_w_0()
            .py(space(1.))
            .my(-space(1.))
            .pe(1.)
            .me(-1.)
            .child(mark)
            .child(name)
            .window_control_area(WindowControlArea::DragOut)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.on_name = true))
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
            // One that isn't selected is dragged by its name ([`Self::held_by`]).
            .when(row.selected, |line| {
                line.window_control_area(WindowControlArea::DragOut)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.row_pressed(i, event, window, cx)),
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
            let (picking, picked, item) = (list.clone(), path.clone(), path.clone());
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
            .picks(item, move |window, cx| {
                picking.update(cx, |this, cx| this.pick(&picked, window, cx)).ok();
            })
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

impl RowCtx<'_> {
    /// Whether the name of its item is being typed.
    fn is_renamed(&self) -> bool {
        self.frame.renaming.as_deref() == Some(self.entry.path.as_path())
    }

    /// Whether its item is all that is selected, in the pane the keyboard is in.
    fn alone(&self) -> bool {
        self.selected && self.focused && self.frame.selected.len() == 1 && !self.frame.inactive
    }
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
    /// What each of the frame's columns of plugins has for it.
    added: Vec<Value>,
}

/// The words a row's cells say.
struct RowText {
    /// The date, as the cache words it.
    date_text: SharedString,
    size_text: String,
    /// What it takes up on the disk, where that has a column.
    on_disk_text: String,
    /// The size as a share of the biggest, for the bar.
    percent: u32,
    /// Modified just now.
    hot: bool,
}

impl RowText {
    fn of(frame: &Frame, entry: &FileEntry) -> Self {
        let sizes = frame.sizes.as_ref();
        let size = size_of(entry, frame.source.located(), sizes.map(|sizes| &*sizes.by_name));
        // The date is the cache's own text, shared (the frame read the clock once); its full form, a tooltip's,
        // is made when the tooltip is shown.
        let dated = match frame.dates {
            Dates::Short => format_day_shared,
            Dates::Whole => format_date_shared,
        };
        let has_on_disk = |track: &Track| matches!(track, Track::Column { id, .. } if *id == ColumnId::OnDisk);
        let on_disk = frame.tracks.iter().any(has_on_disk).then(|| {
            let reads = sizes.is_some_and(|sizes| sizes.reads_the_disk);
            size_words(entry, on_disk_of(entry, sizes), reads)
        });
        RowText {
            date_text: dated(entry.modified, frame.now, i18n::language()).into(),
            size_text: size_words(entry, size, sizes.is_some_and(|sizes| sizes.measuring)),
            on_disk_text: on_disk.unwrap_or_default(),
            percent: size_percent(size, frame.max_size),
            hot: !frame.source.recycled()
                && entry.modified > 0
                && (0..HOT_FOR_MS).contains(&(frame.now - entry.modified)),
        }
    }
}

/// What follows an item's name when it says more: a cloud state, why it can't be read, or that it is a link.
fn status_marks(name_cell: Stateful<Div>, row: &RowCtx) -> Stateful<Div> {
    let RowCtx { entry, i, t, .. } = *row;
    let mark = |id: &'static str, (sign, label, color): (IconName, SharedString, Hsla)| {
        div()
            .id((id, i))
            .role(Role::Image)
            .aria_label(label.clone())
            .flex_none()
            .tooltip(move |window, cx| tooltip_under(label.clone(), window, cx))
            .child(icon(sign).size(rems(0.875)).text_color(color))
            .test_support()
    };
    let lock = is_locked(entry).then(|| {
        // A key for a password, a crossed-out file for what Glint can't read.
        let sign = if entry.attrs & attr::ENCRYPTED != 0 {
            IconName::KeyRound
        } else {
            IconName::FileX
        };
        (sign, lock_reason(entry), t.warning)
    });
    let link = is_link(entry).then(|| (IconName::Link, link_words(entry), t.muted_foreground));
    name_cell
        .children(cloud_state(entry).map(|state| mark("file-list-cloud", cloud_mark(state, t))))
        .children(lock.map(|lock| mark("file-list-lock", lock)))
        .children(link.map(|link| mark("file-list-link", link)))
}

/// What a row says besides its name, for a screen reader.
fn described(row: &RowCtx, read: &RowRead, text: &RowText) -> SharedString {
    let RowCtx { frame, entry, .. } = *row;
    let date = format_date_shared(entry.modified, frame.now, i18n::language());
    let on_disk = on_disk_of(entry, frame.sizes.as_ref()).filter(|_| !text.on_disk_text.is_empty());
    let on_disk = on_disk.map(|_| t!("{size} on disk", size = text.on_disk_text));
    let size = match on_disk {
        Some(on_disk) => i18n::join(&[text.size_text.as_str(), &on_disk], i18n::Separator::Comma),
        None => text.size_text.clone(),
    };
    let own = describe_marked(entry, &size, &date, &read.media, read.marked.as_ref());
    let signs = frame.signs.on(&entry.name);
    if frame.added.is_empty() && signs.is_empty() {
        return own;
    }
    let added = frame.added.iter().zip(&read.added);
    let added = added
        .filter(|(_, value)| !value.is_nothing())
        .map(|(added, value)| label_and_value(&added.name, &value.words()));
    let signs = signs.into_iter().map(sign_words);
    let parts: Vec<SharedString> = std::iter::once(own).chain(signs).chain(added).collect();
    i18n::join(&parts, i18n::Separator::Comma).into()
}

/// What stands between numbers and the words after them, in the header and in every row: nothing, with the row's gap on both
/// of its sides.
pub(super) fn apart() -> Div {
    div().flex_none()
}

/// A cell for every column the list is wide enough for, after the name's. The first `under` of them are under the box that
/// the name is typed in, and have none.
fn track_cells(
    mut fill: Stateful<Div>,
    row: &RowCtx,
    read: &RowRead,
    text: &RowText,
    under: usize,
    cx: &App,
) -> Stateful<Div> {
    let RowCtx { frame, entry, i, t, .. } = *row;
    let (media, marked) = (&read.media, read.marked.as_ref());
    let mut added = frame.added.iter().zip(&read.added);
    // The family that was chosen for sizes, dates and counts, where one was.
    let numbers = theme::number_font(cx);
    let numbers = numbers.as_ref();
    let columns = frame.tracks.iter().filter(|track| !matches!(track, Track::Name));
    for (nth, track) in columns.enumerate() {
        if nth < under {
            // The values of plugins' columns come in the order of those.
            if matches!(
                track,
                Track::Column {
                    id: ColumnId::Plugin(_),
                    ..
                }
            ) {
                added.next();
            }
            continue;
        }
        fill = match *track {
            Track::Name => fill,
            Track::Where => {
                // Where an item is, as text to show. Its title is the folder it is in (where it was deleted from, in
                // the Recycle Bin).
                let (place, title) = if frame.source.recycled() {
                    let origin = entry.origin.as_deref().map(into_text).unwrap_or_default();
                    (origin.clone(), origin)
                } else {
                    let path = into_text(entry.path.as_path());
                    let place = frame
                        .where_of
                        .as_ref()
                        .map(|relative| relative.of(&path))
                        .unwrap_or_default();
                    (place, parent_path(&path))
                };
                let title = isolate(title);
                fill.child(
                    where_track(div().id(("file-list-where-cell", i)))
                        .truncate()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(isolate(place))
                        .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx)),
                )
            }
            Track::Column {
                id,
                width,
                apart: is_apart,
            } => fill.children(is_apart.then(apart)).child(match id {
                ColumnId::Modified => date_cell(
                    i,
                    width,
                    text.date_text.clone(),
                    (entry.modified, frame.source.recycled()),
                    text.hot,
                    numbers,
                    t,
                ),
                ColumnId::Type => said_cell(("file-list-type", i), width, type_label(entry), t),
                // What photos, videos and songs say about themselves, empty until read.
                ColumnId::Taken => taken_cell(i, width, media, numbers, t),
                ColumnId::Dimensions => number_cell(width, media.dimensions.clone(), false, numbers, t),
                ColumnId::Width => number_cell(width, media.width.clone(), true, numbers, t),
                ColumnId::Height => number_cell(width, media.height.clone(), true, numbers, t),
                ColumnId::Duration => number_cell(width, media.duration.clone(), true, numbers, t),
                ColumnId::FrameRate => number_cell(width, media.frame_rate.clone(), true, numbers, t),
                ColumnId::Artist => said_cell(("file-list-artist", i), width, media.artist.clone(), t),
                ColumnId::Album => said_cell(("file-list-album", i), width, media.album.clone(), t),
                ColumnId::Size => size_cell(width, text.size_text.clone(), text.percent, numbers, t),
                ColumnId::OnDisk => size_cell(width, text.on_disk_text.clone(), 0, numbers, t),
                // The marks', drawn only for an item whose marks are read and not empty.
                ColumnId::Label => label_cell(i, width, marked, t, cx),
                // `box_px` is 1.25 rem: the text size's rem, for the chips' estimated widths.
                ColumnId::Tags => tags_cell(i, width, marked, frame.box_px / 1.25, t, cx),
                ColumnId::Comment => comment_cell(i, width, marked, t),
                // They come in the order of the tracks.
                ColumnId::Plugin(_) => match added.next() {
                    Some((added, value)) => added_cell(i, width, (added, value), frame.now, t, cx),
                    None => text_cell(width, String::new(), false, t),
                },
            }),
        };
    }
    fill
}

/// The row's state: the folder files will go into is tinted and outlined, a selected row takes the selection's mark
/// (a quiet gray in the pane the keyboard isn't in), and the keyboard's place is ringed when the selection doesn't
/// say it. A row that is a card has the card's ground under all that.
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
        fill.bg(t.primary.opacity(0.20))
            .border_color(t.primary)
            .when(frame.opening.is_some(), |fill| {
                fill.child(spring_bar("file-row-spring", t.primary))
            })
    } else if selected {
        let mark = theme::selected_mark(frame.inactive, cx);
        // What marks a card lies on the card.
        let card = (frame.apart == style::Rows::Cards).then_some(t.card);
        let on_card = |ground: theme::Ground| card.map_or(ground, |card| ground.map(|color| card.blend(color)));
        let (marked, over) = (on_card(mark.fill), on_card(mark.over));
        // Just selected: its fill (drawn first, under the text) fades in rather than switching on.
        let eases = row.fill == Fill::Easing;
        fill.border_color(mark.edge)
            .when(!eases, |fill| fill.bg(marked))
            .when_some(card.filter(|_| eases), Styled::bg)
            .hover(move |style| style.bg(over))
            .children(mark.line.map(|line| edge_line(line, LineAt::Start)))
            .children(mark.trim(theme::size::RADIUS_ROW.now(), cx))
    } else {
        let over = t.accent;
        let ground = match frame.apart {
            style::Rows::Cards => Some(t.card),
            style::Rows::Plain | style::Rows::Ruled => frame.stripe.filter(|_| row.i % 2 == 1),
        };
        fill.when_some(ground, Styled::bg)
            .when(frame.apart == style::Rows::Cards, |fill| fill.border_color(t.stroke))
            .hover(move |style| style.bg(over))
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
    (focused && !frame.inactive) || frame.hovered_folder.as_deref() == Some(entry.path.as_path())
}

/// What a folder holds, said in its row ([`super::Peek`]): its words, then its make-up as a small band. Built only
/// for a row that shows it ([`shows_peek`]); it gives way before the name does when the column is narrow, the band first.
fn peek_cell(i: usize, peek: &super::Peek, t: &Tokens) -> impl IntoElement {
    let band = row_start()
        .id(("file-list-peek-band", i))
        .min_w_0()
        .flex_shrink(1000.)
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
        }))
        .test_support();
    row_start()
        .id(("file-list-peek", i))
        .role(Role::Note)
        .aria_label(peek.facts.words.clone())
        .min_w_0()
        .flex_shrink(1000.)
        .overflow_hidden()
        .gap(space(2.))
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(div().min_w_0().truncate().child(peek.facts.line()))
        .child(band)
        .test_support()
}

/// How long a flash lasts.
pub(crate) const FLASH: std::time::Duration = std::time::Duration::from_millis(1150);

/// How strong the flash's ring is `delta` (0 to 1) of the way through [`FLASH`]: full until a fifth of the way,
/// then easing out to nothing (the keyframes' `cubic-bezier(0.22, 1, 0.36, 1)` between them, close enough as a quint).
pub(crate) fn flash_strength(delta: f32) -> f32 {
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

/// How much of the free width goes to where an item is, for each part that goes to its name.
pub(super) const WHERE_SHARE: f32 = 0.9;

/// Where an item is takes a little less of the free width than the name does (`minmax(0, 0.9fr)` against
/// `minmax(0, 1fr)`).
pub(super) fn where_track<E: Styled>(cell: E) -> E {
    let mut cell = cell.flex_1().min_w_0();
    cell.style().flex_grow = Some(WHERE_SHARE);
    cell
}

#[cfg(test)]
mod tests;
