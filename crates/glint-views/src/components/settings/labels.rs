//! Settings → Files → Labels and Marks: the labels renamed, recolored, added,
//! reordered and taken out; following XYplorer; taking back the last import.
//!
//! The edits are pure functions of the list ([rename], [recolor], [add], [`move_by`], [remove]), so they are tested
//! without a window. The two sections are views of their own (made when the Files page first draws them, one pair
//! for each Settings window: [panels]), because a name box needs a window to be made and a section is built
//! without one. What the PC knows about the last import comes through a [Source], which tests replace.

use super::backend::Fut;
use super::widgets;
use crate::explorer::tags::{self, TagsChanged};
use crate::explorer::{ExplorerEvent, OpNotice, UndoWhat};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::marks::LastImport;
use glint_core::marks::apply::{TakeBackError, TakenBack};
use glint_model::format::{format_count, format_date, plural};
use glint_model::marks::{Label, MAX_LABELS, default_labels, label_of};
use glint_model::paths::base_name;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

actions!(
    glint_settings_labels,
    [
        /// Escape in a name box: the name goes back to what the label is called.
        PutNameBack
    ]
);

/// Set once the key is bound.
struct Bound;
impl Global for Bound {}

/// Binds Escape in the name boxes, once per app (the box would take it for itself, as the marks block's do).
fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([KeyBinding::new("escape", PutNameBack, Some("LabelRow > Input"))]);
}

/// The longest a label's name can be, in characters.
const MAX_NAME: usize = 64;

/// The twelve colors a label can be given: today's seven (Tailwind's 500s, as the color tags are) and five more.
/// A fixed palette: there is no free color.
pub(super) const PALETTE: [u32; 12] = [
    0x00ef_4444,
    0x00f9_7316,
    0x00ea_b308,
    0x0022_c55e,
    0x003b_82f6,
    0x00a8_55f7,
    0x009c_a3af,
    0x0014_b8a6,
    0x000e_a5e9,
    0x00ec_4899,
    0x0084_cc16,
    0x00b4_5309,
];

/// What a palette color is called, for the button that chooses it.
pub(super) fn color_name(color: u32) -> SharedString {
    match color {
        0x00ef_4444 => t!("Red"),
        0x00f9_7316 => t!("Orange"),
        0x00ea_b308 => t!("Yellow"),
        0x0022_c55e => t!("Green"),
        0x003b_82f6 => t!("Blue"),
        0x00a8_55f7 => t!("Purple"),
        0x009c_a3af => t!("Gray"),
        0x0014_b8a6 => t!("Teal"),
        0x000e_a5e9 => t!("Sky"),
        0x00ec_4899 => t!("Pink"),
        0x0084_cc16 => t!("Lime"),
        0x00b4_5309 => t!("Brown"),
        _ => t!("Another color"),
    }
}

/// Label `at` called `name`: the old name goes to `was` (nothing on disk is rewritten: files that say it still show
/// this label), and a name that was in its own `was` comes out of it (going back to a name empties it). Refused, in
/// words: empty, over 64 characters or with a line break, or a name another label has or had (any case).
///
/// # Errors
///
/// When `name` is empty, longer than 64 characters, has a line break, or is a name another label has or had.
pub(super) fn rename(labels: &[Label], at: usize, name: &str) -> Result<Vec<Label>, SharedString> {
    let name = name.trim();
    if name.is_empty() {
        return Err(t!("Give the label a name"));
    }
    if name.chars().count() > MAX_NAME || name.contains(['\n', '\r']) {
        return Err(t!("A label's name is one line of 64 characters at most"));
    }
    let Some(old) = labels.get(at) else {
        return Ok(labels.to_vec());
    };
    let others: Vec<Label> = labels
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != at)
        .map(|(_, l)| l.clone())
        .collect();
    if label_of(&others, name).is_some() {
        return Err(t!("Another label is or was called that"));
    }
    if old.name == name {
        return Ok(labels.to_vec());
    }
    let lower = name.to_lowercase();
    let mut next = labels.to_vec();
    if let Some(label) = next.get_mut(at) {
        let came_back = label.was.iter().any(|w| w.to_lowercase() == lower);
        label.was.retain(|w| w.to_lowercase() != lower);
        // Only a different name is remembered: "red" for "Red" is the same label by any case.
        if !came_back && old.name.to_lowercase() != lower {
            label.was.push(old.name.clone());
        }
        label.name = name.to_string();
    }
    Ok(next)
}

