//! The "Edit tags…" dialog: the tags the items share as text, with suggestions under the box.

use super::{
    Backend, Fut, Tags, has_tag, hub, is_comma, offered, parse_typed, set_tags, shared_tags, tag_color, toggled,
};
use crate::dialogs::{main_action, show_out_of};
use crate::explorer::{self, Tab};
use crate::kit::prelude::*;
use crate::{core_bridge, t, theme};
use glint_model::paths::base_name;

/// Where reading the items' tags stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// Reading them.
    Loading,
    /// Read: `shared` holds what every item has.
    Ready,
    /// Couldn't read them, with why. Saving still adds tags; it just can't take any off.
    Failed(SharedString),
}

/// Every tag in use, each with how many items have it (core's `marks_all`).
pub(super) type Known = Vec<(String, u64)>;

/// Where the known tags come from: a boxed async fn, so tests inject one.
pub(super) type Source = Box<dyn Fn() -> Fut<Known> + Send + Sync>;

actions!(tags_dialog, [TakeSuggestion]);

/// Marks that the dialog's keys are bound in this app.
struct SuggestKeysBound;

impl Global for SuggestKeysBound {}

/// Binds Tab in the dialog's box to taking a suggestion, once per app (the box's own, deeper binding is outranked).
fn bind_suggest_keys(cx: &mut App) {
    if cx.has_global::<SuggestKeysBound>() {
        return;
    }
    cx.set_global(SuggestKeysBound);
    cx.bind_keys([KeyBinding::new("tab", TakeSuggestion, Some("TagsDialog > Input"))]);
}

/// The most tags suggested under the box.
const MOST_SUGGESTED: usize = 8;
/// The most rows of the tab whose marks say which tags are used in this folder.
const MOST_ROWS_LOOKED_AT: usize = 2000;

/// The app's source: every tag in use on this PC, from the index and the ledger.
pub(super) fn core_source() -> Source {
    Box::new(|| {
        Box::pin(async {
            let counts = glint_core::marks::marks_all().await?;
            Ok(counts.tags)
        })
    })
}

/// The tags used by the rows of the tab the keyboard is in (lower case), from what `RowFacts` holds: nothing is read.
fn tags_here(cx: &App) -> std::collections::HashSet<String> {
    let rows = explorer::try_explorer(cx).zip(crate::components::row_facts::try_shared(cx));
    let Some((explorer, facts)) = rows else {
        return std::collections::HashSet::default();
    };
    let explorer = explorer.read(cx);
    let paths = explorer
        .active_tab()
        .map(Tab::entries)
        .unwrap_or_default()
        .iter()
        .take(MOST_ROWS_LOOKED_AT)
        // Tags are read by the path as text, so an item whose path isn't Unicode has none.
        .filter_map(|entry| entry.path.to_str());
    facts
        .read(cx)
        .marks_among(paths)
        .values()
        .flat_map(|marks| marks.tags.iter().map(|tag| tag.to_lowercase()))
        .collect()
}

/// The text before the tag being typed (its tags), and the tag being typed: what follows the last comma.
pub(super) fn split_typing(text: &str) -> (Vec<String>, &str) {
    match text.rsplit_once(is_comma) {
        Some((done, typing)) => (parse_typed(done), typing.trim()),
        None => (Vec::new(), text.trim()),
    }
}

/// The tags to suggest for the tag being typed in `text`: those that start with it, then those that contain it
/// (any case); within each, those `here` (lower case) first, then the most used first. Tags in `have` (what the items
/// have) and tags already typed are left out; at most [`MOST_SUGGESTED`]. Nothing typed, nothing suggested.
pub(super) fn suggestions(
    text: &str,
    known: &[(String, u64)],
    here: &std::collections::HashSet<String>,
    have: &[String],
) -> Vec<String> {
    let (done, typing) = split_typing(text);
    let needle = typing.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, bool, std::cmp::Reverse<u64>, &String)> = known
        .iter()
        .filter_map(|(tag, count)| {
            let lower = tag.to_lowercase();
            let tier = if lower.starts_with(&needle) {
                0
            } else if lower.contains(&needle) {
                1
            } else {
                return None;
            };
            if has_tag(have, tag) || has_tag(&done, tag) {
                return None;
            }
            Some((tier, !here.contains(&lower), std::cmp::Reverse(*count), tag))
        })
        .collect();
    // Stable: tags that tie (the recent ones, all with no count) keep their order.
    hits.sort_by_key(|a| (a.0, a.1, a.2));
    hits.into_iter().take(MOST_SUGGESTED).map(|hit| hit.3.clone()).collect()
}

