//! The text comparison: its model and its view.

use super::LINE;
use super::analysis::{
    Analysis, ChangeBlock, Item, Mark, RowFilter, Shaped, find_spans_in_line, marks, matching_rows, visible_index_of,
    visible_items,
};
use super::backend::{Backend, Side};
use crate::components::settings::tools::Tools;
use crate::core_bridge::{self};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::filediff::{CompareOptions, IgnoreWhitespace, TextEngine};
use glint_model::format::{format_count, format_duration, plural};
use gpui_kit::base::actions::Cancel;
use gpui_kit::{
    Bounds, HighlightStyle, MouseButton, MouseDownEvent, ScrollStrategy, StyledText, UniformListScrollHandle, canvas,
    fill, point,
};
use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

// ---- The text comparison: the model ----------------------------------------------------------------------

/// Where the comparison stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Asked; waiting for glint-core.
    Loading,
    /// The last attempt failed, with why.
    Failed(SharedString),
    /// `analysis` holds the last comparison.
    Ready,
}

/// What the model tells the pane that it can't show by being drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEvent {
    /// A new comparison arrived: the blocks, the rows and the matches of the find box are new.
    Compared,
}

/// Two files as text: the comparison (`TextView`'s state), made again in the background when the options change.
pub struct TextModel {
    backend: Arc<dyn Backend>,
    sides: [Side; 2],
    options: CompareOptions,
    state: State,
    analysis: Option<Arc<Analysis>>,
    /// Which comparison is the latest; an older one's answer is dropped.
    generation: u64,
    running: bool,
    /// Compared again with Difftastic once it was installed (done once).
    difftastic_retried: bool,
}

impl EventEmitter<TextEvent> for TextModel {}

impl TextModel {
    /// A model for `left` and `right`. It compares nothing until [`TextModel::run`].
    pub fn new(backend: Arc<dyn Backend>, left: Side, right: Side) -> Self {
        Self {
            backend,
            sides: [left, right],
            options: CompareOptions::default(),
            state: State::Loading,
            analysis: None,
            generation: 0,
            running: false,
            difftastic_retried: false,
        }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The last comparison.
    pub fn analysis(&self) -> Option<Arc<Analysis>> {
        self.analysis.clone()
    }

    pub fn options(&self) -> CompareOptions {
        self.options
    }

    pub fn side(&self, side: usize) -> &Side {
        &self.sides[side.min(1)]
    }

    /// Whether a comparison is under way (what is shown is the one before).
    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.running
    }

    /// Compares the two files in the background (`run`). The comparison already shown stays until the new one
    /// arrives.
    pub fn run(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.running = true;
        if matches!(self.state, State::Failed(_)) {
            self.state = if self.analysis.is_some() {
                State::Ready
            } else {
                State::Loading
            };
        }
        let backend = self.backend.clone();
        let (left, right) = (self.sides[0].path.clone(), self.sides[1].path.clone());
        let options = self.options;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = core_bridge::run(backend.compare_text(&left, &right, options))
                .await
                .and_then(|inner| inner);
            let analysed = match found {
                Ok(compare) => Ok(cx
                    .background_executor()
                    .spawn(async move { Arc::new(Analysis::of(compare)) })
                    .await),
                Err(reason) => Err(reason),
            };
            let _ = this.update(cx, |this, cx| this.arrived(generation, analysed, cx));
        })
        .detach();
    }

    fn arrived(&mut self, generation: u64, result: Result<Arc<Analysis>, String>, cx: &mut Context<Self>) {
        if generation != self.generation {
            return;
        }
        self.running = false;
        match result {
            Ok(analysis) => {
                self.analysis = Some(analysis);
                self.state = State::Ready;
                cx.emit(TextEvent::Compared);
            }
            Err(reason) => self.state = State::Failed(reason.into()),
        }
        cx.notify();
    }

    /// Changes how the files are compared (whitespace, case, line mode) and compares again.
    pub fn set_options(&mut self, options: CompareOptions, cx: &mut Context<Self>) {
        if options != self.options {
            self.options = options;
            self.run(cx);
        }
    }

    /// Difftastic is there now: compare again with it, once, unless the options rule it out.
    pub fn difftastic_installed(&mut self, cx: &mut Context<Self>) {
        let lines = self
            .analysis
            .as_ref()
            .is_some_and(|a| a.compare.engine == Some(TextEngine::Lines));
        let plain = !self.options.line_mode
            && self.options.ignore_whitespace == IgnoreWhitespace::None
            && !self.options.ignore_case;
        if lines && plain && !self.difftastic_retried {
            self.difftastic_retried = true;
            self.run(cx);
        }
    }
}