/// Label `at` in `color`.
pub(super) fn recolor(labels: &[Label], at: usize, color: u32) -> Vec<Label> {
    let mut next = labels.to_vec();
    if let Some(label) = next.get_mut(at) {
        label.color = color;
    }
    next
}

/// A new label at the end: "New label" (with a number while one is called that), in the first color of the
/// palette no label has. Refused at [`MAX_LABELS`].
///
/// # Errors
///
/// When there are [`MAX_LABELS`] labels already.
pub(super) fn add(labels: &[Label]) -> Result<Vec<Label>, SharedString> {
    if labels.len() >= MAX_LABELS {
        return Err(t!("32 labels at most"));
    }
    let base = t!("New label").to_string();
    let mut name = base.clone();
    let mut n = 2;
    while label_of(labels, &name).is_some() {
        name = format!("{base} {n}");
        n += 1;
    }
    // Past twelve labels colors repeat, round the palette.
    let color = PALETTE
        .iter()
        .copied()
        .find(|c| !labels.iter().any(|l| l.color == *c))
        .unwrap_or(PALETTE[labels.len() % PALETTE.len()]);
    let mut next = labels.to_vec();
    next.push(Label {
        name,
        color,
        was: Vec::new(),
    });
    Ok(next)
}

/// Label `at` one place earlier (-1) or later (1); at the ends nothing changes.
pub(super) fn move_by(labels: &[Label], at: usize, by: i32) -> Vec<Label> {
    let mut next = labels.to_vec();
    let to = if by < 0 { at.checked_sub(1) } else { at.checked_add(1) };
    if let Some(to) = to.filter(|to| *to < next.len() && at < next.len()) {
        next.swap(at, to);
    }
    next
}

/// The list without label `at`. The items that carry it keep its name and are drawn as a tag's color is: nothing is
/// rewritten.
pub(super) fn remove(labels: &[Label], at: usize) -> Vec<Label> {
    let mut next = labels.to_vec();
    if at < next.len() {
        next.remove(at);
    }
    next
}

/// What the Marks section asks of the PC: the last import that can be taken back, and taking it back. Tests give
/// the section a fake (the real one is [`CoreSource`]).
pub(super) trait Source: Send + Sync {
    /// The last import whose journal is still kept.
    fn last_import(&self) -> Fut<Option<LastImport>, JoinError>;
    /// Puts back what the import with this journal changed; answers what became of its items.
    fn take_back(&self, journal: PathBuf) -> Fut<TakenBack, TakeBackFailed>;
}

/// Why an import couldn't be taken back.
#[derive(Debug, thiserror::Error)]
pub(super) enum TakeBackFailed {
    /// The task that puts it back panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Core refused: no data folder, not a journal, or one that can't be read.
    #[error(transparent)]
    Core(#[from] TakeBackError),
}

/// Core's answer.
struct CoreSource;

impl Source for CoreSource {
    fn last_import(&self) -> Fut<Option<LastImport>, JoinError> {
        Box::pin(async { async_runtime::spawn(async { glint_core::marks::last_import() }).await })
    }

