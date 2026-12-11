//! Import marks…: the preview of what a tag.dat, an XYplorerTag.dat or a Glint export would do, how far it is,
//! and what happened.
//!
//! [`ImportDialog`] asks the [`Backend`] for a plan and draws what the plan says. A choice that changes the plan
//! asks again, and the newest answer wins.
//!
//! Import closes the dialog and runs in a task of the window, one import at a time. When it ends, the labels, the
//! follow switch and [`crate::explorer::tags::TagsChanged`] are updated, and one Undo step is made, even when the
//! window has closed meanwhile; the window, while it is there, says what happened. Undo takes the labels back too,
//! but only while Settings' labels are still what the import made them.

use super::action_run::CoreError;
use super::{main_action, show};
use crate::kit::prelude::*;
use crate::platform::pickers;
use crate::{core_bridge, i18n, state, t, theme};
use glint_core::marks::{ImportOptions, ImportPlan};
use glint_model::format::{format_date, plural};
use glint_model::marks::{Label, Meet, XyExtra};
use glint_model::paths::base_name;
use std::sync::Arc;
use std::time::Duration;

/// The dialog's width.
const WIDTH: f32 = 640.;
/// Every row of What happened has this height, in rems, so the list can draw only what is on screen.
const ROW_HEIGHT: f32 = 1.75;
/// How long the notice that offers Undo and What happened stays (longer than a plain Undo offer: the person may
/// want to read the list).
const NOTICE_FOR: Duration = Duration::from_secs(20);

mod backend;
mod happened;
mod run;
mod sections;
mod words;

pub use backend::{Backend, CoreBackend};
use run::run;
use words::{Digest, is_tag_dat};

/// Where the plan stands.
enum Phase {
    /// Asking core for the first plan.
    Reading,
    /// Core couldn't, with why.
    Failed(CoreError),
    /// The plan, as it is shown (and applied).
    Ready(Box<ImportPlan>),
}

/// The preview of an import.
pub struct ImportDialog {
    source: String,
    backend: Arc<dyn Backend>,
    /// What was chosen so far; every change asks core again.
    options: ImportOptions,
    phase: Phase,
    digest: Digest,
    /// The source's extra columns, kept from the first plan that had them: a plan made without extras may not list
    /// them, and the switch that brings them back must stay.
    extras: Vec<XyExtra>,
    /// The plan being asked for (the newest answer wins).
    seq: u64,
    /// A plan is on its way: Import waits.
    pending: bool,
    /// "Keep following this file" (only offered for a tag.dat).
    follow: bool,
    /// The label row whose choices are open.
    pointing: Option<usize>,
}