/// `text` with the tag being typed replaced by `tag` and a comma.
pub(super) fn with_chosen(text: &str, tag: &str) -> String {
    let (mut done, _) = split_typing(text);
    done.push(tag.to_string());
    format!("{}, ", done.join(", "))
}

/// The tags of the items being edited, read from the files.
pub(super) struct TagsEdit {
    paths: Vec<String>,
    shared: Vec<String>,
    /// Every tag any of the items has.
    have: Vec<String>,
    state: State,
    /// The tags in use and their counts, once the source answered something; until then (or when it fails or
    /// has nothing) the recent tags stand in.
    known: Option<Known>,
    /// The tags the rows of this folder use (lower case).
    here: std::collections::HashSet<String>,
}

impl TagsEdit {
    /// Reads the tags of `paths` through `backend`, on core's runtime. It suggests the recent tags.
    #[cfg(test)]
    pub(super) fn new(paths: Vec<String>, backend: &dyn Backend, cx: &mut Context<Self>) -> Self {
        Self::start(paths, backend, None, std::collections::HashSet::default(), cx)
    }

    /// `new`, asking `source` once for the tags in use; `here` are the ones this folder uses (lower case).
    pub(super) fn with_source(
        paths: Vec<String>,
        backend: &dyn Backend,
        source: Source,
        here: std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::start(paths, backend, Some(source), here, cx)
    }

