//! Import marks…: the preview of what a tag.dat, an XYplorerTag.dat or a
//! Glint export would do, then how far it is, then what happened.
//!
//! **What this file is.** [ImportDialog] asks the [Backend] for a plan (core reads the file and finds the items,
//! never on the UI thread) and draws what the plan says: every number on screen comes from the plan core answered.
//! A choice that changes the plan (a label pointed at another, the extra columns, how Glint's own marks are met, XYplorer's
//! folder) asks again; the newest answer wins, and the Import button waits for it.
//!
//! **Applying.** Import closes the dialog; how far it is shows the way archive work does (notices.rs): a notice
//! "Importing marks… 40%" that is pushed again as the percent changes, and the taskbar button's bar. The run goes on
//! in a task of the window, not of the dialog. When it ends, in this order: the labels in the settings, the follow
//! switch, [tags::TagsChanged] for the paths, one Undo step ("import of 1,190 items"), and a notice with **Undo** and
//! **What happened**.
//!
//! **Undo takes the labels back too**, as one step with the marks ([UndoAction::Labels] in a `Sequence`), but only
//! while Settings' labels are still what the import made them: the person's own changes since stay (and Undo says
//! nothing more than its own words).

use super::tags;
use crate::explorer::{self, UndoAction};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::platform::pickers::{self, Filter, Options};
use crate::platform::window_state::{self, ProgressState};
use crate::{core_bridge, i18n, state, t, theme};
use glint_core::host::ipc::Channel;
use glint_core::marks::apply::apply_labels;
use glint_core::marks::{At, ImportOptions, ImportPlan, ImportReport, LabelPlan, Progress};
use glint_model::format::{format_count, format_date, plural};
use glint_model::marks::{Label, MAX_LABELS, Meet, XyExtra, XyKind, meet, tidy};
use glint_model::paths::base_name;
use gpui_kit::UniformListScrollHandle;
use std::cell::Cell;
use std::collections::HashSet;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// The dialog's width.
const WIDTH: f32 = 640.;
/// Every row of What happened has this height, in rems, so the list can draw only what is on screen.
const ROW_HEIGHT: f32 = 1.75;
/// How long the notice that offers Undo and What happened stays (longer than a plain Undo offer: the person may
/// want to read the list).
const NOTICE_FOR: Duration = Duration::from_secs(20);

/// A boxed core call.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// What the dialog asks of the PC. [`CoreBackend`] is the real one; tests give a fake.
pub trait Backend: Send + Sync {
    /// A file the person picks (Windows' open dialog); None when cancelled. `owner` is the window's handle.
    fn pick(&self, owner: isize) -> Fut<Option<String>>;
    /// XYplorer's folder, picked the same way.
    fn pick_folder(&self, owner: isize) -> Fut<Option<String>>;
    /// Reads `source` and plans the import (`import_plan`).
    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan>;
    /// Applies the plan, saying how far it is on `progress` (`import_apply`).
    fn apply(&self, plan: ImportPlan, progress: Channel<Progress>) -> Fut<ImportReport>;
}

/// glint-core's import, and Windows' pickers.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn pick(&self, owner: isize) -> Fut<Option<String>> {
        pickers::open_file(
            Options::new()
                .title(t!("Import marks").to_string())
                .filter(Filter::new(t!("Marks files").to_string(), &["dat", "jsonl"]))
                .filter(Filter::new(t!("All files").to_string(), &["*"]))
                .owner(owner),
        )
    }

    fn pick_folder(&self, owner: isize) -> Fut<Option<String>> {
        pickers::open_folder(Options::new().title(t!("XYplorer's folder").to_string()).owner(owner))
    }

    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan> {
        let planning = glint_core::marks::import_plan(source.into(), options);
        core_bridge::call(async move { planning.await.map_err(|e| e.to_string()) })
    }

    fn apply(&self, plan: ImportPlan, progress: Channel<Progress>) -> Fut<ImportReport> {
        let applying = glint_core::marks::import_apply(plan, progress);
        core_bridge::call(async move { applying.await.map_err(|e| e.to_string()) })
    }
}

