//! The menus the chevrons open: the subfolders of the folder before the chevron, the drives and places after "This PC",
//! or the folders the "…" stands for.

use super::completion::{Look, Suggestion};
use super::keys::{self, ListAccept, ListAcceptSame, ListCancel, ListDown, ListFirst, ListLast, ListUp};
use super::look::{icon_of, suggestion_name, tip};
use super::roots::{RootKind, roots};
use super::{AddressBar, CrumbView};
use crate::components::peek_card::{self, PeekHost};
use crate::components::plugin_pages::icon_at;
use crate::explorer::{self, Explorer, Visit};
use crate::kit::prelude::*;
use crate::theme::{self, Region};
use crate::{i18n, state, t};
use glint_model::entries::{FileEntry, is_archive_file, is_hidden};
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use glint_model::text::{fold, is_space};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

/// A menu with more items than this has a box to filter them.
const FILTER_FROM: usize = 8;

/// Most rows a menu shows before it scrolls.
const MOST_ROWS: f32 = 10.5;

/// Where a menu hangs: under which chevron or button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// The chevron after "This PC": drives and places.
    Roots,
    /// The chevron after the crumb at this position: its subfolders.
    Crumb(usize),
    /// The "…": the folders folded away.
    Folded,
    /// Right-click on Back (`true`) or Forward: the places in the tab's history that way, nearest first.
    History(bool),
}

/// What a menu lists.
pub(super) enum Items {
    /// The subfolders of a folder, or the drives and places for This PC.
    Of(Location),
    /// These: the folded crumbs, the places in the history.
    Given(Vec<Suggestion>),
}

/// A chevron that opens the menu of the folders at a place.
pub(super) struct Chevron {
    pub id: ElementId,
    /// What it is called.
    pub label: SharedString,
    /// The menu it opens.
    pub at: At,
    /// The folder whose subfolders the menu lists.
    pub folder: Location,
    /// The next folder along the path, marked in the list.
    pub active_child: Option<Location>,
}

/// The most places Back's and Forward's menus list.
const HISTORY_SHOWN: usize = 20;

/// The most folders of a menu that are asked for the rest of the path.
const MOST_ASKED: usize = 500;

/// The rest of the path below the folder along it that a menu marks, and which other folders of the menu have it too:
/// with `D:\Projects\2025\Acme` open, `D:\Projects\2026` may have an `Acme` as well.
pub(super) struct SamePlaces {
    /// The rest as the rows show it.
    rest: SharedString,
    /// The folders found, by the item each is in: its index in the menu's items.
    found: HashMap<usize, Location>,
    /// The question to the disk, which goes with the menu.
    _asking: Task<()>,
}

/// What the end of a row does whose folder, called `name`, has the rest of the path in it too.
fn same_place_in(name: &str) -> SharedString {
    // For translators: {name} is a folder or a drive. It has the same folders in it as the path that is open now, and
    // pressing this goes to the last of them: from D:\Projects\2025\Acme to D:\Projects\2026\Acme.
    t!("Same place in “{name}” (Shift+Enter)", name = name)
}

/// The menu that is open.
pub(super) struct Flyout {
    pub at: At,
    /// The next folder along the path, marked in the list.
    pub active_child: Option<Location>,
    pub items: Vec<Suggestion>,
    pub loading: bool,
    /// The box that narrows the items, for a long menu.
    pub filter: Entity<InputState>,
    /// Indices into `items` that the filter lets through.
    pub shown: Vec<usize>,
    /// The item the keyboard is on, as a position in `shown`.
    pub cursor: Option<usize>,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    /// Where the keyboard was before the menu took it.
    pub prior: Option<FocusHandle>,
    pub task: Option<Task<()>>,
    /// Where the path goes on as it does now, in other folders of the menu.
    pub same: Option<SamePlaces>,
    _filter: Subscription,
}

/// A crumb as an item of the "…" menu: a drive by its icon, an archive marked, else a folder.
pub(super) fn crumb_item(crumb: &CrumbView) -> Suggestion {
    let look = match crumb.drive {
        Some(kind) => Look::Drive(kind),
        None if crumb.archive => Look::Archive,
        None => Look::Folder,
    };
    Suggestion {
        archive: crumb.archive,
        ..Suggestion::opening(crumb.name.clone(), crumb.location.clone(), look)
    }
}

