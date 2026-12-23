//! The question before a plugin runs for the first time, and before it runs with more than was agreed to.
//!
//! It shows what the plugin's code may do and what the plugin says it needs that for, every line the plugin can run, as
//! its `plugin.json` has them, and where its files are. Nothing but a press of its button agrees to it: the Enter that
//! chose the command in the palette, held a moment too long, would agree otherwise. So would a press meant for what was
//! there before the question, so nothing answers it at first.
//!
//! What runs the code can be missing too (`plugins::engine`). The question is about its download then, and the plugin runs
//! once that is done.

use super::rights::{Rights, trust};
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::plugins::draw::{path_line, warning};
use crate::plugins::engine::Came;
use crate::plugins::settles::Settles;
use crate::plugins::{Engine, engine, look_again};
use crate::{dialogs, persistence, t, theme};
use glint_core::plugins::Question;
use glint_core::tools::ENGINE;
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::MouseDownEvent;

/// What the question needs beside its list, in rems: its title, what is to mind, its buttons and the room around it.
const BESIDE: f32 = 20.;

/// Shows `question`. The command called `goes_to` was chosen first, if any was.
pub(super) fn show(question: Question, goes_to: Option<String>, window: &mut Window, cx: &mut App) {
    let title = title_of(&question);
    let view = cx.new(|cx| {
        cx.observe_window_activation(window, |view: &mut AllowPlugin, _, _| view.settles.start_again())
            .detach();
        let engine = engine(cx);
        cx.subscribe_in(&engine, window, |view, _, _: &Came, window, cx| {
            view.has_come(window, cx);
        })
        .detach();
        cx.observe(&engine, |view, engine, cx| {
            // It couldn't be had, or somebody stopped it.
            if matches!(view.answer, Answer::Waits { .. }) && !engine.read(cx).comes() {
                view.answer = Answer::None;
            }
            cx.notify();
        })
        .detach();
        let (plugin, before) = (question.plugin.clone(), question.before.clone());
        AllowPlugin {
            question,
            runs: goes_to.is_some(),
            answer: Answer::None,
            settles: Settles::default(),
            rights: cx.new(|cx| Rights::new(plugin, before, goes_to, BESIDE, cx)),
            engine,
        }
    });
    // The view goes with its dialog, however that was closed.
    window
        .observe_release(&view, cx, |view, window, cx| {
            if matches!(view.answer, Answer::Waits { has_begun: true }) {
                view.engine.update(cx, |engine, cx| engine.stop(cx));
            }
            if !matches!(view.answer, Answer::Allowed) {
                let waiting = &mut cx.default_global::<super::Waiting>().chosen;
                waiting.remove(&view.question.plugin.id);
            }
            super::next_comes_up(window, cx);
        })
        .detach();
    let shown = view.clone();
    dialogs::show_unless(window, cx, title, px(560.), view, move |cx| {
        shown.read(cx).settles.is_new(cx)
    });
}

fn title_of(question: &Question) -> SharedString {
    if question.is_agreed() {
        return t!("Download {name}?", name = ENGINE.name);
    }
    let plugin = &question.plugin;
    t!("Run the plugin “{name}”?", name = isolate(plugin.title().to_owned()))
}

/// What the person has answered.
enum Answer {
    None,
    /// Yes, and what runs the plugin is on its way. That can have begun with their answer, or for somebody else.
    Waits {
        has_begun: bool,
    },
    Allowed,
}

/// The question.
struct AllowPlugin {
    question: Question,
    /// Whether something was chosen from the plugin, which runs then.
    runs: bool,
    answer: Answer,
    settles: Settles,
    rights: Entity<Rights>,
    engine: Entity<Engine>,
}

