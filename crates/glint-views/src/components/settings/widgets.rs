//! Settings' building blocks: sections, rows, switches and segmented choices, drawn with the kit, theme tokens and
//! logical (start/end) layout.
//!
//! Every control has a role and a name, and a row with a hint gives it to the control as its description, so a
//! screen reader says "Show hidden items, on. Files and folders Windows marks as hidden".

use crate::kit::prelude::*;
use crate::theme;
use std::cell::Cell;
use std::rc::Rc;

/// What a control does when changed, with the window and app it is changed in.
pub type OnChange<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// A name for an element: `settings-theme-0`.
#[must_use]
pub fn id(parts: &[&str]) -> SharedString {
    SharedString::from(parts.join("-"))
}

// Rows are built by free functions that the pages call with only the theme, so the view that marks one can't hand it
// its state. Both are read and written on the UI thread only.
thread_local! {
    /// The label of the row search opened, marked for a moment ([`mark`]).
    static MARKED: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
    /// Where the marked row was drawn last, for Settings to scroll it into view.
    static MARKED_AT: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// The title over the page on screen ([`on_page`]).
    static PAGE: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

/// Says what title the page on screen has: a section called the same has no title of its own.
pub fn on_page(title: Option<SharedString>) {
    PAGE.with(|page| *page.borrow_mut() = title);
}

/// Marks the row drawn with `label` (search opened its page), or takes the mark off.
pub fn mark(label: Option<SharedString>) {
    MARKED.with(|marked| *marked.borrow_mut() = label);
    MARKED_AT.with(|at| at.set(None));
}

/// Where the marked row was drawn last, if it was.
pub fn marked_at() -> Option<Bounds<Pixels>> {
    MARKED_AT.with(Cell::get)
}

fn marked(label: &str) -> bool {
    MARKED.with(|marked| marked.borrow().as_deref() == Some(label))
}

/// A row's mark: a soft wash of the accent, and a probe that says where the row is. The row is `relative`, for the probe
/// to cover it.
pub fn with_mark<E: Styled + ParentElement>(row: E, label: &str, t: &theme::Tokens) -> E {
    if !marked(label) {
        return row;
    }
    row.bg(t.primary.opacity(0.10)).child(
        canvas(
            |bounds, _, _| MARKED_AT.with(|at| at.set(Some(bounds))),
            |_, (), _, _| {},
        )
        .absolute()
        .size_full(),
    )
}

/// The least height of a settings row: the same for a switch, a button and a select, so the pages' rows line up.
const ROW_MIN: Rems = space_rows(13.);
/// A hint is no wider than this, or its lines are too long to read.
const HINT_MOST: Rems = rems(32.);

/// [`space`] as a constant.
const fn space_rows(n: f32) -> Rems {
    rems(n * 0.25)
}

/// Rows on a card, a line between them that starts where their text does.
#[must_use]
pub fn card(rows: Vec<AnyElement>, t: &theme::Tokens) -> Div {
    col()
        .w_full()
        .rounded(theme::size::RADIUS_LG)
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .overflow_hidden()
        .children(divided(rows, t))
}

/// `rows` with the line a card has between them.
pub fn divided(rows: Vec<AnyElement>, t: &theme::Tokens) -> impl Iterator<Item = Div> + use<> {
    let line = t.border;
    rows.into_iter().enumerate().map(move |(i, row)| {
        div()
            .when(i > 0, |this| this.child(div().mx(space(4.)).h(px(1.)).bg(line)))
            .child(row)
    })
}

/// The title over a card, with a `sign` before it if it has one and what can be done about all of it at the other end. It
/// starts where the card's edge is, so a page's sections line up under one another.
#[must_use]
pub fn title_row(
    title: SharedString,
    sign: Option<IconName>,
    action: Option<AnyElement>,
    t: &theme::Tokens,
) -> impl IntoElement + use<> {
    with_mark(row_start().relative().min_h(space(7.)).mb(space(1.5)), &title, t)
        .gap(space(2.))
        .children(sign.map(|sign| icon(sign).size_4().flex_none().text_color(t.muted_foreground)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme::size::SM)
                .font_weight(FontWeight::SEMIBOLD)
                .text_start()
                .child(title),
        )
        .children(action)
}

/// A section: its title (and an optional action at the other end of it) over a card of rows. The one that is what its page
/// is about has no title: the page says it. `slot` names it for the section list and for scrolling to it
/// (`settings-about`).
#[must_use]
pub fn section(
    slot: &str,
    title: SharedString,
    action: Option<AnyElement>,
    children: Vec<AnyElement>,
    t: &theme::Tokens,
) -> AnyElement {
    let is_the_pages = PAGE.with(|page| page.borrow().as_ref() == Some(&title));
    let titled = !is_the_pages || action.is_some();
    col()
        .id(id(&["settings", slot]))
        .role(Role::Group)
        .aria_label(title.clone())
        .test_support()
        .w_full()
        .when(titled, |section| section.child(title_row(title, None, action, t)))
        .child(card(children, t))
        .into_any_element()
}

/// A label with a hint under it, the way every row starts.
fn label_block(label: SharedString, hint: Option<SharedString>, muted: bool, t: &theme::Tokens) -> Div {
    col()
        .min_w_0()
        .align_start()
        .child(
            div()
                .text_size(theme::size::SM)
                .text_start()
                .when(muted, |this| this.text_color(t.muted_foreground))
                .child(label),
        )
        .children(hint.map(|hint| {
            div()
                .mt(space(0.5))
                .max_w(HINT_MOST)
                .text_size(theme::size::XS)
                .text_start()
                .text_color(t.muted_foreground)
                .child(hint)
        }))
}

/// A label and hint at the start, and what is chosen at the end; in a narrow window the choice wraps under the
/// label rather than squeezing it (`Row`).
pub fn setting_row(
    label: SharedString,
    hint: Option<SharedString>,
    controls: Vec<AnyElement>,
    t: &theme::Tokens,
) -> AnyElement {
    let row = row_start()
        .id(id(&["settings-row", &label]))
        .role(Role::Group)
        .aria_label(label.clone())
        .when_some(hint.clone(), StatefulInteractiveElement::aria_description)
        .test_support()
        .relative()
        .flex_wrap()
        .justify_between()
        .gap_x(space(6.))
        .gap_y(space(2.))
        .px(space(4.))
        .py(space(3.))
        // Every row is as tall as one with a button in it, and its label and controls share a centre line.
        .min_h(ROW_MIN)
        .items_center();
    with_mark(row, &label, t)
        .child(label_block(label, hint, false, t).flex_1().min_w(space(48.)))
        .child(
            row_start()
                .flex_none()
                .max_w_full()
                .flex_wrap()
                .gap(space(1.5))
                .children(controls),
        )
        .into_any_element()
}

/// A label and hint over controls that need the row's whole width.
pub fn stacked_row(
    label: SharedString,
    hint: Option<SharedString>,
    controls: AnyElement,
    t: &theme::Tokens,
) -> AnyElement {
    let row = col()
        .id(id(&["settings-row", &label]))
        .role(Role::Group)
        .aria_label(label.clone())
        .when_some(hint.clone(), StatefulInteractiveElement::aria_description)
        .test_support()
        .relative()
        .gap(space(3.))
        .px(space(4.))
        .py(space(3.));
    with_mark(row, &label, t)
        .child(label_block(label, hint, false, t))
        .child(controls)
        .into_any_element()
}

/// The sign at the end of a line that opens something.
#[must_use]
pub fn leads_on(t: &theme::Tokens) -> impl IntoElement + use<> {
    let sign = if crate::i18n::is_rtl() {
        IconName::ChevronLeft
    } else {
        IconName::ChevronRight
    };
    icon(sign).size_4().flex_none().text_color(t.muted_foreground)
}

/// A paragraph of fine print inside a card.
pub fn note(text: impl Into<SharedString>, t: &theme::Tokens) -> Div {
    div()
        .px(space(4.))
        .py(space(3.))
        .text_size(theme::size::XS)
        .text_start()
        .text_color(t.muted_foreground)
        .child(text.into())
}

/// A labelled on/off row; the label toggles it too.
pub fn switch_row(
    slot: &str,
    label: SharedString,
    hint: Option<SharedString>,
    checked: bool,
    disabled: bool,
    on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    t: &theme::Tokens,
) -> Div {
    let on_change: OnChange<bool> = Rc::new(on_change);
    let toggled = on_change.clone();
    let switch_id = id(&["settings-switch", slot]);
    let switch = Switch::new(switch_id)
        .checked(checked)
        .disabled(disabled)
        .accessibility_label(label.clone())
        .on_click(move |value, window, cx| on_change(*value, window, cx));
    let marked_label = label.clone();
    let text = label_block(label, hint, disabled, t)
        .id(id(&["settings-label", slot]))
        .test_support()
        .flex_1()
        .when(!disabled, Styled::cursor_pointer)
        .on_click(move |_, window, cx| {
            if !disabled {
                toggled(!checked, window, cx);
            }
        });
    let row = row_start()
        .relative()
        .justify_between()
        .gap(space(6.))
        .px(space(4.))
        .py(space(3.))
        .min_h(ROW_MIN)
        .items_center();
    with_mark(row, &marked_label, t)
        .child(text)
        .child(div().flex_none().child(switch))
}

/// A small outlined button, with an icon when it has one.
#[must_use]
pub fn button(slot: &str, label: SharedString, icon_name: Option<IconName>) -> Button {
    let button = Button::new(id(&["settings-button", slot]))
        .label(label)
        .outline()
        .small();
    match icon_name {
        Some(name) => button.icon(name),
        None => button,
    }
}

/// A small filled (primary) button.
#[must_use]
pub fn primary_button(slot: &str, label: SharedString, icon_name: Option<IconName>) -> Button {
    let button = Button::new(id(&["settings-button", slot]))
        .label(label)
        .primary()
        .small();
    match icon_name {
        Some(name) => button.icon(name),
        None => button,
    }
}

/// A small button without a border (Remove, Undo).
#[must_use]
pub fn quiet_button(slot: &str, label: SharedString) -> Button {
    Button::new(id(&["settings-button", slot])).label(label).ghost().small()
}

/// A small icon without a border, named in its tooltip and for a screen reader.
#[must_use]
pub fn icon_button(slot: &str, sign: IconName, name: SharedString) -> Button {
    Button::new(id(&["settings-button", slot]))
        .ghost()
        .small()
        .icon(sign)
        .tooltip(name.clone())
        .accessibility_label(name)
}

/// Why what is typed in a box can't be kept, under it.
#[must_use]
pub fn refusal(slot: &[&str], words: SharedString, t: &theme::Tokens) -> AnyElement {
    div()
        .id(id(slot))
        .role(Role::Alert)
        .aria_label(words.clone())
        .test_support()
        .text_size(theme::size::XS)
        .text_start()
        .text_color(t.destructive)
        .child(words)
        .into_any_element()
}

/// A row of options of which one is chosen, in one trough with the chosen one raised out of it. `name` is what the choice
/// is called for a screen reader; each option is a radio button that says whether it is the chosen one.
pub fn segmented<T: PartialEq + Clone + 'static>(
    slot: &str,
    name: SharedString,
    current: &T,
    options: Vec<(T, SharedString)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let options = options
        .into_iter()
        .map(|(option, label)| (option, label, None))
        .collect();
    segmented_colors(slot, name, current, options, on_change, cx)
}

