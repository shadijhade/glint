//! The question where Glint's data goes. The first copy of it runs here, while Glint does, and can be stopped; then
//! Glint starts again to finish it. Data that is in the folder already can be used as it is.

use super::{Error, Place, Plan, Source, path_of};
use crate::components::settings::Fetch;
use crate::components::settings::tools::{describe_progress, progress_bar};
use crate::dialogs::action_run::{self, choices};
use crate::dialogs::{self, cancel_button, last_line, main_action};
use crate::kit::prelude::*;
use crate::kit::{breaks_at_folders, spoken};
use crate::platform::pickers;
use crate::startup::start_again;
use crate::updater::{self, Policy};
use crate::{core_bridge, t, theme};
use glint_core::data_folder::{chosen, is_missing};
use glint_core::fsx::on_other_computer;
use glint_core::recycle::has_no_bin;
use glint_model::format::format_size;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The progress is drawn again no sooner than this.
const DRAWN_EVERY: Duration = Duration::from_millis(50);

/// Where the question stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// No folder is picked.
    Asking,
    /// One is, and what it takes is being worked out.
    Planning,
    /// The person decides.
    Picked(Plan),
    /// The answer is being done.
    Working(Plan),
}

/// What becomes of the data that is in the folder already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum There {
    /// The next start uses it.
    Used,
    /// This Glint's data comes in its place.
    Replaced,
}

/// The dialog.
pub(super) struct Dialog {
    source: Arc<dyn Source>,
    stage: Stage,
    there: There,
    /// The bytes copied so far.
    copied: u64,
    /// Why what was tried last came to nothing.
    error: Option<SharedString>,
    stop: Arc<AtomicBool>,
}

impl Dialog {
    fn new(source: Arc<dyn Source>, cx: &mut Context<Self>) -> Self {
        // A copy ends with the window that shows it.
        cx.on_release(|this, _| this.stop.store(true, Ordering::Relaxed))
            .detach();
        Self {
            source,
            stage: Stage::Asking,
            there: There::Replaced,
            copied: 0,
            error: None,
            stop: Arc::default(),
        }
    }

    fn is_working(&self) -> bool {
        matches!(self.stage, Stage::Working(_))
    }

    /// Whether the answer can be given: there is room for a copy, where there is one.
    fn is_ready(&self) -> bool {
        matches!(&self.stage, Stage::Picked(plan) if self.there == There::Used || plan.fits())
    }

