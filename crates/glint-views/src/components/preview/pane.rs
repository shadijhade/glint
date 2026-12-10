//! The preview pane beside the files.
//!
//! It shows what the active tab has selected: one item as its [`EntryView`], several as a deck and their totals,
//! nothing as a card about the folder (or the Recycle Bin, the Gallery, Recent, a folder Windows keeps closed). A
//! single item is shown once the selection has rested for 70 ms, so arrowing quickly through a list doesn't load every
//! file on the way; the other states show at once. What a selection is made of is worked out on a background thread, so
//! a folder of a million files with everything selected doesn't stop the UI.
//!
//! Between two items the old preview stays up until the new one is ready (its picture decoded, its text read,
//! its details in), at most `HOLD`. The pane never shows the empty frame of a preview still being read.

use super::cards::items;
use super::choose::Body;
use super::frame::{EntryView, Place};
use super::marks::MarksBlock;
use super::picture::release_retired;
use super::states::centered;
use crate::components::file_grid::thumbnail::{self, Thumbnails, Want};
use crate::components::menus::on_disk;
use crate::components::seen_listing::SeenListing;
use crate::dialogs::{batch_rename, compare_files};
use crate::explorer::{self, CompressFormat, Explorer, ExplorerEvent, Rows, Selection, Tab};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::entries::FileEntry;
use glint_model::file_types::kind_of;
use glint_model::format::{format_count, format_date, format_size, plural};
use glint_model::paths::{THIS_PC, base_name, into_text, is_gallery, is_recent, is_recycle_bin};
use gpui_kit::{Subscription, Task};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a selection rests before one item is previewed.
const SETTLE: Duration = Duration::from_millis(70);
/// The longest the old preview stays up for the next one to be ready; after it the new one shows as it is.
const HOLD: Duration = Duration::from_millis(150);
/// The deck shows this many items.
const DECK: usize = 3;
/// A card in the deck, and its thumbnail, in pixels at the usual text size.
const CARD: f32 = 72.;
const THUMB: f32 = 56.;

/// What the folder shown has to say when nothing is selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// The folder, or where a search looks.
    pub path: String,
    pub items: usize,
    /// Everything inside, once known: the Recycle Bin's, from its listing.
    pub total: Option<u64>,
    /// Windows keeps this account out of it: there is nothing listed to count.
    pub no_access: bool,
}

/// What a listing is scanned for: the Recycle Bin's total. It takes a pass over every entry, so
/// it is done once per listing, not once per selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Scan {
    total: Option<u64>,
}

impl Scan {
    fn of(tab: &Tab) -> Scan {
        let find = tab.find.is_some();
        let bin = tab.is_recycle_bin() && !find;
        Scan {
            total: bin.then(|| tab.entries().iter().map(|e| e.size).sum()),
        }
    }
}

impl Summary {
    /// What `tab` shows, with what its listing was scanned for and the total its folder sizes came to (the bin's own
    /// total comes first).
    fn of(tab: &Tab, scan: Scan, sized: Option<u64>) -> Summary {
        let find = tab.find.is_some();
        Summary {
            path: tab
                .find
                .as_ref()
                // The summary names the folder as text.
                .map_or_else(|| tab.location.text(), |find| find.scope.text())
                .into_owned(),
            items: tab.rows.len(),
            total: scan.total.or(sized),
            no_access: tab.is_closed() && !find,
        }
    }
}

/// The most items the pane's Marks block is about (it reads each one's marks, and draws what they share).
const MARKS_FOR: usize = 1000;

/// Two or more items selected: their totals and the first few for the deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Many {
    pub count: usize,
    pub folders: usize,
    pub files: usize,
    /// The files' sizes added up.
    pub bytes: u64,
    /// The oldest and newest modified dates among those with one (ms; 0 when none has).
    pub oldest: i64,
    pub newest: i64,
    pub deck: Vec<FileEntry>,
    /// The items' paths as text, which the Marks block and the compare dialog take.
    pub paths: Vec<String>,
    /// None is in an archive, the Recycle Bin or closed: they can be renamed and zipped.
    pub writable: bool,
}

/// What the selection comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// Nothing selected: the folder's card.
    Nothing,
    /// One item.
    One(FileEntry),
    /// Several.
    Many(Many),
}

