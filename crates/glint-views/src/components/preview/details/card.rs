//! An item's details in the strip under its preview: a line of what matters most, and the rows it opens over the
//! strip.

use super::{Brief, Link, Place, Row};
use crate::clipboard::CopyButton;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, one_line, rtl_line};
use crate::{i18n, t, theme};
use gpui_kit::{ClickEvent, canvas};
use std::cell::Cell;
use std::rc::Rc;

/// The height of the line, which is the height of what the marks have in their row beside it.
const HEAD: f32 = 6.;
/// The widest the folder's name is on the line before it is cut, in spacing units.
const FOLDER_MOST: f32 = 44.;

thread_local! {
    /// How tall the rows of a photo, video or song were last drawn with everything read: the next one keeps that
    /// much room while its own rows are still being read, so the preview above doesn't jump when they arrive.
    static LAST_HEIGHT: Cell<f32> = const { Cell::new(0.) };
}

/// How far what an item says of itself has been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Nothing is read of this kind of item.
    Nothing,
    /// It is being read: its rows arrive later.
    Pending,
    /// Its rows are here.
    Done,
}

/// What a press does.
type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

fn part(prefix: &str, part: &str) -> SharedString {
    SharedString::from(format!("{prefix}-details{part}"))
}

/// The line an item's details fold to: its type, size and date, the folder it is in, and the button that opens the
/// rows over the strip. While they are open the rows say all of it, and the line is the button alone. Either way it
/// ends where its row does, so the button stays where it was pressed.
#[derive(IntoElement)]
pub struct DetailsLine {
    /// What the ids start with: the pane's line and Quick Look's can be on screen at once.
    prefix: &'static str,
    brief: Brief,
    open: bool,
    /// It has the strip to itself, where there is little room.
    alone: bool,
    /// The strip is too narrow for the folder the item is in: what is said of the item is whole instead.
    narrow: bool,
    open_location: Press,
    toggle: Press,
}

impl DetailsLine {
    /// The line that says `brief`, for rows that are `open` or not. `open_location` goes to the folder the item is
    /// in, and `toggle` opens the rows or folds them.
    pub fn new(
        prefix: &'static str,
        brief: Brief,
        open: bool,
        open_location: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            prefix,
            brief,
            open,
            alone: false,
            narrow: false,
            open_location: Rc::new(open_location),
            toggle: Rc::new(toggle),
        }
    }

    /// With the strip to itself it reads from the strip's start, and leaves out the folder the item is in.
    #[must_use]
    pub fn alone(mut self, alone: bool) -> Self {
        self.alone = alone;
        self
    }

    /// In a narrow strip it leaves out the folder the item is in and the time of day, which would cut short what is said
    /// of the item.
    #[must_use]
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// The folder the item is in, by its name: a link to it, or only words where a deleted item's may be gone.
    fn place(&self, place: &Place, t: &theme::Tokens) -> AnyElement {
        let name = one_line(part(self.prefix, "-folder-name"), isolate(place.name.clone()));
        let whole = label_and_value(&place.label, &place.path);
        if !place.link {
            return row_start()
                .id(part(self.prefix, "-folder"))
                .role(Role::Group)
                .aria_label(whole)
                .test_support()
                .flex_shrink(1.)
                .min_w_0()
                .max_w(space(FOLDER_MOST))
                .items_center()
                .gap(space(1.))
                .child(icon(IconName::Folder).size_3().flex_none())
                .child(name)
                .into_any_element();
        }
        let go = self.open_location.clone();
        Button::new(part(self.prefix, "-folder"))
            .ghost()
            .small()
            .compact()
            .role(Role::Link)
            .flex_shrink(1.)
            .min_w_0()
            .max_w(space(FOLDER_MOST))
            .text_color(t.foreground)
            .icon(IconName::Folder)
            .accessibility_label(whole)
            .tooltip(t!("Open file location"))
            .on_click(move |event, window, cx| go(event, window, cx))
            .child(name)
            .into_any_element()
    }
}

impl RenderOnce for DetailsLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme::tokens(cx);
        let open = self.open;
        let tip = if open {
            t!("Fold the details")
        } else {
            t!("Show the details")
        };
        let toggle = self.toggle.clone();
        let chevron = Button::new(part(self.prefix, "-toggle"))
            .ghost()
            .small()
            .compact()
            .flex_none()
            .text_color(t.muted_foreground)
            // The rows open over the strip, which stays where it is.
            .icon(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronUp
            })
            .accessibility_label(t!("Details"))
            .aria_expanded(open)
            .selected(open)
            .tooltip(tip)
            .on_click(move |event, window, cx| toggle(event, window, cx));
        // The words do what the button does, for the pointer. The keyboard and a screen reader have the button.
        let toggle = self.toggle.clone();
        let line = SharedString::from(self.brief.line.clone());
        let shown = if self.narrow {
            SharedString::from(self.brief.short.clone())
        } else {
            line.clone()
        };
        let hovered = t.foreground;
        let words = div()
            .id(part(self.prefix, "-brief"))
            .role(Role::Status)
            .aria_label(line.clone())
            .test_support()
            .flex_shrink(1.)
            .min_w_0()
            .cursor_pointer()
            .hover(move |words| words.text_color(hovered))
            .on_click(move |event, window, cx| toggle(event, window, cx))
            .child(one_line(part(self.prefix, "-brief-words"), rtl_line(shown)));
        let place = self.brief.place.as_ref().map(|place| self.place(place, t));
        let line = row_start()
            .id(part(self.prefix, "-line"))
            .test_support()
            // Beside the marks where there is room for both, and else on a line of its own.
            .min_w_0()
            .max_w_full()
            .items_center()
            .h(space(HEAD))
            .gap(space(1.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .children((!open).then_some(words))
            .children(place.filter(|_| !open && !self.alone && !self.narrow))
            .child(chevron);
        if self.alone {
            return line.w_full().justify_between();
        }
        // At the end of its row, also where it has a row of its own (`ms-auto`).
        if i18n::is_rtl() { line.mr_auto() } else { line.ml_auto() }
    }
}

