//! One item's preview with its name, actions and details; Quick Look shows it large, with a close button.
//!
//! The chosen view is shared by the pane and Quick Look and kept from file to file ([`chosen`]). A password that opens
//! something makes the body be built again. A search's line pressed in the list ([`Spot`]) shows this one file as text,
//! until a view is chosen, and a video's cover that is pressed shows this one video.
//!
//! The header's room changes with the place: the pane at the side is narrow, and so is Quick Look for a high picture or
//! in a narrow window. A double-click on it shows the item larger: the pane's in Quick Look, Quick Look's over the whole
//! window. Quick Look's box is dragged by it.
//!
//! Compare works on the pair the explorer would compare (Ctrl+M: [`crate::components::command_bar::Facts`]'s
//! `pair`): two files selected, or one against the other pane's. It is read when the selection moves.

mod find;
mod menu;
mod walked;

use super::choose::{Body, View, ViewChoice, choose, effective_view, views};
use super::details::{DetailsCard, DetailsLine, Reading, brief, has_details, rows};
use super::look::{self, Shape};
use super::marks::MarksBlock;
use super::more;
use super::pane::is_in_sidebar;
use super::picture::release_retired;
use super::player::Kind as PlayerKind;
use super::plugin::PluginPreview;
use super::previewer::{AnyPreviewer, Previewer as _};
use super::sources::{Media, sources};
use super::toolbar::ZoomCommand;
use super::{FoundAt, Spot};
use crate::components::command_bar::{Facts, Pair};
use crate::components::keyed::keyed_with;
#[cfg(test)]
use crate::components::menus::Node;
use crate::components::menus::kinds::takes_marks;
use crate::components::menus::{OpenMenu, Opens, on_disk};
use crate::components::segments::{Segment, segmented_small};
use crate::dialogs::compare_files;
use crate::dialogs::password::{Unlocks, unlocks};
use crate::explorer::{self, ExplorerEvent};
use crate::kit::joined::body_fill;
use crate::kit::prelude::*;
use crate::plugins::{self, Known};
use crate::theme::Ground;
use crate::theme::glass::{OnPane as _, Pane};
use crate::{actions, i18n, state, t, theme};
use find::FindBar;
use glint_model::entries::{FileEntry, is_recycled};
use glint_model::format::format_count;
use glint_model::location::Location;
use glint_model::num::nearest_f32;
use glint_model::paths::into_text;
use glint_model::plugins::OfPlugin;
use glint_model::style::SheetShape;
use gpui_kit::accesskit::Live;
use gpui_kit::{EntityId, IsZero as _, MouseButton, Subscription, Task, canvas, size};
use std::cell::Cell;
use std::rc::Rc;
use walked::Walked;

/// The least width the marks keep beside the details, in spacing units: what their three buttons take at rest.
const MARKS_LEAST: f32 = 56.;

/// A preview narrower than this, in rems, leaves the folder an item is in out of its strip, and Quick Look leaves
/// maximize to the menu.
const NARROW: f32 = 24.;

/// The width under which Quick Look's header has no room for everything in one line, in rem.
const ONE_LINE: f32 = 40.;

/// The height of the header's first line, as [`space`] counts.
pub(super) const HEADER: f32 = 10.;

/// Where an item's preview is: the pane beside the files, or Quick Look over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Pane,
    QuickLook,
}

impl Place {
    /// The start of the ids of the header's buttons, so both can be on screen at once.
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Place::Pane => "preview",
            Place::QuickLook => "quick-look",
        }
    }

    /// Whether a preview has little room there: the pane at the foot of the sidebar.
    #[must_use]
    pub fn has_little_room(self, cx: &App) -> bool {
        self == Place::Pane && is_in_sidebar(cx)
    }
}

/// The item's place in the list Quick Look goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    /// Its row, counting from 0.
    pub at: usize,
    /// How many rows there are.
    pub of: usize,
}

impl Position {
    #[must_use]
    pub fn is_first(self) -> bool {
        self.at == 0
    }

    #[must_use]
    pub fn is_last(self) -> bool {
        self.at + 1 == self.of
    }

    /// "3 of 128".
    pub(super) fn text(self) -> SharedString {
        t!(
            "{n} of {total}",
            n = format_count(self.at + 1),
            total = format_count(self.of)
        )
    }
}

/// What the header asks of its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryEvent {
    /// The close button, or something opened that Quick Look would be over.
    Close,
    /// A double-click on the header, or the maximize button: larger, or back to its size.
    ToggleMaximize,
    /// A press at this place in the window, on the header or on what has no other use for it: Quick Look's box is dragged
    /// by it.
    Hold(Point<Pixels>),
    /// Something is done in the strip under the preview, which may be higher then: Quick Look's box keeps it where it is.
    InStrip,
}

impl EventEmitter<EntryEvent> for EntryView {}

/// The view chosen for files that have it, and the plugin view layered over a video, recording or picture. None is
/// chosen where each shows as it does by itself.
#[derive(Default)]
pub struct Chosen {
    pub view: Option<View>,
    pub overlay: Option<OfPlugin>,
    /// How many times a view was asked for, be it the one that was chosen already.
    asked: usize,
}

impl Chosen {
    /// Shows files in `view`, or each as it does by itself.
    fn show(&mut self, view: Option<View>) {
        self.view = view;
        self.asked += 1;
    }

    /// Lays what the plugin `of` makes of a file over its preview. Videos stay in the view chosen for them.
    fn lay_over(&mut self, of: OfPlugin) {
        self.view = self.view.filter(|view| matches!(view, View::Video | View::Cover));
        self.overlay = Some(of);
    }
}

struct SharedChosen(Entity<Chosen>);

impl Global for SharedChosen {}