/// What `selection` is among `rows`: nothing (or nothing found), one item, or several with their totals.
pub fn resolve(rows: &Rows, selection: &Selection) -> Shown {
    match selection.len() {
        0 => Shown::Nothing,
        1 => selection
            .iter()
            .next()
            .and_then(|path| rows.position_of(path))
            .and_then(|i| rows.get(i))
            .map_or(Shown::Nothing, |entry| Shown::One(entry.clone())),
        _ => {
            let mut many = Many {
                count: 0,
                folders: 0,
                files: 0,
                bytes: 0,
                oldest: 0,
                newest: 0,
                deck: Vec::new(),
                paths: Vec::new(),
                writable: true,
            };
            // Rows::chosen: asked on every selection change, and it stops at the last selected row.
            for entry in rows.chosen(selection) {
                many.count += 1;
                if entry.dir {
                    many.folders += 1;
                } else {
                    many.files += 1;
                    many.bytes = many.bytes.saturating_add(entry.size);
                }
                if entry.modified > 0 {
                    many.oldest = if many.oldest == 0 {
                        entry.modified
                    } else {
                        many.oldest.min(entry.modified)
                    };
                    many.newest = many.newest.max(entry.modified);
                }
                if many.deck.len() < DECK {
                    many.deck.push(entry.clone());
                }
                many.writable &= on_disk(entry);
                // Paths are only kept for the Marks block (capped at MARKS_FOR) and two-file compare;
                // large selections (e.g. Ctrl+A on 100k files) read paths from Explorer on click instead.
                if many.count <= MARKS_FOR {
                    many.paths.push(into_text(entry.path.clone()));
                } else if !many.paths.is_empty() {
                    many.paths = Vec::new();
                }
            }
            // The selection named things the rows no longer have (a filter hides them): what is left decides.
            match many.count {
                0 => Shown::Nothing,
                1 => Shown::One(many.deck.remove(0)),
                _ => Shown::Many(many),
            }
        }
    }
}

/// What makes two refreshes the same, so a notification that changed nothing the pane shows costs nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fingerprint {
    tab: explorer::TabId,
    entries: Option<SeenListing>,
    read_ms: u64,
    rows: usize,
    selected: usize,
    first: Option<PathBuf>,
    focus: Option<PathBuf>,
    anchor: Option<PathBuf>,
    summary_path: String,
    closed: bool,
    /// The folder sizes measured for the folder, once done.
    sized: Option<u64>,
}

impl Fingerprint {
    fn of(tab: &Tab, sized: Option<u64>) -> Fingerprint {
        Fingerprint {
            tab: tab.id,
            entries: tab.listing.as_ref().map(|listing| SeenListing::of(&listing.entries)),
            read_ms: tab.listing.as_ref().map_or(0, |l| l.elapsed.to_bits()),
            rows: tab.rows.len(),
            selected: tab.selection.len(),
            first: tab.selection.iter().next().map(Path::to_path_buf),
            focus: tab.selection.focus().map(Path::to_path_buf),
            anchor: tab.selection.anchor().map(Path::to_path_buf),
            // The summary names the folder as text.
            summary_path: tab
                .find
                .as_ref()
                .map_or_else(|| tab.location.text(), |f| f.scope.text())
                .into_owned(),
            closed: tab.is_closed(),
            sized,
        }
    }
}

/// The preview pane: an entity the workspace places at the end edge of the files.
///
/// The workspace drops it while [`should_show`] is false, because Windows' previewers are windows of their own and
/// are let go only when the pane's view is dropped.
pub struct PreviewPane {
    explorer: Entity<Explorer>,
    thumbs: Entity<Thumbnails>,
    summary: Summary,
    shown: Shown,
    view: Option<Entity<EntryView>>,
    /// The next item's preview while it is being made ready: the old one is still on screen.
    incoming: Option<Entity<EntryView>>,
    seen: Option<Fingerprint>,
    /// The scan of the listing shown, with the listing and the path it is for.
    scanned: Option<(Option<SeenListing>, String, Scan)>,
    generation: u64,
    settling: Keep<Task<()>>,
    /// The wait for [`PreviewPane::incoming`]: it ends when the new preview is ready or [`HOLD`] is up.
    hold: Keep<Task<()>>,
    arrival: Keep<Subscription>,
    deck_watch: Option<Subscription>,
    /// The Marks block of the several items shown, with the paths it is about.
    marks: Option<(Vec<String>, Entity<MarksBlock>)>,
    _subscriptions: Vec<Subscription>,
}

