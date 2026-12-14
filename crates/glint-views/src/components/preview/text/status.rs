//! The quiet line under a text: how much of it is shown, what it is highlighted as, what it was read as, and how its
//! lines end.

use super::TextPreview;
use super::convert::{can_convert_to_utf8, convert_to_utf8};
use super::encodings::{ENCODINGS, encoding};
use super::languages::{LANGUAGES, Language};
use crate::components::menus::{Entry, Node, Opens};
use crate::components::preview::more;
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::theme::{Tokens, Tone};
use crate::{t, theme};
use glint_model::format::{plural, plural_sentence};
use glint_model::lines::LineEnds;

/// The line's menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Language,
    Encoding,
}

/// What a row of them does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// Highlights the text as this language. None: as plain text.
    Highlight(Option<&'static Language>),
    /// Reads the file in the encoding with this label.
    ReadAs(&'static str),
    /// Rewrites the file as UTF-8.
    Convert,
}

/// A row that is on or off.
fn choice(name: SharedString, row: Row, on: bool) -> Node {
    // The check stands where the others' icons do.
    let mut entry = Entry::pick(name, IconName::Check, row).checked(on);
    entry.icon = None;
    entry.node()
}

/// A button of the line.
fn quiet(id: &'static str, label: SharedString, t: &Tokens) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .label(label)
        .text_color(t.muted_foreground)
}

/// A word of the line that can't be pressed, and what a screen reader says for it.
fn word(
    id: &'static str,
    role: Role,
    shown: impl Into<SharedString>,
    said: SharedString,
) -> impl StatefulInteractiveElement + IntoElement {
    div()
        .id(id)
        .role(role)
        .aria_label(said)
        .test_support()
        .px(space(1.))
        .child(shown.into())
}

impl TextPreview {
    /// The languages it can be highlighted as.
    fn language_rows(&self) -> Vec<Node> {
        let plain = choice(t!("Plain text"), Row::Highlight(None), self.language.is_none());
        let languages = LANGUAGES.iter().map(|language| {
            let on = self.language == Some(language);
            choice(language.name.into(), Row::Highlight(Some(language)), on)
        });
        [plain, Node::Separator].into_iter().chain(languages).collect()
    }

    /// Convert to UTF-8, for a file that isn't, and the encodings it can be read in.
    fn encoding_rows(&self) -> Vec<Node> {
        let label = self.start.read_as.as_ref().map(|read| read.label.as_str());
        let convert = can_convert_to_utf8(&self.entry, label).then(|| {
            let convert = Entry::pick(t!("Convert to UTF-8"), IconName::FileCheck, Row::Convert);
            [convert.node(), Node::Separator]
        });
        let label = label.unwrap_or("UTF-8");
        let encodings = ENCODINGS.iter().map(|encoding| {
            let on = encoding.label.eq_ignore_ascii_case(label);
            choice(encoding.full_name(), Row::ReadAs(encoding.label), on)
        });
        let read_as = [Node::Heading(t!("Read as"))];
        convert.into_iter().flatten().chain(read_as).chain(encodings).collect()
    }

    /// Opens one of the line's menus over the button that was pressed.
    fn open_menu(&mut self, menu: Menu, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, name) = match menu {
            Menu::Language => (self.language_rows(), t!("Language")),
            Menu::Encoding => (self.encoding_rows(), t!("Text encoding")),
        };
        let heard = |this: &mut Self, row: Option<Row>, window: &mut Window, cx: &mut Context<Self>| {
            this.menu = None;
            match row {
                Some(Row::Highlight(language)) => this.highlight(language, cx),
                Some(Row::ReadAs(label)) => this.read_as(Some(label), window, cx),
                Some(Row::Convert) => this.convert(window, cx),
                None => {}
            }
            cx.notify();
        };
        let open = more::open(rows, name, more::above(event), Opens::Up, window, cx, heard);
        self.menu = open.map(|open| (menu, open));
        cx.notify();
    }

    /// Rewrites the file as UTF-8 and reads it again.
    pub(super) fn convert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read_as = self.start.read_as.as_ref().map(|read| read.label.clone());
        let converting = convert_to_utf8(vec![self.path()], read_as, window, cx);
        self.convert.hold(cx.spawn_in(window, async move |this, cx| {
            if converting.await {
                this.update_in(cx, |this, window, cx| this.read_as(None, window, cx))
                    .ok();
            }
        }));
    }

    /// The button that opens `menu`.
    fn menu_button(
        &self,
        menu: Menu,
        id: &'static str,
        label: SharedString,
        hint: SharedString,
        cx: &mut Context<Self>,
    ) -> Button {
        let open = self.menu.as_ref().is_some_and(|(open, _)| *open == menu);
        quiet(id, label, theme::tokens(cx))
            .tooltip(hint)
            .selected(open)
            .aria_expanded(open)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.open_menu(menu, event, window, cx);
            }))
    }

    /// How much of the file is shown, and what shows more of it.
    fn how_much(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line_box = self.line_box(cx);
        let t = theme::tokens(cx);
        let row = row_start().flex_wrap().items_center();
        let row = if let Some(line_box) = line_box {
            row.child(line_box)
        } else {
            let count = self.start.count;
            let lines = if self.start.more {
                plural_sentence(count, "First line", "First {n} lines", &[])
            } else {
                plural(count, "line")
            };
            let count = quiet("text-lines", rtl_line(lines.clone()), t)
                .accessibility_label(lines)
                .tooltip(t!("Go to line (Ctrl+G)"))
                .on_click(cx.listener(|this, _, window, cx| this.ask_line(window, cx)));
            row.child(count)
        };
        let further = self.start.further().map(|_| {
            quiet("text-more", t!("Show more"), t)
                .track_focus(&self.more_button)
                .on_click(cx.listener(|this, _, window, cx| this.show_more(window, cx)))
        });
        let rest = (further.is_none() && self.start.is_part()).then(|| {
            let rest = t!("Open it to see the rest");
            word("text-rest", Role::Label, rest.clone(), rest)
        });
        let reading = self.reads_slowly().then(|| {
            let reading = t!("Reading…");
            word("text-reading", Role::Status, reading.clone(), reading)
        });
        row.children(further).children(rest).children(reading)
    }

    /// What the text is taken for: its language, its encoding and its line endings.
    fn taken_for(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (language, hint) = match self.language {
            Some(language) => (
                language.name.into(),
                t!("Highlighted as {language}: choose another", language = language.name),
            ),
            None => (t!("Plain text"), t!("Not highlighted: choose a language")),
        };
        let language = self.menu_button(Menu::Language, "text-language", language, hint, cx);

        let read_as = self.start.read_as.as_ref();
        let label = read_as.map_or("UTF-8", |read| &read.label);
        let (name, full_name) = match encoding(label) {
            Some(encoding) => (encoding.name.into(), encoding.full_name()),
            None => (SharedString::from(label.to_owned()), label.to_owned().into()),
        };
        let guessed = read_as.is_some_and(|read| read.guessed);
        let hint = if guessed {
            t!("Detected as {name}: choose another", name = full_name)
        } else {
            t!("Read as {name}: choose another", name = full_name)
        };
        let dark = theme::tokens(cx).dark;
        let encoding = self
            .menu_button(Menu::Encoding, "text-encoding", name, hint, cx)
            // A guess can be wrong, which shows in the text.
            .when(guessed, |button| button.text_color(Tone::Amber.bar_text(dark)));

        let ends = self.start.ends.map(|ends| {
            let (short, said) = match ends {
                LineEnds::Lf => ("LF", t!("Unix line endings (LF)")),
                LineEnds::CrLf => ("CRLF", t!("Windows line endings (CRLF)")),
                LineEnds::Cr => ("CR", t!("Old Mac line endings (CR)")),
                LineEnds::Mixed => ("CRLF + LF", t!("Both Windows and Unix line endings (CRLF and LF)")),
            };
            word("text-line-ends", Role::Label, short, said.clone())
                .tooltip(move |window, cx| tooltip(said.clone(), window, cx))
        });
        row_start()
            .flex_wrap()
            .items_center()
            .child(language)
            .child(encoding)
            .children(ends)
    }

    /// The line.
    pub(super) fn status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let line = row_start()
            .id("text-status")
            .test_support()
            .flex_none()
            .flex_wrap()
            .items_center()
            .justify_between()
            .min_h(space(7.))
            .px(space(1.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground);
        line.child(self.how_much(cx)).child(self.taken_for(cx))
    }
}
