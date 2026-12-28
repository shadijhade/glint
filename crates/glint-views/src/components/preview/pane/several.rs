//! The pane's card of several items selected: a deck of the first few, what they add up to, and what can be done with
//! all of them.

use super::PreviewPane;
use super::model::Many;
use crate::clipboard;
use crate::components::file_grid::thumbnail::{self, Face};
use crate::components::menus::{Command, Entry, Node, OpenMenu, Opens};
use crate::components::preview::more;
use crate::components::preview::states::column;
use crate::components::status_bar::sentence::difference;
use crate::dialogs::{batch_rename, compare_files};
use crate::explorer::{CompressFormat, Explorer};
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::{actions, t, theme};
use glint_model::entries::{FileEntry, is_on_device};
use glint_model::format::{format_count, format_date, format_size, plural, plural_sentence};
use glint_model::paths::into_text;
use std::path::PathBuf;

/// The deck, a card of it, and the card's thumbnail and icon, in spacing units: they grow with the text.
const DECK: (f32, f32) = (36., 24.);
const CARD: f32 = 18.;
const THUMB: f32 = 14.;
const ICON: f32 = 9.;

/// The side of a card's thumbnail, in the pixels a thumbnail is asked for in.
pub(super) fn thumb_side(window: &Window) -> f32 {
    f32::from(space(THUMB).to_pixels(window.rem_size()))
}

/// How far each card of a deck of `cards` is from the middle of it: toward the end, and down.
fn fan(cards: usize) -> &'static [(f32, f32)] {
    if cards == 2 {
        &[(-3.5, 0.5), (3.5, 0.5)]
    } else {
        &[(-5., 1.5), (0., -0.5), (5., 1.5)]
    }
}

/// What a row of the menu does with all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Restore,
    CopyPaths,
    /// Shows them, or the archive they are in, in File Explorer.
    Reveal,
}

/// The menu's rows for `many` items.
fn rows(many: &Many) -> Vec<Node> {
    let copy = |label| Entry::pick(label, IconName::ClipboardCopy, Action::CopyPaths).hint_of(Command::CopyPath);
    let rows = if many.in_recycle_bin() {
        vec![
            Entry::pick(t!("Restore"), IconName::RotateCcw, Action::Restore),
            copy(t!("Copy original paths")),
        ]
    } else {
        let open: SharedString = plural_sentence(many.count, "Open {n} item", "Open {n} items", &[]).into();
        let reveal = if many.in_archive() {
            t!("Show the archive in File Explorer")
        } else {
            t!("Show in File Explorer")
        };
        vec![
            Entry::pick(open, IconName::ExternalLink, Action::Open).hint_of(Command::Open),
            Entry::pick(reveal, IconName::FolderSearch, Action::Reveal),
            copy(t!("Copy paths")),
        ]
    };
    rows.into_iter().map(Node::Item).collect()
}

/// What several items add up to: how many folders and files, their size, and the span of their dates.
pub(in crate::components::preview) fn many_totals(many: &Many) -> (String, Option<String>) {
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

/// Which of two files is newer, and which is bigger. The status bar says it too, where it has room for it.
fn how_two_differ(many: &Many) -> Option<SharedString> {
    match many.deck.as_slice() {
        [one, other] if many.files == 2 => difference(one, other),
        _ => None,
    }
}

/// How many they are, under it what they add up to, and how two files differ.
fn totals(many: &Many, t: &theme::Tokens) -> impl IntoElement + use<> {
    let (sub, span) = many_totals(many);
    let title: SharedString = plural(many.count, "selected item").into();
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
        }))
        .children(how_two_differ(many).map(|said| {
            div()
                .id("preview-many-differ")
                .role(Role::Status)
                .aria_label(spoken(said.clone()))
                .test_support()
                .pt(space(1.))
                .w_full()
                .text_center()
                .text_size(theme::size::XS)
                .child(said)
        }))
}

