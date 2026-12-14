//! The card of an item's details, drawn under its preview.

use super::{Link, Row};
use crate::clipboard::CopyButton;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, one_line};
use crate::{t, theme};
use gpui_kit::{ClickEvent, canvas};
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    /// How tall the details of a photo, video or song were last drawn with everything read: the next one keeps
    /// that much room while its own rows are still being read, so the preview above doesn't jump when they arrive.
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

/// What a press of a link does.
type Press = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// An item's details, a row each, with a button to copy each value.
#[derive(IntoElement)]
pub struct DetailsCard {
    /// What the ids start with: the pane's card and Quick Look's can be on screen at once.
    prefix: &'static str,
    rows: Vec<Row>,
    reading: Reading,
    open_location: Press,
}

impl DetailsCard {
    /// The card with `rows`. `open_location` goes to the folder the item is in.
    pub fn new(
        prefix: &'static str,
        rows: Vec<Row>,
        reading: Reading,
        open_location: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            prefix,
            rows,
            reading,
            open_location: Rc::new(open_location),
        }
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
                    .child(words);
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
                div()
                    .w(space(24.))
                    .flex_none()
                    .truncate()
                    .text_color(t.muted_foreground)
                    .child(label.clone()),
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
                    .in_focus(|s| s.opacity(1.))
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
            .map(|(i, row)| self.row(i, row, &t))
            .collect();
        col()
            .id(format!("{}-details", self.prefix))
            .relative()
            .min_h(px(room))
            .role(Role::Group)
            .aria_label(t!("Details"))
            .test_support()
            .flex_none()
            .gap(space(1.))
            .border_t_1()
            .border_color(t.border)
            .px(space(4.))
            .py(space(3.))
            .text_size(theme::size::XS)
            .child(measure)
            .children(rows)
    }
}