    fn take_back(&self, journal: PathBuf) -> Fut<TakenBack, TakeBackFailed> {
        Box::pin(async move { Ok(async_runtime::spawn(glint_core::marks::import_take_back(journal)).await??) })
    }
}

/// The source in use, when a test (or anything else) replaced the real one.
struct Sourced(Arc<dyn Source>);
impl Global for Sourced {}

/// Replaces the source the Marks section asks.
#[cfg(test)]
pub(super) fn set_source(cx: &mut App, source: Arc<dyn Source>) {
    cx.set_global(Sourced(source));
}

fn source(cx: &App) -> Arc<dyn Source> {
    match cx.try_global::<Sourced>() {
        Some(sourced) => sourced.0.clone(),
        None => Arc::new(CoreSource),
    }
}

/// The pair of views a Settings window draws its two sections with, by the window's view.
#[derive(Default)]
struct Panels(HashMap<EntityId, (Entity<LabelRows>, Entity<MarksRows>)>);
impl Global for Panels {}

/// The views of the two sections of `this` Settings window, made the first time they are asked for.
pub(super) fn panels<V: 'static>(cx: &mut Context<V>) -> (Entity<LabelRows>, Entity<MarksRows>) {
    let id = cx.entity_id();
    if let Some(found) = cx.try_global::<Panels>().and_then(|p| p.0.get(&id)) {
        return found.clone();
    }
    let made = (cx.new(LabelRows::new), cx.new(MarksRows::new));
    if !cx.has_global::<Panels>() {
        cx.set_global(Panels::default());
    }
    cx.global_mut::<Panels>().0.insert(id, made.clone());
    // Gone with the window.
    cx.on_release(move |_, cx| {
        cx.global_mut::<Panels>().0.remove(&id);
    })
    .detach();
    made
}

/// The views of the one Settings window there is, for tests.
#[cfg(test)]
pub(super) fn open_panels(cx: &App) -> Option<(Entity<LabelRows>, Entity<MarksRows>)> {
    cx.try_global::<Panels>()?.0.values().next().cloned()
}

/// Puts the labels back as they were (what Undo does).
pub(super) fn restore(cx: &mut App, before: Vec<Label>) {
    state::update(cx, move |s| s.labels = before);
}

/// Changes the labels, and says so with Undo (as Settings' Clear history does).
fn apply(window: &mut Window, cx: &mut App, before: Vec<Label>, after: Vec<Label>) {
    state::update(cx, |s| s.labels = after);
    window.push_notification(
        Notification::success(t!("Labels changed")).action(move |_, _, cx| {
            let before = before.clone();
            Button::new("settings-undo-labels")
                .label(t!("Undo"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    restore(cx, before.clone());
                    this.dismiss(window, cx);
                }))
        }),
        cx,
    );
}

/// Settings → Files → Labels: a row a label.
pub(super) struct LabelRows {
    /// A name box a label, in the labels' order; each with what it is subscribed to and the name it was made for.
    boxes: Vec<(Entity<InputState>, Subscription, String)>,
    /// The words of the last refusal, under the box of the label at its place.
    error: Option<(usize, SharedString)>,
    /// The label whose colors are shown.
    picking: Option<usize>,
    _subscription: Subscription,
}

impl LabelRows {
    fn new(cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        Self {
            boxes: Vec::new(),
            error: None,
            picking: None,
            _subscription: cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
        }
    }

    /// The name box of the label at `i`, for tests.
    #[cfg(test)]
    pub(super) fn input(&self, i: usize) -> Option<Entity<InputState>> {
        self.boxes.get(i).map(|(b, _, _)| b.clone())
    }

