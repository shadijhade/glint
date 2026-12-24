//! What the grid says when a folder shows no tiles: a plain folder, the filter, the Recycle Bin, a search (running,
//! failed, or finding nothing), the Gallery and Recent.
//!
//! The list words the same states in `file_list/states.rs`; its views are private to it, so these are the grid's own
//! copies, worded and ordered the same.

use crate::components::file_list::asks::add_gallery_folder;
use crate::components::file_list::calm::{self, Bare, LeftOut};
use crate::components::file_list::{hidden_everywhere, no_differences_words, nothing_found_hint};
use crate::dialogs::history::where_it_went::WhereItWent;
use crate::explorer::{Alike, Explorer, FindError, NotSearched, TabId, Wider};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::location::Location;
use std::sync::Arc;

/// A special place the tab shows, which has a message of its own when it has nothing in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Plain,
    Gallery,
    Recent,
}

/// What the search box's text was to narrow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Narrowed {
    Folder,
    RecycleBin,
    /// The Gallery or Recent, which have files of many folders.
    ManyFolders,
    /// The results of a search in this place.
    Results(Location),
}

/// A search's run, as far as the grid shows it.
#[derive(Clone, Debug)]
pub(super) struct Search {
    pub query: String,
    pub scope: Location,
    pub running: bool,
    pub error: Option<Arc<FindError>>,
    pub skipped: Vec<NotSearched>,
    /// Whether the lines of files were looked through too, and what they were not of.
    pub lines: bool,
    pub not_inside: Arc<[NotSearched]>,
}

/// Why there is nothing to show.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Empty {
    /// The search failed: why, in the interface's language as the frame is built, and a button to try again.
    SearchFailed {
        query: String,
        scope: Location,
        error: String,
    },
    /// A search is under way and has found nothing yet.
    Searching,
    /// The search found nothing: what it left out, and a button for each way to look wider.
    NothingFound {
        query: String,
        scope: Location,
        skipped: Vec<NotSearched>,
        lines: bool,
        not_inside: Arc<[NotSearched]>,
        show_hidden: bool,
    },
    /// Only what a program's dialog doesn't ask for.
    LeftOut(LeftOut),
    /// The Gallery has no photos or videos.
    Gallery,
    /// Recent has nothing; `off` when Windows is set not to keep recently opened items.
    Recent { off: bool },
    /// The search box's text matches nothing here.
    NoMatch { filter: String, among: Narrowed },
    /// The Recycle Bin has nothing in it.
    BinHasNothing,
    /// Compare panes shows only the differences, and there are none.
    NoDifferences(Alike),
    /// Everything here is hidden, and hidden items aren't shown.
    OnlyHidden,
    /// Nothing in the folder (or archive).
    Folder(Bare),
}

impl Empty {
    /// What a search says when it has nothing to draw, or `None` when its tiles speak for themselves. A failure
    /// speaks over the tiles; the others only when there are none.
    pub(super) fn of_search(search: &Search, rows_empty: bool, show_hidden: bool) -> Option<Empty> {
        if let Some(error) = &search.error {
            Some(Empty::SearchFailed {
                query: search.query.clone(),
                scope: search.scope.clone(),
                error: error.to_string(),
            })
        } else if !rows_empty {
            None
        } else if search.running {
            Some(Empty::Searching)
        } else {
            Some(Empty::NothingFound {
                query: search.query.clone(),
                scope: search.scope.clone(),
                skipped: search.skipped.clone(),
                lines: search.lines,
                not_inside: search.not_inside.clone(),
                show_hidden,
            })
        }
    }