impl PreviewPane {
    /// The pane, showing what the explorer's active tab has selected.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let subscriptions =
            vec![cx.subscribe_in(
                &explorer,
                window,
                |this, _, event: &ExplorerEvent, window, cx| match event {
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
        let mut pane = PreviewPane {
            explorer,
            thumbs,
            summary: Summary::default(),
            shown: Shown::Nothing,
            view: None,
            incoming: None,
            seen: None,
            scanned: None,
            generation: 0,
            settling: Keep::default(),
            hold: Keep::default(),
            arrival: Keep::default(),
            deck_watch: None,
            marks: None,
            _subscriptions: subscriptions,
        };
        pane.refresh(window, cx);
        pane
    }

    /// What the selection comes to, once settled.
    #[cfg(test)]
    #[must_use]
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// The item's preview, when one item is shown.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn entry_view(&self) -> Option<&Entity<EntryView>> {
        self.view.as_ref()
    }

    /// The preview being made ready behind the one on screen.
    #[cfg(test)]
    #[must_use]
    pub fn incoming(&self) -> Option<&Entity<EntryView>> {
        self.incoming.as_ref()
    }

    /// The preview is all there: none is being made ready behind it, and the one shown has what it reads (a picture
    /// decoded, a text read, the details), which core's threads read. Tests wait for it.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.incoming.is_none() && self.view.as_ref().is_none_or(|view| view.read(cx).ready(cx))
    }

    /// Looks at the active tab again.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = crate::perf::span("preview refresh");
        let (fingerprint, scan, rows, selection, summary_of) = {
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
            (fingerprint, scan, tab.rows.clone(), tab.selection.clone(), summary_of)
        };
        let Some(summary) = summary_of else {
            return;
        };
        self.scanned = Some((fingerprint.entries.clone(), fingerprint.summary_path.clone(), scan));
        self.seen = Some(fingerprint);
        if summary != self.summary {
            self.summary = summary;
            cx.notify();
        }
        let count = selection.len();
        self.generation += 1;
        let generation = self.generation;
        if count == 0 {
            self.settling.hold(None);
            self.set_shown(Shown::Nothing, window, cx);
            return;
        }
        self.settling.hold(cx.spawn_in(window, async move |this, cx| {
            // One item waits for the selection to rest; several are shown at once.
            if count == 1 {
                cx.background_executor().timer(SETTLE).await;
            }
            let shown = cx
                .background_executor()
                .spawn(async move { resolve(&rows, &selection) })
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.generation == generation {
                    this.set_shown(shown, window, cx);
                }
            })
            .ok();
        }));
    }

    fn set_shown(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        // The deck's thumbnails are asked for only while it shows.
        if let Shown::Many(many) = &shown {
            let scale = window.scale_factor();
            let wants: Vec<Want> = many
                .deck
                .iter()
                .filter_map(|e| Want::for_entry(e, THUMB, scale))
                .collect();
            let viewer = cx.entity_id();
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(viewer, "preview-deck", wants, cx));
            if self.deck_watch.is_none() {
                self.deck_watch = Some(cx.observe(&self.thumbs, |_, _, cx| cx.notify()));
            }
            // The Marks block of all of them (not for items in an archive or the Recycle Bin), up to
            // `MARKS_FOR`: the block reads the marks of every item it is about.
            let want = (many.writable && many.count <= MARKS_FOR && !many.paths.is_empty()).then(|| many.paths.clone());
            if self.marks.as_ref().map(|(paths, _)| paths) != want.as_ref() {
                self.marks = want.map(|paths| {
                    let block = cx.new(|cx| MarksBlock::new(paths.clone(), "preview-many", window, cx));
                    (paths, block)
                });
            }
        } else {
            self.marks = None;
            if self.deck_watch.take().is_some() {
                let viewer = cx.entity_id();
                self.thumbs.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
            }
        }
        if let Shown::One(entry) = &shown {
            let is = |view: &Entity<EntryView>, cx: &App| {
                let shown = view.read(cx).entry();
                shown.path == entry.path && shown.modified == entry.modified
            };
            if self.incoming.as_ref().is_some_and(|view| is(view, cx)) {
                // Already on its way.
            } else if self.view.as_ref().is_some_and(|view| is(view, cx)) {
                // Back to what is on screen (or the same again): whatever was coming is not wanted.
                self.drop_incoming();
            } else {
                let entry = entry.clone();
                let fresh = cx.new(|cx| EntryView::new(entry, Place::Pane, window, cx));
                // A preview that is all there at once, or one Windows draws in a window of its own (it can't
                // wait behind another), takes its place now; so does the first, with nothing to hold.
                let native = matches!(fresh.read(cx).body(), Some(Body::Shell));
                if self.view.is_none() || native || fresh.read(cx).ready(cx) {
                    self.drop_incoming();
                    self.view = Some(fresh);
                } else {
                    self.hold(fresh, window, cx);
                }
            }
        } else {
            self.drop_incoming();
            self.view = None;
        }
        if self.shown != shown {
            self.shown = shown;
        }
        cx.notify();
    }
}