// ---- What a plan comes to ---------------------------------------------------------------------------------

/// The numbers the plan comes to, made once when it arrives (a frame only reads them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Digest {
    items: usize,
    /// Different tags (any case) over all the items.
    tags: usize,
    /// Items that get a comment.
    comments: usize,
    here: usize,
    moved: usize,
    away: usize,
    missing: usize,
    /// Items Glint has marks on already.
    marked: usize,
    /// The drives and servers the away items are on, sorted.
    drives: Vec<String>,
    /// Whether applying the plan would change anything.
    changes: bool,
}

impl Digest {
    fn of(plan: &ImportPlan, how: Meet) -> Self {
        let mut digest = Digest {
            items: plan.items.len(),
            ..Digest::default()
        };
        let mut tags = HashSet::new();
        let mut drives = HashSet::new();
        for item in &plan.items {
            tags.extend(item.gets.tags.iter().map(|tag| tag.to_lowercase()));
            digest.comments += usize::from(item.gets.comment.is_some());
            match &item.at {
                At::Here => digest.here += 1,
                At::Moved { .. } => digest.moved += 1,
                At::Away => {
                    digest.away += 1;
                    drives.insert(drive_of(&item.path));
                }
                At::Missing => digest.missing += 1,
            }
            digest.marked += usize::from(item.has.is_some());
            let empty = item.gets == glint_model::marks::Marks::default();
            digest.changes |= !empty
                && match (&item.at, &item.has) {
                    // Waiting items go into the ledger; items without marks of Glint's take what the source has.
                    (At::Away | At::Missing, _) | (_, None) => true,
                    (_, Some(has)) => meet(has, &item.gets, how).0 != tidy(has),
                };
        }
        digest.tags = tags.len();
        let mut drives: Vec<String> = drives.into_iter().collect();
        drives.sort();
        digest.drives = drives;
        digest
    }
}

/// The drive (`C:`) or server (`\\server`) a path is on.
fn drive_of(path: &str) -> String {
    match path.strip_prefix("\\\\") {
        Some(rest) => format!("\\\\{}", rest.split('\\').next().unwrap_or("")),
        None => path.chars().take(2).collect::<String>().to_uppercase(),
    }
}

/// Whether `source` is XYplorer's own `tag.dat` (the one Glint can keep following).
fn is_tag_dat(source: &str) -> bool {
    base_name(source).eq_ignore_ascii_case("tag.dat")
}

/// What a label of the source becomes, in words. `shown`: with the names isolated for drawing.
fn becomes_words(label: &LabelPlan, shown: bool) -> SharedString {
    let said = |name: &str| -> SharedString {
        if shown {
            isolate(name.to_string())
        } else {
            name.to_string().into()
        }
    };
    if label.to.is_empty() {
        t!("comes in as a tag")
    } else if label.new {
        t!("New label")
    } else if label.takes_name {
        t!(
            "is {label}, which Glint will then call {name}",
            label = said(&label.to),
            name = said(&label.name)
        )
    } else {
        t!("is {label}", label = said(&label.to))
    }
}

/// What an extra column becomes.
fn extra_words(extra: &XyExtra) -> SharedString {
    let caption = extra.caption.clone();
    match extra.kind {
        XyKind::Checkbox => t!("becomes the tag {caption}", caption = caption),
        XyKind::Rating => t!("becomes tags like {caption}: 4", caption = caption),
        XyKind::List => t!("becomes tags like {caption}: value", caption = caption),
        XyKind::Icon | XyKind::Other(_) => t!("left out"),
        XyKind::Text | XyKind::Number | XyKind::Date | XyKind::Location | XyKind::Image | XyKind::Script => {
            t!("becomes a line of the comment")
        }
    }
}

/// A count as the dialog shows it.
fn count(n: usize) -> String {
    format_count(n)
}