    /// The name box of each label, made (or made again when the label's name is not the one the box was made for:
    /// a label moved, or changed from elsewhere) with what each is called now. A box with something typed in it
    /// that was not kept (a refusal) is left alone.
    fn sync_boxes(&mut self, labels: &[Label], window: &mut Window, cx: &mut Context<Self>) {
        self.boxes.truncate(labels.len());
        for (i, label) in labels.iter().enumerate() {
            if self.boxes.get(i).is_some_and(|(_, _, built)| *built == label.name) {
                continue;
            }
            let name = label.name.clone();
            let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
            let subscription = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit(input.entity_id(), window, cx);
                }
            });
            let made = (input, subscription, label.name.clone());
            match self.boxes.get_mut(i) {
                Some(slot) => *slot = made,
                None => self.boxes.push(made),
            }
        }
    }

    /// The name typed in a box becomes the label's name, or its refusal shows under it.
    fn commit(&mut self, input: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.boxes.iter().position(|(b, _, _)| b.entity_id() == input) else {
            return;
        };
        let before = state::settings(cx).labels.clone();
        let typed = self.boxes[at].0.read(cx).value().to_string();
        if before.get(at).is_none_or(|l| l.name == typed) {
            return;
        }
        match rename(&before, at, &typed) {
            Ok(after) => {
                self.error = None;
                // What was typed is the name now: the box stays (and keeps the keyboard).
                if let (Some(label), Some(slot)) = (after.get(at), self.boxes.get_mut(at))
                    && label.name == typed
                {
                    slot.2 = typed;
                }
                if after != before {
                    apply(window, cx, before, after);
                }
            }
            Err(words) => self.error = Some((at, words)),
        }
        cx.notify();
    }

    /// Escape in a box puts its name back, and closes the colors when they are open. True when it did something.
    fn escape(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let name = state::settings(cx).labels.get(at).map(|l| l.name.clone());
        let typing = self
            .boxes
            .get(at)
            .map(|(b, _, _)| b.clone())
            .filter(|b| b.read(cx).focus_handle(cx).is_focused(window));
        let restored = if let (Some(input), Some(name)) = (typing, name)
            && (input.read(cx).value().as_ref() != name.as_str() || self.error.is_some())
        {
            input.update(cx, |input, cx| input.set_value(name, window, cx));
            self.error = None;
            true
        } else {
            false
        };
        let picked = self.picking.take().is_some();
        let did = restored || picked;
        if did {
            cx.notify();
        }
        did
    }

    /// Runs one of the edits that can't be refused here, with Undo.
    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>, edit: impl FnOnce(&[Label]) -> Vec<Label>) {
        let before = state::settings(cx).labels.clone();
        let after = edit(&before);
        self.error = None;
        self.picking = None;
        if after != before {
            apply(window, cx, before, after);
        }
        cx.notify();
    }

    fn row(&self, i: usize, label: &Label, last: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let open = self.picking == Some(i);
        let dot = Button::new(widgets::id(&["settings-label-dot", &i.to_string()]))
            .ghost()
            .small()
            .accessibility_label(t!("Color of {name}", name = label.name.clone()))
            .child(div().size(space(3.)).rounded_full().bg(theme::label_tone(label.color)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.picking = if this.picking == Some(i) { None } else { Some(i) };
                cx.notify();
            }));
        let name_box = self.boxes.get(i).map(|(input, _, _)| {
            col()
                .flex_1()
                .min_w(space(24.))
                .gap(space(1.))
                .child(Input::new(input).aria_label(t!("Name of the label")))
                .children(self.error.clone().filter(|(at, _)| *at == i).map(|(_, words)| {
                    div()
                        .id(widgets::id(&["settings-label-error", &i.to_string()]))
                        .role(Role::Alert)
                        .aria_label(words.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_start()
                        .text_color(t.destructive)
                        .child(words)
                }))
        });
        let quiet = |what: &str, sign: IconName, name: SharedString| {
            Button::new(widgets::id(&["settings-button", &format!("label-{what}-{i}")]))
                .ghost()
                .small()
                .icon(sign)
                .tooltip(name.clone())
                .accessibility_label(name)
        };
        let mut line = row_start()
            .id(widgets::id(&["settings-labelrow", &i.to_string()]))
            .role(Role::Group)
            .aria_label(label.name.clone())
            .test_support()
            .items_start()
            .gap(space(2.))
            .px(space(4.))
            .py(space(2.))
            .key_context("LabelRow")
            .on_action(cx.listener(move |this, _: &PutNameBack, window, cx| {
                // Nothing to put back: Escape is the dialog's.
                if !this.escape(i, window, cx) {
                    cx.propagate();
                }
            }))
            .child(dot)
            .children(name_box)
            // The row's three small actions are signs, each named in its tooltip and for a screen reader: seven
            // rows of worded buttons were louder than the names they are about.
            .child(
                quiet("up", IconName::ChevronUp, t!("Move up"))
                    .disabled(i == 0)
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(window, cx, |l| move_by(l, i, -1)))),
            )
            .child(
                quiet("down", IconName::ChevronDown, t!("Move down"))
                    .disabled(i >= last)
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(window, cx, |l| move_by(l, i, 1)))),
            )
            .child(
                quiet("remove", IconName::X, t!("Remove “{name}”", name = label.name.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(window, cx, |l| remove(l, i)))),
            );
        if open {
            line = line.child(Self::colors(i, label.color, t, cx));
        }
        // The colors open under the row, across its width.
        div().flex_wrap().child(line).into_any_element()
    }

    /// The twelve colors, each a button named by its color; the label's own has a ring.
    fn colors(i: usize, current: u32, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        row_start()
            .id(widgets::id(&["settings-label-colors", &i.to_string()]))
            .role(Role::Group)
            .aria_label(t!("Colors"))
            .test_support()
            .w_full()
            .flex_wrap()
            .gap(space(1.))
            .children(PALETTE.iter().enumerate().map(|(k, color)| {
                let color = *color;
                let dot = div()
                    .size(space(4.))
                    .rounded_full()
                    .border_2()
                    .border_color(if color == current { t.foreground } else { t.card })
                    .child(div().size_full().rounded_full().bg(theme::label_tone(color)));
                Button::new(widgets::id(&["settings-label-color", &i.to_string(), &k.to_string()]))
                    .ghost()
                    .small()
                    .accessibility_label(color_name(color))
                    .child(dot)
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(window, cx, |l| recolor(l, i, color))))
            }))
            .into_any_element()
    }
}

