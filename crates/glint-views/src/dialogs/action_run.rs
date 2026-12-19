//! What the dialogs and previews that hand work to core share.
//!
//! - [`main_window`], [`no_core`]: core's calls, boxed as [`Fut`], and why they fail, [`CoreError`].
//! - [`choices`] over [`Choice`]: a group of choices, one picked.
//! - [`offer_undo`]: Ctrl+Z for what a run made, and the notification that offers Undo.
//! - [`tools_model`], and [`Tooling`] over `settings::tools::needed`: the card for a tool that isn't installed.

use crate::components::settings::tools::{self, Tools};
use crate::components::settings::{Backend as SettingsBackend, CoreBackend as SettingsCoreBackend};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::platform::pickers::{self, PickerError};
use crate::{core_bridge, explorer, t, theme};
use glint_core::actions::Report;
use glint_core::host::Manager as _;
use glint_core::host::async_runtime::JoinError;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

/// A boxed core call.
pub type Fut<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Why a call to core or to a Windows prompt gave no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// Core isn't started (never in the app).
    #[error("{}", t!("Glint's engine isn't running"))]
    NotRunning,
    /// The window core takes as the owner of its dialogs isn't open.
    #[error("{}", t!("Glint's window isn't open"))]
    NoWindow,
    /// Core hasn't made its search state yet.
    #[error("{}", t!("Glint's search isn't ready yet"))]
    SearchNotReady,
    /// The task that made the call panicked or was dropped, with the reason.
    #[error("{0}")]
    Lost(String),
    /// Core or the prompt said no, with its reason.
    #[error("{0}")]
    Failed(String),
}

impl CoreError {
    /// A call that failed with `reason`.
    pub fn failed(reason: impl std::fmt::Display) -> Self {
        Self::Failed(reason.to_string())
    }
}

/// What [`crate::core_bridge::call`] makes of a task that never answered: its reason, as [`CoreError::Lost`] says it.
impl From<JoinError> for CoreError {
    fn from(error: JoinError) -> Self {
        Self::Lost(error.to_string())
    }
}

/// A picker's answer as a call that fails with [`CoreError`], which reads as the picker's error does.
pub fn prompted<T: Send + 'static>(picked: pickers::Fut<Result<T, PickerError>>) -> Fut<T, CoreError> {
    Box::pin(async move { picked.await.map_err(CoreError::failed) })
}

/// The main window core's calls take as their owner, or why there is none.
///
/// # Errors
/// [`CoreError::NoWindow`] when the main window isn't open.
pub fn main_window<E: From<CoreError>>(app: &glint_core::host::AppHandle) -> Result<glint_core::host::Window, E> {
    app.window(core_bridge::MAIN).ok_or_else(|| CoreError::NoWindow.into())
}

/// What core says when it isn't started (never in the app).
pub fn no_core<T: Send + 'static, E: From<CoreError> + Send + 'static>() -> Fut<T, E> {
    Box::pin(async { Err(CoreError::NotRunning.into()) })
}

/// One choice of a [`choices`] group.
pub struct Choice<T> {
    pub value: T,
    pub label: SharedString,
    pub hint: Option<SharedString>,
}

impl<T> Choice<T> {
    /// A choice named `label`.
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            hint: None,
        }
    }

    /// With a line of help under the name (also its tooltip and part of its accessible name).
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// What picking a choice does.
type OnPick<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// A group of choices, one picked, laid out in `columns` (`Choices`): each a button with a name and a hint. The
/// buttons are `(id, index)`; `on_pick` gets the value picked (use `cx.listener` to reach the dialog).
#[derive(IntoElement)]
pub struct Choices<T: Copy + PartialEq + 'static> {
    id: &'static str,
    label: SharedString,
    value: T,
    options: Vec<Choice<T>>,
    columns: u16,
    on_pick: OnPick<T>,
}