/// [`segmented`] for options that can each have a color, shown as a dot before the name.
pub fn segmented_colors<T: PartialEq + Clone + 'static>(
    slot: &str,
    name: SharedString,
    current: &T,
    options: Vec<(T, SharedString, Option<Hsla>)>,
    on_change: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let t = theme::tokens(cx);
    let on_change: OnChange<T> = Rc::new(on_change);
    // What stands out of the trough: white in the light, lighter than the card in the dark.
    let raised = if t.dark {
        t.foreground.opacity(0.16)
    } else {
        t.background
    };
    let (over, ring) = (t.foreground, t.ring);
    row_start()
        .id(id(&["settings-choice", slot]))
        .role(Role::RadioGroup)
        .aria_label(name)
        .test_support()
        // Many choices take a second line where one has no room for them.
        .flex_wrap()
        .p(px(2.))
        .gap(px(2.))
        .rounded(theme::size::RADIUS_LG)
        .bg(t.foreground.opacity(0.06))
        .children(options.into_iter().enumerate().map(|(i, (option, label, color))| {
            let chosen = &option == current;
            let on_change = on_change.clone();
            row_start()
                .id(id(&["settings-choice", slot, &i.to_string()]))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .flex_none()
                .justify_center()
                .gap(space(1.5))
                .h(space(6.))
                .px(space(2.5))
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(transparent_black())
                .text_size(theme::size::XS)
                .cursor_pointer()
                .map(|option| {
                    if chosen {
                        option
                            .bg(raised)
                            .text_color(over)
                            .font_weight(FontWeight::MEDIUM)
                            .shadow(theme::elevation::raised(cx))
                    } else {
                        option
                            .text_color(t.muted_foreground)
                            .hover(move |style| style.text_color(over))
                    }
                })
                .focus_visible(move |style| style.border_color(ring))
                .on_click(move |_, window, cx| on_change(option.clone(), window, cx))
                .children(color.map(|color| div().flex_none().size(space(2.5)).rounded_full().bg(color)))
                .child(label)
        }))
        .into_any_element()
}