/// A count from core.
fn count_of(n: u64) -> String {
    format_count(usize::try_from(n).unwrap_or(usize::MAX))
}

/// What the notice says when an import ends: the parts that are not 0, or that nothing was left to bring in.
/// `following`: it was started to follow a `tag.dat` that marks nothing yet, and that is what there is to say.
fn notice_words_for(report: &ImportReport, following: bool) -> SharedString {
    if following && report.marked + report.waiting + report.missing == 0 {
        return t!("Glint follows XYplorer: what you mark there shows here when Glint comes to the front");
    }
    notice_words(report)
}

/// [`notice_words_for`] an import that follows nothing new.
fn notice_words(report: &ImportReport) -> SharedString {
    let mut parts: Vec<SharedString> = Vec::new();
    if report.marked > 0 {
        parts.push(t!("Marked {marked}", marked = count_of(report.marked)));
    }
    if report.waiting > 0 {
        parts.push(t!("{waiting} waiting", waiting = count_of(report.waiting)));
    }
    if report.missing > 0 {
        parts.push(t!("{missing} not found", missing = count_of(report.missing)));
    }
    if parts.is_empty() {
        return t!("Nothing to bring in: everything is marked already");
    }
    parts.join(" · ").into()
}

/// Settings' labels become `before` when they are still `made` (what an import left them as): one the person
/// changed since is theirs, and stays. Whether they were put back. Undo of an import and Settings' take back both say
/// nothing more than their own words either way.
pub(crate) fn put_labels_back(cx: &mut App, before: &[Label], made: &[Label]) -> bool {
    let same = state::settings(cx).labels == made;
    if same {
        state::update(cx, |settings| settings.labels = before.to_vec());
    }
    same
}

// ---- The dialog -------------------------------------------------------------------------------------------

/// Where the plan stands.
enum Phase {
    /// Asking core for the first plan.
    Reading,
    /// Core couldn't, with why.
    Failed(SharedString),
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
    /// The source's extra columns, kept from the first plan that had them: a plan made without extras may not list them,
    /// and the switch that brings them back must stay.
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
    pub fn plan(&self) -> Option<&ImportPlan> {
        match &self.phase {
            Phase::Ready(plan) => Some(plan),
            _ => None,
        }
    }

    /// Whether a plan is being asked for.
    #[cfg(test)]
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
            let _ = this.update(cx, |this, cx| {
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
                    Err(reason) => this.phase = Phase::Failed(reason.into()),
                }
                cx.notify();
            });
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
        let picking = self.backend.pick_folder(pickers::owner_of(window));
        cx.spawn(async move |this, cx| {
            if let Ok(Some(folder)) = picking.await {
                let _ = this.update(cx, |this, cx| {
                    this.options.base = Some(folder);
                    this.plan_again(cx);
                });
            }
        })
        .detach();
    }

    /// Whether Import can be pressed: a plan is shown, no newer one is on its way, and something would change.
    pub fn can_import(&self) -> bool {
        matches!(self.phase, Phase::Ready(_)) && !self.pending && self.digest.changes
    }

    /// Whether the follow switch is offered (an XYplorer file named tag.dat).
    pub fn offers_follow(&self) -> bool {
        is_tag_dat(&self.source)
    }

    /// Sets the follow switch (applied to the settings when the import is).
    pub fn set_follow(&mut self, on: bool, cx: &mut Context<Self>) {
        self.follow = on;
        cx.notify();
    }

    /// The source's line: name, version, when it changed, and what is in it.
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
            head.join(", "),
            plural(self.digest.items, "item"),
            plural(plan.labels.len(), "label"),
            plural(self.digest.tags, "tag"),
            plural(self.digest.comments, "comment"),
        ];
        if !self.extras.is_empty() {
            parts.push(plural(self.extras.len(), "extra column"));
        }
        Some(parts.join(" · ").into())
    }

    /// Imports: closes the dialog and applies the plan shown, in the window.
    pub fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Phase::Ready(plan) = &self.phase else {
            return;
        };
        if !self.can_import() {
            return;
        }
        let plan = (**plan).clone();
        let follow = self.follow && self.offers_follow();
        let backend = self.backend.clone();
        window.close_dialog(cx);
        run(window, cx, &backend, plan, follow);
    }
}

