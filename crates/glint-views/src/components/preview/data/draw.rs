//! Drawing the data tree: the filter bar, the rows, the footer and the card that offers to install jaq.

use super::rows::{Body, KeyText, LeafKind, Row, row_label};
use super::{Answer, Copied, DataTree, ROW};
use crate::components::preview::trouble::{Told, cant_show};
use crate::components::settings::tools::needed;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::{t, theme};
use glint_model::format::{format_count, format_decimal, plural};
use glint_model::json_tree::PAGE;
use std::ops::Range;

impl Render for DataTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        let root = col().id("data-tree").size_full().min_h_0().text_start();
        let bar = self.filter_bar(&t, cx);
        let trouble = match &self.answer {
            Answer::Failed(error) => error.trouble(),
            _ => None,
        };
        let error = match &self.answer {
            _ if trouble.is_some() => None,
            Answer::Values {
                error: Some(error),
                values,
                ..
            } => Some((error.clone(), !values.is_empty())),
            Answer::Failed(error) if error.stopped() => Some((t!("Stopped.").to_string(), false)),
            Answer::Failed(error) => Some((error.to_string(), false)),
            _ => None,
        };
        let error = error.map(|(text, with_values)| {
            div()
                .id("json-error")
                .role(Role::Alert)
                .aria_label(SharedString::from(text.clone()))
                .test_support()
                .max_h(space(40.))
                .flex_none()
                .overflow_hidden()
                .px(space(3.))
                .py(space(2.))
                .border_b_1()
                .border_color(t.border)
                .when(with_values, |this| this.bg(t.destructive.opacity(0.05)))
                .font_family(mono.clone())
                .text_size(theme::size::XS)
                .text_color(t.destructive)
                .child(SharedString::from(text))
        });
        let body = if let Answer::Waiting(waiting) = &self.answer {
            waiting.clone().into_any_element()
        } else if let Some(trouble) = trouble {
            let told = Told::new(&trouble).or_again(cx.listener(|this, _, window, cx| this.query(window, cx)));
            div()
                .flex_1()
                .min_h_0()
                .child(cant_show(&self.entry, told, cx))
                .into_any_element()
        } else if let Some(text) = self.text() {
            div().flex_1().min_h_0().child(text.clone()).into_any_element()
        } else {
            let many = self.values().len() > 1;
            let rows = self.rows.clone();
            let count = rows.len();
            let tokens = t.clone();
            let height = self.height.clone();
            let measure = canvas(move |bounds, _, _| height.set(bounds.size.height), |_, (), _, _| {})
                .absolute()
                .size_full();
            let list = uniform_list(
                "json-rows",
                count,
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|i| Some(this.tree_row(i, rows.get(i)?, many, &tokens, &mono, cx)))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full();
            div()
                .id("json-values")
                .role(Role::Tree)
                .aria_label(t!("Values"))
                .test_support()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(Self::on_key_down))
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .py(space(1.))
                .child(keeps_wheel(&self.scroll))
                .child(measure)
                .child(list)
                .children(focus_ring(&self.focus, window, cx))
                .vertical_scrollbar(&self.scroll)
                .into_any_element()
        };
        let card = self.jaq_card(cx);
        // The text has a line of its own under it, and there are no values to count.
        let footer = self.text().is_none().then(|| self.footer(&t, cx));
        root.child(bar)
            .children(error)
            .children(card)
            .child(body)
            .children(footer)
    }
}

impl DataTree {
    /// The card that offers to install jaq: while a filter is in force and jaq isn't there.
    fn jaq_card(&self, cx: &App) -> Option<AnyElement> {
        let tools = self.tools.as_ref().filter(|_| self.filter != ".")?;
        needed(
            tools,
            "jaq",
            t!(
                "Filters run in jaq, jq rewritten in Rust: a 5 MB program from its GitHub release, checked before it's used."
            ),
            IconName::Braces,
            cx,
        )
    }

