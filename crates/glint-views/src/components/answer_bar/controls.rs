//! The controls that the program put in its dialog: boxes to tick, buttons, lists, options, fields and words. Each is
//! drawn as Glint's own, and what is done with it is done to the program's control at once.

use super::answering::Aside;
use super::{AnswerBar, AnswerBarEvent, Done};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::file_dialog::Use;
use glint_model::file_dialog::Label;
use glint_model::paths::into_text;
use glint_win::file_dialog::{Choice, Control, ControlKind, Group};
use glint_win::window::Hwnd;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use std::ffi::OsStr;

/// From this many lines on, a list can be searched.
const SEARCHED_FROM: usize = 12;

/// A line of one of the program's lists.
#[derive(Clone)]
pub(super) struct Line {
    at: usize,
    text: SharedString,
}

impl SearchableListItem for Line {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.text.clone()
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().min_w_0().truncate().child(isolate(self.text.clone()))
    }

    fn value(&self) -> &usize {
        &self.at
    }
}

pub(super) type Lines = SelectState<SearchableVec<Line>>;

/// One of the program's lists.
struct List {
    window: Hwnd,
    state: Entity<Lines>,
    _chosen: Subscription,
}

/// One of the program's fields.
struct Field {
    window: Hwnd,
    input: Entity<InputState>,
    /// What the program's own field holds.
    holds: String,
    _left: Subscription,
}

/// The program's controls, as the dialog had them last.
#[derive(Default)]
pub(super) struct Controls {
    groups: Vec<Group>,
    lists: Vec<List>,
    fields: Vec<Field>,
}

impl Controls {
    /// Shows `groups` from now on. What is being typed into a field stays, and so does the keyboard's place.
    pub(super) fn show(&mut self, groups: Vec<Group>, window: &mut Window, cx: &mut Context<AnswerBar>) {
        if groups == self.groups {
            return;
        }
        let (mut lists, mut fields) = (std::mem::take(&mut self.lists), std::mem::take(&mut self.fields));
        for control in groups.iter().flat_map(|group| &group.controls) {
            let at = control.window;
            match &control.kind {
                ControlKind::List { lines, chosen } => {
                    let known = lists.iter().position(|list| list.window == at);
                    let searched = lines.len() >= SEARCHED_FROM;
                    let list =
                        known.map_or_else(|| List::new(at, searched, window, cx), |known| lists.swap_remove(known));
                    list.fill(lines, *chosen, window, cx);
                    self.lists.push(list);
                }
                ControlKind::Field { text } => {
                    let known = fields.iter().position(|field| field.window == at);
                    let mut field = known.map_or_else(|| Field::new(at, window, cx), |known| fields.swap_remove(known));
                    field.fill(into_text(text), window, cx);
                    self.fields.push(field);
                }
                _ => {}
            }
        }
        self.groups = groups;
    }

    /// The drop-down of a list, for tests.
    #[cfg(test)]
    pub(super) fn list(&self, at: usize) -> Entity<Lines> {
        self.lists[at].state.clone()
    }

    /// The box of a field, for tests.
    #[cfg(test)]
    pub(super) fn field(&self, at: usize) -> Entity<InputState> {
        self.fields[at].input.clone()
    }

    /// What was typed into the fields and the program doesn't know yet.
    pub(super) fn typed(&self, cx: &App) -> Vec<Use> {
        let changed = |field: &Field| {
            let text = field.input.read(cx).value();
            (text.as_ref() != field.holds).then(|| Use::Write(field.window, text.to_string()))
        };
        self.fields.iter().filter_map(changed).collect()
    }
}

impl List {
    fn new(at: Hwnd, searched: bool, window: &mut Window, cx: &mut Context<AnswerBar>) -> Self {
        let state =
            cx.new(|cx| SelectState::new(SearchableVec::new(Vec::new()), None, window, cx).searchable(searched));
        let chosen = cx.subscribe_in(
            &state,
            window,
            move |this, _, event: &SelectEvent<SearchableVec<Line>>, window, cx| {
                if let SelectEvent::Confirm(Some(line)) = event {
                    this.tell(Aside::Use(Use::Choose(at, *line)), window, cx);
                }
            },
        );
        Self {
            window: at,
            state,
            _chosen: chosen,
        }
    }

    fn fill(
        &self,
        lines: &[std::ffi::OsString],
        chosen: Option<usize>,
        window: &mut Window,
        cx: &mut Context<AnswerBar>,
    ) {
        let lines: Vec<Line> = lines
            .iter()
            .enumerate()
            .map(|(at, text)| Line {
                at,
                text: label_of(text),
            })
            .collect();
        self.state.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(lines), window, cx);
            state.set_selected_index(chosen.map(IndexPath::new), window, cx);
        });
    }
}

impl Field {
    fn new(at: Hwnd, window: &mut Window, cx: &mut Context<AnswerBar>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        // Not at each letter: the program may do something with every text it is given.
        let left = cx.subscribe_in(
            &input,
            window,
            move |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Blur => {
                    let typed = input.read(cx).value().to_string();
                    let field = this.controls.fields.iter_mut().find(|field| field.window == at);
                    if let Some(field) = field.filter(|field| field.holds != typed) {
                        field.holds.clone_from(&typed);
                        this.tell(Aside::Use(Use::Write(at, typed)), window, cx);
                    }
                }
                InputEvent::PressEnter { .. } => this.press(window, cx),
                InputEvent::Change | InputEvent::Focus => {}
            },
        );
        Self {
            window: at,
            input,
            holds: String::new(),
            _left: left,
        }
    }

    /// The program's field holds `text`.
    fn fill(&mut self, text: String, window: &mut Window, cx: &mut Context<AnswerBar>) {
        let typing = self.input.read(cx).value().as_ref() != self.holds;
        if !typing && self.holds != text {
            self.input
                .update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        }
        self.holds = text;
    }
}

