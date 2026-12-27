//! What the list says when it has no rows to draw: loading, errors, folders Windows keeps closed, empty folders.

use super::{FileList, FileListEvent, FindInfo, Source, TabView};
use crate::components::command_bar::keyed;
use crate::dialogs::history::where_it_went::WhereItWent;
use crate::explorer::{Alike, Explorer, FindError, LoadState, NotSearched, TabId, Wider};
use crate::kit::prelude::*;
use crate::theme::Tokens;
use crate::{actions, i18n, state, t, theme};
use glint_core::remote::smb::Trouble;
use glint_model::format::{plural, plural_sentence};
use glint_model::location::{Location, Place};
use glint_model::paths::{base_name, server_alone};
use std::time::{Duration, Instant};

use super::asks::{add_gallery_folder, recent_is_off};
use super::calm::{LeftOut, after_a_beat, centered, faded, title};

impl FileList {
    /// The message over the list when there is nothing to list, or None when the rows speak for themselves.
    pub(super) fn state_view(view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(find) = &view.find {
            if let Some(error) = &find.error {
                return Some(Self::search_failed(view, find, error, t, cx));
            }
            if find.running && view.rows.is_empty() {
                return Some(Self::busy(t, t!("Searching…"), "file-list-searching", cx));
            }
            if let Some(left_out) = view.left_out {
                return Some(Self::left_out_view(left_out, t));
            }
            if !view.rows.is_empty() {
                return None;
            }
            return Some(if find.narrowed {
                Self::no_match_view(view, t, cx)
            } else {
                Self::nothing_found(view, find, t, cx)
            });
        }
        if let Some(no_access) = view.no_access.filter(|_| !view.listing.shown) {
            return Some(Self::no_access_view(view, no_access, t, cx));
        }
        if view.listing.shown {
            if !view.rows.is_empty() {
                return None;
            }
            return Some(match view.left_out {
                Some(left_out) => Self::left_out_view(left_out, t),
                None => Self::empty_view(view, t, cx),
            });
        }
        Self::load_view(view, t, cx)
    }

    /// Only what a program's dialog doesn't ask for.
    fn left_out_view(left_out: LeftOut, t: &Tokens) -> AnyElement {
        left_out.message(centered(t, "file-list-left-out"), t)
    }

