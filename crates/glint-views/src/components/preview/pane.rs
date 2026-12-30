//! The preview pane, beside the files or at the foot of the sidebar.
//!
//! It shows what the active tab has selected: one item as its [`EntryView`](super::EntryView), several as a deck and
//! their totals (`several.rs`), nothing as a card about the folder (or the Recycle Bin, the Gallery, Recent, a folder
//! Windows keeps closed). A single item is shown once the selection has rested for 70 ms, so arrowing quickly through a list doesn't load every
//! file on the way; the other states show at once. What a selection is made of is worked out on a background thread, so
//! a folder of a million files with everything selected doesn't stop the UI.
//!
//! Quick Look reads the items it goes through, so the pane rests under it: it keeps what it shows, and looks at the
//! selection again once Quick Look closes.

mod model;
mod several;

pub use model::{Many, Shown, Summary, resolve};
#[cfg(test)]
pub(super) use several::many_totals;

use super::cards::items;
#[cfg(any(test, feature = "test-support"))]
use super::frame::EntryView;
use super::frame::{EntryEvent, Place};
use super::handover::Handover;
use super::marks::{MARKS_FOR, MarksBlock};
use super::picture::release_retired;
use super::quick_look;
use super::states::{Middle, middle};
use crate::components::file_grid::open_folder;
use crate::components::file_grid::thumbnail::{self, Thumbnails, Want};
use crate::components::menus::OpenMenu;
use crate::components::plugin_pages;
use crate::components::row_facts;
use crate::components::seen_listing::SeenListing;
use crate::components::slim;
use crate::components::tab_strip::Glyph;
use crate::explorer::{self, Explorer, ExplorerEvent, Rows, Selection};
use crate::i18n::{self, Separator};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::paths::{THIS_PC, base_name, is_gallery, is_recent, is_recycle_bin};
use glint_model::store::PreviewPlace;
use gpui_kit::{ScrollHandle, Subscription, Task};
use model::{Fingerprint, Scan};
use std::time::{Duration, Instant};

/// How long a selection rests before one item is previewed, when it follows another one closely: the keys held down, a
/// drag over the list. One that comes after a rest, as every click does, is previewed at once.
const SETTLE: Duration = Duration::from_millis(70);