// ---- Small drawing helpers ---------------------------------------------------------------------------------

/// The color of a side: red for the left file, green for the right (`bg-red-500`, `bg-emerald-500`).
pub(super) fn side_tone(side: usize, t: &theme::Tokens) -> Hsla {
    if side == 0 {
        theme::tailwind("red-500").unwrap_or(t.destructive)
    } else {
        theme::tailwind("emerald-500").unwrap_or(t.success)
    }
}

/// What a hit of the find box is drawn on (`bg-amber-400/55`, 40 in the dark).
fn find_tone(t: &theme::Tokens) -> Hsla {
    theme::tailwind("amber-400")
        .unwrap_or(t.warning)
        .opacity(if t.dark { 0.40 } else { 0.55 })
}

/// A short text for a screen reader: at most `max` characters of `text`.
fn clipped(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

/// Scrolls a list a page (0.85 of what shows), as Page Down and Page Up do. Returns whether it moved.
// As the text preview's own (private to it).
pub(super) fn page_list(handle: &UniformListScrollHandle, down: bool) -> bool {
    let base = handle.0.borrow().base_handle.clone();
    let max = base.max_offset().y;
    let viewport = base.bounds().size.height;
    if max <= px(0.) {
        return false;
    }
    let offset = base.offset();
    let step = viewport * 0.85;
    let top = if down { offset.y - step } else { offset.y + step }.clamp(-max, px(0.));
    if top == offset.y {
        return false;
    }
    base.set_offset(point(offset.x, top));
    true
}

/// A pill-shaped group of options in the toolbar (`bg-foreground/[0.05] p-0.5`).
pub(super) fn pill(t: &theme::Tokens) -> Div {
    row()
        .gap(space(0.5))
        .p(space(0.5))
        .rounded(theme::size::RADIUS)
        .bg(t.foreground.opacity(0.05))
}

// ---- The text view ---------------------------------------------------------------------------------------

/// What the text pane asks of the dialog around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneEvent {
    /// "Compare their bytes": the files aren't text (or are too big to be).
    ShowBytes,
}

/// The find box.
pub(super) struct Find {
    open: bool,
    input: Entity<InputState>,
    query: String,
    /// Rows where either side has the query.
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
    query: SharedString,
}

