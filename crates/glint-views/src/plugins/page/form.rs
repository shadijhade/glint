//! The fields of a plugin's page: what a person fills in there.
//!
//! A page is shown again after each of its functions, and what the person has typed or chosen by then stays. A field takes
//! what the plugin says only where that is something else than it said before.

use super::slider::{Moved, Shape, Slider};
use crate::components::letters::letters;
use crate::components::segments::{Segment, segmented_small};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::kit::prelude::*;
use crate::kit::{Textarea, TextareaState, spoken};
use crate::{t, theme};
use glint_model::format::format_number;
use glint_model::num::nearest_f32;
use glint_model::plugins::form::{Choice, Field, Held, Input as Filling, Scale, read_number};
use glint_model::plugins::page::{Page, What};
use glint_model::style::Color;
use std::collections::BTreeMap;

/// The most choices that stand side by side, and the most letters they have together. More are a list that opens.
const BESIDE: usize = 5;
const BESIDE_LETTERS: usize = 36;

/// How many choices a list has room for without a box to find one in.
const IN_SIGHT: usize = 12;

/// How narrow and how wide the labels before the fields can be, in rems. A longer one goes on in the next line.
const LABELS: (f32, f32) = (7.5, 11.25);

/// How much of the room that is left goes to a field and not to its label. Only a label that stands alone in its line has
/// all of it.
const IS_ALL: f32 = 9999.;

/// How wide the labels of the fields on `page` are, so that all fields begin under one another.
pub(super) fn label_width(page: &Page) -> Rems {
    let fields = page.each_block().flat_map(|block| match &block.what {
        What::Form(fields) => fields.as_slice(),
        _ => &[],
    });
    let longest = fields.map(|field| letters(&field.label, usize::MAX)).max();
    // A letter of them is about 0.4 rem wide.
    let wide = nearest_f32(longest.unwrap_or_default()) * 0.4 + 0.25;
    rems(wide.clamp(LABELS.0, LABELS.1))
}

/// What the person did in a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Filled {
    /// They changed a field that has this function for it.
    Changed(String),
    /// Enter in a box: what the page's main button does.
    Entered,
}

/// The fields of a block.
pub(super) struct Form {
    rows: Vec<Row>,
    /// How wide their labels are.
    label: Rems,
}

impl EventEmitter<Filled> for Form {}

/// A field.
struct Row {
    /// As the plugin has it now.
    field: Field,
    /// What the plugin said last that is in it. What is in it now can be the person's.
    said: Option<Held>,
    holds: Holds,
    /// Whether the person has changed it since the plugin has heard of it.
    is_untold: bool,
    /// Hears what is done in it, as long as this is held.
    heard: Vec<Subscription>,
}

/// What is in a field, and what it is changed with.
enum Holds {
    Line(Entity<InputState>),
    /// What nobody is to read over the person's shoulder.
    Secret(Entity<InputState>),
    Lines(Entity<TextareaState>),
    Number {
        input: Entity<InputState>,
        /// The last number that was in the box, if it isn't empty.
        value: Option<f64>,
    },
    Slider(Entity<Slider>),
    Choice {
        value: String,
        /// Where there are too many to stand side by side.
        list: Option<List>,
    },
    Switch(bool),
    Color {
        value: Color,
        /// What it is mixed with, while that is open under the field.
        mixer: Option<(Entity<Mixer>, Subscription)>,
    },
    Later,
}

type List = Entity<SelectState<Vec<SharedString>>>;