    /// The filter bar: `jq`, the box, and Run or Stop.
    fn filter_bar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let action = if self.running {
            Button::new("json-stop")
                .ghost()
                .small()
                .icon(IconName::Square)
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, _, _| this.stop()))
        } else {
            Button::new("json-run")
                .ghost()
                .small()
                .label(t!("Run"))
                .tooltip(t!("Run the filter (Enter); Esc clears it"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let text = this.typed.read(cx).value().to_string();
                    this.run(&text, window, cx);
                }))
        };
        row_start()
            .flex_none()
            .items_center()
            .gap(space(1.5))
            .px(space(2.))
            .py(space(1.5))
            .border_b_1()
            .border_color(t.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let typed = this.typed.read(cx).value().to_string();
                if event.keystroke.key == "escape" && (!typed.is_empty() || this.filter != ".") {
                    this.run("", window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("json-jq")
                    .ps(1.)
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted_foreground)
                    .tooltip(|window, cx| tooltip(t!("A jq filter, run by jaq"), window, cx))
                    .child("jq"),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.typed)
                        .small()
                        .aria_label(t!("jq filter"))
                        .font_family(theme::mono_font(cx)),
                ),
            )
            .child(action)
    }

    /// The footer: the selected value's path and its buttons, or how the query went.
    fn footer(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let many = self.values().len() > 1;
        let bar = row_start()
            .h(space(8.))
            .flex_none()
            .items_center()
            .gap(space(1.))
            .px(space(2.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground);
        match self.selected_value() {
            Some(row) => Self::selection_footer(bar, row, many, t, cx),
            None => self.status_footer(bar),
        }
    }

    /// The footer of a selected value: its path and the buttons that copy it or filter to it.
    fn selection_footer(bar: Div, row: &Row, many: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let path_text = format!(
            "{}{}",
            if many {
                format!("#{} ", row.root + 1)
            } else {
                String::new()
            },
            row.path
        );
        let path = row.path.clone();
        let filterable = !many && row.path != ".";
        bar.child(
            div()
                .id("json-path")
                .role(Role::Status)
                .aria_label(path_text.clone())
                .test_support()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(theme::mono_font(cx))
                .text_color(t.foreground)
                .child(path_text),
        )
        .child({
            let path = path.clone();
            Button::new("json-copy-path")
                .ghost()
                .compact()
                .icon(IconName::ClipboardCopy)
                .label(t!("Path"))
                .tooltip(t!("Copy its jq path"))
                .on_click(move |_, window, cx| Self::copy(path.clone(), Copied::Path, window, cx))
        })
        .child(
            Button::new("json-copy-value")
                .ghost()
                .compact()
                .icon(IconName::ClipboardCopy)
                .label(t!("Value"))
                .tooltip(t!("Copy it as JSON (Ctrl+C)"))
                .on_click(cx.listener(|this, _, window, cx| this.copy_selected(window, cx))),
        )
        .when(filterable, |this| {
            this.child(
                Button::new("json-filter-to")
                    .ghost()
                    .compact()
                    .icon(IconName::Funnel)
                    .label(t!("Filter"))
                    .tooltip(t!("Filter to it"))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(&path, window, cx))),
            )
        })
        .into_any_element()
    }

    /// The footer with nothing selected: how the query went.
    fn status_footer(&self, bar: Div) -> AnyElement {
        let text: SharedString = match &self.answer {
            Answer::Values {
                values,
                truncated,
                elapsed,
                ..
            } => {
                let how = if self.filter == "." { t!("read") } else { t!("jaq") };
                values_said(values.len(), *truncated, &how, &elapsed_text(*elapsed)).into()
            }
            _ if self.running => t!("Running…"),
            _ => SharedString::default(),
        };
        bar.child(
            div()
                .id("json-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .truncate()
                .child(rtl_line(text)),
        )
        .into_any_element()
    }

    /// One row of the list.
    fn tree_row(
        &self,
        index: usize,
        row: &Row,
        many: bool,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_index() == Some(index);
        let indent = 1.5 + glint_model::num::nearest_f32(row.depth) * 4.;
        let id = row.id.clone();
        let base = row_start()
            .id(("json-row", index))
            .role(Role::TreeItem)
            .aria_label(row_label(row, many))
            .aria_selected(selected)
            .test_support()
            .h(ROW)
            .w_full()
            .ps(indent)
            .pe(4.)
            .gap(space(1.))
            .items_center()
            .whitespace_nowrap()
            .overflow_hidden()
            .font_family(mono.clone())
            .text_size(rems(0.8125))
            .when(selected, |this| this.bg(t.accent))
            .when(!selected, |this| this.hover(|this| this.bg(t.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.click_row(index, &id, event.modifiers.alt, cx);
                }),
            );
        if let Body::More { count } = row.body {
            let text = t!(
                "{count} more… (show {next})",
                count = format_count(count),
                next = format_count(count.min(PAGE))
            );
            return base
                .aria_label(text.clone())
                .text_color(t.primary)
                .child(div().w(space(3.5)).flex_none())
                .child(text)
                .into_any_element();
        }
        let muted = t.muted_foreground;
        let chevron = match &row.body {
            Body::Container { open, .. } => icon(if *open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size_3p5()
            .flex_none()
            .text_color(muted)
            .into_any_element(),
            _ => div().w(space(3.5)).flex_none().into_any_element(),
        };
        let key = row_key(row, many, t);
        let value = row_value(row, t);
        let base = if let Body::Container { open, .. } = row.body {
            base.aria_expanded(open)
        } else {
            base
        };
        base.child(chevron).children(key).child(value).into_any_element()
    }
}

/// The key a row starts with: its index or name, or its place among several roots.
fn row_key(row: &Row, many: bool, t: &theme::Tokens) -> Option<AnyElement> {
    let muted = t.muted_foreground;
    match &row.key {
        Some(KeyText::Index(i)) => Some(
            div()
                .flex_none()
                .text_color(muted)
                .child(format!("{i}: "))
                .into_any_element(),
        ),
        Some(KeyText::Name(name)) => Some(
            row_start()
                .flex_none()
                .child(div().text_color(t.tk_function).child(name.clone()))
                .child(div().text_color(muted).child(": "))
                .into_any_element(),
        ),
        None if many => Some(
            div()
                .flex_none()
                .text_color(muted)
                .child(format!("#{} ", row.root + 1))
                .into_any_element(),
        ),
        None => None,
    }
}

/// The value a row shows: a container's size or preview, or a leaf's text.
fn row_value(row: &Row, t: &theme::Tokens) -> AnyElement {
    let muted = t.muted_foreground;
    match &row.body {
        Body::Container {
            array,
            size,
            open,
            preview,
        } => {
            let text = if *open {
                let (a, b) = if *array { ('[', ']') } else { ('{', '}') };
                format!("{a}{}{b}", format_count(*size))
            } else {
                preview.clone()
            };
            div().text_color(muted).child(text).into_any_element()
        }
        Body::Leaf { text, kind } => match kind {
            LeafKind::Null => div().italic().text_color(muted).child("null").into_any_element(),
            LeafKind::Str => div().text_color(t.tk_string).child(text.clone()).into_any_element(),
            LeafKind::Bool => div().text_color(t.tk_keyword).child(text.clone()).into_any_element(),
            LeafKind::Num => div().text_color(t.tk_number).child(text.clone()).into_any_element(),
        },
        Body::More { .. } => div().into_any_element(),
    }
}

/// What the footer says of an answer: how many values, whether there were more than it shows, and how it was made
/// and how fast ("12 values · jaq in 3.4 ms"), set apart as the language sets apart facts on one line.
pub(super) fn values_said(values: usize, truncated: bool, how: &str, ms: &str) -> String {
    let values = plural(values, "value");
    let counted = if truncated {
        t!("{values} (stopped there: there were more)", values = values).to_string()
    } else {
        values
    };
    let took = t!("{how} in {ms} ms", how = how, ms = ms).to_string();
    i18n::join(&[counted, took], Separator::Dot)
}

/// "1.2" or "34": a duration in ms as the status line says it.
fn elapsed_text(ms: f64) -> String {
    if ms < 10. {
        format_decimal(ms, 1)
    } else {
        format!("{}", ms.round())
    }
}