impl<T: Copy + PartialEq + 'static> Choices<T> {
    /// The group `label`, with `id` for its buttons (`(id, index)`), `value` picked, two to a row.
    pub fn new(id: &'static str, label: impl Into<SharedString>, value: T) -> Self {
        Self {
            id,
            label: label.into(),
            value,
            options: Vec::new(),
            columns: 2,
            on_pick: Rc::new(|_, _, _| {}),
        }
    }

    /// What can be picked.
    #[must_use]
    pub fn options(mut self, options: Vec<Choice<T>>) -> Self {
        self.options = options;
        self
    }

    /// How many to a row (2 unless said).
    #[must_use]
    pub fn columns(mut self, columns: u16) -> Self {
        self.columns = columns.max(1);
        self
    }

    /// Runs with the value picked.
    #[must_use]
    pub fn on_pick(mut self, on_pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Rc::new(on_pick);
        self
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for Choices<T> {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let id = self.id;
        let value = self.value;
        let on_pick = self.on_pick;
        div()
            .id(id)
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .test_support()
            .grid()
            .grid_cols(self.columns.max(1))
            .gap(space(1.5))
            .children(self.options.into_iter().enumerate().map(|(ix, option)| {
                let chosen = option.value == value;
                let on_pick = on_pick.clone();
                let picked = option.value;
                let label = option.label.clone();
                let hint = option.hint;
                Button::new((id, ix))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(if chosen {
                                t.primary.opacity(0.1)
                            } else {
                                t.background.opacity(0.)
                            })
                            .foreground(t.foreground)
                            .hover(if chosen { t.primary.opacity(0.15) } else { t.accent })
                            .active(t.accent),
                    )
                    .min_w_0()
                    .h_auto()
                    .border_1()
                    .border_color(if chosen { t.primary } else { t.border })
                    .px(space(2.))
                    .py(space(1.5))
                    .role(Role::RadioButton)
                    .toggled(chosen)
                    .when_some(hint.clone(), Button::tooltip)
                    .accessibility_label(match &hint {
                        Some(hint) => label_and_value(&label, hint),
                        None => label.clone(),
                    })
                    .on_click(move |_, window, cx| on_pick(&picked, window, cx))
                    .child(
                        col()
                            .w_full()
                            .min_w_0()
                            .align_start()
                            .text_start()
                            .child(div().font_weight(FontWeight::MEDIUM).child(label))
                            .when_some(hint, |this, hint| {
                                this.child(
                                    div()
                                        .max_w_full()
                                        .truncate()
                                        .text_size(theme::size::XXS)
                                        .text_color(t.muted_foreground)
                                        .child(hint),
                                )
                            }),
                    )
            }))
    }
}

/// [`Choices`] for a dialog whose `on_pick` gets the dialog itself (and redraws it).
pub fn choices<V: 'static, T: Copy + PartialEq + 'static>(
    id: &'static str,
    name: SharedString,
    value: T,
    options: Vec<Choice<T>>,
    columns: u16,
    on_pick: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + Clone + 'static,
    cx: &mut Context<V>,
) -> impl IntoElement {
    Choices::new(id, name, value)
        .options(options)
        .columns(columns)
        .on_pick(cx.listener(move |this, picked: &T, window, cx| {
            on_pick(this, *picked, window, cx);
            cx.notify();
        }))
}

/// The undo step a run's report left in the explorer.
struct UndoSteps {
    explorer: Entity<explorer::Explorer>,
    /// The one step: what it made going to the Recycle Bin, then the files it replaced coming back from it.
    step: explorer::UndoId,
}

/// Records how to take back what `report` made: what it made is recycled and the files it replaced come back
/// from the Recycle Bin, as one step. `None` when it made nothing or there is no explorer.
fn record_undo(report: &Report, what: explorer::UndoWhat, cx: &mut App) -> Option<UndoSteps> {
    if report.made.is_empty() {
        return None;
    }
    // A conversion replaces each original with one made file and recycles the original. Counts that
    // differ mean an original was deleted for good (a drive with no Recycle Bin) or couldn't be
    // recycled: the undo could not bring every original back, so it is not offered.
    if matches!(&what, explorer::UndoWhat::ConvertToUtf8(_)) && report.recycled.len() != report.made.len() {
        return None;
    }
    let explorer = explorer::try_explorer(cx)?;
    // The report names its files as text.
    let back: Vec<explorer::MoveItem> = report
        .recycled
        .iter()
        .filter_map(|r| explorer::MoveItem::back(Path::new(&r.path), PathBuf::from(&r.bin)))
        .collect();
    let action = undo_action(report.made.iter().map(PathBuf::from).collect(), back);
    let step = explorer.update(cx, |explorer, cx| explorer.remember_undo(what, action, cx));
    Some(UndoSteps { explorer, step })
}

/// What takes a run back: recycle what it made; and when it replaced files, bring them back after (a
/// `Sequence` undoes its last action first).
fn undo_action(made: Vec<PathBuf>, replaced: Vec<explorer::MoveItem>) -> explorer::UndoAction {
    if replaced.is_empty() {
        explorer::UndoAction::Recycle(made)
    } else {
        explorer::UndoAction::Sequence(vec![
            explorer::UndoAction::Restore(replaced),
            explorer::UndoAction::Recycle(made),
        ])
    }
}

