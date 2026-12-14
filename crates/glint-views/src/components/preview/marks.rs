//! The Marks block at the head of the preview pane's details and Quick Look's: the
//! labels' dots, the tags as chips with a box to add one, the comment in a box that grows.
//!
//! Every change goes through [`set_marks`], so it is one Undo step with its notice. Where the marks are kept
//! comes from a source the block takes (`init_home`; core's [`home_of`](glint_core::marks::home_of) on a blocking
//! thread in the app), so the UI thread never asks a volume.
//!
//! Escape in one of its boxes puts back what was there, and leaves the box.

use super::on_core::{self, TaskError};
use crate::components::row_facts;
use crate::dialogs::tags::{parse_typed, set_marks, shared_tags, tag_color};
use crate::explorer::tags::{self, TagsChanged};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{Textarea, TextareaState};
use crate::{core_bridge, state, t, theme};
use glint_model::marks::{COMMENT_CAP, Change, Home, Marks, shown};
use gpui_kit::{Subscription, Task, actions};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

actions!(
    glint_marks_block,
    [
        /// Ctrl+Enter in the comment box: save it now.
        SaveComment,
        /// Escape in either box: the comment goes back to what was there, or the tag box empties.
        PutBack
    ]
);

/// How long a selection that changes rests before its marks are read.
const REST: Duration = Duration::from_millis(70);

/// The key context of the block.
pub const BOX_CONTEXT: &str = "MarksBox";

/// Where an item's marks are kept: a path to its [Home], asked off the UI thread.
pub type HomeSource = Rc<dyn Fn(&str) -> Pin<Box<dyn Future<Output = Option<Home>>>>>;

struct ChosenHome(HomeSource);

impl Global for ChosenHome {}

/// Makes the blocks ask [source] where marks are kept (the app asks core; tests a fake).
#[cfg(test)]
pub fn init_home(cx: &mut App, source: HomeSource) {
    cx.set_global(ChosenHome(source));
}

/// Core's answer, on a blocking thread.
fn core_home() -> HomeSource {
    Rc::new(|path| {
        let path = path.to_string();
        let running = on_core::try_run::<_, _, TaskError>(async move {
            glint_core::host::async_runtime::spawn_blocking(move || glint_core::marks::home_of(&path)).await
        });
        Box::pin(async move {
            running
                .await
                .inspect_err(|error| {
                    glint_core::crash::note(format_args!("couldn't tell where marks are kept: {error}"));
                })
                .ok()
        })
    })
}

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds the block's keys in its inputs, once per app. Their context is deeper than the inputs' own, so these win there:
/// the comment's own Ctrl+Enter would add a line.
fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("ctrl-enter", SaveComment, Some("MarksBox > Input")),
        KeyBinding::new("escape", PutBack, Some("MarksBox > Input")),
    ]);
}

/// What the items share, as the block draws it.
struct Facts {
    /// The label every item is shown with, by its name now.
    label: Option<String>,
    /// The tags every item has.
    tags: Vec<String>,
    /// The comment every item has, when they agree.
    comment: Option<String>,
    /// The comments differ.
    mixed: bool,
    /// Some item has a mark.
    marked: bool,
}

