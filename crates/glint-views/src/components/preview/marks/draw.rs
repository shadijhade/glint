//! The block as it is drawn: one row of small things that wraps, and under it the comment.

use super::comment::{Sending, Standing};
use super::{BOX_CONTEXT, Facts, Known, MarksBlock, PutBack, SaveComment, marks_id};
use crate::components::mark_sign::{has_ribbons, mark_sign, ribbon};
use crate::dialogs::tags::tag_color;
use crate::kit::prelude::*;
use crate::kit::{Textarea, label_and_value, one_line, rtl_line};
use crate::{state, t, theme};
use glint_model::marks::{Home, Label, comment_brief};
use gpui_kit::accesskit::Live;

/// The height of what is in the row and of the comment's line: a chip, a button, the tag box.
const CHIP: f32 = 6.;
/// The height of what the block says in words. Under the comment's box a line of it is there while the box is, also
/// when it says nothing, so that nothing moves when it does.
const LINE: f32 = 4.;
/// The width of the box that adds a tag.
const TAG_BOX: f32 = 40.;
/// How much stronger a label's wash is under the pointer, and while its dots are out.
const HELD: f32 = 1.6;
/// The width of the glyph of a small button, which a label's mark has in its chip too: the chip of a label and the
/// button of none start their words at the same place.
const GLYPH: f32 = 3.5;

/// What the block says in words.
struct Note {
    part: &'static str,
    role: Role,
    text: SharedString,
    /// Whether a screen reader says it on its own: it is news.
    spoken: bool,
    /// It is about what is typed in the comment's box, and is said where the comment is.
    of_comment: bool,
    /// Only its place is kept, for when there is something to say.
    unseen: bool,
}