/// The preview pane: an entity the workspace places at the end edge of the files, or under the sidebar's places.
///
/// The workspace drops it while [`should_show`] is false, because Windows' previewers are windows of their own and
/// are let go only when the pane's view is dropped.
pub struct PreviewPane {
    explorer: Entity<Explorer>,
    thumbs: Entity<Thumbnails>,
    summary: Summary,
    shown: Shown,
    /// The item's preview, when one item is shown.
    preview: Option<Entity<Handover>>,
    seen: Option<Fingerprint>,
    /// The scan of the listing shown, with the listing and the path it is for.
    scanned: Option<(Option<SeenListing>, String, Scan)>,
    /// The selection to work out, until it is taken up.
    wanted: Option<(Rows, Selection)>,
    /// A selection is being worked out: [`PreviewPane::wanted`] is taken up after it.
    resolving: bool,
    /// When the items selected last changed to others, by the app's clock.
    selected_at: Option<Instant>,
    settling: Keep<Task<()>>,
    deck_watch: Option<Subscription>,
    /// The Marks block of the several items shown.
    marks: Option<Entity<MarksBlock>>,
    /// Their menu while it is open.
    menu: Option<OpenMenu>,
    /// How far their card is scrolled, and where it is.
    card: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl PreviewPane {
    /// The pane, showing what the explorer's active tab has selected.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let mut subscriptions = vec![cx.subscribe_in(
            &explorer,
            window,
            |this, explorer, event: &ExplorerEvent, window, cx| match event {
                ExplorerEvent::QuickLookChanged if explorer.read(cx).quick_look() => this.suspend(cx),
                _ if explorer.read(cx).quick_look() => {}
                ExplorerEvent::QuickLookChanged => {
                    if let Some(preview) = &this.preview {
                        preview.update(cx, |preview, cx| preview.end_peek(cx));
                    }
                    this.refresh(window, cx);
                }
                ExplorerEvent::SelectionChanged(_)
                | ExplorerEvent::RowsChanged(_)
                | ExplorerEvent::ListingChanged { .. }
                | ExplorerEvent::TabsChanged
                | ExplorerEvent::PaneFocused
                | ExplorerEvent::SizesChanged { .. }
                | ExplorerEvent::TabChanged(_) => this.refresh(window, cx),
                _ => {}
            },
        )];
        // The folder on the card is in the color of its label.
        let facts = row_facts::shared(cx);
        subscriptions.push(cx.observe(&facts, |_, _, cx| cx.notify()));
        // Dropping the pane lets go of the deck's thumbnails, as the grid and the list do.
        let (viewer, service) = (cx.entity_id(), thumbs.clone());
        subscriptions.push(cx.on_release(move |_, cx| {
            service.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
        }));
        let mut pane = PreviewPane {
            explorer,
            thumbs,
            summary: Summary::default(),
            shown: Shown::Nothing,
            preview: None,
            seen: None,
            scanned: None,
            wanted: None,
            resolving: false,
            selected_at: None,
            settling: Keep::default(),
            deck_watch: None,
            marks: None,
            menu: None,
            card: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        pane.refresh(window, cx);
        pane.show_rested(window, cx);
        pane
    }

    /// What the selection comes to, once settled.
    #[cfg(test)]
    #[must_use]
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// What the card is about while nothing is selected.
    #[cfg(test)]
    pub(super) fn summary(&self) -> &Summary {
        &self.summary
    }

    /// The item's preview, when one item is shown.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn entry_view<'a>(&self, cx: &'a App) -> Option<&'a Entity<EntryView>> {
        self.preview.as_ref().map(|preview| preview.read(cx).view())
    }

    /// The preview being made ready behind the one on screen.
    #[cfg(test)]
    #[must_use]
    pub fn incoming<'a>(&self, cx: &'a App) -> Option<&'a Entity<EntryView>> {
        self.preview.as_ref().and_then(|preview| preview.read(cx).incoming())
    }

    /// The Marks block of the several items shown.
    #[cfg(test)]
    #[must_use]
    pub fn marks(&self) -> Option<&Entity<MarksBlock>> {
        self.marks.as_ref()
    }

    /// Whether the item's preview, when one item is shown, is all there.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.preview.as_ref().is_none_or(|preview| preview.read(cx).at_rest(cx))
    }

    /// Quick Look opened over the pane: what plays in the pane stops, and nothing is read for it until Quick Look
    /// closes.
    fn suspend(&mut self, cx: &mut Context<Self>) {
        self.stop_resolving();
        // The selection is looked at again then, even when it is the same.
        self.seen = None;
        self.pause(cx);
    }

    /// What plays in the pane pauses.
    pub fn pause(&self, cx: &mut App) {
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.suspend(cx));
        }
    }

    /// Looks at the active tab again.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = crate::perf::span("preview refresh");
        let (fingerprint, scan, summary_of) = {
            let explorer = self.explorer.read(cx);
            let Some(tab) = explorer.active_tab() else {
                return;
            };
            // What the folder came to once its sizes were measured (not for a search, which has no sizes).
            let sized = if tab.find.is_none() {
                explorer
                    .size_run(&tab.location)
                    .and_then(|run| run.sized().map(|line| line.total))
            } else {
                None
            };
            let fingerprint = Fingerprint::of(tab, sized);
            // The scan is kept while the listing and the path are the same.
            let scan = match &self.scanned {
                Some((entries, path, scan)) if *entries == fingerprint.entries && *path == fingerprint.summary_path => {
                    *scan
                }
                _ => Scan::of(tab),
            };
            let summary_of = if self.seen.as_ref() == Some(&fingerprint) {
                None
            } else {
                Some(Summary::of(tab, scan, sized))
            };
            (fingerprint, scan, summary_of)
        };
        let Some(summary) = summary_of else {
            return;
        };
        self.scanned = Some((fingerprint.entries.clone(), fingerprint.summary_path.clone(), scan));
        let (rows, selection) = (fingerprint.rows.clone(), fingerprint.selection.clone());
        self.seen = Some(fingerprint);
        if summary != self.summary {
            self.summary = summary;
            cx.notify();
        }
        if selection.is_empty() {
            self.stop_resolving();
            self.set_shown(Shown::Nothing, window, cx);
        } else {
            self.resolve(rows, selection, window, cx);
        }
    }

    /// Works out what `selection` comes to, off the UI thread, and shows it.
    ///
    /// One item is looked at at once when the selection rested before it came (a preview started 70 ms after every
    /// click), and once the selection has rested on it when it is one of a run ([`SETTLE`]). Several are at once, one
    /// selection at a time: while one is being worked out the next waits, and a newer one takes its place. So a drag
    /// over a long list shows its totals as it goes, and no work is done for a selection that is gone.
    fn resolve(&mut self, rows: Rows, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let one = selection.len() == 1;
        let now = cx.background_executor().now();
        let before = self.selected_at.replace(now);
        let in_a_run = one && before.is_some_and(|before| now.saturating_duration_since(before) < SETTLE);
        self.wanted = Some((rows, selection));
        if self.resolving && !one {
            return;
        }
        self.resolving = false;
        self.settling.hold(cx.spawn_in(window, async move |this, cx| {
            if in_a_run {
                cx.background_executor().timer(SETTLE).await;
            }
            while let Ok(Some((rows, selection))) = this.update(cx, |this, _| this.take_wanted()) {
                let shown = cx
                    .background_executor()
                    .spawn(async move { resolve(&rows, &selection) })
                    .await;
                this.update_in(cx, |this, window, cx| this.set_shown(shown, window, cx))
                    .ok();
            }
        }));
    }

    /// The selection to work out next, if one waits.
    fn take_wanted(&mut self) -> Option<(Rows, Selection)> {
        let wanted = self.wanted.take();
        self.resolving = wanted.is_some();
        wanted
    }

    /// Shows what one selected item comes to without waiting for the selection to rest: for a pane made over a
    /// selection, which rested before there was a pane. Its first frames would be the folder's card otherwise.
    fn show_rested(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((rows, selection)) = self.wanted.take_if(|(_, selection)| selection.len() == 1) {
            self.stop_resolving();
            self.set_shown(resolve(&rows, &selection), window, cx);
        }
    }

    /// Lets go of the selection being worked out, and of the one that waits.
    fn stop_resolving(&mut self) {
        self.settling.hold(None);
        self.wanted = None;
        self.resolving = false;
    }

    fn set_shown(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        // The deck's thumbnails are asked for only while it shows.
        if let Shown::Many(many) = &shown {
            let (side, scale) = (several::thumb_side(window), window.scale_factor());
            let wants: Vec<Want> = many
                .deck
                .iter()
                .filter_map(|e| Want::for_entry(e, side, scale))
                .collect();
            let viewer = cx.entity_id();
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(viewer, "preview-deck", wants, cx));
            if self.deck_watch.is_none() {
                self.deck_watch = Some(cx.observe(&self.thumbs, |_, _, cx| cx.notify()));
            }
            // The Marks block of all of them, up to `MARKS_FOR`: it reads the marks of every item it is about.
            if !many.takes_marks || many.count > MARKS_FOR {
                self.marks = None;
            } else if let Some(marks) = &self.marks {
                marks.update(cx, |marks, cx| marks.set_paths(&many.paths, window, cx));
            } else {
                self.marks = Some(cx.new(|cx| MarksBlock::new(many.paths.clone(), "preview-many", window, cx)));
            }
        } else {
            self.marks = None;
            self.menu = None;
            if self.deck_watch.take().is_some() {
                let viewer = cx.entity_id();
                self.thumbs.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
            }
        }
        match (&shown, &self.preview) {
            (Shown::One(entry), Some(preview)) => preview.update(cx, |preview, cx| preview.show(entry, window, cx)),
            (Shown::One(entry), None) => {
                let preview = cx.new(|cx| Handover::new(entry, Place::Pane, window, cx));
                cx.subscribe_in(&preview, window, |_, _, event, window, cx| match event {
                    // The pane has one size: larger is Quick Look.
                    EntryEvent::ToggleMaximize => quick_look::open(window, cx),
                    EntryEvent::Close | EntryEvent::Hold(_) | EntryEvent::InStrip => {}
                })
                .detach();
                self.preview = Some(preview);
            }
            _ => self.preview = None,
        }
        if self.shown != shown {
            self.shown = shown;
            cx.notify();
        }
    }
}