/// The subfolders and archives of a listing.
fn folder_items(entries: &[FileEntry], show_hidden: bool) -> Vec<Suggestion> {
    entries
        .iter()
        .filter(|e| (e.dir || is_archive_file(e)) && (show_hidden || !is_hidden(e)))
        .map(|e| {
            let look = if e.dir { Look::Folder } else { Look::Archive };
            Suggestion::opening(e.name.clone(), Location::from_path(&e.path), look)
        })
        .collect()
}

impl AddressBar {
    /// What the menu after "This PC" lists: every drive, the known folders, Recent, Gallery, the Recycle Bin, the pages of
    /// plugins and the Windows shares with a connection.
    fn roots(&self, cx: &App) -> Vec<Suggestion> {
        roots(self.explorer.read(cx), cx)
            .into_iter()
            .map(|root| {
                let look = match root.kind {
                    RootKind::Drive(kind) => Look::Drive(kind),
                    RootKind::Known(id) => Look::Known(id),
                    RootKind::Recent => Look::Recent,
                    RootKind::Gallery => Look::Gallery,
                    RootKind::RecycleBin => Look::RecycleBin,
                    RootKind::Plugin(sign) => Look::Plugin(sign),
                    RootKind::Share => Look::Drive(explorer::DriveKind::Network),
                };
                Suggestion {
                    detail: root.fs,
                    ..Suggestion::opening(root.name, root.location, look)
                }
            })
            .collect()
    }

    /// The places Back (`back`) or Forward can go to in the active tab, nearest first: a folder by its name, a
    /// search by its words and the folder it searched.
    pub(super) fn history_items(&self, back: bool, cx: &App) -> Vec<Suggestion> {
        let explorer = self.explorer.read(cx);
        let Some(tab) = explorer.active_tab() else {
            return Vec::new();
        };
        let places: Vec<&Visit> = if back {
            tab.back.iter().rev().take(HISTORY_SHOWN).collect()
        } else {
            tab.forward.iter().take(HISTORY_SHOWN).collect()
        };
        places
            .into_iter()
            .map(|visit| {
                let location = visit.location.clone();
                let name = explorer.tab_name(&location);
                match visit.search_query() {
                    // No words: the flat view of the folder.
                    Some("") => {
                        let name = t!("Every file in {place}", place = name).to_string();
                        Suggestion::opening(name, location, Look::Search)
                    }
                    Some(query) => Suggestion {
                        detail: Some(t!("in {place}", place = name).to_string()),
                        ..Suggestion::opening(i18n::quoted(query), location, Look::Search)
                    },
                    None => {
                        let look = self.look_of(&location, explorer);
                        Suggestion::opening(name, location, look)
                    }
                }
            })
            .collect()
    }

    /// How a place in the history looks: a drive, a known folder, one of Glint's places, a plugin's page, or a folder.
    fn look_of(&self, location: &Location, explorer: &Explorer) -> Look {
        match location {
            Location::Place(Place::ThisPc) => Look::ThisPc,
            Location::Place(Place::RecycleBin) => Look::RecycleBin,
            Location::Place(Place::Recent) => Look::Recent,
            Location::Place(Place::Gallery) => Look::Gallery,
            Location::Place(Place::Plugin(place)) => Look::Plugin(icon_at(explorer, *place)),
            Location::Disk(_) | Location::Device(_) | Location::Archive { .. } => {
                if let Some(drive) = explorer::drive_at(&self.seen.drives, location) {
                    Look::Drive(drive.kind)
                } else if let Some(known) = self
                    .seen
                    .known
                    .iter()
                    .find(|k| location.same(&Location::from_path(&k.path)))
                {
                    Look::Known(known.id)
                } else {
                    Look::Folder
                }
            }
        }
    }