// ---- Applying ---------------------------------------------------------------------------------------------

/// The notice that says how far the import is.
struct ImportToast;

/// The notice that says what the import did.
struct DoneToast;

/// The progress notice, with its percent when there is one.
fn working(percent: Option<u8>) -> Notification {
    let words = match percent {
        Some(percent) => t!("Importing marks… {percent}%", percent = percent),
        None => t!("Importing marks…"),
    };
    Notification::info(words).id1::<ImportToast>(0usize).autohide(false)
}

/// How far, in whole percent; None before the total is known.
fn percent_of(progress: Progress) -> Option<u8> {
    if progress.total == 0 {
        return None;
    }
    let percent = progress.done.saturating_mul(100) / progress.total;
    Some(u8::try_from(percent.min(100)).unwrap_or(100))
}

/// Runs the import on core's runtime and shows how far it is (progress arrives at most once a frame, and the
/// notice is pushed again only when the percent changes); `finish` says what happened.
fn run(window: &mut Window, cx: &mut App, backend: &Arc<dyn Backend>, plan: ImportPlan, follow: bool) {
    let (channel, receiver) = core_bridge::stream::<Progress>();
    let call = backend.apply(plan.clone(), channel);
    window.push_notification(working(None), cx);
    window_state::taskbar_progress(window, ProgressState::Indeterminate, None, None);
    let finished = Rc::new(Cell::new(false));
    let ended = finished.clone();
    window
        .spawn(cx, async move |cx| {
            let mut shown = None;
            while let Ok(mut progress) = receiver.recv().await {
                // Only the newest message each time the task wakes.
                while let Ok(newer) = receiver.try_recv() {
                    progress = newer;
                }
                if ended.get() {
                    break;
                }
                let percent = percent_of(progress);
                let push = shown != percent;
                shown = percent;
                let alive = cx.update(|window, cx| {
                    if progress.total > 0 {
                        window_state::taskbar_progress(
                            window,
                            ProgressState::Normal,
                            Some(progress.done),
                            Some(progress.total),
                        );
                    }
                    if push && !ended.get() {
                        window.push_notification(working(percent), cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    window
        .spawn(cx, async move |cx| {
            let result = call.await;
            let _ = cx.update(|window, cx| {
                finished.set(true);
                finish(window, cx, &plan, follow, result);
            });
        })
        .detach();
}

/// The import's one Undo step and its words: the marks as they were, and the labels as they were when the import
/// changed them (`Sequence([Labels, Marks])`, run marks first), else `Marks` alone; none when nothing changed.
fn undo_step(report: &ImportReport, before: Vec<Label>, made: Vec<Label>) -> Option<(String, UndoAction)> {
    let marks = (!report.befores.is_empty()).then(|| UndoAction::Marks(report.befores.clone()));
    let labels = (before != made).then_some(UndoAction::Labels { before, made });
    let action = match (labels, marks) {
        (Some(labels), Some(marks)) => UndoAction::Sequence(vec![labels, marks]),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => return None,
    };
    let what = if report.befores.is_empty() {
        t!("import of labels")
    } else {
        t!("import of {what}", what = plural(report.befores.len(), "item"))
    };
    Some((what.to_string(), action))
}

/// What happens when the import ends (see the module's note for the order).
fn finish(window: &mut Window, cx: &mut App, plan: &ImportPlan, follow: bool, result: Result<ImportReport, String>) {
    window.remove_notification1::<ImportToast>(0usize, cx);
    window_state::taskbar_progress(window, ProgressState::None, None, None);
    let report = match result {
        Ok(report) => report,
        Err(reason) => {
            window.push_notification(Notification::error(reason).title(t!("Couldn't import the marks")), cx);
            return;
        }
    };
    let labels_before = state::settings(cx).labels.clone();
    // A tag.dat that marks nothing yet is only followed: its labels come with the first marks that use them
    // (`marks_follow`), not now, when nothing of XYplorer's is in Glint.
    let only_followed = follow && plan.items.is_empty();
    state::update(cx, |settings| {
        if !only_followed {
            apply_labels(&mut settings.labels, &plan.labels);
        }
        if follow {
            settings.app.follow_xyplorer = true;
        }
    });
    let paths: Vec<String> = report.befores.iter().map(|(path, _)| path.clone()).collect();
    let hub = tags::hub(cx);
    hub.update(cx, |_, cx| cx.emit(tags::TagsChanged { paths }));
    let step = undo_step(&report, labels_before, state::settings(cx).labels.clone()).and_then(|(what, action)| {
        explorer::try_explorer(cx)
            .map(|explorer| explorer.update(cx, |explorer, cx| explorer.remember_undo(what, action, cx)))
    });
    let key = step.map_or(0, |step| glint_model::num::usize_from_u64(step.0));
    let items = Arc::new(report.items.clone());
    let nothing_listed = items.is_empty();
    let mut note = Notification::success(notice_words_for(&report, follow))
        .id1::<DoneToast>(key)
        .autohide(false)
        .content(move |_, _, _| {
            let items = items.clone();
            // With no item there is nothing that happened to list.
            if nothing_listed {
                return div().into_any_element();
            }
            // A row, so the button is as wide as its words and starts where the notice's words do.
            row_start()
                .pt(space(2.))
                .child(
                    Button::new("marks-import-what")
                        .small()
                        .label(t!("What happened"))
                        .on_click(move |_, window, cx| {
                            window.remove_notification1::<DoneToast>(key, cx);
                            open_what_happened(window, cx, items.clone());
                        }),
                )
                .into_any_element()
        });
    if let Some(step) = step {
        note = note.action(move |_, _, _| {
            Button::new("marks-import-undo")
                .label(t!("Undo"))
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<DoneToast>(key, cx);
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
                    }
                })
        });
    }
    window.push_notification(note, cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTICE_FOR).await;
        let _ = handle.update(cx, |_, window, cx| window.remove_notification1::<DoneToast>(key, cx));
    })
    .detach();
}

// ---- Drawing ----------------------------------------------------------------------------------------------

/// A label's dot in its own color (never the accent: a label is not a state).
fn dot(color: u32) -> Div {
    div()
        .size(rems(0.625))
        .flex_none()
        .rounded_full()
        .bg(theme::label_tone(color))
}

/// The heading of a part of the preview.
fn heading(text: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_foreground)
        .child(text)
}

impl ImportDialog {
    /// The labels, each with what it becomes and a list of choices to point it elsewhere.
    fn label_rows(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = plan.labels.iter().enumerate().map(|(ix, label)| {
            let open = self.pointing == Some(ix);
            let words = becomes_words(label, false);
            let name = label.name.clone();
            let mut choices: Vec<Button> = Vec::new();
            if open {
                for (at, have) in self.options.have.iter().enumerate() {
                    let chosen = !label.new && label.to == have.name;
                    let (from, to) = (name.clone(), have.name.clone());
                    choices.push(
                        Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + at))
                            .ghost()
                            .small()
                            .role(Role::RadioButton)
                            .toggled(chosen)
                            .accessibility_label(have.name.clone())
                            .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), to.clone(), cx)))
                            .child(
                                row_start()
                                    .items_center()
                                    .gap(space(1.5))
                                    .child(dot(have.color))
                                    .child(isolate(have.name.clone())),
                            ),
                    );
                }
                let (from, as_new) = (name.clone(), label.name.clone());
                choices.push(
                    Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + MAX_LABELS))
                        .ghost()
                        .small()
                        .role(Role::RadioButton)
                        .toggled(label.new && !label.to.is_empty())
                        .accessibility_label(t!("New label"))
                        .label(t!("New label"))
                        .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), as_new.clone(), cx))),
                );
                let from = name.clone();
                choices.push(
                    Button::new(("marks-import-choice", ix * (MAX_LABELS + 2) + MAX_LABELS + 1))
                        .ghost()
                        .small()
                        .role(Role::RadioButton)
                        .toggled(label.to.is_empty())
                        .accessibility_label(t!("As a tag"))
                        .label(t!("As a tag"))
                        .on_click(cx.listener(move |this, _, _, cx| this.point(from.clone(), String::new(), cx))),
                );
            }
            col()
                .gap(space(1.))
                .child(
                    row_start()
                        .items_center()
                        .gap(space(2.))
                        .child(dot(label.color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(isolate(label.name.clone())),
                        )
                        .child(
                            Button::new(("marks-import-label", ix))
                                .ghost()
                                .small()
                                .label(becomes_words(label, true))
                                .accessibility_label(format!("{}: {}", label.name, words))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.pointing = if this.pointing == Some(ix) { None } else { Some(ix) };
                                    cx.notify();
                                })),
                        ),
                )
                .when(open, |this| {
                    this.child(row_start().flex_wrap().gap(space(1.)).ps(4.).children(choices))
                })
        });
        col()
            .id("marks-import-labels")
            .role(Role::List)
            .aria_label(t!("Labels"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Labels"), t))
            .children(rows)
    }

    /// The extra columns, each with what it becomes, and the switch that leaves them out.
    fn extras_rows(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let label = t!("Bring extra columns in");
        col()
            .id("marks-import-extras")
            .role(Role::List)
            .aria_label(t!("Extra columns"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Extra columns"), t))
            .children(self.extras.iter().enumerate().map(|(ix, extra)| {
                let words = extra_words(extra);
                row_start()
                    .id(("marks-import-extra", ix))
                    .role(Role::ListItem)
                    .aria_label(format!("{}: {}", extra.caption, words))
                    .test_support()
                    .gap(space(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(isolate(extra.caption.clone())),
                    )
                    .child(div().text_color(t.muted_foreground).child(words))
            }))
            .child(
                row_start()
                    .items_center()
                    .gap(space(2.))
                    .child(
                        Switch::new("marks-import-extras-on")
                            .checked(self.options.extras)
                            .accessibility_label(label.clone())
                            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_extras(*on, cx))),
                    )
                    .child(label),
            )
    }

    /// Where the items are, by outcome: only the outcomes that have items.
    fn where_rows(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let digest = &self.digest;
        let mut lines: Vec<AnyElement> = Vec::new();
        if digest.here > 0 {
            lines.push(Self::where_line(t, "marks-import-here", digest.here, t!("Here"), None));
        }
        if digest.moved > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-moved",
                digest.moved,
                t!("Moved since: found where they are now"),
                None,
            ));
        }
        if digest.away > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-away",
                digest.away,
                t!("On a drive that is not connected: they wait"),
                Some(digest.drives.join(", ")),
            ));
        }
        if digest.missing > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-missing",
                digest.missing,
                t!("Not found: they wait"),
                None,
            ));
        }
        if digest.marked > 0 {
            lines.push(Self::where_line(
                t,
                "marks-import-marked",
                digest.marked,
                t!("Already marked in Glint"),
                None,
            ));
        }
        let choices = (digest.marked > 0).then(|| self.meet_choices(cx));
        let needs_base = plan.needs_base.then(|| Self::needs_base_row(cx));
        col()
            .id("marks-import-where")
            .role(Role::List)
            .aria_label(t!("Where the items are"))
            .test_support()
            .gap(space(1.5))
            .child(heading(t!("Where the items are"), t))
            .children(lines)
            .children(choices)
            .children(needs_base)
    }

    /// One line of "Where the items are": how many, in which words, and what else there is to say.
    fn where_line(
        t: &theme::Tokens,
        id: &'static str,
        n: usize,
        words: SharedString,
        more: Option<String>,
    ) -> AnyElement {
        row_start()
            .id(id)
            .role(Role::ListItem)
            .aria_label(format!("{} {}", count(n), words))
            .test_support()
            .gap(space(2.))
            .child(
                div()
                    .w(rems(4.))
                    .flex_none()
                    .text_end()
                    .font_weight(FontWeight::MEDIUM)
                    .child(count(n)),
            )
            .child(div().flex_1().min_w_0().child(words))
            .when_some(more, |this, more| {
                this.child(div().text_color(t.muted_foreground).child(isolate(more)))
            })
            .into_any_element()
    }

    /// How the marks of the file meet the ones Glint already has.
    fn meet_choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let radio = |id: &'static str, how: Meet, words: SharedString, cx: &mut Context<Self>| {
            Button::new(id)
                .ghost()
                .small()
                .role(Role::RadioButton)
                .toggled(self.options.meet == how)
                .accessibility_label(words.clone())
                .label(words)
                .on_click(cx.listener(move |this, _, _, cx| this.set_meet(how, cx)))
        };
        row_start()
            .id("marks-import-meet")
            .role(Role::RadioGroup)
            .aria_label(t!("Already marked in Glint"))
            .test_support()
            .flex_wrap()
            .gap(space(1.))
            .ps(4.)
            .child(radio("marks-import-fill", Meet::Fill, t!("Fill what is empty"), cx))
            .child(radio(
                "marks-import-replace",
                Meet::Replace,
                t!("The file's marks replace Glint's"),
                cx,
            ))
    }

    /// The row that asks where XYplorer's folder is, when the paths cannot be placed without it.
    fn needs_base_row(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .items_center()
            .gap(space(2.))
            .child(
                div()
                    .id("marks-import-needs-base")
                    .role(Role::Status)
                    .aria_label(t!("Glint couldn't tell where XYplorer is"))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .child(t!("Glint couldn't tell where XYplorer is")),
            )
            .child(
                Button::new("marks-import-base")
                    .ghost()
                    .small()
                    .label(t!("Choose its folder…"))
                    .on_click(cx.listener(|this, _, window, cx| this.choose_base(window, cx))),
            )
    }

    /// The preview: everything the plan says.
    fn preview(&self, plan: &ImportPlan, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let line = self.source_line().unwrap_or_default();
        let mut preview = col().gap(space(3.)).child(
            col()
                .gap(space(1.))
                .child(
                    div()
                        .id("marks-import-source")
                        .role(Role::Status)
                        .aria_label(line.clone())
                        .test_support()
                        .child(rtl_line(line)),
                )
                .when(plan.version > 5, |this| {
                    this.child(
                        div()
                            .id("marks-import-newer")
                            .role(Role::Status)
                            .aria_label(t!("A newer format than Glint knows: read by the same rules"))
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("A newer format than Glint knows: read by the same rules")),
                    )
                }),
        );
        if !plan.labels.is_empty() {
            preview = preview.child(self.label_rows(plan, t, cx));
        }
        if !self.extras.is_empty() {
            preview = preview.child(self.extras_rows(t, cx));
        }
        preview = preview.child(self.where_rows(plan, t, cx));
        if self.offers_follow() {
            let label = t!("Keep following this file");
            preview = preview.child(
                row_start()
                    .items_center()
                    .gap(space(2.))
                    .child(
                        Switch::new("marks-import-follow")
                            .checked(self.follow)
                            .accessibility_label(label.clone())
                            .on_click(cx.listener(|this, on: &bool, _, cx| this.set_follow(*on, cx))),
                    )
                    .child(label),
            );
        }
        preview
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
            Phase::Failed(reason) => {
                super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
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
                super::main_action(cx, can, ImportDialog::apply);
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

// ---- What happened ----------------------------------------------------------------------------------------

/// Every item of an import with what happened to it, in a list that draws only the rows on screen.
pub struct WhatHappened {
    items: Arc<Vec<(String, String)>>,
    scroll: UniformListScrollHandle,
}

impl WhatHappened {
    /// The list for `items` (path, outcome).
    pub fn new(items: Arc<Vec<(String, String)>>) -> Self {
        Self {
            items,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// The lines Copy puts on the clipboard: path, a tab, the outcome.
    pub fn lines(&self) -> String {
        self.items
            .iter()
            .map(|(path, outcome)| format!("{path}\t{outcome}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Render for WhatHappened {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let items = self.items.clone();
        let total = items.len();
        let colors = t.clone();
        let list = uniform_list(
            "marks-happened-rows",
            total,
            cx.processor(move |_, range: Range<usize>, _, _| {
                range
                    .filter_map(|ix| {
                        let (path, outcome) = items.get(ix)?;
                        Some(
                            row_start()
                                .id(("marks-happened-row", ix))
                                .role(Role::ListItem)
                                .aria_label(format!("{path}: {outcome}"))
                                .test_support()
                                .h(rems(ROW_HEIGHT))
                                .items_center()
                                .gap(space(2.))
                                .px(space(2.))
                                .text_size(theme::size::XS)
                                .child(div().flex_1().min_w_0().truncate().child(isolate(path.clone())))
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(rems(20.))
                                        .truncate()
                                        .text_color(colors.muted_foreground)
                                        .child(isolate(outcome.clone())),
                                )
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        col()
            .id("marks-happened")
            .role(Role::Group)
            .aria_label(t!("What happened"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                div()
                    .relative()
                    .h(rems(ROW_HEIGHT * glint_model::num::nearest_f32(total.clamp(3, 12))))
                    .child(keeps_wheel(&self.scroll))
                    .child(
                        div()
                            .id("marks-happened-list")
                            .role(Role::List)
                            .aria_label(t!("Items"))
                            .test_support()
                            .size_full()
                            .child(list),
                    ),
            )
            .child(
                row_start()
                    .justify_end()
                    .gap(space(2.))
                    .child(
                        Button::new("marks-happened-copy")
                            .ghost()
                            .label(t!("Copy"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(this.lines()));
                            })),
                    )
                    .child(
                        Button::new("marks-happened-close")
                            .primary()
                            .label(t!("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

/// Opens What happened for `items`.
pub fn open_what_happened(window: &mut Window, cx: &mut App, items: Arc<Vec<(String, String)>>) {
    let view = cx.new(|_| WhatHappened::new(items));
    super::show(window, cx, t!("What happened"), px(WIDTH), view);
}

// ---- Opening ----------------------------------------------------------------------------------------------

/// Opens the dialog on `source` and gives its view.
fn show_dialog(window: &mut Window, cx: &mut App, source: String, backend: Arc<dyn Backend>) -> Entity<ImportDialog> {
    let have = state::try_settings(cx)
        .map(|settings| settings.labels.clone())
        .unwrap_or_default();
    let view = cx.new(|cx| ImportDialog::new(source, backend, have, cx));
    super::show(window, cx, t!("Import marks"), px(WIDTH), view.clone());
    view
}

/// Opens the import for `source`, or asks for a file first when there is none (nothing opens when none is chosen).
pub fn open(window: &mut Window, cx: &mut App, source: Option<String>) {
    open_with(window, cx, source, Arc::new(CoreBackend));
}

/// [open] on `backend`, for tests.
pub fn open_with(window: &mut Window, cx: &mut App, source: Option<String>, backend: Arc<dyn Backend>) {
    if let Some(source) = source.filter(|source| !source.trim().is_empty()) {
        show_dialog(window, cx, source, backend);
    } else {
        let picking = backend.pick(pickers::owner_of(window));
        window
            .spawn(cx, async move |cx| {
                let Ok(Some(source)) = picking.await else {
                    return;
                };
                if source.trim().is_empty() {
                    return;
                }
                let _ = cx.update(|window, cx| {
                    show_dialog(window, cx, source, backend);
                });
            })
            .detach();
    }
}

#[cfg(test)]
mod tests;