    /// The state for a listing that made no rows, from what the tab shows. `listed` is how many entries the
    /// listing has before hiding and filtering, and `alike` what Compare panes hides as no difference.
    pub(super) fn of(filter: &str, bin: bool, listed: usize, bare: Bare, alike: Alike, place: Place) -> Empty {
        if !filter.is_empty() {
            Empty::NoMatch {
                filter: filter.to_string(),
                among: match place {
                    _ if bin => Narrowed::RecycleBin,
                    Place::Plain => Narrowed::Folder,
                    Place::Gallery | Place::Recent => Narrowed::ManyFolders,
                },
            }
        } else if bin && listed == 0 {
            Empty::BinHasNothing
        } else if place == Place::Gallery && listed == 0 {
            Empty::Gallery
        } else if place == Place::Recent && listed == 0 {
            Empty::Recent { off: false }
        } else if alike.any() {
            Empty::NoDifferences(alike)
        } else if listed > 0 {
            Empty::OnlyHidden
        } else {
            Empty::Folder(bare)
        }
    }
}

/// The centred message. `tab` is the grid's own tab: Search subfolders too searches it, not whichever pane is active.
pub(super) fn view(empty: &Empty, tab: TabId, cx: &App) -> impl IntoElement {
    let t = theme::tokens(cx);
    let centered = col()
        .id("file-grid-empty")
        .role(Role::Status)
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(2.))
        .p(space(6.))
        .text_center()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        // A failed search speaks over tiles it found before it failed: only then does it hide what is under it
        // (elsewhere the sheet's glass shows).
        .when(matches!(empty, Empty::SearchFailed { .. }), |centered| {
            centered.bg(t.background)
        });
    match empty {
        Empty::SearchFailed { query, scope, error } => search_failed(centered, t, tab, query, scope, error),
        Empty::Searching => centered
            .aria_label(t!("Searching…"))
            .test_support()
            .child(
                row_start()
                    .gap(space(2.))
                    .child(Spinner::new().color(t.primary))
                    .child(t!("Searching…")),
            )
            .into_any_element(),
        Empty::NothingFound {
            query,
            scope,
            skipped,
            lines,
            not_inside,
            show_hidden,
        } => nothing_found(
            centered,
            t,
            tab,
            &Found {
                query,
                scope,
                skipped,
                lines: *lines,
                not_inside,
                show_hidden: *show_hidden,
            },
        ),
        Empty::LeftOut(left_out) => left_out.message(centered, t),
        Empty::Gallery => gallery_empty(centered, t, tab),
        Empty::Recent { off } => recent_empty(centered, t, *off),
        Empty::NoMatch { filter, among } => no_match(centered, t, tab, filter, among),
        Empty::BinHasNothing => centered
            .aria_label(t!("The Recycle Bin is empty"))
            .test_support()
            .child(
                icon(IconName::Trash)
                    .size_8()
                    .text_color(t.muted_foreground.opacity(0.6)),
            )
            .child(strong(t, t!("The Recycle Bin is empty")))
            .child(note(t!(
                "What you delete waits here, to be restored or deleted for good."
            )))
            .into_any_element(),
        Empty::NoDifferences(alike) => no_differences(centered, t, *alike),
        Empty::OnlyHidden => centered
            .aria_label(t!("This folder only has hidden items."))
            .test_support()
            .child(faded(t, IconName::EyeOff))
            .child(strong(t, t!("This folder only has hidden items.")))
            .child(
                Button::new("file-grid-show-hidden")
                    .outline()
                    .small()
                    .label(t!("Show hidden items"))
                    .on_click(|_, _, cx| state::update(cx, |settings| settings.show_hidden = true)),
            )
            .into_any_element(),
        Empty::Folder(bare) => bare.message(centered, t, cx),
    }
}

/// The centred message's box.
type Centered = Stateful<Div>;

/// What a search that found nothing says it did.
struct Found<'a> {
    query: &'a str,
    scope: &'a Location,
    skipped: &'a [NotSearched],
    lines: bool,
    not_inside: &'a [NotSearched],
    show_hidden: bool,
}

/// A line of the list's own look (`file_list::calm`): one picture, one line, one action, centred.
fn strong(t: &theme::Tokens, text: SharedString) -> impl IntoElement {
    calm::title(t, text)
}

