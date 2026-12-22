//! Running a command of a plugin (`glint_core::plugins`), and the question before a plugin runs for the first time and
//! once its files have changed.
//!
//! The question shows where the plugin's files are and every line it can run, as its `plugin.json` has them. Nothing but
//! a press of its button allows the plugin: the Enter that chose the command in the palette, held a moment too long,
//! would allow it otherwise. So would a press meant for what was there before the question, which comes up only once the
//! plugin's files are read, so nothing answers it at first.
//!
//! Until then more can be chosen. What is chosen from one plugin runs one after another, and one question is about all of
//! it. Questions about several plugins come up one after another too: a screen reader's press on a button goes to what is
//! on top there, which would be the button of another question if they lay over each other.

use crate::components::menus::{self, MenuHost};
use crate::explorer::try_explorer;
use crate::kit::page_scroll;
use crate::kit::prelude::*;
use crate::{core_bridge, persistence, t, theme};
use glint_core::plugins::{Error, Outcome, Question};
use glint_model::custom::Target;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::plugins::PluginCommand;
use gpui_kit::{KeyDownEvent, MouseDownEvent};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the question needs beside the list of its commands, in rems: its title, both warnings, its buttons and the room
/// around it.
const OTHER_REMS: f32 = 20.;

/// How long after the question came into sight nothing answers it.
const SETTLES: Duration = Duration::from_millis(500);

/// How a command ended, answered later.
pub type Fut = Pin<Box<dyn Future<Output = Result<Outcome, Error>> + Send>>;

/// The call into glint-core. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// `glint_core::plugins::run`.
    fn run(&self, plugin: String, label: String, targets: Arc<[Target]>, allowed: Option<String>) -> Fut;
}

/// glint-core.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn run(&self, plugin: String, label: String, targets: Arc<[Target]>, allowed: Option<String>) -> Fut {
        core_bridge::call(glint_core::plugins::run(plugin, label, targets, allowed))
    }
}

struct Shared(Arc<dyn Backend>);

impl Global for Shared {}

/// Has plugins run through `backend` (tests pass a fake), and not glint-core.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    cx.set_global(Shared(backend));
}

/// Runs the command `label` of the plugin in the folder called `plugin` on `targets`. The person is asked first unless
/// they allowed the plugin as it is now.
pub fn run(plugin: String, label: String, targets: Arc<[Target]>, window: &mut Window, cx: &mut App) {
    let command = Chosen { label, targets };
    let waiting = cx.default_global::<Waiting>().chosen.entry(plugin.clone()).or_default();
    // Chosen again because nothing seemed to happen: a large plugin takes a while to read.
    if waiting.contains(&command) {
        return;
    }
    waiting.push_back(command);
    if waiting.len() == 1 {
        let allowed = persistence::app(cx).and_then(|app| app.allowed_plugins.get(&plugin).cloned());
        run_waiting(plugin, allowed, window, cx);
    }
}

/// A command of a plugin and what it was chosen for.
#[derive(Clone, PartialEq, Eq)]
struct Chosen {
    label: String,
    targets: Arc<[Target]>,
}

/// What has yet to run or to be asked.
#[derive(Default)]
struct Waiting {
    /// What was chosen from the plugin in the folder of this name, in the order it was chosen in. The first of it is
    /// being run or asked about.
    chosen: HashMap<String, VecDeque<Chosen>>,
    /// Whether a question is open.
    is_asking: bool,
    /// Those that come up after it.
    questions: VecDeque<Question>,
}

impl Global for Waiting {}