    fn start(
        paths: Vec<String>,
        backend: &dyn Backend,
        source: Option<Source>,
        here: std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = backend.read(paths.clone());
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(read).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(lists) => {
                        this.shared = shared_tags(&lists);
                        for tag in lists.iter().flatten() {
                            if !has_tag(&this.have, tag) {
                                this.have.push(tag.clone());
                            }
                        }
                        this.state = State::Ready;
                    }
                    Err(reason) => this.state = State::Failed(reason.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        if let Some(source) = source {
            let ask = source();
            cx.spawn(async move |this, cx| {
                let known = core_bridge::call(ask).await;
                this.update(cx, |this, cx| {
                    this.known = known.ok().filter(|known| !known.is_empty());
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        Self {
            paths,
            shared: Vec::new(),
            have: Vec::new(),
            state: State::Loading,
            known: None,
            here,
        }
    }

    /// The items being edited.
    pub(super) fn paths(&self) -> &[String] {
        &self.paths
    }

    /// The tags every item has (empty until read).
    pub(super) fn shared(&self) -> &[String] {
        &self.shared
    }

    /// Where reading stands.
    pub(super) fn state(&self) -> &State {
        &self.state
    }

    /// The tags to suggest for what is typed in the box: from what is in memory, nothing is asked. `recent` stand
    /// in while the tags in use are not known.
    pub(super) fn suggest(&self, text: &str, recent: &[String]) -> Vec<String> {
        if let Some(known) = &self.known {
            suggestions(text, known, &self.here, &self.have)
        } else {
            let known: Known = recent.iter().map(|tag| (tag.clone(), 0)).collect();
            suggestions(text, &known, &self.here, &self.have)
        }
    }
}

/// "Edit tags…": the tags the items share, as text to change (commas between them), with the color tags and
/// the ones used lately a click away. What is taken off comes off every item; what is added goes on all.
pub(super) struct TagsDialog {
    model: Entity<TagsEdit>,
    tags: Entity<Tags>,
    input: Entity<InputState>,
    /// The box was filled from the files once; after that the person's typing is theirs.
    filled: bool,
    /// The suggestion the arrows are on, if they moved at all.
    picked: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl TagsDialog {
    /// A dialog for the items `model` reads.
    pub(super) fn new(
        model: Entity<TagsEdit>,
        tags: Entity<Tags>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_suggest_keys(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Work, Taxes 2026, Red")));
        let on_input = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            // Enter on a suggestion the arrows chose takes it; otherwise it saves.
            InputEvent::PressEnter { .. } => match this.picked_tag(cx) {
                Some(tag) => this.choose(&tag, window, cx),
                None => this.save(window, cx),
            },
            InputEvent::Change => {
                this.picked = None;
                cx.notify();
            }
            _ => {}
        });
        let on_model = cx.observe_in(&model, window, |this, _, window, cx| {
            this.fill(window, cx);
            cx.notify();
        });
        let on_tags = cx.observe(&tags, |_, _, cx| cx.notify());
        let mut this = Self {
            model,
            tags,
            input,
            filled: false,
            picked: None,
            _subscriptions: vec![on_input, on_model, on_tags],
        };
        this.fill(window, cx);
        this
    }

    /// Puts the shared tags in the box once they are read, unless the person has typed already.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filled || *self.model.read(cx).state() == State::Loading {
            return;
        }
        self.filled = true;
        let shared = self.model.read(cx).shared().join(", ");
        if !shared.is_empty() && self.input.read(cx).value().is_empty() {
            self.input.update(cx, |input, cx| input.set_value(shared, window, cx));
        }
    }

    /// The box's focus handle, so [`open`] can start typing at once.
    pub(super) fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    fn typed(&self, cx: &App) -> Vec<String> {
        parse_typed(&self.input.read(cx).value())
    }

    /// Saves: what is typed is added to every item, what the items shared and is no longer typed comes off.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if *model.state() == State::Loading {
            return;
        }
        let typed = self.typed(cx);
        let removed: Vec<String> = model
            .shared()
            .iter()
            .filter(|tag| !has_tag(&typed, tag))
            .cloned()
            .collect();
        let paths = model.paths().to_vec();
        window.close_dialog(cx);
        set_tags(window, cx, paths, typed, removed);
    }

    /// What is suggested for the tag being typed (worked out from what is in memory).
    pub(super) fn suggestions(&self, cx: &App) -> Vec<String> {
        let text = self.input.read(cx).value();
        self.model.read(cx).suggest(&text, self.tags.read(cx).recent())
    }

    /// The suggestion the arrows are on.
    fn picked_tag(&self, cx: &App) -> Option<String> {
        self.suggestions(cx).get(self.picked?).cloned()
    }

    /// Puts `tag` in the box in place of the tag being typed, with a comma, and keeps the focus there.
    fn choose(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = with_chosen(&self.input.read(cx).value(), tag);
        self.picked = None;
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Tab takes a suggestion (the one the arrows are on, else the first); with none, Tab is the box's own.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.suggestions(cx);
        match list.get(self.picked.unwrap_or(0).min(list.len().saturating_sub(1))) {
            Some(tag) => self.choose(tag, window, cx),
            None => cx.propagate(),
        }
    }

    /// The arrows walk the suggestions.
    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let suggested = self.suggestions(cx);
        let last = suggested.len().saturating_sub(1);
        let key = event.keystroke.key.as_str();
        match key {
            "down" | "up" if !suggested.is_empty() => {
                self.picked = Some(match (key, self.picked) {
                    ("down", Some(ix)) => (ix + 1).min(last),
                    ("down", None) => 0,
                    (_, Some(ix)) => ix.saturating_sub(1),
                    (_, None) => last,
                });
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn toggle(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = toggled(&self.typed(cx), tag).join(", ");
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

impl TagsDialog {
    /// The tags the arrows and Tab pick from.
    fn suggestion_row(
        suggested: Vec<String>,
        picked: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .id("tags-suggestions")
            .role(Role::Group)
            .aria_label(t!("Suggested tags"))
            .test_support()
            .flex_wrap()
            .gap(space(1.))
            .children(suggested.into_iter().enumerate().map(|(ix, tag)| {
                let label = SharedString::from(tag.clone());
                Button::new(("tags-suggestion", ix))
                    .ghost()
                    .compact()
                    .role(Role::Button)
                    .toggled(picked == Some(ix))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(&tag, window, cx)))
                    .child(
                        align_row(1.5)
                            .text_size(theme::size::XS)
                            .child(div().size(space(2.)).rounded_full().bg(tag_color(&label)))
                            .child(isolate(label)),
                    )
            }))
    }

    /// The tags used lately, each a toggle for adding or taking off that tag.
    fn chip_row(
        chips: Vec<String>,
        typed: &[String],
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .id("tags-chips")
            .role(Role::Group)
            .aria_label(t!("Tags to add or take off"))
            .test_support()
            .flex_wrap()
            .gap(space(1.5))
            .children(chips.into_iter().enumerate().map(|(ix, tag)| {
                let on = has_tag(typed, &tag);
                let label = SharedString::from(tag.clone());
                Button::new(("tags-chip", ix))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(if on {
                                t.primary.opacity(0.1)
                            } else {
                                t.background.opacity(0.)
                            })
                            .foreground(t.foreground)
                            .hover(t.accent)
                            .active(t.accent),
                    )
                    .compact()
                    .rounded_full()
                    .border_1()
                    .border_color(if on { t.primary } else { t.border })
                    .role(Role::Button)
                    .toggled(on)
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle(&tag, window, cx)))
                    .child(
                        align_row(1.5)
                            .text_size(theme::size::XS)
                            .child(div().size(space(2.)).rounded_full().bg(tag_color(&label)))
                            .child(isolate(label)),
                    )
            }))
    }

    /// Cancel and Save.
    fn buttons(loading: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .justify_end()
            .gap(space(2.))
            .child(
                Button::new("tags-cancel")
                    .ghost()
                    .label(t!("Cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("tags-save")
                    .primary()
                    .label(t!("Save"))
                    .disabled(loading)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
    }
}

impl Render for TagsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let typed = self.typed(cx);
        let state = self.model.read(cx).state().clone();
        let chips = offered(self.tags.read(cx).recent(), &crate::state::settings(cx).labels);
        let suggested = self.suggestions(cx);
        let picked = self.picked;
        main_action(cx, state != State::Loading, TagsDialog::save);

        col()
            .id("tags-dialog")
            .key_context("TagsDialog")
            .on_action(cx.listener(|this, _: &TakeSuggestion, window, cx| this.take(window, cx)))
            .role(Role::Group)
            .aria_label(t!("Tags"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "Kept in the files themselves: they go where the files go, on NTFS and ReFS drives."
                    )),
            )
            .child(Input::new(&self.input).aria_label(t!("Tags, with commas between them")))
            .when_some(
                match &state {
                    State::Failed(reason) => Some(reason.clone()),
                    _ => None,
                },
                |this, reason| {
                    let line = t!("Couldn't read the tags: {reason}", reason = reason);
                    this.child(
                        div()
                            .id("tags-error")
                            .role(Role::Alert)
                            .aria_label(line.clone())
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.destructive)
                            .child(line),
                    )
                },
            )
            .when(!suggested.is_empty(), |this| {
                this.child(Self::suggestion_row(suggested, picked, cx))
            })
            // No tag used lately, no row: an empty one would be a gap between the box and the buttons.
            .when(!chips.is_empty(), |this| {
                this.child(Self::chip_row(chips, &typed, &t, cx))
            })
            .child(Self::buttons(state == State::Loading, cx))
    }
}

/// The dialog's title: `Tags of “name”` for one item, `Tags of 3 items` for more.
pub(super) fn title(paths: &[String]) -> SharedString {
    match paths {
        [one] => t!("Tags of “{name}”", name = isolate(base_name(one).to_string())),
        _ => t!(
            "Tags of {items}",
            items = glint_model::format::plural(paths.len(), "item")
        ),
    }
}

/// Opens "Edit tags…" for `paths` in `window`. Nothing opens for no paths.
pub fn open(window: &mut Window, cx: &mut App, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    let tags = hub(cx);
    let backend = tags.read(cx).backend();
    let shown = title(&paths);
    let first = paths.first().cloned().unwrap_or_default();
    let here = tags_here(cx);
    let model = cx.new(|cx| TagsEdit::with_source(paths, &*backend, core_source(), here, cx));
    let view = cx.new(|cx| TagsDialog::new(model, tags, window, cx));
    let input = view.read(cx).input().clone();
    show_out_of(window, cx, shown, px(448.), view, first);
    input.update(cx, |input, cx| input.focus(window, cx));
}
