//! The dialog's cards: the find card, the pattern card and the examples card.

use super::BatchRenameDialog;
use super::shared::card;
use crate::dialogs::batch_rename::engine::{CaseMode, Item, PatternError, Rules, TOKENS, token_help};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{t, theme};
use std::collections::HashMap;

impl BatchRenameDialog {
    /// A small switch button in the rules' cards.
    pub(super) fn toggle(id: &'static str, on: bool, label: SharedString, tooltip: SharedString) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .selected(on)
            .toggled(on)
            .label(label)
            .tooltip(tooltip)
    }

    /// Card 1: find and replace.
    pub(super) fn find_card(
        &self,
        rules: &Rules,
        regex_error: Option<&PatternError>,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = t!("1. Find and replace");
        card(t)
            .id("batch-rename-find")
            .role(Role::Group)
            .aria_label(title.clone())
            .test_support()
            .child(
                row_start()
                    .justify_between()
                    .gap(space(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        align_row(1.)
                            .child(
                                Self::toggle(
                                    "batch-rename-regex",
                                    rules.use_regex,
                                    t!("Regex"),
                                    t!("Use regular expressions (supports $1, $2 capture groups)"),
                                )
                                .icon(IconName::Regex)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let on = !this.model.read(cx).rules().use_regex;
                                    this.set_regex(on, window, cx);
                                })),
                            )
                            .child(
                                Self::toggle("batch-rename-case", rules.case_sensitive, "Aa".into(), t!("Match case"))
                                    .accessibility_label(t!("Match case"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.model.update(cx, |model, cx| {
                                            model.update_rules(|r| r.case_sensitive = !r.case_sensitive, cx);
                                        });
                                    })),
                            ),
                    ),
            )
            .child(
                row_start()
                    .gap(space(2.))
                    .font_family(mono.clone())
                    .text_size(theme::size::XS)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.find).small().aria_label(t!("Find text"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.replace).small().aria_label(t!("Replace with"))),
                    ),
            )
            .children(regex_error.map(|error| {
                let message = SharedString::from(error.to_string());
                div()
                    .id("batch-rename-regex-error")
                    .role(Role::Alert)
                    .aria_label(message.clone())
                    .test_support()
                    .text_size(theme::size::XXS)
                    .text_color(t.destructive)
                    .child(message)
            }))
    }

    /// Card 2: the pattern, the numbering, the case.
    pub(super) fn pattern_card(
        &self,
        rules: &Rules,
        reading: bool,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = t!("2. Pattern and case");
        let numbers = |label: SharedString, input: &Entity<InputState>| {
            align_row(1.5)
                .text_size(theme::size::XXS)
                .child(div().text_color(t.muted_foreground).child(label.clone()))
                .child(
                    div()
                        .w(space(18.))
                        .font_family(mono.clone())
                        .child(Input::new(input).small().aria_label(label)),
                )
        };
        card(t)
            .id("batch-rename-pattern")
            .role(Role::Group)
            .aria_label(title.clone())
            .test_support()
            .child(
                row_start()
                    .justify_between()
                    .gap(space(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        align_row(2.)
                            .child(numbers(t!("Start #"), &self.start))
                            .child(numbers(t!("Step"), &self.step)),
                    ),
            )
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(theme::size::XS)
                    .child(Input::new(&self.pattern).small().aria_label(t!("Pattern"))),
            )
            .child(
                row_start()
                    .id("batch-rename-case-mode")
                    .role(Role::RadioGroup)
                    .aria_label(t!("Letter case"))
                    .test_support()
                    .flex_wrap()
                    .gap(space(1.))
                    .children(CaseMode::ALL.into_iter().map(|mode| {
                        Button::new(("batch-rename-case-mode", mode as usize))
                            .ghost()
                            .xsmall()
                            .selected(rules.case_mode == mode)
                            .toggled(rules.case_mode == mode)
                            .label(mode.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model
                                    .update(cx, |model, cx| model.update_rules(|r| r.case_mode = mode, cx));
                            }))
                            .into_any_element()
                    })),
            )
            .child(
                row_start()
                    .flex_wrap()
                    .items_center()
                    .gap(space(1.))
                    .when(reading, |this| {
                        this.child(
                            align_row(1.)
                                .id("batch-rename-reading")
                                .role(Role::Status)
                                .aria_label(t!("Reading the files' details…"))
                                .test_support()
                                .me(1.)
                                .text_size(theme::size::XXS)
                                .text_color(t.muted_foreground)
                                .child(Spinner::new().xsmall())
                                .child(t!("Reading the files' details…")),
                        )
                    })
                    .children(TOKENS.into_iter().enumerate().map(|(i, token)| {
                        Button::new(("batch-rename-token", i))
                            .outline()
                            .xsmall()
                            .label(token)
                            .tooltip(token_help(token))
                            .accessibility_label(label_and_value(token, &token_help(token)))
                            .on_click(cx.listener(move |this, _, window, cx| this.add_token(token, window, cx)))
                    })),
            )
    }

    /// One example line of the card: the old name of a row and the input for the new one.
    fn example_row(
        label: &str,
        from: &str,
        input: &Entity<InputState>,
        input_label: SharedString,
        t: &theme::Tokens,
        mono: &SharedString,
    ) -> impl IntoElement {
        row_start()
            .items_center()
            .gap(space(2.))
            .child(
                div()
                    .w(relative(0.42))
                    .flex_none()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(label_and_value(label, ""))
                    .child(isolate(from.to_string())),
            )
            .child(icon(forward_icon()).size_3p5().flex_none().text_color(t.primary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(mono.clone())
                    .text_size(theme::size::XS)
                    .child(Input::new(input).small().aria_label(input_label)),
            )
    }

    /// Card for "By example" (FlashFill): edit one or two sample filenames and watch the rule infer.
    pub(super) fn examples_card(
        &self,
        items: &[Item],
        examples: &HashMap<usize, String>,
        synthesized: Option<&glint_model::flashfill::SynthesizedRule>,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let first_from = items.first().map_or("", |i| i.name.as_str());
        let second_from = items.get(self.second_row).map_or("", |i| i.name.as_str());
        let has_edit = examples
            .iter()
            .any(|(&idx, to)| items.get(idx).is_some_and(|it| !to.is_empty() && *to != it.name));

        let title = t!("Rename by example (FlashFill)");
        card(t)
            .id("batch-rename-examples")
            .role(Role::Group)
            .aria_label(title.clone())
            .test_support()
            .child(
                row_start()
                    .justify_between()
                    .items_center()
                    .gap(space(2.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .when_some(synthesized, |row, rule| {
                        row.child(
                            align_row(1.)
                                .id("batch-rename-formula")
                                .role(Role::Status)
                                .aria_label(t!("Inferred rule: {rule}", rule = rule.description.clone()))
                                .test_support()
                                .px(space(2.))
                                .py(space(0.5))
                                .rounded(theme::size::RADIUS_SM)
                                .bg(t.primary.opacity(0.12))
                                .font_family(mono.clone())
                                .text_size(theme::size::XXS)
                                .text_color(t.primary)
                                .child(icon(IconName::Sparkles).size_3())
                                .child(SharedString::from(rule.description.clone())),
                        )
                    }),
            )
            .child(Self::example_row(
                &t!("Example 1"),
                first_from,
                &self.example_0,
                t!("Example 1 new name"),
                t,
                mono,
            ))
            .when(items.len() >= 2 && self.show_second_example, |col| {
                col.child(Self::example_row(
                    &t!("Example 2"),
                    second_from,
                    &self.example_1,
                    t!("Example 2 new name"),
                    t,
                    mono,
                ))
            })
            .child(
                row_start()
                    .items_center()
                    .justify_between()
                    .gap(space(2.))
                    .when(items.len() >= 2 && !self.show_second_example, |row| {
                        row.child(
                            Button::new("batch-rename-add-example")
                                .outline()
                                .xsmall()
                                .icon(IconName::Plus)
                                .label(t!("Refine with 2nd example"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_second_example = true;
                                    let second = this.example_1.clone();
                                    window.defer(cx, move |window, cx| {
                                        second.update(cx, |input, cx| input.focus(window, cx));
                                    });
                                    cx.notify();
                                })),
                        )
                    })
                    .when(has_edit && synthesized.is_none(), |row| {
                        row.child(
                            div()
                                .id("batch-rename-example-conflict")
                                .role(Role::Status)
                                .text_size(theme::size::XXS)
                                .text_color(t.warning)
                                .child(t!("No shared pattern yet — adjust or add a 2nd example")),
                        )
                    }),
            )
    }
}
