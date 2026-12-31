//! What the person chooses from a plugin (`crate::plugins`), and the dialogs that come of it: the question before a plugin
//! runs for the first time or with more than was agreed to (`question`), and the page that its code shows (`page`).
//!
//! None of them comes up at the press that asked for it: the plugin's files are read first, and its code takes its time.
//! So nothing answers one at first (`plugins::settles`), and they come up one after another: a screen reader's press on a
//! button goes to what is on top there, which would be the button of another if they lay over each other.
//!
//! Until then more can be chosen. What is chosen from one plugin runs one after another, and one question is about all of
//! it.

use crate::components::menus::{self, MenuHost};
use crate::components::plugin_beside;
use crate::explorer::PageBeside;
use crate::kit::prelude::*;
use crate::platform::file_dialog;
use crate::plugins::making::{Fault, edit_button};
use crate::plugins::page::PageEvent;
use crate::plugins::{self, Came, Opens};
use crate::{core_bridge, t};
use glint_core::plugins::{Question, Shows};
use glint_model::custom::Target;
use glint_model::plugins::{Agreed, Plugin};
use page::PageDialog;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

pub(crate) mod faults;
mod grants;
pub mod market;
mod page;
mod question;
mod rights;
mod sides;

#[cfg(test)]
mod tests;

/// How long a command has to show something before a dialog says that it is under way.
const SLOW: Duration = Duration::from_millis(600);

/// Runs the command `label` of the plugin in the folder called `plugin` on `targets`. The person knows it as `title`. They
/// are asked first unless they agreed to all that the plugin needs now.
pub fn run(
    plugin: String,
    label: String,
    title: SharedString,
    targets: Arc<[Target]>,
    window: &mut Window,
    cx: &mut App,
) {
    let is_beside = !file_dialog::is_one(cx) && plugins::known(cx).read(cx).is_beside(&plugin, &label);
    if is_beside {
        let shows = (Shows::Command, label);
        return plugin_beside::open(PageBeside { plugin, shows, targets }, cx);
    }
    let command = Chosen { label, title, targets };
    // Chosen again because nothing seemed to happen: a large plugin takes a while to read, and its code to show something.
    let is_there = cx.try_global::<Waiting>().is_some_and(|waiting| {
        let chosen = waiting
            .chosen
            .get(&plugin)
            .is_some_and(|chosen| chosen.contains(&command));
        chosen || waiting.pages().any(|page| page.read(cx).is_of(&plugin, &command, cx))
    });
    if is_there {
        return;
    }
    let chosen = &mut cx.default_global::<Waiting>().chosen;
    let chosen = chosen.entry(plugin.clone()).or_default();
    chosen.push_back(command);
    if chosen.len() == 1 {
        let agreed = plugins::agreed_to(&plugin, cx);
        run_waiting(plugin, agreed, window, cx);
    }
}

/// Has the code of `plugin` do the `function` that it has found something called `title` with.
pub(crate) fn lead(plugin: Plugin, title: SharedString, function: &dyn Opens, window: &mut Window, cx: &mut App) {
    let (events, heard) = core_bridge::stream();
    match function.open(events) {
        Ok(session) => {
            let dialog = cx.new(|cx| PageDialog::new(plugin, title.clone(), None, session, heard, window, cx));
            follow(&dialog, title, window, cx);
        }
        Err(error) => did_not_run(&plugin.id, &title, &(&error).into(), window, cx),
    }
}

/// Asks the person to agree to what the plugin in the folder called `id` does by itself, if they haven't. They know it as
/// `title`.
pub(crate) fn allow(id: String, title: SharedString, window: &mut Window, cx: &mut App) {
    let agreed = plugins::agreed_to(&id, cx);
    let asked = plugins::backend(cx).question(id.clone(), agreed);
    window
        .spawn(cx, async move |cx| {
            let question = asked.await;
            cx.update(|window, cx| match question {
                Ok(Some(question)) => ask(question, window, cx),
                Ok(None) => plugins::look_again(cx),
                Err(error) => did_not_run(&id, &title, &(&error).into(), window, cx),
            })
            .ok();
        })
        .detach();
}

/// Asks the person the `question` that keeps a plugin from showing something where they are. Whoever shows that hears of
/// their yes (`plugins::Known`).
pub(crate) fn ask(question: Box<Question>, window: &mut Window, cx: &mut App) {
    comes_up(Next::Ask(question), window, cx);
}

/// A command of a plugin and what it was chosen for.
#[derive(Clone, PartialEq, Eq)]
struct Chosen {
    label: String,
    title: SharedString,
    targets: Arc<[Target]>,
}

/// What has yet to run, to be asked or to be shown.
#[derive(Default)]
struct Waiting {
    /// What was chosen from the plugin in the folder of this name, in the order it was chosen in. The first of it is about
    /// to run, or asked about.
    chosen: HashMap<String, VecDeque<Chosen>>,
    /// The commands that run and have shown nothing yet.
    unseen: Vec<Entity<PageDialog>>,
    /// Whether a dialog of a plugin is open.
    is_open: bool,
    /// Those that come up after it.
    next: VecDeque<Next>,
}

impl Global for Waiting {}

impl Waiting {
    /// The commands that nobody has seen anything of.
    fn pages(&self) -> impl Iterator<Item = &Entity<PageDialog>> {
        let next = self.next.iter().filter_map(|next| match next {
            Next::Show(dialog) => Some(dialog),
            Next::Ask(_) => None,
        });
        self.unseen.iter().chain(next)
    }
}

/// A dialog that comes up.
enum Next {
    Ask(Box<Question>),
    Show(Entity<PageDialog>),
}