/// The shared choice of view.
pub fn chosen(cx: &mut App) -> Entity<Chosen> {
    if let Some(shared) = cx.try_global::<SharedChosen>() {
        return shared.0.clone();
    }
    let chosen = cx.new(|_| Chosen::default());
    cx.set_global(SharedChosen(chosen.clone()));
    chosen
}

/// What decides about an item's previewer, beside the item.
struct Deciding {
    chosen: Entity<Chosen>,
    unlocks: Entity<Unlocks>,
    known: Entity<Known>,
    /// What shows the thing that a search found in the item, if that is why it is shown, and the list of an archive
    /// that is gone through.
    for_found: Option<Body>,
    /// The item is an archive, and a file in it is on screen in its place: a view that is chosen now is that one's.
    is_behind: bool,
    /// Whether videos begin with their cover ([`covers_first`]).
    covers_first: bool,
    /// The item's cover was pressed when views had been asked for so many times ([`Chosen`]): it is the video until
    /// another one is.
    pressed: Option<usize>,
}

/// Whether videos begin with their cover in `place`. Quick Look goes on to the video where it plays that at once.
fn covers_first(place: Place, cx: &App) -> bool {
    let settings = state::settings(cx);
    settings.videos.covers && !(place == Place::QuickLook && settings.quick_look.plays)
}

impl Deciding {
    /// The views that `entry` has.
    fn views(&self, entry: &FileEntry, cx: &App) -> Vec<ViewChoice> {
        views(entry, self.known.read(cx), self.covers_first)
    }

    /// The one of its `views` that `entry` is to be shown in: the one chosen if it has it, or the one that shows what was
    /// found.
    fn view(&self, entry: &FileEntry, views: &[ViewChoice], cx: &App) -> View {
        let shows_found = |view: &View| self.for_found == Some(choose(entry, *view));
        let mut there = views.iter().map(|choice| choice.view);
        there
            .find(shows_found)
            .unwrap_or_else(|| effective_view(views, self.chosen.read(cx).view))
    }

    /// What `entry` calls for now.
    fn key(&self, entry: &FileEntry, cx: &App) -> Key {
        let view = match self.view(entry, &self.views(entry, cx), cx) {
            View::Cover if self.pressed == Some(self.chosen.read(cx).asked) => View::Video,
            view => view,
        };
        Key {
            body: choose(entry, view),
            view,
            unlocks: self.unlocks.read(cx).count(),
        }
    }
}

/// What shows the thing that a search found in `entry`, if there is one to be shown in `place`.
fn body_for_found(entry: &FileEntry, place: Place, cx: &App) -> Option<Body> {
    let found = Spot::waiting(&into_text(entry.path.clone()), place, cx)?;
    Some(match found {
        FoundAt::Line { .. } => Body::Text,
        FoundAt::Page(_) => Body::Pdf,
        FoundAt::Row(_) => Body::Sheet,
        FoundAt::Quote(_) => Body::Document,
    })
}

/// What a previewer was built for: another is built when any of it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    body: Body,
    view: View,
    /// How many passwords have been given: one more may open what was locked.
    unlocks: usize,
}

/// The previewer on screen.
struct Built {
    key: Key,
    previewer: AnyPreviewer,
    /// It tells the frame when its reading is in, for [`EntryView::ready`].
    _watch: Subscription,
}

impl Built {
    /// The previewer `key` calls for.
    fn new(key: Key, entry: &FileEntry, place: Place, window: &mut Window, cx: &mut Context<EntryView>) -> Self {
        let previewer = AnyPreviewer::new(key.body, entry, place, window, cx);
        let watch = previewer.on_change(EntryView::previewer_changed, cx);
        Built {
            key,
            previewer,
            _watch: watch,
        }
    }
}

/// A plugin preview layered over a video, recording or picture.
struct Overlay {
    of: OfPlugin,
    label: SharedString,
    view: Entity<PluginPreview>,
    /// Where the overlay card was drawn last in the window, so clicks on it don't drag Quick Look.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Available height inside the card for the plugin page before scrolling.
    budget: Rc<Cell<Pixels>>,
    _watch: Subscription,
}

/// Whether `entry`'s native preview is a visual or media preview that a plugin can float over.
fn takes_overlay(entry: &FileEntry) -> bool {
    matches!(choose(entry, View::File), Body::Player(_) | Body::Picture)
}