impl Form {
    pub(super) fn new(fields: Vec<Field>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            rows: fields.into_iter().map(|field| Row::new(field, window, cx)).collect(),
            label: rems(LABELS.0),
        }
    }

    /// Has the labels as wide as this.
    pub(super) fn line_up(&mut self, label: Rems, cx: &mut Context<Self>) {
        if self.label != label {
            self.label = label;
            cx.notify();
        }
    }

    /// Takes `fields` for those before. While a change waits for the plugin to hear of it (`is_waited`), what that says is
    /// in the field that the person has changed is too old.
    pub(super) fn take(&mut self, fields: Vec<Field>, is_waited: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut before = std::mem::take(&mut self.rows);
        for field in fields {
            let known = before
                .iter()
                .position(|row| row.field.id == field.id && row.holds.fits(&field.input));
            let row = match known {
                Some(at) => {
                    let mut row = before.swap_remove(at);
                    row.renew(field, is_waited && row.is_untold, window, cx);
                    row
                }
                None => Row::new(field, window, cx),
            };
            self.rows.push(row);
        }
        cx.notify();
    }

    /// What is in the fields, by their ids, for the plugin to hear of now.
    pub(super) fn tell(&mut self, cx: &App) -> BTreeMap<String, Held> {
        let values = self.rows.iter_mut().filter_map(|row| {
            row.is_untold = false;
            let held = match &row.holds {
                Holds::Line(input) | Holds::Secret(input) => Held::Text(input.read(cx).value().to_string()),
                Holds::Lines(input) => Held::Text(input.read(cx).value().to_string()),
                Holds::Number { value, .. } => Held::Number(*value),
                Holds::Slider(slider) => Held::Number(Some(slider.read(cx).at())),
                Holds::Choice { value, .. } => Held::Text(value.clone()),
                Holds::Switch(is_on) => Held::Switch(*is_on),
                Holds::Color { value, .. } => Held::Text(value.hex()),
                Holds::Later => return None,
            };
            Some((row.field.id.clone(), held))
        });
        values.collect()
    }

    /// Gives the keyboard to the first field, if that is a box to type in. Whether it is one.
    pub(super) fn takes_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let first = self.rows.iter().find(|row| !row.field.is_off);
        let first = first.and_then(|row| match &row.holds {
            Holds::Line(input) | Holds::Secret(input) | Holds::Number { input, .. } => Some(input.focus_handle(cx)),
            Holds::Lines(input) => Some(input.focus_handle(cx)),
            _ => None,
        });
        if let Some(first) = &first {
            first.focus(window, cx);
        }
        first.is_some()
    }

    fn row_mut(&mut self, id: &str) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.field.id == id)
    }

    /// The person changed the field `id`.
    fn changed(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row_mut(id) else { return };
        row.is_untold = true;
        if let Some(function) = row.field.change.clone() {
            cx.emit(Filled::Changed(function));
        } else {
            // What was wrong was so with what was in it, and nobody looks at it again before a button is pressed.
            row.field.wrong = None;
        }
        cx.notify();
    }

    /// Something happened in the box of the field `id`, which has a line of text in it.
    fn line(&mut self, id: &str, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.changed(id, cx),
            InputEvent::PressEnter { .. } => cx.emit(Filled::Entered),
            _ => {}
        }
    }

    /// Something happened in the box of the field `id`, which has several lines. Enter begins the next of them, so Ctrl
    /// goes with it here.
    fn lines(
        &mut self,
        id: &str,
        input: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.changed(id, cx),
            InputEvent::PressEnter { secondary: true, .. } => {
                // The box has put a line break in before it says so: that one is not the person's.
                let (text, at) = (input.read(cx).value(), input.read(cx).cursor());
                let without = text
                    .split_at_checked(at)
                    .and_then(|(before, after)| Some(format!("{}{after}", before.strip_suffix('\n')?)));
                if let Some(without) = without {
                    input.update(cx, |input, cx| input.set_value(without, window, cx));
                }
                cx.emit(Filled::Entered);
            }
            _ => {}
        }
    }

    /// Something happened in the box of the field `id`, which has a number in it.
    fn number(&mut self, id: &str, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                let Some(row) = self.row_mut(id) else { return };
                let Holds::Number { input, value } = &mut row.holds else {
                    return;
                };
                let typed = input.read(cx).value();
                let number = read_number(&typed);
                // A minus alone is on its way to be a number.
                if number.is_some() || typed.trim().is_empty() {
                    *value = number.map(|number| within(number, &row.field.input));
                    self.changed(id, cx);
                }
            }
            InputEvent::Blur => self.settle(id, window, cx),
            InputEvent::PressEnter { .. } => {
                self.settle(id, window, cx);
                cx.emit(Filled::Entered);
            }
            InputEvent::Focus => {}
        }
    }

    /// Writes the number in the box of the field `id` as it counts: between its ends, and the last one that was typed
    /// where there is none.
    fn settle(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Row {
            holds: Holds::Number { input, value },
            ..
        }) = self.row_mut(id)
        {
            write_number(input, *value, window, cx);
        }
    }

    /// The person chose `value` in the field `id`.
    fn choose(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        if let Some(Row {
            holds: Holds::Choice { value: chosen, .. },
            ..
        }) = self.row_mut(id)
            && *chosen != value
        {
            *chosen = value;
            self.changed(id, cx);
        }
    }

    /// The person mixed `color` in the field `id`.
    fn mix(&mut self, id: &str, color: Color, cx: &mut Context<Self>) {
        if let Some(Row {
            holds: Holds::Color { value, .. },
            ..
        }) = self.row_mut(id)
            && *value != color
        {
            *value = color;
            self.changed(id, cx);
        }
    }

    /// Opens what the color in the field `id` is mixed with, or closes it. There is one at a time.
    fn turn_mixer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        for row in &mut self.rows {
            let name = name_of(&row.field);
            let Holds::Color { value, mixer } = &mut row.holds else {
                continue;
            };
            let was_open = mixer.take().is_some();
            if row.field.id == id && !was_open {
                let (id, color) = (id.to_owned(), *value);
                let view = cx.new(|cx| Mixer::new(name, color, window, cx));
                let heard = cx.subscribe(&view, move |form, _, Mixed(color): &Mixed, cx| {
                    form.mix(&id, *color, cx);
                });
                *mixer = Some((view, heard));
            }
        }
        cx.notify();
    }

    /// The person turned the field `id` on or off.
    fn turn(&mut self, id: &str, is_on: bool, cx: &mut Context<Self>) {
        if let Some(Row {
            holds: Holds::Switch(value),
            ..
        }) = self.row_mut(id)
        {
            *value = is_on;
            self.changed(id, cx);
        }
    }
}