/// Runs all that was chosen from `plugin`, one after another, if the plugin needs no more than was `agreed` to, and else
/// asks.
fn run_waiting(plugin: String, agreed: Option<Agreed>, window: &mut Window, cx: &mut App) {
    let waiting = &mut cx.default_global::<Waiting>().chosen;
    let Some(next) = waiting.get(&plugin).and_then(VecDeque::front).cloned() else {
        waiting.remove(&plugin);
        return;
    };
    let (events, heard) = core_bridge::stream();
    let shows = (Shows::Command, next.label.clone());
    let opening = plugins::backend(cx).open(plugin.clone(), shows, next.targets.clone(), agreed.clone(), events);
    window
        .spawn(cx, async move |cx| {
            let opened = opening.await;
            cx.update(|window, cx| {
                match opened {
                    Ok(Came::Started) => {}
                    Ok(Came::Runs { plugin, session }) => {
                        let title = next.title.clone();
                        let dialog = cx
                            .new(|cx| PageDialog::new(*plugin, title.clone(), Some(next), session, heard, window, cx));
                        follow(&dialog, title, window, cx);
                    }
                    Ok(Came::Ask(question)) => return comes_up(Next::Ask(question), window, cx),
                    Err(error) => did_not_run(&plugin, &next.title, &(&error).into(), window, cx),
                }
                if let Some(waiting) = cx.default_global::<Waiting>().chosen.get_mut(&plugin) {
                    waiting.pop_front();
                }
                run_waiting(plugin, agreed, window, cx);
            })
            .ok();
        })
        .detach();
}

/// Says that the command called `title` of the plugin called `plugin` didn't run, and why.
fn did_not_run(plugin: &str, title: &SharedString, fault: &Fault, window: &mut Window, cx: &mut App) {
    let title = t!("Couldn't run “{name}”", name = title);
    let notice = Notification::error(isolate(fault.why.clone())).title(title);
    let notice = match fault.spot_for(plugin, cx) {
        Some(spot) => {
            let plugin = plugin.to_owned();
            notice.action(move |_, _, _| edit_button("plugin-edit", &plugin, Some(spot.clone())))
        }
        None => notice,
    };
    window.push_notification(notice, cx);
}

/// Has `dialog`, which is of the command called `title`, come up once there is something to see on its page, or the command
/// has taken a while.
fn follow(dialog: &Entity<PageDialog>, title: SharedString, window: &mut Window, cx: &mut App) {
    cx.default_global::<Waiting>().unseen.push(dialog.clone());
    let page = dialog.read(cx).page().clone();
    // Nothing here holds it: once it has closed, the command ends.
    let (shown, slow) = (dialog.downgrade(), dialog.downgrade());
    let subscription = window.subscribe(&page, cx, move |_, event, window, cx| {
        let Some(dialog) = shown.upgrade() else {
            return;
        };
        match event {
            PageEvent::IsSeen => is_seen(&dialog, window, cx),
            PageEvent::Asks => {
                is_seen(&dialog, window, cx);
                dialog.update(cx, |dialog, cx| dialog.ask(window, cx));
            }
            PageEvent::Again => dialog.update(cx, |dialog, cx| dialog.runs_again(window, cx)),
            PageEvent::Closes(how) => {
                let plugin = dialog.read(cx).page().read(cx).plugin().id.clone();
                closes(&dialog, window, cx);
                if let Err(stopped) = how {
                    did_not_run(&plugin, &title, &stopped.into(), window, cx);
                }
            }
        }
    });
    subscription.detach();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(SLOW).await;
            if let Some(dialog) = slow.upgrade() {
                cx.update(|window, cx| is_seen(&dialog, window, cx)).ok();
            }
        })
        .detach();
}

/// Has `dialog` come up, unless it comes up next. One that is up gives the keyboard to what is on its page.
fn is_seen(dialog: &Entity<PageDialog>, window: &mut Window, cx: &mut App) {
    let unseen = &mut cx.default_global::<Waiting>().unseen;
    if let Some(at) = unseen.iter().position(|unseen| unseen == dialog) {
        let dialog = unseen.remove(at);
        comes_up(Next::Show(dialog), window, cx);
    } else {
        dialog.update(cx, |dialog, cx| dialog.takes_keyboard(window, cx));
    }
}

/// Closes `dialog`, or has it never come up.
fn closes(dialog: &Entity<PageDialog>, window: &mut Window, cx: &mut App) {
    let waiting = cx.default_global::<Waiting>();
    waiting.unseen.retain(|unseen| unseen != dialog);
    let is_other = |next: &Next| !matches!(next, Next::Show(shown) if shown == dialog);
    waiting.next.retain(is_other);
    super::close(dialog.entity_id(), window, cx);
}

/// Shows `next` once no other dialog of a plugin is open.
fn comes_up(next: Next, window: &mut Window, cx: &mut App) {
    let waiting = cx.default_global::<Waiting>();
    waiting.next.push_back(next);
    if !waiting.is_open {
        next_comes_up(window, cx);
    }
}

/// Shows the next dialog, if there is one. Each says with this that it has closed.
fn next_comes_up(window: &mut Window, cx: &mut App) {
    let waiting = cx.default_global::<Waiting>();
    let next = waiting.next.pop_front();
    waiting.is_open = next.is_some();
    let Some(next) = next else {
        return;
    };
    // A menu that is open would lie over it, and give the keyboard to the files under it.
    if let Some(menus) = menus::host(cx) {
        menus.update(cx, MenuHost::close);
    }
    match next {
        Next::Ask(question) => {
            let chosen = &cx.default_global::<Waiting>().chosen;
            let first = chosen.get(&question.plugin.id).and_then(VecDeque::front);
            let first = first.map(|chosen| chosen.label.clone());
            question::show(*question, first, window, cx);
        }
        Next::Show(dialog) => page::show(&dialog, window, cx),
    }
}