/// An item's preview: header, previewer, details.
pub struct EntryView {
    entry: FileEntry,
    place: Place,
    deciding: Deciding,
    built: Built,
    overlay: Option<Overlay>,
    media: Option<Media>,
    /// What the details read is in (or nothing was asked for): the rows are all there.
    media_done: bool,
    maximized: bool,
    /// Where the item is in Quick Look's list, if it goes through one.
    position: Option<Position>,
    /// It takes the place of another item's preview in Quick Look. The keyboard stays on the box then, so a screen
    /// reader is told the new name.
    announced: bool,
    /// The two files Compare would open, when there are two.
    pair: Option<Pair>,
    /// Where all of it was drawn last in the window, and the previewer in it.
    whole: Rc<Cell<Bounds<Pixels>>>,
    body: Rc<Cell<Bounds<Pixels>>>,
    /// How wide Quick Look's box is now.
    across: Option<Pixels>,
    /// The Marks block above the details, for an item whose marks can be read where it is.
    marks: Option<Entity<MarksBlock>>,
    /// The item's menu while it is open.
    menu: Option<OpenMenu>,
    /// The bar words are looked for with, while it is open.
    find: Option<FindBar>,
    /// The way that led to a file in an archive.
    walked: Option<Walked>,
    _media: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EntryView {
    /// The preview of `entry`.
    pub fn new(entry: FileEntry, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let deciding = Deciding {
            chosen: chosen(cx),
            unlocks: unlocks(cx),
            known: plugins::known(cx),
            for_found: body_for_found(&entry, place, cx),
            is_behind: false,
            covers_first: covers_first(place, cx),
            pressed: None,
        };
        let sources = sources(cx);
        let explorer = explorer::explorer(cx);
        // Marks are kept by the path as text.
        let marks = takes_marks(&entry)
            .then(|| cx.new(|cx| MarksBlock::new(vec![into_text(entry.path.clone())], place.prefix(), window, cx)));
        let mut subscriptions = vec![
            cx.observe_in(&deciding.chosen, window, |this, _, window, cx| {
                if this.deciding.is_behind {
                    return;
                }
                this.deciding.for_found = None;
                // Another view was asked for, which the other place shows too.
                if cx.has_global::<Spot>() {
                    cx.remove_global::<Spot>();
                }
                this.rebuild(window, cx);
            }),
            cx.observe_global_in::<Spot>(window, |this, window, cx| {
                if let Some(body) = body_for_found(&this.entry, this.place, cx) {
                    this.deciding.for_found = Some(body);
                    this.rebuild(window, cx);
                }
            }),
            cx.observe_in(&deciding.unlocks, window, |this, _, window, cx| {
                this.keep_keyboard(window, cx);
                this.rebuild(window, cx);
            }),
            cx.observe_in(&deciding.known, window, |this, _, window, cx| {
                this.rebuild(window, cx);
                // The item can have other views, whichever of them is shown.
                cx.notify();
            }),
            cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
                let first = covers_first(this.place, cx);
                if std::mem::replace(&mut this.deciding.covers_first, first) != first {
                    this.rebuild(window, cx);
                    // The switch begins with another view, whichever is shown.
                    cx.notify();
                }
            }),
            cx.subscribe_in(&explorer, window, |this, _, event, window, cx| match event {
                // The pair Compare opens follows the selection (and the other pane's).
                ExplorerEvent::SelectionChanged(_)
                | ExplorerEvent::TabChanged(_)
                | ExplorerEvent::TabsChanged
                | ExplorerEvent::PaneFocused => this.read_pair(cx),
                ExplorerEvent::Locked(archives) => this.lock(archives, window, cx),
                _ => {}
            }),
        ];
        // Once the marks are known, the whole may be there.
        subscriptions.extend(marks.as_ref().map(|marks| cx.observe(marks, |_, _, cx| cx.notify())));
        let pair = Self::pair_of(cx);
        // A photo's, video's or song's details are read in the background.
        let media = has_details(&entry).then(|| {
            let running = (sources.media)(&entry.path);
            cx.spawn(async move |this, cx| {
                let media = running.await;
                this.update(cx, |this, cx| {
                    this.media = media;
                    this.media_done = true;
                    cx.notify();
                })
                .ok();
            })
        });
        let key = deciding.key(&entry, cx);
        let mut view = EntryView {
            built: Built::new(key, &entry, place, window, cx),
            overlay: None,
            entry,
            place,
            deciding,
            media: None,
            media_done: media.is_none(),
            maximized: false,
            position: None,
            announced: false,
            pair,
            whole: Rc::default(),
            body: Rc::default(),
            across: None,
            marks,
            menu: None,
            find: None,
            walked: None,
            _media: media,
            _subscriptions: subscriptions,
        };
        view.sync_overlay(window, cx);
        view
    }

    /// The two files Compare would open now.
    fn pair_of(cx: &App) -> Option<Pair> {
        let explorer = explorer::try_explorer(cx)?;
        Facts::read(explorer.read(cx), None, state::settings(cx)).pair
    }

    fn read_pair(&mut self, cx: &mut Context<Self>) {
        let pair = Self::pair_of(cx);
        if pair != self.pair {
            self.pair = pair;
            cx.notify();
        }
    }

    /// The labels of the rows of the item's menu while it is open, for tests.
    #[cfg(test)]
    pub fn menu_labels(&self, cx: &App) -> Vec<String> {
        self.menu.as_ref().map_or_else(Vec::new, |open| {
            open.view()
                .read(cx)
                .nodes()
                .iter()
                .filter_map(|node| match node {
                    Node::Item(entry) => Some(entry.label.to_string()),
                    _ => None,
                })
                .collect()
        })
    }

    /// The two files the Compare button opens, if it shows.
    #[cfg(test)]
    #[must_use]
    pub fn compare_pair(&self) -> Option<&Pair> {
        self.pair.as_ref()
    }

    /// Whether the preview is all there: what the previewer reads is in (a picture decoded, a text read), and so
    /// are the marks and the details. The pane keeps the old preview up until the next one is.
    #[must_use]
    pub fn ready(&self, cx: &App) -> bool {
        let marks_ready = self.marks.as_ref().is_none_or(|marks| marks.read(cx).is_ready());
        self.media_done && marks_ready && self.built.previewer.is_ready(cx)
    }

    /// Whether it can take the place of the preview before it: it is all there, or Windows draws it in a window of
    /// its own, which can't wait behind another preview.
    #[must_use]
    pub fn can_show(&self, cx: &App) -> bool {
        self.ready(cx) || self.built.previewer.is_native(cx)
    }

    /// The Marks block above the details, when the item has one.
    #[must_use]
    pub fn marks(&self) -> Option<&Entity<MarksBlock>> {
        self.marks.as_ref()
    }

    /// The item shown.
    #[must_use]
    pub fn entry(&self) -> &FileEntry {
        &self.entry
    }

    /// Shows `entry`, which is its file written since, when its previewer can in place. Returns whether it does.
    pub(super) fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = self.deciding.key(entry, cx);
        if key != self.built.key || !self.built.previewer.renew(entry, window, cx) {
            return false;
        }
        self.entry = entry.clone();
        if let Some(marks) = &self.marks {
            marks.update(cx, |marks, cx| marks.renew(window, cx));
        }
        if self.overlay.is_some() {
            self.overlay = None;
            self.sync_overlay(window, cx);
        }
        cx.notify();
        true
    }

    /// Ctrl+G: has the line, the page or the offset to go to typed in the previewer. Returns false for one without any.
    pub fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.built.previewer.go_to_line(window, cx)
    }

    /// The previewer it has now.
    #[must_use]
    pub fn body(&self) -> Body {
        self.built.key.body
    }

    /// Whether a plugin preview is currently layered over this preview.
    #[must_use]
    pub fn has_overlay(&self) -> bool {
        self.overlay.is_some()
    }

    /// Toggles the plugin preview overlay over the native preview when this item offers one. Returns whether it acted.
    pub fn toggle_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((target, _)) = self.overlay_target(cx) else {
            return false;
        };
        let active = self.overlay.is_some();
        self.deciding.chosen.update(cx, |chosen, cx| {
            if active {
                chosen.overlay = None;
            } else {
                chosen.lay_over(target);
            }
            cx.notify();
        });
        true
    }

    /// That previewer's view.
    #[cfg(test)]
    #[must_use]
    pub fn body_view(&self) -> AnyView {
        self.built.previewer.view()
    }

    /// What Quick Look's box takes the shape of: the picture or the video shown, once it is known how large that is.
    pub(super) fn shape(&self, window: &Window, cx: &App) -> Option<Shape> {
        let framed = self.built.previewer.framed(window, cx)?;
        // The details have it before the file is decoded.
        let told = || {
            let (width, height) = self
                .media
                .as_ref()?
                .pixels
                .filter(|pixels| pixels.0.min(pixels.1) > 0)?;
            let density = window.scale_factor();
            Some(size(width, height).map(|side| px(nearest_f32(side) / density)))
        };
        let whole = self.whole.get().size;
        Some(Shape {
            own: framed.own.or_else(told).or(framed.stand_in)?,
            around: (!whole.is_zero() && !framed.space.is_zero()).then(|| whole - framed.space),
        })
    }

    /// Quick Look's box is so wide now. It is told before each frame, so that the header is right in the very frame that
    /// the box has another shape in.
    pub(super) fn set_across(&mut self, across: Pixels) {
        self.across = Some(across);
    }

    /// Quick Look's maximize state, for the button.
    pub fn set_maximized(&mut self, maximized: bool, cx: &mut Context<Self>) {
        self.maximized = maximized;
        cx.notify();
    }

    /// Where the item is in Quick Look's list, which the header says.
    pub fn set_position(&mut self, position: Option<Position>, cx: &mut Context<Self>) {
        if self.position != position {
            self.position = position;
            cx.notify();
        }
    }

    /// Has a screen reader say the item's name when it shows.
    pub fn announce(&mut self) {
        self.announced = true;
    }

    /// What plays in it pauses: Quick Look opened over it, or the window goes to the tray.
    pub fn suspend(&self, cx: &mut App) {
        self.built.previewer.suspend(cx);
    }

    /// Page Down and Page Up. Returns whether the previewer had further to scroll.
    pub fn page(&self, page: Page, cx: &mut App) -> bool {
        if let Some(overlay) = &self.overlay
            && overlay.view.update(cx, |view, cx| view.page(page, cx))
        {
            return true;
        }
        self.built.previewer.page(page, cx)
    }

    /// Goes on by so many seconds in what plays, or back below zero. Returns whether something does.
    pub fn seek_by(&self, seconds: f64, cx: &mut App) -> bool {
        self.built.previewer.seek_by(seconds, cx)
    }

    /// Keys that nothing inside took: Escape takes the find bar away, Page Down and Page Up scroll the preview, and
    /// those of a file in an archive lead on from it, Backspace back to the list.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let taken = match keystroke.key.as_str() {
            "escape" if !keystroke.modifiers.modified() => self.close_find(window, cx),
            "backspace" if !keystroke.modifiers.modified() => self.go_back(window, cx),
            _ if self.walks_by(event, window, cx) => true,
            _ => Page::of(keystroke).is_some_and(|page| self.page(page, cx)),
        };
        if taken {
            cx.stop_propagation();
        }
    }

    /// The zoom keys in Quick Look. Returns whether the previewer is one that zooms.
    pub fn zoom_with(&self, command: ZoomCommand, cx: &mut App) -> bool {
        self.built.previewer.zoom_with(command, cx)
    }

    /// Whether the previewer has the keyboard and leaves Quick Look its keys, or a file in an archive has it as a
    /// whole.
    #[must_use]
    pub fn leaves_keys(&self, window: &Window, cx: &App) -> bool {
        self.is_on_file(window, cx) || self.built.previewer.leaves_keys(window, cx)
    }

    /// Whether the previewer, or the plugin's page over it, has the keyboard and passes `key` on to Quick Look.
    #[must_use]
    pub fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        let over = self.overlay.as_ref();
        over.is_some_and(|overlay| overlay.view.read(cx).passes_on(key, window, cx))
            || self.built.previewer.passes_on(key, window, cx)
    }

    /// Builds the previewer again when something else is called for than what is on screen.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.deciding.key(&self.entry, cx);
        if self.built.key != key {
            self.build(key, window, cx);
        }
        self.sync_overlay(window, cx);
    }

    /// Something changed in the previewer: its reading is in, say. A video whose cover was pressed plays in the previewer
    /// that showed the cover, and the switch says so.
    fn previewer_changed(&mut self, cx: &mut Context<Self>) {
        if self.built.key.body == Body::Cover && self.built.previewer.is_past_cover(cx) {
            self.deciding.pressed = Some(self.deciding.chosen.read(cx).asked);
            self.built.key = Key {
                body: Body::Player(PlayerKind::Video),
                view: View::Video,
                ..self.built.key
            };
        }
        cx.notify();
    }

    /// The plugin previews that can float over this item's native preview.
    fn overlay_options(&self, cx: &App) -> Vec<(OfPlugin, SharedString)> {
        if !takes_overlay(&self.entry) {
            return Vec::new();
        }
        self.deciding
            .views(&self.entry, cx)
            .into_iter()
            .filter_map(|choice| match choice.view {
                View::Plugin(of) => Some((of, choice.label)),
                _ => None,
            })
            .collect()
    }

    /// The plugin preview that the overlay toggle button opens or closes for this item.
    fn overlay_target(&self, cx: &App) -> Option<(OfPlugin, SharedString)> {
        let options = self.overlay_options(cx);
        if options.is_empty() {
            return None;
        }
        let wanted = self.deciding.chosen.read(cx).overlay;
        if let Some(hit) = wanted.and_then(|of| options.iter().find(|(opt, _)| *opt == of).cloned()) {
            return Some(hit);
        }
        if let View::Plugin(of) = self.built.key.view
            && let Some(hit) = options.iter().find(|(opt, _)| *opt == of).cloned()
        {
            return Some(hit);
        }
        options.into_iter().next()
    }

    /// The plugin preview currently layered over the active native preview, if any.
    fn active_overlay(&self, cx: &App) -> Option<(OfPlugin, SharedString)> {
        if !matches!(self.built.key.body, Body::Player(_) | Body::Cover | Body::Picture) {
            return None;
        }
        let wanted = self.deciding.chosen.read(cx).overlay?;
        self.overlay_options(cx).into_iter().find(|(of, _)| *of == wanted)
    }

    /// Keeps [`Self::overlay`] in step with the chosen overlay and the active previewer.
    fn sync_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.active_overlay(cx);
        if self.overlay.as_ref().map(|overlay| overlay.of) == wanted.as_ref().map(|(of, _)| *of) {
            if let (Some(overlay), Some((_, label))) = (&mut self.overlay, wanted) {
                overlay.label = label;
            }
            return;
        }
        self.overlay = wanted.map(|(of, label)| {
            let budget = Rc::new(Cell::new(Pixels::ZERO));
            let view = cx.new(|cx| PluginPreview::overlay(self.entry.clone(), of, budget.clone(), window, cx));
            let watch = cx.observe(&view, |_, _, cx| cx.notify());
            Overlay {
                of,
                label,
                view,
                bounds: Rc::default(),
                budget,
                _watch: watch,
            }
        });
        cx.notify();
    }

    /// Shows the item with the previewer that `key` calls for, which reads it anew.
    fn build(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.built = Built::new(key, &self.entry, self.place, window, cx);
        self.begin_find(window, cx);
        cx.notify();
    }

    /// The passwords of `archives` are forgotten: what is shown of one of them was read with it, and asks for it now.
    fn lock(&mut self, archives: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let item = Location::from_path(&self.entry.path);
        if archives.iter().any(|archive| item.is_in(archive)) {
            self.build(self.built.key, window, cx);
        }
    }
}

