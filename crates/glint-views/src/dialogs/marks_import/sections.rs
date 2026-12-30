//! The preview's sections: the labels, the extra columns, where the marks go and how Glint's own are met.

use super::ImportDialog;
use super::words::{becomes_words, count, extra_words};
use crate::components::mark_sign::mark_sign;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, rtl_line};
use crate::{t, theme};
use glint_core::marks::ImportPlan;
use glint_model::marks::{MAX_LABELS, Meet};

/// A label's sign in its own color (never the accent: a label is not a state).
pub(super) fn sign(color: u32, cx: &App) -> Div {
    mark_sign(theme::label_tone(color), rems(0.625), cx)
}

/// The heading of a part of the preview.
pub(super) fn heading(text: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_foreground)
        .child(text)
}

impl ImportDialog {
    /// The labels, each with what it becomes and a list of choices to point it elsewhere.
    pub(super) fn label_rows(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = plan.labels.iter().enumerate().map(|(ix, label)| {
            let open = self.pointing == Some(ix);
            let words = becomes_words(label, false);
            let name = label.name.clone();
            let mut choices: Vec<Button> = Vec::new();
            if open {
                for (at, have) in self.options.have.iter().enumerate() {
                    let chosen = !label.new && label.to == have.name;
                    let (from, to) = (name.clone(), have.name.clone());
                    choices.push(
                        Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + at))
                            .ghost()
                            .small()
                            .role(Role::RadioButton)
                            .toggled(chosen)
                            .accessibility_label(have.name.clone())
                            .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), to.clone(), cx)))
                            .child(
                                row_start()
                                    .items_center()
                                    .gap(space(1.5))
                                    .child(sign(have.color, cx))
                                    .child(isolate(have.name.clone())),
                            ),
                    );
                }
                let (from, as_new) = (name.clone(), label.name.clone());
                choices.push(
                    Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + MAX_LABELS))
                        .ghost()
                        .small()
                        .role(Role::RadioButton)
                        .toggled(label.new && !label.to.is_empty())
                        .accessibility_label(t!("New label"))
                        .label(t!("New label"))
                        .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), as_new.clone(), cx))),
                );
                let from = name;
                choices.push(
                    Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + MAX_LABELS + 1))
                        .ghost()
                        .small()
                        .role(Role::RadioButton)
                        .toggled(label.to.is_empty())
                        .accessibility_label(t!("As a tag"))
                        .label(t!("As a tag"))
                        .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), String::new(), cx))),
                );
            }
            col()
                .gap(space(1.))
                .child(
                    row_start()
                        .items_center()
                        .gap(space(2.))
                        .child(sign(label.color, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(isolate(label.name.clone())),
                        )
                        .child(
                            Button::new(("marks-import-label", ix))
                                .ghost()
                                .small()
                                .label(becomes_words(label, true))
                                .accessibility_label(label_and_value(&label.name, &words))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pointing = if this.pointing == Some(ix) { None } else { Some(ix) };
                                    cx.notify();
                                })),
                        ),
                )
                .when(open, |this| {
                    this.child(row_start().flex_wrap().gap(space(1.)).ps(4.).children(choices))
                })
        });
        col()
            .id("marks-import-labels")
            .role(Role::List)
            .aria_label(t!("Labels"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Labels"), t))
            .children(rows)
    }

    /// The extra columns, each with what it becomes, and the switch that leaves them out.
    pub(super) fn extras_rows(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let label = t!("Bring extra columns in");
        col()
            .id("marks-import-extras")
            .role(Role::List)
            .aria_label(t!("Extra columns"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Extra columns"), t))
            .children(self.extras.iter().enumerate().map(|(ix, extra)| {
                let words = extra_words(extra);
                row_start()
                    .id(("marks-import-extra", ix))
                    .role(Role::ListItem)
                    .aria_label(label_and_value(&extra.caption, &words))
                    .test_support()
                    .gap(space(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(isolate(extra.caption.clone())),
                    )
                    .child(div().text_color(t.muted_foreground).child(words))
            }))
            .child(
                row_start()
                    .items_center()
                    .gap(space(2.))
                    .child(
                        Switch::new("marks-import-extras-on")
                            .checked(self.options.extras)
                            .accessibility_label(label.clone())
                            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_extras(*on, cx))),
                    )
                    .child(label),
            )
    }

    /// Where the items are, by outcome: only the outcomes that have items.
    pub(super) fn where_rows(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let digest = &self.digest;
        let mut lines: Vec<AnyElement> = Vec::new();
        if digest.here > 0 {
            lines.push(Self::where_line(t, "marks-import-here", digest.here, t!("Here"), None));
        }
        if digest.moved > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-moved",
                digest.moved,
                t!("Moved since: found where they are now"),
                None,
            ));
        }
        if digest.away > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-away",
                digest.away,
                t!("On a drive that is not connected: they wait"),
                Some(crate::i18n::list(&digest.drives)),
            ));
        }
        if digest.missing > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-missing",
                digest.missing,
                t!("Not found: they wait"),
                None,
            ));
        }
        if digest.marked > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-marked",
                digest.marked,
                t!("Already marked in Glint"),
                None,
            ));
        }
        if digest.unknown > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-unknown",
                digest.unknown,
                t!("Their folder's marks file can't be read: they're left as they are"),
                None,
            ));
        }
        let choices = (digest.marked > 0).then(|| self.meet_choices(cx));
        let needs_base = plan.needs_base.then(|| Self::needs_base_row(cx));
        col()
            .id("marks-import-where")
            .role(Role::List)
            .aria_label(t!("Where the items are"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Where the items are"), t))
            .children(lines)
            .children(choices)
            .children(needs_base)
    }

    /// One line of "Where the items are": how many, in which words, and what else there is to say.
    fn where_line(
        t: &theme::Tokens,
        id: &'static str,
        n: usize,
        words: SharedString,
        more: Option<String>,
    ) -> AnyElement {
        row_start()
            .id(id)
            .role(Role::ListItem)
            .aria_label(format!("{} {}", count(n), words))
            .test_support()
            .gap(space(2.))
            .child(
                div()
                    .w(rems(4.))
                    .flex_none()
                    .text_end()
                    .font_weight(FontWeight::MEDIUM)
                    .child(count(n)),
            )
            .child(div().flex_1().min_w_0().child(words))
            .when_some(more, |this, more| {
                this.child(div().text_color(t.muted_foreground).child(isolate(more)))
            })
            .into_any_element()
    }

    /// How the marks of the file meet the ones Glint already has.
    pub(super) fn meet_choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let radio = |id: &'static str, how: Meet, words: SharedString, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .small()
                .role(Role::RadioButton)
                .toggled(self.options.meet == how)
                .accessibility_label(words.clone())
                .label(words)
                .on_click(cx.listener(move |this, _, _, cx| this.set_meet(how, cx)))
        };
        row_start()
            .id("marks-import-meet")
            .role(Role::RadioGroup)
            .aria_label(t!("Already marked in Glint"))
            .test_support()
            .flex_wrap()
            .gap(space(1.))
            .ps(4.)
            .child(radio("marks-import-fill", Meet::Fill, t!("Fill what is empty"), cx))
            .child(radio(
                "marks-import-replace",
                Meet::Replace,
                t!("The file's marks replace Glint's"),
                cx,
            ))
    }

    /// The row that asks where XYplorer's folder is, when the paths cannot be placed without it.
    pub(super) fn needs_base_row(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .items_center()
            .gap(space(2.))
            .child(
                div()
                    .id("marks-import-needs-base")
                    .role(Role::Status)
                    .aria_label(t!("Glint couldn't tell where XYplorer is"))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(t!("Glint couldn't tell where XYplorer is")),
            )
            .child(
                Button::new("marks-import-base")
                    .ghost()
                    .small()
                    .label(t!("Choose its folder…"))
                    .on_click(cx.listener(|this, _, window, cx| this.choose_base(window, cx))),
            )
    }

    /// The preview: everything the plan says.
    pub(super) fn preview(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let line = self.source_line().unwrap_or_default();
        let mut preview = col().gap(space(3.)).child(
            col()
                .gap(space(1.))
                .child(
                    div()
                        .id("marks-import-source")
                        .role(Role::Status)
                        .aria_label(line.clone())
                        .test_support()
                        .child(rtl_line(line)),
                )
                .when(plan.version > 5, |this| {
                    this.child(
                        div()
                            .id("marks-import-newer")
                            .role(Role::Status)
                            .aria_label(t!("A newer format than Glint knows: read by the same rules"))
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("A newer format than Glint knows: read by the same rules")),
                    )
                }),
        );
        if !plan.labels.is_empty() {
            preview = preview.child(self.label_rows(plan, t, cx));
        }
        if !self.extras.is_empty() {
            preview = preview.child(self.extras_rows(t, cx));
        }
        preview = preview.child(self.where_rows(plan, t, cx));
        if self.offers_follow() {
            let label = t!("Keep following this file");
            preview = preview.child(
                row_start()
                    .items_center()
                    .gap(space(2.))
                    .child(
                        Switch::new("marks-import-follow")
                            .checked(self.follow)
                            .accessibility_label(label.clone())
                            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_follow(*on, cx))),
                    )
                    .child(label),
            );
        }
        preview
    }
}