/// Runs all that was chosen from `plugin`, one after another, if the plugin still is what was `allowed`, and else asks.
fn run_waiting(plugin: String, allowed: Option<String>, window: &mut Window, cx: &mut App) {
    let waiting = &mut cx.default_global::<Waiting>().chosen;
    let Some(next) = waiting.get(&plugin).and_then(VecDeque::front).cloned() else {
        waiting.remove(&plugin);
        return;
    };
    let backend = cx
        .try_global::<Shared>()
        .map_or_else(|| Arc::new(CoreBackend) as Arc<dyn Backend>, |shared| shared.0.clone());
    let running = backend.run(plugin.clone(), next.label.clone(), next.targets, allowed.clone());
    window
        .spawn(cx, async move |cx| {
            let ran = running.await;
            cx.update(|window, cx| {
                match ran {
                    Ok(Outcome::Started) => {}
                    Ok(Outcome::Ask(question)) => return ask(*question, window, cx),
                    Err(error) => {
                        let title = t!("Couldn't run “{name}”", name = next.label);
                        window.push_notification(Notification::error(error.to_string()).title(title), cx);
                    }
                }
                if let Some(waiting) = cx.default_global::<Waiting>().chosen.get_mut(&plugin) {
                    waiting.pop_front();
                }
                run_waiting(plugin, allowed, window, cx);
            })
            .ok();
        })
        .detach();
}

/// Asks whether a plugin may run, for all that was chosen from it, once no other question is open.
fn ask(question: Question, window: &mut Window, cx: &mut App) {
    let waiting = cx.default_global::<Waiting>();
    waiting.questions.push_back(question);
    if !waiting.is_asking {
        ask_next(window, cx);
    }
}

/// Shows the next question, if there is one.
fn ask_next(window: &mut Window, cx: &mut App) {
    let waiting = cx.default_global::<Waiting>();
    let next = waiting.questions.pop_front();
    waiting.is_asking = next.is_some();
    let Some(question) = next else {
        return;
    };
    let chosen = waiting.chosen.get(&question.plugin.id).and_then(VecDeque::front);
    let goes_to = chosen.map(|chosen| chosen.label.clone());
    let title = t!("Run the plugin “{name}”?", name = isolate(question.plugin.name.clone()));
    // A menu that is open would lie over the question, and give the keyboard to the files under it.
    if let Some(menus) = menus::host(cx) {
        menus.update(cx, MenuHost::close);
    }
    let view = cx.new(|cx| {
        cx.observe_window_activation(window, |view: &mut AllowPlugin, _, _| view.since.set(None))
            .detach();
        AllowPlugin {
            question,
            is_allowed: false,
            since: Cell::new(None),
            list: cx.focus_handle().tab_stop(true),
            commands: ScrollHandle::new(),
            goes_to,
        }
    });
    // The view goes with its dialog, however that was closed.
    window
        .observe_release(&view, cx, |view, window, cx| {
            if !view.is_allowed {
                let waiting = &mut cx.default_global::<Waiting>().chosen;
                waiting.remove(&view.question.plugin.id);
            }
            ask_next(window, cx);
        })
        .detach();
    let shown = view.clone();
    super::show_unless(window, cx, title, px(560.), view, move |cx| shown.read(cx).is_new(cx));
}

/// The question.
struct AllowPlugin {
    question: Question,
    /// Whether the person allowed the plugin, and all that was chosen from it runs.
    is_allowed: bool,
    /// When it was first drawn with the window in front, or a press last came too soon after that.
    since: Cell<Option<Instant>>,
    /// The keyboard, in the list of its commands.
    list: FocusHandle,
    /// Where that list is scrolled to.
    commands: ScrollHandle,
    /// The command that was chosen first, until the list went to it: its line is the one about to run.
    goes_to: Option<String>,
}

impl AllowPlugin {
    /// Whether it came into sight only now, and a press may have been meant for what was there. One that comes so soon
    /// starts the time again: it may be the first of a double click.
    fn is_new(&self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let is_new = self.since.get().is_none_or(|since| now.duration_since(since) < SETTLES);
        if is_new {
            self.since.set(Some(now));
        }
        is_new
    }

    /// Starts the time once it is drawn with the window in front: behind another window it is drawn as well.
    fn comes_into_sight(&self, window: &Window, cx: &App) {
        if window.is_window_active() && self.since.get().is_none() {
            self.since.set(Some(cx.background_executor().now()));
        }
    }

    /// Keeps a press from the buttons that is no answer: one while the question is new, and any but the first of a quick
    /// series, which may have begun before this question or on another.
    fn hold(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_new(cx) || press.click_count > 1 {
            cx.stop_propagation();
        }
    }