impl EntryView {
    /// The switch between the views of the entry (text, hex, …), when there is more than one, plus the overlay toggle
    /// when a plugin preview can float over a video, recording or picture.
    fn views_switch(&self, prefix: &'static str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let choices = self.deciding.views(&self.entry, cx);
        let first = choices.first()?.view;
        let active_overlay = self.overlay.is_some();
        // With little room the switch isn't there, unless another view or an overlay is active: the way back.
        let is_first = self.deciding.view(&self.entry, &choices, cx) == first;
        if choices.len() < 2 || self.place.has_little_room(cx) && is_first && !active_overlay {
            return None;
        }
        let options = choices
            .into_iter()
            .map(|choice| Segment::new(choice.view, choice.label).hinted(choice.title));
        let chosen = self.deciding.chosen.clone();
        let switch = segmented_small(
            &format!("{prefix}-views"),
            t!("Show"),
            &self.built.key.view,
            options.collect(),
            move |view, _, cx| {
                chosen.update(cx, |chosen, cx| {
                    chosen.show(Some(view).filter(|view| *view != first));
                    if matches!(view, View::Plugin(_)) {
                        chosen.overlay = None;
                    }
                    cx.notify();
                });
            },
            cx,
        );
        let overlay_toggle = self.overlay_target(cx).map(|(target, target_label)| {
            let label = if active_overlay {
                t!("Hide “{name}” overlay", name = target_label)
            } else {
                t!("Show “{name}” over preview", name = target_label)
            };
            let chosen = self.deciding.chosen.clone();
            Button::new(format!("{prefix}-overlay"))
                .ghost()
                .small()
                .icon(IconName::Layers)
                .selected(active_overlay)
                .aria_expanded(active_overlay)
                .accessibility_label(label.clone())
                .tooltip(label)
                .on_click(move |_, _, cx| {
                    chosen.update(cx, |chosen, cx| {
                        if active_overlay {
                            chosen.overlay = None;
                        } else {
                            chosen.lay_over(target);
                        }
                        cx.notify();
                    });
                })
        });
        Some(
            row_start()
                .flex_none()
                .items_center()
                .gap(space(1.))
                .ms(2.)
                .child(switch)
                .children(overlay_toggle),
        )
    }