impl PreviewPane {
    /// Keeps the old preview up while `fresh` gets ready.
    fn hold(&mut self, fresh: Entity<EntryView>, window: &mut Window, cx: &mut Context<Self>) {
        self.arrival
            .hold(cx.observe_in(&fresh, window, |this, fresh, window, cx| {
                if fresh.read(cx).ready(cx) {
                    this.arrive(window, cx);
                }
            }));
        self.hold.hold(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update_in(cx, PreviewPane::arrive).ok();
        }));
        self.incoming = Some(fresh);
    }

    /// The new preview takes the old one's place; the old one, and what it held, is let go.
    fn arrive(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(fresh) = self.incoming.take() {
            self.view = Some(fresh);
        }
        self.arrival.hold(None);
        self.hold.hold(None);
        cx.notify();
    }

    /// Lets go of a preview that was coming.
    fn drop_incoming(&mut self) {
        self.incoming = None;
        self.arrival.hold(None);
        self.hold.hold(None);
    }
}

impl Render for PreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("preview pane");
        release_retired(window);
        for image in self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()) {
            window.drop_image(image).ok();
        }
        let t = theme::tokens(cx).clone();
        let body = match (&self.shown, &self.view) {
            (Shown::One(_), Some(view)) => view.clone().into_any_element(),
            (Shown::Many(many), _) => self.many(many, &t, window, cx),
            _ => self.folder(&t, cx),
        };
        // A picture on its way is drawn unseen, under the old preview, so its place is measured and the picture is
        // there on the frame it takes over. Others wait unseen and unbuilt: Windows' previewers must not draw yet.
        let unseen = self
            .incoming
            .as_ref()
            .filter(|view| matches!(view.read(cx).body(), Some(Body::Picture)))
            .map(|view| div().absolute().size_full().opacity(0.).child(view.clone()));
        col()
            .id("preview-pane")
            .role(Role::Complementary)
            .aria_label(t!("Preview pane"))
            .test_support()
            .relative()
            .size_full()
            .min_w_0()
            .text_start()
            .children(unseen)
            .child(body)
    }
}

