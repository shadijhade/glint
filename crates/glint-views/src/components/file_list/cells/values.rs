//! The cells of the plain columns (name aside): a date, a size, a hit's text, a header's count.

use super::{
    Added, AnyElement, App, FluentBuilder as _, FontWeight, HighlightStyle, IconName, InteractiveElement as _,
    IntoElement as _, Logical, MediaCells, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, Tokens, Value, div,
    format_date_shared, format_full_date, format_size, i18n, icon, isolate, label_and_value, nearest_f32, plural,
    relative, rems, row_start, space, t, theme, tooltip_if_cut, tooltip_under,
};
use crate::components::preview::{FoundAt, Passage, Quoted, SheetRow};
use crate::explorer::Hit;
use crate::i18n::Separator;
use crate::plugins::draw::{is_at_its_end, on_a_line};
use crate::theme::Numbers as _;
use glint_core::doctext::Place;
use glint_model::num::usize_from_u64;
use glint_model::quote::Quote;

/// The date's title: the full date and time ("Deleted …" in the Recycle Bin).
pub(super) fn full_date_title(modified: i64, recycled: bool) -> SharedString {
    if recycled {
        t!("Deleted {date}", date = format_full_date(modified))
    } else {
        format_full_date(modified).into()
    }
}

/// Where in its file `hit` is: its line's number, or its place in a document in the interface's language.
pub(super) fn place_of(hit: &Hit) -> SharedString {
    let Some(label) = &hit.label else {
        return hit.line.map(|line| line.to_string()).unwrap_or_default().into();
    };
    match Place::of(label) {
        Some(Place::Page(number)) => t!("Page {n}", n = number),
        Some(Place::Slide(number)) => t!("Slide {number}", number = number),
        Some(Place::Chapter(number)) => t!("Chapter {n}", n = number),
        Some(Place::Line(number)) => t!("Line {n}", n = number),
        // For translators: A row of a workbook, by the name of its sheet and its number there: "Sales, row 40".
        Some(Place::Row { sheet, row }) => t!("{sheet}, row {n}", sheet = sheet, n = row),
        // "¶ 12" in every language.
        Some(Place::Paragraph(_)) | None => label.clone().into(),
    }
}

/// A hit line's place, its text, and what a screen reader says of it. A "more" line (`more` above zero) has the count of
/// the matching lines that aren't shown instead.
pub(super) fn hit_parts(
    hit: &Hit,
    more: u32,
    mono: &SharedString,
    t: &Tokens,
) -> (SharedString, AnyElement, SharedString) {
    if more > 0 {
        let words = more_lines(more);
        return (
            SharedString::default(),
            div()
                .text_color(t.muted_foreground.opacity(0.8))
                .child(words.clone())
                .into_any_element(),
            words,
        );
    }
    let place = place_of(hit);
    let plain: String = hit.parts.iter().map(|part| part.text.as_str()).collect();
    let said = match (&hit.label, hit.line) {
        (Some(_), _) => label_and_value(&place, &plain),
        (None, Some(n)) => t!("Line {n}: {text}", n = n, text = plain),
        (None, None) => plain.into(),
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
        said,
    )
}

/// Where the line at `index` of a file's `hits` is, for a preview to go there: a line of a text, one on a page of a PDF,
/// a row of a workbook, or one that the text of a document has as it is here. None in what has no preview to go to a
/// line of: a book, and the text in a picture.
pub(super) fn found_at(hits: &[Hit], index: usize) -> Option<FoundAt> {
    let hit = hits.get(index)?;
    let (line, first) = (hit.line?, hit.first.clone());
    let Some(label) = &hit.label else {
        return Some(FoundAt::Line { line, first });
    };
    let words = hit.parts.iter().find(|part| part.hit)?.text.clone();
    Some(match Place::of(label)? {
        Place::Page(page) => FoundAt::Page(Passage {
            page,
            line,
            first: first?,
            words,
        }),
        Place::Row { sheet, row } => FoundAt::Row(SheetRow {
            sheet: sheet.to_owned(),
            row,
            // A very long row has several lines, and only the first of them begins where the row does.
            first: first.filter(|_| line == 1),
            words,
        }),
        Place::Paragraph(_) => FoundAt::Quote(Quoted {
            slide: None,
            line: Quote::new(&hit.parts, same_before(hits, index, |_| true))?,
        }),
        Place::Slide(slide) => FoundAt::Quote(Quoted {
            slide: Some(slide),
            line: Quote::new(&hit.parts, same_before(hits, index, |other| other.label == hit.label))?,
        }),
        Place::Chapter(_) | Place::Line(_) => return None,
    })
}

/// How many of the `hits` before the one at `index` are the same line, of those that `counts`.
fn same_before(hits: &[Hit], index: usize, counts: impl Fn(&Hit) -> bool) -> usize {
    let (before, rest) = hits.split_at(index);
    let is_same = |other: &&Hit| rest.first().is_some_and(|hit| hit.parts == other.parts) && counts(other);
    before.iter().filter(is_same).count()
}