/// The Marks block: one item's, or the selection's.
pub struct MarksBlock {
    prefix: SharedString,
    paths: Vec<String>,
    /// The marks read, by path in lower case.
    known: HashMap<String, Marks>,
    /// What the items share, as far as it was last known: nothing is drawn before it is.
    facts: Option<Facts>,
    home: Option<Home>,
    home_of: HomeSource,
    /// What the comment box was given: what Escape puts back and what "unchanged" means.
    baseline: String,
    /// The comment is over what a file can hold: said under the box, and not sent.
    too_big: bool,
    /// The comment box's placeholder: *Several comments* where the items differ.
    placeholder: SharedString,
    tag_box: Entity<InputState>,
    comment: Entity<TextareaState>,
    /// Where Escape leaves the keyboard: in the block, so it stays in the pane.
    focus: FocusHandle,
    reading: Keep<Task<()>>,
    homing: Keep<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MarksBlock {
    /// The block for `paths`; its ids start with `prefix` (so the pane's and Quick Look's can be on screen together).
    pub fn new(paths: Vec<String>, prefix: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        let tag_box = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Add a tag")));
        let comment = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .placeholder(t!("Add a comment"))
        });
        let hub = tags::hub(cx);
        let subscriptions = vec![
            cx.subscribe_in(&hub, window, |this, _, event: &TagsChanged, window, cx| {
                this.changed(&event.paths, window, cx);
            }),
            cx.subscribe_in(
                &tag_box,
                window,
                |this, input, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.add_typed(window, cx),
                    InputEvent::Change if input.read(cx).value().contains(',') => this.add_typed(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(&comment, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Blur) {
                    this.save_comment(window, cx);
                }
            }),
            // A label was renamed, or another color is a tag's.
            cx.observe_global::<state::UiState>(|this, cx| {
                if let Some(facts) = this.shared(cx) {
                    this.facts = Some(facts);
                    cx.notify();
                }
            }),
        ];
        let home_of = cx
            .try_global::<ChosenHome>()
            .map_or_else(core_home, |chosen| chosen.0.clone());
        let mut block = MarksBlock {
            prefix: SharedString::from(prefix.to_string()),
            paths,
            known: HashMap::new(),
            facts: None,
            home: None,
            home_of,
            baseline: String::new(),
            too_big: false,
            placeholder: t!("Add a comment"),
            tag_box,
            comment,
            focus: cx.focus_handle(),
            reading: Keep::default(),
            homing: Keep::default(),
            _subscriptions: subscriptions,
        };
        block.refresh(false, window, cx);
        // Let go before the focus left the comment (the selection changed, Back, the tab closed), the block is gone
        // when the window says so at its next draw: what was typed is saved here instead.
        let window_handle = window.window_handle();
        cx.on_release(move |block, cx| {
            let Some(change) = block.comment_to_save(cx) else {
                return;
            };
            let paths = block.paths.clone();
            if window_handle
                .update(cx, |_, window, cx| set_marks(window, cx, paths, change))
                .is_err()
            {
                glint_core::crash::note(format_args!("a comment typed wasn't saved: its window was gone"));
            }
        })
        .detach();
        block
    }

    /// Makes the block about `paths` instead. Its boxes stay: a comment typed in one is saved on the items it was
    /// typed for. What the new ones share is worked out once the selection has rested, and until then the block shows
    /// what it did, so a drag over a list reads nothing on its way.
    pub fn set_paths(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if self.paths == paths {
            return;
        }
        self.save_comment(window, cx);
        // Whatever the boxes hold is the last items': the next ones' comment takes its place.
        self.baseline = self.comment.read(cx).value().to_string();
        self.too_big = false;
        self.tag_box.update(cx, |input, cx| input.set_value("", window, cx));
        self.paths = paths.to_vec();
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            this.update_in(cx, |this, window, cx| this.refresh(false, window, cx))
                .ok();
        }));
    }

    /// Takes the marks the rows hold, and reads those not known (all of them when `force`: something changed).
    fn refresh(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut held = if force {
            HashMap::new()
        } else {
            row_facts::try_shared(cx)
                .map(|facts| facts.read(cx).marks_among(self.paths.iter().map(String::as_str)))
                .unwrap_or_default()
        };
        let mut before = std::mem::take(&mut self.known);
        let mut asked = Vec::new();
        for path in &self.paths {
            let key = path.to_lowercase();
            let marks = held.remove(&key).or_else(|| before.remove(&key));
            if force || marks.is_none() {
                asked.push(path.clone());
            }
            if let Some(marks) = marks {
                self.known.insert(key, marks);
            }
        }
        if asked.is_empty() {
            self.reading.hold(None);
            self.settled(window, cx);
            return;
        }
        let backend = tags::hub(cx).read(cx).backend();
        let call = backend.read_marks(asked.clone());
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            let result = core_bridge::call(call).await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(list) => {
                        for (path, marks) in asked.iter().zip(list) {
                            this.known.insert(path.to_lowercase(), marks);
                        }
                    }
                    Err(reason) => glint_core::crash::note(format_args!("couldn't read the marks: {reason}")),
                }
                this.settled(window, cx);
            })
            .ok();
        }));
    }

    /// The hub said marks changed on `paths`: read ours again if any is one of them.
    fn changed(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let own: std::collections::HashSet<String> = self.paths.iter().map(|p| p.to_lowercase()).collect();
        if paths.iter().any(|p| own.contains(&p.to_lowercase())) {
            self.refresh(true, window, cx);
        }
    }

    /// What the items share, once all are known.
    fn shared(&self, cx: &App) -> Option<Facts> {
        let labels = &state::settings(cx).labels;
        let marks: Vec<&Marks> = self
            .paths
            .iter()
            .map(|p| self.known.get(&p.to_lowercase()))
            .collect::<Option<_>>()?;
        let first = marks.first()?;
        let drawn: Vec<_> = marks.iter().map(|m| shown(labels, m)).collect();
        let label = drawn[0].label.clone().filter(|name| {
            drawn
                .iter()
                .all(|d| d.label.as_deref().is_some_and(|other| other.eq_ignore_ascii_case(name)))
        });
        let tags = shared_tags(&drawn.iter().map(|d| d.tags.clone()).collect::<Vec<_>>());
        let mixed = marks.iter().any(|m| m.comment != first.comment);
        Some(Facts {
            label,
            tags,
            comment: if mixed { None } else { first.comment.clone() },
            mixed,
            marked: marks.iter().any(|m| !m.is_empty()),
        })
    }

    /// Marks are in: puts them in the boxes (not into the comment being typed), and asks where they are kept.
    fn settled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        self.facts = self.shared(cx);
        let Some(facts) = &self.facts else { return };
        let placeholder = if facts.mixed {
            t!("Several comments")
        } else {
            t!("Add a comment")
        };
        self.placeholder = placeholder.clone();
        let text = facts.comment.clone().unwrap_or_default();
        let held = self.comment.read(cx).value();
        let typing = self.comment_has_focus(window, cx) && held.as_ref() != self.baseline;
        self.comment.update(cx, |comment, cx| {
            comment.set_placeholder(placeholder, window, cx);
            // The caret stays where it is in a comment that is the same.
            if !typing && held.as_ref() != text {
                comment.set_value(text.clone(), window, cx);
            }
        });
        if !typing {
            self.baseline = text;
            self.too_big = false;
        }
        // One ask for the first marked item, again after each change. Known limit: a selection of many says the first
        // one's home. Asking for each would fix it, if that ever misleads.
        let first = self
            .paths
            .iter()
            .find(|p| self.known.get(&p.to_lowercase()).is_some_and(|m| !m.is_empty()));
        match first {
            None => self.home = None,
            Some(path) => {
                let ask = (self.home_of)(path);
                self.homing.hold(cx.spawn(async move |this, cx| {
                    let home = ask.await;
                    this.update(cx, |this, cx| {
                        this.home = home;
                        cx.notify();
                    })
                    .ok();
                }));
            }
        }
    }

    fn press_label(&mut self, name: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !on {
            set_marks(window, cx, self.paths.clone(), Change::Label(Some(name.to_string())));
            return;
        }
        // Off: a label that is a 0.16 color tag goes as the tag it is (`marking::take_label_off`).
        let marks: Vec<Marks> = self
            .paths
            .iter()
            .map(|p| self.known.get(&p.to_lowercase()).cloned().unwrap_or_default())
            .collect();
        let labels = state::settings(cx).labels.clone();
        crate::marking::take_label_off(self.paths.clone(), &marks, &labels, window, cx);
    }

    fn remove_tag(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let change = Change::Tags {
            add: Vec::new(),
            remove: vec![tag.to_string()],
        };
        set_marks(window, cx, self.paths.clone(), change);
    }

    /// Adds what is typed in the tag box (Enter, or a comma in it) and empties the box.
    fn add_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = parse_typed(self.tag_box.read(cx).value().as_ref());
        self.tag_box.update(cx, |input, cx| input.set_value("", window, cx));
        let have = self.facts.as_ref().map_or(&[][..], |facts| &facts.tags);
        let mut add: Vec<String> = Vec::new();
        for tag in typed {
            let lower = tag.to_lowercase();
            if !have.iter().chain(add.iter()).any(|t| t.to_lowercase() == lower) {
                add.push(tag);
            }
        }
        if !add.is_empty() {
            set_marks(
                window,
                cx,
                self.paths.clone(),
                Change::Tags {
                    add,
                    remove: Vec::new(),
                },
            );
        }
    }

    /// The focus left the comment, or Ctrl+Enter: saves it once when it changed; over 64 KB it says so and sends
    /// nothing.
    fn save_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let too_big = self.too_big;
        if let Some(change) = self.comment_to_save(cx) {
            set_marks(window, cx, self.paths.clone(), change);
        }
        if self.too_big != too_big {
            cx.notify();
        }
    }

    /// The comment typed, when it isn't what is saved and isn't over 64 KB: it counts as saved from here on.
    fn comment_to_save(&mut self, cx: &App) -> Option<Change> {
        self.facts.as_ref()?;
        let text = self.comment.read(cx).value().to_string();
        if text == self.baseline {
            return None;
        }
        self.too_big = text.len() > COMMENT_CAP;
        if self.too_big {
            return None;
        }
        self.baseline.clone_from(&text);
        Some(Change::Comment((!text.trim().is_empty()).then_some(text)))
    }

    fn comment_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.comment.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Escape: the comment goes back to what was there (or the tag box is emptied), and the keyboard stays in the
    /// block.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment_has_focus(window, cx) {
            let before = self.baseline.clone();
            self.comment
                .update(cx, |comment, cx| comment.set_value(before, window, cx));
            self.too_big = false;
        } else {
            self.tag_box.update(cx, |input, cx| input.set_value("", window, cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

impl MarksBlock {
    /// The label dots: one per label, ringed when it is the items' label.
    fn label_dots(&self, facts: &Facts, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = |part: &str| marks_id(&self.prefix, part);
        let labels = state::settings(cx).labels.clone();
        row_start()
            .id(id("labels"))
            .role(Role::Group)
            .aria_label(t!("Label"))
            .test_support()
            .flex_wrap()
            .gap(space(0.5))
            .children(labels.iter().enumerate().map(|(i, label)| {
                let on = facts
                    .label
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(&label.name));
                let name = label.name.clone();
                let press = label.name.clone();
                let ring = if on { t.foreground } else { t.background.opacity(0.) };
                Button::new((id("label"), i))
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
                    .on_click(cx.listener(move |this, _, window, cx| this.press_label(&press, on, window, cx)))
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

    /// The tags the items share as chips, and the box to add one.
    fn tag_row(&self, facts: &Facts, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = |part: &str| marks_id(&self.prefix, part);
        let chips = facts.tags.iter().enumerate().map(|(i, tag)| {
            let remove = tag.clone();
            align_row(1.)
                .id((id("chip"), i))
                .role(Role::Group)
                .aria_label(SharedString::from(tag.clone()))
                .test_support()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(t.border)
                .ps(2.)
                .pe(0.5)
                .child(div().size(space(2.)).rounded_full().bg(tag_color(tag)))
                .child(isolate(tag.clone()))
                .child(
                    Button::new((id("remove"), i))
                        .ghost()
                        .compact()
                        .rounded_full()
                        .icon(IconName::X)
                        .accessibility_label(t!("Remove tag {tag}", tag = tag.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| this.remove_tag(&remove, window, cx))),
                )
        });
        row_start()
            .id(id("tags"))
            .role(Role::Group)
            .aria_label(t!("Tags"))
            .test_support()
            .flex_wrap()
            .items_center()
            .gap(space(1.5))
            .children(chips)
            .child(
                div()
                    .flex_1()
                    .min_w(space(24.))
                    .child(Input::new(&self.tag_box).small().aria_label(t!("Add a tag"))),
            )
    }

    /// The note that a comment is over the size limit, while it is.
    fn too_big_note(&self, t: &theme::Tokens) -> Option<impl IntoElement + use<>> {
        let id = |part: &str| marks_id(&self.prefix, part);
        self.too_big.then(|| {
            let said = t!("A comment can be 64 KB at most");
            div()
                .id(id("too-big"))
                .role(Role::Alert)
                .aria_label(said.clone())
                .test_support()
                .text_color(t.destructive)
                .child(said)
        })
    }

    /// The note on where the marks are kept, once there are some.
    fn kept_note(&self, facts: &Facts, t: &theme::Tokens) -> Option<impl IntoElement + use<>> {
        let id = |part: &str| marks_id(&self.prefix, part);
        facts
            .marked
            .then(|| match self.home {
                Some(Home::Beside) => Some(t!("Kept beside the file")),
                Some(Home::Ledger) => Some(t!("Kept on this PC")),
                _ => None,
            })
            .flatten()
            .map(|said| {
                div()
                    .id(id("kept"))
                    .role(Role::Status)
                    .aria_label(said.clone())
                    .test_support()
                    .text_color(t.muted_foreground)
                    .child(said)
            })
    }
}

/// The id of one part of the block, under the place's prefix.
fn marks_id(prefix: &str, part: &str) -> SharedString {
    SharedString::from(format!("{prefix}-marks-{part}"))
}

impl Render for MarksBlock {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(facts) = &self.facts else {
            return div().into_any_element();
        };
        let t = theme::tokens(cx).clone();
        let id = |part: &str| marks_id(&self.prefix, part);

        col()
            .id(id("block"))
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
            .py(space(3.))
            .text_size(theme::size::XS)
            .on_action(cx.listener(|this, _: &SaveComment, window, cx| {
                if this.comment_has_focus(window, cx) {
                    this.save_comment(window, cx);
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
                div()
                    .w_full()
                    .child(Textarea::new(&self.comment).aria_label(t!("Comment"))),
            )
            .children(self.too_big_note(&t))
            .children(self.kept_note(facts, &t))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::picture::PictureView;
    use crate::components::preview::quick_look;
    use crate::components::preview::tests::{Env as PaneEnv, setup as pane_setup};
    use crate::explorer::tags::{Backend, Fut};
    use crate::testing::{self, marks as marked};
    use glint_model::marks::{NotMarked, Outcome};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::{Arc, Mutex};

    /// A marks backend over a map (by path in lower case): it logs what it is asked and applies each change.
    #[derive(Default)]
    struct Recorder {
        marks: Mutex<HashMap<String, Marks>>,
        reads: Mutex<Vec<Vec<String>>>,
        sets: Mutex<Vec<(Vec<String>, Change)>>,
        /// Reads never answer.
        stall: bool,
    }

    impl Recorder {
        fn with(items: &[(&str, Marks)], stall: bool) -> Arc<Self> {
            let fake = Recorder {
                stall,
                ..Recorder::default()
            };
            for (path, marks) in items {
                fake.put(path, marks.clone());
            }
            Arc::new(fake)
        }

        fn put(&self, path: &str, marks: Marks) {
            if let Ok(mut map) = self.marks.lock() {
                map.insert(path.to_lowercase(), marks);
            }
        }

        fn sets(&self) -> Vec<(Vec<String>, Change)> {
            self.sets.lock().map(|s| s.clone()).unwrap_or_default()
        }

        fn reads(&self) -> usize {
            self.reads
                .lock()
                .map(|r| r.iter().map(Vec::len).sum())
                .unwrap_or_default()
        }
    }

    impl Backend for Recorder {
        fn read(&self, _: Vec<String>) -> Fut<Vec<Vec<String>>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
            if let Ok(mut reads) = self.reads.lock() {
                reads.push(paths.clone());
            }
            if self.stall {
                return Box::pin(std::future::pending());
            }
            let known = self.marks.lock().map(|m| m.clone()).unwrap_or_default();
            Box::pin(async move {
                Ok(paths
                    .iter()
                    .map(|p| known.get(&p.to_lowercase()).cloned().unwrap_or_default())
                    .collect())
            })
        }

        fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
            if let Ok(mut sets) = self.sets.lock() {
                sets.push((paths.clone(), change.clone()));
            }
            let mut out = Vec::new();
            if let Ok(mut map) = self.marks.lock() {
                for path in &paths {
                    let before = map.get(&path.to_lowercase()).cloned().unwrap_or_default();
                    let after = change.apply(&before);
                    map.insert(path.to_lowercase(), after.clone());
                    out.push(Outcome {
                        path: path.clone(),
                        before,
                        after: Ok((after, Home::Stream)),
                    });
                }
            }
            Box::pin(async move { Ok(out) })
        }
    }

    const A: &str = "C:\\x\\a.conf";
    const B: &str = "C:\\x\\b.conf";
    const C: &str = "C:\\x\\c.conf";

    struct Env {
        visual: VisualTestContext,
        block: Entity<MarksBlock>,
        rec: Arc<Recorder>,
    }

    impl Env {
        fn has(&mut self, label: &str) -> bool {
            testing::has(&mut self.visual, label)
        }

        fn click(&mut self, id: impl Into<ElementId>) {
            testing::click(&mut self.visual, id);
        }

        fn press(&mut self, key: &str) {
            testing::press(&mut self.visual, key);
        }

        /// Focuses the comment box and types [text] after what is there.
        fn type_comment(&mut self, text: &str) {
            let comment = self.block.read_with(&self.visual, |b, _| b.comment.clone());
            self.visual.update(|window, cx| {
                comment.update(cx, |input, cx| input.focus(window, cx));
                window.render_frame(cx);
                window.press("ctrl-end", cx);
                window.input(text, cx);
            });
            self.visual.run_until_parked();
        }

        fn type_tag(&mut self, text: &str) {
            let tag_box = self.block.read_with(&self.visual, |b, _| b.tag_box.clone());
            self.visual.update(|window, cx| {
                tag_box.update(cx, |input, cx| input.focus(window, cx));
                window.render_frame(cx);
                window.input(text, cx);
            });
            self.visual.run_until_parked();
        }

        /// The focus leaves the boxes for the block (a click elsewhere in the pane).
        fn leave(&mut self) {
            let focus = self.block.read_with(&self.visual, |b, _| b.focus.clone());
            self.visual.update(|window, cx| {
                window.focus(&focus, cx);
                window.render_frame(cx);
            });
            self.visual.run_until_parked();
        }

        fn comment(&mut self) -> String {
            let comment = self.block.read_with(&self.visual, |b, _| b.comment.clone());
            comment.read_with(&self.visual, |c, _| c.value().to_string())
        }

        fn set_comment(&mut self, text: &str) {
            let comment = self.block.read_with(&self.visual, |b, _| b.comment.clone());
            let text = text.to_string();
            self.visual.update(|window, cx| {
                comment.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.set_value(text, window, cx);
                });
                window.render_frame(cx);
            });
            self.visual.run_until_parked();
        }

        fn tag_text(&mut self) -> String {
            let tag_box = self.block.read_with(&self.visual, |b, _| b.tag_box.clone());
            tag_box.read_with(&self.visual, |c, _| c.value().to_string())
        }

        fn known(&mut self) -> bool {
            self.block.read_with(&self.visual, |b, _| b.facts.is_some())
        }

        fn facts(&mut self) -> (Option<String>, Vec<String>, bool) {
            self.block.read_with(&self.visual, |b, _| {
                let facts = b.facts.as_ref().expect("the marks are known");
                (facts.label.clone(), facts.tags.clone(), facts.mixed)
            })
        }

        /// Waits for the backend to have been asked [n] changes, and for what follows (the read again).
        fn sets_reach(&mut self, n: usize) {
            testing::settle(&mut self.visual, "the changes asked for", |_| {
                self.rec.sets().len() >= n
            });
            self.visual.run_until_parked();
        }
    }

    /// A block over [paths] (a window of its own), with the backend knowing [items] and the home source saying [home].
    fn block(cx: &mut TestAppContext, paths: &[&str], items: &[(&str, Marks)], home: Option<Home>, stall: bool) -> Env {
        cx.update(testing::init);
        let rec = Recorder::with(items, stall);
        let backend: Arc<dyn Backend> = rec.clone();
        cx.update(|cx| {
            tags::init_with(cx, backend);
            init_home(cx, Rc::new(move |_| Box::pin(async move { home })));
        });
        let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
        let (visual, block) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| MarksBlock::new(paths, "t", window, cx))
        });
        let mut env = Env { visual, block, rec };
        // Focus events (and so blur) only reach an active window.
        env.visual.update(|window, _| window.activate_window());
        if !stall {
            testing::until(
                &mut env,
                "the block knows the marks",
                |env| env.visual.run_until_parked(),
                Env::known,
            );
        }
        env
    }

    #[gpui_kit::test]
    fn a_marked_item_shows_its_label_its_chips_and_its_comment(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(
            cx,
            &[A],
            &[(A, marked(Some("Red"), &["bond", "netplan"], Some("LACP, mode 4")))],
            None,
            false,
        );
        let (label, tags, mixed) = env.facts();
        assert_eq!(label.as_deref(), Some("Red"), "the Red dot is on");
        assert_eq!(tags, ["bond", "netplan"]);
        assert!(!mixed);
        assert!(env.has("Red") && env.has("Green"), "one dot a label, named by it");
        assert!(env.has("Remove tag bond") && env.has("Remove tag netplan"), "two chips");
        assert_eq!(env.comment(), "LACP, mode 4");
        assert!(env.has("Add a tag") && env.has("Comment"));
    }

    #[gpui_kit::test]
    fn an_item_with_no_marks_shows_the_dots_and_two_empty_boxes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[], None, false);
        let (label, tags, _) = env.facts();
        assert_eq!((label, tags.len()), (None, 0));
        for name in ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"] {
            assert!(env.has(name), "the {name} dot");
        }
        assert!(!env.has("Remove tag bond"));
        assert_eq!(env.comment(), "");
        assert_eq!(env.tag_text(), "");
        assert!(!env.has("Kept beside the file") && !env.has("Kept on this PC"));
    }

    #[gpui_kit::test]
    fn an_item_whose_marks_are_not_known_yet_draws_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))], None, true);
        assert!(env.rec.reads() > 0, "it asked");
        assert!(!env.known());
        assert!(
            !env.has("Marks") && !env.has("Red") && !env.has("Comment"),
            "no skeleton"
        );
    }

    #[gpui_kit::test]
    fn pressing_green_asks_for_green_and_pressing_the_label_that_is_on_takes_it_off(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))], None, false);
        env.click(("t-marks-label", 3usize));
        env.sets_reach(1);
        assert_eq!(
            env.rec.sets(),
            [(vec![A.to_string()], Change::Label(Some("Green".into())))]
        );
        let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))], None, false);
        env.click(("t-marks-label", 0usize));
        env.sets_reach(1);
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], Change::Label(None))]);
    }

    #[gpui_kit::test]
    fn typing_a_tag_and_enter_adds_it_and_empties_the_box(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[], None, false);
        env.type_tag("work");
        assert_eq!(env.tag_text(), "work");
        env.press("enter");
        env.sets_reach(1);
        let add = Change::Tags {
            add: vec!["work".into()],
            remove: vec![],
        };
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)]);
        assert_eq!(env.tag_text(), "");
    }

    #[gpui_kit::test]
    fn a_comma_adds_the_tag_typed_before_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[], None, false);
        env.type_tag("lab,");
        env.sets_reach(1);
        let add = Change::Tags {
            add: vec!["lab".into()],
            remove: vec![],
        };
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], add)]);
        assert_eq!(env.tag_text(), "");
    }

    #[gpui_kit::test]
    fn a_chips_remove_button_asks_for_that_tags_removal(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &["bond", "netplan"], None))], None, false);
        env.click(("t-marks-remove", 1usize));
        env.sets_reach(1);
        let remove = Change::Tags {
            add: vec![],
            remove: vec!["netplan".into()],
        };
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], remove)]);
    }

    #[gpui_kit::test]
    fn an_edited_comment_is_saved_once_when_the_focus_leaves(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))], None, false);
        env.type_comment(" mode 4");
        assert_eq!(env.comment(), "LACP mode 4");
        assert!(env.rec.sets().is_empty(), "nothing is saved while typing");
        env.leave();
        env.sets_reach(1);
        assert_eq!(
            env.rec.sets(),
            [(vec![A.to_string()], Change::Comment(Some("LACP mode 4".into())))]
        );
        env.type_comment("");
        env.leave();
        assert_eq!(env.rec.sets().len(), 1, "leaving again saves nothing more");
    }

    #[gpui_kit::test]
    fn ctrl_enter_saves_the_comment_and_leaving_afterwards_does_not_save_it_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))], None, false);
        env.type_comment("!");
        env.press("ctrl-enter");
        env.sets_reach(1);
        env.leave();
        assert_eq!(
            env.rec.sets(),
            [(vec![A.to_string()], Change::Comment(Some("LACP!".into())))]
        );
        assert_eq!(env.comment(), "LACP!", "no line break came in with the keys");
    }

    #[gpui_kit::test]
    fn escape_puts_back_the_old_comment_asks_nothing_and_keeps_the_focus_in_the_block(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))], None, false);
        env.type_comment(" oops");
        env.press("escape");
        assert_eq!(env.comment(), "LACP");
        env.leave();
        assert_eq!(env.rec.sets(), Vec::new());
        let focused = env.visual.update(|window, cx| {
            let block = env.block.read(cx);
            block.focus.is_focused(window) || block.focus.contains_focused(window, cx)
        });
        assert!(focused, "the focus stays in the block");
    }

    #[gpui_kit::test]
    fn an_unchanged_comment_that_is_left_saves_nothing_and_an_emptied_one_clears(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &[], Some("LACP")))], None, false);
        env.type_comment("");
        env.leave();
        assert!(env.rec.sets().is_empty(), "unchanged: nothing");
        env.set_comment("");
        env.leave();
        env.sets_reach(1);
        assert_eq!(env.rec.sets(), [(vec![A.to_string()], Change::Comment(None))]);
    }

    #[gpui_kit::test]
    fn a_comment_over_64_kb_is_not_sent_and_the_box_says_so_and_keeps_the_text(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[], None, false);
        let long = "x".repeat(COMMENT_CAP + 1);
        env.set_comment(&long);
        env.leave();
        assert_eq!(env.rec.sets(), Vec::new());
        assert!(env.has("A comment can be 64 KB at most"));
        assert_eq!(env.comment().len(), long.len(), "the text is kept");
    }

    #[gpui_kit::test]
    fn three_items_show_what_they_share_and_a_typed_comment_is_set_on_all_three(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(
            cx,
            &[A, B, C],
            &[
                (A, marked(Some("Red"), &["bond", "netplan"], Some("one"))),
                (B, marked(Some("Red"), &["bond", "dns"], Some("two"))),
                (C, marked(Some("Red"), &["bond"], None)),
            ],
            None,
            false,
        );
        let (label, tags, mixed) = env.facts();
        assert_eq!(label.as_deref(), Some("Red"), "the shared label is on");
        assert_eq!(tags, ["bond"], "only the tags all three have are chips");
        assert!(mixed, "different comments");
        assert_eq!(env.comment(), "");
        let said = env.block.read_with(&env.visual, |b, _| b.placeholder.to_string());
        assert_eq!(said, "Several comments");
        // Untouched, left: nothing is saved.
        env.type_comment("");
        env.leave();
        assert_eq!(env.rec.sets(), Vec::new());
        env.type_comment("same");
        env.leave();
        env.sets_reach(1);
        let all: Vec<String> = [A, B, C].iter().map(ToString::to_string).collect();
        assert_eq!(env.rec.sets(), [(all, Change::Comment(Some("same".into())))]);
    }

    #[gpui_kit::test]
    fn three_items_with_different_labels_have_no_dot_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(
            cx,
            &[A, B],
            &[
                (A, marked(Some("Red"), &[], None)),
                (B, marked(Some("Blue"), &[], None)),
            ],
            None,
            false,
        );
        assert_eq!(env.facts().0, None);
    }

    impl Env {
        /// Gives the block other items, as a selection that changes does.
        fn give(&mut self, paths: &[&str]) {
            let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
            self.visual.update(|window, cx| {
                self.block.update(cx, |block, cx| block.set_paths(&paths, window, cx));
                window.render_frame(cx);
            });
        }

        /// The selection rests, and the block comes to `done`: its marks may come from core's threads.
        fn rest(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
            testing::until(
                self,
                what,
                |env| {
                    env.visual.executor().advance_clock(REST);
                    env.visual.run_until_parked();
                },
                |env| done(env),
            );
        }
    }

    #[gpui_kit::test]
    fn a_selection_that_grows_reads_only_the_marks_it_lacks_once_it_rests(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let of = |tags: &[&str]| marked(Some("Red"), tags, None);
        let items = [(A, of(&["bond", "dns"])), (B, of(&["vlan"])), (C, of(&["bond"]))];
        let mut env = block(cx, &[A], &items, None, false);
        let calls = |env: &Env| env.rec.reads.lock().map(|reads| reads.clone()).unwrap_or_default();
        assert_eq!(calls(&env), [[A]]);
        env.give(&[A, B]);
        env.visual.run_until_parked();
        env.give(&[A, B, C]);
        env.visual.run_until_parked();
        env.give(&[A, C]);
        env.visual.run_until_parked();
        assert_eq!(calls(&env).len(), 1, "nothing is read while it changes");
        assert_eq!(env.facts().1, ["bond", "dns"], "what is drawn stays until then");
        env.rest("the tag both have", |env| env.facts().1 == ["bond"]);
        assert_eq!(calls(&env), [[A], [C]], "only the one whose marks aren't known");
        // Back to one it knows: nothing to read.
        env.give(&[A]);
        env.rest("its own tags", |env| env.facts().1 == ["bond", "dns"]);
        assert_eq!(calls(&env).len(), 2);
        // A change goes to the items it has now.
        env.give(&[A, B]);
        env.click(("t-marks-label", 3usize));
        env.sets_reach(1);
        let both = vec![A.to_string(), B.to_string()];
        assert_eq!(env.rec.sets(), [(both, Change::Label(Some("Green".into())))]);
    }

    #[gpui_kit::test]
    fn a_comment_being_typed_is_saved_on_its_own_items_when_the_selection_changes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A, B], &[(C, marked(None, &[], Some("kept")))], None, false);
        env.type_comment("typed");
        env.type_tag("half");
        env.give(&[C]);
        env.sets_reach(1);
        let typed = [(
            vec![A.to_string(), B.to_string()],
            Change::Comment(Some("typed".into())),
        )];
        assert_eq!(env.rec.sets(), typed);
        env.rest("the next item's comment", |env| env.comment() == "kept");
        assert_eq!(env.tag_text(), "");
        env.leave();
        assert_eq!(env.rec.sets(), typed, "and nothing of it on the next ones");
    }

    /// A comment too long to be saved belongs to the items it was typed for: the next ones' isn't it.
    #[gpui_kit::test]
    fn a_comment_too_long_to_save_is_not_carried_to_the_next_items(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[], None, false);
        env.set_comment(&"x".repeat(COMMENT_CAP + 1));
        env.give(&[B]);
        assert!(!env.has("A comment can be 64 KB at most"));
        env.rest("the next item's comment, which it has none of", |env| {
            env.comment().is_empty()
        });
        env.leave();
        assert_eq!(env.rec.sets(), Vec::new());
    }

    /// A label renamed in Settings is the items' by its new name at once.
    #[gpui_kit::test]
    fn a_label_renamed_in_settings_stays_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(Some("Red"), &[], None))], None, false);
        env.visual.update(|_, cx| {
            state::update(cx, |settings| {
                let red = settings.labels.iter_mut().find(|label| label.name == "Red");
                let red = red.expect("there is a Red label");
                red.was.push(std::mem::replace(&mut red.name, "Urgent".into()));
            });
        });
        env.visual.run_until_parked();
        assert_eq!(env.facts().0.as_deref(), Some("Urgent"));
        assert!(env.has("Urgent") && !env.has("Red"));
    }

    #[gpui_kit::test]
    fn where_the_marks_are_kept_is_said_only_for_beside_and_this_pc(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let said = |cx: &mut TestAppContext, home: Home, marks: Marks| -> (bool, bool) {
            // Where marks are kept is asked only of a marked item.
            let known = (!marks.is_empty()).then_some(home);
            let mut env = block(cx, &[A], &[(A, marks)], Some(home), false);
            testing::until(
                &mut env,
                "the block knows where the marks are kept",
                |env| env.visual.run_until_parked(),
                |env| env.block.read_with(&env.visual, |b, _| b.home == known),
            );
            (env.has("Kept beside the file"), env.has("Kept on this PC"))
        };
        let tagged = marked(None, &["bond"], None);
        assert_eq!(said(cx, Home::Beside, tagged.clone()), (true, false));
        assert_eq!(said(cx, Home::Ledger, tagged.clone()), (false, true));
        assert_eq!(said(cx, Home::Stream, tagged), (false, false));
        assert_eq!(
            said(cx, Home::Beside, Marks::default()),
            (false, false),
            "no marks, nothing said"
        );
    }

    #[gpui_kit::test]
    fn a_mark_changed_elsewhere_shows_once_read_again_without_touching_a_box_being_typed_in(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(cx, &[A], &[(A, marked(None, &["bond"], Some("LACP")))], None, false);
        env.type_comment(" typed");
        env.rec
            .put(A, marked(Some("Blue"), &["bond", "vlan"], Some("elsewhere")));
        env.visual.update(|_, cx| {
            let hub = tags::hub(cx);
            hub.update(cx, |_, cx| {
                cx.emit(TagsChanged {
                    paths: vec![A.to_string()],
                });
            });
        });
        testing::until(
            &mut env,
            "the tags read again",
            |env| env.visual.run_until_parked(),
            |env| env.facts().1.len() == 2,
        );
        let (label, tags, _) = env.facts();
        assert_eq!(label.as_deref(), Some("Blue"));
        assert_eq!(tags, ["bond", "vlan"]);
        assert!(env.has("Remove tag vlan"));
        assert_eq!(env.comment(), "LACP typed", "what is being typed is left alone");
    }

    #[gpui_kit::test]
    fn an_arabic_name_tag_and_comment_mirror_with_everything_named_and_nothing_overlapping(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = block(
            cx,
            &[A],
            &[(A, marked(Some("Red"), &["شبكة", "bond"], Some("ملاحظة عن الربط")))],
            None,
            false,
        );
        // After the window: opening one starts from the English interface.
        testing::set_rtl(true);
        assert!(env.has("Remove tag شبكة"));
        assert_eq!(env.comment(), "ملاحظة عن الربط");
        let (unnamed, pressable, rows) = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let elements = window.elements();
            let named = |e: &test::ElementSnapshot| e.label().is_some_and(|l| !l.trim().is_empty());
            let pressable: Vec<_> = elements
                .iter()
                .filter(|e| {
                    e.role()
                        .is_some_and(|r| [Role::Button, Role::TextInput, Role::MultilineTextInput].contains(&r))
                })
                .collect();
            let unnamed = pressable.iter().filter(|e| !named(e)).count();
            let find = |label: &str| window.try_find_by_label(label).map(|e| e.bounds());
            (
                unnamed,
                pressable.len(),
                (
                    find("Label"),
                    find("Tags"),
                    find("Comment"),
                    find("شبكة"),
                    find("Add a tag"),
                ),
            )
        });
        assert_eq!(unnamed, 0, "every pressable thing has a name");
        assert!(
            pressable >= 7 + 2 + 2,
            "dots, remove buttons and the boxes were seen: {pressable}"
        );
        let (dots, tags, comment, chip, add) = rows;
        let (dots, tags, comment) = (dots.expect("dots"), tags.expect("tags"), comment.expect("comment"));
        assert!(
            dots.bottom() <= tags.top() + px(0.5) && tags.bottom() <= comment.top() + px(0.5),
            "stacked"
        );
        let (chip, add) = (chip.expect("chip"), add.expect("box"));
        assert!(
            chip.right() >= tags.right() - px(2.),
            "right to left: the chips start at the end edge, on the right: chip {chip:?} row {tags:?}"
        );
        assert!(
            add.top() >= chip.bottom() - px(0.5) || add.right() <= chip.left() + px(0.5),
            "the box does not overlap the chip"
        );
        testing::set_rtl(false);
    }

    /// Selects a file of the pane's folder and lets the pane settle on it.
    fn select(env: &mut PaneEnv, name: &str) {
        env.select(name);
    }

    /// Types "keep me" in the comment box of notes.txt's block in the pane, the keyboard left in the box (no
    /// Ctrl+Enter, no click elsewhere), then lets `then` change the selection: what the marks were set to, once
    /// anything was.
    fn typed_then(cx: &mut TestAppContext, then: impl FnOnce(&mut PaneEnv)) -> (String, Vec<(Vec<String>, Change)>) {
        let mut env = pane_setup(cx);
        let rec = Recorder::with(&[], false);
        let backend: Arc<dyn Backend> = rec.clone();
        env.visual.update(|window, cx| {
            window.activate_window();
            tags::init_with(cx, backend);
        });
        select(&mut env, "notes.txt");
        let notes = env.path("notes.txt");
        {
            let view = env.entry_view().expect("one file is shown");
            let block = view
                .read_with(&env.visual, |v, _| v.marks().cloned())
                .expect("the block is there");
            testing::settle(&mut env.visual, "the block's marks", |visual| {
                block.read_with(visual, |b, _| b.facts.is_some())
            });
            let comment = block.read_with(&env.visual, |b, _| b.comment.clone());
            env.visual.update(|window, cx| {
                comment.update(cx, |input, cx| input.focus(window, cx));
                window.render_frame(cx);
                window.input("keep me", cx);
            });
            env.visual.run_until_parked();
            assert!(rec.sets().is_empty(), "nothing is saved while the box has the keyboard");
        }
        // Only the pane holds the block now, as in the app.
        then(&mut env);
        env.until("the comment typed saved", |_| !rec.sets().is_empty());
        (notes, rec.sets())
    }

    fn kept(notes: String) -> Vec<(Vec<String>, Change)> {
        vec![(vec![notes], Change::Comment(Some("keep me".to_owned())))]
    }

    #[gpui_kit::test]
    fn a_comment_typed_is_saved_when_the_selection_is_cleared_before_the_box_lets_go(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (notes, sets) = typed_then(cx, |env| {
            env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
        });
        assert_eq!(sets, kept(notes));
    }

    #[gpui_kit::test]
    fn a_comment_typed_is_saved_when_another_file_is_selected_before_the_box_lets_go(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (notes, sets) = typed_then(cx, |env| select(env, "readme.md"));
        assert_eq!(sets, kept(notes));
    }

    #[gpui_kit::test]
    fn a_comment_typed_is_saved_when_two_files_are_selected_before_the_box_lets_go(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (notes, sets) = typed_then(cx, |env| {
            let paths = [env.path("notes.txt"), env.path("readme.md")];
            env.explorer.update(&mut env.visual, |e, cx| {
                e.set_selection(paths.iter().map(String::as_str), None, None, cx);
            });
        });
        assert_eq!(sets, kept(notes));
    }

    #[gpui_kit::test]
    fn in_quick_look_what_is_typed_in_the_comment_is_no_key_of_the_box_or_the_picture(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = pane_setup(cx);
        let rec = Recorder::with(&[], false);
        let backend: Arc<dyn Backend> = rec;
        env.visual.update(|window, cx| {
            window.activate_window();
            tags::init_with(cx, backend);
        });
        select(&mut env, "photo.bmp");
        env.visual.update(quick_look::toggle);
        env.visual.run_until_parked();
        assert!(env.dialog_open());
        let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
        let view = ql.read_with(&env.visual, quick_look::QuickLook::view);
        let block = view
            .read_with(&env.visual, |v, _| v.marks().cloned())
            .expect("the block is there");
        testing::settle(&mut env.visual, "the block's marks", |visual| {
            block.read_with(visual, |b, _| b.facts.is_some())
        });
        let picture = env.looked_as::<PictureView>();
        let placed = picture.read_with(&env.visual, |p, _| p.placed());
        let comment = block.read_with(&env.visual, |b, _| b.comment.clone());
        env.focus(&comment);
        env.type_in("1 + 1");
        assert!(env.dialog_open(), "Space did not close Quick Look");
        assert_eq!(comment.read_with(&env.visual, |c, _| c.value().to_string()), "1 + 1");
        assert_eq!(
            picture.read_with(&env.visual, |p, _| p.placed()),
            placed,
            "nothing zoomed"
        );
        // Escape in the box is the box's: it does not close Quick Look either.
        env.press("escape");
        assert!(env.dialog_open(), "Escape in the box leaves Quick Look open");
        env.press("escape");
        assert!(!env.dialog_open(), "Escape outside the box closes it");
    }

    #[gpui_kit::test]
    fn the_pane_shows_the_block_for_a_file_and_not_for_an_item_in_an_archive(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = pane_setup(cx);
        let rec = Recorder::with(&[], false);
        let backend: Arc<dyn Backend> = rec;
        env.visual.update(|_, cx| tags::init_with(cx, backend));
        select(&mut env, "notes.txt");
        let view = env.entry_view().expect("one file is shown");
        assert!(view.read_with(&env.visual, |v, _| v.marks().is_some()));
        assert!(env.has("Marks"));
        select(&mut env, "inside.txt");
        let view = env.entry_view().expect("one item is shown");
        assert!(
            view.read_with(&env.visual, |v, _| v.marks().is_none()),
            "an item in an archive has none"
        );
        select(&mut env, "gone.txt");
        let view = env.entry_view().expect("one item is shown");
        assert!(
            view.read_with(&env.visual, |v, _| v.marks().is_none()),
            "nor one in the Recycle Bin"
        );
        select(&mut env, "sub");
        let view = env.entry_view().expect("a folder is shown");
        assert!(
            view.read_with(&env.visual, |v, _| v.marks().is_some()),
            "a folder has one"
        );
    }
}
