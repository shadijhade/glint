//! The dialog view and the functions that open it.

use super::engine::{CaseMode, Conflict, Item, Row, Rules, Simulation, TOKENS, token_help};
use super::model::{
    Applied, BatchRename, DiffCache, LastBatch, RenameMode, Source, core_source, gather, renamed, undo_batch,
};
use crate::explorer::{UndoId, try_explorer};
use crate::kit::prelude::*;
use crate::{core_bridge, t, theme};
use glint_model::chardiff::{self, CharDiff, Edit};
use glint_model::format::{format_count, plural};
use glint_model::text::trim;
use gpui_kit::UniformListScrollHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// What a text box sets in the rules, once the person has typed in it.
type SetRule = fn(&mut Rules, String);

/// A preview row's height in rems; the list is uniform so it scrolls cheaply.
const ROW_REMS: f32 = 8. * 0.25;
const ROW: Rems = gpui_kit::rems(ROW_REMS);
/// The share of the window's height the dialog may take, and what the rest of it needs (title, header, the
/// two cards, the list's heading, the footer and the gaps), in rems.
const LIST_OF_WINDOW: f32 = 0.88;
const OTHER_REMS: f32 = 30.;

/// The dialog: the rules at the top, the preview of every new name under them, and the buttons.
pub struct BatchRenameDialog {
    pub(super) model: Entity<BatchRename>,
    pub(super) find: Entity<InputState>,
    pub(super) replace: Entity<InputState>,
    pub(super) pattern: Entity<InputState>,
    pub(super) start: Entity<InputState>,
    step: Entity<InputState>,
    pub(super) example_0: Entity<InputState>,
    pub(super) example_1: Entity<InputState>,
    show_second_example: bool,
    /// The row the second example box is for (the second one, until a row that is left open is chosen).
    pub(super) second_row: usize,
    /// The diffs of the rows By example shows.
    diffs: Rc<RefCell<DiffCache>>,
    scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl BatchRenameDialog {
    /// A dialog over `model`, its Find box focused.
    pub fn new(model: Entity<BatchRename>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (rules, first_name, second_name) = {
            let m = model.read(cx);
            (
                m.rules().clone(),
                m.items().first().map(|i| i.name.clone()).unwrap_or_default(),
                m.items().get(1).map(|i| i.name.clone()).unwrap_or_default(),
            )
        };
        let regex = rules.use_regex;
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(find_placeholder(regex)));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder(replace_placeholder(regex)));
        // Not `t!`: it would read {name} and {nn} as blanks to fill.
        let pattern = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("{name}_{nn}")
                .default_value(rules.pattern.clone())
        });
        let start = cx.new(|cx| InputState::new(window, cx).default_value(rules.start.to_string()));
        let step = cx.new(|cx| InputState::new(window, cx).default_value(rules.step.to_string()));
        let example_0 = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(first_name.clone())
                .default_value(first_name)
        });
        let example_1 = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(second_name.clone())
                .default_value(second_name)
        });

        let mut subscriptions = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        // Each box feeds its rule; Enter in any of them renames.
        let fields: [(&_, SetRule); 5] = [
            (&find, |rules, text| rules.find = text),
            (&replace, |rules, text| rules.replace = text),
            (&pattern, |rules, text| rules.pattern = text),
            (&start, |rules, text| rules.start = whole_number(&text, 0)),
            (&step, |rules, text| {
                rules.step = match whole_number(&text, 1) {
                    0 => 1,
                    other => other,
                }
            }),
        ];
        for (input, apply) in fields {
            subscriptions.push(
                cx.subscribe_in(
                    input,
                    window,
                    move |this, input, event: &InputEvent, window, cx| match event {
                        InputEvent::Change => {
                            let text = input.read(cx).value().to_string();
                            this.model
                                .update(cx, |model, cx| model.update_rules(|r| apply(r, text), cx));
                        }
                        InputEvent::PressEnter { .. } => this.apply(window, cx),
                        _ => {}
                    },
                ),
            );
        }

        for (slot, input) in [(0usize, &example_0), (1usize, &example_1)] {
            subscriptions.push(
                cx.subscribe_in(
                    input,
                    window,
                    move |this, input, event: &InputEvent, window, cx| match event {
                        InputEvent::Change => {
                            let text = input.read(cx).value().to_string();
                            let row = if slot == 0 { 0 } else { this.second_row };
                            this.model.update(cx, |model, cx| model.set_example(row, text, cx));
                        }
                        InputEvent::PressEnter { .. } => this.apply(window, cx),
                        _ => {}
                    },
                ),
            );
        }

        let first = find.clone();
        window.defer(cx, move |window, cx| {
            first.update(cx, |input, cx| input.focus(window, cx));
        });
        Self {
            model,
            find,
            replace,
            pattern,
            start,
            step,
            example_0,
            example_1,
            show_second_example: false,
            second_row: 1,
            diffs: Rc::default(),
            scroll: UniformListScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Whether the caret is in one of the input boxes.
    fn typing_in_a_box(&self, window: &Window, cx: &App) -> bool {
        [
            &self.find,
            &self.replace,
            &self.pattern,
            &self.start,
            &self.step,
            &self.example_0,
            &self.example_1,
        ]
        .into_iter()
        .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Turns the regex switch, and words the boxes for it.
    fn set_regex(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.model
            .update(cx, |model, cx| model.update_rules(|r| r.use_regex = on, cx));
        self.find
            .update(cx, |input, cx| input.set_placeholder(find_placeholder(on), window, cx));
        self.replace.update(cx, |input, cx| {
            input.set_placeholder(replace_placeholder(on), window, cx);
        });
    }

    /// A row the examples leave open is to be edited: the first row's box takes it as it is, and any other row
    /// becomes the second example (the box for it shows its name, and what was typed for the row before is
    /// let go of).
    fn edit_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.model.read(cx).items().get(ix).map(|item| item.name.clone()) else {
            return;
        };
        let focus = if ix == 0 {
            self.example_0.clone()
        } else {
            let before = std::mem::replace(&mut self.second_row, ix);
            if before != ix {
                self.model
                    .update(cx, |model, cx| model.set_example(before, String::new(), cx));
            }
            self.show_second_example = true;
            self.example_1.update(cx, |input, cx| input.set_value(name, window, cx));
            self.example_1.clone()
        };
        window.defer(cx, move |window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx));
        });
        cx.notify();
    }

    /// Switches between Pattern mode and By Example (FlashFill) mode, focusing the relevant box.
    fn switch_mode(&mut self, mode: RenameMode, window: &mut Window, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.set_mode(mode, cx));
        let focus = match mode {
            RenameMode::Rules => self.find.clone(),
            RenameMode::ByExample => self.example_0.clone(),
        };
        window.defer(cx, move |window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx));
        });
    }

    /// A token added to the end of the pattern.
    fn add_token(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        let next = format!("{}{token}", self.model.read(cx).rules().pattern);
        self.pattern
            .update(cx, |input, cx| input.set_value(next.clone(), window, cx));
        self.model
            .update(cx, |model, cx| model.update_rules(|r| r.pattern = next, cx));
    }

    /// "Reset": every rule (or typed examples) and box back to its start.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).mode() == RenameMode::ByExample {
            self.model.update(cx, BatchRename::reset_examples);
            let (first_name, second_name) = {
                let m = self.model.read(cx);
                (
                    m.items().first().map(|i| i.name.clone()).unwrap_or_default(),
                    m.items().get(1).map(|i| i.name.clone()).unwrap_or_default(),
                )
            };
            self.second_row = 1;
            self.example_0
                .update(cx, |input, cx| input.set_value(first_name, window, cx));
            self.example_1
                .update(cx, |input, cx| input.set_value(second_name, window, cx));
            return;
        }
        self.model.update(cx, BatchRename::reset_rules);
        let rules = self.model.read(cx).rules().clone();
        for (input, text) in [
            (&self.find, rules.find),
            (&self.replace, rules.replace),
            (&self.pattern, rules.pattern),
            (&self.start, rules.start.to_string()),
            (&self.step, rules.step.to_string()),
        ] {
            input.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// Renames the items (Enter, or the button): all of them or none. On success the dialog closes, the
    /// folders are read again and a notification offers Undo; a failure says why and keeps the dialog.
    ///
    /// The work is spawned on the window, not on this view, so closing the dialog meanwhile (Escape) still
    /// reads the folders and offers Undo.
    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.model.update(cx, BatchRename::begin) else {
            return;
        };
        let source = self.model.read(cx).source.clone();
        let model = self.model.clone();
        let view = cx.weak_entity();
        let renaming = (source.rename)(asked.clone());
        window
            .spawn(cx, async move |cx| {
                let result = core_bridge::run(renaming).await.and_then(|inner| inner);
                let _ = cx.update(|window, cx| {
                    model.update(cx, BatchRename::end);
                    match result {
                        Ok(done) => {
                            // Only close what is still this dialog.
                            if view.upgrade().is_some() {
                                window.close_dialog(cx);
                            }
                            renamed(Applied::of(done, &asked), window, cx);
                        }
                        Err(message) => window
                            .push_notification(Notification::error(message).title(t!("Couldn't rename the items")), cx),
                    }
                });
            })
            .detach();
    }

    /// A small switch button in the rules' cards.
    fn toggle(id: &'static str, on: bool, label: SharedString, tooltip: SharedString) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .selected(on)
            .toggled(on)
            .label(label)
            .tooltip(tooltip)
    }

    /// Card 1: find and replace.
    fn find_card(
        &self,
        rules: &Rules,
        regex_error: Option<&String>,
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
            .children(regex_error.map(|message| {
                div()
                    .id("batch-rename-regex-error")
                    .role(Role::Alert)
                    .aria_label(SharedString::from(message.clone()))
                    .test_support()
                    .text_size(theme::size::XXS)
                    .text_color(t.destructive)
                    .child(SharedString::from(message.clone()))
            }))
    }

    /// Card 2: the pattern, the numbering, the case.
    fn pattern_card(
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
                            .accessibility_label(format!("{token}: {}", token_help(token)))
                            .on_click(cx.listener(move |this, _, window, cx| this.add_token(token, window, cx)))
                    })),
            )
    }

    /// The preview's header.
    fn list_header(t: &theme::Tokens) -> impl IntoElement {
        row_start()
            .h(ROW)
            .flex_none()
            .bg(t.muted.opacity(0.9))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .w(space(10.))
                    .flex_none()
                    .px(space(3.))
                    .text_end()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(t.muted_foreground)
                    .child("#"),
            )
            .child(
                div()
                    .w(gpui_kit::relative(0.44))
                    .flex_none()
                    .px(space(3.))
                    .child(t!("Current name")),
            )
            .child(div().w(space(6.)).flex_none())
            .child(div().flex_1().min_w_0().px(space(3.)).child(t!("New name")))
    }

    /// One line of the preview. `diff` (By example) is what the rename deletes and inserts: deleted characters are
    /// struck through in the danger color in the old name and inserted ones are in the success color in the new one.
    /// `open` is a row the examples leave open: its badge asks for an edit.
    fn preview_row(
        ix: usize,
        row: &Row,
        diff: Option<&CharDiff>,
        open: bool,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let fill = if row.conflict.is_some() {
            t.destructive.opacity(0.1)
        } else if row.changed {
            t.success.opacity(0.05)
        } else {
            t.background.opacity(0.)
        };
        // With the diff, only what is new is in the success color: the rest of the name stays plain.
        let new_color = if row.conflict.is_some() {
            t.destructive
        } else if diff.is_some() {
            t.foreground
        } else if row.changed {
            t.success
        } else {
            t.muted_foreground
        };
        let mut label = format!("{} → {}", row.name, row.new_name);
        if let Some(conflict) = row.conflict {
            label = format!("{label}: {}", conflict.message());
        }
        let old_text = Self::old_name_text(row, diff, t);
        let new_text = Self::new_name_text(row, diff, t);
        row_start()
            .id(("batch-rename-row", ix))
            .role(Role::ListItem)
            .aria_label(SharedString::from(label))
            .test_support()
            .h(ROW)
            .w_full()
            .bg(fill)
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(
                div()
                    .w(space(10.))
                    .flex_none()
                    .px(space(3.))
                    .text_end()
                    .font_family(mono.clone())
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(format_count(ix + 1)),
            )
            .child(
                div()
                    .w(gpui_kit::relative(0.44))
                    .flex_none()
                    .px(space(3.))
                    .truncate()
                    .font_family(mono.clone())
                    .text_color(t.muted_foreground)
                    .child(old_text),
            )
            .child(
                div()
                    .w(space(6.))
                    .flex_none()
                    .child(icon(forward_icon()).size_3p5().text_color(if row.changed {
                        t.primary
                    } else {
                        t.muted_foreground.opacity(0.3)
                    })),
            )
            .child(
                row_start()
                    .flex_1()
                    .min_w_0()
                    .gap(space(2.))
                    .px(space(3.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .when(row.changed || row.conflict.is_some(), |this| {
                                this.font_weight(FontWeight::SEMIBOLD)
                            })
                            .text_color(new_color)
                            .child(new_text),
                    )
                    .children(row.conflict.map(|conflict| Self::conflict_badge(conflict, t)))
                    .children(open.then(|| Self::doubt_badge(ix, t, cx))),
            )
    }

    /// The old name of a preview row, with the characters the rename deletes struck through when `diff` is given.
    fn old_name_text(row: &Row, diff: Option<&CharDiff>, t: &theme::Tokens) -> AnyElement {
        match diff {
            Some(diff) => edit_text(&diff.old, |edit| match edit {
                Edit::Deleted => Some(HighlightStyle {
                    color: Some(t.destructive),
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.),
                        color: Some(t.destructive),
                    }),
                    ..Default::default()
                }),
                _ => None,
            })
            .into_any_element(),
            None => isolate(row.name.clone()).into_any_element(),
        }
    }

    /// The new name of a preview row, with the characters the rename inserts in the success color when `diff` is
    /// given and the row has no conflict.
    fn new_name_text(row: &Row, diff: Option<&CharDiff>, t: &theme::Tokens) -> AnyElement {
        match diff {
            Some(diff) if row.conflict.is_none() => edit_text(&diff.new, |edit| match edit {
                Edit::Inserted => Some(HighlightStyle {
                    color: Some(t.success),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                }),
                _ => None,
            })
            .into_any_element(),
            _ => isolate(row.new_name.clone()).into_any_element(),
        }
    }

    /// The badge that names why a row cannot be renamed.
    fn conflict_badge(conflict: Conflict, t: &theme::Tokens) -> impl IntoElement {
        align_row(1.)
            .flex_none()
            .ms(2.)
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.destructive.opacity(0.15))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.destructive)
            .child(icon(IconName::TriangleAlert).size_3())
            .child(conflict.message())
    }

    /// The badge on a row the examples leave open: clicking it edits that row.
    fn doubt_badge(ix: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let label = t!("Edit this row to disambiguate");
        align_row(1.)
            .id(("batch-rename-doubt", ix))
            .role(Role::Button)
            .aria_label(label.clone())
            .test_support()
            .flex_none()
            .ms(2.)
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.warning.opacity(0.15))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.warning)
            .cursor_pointer()
            .child(icon(IconName::TriangleAlert).size_3())
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| this.edit_row(ix, window, cx)))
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
                    .w(gpui_kit::relative(0.42))
                    .flex_none()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(format!("{label}: "))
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
    fn examples_card(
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

    /// The mode switch.
    fn mode_switch(mode: RenameMode, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .id("batch-rename-mode")
            .role(Role::RadioGroup)
            .aria_label(t!("Rename mode"))
            .test_support()
            .gap(space(1.))
            .p(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.muted.opacity(0.5))
            .child(
                Button::new("batch-rename-mode-rules")
                    .ghost()
                    .xsmall()
                    .selected(mode == RenameMode::Rules)
                    .toggled(mode == RenameMode::Rules)
                    .label(t!("Rules"))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(RenameMode::Rules, window, cx))),
            )
            .child(
                Button::new("batch-rename-mode-example")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Sparkles)
                    .selected(mode == RenameMode::ByExample)
                    .toggled(mode == RenameMode::ByExample)
                    .label(t!("By example"))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(RenameMode::ByExample, window, cx))),
            )
    }

    /// The mode switch, the last batch's Undo and Reset.
    fn header(
        mode: RenameMode,
        last: Option<(Applied, UndoId)>,
        running: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mode_switch = Self::mode_switch(mode, t, cx);
        row_start()
            .gap(space(3.))
            .items_center()
            .child(mode_switch)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("Every item is renamed, or none is, and Undo puts the names back")),
            )
            .children(last.map(|(applied, step)| {
                let what = applied.what();
                Button::new("batch-rename-undo-last")
                    .outline()
                    .small()
                    .icon(IconName::RotateCcw)
                    .label(t!("Undo last batch"))
                    .tooltip(t!("Undo the {label}", label = applied.label()))
                    .accessibility_label(t!("Undo last batch: {what}", what = what))
                    .disabled(running)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        undo_batch(step, cx);
                    })
            }))
            .child(
                Button::new("batch-rename-reset")
                    .ghost()
                    .small()
                    .label(t!("Reset"))
                    .disabled(running)
                    .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
            )
    }

    /// The list of previewed rows.
    fn preview_list(
        &self,
        sim: &Simulation,
        by_example: bool,
        doubt: &Arc<[bool]>,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let sim = sim.clone();
        let mono = mono.clone();
        let colors = t.clone();
        let doubt = doubt.clone();
        let diffs = self.diffs.clone();
        uniform_list(
            "batch-rename-list",
            sim.rows.len(),
            cx.processor(move |_, range: Range<usize>, _, cx| {
                range
                    .filter_map(|ix| {
                        let row = sim.rows.get(ix)?;
                        // By example: what the rename deletes and inserts, and whether the examples leave
                        // the row open.
                        let diff = (by_example && row.changed && row.name != row.new_name)
                            .then(|| diffs.borrow_mut().get(&row.name, &row.new_name));
                        let open = by_example && doubt.get(ix).copied().unwrap_or(false);
                        Some(Self::preview_row(ix, row, diff.as_deref(), open, &colors, &mono, cx).into_any_element())
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
    }

    /// The status line, Cancel and the Rename button.
    fn footer(
        mode: RenameMode,
        sim: &Simulation,
        count: usize,
        running: bool,
        can_apply: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .gap(space(3.))
            .items_center()
            .justify_between()
            .pt(space(2.5))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(div().flex_1().min_w_0().child(Self::status_line(mode, sim, count, t)))
            .child(
                align_row(2.)
                    .child(
                        Button::new("batch-rename-cancel")
                            .outline()
                            .small()
                            .label(t!("Cancel"))
                            .disabled(running)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("batch-rename-apply")
                            .primary()
                            .small()
                            .icon(IconName::Sparkles)
                            .label(t!("Rename {what}", what = plural(sim.changed_count, "item")))
                            .loading(running)
                            .disabled(!can_apply)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }

    /// The line at the bottom left: what is wrong, or what will happen.
    fn status_line(mode: RenameMode, sim: &Simulation, total: usize, t: &theme::Tokens) -> impl IntoElement {
        let line = align_row(1.5)
            .id("batch-rename-status")
            .role(Role::Status)
            .test_support();
        if sim.conflict_count > 0 {
            let text = t!(
                "{what} detected — resolve before renaming",
                what = plural(sim.conflict_count, "conflict")
            );
            line.aria_label(text.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.destructive)
                .child(icon(IconName::TriangleAlert).size_3p5().flex_none())
                .child(div().min_w_0().child(text))
        } else if sim.changed_count > 0 {
            let text = t!(
                "Ready to rename {changed} of {total} items: all of them, or none if one can't be",
                changed = format_count(sim.changed_count),
                total = format_count(total)
            );
            line.aria_label(text.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.success)
                .child(icon(IconName::CircleCheck).size_3p5().flex_none())
                .child(div().min_w_0().child(text))
        } else {
            let text = match mode {
                RenameMode::Rules => t!("Modify Find/Replace, Pattern, or Case above to preview changes"),
                RenameMode::ByExample => t!("Edit an example name above to infer the rename pattern automatically"),
            };
            line.aria_label(text.clone())
                .text_color(t.muted_foreground)
                .child(div().min_w_0().child(text))
        }
    }
}

/// A rules card: bordered, on the card color.
fn card(t: &theme::Tokens) -> Div {
    col()
        .flex_1()
        .min_w_0()
        .gap(space(2.))
        .p(space(3.))
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(t.border)
        .bg(t.card)
}

/// A name's pieces as the text that is drawn and the runs `style` lays over the pieces it gives one for (byte ranges
/// into that text). A name that starts right to left is isolated first, which moves the runs past the mark.
pub(super) fn edit_runs(
    pieces: &[chardiff::Piece],
    style: impl Fn(Edit) -> Option<HighlightStyle>,
) -> (SharedString, Vec<(Range<usize>, HighlightStyle)>) {
    let mut text = String::new();
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for piece in pieces {
        let start = text.len();
        text.push_str(&piece.text);
        if let Some(style) = style(piece.edit) {
            runs.push((start..text.len(), style));
        }
    }
    let shown = isolate(text.clone());
    let shift = if shown.len() == text.len() {
        0
    } else {
        '\u{2067}'.len_utf8()
    };
    let runs = runs
        .into_iter()
        .map(|(range, style)| (range.start + shift..range.end + shift, style))
        .collect();
    (shown, runs)
}

/// The name as text with `style` laid over its pieces through text runs: the text system places each run, so
/// right-to-left names (Arabic, Hebrew) read as they should and no x position is ever worked out here.
fn edit_text(pieces: &[chardiff::Piece], style: impl Fn(Edit) -> Option<HighlightStyle>) -> StyledText {
    let (shown, runs) = edit_runs(pieces, style);
    StyledText::new(shown).with_highlights(runs)
}

fn find_placeholder(regex: bool) -> SharedString {
    if regex {
        t!("Regex (e.g. ^IMG_(\\d+))")
    } else {
        t!("Find text…")
    }
}

fn replace_placeholder(regex: bool) -> SharedString {
    if regex {
        t!("Replace (e.g. Photo_$1)")
    } else {
        t!("Replace with…")
    }
}

/// A whole number as typed (`Number(text) || fallback`): nothing, or nothing readable, is `fallback`; a
/// fraction loses its fraction.
pub(super) fn whole_number(text: &str, fallback: i64) -> i64 {
    let text = trim(text);
    if let Ok(n) = text.parse::<i64>() {
        return n;
    }
    match text.parse::<f64>() {
        Ok(f) if f.is_finite() && f.abs() < 9.0e15 => glint_model::num::saturating_i64(f.trunc()),
        _ => fallback,
    }
}

impl Render for BatchRenameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        // The list is as tall as 88% of the window allows after the rest of the dialog, between 4 and 18 rows.
        let rem = window.rem_size();
        let list_height = (window.viewport_size().height * LIST_OF_WINDOW - rem * OTHER_REMS)
            .clamp(ROW_REMS * 4. * rem, ROW_REMS * 18. * rem);
        let (mode, rules, examples, synthesized, sim, reading, running, count, doubt) = {
            let model = self.model.read(cx);
            (
                model.mode(),
                model.rules().clone(),
                model.examples.clone(),
                model.synthesized().cloned(),
                model.simulation().clone(),
                model.reading(),
                model.running(),
                model.items().len(),
                model.doubt().clone(),
            )
        };
        let can_apply = self.model.read(cx).can_apply();
        // The last batch, if the explorer still has the step that takes it back.
        let last = cx
            .try_global::<LastBatch>()
            .and_then(|last| last.0.clone())
            .and_then(|applied| {
                let step = applied.step?;
                try_explorer(cx)
                    .is_some_and(|explorer| explorer.read(cx).has_undo(step))
                    .then_some((applied, step))
            });

        let header = Self::header(mode, last, running, &t, cx);

        let rules_row = match mode {
            RenameMode::Rules => row_start()
                .items_start()
                .gap(space(3.))
                .p(space(4.))
                .rounded(theme::size::RADIUS)
                .bg(t.muted.opacity(0.2))
                .text_size(theme::size::XS)
                .child(self.find_card(&rules, sim.regex_error.as_ref(), &t, &mono, cx))
                .child(self.pattern_card(&rules, reading, &t, &mono, cx)),
            RenameMode::ByExample => {
                let items = self.model.read(cx).items().to_vec();
                row_start()
                    .items_start()
                    .gap(space(3.))
                    .p(space(4.))
                    .rounded(theme::size::RADIUS)
                    .bg(t.muted.opacity(0.2))
                    .text_size(theme::size::XS)
                    .child(self.examples_card(&items, &examples, synthesized.as_ref(), &t, &mono, cx))
            }
        };

        let preview = self.preview_list(&sim, mode == RenameMode::ByExample, &doubt, &t, &mono, cx);

        let footer = Self::footer(mode, &sim, count, running, can_apply, &t, cx);

        col()
            .id("batch-rename")
            .role(Role::Group)
            .aria_label(t!("Rename items"))
            .test_support()
            // Enter asks the dialog to confirm, which would close it with nothing renamed (a conflict, a
            // broken pattern): here it renames if it can, and the dialog stays otherwise, as the form did.
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.typing_in_a_box(window, cx) {
                    this.apply(window, cx);
                } else {
                    // On a button, Enter is the button's own.
                    cx.propagate();
                }
            }))
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .child(header)
            .child(rules_row)
            .child(
                col()
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .child(Self::list_header(&t))
                    .child(
                        div()
                            .relative()
                            .h(list_height)
                            .child(keeps_wheel(&self.scroll))
                            .child(
                                div()
                                    .id("batch-rename-preview")
                                    .role(Role::List)
                                    .aria_label(t!("New names"))
                                    .test_support()
                                    .size_full()
                                    .child(preview),
                            )
                            .vertical_scrollbar(&self.scroll),
                    ),
            )
            .child(footer)
    }
}

/// Opens the dialog for `paths`, the items to rename (the selection: the `BatchRename` action and
/// `ExplorerEvent::BatchRename`). Nothing opens for none. The items' dates and the folder's other names come
/// from the folder on screen.
pub fn open(window: &mut Window, cx: &mut App, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let (items, existing) = gather(paths, cx);
    open_with(window, cx, items, existing, core_source());
}

/// [`open`] for given items and a given [`Source`] (tests pass fakes). Returns the dialog's view.
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    items: Vec<Item>,
    existing: HashSet<String>,
    source: Source,
) -> Option<Entity<BatchRenameDialog>> {
    if items.is_empty() {
        return None;
    }
    let model = cx.new(|_| BatchRename::new(items, existing, source));
    Some(show_model(window, cx, model))
}

/// [`open_with`] with `pattern` in the Pattern box and `{now}` standing for `now` (Unix milliseconds): where a quick
/// rename goes on when a name needs the person's eye (one that's taken, or that two items would share).
pub fn open_with_pattern(
    window: &mut Window,
    cx: &mut App,
    items: Vec<Item>,
    existing: HashSet<String>,
    source: Source,
    pattern: String,
    now: i64,
) -> Option<Entity<BatchRenameDialog>> {
    if items.is_empty() {
        return None;
    }
    let model = cx.new(|cx| {
        let mut model = BatchRename::new(items, existing, source).at(now);
        model.update_rules(|rules| rules.pattern = pattern, cx);
        model
    });
    Some(show_model(window, cx, model))
}

/// Shows the dialog over `model`, titled by how many items it renames.
fn show_model(window: &mut Window, cx: &mut App, model: Entity<BatchRename>) -> Entity<BatchRenameDialog> {
    let title = t!("Rename {what}", what = plural(model.read(cx).items().len(), "item"));
    let view = cx.new(|cx| BatchRenameDialog::new(model, window, cx));
    crate::dialogs::show(window, cx, title, px(896.), view.clone());
    view
}