    /// The search failed: why, in the interface's language, and a button to try again.
    fn search_failed(
        view: &TabView,
        find: &FindInfo,
        error: &FindError,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (tab, query, scope, flat) = (view.id, find.query.clone(), find.scope.clone(), find.flat);
        centered(t, "file-list-search-failed")
            .tells(Role::Alert, t!("The search failed"))
            .child(icon(IconName::TriangleAlert).size(rems(1.5)).text_color(t.destructive))
            .child(title(t, t!("The search failed")))
            .child(
                div()
                    .max_w_full()
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XS)
                    .child(error.to_string()),
            )
            .child(
                Button::new("file-list-search-try-again")
                    .outline()
                    .small()
                    .icon(IconName::RotateCw)
                    .label(t!("Try again"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.search_again(
                            tab,
                            &query,
                            &Wider {
                                flat,
                                ..Wider::in_scope(scope.clone())
                            },
                            cx,
                        );
                    })),
            )
            .test_support()
            .into_any_element()
    }

    /// A search that found nothing: what it left out, and a button for each way to look wider.
    fn nothing_found(view: &TabView, find: &FindInfo, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (tab, query, scope, flat) = (view.id, find.query.clone(), find.scope.clone(), find.flat);
        let hint = nothing_found_hint(&find.skipped, &find.inside.skipped, view.show_hidden, flat);
        // Where the files' contents were searched too, neither a name nor a line matched. A search inside the files
        // that failed looked for no line, and the bar over the pane says why.
        let nothing = if flat {
            t!("No files in this folder or its subfolders")
        } else if find.inside.lines {
            t!("No name and no line matches “{query}”", query = find.query)
        } else {
            t!("Nothing named like “{query}”", query = find.query)
        };
        centered(t, "file-list-nothing-found")
            .role(Role::Status)
            .aria_label(nothing.clone())
            .child(div().flex_1())
            .child(faded(t, IconName::SearchX))
            .child(title(t, nothing))
            .child(div().max_w(rems(24.)).child(hint))
            .child(
                row_start()
                    .flex_wrap()
                    .justify_center()
                    .gap(space(2.))
                    .children((!view.show_hidden).then(|| {
                        let scope = scope.clone();
                        let query = query.clone();
                        Button::new("file-list-search-hidden")
                            .outline()
                            .small()
                            .icon(IconName::Eye)
                            .label(t!("Show hidden items"))
                            .tooltip(hidden_everywhere())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                state::update(cx, |settings| settings.show_hidden = true);
                                this.search_again(
                                    tab,
                                    &query,
                                    &Wider {
                                        flat,
                                        ..Wider::in_scope(scope.clone())
                                    },
                                    cx,
                                );
                            }))
                    }))
                    .children((!find.skipped.is_empty() || !find.inside.skipped.is_empty()).then(|| {
                        let scope = scope.clone();
                        let query = query.clone();
                        Button::new("file-list-search-skipped")
                            .outline()
                            .small()
                            .icon(IconName::FolderSearch)
                            .label(t!("Search skipped folders too"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let wider = Wider {
                                    flat,
                                    ..Wider::in_scope(scope.clone())
                                }
                                .skipping_nothing();
                                this.search_again(tab, &query, &wider, cx);
                            }))
                    }))
                    .children((!scope.is_this_pc() && !flat).then(|| {
                        let query = query.clone();
                        Button::new("file-list-search-every-drive")
                            .outline()
                            .small()
                            .icon(IconName::HardDrive)
                            .label(t!("Search every drive"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let every_drive = Wider::in_scope(Location::Place(Place::ThisPc));
                                this.search_again(tab, &query, &every_drive, cx);
                            }))
                    })),
            )
            .child(WhereItWent::of(&query, &scope))
            .test_support()
            .into_any_element()
    }

    /// What a folder not listed yet says: why it failed to open, or that it is being read.
    fn load_view(view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &view.load {
            LoadState::Failed(message) => {
                // The tab keeps the folder it showed before, not the one that failed, so the heading can't name it.
                let heading = t!("Can't open this folder");
                Some(
                    centered(t, "file-list-failed")
                        .tells(Role::Alert, heading.clone())
                        .aria_description(message.clone())
                        .child(icon(IconName::TriangleAlert).size(rems(1.5)).text_color(t.destructive))
                        .child(title(t, heading))
                        .child(div().max_w(rems(24.)).child(message.clone()))
                        .test_support()
                        .into_any_element(),
                )
            }
            // Nothing listed yet: the thin bar at the top says a folder is being read.
            LoadState::Idle | LoadState::Loading | LoadState::NoAccess(_) | LoadState::Ready(_) => {
                (view.listing.loading || matches!(view.load, LoadState::Loading))
                    .then(|| Self::busy(t, t!("Loading…"), "file-list-loading", cx))
            }
        }
    }

    /// A search again in `tab`, wider than Settings say if `wider` says so.
    fn search_again(&mut self, tab: TabId, query: &str, wider: &Wider, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.run_find_in(tab, query, wider, cx).detach());
    }

    /// A spinner and a word (`Searching…`).
    fn busy(t: &Tokens, text: SharedString, id: &'static str, cx: &App) -> AnyElement {
        // A folder that opens in a blink never shows it: it comes in after a beat, so there is no spinner flash
        // between two folders.
        let message = centered(t, id)
            .role(Role::Status)
            .aria_label(text.clone())
            .child(
                row_start()
                    .gap(space(2.))
                    .child(Spinner::new().color(t.primary))
                    .child(text),
            )
            .test_support();
        after_a_beat(id, message, cx.reduce_motion())
    }

    /// An empty folder, an empty Recycle Bin, a filter that matches nothing, a folder of only hidden items.
    fn empty_view(view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        if !view.filter.is_empty() {
            return Self::no_match_view(view, t, cx);
        }
        if view.source.recycled() && view.entries == 0 {
            return centered(t, "file-list-bin-empty")
                .role(Role::Status)
                .aria_label(t!("The Recycle Bin is empty"))
                .child(faded(t, IconName::Trash))
                .child(title(t, t!("The Recycle Bin is empty")))
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .child(t!("What you delete waits here, to be restored or deleted for good.")),
                )
                .test_support()
                .into_any_element();
        }
        if view.source == Source::Gallery && view.entries == 0 {
            return Self::gallery_empty_view(view, t);
        }
        if view.source == Source::Recent && view.entries == 0 {
            return Self::recent_empty_view(t, cx);
        }
        if let Some(alike) = view
            .diffs
            .as_ref()
            .filter(|diffs| diffs.only)
            .map(|diffs| diffs.comparison.alike())
            .filter(|alike| alike.any())
        {
            return Self::no_differences_view(alike, t, cx);
        }
        if view.entries > 0 {
            return centered(t, "file-list-only-hidden")
                .role(Role::Status)
                .aria_label(t!("This folder only has hidden items."))
                .child(faded(t, IconName::EyeOff))
                .child(title(t, t!("This folder only has hidden items.")))
                .child(
                    Button::new("file-list-show-hidden")
                        .outline()
                        .small()
                        .label(t!("Show hidden items"))
                        .on_click(cx.listener(|_, _, _, cx| {
                            state::update(cx, |settings| settings.show_hidden = true);
                        })),
                )
                .test_support()
                .into_any_element();
        }
        view.bare.message(centered(t, "file-list-empty"), t, cx)
    }

    /// A filter that matches nothing here, and a button that searches for it.
    fn no_match_view(view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        // For translators: said of a search's results, the Gallery and the recently opened files, when none of them has the
        // words typed.
        let here = || t!("Nothing here matches “{filter}”.", filter = view.filter);
        let (text, search) = match (&view.find, view.source) {
            (Some(find), _) => (here(), Some((t!("Search"), Wider::in_scope(find.scope.clone())))),
            (None, Source::Folder) => (
                t!("Nothing in this folder matches “{filter}”.", filter = view.filter),
                Some((t!("Search subfolders too"), Wider::default())),
            ),
            (None, Source::RecycleBin) => (
                t!("Nothing in the Recycle Bin matches “{filter}”.", filter = view.filter),
                None,
            ),
            (None, _) => (here(), None),
        };
        let (query, tab) = (view.filter.clone(), view.id);
        centered(t, "file-list-no-match")
            .role(Role::Status)
            .aria_label(text.clone())
            .child(faded(t, IconName::SearchX))
            .child(title(t, text))
            .children(search.map(|(label, wider)| {
                Button::new("file-list-search-subfolders")
                    .outline()
                    .small()
                    .icon(IconName::Search)
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.search_again(tab, &query, &wider, cx);
                    }))
            }))
            .test_support()
            .into_any_element()
    }

    /// The Gallery has no photos or videos.
    fn gallery_empty_view(view: &TabView, t: &Tokens) -> AnyElement {
        let tab = view.id;
        centered(t, "file-list-gallery-empty")
            .role(Role::Status)
            .aria_label(t!("No photos or videos here yet"))
            .child(faded(t, IconName::Images))
            .child(title(t, t!("No photos or videos here yet")))
            .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(t!(
                "The gallery shows what's in Pictures and Videos, and in the folders you add to it, with everything below them."
            )))
            .child(
                Button::new("file-list-gallery-add-folder")
                    .outline()
                    .small()
                    .icon(IconName::FolderPlus)
                    .label(t!("Add a folder"))
                    .on_click(move |_, window, cx| add_gallery_folder(tab, window, cx)),
            )
            .test_support()
            .into_any_element()
    }

    /// Recent has nothing; Windows may be set not to keep recently opened items.
    fn recent_empty_view(t: &Tokens, cx: &mut App) -> AnyElement {
        let off = recent_is_off(cx);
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
        centered(t, "file-list-recent-empty")
            .role(Role::Status)
            .aria_label(heading.clone())
            .child(faded(t, IconName::Clock))
            .child(title(t, heading))
            .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(note))
            .test_support()
            .into_any_element()
    }

    /// Compare panes shows only the differences, and there are none.
    fn no_differences_view(alike: Alike, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (heading, note) = no_differences_words(alike);
        centered(t, "file-list-no-differences")
            .role(Role::Status)
            .aria_label(heading.clone())
            .aria_description(note.clone())
            .child(icon(IconName::GitCompareArrows).size(rems(1.5)).text_color(t.success))
            .child(title(t, heading))
            .child(div().child(note))
            .child(
                Button::new("file-list-show-identical")
                    .outline()
                    .small()
                    .label(t!("Show identical items"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.explorer.update(cx, Explorer::toggle_diff_only);
                    })),
            )
            .test_support()
            .into_any_element()
    }

    /// A folder Windows keeps this account out of: why, and what can be done.
    fn no_access_view(
        view: &TabView,
        info: crate::explorer::NoAccess,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = view.path.base_name().into_owned();
        let open_in_explorer = {
            let folder = view.path.clone();
            Button::new("file-list-open-in-file-explorer")
                .outline()
                .small()
                .icon(IconName::FolderSearch)
                .label(t!("Open in File Explorer"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(FileListEvent::OpenInFileExplorer { folder: folder.clone() });
                }))
        };
        let properties = {
            let location = view.path.clone();
            Button::new("file-list-properties")
                .outline()
                .small()
                .icon(IconName::Info)
                .label(t!("Properties"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(FileListEvent::ShowProperties {
                        path: location.to_path_buf(),
                    });
                }))
        };
        if let Some(trouble) = info.share {
            return Self::share_view(view, trouble, t, cx);
        }
        let mut heading = t!("You don't have permission to open “{name}”", name = name);
        let text: SharedString;
        let mut actions: Vec<AnyElement> = Vec::new();
        if info.remote {
            text = t!(
                "It's on another computer, which decides who may open it. File Explorer can ask for a different user name and password."
            );
            actions.push(open_in_explorer.into_any_element());
        } else if info.refused {
            heading = t!("Windows keeps “{name}” to itself", name = name);
            text = t!(
                "Even administrators may not open it without taking it over, which can stop Windows, or the apps it holds, from working."
            );
            actions.push(properties.into_any_element());
        } else if info.still_denied {
            heading = t!("“{name}” still won't open", name = name);
            text = t!(
                "Your account may open it now, but a rule in its permissions keeps you out. Its Properties show who may open it, on the Security tab."
            );
            actions.push(properties.into_any_element());
        } else {
            text = t!(
                "Glint can give your account permission to open it and everything in it, as File Explorer's Continue button does. Windows asks for administrator approval."
            );
            actions.push(
                Button::new("file-list-get-access")
                    .small()
                    .icon(IconName::ShieldCheck)
                    .label(t!("Get access"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.explorer
                            .update(cx, |explorer, cx| explorer.get_access(None, cx).detach());
                    }))
                    .into_any_element(),
            );
            actions.push(open_in_explorer.into_any_element());
        }
        centered(t, "file-list-no-access")
            .role(Role::Group)
            .aria_label(heading.clone())
            .child(faded(t, IconName::FolderLock))
            .child(title(t, heading))
            .child(div().max_w(rems(24.)).child(text))
            .child(
                row_start()
                    .mt(space(1.))
                    .flex_wrap()
                    .justify_center()
                    .gap(space(2.))
                    .children(actions),
            )
            .test_support()
            .into_any_element()
    }

    /// A Windows share Windows won't open, for a reason Glint can help with (glint-core's remote/smb.rs): why, in
    /// words for this Windows, and what fits: signing in right here, or waking its server.
    fn share_view(view: &TabView, trouble: Trouble, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        // A share is named, and signed in to, by its text.
        let path = view.path.text().into_owned();
        let (server, share) = share_names(&path);
        let buttons = ShareButtons {
            path,
            folder: view.path.clone(),
            tab: view.id,
        };
        let ShareStory {
            icon_name,
            heading,
            text,
            actions,
        } = Self::share_story(trouble, &server, &share, &buttons, cx);
        centered(t, "file-list-share")
            .role(Role::Group)
            .aria_label(heading.clone())
            .aria_description(text.clone())
            .child(faded(t, icon_name))
            .child(title(t, heading))
            .child(div().max_w(rems(26.)).child(text))
            .child(
                row_start()
                    .mt(space(1.))
                    .flex_wrap()
                    .justify_center()
                    .gap(space(2.))
                    .children(actions),
            )
            .test_support()
            .into_any_element()
    }

    /// What a share's page says of `trouble`, and the buttons that fit.
    fn share_story(
        trouble: Trouble,
        server: &str,
        share: &str,
        buttons: &ShareButtons,
        cx: &mut Context<Self>,
    ) -> ShareStory {
        let (icon_name, heading, text, actions) = match trouble {
            Trouble::SignIn | Trouble::NoPassword => (
                IconName::KeyRound,
                t!("Sign in to {server}", server = server),
                sign_in_words(trouble, server, share, server_alone(&buttons.path).is_some()),
                vec![buttons.sign_in(t!("Sign in…"), true, cx), buttons.open_in_explorer(cx)],
            ),
            Trouble::WrongPassword => (
                IconName::KeyRound,
                t!("{server} didn't take the password", server = server),
                t!(
                    "The user name and password Glint keeps for “{share}” didn't work. If they changed on {server}, type the new ones.",
                    server = server,
                    share = share
                ),
                vec![buttons.sign_in(t!("Sign in again…"), true, cx)],
            ),
            Trouble::NotAllowed => (
                IconName::FolderLock,
                t!("You don't have permission to open “{name}”", name = share),
                t!(
                    "{server} knows this account but doesn't let it in here. Another account may be.",
                    server = server
                ),
                vec![
                    buttons.sign_in(t!("Sign in as someone else…"), true, cx),
                    buttons.open_in_explorer(cx),
                ],
            ),
            Trouble::Locked => (
                IconName::Lock,
                t!("{server} locked the account", server = server),
                t!(
                    "Too many wrong passwords. It unlocks after a while, or when someone unlocks it on {server}.",
                    server = server
                ),
                vec![buttons.sign_in(t!("Sign in…"), false, cx), buttons.try_again(cx)],
            ),
            Trouble::Disabled => (
                IconName::Lock,
                t!("The account is turned off on {server}", server = server),
                t!(
                    "Someone who looks after {server} can turn it back on, or you can sign in with another account.",
                    server = server
                ),
                vec![buttons.sign_in(t!("Sign in…"), true, cx)],
            ),
            Trouble::Expired => (
                IconName::Lock,
                t!("The account's password has expired"),
                t!(
                    "Set a new password on {server}, then sign in here with it.",
                    server = server
                ),
                vec![buttons.sign_in(t!("Sign in…"), true, cx)],
            ),
            Trouble::OtherAccount => (
                IconName::User,
                t!("Windows is signed in to {server} as someone else", server = server),
                t!(
                    "Windows lets this PC use one account per server, and File Explorer or a mapped drive already uses another one there. Sign out there and try again."
                ),
                vec![buttons.try_again(cx)],
            ),
            Trouble::GuestOnly => (
                IconName::User,
                t!("Windows won't sign in to {server} as a guest", server = server),
                guest_only_words(server),
                vec![buttons.sign_in(t!("Sign in with an account…"), false, cx)],
            ),
            Trouble::Unsigned => (
                IconName::ShieldCheck,
                t!("Windows won't sign in to {server}", server = server),
                t!(
                    "{server} doesn't sign what it sends, which Windows 11 24H2 and later require. Turn on SMB signing in {server}'s settings.",
                    server = server
                ),
                vec![buttons.try_again(cx)],
            ),
            Trouble::Asleep { wakeable } => Self::asleep_story(wakeable, server, share, buttons, cx),
            Trouble::PasswordUnreadable => (
                IconName::KeyRound,
                t!("Glint couldn't read the password for “{share}”", share = share),
                t!(
                    "Windows Credential Manager didn't give Glint the password it keeps for {server}, so Glint didn't sign in. Try again, or type the password again.",
                    server = server
                ),
                vec![buttons.sign_in(t!("Sign in again…"), true, cx), buttons.try_again(cx)],
            ),
        };
        ShareStory {
            icon_name,
            heading,
            text,
            actions,
        }
    }

    /// A share whose server isn't answering: it may be woken, if it can be.
    fn asleep_story(
        wakeable: bool,
        server: &str,
        share: &str,
        buttons: &ShareButtons,
        cx: &mut Context<Self>,
    ) -> StoryParts {
        let waking = Waking::since(server, cx).is_some_and(|at| at.elapsed() < WAKING_FOR);
        let mut actions = Vec::new();
        if wakeable && waking {
            actions.push(
                Button::new("file-list-share-wake")
                    .small()
                    .loading(true)
                    .label(t!("Waking {server}…", server = server))
                    .into_any_element(),
            );
        } else if wakeable {
            let (path, woken) = (buttons.path.clone(), server.to_owned());
            actions.push(
                Button::new("file-list-share-wake")
                    .small()
                    .icon(IconName::Power)
                    .label(t!("Wake {server}", server = server))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        Waking::start(&woken, cx);
                        cx.emit(FileListEvent::WakeServer { path: path.clone() });
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        actions.push(buttons.try_again(cx));
        (
            IconName::Moon,
            t!("{server} isn't answering", server = server),
            if server_alone(&buttons.path).is_some() {
                t!("It may be asleep, switched off, or on another network. What it shares shows as soon as it answers.")
            } else {
                t!(
                    "It may be asleep, switched off, or on another network. “{share}” opens as soon as {server} answers.",
                    server = server,
                    share = share
                )
            },
            actions,
        )
    }
}

/// What a share's page says: its picture, words and buttons.
struct ShareStory {
    icon_name: IconName,
    heading: SharedString,
    text: SharedString,
    actions: Vec<AnyElement>,
}

/// The parts of a share's story, before they are put together.
type StoryParts = (IconName, SharedString, SharedString, Vec<AnyElement>);

/// The buttons a share's page offers.
struct ShareButtons {
    /// The share as text, which its connection dialog and its server are named by.
    path: String,
    /// The share, for File Explorer.
    folder: Location,
    tab: TabId,
}

impl ShareButtons {
    fn sign_in(&self, label: SharedString, primary: bool, cx: &mut Context<FileList>) -> AnyElement {
        let path = self.path.clone();
        Button::new("file-list-share-sign-in")
            .small()
            .when(!primary, Button::outline)
            .icon(IconName::KeyRound)
            .label(label)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(FileListEvent::SignInToShare { path: path.clone() });
            }))
            .into_any_element()
    }

    fn open_in_explorer(&self, cx: &mut Context<FileList>) -> AnyElement {
        let folder = self.folder.clone();
        Button::new("file-list-open-in-file-explorer")
            .outline()
            .small()
            .icon(IconName::FolderSearch)
            .label(t!("Open in File Explorer"))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(FileListEvent::OpenInFileExplorer { folder: folder.clone() });
            }))
            .into_any_element()
    }

    fn try_again(&self, cx: &mut Context<FileList>) -> AnyElement {
        let tab = self.tab;
        Button::new("file-list-share-try-again")
            .outline()
            .small()
            .icon(IconName::RotateCw)
            .label(t!("Try again"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.explorer.update(cx, |e, cx| e.reload(Some(tab), cx).detach());
            }))
            .into_any_element()
    }
}