    /// Remembers that the plugin is allowed as it is now, and runs what was chosen.
    fn allow(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_new(cx) || std::mem::replace(&mut self.is_allowed, true) {
            return;
        }
        let (plugin, fingerprint) = (self.question.plugin.id.clone(), self.question.fingerprint.clone());
        persistence::update_app(cx, |app| {
            app.allowed_plugins.insert(plugin.clone(), fingerprint.clone());
        });
        window.close_dialog(cx);
        // With what was allowed and not what was kept: where nothing is kept, it runs all the same.
        run_waiting(plugin, Some(fingerprint), window, cx);
    }

    /// Page Up and Page Down in the list of commands.
    fn page(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if Page::of(&event.keystroke).is_some_and(|page| page_scroll(&self.commands, page)) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Opens the plugin's folder in a tab, for a look at its files.
    fn open_folder(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        if let Some(explorer) = try_explorer(cx) {
            let folder = Location::from_path(&self.question.folder);
            explorer.update(cx, |explorer, cx| explorer.new_tab(Some(folder), cx));
        }
    }

    /// What a person should mind: a sign and `words`.
    fn warning(id: &'static str, words: SharedString, t: &theme::Tokens) -> impl IntoElement + use<> {
        align_row(2.)
            .id(id)
            .role(Role::Alert)
            .aria_label(words.clone())
            .test_support()
            .items_start()
            .child(
                icon(IconName::TriangleAlert)
                    .size_4()
                    .flex_none()
                    .mt(space(0.5))
                    .text_color(t.warning),
            )
            .child(div().flex_1().min_w_0().child(words))
    }

    /// What a command is called, and the whole line it runs.
    fn command(command: &PluginCommand, t: &theme::Tokens) -> impl IntoElement + ParentElement + Styled + use<> {
        let line = command.command.command_line();
        col()
            .id(SharedString::from(format!("plugin-command-{}", command.command.label)))
            .role(Role::ListItem)
            .aria_label(SharedString::from(command.command.label.clone()))
            .aria_description(line.clone())
            .test_support()
            .w_full()
            .px(space(3.))
            .py(space(2.))
            .child(isolate(command.command.label.clone()))
            .child(
                div()
                    .w_full()
                    .text_size(theme::size::XS)
                    .font_family(theme::CONSOLAS)
                    .text_color(t.muted_foreground)
                    .child(in_order(&line)),
            )
    }
}

/// `line` as it is drawn, with its names and words in the order it runs in. Two of a script that is read from the right
/// would change places over the `/` between them, so the folder would look like the file.
fn in_order(line: &str) -> String {
    if line.is_ascii() {
        return line.to_owned();
    }
    // The first mark keeps a line that begins with such a letter from being set from the right.
    let mut drawn = String::from('\u{200E}');
    for c in line.chars() {
        if matches!(c, '/' | '\\' | ' ' | '"' | '&' | '|' | '<' | '>') {
            drawn.extend(['\u{200E}', c, '\u{200E}']);
        } else {
            drawn.push(c);
        }
    }
    drawn
}

impl Render for AllowPlugin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.comes_into_sight(window, cx);
        let goes_to = self.goes_to.take();
        let Question {
            plugin,
            folder,
            is_downloaded,
            is_changed,
            ..
        } = &self.question;
        let rem = window.rem_size();
        let commands = plugin.commands.iter().map(|command| {
            let goes_there = goes_to.as_ref() == Some(&command.command.label);
            Self::command(command, &t).when(goes_there, |row| {
                row.relative()
                    .child(bring_into_view(self.commands.clone(), cx.entity_id()))
            })
        });
        // A long list scrolls by itself, with the keyboard too: the buttons stay in sight, and every line can be read.
        let ring = t.ring;
        let commands = col()
            .id("plugin-commands")
            .role(Role::List)
            .aria_label(t!("What it runs"))
            .test_support()
            .track_focus(&self.list)
            .on_key_down(cx.listener(Self::page))
            .relative()
            .max_h((window.viewport_size().height - rem * OTHER_REMS).clamp(rem * 6., rem * 24.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .focus_visible(move |list| list.border_color(ring))
            .child(keeps_wheel(&self.commands))
            .child(
                div()
                    .id("plugin-commands-scrolled")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.commands)
                    .children(commands),
            )
            .vertical_scrollbar(&self.commands);
        let trust = t!(
            "It can do whatever you can: change and delete your files, and use the internet. Allow it only if you trust where it comes from. Glint asks again once its files change."
        );
        let changed = t!("Its files have changed since you allowed it.");
        let downloaded = t!("Some of its files came from the internet.");
        let folder = into_text(folder);
        col()
            .id("plugin-question")
            .role(Role::Group)
            .aria_label(t!("Run the plugin “{name}”?", name = plugin.name))
            .aria_description(trust.clone())
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .child(trust)
            .when(*is_changed, |body| {
                body.child(Self::warning("plugin-changed", changed, &t))
            })
            .when(*is_downloaded, |body| {
                body.child(Self::warning("plugin-downloaded", downloaded, &t))
            })
            .child(commands)
            .child(
                // Its end tells the plugins' folders apart.
                div()
                    .id("plugin-folder")
                    .role(Role::Label)
                    .aria_label(folder.clone())
                    .test_support()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(isolate(folder)),
            )
            .child(
                row_start()
                    .gap(space(2.))
                    .pt(space(1.))
                    .capture_any_mouse_down(cx.listener(Self::hold))
                    .child(
                        Button::new("plugin-open-folder")
                            .ghost()
                            .icon(IconName::FolderOpen)
                            .label(t!("Look at its files"))
                            .on_click(cx.listener(Self::open_folder)),
                    )
                    .child(div().flex_1())
                    .child(super::cancel_button("plugin-cancel"))
                    .child(
                        Button::new("plugin-allow")
                            .primary()
                            .label(t!("Allow and run"))
                            .on_click(cx.listener(Self::allow)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::menus::Sources;
    use crate::explorer::{self, fake::FakeDisk};
    use crate::testing::{self, Host, has_id};
    use glint_model::plugins::Plugin;
    use glint_model::store::AppState;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
    use std::collections::BTreeMap;
    use std::sync::{Mutex, PoisonError};

    const FOLDER: &str = r"C:\Data\plugins\picture-tools";

    /// Beside the question, and below the title bar, where a press never closes a dialog.
    const BESIDE: Point<Pixels> = point(px(2.), px(300.));

    /// Plugins whose files are always `files`, and what was asked to run and with which files allowed.
    struct Fake {
        files: Mutex<&'static str>,
        is_downloaded: bool,
        asked: Mutex<Vec<(String, Option<String>)>>,
        /// Nothing is answered before there is something in it, while there is one.
        reads: Mutex<Option<async_channel::Receiver<()>>>,
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl Backend for Fake {
        fn run(&self, plugin: String, label: String, _: Arc<[Target]>, allowed: Option<String>) -> Fut {
            lock(&self.asked).push((label.clone(), allowed.clone()));
            let files = *lock(&self.files);
            let answer = if label == "Gone" {
                Err(Error::NoCommand)
            } else if allowed.as_deref() == Some(files) {
                Ok(Outcome::Started)
            } else {
                Ok(Outcome::Ask(Box::new(Question {
                    plugin: Plugin::read(&plugin, &manifest(&plugin)).expect("a manifest without a fault"),
                    folder: FOLDER.into(),
                    is_downloaded: self.is_downloaded,
                    is_changed: allowed.is_some(),
                    fingerprint: files.to_owned(),
                })))
            };
            let reads = lock(&self.reads).clone();
            Box::pin(async move {
                if let Some(reads) = reads {
                    reads.recv().await.ok();
                }
                answer
            })
        }
    }

    impl Fake {
        fn asked(&self) -> Vec<(String, Option<String>)> {
            std::mem::take(&mut lock(&self.asked))
        }
    }

    /// "sorts" has the commands "Sort 1" to "Sort 50", and any other plugin "Halve" and "Sort".
    fn manifest(plugin: &str) -> String {
        let commands = if plugin == "sorts" {
            (1..=50)
                .map(|n| format!(r#"{{"label": "Sort {n}", "run": "sort.exe {{paths}}"}}"#))
                .collect::<Vec<_>>()
                .join(",")
        } else {
            r#"{"label": "Halve", "run": "powershell.exe -File {plugin}/half.ps1 {paths}", "types": ["png"]},
               {"label": "Sort", "run": "sort.exe {paths}"}"#
                .to_owned()
        };
        format!(r#"{{"commands": [{commands}]}}"#)
    }

    fn window(cx: &mut TestAppContext, is_downloaded: bool) -> (VisualTestContext, Arc<Fake>) {
        let fake = Arc::new(Fake {
            files: Mutex::new("files 1"),
            is_downloaded,
            asked: Mutex::new(Vec::new()),
            reads: Mutex::new(None),
        });
        let backend: Arc<dyn Backend> = fake.clone();
        cx.update(|cx| {
            testing::init(cx);
            persistence::init_with(cx, AppState::default());
            init_with(cx, backend);
        });
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        (visual, fake)
    }

    /// Chooses `label` of `plugin` in a menu.
    fn choose_of(cx: &mut VisualTestContext, plugin: &str, label: &str) {
        cx.update(|window, cx| run(plugin.into(), label.into(), Arc::new([]), window, cx));
        cx.run_until_parked();
    }

    fn choose(cx: &mut VisualTestContext, label: &str) {
        choose_of(cx, "picture-tools", label);
    }

    fn is_asked(cx: &mut VisualTestContext) -> bool {
        has_id(cx, "plugin-question")
    }

    /// Whether the question about `plugin` is open, and no other.
    fn is_asked_about(cx: &mut VisualTestContext, plugin: &str) -> bool {
        let questions = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_all("plugin-question")
        });
        let title = format!("Run the plugin “{plugin}”?");
        questions.iter().map(|question| question.label()).eq([Some(&*title)])
    }

    /// Presses the button `id` once the question is no longer new.
    fn answer(cx: &mut VisualTestContext, id: &'static str) {
        cx.executor().advance_clock(SETTLES);
        testing::click(cx, id);
        cx.run_until_parked();
    }

    fn allow(cx: &mut VisualTestContext) {
        answer(cx, "plugin-allow");
    }

    /// Asks about a plugin with fifty commands for the one called `label`.
    fn ask_about_fifty(cx: &mut VisualTestContext, label: &str) {
        choose_of(cx, "sorts", label);
        testing::frames(cx);
    }

    /// Whether the whole row of the command called `label` is in sight.
    fn is_in_sight(cx: &mut VisualTestContext, label: &str) -> bool {
        let list = testing::bounds_of(cx, "plugin-commands");
        let row = testing::by_id(cx, SharedString::from(format!("plugin-command-{label}"))).bounds();
        list.top() <= row.top() && row.bottom() <= list.bottom()
    }

    fn allowed(cx: &mut VisualTestContext) -> BTreeMap<String, String> {
        cx.update(|_, cx| persistence::app(cx).map(|app| app.allowed_plugins.clone()))
            .unwrap_or_default()
    }

    fn row(label: &str, allowed: Option<&str>) -> (String, Option<String>) {
        (label.into(), allowed.map(Into::into))
    }

    #[gpui_kit::test]
    fn a_plugin_is_allowed_once_and_asked_about_again_when_its_files_change(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        choose(&mut visual, "Halve");
        assert_eq!(fake.asked(), [row("Halve", None)]);
        assert_eq!(
            testing::role_of(&mut visual, "Run the plugin “picture-tools”?"),
            Some(Role::Group)
        );
        allow(&mut visual);
        assert!(!is_asked(&mut visual));
        assert_eq!(fake.asked(), [row("Halve", Some("files 1"))], "it runs at once");
        let kept = BTreeMap::from([("picture-tools".to_owned(), "files 1".to_owned())]);
        assert_eq!(allowed(&mut visual), kept);
        // All its commands were allowed.
        choose(&mut visual, "Sort");
        assert!(!is_asked(&mut visual));
        assert_eq!(fake.asked(), [row("Sort", Some("files 1"))]);
        *lock(&fake.files) = "files 2";
        choose(&mut visual, "Sort");
        assert!(is_asked(&mut visual) && has_id(&mut visual, "plugin-changed"));
        assert_eq!(allowed(&mut visual), kept, "what was allowed is no other files");
    }

    #[gpui_kit::test]
    fn the_question_has_every_line_the_plugin_can_run_and_what_to_mind(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, true);
        choose(&mut visual, "Sort");
        for (label, line) in [
            ("Halve", "powershell.exe -File {plugin}/half.ps1 {paths}"),
            ("Sort", "sort.exe {paths}"),
        ] {
            let id = SharedString::from(format!("plugin-command-{label}"));
            let row = testing::by_id(&mut visual, id);
            assert_eq!((row.label(), row.description()), (Some(label), Some(line)));
        }
        // For who hears it as well.
        let question = testing::by_id(&mut visual, "plugin-question");
        assert!(
            question
                .description()
                .is_some_and(|said| said.starts_with("It can do whatever you can"))
        );
        assert_eq!(testing::by_id(&mut visual, "plugin-folder").label(), Some(FOLDER));
        assert!(has_id(&mut visual, "plugin-downloaded"));
        assert!(!has_id(&mut visual, "plugin-changed"), "it was never allowed");
    }

    /// A window can be short and a plugin have fifty commands.
    #[gpui_kit::test]
    fn a_long_list_shows_the_chosen_command_and_leaves_the_buttons_in_sight(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, true);
        ask_about_fifty(&mut visual, "Sort 40");
        assert!(is_in_sight(&mut visual, "Sort 40") && !is_in_sight(&mut visual, "Sort 1"));
        let list = testing::bounds_of(&mut visual, "plugin-commands");
        let button = testing::bounds_of(&mut visual, "plugin-allow");
        let window = visual.update(|window, _| window.viewport_size());
        assert!(
            list.bottom() < button.top() && button.bottom() < window.height,
            "{button:?}"
        );
    }

    /// Whoever has no mouse is asked to allow every line as well.
    #[gpui_kit::test]
    fn the_keyboard_goes_through_a_long_list(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, false);
        ask_about_fifty(&mut visual, "Sort 1");
        let gets_there = (0..9).any(|_| {
            testing::press(&mut visual, "tab");
            testing::by_id(&mut visual, "plugin-commands").focused() == Some(true)
        });
        assert!(gets_there, "Tab goes to the list");
        for (key, label) in [("pagedown", "Sort 50"), ("pageup", "Sort 1")] {
            assert!(!is_in_sight(&mut visual, label), "{label}");
            let gets_there = (0..50).any(|_| {
                testing::press(&mut visual, key);
                is_in_sight(&mut visual, label)
            });
            assert!(gets_there, "{key} to {label}");
        }
    }

    /// Enter is what chose the command in the palette.
    #[gpui_kit::test]
    fn enter_and_escape_and_cancel_allow_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        choose(&mut visual, "Halve");
        assert!(!has_id(&mut visual, "plugin-downloaded"));
        visual.executor().advance_clock(SETTLES);
        testing::press(&mut visual, "enter");
        assert!(is_asked(&mut visual), "Enter leaves the question as it is");
        testing::press(&mut visual, "escape");
        assert!(!is_asked(&mut visual));
        choose(&mut visual, "Halve");
        answer(&mut visual, "plugin-cancel");
        assert!(!is_asked(&mut visual));
        assert_eq!(
            fake.asked(),
            [row("Halve", None), row("Halve", None)],
            "nothing was asked to run again"
        );
        assert_eq!(allowed(&mut visual), BTreeMap::new());
    }

    /// The question comes up once the plugin's files are read, perhaps right under a click.
    #[gpui_kit::test]
    fn a_click_that_was_meant_for_something_else_answers_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, false);
        choose(&mut visual, "Halve");
        let (left, none) = (MouseButton::Left, Modifiers::none());
        let button = testing::bounds_of(&mut visual, "plugin-allow").center();
        let cancel = testing::bounds_of(&mut visual, "plugin-cancel").center();
        // Beside the question, on its buttons, and Escape.
        for place in [BESIDE, cancel, button] {
            testing::press_at(&mut visual, place, 1);
            assert!(is_asked(&mut visual), "{place:?}");
        }
        testing::press(&mut visual, "escape");
        assert!(is_asked(&mut visual), "it has only just come up");
        visual.simulate_mouse_down(button, left, none);
        visual.executor().advance_clock(SETTLES);
        visual.simulate_mouse_up(button, left, none);
        assert!(is_asked(&mut visual), "the button was held");
        for count in 2..5 {
            testing::press_at(&mut visual, button, count);
            assert!(is_asked(&mut visual), "press {count} of a quick series");
        }
        assert_eq!(allowed(&mut visual), BTreeMap::new());
        testing::press_at(&mut visual, button, 1);
        assert!(!is_asked(&mut visual));
        assert_eq!(allowed(&mut visual).len(), 1);
    }

