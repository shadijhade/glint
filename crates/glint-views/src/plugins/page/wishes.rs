//! What a plugin's code asks the person for: a file or a folder of theirs, a server to reach, a web page to open, or to
//! have something done with files. They are asked for one thing at a time, over the page that it is for. What they agree to
//! have done, Glint does, and Undo takes it back.

use super::{Code, PageEvent, PluginPage};
use crate::dialogs::action_run::offer;
use crate::explorer::{Plan, PlanDone, try_explorer};
use crate::kit::prelude::*;
use crate::platform::pickers::{self, Filter, Options};
use crate::{core_bridge, dialogs, t};
use address::{About, AddressQuestion};
use glint_core::plugins::{Picks, Reply, Step, Wish};
use glint_model::format::{format_count, plural_sentence};
use glint_model::num::nearest_f64;
use glint_model::plugins::page::Progress;
use plan::PlanQuestion;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod address;
mod plan;

/// What the code of a page asks for, and what the person agreed to.
#[derive(Default)]
pub(super) struct Wishes {
    asks: Option<Asks>,
    carrying: Option<Carrying>,
}

/// What the person is asked for.
enum Asks {
    /// This, once they see whose page it is.
    Later(Wish),
    /// A file or a folder, in a window of Windows'.
    ToPick { _picks: Task<()> },
    /// What this dialog says.
    In(EntityId),
}

/// A plan that they agreed to, while it is carried out.
struct Carrying {
    /// Keeps the steps from being done that haven't been begun.
    stop: Arc<AtomicBool>,
    /// How many steps are done, and of how many.
    done: usize,
    of: usize,
    _hears: Task<()>,
}

impl PluginPage {
    /// Has the person asked for the next thing that the code wants, unless they are asked for one or what they agreed to is
    /// still being done.
    pub(super) fn next_wish(&mut self, cx: &mut Context<Self>) {
        let is_busy = self.wishes.asks.is_some() || self.wishes.carrying.is_some();
        if is_busy || self.code == Code::Over {
            return;
        }
        let wish = self.session().wish();
        if let Some(wish) = wish {
            self.wishes.asks = Some(Asks::Later(wish));
            cx.emit(PageEvent::Asks);
        }
    }