impl Row {
    /// The field, with what the plugin says is in it.
    fn new(field: Field, window: &mut Window, cx: &mut Context<Form>) -> Self {
        let id = field.id.clone();
        let mut heard = Vec::new();
        let holds = match &field.input {
            Filling::Text {
                value,
                placeholder,
                lines: 1,
                ..
            } => {
                let input = cx.new(|cx| InputState::new(window, cx));
                fill_line(&input, value, placeholder.as_deref(), window, cx);
                heard.push(cx.subscribe(&input, move |form, _, event, cx| form.line(&id, event, cx)));
                Holds::Line(input)
            }
            Filling::Secret { value, placeholder } => {
                let input = cx.new(|cx| InputState::new(window, cx).masked(true));
                fill_line(&input, value, placeholder.as_deref(), window, cx);
                heard.push(cx.subscribe(&input, move |form, _, event, cx| form.line(&id, event, cx)));
                Holds::Secret(input)
            }
            Filling::Text {
                value,
                placeholder,
                lines,
                ..
            } => {
                let lines = usize::from(*lines);
                let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(lines, lines));
                input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder.clone().unwrap_or_default(), window, cx);
                    input.set_value(value.clone(), window, cx);
                });
                heard.push(cx.subscribe_in(&input, window, move |form, input, event, window, cx| {
                    form.lines(&id, input, event, window, cx);
                }));
                Holds::Lines(input)
            }
            Filling::Number { value, .. } => {
                let input = cx.new(|cx| InputState::new(window, cx));
                write_number(&input, *value, window, cx);
                heard.push(cx.subscribe_in(&input, window, move |form, _, event, window, cx| {
                    form.number(&id, event, window, cx);
                }));
                Holds::Number { input, value: *value }
            }
            Filling::Slider { value, .. } => {
                let shape = shape_of(&field);
                let slider = cx.new(|cx| Slider::new(shape, *value, cx));
                heard.push(cx.subscribe(&slider, move |form, _, _: &Moved, cx| form.changed(&id, cx)));
                Holds::Slider(slider)
            }
            Filling::Choice { value, of } => {
                let list = list_of(&field, of, value, window, cx);
                heard.extend(list.as_ref().map(|list| hear_list(list, id, cx)));
                Holds::Choice {
                    value: value.clone(),
                    list,
                }
            }
            Filling::Switch { value } => Holds::Switch(*value),
            Filling::Color { value } => Holds::Color {
                value: *value,
                mixer: None,
            },
            Filling::Later => Holds::Later,
        };
        Self {
            said: field.input.held(),
            field,
            holds,
            is_untold: false,
            heard,
        }
    }

    /// Takes `field`, which is the same one as the plugin has it now. What that says is in it doesn't count if it
    /// `is_late`: see [`Form::take`].
    fn renew(&mut self, mut field: Field, is_late: bool, window: &mut Window, cx: &mut Context<Form>) {
        if is_late {
            field.wrong = self.field.wrong.take();
        }
        let says = field.input.held();
        let is_new = !is_late && says != self.said;
        match (&mut self.holds, &field.input) {
            (Holds::Line(input), Filling::Text { value, placeholder, .. })
            | (Holds::Secret(input), Filling::Secret { value, placeholder }) => {
                let there = input.read(cx).value();
                let value = if is_new { value.as_str() } else { there.as_ref() };
                fill_line(input, value, placeholder.as_deref(), window, cx);
            }
            (
                Holds::Lines(input),
                Filling::Text {
                    value,
                    placeholder,
                    lines,
                    ..
                },
            ) => {
                let lines = usize::from(*lines);
                input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder.clone().unwrap_or_default(), window, cx);
                    input.set_rows(lines, cx);
                    if is_new && input.value() != *value {
                        input.set_value(value.clone(), window, cx);
                    }
                });
            }
            (Holds::Number { input, value: there }, Filling::Number { value, .. }) => {
                let now = if is_new { *value } else { *there };
                let now = now.map(|number| within(number, &field.input));
                if now != *there {
                    *there = now;
                    write_number(input, now, window, cx);
                }
            }
            (Holds::Slider(slider), Filling::Slider { value, .. }) => {
                let shape = shape_of(&field);
                slider.update(cx, |slider, cx| {
                    slider.reshape(shape, cx);
                    if is_new {
                        slider.set(*value, cx);
                    }
                });
            }
            (Holds::Choice { value: there, list }, Filling::Choice { value, of }) => {
                if is_new || !of.iter().any(|choice| choice.value == *there) {
                    there.clone_from(value);
                }
                let was_same = matches!(&self.field.input, Filling::Choice { of: before, .. } if before == of)
                    && self.field.is_off == field.is_off;
                if !was_same {
                    *list = list_of(&field, of, there, window, cx);
                    self.heard = list.iter().map(|list| hear_list(list, field.id.clone(), cx)).collect();
                } else if let Some(list) = list {
                    let at = of.iter().position(|choice| choice.value == *there);
                    list.update(cx, |list, cx| {
                        list.set_selected_index(at.map(IndexPath::new), window, cx);
                    });
                }
            }
            (Holds::Switch(there), Filling::Switch { value }) if is_new => *there = *value,
            (Holds::Color { value: there, mixer }, Filling::Color { value }) => {
                if is_new && *there != *value {
                    *there = *value;
                    if let Some((mixer, _)) = mixer {
                        mixer.update(cx, |mixer, cx| mixer.show(*value, window, cx));
                    }
                }
                if field.is_off {
                    *mixer = None;
                }
            }
            _ => {}
        }
        if !is_late {
            self.said = says;
        }
        self.field = field;
    }
}