/// The Undo offer of an action's notification.
struct ActionUndoToast;

/// Keeps how to take back what `report` made, for Ctrl+Z (`record_undo`), and shows the notification that says
/// `done`, with an Undo button for 8 s.
pub fn offer_undo(report: &Report, what: explorer::UndoWhat, done: SharedString, window: &mut Window, cx: &mut App) {
    let Some(UndoSteps { explorer, step }) = record_undo(report, what, cx) else {
        return;
    };
    let key = glint_model::num::usize_from_u64(step.0);
    let note = Notification::success(done)
        .id1::<ActionUndoToast>(key)
        .action(move |_, _, _| {
            let explorer = explorer.clone();
            Button::new("action-undo")
                .label(t!("Undo"))
                .on_click(move |_, window, cx| {
                    explorer.update(cx, |e, cx| e.undo(Some(step), cx)).detach();
                    window.remove_notification1::<ActionUndoToast>(key, cx);
                })
        });
    window.push_notification(note, cx);
    // The offer stays 8 s.
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(8)).await;
        handle
            .update(cx, |_, window, cx| {
                window.remove_notification1::<ActionUndoToast>(key, cx);
            })
            .ok();
    })
    .detach();
}

/// The tools model the install cards read (`None` without core, which never happens in the app). It looks for
/// every tool as it is made.
pub fn tools_model(cx: &mut App) -> Option<Entity<Tools>> {
    let core = cx.try_global::<core_bridge::Core>()?;
    let backend: Arc<dyn SettingsBackend> = Arc::new(SettingsCoreBackend::new(core.app.clone()));
    Some(cx.new(|cx| Tools::new(backend, cx)))
}

/// The tools a dialog needs and the cards that install them.
pub struct Tooling {
    tools: Option<Entity<Tools>>,
}

impl Tooling {
    /// Looks for the tools through `backend`; with none (nothing to wait for) every tool counts as there.
    pub fn from_backend<V: 'static>(backend: Option<Arc<dyn SettingsBackend>>, cx: &mut Context<V>) -> Self {
        let tools = backend.map(|backend| cx.new(|cx| Tools::new(backend, cx)));
        Self { tools }
    }

    /// Runs `on_change` whenever the tools are looked for again or one is installed. Keep the subscription.
    pub fn observe<V: 'static>(
        &self,
        cx: &mut Context<V>,
        on_change: impl Fn(&mut V, &mut Context<V>) + 'static,
    ) -> Option<Subscription> {
        let tools = self.tools.as_ref()?;
        Some(cx.observe(tools, move |this, _, cx| on_change(this, cx)))
    }

    /// Whether the tool `id` is there; false until the tools are known.
    pub fn ready(&self, id: &str, cx: &App) -> bool {
        match &self.tools {
            // With no tools model at all, every tool counts as there (a dialog started without core's tools, as in
            // the tests that don't care).
            None => true,
            Some(tools) => tools.read(cx).tool(id).is_some_and(|info| info.origin.is_some()),
        }
    }

    /// The card that says a feature needs the tool `id` and installs it; `None` once it is there, or before the tools
    /// are known.
    pub fn card(&self, id: &str, why: SharedString, icon_name: IconName, cx: &App) -> Option<AnyElement> {
        tools::needed(self.tools.as_ref()?, id, why, icon_name, cx)
    }
}

#[cfg(test)]
mod undo_tests {
    use super::*;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::testing;
    use glint_core::actions::Recycled;
    use gpui_kit::TestAppContext;

    fn report(replaced: bool) -> Report {
        Report {
            made: vec!["C:\\a\\x.min.png".into()],
            recycled: if replaced {
                vec![Recycled {
                    path: "C:\\a\\x.png".into(),
                    bin: "C:\\bin\\x.png".into(),
                }]
            } else {
                Vec::new()
            },
            failed: Vec::new(),
            marks_left: Vec::new(),
            before: 0,
            after: 0,
            stopped: false,
            elapsed_ms: 0.0,
        }
    }

    fn setup(cx: &mut TestAppContext) -> (FakeDisk, Entity<explorer::Explorer>) {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", Vec::new());
        disk.folder("C:\\a", vec![file("C:\\a", "x.min.png", 1, 1)]);
        disk.folder("C:\\bin", vec![file("C:\\bin", "x.png", 1, 1)]);
        let source = disk.source();
        cx.update(|cx| explorer::init_with(cx, source));
        let e = cx.update(|cx| explorer::explorer(cx));
        (disk, e)
    }

