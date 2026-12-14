//! The preview pane beside the files.
//!
//! It shows what the active tab has selected: one item as its [`EntryView`], several as a deck and their totals,
//! nothing as a card about the folder (or the Recycle Bin, the Gallery, Recent, a folder Windows keeps closed). A
//! single item is shown once the selection has rested for 70 ms, so arrowing quickly through a list doesn't load every
//! file on the way; the other states show at once. What a selection is made of is worked out on a background thread, so
//! a folder of a million files with everything selected doesn't stop the UI.
//!
//! Quick Look reads the items it goes through, so the pane rests under it: it keeps what it shows, and looks at the
//! selection again once Quick Look closes.

mod model;

pub use model::{Many, Shown, Summary, resolve};

use super::cards::items;
#[cfg(any(test, feature = "test-support"))]
use super::frame::EntryView;
use super::frame::Place;
use super::handover::Handover;
use super::marks::MarksBlock;
use super::picture::release_retired;
use super::states::centered;
use crate::components::file_grid::thumbnail::{self, Thumbnails, Want};
use crate::components::seen_listing::SeenListing;
use crate::dialogs::{batch_rename, compare_files};
use crate::explorer::{self, CompressFormat, Explorer, ExplorerEvent, Rows, Selection};
use crate::i18n::{self, Separator};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::file_types::kind_of;
use glint_model::format::{format_date, format_size, plural};
use glint_model::paths::{THIS_PC, base_name, into_text, is_gallery, is_recent, is_recycle_bin};
use gpui_kit::{Subscription, Task};
use model::{Fingerprint, MARKS_FOR, Scan};
use std::path::PathBuf;
use std::time::Duration;

/// How long a selection rests before one item is previewed.
const SETTLE: Duration = Duration::from_millis(70);
/// A card in the deck, and its thumbnail, in pixels at the usual text size.
const CARD: f32 = 72.;
const THUMB: f32 = 56.;

/// The preview pane: an entity the workspace places at the end edge of the files.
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
    settling: Keep<Task<()>>,
    deck_watch: Option<Subscription>,
    /// The Marks block of the several items shown.
    marks: Option<Entity<MarksBlock>>,
    _subscription: Subscription,
}

impl PreviewPane {
    /// The pane, showing what the explorer's active tab has selected.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let subscription = cx.subscribe_in(
            &explorer,
            window,
            |this, explorer, event: &ExplorerEvent, window, cx| match event {
                ExplorerEvent::QuickLookChanged if explorer.read(cx).quick_look() => this.suspend(cx),
                _ if explorer.read(cx).quick_look() => {}
                ExplorerEvent::QuickLookChanged
                | ExplorerEvent::SelectionChanged(_)
                | ExplorerEvent::RowsChanged(_)
                | ExplorerEvent::ListingChanged { .. }
                | ExplorerEvent::TabsChanged
                | ExplorerEvent::PaneFocused
                | ExplorerEvent::SizesChanged { .. }
                | ExplorerEvent::TabChanged(_) => this.refresh(window, cx),
                _ => {}
            },
        );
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
            settling: Keep::default(),
            deck_watch: None,
            marks: None,
            _subscription: subscription,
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
    /// One item is looked at once the selection has rested on it. Several are at once, one selection at a time: while
    /// one is being worked out the next waits, and a newer one takes its place. So a drag over a long list shows its
    /// totals as it goes, and no work is done for a selection that is gone.
    fn resolve(&mut self, rows: Rows, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let one = selection.len() == 1;
        self.wanted = Some((rows, selection));
        if self.resolving && !one {
            return;
        }
        self.resolving = false;
        self.settling.hold(cx.spawn_in(window, async move |this, cx| {
            if one {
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

    /// Lets go of the selection being worked out, and of the one that waits.
    fn stop_resolving(&mut self) {
        self.settling.hold(None);
        self.wanted = None;
        self.resolving = false;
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
            // The Marks block of all of them, up to `MARKS_FOR`: it reads the marks of every item it is about.
            if !many.readable || many.count > MARKS_FOR {
                self.marks = None;
            } else if let Some(marks) = &self.marks {
                marks.update(cx, |marks, cx| marks.set_paths(&many.paths, window, cx));
            } else {
                self.marks = Some(cx.new(|cx| MarksBlock::new(many.paths.clone(), "preview-many", window, cx)));
            }
        } else {
            self.marks = None;
            if self.deck_watch.take().is_some() {
                let viewer = cx.entity_id();
                self.thumbs.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
            }
        }
        match (&shown, &self.preview) {
            (Shown::One(entry), Some(preview)) => preview.update(cx, |preview, cx| preview.show(entry, window, cx)),
            (Shown::One(entry), None) => {
                self.preview = Some(cx.new(|cx| Handover::new(entry, Place::Pane, window, cx)));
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
            (Shown::Many(many), _) => self.many(many, &t, window, cx),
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
    fn many(&self, many: &Many, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let deck = self.deck(many, t, window.scale_factor(), cx);
        let (sub, span) = many_totals(many);
        let title: SharedString = plural(many.count, "selected item").into();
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
            .children(self.marks.as_ref().map(|marks| div().w_full().child(marks.clone())))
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
            .child(folder_line(items_and_total(summary.items, summary.total)))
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
                .child(folder_line(items_and_total(summary.items, total)))
                .child(folder_hint(t, t!("Select an item to look at it before you restore it")))
                .into_any_element(),
        );
    }
    if is_gallery(&summary.path) {
        return Some(
            folder_card("preview-gallery", t!("Gallery"), cx)
                .child(muted_icon(IconName::Images))
                .child(folder_name(t, t!("Gallery")))
                .child(folder_line(items(summary.items)))
                .child(folder_hint(t, t!("Select one to look at it")))
                .into_any_element(),
        );
    }
    if is_recent(&summary.path) {
        return Some(
            folder_card("preview-recent", t!("Recent"), cx)
                .child(muted_icon(IconName::Clock))
                .child(folder_name(t, t!("Recent")))
                .child(folder_line(
                    t!("{items} opened lately", items = items(summary.items)).to_string(),
                ))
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
    let listed = i18n::list(&kinds);
    let sub = if many.files > 0 {
        i18n::join(&[listed, format_size(many.bytes)], Separator::Dot)
    } else {
        listed
    };
    let language = i18n::language();
    let span = (many.oldest > 0 && many.newest > 0).then(|| {
        let (oldest, newest) = (
            format_date(many.oldest, None, language),
            format_date(many.newest, None, language),
        );
        if oldest == newest {
            newest
        } else {
            t!("{oldest} – {newest}", oldest = oldest, newest = newest).to_string()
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
