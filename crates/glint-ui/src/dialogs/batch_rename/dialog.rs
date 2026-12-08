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

mod cards;
mod chrome;
mod rows;
mod shared;

#[cfg(test)]
pub(super) use shared::edit_runs;
pub(super) use shared::whole_number;
use shared::{card, edit_text, find_placeholder, replace_placeholder};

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