/// An item's details as rows: its label, its value, and a button that copies the value.
#[derive(IntoElement)]
pub struct DetailsCard {
    /// What the ids start with: the pane's card and Quick Look's can be on screen at once.
    prefix: SharedString,
    rows: Vec<Row>,
    /// What the rows are together, for a screen reader.
    called: SharedString,
    /// How wide the labels' column is, in spacing units.
    labels: f32,
    reading: Reading,
    open_location: Press,
}

impl DetailsCard {
    /// The card with `rows`. `open_location` goes to the folder the item is in.
    pub fn new(
        prefix: impl Into<SharedString>,
        rows: Vec<Row>,
        reading: Reading,
        open_location: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            prefix: prefix.into(),
            rows,
            called: t!("Details"),
            labels: 24.,
            reading,
            open_location: Rc::new(open_location),
        }
    }

    /// Has it be called `called`, with a column `labels` spacing units wide for the labels.
    #[must_use]
    pub fn called(mut self, called: SharedString, labels: f32) -> Self {
        (self.called, self.labels) = (called, labels);
        self
    }

    /// The row `i`: the label, the value (a link, when it leads somewhere), and the button that copies it.
    fn row(&self, i: usize, row: &Row, t: &theme::Tokens) -> impl IntoElement + use<> {
        let id = |part: &str| (SharedString::from(format!("{}-detail{part}", self.prefix)), i);
        let Row { label, value, link, .. } = row;
        let name = label_and_value(label, value);
        let words = one_line(id("-value"), isolate(value.clone()));
        let shown = match link {
            None => words.into_any_element(),
            Some(link) => {
                let button = Button::new(id("-link"))
                    .link()
                    .compact()
                    .max_w_full()
                    .accessibility_label(name.clone())
                    // As large as the other values.
                    .child(div().min_w_0().text_size(theme::size::XS).child(words));
                match link {
                    Link::Map(address) => {
                        let address = address.clone();
                        button
                            .tooltip(t!("Show it on OpenStreetMap"))
                            .on_click(move |_, _, cx| cx.open_url(&address))
                    }
                    Link::Folder => {
                        let open = self.open_location.clone();
                        button
                            .tooltip(t!("Open file location"))
                            .on_click(move |event, window, cx| open(event, window, cx))
                    }
                }
                .into_any_element()
            }
        };
        let copied = value.clone();
        let copy = CopyButton::new(
            id("-copy"),
            t!("Copy {name}", name = label),
            t!("Couldn't copy {name}", name = label),
            move |_| copied.clone(),
        );
        let hovered = SharedString::from(format!("{}-detail-{i}", self.prefix));
        row_start()
            .id(id(""))
            .group(hovered.clone())
            .role(Role::Group)
            // A link has the row's name itself.
            .when(link.is_none(), |row| row.aria_label(name))
            .test_support()
            .items_start()
            .gap(space(3.))
            .child(
                row_start()
                    .w(space(self.labels))
                    .flex_none()
                    .text_color(t.muted_foreground)
                    .child(one_line(id("-label"), label.clone())),
            )
            // A link keeps to its words' width, at the start of the column like the other values.
            .child(row_start().flex_1().min_w_0().child(shown))
            .child(
                div()
                    .id(id("-copy-place"))
                    .flex_none()
                    // Taller than the words: it must not make the rows taller.
                    .my(space(-0.5))
                    .opacity(0.)
                    .group_hover(hovered, |s| s.opacity(1.))
                    // Never an invisible button with the keyboard on it.
                    .focus_within(|s| s.opacity(1.))
                    .child(copy.xsmall()),
            )
    }
}

impl RenderOnce for DetailsCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme::tokens(cx);
        let room = match self.reading {
            Reading::Pending => LAST_HEIGHT.get(),
            Reading::Nothing | Reading::Done => 0.,
        };
        let done = self.reading == Reading::Done;
        let measure = canvas(
            move |bounds, _, _| {
                if done {
                    LAST_HEIGHT.set(f32::from(bounds.size.height));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| self.row(i, row, t))
            .collect();
        col()
            .id(part(&self.prefix, ""))
            .role(Role::Group)
            .aria_label(self.called)
            .test_support()
            .relative()
            .w_full()
            .min_h(px(room))
            .gap(space(1.))
            .pt(space(1.5))
            .pb(space(0.5))
            .px(space(1.5))
            .text_size(theme::size::XS)
            .child(measure)
            .children(rows)
    }
}