    /// Asks the person for what the code wants, if it wants anything, now that they see whose page it is.
    pub(crate) fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let later = self.wishes.asks.take_if(|asks| matches!(asks, Asks::Later(_)));
        let Some(Asks::Later(wish)) = later else {
            return;
        };
        let name: SharedString = self.plugin.title().to_owned().into();
        match wish {
            Wish::Pick { what, title, answer } => self.pick(&what, title, answer, window, cx),
            Wish::Server { address, answer } => {
                let question = AddressQuestion::new(About::Server, name, address, answer, window, cx);
                self.asks_in(&question, window, cx);
                address::show(question, window, cx);
            }
            Wish::Visit { address, answer } => {
                let question = AddressQuestion::new(About::Page, name, address, answer, window, cx);
                self.asks_in(&question, window, cx);
                address::show(question, window, cx);
            }
            Wish::Plan { title, steps, answer } => {
                let plan = (title.into(), steps);
                let question = PlanQuestion::new(cx.weak_entity(), name, plan, answer, window, cx);
                self.asks_in(&question, window, cx);
                plan::show(question, window, cx);
            }
        }
    }

    /// The person is asked in the dialog of `question`, which closes with the page. The next thing comes once it has
    /// closed.
    fn asks_in<V: 'static>(&mut self, question: &Entity<V>, window: &mut Window, cx: &mut Context<Self>) {
        let id = question.entity_id();
        self.wishes.asks = Some(Asks::In(id));
        let page = cx.weak_entity();
        window
            .observe_release(question, cx, move |_, _, cx| {
                page.update(cx, PluginPage::was_asked).ok();
            })
            .detach();
        window
            .observe_release(&cx.entity(), cx, move |_, window, cx| dialogs::close(id, window, cx))
            .detach();
    }

    /// The person has answered, or didn't want to.
    fn was_asked(&mut self, cx: &mut Context<Self>) {
        self.wishes.asks = None;
        // The second press of a double click on the question's button isn't for what was under it.
        self.settles.start_again();
        self.next_wish(cx);
    }

    /// The code runs no more, so nobody waits for an answer.
    pub(super) fn asks_no_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Asks::In(id)) = self.wishes.asks.take() {
            // It says that it has closed, which this page has to be free for.
            window.defer(cx, move |window, cx| dialogs::close(id, window, cx));
        }
    }

    /// Has the person pick `what` in a window of Windows', which says `title`.
    fn pick(
        &mut self,
        what: &Picks,
        title: Option<String>,
        answer: Reply<Option<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.plugin.title();
        let options = Options::new().owner(core_bridge::hwnd_of(window));
        let picked = match what {
            Picks::Folder => {
                let title = title.unwrap_or_else(|| t!("Pick a folder for “{name}”", name = name).into());
                pickers::open_folder(options.title(title))
            }
            Picks::File(types) => {
                let title = title.unwrap_or_else(|| t!("Pick a file for “{name}”", name = name).into());
                let mut options = options.title(title);
                if !types.is_empty() {
                    let extensions: Vec<&str> = types.iter().map(String::as_str).collect();
                    let which = t!("Files that “{name}” can use", name = name);
                    options = options.filter(Filter::new(which, &extensions));
                }
                pickers::open_file(options)
            }
        };
        let picks = cx.spawn_in(window, async move |page, cx| {
            let picked = pickers::chosen(picked, cx).await;
            answer.give(picked.map(PathBuf::from));
            page.update(cx, Self::was_asked).ok();
        });
        self.wishes.asks = Some(Asks::ToPick { _picks: picks });
    }

    /// Has these `steps` of a plan done, each with its number, as the person agreed to them. The `answer` is which of them
    /// were. That goes on, and is said, whatever becomes of the page.
    fn carry_out(
        &mut self,
        steps: Vec<(usize, Step)>,
        answer: Reply<Vec<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(explorer) = try_explorer(cx) else {
            return;
        };
        let name = self.plugin.title().to_owned();
        let (at, counts) = core_bridge::stream();
        let stop = Arc::new(AtomicBool::new(false));
        let hears = cx.spawn(async move |page, cx| {
            while let Ok(done) = counts.recv().await {
                let is_here = page.update(cx, |page, cx| {
                    if let Some(carrying) = &mut page.wishes.carrying {
                        carrying.done = done;
                        cx.notify();
                    }
                });
                if is_here.is_err() {
                    break;
                }
            }
        });
        self.wishes.carrying = Some(Carrying {
            stop: stop.clone(),
            done: 0,
            of: steps.len(),
            _hears: hears,
        });
        let plan = Plan {
            name: name.clone(),
            steps,
            stop,
            at,
        };
        let done = explorer.update(cx, |explorer, cx| explorer.carry_out(plan, cx));
        let page = cx.weak_entity();
        window
            .spawn(cx, async move |cx| {
                let done = done.await.unwrap_or_default();
                cx.update(|window, cx| {
                    say(&name, &done, window, cx);
                    answer.give(done.done);
                    page.update(cx, |page, cx| {
                        page.wishes.carrying = None;
                        page.next_wish(cx);
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
            })
            .detach();
        cx.notify();
    }

    /// Whether what the person agreed to is being done.
    pub(super) fn is_carrying_out(&self) -> bool {
        self.wishes.carrying.is_some()
    }

    /// Has no more steps done of a plan that is carried out. Whether there is one that wasn't stopped before.
    pub(super) fn stop_plan(&self) -> bool {
        let carrying = self.wishes.carrying.as_ref();
        carrying.is_some_and(|carrying| !carrying.stop.swap(true, Ordering::Relaxed))
    }

    /// How far the plan is that is carried out.
    pub(super) fn plan_progress(&self) -> Option<Progress> {
        let carrying = self.wishes.carrying.as_ref()?;
        let words = t!(
            "{n} of {total} done",
            n = format_count(carrying.done),
            total = format_count(carrying.of)
        );
        Some(Progress {
            done: nearest_f64(carrying.done),
            of: Some(nearest_f64(carrying.of)),
            text: Some(words.into()),
        })
    }
}

/// Says what was `done` for the plugin called `name`, with a button that takes it back.
fn say(name: &str, done: &PlanDone, window: &mut Window, cx: &mut App) {
    let count = done.done.len();
    if let Some(step) = done.undo {
        let words = plural_sentence(
            count,
            "“{name}” changed {n} item",
            "“{name}” changed {n} items",
            &[("name", name)],
        );
        offer(step, words.into(), window, cx);
    }
    if let Some(trouble) = done.trouble.clone() {
        let title = if count == 0 {
            t!("Nothing was changed")
        } else {
            t!("Not everything was done")
        };
        window.push_notification(Notification::error(trouble).title(title), cx);
    }
}