/// What a control of the program's says, without the mark before the letter that is its key.
fn label_of(text: &OsStr) -> SharedString {
    Label::read(&into_text(text)).text.into()
}

impl AnswerBar {
    /// The program's controls, group after group, in as many lines as they need. `None` when it has none that can be
    /// shown.
    pub(super) fn controls(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let groups: Vec<AnyElement> = self
            .controls
            .groups
            .iter()
            .filter_map(|group| self.group(group, t, cx))
            .collect();
        let mut all = self.controls.groups.iter().flat_map(|group| &group.controls);
        let more = all
            .any(|control| control.kind == ControlKind::Other)
            .then(|| self.in_windows_dialog(cx));
        (!groups.is_empty() || more.is_some()).then(|| {
            row_start()
                .id("answer-controls")
                .flex_wrap()
                .items_center()
                .gap_x(space(4.))
                .gap_y(space(2.))
                // A program with a whole page of them leaves the files their room.
                .max_h(space(32.))
                .overflow_y_scroll()
                .children(groups)
                .children(more)
                .into_any_element()
        })
    }

    /// The way to a control that only the dialog itself can show.
    fn in_windows_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let why = t!(
            "{program} has something here that only Windows' dialog can show",
            program = self.program()
        );
        Button::new("answer-in-windows")
            .label(t!("More in Windows' dialog"))
            .ghost()
            .small()
            .tooltip(why)
            .on_click(cx.listener(|_, _, _, cx| {
                cx.emit(AnswerBarEvent::Done(Done::Left { always: false }));
            }))
            .into_any_element()
    }

    /// A group: what the program wrote before its controls, then them.
    fn group(&self, group: &Group, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = label_of(&group.name);
        let controls: Vec<AnyElement> = group
            .controls
            .iter()
            .filter_map(|control| self.control(control, &name, t, cx))
            .collect();
        (!controls.is_empty()).then(|| {
            row_start()
                .flex_none()
                .max_w_full()
                .flex_wrap()
                .gap(space(2.))
                .when(!name.is_empty(), |line| {
                    line.child(words(name.clone(), t).text_color(t.muted_foreground))
                })
                .children(controls)
                .into_any_element()
        })
    }

    fn control(
        &self,
        control: &Control,
        group: &SharedString,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let at = control.window;
        let id = widgets::id(&["answer-control", &at.raw().to_string()]);
        let off = !control.enabled;
        // A list or a field says nothing itself of what it is for.
        let named = |otherwise: SharedString| if group.is_empty() { otherwise } else { group.clone() };
        Some(match &control.kind {
            ControlKind::Check { label, on } => Checkbox::new(id)
                .label(label_of(label))
                .checked(*on)
                .disabled(off)
                .on_click(cx.listener(move |this, _: &bool, window, cx| {
                    this.tell(Aside::Use(Use::Press(at)), window, cx);
                }))
                .into_any_element(),
            ControlKind::Button { label } => Button::new(id)
                .label(label_of(label))
                .outline()
                .small()
                .disabled(off)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.tell(Aside::Use(Use::Press(at)), window, cx);
                }))
                .into_any_element(),
            ControlKind::List { .. } => {
                let list = self.controls.lists.iter().find(|list| list.window == at)?;
                let select = Select::new(&list.state)
                    .id(id)
                    .small()
                    .placeholder("")
                    .search_placeholder(t!("Find"))
                    .accessibility_label(named(t!("List")))
                    .disabled(off);
                div().w(space(48.)).flex_none().child(select).into_any_element()
            }
            ControlKind::Options(choices) => Self::options(&id, choices, named(t!("Options")), off, cx),
            ControlKind::Field { .. } => {
                let field = self.controls.fields.iter().find(|field| field.window == at)?;
                let input = Input::new(&field.input)
                    .small()
                    .disabled(off)
                    .aria_label(named(t!("Text")));
                div().w(space(48.)).flex_none().child(input).into_any_element()
            }
            ControlKind::Words(text) => words(label_of(text), t).into_any_element(),
            ControlKind::Other => return None,
        })
    }

    /// The program's options, of which one is on.
    fn options(
        id: &SharedString,
        choices: &[Choice],
        name: SharedString,
        off: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = choices.iter().find(|choice| choice.on).map(|choice| choice.window);
        let options = choices
            .iter()
            .map(|choice| (Some(choice.window), label_of(&choice.label)))
            .collect();
        let this = cx.entity().downgrade();
        let choose = move |choice: Option<Hwnd>, window: &mut Window, cx: &mut App| {
            let Some(choice) = choice.filter(|_| !off) else { return };
            this.update(cx, |this, cx| this.tell(Aside::Use(Use::Press(choice)), window, cx))
                .ok();
        };
        div()
            .max_w_full()
            .when(off, |el| el.opacity(0.5))
            .child(widgets::segmented(id, name, &on, options, choose, cx))
            .into_any_element()
    }
}

/// Words of the program, on as many lines as they need.
fn words(text: SharedString, t: &theme::Tokens) -> Div {
    div()
        .max_w(space(120.))
        .text_size(theme::size::SM)
        .text_color(t.foreground)
        .text_start()
        .child(isolate(text))
}