/// What signing in to `share`, or to `server` on its own for everything it shares, takes, and how long the password is
/// kept. A password that was typed once is asked for again (`NoPassword`) when the settings came from another PC, without
/// it, or a portable copy had it kept until the person signed out of Windows.
fn sign_in_words(trouble: Trouble, server: &str, share: &str, alone: bool) -> SharedString {
    let forgets = glint_core::remote::forgets_passwords();
    if trouble == Trouble::NoPassword && !forgets {
        t!(
            "Glint knows your user name for “{share}”, but no password is kept on this PC. Type it to sign in.",
            share = share
        )
    } else if forgets && alone {
        t!(
            "{server} wants a user name and password. A portable Glint keeps the password until you sign out of Windows, and never in its folder.",
            server = server
        )
    } else if forgets {
        t!(
            "{server} wants a user name and password for “{share}”. A portable Glint keeps the password until you sign out of Windows, and never in its folder.",
            server = server,
            share = share
        )
    } else if alone {
        t!(
            "{server} wants a user name and password. Glint keeps them in Windows Credential Manager and signs in by itself from then on.",
            server = server
        )
    } else {
        t!(
            "{server} wants a user name and password for “{share}”. Glint keeps them in Windows Credential Manager and signs in by itself from then on.",
            server = server,
            share = share
        )
    }
}