    /// Compact header bar at the top of a floating plugin overlay card.
    fn overlay_header(
        &self,
        prefix: &'static str,
        overlay: &Overlay,
        header_h: Pixels,
        t: &theme::Tokens,
    ) -> impl IntoElement + use<> {
        let of = overlay.of;
        let chosen_expand = self.deciding.chosen.clone();
        let expand_label = t!("Open full view");
        let expand = Button::new(format!("{prefix}-overlay-expand"))
            .ghost()
            .xsmall()
            .icon(IconName::Maximize2)
            .accessibility_label(expand_label.clone())
            .tooltip(expand_label)
            .on_click(move |_, _, cx| {
                chosen_expand.update(cx, |chosen, cx| {
                    chosen.show(Some(View::Plugin(of)));
                    chosen.overlay = None;
                    cx.notify();
                });
            });

        let chosen_close = self.deciding.chosen.clone();
        let close_label = t!("Hide overlay");
        let close = Button::new(format!("{prefix}-overlay-close"))
            .ghost()
            .xsmall()
            .icon(IconName::X)
            .accessibility_label(close_label.clone())
            .tooltip(close_label)
            .on_click(move |_, _, cx| {
                chosen_close.update(cx, |chosen, cx| {
                    chosen.overlay = None;
                    cx.notify();
                });
            });

        row_start()
            .flex_none()
            .h(header_h)
            .w_full()
            .items_center()
            .gap(space(1.5))
            .ps(2.5)
            .pe(1.)
            .border_b_1()
            .border_color(theme::ruling(t))
            .child(
                icon(IconName::Layers)
                    .size_3p5()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(isolate(overlay.label.clone())),
            )
            .child(row_start().flex_none().gap(space(0.5)).child(expand).child(close))
    }