/// The side-by-side text of two files with its toolbar, find box and minimap (`TextView`).
pub struct TextPane {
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
    /// Where the minimap was drawn last, for turning a click into a row.
    minimap: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PaneEvent> for TextPane {}

impl TextPane {
    /// A pane showing `model`, which it asks to compare. `tools` is the Difftastic install button's model.
    pub fn new(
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
                query: String::new(),
                matches: Arc::new(Vec::new()),
                current: None,
                generation: 0,
                _typing: typing,
            },
            minimap: Rc::new(Cell::new(Bounds::default())),
            _subscriptions: subscriptions,
        };
        pane.model.update(cx, TextModel::run);
        pane
    }

    #[cfg(test)]
    pub fn model(&self) -> &Entity<TextModel> {
        &self.model
    }

    /// The current change, 0-based.
    #[cfg(test)]
    pub fn current_change(&self) -> Option<usize> {
        self.at
    }

    /// The rows the list shows (a fold is one).
    #[cfg(test)]
    pub fn shown(&self) -> &[Item] {
        &self.items
    }

    // ---- The model's news ------------------------------------------------------------------------------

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

    // ---- Changes ----------------------------------------------------------------------------------------

    fn block_count(&self) -> usize {
        self.analysis.as_ref().map_or(0, |a| a.blocks.len())
    }

    /// Makes change `block` (clamped) the current one and shows it.
    pub fn select_block(&mut self, block: usize, cx: &mut Context<Self>) {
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
    pub fn go(&mut self, step: isize, cx: &mut Context<Self>) {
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

    fn unfold(&mut self, start: usize, cx: &mut Context<Self>) {
        self.expanded.insert(start);
        self.rebuild_items();
        cx.notify();
    }

    // ---- Find -------------------------------------------------------------------------------------------

    /// Opens the find box and puts the keyboard in it (Ctrl+F).
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        let input = self.find.input.clone();
        cx.defer_in(window, move |_, window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        cx.notify();
    }

    /// Closes the find box and forgets its query.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.query.clear();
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
                self.find.query = input.read(cx).value().to_string();
                self.find.current = None;
                self.refresh_matches(cx);
            }
            InputEvent::PressEnter { shift, .. } => self.find_step(if *shift { -1 } else { 1 }, window, cx),
            _ => {}
        }
    }

    /// Looks for the query in the background.
    fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        self.find.generation += 1;
        let generation = self.find.generation;
        let query = self.find.query.clone();
        let Some(analysis) = self.model.read(cx).analysis().filter(|_| !query.is_empty()) else {
            self.find.matches = Arc::new(Vec::new());
            self.find.current = None;
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_executor()
                .spawn(async move { matching_rows(&analysis.compare, &query) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.find.generation == generation {
                    this.find.matches = Arc::new(rows);
                    if this.find.current.is_some_and(|c| c >= this.find.matches.len()) {
                        this.find.current = None;
                    }
                    cx.notify();
                }
            });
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
            self.reveal_row(row, true);
        }
        cx.notify();
    }

    // ---- Clicks -----------------------------------------------------------------------------------------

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

    // ---- Drawing: the rows -------------------------------------------------------------------------------

    /// The list's line `vix`.
    fn row(vix: usize, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let t = &frame.t;
        match frame.items.get(vix).copied() {
            None => div().into_any_element(),
            Some(Item::Fold { start, count, .. }) => {
                let label = t!("{n} unchanged lines — click to expand", n = format_count(count));
                row()
                    .id(("compare-fold", vix))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .test_support()
                    .h(LINE)
                    .w_full()
                    .gap(space(1.5))
                    .justify_center()
                    .bg(t.muted.opacity(0.4))
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .cursor_pointer()
                    .hover({
                        let (bg, ink) = (t.muted.opacity(0.8), t.foreground);
                        move |style| style.bg(bg).text_color(ink)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.unfold(start, cx)))
                    .child(icon(IconName::UnfoldVertical).size_3())
                    .child(label)
                    .into_any_element()
            }
            Some(Item::Row { row: row_ix, block }) => {
                let [l, r] = frame.analysis.compare.rows.get(row_ix).copied().unwrap_or([None, None]);
                let current = block.is_some() && block == frame.at;
                let left = Self::half(vix, 0, l, block, frame, cx);
                let right = Self::half(vix, 1, r, block, frame, cx);
                let describe = |side: usize, line: Option<u32>| -> String {
                    match line.and_then(|n| frame.analysis.lines(side).get(n as usize).map(|text| (n, text))) {
                        Some((n, text)) => format!("{}: {}", n + 1, clipped(text, 120)),
                        None => String::new(),
                    }
                };
                let label = format!("{} | {}", describe(0, l), describe(1, r));
                let gutter = Self::gutter(t);
                row()
                    .id(("compare-row", vix))
                    .role(Role::Row)
                    .aria_label(label)
                    .when(block.is_some(), |this| this.aria_selected(current))
                    .test_support()
                    .h(LINE)
                    .w_full()
                    .flex_none()
                    .when(current, |this| {
                        this.bg(t.primary.opacity(0.04))
                            .border_1()
                            .border_color(t.primary.opacity(0.4))
                    })
                    .child(left)
                    .child(gutter)
                    .child(right)
                    .into_any_element()
            }
        }
    }

    /// The middle strip of a row, between the two files.
    fn gutter(t: &theme::Tokens) -> impl IntoElement {
        div()
            .w(space(2.))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_r_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.4))
    }

    /// One half of a row: the line number and the line, tinted when it changed, with its changed words marked.
    fn half(
        vix: usize,
        side: usize,
        line: Option<u32>,
        block: Option<usize>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &frame.t;
        let Some(line) = line.map(|l| l as usize) else {
            // Nothing on this side across from the other side's line.
            return div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(t.muted.opacity(0.5))
                .into_any_element();
        };
        let text = frame.analysis.lines(side).get(line).map_or("", String::as_str);
        let changes = frame.analysis.changes(side, line);
        let tone = side_tone(side, t);
        let shaped = Shaped::new(text);
        let finds = if frame.query.is_empty() {
            Vec::new()
        } else {
            find_spans_in_line(text, &frame.query)
        };
        let runs = marks(&shaped, changes.map_or(&[][..], Vec::as_slice), &finds);
        let (change_color, find_color) = (tone.opacity(0.35), find_tone(t));
        let highlights: Vec<(Range<usize>, HighlightStyle)> = runs
            .into_iter()
            .map(|(range, mark)| {
                let color = if mark == Mark::Find { find_color } else { change_color };
                (
                    range,
                    HighlightStyle {
                        background_color: Some(color),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let shown = if shaped.text.is_empty() {
            " ".to_string()
        } else {
            shaped.text
        };
        let content = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .pr(space(2.))
            .child(StyledText::new(shown).with_highlights(highlights));
        row()
            .id(("compare-half", vix * 2 + side))
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(changes.is_some(), |this| this.bg(tone.opacity(0.10)))
            .child(
                div()
                    .w(space(12.))
                    .flex_none()
                    .pr(space(2.))
                    .text_right()
                    .text_color(t.muted_foreground.opacity(0.7))
                    .child((line + 1).to_string()),
            )
            .child(content)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(block, window, cx)))
            .into_any_element()
    }
}

// ---- The text view: drawing -------------------------------------------------------------------------------

impl TextPane {
    /// A message in the middle of the pane, named for a screen reader by the message itself.
    pub(super) fn centered(
        id: &'static str,
        role: Role,
        text: &SharedString,
        t: &theme::Tokens,
    ) -> impl IntoElement + ParentElement + use<> {
        col()
            .id(id)
            .role(role)
            .aria_label(text.clone())
            .test_support()
            .size_full()
            .items_center()
            .justify_center()
            .gap(space(2.))
            .p(space(4.))
            .text_center()
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
    }

    /// Both files' names.
    fn side_headers(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let headers: Vec<AnyElement> = (0..2)
            .map(|n| {
                let side = model.side(n).clone();
                let name = side.name();
                let tone = side_tone(n, t);
                row()
                    .id(("compare-side", n))
                    .role(Role::Group)
                    .aria_label(name.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap(space(2.))
                    .px(space(3.5))
                    .py(space(1.5))
                    .when(n == 1, |this| this.border_l_1().border_color(t.border))
                    .child(div().size_2().flex_none().rounded_full().bg(tone.opacity(0.7)))
                    .child(
                        div()
                            .id(("compare-side-name", n))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .tooltip({
                                let path = SharedString::from(side.path.clone());
                                move |window, cx| tooltip(path.clone(), window, cx)
                            })
                            .child(isolate(name)),
                    )
                    .into_any_element()
            })
            .collect();
        row()
            .id("compare-sides")
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.6))
            .text_size(theme::size::XS)
            .children(headers)
    }

    /// The toolbar under the names: what changed, how it was compared, the options, Find and the change list's
    /// next and previous.
    fn toolbar(&self, analysis: &Analysis, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.model.read(cx).options();
        let blocks = analysis.blocks.len();
        // Difftastic: offered when it isn't there; its AST switch is shown once it is.
        let tool = self.tools.as_ref().and_then(|tools| {
            let read = tools.read(cx);
            let info = read.tool("difftastic")?;
            Some((tools.clone(), info.origin.is_some(), read.busy("difftastic").is_some()))
        });
        let with_difftastic = tool.as_ref().is_some_and(|(_, installed, _)| *installed);
        let install = tool
            .filter(|(_, installed, _)| !installed && analysis.compare.engine == Some(TextEngine::Lines))
            .map(|(tools, _, busy)| Self::install_difftastic(tools, busy));

        row_start()
            .id("compare-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Comparison"))
            .test_support()
            .w_full()
            .h(space(9.))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(Self::change_summary(analysis, t))
            .child(Self::engine_info(analysis))
            .children(install)
            .child(self.filters(t, cx))
            .child(self.option_buttons(options, with_difftastic))
            .child(div().flex_1())
            .child(self.change_nav(blocks, cx))
    }

    /// What changed in numbers, or that the two are the same.
    fn change_summary(analysis: &Analysis, t: &theme::Tokens) -> AnyElement {
        let blocks = analysis.blocks.len();
        if blocks > 0 {
            let changes = plural(blocks, "change");
            let removed = format!("−{}", format_count(analysis.removed));
            let added = format!("+{}", format_count(analysis.added));
            let lines = t!("lines");
            row()
                .id("compare-summary")
                .role(Role::Status)
                .aria_label(format!("{changes} {removed} {added} {lines}"))
                .test_support()
                .flex_none()
                .gap(space(1.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.foreground)
                .child(changes)
                .child(div().text_color(t.destructive).child(removed))
                .child(div().text_color(t.success).child(added))
                .child(lines)
                .into_any_element()
        } else {
            let text = if analysis.compare.engine == Some(TextEngine::Difftastic) {
                t!("The same code")
            } else {
                t!("The same text")
            };
            row()
                .id("compare-summary")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .flex_none()
                .gap(space(1.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.foreground)
                .child(icon(IconName::CircleCheck).size_3p5().text_color(t.success))
                .child(text)
                .into_any_element()
        }
    }

    /// How the files were compared, and how long it took.
    fn engine_info(analysis: &Analysis) -> impl IntoElement {
        let difftastic = analysis.compare.engine == Some(TextEngine::Difftastic);
        let engine = if difftastic {
            match &analysis.compare.language {
                Some(language) => t!("Difftastic, as {language}", language = language.clone()),
                None => "Difftastic".into(),
            }
        } else {
            t!("line by line")
        };
        let engine_tip = if difftastic {
            t!("Difftastic compared them by the code's structure: a change of layout alone isn't one")
        } else {
            t!("Compared line by line with intra-line word & character highlighting")
        };
        div()
            .id("compare-engine")
            .truncate()
            .min_w_0()
            .tooltip(move |window, cx| tooltip(engine_tip.clone(), window, cx))
            .child(t!(
                "· {engine} in {time}",
                engine = engine,
                time = format_duration(analysis.compare.elapsed)
            ))
    }

    /// The button that installs Difftastic through the tools page.
    fn install_difftastic(tools: Entity<Tools>, busy: bool) -> impl IntoElement {
        Button::new("compare-difftastic")
            .ghost()
            .xsmall()
            .icon(IconName::Download)
            .label("Difftastic")
            .loading(busy)
            .disabled(busy)
            .tooltip(t!(
                "Difftastic compares code by its structure: what changed in it, not its layout. It installs with winget."
            ))
            .on_click(move |_, window, cx| {
                tools.update(cx, |tools, cx| tools.install("difftastic".to_string(), window, cx));
            })
    }

    /// The row filter: all rows, the changes with their context, or the changes alone.
    fn filters(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        pill(t)
            .id("compare-filters")
            .role(Role::Group)
            .aria_label(t!("Rows to show"))
            .test_support()
            .ms(2.)
            .children(
                [
                    (RowFilter::All, t!("All")),
                    (RowFilter::Context, t!("Context")),
                    (RowFilter::Diffs, t!("Diffs")),
                ]
                .into_iter()
                .enumerate()
                .map(|(n, (filter, label))| {
                    Button::new(("compare-filter", n))
                        .ghost()
                        .xsmall()
                        .selected(self.filter == filter)
                        .label(label.clone())
                        .accessibility_label(label)
                        .on_click(cx.listener(move |this, _, _, cx| this.set_filter(filter, cx)))
                }),
            )
    }

    /// The whitespace, case and AST switches.
    fn option_buttons(&self, options: CompareOptions, with_difftastic: bool) -> impl IntoElement + use<> {
        let (ws_label, ws_tip, ws_next) = match options.ignore_whitespace {
            IgnoreWhitespace::None => (
                t!("WS: Exact"),
                t!("Whitespace: comparing all whitespace (click to ignore trailing)"),
                IgnoreWhitespace::Trailing,
            ),
            IgnoreWhitespace::Trailing => (
                t!("WS: Trim"),
                t!("Whitespace: ignoring trailing whitespace (click to ignore all whitespace)"),
                IgnoreWhitespace::All,
            ),
            IgnoreWhitespace::All => (
                t!("WS: Ignore"),
                t!("Whitespace: ignoring all whitespace (click to compare all)"),
                IgnoreWhitespace::None,
            ),
        };
        let model_entity = self.model.clone();
        let ws = Button::new("compare-whitespace")
            .ghost()
            .xsmall()
            .selected(options.ignore_whitespace != IgnoreWhitespace::None)
            .label(ws_label)
            .tooltip(ws_tip.clone())
            .accessibility_label(ws_tip)
            .on_click(move |_, _, cx| {
                model_entity.update(cx, |model, cx| {
                    model.set_options(
                        CompareOptions {
                            ignore_whitespace: ws_next,
                            ..model.options()
                        },
                        cx,
                    );
                });
            });
        let model_entity = self.model.clone();
        let case = Button::new("compare-case")
            .ghost()
            .xsmall()
            .selected(options.ignore_case)
            .icon(IconName::CaseSensitive)
            .tooltip(t!("Ignore case differences"))
            .accessibility_label(t!("Ignore case differences"))
            .on_click(move |_, _, cx| {
                model_entity.update(cx, |model, cx| {
                    model.set_options(
                        CompareOptions {
                            ignore_case: !model.options().ignore_case,
                            ..model.options()
                        },
                        cx,
                    );
                });
            });
        let structural =
            !options.line_mode && options.ignore_whitespace == IgnoreWhitespace::None && !options.ignore_case;
        let model_entity = self.model.clone();
        let ast = with_difftastic.then(|| {
            let tip = if options.line_mode {
                t!("Using line-by-line diff (click for Difftastic structural diff)")
            } else {
                t!("Using Difftastic structural diff (click for line-by-line diff)")
            };
            Button::new("compare-ast")
                .ghost()
                .xsmall()
                .selected(structural)
                .icon(IconName::Sparkles)
                .label("AST")
                .tooltip(tip.clone())
                .accessibility_label(tip)
                .on_click(move |_, _, cx| {
                    model_entity.update(cx, |model, cx| {
                        model.set_options(
                            CompareOptions {
                                line_mode: !model.options().line_mode,
                                ..model.options()
                            },
                            cx,
                        );
                    });
                })
        });

        row_start().gap(space(1.)).child(ws).child(case).children(ast)
    }

    /// Find, the position among the changes, and the previous and next change.
    fn change_nav(&self, blocks: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let find = Button::new("compare-find")
            .ghost()
            .xsmall()
            .selected(self.find.open)
            .icon(IconName::Search)
            .tooltip(t!("Find in files (Ctrl+F)"))
            .accessibility_label(t!("Find in files (Ctrl+F)"))
            .on_click(cx.listener(|this, _, window, cx| {
                if this.find.open {
                    this.close_find(window, cx);
                } else {
                    this.open_find(window, cx);
                }
            }));
        let counter = (blocks > 0).then(|| {
            let text = self
                .at
                .map(|at| t!("{n} of {total}", n = at + 1, total = blocks))
                .unwrap_or_default();
            div()
                .id("compare-position")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(text)
        });
        let previous = Button::new("compare-previous")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronUp)
            .disabled(blocks == 0 || self.at.is_none_or(|at| at == 0))
            .tooltip(t!("Previous change (Alt+Up)"))
            .accessibility_label(t!("Previous change (Alt+Up)"))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.go(-1, cx);
            }));
        let next = Button::new("compare-next")
            .ghost()
            .xsmall()
            .icon(IconName::ChevronDown)
            .disabled(blocks == 0 || self.at.is_some_and(|at| at + 1 >= blocks))
            .tooltip(t!("Next change (Alt+Down)"))
            .accessibility_label(t!("Next change (Alt+Down)"))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.go(1, cx);
            }));

        row_start()
            .gap(space(1.))
            .child(find)
            .children(counter)
            .child(previous)
            .child(next)
    }

    /// The find box's bar (`Inline search bar`).
    fn find_bar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.find.matches.len();
        let status = (!self.find.query.is_empty()).then(|| {
            let text = if count > 0 {
                t!(
                    "{n} of {matches}",
                    n = self.find.current.map_or(1, |c| c + 1).min(count),
                    matches = plural(count, "matching row")
                )
            } else {
                t!("No matches")
            };
            div()
                .id("compare-find-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(text)
        });
        row_start()
            .id("compare-find-bar")
            .role(Role::Search)
            .aria_label(t!("Find in files"))
            .test_support()
            .w_full()
            .h(space(10.))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.4))
            .text_size(theme::size::XS)
            .child(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .child(
                Input::new(&self.find.input)
                    .small()
                    .w(space(64.))
                    .aria_label(t!("Find text in either file…")),
            )
            .children(status)
            .child(
                Button::new("compare-find-previous")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronUp)
                    .disabled(count == 0)
                    .tooltip(t!("Previous match (Shift+Enter)"))
                    .accessibility_label(t!("Previous match (Shift+Enter)"))
                    .on_click(cx.listener(|this, _, window, cx| this.find_step(-1, window, cx))),
            )
            .child(
                Button::new("compare-find-next")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronDown)
                    .disabled(count == 0)
                    .tooltip(t!("Next match (Enter)"))
                    .accessibility_label(t!("Next match (Enter)"))
                    .on_click(cx.listener(|this, _, window, cx| this.find_step(1, window, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("compare-find-close")
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .tooltip(t!("Close find bar (Esc)"))
                    .accessibility_label(t!("Close find bar (Esc)"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            )
    }

    /// The minimap beside the list: a mark for every change, red for lines only the left has, green for the
    /// right's, amber for both; click to go there.
    fn minimap_strip(&self, analysis: &Arc<Analysis>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let (blocks, at) = (analysis.clone(), self.at);
        let total = glint_model::num::nearest_f32(analysis.compare.rows.len().max(1));
        let colors = (
            theme::tailwind("amber-500").unwrap_or(t.warning),
            side_tone(0, t),
            side_tone(1, t),
            t.primary,
        );
        let cell = self.minimap.clone();
        div()
            .id("compare-minimap")
            .role(Role::Group)
            .aria_label(t!("Diff minimap — click to jump to change"))
            .test_support()
            .w(space(3.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.5))
            .cursor_pointer()
            .tooltip(|window, cx| tooltip(t!("Diff minimap — click to jump to change"), window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.minimap_click(event.position.y, cx)),
            )
            .child(
                canvas(
                    move |bounds, _, _| cell.set(bounds),
                    move |bounds, (), window, _| {
                        let mut last: Option<(i32, usize)> = None;
                        for (index, block) in blocks.blocks.iter().enumerate() {
                            let top = bounds.size.height * (glint_model::num::nearest_f32(block.start_row) / total);
                            let height = (bounds.size.height
                                * (glint_model::num::nearest_f32(block.end_row - block.start_row) / total))
                                .max(px(2.));
                            // Past a thousand changes many share a pixel; one quad per pixel is enough.
                            let bucket = glint_model::num::saturating_i32(f32::from(top).floor());
                            let kind = usize::from(block.left_range.1 > block.left_range.0) * 2
                                + usize::from(block.right_range.1 > block.right_range.0);
                            if index != at.unwrap_or(usize::MAX) && last == Some((bucket, kind)) {
                                continue;
                            }
                            last = Some((bucket, kind));
                            let color = match kind {
                                3 => colors.0,
                                2 => colors.1,
                                _ => colors.2,
                            }
                            .opacity(0.8);
                            let origin = point(bounds.origin.x + px(2.), bounds.origin.y + top);
                            let size = gpui_kit::size(bounds.size.width - px(4.), height);
                            let shade = if at == Some(index) { colors.3 } else { color };
                            window.paint_quad(fill(Bounds { origin, size }, shade));
                        }
                    },
                )
                .size_full(),
            )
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
                let text = if analysis.compare.binary {
                    t!("They aren't text: their bytes can be compared.")
                } else {
                    t!("Too big to compare as text here (over 8 MB).")
                };
                Self::centered("compare-binary", Role::Status, &text, &t)
                    .child(icon(IconName::Binary).size_10())
                    .child(text)
                    .child(
                        Button::new("compare-their-bytes")
                            .outline()
                            .small()
                            .icon(IconName::Binary)
                            .label(t!("Compare their bytes"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::ShowBytes))),
                    )
                    .into_any_element()
            }
            (_, Some(analysis)) => {
                let frame = Rc::new(Frame {
                    analysis: analysis.clone(),
                    items: self.items.clone(),
                    t: t.clone(),
                    mono: theme::mono_font(cx),
                    at: self.at,
                    query: SharedString::from(self.find.query.clone()),
                });
                let list_frame = frame.clone();
                let list = uniform_list(
                    "compare-rows",
                    frame.items.len(),
                    cx.processor(move |_, range: Range<usize>, _, cx| {
                        range.map(|vix| Self::row(vix, &list_frame, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full();
                let rows_area = div()
                    .id("compare-table")
                    .role(Role::Table)
                    .aria_label(t!("Side by side"))
                    .test_support()
                    .relative()
                    // Code and bytes read left to right even in the Arabic interface.
                    .text_left()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .font_family(frame.mono.clone())
                    .text_size(theme::size::XS)
                    .child(keeps_wheel(&self.scroll))
                    .child(list)
                    .vertical_scrollbar(&self.scroll);
                col()
                    .size_full()
                    .min_h_0()
                    .child(self.side_headers(&t, cx))
                    .child(self.toolbar(&analysis, &t, cx))
                    .when(self.find.open, |this| this.child(self.find_bar(&t, cx)))
                    .child(
                        row()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(rows_area)
                            .when(!analysis.compare.rows.is_empty(), |this| {
                                this.child(self.minimap_strip(&analysis, &t, cx))
                            }),
                    )
                    .into_any_element()
            }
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