/// A chip: a pattern or a name with a cross that takes it out (`PatternEditor`'s chips).
pub fn chip(
    slot: &str,
    text: SharedString,
    remove_label: SharedString,
    mono: SharedString,
    on_remove: impl Fn(&mut Window, &mut App) + 'static,
    t: &theme::Tokens,
) -> Div {
    row_start()
        .gap(space(1.))
        .py(space(0.5))
        .ps(2.)
        .pe(0.5)
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(t.border)
        .bg(t.background)
        .text_size(theme::size::XS)
        .font_family(mono)
        .child(text)
        .child(
            Button::new(id(&["settings-chip", slot]))
                .ghost()
                .xsmall()
                .icon(IconName::X)
                .accessibility_label(remove_label)
                .on_click(move |_, window, cx| on_remove(window, cx)),
        )
}

/// Says something went well: a title, and a line under it when there's more to say.
pub fn good(window: &mut Window, cx: &mut App, title: SharedString, description: Option<SharedString>) {
    let note = Notification::success(description.unwrap_or_default()).title(title);
    window.push_notification(note, cx);
}

/// Says something failed, and why.
pub fn bad(window: &mut Window, cx: &mut App, title: SharedString, reason: impl Into<SharedString>) {
    window.push_notification(Notification::error(reason).title(title), cx);
}

/// A switch's handler that changes the view it was made in: `toggler(cx, |this, on, window, cx| ..)`.
pub fn toggler<V: 'static>(
    cx: &Context<V>,
    change: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    let this = cx.weak_entity();
    move |on, window, cx| {
        this.update(cx, |this, cx| change(this, on, window, cx)).ok();
    }
}

/// What a row is called: its element name, its label and the hint under it.
pub struct Named {
    pub slot: String,
    pub label: SharedString,
    pub hint: Option<SharedString>,
}

/// A row's name, label and hint together (they travel as one).
#[must_use]
pub fn named(slot: &str, label: SharedString, hint: Option<SharedString>) -> Named {
    Named {
        slot: slot.to_string(),
        label,
        hint,
    }
}