impl AllowPlugin {
    /// Keeps a press from the buttons that is no answer: one while the question is new, and any but the first of a quick
    /// series, which may have begun before this question or on another.
    fn hold(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) || press.click_count > 1 {
            cx.stop_propagation();
        }
    }

    /// The person agrees, to the download of what runs the plugin too if that isn't here.
    fn allow(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.settles.is_new(cx) || !matches!(self.answer, Answer::None) {
            return;
        }
        if self.question.needs_engine {
            let has_begun = self.engine.update(cx, Engine::fetch);
            self.answer = Answer::Waits { has_begun };
            cx.notify();
        } else {
            self.goes_on(window, cx);
        }
    }

    /// What runs the plugin is here now.
    fn has_come(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // They have agreed to all there was to ask, now or before.
        let is_agreed = matches!(self.answer, Answer::Waits { .. }) || self.question.is_agreed();
        self.question.needs_engine = false;
        if is_agreed {
            self.goes_on(window, cx);
        }
        cx.notify();
    }

    /// Remembers what the person agrees to, and runs what was chosen.
    fn goes_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.answer, Answer::Allowed) {
            return;
        }
        self.answer = Answer::Allowed;
        let (plugin, now) = (self.question.plugin.id.clone(), self.question.now.clone());
        persistence::update_app(cx, |app| {
            app.allowed_plugins.insert(plugin.clone(), now.clone());
        });
        look_again(cx);
        dialogs::close(cx.entity_id(), window, cx);
        // With what was agreed to and not what was kept: where nothing is kept, it runs all the same.
        super::run_waiting(plugin, Some(now), window, cx);
    }

    /// What the button says that agrees to it.
    fn label(&self) -> SharedString {
        match (self.question.needs_engine, self.runs) {
            (true, true) => t!("Download and run"),
            (true, false) if self.question.is_agreed() => t!("Download"),
            (true, false) => t!("Download and allow"),
            (false, true) => t!("Allow and run"),
            (false, false) => t!("Allow"),
        }
    }

    /// What the person is asked about the plugin itself.
    fn about_plugin(&self, t: &theme::Tokens, cx: &App) -> impl IntoElement + use<> {
        let Question {
            folder,
            is_downloaded,
            now,
            before,
            ..
        } = &self.question;
        let is_changed = before
            .as_ref()
            .is_some_and(|before| !before.has_files(now.files.as_deref()));
        let wants_more = self.rights.read(cx).wants_more();
        col()
            .gap(space(3.))
            .child(trust(&self.question.plugin, false))
            .when(is_changed, |body| {
                let changed = t!("Its files have changed since you allowed it.");
                body.child(warning("plugin-changed", changed, t))
            })
            .when(wants_more, |body| {
                let more = t!("It wants more than you allowed before.");
                body.child(warning("plugin-wants-more", more, t))
            })
            .when(*is_downloaded, |body| {
                let downloaded = t!("Some of its files came from the internet.");
                body.child(warning("plugin-downloaded", downloaded, t))
            })
            .child(self.rights.clone())
            .child(path_line("plugin-folder", into_text(folder), t))
    }

    /// Opens the plugin's folder in a tab, for a look at its files.
    fn open_folder(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        if let Some(explorer) = try_explorer(cx) {
            let folder = Location::from_path(&self.question.folder);
            explorer.update(cx, |explorer, cx| explorer.new_tab(Some(folder), cx));
        }
    }
}

impl Render for AllowPlugin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.settles.comes_into_sight(window, cx);
        // To whoever agreed to the plugin before, there is only what runs it to ask about.
        let is_agreed = self.question.is_agreed();
        let waits = matches!(self.answer, Answer::Waits { .. });
        let engine = self.question.needs_engine.then(|| self.engine.read(cx).card(None, cx));
        let open_folder = (!is_agreed).then(|| {
            Button::new("plugin-open-folder")
                .ghost()
                .icon(IconName::FolderOpen)
                .label(t!("Look at its files"))
                .on_click(cx.listener(Self::open_folder))
        });
        let allow = Button::new("plugin-allow")
            .primary()
            .loading(waits)
            .disabled(waits)
            .label(self.label())
            .on_click(cx.listener(Self::allow));
        col()
            .id("plugin-question")
            .role(Role::Group)
            .aria_label(title_of(&self.question))
            .when(!is_agreed, |body| {
                body.aria_description(trust(&self.question.plugin, false))
            })
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .when(!is_agreed, |body| body.child(self.about_plugin(&t, cx)))
            .children(engine)
            .child(
                row_start()
                    .gap(space(2.))
                    .pt(space(1.))
                    .capture_any_mouse_down(cx.listener(Self::hold))
                    .children(open_folder)
                    .child(div().flex_1())
                    .child(dialogs::cancel_button("plugin-cancel"))
                    .child(allow),
            )
    }
}