fn faded(t: &theme::Tokens, name: IconName) -> impl IntoElement {
    calm::faded(t, name)
}

fn note(text: SharedString) -> Div {
    div().text_size(theme::size::XS).child(text)
}

/// The search failed: why, and a button to try again.
fn search_failed(
    centered: Centered,
    t: &theme::Tokens,
    tab: TabId,
    query: &str,
    scope: &Location,
    error: &str,
) -> AnyElement {
    let heading = t!("The search failed");
    let (query, scope) = (query.to_owned(), scope.to_owned());
    centered
        .tells(Role::Alert, heading.clone())
        .aria_description(error.to_owned())
        .test_support()
        .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
        .child(strong(t, heading))
        .child(div().max_w_full().text_size(theme::size::XS).child(error.to_owned()))
        .child(
            Button::new("file-grid-search-try-again")
                .outline()
                .small()
                .icon(IconName::RotateCw)
                .label(t!("Try again"))
                .on_click(move |_, _, cx| search_again(tab, &query, Wider::in_scope(scope.clone()), cx)),
        )
        .into_any_element()
}

/// The search found nothing: what it left out, and a button for each way to look wider.
fn nothing_found(centered: Centered, t: &theme::Tokens, tab: TabId, found: &Found) -> AnyElement {
    let Found {
        query,
        scope,
        skipped,
        lines,
        not_inside,
        show_hidden,
    } = *found;
    // No words: the flat view of a folder with no files in it.
    let flat = query.is_empty();
    let heading = if flat {
        t!("No files in this folder or its subfolders")
    } else if lines {
        t!("No name and no line matches “{query}”", query = query.to_owned())
    } else {
        t!("Nothing named like “{query}”", query = query.to_owned())
    };
    let hint = nothing_found_hint(skipped, not_inside, show_hidden, flat);
    let hidden = (!show_hidden).then(|| {
        let (scope, query) = (scope.to_owned(), query.to_owned());
        Button::new("file-grid-search-hidden")
            .outline()
            .small()
            .icon(IconName::Eye)
            .label(t!("Show hidden items"))
            .tooltip(hidden_everywhere())
            .on_click(move |_, _, cx| {
                state::update(cx, |settings| settings.show_hidden = true);
                search_again(tab, &query, Wider::in_scope(scope.clone()), cx);
            })
    });
    let skipping = (!skipped.is_empty() || !not_inside.is_empty()).then(|| {
        let (scope, query) = (scope.to_owned(), query.to_owned());
        Button::new("file-grid-search-skipped")
            .outline()
            .small()
            .icon(IconName::FolderSearch)
            .label(t!("Search skipped folders too"))
            .on_click(move |_, _, cx| {
                search_again(tab, &query, Wider::in_scope(scope.clone()).skipping_nothing(), cx);
            })
    });
    let every_drive = (!scope.is_this_pc() && !flat).then(|| {
        let query = query.to_owned();
        Button::new("file-grid-search-every-drive")
            .outline()
            .small()
            .icon(IconName::HardDrive)
            .label(t!("Search every drive"))
            .on_click(move |_, _, cx| {
                search_again(
                    tab,
                    &query,
                    Wider::in_scope(Location::Place(glint_model::location::Place::ThisPc)),
                    cx,
                );
            })
    });
    centered
        .aria_label(heading.clone())
        .test_support()
        .child(div().flex_1())
        .child(faded(t, IconName::SearchX))
        .child(strong(t, heading))
        .child(div().max_w(rems(24.)).child(hint))
        .child(
            row_start()
                .flex_wrap()
                .justify_center()
                .gap(space(2.))
                .children(hidden)
                .children(skipping)
                .children(every_drive),
        )
        .child(WhereItWent::of(query, scope))
        .into_any_element()
}