    /// The second press comes once the question has settled, but the first did not.
    #[gpui_kit::test]
    fn a_double_click_beside_it_that_began_too_soon_leaves_it_open(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, false);
        choose(&mut visual, "Halve");
        testing::frames(&mut visual);
        for count in 1..3 {
            visual.executor().advance_clock(SETTLES * 2 / 3);
            testing::press_at(&mut visual, BESIDE, count);
            assert!(is_asked(&mut visual), "press {count}");
        }
        visual.executor().advance_clock(SETTLES);
        testing::press_at(&mut visual, BESIDE, 1);
        assert!(!is_asked(&mut visual), "a press there closes it otherwise");
    }

    /// Goes to the button `id` with `key`, Tab or Shift+Tab.
    fn go_to(cx: &mut VisualTestContext, key: &str, id: &'static str) {
        let gets_there = (0..9).any(|_| {
            testing::press(cx, key);
            testing::by_id(cx, id).focused() == Some(true)
        });
        assert!(gets_there, "{key} goes to {id}");
    }

    /// Whoever has no mouse answers it as well, and no sooner.
    #[gpui_kit::test]
    fn enter_and_space_press_the_button_the_keyboard_is_on(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        for key in ["enter", "space"] {
            let (mut visual, _) = window(cx, false);
            choose(&mut visual, "Halve");
            go_to(&mut visual, "shift-tab", "plugin-allow");
            testing::press(&mut visual, key);
            assert!(is_asked(&mut visual), "{key} at once");
            visual.executor().advance_clock(SETTLES);
            go_to(&mut visual, "shift-tab", "plugin-cancel");
            testing::press(&mut visual, key);
            assert!(!is_asked(&mut visual), "{key} on Cancel");
            assert_eq!(allowed(&mut visual), BTreeMap::new());
            choose(&mut visual, "Halve");
            visual.executor().advance_clock(SETTLES);
            go_to(&mut visual, "tab", "plugin-allow");
            testing::press(&mut visual, key);
            assert!(!is_asked(&mut visual), "{key} on the button");
            assert_eq!(allowed(&mut visual).len(), 1);
        }
    }

    /// It can come up behind another window, where nobody sees it.
    #[gpui_kit::test]
    fn it_is_new_until_the_window_has_been_in_front_for_a_moment(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, false);
        visual.deactivate_window();
        choose(&mut visual, "Halve");
        testing::frames(&mut visual);
        visual.executor().advance_clock(SETTLES);
        // The press that brings the window to the front comes before the window hears that it is there.
        testing::press_at(&mut visual, BESIDE, 1);
        assert!(is_asked(&mut visual));
        visual.executor().advance_clock(SETTLES);
        visual.update(|window, _| window.activate_window());
        visual.run_until_parked();
        let button = testing::bounds_of(&mut visual, "plugin-allow").center();
        testing::press_at(&mut visual, button, 1);
        assert!(is_asked(&mut visual), "the window only just came to the front");
        visual.executor().advance_clock(SETTLES);
        testing::press_at(&mut visual, button, 1);
        assert!(!is_asked(&mut visual));
    }

    /// One can be opened while the plugin's files are read.
    #[gpui_kit::test]
    fn it_closes_a_menu_that_is_open(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        let menus = visual.update(|_, cx| cx.new(|cx| MenuHost::with_sources(Sources::empty(), cx)));
        let (read, reads) = async_channel::unbounded();
        *lock(&fake.reads) = Some(reads);
        choose(&mut visual, "Halve");
        visual.update(|window, cx| {
            menus.update(cx, |menus, cx| {
                menus.open_folder_menu(&Location::from_path(FOLDER), BESIDE, window, cx);
            });
        });
        assert!(menus.read_with(&visual, |menus, _| menus.is_open()));
        read.try_send(()).expect("the command waits for them");
        visual.run_until_parked();
        assert!(!menus.read_with(&visual, |menus, _| menus.is_open()));
        assert!(is_asked(&mut visual));
        visual.executor().advance_clock(SETTLES);
        testing::press(&mut visual, "escape");
        assert!(!is_asked(&mut visual), "the keyboard is in the question");
    }

    /// Two names of a script that is read from the right would change places over the `/` between them.
    #[test]
    fn a_line_is_drawn_in_the_order_it_runs_in() {
        assert_eq!(in_order("{plugin}/half.ps1 {paths}"), "{plugin}/half.ps1 {paths}");
        assert_eq!(
            in_order("{plugin}/\u{5D0}\\\u{5D1}.exe -q"),
            "\u{200E}{plugin}\u{200E}/\u{200E}\u{5D0}\u{200E}\\\u{200E}\u{5D1}.exe\u{200E} \u{200E}-q"
        );
    }

    /// A large plugin takes a while to read, and more can be chosen until its question comes up.
    #[gpui_kit::test]
    fn one_question_is_about_all_that_was_chosen_from_a_plugin(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        let (read, reads) = async_channel::unbounded();
        *lock(&fake.reads) = Some(reads);
        for label in ["Halve", "Sort", "Halve"] {
            choose(&mut visual, label);
        }
        assert_eq!(fake.asked(), [row("Halve", None)], "its files are read once");
        read.try_send(()).expect("the first waits for them");
        visual.run_until_parked();
        *lock(&fake.reads) = None;
        assert!(is_asked_about(&mut visual, "picture-tools"));
        allow(&mut visual);
        assert!(!is_asked(&mut visual));
        assert_eq!(
            fake.asked(),
            [row("Halve", Some("files 1")), row("Sort", Some("files 1"))],
            "each runs once, in the order they were chosen in"
        );
        choose(&mut visual, "Halve");
        assert_eq!(
            fake.asked(),
            [row("Halve", Some("files 1"))],
            "and again when it is chosen again"
        );
    }

    /// Over each other, the button of one would take a screen reader's press on the other's.
    #[gpui_kit::test]
    fn questions_about_several_plugins_come_up_one_after_another(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        for (plugin, label) in [
            ("picture-tools", "Halve"),
            ("word-tools", "Sort"),
            ("sorts", "Sort 1"),
            ("picture-tools", "Sort"),
        ] {
            choose_of(&mut visual, plugin, label);
        }
        fake.asked();
        for (plugin, button) in [
            ("picture-tools", "plugin-allow"),
            ("word-tools", "plugin-cancel"),
            ("sorts", "plugin-allow"),
        ] {
            assert!(is_asked_about(&mut visual, plugin), "{plugin}");
            answer(&mut visual, button);
        }
        assert!(!is_asked(&mut visual));
        assert_eq!(
            fake.asked(),
            ["Halve", "Sort", "Sort 1"].map(|label| row(label, Some("files 1"))),
            "nothing of the one that was refused"
        );
        assert_eq!(
            allowed(&mut visual).into_keys().collect::<Vec<_>>(),
            ["picture-tools", "sorts"]
        );
        choose_of(&mut visual, "word-tools", "Sort");
        assert!(is_asked_about(&mut visual, "word-tools"), "it asks again");
    }

    #[gpui_kit::test]
    fn a_command_that_does_not_run_is_said(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, false);
        choose(&mut visual, "Gone");
        assert!(!is_asked(&mut visual));
        assert_eq!(testing::notices(&mut visual), 1);
    }

    #[gpui_kit::test]
    fn its_files_can_be_looked_at_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, false);
        let explorer = visual.update(|_, cx| {
            let disk = FakeDisk::new();
            disk.folder(FOLDER, Vec::new());
            explorer::init_with(cx, disk.source());
            explorer::explorer(cx)
        });
        choose(&mut visual, "Halve");
        fake.asked();
        answer(&mut visual, "plugin-open-folder");
        assert!(!is_asked(&mut visual));
        let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
        assert_eq!(shown, Location::from_path(FOLDER));
        assert_eq!((fake.asked(), allowed(&mut visual)), (Vec::new(), BTreeMap::new()));
    }
}