/// Why a server that lets in guests only is refused: Windows 11 24H2 and later do, and other editions may.
fn guest_only_words(server: &str) -> SharedString {
    if glint_core::remote::smb::strict_windows() {
        t!(
            "{server} lets in guests only, which Windows 11 24H2 and later refuse to keep this PC safe. Give {server} an account and sign in with it.",
            server = server
        )
    } else {
        t!(
            "{server} lets in guests only, which this edition of Windows refuses to keep this PC safe. Give {server} an account and sign in with it.",
            server = server
        )
    }
}

/// The server and share a share's page names, from its path.
fn share_names(path: &str) -> (String, String) {
    let server = glint_core::remote::smb::server_of(path).to_string();
    let share = glint_core::remote::smb::share_of(path)
        .map(|s| base_name(&s).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| server.clone());
    (server, share)
}

/// What a pane that shows only the differences says when there are none, as its title and under it: that its items match
/// the other pane, or that nobody has compared some folders. The grid says the same.
pub(crate) fn no_differences_words(alike: Alike) -> (SharedString, SharedString) {
    if alike.uncompared > 0 {
        return (t!("No differences found"), not_compared_note(alike).into());
    }
    let note = if alike.same == 1 {
        t!("The item matches the other pane.")
    } else {
        t!("All {items} match the other pane.", items = plural(alike.same, "item"))
    };
    (t!("No differences in this pane"), note)
}