impl Note {
    fn new(part: &'static str, text: SharedString) -> Self {
        Self {
            part,
            role: Role::Status,
            text,
            spoken: false,
            of_comment: false,
            unseen: false,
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

    fn of_comment(mut self) -> Self {
        self.of_comment = true;
        self
    }

    fn seen(mut self, seen: bool) -> Self {
        self.unseen = !seen;
        self
    }
}

/// The color a label is drawn in and the wash that color makes, with the labels this PC has. A label it lacks is
/// drawn in the color its name has as a tag, as the list draws it.
fn label_look(labels: &[Label], name: &str) -> (Hsla, Hsla) {
    if let Some(label) = labels.iter().find(|label| label.name.eq_ignore_ascii_case(name)) {
        return (theme::label_tone(label.color), theme::label_wash(label.color));
    }
    let tone = tag_color(name);
    let wash = Hsla {
        a: theme::label_wash(0).a,
        ..tone
    };
    (tone, wash)
}

/// `word` on one line, as wide as the widest of `others` is: their widths, with no height and nothing drawn.
fn as_wide_as(word: impl IntoElement, others: Vec<SharedString>) -> Div {
    let widths = others
        .into_iter()
        .map(|other| div().h_0().overflow_hidden().invisible().child(other));
    col().min_w_0().text_start().child(word).children(widths)
}

impl MarksBlock {
    fn id(&self, part: &str) -> SharedString {
        marks_id(&self.prefix, part)
    }

    /// A quiet button of the row, with nothing on it yet.
    fn bare(&self, part: &str, t: &theme::Tokens) -> Button {
        Button::new(self.id(part))
            .ghost()
            .small()
            .compact()
            .rounded_full()
            .max_w_full()
            .text_color(t.muted_foreground)
    }

    /// A quiet button of the row: a glyph, and its word while the items have no marks at all. A word too long for a
    /// narrow pane (Russian's for a comment) ends in an ellipsis rather than stick out of it.
    fn quiet(&self, part: &str, glyph: IconName, word: SharedString, wordy: bool, t: &theme::Tokens) -> Button {
        self.bare(part, t).icon(glyph).when(wordy, |button| button.label(word))
    }

    /// The items' label as a chip in its color, or an empty sign where they share none. Pressed, it brings the labels' signs
    /// out, or folds them away, for every item.
    fn label_button(
        &self,
        facts: Option<&Facts>,
        wordy: bool,
        out: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tip = if out {
            t!("Fold the labels")
        } else {
            t!("Show the labels")
        };
        let toggle = cx.listener(move |_, _, _, cx| {
            state::update(cx, |settings| settings.strip.labels_open = !out);
            cx.notify();
        });
        // While the dots are out the button is as wide for one label as for another, and for none: a press on a
        // dot, which changes the label, moves no dot from under the pointer.
        let none = t!("Label");
        let others = if out {
            let labels = &state::settings(cx).labels;
            let names = labels.iter().map(|label| SharedString::from(label.name.clone()));
            names.chain([none.clone()]).collect()
        } else {
            Vec::new()
        };
        let in_glyph = |sign: Div| div().flex().flex_none().w(space(GLYPH)).justify_center().child(sign);
        let Some(name) = facts.and_then(|facts| facts.label.clone()) else {
            let button = self.bare("label-chip", t);
            let button = if has_ribbons(cx) {
                button.child(in_glyph(ribbon(space(2.), None, Some(t.muted_foreground))))
            } else {
                button.icon(IconName::Circle)
            };
            return button
                .when(wordy || out, |button| button.child(as_wide_as(none, others)))
                .accessibility_label(t!("No label"))
                .aria_expanded(out)
                .selected(out)
                .tooltip(tip)
                .on_click(toggle)
                .into_any_element();
        };
        let (tone, wash) = label_look(&state::settings(cx).labels, &name);
        let held = Hsla {
            a: (wash.a * HELD).min(1.),
            ..wash
        };
        let name = SharedString::from(name);
        let mark = in_glyph(mark_sign(tone, space(2.), cx));
        Button::new(self.id("label-chip"))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(wash)
                    .foreground(t.foreground)
                    .hover(held)
                    .active(held),
            )
            .small()
            .compact()
            .rounded_full()
            .max_w_full()
            // The kit draws a custom button's color at a fifth of its strength, which a wash is too faint for.
            .bg(if out { held } else { wash })
            .accessibility_label(t!("Label: {name}", name = name.clone()))
            .aria_expanded(out)
            .selected(out)
            .tooltip(tip)
            .on_click(toggle)
            .child(mark)
            .child(as_wide_as(one_line(self.id("label-name"), isolate(name)), others))
            .into_any_element()
    }

    /// The labels' signs: one per label, ringed when it is the items' label.
    fn label_dots(&self, facts: Option<&Facts>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let labels = state::settings(cx).labels.clone();
        row_start()
            .id(self.id("labels"))
            .role(Role::Group)
            .aria_label(t!("Label"))
            .test_support()
            .flex_wrap()
            .max_w_full()
            .gap(space(0.5))
            .children(labels.iter().enumerate().map(|(i, label)| {
                let on = facts.is_some_and(|facts| facts.has_label(&label.name));
                let name = label.name.clone();
                let press = label.name.clone();
                let tone = theme::label_tone(label.color);
                let sign = if has_ribbons(cx) {
                    ribbon(space(3.5), Some(tone), on.then_some(t.foreground))
                } else {
                    let ring = if on { t.foreground } else { t.background.opacity(0.) };
                    let dot = div().size(space(3.5)).rounded_full().bg(tone);
                    dot.border_2().border_color(ring)
                };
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
                    .on_click(cx.listener(move |this, _, window, cx| this.press_label(Some(&press), window, cx)))
                    .child(sign)
            }))
    }

    fn chip(&self, at: usize, tag: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = SharedString::from(tag.to_string());
        let remove = tag.to_string();
        align_row(1.)
            .id((self.id("chip"), at))
            .role(Role::Group)
            // The row says what its other parts are; a chip says it of itself.
            .aria_label(label_and_value(&t!("Tag"), &name))
            .test_support()
            .items_center()
            .h(space(CHIP))
            .max_w_full()
            .rounded_full()
            .border_1()
            .border_color(t.stroke)
            .ps(2.)
            .pe(0.5)
            .child(mark_sign(tag_color(tag), space(2.), cx))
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

    /// The box that adds a tag while it is in use, and else the button that brings it out.
    fn tag_adder(&self, wordy: bool, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.add_tag.read(cx).is_out(window, cx) {
            return div()
                .flex_none()
                .w(space(TAG_BOX))
                .max_w_full()
                .child(self.add_tag.clone())
                .into_any_element();
        }
        self.quiet("add-tag", IconName::Plus, t!("Tag"), wordy, t)
            .accessibility_label(t!("Add a tag"))
            .tooltip(t!("Add a tag"))
            .track_focus(&self.tag_button)
            .on_click(cx.listener(|this, _, window, cx| {
                this.add_tag.update(cx, |add_tag, cx| add_tag.take_keyboard(window, cx));
            }))
            .into_any_element()
    }

    /// What was changed here last, which a screen reader says as it comes. The others see the marks.
    fn news(&self) -> Option<impl IntoElement + use<>> {
        let (nth, said) = self.news.clone()?;
        let news = div()
            .id((self.id("news"), nth))
            .role(Role::Status)
            .aria_label(said)
            .aria_live(Live::Polite)
            .test_support();
        Some(news.absolute().size(px(1.)))
    }

    /// Whether the comment's box is drawn: it has the keyboard, or holds what the items don't have and couldn't be
    /// sent to them.
    fn writes(&self, window: &Window, cx: &App) -> bool {
        self.comment.has_keyboard(window, cx)
            || matches!(
                self.comment.standing(cx),
                Standing::Typed | Standing::TooLong | Standing::Refused
            )
    }

    /// The button that brings the comment's box out, for items with no comment to show on a line.
    fn comment_button(&self, wordy: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.quiet("add-comment", IconName::MessageSquare, t!("Comment"), wordy, t)
            .accessibility_label(t!("Add a comment"))
            .tooltip(t!("Add a comment"))
            .track_focus(&self.comment_button)
            .on_click(cx.listener(|this, _, window, cx| this.write_comment(window, cx)))
    }

    /// What the comment's line says: what its box holds, which is the comment the items have or will have in a
    /// moment, or that they have several. Whether it is a comment comes with it.
    fn comment_said(&self, facts: &Facts, cx: &App) -> Option<(SharedString, bool)> {
        let held = self.comment.input().read(cx).value();
        let held = held.trim();
        if !held.is_empty() {
            Some((comment_brief(held).into_owned().into(), true))
        } else if facts.mixed {
            Some((t!("Several comments"), false))
        } else {
            None
        }
    }

    /// The comment on one line, with what there is to say of it at its end. Pressed, it brings the box out.
    fn comment_line(
        &self,
        (said, real): (SharedString, bool),
        note: Option<&Note>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (hovered, pressed) = (t.accent, t.pressed);
        row_start()
            .id(self.id("comment-line"))
            .role(Role::Button)
            .aria_label(label_and_value(&t!("Comment"), &said))
            .test_support()
            .track_focus(&self.comment_button)
            .w_full()
            .min_w_0()
            .items_center()
            .gap(space(1.5))
            .h(space(CHIP))
            .px(space(1.5))
            .rounded(theme::size::RADIUS_SM)
            .cursor_pointer()
            .text_color(if real { t.foreground } else { t.muted_foreground })
            .hover(move |line| line.bg(hovered))
            .active(move |line| line.bg(pressed))
            .focus_visible(move |line| line.bg(hovered))
            .on_click(cx.listener(|this, _, window, cx| this.write_comment(window, cx)))
            .child(
                icon(IconName::MessageSquare)
                    .size_3()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div()
                    .id(self.id("comment-said"))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(self.id("comment-words"), isolate(said))),
            )
            .children(note.map(|note| self.said(note, t, cx)).unwrap_or_default())
    }

    /// What the block says now: what went wrong, then what goes on, then what a key does for what is typed, and else
    /// where the marks are kept.
    fn note(&self, window: &Window, cx: &App) -> Option<Note> {
        match &self.known {
            Known::Failed => return Some(Note::new("unread", t!("Couldn't read the marks")).alert()),
            Known::Slow => return Some(Note::new("reading", t!("Reading the marks…")).spoken()),
            Known::NotYet | Known::Shared(_) | Known::Before(_) => {}
        }
        let of_comment = match self.comment.standing(cx) {
            Standing::TooLong => Some(Note::new("too-big", t!("A comment can be 64 KB at most")).alert()),
            Standing::Refused => Some(Note::new("not-saved", t!("Not saved. Ctrl+Enter tries again.")).alert()),
            Standing::Saved => Some(Note::new("saved", t!("Saved")).spoken()),
            Standing::Typed if self.comment.has_keyboard(window, cx) => Some(Note::new("hint", t!("Ctrl+Enter saves"))),
            Standing::Typed | Standing::Same => None,
        };
        if let Some(note) = of_comment {
            return Some(note.of_comment());
        }
        let add_tag = self.add_tag.read(cx);
        if add_tag.has_keyboard(window, cx) {
            // Its place is kept from when the box takes the keyboard: the first letter typed moves nothing.
            return Some(Note::new("hint", t!("Enter adds the tag")).seen(add_tag.has_text(cx)));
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

    /// `note` as it is drawn, and the button that reads the marks again after they couldn't be.
    fn said(&self, note: &Note, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let place = div()
            .id(self.id(note.part))
            .flex_none()
            .max_w_full()
            .line_height(space(LINE));
        if note.unseen {
            return vec![place.invisible().child(note.text.clone()).into_any_element()];
        }
        let said = place
            .role(note.role)
            .aria_label(note.text.clone())
            .when(note.spoken, |said| said.aria_live(Live::Polite))
            .test_support();
        // What stands there until something is done about it may take a second line.
        let said = if note.role == Role::Alert {
            said.text_color(t.destructive).child(note.text.clone())
        } else {
            said.text_color(t.muted_foreground)
                .child(one_line(self.id("line"), rtl_line(note.text.clone())))
        };
        let mut drawn = vec![said.into_any_element()];
        if matches!(self.known, Known::Failed) {
            drawn.push(
                Button::new(self.id("again"))
                    .link()
                    .xsmall()
                    .compact()
                    .h(space(LINE))
                    .label(t!("Try again"))
                    .on_click(cx.listener(|this, _, window, cx| this.read_again(window, cx)))
                    .into_any_element(),
            );
        }
        drawn
    }

    /// The comment's box, and the line under it for what is said of what is typed.
    fn comment_box(&self, note: Option<&Note>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        col()
            .w_full()
            .gap(space(0.5))
            .child(
                Textarea::new(self.comment.input())
                    // What is typed takes the place of the comment they have, which has to be known for it.
                    .readonly(!matches!(self.known, Known::Shared(_)))
                    .aria_label(t!("Comment")),
            )
            .child(
                row_start()
                    .min_h(space(LINE))
                    .children(note.map(|note| self.said(note, t, cx)).unwrap_or_default()),
            )
    }
}

impl Render for MarksBlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let facts = self.known.facts();
        let writes = self.writes(window, cx);
        let line = facts.filter(|_| !writes).and_then(|facts| self.comment_said(facts, cx));
        // What is said of the comment is where the comment is: under its box, or at the end of its line.
        let (of_comment, beside) = match self.note(window, cx) {
            Some(note) if note.of_comment && (writes || line.is_some()) => (Some(note), None),
            note => (None, note),
        };
        // While nothing can be known of the marks, the comment's button gives its place to what is said of that.
        let unread = matches!(self.known, Known::Slow | Known::Failed);
        let adds_comment = line.is_none() && !writes && !unread;
        let wordy = facts.is_none_or(Facts::is_bare);
        // Someone with no labels in Settings has no use for them: an item's own is all that is left to show.
        let has_labels = !state::settings(cx).labels.is_empty() || facts.is_some_and(|facts| facts.label.is_some());
        let dots_out = has_labels && state::settings(cx).strip.labels_open;
        let tags = facts.map_or(&[][..], |facts| &facts.tags);
        let chips: Vec<_> = tags
            .iter()
            .enumerate()
            .map(|(at, tag)| self.chip(at, tag, &t, cx))
            .collect();
        let measured = self.add_tag.update(cx, |add_tag, cx| add_tag.over_its_row(cx));
        let row = row_start()
            .id(self.id("row"))
            .test_support()
            .relative()
            .flex_wrap()
            .items_center()
            .gap(space(1.))
            .min_h(space(CHIP))
            .children(has_labels.then(|| self.label_button(facts, wordy, dots_out, &t, cx)))
            .children(dots_out.then(|| self.label_dots(facts, &t, cx)))
            .children(chips)
            .child(self.tag_adder(wordy, &t, window, cx))
            .children(adds_comment.then(|| self.comment_button(wordy, &t, cx)))
            .children(beside.map(|note| self.said(&note, &t, cx)).unwrap_or_default())
            .child(measured);
        let line = line.map(|line| self.comment_line(line, of_comment.as_ref(), &t, cx));
        col()
            .id(self.id("block"))
            .role(Role::Group)
            .aria_label(t!("Marks"))
            .test_support()
            .key_context(BOX_CONTEXT)
            .track_focus(&self.focus)
            .w_full()
            .min_w_0()
            .gap(space(0.5))
            .text_size(theme::size::XS)
            .on_action(cx.listener(|this, _: &SaveComment, window, cx| {
                if this.comment.has_keyboard(window, cx) {
                    this.save_comment(Sending::Asked, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PutBack, window, cx| {
                this.escape(window, cx);
                // In Quick Look, the box it is in takes the keyboard back too. In the pane the key ends here: the
                // window would take it for its own, and go to the taskbar.
                if window.has_active_dialog(cx) {
                    cx.propagate();
                }
            }))
            .child(row)
            .children(self.news())
            .children(line)
            .children(writes.then(|| self.comment_box(of_comment.as_ref(), &t, cx)))
    }
}