impl PreviewPane {
    /// The card.
    pub(super) fn several(
        &self,
        many: &Many,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("preview-many")
            .role(Role::Group)
            .aria_label(t!("Selected items"))
            .test_support()
            .key_context("Preview")
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| {
                this.open_menu(more::inside(this.card.bounds()), Opens::Down, window, cx);
            }))
            .on_aux_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                if event.is_secondary() {
                    this.open_menu(event.position(), Opens::Down, window, cx);
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.card)
            .child(
                column(cx)
                    .p(space(4.))
                    .child(self.deck(many, t, window, cx))
                    .child(totals(many, t))
                    .child(self.buttons(many, cx))
                    // The marks of all of them, on a card of their own under the buttons.
                    .children(self.marks.as_ref().map(|marks| {
                        div()
                            .id("preview-many-marks")
                            .w_full()
                            .rounded(theme::size::RADIUS_LG)
                            .border_1()
                            .border_color(t.stroke)
                            .bg(t.glass)
                            .px(space(2.5))
                            .py(space(1.5))
                            .text_start()
                            .child(marks.clone())
                    })),
            )
            .children(self.menu.as_ref().map(OpenMenu::layer))
            .into_any_element()
    }

    /// The fanned stack of thumbnails of the first few items, and how many more there are.
    fn deck(&self, many: &Many, t: &theme::Tokens, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (side, scale) = (thumb_side(window), window.scale_factor());
        let icon = f32::from(space(ICON).to_pixels(window.rem_size()));
        let thumbs = self.thumbs.read(cx);
        let cards = many.deck.iter().zip(fan(many.deck.len())).enumerate();
        let cards = cards.map(|(i, (entry, &(along, down)))| {
            let from_start = space((DECK.0 - CARD) / 2. + along);
            let look = thumbs.look(entry, side, scale);
            div()
                .id(("preview-deck-card", i))
                .test_support()
                .absolute()
                .map(|card| {
                    if i18n::is_rtl() {
                        card.right(from_start)
                    } else {
                        card.left(from_start)
                    }
                })
                .top(space((DECK.1 - CARD) / 2. + down))
                .size(space(CARD))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.border.opacity(0.8))
                .bg(t.card.alpha(1.))
                .shadow(theme::elevation::raised(cx))
                .child(thumbnail::thumbnail_square(
                    &look,
                    &Face::of(entry, px(if entry.dir { icon } else { side }), cx),
                    side,
                    icon,
                    false,
                    cx,
                ))
        });
        let left_out = many.count - many.deck.len();
        let left_out = (left_out > 0).then(|| {
            div()
                .id("preview-deck-more")
                .test_support()
                .absolute()
                .bottom(px(0.))
                .map(|pill| {
                    if i18n::is_rtl() {
                        pill.left(px(0.))
                    } else {
                        pill.right(px(0.))
                    }
                })
                .px(space(1.5))
                .rounded_full()
                .border_1()
                .border_color(t.border)
                .bg(t.muted)
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child(t!("+{n}", n = format_count(left_out)))
        });
        div()
            .relative()
            .flex_none()
            .w(space(DECK.0))
            .h(space(DECK.1))
            .children(cards)
            .children(left_out)
    }

    /// Compare (for two files), Rename, Zip, and the menu. Where the items can't be changed the first three are off and
    /// say why.
    fn buttons(&self, many: &Many, cx: &Context<Self>) -> impl IntoElement + use<> {
        let why_not = if many.writable {
            many.why_kept.clone()
        } else if many.deck.first().is_some_and(is_on_device) {
            // For translators: the device is a phone, a camera or a player that is plugged in.
            Some(t!("Not for items on the device"))
        } else {
            Some(t!("Not for items in an archive, the Recycle Bin or a closed folder"))
        };
        let button = |id: &'static str, glyph: IconName, name: SharedString| {
            Button::new(id)
                .outline()
                .small()
                .icon(glyph)
                .label(name.clone())
                .accessibility_label(name)
                .disabled(why_not.is_some())
                .when_some(why_not.clone(), Button::tooltip)
        };
        let pair = many
            .two_files()
            .map(|(older, newer)| (into_text(&older.path), into_text(&newer.path)));
        let more = t!("More actions");
        row_start()
            .flex_wrap()
            .justify_center()
            .gap(space(1.5))
            .mt(space(1.))
            .children(pair.map(|(left, right)| {
                button("preview-compare", IconName::GitCompareArrows, t!("Compare"))
                    .on_click(move |_, window, cx| compare_files::open(window, cx, left.clone(), right.clone()))
            }))
            .child(
                button("preview-rename", IconName::PenLine, t!("Rename")).on_click(cx.listener(
                    |this, _, window, cx| {
                        let paths = this.selected_as_text(cx);
                        if !paths.is_empty() {
                            batch_rename::open(window, cx, &paths);
                        }
                    },
                )),
            )
            .child(
                button("preview-zip", IconName::FileArchive, t!("Zip")).on_click(cx.listener(|this, _, _, cx| {
                    let paths = this.selected_as_text(cx);
                    if !paths.is_empty() {
                        this.explorer.update(cx, |explorer, cx| {
                            explorer.compress(paths, CompressFormat::Zip, None, cx).detach();
                        });
                    }
                })),
            )
            .child(
                Button::new("preview-many-more")
                    .outline()
                    .small()
                    .icon(IconName::Ellipsis)
                    .accessibility_label(more.clone())
                    .tooltip(more)
                    .selected(self.menu.is_some())
                    .aria_expanded(self.menu.is_some())
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.open_menu(more::below(event), Opens::DownToStart, window, cx);
                    })),
            )
    }

    /// The paths of what is selected now, as text: renaming several and packing take them so.
    fn selected_as_text(&self, cx: &App) -> Vec<String> {
        let paths = self.explorer.read(cx).selected_paths();
        paths.into_iter().map(into_text).collect()
    }

    /// Opens the menu of the items at `at`, from where it `opens`.
    fn open_menu(&mut self, at: Point<Pixels>, opens: Opens, window: &mut Window, cx: &mut Context<Self>) {
        let super::Shown::Many(many) = &self.shown else { return };
        self.menu = more::open(
            rows(many),
            t!("More actions"),
            at,
            opens,
            window,
            cx,
            |this: &mut Self, action, window, cx| {
                this.menu = None;
                cx.notify();
                if let Some(action) = action {
                    this.act(action, window, cx);
                }
            },
        );
        cx.notify();
    }

    /// Does `action` with what is selected now.
    fn act(&self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Open => self
                .explorer
                .update(cx, |explorer, cx| explorer.open_selection(explorer.active_pane(), cx)),
            Action::Restore => self.explorer.update(cx, |explorer, cx| {
                Explorer::restore_recycled(&selected(explorer), cx).detach();
            }),
            Action::CopyPaths => {
                let entries = selected(self.explorer.read(cx));
                let paths: Vec<String> = entries
                    .into_iter()
                    .map(|entry| into_text(entry.original_path().unwrap_or(entry.path)))
                    .collect();
                clipboard::copy_paths(&paths, window, cx);
            }
            Action::Reveal => self.explorer.update(cx, |explorer, cx| {
                let shown: Vec<PathBuf> = match explorer.archive_of(None) {
                    Some(archive) => vec![archive.outer.clone()],
                    None => explorer.selected_paths(),
                };
                explorer.reveal_in_file_explorer(shown, cx).detach();
            }),
        }
    }
}

/// What the active tab has selected.
fn selected(explorer: &Explorer) -> Vec<FileEntry> {
    explorer.active_tab().map_or_else(Vec::new, |tab| {
        tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
    })
}