impl Holds {
    /// Whether `input` is filled in with the same as this.
    fn fits(&self, input: &Filling) -> bool {
        match (self, input) {
            (Self::Line(_), Filling::Text { lines, .. }) => *lines == 1,
            (Self::Lines(_), Filling::Text { lines, .. }) => *lines > 1,
            (Self::Secret(_), Filling::Secret { .. })
            | (Self::Number { .. }, Filling::Number { .. })
            | (Self::Slider(_), Filling::Slider { .. })
            | (Self::Choice { .. }, Filling::Choice { .. })
            | (Self::Switch(_), Filling::Switch { .. })
            | (Self::Color { .. }, Filling::Color { .. })
            | (Self::Later, Filling::Later) => true,
            _ => false,
        }
    }
}

/// Puts `value` in the box and `placeholder` where it is empty. What is there already isn't put in again: that would take
/// the caret to its end.
fn fill_line(
    input: &Entity<InputState>,
    value: &str,
    placeholder: Option<&str>,
    window: &mut Window,
    cx: &mut Context<Form>,
) {
    input.update(cx, |input, cx| {
        input.set_placeholder(placeholder.unwrap_or_default().to_owned(), window, cx);
        if input.value() != value {
            input.set_value(value.to_owned(), window, cx);
        }
    });
}

