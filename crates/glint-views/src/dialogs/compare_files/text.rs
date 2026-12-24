//! The text comparison: its model and its view.

use super::analysis::{Analysis, ChangeBlock, Item, RowFilter, matching_rows, visible_index_of, visible_items};
use crate::components::menus::Dropdown;
use crate::components::settings::tools::Tools;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::filediff::TextEngine;
use glint_model::find::Words;
use gpui_kit::base::actions::Cancel;
use gpui_kit::{Bounds, ScrollStrategy, UniformListScrollHandle};
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

mod body;
mod draw;
mod find;
mod helpers;
mod model;
mod options;
mod toolbar;

pub(super) use helpers::side_tone;
pub(super) use model::{State, TextEvent, TextModel};
#[cfg(test)]
pub(super) use options::{Pick, rows as options_rows};

/// What the text pane asks of the dialog around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PaneEvent {
    /// "Compare their bytes": the files aren't text (or are too big to be).
    ShowBytes,
}

/// The find box.
pub(super) struct Find {
    open: bool,
    input: Entity<InputState>,
    /// What is typed in it, if that can be looked for.
    words: Option<Words>,
    /// Rows where either side has the words.
    matches: Arc<Vec<usize>>,
    /// Which match was jumped to last (none until Enter).
    current: Option<usize>,
    generation: u64,
    _typing: Subscription,
}

/// What a frame of the list needs, so the rows can be built without borrowing the pane.
struct Frame {
    analysis: Arc<Analysis>,
    items: Arc<Vec<Item>>,
    t: theme::Tokens,
    mono: SharedString,
    at: Option<usize>,
    words: Option<Words>,
}

/// The side-by-side text of two files with its toolbar, find box and minimap (`TextView`).
pub(super) struct TextPane {
    model: Entity<TextModel>,
    tools: Option<Entity<Tools>>,
    /// The dialog's focus: where the keyboard goes when a row or a button is used, so Alt+Down works.
    focus: FocusHandle,
    filter: RowFilter,
    expanded: HashSet<usize>,
    /// The comparison the rows are drawn from.
    analysis: Option<Arc<Analysis>>,
    items: Arc<Vec<Item>>,
    /// The current change (`at`).
    at: Option<usize>,
    pub(super) scroll: UniformListScrollHandle,
    find: Find,
    /// The options' menu.
    options: Dropdown,
    /// Where the minimap was drawn last, for turning a click into a row.
    minimap: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PaneEvent> for TextPane {}

impl TextPane {
    /// A pane showing `model`, which it asks to compare. `tools` is the Difftastic install button's model.
    pub(super) fn new(
        model: Entity<TextModel>,
        tools: Option<Entity<Tools>>,
        focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find text in either file…")));
        let typing = cx.subscribe_in(&input, window, Self::on_find_input);
        let mut subscriptions = vec![cx.subscribe_in(&model, window, Self::on_model)];
        if let Some(tools) = &tools {
            subscriptions.push(cx.observe(tools, |this, tools, cx| {
                let installed = tools.read(cx).tool("difftastic").is_some_and(|t| t.origin.is_some());
                if installed {
                    this.model.update(cx, TextModel::difftastic_installed);
                }
            }));
        }
        let pane = Self {
            model,
            tools,
            focus,
            filter: RowFilter::All,
            expanded: HashSet::new(),
            analysis: None,
            items: Arc::new(Vec::new()),
            at: None,
            scroll: UniformListScrollHandle::new(),
            find: Find {
                open: false,
                input,
                words: None,
                matches: Arc::new(Vec::new()),
                current: None,
                generation: 0,
                _typing: typing,
            },
            options: Dropdown::default(),
            minimap: Rc::new(Cell::new(Bounds::default())),
            _subscriptions: subscriptions,
        };
        pane.model.update(cx, TextModel::run);
        pane
    }

    /// Whether the files were compared by their structure; None where that can't be chosen (Difftastic isn't installed, or
    /// knows no structure in them).
    pub(super) fn structural(&self, cx: &App) -> Option<bool> {
        let installed = self
            .tools
            .as_ref()
            .and_then(|tools| tools.read(cx).tool("difftastic"))
            .is_some_and(|tool| tool.origin.is_some());
        let model = self.model.read(cx);
        (installed && !model.plain()).then(|| {
            model
                .analysis()
                .is_some_and(|analysis| analysis.compare.engine == Some(TextEngine::Difftastic))
        })
    }

