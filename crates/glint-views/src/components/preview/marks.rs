//! The Marks block of the strip under a preview, in the pane and in Quick Look: one row with the items' label, their
//! tags as chips and a button for each thing that can be added, and under it their comment on one line. A part opens
//! where it is pressed: the label's dots (which stay out until they are folded away, for every item), the box that adds
//! a tag, and the comment's box, which grows. The two boxes are out while they have the keyboard or hold something
//! that isn't the items' yet. What there is to say about the marks is said in words at the end of the row, and about
//! the comment where the comment is.
//!
//! Every change goes through [`change_marks`], so it is one Undo step. What one item has is on show here, so no notice
//! comes up for a change of it ([`Told::InPlace`]). Of several, the block shows only what they share, and a notice says
//! how many were changed.
//!
//! Where the marks are kept comes from a source the block takes (`init_home`; core's
//! [`home_of`](glint_core::marks::home_of) on a blocking thread in the app), so the UI thread never asks a volume.
//!
//! While the marks are read, the block is drawn as it is for an item with none, so what is around it moves at most
//! once. A label and a tag can be put on the items from the start. A comment has to wait, as it takes the place of one
//! that isn't known yet.
//!
//! Escape in one of its boxes puts back what was there and folds the box away, with the keyboard on the button that
//! brings it out again.

mod adding;
mod comment;
mod draw;

use self::adding::{Add, AddTag, NextSuggested, PreviousSuggested};
use self::comment::{Comment, Sending};
use super::on_core::{self, TaskError};
use crate::components::row_facts;
use crate::dialogs::tags::{Told, change_marks, set_marks, shared_tags};
use crate::explorer::tags::{self, TagsChanged};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{core_bridge, state};
use glint_core::host::async_runtime::JoinError;
use glint_model::marks::{Change, Home, Marks, shown};
use gpui_kit::{FutureExt as _, Subscription, Task, actions};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::{Pin, pin};
use std::rc::Rc;
use std::time::{Duration, Instant};

actions!(
    glint_marks_block,
    [
        /// Ctrl+Enter in the comment box: save it now.
        SaveComment,
        /// Escape in either box: the comment goes back to what was there, or the tag box empties.
        PutBack
    ]
);

/// The most items a block is about: it reads each one's marks, and draws what they share.
pub(in crate::components) const MARKS_FOR: usize = 1000;
/// How long a selection that changes rests before its marks are read, when it follows another one closely. One that
/// comes after a rest, as every click does, has them read at once.
const REST: Duration = Duration::from_millis(70);
/// How long reading may take before the block says that it does.
const SLOW: Duration = Duration::from_millis(300);
/// How long the block says that a comment was saved.
const SAVED_FOR: Duration = Duration::from_secs(2);

/// The key context of the block.
pub const BOX_CONTEXT: &str = "MarksBox";

/// Where an item's marks are kept: a path to its [`Home`], asked off the UI thread.
pub type HomeSource = Rc<dyn Fn(&str) -> Pin<Box<dyn Future<Output = Option<Home>>>>>;

struct ChosenHome(HomeSource);

impl Global for ChosenHome {}

/// Makes the blocks ask `source` where marks are kept (the app asks core; tests a fake).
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
        KeyBinding::new("down", NextSuggested, Some("AddTag > Input")),
        KeyBinding::new("up", PreviousSuggested, Some("AddTag > Input")),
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

impl Facts {
    fn has_label(&self, name: &str) -> bool {
        self.label
            .as_deref()
            .is_some_and(|label| label.eq_ignore_ascii_case(name))
    }

    /// Whether there is nothing to draw of them: no label, no tag and no comment that the items share or differ in.
    fn is_bare(&self) -> bool {
        self.label.is_none() && self.tags.is_empty() && self.comment.is_none() && !self.mixed
    }
}

/// What is known of the items' marks.
enum Known {
    /// Nothing yet: reading began a moment ago.
    NotYet,
    /// Nothing yet, and it is taking long.
    Slow,
    /// They couldn't be read.
    Failed,
    /// What the items share.
    Shared(Facts),
    /// What the items before these shared. It is drawn until these are known, so that going through a list doesn't
    /// flicker.
    Before(Facts),
}