impl Render for LabelRows {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let labels = state::settings(cx).labels.clone();
        self.sync_boxes(&labels, window, cx);
        let last = labels.len().saturating_sub(1);
        let full = labels.len() >= MAX_LABELS;
        let mut rows: Vec<AnyElement> = vec![widgets::note(
            t!("A label is kept in the file by its name. Renaming one changes nothing on disk: files that say the old name show the new one."),
            &t,
        )
        .into_any_element()];
        for (i, label) in labels.iter().enumerate() {
            rows.push(self.row(i, label, last, &t, cx));
        }
        rows.push(
            widgets::with_mark(row_start().relative(), &t!("Add a label"), &t)
                .px(space(4.))
                .py(space(3.))
                .gap(space(2.))
                .flex_wrap()
                .items_center()
                .child(
                    widgets::button("label-add", t!("Add a label"), Some(IconName::Plus))
                        .disabled(full)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit(window, cx, |l| add(l).unwrap_or_else(|_| l.to_vec()));
                        })),
                )
                .when(full, |this| {
                    this.child(
                        div()
                            .id("settings-label-full")
                            .role(Role::Label)
                            .aria_label(t!("32 labels at most"))
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("32 labels at most")),
                    )
                })
                .child(
                    widgets::button("label-defaults", t!("Back to the seven colors"), None)
                        .on_click(cx.listener(|this, _, window, cx| this.edit(window, cx, |_| default_labels()))),
                )
                .into_any_element(),
        );
        widgets::section("labels", t!("Labels"), None, rows, &t)
    }
}

/// Settings → Files → Marks: following XYplorer, and taking back the last import.
pub(super) struct MarksRows {
    /// The last import that can be taken back; None until asked, or when there is none.
    last: Option<LastImport>,
    /// Whether the source has answered (until then the row says nothing).
    known: bool,
    /// A take back is under way.
    busy: bool,
}

impl MarksRows {
    /// What the last-import row says, when it is known.
    pub(super) fn said(&self) -> Option<SharedString> {
        match (&self.last, self.known) {
            (Some(last), _) => {
                let source = base_name(&last.source).to_string();
                let when = format_date(last.at, None, i18n::language());
                Some(t!(
                    "{n} from {name}, {when}",
                    n = format_count(glint_model::num::usize_from_u64(last.items)),
                    name = source,
                    when = when
                ))
            }
            (None, true) => Some(t!("Nothing was imported in the last 30 days")),
            (None, false) => None,
        }
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let this = Self {
            last: None,
            known: false,
            busy: false,
        };
        // An import that ends, and Ctrl+Z on one, change what the last import is: the row asks again.
        if let Some(explorer) = crate::explorer::try_explorer(cx) {
            cx.subscribe(&explorer, |_, explorer, event, cx| {
                let import = |what: &UndoWhat| matches!(what, UndoWhat::Import(_) | UndoWhat::ImportLabels);
                let asks = match event {
                    ExplorerEvent::UndoChanged => explorer.read(cx).next_undo().is_some_and(|(_, what)| import(what)),
                    ExplorerEvent::Operation(OpNotice::Undid { what } | OpNotice::UndoFailed { what, .. }) => {
                        import(what)
                    }
                    _ => false,
                };
                if asks {
                    Self::ask(cx);
                }
            })
            .detach();
        }
        Self::ask(cx);
        this
    }