impl Render for PreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("preview pane");
        release_retired(window);
        release_images(window, self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
        let t = theme::tokens(cx).clone();
        let body = match (&self.shown, &self.preview) {
            (Shown::Many(many), _) => self.several(many, &t, window, cx),
            (_, Some(preview)) => preview.clone().into_any_element(),
            _ => self.folder(&t, cx),
        };
        col()
            .id("preview-pane")
            .role(Role::Complementary)
            .aria_label(t!("Preview pane"))
            .test_support()
            .size_full()
            .min_w_0()
            .text_start()
            .child(body)
    }
}

impl PreviewPane {
    /// The card about the folder shown.
    fn folder(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let summary = &self.summary;
        if let Some(card) = special_folder(summary, t, cx) {
            return card;
        }
        let this_pc = summary.path == THIS_PC || base_name(&summary.path).is_empty();
        let (name, picture) = if this_pc {
            let mark = crate::art::emblem(crate::art::Emblem::ThisPc, px(56.), t.primary, true, cx);
            (t!("This PC"), mark)
        } else {
            let picture = if summary.is_archive {
                Glyph::Archive.picture(None, px(56.), true, cx)
            } else {
                open_folder(&Location::parse(&summary.path), px(56.), cx)
            };
            (base_name(&summary.path).to_string().into(), picture)
        };
        folder_card("preview-nothing", t!("Select a file to preview it"), cx)
            .child(div().mb(space(1.)).child(picture))
            .child(folder_name(t, name))
            // This PC holds drives, which nothing here was counted of.
            .children((!this_pc).then(|| counted_line(summary, || items_and_total(summary.items, summary.total))))
            .child(folder_hint(t, t!("Select a file to preview it")))
            .into_any_element()
    }
}

