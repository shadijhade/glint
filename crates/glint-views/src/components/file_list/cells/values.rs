//! The cells of the plain columns (name aside): a date, a size, a hit's text, a group's header.

use super::{
    Added, AnyElement, App, FluentBuilder as _, FontWeight, GroupHeader, HighlightStyle, IconName,
    InteractiveElement as _, IntoElement as _, Logical, MediaCells, ParentElement as _, Pixels, ROW_HEIGHT, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, Tokens, Value, div,
    format_date_shared, format_full_date, format_size, i18n, icon, isolate, label_and_value, nearest_f32, plural,
    relative, rems, row_start, space, t, theme, tooltip_under,
};
use crate::i18n::Separator;
use crate::plugins::draw::on_a_line;
use glint_model::num::usize_from_u64;

/// The date's title: the full date and time ("Deleted …" in the Recycle Bin).
pub(super) fn full_date_title(modified: i64, recycled: bool) -> SharedString {
    if recycled {
        t!("Deleted {date}", date = format_full_date(modified))
    } else {
        format_full_date(modified).into()
    }
}

/// A hit line's number or label, its text, and what a screen reader says of it. A "more" line (`more` above zero)
/// has the count of the matching lines that aren't shown instead.
pub(super) fn hit_parts(
    hit: &crate::explorer::Hit,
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
    let place: SharedString = hit
        .label
        .clone()
        .or_else(|| hit.line.map(|n| n.to_string()))
        .unwrap_or_default()
        .into();
    let plain: String = hit.parts.iter().map(|part| part.text.as_str()).collect();
    let said = match (&hit.label, hit.line) {
        (Some(label), _) => label_and_value(label, &plain),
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

/// A line that matched a search, with the matches marked. The matches' places are byte offsets into the text
/// that is drawn; a line that starts right to left is isolated first, which moves them past the mark.
pub(super) fn hit_text(hit: &crate::explorer::Hit, t: &Tokens) -> StyledText {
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
pub(super) fn header_count(count: usize, size: Option<u64>) -> String {
    let mut parts = vec![plural(count, "item")];
    parts.extend(size.map(format_size));
    i18n::join(&parts, Separator::Dot)
}

/// A group's header line: its name, how many items it has and their size.
pub(super) fn group_header(header: &GroupHeader, index: usize, t: &Tokens) -> AnyElement {
    let counted = header_count(header.count, (header.size > 0).then_some(header.size));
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
pub(super) fn text_cell(width: Pixels, text: String, end: bool, t: &Tokens) -> AnyElement {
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
pub(super) fn taken_cell(i: usize, width: Pixels, media: &MediaCells, t: &Tokens) -> AnyElement {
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
    let title: SharedString = text.clone().into();
    cell.child(isolate(text))
        .tooltip(move |window, cx| tooltip_under(title.clone(), window, cx))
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
    let is_end = added.kind.is_number();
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
        Value::Chip(..) | Value::File { .. } => (on_a_line(value, t, cx), Some(value.words().into())),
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
    t: &Tokens,
) -> AnyElement {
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
pub(super) fn size_cell(width: Pixels, text: String, percent: u32, t: &Tokens) -> AnyElement {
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
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .children(bar)
        .child(div().relative().truncate().child(text))
        .into_any_element()
}