    /// Asks the source for the last import, off the UI thread.
    fn ask(cx: &mut Context<Self>) {
        let asked = source(cx).last_import();
        cx.spawn(async move |this, cx| {
            let last = asked.await.ok().flatten();
            this.update(cx, |this, cx| {
                this.last = last;
                this.known = true;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.last.clone().filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        let labels = last.labels.zip(last.made);
        let journal = last.journal.clone();
        let done = source(cx).take_back(last.journal);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = done.await;
            // The marks are back whatever became of Settings meanwhile, so what follows from them happens on the
            // app: only the words need Settings.
            if let Ok(taken) = &result {
                AsyncApp::update(cx, |cx| {
                    // Taken back: Ctrl+Z would take back the same import, the labels too, so its step goes.
                    // Kept until now, so a failed take back leaves the undo of the import.
                    if let Some(explorer) = crate::explorer::try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| {
                            if let Some(step) = explorer.import_undo(&journal) {
                                explorer.forget_undo(step, cx);
                            }
                        });
                    }
                    // After the marks: the labels the import made go back too, while they are still as it left
                    // them (the same rule as Undo's); said nothing more of either way.
                    if let Some((before, made)) = &labels {
                        crate::explorer::put_labels_back(cx, before, made);
                    }
                    // Every item it wrote to is read again: one it couldn't put back may hold some of what it had
                    // before (`NotMarked::Partly`).
                    let paths = taken.touched().map(str::to_string).collect();
                    tags::hub(cx).update(cx, |_, cx| cx.emit(TagsChanged { paths }));
                });
            }
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(taken) => {
                        let n = taken.put_back().count();
                        let refused = not_put_back(&taken);
                        let left = left_as_they_are(&taken);
                        if n > 0 || (refused.is_none() && left.is_none()) {
                            window.push_notification(
                                Notification::success(t!("Took back the import of {n}", n = format_count(n))),
                                cx,
                            );
                        }
                        if let Some(left) = left {
                            window.push_notification(Notification::warning(left), cx);
                        }
                        if let Some((title, reason)) = refused {
                            window.push_notification(Notification::error(reason).title(title), cx);
                        }
                        Self::ask(cx);
                    }
                    Err(error) => window.push_notification(Notification::error(error.to_string()), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// What a take back says of the items whose marks it couldn't put back: a title and the first reason, or nothing
/// when every item's went back.
pub(super) fn not_put_back(taken: &TakenBack) -> Option<(SharedString, String)> {
    let refused: Vec<(&str, &glint_model::marks::NotMarked)> = taken.refused().collect();
    let (first, why) = *refused.first()?;
    let title = match refused.as_slice() {
        [_] => t!("Couldn't put back the marks of “{name}”", name = base_name(first)),
        _ => t!(
            "Couldn't put back the marks of {what}",
            what = plural(refused.len(), "item")
        ),
    };
    Some((title, why.to_string()))
}

/// What a take back says of the items it left as they were because their marks may have been set since the import,
/// or nothing when there are none. Ctrl+Z says the same.
pub(super) fn left_as_they_are(taken: &TakenBack) -> Option<SharedString> {
    let first = taken.left.first()?;
    Some(match taken.left.len() {
        1 => t!(
            "Left “{name}” as it is, as its marks may have changed since the import",
            name = base_name(first)
        ),
        n => t!(
            "Left {what} as they are, as their marks may have changed since the import",
            what = plural(n, "item")
        ),
    })
}

impl Render for MarksRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let follow = state::settings(cx).app.follow_xyplorer;
        let said = self.said();
        let button = widgets::button("take-back-import", t!("Take back"), None)
            .disabled(self.last.is_none() || self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.take_back(window, cx)));
        let rows = vec![
            widgets::switch_row(
                "follow-xyplorer",
                t!("Keep following XYplorer"),
                Some(t!(
                    "When its tag.dat changes, what is new in it comes in as Glint starts or comes to the front"
                )),
                follow,
                false,
                |on, _, cx| state::update(cx, |s| s.app.follow_xyplorer = on),
                &t,
            )
            .into_any_element(),
            widgets::setting_row(
                t!("Take back the last import"),
                said,
                vec![button.into_any_element()],
                &t,
            ),
        ];
        widgets::section("marks", t!("Marks"), None, rows, &t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(labels: &[Label]) -> Vec<&str> {
        labels.iter().map(|l| l.name.as_str()).collect()
    }

    #[test]
    fn renaming_red_to_important_remembers_red_and_going_back_forgets_it() {
        let seven = default_labels();
        let renamed = rename(&seven, 0, "Important").unwrap();
        assert_eq!(
            (renamed[0].name.as_str(), renamed[0].was.clone()),
            ("Important", vec!["Red".to_string()])
        );
        let back = rename(&renamed, 0, "Red").unwrap();
        assert_eq!((back[0].name.as_str(), back[0].was.is_empty()), ("Red", true));
        // Only the case: still the one label, and nothing to remember.
        assert_eq!(rename(&seven, 0, "red").unwrap()[0].was, Vec::<String>::new());
    }

    #[test]
    fn a_name_another_label_has_or_had_is_refused_in_any_case() {
        let renamed = rename(&default_labels(), 0, "Important").unwrap();
        assert!(rename(&renamed, 2, "ORANGE").is_err());
        assert!(rename(&renamed, 1, "green").is_err());
        assert!(rename(&renamed, 1, "red").is_err(), "Red is a name label 0 had");
        assert!(rename(&renamed, 1, "Grey").is_err(), "Grey is Gray");
        assert!(rename(&renamed, 0, "important").is_ok(), "its own name is its own");
    }

    #[test]
    fn an_empty_long_or_two_line_name_is_refused_and_one_is_trimmed() {
        let seven = default_labels();
        assert_eq!(rename(&seven, 0, "   ").unwrap_err().as_ref(), "Give the label a name");
        assert!(rename(&seven, 0, &"x".repeat(65)).is_err());
        assert!(rename(&seven, 0, &"x".repeat(64)).is_ok());
        assert!(rename(&seven, 0, "two\nlines").is_err());
        assert_eq!(rename(&seven, 0, "  Urgent \n").unwrap()[0].name, "Urgent");
    }

    #[test]
    fn a_ninth_label_has_a_name_and_a_color_no_other_has_and_the_33rd_is_refused() {
        let mut labels = default_labels();
        labels.push(Label {
            name: "Eighth".into(),
            color: PALETTE[7],
            was: Vec::new(),
        });
        let nine = add(&labels).unwrap();
        assert_eq!(nine[8].name, "New label");
        assert!(labels.iter().all(|l| l.color != nine[8].color));
        let ten = add(&nine).unwrap();
        assert_eq!(ten[9].name, "New label 2");
        assert!(nine.iter().all(|l| l.color != ten[9].color));
        let mut many = default_labels();
        while many.len() < MAX_LABELS {
            many = add(&many).unwrap();
        }
        assert_eq!(add(&many).unwrap_err().as_ref(), "32 labels at most");
    }

    #[test]
    fn moving_at_the_ends_changes_nothing_and_remove_takes_the_one_out() {
        let seven = default_labels();
        assert_eq!(move_by(&seven, 0, -1), seven);
        assert_eq!(move_by(&seven, 6, 1), seven);
        assert_eq!(move_by(&seven, 99, 1), seven);
        assert_eq!(names(&move_by(&seven, 0, 1))[..2], ["Orange", "Red"]);
        assert_eq!(
            names(&remove(&seven, 2)),
            ["Red", "Orange", "Green", "Blue", "Purple", "Gray"]
        );
        assert_eq!(remove(&seven, 9), seven);
        assert_eq!(recolor(&seven, 1, PALETTE[9])[1].color, PALETTE[9]);
        assert_eq!(recolor(&seven, 1, PALETTE[9])[0], seven[0]);
    }

    #[test]
    fn the_palette_is_twelve_different_colors_with_todays_seven_first() {
        let mut sorted = PALETTE.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 12);
        let today: Vec<u32> = default_labels().iter().map(|l| l.color).collect();
        assert_eq!(PALETTE[..7], today[..]);
        assert!(PALETTE.iter().all(|c| color_name(*c).as_ref() != "Another color"));
    }
}