    /// The options' menu on screen.
    #[cfg(test)]
    pub(super) fn options_menu(&self) -> Option<&crate::components::menus::OpenMenu> {
        self.options.menu()
    }

    #[cfg(test)]
    pub(super) fn model(&self) -> &Entity<TextModel> {
        &self.model
    }

    /// The current change, 0-based.
    #[cfg(test)]
    pub(super) fn current_change(&self) -> Option<usize> {
        self.at
    }

    /// The rows the list shows (a fold is one).
    #[cfg(test)]
    pub(super) fn shown(&self) -> &[Item] {
        &self.items
    }

    fn on_model(&mut self, _: &Entity<TextModel>, event: &TextEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextEvent::Compared => {
                self.analysis = self.model.read(cx).analysis();
                self.rebuild_items();
                self.settle_current();
                self.refresh_matches(cx);
            }
        }
    }

    /// Works out which rows are shown.
    fn rebuild_items(&mut self) {
        let items = match &self.analysis {
            Some(analysis) => visible_items(analysis, self.filter, &self.expanded),
            None => Vec::new(),
        };
        self.items = Arc::new(items);
    }

    /// Keeps the current change within the blocks and in view: comparing again (with other options) can change them.
    fn settle_current(&mut self) {
        let blocks = self.block_count();
        self.at = if blocks == 0 {
            None
        } else {
            Some(self.at.map_or(0, |at| at.min(blocks - 1)))
        };
        if let Some(at) = self.at {
            self.reveal_block(at, false);
        }
    }

    /// Scrolls so the change `block` shows; `strict` puts it in the middle even when it is in view already.
    fn reveal_block(&self, block: usize, strict: bool) {
        let Some(row) = self.start_row(block) else {
            return;
        };
        self.reveal_row(row, strict);
    }

    fn start_row(&self, block: usize) -> Option<usize> {
        self.analysis
            .as_ref()
            .and_then(|analysis| analysis.blocks.get(block).map(|b| b.start_row))
    }

    fn reveal_row(&self, row: usize, strict: bool) {
        if let Some(at) = visible_index_of(&self.items, row) {
            if strict {
                self.scroll.scroll_to_item_strict(at, ScrollStrategy::Center);
            } else {
                self.scroll.scroll_to_item(at, ScrollStrategy::Center);
            }
        }
    }

    fn block_count(&self) -> usize {
        self.analysis.as_ref().map_or(0, |a| a.blocks.len())
    }

    /// Makes change `block` (clamped) the current one and shows it.
    pub(super) fn select_block(&mut self, block: usize, cx: &mut Context<Self>) {
        let count = self.block_count();
        if count == 0 {
            self.at = None;
            return;
        }
        let at = block.min(count - 1);
        self.at = Some(at);
        self.reveal_block(at, true);
        cx.notify();
    }

    /// The next (`1`) or previous (`-1`) change (`go`).
    pub(super) fn go(&mut self, step: isize, cx: &mut Context<Self>) {
        if self.block_count() == 0 {
            return;
        }
        let from = self.at.unwrap_or(0);
        self.select_block(from.saturating_add_signed(step), cx);
    }

    fn set_filter(&mut self, filter: RowFilter, cx: &mut Context<Self>) {
        self.expanded.clear();
        self.filter = filter;
        self.rebuild_items();
        if let Some(at) = self.at {
            self.reveal_block(at, false);
        }
        cx.notify();
    }

    fn unfold(&mut self, start: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.expanded.insert(start);
        self.rebuild_items();
        // The row that was pressed goes.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Opens the find box and puts the keyboard in it (Ctrl+F).
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        let input = self.find.input.clone();
        cx.defer_in(window, move |_, window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        cx.notify();
    }

    /// Closes the find box and clears it.
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.words = None;
        self.find.matches = Arc::new(Vec::new());
        self.find.current = None;
        self.find.generation += 1;
        self.find.input.update(cx, |input, cx| input.set_value("", window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn on_find_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.find.words = Words::new(&input.read(cx).value());
                self.find.current = None;
                self.refresh_matches(cx);
            }
            InputEvent::PressEnter { shift, .. } => self.find_step(if *shift { -1 } else { 1 }, window, cx),
            _ => {}
        }
    }