impl ImportDialog {
    /// A dialog for `source` that asks for its plan at once. `have` is Glint's labels as they are now.
    pub fn new(source: String, backend: Arc<dyn Backend>, have: Vec<Label>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            source,
            backend,
            options: ImportOptions {
                extras: true,
                have,
                ..ImportOptions::default()
            },
            phase: Phase::Reading,
            digest: Digest::default(),
            extras: Vec::new(),
            seq: 0,
            pending: false,
            follow: false,
            pointing: None,
        };
        this.plan_again(cx);
        this
    }

    /// The plan shown, once there is one.
    #[must_use]
    pub fn plan(&self) -> Option<&ImportPlan> {
        match &self.phase {
            Phase::Ready(plan) => Some(plan),
            _ => None,
        }
    }

    /// Whether a plan is being asked for.
    #[cfg(test)]
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.pending || matches!(self.phase, Phase::Reading)
    }

    /// Asks core for the plan with the options as they are now, on core's runtime.
    fn plan_again(&mut self, cx: &mut Context<Self>) {
        self.seq += 1;
        self.pending = true;
        let seq = self.seq;
        let call = self.backend.plan(self.source.clone(), self.options.clone());
        cx.spawn(async move |this, cx| {
            let result = call.await;
            this.update(cx, |this, cx| {
                if this.seq != seq {
                    return;
                }
                this.pending = false;
                match result {
                    Ok(plan) => {
                        // A column with no caption is one XYplorer keeps unused (`|0|0|0|||||`): not listed.
                        let named: Vec<XyExtra> = plan
                            .extras
                            .iter()
                            .filter(|e| !e.caption.trim().is_empty())
                            .cloned()
                            .collect();
                        if !named.is_empty() {
                            this.extras = named;
                        }
                        this.digest = Digest::of(&plan, this.options.meet);
                        this.phase = Phase::Ready(Box::new(plan));
                    }
                    Err(error) => this.phase = Phase::Failed(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Points the source's label `name` at the Glint label `to` (empty: as a tag) and plans again.
    pub fn point(&mut self, name: String, to: String, cx: &mut Context<Self>) {
        self.options.labels.retain(|(from, _)| *from != name);
        self.options.labels.push((name, to));
        self.pointing = None;
        self.plan_again(cx);
    }

    /// Brings the extra columns in, or leaves them out, and plans again.
    pub fn set_extras(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.options.extras != on {
            self.options.extras = on;
            self.plan_again(cx);
        }
    }

    /// Chooses how Glint's own marks are met and plans again.
    pub fn set_meet(&mut self, how: Meet, cx: &mut Context<Self>) {
        if self.options.meet != how {
            self.options.meet = how;
            self.plan_again(cx);
        }
    }

    /// Asks for XYplorer's folder and plans again with it.
    fn choose_base(&mut self, window: &Window, cx: &mut Context<Self>) {
        let picking = self.backend.pick_folder(core_bridge::hwnd_of(window));
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = pickers::chosen(picking, cx).await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.options.base = Some(folder);
                this.plan_again(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Whether Import can be pressed: a plan is shown, no newer one is on its way, and something would change or the
    /// file is to be followed.
    #[must_use]
    pub fn can_import(&self) -> bool {
        matches!(self.phase, Phase::Ready(_)) && !self.pending && (self.digest.changes || self.follows())
    }

    /// Whether the follow switch is offered (an XYplorer file named tag.dat).
    #[must_use]
    pub fn offers_follow(&self) -> bool {
        is_tag_dat(&self.source)
    }

    /// Whether the import is to keep following its file: the switch is offered and on.
    fn follows(&self) -> bool {
        self.follow && self.offers_follow()
    }

    /// Sets the follow switch (applied to the settings when the import is).
    pub fn set_follow(&mut self, on: bool, cx: &mut Context<Self>) {
        self.follow = on;
        cx.notify();
    }

    /// The source's line: name, version, when it changed, and what is in it.
    #[must_use]
    pub fn source_line(&self) -> Option<SharedString> {
        let plan = self.plan()?;
        let mut head = vec![base_name(&plan.source).to_string()];
        if plan.version > 0 {
            head.push(t!("version {v}", v = plan.version).to_string());
        }
        let when = format_date(plan.changed, None, i18n::language());
        if !when.is_empty() {
            head.push(t!("changed {when}", when = when).to_string());
        }
        let mut parts = vec![
            i18n::join(&head, i18n::Separator::Comma),
            plural(self.digest.items, "item"),
            plural(plan.labels.len(), "label"),
            plural(self.digest.tags, "tag"),
            plural(self.digest.comments, "comment"),
        ];
        if !self.extras.is_empty() {
            parts.push(plural(self.extras.len(), "extra column"));
        }
        Some(i18n::join(&parts, i18n::Separator::Dot).into())
    }

    /// Imports: closes the dialog and applies the plan shown, in the window. While another import runs, it says so
    /// and the dialog stays.
    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Ready(plan) = &self.phase else {
            return;
        };
        if !self.can_import() {
            return;
        }
        if run::is_running(cx) {
            window.push_notification(run::one_at_a_time(), cx);
            return;
        }
        let plan = (**plan).clone();
        let follow = self.follows();
        let backend = self.backend.clone();
        window.close_dialog(cx);
        run(window, cx, &backend, plan, follow);
    }
}

impl Render for ImportDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col()
            .id("marks-import")
            .role(Role::Group)
            .aria_label(t!("Import marks"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.));
        match &self.phase {
            Phase::Reading => {
                super::no_main(cx);
                root.child(
                    div()
                        .id("marks-import-reading")
                        .role(Role::Status)
                        .aria_label(t!("Reading…"))
                        .test_support()
                        .text_color(t.muted_foreground)
                        .child(t!("Reading…")),
                )
            }
            Phase::Failed(error) => {
                main_action(cx, true, |_, window, cx| window.close_dialog(cx));
                let reason = SharedString::from(error.to_string());
                root.child(
                    div()
                        .id("marks-import-error")
                        .role(Role::Alert)
                        .aria_label(reason.clone())
                        .test_support()
                        .text_color(t.destructive)
                        .child(reason.clone()),
                )
                .child(
                    row_start().justify_end().child(
                        Button::new("marks-import-close")
                            .primary()
                            .label(t!("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
                )
            }
            Phase::Ready(plan) => {
                let plan = plan.clone();
                let can = self.can_import();
                main_action(cx, can, ImportDialog::apply);
                root.child(self.preview(&plan, &t, cx)).child(
                    row_start()
                        .justify_end()
                        .gap(space(2.))
                        .child(
                            Button::new("marks-import-cancel")
                                .ghost()
                                .label(t!("Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("marks-import-apply")
                                .primary()
                                .label(t!("Import"))
                                .disabled(!can)
                                .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                        ),
                )
            }
        }
    }
}

/// Opens the dialog on `source` and gives its view.
fn show_dialog(window: &mut Window, cx: &mut App, source: String, backend: Arc<dyn Backend>) -> Entity<ImportDialog> {
    let have = state::try_settings(cx)
        .map(|settings| settings.labels.clone())
        .unwrap_or_default();
    let view = cx.new(|cx| ImportDialog::new(source, backend, have, cx));
    show(window, cx, t!("Import marks"), px(WIDTH), view.clone());
    view
}

/// Opens the import for `source`, or asks for a file first when there is none (nothing opens when none is chosen).
/// A secondary window says the import is the main window's, which keeps the labels it brings, and while an import
/// runs, nothing opens and the window says so.
pub fn open(window: &mut Window, cx: &mut App, source: Option<String>) {
    open_with(window, cx, source, Arc::new(CoreBackend));
}

/// [open] on `backend`, for tests.
pub fn open_with(window: &mut Window, cx: &mut App, source: Option<String>, backend: Arc<dyn Backend>) {
    if crate::platform::secondary::is_secondary() {
        window.push_notification(
            Notification::warning(t!("Labels are kept by the main Glint window. Import the marks there."))
                .title(t!("Couldn't import the marks")),
            cx,
        );
        return;
    }
    if run::is_running(cx) {
        window.push_notification(run::one_at_a_time(), cx);
        return;
    }
    if let Some(source) = source.filter(|source| !source.trim().is_empty()) {
        show_dialog(window, cx, source, backend);
    } else {
        let picking = backend.pick(core_bridge::hwnd_of(window));
        window
            .spawn(cx, async move |cx| {
                let Some(source) = pickers::chosen(picking, cx).await else {
                    return;
                };
                if source.trim().is_empty() {
                    return;
                }
                cx.update(|window, cx| {
                    show_dialog(window, cx, source, backend);
                })
                .ok();
            })
            .detach();
    }
}

#[cfg(test)]
mod picking_tests;
#[cfg(test)]
mod tests;