impl Known {
    /// What is drawn, where there is something to draw.
    fn facts(&self) -> Option<&Facts> {
        match self {
            Known::Shared(facts) | Known::Before(facts) => Some(facts),
            Known::NotYet | Known::Slow | Known::Failed => None,
        }
    }
}

/// The Marks block: one item's, or the selection's.
pub struct MarksBlock {
    prefix: SharedString,
    paths: Vec<String>,
    /// The marks read, by path in lower case.
    read: HashMap<String, Marks>,
    known: Known,
    home: Option<Home>,
    home_of: HomeSource,
    add_tag: Entity<AddTag>,
    comment: Comment,
    /// What was changed here last, for a screen reader to say, and how many changes there were: the same words are
    /// news again.
    news: Option<(usize, SharedString)>,
    /// The block's own place for the keyboard, for when a button it was on goes.
    focus: FocusHandle,
    /// The button that brings the tag box out, where Escape in the box leaves the keyboard.
    tag_button: FocusHandle,
    /// The button or the line that brings the comment's box out, where Escape in the box leaves the keyboard.
    comment_button: FocusHandle,
    reading: Keep<Task<()>>,
    /// When the block became about other items last, by the app's clock.
    changed: Option<Instant>,
    homing: Keep<Task<()>>,
    /// Takes "Saved" away again.
    fading: Keep<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl MarksBlock {
    /// The block for `paths`; its ids start with `prefix` (so the pane's and Quick Look's can be on screen together).
    pub fn new(paths: Vec<String>, prefix: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        let prefix = SharedString::from(prefix.to_string());
        let add_tag = cx.new(|cx| AddTag::new(prefix.clone(), window, cx));
        let comment = Comment::new(window, cx);
        let hub = tags::hub(cx);
        let subscriptions = vec![
            cx.subscribe_in(&hub, window, |this, _, event: &TagsChanged, window, cx| {
                this.changed(&event.paths, window, cx);
            }),
            cx.subscribe_in(&add_tag, window, |this, _, Add(tags): &Add, window, cx| {
                let add = Change::Tags {
                    add: tags.clone(),
                    remove: Vec::new(),
                };
                this.change(add, window, cx);
            }),
            cx.subscribe_in(
                comment.input(),
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Blur => this.save_comment(Sending::Left, window, cx),
                    // The line under the box follows what is in it, and whether it has the keyboard.
                    InputEvent::Change | InputEvent::Focus => cx.notify(),
                    InputEvent::PressEnter { .. } => {}
                },
            ),
            // The tag box is out while it is in use, which it knows.
            cx.observe(&add_tag, |_, _, cx| cx.notify()),
            // A label was renamed, another color is a tag's, or the dots were brought out or folded away elsewhere.
            cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
                if matches!(this.known, Known::Shared(_))
                    && let Some(facts) = this.shared(cx)
                {
                    this.know(Known::Shared(facts), window, cx);
                } else {
                    cx.notify();
                }
            }),
        ];
        let home_of = cx
            .try_global::<ChosenHome>()
            .map_or_else(core_home, |chosen| chosen.0.clone());
        let mut block = MarksBlock {
            prefix,
            paths,
            read: HashMap::new(),
            known: Known::NotYet,
            home: None,
            home_of,
            add_tag,
            comment,
            news: None,
            focus: cx.focus_handle(),
            tag_button: cx.focus_handle().tab_stop(true),
            comment_button: cx.focus_handle().tab_stop(true),
            reading: Keep::default(),
            changed: None,
            homing: Keep::default(),
            fading: Keep::default(),
            _subscriptions: subscriptions,
        };
        block.refresh(false, window, cx);
        // Let go before the focus left the comment (the selection changed, Back, the tab closed), the block is gone
        // when the window says so at its next draw: what was typed is saved here instead.
        let window_handle = window.window_handle();
        cx.on_release(move |block, cx| {
            let Some((_, change)) = block.comment.send(Sending::Last, cx) else {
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

    /// Whether it shows the items' marks, or has told that it can't yet.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        !matches!(self.known, Known::NotYet)
    }

    /// Makes the block about `paths` instead. Its boxes stay: a comment typed in one is saved on the items it was
    /// typed for. What the new ones share is worked out at once when the selection rested before it came, and once it
    /// has rested when it is one of a run: until then the block shows what it did, so a drag over a list reads nothing
    /// on its way.
    pub fn set_paths(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        if self.paths == paths {
            return;
        }
        self.save_comment(Sending::Last, window, cx);
        self.comment.leave_items(cx);
        self.add_tag.update(cx, |add_tag, cx| add_tag.clear(window, cx));
        self.news = None;
        self.paths = paths.to_vec();
        let known = match std::mem::replace(&mut self.known, Known::NotYet) {
            Known::Shared(facts) | Known::Before(facts) => Known::Before(facts),
            Known::Slow => Known::Slow,
            Known::NotYet | Known::Failed => Known::NotYet,
        };
        self.know(known, window, cx);
        let now = cx.background_executor().now();
        let before = self.changed.replace(now);
        let in_a_run = before.is_some_and(|before| now.saturating_duration_since(before) < REST);
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            if in_a_run {
                cx.background_executor().timer(REST).await;
            }
            this.update_in(cx, |this, window, cx| this.refresh(false, window, cx))
                .ok();
        }));
    }

    /// Reads the marks again: the items were written since, and may not have brought theirs along.
    pub fn renew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(true, window, cx);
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
        let mut before = std::mem::take(&mut self.read);
        let mut asked = Vec::new();
        for path in &self.paths {
            let key = path.to_lowercase();
            let marks = held.remove(&key).or_else(|| before.remove(&key));
            if force || marks.is_none() {
                asked.push(path.clone());
            }
            if let Some(marks) = marks {
                self.read.insert(key, marks);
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
            let mut call = pin!(core_bridge::call(call));
            let in_time = call.as_mut().with_timeout(SLOW, cx.background_executor()).await;
            let read = if let Ok(read) = in_time {
                read
            } else {
                this.update_in(cx, Self::is_slow).ok();
                call.await
            };
            this.update_in(cx, |this, window, cx| this.arrived(&asked, read, window, cx))
                .ok();
        }));
    }

    /// Takes what is known of the marks now, and tells the boxes.
    fn know(&mut self, known: Known, window: &mut Window, cx: &mut Context<Self>) {
        let have = match &known {
            Known::Shared(facts) => {
                self.comment.give(facts.comment.as_deref(), facts.mixed, window, cx);
                facts.tags.clone()
            }
            // The comment is drawn until these items' is known, as the rest is.
            Known::Before(_) => Vec::new(),
            Known::NotYet | Known::Slow | Known::Failed => {
                self.comment.give(None, false, window, cx);
                Vec::new()
            }
        };
        self.add_tag
            .update(cx, |add_tag, cx| add_tag.set_have(have, window, cx));
        self.known = known;
        cx.notify();
    }

    /// Reading takes long: what the items before these shared isn't shown any longer.
    fn is_slow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.known, Known::Shared(_)) {
            self.know(Known::Slow, window, cx);
        }
    }

    /// The marks of `asked` were read, or couldn't be.
    fn arrived(
        &mut self,
        asked: &[String],
        read: Result<Vec<Marks>, JoinError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(marks) => {
                self.read
                    .extend(asked.iter().map(|path| path.to_lowercase()).zip(marks));
                self.settled(window, cx);
            }
            Err(error) => {
                glint_core::crash::note(format_args!("couldn't read the marks: {error}"));
                self.fail(window, cx);
            }
        }
    }

    /// Nothing is known of the marks: what was may have changed since.
    fn fail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read.clear();
        self.know(Known::Failed, window, cx);
    }

    /// Reads the marks once more, after they couldn't be.
    fn read_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_a_box = self.comment.has_keyboard(window, cx) || self.add_tag.read(cx).has_keyboard(window, cx);
        if !in_a_box && self.focus.contains_focused(window, cx) {
            // It was on the button, which goes now: it stays in the block.
            window.focus(&self.focus, cx);
        }
        self.know(Known::NotYet, window, cx);
        self.refresh(true, window, cx);
    }

    /// The hub said marks changed on `paths`: read ours again if any is one of them.
    fn changed(&mut self, paths: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let own: HashSet<String> = self.paths.iter().map(|p| p.to_lowercase()).collect();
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
            .map(|p| self.read.get(&p.to_lowercase()))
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

    /// The marks of all the items are in: they go to the boxes, and where they are kept is asked.
    fn settled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(facts) = self.shared(cx) {
            self.know(Known::Shared(facts), window, cx);
            self.ask_home(cx);
        } else {
            glint_core::crash::note(format_args!("fewer marks were read than asked for"));
            self.fail(window, cx);
        }
    }

    /// Asks where the marks are kept: once for the first marked item, again after each change. Known limit: a selection
    /// of many says the first one's home. Asking for each would fix it, if that ever misleads.
    fn ask_home(&mut self, cx: &mut Context<Self>) {
        let first = self
            .paths
            .iter()
            .find(|p| self.read.get(&p.to_lowercase()).is_some_and(|m| !m.is_empty()));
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

    fn change(&self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let told = self.told(cx);
        change_marks(window, cx, self.paths.clone(), change, told, |_, _, _| {});
    }

    /// What tells of a change of the label or the tags that is made here.
    fn told(&self, cx: &Context<Self>) -> Told {
        if self.paths.len() != 1 {
            return Told::ByNotice;
        }
        let this = cx.weak_entity();
        Told::InPlace(Rc::new(move |said, cx| {
            this.update(cx, |this, cx| {
                let before = this.news.take().map_or(0, |(nth, _)| nth);
                this.news = Some((before + 1, said));
                cx.notify();
            })
            .ok();
        }))
    }

    /// Puts the label on the items, or takes it off when it is theirs. None takes off whichever they have.
    pub(super) fn press_label(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(name) = name
            && !matches!(&self.known, Known::Shared(facts) if facts.has_label(name))
        {
            self.change(Change::Label(Some(name.to_string())), window, cx);
            return;
        }
        // Off: a label that is a 0.16 color tag goes as the tag it is (`marking::take_label_off`).
        let marks: Vec<Marks> = self
            .paths
            .iter()
            .map(|p| self.read.get(&p.to_lowercase()).cloned().unwrap_or_default())
            .collect();
        let labels = state::settings(cx).labels.clone();
        crate::marking::take_label_off(self.paths.clone(), &marks, &labels, &self.told(cx), window, cx);
    }

    fn remove_tag(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let remove = Change::Tags {
            add: Vec::new(),
            remove: vec![tag.to_string()],
        };
        self.change(remove, window, cx);
    }

    /// Sends the comment, if there is something to save.
    fn save_comment(&mut self, why: Sending, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some((turn, change)) = self.comment.send(why, cx) else {
            return;
        };
        let this = cx.weak_entity();
        // The comment's line says itself that it is saved, unless the block goes on to other items.
        let told = if self.paths.len() == 1 && why != Sending::Last {
            Told::InPlace(Rc::new(|_, _| {}))
        } else {
            Told::ByNotice
        };
        change_marks(window, cx, self.paths.clone(), change, told, move |taken, _, cx| {
            this.update(cx, |this, cx| this.comment_answered(turn, taken, cx)).ok();
        });
    }

    fn comment_answered(&mut self, turn: u64, taken: bool, cx: &mut Context<Self>) {
        self.comment.answered(turn, taken);
        cx.notify();
        if taken {
            self.fading.hold(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVED_FOR).await;
                this.update(cx, |this, cx| {
                    this.comment.forget_saved();
                    cx.notify();
                })
                .ok();
            }));
        }
    }

    /// Brings the comment's box out: it is drawn while it has the keyboard.
    fn write_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comment.input().update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Escape: the comment goes back to what was there (or the tag box is emptied), and the keyboard goes to what
    /// brings the box out again, which folds the box away.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment.has_keyboard(window, cx) {
            self.comment.put_back(window, cx);
            window.focus(&self.comment_button, cx);
        } else {
            self.add_tag.update(cx, |add_tag, cx| add_tag.clear(window, cx));
            window.focus(&self.tag_button, cx);
        }
        cx.notify();
    }
}

/// The id of one part of the block, under the place's prefix.
fn marks_id(prefix: &str, part: &str) -> SharedString {
    SharedString::from(format!("{prefix}-marks-{part}"))
}

#[cfg(test)]
mod tests;