/// Writes `number` in the box, if it isn't there yet.
fn write_number(input: &Entity<InputState>, number: Option<f64>, window: &mut Window, cx: &mut Context<Form>) {
    let written = number.map(format_number).unwrap_or_default();
    input.update(cx, |input, cx| {
        if input.value() != written {
            input.set_value(written, window, cx);
        }
    });
}

/// `number` between the ends that `input` has.
fn within(number: f64, input: &Filling) -> f64 {
    let Filling::Number { min, max, .. } = input else {
        return number;
    };
    let number = min.map_or(number, |min| number.max(min));
    max.map_or(number, |max| number.min(max))
}

/// How the slider of `field` is.
fn shape_of(field: &Field) -> Shape {
    let (scale, unit) = match &field.input {
        Filling::Slider {
            min, max, step, unit, ..
        } => {
            let scale = Scale {
                min: *min,
                max: *max,
                step: *step,
            };
            (scale, unit.clone())
        }
        // Only a field that is one is asked for its slider.
        _ => (
            Scale {
                min: 0.,
                max: 1.,
                step: 1.,
            },
            None,
        ),
    };
    Shape {
        id: ElementId::from(id_of(&field.id)),
        name: name_of(field),
        scale,
        unit,
        is_off: field.is_off,
    }
}

/// The list that the choices of `field` open in, unless they stand side by side. Those that can't be chosen are such a
/// list too, which can be shown as one that is off.
fn list_of(field: &Field, of: &[Choice], value: &str, window: &mut Window, cx: &mut Context<Form>) -> Option<List> {
    let wide: usize = of.iter().map(|choice| letters(&choice.label, usize::MAX)).sum();
    if of.len() <= BESIDE && wide <= BESIDE_LETTERS && !field.is_off {
        return None;
    }
    let labels: Vec<SharedString> = of.iter().map(|choice| choice.label.clone().into()).collect();
    let at = of.iter().position(|choice| choice.value == value);
    Some(cx.new(|cx| SelectState::new(labels, at.map(IndexPath::new), window, cx).searchable(of.len() > IN_SIGHT)))
}

/// Has the form hear what is chosen in the `list` of the field `id`.
fn hear_list(list: &List, id: String, cx: &mut Context<Form>) -> Subscription {
    cx.subscribe(list, move |form, list, _: &SelectEvent<Vec<SharedString>>, cx| {
        let at = list.read(cx).selected_index(cx).map(|at| at.row);
        let value = form.row_mut(&id).and_then(|row| match &row.field.input {
            Filling::Choice { of, .. } => of.get(at?).map(|choice| choice.value.clone()),
            _ => None,
        });
        if let Some(value) = value {
            form.choose(&id, value, cx);
        }
    })
}

