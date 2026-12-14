//! The block as it is drawn.

use super::comment::{Sending, Standing};
use super::{BOX_CONTEXT, Facts, Known, MarksBlock, PutBack, SaveComment, marks_id};
use crate::dialogs::tags::tag_color;
use crate::kit::prelude::*;
use crate::kit::{Textarea, one_line, rtl_line};
use crate::{state, t, theme};
use glint_model::marks::Home;
use gpui_kit::accesskit::Live;

/// The height of a chip, which is the tag box's: chips beside the box don't make their row any taller.
const CHIP: f32 = 6.;
/// The height of the line under the boxes. It is there also when it says nothing, so that nothing moves when it does.
const LINE: f32 = 4.;

/// What the line under the boxes says.
struct Note {
    part: &'static str,
    role: Role,
    text: SharedString,
    /// Whether a screen reader says it on its own: it is news.
    spoken: bool,
}

impl Note {
    fn new(part: &'static str, text: SharedString) -> Self {
        Self {
            part,
            role: Role::Status,
            text,
            spoken: false,
        }
    }

    fn spoken(mut self) -> Self {
        self.spoken = true;
        self
    }

    fn alert(mut self) -> Self {
        self.role = Role::Alert;
        self.spoken()
    }
}

impl MarksBlock {
    fn id(&self, part: &str) -> SharedString {
        marks_id(&self.prefix, part)
    }

