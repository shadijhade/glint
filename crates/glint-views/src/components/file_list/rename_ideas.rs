//! Better names for the item being renamed, in a list beside its box, which is the list's or the grid's.
//!
//! They come a moment after the box and only when there are some (`Explorer::better_names`), and go as soon as another
//! name is typed: who knows the name isn't kept from writing it. Down and Up put them in the box, for Enter to take or
//! for changing them first. A click takes one at once.

use super::rename::{Step, selection_end};
use crate::components::suggestion_list::{self, Place, suggestion};
use crate::explorer::{Explorer, TabId};
use crate::kit::one_line;
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Region};
use glint_model::better_names::{Idea, Origin};
use gpui_kit::Task;
use gpui_kit::accesskit::Live;
use std::path::Path;
use std::time::Duration;

actions!(
    glint_rename,
    [
        /// Down in the rename box: the next better name.
        NextIdea,
        /// Up in the rename box: the better name before, and from the first one what was in the box.
        PreviousIdea,
    ]
);

/// A box is open for this long before its item is looked into: many names are being typed by then.
const BEAT: Duration = Duration::from_millis(200);
/// The height of one name, in spacing units.
const ROW: f32 = 7.;
/// The list is as wide as the box, and at least this, in spacing units.
const LEAST_WIDE: f32 = 60.;
/// A longer name ends in "…", in spacing units.
const MOST_WIDE: f32 = 120.;

/// This name was clicked: the item takes it. The box has it, with so much of it selected as when the box opened, so that
/// a name that can't be is there to be changed.
pub(crate) struct Taken(pub(crate) String, pub(crate) usize);

/// The better names beside a rename box, drawn as a child of the box.
pub(crate) struct NameIdeas {
    ideas: Vec<Idea>,
    /// The one the arrows have put in the box.
    chosen: Option<usize>,
    /// What was in the box before that.
    typed: String,
    dir: bool,
    looking: Task<()>,
}

impl EventEmitter<Taken> for NameIdeas {}

impl NameIdeas {
    /// The ideas for the item at `path` in `tab`, called `name`, a folder when `dir`.
    pub(crate) fn new(
        explorer: &Entity<Explorer>,
        tab: TabId,
        path: &Path,
        (name, dir): (&str, bool),
        cx: &mut Context<Self>,
    ) -> Self {
        let (explorer, path) = (explorer.downgrade(), path.to_path_buf());
        let looking = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BEAT).await;
            let Ok(ideas) = explorer.update(cx, |explorer, cx| explorer.better_names(tab, &path, cx)) else {
                return;
            };
            let ideas = ideas.await;
            this.update(cx, |this, cx| {
                this.ideas = ideas;
                cx.notify();
            })
            .ok();
        });
        Self {
            ideas: Vec::new(),
            chosen: None,
            typed: name.to_owned(),
            dir,
            looking,
        }
    }

    /// An arrow in the box, which holds `typed`: the name it puts there, and how much of it is selected, as when the box
    /// opened. `None` when there is no idea that way, and the arrow does what it does in any box.
    pub(crate) fn step(&mut self, step: Step, typed: &str, cx: &mut Context<Self>) -> Option<(String, usize)> {
        let to = match (self.chosen, step) {
            (None, Step::Next) if !self.ideas.is_empty() => Some(0),
            (None, _) => return None,
            (Some(at), Step::Next) => Some((at + 1).min(self.ideas.len().saturating_sub(1))),
            (Some(at), Step::Previous) => at.checked_sub(1),
        };
        if self.chosen.is_none() {
            typed.clone_into(&mut self.typed);
        }
        Some(self.choose(to, cx))
    }

    /// Chooses the idea at `to`, or what was in the box before: that name, and how much of it is selected.
    fn choose(&mut self, to: Option<usize>, cx: &mut Context<Self>) -> (String, usize) {
        self.chosen = to;
        cx.notify();
        let name = self.in_the_box().to_owned();
        let end = selection_end(&name, self.dir);
        (name, end)
    }

    /// What the box holds as long as nothing else is typed.
    fn in_the_box(&self) -> &str {
        let chosen = self.chosen.and_then(|at| self.ideas.get(at));
        chosen.map_or(&self.typed, |idea| &idea.name)
    }

    /// The box holds `typed` now. Another name than these is on its way: they go, and nothing is looked into for more.
    pub(crate) fn heard(&mut self, typed: &str, cx: &mut Context<Self>) {
        if typed != self.in_the_box() {
            self.ideas.clear();
            self.chosen = None;
            self.looking = Task::ready(());
            cx.notify();
        }
    }

    fn row(&self, at: usize, idea: &Idea, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (name, origin) = (SharedString::from(idea.name.clone()), said(idea.origin));
        suggestion(("rename-idea", at), name.clone(), self.chosen == Some(at), t)
            .aria_description(origin.clone())
            .test_support()
            .h(space(ROW))
            .gap(space(4.))
            .on_click(cx.listener(move |this, _, _, cx| {
                let (name, end) = this.choose(Some(at), cx);
                cx.emit(Taken(name, end));
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(("rename-idea-name", at), isolate(name))),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(origin),
            )
            .into_any_element()
    }

    /// The names under the box, or over it where there is no room below.
    fn list(&self, of_box: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = &theme::tokens(cx).clone();
        let rows: Vec<AnyElement> = self
            .ideas
            .iter()
            .enumerate()
            .map(|(at, idea)| self.row(at, idea, t, cx))
            .collect();
        let tall = suggestion_list::height(rows.len(), ROW, window);
        let place = Place::beside(of_box, of_box, tall, window.viewport_size());
        let least = space(LEAST_WIDE).to_pixels(window.rem_size());
        // For translators: the name of the list, which a screen reader says when it comes up beside the box in which a
        // file is renamed. In it are names that may suit the file better than the one it has
        let list = suggestion_list::list("rename-ideas", t!("Better names"), cx)
            // It comes by itself, beside a box that has the keyboard.
            .aria_live(Live::Polite)
            .test_support()
            .min_w(of_box.size.width.max(least))
            .max_w(space(MOST_WIDE))
            .text_size(theme::size::SM)
            .children(rows);
        place.put(of_box, of_box, "rename-ideas", list, Z_HINTS)
    }
}

impl Render for NameIdeas {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let list = (!self.ideas.is_empty()).then(|| {
            fitted(move |of_box, window, cx| {
                me.update(cx, |this, cx| Region::Sheet.within(|| this.list(of_box, window, cx)))
            })
            .size_full()
        });
        div().absolute().inset_0().children(list)
    }
}

/// What an idea was made from, beside its name.
fn said(origin: Origin) -> SharedString {
    match origin {
        // For translators: these say where a better name comes from, small beside it, when a file is renamed. Here: what
        // is written in a document, such as its title
        Origin::Text => t!("From its text"),
        // For translators: beside a better name for a song, made of its artist and title, or of its number and title
        Origin::Tags => t!("From its tags"),
        // For translators: beside a better name for a program: "Glint 1.6.exe"
        Origin::Program => t!("Name and version"),
        // For translators: beside a better name for an archive: that of the only folder in it
        Origin::Inside => t!("The folder in it"),
        Origin::Taken => t!("Date taken"),
        // For translators: beside a better name that is the one the file has, without "%20", "_" or " (1)"
        Origin::Tidied => t!("Tidied up"),
        // For translators: beside a better name for a copy: "plan v3" for the copy of "plan v2"
        Origin::Version => t!("Next version"),
        // For translators: beside a better name for a copy: "plan 2026-12-23"
        Origin::Dated => t!("With today's date"),
    }
}