/// What the element of the field `id` is known by.
fn id_of(id: &str) -> SharedString {
    format!("plugin-field-{id}").into()
}

/// What `field` is called for a screen reader.
fn name_of(field: &Field) -> SharedString {
    if field.label.is_empty() {
        field.id.clone().into()
    } else {
        spoken(field.label.clone())
    }
}

/// `number` and what it is a number of: "80%" or "1,920 px".
pub(super) fn measured(number: f64, unit: Option<&str>) -> SharedString {
    let number = format_number(number);
    match unit {
        None | Some("") => number.into(),
        Some("%") => t!("{n}%", n = number),
        // They stay together, but for a degree.
        Some(unit) if unit.starts_with('°') => format!("{number}{unit}").into(),
        Some(unit) => format!("{number}\u{A0}{unit}").into(),
    }
}

impl Row {
    /// The field, after its label that is so wide.
    fn draw(&self, label_width: Rems, t: &theme::Tokens, cx: &mut Context<Form>) -> impl IntoElement + use<> {
        let field = &self.field;
        let label = SharedString::from(field.label.clone());
        let is_switch = matches!(self.holds, Holds::Switch(_));
        let content = self.content(t, cx);
        let is_said = |words: &&String| !words.is_empty();
        let wrong = field.wrong.as_ref().filter(is_said);
        let hint = wrong.or_else(|| field.hint.as_ref().filter(is_said));
        let under = hint.map(|words| SharedString::from(words.clone()));
        let is_wrong = wrong.is_some();
        // Beside its label where there is room for both, and else under it.
        row_start()
            .flex_wrap()
            .items_start()
            .gap_x(space(3.))
            .gap_y(space(1.))
            .when(!field.label.is_empty(), |row| {
                row.child(
                    // Level with what stands beside it.
                    row_start()
                        .id(SharedString::from(format!("plugin-label-{}", field.id)))
                        .test_support()
                        .flex_shrink_0()
                        .flex_grow(1.)
                        .w(label_width)
                        .min_h(space(6.))
                        .text_start()
                        .when(field.is_off, |label| label.text_color(t.muted_foreground))
                        .when(is_switch && !field.is_off, |label| {
                            let (id, is_on) = (field.id.clone(), matches!(self.holds, Holds::Switch(true)));
                            label
                                .cursor_pointer()
                                .on_click(cx.listener(move |form, _, _, cx| form.turn(&id, !is_on, cx)))
                        })
                        // A long one goes on in the next line.
                        .child(div().min_w_0().child(isolate(label))),
                )
            })
            .child(
                col()
                    .flex_1()
                    .flex_grow(IS_ALL)
                    .min_w(space(if is_switch { 10. } else { 48. }))
                    .gap(space(1.))
                    .child(content)
                    .children(under.map(|words| {
                        let (kind, role, color) = if is_wrong {
                            ("wrong", Role::Alert, t.destructive)
                        } else {
                            ("hint", Role::Label, t.muted_foreground)
                        };
                        div()
                            .id(SharedString::from(format!("plugin-{kind}-{}", field.id)))
                            .role(role)
                            .aria_label(spoken(words.clone()))
                            .test_support()
                            .text_size(theme::size::XXS)
                            .text_color(color)
                            .text_start()
                            .child(isolate(words))
                    })),
            )
    }