impl PreviewPane {
    fn many(&self, many: &Many, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let deck = self.deck(many, t, window.scale_factor(), cx);
        let (sub, span) = many_totals(many);
        let title = t!("{n} items selected", n = format_count(many.count));
        let buttons = self.many_buttons(many);
        centered(cx)
            .id("preview-many")
            .role(Role::Group)
            .aria_label(t!("Selected items"))
            .test_support()
            .p(space(4.))
            .gap(space(3.))
            .child(deck)
            .child(
                col()
                    .items_center()
                    .gap(space(0.5))
                    .child(
                        div()
                            .id("preview-many-title")
                            .role(Role::Status)
                            .aria_label(title.clone())
                            .test_support()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .child(title),
                    )
                    .child(
                        div()
                            .id("preview-many-totals")
                            .role(Role::Status)
                            .aria_label(sub.clone())
                            .test_support()
                            .text_size(theme::size::XS)
                            .child(sub),
                    )
                    .children(span.map(|span| {
                        div()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground.opacity(0.8))
                            .child(span)
                    })),
            )
            .children(buttons)
            .children(
                self.marks
                    .as_ref()
                    .map(|(_, block)| div().w_full().child(block.clone())),
            )
            .into_any_element()
    }

    /// The fanned stack of thumbnails of the first few items.
    fn deck(&self, many: &Many, t: &theme::Tokens, scale: f32, cx: &mut Context<Self>) -> Div {
        let thumbs = self.thumbs.read(cx);
        let looks: Vec<_> = many
            .deck
            .iter()
            .map(|e| (e.clone(), thumbs.look(e, THUMB, scale)))
            .collect();
        let offsets: &[f32] = if looks.len() == 2 {
            &[-14., 14.]
        } else {
            &[-20., 0., 20.]
        };
        let lift: &[f32] = if looks.len() == 2 { &[2., 2.] } else { &[6., -2., 6.] };
        div()
            .relative()
            .flex_none()
            .w(px(144.))
            .h(px(96.))
            .children(looks.into_iter().enumerate().map(|(i, (entry, look))| {
                let kind = kind_of(&entry);
                div()
                    .absolute()
                    .left(px(72. - CARD / 2. + offsets.get(i).copied().unwrap_or(0.)))
                    .top(px(48. - CARD / 2. + lift.get(i).copied().unwrap_or(0.)))
                    .size(px(CARD))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.border.opacity(0.8))
                    .bg(t.card)
                    .shadow_md()
                    .child(thumbnail::thumbnail_square(&look, kind, THUMB, 36., false, cx))
            }))
    }

    /// Compare (for two files), Rename and Zip, when the items can be written.
    fn many_buttons(&self, many: &Many) -> Option<Div> {
        // Two files, on disk, can be compared; any items on disk can be renamed and zipped.
        let pair = (many.count == 2 && many.files == 2 && many.paths.len() == 2)
            .then(|| (many.paths[0].clone(), many.paths[1].clone()));
        let explorer = self.explorer.clone();
        many.writable.then(|| {
            let rename_explorer = explorer.clone();
            let zip_explorer = explorer;
            row()
                .flex_wrap()
                .justify_center()
                .gap(space(1.5))
                .mt(space(1.))
                .children(pair.map(|(left, right)| {
                    Button::new("preview-compare")
                        .outline()
                        .small()
                        .icon(IconName::GitCompareArrows)
                        .label(t!("Compare"))
                        .accessibility_label(t!("Compare"))
                        .on_click(move |_, window, cx| compare_files::open(window, cx, left.clone(), right.clone()))
                }))
                .child(
                    Button::new("preview-rename")
                        .outline()
                        .small()
                        .icon(IconName::PenLine)
                        .label(t!("Rename"))
                        .accessibility_label(t!("Rename"))
                        .on_click(move |_, window, cx| {
                            // The batch rename takes its paths as text.
                            let paths: Vec<String> = rename_explorer
                                .read(cx)
                                .selected_paths()
                                .into_iter()
                                .map(into_text)
                                .collect();
                            if !paths.is_empty() {
                                batch_rename::open(window, cx, &paths);
                            }
                        }),
                )
                .child(
                    Button::new("preview-zip")
                        .outline()
                        .small()
                        .icon(IconName::FileArchive)
                        .label(t!("Zip"))
                        .accessibility_label(t!("Zip"))
                        .on_click(move |_, window, cx| {
                            let paths = zip_explorer.read(cx).selected_paths();
                            if !paths.is_empty() {
                                zip(window, cx, paths);
                            }
                        }),
                )
        })
    }

    /// The card about the folder shown.
    fn folder(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let summary = &self.summary;
        if let Some(card) = special_folder(summary, t, cx) {
            return card;
        }
        let name = if summary.path == THIS_PC || base_name(&summary.path).is_empty() {
            t!("This PC").to_string()
        } else {
            base_name(&summary.path).to_string()
        };
        folder_card("preview-nothing", t!("Select a file to preview it"), cx)
            .child(
                div()
                    .mb(space(1.))
                    .child(crate::art::folder(px(56.), theme::folder_tone(cx), None, cx)),
            )
            .child(folder_name(t, name.into()))
            .child(folder_line(match summary.total {
                Some(total) => format!(
                    "{} · {}",
                    items(summary.items),
                    t!("{size} in total", size = format_size(total))
                ),
                None => items(summary.items),
            }))
            .child(folder_hint(t, t!("Select a file to preview it")))
            .into_any_element()
    }
}