/// Why Compare panes knows nothing of some folders that both panes have, and what finds out where something does.
pub(crate) fn not_compared_note(alike: Alike) -> String {
    let folders = alike.uncompared;
    if alike.left_out {
        return plural_sentence(
            folders,
            // For translators: “Subfolders too” is the option of that name.
            "{n} folder wasn't compared: “Subfolders too” leaves out links and the folders that searches skip.",
            "{n} folders weren't compared: “Subfolders too” leaves out links and the folders that searches skip.",
            &[],
        );
    }
    if alike.out_of_reach {
        return plural_sentence(
            folders,
            // For translators: “Folder sizes” is the command of that name.
            "{n} folder wasn't compared, as its size isn't known here or there. “Folder sizes” measures it.",
            "{n} folders weren't compared, as their sizes aren't known here or there. “Folder sizes” measures them.",
            &[],
        );
    }
    plural_sentence(
        folders,
        // For translators: “Subfolders too” is the option of that name.
        "{n} folder wasn't compared, as its size isn't known here or there. “Subfolders too” looks inside it.",
        "{n} folders weren't compared, as their sizes aren't known here or there. “Subfolders too” looks inside them.",
        &[],
    )
}

/// How much of what a search didn't look inside is told by name: Settings has dozens of kinds of files to begin with.
const NAMES: usize = 4;

