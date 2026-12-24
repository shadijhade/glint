//! The dialog view and the functions that open it.

use super::engine::{Item, Lines, Row, Rules, Simulation, names_as_text};
use super::model::{Applied, BatchRename, DiffCache, LastBatch, RenameMode, Source, core_source, gather, renamed, run};
use crate::explorer::{UndoId, try_explorer};
use crate::kit::prelude::*;
use crate::kit::{Enter, TextareaState};
use crate::{t, theme};
use glint_model::format::plural;
use glint_model::num::saturating_usize;
use gpui_kit::{ScrollStrategy, UniformListScrollHandle};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// What a text box sets in the rules, once the person has typed in it.
type SetRule = fn(&mut Rules, String);

/// A preview row's height in rems; the list is uniform so it scrolls cheaply.
const ROW_REMS: f32 = 8. * 0.25;
const ROW: Rems = rems(ROW_REMS);
/// The share of the window's height the dialog may take, and what the rest of it needs (title, header, the
/// two cards, the list's heading, the footer and the gaps), in rems.
const LIST_OF_WINDOW: f32 = 0.88;
const OTHER_REMS: f32 = 25.;
/// What the dialog needs beside the box of As text and the list, which share the rest evenly.
const OTHER_THAN_NAMES_REMS: f32 = 21.;

mod cards;
mod chrome;
mod rows;
mod shared;

#[cfg(test)]
pub(super) use chrome::ready_line;
#[cfg(test)]
pub(super) use shared::edit_runs;
pub(super) use shared::whole_number;
use shared::{find_placeholder, replace_placeholder};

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
    /// As text: the names, one on each line. Empty until that is chosen.
    pub(super) names: Entity<TextareaState>,
    /// As text: the line that the caret is on (from 0).
    pub(super) line: usize,
    /// The diffs of the rows By example shows.
    diffs: Rc<RefCell<DiffCache>>,
    scroll: UniformListScrollHandle,
    /// The row with a conflict that was shown last.
    conflict: Option<usize>,
    /// Rename was asked for while the preview was being worked out: it goes on once that is there.
    apply_next: bool,
    /// What the last change left the model as, kept for the frames drawn until the next one: a frame
    /// draws from it without copying the rules and the examples again.
    frame: Frame,
    _subscriptions: Vec<Subscription>,
}

/// What a frame draws of the model, read once when it changes.
struct Frame {
    mode: RenameMode,
    rules: Rules,
    items: Arc<[Item]>,
    examples: HashMap<usize, String>,
    synthesized: Option<glint_model::flashfill::SynthesizedRule>,
    sim: Arc<Simulation>,
    doubt: Arc<[bool]>,
    reading: bool,
    running: bool,
    count: usize,
    lines: Option<Lines>,
    can_apply: bool,
    /// Why the items' labels and tags couldn't be read, as the line under the preview says it.
    marks_failed: Option<String>,
}

impl Frame {
    fn read(model: &BatchRename) -> Self {
        Frame {
            mode: model.mode(),
            rules: model.rules().clone(),
            items: model.items().clone(),
            examples: model.examples.clone(),
            synthesized: model.synthesized().cloned(),
            sim: model.simulation().clone(),
            doubt: model.doubt().clone(),
            reading: model.reading(),
            running: model.running(),
            count: model.items().len(),
            lines: model.lines(),
            can_apply: model.can_apply(),
            marks_failed: model.marks_failure().map(ToString::to_string),
        }
    }
}

/// The dialog's text boxes.
struct Boxes {
    find: Entity<InputState>,
    replace: Entity<InputState>,
    pattern: Entity<InputState>,
    start: Entity<InputState>,
    step: Entity<InputState>,
    example_0: Entity<InputState>,
    example_1: Entity<InputState>,
    names: Entity<TextareaState>,
}