    /// Looks for the words in the background.
    fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        self.find.generation += 1;
        let generation = self.find.generation;
        let Some((analysis, words)) = self.model.read(cx).analysis().zip(self.find.words.clone()) else {
            self.find.matches = Arc::new(Vec::new());
            self.find.current = None;
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_executor()
                .spawn(async move { matching_rows(&analysis.compare, &words) })
                .await;
            this.update(cx, |this, cx| {
                if this.find.generation == generation {
                    this.find.matches = Arc::new(rows);
                    if this.find.current.is_some_and(|c| c >= this.find.matches.len()) {
                        this.find.current = None;
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Goes to the next (`1`) or previous (`-1`) matching row.
    fn find_step(&mut self, step: isize, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.find.matches.len();
        if count == 0 {
            return;
        }
        let next = match (self.find.current, step > 0) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.find.current = Some(next);
        if let Some(&row) = self.find.matches.get(next) {
            self.reveal_match(row, cx);
        }
        cx.notify();
    }

    /// Scrolls to `row`, opening the fold or the filter that hides it first, so a match is always shown.
    fn reveal_match(&mut self, row: usize, cx: &mut Context<Self>) {
        if visible_index_of(&self.items, row).is_none() {
            if let Some(start) = self.fold_start_of(row) {
                self.expanded.insert(start);
                self.rebuild_items();
            }
            if visible_index_of(&self.items, row).is_none() && self.filter != RowFilter::All {
                self.set_filter(RowFilter::All, cx);
            }
        }
        self.reveal_row(row, true);
    }

    /// The first row of the fold that holds `row`, if one does.
    fn fold_start_of(&self, row: usize) -> Option<usize> {
        self.items.iter().find_map(|item| match *item {
            Item::Fold { start, end, .. } if start <= row && row < end => Some(start),
            _ => None,
        })
    }

    /// A click on a half: its change becomes the current one.
    fn pick(&mut self, block: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(block) = block {
            self.at = Some(block);
        }
        cx.notify();
    }

    /// A click on the minimap at `y`: the change nearest that part of the file.
    fn minimap_click(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(analysis) = self.model.read(cx).analysis() else {
            return;
        };
        let bounds = self.minimap.get();
        let total = analysis.compare.rows.len();
        if analysis.blocks.is_empty() || total == 0 || bounds.size.height <= px(0.) {
            return;
        }
        let ratio = ((y - bounds.origin.y) / bounds.size.height).clamp(0., 1.);
        let target = ratio * glint_model::num::nearest_f32(total);
        let best = analysis
            .blocks
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let distance = |block: &ChangeBlock| {
                    (glint_model::num::nearest_f32(block.start_row + block.end_row) / 2. - target).abs()
                };
                distance(a).total_cmp(&distance(b))
            })
            .map_or(0, |(index, _)| index);
        self.select_block(best, cx);
    }
}

impl Render for TextPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let state = self.model.read(cx).state().clone();
        let analysis = self.analysis.clone();

        let body: AnyElement = match (state, analysis) {
            (State::Failed(reason), _) => Self::centered("compare-error", Role::Alert, &reason, &t)
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
                .child(reason)
                .into_any_element(),
            (_, None) => Self::centered("compare-loading", Role::Status, &t!("Comparing the files…"), &t)
                .child(Spinner::new().color(t.primary))
                .into_any_element(),
            (_, Some(analysis)) if analysis.compare.binary || analysis.compare.too_big => {
                Self::binary_notice(&analysis, &t, cx)
            }
            (_, Some(analysis)) => self.side_by_side(&analysis, &t, cx),
        };

        div()
            .id("compare-text")
            .size_full()
            .min_h_0()
            // Escape closes the find box it is typed in; otherwise it closes the dialog.
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.find.open && this.find.input.read(cx).focus_handle(cx).is_focused(window) {
                    this.close_find(window, cx);
                    return;
                }
                cx.propagate();
            }))
            .child(body)
    }
}

/// The label of a fold of unchanged lines: "18 unchanged lines — click to expand".
pub(super) fn fold_label(lines: usize) -> SharedString {
    t!(
        "{lines} — click to expand",
        lines = glint_model::format::plural(lines, "unchanged line")
    )
}