/// What a search that found nothing says under its title, in whole sentences: what it left out, what of the rest it
/// didn't look `inside`, that hidden files weren't searched (unless they were) and, for a search by name, that filters
/// work too. The grid says the same.
pub(crate) fn nothing_found_hint(
    skipped: &[NotSearched],
    inside: &[NotSearched],
    show_hidden: bool,
    flat: bool,
) -> String {
    let mut hint = Vec::new();
    if !skipped.is_empty() {
        let names: Vec<SharedString> = skipped.iter().map(not_searched).collect();
        hint.push(t!("Skipped: {names}.", names = i18n::list(&names)));
    }
    if !inside.is_empty() {
        let names: Vec<SharedString> = inside.iter().take(NAMES).map(not_searched).collect();
        let names = i18n::list_with_more(&names, inside.len());
        // For translators: the folders and files whose names were searched, and not what is written in them, in a list
        // such as "what .gitignore files list, dist, build, bin and 40 more".
        hint.push(t!("Not looked inside: {names}.", names = names));
    }
    if !show_hidden {
        hint.push(t!("Hidden files weren't searched."));
    }
    if !flat {
        hint.push(t!("Filters work too: ext:pdf, size:>10mb, dm:7d."));
    }
    i18n::join(&hint, i18n::Separator::Sentence)
}