    /// Floating plugin preview layered over a video, recording or picture, adapting cleanly to every theme and size.
    fn overlay_layer(
        &self,
        prefix: &'static str,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let overlay = self.overlay.as_ref()?;
        let rem = theme::rem_size(cx);
        let measured_body = self.body.get().size;
        let body_w = if measured_body.width > px(0.) {
            measured_body.width
        } else {
            self.across.unwrap_or(rem * 40.)
        };
        let body_h = if measured_body.height > px(0.) {
            measured_body.height
        } else {
            (window.viewport_size().height * 0.65).max(rem * 14.)
        };
        let narrow = body_w < rem * 30.;
        let inset = space(if narrow { 2. } else { 3. }).to_pixels(rem);
        let little = self.place.has_little_room(cx);
        let bottom_gap = match self.built.key.body {
            Body::Player(PlayerKind::Video) | Body::Cover if !little => space(19.).to_pixels(rem),
            Body::Picture if !little && body_h >= rem * 18. => space(14.).to_pixels(rem),
            _ => inset,
        };
        let bottom_gap = bottom_gap.min((body_h - rem * 10.).max(inset));
        let width = (body_w * 0.42)
            .clamp(rem * 21., rem * 26.)
            .min((body_w - inset * 2.).max(rem * 12.));
        let header_h = space(8.).to_pixels(rem);
        let card_max = (body_h - inset - bottom_gap).max(rem * 8.);
        // Subtract the overlay header, card border, and PluginPreview's top/bottom padding (`space(2.5)` each).
        let padding = space(5.).to_pixels(rem);
        overlay
            .budget
            .set((card_max - header_h - padding - px(2.)).max(rem * 5.));
        let header = self.overlay_header(prefix, overlay, header_h, t);

        // Subtle translucency on soft/deep themes lets the video breathe behind the card; Glass themes apply real GPU
        // blur via Pane::Floating, and Hard/None themes stay solid so ink shadows and contrast stay crisp.
        let shadows = theme::elevation::floating(cx);
        let soft = shadows.iter().any(|shadow| shadow.blur_radius > px(0.));
        let fill = if soft {
            t.popover.opacity(if t.dark { 0.88 } else { 0.92 })
        } else {
            t.popover
        };
        let radius = theme::size::RADIUS_LG;

        Some(
            div()
                .id(format!("{prefix}-overlay-card"))
                .role(Role::Region)
                .aria_label(overlay.label.clone())
                .test_support()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .absolute()
                .top(inset)
                .map(|card| {
                    if narrow {
                        card.left(inset).right(inset)
                    } else if i18n::is_rtl() {
                        card.right(inset).w(width)
                    } else {
                        card.left(inset).w(width)
                    }
                })
                .max_h(card_max)
                .rounded(radius)
                .border_1()
                .border_color(t.stroke)
                .text_color(t.popover_foreground)
                .shadow(shadows)
                .pane(Pane::Floating, Ground::plain(fill), cx)
                .child(measured(overlay.bounds.clone()))
                .child(
                    col()
                        .w_full()
                        .max_h(card_max)
                        .overflow_hidden()
                        .rounded(radius)
                        .child(header)
                        .child(div().w_full().min_h_0().child(overlay.view.clone())),
                ),
        )
    }