/// A line that matched a search, with the matches marked. The matches' places are byte offsets into the text
/// that is drawn; a line that starts right to left is isolated first, which moves them past the mark.
pub(super) fn hit_text(hit: &Hit, t: &Tokens) -> StyledText {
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

/// "1 more matching line", "3 more matching lines": what a file's last line says of the lines not listed.
pub(super) fn more_lines(more: u32) -> SharedString {
    plural(usize_from_u64(u64::from(more)), "more matching line").into()
}

/// How many items a header counts, and their size when it has one: "3 items · 2.0 KB", "1 item".
pub(in crate::components::file_list) fn header_count(count: usize, size: Option<u64>) -> String {
    let mut parts = vec![plural(count, "item")];
    parts.extend(size.map(format_size));
    i18n::join(&parts, Separator::Dot)
}

/// A plain column cell: a clipped line of small muted text; numbers that compare by their ends sit at the end.
pub(super) fn text_cell(width: Pixels, text: String, end: bool, t: &Tokens) -> AnyElement {
    number_cell(width, text, end, None, t)
}

/// [`text_cell`] for what says a number, in the family that was chosen for `numbers`.
pub(super) fn number_cell(
    width: Pixels,
    text: String,
    end: bool,
    numbers: Option<&SharedString>,
    t: &Tokens,
) -> AnyElement {
    let cell = div()
        .w(width)
        .flex_none()
        .truncate()
        .in_numbers(numbers)
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground);
    let cell = if end { cell.text_end() } else { cell.text_start() };
    cell.child(isolate(text)).into_any_element()
}

/// When it was taken: the date the file says in text close to the foreground's, else (for a picture or video that
/// doesn't say) its modified date, dimmer. The tooltip says which.
pub(super) fn taken_cell(
    i: usize,
    width: Pixels,
    media: &MediaCells,
    numbers: Option<&SharedString>,
    t: &Tokens,
) -> AnyElement {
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
        .in_numbers(numbers)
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

/// A plain text (a file's type, its artist, its album), with the text itself as its tooltip where it is cut.
pub(super) fn said_cell(id: (&'static str, usize), width: Pixels, text: String, t: &Tokens) -> AnyElement {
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
    let text = isolate(text);
    let line = StyledText::new(text.clone());
    cell.tooltip(tooltip_if_cut(text, &line))
        .child(line)
        .test_support()
        .into_any_element()
}

/// What a plugin's column has for an item, as a table on a plugin's page draws it: a sign for yes and for no, a pill for
/// what stands out, and numbers at the end. A date is written as the list writes its own, and the tooltip has it in full.
pub(super) fn added_cell(
    i: usize,
    width: Pixels,
    (added, value): (&Added, &Value),
    now: i64,
    t: &Tokens,
    cx: &App,
) -> AnyElement {
    let is_end = is_at_its_end(added.kind);
    let cell = row_start()
        .id((added.of.text(), i))
        .w(width)
        .flex_none()
        .overflow_hidden()
        .when(is_end, Logical::pack_end)
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground);
    let line = |words: SharedString| {
        let line = div().id(("file-list-added", i)).min_w_0().truncate();
        line.child(isolate(words)).test_support().into_any_element()
    };
    let (shown, tip) = match value {
        Value::Nothing => return cell.into_any_element(),
        Value::YesNo(true) => {
            let sign = icon(IconName::Check).size_3p5().text_color(t.foreground);
            (sign.into_any_element(), None)
        }
        Value::YesNo(false) => (icon(IconName::Minus).size_3p5().into_any_element(), None),
        Value::Date(ms) => {
            let date = format_date_shared(*ms, now, i18n::language());
            (line(date.into()), Some(format_full_date(*ms).into()))
        }
        Value::Chip(..) | Value::File { .. } | Value::Code(_) => (on_a_line(value, t, cx), Some(value.words().into())),
        _ => {
            let words = SharedString::from(value.words());
            (line(words.clone()), Some(words))
        }
    };
    cell.child(shown)
        .when_some(tip, |cell, tip: SharedString| {
            cell.tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
        })
        .test_support()
        .into_any_element()
}

/// The date: small and muted, with a green dot when it changed in the last hour. Its tooltip is the full date.
/// The tooltip is made when it is shown, from `title` (modified, recycled).
pub(super) fn date_cell(
    i: usize,
    width: Pixels,
    text: SharedString,
    title: (i64, bool),
    hot: bool,
    numbers: Option<&SharedString>,
    t: &Tokens,
) -> AnyElement {
    row_start()
        .id(("file-list-date", i))
        .w(width)
        .flex_none()
        .gap(space(1.5))
        .overflow_hidden()
        .in_numbers(numbers)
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
        // An archive that keeps no dates has none to say, nor has a server for what it shares.
        .when(title.0 != 0, |cell| {
            cell.tooltip(move |window, cx| tooltip_under(full_date_title(title.0, title.1), window, cx))
        })
        .test_support()
        .into_any_element()
}

/// The size: at the end of its cell, over a bar showing its share of the biggest here.
pub(super) fn size_cell(
    width: Pixels,
    text: String,
    percent: u32,
    numbers: Option<&SharedString>,
    t: &Tokens,
) -> AnyElement {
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
        .pack_end()
        .overflow_hidden()
        .rounded(theme::size::RADIUS_SM)
        .px(space(1.))
        .in_numbers(numbers)
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .children(bar)
        .child(div().relative().truncate().child(text))
        .into_any_element()
}