/// What the button of a search that found nothing says of Show hidden items: it isn't for that search alone. The grid
/// says the same.
pub(crate) fn hidden_everywhere() -> SharedString {
    // For translators: the tip of the button "Show hidden items". {0} is the key that turns it off, such as Ctrl+H.
    keyed(
        "In every folder, until you turn it off again ({0})",
        &[&actions::ToggleHidden],
    )
}

/// One thing a search left out, as the hint lists it: a name or a wildcard as Settings has it, or what .gitignore
/// files list.
fn not_searched(skipped: &NotSearched) -> SharedString {
    match skipped {
        NotSearched::Named(name) => name.clone().into(),
        // For translators: one of the things a search left out, in a list such as "Skipped: node_modules, .git and
        // what .gitignore files list."
        NotSearched::GitIgnored => t!("what .gitignore files list"),
    }
}

/// How long "Waking…" shows after Wake was pressed: a NAS takes a minute or two to come up.
const WAKING_FOR: Duration = Duration::from_secs(120);

/// The servers Wake was pressed for, and when (lower case).
#[derive(Default)]
struct Waking(std::collections::HashMap<String, Instant>);

impl Global for Waking {}

impl Waking {
    fn since(server: &str, cx: &App) -> Option<Instant> {
        cx.try_global::<Waking>()
            .and_then(|w| w.0.get(&server.to_lowercase()).copied())
    }