    /// The label dots: one per label, ringed when it is the items' label.
    fn label_dots(&self, facts: Option<&Facts>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let labels = state::settings(cx).labels.clone();
        row_start()
            .id(self.id("labels"))
            .role(Role::Group)
            .aria_label(t!("Label"))
            .test_support()
            .flex_wrap()
            .gap(space(0.5))
            .children(labels.iter().enumerate().map(|(i, label)| {
                let on = facts.is_some_and(|facts| facts.has_label(&label.name));
                let name = label.name.clone();
                let press = label.name.clone();
                let ring = if on { t.foreground } else { t.background.opacity(0.) };
                Button::new((self.id("label"), i))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(t.background.opacity(0.))
                            .foreground(t.foreground)
                            .hover(t.accent)
                            .active(t.accent),
                    )
                    .xsmall()
                    .compact()
                    .rounded_full()
                    .role(Role::Button)
                    .toggled(on)
                    .accessibility_label(name.clone())
                    .tooltip(SharedString::from(name))
                    .on_click(cx.listener(move |this, _, window, cx| this.press_label(&press, window, cx)))
                    .child(
                        div()
                            .size(space(3.5))
                            .rounded_full()
                            .bg(theme::label_tone(label.color))
                            .border_2()
                            .border_color(ring),
                    )
            }))
    }

    fn chip(&self, at: usize, tag: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = SharedString::from(tag.to_string());
        let remove = tag.to_string();
        align_row(1.)
            .id((self.id("chip"), at))
            .role(Role::Group)
            .aria_label(name.clone())
            .test_support()
            .items_center()
            .h(space(CHIP))
            .max_w_full()
            .rounded_full()
            .border_1()
            .border_color(t.border)
            .ps(2.)
            .pe(0.5)
            .child(div().flex_none().size(space(2.)).rounded_full().bg(tag_color(tag)))
            .child(one_line((self.id("chip-name"), at), isolate(name.clone())))
            .child(
                Button::new((self.id("remove"), at))
                    .ghost()
                    .xsmall()
                    .compact()
                    .rounded_full()
                    .flex_none()
                    .icon(IconName::X)
                    .accessibility_label(t!("Remove tag {tag}", tag = name))
                    .on_click(cx.listener(move |this, _, window, cx| this.remove_tag(&remove, window, cx))),
            )
    }

    /// The tags the items share as chips, and the box to add one.
    fn tag_row(&self, facts: Option<&Facts>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tags = facts.map_or(&[][..], |facts| &facts.tags);
        let chips: Vec<_> = tags
            .iter()
            .enumerate()
            .map(|(at, tag)| self.chip(at, tag, t, cx))
            .collect();
        row_start()
            .id(self.id("tags"))
            .role(Role::Group)
            .aria_label(t!("Tags"))
            .test_support()
            .flex_wrap()
            .items_center()
            .gap(space(1.5))
            .children(chips)
            .child(div().flex_1().min_w(space(24.)).child(self.add_tag.clone()))
    }

    /// What the line under the boxes says now: what went wrong, then what goes on, then what a key does for what is
    /// typed, and else where the marks are kept.
    fn note(&self, window: &Window, cx: &App) -> Option<Note> {
        match &self.known {
            Known::Failed => return Some(Note::new("unread", t!("Couldn't read the marks")).alert()),
            Known::Slow => return Some(Note::new("reading", t!("Reading the marks…")).spoken()),
            Known::NotYet | Known::Shared(_) | Known::Before(_) => {}
        }
        match self.comment.standing(cx) {
            Standing::TooLong => return Some(Note::new("too-big", t!("A comment can be 64 KB at most")).alert()),
            Standing::Refused => {
                return Some(Note::new("not-saved", t!("Not saved. Ctrl+Enter tries again.")).alert());
            }
            Standing::Saved => return Some(Note::new("saved", t!("Saved")).spoken()),
            Standing::Typed if self.comment.has_keyboard(window, cx) => {
                return Some(Note::new("hint", t!("Ctrl+Enter saves")));
            }
            Standing::Typed | Standing::Same => {}
        }
        let add_tag = self.add_tag.read(cx);
        if add_tag.has_keyboard(window, cx) && add_tag.has_text(cx) {
            return Some(Note::new("hint", t!("Enter adds the tag")));
        }
        let kept = match self.home {
            Some(Home::Beside) => t!("Kept beside the file"),
            Some(Home::Ledger) => t!("Kept on this PC"),
            Some(Home::Stream) | None => return None,
        };
        self.known
            .facts()
            .is_some_and(|facts| facts.marked)
            .then(|| Note::new("kept", kept))
    }

    fn line(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .flex_wrap()
            .gap_x(space(2.))
            .min_h(space(LINE))
            .line_height(space(LINE))
            .children(self.note(window, cx).map(|note| {
                let said = div()
                    .id(self.id(note.part))
                    .role(note.role)
                    .aria_label(note.text.clone())
                    .when(note.spoken, |said| said.aria_live(Live::Polite))
                    .test_support()
                    .min_w_0()
                    .max_w_full();
                // What stands there until something is done about it may take a second line.
                if note.role == Role::Alert {
                    said.text_color(t.destructive).child(note.text)
                } else {
                    said.text_color(t.muted_foreground)
                        .child(one_line(self.id("line"), rtl_line(note.text)))
                }
            }))
            .when(matches!(self.known, Known::Failed), |line| {
                line.child(
                    Button::new(self.id("again"))
                        .link()
                        .xsmall()
                        .compact()
                        .h(space(LINE))
                        .label(t!("Try again"))
                        .on_click(cx.listener(|this, _, window, cx| this.read_again(window, cx))),
                )
            })
    }
}

impl Render for MarksBlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let facts = self.known.facts();
        col()
            .id(self.id("block"))
            .role(Role::Group)
            .aria_label(t!("Marks"))
            .test_support()
            .key_context(BOX_CONTEXT)
            .track_focus(&self.focus)
            .flex_none()
            .gap(space(2.))
            .border_t_1()
            .border_color(t.border)
            .px(space(4.))
            .pt(space(3.))
            .pb(space(1.))
            .text_size(theme::size::XS)
            .on_action(cx.listener(|this, _: &SaveComment, window, cx| {
                if this.comment.has_keyboard(window, cx) {
                    this.save_comment(Sending::Asked, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PutBack, window, cx| {
                this.escape(window, cx);
                // In Quick Look, the box it is in takes the keyboard back too.
                cx.propagate();
            }))
            .child(self.label_dots(facts, &t, cx))
            .child(self.tag_row(facts, &t, cx))
            .child(
                col()
                    .child(
                        Textarea::new(self.comment.input())
                            // What is typed takes the place of the comment they have, which has to be known for it.
                            .readonly(!matches!(self.known, Known::Shared(_)))
                            .aria_label(t!("Comment")),
                    )
                    .child(self.line(&t, window, cx)),
            )
    }
}