/// The card of a search, and of a folder that has a card of its own: one that can't be opened, the Recycle Bin, the
/// gallery, the recent files.
fn special_folder(summary: &Summary, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    let total = summary.total.filter(|total| *total > 0);
    let muted_icon = |glyph: IconName| {
        icon(glyph)
            .size(px(40.))
            .mb(space(1.))
            .flex_none()
            .text_color(t.muted_foreground.opacity(0.7))
    };
    if let Some(query) = &summary.found_by {
        return Some(
            folder_card("preview-search", t!("Search results"), cx)
                .child(muted_icon(IconName::Search))
                .child(folder_name(t, i18n::quoted(query).into()))
                .child(counted_line(summary, || items(summary.items)))
                .child(folder_hint(t, t!("Select a file to preview it")))
                .into_any_element(),
        );
    }
    if summary.no_access {
        let name = base_name(&summary.path);
        let name = if name.is_empty() { summary.path.as_str() } else { name };
        return Some(
            folder_card("preview-no-access", t!("No access"), cx)
                .child(
                    icon(IconName::FolderLock)
                        .size(px(40.))
                        .mb(space(1.))
                        .flex_none()
                        .text_color(t.muted_foreground.opacity(0.6)),
                )
                .child(folder_name(t, name.to_string().into()))
                .child(folder_line(no_access_line(summary.items)))
                .into_any_element(),
        );
    }
    if is_recycle_bin(&summary.path) {
        return Some(
            folder_card("preview-bin", t!("Recycle Bin"), cx)
                .child(muted_icon(IconName::Trash))
                .child(folder_name(t, t!("Recycle Bin")))
                .child(counted_line(summary, || items_and_total(summary.items, total)))
                .child(folder_hint(t, t!("Select an item to look at it before you restore it")))
                .into_any_element(),
        );
    }
    if is_gallery(&summary.path) {
        return Some(
            folder_card("preview-gallery", t!("Gallery"), cx)
                .child(muted_icon(IconName::Images))
                .child(folder_name(t, t!("Gallery")))
                .child(counted_line(summary, || items(summary.items)))
                .child(folder_hint(t, t!("Select one to look at it")))
                .into_any_element(),
        );
    }
    if let Some(place) = Location::parse(&summary.path).plugin_place() {
        let explorer = explorer::try_explorer(cx)?.read(cx);
        let name = SharedString::from(explorer.tab_name(&Location::parse(&summary.path)));
        let about = plugin_pages::about(explorer, place).unwrap_or_default();
        return Some(
            folder_card("preview-page", name.clone(), cx)
                .child(muted_icon(plugin_pages::icon_at(explorer, place)))
                .child(folder_name(t, name))
                .child(folder_line(about.to_string()))
                .into_any_element(),
        );
    }
    if is_recent(&summary.path) {
        return Some(
            folder_card("preview-recent", t!("Recent"), cx)
                .child(muted_icon(IconName::Clock))
                .child(folder_name(t, t!("Recent")))
                .child(counted_line(summary, || {
                    t!("{items} opened lately", items = items(summary.items)).to_string()
                }))
                .child(folder_hint(t, t!("Select a file to preview it")))
                .into_any_element(),
        );
    }
    None
}