/// The Gallery has no photos or videos.
fn gallery_empty(centered: Centered, t: &theme::Tokens, tab: TabId) -> AnyElement {
    let heading = t!("No photos or videos here yet");
    centered
        .aria_label(heading.clone())
        .test_support()
        .child(
            icon(IconName::Images)
                .size_8()
                .text_color(t.muted_foreground.opacity(0.6)),
        )
        .child(strong(t, heading))
        .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(t!(
            "The gallery shows what's in Pictures and Videos, and in the folders you add to it, with everything below them."
        )))
        .child(
            Button::new("file-grid-gallery-add-folder")
                .outline()
                .small()
                .icon(IconName::FolderPlus)
                .label(t!("Add a folder"))
                .on_click(move |_, window, cx| add_gallery_folder(tab, window, cx)),
        ).into_any_element()
}

/// Recent has nothing; `off` when Windows is set not to keep recently opened items.
fn recent_empty(centered: Centered, t: &theme::Tokens, off: bool) -> AnyElement {
    let heading = if off {
        t!("Windows doesn't keep recently opened items")
    } else {
        t!("Nothing opened lately")
    };
    let note = if off {
        t!(
            "It's set not to, in Settings → Personalization → Start: Show recently opened items in Start, Jump Lists and File Explorer. Turned on, the files you open in any app come here."
        )
    } else {
        t!(
            "The files and folders you open, here or in any app, come here, newest first. What is on a network drive isn't listed."
        )
    };
    centered
        .aria_label(heading.clone())
        .test_support()
        .child(
            icon(IconName::Clock)
                .size_8()
                .text_color(t.muted_foreground.opacity(0.6)),
        )
        .child(strong(t, heading))
        .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(note))
        .into_any_element()
}

/// The search box's text matches nothing here, and a button that searches for it.
fn no_match(centered: Centered, t: &theme::Tokens, tab: TabId, filter: &str, among: &Narrowed) -> AnyElement {
    let within = |place: SharedString| t!("Nothing in {place} matches “{filter}”.", place = place, filter = filter);
    let here = || t!("Nothing here matches “{filter}”.", filter = filter);
    let (heading, search) = match among {
        Narrowed::RecycleBin => (within(t!("the Recycle Bin")), None),
        Narrowed::Folder => (
            within(t!("this folder")),
            Some((t!("Search subfolders too"), Wider::default())),
        ),
        Narrowed::ManyFolders => (here(), None),
        Narrowed::Results(scope) => (here(), Some((t!("Search"), Wider::in_scope(scope.clone())))),
    };
    centered
        .aria_label(heading.clone())
        .test_support()
        .child(faded(t, IconName::SearchX))
        .child(strong(t, heading))
        .children(search.map(|(label, wider)| {
            let query = filter.to_owned();
            Button::new("file-grid-search-subfolders")
                .outline()
                .small()
                .icon(IconName::Search)
                .label(label)
                .on_click(move |_, _, cx| search_again(tab, &query, wider.clone(), cx))
        }))
        .into_any_element()
}

/// Compare panes shows only the differences, and there are none.
fn no_differences(centered: Centered, t: &theme::Tokens, alike: Alike) -> AnyElement {
    let (heading, line) = no_differences_words(alike);
    centered
        .aria_label(heading.clone())
        .aria_description(line.clone())
        .test_support()
        .child(icon(IconName::GitCompareArrows).size_6().text_color(t.success))
        .child(strong(t, heading))
        .child(div().child(line))
        .child(
            Button::new("file-grid-show-identical")
                .outline()
                .small()
                .label(t!("Show identical items"))
                .on_click(|_, _, cx| {
                    if let Some(explorer) = crate::explorer::try_explorer(cx) {
                        explorer.update(cx, Explorer::toggle_diff_only);
                    }
                }),
        )
        .into_any_element()
}