    /// Has the person pick a folder.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.source.pick(core_bridge::hwnd_of(window));
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = pickers::chosen(picked, cx).await {
                this.update(cx, |this, cx| this.plan(Place::Chosen(folder.into()), cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Works out what it takes to have the data in the place `picked`.
    fn plan(&mut self, picked: Place, cx: &mut Context<Self>) {
        let planned = self.source.plan(picked);
        self.stage = Stage::Planning;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let planned = planned.await;
            this.update(cx, |this, cx| {
                match planned {
                    Ok(plan) => this.offer(plan),
                    Err(error) => this.fail(Stage::Asking, &error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks about `plan`. What the last move left there is older than what this Glint has, so that isn't what is used
    /// unless the person says so.
    fn offer(&mut self, plan: Plan) {
        if plan.bytes.is_none() && !plan.has_data && plan.to != Place::Usual {
            self.stage = Stage::Asking;
            self.error = Some(t!(
                "There is no data of Glint's in this folder, and none to copy to it while the old folder can't be found."
            ));
            return;
        }
        self.there = if plan.bytes.is_none() || (plan.has_data && !plan.is_old) {
            There::Used
        } else {
            There::Replaced
        };
        self.stage = Stage::Picked(plan);
    }

    fn fail(&mut self, back_to: Stage, error: &Error) {
        self.stage = back_to;
        self.error = Some(error.to_string().into());
    }

    /// Does what the person decided, then has Glint start again.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        let Stage::Picked(plan) = self.stage.clone() else {
            return;
        };
        self.stage = Stage::Working(plan.clone());
        self.error = None;
        self.copied = 0;
        self.stop = Arc::default();
        let done = match self.there {
            There::Used => self.source.use_data_at(plan.to.clone()),
            There::Replaced => {
                let (progress, heard) = core_bridge::stream();
                Self::follow(heard, cx);
                self.source.copy(plan.clone(), self.stop.clone(), progress)
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(()) => {
                        this.stage = Stage::Picked(plan);
                        dialogs::close(cx.entity_id(), window, cx);
                        // The question that quitting asks can come up, over what was under this one.
                        window.defer(cx, start_again);
                    }
                    Err(Error::Cancelled) => this.stage = Stage::Picked(plan),
                    Err(error) => this.fail(Stage::Picked(plan), &error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Shows how many bytes are copied, as they are `heard` of.
    fn follow(heard: async_channel::Receiver<u64>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(mut copied) = heard.recv().await {
                while let Ok(later) = heard.try_recv() {
                    copied = later;
                }
                let is_shown = this.update(cx, |this, cx| {
                    this.copied = copied;
                    cx.notify();
                });
                if is_shown.is_err() {
                    return;
                }
                cx.background_executor().timer(DRAWN_EVERY).await;
            }
        })
        .detach();
    }

    /// Ends the copy. What there is of it goes away.
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop.store(true, Ordering::Relaxed);
        cx.notify();
    }
}

impl Dialog {
    /// The folder that is picked, or the one with the data until then, and what picks another.
    fn folder_line(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let (path, is_picked) = match &self.stage {
            Stage::Picked(plan) | Stage::Working(plan) => (path_of(&plan.to), true),
            Stage::Asking | Stage::Planning => {
                let now = chosen().map_or(Place::Usual, |folder| Place::Chosen(folder.to_path_buf()));
                (path_of(&now), false)
            }
        };
        let name = if is_picked {
            t!("New data folder")
        } else {
            t!("Current data folder")
        };
        let is_busy = matches!(self.stage, Stage::Planning | Stage::Working(_));
        align_row(3.)
            .child(
                col()
                    .id("data-folder-path")
                    .role(Role::Group)
                    .aria_label(name.clone())
                    .aria_description(path.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(name),
                    )
                    .child(div().text_start().child(breaks_at_folders(isolate(path)))),
            )
            .when(is_picked, |line| {
                line.child(
                    Button::new("data-folder-pick")
                        .outline()
                        .label(t!("Choose…"))
                        .disabled(is_busy)
                        .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
                )
            })
    }

    /// What it takes to have the data in the folder that is picked.
    fn plan_block(&self, plan: &Plan, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let path = path_of(&plan.to);
        let mut notes = Vec::new();
        if plan.has_data && plan.is_old {
            notes.push(t!(
                "This is the old data folder. What is in it is older than what Glint has now."
            ));
        }
        if self.there == There::Replaced {
            notes.push(size_words(plan));
        }
        notes.push(match self.there {
            There::Replaced => {
                t!("Glint starts again to finish this. The data also stays in the old folder until you delete it.")
            }
            There::Used if plan.has_data => {
                t!("Glint starts again with the data in this folder. The data that it uses now stays where it is.")
            }
            There::Used => t!("Glint starts again with its default settings."),
        });
        if has_no_bin(&path) {
            notes.push(t!(
                "Glint needs this folder at every start. Without it, Glint has its default settings and saves nothing."
            ));
        }
        if on_other_computer(&path) && keeps_updates(cx) {
            notes.push(t!(
                "This folder is on another computer. Windows may ask you before it starts an update of Glint from there."
            ));
        }
        col()
            .gap(space(3.))
            .when(plan.has_data && plan.bytes.is_some(), |block| {
                block.child(self.there_choice(plan, cx))
            })
            .children(notes.into_iter().enumerate().map(|(at, note)| {
                said(("data-folder-note", at), note)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
            }))
            .children(self.no_room(plan, t))
    }

    /// What becomes of the data that is in the folder already.
    fn there_choice(&self, plan: &Plan, cx: &mut Context<Self>) -> AnyElement {
        let replaced = if plan.has_bin {
            t!("The data in it goes to the Recycle Bin")
        } else {
            t!("The data in it is deleted for good")
        };
        choices::<Self, There>(
            "data-folder-there",
            t!("There is data of Glint's in this folder"),
            self.there,
            vec![
                action_run::Choice::new(There::Used, t!("Use the data in this folder"))
                    .hint(t!("With the settings and everything else it has")),
                action_run::Choice::new(There::Replaced, t!("Copy the data of this Glint")).hint(replaced),
            ],
            2,
            |this, there, _, _| this.there = there,
            cx,
        )
        .into_any_element()
    }

    /// That there isn't room for the copy.
    fn no_room(&self, plan: &Plan, t: &theme::Tokens) -> Option<AnyElement> {
        let (need, free) = (plan.bytes?, plan.free?);
        (self.there == There::Replaced && !plan.fits()).then(|| {
            let line = t!(
                "Not enough space there: it needs {need}, and has {free}",
                need = format_size(need),
                free = format_size(free)
            );
            alert("data-folder-no-room", line, t)
        })
    }

    /// The buttons. The one that goes on is the last.
    fn buttons(&self, cx: &mut Context<Self>) -> Vec<Button> {
        if self.is_working() {
            let stop = Button::new("data-folder-stop")
                .outline()
                .icon(IconName::Square)
                .label(t!("Stop"))
                .disabled(self.there == There::Used || self.stop.load(Ordering::Relaxed))
                .on_click(cx.listener(|this, _, _, cx| this.stop(cx)));
            return vec![stop];
        }
        let is_planning = self.stage == Stage::Planning;
        let is_picked = matches!(self.stage, Stage::Picked(_));
        let usual = (!is_picked && chosen().is_some()).then(|| {
            Button::new("data-folder-usual")
                .outline()
                .label(t!("Use the usual folder"))
                .disabled(is_planning)
                .on_click(cx.listener(|this, _, _, cx| this.plan(Place::Usual, cx)))
        });
        let main = if is_picked {
            Button::new("data-folder-go")
                .label(match self.there {
                    There::Used => t!("Use it and start again"),
                    There::Replaced => t!("Copy and start again"),
                })
                .disabled(!self.is_ready())
                .on_click(cx.listener(|this, _, window, cx| this.go(window, cx)))
        } else {
            Button::new("data-folder-pick")
                .label(t!("Choose a folder…"))
                .loading(is_planning)
                .disabled(is_planning)
                .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
        };
        let cancel = [cancel_button("data-folder-cancel")];
        cancel.into_iter().chain(usual).chain([main.primary()]).collect()
    }
}

/// Whether the setup programs of this copy's updates are kept with its data. Scoop has its own place for them.
fn keeps_updates(cx: &App) -> bool {
    updater::try_shared(cx).is_none_or(|updater| updater.read(cx).policy() == Policy::SelfUpdating)
}

/// How much there is to copy, and how much room for it.
fn size_words(plan: &Plan) -> SharedString {
    let size = format_size(plan.bytes.unwrap_or_default());
    match plan.free {
        Some(free) => t!(
            "{size} to copy, {free} free there",
            size = size,
            free = format_size(free)
        ),
        None => t!("{size} to copy", size = size),
    }
}

/// Words on lines of their own.
fn said(id: impl Into<ElementId>, words: SharedString) -> impl IntoElement + Styled {
    div()
        .id(id)
        .role(Role::Group)
        .aria_label(spoken(words.clone()))
        .test_support()
        .text_start()
        .child(words)
}

/// A line that says what is wrong.
fn alert(id: &'static str, line: SharedString, t: &theme::Tokens) -> AnyElement {
    div()
        .id(id)
        .tells(Role::Alert, spoken(line.clone()))
        .test_support()
        .text_start()
        .text_size(theme::size::SM)
        .text_color(t.destructive)
        .child(line)
        .into_any_element()
}

impl Render for Dialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter is the last button.
        let is_picked = matches!(self.stage, Stage::Picked(_));
        let has_main = self.stage == Stage::Asking || self.is_ready();
        main_action(cx, has_main, move |this, window, cx| {
            if is_picked {
                this.go(window, cx);
            } else {
                this.pick(window, cx);
            }
        });
        let below = match &self.stage {
            Stage::Asking | Stage::Planning => None,
            Stage::Picked(plan) => Some(self.plan_block(plan, &t, cx).into_any_element()),
            Stage::Working(plan) => {
                // The next start is told of in no time: there is nothing to measure.
                let copying = Fetch {
                    stage: t!("Copying").to_string(),
                    done: self.copied,
                    total: plan.bytes.filter(|_| self.there == There::Replaced).unwrap_or_default(),
                };
                let words = div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .text_start()
                    .child(describe_progress(&copying));
                let block = col().gap(space(2.)).child(words);
                Some(
                    block
                        .child(progress_bar("data-folder", &copying, cx))
                        .into_any_element(),
                )
            }
        };
        col()
            .id("data-folder")
            .role(Role::Group)
            .aria_label(t!("Data folder"))
            .test_support()
            .gap(space(4.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .child(said("data-folder-about", if is_missing() {
                t!("Glint didn't find the folder with its data. Choose another one that has it, or use the usual folder.")
            } else {
                t!("Your settings, the history and everything else that Glint keeps are in this folder. You can have them anywhere, such as on another drive.")
            }))
            .child(self.folder_line(&t, cx))
            .children(below)
            .children(self.error.clone().map(|error| alert("data-folder-error", error, &t)))
            .child(last_line(self.buttons(cx)))
    }
}

/// Asks where the data goes. Returns the dialog, which is gone once it is answered or left.
pub(super) fn open(source: Arc<dyn Source>, window: &mut Window, cx: &mut App) -> Entity<Dialog> {
    let view = cx.new(|cx| Dialog::new(source, cx));
    let shown = view.downgrade();
    dialogs::show_unless(
        window,
        cx,
        t!("Change the data folder"),
        px(520.),
        view.clone(),
        move |cx| shown.upgrade().is_some_and(|view| view.read(cx).is_working()),
    );
    view
}