/// A quiet card: a small picture, the name, the facts and one hint, close together.
fn folder_card(id: &'static str, label: SharedString, cx: &App) -> Middle {
    middle(id, Role::Group, label, cx).gap(space(1.5))
}

/// The folder's name on its card.
fn folder_name(t: &theme::Tokens, name: SharedString) -> impl IntoElement + use<> {
    div()
        .id("preview-folder-name")
        .role(Role::Heading)
        .aria_label(name.clone())
        .test_support()
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.foreground)
        .child(isolate(name))
}

/// How many items a folder holds and, once known, their size: "25 items · 8.0 KB in total".
fn items_and_total(count: usize, total: Option<u64>) -> String {
    let total = total.map(|total| t!("{size} in total", size = format_size(total)).to_string());
    i18n::join(&[items(count), total.unwrap_or_default()], Separator::Dot)
}

/// The line of a folder this account can't open: the items its listing shows, when it shows any, and "No access".
pub(super) fn no_access_line(count: usize) -> String {
    let counted = if count > 0 { items(count) } else { String::new() };
    i18n::join(&[counted, t!("No access").to_string()], Separator::Dot)
}

/// The line of the card that counts the folder's items, which `line` words. Until the folder has been read it is
/// empty, and there: the lines around it stay where they are when the count comes.
fn counted_line(summary: &Summary, line: impl FnOnce() -> String) -> AnyElement {
    if summary.counted {
        folder_line(line()).into_any_element()
    } else {
        div().child("\u{a0}").into_any_element()
    }
}

/// A line of facts on the folder's card.
fn folder_line(text: String) -> impl IntoElement {
    div()
        .id("preview-folder-line")
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .child(text)
}

/// The hint at the foot of the folder's card.
fn folder_hint(t: &theme::Tokens, text: SharedString) -> Div {
    div()
        .text_size(theme::size::XXS)
        .text_color(t.muted_foreground.opacity(0.7))
        .child(text)
}

/// Whether the pane is on screen: the setting is on, and the tab is a folder (This PC and a plugin's page have nothing to
/// preview, unless the tab shows a search). At the foot of the sidebar it stays for This PC too, so that the places over it don't
/// move as folders are opened.
pub fn should_show(cx: &App) -> bool {
    if !state::settings(cx).preview.show_preview_pane {
        return false;
    }
    if is_in_sidebar(cx) {
        return true;
    }
    explorer::try_explorer(cx)
        .is_none_or(|explorer| explorer.read(cx).active_tab().is_none_or(|tab| !tab.shows_a_page()))
}