    fn start(server: &str, cx: &mut App) {
        if !cx.has_global::<Waking>() {
            cx.set_global(Waking::default());
        }
        cx.global_mut::<Waking>()
            .0
            .insert(server.to_lowercase(), Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::{no_differences_words, nothing_found_hint};
    use crate::explorer::{Alike, NotSearched};
    use crate::testing;
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};

    /// The note counts the matching items in the forms the interface's language has for a count, such as Arabic's
    /// for two, and in the user's digit grouping.
    #[test]
    fn no_differences_counts_the_matching_items_in_the_languages_own_forms() {
        let _guard = testing::lock();
        let words = |same, uncompared, left_out| {
            no_differences_words(Alike {
                same,
                uncompared,
                left_out,
                out_of_reach: false,
            })
        };
        let english = |same| speaking(Language::En, || words(same, 0, false).1);
        assert_eq!(english(1), "The item matches the other pane.");
        assert_eq!(english(4), "All 4 items match the other pane.");
        assert_eq!(english(1204), "All 1,204 items match the other pane.");
        let (said, two) = speaking(Language::Ar, || (words(2, 0, true).1, plural(2, "item")));
        assert!(said.contains(&two), "{said}");
        // Bug: folders of the same name were said to match, though nobody knew how much was in them.
        let (title, note) = speaking(Language::En, || words(4, 2, false));
        assert_eq!(title, "No differences found");
        assert!(
            note.starts_with("2 folders weren't compared, as their sizes aren't known"),
            "{note}"
        );
        // Those that "Subfolders too" leaves out aren't said to need it.
        let (_, note) = speaking(Language::En, || words(4, 1, true));
        assert!(
            note.starts_with("1 folder wasn't compared: “Subfolders too” leaves"),
            "{note}"
        );
    }

    #[test]
    fn a_fruitless_search_lists_what_it_skipped_as_one_list_in_the_interfaces_language() {
        let _guard = testing::lock();
        let skipped = ["node_modules", ".git", "target"].map(|name| NotSearched::Named(name.into()));
        let english = speaking(Language::En, || nothing_found_hint(&skipped, &[], false, false));
        assert_eq!(
            english,
            "Skipped: node_modules, .git and target. Hidden files weren't searched. Filters work too: ext:pdf, \
             size:>10mb, dm:7d."
        );
        assert_eq!(speaking(Language::En, || nothing_found_hint(&[], &[], true, true)), "");
        // Chinese joins a list with its own comma and its own "and".
        let chinese = speaking(Language::ZhHans, || nothing_found_hint(&skipped, &[], true, true));
        assert!(chinese.contains("node_modules、.git 和 target"), "{chinese}");
    }

    /// What .gitignore files list is named in the interface's language, among the names Settings has, which stay as
    /// they are. It came from the explorer in English.
    #[test]
    fn what_gitignore_files_list_is_said_in_the_interfaces_language() {
        let _guard = testing::lock();
        let skipped = [NotSearched::Named("node_modules".into()), NotSearched::GitIgnored];
        let english = speaking(Language::En, || nothing_found_hint(&skipped, &[], true, true));
        assert_eq!(english, "Skipped: node_modules and what .gitignore files list.");
        // What only the search inside files left out has a sentence of its own, as its name was searched.
        let mut inside = vec![NotSearched::GitIgnored, NotSearched::Named("packages".into())];
        assert_eq!(
            speaking(Language::En, || nothing_found_hint(&skipped[..1], &inside, true, true)),
            "Skipped: node_modules. Not looked inside: what .gitignore files list and packages."
        );
        // There can be dozens, of which the first few are named.
        inside.extend(["bin", "obj", "*.svg", "*.log"].map(|name| NotSearched::Named(name.into())));
        assert_eq!(
            speaking(Language::En, || nothing_found_hint(&[], &inside, true, true)),
            "Not looked inside: what .gitignore files list, packages, bin, obj and 2 more."
        );
        let pseudo = speaking(Language::Pseudo, || nothing_found_hint(&skipped, &[], true, true));
        assert!(pseudo.contains("node_modules"), "{pseudo}");
        assert!(!pseudo.contains("what .gitignore files list"), "{pseudo}");
    }
}