impl Boxes {
    /// The boxes, filled with the rules, and the first two names as the examples.
    fn new(
        rules: &Rules,
        first_name: String,
        second_name: String,
        window: &mut Window,
        cx: &mut Context<BatchRenameDialog>,
    ) -> Self {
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
        // Each line is one name, also in a narrow window. (A box that grows leaves Tab to the dialog.)
        let line = window.rem_size() * 1.25;
        let most = saturating_usize(BatchRenameDialog::room_for_names(window) / line).clamp(4, 24);
        let names = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, most).soft_wrap(false));
        Self {
            find,
            replace,
            pattern,
            start,
            step,
            example_0,
            example_1,
            names,
        }
    }
}

impl BatchRenameDialog {
    /// A dialog over `model`, its Find box focused.
    pub fn new(model: Entity<BatchRename>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = Frame::read(model.read(cx));
        let (rules, first_name, second_name) = (
            frame.rules.clone(),
            frame.items.first().map(|i| i.name.clone()).unwrap_or_default(),
            frame.items.get(1).map(|i| i.name.clone()).unwrap_or_default(),
        );
        let boxes = Boxes::new(&rules, first_name, second_name, window, cx);
        let mut subscriptions = vec![cx.observe_in(&model, window, |this, model, window, cx| {
            this.frame = Frame::read(model.read(cx));
            cx.notify();
            // One more change after Enter takes it back, and so does closing the dialog, which is there while it fades.
            let goes_on = std::mem::take(&mut this.apply_next) && !model.read(cx).working();
            if goes_on && crate::dialogs::is_newest(cx.entity_id(), window, cx) {
                this.apply(window, cx);
            }
        })];
        subscriptions.extend(Self::feed_rules(&boxes, window, cx));
        subscriptions.extend(Self::feed_examples(&boxes, window, cx));
        subscriptions.extend(Self::feed_names(&boxes, cx));

        let first = boxes.find.clone();
        window.defer(cx, move |window, cx| {
            first.update(cx, |input, cx| input.focus(window, cx));
        });
        let Boxes {
            find,
            replace,
            pattern,
            start,
            step,
            example_0,
            example_1,
            names,
        } = boxes;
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
            names,
            line: 0,
            diffs: Rc::default(),
            scroll: UniformListScrollHandle::new(),
            conflict: None,
            apply_next: false,
            frame,
            _subscriptions: subscriptions,
        }
    }

    /// Each rule box feeds its rule as it changes; Enter in any of them renames.
    fn feed_rules(boxes: &Boxes, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let fields: [(&_, SetRule); 5] = [
            (&boxes.find, |rules, text| rules.find = text),
            (&boxes.replace, |rules, text| rules.replace = text),
            (&boxes.pattern, |rules, text| rules.pattern = text),
            (&boxes.start, |rules, text| rules.start = whole_number(&text, 0)),
            (&boxes.step, |rules, text| {
                rules.step = match whole_number(&text, 1) {
                    0 => 1,
                    other => other,
                }
            }),
        ];
        fields
            .into_iter()
            .map(|(input, apply)| {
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
                )
            })
            .collect()
    }

    /// The two example boxes set the example of their row; Enter in either renames.
    fn feed_examples(boxes: &Boxes, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        [(0usize, &boxes.example_0), (1usize, &boxes.example_1)]
            .into_iter()
            .map(|(slot, input)| {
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
                )
            })
            .collect()
    }

    /// The names are followed as they are typed, and the list follows the caret: the row of its line comes into view.
    fn feed_names(boxes: &Boxes, cx: &mut Context<Self>) -> [Subscription; 2] {
        let typed = cx.subscribe(&boxes.names, |this, names, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = names.read(cx).value().to_string();
                this.model.update(cx, |model, cx| model.set_text(text, cx));
            }
        });
        let moved = cx.observe(&boxes.names, |this, names, cx| {
            let line = usize::try_from(names.read(cx).cursor_position().line).unwrap_or_default();
            if this.line != line {
                this.line = line;
                this.conflict = None;
                if let Some(row) = this.row_of_line() {
                    this.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
                cx.notify();
            }
        });
        [typed, moved]
    }

    /// As text: the row of the line that the caret is on. In a table that isn't known.
    pub(super) fn row_of_line(&self) -> Option<usize> {
        let in_order = matches!(self.frame.lines, Some(Lines::InOrder(_)));
        (in_order && self.line < self.frame.count).then_some(self.line)
    }

    /// Brings the next row with a conflict into view, the first one again after the last.
    fn next_conflict(&mut self, cx: &mut Context<Self>) {
        let rows = &self.frame.sim.rows;
        let from = self.conflict.map_or(0, |at| at + 1).min(rows.len());
        self.conflict = (from..rows.len())
            .chain(0..from)
            .find(|&ix| rows.get(ix).is_some_and(|row| row.conflict.is_some()));
        if let Some(ix) = self.conflict {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// The row that "Show" brought into view, for as long as it has its conflict.
    pub(super) fn shown_conflict(&self) -> Option<(usize, &Row)> {
        let ix = self.conflict?;
        let row = self.frame.sim.rows.get(ix)?;
        row.conflict.is_some().then_some((ix, row))
    }

    /// Puts the names as they are in the box of As text, all of them selected: a list that is pasted takes their place.
    fn fill_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = names_as_text(self.model.read(cx).items());
        self.model.update(cx, |model, cx| model.set_text(text.clone(), cx));
        self.names.update(cx, |names, cx| {
            let all = 0..text.len();
            names.set_value(text, window, cx);
            // The caret is at the start, so the first names stay on screen.
            names.set_selected_range_with_direction(all, true, cx);
        });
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

    /// Switches between Pattern mode, By Example (FlashFill) mode and the names as text, focusing the relevant box.
    fn switch_mode(&mut self, mode: RenameMode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == RenameMode::AsText && self.names.read(cx).value().is_empty() {
            self.fill_names(window, cx);
        }
        self.model.update(cx, |model, cx| model.set_mode(mode, cx));
        let (find, example, names) = (self.find.clone(), self.example_0.clone(), self.names.clone());
        window.defer(cx, move |window, cx| match mode {
            RenameMode::Rules => find.update(cx, |input, cx| input.focus(window, cx)),
            RenameMode::ByExample => example.update(cx, |input, cx| input.focus(window, cx)),
            RenameMode::AsText => names.update(cx, |input, cx| input.focus(window, cx)),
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

    /// "Reset": every rule (or typed examples, or names) and box back to its start.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.model.read(cx).mode();
        if mode == RenameMode::AsText {
            self.fill_names(window, cx);
            return;
        }
        if mode == RenameMode::ByExample {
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
        if self.model.read(cx).working() {
            self.apply_next = true;
            return;
        }
        let Some(asked) = self.model.update(cx, BatchRename::begin) else {
            return;
        };
        let source = self.model.read(cx).source.clone();
        let model = self.model.clone();
        let view = cx.weak_entity();
        let renaming = (source.rename)(asked.clone());
        window
            .spawn(cx, async move |cx| {
                let result = run(renaming).await;
                cx.update(|window, cx| {
                    model.update(cx, BatchRename::end);
                    match result {
                        Ok(done) => {
                            crate::dialogs::close(view.entity_id(), window, cx);
                            renamed(Applied::of(done, &asked), window, cx);
                        }
                        Err(error) => window.push_notification(
                            Notification::error(error.to_string()).title(t!("Couldn't rename the items")),
                            cx,
                        ),
                    }
                })
                .ok();
            })
            .detach();
    }
}

impl Render for BatchRenameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        // The model is read once for the frame and borrowed throughout, so the rules and the examples
        // aren't copied each time it is drawn.
        let frame = &self.frame;
        let (mode, reading, running) = (frame.mode, frame.reading, frame.running);
        let late = self.model.read(cx).late();
        let header = Self::header(mode, Self::last_batch(cx), running, cx);
        let cards = match mode {
            RenameMode::Rules => vec![
                self.find_card(&frame.rules, frame.sim.regex_error.as_ref(), &t, &mono, cx)
                    .into_any_element(),
                self.pattern_card(&frame.rules, reading, &t, &mono, cx)
                    .into_any_element(),
            ],
            RenameMode::ByExample => vec![
                self.examples_card(&frame.items, &frame.examples, frame.synthesized.as_ref(), &t, &mono, cx)
                    .into_any_element(),
            ],
            RenameMode::AsText => vec![self.names_card(&t, &mono).into_any_element()],
        };
        let preview = self.preview_list(&frame.sim, mode == RenameMode::ByExample, &frame.doubt, &t, &mono, cx);

        // Not while there are too few lines or too many, which is what the line says then.
        let conflicts = !late && frame.sim.conflict_count > 0 && frame.lines.is_none_or(|lines| lines.fit(frame.count));
        let shown = self.shown_conflict().filter(|_| conflicts).map(|(_, row)| row);
        let status = Self::status_line(mode, &frame.sim, frame.count, frame.lines, reading, shown, &t);
        let status = align_row(2.)
            .children((!late).then_some(status))
            .children(conflicts.then(|| Self::next_conflict_button(cx)))
            .into_any_element();
        let footer = Self::footer(status, frame.sim.changed_count, running, frame.can_apply, &t, cx);
        let marks_failed = frame
            .marks_failed
            .as_deref()
            .map(|reason| Self::marks_failed(reason, &t));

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
            // Among the names Enter is a new line, and Ctrl+Enter renames: the box would take that for a new line as well.
            .capture_action(cx.listener(|this, enter: &Enter, window, cx| {
                if enter.secondary && this.names.read(cx).focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.apply(window, cx);
                }
            }))
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(
                div()
                    .text_color(t.muted_foreground)
                    .child(t!("Every item is renamed, or none is, and Undo puts the names back")),
            )
            .child(header)
            .child(
                col()
                    .gap(space(3.))
                    .pt(space(1.))
                    .pb(space(2.))
                    .text_size(theme::size::XS)
                    .children(cards),
            )
            .child(self.preview_box(preview, Self::list_height(mode, window), &t))
            .children(marks_failed)
            .child(footer)
    }
}

impl BatchRenameDialog {
    /// How tall the preview list is: 88% of the window less what the rest of the dialog needs, between 4 and 18
    /// rows.
    fn list_height(mode: RenameMode, window: &Window) -> Pixels {
        let rem = window.rem_size();
        let room = match mode {
            RenameMode::Rules | RenameMode::ByExample => {
                window.viewport_size().height * LIST_OF_WINDOW - rem * OTHER_REMS
            }
            RenameMode::AsText => Self::room_for_names(window),
        };
        room.clamp(ROW_REMS * 4. * rem, ROW_REMS * 18. * rem)
    }

    /// How tall the box of names can be, and the list under it as well.
    fn room_for_names(window: &Window) -> Pixels {
        (window.viewport_size().height * LIST_OF_WINDOW - window.rem_size() * OTHER_THAN_NAMES_REMS) / 2.
    }

    /// The last batch, if the explorer still has the step that takes it back.
    fn last_batch(cx: &App) -> Option<(Applied, UndoId)> {
        let applied = cx.try_global::<LastBatch>()?.0.clone()?;
        let step = applied.step?;
        try_explorer(cx)
            .is_some_and(|explorer| explorer.read(cx).has_undo(step))
            .then_some((applied, step))
    }

    /// The preview in its box: a heading and the scrolling list.
    fn preview_box(&self, preview: impl IntoElement, height: Pixels, t: &theme::Tokens) -> Div {
        col()
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(Self::list_header(t))
            .child(
                div()
                    .relative()
                    .h(height)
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
            )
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
#[expect(clippy::implicit_hasher, reason = "the model keeps the folder's names in a std set")]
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
pub(super) fn open_with_pattern(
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