    /// The header's buttons: compare, restore, open, the item's menu, maximize and close, as far as each applies. One in
    /// a narrow window leaves maximize to the menu.
    fn header_buttons(&self, prefix: &'static str, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let entry = &self.entry;
        let recycled = is_recycled(entry);
        // Compare reads the file itself: not a folder, nothing in an archive or a closed folder or the bin.
        let compare = self.pair.clone().filter(|_| !entry.dir && on_disk(entry)).map(|pair| {
            header_action(
                prefix,
                "compare",
                IconName::GitCompareArrows,
                // The command bar's own button is named with the shortcut; this one must not be the same name.
                t!(
                    "Compare “{a}” and “{b}”",
                    a = pair.left_name.clone(),
                    b = pair.right_name.clone()
                ),
                keyed_with(
                    "Compare “{a}” and “{b}” ({0})",
                    &[&actions::CompareFiles],
                    &[("a", &pair.left_name), ("b", &pair.right_name)],
                ),
            )
            .text_color(t.primary)
            .on_click(move |_, window, cx| compare_files::open(window, cx, pair.left.clone(), pair.right.clone()))
        });
        let restore = recycled.then(|| {
            let hint = t!(
                "Restore: back into {folder}",
                folder = entry
                    .origin
                    .as_deref()
                    .map_or_else(|| t!("the folder it was deleted from").to_string(), into_text)
            );
            header_action(prefix, "restore", IconName::RotateCcw, t!("Restore"), hint)
                .on_click(cx.listener(|this, _, _, cx| this.restore(cx)))
        });
        let more = t!("More actions");
        let more = header_action(prefix, "more", IconName::Ellipsis, more.clone(), more)
            .selected(self.menu.is_some())
            .aria_expanded(self.menu.is_some())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open_menu(more::below(event), Opens::DownToStart, window, cx);
            }));
        let open = (!recycled).then(|| {
            header_action(prefix, "open", IconName::ExternalLink, t!("Open"), t!("Open (Enter)"))
                .on_click(cx.listener(|this, _, _, cx| this.open(cx)))
        });
        let has_room = self.across.is_some_and(|across| across >= theme::rem_size(cx) * NARROW);
        let maximize = (self.place == Place::QuickLook && has_room).then(|| {
            let label = if self.maximized {
                t!("Restore size")
            } else {
                t!("Maximize preview")
            };
            header_action(
                prefix,
                "maximize",
                if self.maximized {
                    IconName::Minimize2
                } else {
                    IconName::Maximize2
                },
                label.clone(),
                label,
            )
            .on_click(cx.listener(|_, _, _, cx| cx.emit(EntryEvent::ToggleMaximize)))
        });
        let close = (self.place == Place::QuickLook).then(|| {
            header_action(prefix, "close", IconName::X, t!("Close"), t!("Close (Space or Esc)"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(EntryEvent::Close)))
        });
        row_start()
            .flex_none()
            .gap(space(0.5))
            .children(compare)
            .children(restore)
            .children(open)
            .child(more)
            .children(maximize)
            .children(close)
    }

    /// The header: the name, where it is in Quick Look's list, the views and the buttons.
    fn header(&self, prefix: &'static str, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show = self.views_switch(prefix, cx);
        let name = self.entry.name.clone();
        let path = self.entry.original_path().unwrap_or_else(|| self.entry.path.clone());
        let path = SharedString::from(into_text(path));
        // In the pane at the side there is rarely room for the name, the views and the buttons in one line (the
        // name was the one to give way, down to nothing): the views get a line of their own under the name.
        let one_line = theme::rem_size(cx) * ONE_LINE;
        let narrow = self.place == Place::Pane || self.across.is_some_and(|across| across < one_line);
        let (beside, below) = if narrow { (None, show) } else { (show, None) };
        let position = self.position(cx).filter(|_| self.place == Place::QuickLook);
        let position = position.map(|position| {
            div()
                .id(format!("{prefix}-position"))
                .role(Role::Status)
                .aria_label(position.text())
                .test_support()
                .flex_none()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(position.text())
        });
        let id = SharedString::from(format!("{prefix}-header"));
        col()
            .id(id.clone())
            .test_support()
            .flex_none()
            .border_b_1()
            .border_color(t.border)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, event: &MouseDownEvent, window, cx| {
                    // The buttons keep a press to themselves, and one on the switch between the views is the switch's.
                    if !window.default_prevented() {
                        cx.emit(EntryEvent::Hold(event.position));
                    }
                }),
            )
            .on_click(cx.listener(move |_, event: &ClickEvent, window, cx| {
                if window.clicks_on(id.clone(), event.click_count()) == 2 {
                    cx.emit(EntryEvent::ToggleMaximize);
                }
            }))
            .child(
                row_start()
                    .h(space(HEADER))
                    .gap(space(2.))
                    // The box's own buttons to the items beside this one are over the start.
                    .ps(if position.is_some() { look::STEPS + 1. } else { 3. })
                    .pe(1.5)
                    .child(
                        div()
                            .id(format!("{prefix}-name"))
                            .role(Role::Heading)
                            .aria_label(name.clone())
                            .aria_description(path.clone())
                            .when(self.announced, |name| name.aria_live(Live::Polite))
                            .test_support()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::size::SM)
                            .font_weight(FontWeight::MEDIUM)
                            .tooltip(move |window, cx| tooltip(path.clone(), window, cx))
                            .child(isolate(name)),
                    )
                    .children(position)
                    .child(div().flex_1())
                    .children(beside)
                    .child(self.header_buttons(prefix, t, cx)),
            )
            .children(below.map(|views| row_start().pe(3.).ps(1.).pb(space(2.)).child(views)))
    }
}

/// One of the header's icon buttons.
pub(super) fn header_action(
    prefix: &str,
    id: &str,
    glyph: IconName,
    label: SharedString,
    hint: SharedString,
) -> Button {
    Button::new(format!("{prefix}-{id}"))
        .ghost()
        .icon(glyph)
        .accessibility_label(label)
        .tooltip(hint)
}

impl Render for EntryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Pictures, frames and drawings of views that are gone leave the GPU atlas.
        release_retired(window);
        let t = theme::tokens(cx).clone();
        let prefix = self.place.prefix();
        let header = self.header(prefix, &t, cx);
        let (bar, find) = (self.walk_bar(window, cx), self.find_bar(&t, cx));
        let overlay = self.overlay_layer(prefix, &t, window, cx);
        let (whole, body) = (self.whole.clone(), self.body.clone());
        let entity = cx.entity_id();
        let keys = self.walks_keys(cx).cloned();
        let position = self.position(cx).filter(|_| keys.is_some());

        col()
            .id(format!("{prefix}-entry"))
            .role(Role::Group)
            .aria_label(t!("Preview of {name}", name = self.entry.name.clone()))
            .when_some(position, |entry, position| entry.aria_description(position.text()))
            .when_some(keys, |entry, keys| entry.track_focus(&keys))
            .test_support()
            .key_context("Preview")
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| this.open_menu_by_key(window, cx)))
            .on_action(cx.listener(|this, _: &actions::FindInPreview, window, cx| {
                if !this.find(window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &actions::GoToLine, window, cx| {
                if !this.go_to_line(window, cx) {
                    cx.propagate();
                }
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_aux_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.is_secondary() {
                    this.open_menu(event.position(), Opens::Down, window, cx);
                }
            }))
            .relative()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(measured(whole))
            .child(header)
            .children(bar)
            .children(find)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(body_fill(cx))
                    .overflow_hidden()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            let on_overlay = this
                                .overlay
                                .as_ref()
                                .is_some_and(|overlay| overlay.bounds.get().contains(&event.position));
                            if !on_overlay && this.built.previewer.holds_box(event.position, cx) {
                                cx.emit(EntryEvent::Hold(event.position));
                            }
                        }),
                    )
                    .child(measured_sized(body, entity))
                    .child(self.built.previewer.view())
                    .children(overlay),
            )
            .child(self.strip(prefix, &t, cx))
            .children(self.menu_layer())
    }
}

