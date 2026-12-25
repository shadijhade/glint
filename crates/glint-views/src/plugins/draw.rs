//! What the pages of plugins, the dialogs and questions about them, and the lists draw alike.

use crate::kit::prelude::*;
use crate::kit::{as_code, one_line, spoken};
use crate::{i18n, theme};
use glint_model::file_types::{folder_kind, kind_of_name};
use glint_model::plugins::Mark;
use glint_model::plugins::value::{Kind, Tone, Value};

/// What a person should mind: a sign and `words`.
pub(crate) fn warning(id: &'static str, words: SharedString, t: &theme::Tokens) -> impl IntoElement + use<> {
    align_row(2.)
        .id(id)
        .role(Role::Alert)
        .aria_label(spoken(words.clone()))
        .test_support()
        .items_start()
        .child(
            icon(IconName::TriangleAlert)
                .size_4()
                .flex_none()
                .mt(space(0.5))
                .text_color(t.warning),
        )
        .child(div().flex_1().min_w_0().child(words))
}

/// The color of a `tone`.
pub(crate) fn color_of(tone: Tone, t: &theme::Tokens) -> Hsla {
    match tone {
        Tone::Info => t.muted_foreground,
        Tone::Good => t.success,
        Tone::Warn => t.warning,
        Tone::Bad => t.destructive,
    }
}

/// Whether the values of a column of `kind` stand at its end: numbers, whose digits are under one another there, and in an
/// interface that reads from the right also code, which begins at the left in all languages.
pub(crate) fn is_at_its_end(kind: Kind) -> bool {
    kind.is_number() || (kind == Kind::Code && i18n::is_rtl())
}

/// `value` on a line of its own: what stands out as a pill, a file with the sign of its kind, a line of code from the left
/// in all languages, and anything else in words.
pub(crate) fn on_a_line(value: &Value, t: &theme::Tokens, cx: &App) -> AnyElement {
    let words = isolate(value.words());
    match value {
        Value::Chip(_, tone) => {
            let color = tone.map(|tone| color_of(tone, t));
            let dot = |color| div().flex_none().size(rems(0.375)).rounded_full().bg(color);
            row_start()
                .min_w_0()
                .max_w_full()
                .gap(space(1.5))
                .px(space(2.))
                .h(rems(1.25))
                .rounded_full()
                .bg(color.map_or(t.muted, |color| color.opacity(0.18)))
                .text_color(t.foreground)
                .children(color.map(dot))
                .child(div().min_w_0().child(one_line("chip", words)))
                .into_any_element()
        }
        Value::File { name, is_folder, .. } => {
            let kind = if *is_folder { folder_kind() } else { kind_of_name(name) };
            let tone = theme::kind_tone(kind, cx);
            align_row(1.5)
                .min_w_0()
                .max_w_full()
                .child(icon(kind_icon(kind.icon)).size_3p5().flex_none().text_color(tone.color))
                .child(div().min_w_0().child(one_line("file", words)))
                .into_any_element()
        }
        Value::Code(code) => div()
            .w_full()
            .min_w_0()
            .text_left()
            .font_family(theme::mono_font(cx))
            .child(one_line("code", as_code(code)))
            .into_any_element(),
        _ => div()
            .min_w_0()
            .max_w_full()
            .child(one_line("text", words))
            .into_any_element(),
    }
}

/// The `mark` of a plugin on an item or on a folder, in letters of this `size`.
pub(crate) fn sign(id: ElementId, mark: &Mark, size: Rems, t: &theme::Tokens) -> impl IntoElement + Styled + use<> {
    let tone = mark.tone.map(|tone| match tone {
        Tone::Info => theme::Tone::Sky,
        Tone::Good => theme::Tone::Emerald,
        Tone::Warn => theme::Tone::Amber,
        Tone::Bad => theme::Tone::Red,
    });
    let (ground, color) = tone.map_or((t.muted, t.muted_foreground), |tone| {
        (tone.tint(0.15), tone.badge_text(t.dark))
    });
    let tip = mark.tip.clone().map(SharedString::from);
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(spoken(mark.text.clone()))
        .test_support()
        .flex_none()
        .px(space(1.5))
        .py(px(1.))
        .rounded(theme::size::RADIUS_SM)
        .bg(ground)
        .text_color(color)
        .text_size(size)
        .line_height(relative(1.25))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when_some(tip, |pill, tip| {
            pill.aria_description(spoken(tip.clone()))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        })
        .child(isolate(mark.text.clone()))
}

/// What a screen reader says of the `mark` along with the item that it is on.
pub(crate) fn sign_words(mark: &Mark) -> SharedString {
    let lines: Vec<&str> = mark.tip.as_deref().unwrap_or(&mark.text).lines().collect();
    spoken(i18n::join(&lines, i18n::Separator::Comma))
}

/// The `path` of a folder on a line. Its end tells folders apart, so where it doesn't fit its start is cut.
pub(crate) fn path_line(id: &'static str, path: String, t: &theme::Tokens) -> impl IntoElement + use<> {
    let path = SharedString::from(path);
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(path.clone())
        .test_support()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_start()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(isolate(path))
}