    /// What is filled in.
    fn content(&self, t: &theme::Tokens, cx: &mut Context<Form>) -> AnyElement {
        let field = &self.field;
        let (id, name, is_off) = (id_of(&field.id), name_of(field), field.is_off);
        // Code reads from the left in each language.
        let code = matches!(field.input, Filling::Text { is_code: true, .. }).then(|| theme::mono_font(cx));
        match &self.holds {
            Holds::Line(input) | Holds::Secret(input) => Input::new(input)
                .small()
                .aria_label(name)
                .disabled(is_off)
                .when_some(code, |input, font| input.font_family(font).text_left())
                .into_any_element(),
            Holds::Lines(input) => Textarea::new(input)
                .aria_label(name)
                .disabled(is_off)
                .when_some(code, |input, font| input.font_family(font).text_left())
                .into_any_element(),
            Holds::Number { input, .. } => {
                let unit = match &field.input {
                    Filling::Number { unit, .. } => unit.clone(),
                    _ => None,
                };
                align_row(2.)
                    .child(
                        div()
                            .w(space(28.))
                            .child(Input::new(input).small().aria_label(name).disabled(is_off)),
                    )
                    .children(unit.map(|unit| {
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(isolate(unit))
                    }))
                    .into_any_element()
            }
            Holds::Slider(slider) => slider.clone().into_any_element(),
            Holds::Choice { list: Some(list), .. } => div()
                .w_full()
                .max_w(space(72.))
                .child(
                    Select::new(list)
                        .id(id)
                        .small()
                        .accessibility_label(name)
                        .search_placeholder(t!("Find"))
                        .menu_max_h(space(80.))
                        .disabled(is_off),
                )
                .into_any_element(),
            Holds::Choice { value, list: None } => {
                let of = match &field.input {
                    Filling::Choice { of, .. } => of.as_slice(),
                    _ => &[],
                };
                let options = of
                    .iter()
                    .map(|choice| Segment::new(choice.value.clone(), isolate(choice.label.clone())))
                    .collect();
                let (form, field) = (cx.weak_entity(), field.id.clone());
                let choose = move |value: String, _: &mut Window, cx: &mut App| {
                    form.update(cx, |form, cx| form.choose(&field, value, cx)).ok();
                };
                row_start()
                    .child(segmented_small(&id, name, value, options, choose, cx))
                    .into_any_element()
            }
            Holds::Switch(is_on) => {
                let field = field.id.clone();
                row_start()
                    .min_h(space(6.))
                    .child(
                        Switch::new(id)
                            .checked(*is_on)
                            .disabled(is_off)
                            .accessibility_label(name)
                            .on_click(cx.listener(move |form, is_on: &bool, _, cx| form.turn(&field, *is_on, cx))),
                    )
                    .into_any_element()
            }
            Holds::Color { value, mixer } => self.color(*value, mixer.as_ref().map(|(mixer, _)| mixer), t, cx),
            Holds::Later => super::draw::later(t).into_any_element(),
        }
    }

    /// A button with the `color` that is there, and under it what that is mixed with while it is open.
    fn color(&self, color: Color, mixer: Option<&Entity<Mixer>>, t: &theme::Tokens, cx: &Context<Form>) -> AnyElement {
        let field = self.field.id.clone();
        let hex = SharedString::from(color.hex());
        let dot = div()
            .flex_none()
            .size(space(4.))
            .rounded_full()
            .border_1()
            .border_color(t.foreground.opacity(0.2))
            .bg(theme::of_color(color));
        let swatch = Button::new(id_of(&field))
            .small()
            .outline()
            .disabled(self.field.is_off)
            .selected(mixer.is_some())
            .accessibility_label(t!("{name}: {color}", name = name_of(&self.field), color = hex))
            .child(row_start().gap(space(2.)).child(dot).child(hex.clone()))
            .on_click(cx.listener(move |form, _, window, cx| form.turn_mixer(&field, window, cx)));
        col()
            .align_start()
            .gap(space(2.))
            .child(swatch)
            .children(mixer.cloned())
            .into_any_element()
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let rows: Vec<_> = self.rows.iter().map(|row| row.draw(self.label, &t, cx)).collect();
        col().w_full().gap(space(2.5)).children(rows)
    }
}