/// Keeps in `bounds` where what it is in is drawn in the window.
fn measured(bounds: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |drawn, _, _| bounds.set(drawn), |_, (), _, _| {})
        .absolute()
        .size_full()
}

/// Like [`measured`], notifying `entity` on the next frame whenever the measured size changes.
fn measured_sized(bounds: Rc<Cell<Bounds<Pixels>>>, entity: EntityId) -> impl IntoElement {
    canvas(
        move |drawn, window, _| {
            let prev = bounds.replace(drawn);
            if prev.size != drawn.size {
                window.on_next_frame(move |_, cx| cx.notify(entity));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

impl EntryView {
    /// The strip under the preview: the marks at its start and the line of its details at its end, on one line where
    /// both fit and else one under the other. The rows of the details open over them, so what was pressed to open
    /// them stays where it is. The strip takes at most half the frame: the rows scroll in what the marks leave of
    /// that, and the preview keeps the rest.
    fn strip(&self, prefix: &'static str, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = state::settings(cx).strip.details_open;
        let line = DetailsLine::new(
            prefix,
            brief(&self.entry),
            open,
            cx.listener(|this, _, _, cx| this.open_location(cx)),
            // Open or folded, they stay so for every item, in the pane and in Quick Look.
            cx.listener(move |_, _, _, cx| {
                state::update(cx, |settings| settings.strip.details_open = !open);
                cx.notify();
            }),
        );
        let little = self.place.has_little_room(cx);
        let shape = theme::sheet(cx);
        let grounded = matches!(shape, SheetShape::Joined | SheetShape::Islands) && !theme::has_something_under(cx);
        let across = self.across.unwrap_or_else(|| self.body.get().size.width);
        let line = line
            .alone(little)
            .narrow(across > px(0.) && across < theme::rem_size(cx) * NARROW);
        // The marks take what the line leaves of the width, and a row of their own where that is less than their buttons
        // need; in a pane that is narrower than those too, they wrap. With little room they are left to the list, which
        // has them too.
        let marks = self.marks.clone().filter(|_| !little);
        let marks = marks.map(|marks| {
            div()
                .flex_grow(1.)
                .flex_shrink(1.)
                .flex_basis(space(MARKS_LEAST))
                .min_w_0()
                .child(marks)
        });
        let rows = open.then(|| {
            div()
                .id(format!("{prefix}-details-rows"))
                .test_support()
                .min_h_0()
                .overflow_y_scroll()
                .border_b_1()
                .border_color(t.stroke)
                .px(space(2.5))
                .py(space(1.5))
                .child(self.details(prefix, cx))
        });
        col()
            .id(format!("{prefix}-below"))
            .test_support()
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| cx.emit(EntryEvent::InStrip)))
            .capture_key_down(cx.listener(|_, _, _, cx| cx.emit(EntryEvent::InStrip)))
            .flex_none()
            .max_h(relative(0.5))
            // Marks taller than half the frame, as a comment being written in a low pane is, are scrolled to.
            .overflow_y_scroll()
            .border_t_1()
            .border_color(t.stroke)
            // On the window itself, on a card and over what a theme draws there it has no ground of its own, and on an
            // island the island's corners.
            .when(grounded, |strip| strip.bg(t.glass))
            .when(shape == SheetShape::Islands && self.place == Place::Pane, |strip| {
                strip.rounded_b(theme::size::RADIUS_SHEET - px(1.))
            })
            .children(rows)
            .child(
                row_start()
                    .flex_none()
                    .flex_wrap()
                    // The line is in the strip's last row whatever is over it, and ends where that does.
                    .items_end()
                    .gap_x(space(3.))
                    .gap_y(space(0.5))
                    .px(space(2.5))
                    .py(space(1.5))
                    .children(marks)
                    .child(line),
            )
    }

    /// The rows of the details: what a photo says of itself, then type, size, date and place.
    fn details(&self, prefix: &'static str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let reading = if !has_details(&self.entry) {
            Reading::Nothing
        } else if self.media_done {
            Reading::Done
        } else {
            Reading::Pending
        };
        let in_gallery = explorer::try_explorer(cx)
            .and_then(|explorer| explorer.read(cx).active_tab())
            .is_some_and(explorer::Tab::is_gallery);
        DetailsCard::new(
            prefix,
            rows(&self.entry, self.media.as_ref(), in_gallery),
            reading,
            cx.listener(|this, _, _, cx| this.open_location(cx)),
        )
    }

    /// Goes to the folder the item is in, with the item selected. Quick Look closes, as it would be over it.
    fn open_location(&self, cx: &mut Context<Self>) {
        if let Some(explorer) = explorer::try_explorer(cx) {
            explorer.update(cx, |explorer, cx| explorer.reveal_in_app(&self.entry.path, cx).detach());
            cx.emit(EntryEvent::Close);
        }
    }
}