/// The card of a folder that has a card of its own: one that can't be opened, the Recycle Bin, the gallery, the
/// recent files.
fn special_folder(summary: &Summary, t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
    let total = summary.total.filter(|total| *total > 0);
    let muted_icon = |glyph: IconName| {
        icon(glyph)
            .size(px(40.))
            .mb(space(1.))
            .flex_none()
            .text_color(t.muted_foreground.opacity(0.7))
    };
    if summary.no_access {
        let name = base_name(&summary.path);
        let name = if name.is_empty() { summary.path.as_str() } else { name };
        let items = if summary.items > 0 {
            format!("{} · ", items(summary.items))
        } else {
            String::new()
        };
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
                .child(folder_line(format!("{items}{}", t!("No access"))))
                .into_any_element(),
        );
    }
    if is_recycle_bin(&summary.path) {
        return Some(
            folder_card("preview-bin", t!("Recycle Bin"), cx)
                .child(muted_icon(IconName::Trash))
                .child(folder_name(t, t!("Recycle Bin")))
                .child(folder_line(match total {
                    Some(total) => format!(
                        "{} · {}",
                        items(summary.items),
                        t!("{size} in total", size = format_size(total))
                    ),
                    None => items(summary.items),
                }))
                .child(folder_hint(t, t!("Select an item to look at it before you restore it")))
                .into_any_element(),
        );
    }
    if is_gallery(&summary.path) {
        let what = if summary.items == 1 {
            "photo or video"
        } else {
            "photos and videos"
        };
        return Some(
            folder_card("preview-gallery", t!("Gallery"), cx)
                .child(muted_icon(IconName::Images))
                .child(folder_name(t, t!("Gallery")))
                .child(folder_line(format!("{} {what}", format_count(summary.items))))
                .child(folder_hint(t, t!("Select one to look at it")))
                .into_any_element(),
        );
    }
    if is_recent(&summary.path) {
        return Some(
            folder_card("preview-recent", t!("Recent"), cx)
                .child(muted_icon(IconName::Clock))
                .child(folder_name(t, t!("Recent")))
                .child(folder_line(format!("{} opened lately", items(summary.items))))
                .child(folder_hint(t, t!("Select a file to preview it")))
                .into_any_element(),
        );
    }
    None
}

/// A quiet card: a small picture, the name, the facts and one hint, close together.
fn folder_card(id: &'static str, label: SharedString, cx: &App) -> impl ParentElement + IntoElement + use<> {
    centered(cx)
        .id(id)
        .role(Role::Group)
        .aria_label(label)
        .test_support()
        .gap(space(1.5))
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

/// What several items add up to: how many folders and files, their size, and the span of their dates.
pub(super) fn many_totals(many: &Many) -> (String, Option<String>) {
    let mut kinds = Vec::new();
    if many.folders > 0 {
        kinds.push(plural(many.folders, "folder"));
    }
    if many.files > 0 {
        kinds.push(plural(many.files, "file"));
    }
    let listed = crate::i18n::list(&kinds);
    let sub = if many.files > 0 {
        crate::i18n::join(&[listed, format_size(many.bytes)], crate::i18n::Separator::Dot)
    } else {
        listed
    };
    let language = crate::i18n::language();
    let span = (many.oldest > 0 && many.newest > 0).then(|| {
        let (oldest, newest) = (
            format_date(many.oldest, None, language),
            format_date(many.newest, None, language),
        );
        if oldest == newest {
            newest
        } else {
            format!("{oldest} – {newest}")
        }
    });
    (sub, span)
}

/// Zip: a .zip beside the items.
fn zip(_window: &mut Window, cx: &mut App, paths: Vec<PathBuf>) {
    // Compressing takes the paths as text.
    let paths = paths.into_iter().map(into_text).collect();
    explorer::explorer(cx).update(cx, |explorer, cx| {
        explorer.compress(paths, CompressFormat::Zip, None, cx).detach();
    });
}

/// Whether the pane is on screen: the setting is on, and the tab is a folder (This PC has nothing to preview,
/// unless it shows a search).
pub fn should_show(cx: &App) -> bool {
    if !state::settings(cx).preview.show_preview_pane {
        return false;
    }
    explorer::try_explorer(cx).is_none_or(|explorer| {
        explorer
            .read(cx)
            .active_tab()
            .is_none_or(|tab| !tab.is_this_pc() || tab.find.is_some())
    })
}

/// Alt+P: shows the pane or hides it (the `TogglePreview` action).
pub fn toggle(cx: &mut App) {
    state::update(cx, |settings| {
        settings.preview.show_preview_pane = !settings.preview.show_preview_pane;
    });
}
