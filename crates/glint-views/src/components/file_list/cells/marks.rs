//! The cells that say what an item's marks are: its label, tags and comment, and what a screen reader hears of them.

use super::{
    AnyElement, App, FileEntry, Hsla, IconName, InteractiveElement as _, IntoElement, Label, Logical as _, Marks,
    MediaCells, ParentElement as _, Pixels, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Tokens, comment_brief, div, icon, isolate, nearest_f32, push_type_label, rems, row_start,
    shown, space, t, tag_color, text_cell, theme, tooltip_under,
};

/// "Document, 12 KB, Today 9:31 PM": what a row says besides its name, for a screen reader: its kind, size and date,
/// then what its file says of itself, in the columns of that (a screen reader hears them as the cells are drawn).
/// Written into one string, as it is made for every visible row on every frame.
#[cfg(test)]
pub(super) fn describe_row(entry: &FileEntry, size: &str, date: &str, media: &MediaCells) -> SharedString {
    describe_marked(entry, size, date, media, None)
}

/// `describe_row` and then the item's label, tags and comment (its first line), when it has them.
pub(in crate::components::file_list) fn describe_marked(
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
            say(t!("tags {list}", list = crate::i18n::list(&marked.tags)));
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

/// The most chips the Tags column draws, whatever the width.
pub(super) const MOST_CHIPS: usize = 16;

/// What a row draws of its item's marks, made only for an item whose marks are read and not empty: a row
/// without marks makes none of this.
pub(in crate::components::file_list) struct RowMarks {
    pub label: Option<LabelLook>,
    /// The tags to draw: the item's, less the one drawn as its label (a 0.16 color tag).
    pub tags: Vec<String>,
    /// The comment, lines kept (`comment_brief`: a long one's start).
    pub comment: Option<SharedString>,
}

/// A label as a row draws it: its name, its own color, and the wash that color makes.
pub(in crate::components::file_list) struct LabelLook {
    pub name: String,
    pub tone: Hsla,
    pub wash: Hsla,
}

/// What `marks` are drawn as, with the labels this PC has. A label this PC lacks is drawn in `tag_color` of its
/// name, as strongly washed as any label is (`theme::label_wash`).
pub(in crate::components::file_list) fn row_marks(marks: &Marks, labels: &[Label], cx: &App) -> RowMarks {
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
pub(in crate::components::file_list) fn first_line(comment: &str) -> &str {
    comment.lines().find(|line| !line.trim().is_empty()).unwrap_or("")
}

/// How many of `tags` the Tags column draws as chips in `width` pixels, a rem being `rem` pixels: all of them when
/// they fit, else as many as fit with room for "+N" after them (never fewer than one, never more than
/// `MOST_CHIPS`). The width of a chip is estimated from its characters: text is not measured on the UI thread
/// for every row.
pub(in crate::components::file_list) fn chips_fit(tags: &[String], width: f32, rem: f32) -> usize {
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
pub(super) fn note_mark(i: usize, comment: SharedString, t: &Tokens) -> impl IntoElement {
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
pub(super) fn label_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, t: &Tokens) -> AnyElement {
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
pub(super) fn tags_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, rem: f32, t: &Tokens) -> AnyElement {
    let Some(marked) = marked.filter(|marked| !marked.tags.is_empty()) else {
        return text_cell(width, String::new(), false, t);
    };
    let tags = &marked.tags;
    let fit = chips_fit(tags, f32::from(width), rem);
    let all = SharedString::from(crate::i18n::list(tags));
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
pub(super) fn comment_cell(i: usize, width: Pixels, marked: Option<&RowMarks>, t: &Tokens) -> AnyElement {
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