/// A search again in `tab`, wider than Settings say if `wider` says so.
fn search_again(tab: TabId, query: &str, wider: Wider, cx: &mut App) {
    // A search with no words is the flat view of the folder.
    let wider = Wider {
        flat: query.is_empty(),
        ..wider
    };
    if let Some(explorer) = crate::explorer::try_explorer(cx) {
        explorer.update(cx, |explorer, cx| explorer.run_find_in(tab, query, &wider, cx).detach());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_follows_what_the_tab_shows() {
        let none = Alike::default();
        assert_eq!(
            Empty::of("zz", false, 5, Bare::Plain, none, Place::Plain),
            Empty::NoMatch {
                filter: "zz".into(),
                among: Narrowed::Folder
            }
        );
        assert_eq!(
            Empty::of("", true, 0, Bare::ReadOnly, none, Place::Plain),
            Empty::BinHasNothing
        );
        assert_eq!(
            Empty::of("", false, 3, Bare::Plain, none, Place::Plain),
            Empty::OnlyHidden
        );
        assert_eq!(
            Empty::of("", false, 0, Bare::Archive, none, Place::Plain),
            Empty::Folder(Bare::Archive)
        );
        // A bin with things in it whose rows are all hidden or filtered isn't "empty".
        assert_eq!(
            Empty::of("", true, 2, Bare::ReadOnly, none, Place::Plain),
            Empty::OnlyHidden
        );
        // Only the differences shown, and none: the identical ones are what the folder has (hidden ones too).
        let four = Alike { same: 4, ..none };
        assert_eq!(
            Empty::of("", false, 4, Bare::Plain, four, Place::Plain),
            Empty::NoDifferences(four)
        );
        assert_eq!(
            Empty::of("zz", false, 4, Bare::Plain, four, Place::Plain),
            Empty::NoMatch {
                filter: "zz".into(),
                among: Narrowed::Folder
            }
        );
        // The Gallery and Recent have messages of their own when nothing is listed; a listing with only hidden
        // items is something else.
        assert_eq!(
            Empty::of("", false, 0, Bare::ReadOnly, none, Place::Gallery),
            Empty::Gallery
        );
        assert_eq!(
            Empty::of("", false, 0, Bare::ReadOnly, none, Place::Recent),
            Empty::Recent { off: false }
        );
        assert_eq!(
            Empty::of("", false, 2, Bare::ReadOnly, none, Place::Gallery),
            Empty::OnlyHidden
        );
    }

    /// A search's run; `fd_said` is what fd said when it failed.
    fn search(running: bool, fd_said: Option<&str>) -> Search {
        Search {
            query: "invoice".into(),
            scope: Location::from_path("C:\\Work"),
            running,
            error: fd_said.map(|said| Arc::new(FindError::Find(glint_core::find::Error::Fd(said.into())))),
            skipped: vec![NotSearched::Named("node_modules".into())],
            lines: true,
            not_inside: [NotSearched::GitIgnored].into(),
        }
    }

    #[test]
    fn a_search_speaks_when_it_failed_is_running_or_found_nothing() {
        // A failure speaks even over tiles; the rest only when there are none.
        assert!(matches!(
            Empty::of_search(&search(false, Some("fd is missing")), false, false),
            Some(Empty::SearchFailed { .. })
        ));
        assert_eq!(
            Empty::of_search(&search(true, None), true, false),
            Some(Empty::Searching)
        );
        assert_eq!(Empty::of_search(&search(true, None), false, false), None);
        assert_eq!(Empty::of_search(&search(false, None), false, false), None);
        assert_eq!(
            Empty::of_search(&search(false, None), true, true),
            Some(Empty::NothingFound {
                query: "invoice".into(),
                scope: Location::from_path("C:\\Work"),
                skipped: vec![NotSearched::Named("node_modules".into())],
                lines: true,
                not_inside: [NotSearched::GitIgnored].into(),
                show_hidden: true
            })
        );
    }
}

#[cfg(test)]
#[path = "empty_tests.rs"]
mod empty_tests;