    /// Opens the menu at `at` with `items`.
    pub(super) fn open_flyout(
        &mut self,
        at: At,
        items: Items,
        active_child: Option<Location>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The menu opened last wins: a slow folder's list mustn't replace the one asked for after it.
        self.flyout_seq += 1;
        let seq = self.flyout_seq;
        let prior = self
            .flyout
            .as_ref()
            .and_then(|f| f.prior.clone())
            .or_else(|| window.focused(cx));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter folders…")));
        let subscription = cx.subscribe_in(&filter, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.flyout_filter_changed(cx);
            }
        });
        let show_hidden = state::settings(cx).show_hidden;

        let mut loading = false;
        let mut reading = None;
        let items = match items {
            Items::Given(given) => given,
            Items::Of(folder) if folder.is_this_pc() => self.roots(cx),
            Items::Of(folder) => {
                // The folder open now is already listed: no trip to the disk.
                let listed = if folder.same(&self.seen.location) {
                    self.explorer
                        .read(cx)
                        .active_tab()
                        .and_then(|tab| tab.listing.as_ref().map(|l| l.entries.clone()))
                } else {
                    None
                };
                if let Some(entries) = listed {
                    folder_items(&entries, show_hidden)
                } else {
                    loading = true;
                    reading = Some(self.source.list(&folder));
                    Vec::new()
                }
            }
        };
        let shown = (0..items.len()).collect();
        self.flyout = Some(Flyout {
            at,
            active_child,
            items,
            loading,
            filter,
            shown,
            cursor: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            prior,
            task: None,
            same: None,
            _filter: subscription,
        });
        if let Some(reading) = reading {
            let task = cx.spawn_in(window, async move |this, cx| {
                let items = reading
                    .await
                    .map(|listed| folder_items(&listed.entries, show_hidden))
                    .unwrap_or_default();
                this.update_in(cx, |this, window, cx| {
                    if this.flyout_seq != seq {
                        return;
                    }
                    if let Some(flyout) = this.flyout.as_mut() {
                        flyout.shown = (0..items.len()).collect();
                        flyout.items = items;
                        flyout.loading = false;
                        flyout.task = None;
                    }
                    this.look_for_same_places(cx);
                    this.focus_flyout(window, cx);
                    cx.notify();
                })
                .ok();
            });
            if let Some(flyout) = self.flyout.as_mut() {
                flyout.task = Some(task);
            }
        } else {
            self.look_for_same_places(cx);
        }
        self.focus_flyout(window, cx);
        cx.notify();
    }

    /// The rest of the path below `marked`, the folder along it that the menu at `at` marks. None where nothing is left
    /// of it, or the menu's folders aren't on a disk of this PC.
    fn rest_below(&self, at: At, marked: &Location) -> Option<PathBuf> {
        let (Location::Disk(here), Location::Disk(marked)) = (&self.seen.location, marked) else {
            return None;
        };
        let drive = explorer::drive_at(&self.seen.drives, &Location::from_path(here.ancestors().last()?))?;
        let rest = here.strip_prefix(marked).ok()?;
        // Among the drives themselves, each is asked by its own kind.
        let is_near = at == At::Roots || drive.kind.is_hard_disk();
        (is_near && !rest.as_os_str().is_empty()).then(|| rest.to_path_buf())
    }

    /// Asks the disk which other folders of the open menu have the rest of the path in them too. The menu is there
    /// meanwhile, and shows them once the answer is in.
    fn look_for_same_places(&mut self, cx: &mut Context<Self>) {
        let Some(flyout) = self.flyout.as_ref() else {
            return;
        };
        let Some(marked) = flyout.active_child.as_ref() else {
            return;
        };
        let Some(rest) = self.rest_below(flyout.at, marked) else {
            return;
        };
        let places: Vec<(usize, PathBuf)> = flyout
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| match item.look {
                Look::Folder => true,
                Look::Drive(kind) => kind.is_hard_disk(),
                _ => false,
            })
            .filter_map(|(index, item)| match &item.location {
                Location::Disk(folder) if !item.location.same(marked) => Some((index, folder.join(&rest))),
                _ => None,
            })
            .take(MOST_ASKED)
            .collect();
        if places.is_empty() {
            return;
        }
        let looking = self
            .source
            .folders_among(places.iter().map(|(_, place)| place.clone()).collect());
        let asking = cx.spawn(async move |this, cx| {
            let there: HashSet<PathBuf> = looking.await.into_iter().collect();
            let found = places.into_iter().filter(|(_, place)| there.contains(place));
            let found = found
                .map(|(index, place)| (index, Location::from_path(place)))
                .collect();
            this.update(cx, |this, cx| {
                if let Some(same) = this.flyout.as_mut().and_then(|flyout| flyout.same.as_mut()) {
                    same.found = found;
                    cx.notify();
                }
            })
            .ok();
        });
        let names: Vec<_> = rest.iter().map(into_text).collect();
        if let Some(flyout) = self.flyout.as_mut() {
            flyout.same = Some(SamePlaces {
                rest: isolate(names.join(" › ")),
                found: HashMap::new(),
                _asking: asking,
            });
        }
    }

    /// The keyboard goes into the menu: its filter box when it has one, else the menu itself.
    fn focus_flyout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(flyout) = self.flyout.as_ref() else {
            return;
        };
        if flyout.items.len() > FILTER_FROM {
            let filter = flyout.filter.clone();
            filter.update(cx, |input, cx| input.focus(window, cx));
        } else {
            window.focus(&flyout.focus, cx);
        }
    }

    /// Closes the menu. With `restore`, the keyboard goes back to where it was.
    pub(super) fn close_flyout(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.flyout_seq += 1;
        let Some(flyout) = self.flyout.take() else {
            return;
        };
        if restore {
            match flyout.prior {
                Some(prior) => window.focus(&prior, cx),
                None => window.focus(&self.focus, cx),
            }
        }
        cx.notify();
    }

    /// Whether the press of `click`, on the button of the menu at `at`, is the one that closed that menu.
    pub(super) fn has_shut(&mut self, at: At, click: &ClickEvent) -> bool {
        let shut = self.flyout_shut.take();
        matches!(click, ClickEvent::Mouse(mouse) if shut == Some((at, mouse.down.position)))
    }

    /// The filter box changed: the items that contain what's typed (case-insensitively), the first at the top.
    fn flyout_filter_changed(&mut self, cx: &mut Context<Self>) {
        let Some(flyout) = self.flyout.as_mut() else {
            return;
        };
        let q = fold(flyout.filter.read(cx).value().trim_matches(is_space));
        flyout.shown = flyout
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| q.is_empty() || fold(&item.name).contains(&q))
            .map(|(i, _)| i)
            .collect();
        flyout.cursor = None;
        flyout.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Moves the keyboard's place in the menu: `step` rows round the ends, or to `to`.
    fn flyout_move(&mut self, to: FlyoutMove, cx: &mut Context<Self>) {
        let Some(flyout) = self.flyout.as_mut() else {
            return;
        };
        let n = flyout.shown.len();
        if n == 0 {
            return;
        }
        let next = match to {
            FlyoutMove::Down => flyout.cursor.map_or(0, |i| (i + 1) % n),
            FlyoutMove::Up => match flyout.cursor {
                Some(i) if i > 0 => i - 1,
                _ => n - 1,
            },
            FlyoutMove::First => 0,
            FlyoutMove::Last => n - 1,
        };
        flyout.cursor = Some(next);
        flyout.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Enter: opens the item the keyboard is on (the first, when it isn't on one).
    fn flyout_accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(flyout) = self.flyout.as_ref() else {
            return;
        };
        let at = flyout.cursor.unwrap_or(0);
        self.flyout_open_item(at, window, cx);
    }

    /// Shift+Enter: opens the same place as now in the item that Enter opens, if it is there.
    fn flyout_accept_same(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.flyout.as_ref().and_then(|flyout| {
            let index = flyout.shown.get(flyout.cursor.unwrap_or(0))?;
            flyout.same.as_ref()?.found.get(index).cloned()
        });
        if let Some(place) = place {
            self.close_flyout(false, window, cx);
            self.open(place, window, cx);
        }
    }

    /// Opens the item at this position in the shown items, and closes the menu.
    fn flyout_open_item(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.flyout.as_ref().and_then(|f| f.shown.get(at).copied()) else {
            return;
        };
        self.flyout_choose(index, window, cx);
    }

    /// The item at `index` of the menu's items was chosen: the menu closes and the folder opens; in Back's or
    /// Forward's menu, the tab goes straight to that place in its history, as it was left.
    fn flyout_choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, location)) = self
            .flyout
            .as_ref()
            .and_then(|f| f.items.get(index).map(|item| (f.at, item.location.clone())))
        else {
            return;
        };
        self.close_flyout(false, window, cx);
        match at {
            At::History(back) => {
                let opening = self
                    .explorer
                    .update(cx, |explorer, cx| explorer.go_through_history(back, index + 1, cx));
                window.focus(&self.focus, cx);
                Self::close_once_open(opening, window, cx);
            }
            _ => self.open(location, window, cx),
        }
    }

    /// A chevron, with the menu under it when it's the one open.
    pub(super) fn chevron(
        &mut self,
        chevron: Chevron,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        /// What the button is called to the arrow in it.
        const ARROW: &str = "address-arrow";
        let Chevron {
            id,
            label,
            at,
            folder,
            active_child,
        } = chevron;
        let open = self.flyout.as_ref().is_some_and(|f| f.at == at);
        let menu = self.flyout_menu(at, cx);
        // The arrow after a parent folder shows the same card as the folder's crumb, with what pressing it does. Neither
        // that nor a tooltip comes while its menu is open, which it would lie over.
        let peek = match at {
            At::Crumb(i) if !open && i + 1 < self.seen.crumbs.len() => self
                .seen
                .crumbs
                .get(i)
                .and_then(|crumb| Self::crumb_peek(crumb, Some(t!("Subfolders of {name}", name = crumb.name)))),
            _ => None,
        };
        // Nothing is seen between folders on pills or tags until the pointer is there: it still opens the menu.
        let folders = self.seen.crumbs.len();
        let before_folder = match at {
            At::Roots => folders > 0,
            At::Crumb(i) => i + 1 < folders,
            _ => false,
        };
        let hides = !open && before_folder && super::are_on_tags(cx);
        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id(id)
                    .group(ARROW)
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .aria_expanded(open)
                    .test_support()
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(space(5.))
                    .rounded(theme::size::RADIUS_SM)
                    .border_1()
                    .border_color(hsla(0., 0., 0., 0.))
                    .text_color(if open {
                        t.foreground
                    } else {
                        t.muted_foreground.opacity(0.7)
                    })
                    .when(open, |b| b.bg(t.accent))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.accent).text_color(t.foreground))
                    .active(|s| s.bg(t.pressed))
                    .focus_visible(|s| s.border_color(t.ring))
                    .when(!open && peek.is_none(), |b| b.tooltip(tip(label)))
                    .when_some(peek, |b, target| peek_card::hover(b, &self.peek, target, cx))
                    .on_click(cx.listener(move |this, click, window, cx| {
                        if this.has_shut(at, click) {
                            return;
                        }
                        this.peek.update(cx, PeekHost::hide);
                        this.open_flyout(at, Items::Of(folder.clone()), active_child.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .when(hides, |arrow| {
                                arrow.opacity(0.).group_hover(ARROW, |arrow| arrow.opacity(1.))
                            })
                            .child(super::between_folders(space(3.5), None, cx)),
                    ),
            )
            .children(menu)
    }

    /// What the menu is called.
    fn flyout_name(&self, at: At) -> SharedString {
        match at {
            At::Roots => t!("Drives and places"),
            At::Folded => t!("Folders above"),
            At::Crumb(i) => t!(
                "Subfolders of {name}",
                name = self.seen.crumbs.get(i).map(|c| c.name.as_str()).unwrap_or_default()
            ),
            At::History(true) => t!("Places to go back to"),
            At::History(false) => t!("Places to go forward to"),
        }
    }

    /// What fills the menu: a spinner while it loads, a note when nothing is there, else the rows.
    fn flyout_body(flyout: &Flyout, t: &theme::Tokens, rows: usize, fit: f32, cx: &mut Context<Self>) -> AnyElement {
        if flyout.loading {
            align_row(2.)
                .id("address-flyout-loading")
                .role(Role::Status)
                .aria_label(t!("Loading folders…"))
                .test_support()
                .justify_center()
                .py(space(4.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(Spinner::new().xsmall())
                .child(t!("Loading folders…"))
                .into_any_element()
        } else if rows == 0 {
            let empty = if flyout.filter.read(cx).value().trim().is_empty() {
                t!("No subfolders")
            } else {
                t!("No matching folders")
            };
            div()
                .id("address-flyout-empty")
                .role(Role::Status)
                .aria_label(empty.clone())
                .test_support()
                .px(space(2.))
                .py(space(3.))
                .text_center()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(empty)
                .into_any_element()
        } else {
            uniform_list(
                "address-flyout-items",
                rows,
                cx.processor(|this, range: Range<usize>, _, cx| this.flyout_rows(range, cx)),
            )
            .track_scroll(&flyout.scroll)
            .h(space(7.) * fit)
            .into_any_element()
        }
    }

    /// The menu itself, when it hangs at `at`: under its button, kept inside the window, over everything.
    pub(super) fn flyout_menu(&mut self, at: At, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.flyout.as_ref()?.at != at {
            return None;
        }
        Region::Sheet.within(|| self.flyout_layer(at, cx))
    }

    fn flyout_layer(&mut self, at: At, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = theme::tokens(cx).clone();
        let name = self.flyout_name(at);
        let flyout = self.flyout.as_ref()?;
        let rtl = i18n::is_rtl();
        let rows = flyout.shown.len();
        let filtering = flyout.items.len() > FILTER_FROM;
        // As many rows as the menu rule leaves room for (the filter line and the frame take theirs): the rest
        // scrolls inside.
        let rem = theme::rem_size(cx);
        let row = (space(7.) * 1.).to_pixels(rem);
        let frame = (space(2.) + if filtering { space(11.) } else { space(0.) }).to_pixels(rem) + px(2.);
        let room = (self.menu_cap - frame).max(row * 2.);
        let fit = rows_in_sight(rows, (room / row).min(MOST_ROWS));

        let body = Self::flyout_body(flyout, &t, rows, fit, cx);

        let menu = col()
            .id("address-flyout")
            .role(Role::Menu)
            .aria_label(name)
            .test_support()
            .key_context(keys::FLYOUT)
            .track_focus(&flyout.focus)
            .occlude()
            .w(space(64.))
            .p(space(1.))
            .rounded(theme::size::RADIUS_XL)
            .text_start()
            .floats(cx)
            .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.flyout_shut = Some((at, event.position));
                this.close_flyout(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ListDown, _, cx| this.flyout_move(FlyoutMove::Down, cx)))
            .on_action(cx.listener(|this, _: &ListUp, _, cx| this.flyout_move(FlyoutMove::Up, cx)))
            .on_action(cx.listener(|this, _: &ListFirst, _, cx| this.flyout_move(FlyoutMove::First, cx)))
            .on_action(cx.listener(|this, _: &ListLast, _, cx| this.flyout_move(FlyoutMove::Last, cx)))
            .on_action(cx.listener(|this, _: &ListAccept, window, cx| this.flyout_accept(window, cx)))
            .on_action(cx.listener(|this, _: &ListAcceptSame, window, cx| this.flyout_accept_same(window, cx)))
            .on_action(cx.listener(|this, _: &ListCancel, window, cx| this.close_flyout(true, window, cx)))
            .when(filtering, |menu| {
                menu.child(
                    div()
                        .mb(space(1.))
                        .pb(space(1.))
                        .border_b_1()
                        .border_color(t.stroke)
                        .child(Input::new(&flyout.filter).aria_label(t!("Filter folders…"))),
                )
            })
            .child(body);
        let menu = leaves(
            "address-flyout",
            arrives(("address-flyout-in", self.flyout_seq), menu, Arrival::pop()),
        );

        Some(
            deferred(
                div()
                    .absolute()
                    .top_full()
                    .mt(space(1.))
                    .when(rtl, Styled::right_0)
                    .when(!rtl, Styled::left_0)
                    .child(
                        anchored()
                            .anchor(if rtl { Anchor::TopRight } else { Anchor::TopLeft })
                            .snap_to_window_with_margin(px(4.))
                            .child(menu),
                    ),
            )
            .with_priority(Z_FLYOUT),
        )
    }

    /// The end of a row whose folder, called `name`, has the rest of the path in it too: pressing it goes to `place`
    /// there.
    fn same_place(
        pos: usize,
        name: &str,
        rest: SharedString,
        place: Location,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let middle = place.clone();
        let button = div()
            .id(("address-flyout-same", pos))
            .role(Role::Button)
            .aria_label(same_place_in(name))
            .test_support()
            .min_w_0()
            .px(space(1.))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .overflow_hidden()
            .whitespace_nowrap()
            // The last folder tells where it leads: what doesn't fit is cut at the start.
            .text_ellipsis_start()
            .text_size(theme::size::XXS)
            .text_color(t.muted_foreground)
            .hover(|s| s.bg(t.pressed).text_color(t.foreground))
            .tooltip(tip(same_place_in(&isolate(name.to_string()))))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    // The row under it opens its folder.
                    cx.stop_propagation();
                    this.open_in_new_tab(middle.clone(), cx);
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_flyout(false, window, cx);
                this.open(place.clone(), window, cx);
            }))
            .child(rest);
        // The row's name comes first, up to a room that is left for this.
        let room = row_start().flex_1().min_w(space(16.));
        room.child(div().flex_1()).child(button)
    }

    /// The rows of the menu in view.
    fn flyout_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let Some(flyout) = self.flyout.as_ref() else {
            return Vec::new();
        };
        // The keyboard stays in the box over a long menu, which its rows aren't in: a screen reader has to be told then.
        let has_box = flyout.items.len() > FILTER_FROM;
        range
            .filter_map(|pos| {
                let index = *flyout.shown.get(pos)?;
                let item = flyout.items.get(index)?;
                let active = flyout
                    .active_child
                    .as_ref()
                    .is_some_and(|child| item.location.same(child));
                let same = flyout.same.as_ref();
                let same = same.and_then(|same| Some((same.found.get(&index)?.clone(), same.rest.clone())));
                Some((pos, index, item.clone(), active, flyout.cursor == Some(pos), same))
            })
            .map(|(pos, index, item, active, on_it, same)| {
                let name = suggestion_name(&item);
                let says = same.is_some().then(|| same_place_in(&name));
                let same = same.map(|(place, rest)| Self::same_place(pos, &name, rest, place, &t, cx));
                let middle = item.location.clone();
                align_row(2.)
                    .id(("address-flyout-item", pos))
                    .role(Role::MenuItem)
                    .aria_label(name.clone())
                    .when_some(says, StatefulInteractiveElement::aria_description)
                    .aria_selected(on_it)
                    .when(on_it && !has_box, StatefulInteractiveElement::aria_active_descendant)
                    .read_out(on_it && has_box)
                    .test_support()
                    .h(space(7.))
                    .w_full()
                    .px(space(2.))
                    .rounded(theme::size::RADIUS_SM)
                    .text_size(theme::size::SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.accent))
                    .active(|s| s.bg(t.pressed))
                    .when(active, |row| {
                        row.bg(t.primary.opacity(0.1))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.primary)
                    })
                    .when(on_it, |row| {
                        row.bg(if active { t.primary.opacity(0.18) } else { t.accent })
                    })
                    // The keyboard stays in the menu when a row is pressed.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            this.open_in_new_tab(middle.clone(), cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.flyout_choose(index, window, cx)))
                    .child(icon_of(&item, theme::rem_size(cx), cx))
                    .child(
                        div()
                            .when(same.is_none(), Styled::flex_1)
                            .min_w_0()
                            .truncate()
                            .child(isolate(name)),
                    )
                    .children(item.detail.as_ref().map(|detail| {
                        div()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(detail.clone())
                    }))
                    .children(same)
                    .children(active.then(|| icon(IconName::Check).size_3p5().flex_none().text_color(t.primary)))
                    .into_any_element()
            })
            .collect()
    }
}

/// Where the keyboard goes in a menu.
#[derive(Clone, Copy)]
enum FlyoutMove {
    Down,
    Up,
    First,
    Last,
}