    #[gpui_kit::test]
    fn a_run_that_made_files_is_one_recycle_step(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, e) = setup(cx);
        cx.update(|cx| {
            // A copy has no originals to bring back: its undo is the recycle of what it made.
            record_undo(&report(false), explorer::UndoWhat::Copy(1), cx);
        });
        assert_eq!(
            e.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone())),
            Some(explorer::UndoWhat::Copy(1))
        );
        let task = e.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        assert_eq!(disk.ops().len(), 1);
        assert!(matches!(disk.ops()[0], explorer::FileOp::Delete { .. }));
    }

    #[gpui_kit::test]
    fn a_run_that_replaced_files_is_one_ctrl_z(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, e) = setup(cx);
        cx.update(|cx| {
            record_undo(&report(true), explorer::UndoWhat::ConvertToUtf8(1), cx);
        });
        let task = e.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        // What was made is recycled, then the original comes back from the bin: both in the one press.
        let ops = disk.ops();
        assert_eq!(ops.len(), 2);
        assert!(matches!(ops[0], explorer::FileOp::Delete { .. }));
        assert!(!disk.exists("C:\\a\\x.min.png") && disk.exists("C:\\a\\x.png"));
        match &ops[1] {
            explorer::FileOp::Restore { items, .. } => {
                assert_eq!(items[0].path, Path::new("C:\\bin\\x.png"));
                assert_eq!(items[0].folder, Path::new("C:\\a"));
                assert_eq!(items[0].name, "x.png");
            }
            other => panic!("{other:?}"),
        }
        // Nothing is left to undo, and nothing was made when nothing was made.
        assert!(e.read_with(cx, |e, _| e.next_undo().is_none()));
        let mut none = report(true);
        none.made.clear();
        assert!(
            cx.update(|cx| record_undo(&none, explorer::UndoWhat::ConvertToUtf8(1), cx))
                .is_none()
        );
        assert!(e.read_with(cx, |e, _| e.next_undo().is_none()));
    }

    /// A conversion replaces each original with one made file, and the original goes to the Recycle Bin. When
    /// the report has no recycled original (a drive with no Recycle Bin deleted it for good), no undo is
    /// recorded: it could only recycle the made file, and restore nothing.
    #[gpui_kit::test]
    fn a_conversion_that_left_an_original_unrecycled_offers_no_undo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, e) = setup(cx);
        let step = cx.update(|cx| record_undo(&report(false), explorer::UndoWhat::ConvertToUtf8(1), cx));
        assert!(
            step.is_none(),
            "the undo would only recycle the made file, as no original is in the bin"
        );
        assert!(e.read_with(cx, |e, _| e.next_undo().is_none()));
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn a_failure_reads_as_the_reason_it_was_given() {
        let _guard = crate::testing::lock();
        assert_eq!(CoreError::failed("access denied").to_string(), "access denied");
        assert_eq!(CoreError::NotRunning.to_string(), "Glint's engine isn't running");
        assert_eq!(CoreError::NoWindow.to_string(), "Glint's window isn't open");
        assert_eq!(CoreError::SearchNotReady.to_string(), "Glint's search isn't ready yet");
    }

    #[test]
    fn a_task_that_never_answered_is_lost_not_failed() {
        use glint_core::host::async_runtime::{block_on, spawn};
        let joined: Result<u8, JoinError> = block_on(spawn(async { panic!("gone") }));
        let error = joined.expect_err("the task panicked");
        let reason = error.to_string();
        assert_eq!(CoreError::from(error), CoreError::Lost(reason));
        assert_ne!(CoreError::failed("gone"), CoreError::Lost("gone".to_string()));
    }

    /// The window's own words for a call that got no answer are in the interface's language, a task that panicked
    /// included.
    #[test]
    fn why_a_call_got_no_answer_is_said_in_the_interfaces_language() {
        use glint_core::host::async_runtime::{block_on, spawn};
        use glint_model::i18n::{Language, speaking};
        let joined: Result<u8, JoinError> = block_on(spawn(async { panic!("gone") }));
        let panicked = joined.expect_err("the task panicked");
        let said = speaking(Language::Pseudo, || {
            [
                CoreError::NotRunning,
                CoreError::NoWindow,
                CoreError::SearchNotReady,
                CoreError::from(panicked),
            ]
            .map(|error| error.to_string())
        });
        for text in said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