/// Whether the pane's place is the foot of the sidebar.
#[must_use]
pub fn is_in_sidebar(cx: &App) -> bool {
    state::settings(cx).preview_place == PreviewPlace::Sidebar && can_move(cx)
}

/// Whether the pane has two places to be in: a sidebar that opens on hover has no room for it, and it is beside the
/// files.
#[must_use]
pub fn can_move(cx: &App) -> bool {
    !slim::is_on(cx)
}

/// Puts the pane at the foot of the sidebar, or back beside the files, and shows it if it was hidden (the
/// `MovePreview` action).
pub fn move_pane(cx: &mut App) {
    if !can_move(cx) {
        return;
    }
    let place = if is_in_sidebar(cx) {
        PreviewPlace::Files
    } else {
        PreviewPlace::Sidebar
    };
    state::update(cx, |settings| {
        settings.preview_place = place;
        settings.preview.show_preview_pane = true;
    });
}

/// Alt+P: shows the pane or hides it (the `TogglePreview` action).
pub fn toggle(cx: &mut App) {
    state::update(cx, |settings| {
        settings.preview.show_preview_pane = !settings.preview.show_preview_pane;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::file_grid::thumbnail::{self, Ask, ThumbSource, Thumbnail};
    use crate::core_bridge::CallError;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::explorer::{self, NavOptions};
    use crate::testing;
    use glint_model::location::Location;
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A thumbnail source whose answers never come: what it was asked stays out until it is released.
    #[derive(Default)]
    struct Never {
        asked: RefCell<usize>,
        cancelled: RefCell<usize>,
    }

    impl ThumbSource for Rc<Never> {
        fn thumbnail(&self, _ask: Ask) -> thumbnail::Fut<Result<Thumbnail, CallError>> {
            *self.asked.borrow_mut() += 1;
            Box::pin(std::future::pending())
        }

        fn cancel(&self, _lane: &str, _paths: Option<Vec<String>>, _up_to: u32) {
            *self.cancelled.borrow_mut() += 1;
        }
    }

    /// Dropping the pane takes its deck's thumbnails out of the service, as the grid and the list let theirs go
    /// when their entity is dropped. Nothing stays asked for by a view that is gone.
    #[gpui_kit::test]
    fn the_decks_thumbnails_are_let_go_when_the_pane_is_dropped(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        let folder = "C:\\Users\\me\\Pictures";
        let photos = ["a.jpg", "b.jpg", "c.jpg"];
        disk.folder(folder, photos.map(|name| file(folder, name, 10, 1)).to_vec());
        cx.update(|cx| explorer::init_with(cx, disk.source()));
        let never = Rc::new(Never::default());
        let source: Rc<dyn ThumbSource> = Rc::new(never.clone());
        let thumbs = cx.update(|cx| thumbnail::init_with(cx, source));
        let (mut visual, pane) = testing::open_window(cx, |window, cx| cx.new(|cx| PreviewPane::new(window, cx)));
        let explorer = cx.update(|cx| explorer::explorer(cx));
        explorer.update(&mut visual, |explorer, cx| {
            explorer.navigate(Location::from_path(folder), NavOptions::default(), cx);
        });
        visual.run_until_parked();
        let paths: Vec<String> = photos.map(|name| format!("{folder}\\{name}")).to_vec();
        explorer.update(&mut visual, |explorer, cx| {
            explorer.set_selection(paths.iter().map(String::as_str), None, None, cx);
        });
        for _ in 0..30 {
            visual.run_until_parked();
        }
        assert_eq!(*never.asked.borrow(), 3, "the deck asked for its pictures");
        drop(pane);
        // The window holds what it shows; letting it show something else lets the pane go.
        visual.update(|window, cx| {
            window.replace_root(cx, |_, _| testing::Host);
        });
        visual.run_until_parked();
        assert_eq!(thumbs.read_with(&visual, |thumbs, _| thumbs.pending_count()), 0);
        assert!(*never.cancelled.borrow() >= 1, "the source was told to drop them");
    }
}
