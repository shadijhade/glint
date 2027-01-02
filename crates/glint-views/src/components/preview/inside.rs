//! What is in a folder, listed under its card: a look into it without going there. The folders in it open right there, and
//! what is in them can be opened and copied. The list of an archive's preview has the same rows ([`item_row`]) in the same
//! frame ([`list_of`]).

mod tree;

use super::states::SPINNER_AFTER;
use super::{look, more, quick_look};
use crate::components::file_grid::thumbnail::picture_of;
use crate::components::file_list::name_line::name_line;
use crate::components::menus::{Command, Entry, Node, OpenMenu, Opens, show_properties};
use crate::components::shown_name::shown_name;
use crate::explorer::{self, Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::{actions, clipboard, i18n, state, t, theme};
use glint_model::aware::ClipboardMode;
use glint_model::entries::{FileEntry, is_archive_file};
use glint_model::file_types::kind_of;
use glint_model::format::{format_date_shared, format_size, now_ms};
use glint_model::location::Location;
use glint_model::num::nearest_f32;
use glint_model::paths::into_text;
use gpui_kit::{Stateful, Task};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use tree::{Held, Open, Tree, What};

/// From how wide on the list has room for the items' dates, in rem.
const WITH_DATES: f32 = 28.;
/// How high a row is, and how much further in each folder's items start, in parts of [`space`].
const ROW: f32 = 7.;
const STEP: f32 = 4.;

/// The items of a folder, as the read ahead of it found them, and those of the folders that were opened among them.
pub(super) struct Inside {
    folder: PathBuf,
    /// The listing that the folder's own items are from, and whether the hidden ones are among them. None until it was read.
    from: Option<(Weak<[FileEntry]>, bool)>,
    tree: Tree,
    /// The folders that are being read, with what notes that it takes a moment.
    reading: HashMap<PathBuf, [Task<()>; 2]>,
    /// The line the keys are on: an item's.
    at: usize,
    menu: Option<OpenMenu>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

/// What a row of an item's menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    /// As a double-click on it in the files does.
    Open,
    OpenInTab,
    /// Goes to the folder that it is in, where it is selected then.
    Show,
    Copy,
    CopyPath,
    Properties,
}

impl Inside {
    pub(super) fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        Inside {
            folder,
            from: None,
            tree: Tree::default(),
            reading: HashMap::new(),
            at: 0,
            menu: None,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    /// Lists `items`, all there are in the folder. The hidden ones are left out as they are in the folder itself.
    pub(super) fn list(&mut self, items: &Arc<[FileEntry]>, cx: &mut Context<Self>) {
        let hidden = state::settings(cx).show_hidden;
        let from = (Arc::downgrade(items), hidden);
        let known = self.from.as_ref();
        if known.is_some_and(|known| known.0.ptr_eq(&from.0) && known.1 == hidden) {
            return;
        }
        let is_first = self.from.replace(from).is_none();
        self.change(|tree| tree.set_top(Held::of(items, hidden)), cx);
        if !is_first {
            self.read_open(cx);
        }
    }

    /// Reads the folder and those that are open in it again: something in them may be another.
    pub(super) fn list_again(&mut self, cx: &mut Context<Self>) {
        if self.is_read() {
            self.read(self.folder.clone(), cx);
            self.read_open(cx);
        }
    }

    fn read_open(&mut self, cx: &mut Context<Self>) {
        for folder in self.tree.all_open() {
            self.read(folder, cx);
        }
    }

    /// Reads `folder`, which is the one the list is of or is open in it. What was listed of it stays until then.
    fn read(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let listing = explorer::explorer(cx)
            .read(cx)
            .read_place(&Location::from_path(&folder));
        let read = folder.clone();
        let reading = cx.spawn(async move |this, cx| {
            let listed = listing.await;
            this.update(cx, |this, cx| {
                this.reading.remove(&read);
                let hidden = state::settings(cx).show_hidden;
                let known = match &listed {
                    Ok(listed) => Open::Held(Held::of(&listed.entries, hidden)),
                    Err(error) => Open::Failed(error.message.clone().into()),
                };
                match known {
                    Open::Held(held) if read == this.folder => this.change(|tree| tree.set_top(held), cx),
                    // The card says it where the folder itself is gone.
                    _ if read == this.folder => {}
                    known => this.change(|tree| tree.learn(&read, known), cx),
                }
                explorer::let_go(listed.ok().map(|listed| listed.entries), cx);
            })
            .ok();
        });
        let slow = folder.clone();
        let clock = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPINNER_AFTER).await;
            this.update(cx, |this, cx| {
                if matches!(this.tree.opened(&slow), Some(Open::Reading { .. })) {
                    this.change(|tree| tree.learn(&slow, Open::Reading { is_late: true }), cx);
                }
            })
            .ok();
        });
        self.reading.insert(folder, [reading, clock]);
    }

    /// Does `change` to the lines. The keys stay on the item that they are on.
    fn change(&mut self, change: impl FnOnce(&mut Tree), cx: &mut Context<Self>) {
        let on = self.tree.item(self.at).cloned();
        change(&mut self.tree);
        let is_there = on.and_then(|item| self.tree.position_of(&item.path));
        self.at = is_there.unwrap_or_else(|| self.at.min(self.tree.last()));
        if self.tree.item(self.at).is_none() {
            self.at = self.tree.before(self.at).unwrap_or_default();
        }
        cx.notify();
    }

    /// Opens the folder on the line `row` right there, or closes it. The keys are on it then.
    fn toggle(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(folder) = self.folder_on(row) else {
            return;
        };
        self.at = row;
        if self.tree.opened(&folder).is_some() {
            self.reading.retain(|read, _| !read.starts_with(&folder));
            self.change(|tree| tree.close(&folder), cx);
        } else {
            self.change(|tree| tree.open(folder.clone()), cx);
            self.read(folder, cx);
        }
    }

    /// The folder on the line `row`, if there is one.
    fn folder_on(&self, row: usize) -> Option<PathBuf> {
        let item = self.tree.item(row).filter(|item| item.dir)?;
        Some(item.path.clone())
    }

    /// Whether the folder was read.
    pub(super) fn is_read(&self) -> bool {
        self.from.is_some()
    }

    /// Whether it was read, and there is nothing to list.
    pub(super) fn is_empty(&self) -> bool {
        self.is_read() && self.tree.lines().is_empty()
    }

    /// How far the list is scrolled.
    #[cfg(test)]
    pub(super) fn top(&self) -> Pixels {
        self.scroll.0.borrow().base_handle.offset().y
    }

    /// How many items aren't listed.
    #[cfg(test)]
    pub(super) fn more(&self) -> usize {
        self.tree.more()
    }

    /// Scrolls a page. Returns whether it moved.
    pub(super) fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        crate::kit::page_view(&self.scroll, page, cx)
    }

    /// Goes to the folder that the item on the line `row` is in, with that selected.
    fn show(&self, row: usize, window: &mut Window, cx: &mut App) {
        let Some(item) = self.tree.item(row) else {
            return;
        };
        let folder = item.path.parent().unwrap_or(&self.folder);
        let (folder, there) = (Location::from_path(folder), NavOptions::default().selecting(&item.path));
        quick_look::close(window, cx);
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.navigate(folder, there, cx));
    }

    /// The arrows, Home, End, Enter and Ctrl+C. Where there are folders, the arrows to the sides open and close them.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (at, keys) = (self.at, &event.keystroke);
        let to = match keys.key.as_str() {
            // One press is one copy, however long the key is held.
            _ if look::copies(keys) => {
                if !event.is_held {
                    self.act(at, &Act::Copy, window, cx);
                }
                None
            }
            // In Quick Look it would delete the whole folder, and who is at one of its items hardly means that.
            _ if look::deletes(keys) => None,
            _ if keys.modifiers.modified() => return,
            "up" => self.tree.before(at),
            "down" => self.tree.after(at),
            "home" => Some(0),
            "end" => Some(self.tree.last()),
            side @ ("left" | "right") if self.tree.has_folders() => {
                let folder = self.folder_on(at);
                let is_open = folder.is_some_and(|folder| self.tree.opened(&folder).is_some());
                let inward = (side == "right") != i18n::is_rtl();
                match (inward, is_open) {
                    (true, true) => self.tree.first_in(at),
                    (false, false) => self.tree.parent_of(at),
                    _ => {
                        self.toggle(at, cx);
                        None
                    }
                }
            }
            "enter" => {
                self.show(at, window, cx);
                None
            }
            _ => return,
        };
        if let Some(row) = to {
            self.at = row;
            // The line that counts the rest is the end of a folder.
            self.scroll
                .scroll_to_item(self.tree.end_of(row), ScrollStrategy::Nearest);
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// The menu of the item on the line `row`, at `at`. The keys are on that line then.
    fn open_menu(&mut self, row: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.tree.item(row).cloned() else {
            return;
        };
        self.at = row;
        window.focus(&self.focus, cx);
        self.menu = more::open(
            menu_of(&item),
            t!("Item menu"),
            at,
            Opens::Down,
            window,
            cx,
            move |this: &mut Self, act: Option<Act>, window, cx| {
                this.menu = None;
                cx.notify();
                // What is on the line may be another by now.
                let row = this.tree.position_of(&item.path);
                if let Some((row, act)) = row.zip(act) {
                    this.act(row, &act, window, cx);
                }
            },
        );
        cx.notify();
    }

    /// The same menu for the line that the keys are on, under it.
    fn open_menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (list, scrolled) = {
            let scroll = self.scroll.0.borrow();
            (scroll.base_handle.bounds(), scroll.base_handle.offset().y)
        };
        let under = space(ROW).to_pixels(window.rem_size()) * nearest_f32(self.at + 1);
        let under = (list.top() + scrolled + under).clamp(list.top(), list.bottom());
        let row = Bounds::new(point(list.left(), under), size(list.size.width, px(0.)));
        self.open_menu(self.at, more::inside(row), window, cx);
    }

    /// Does `act` with the item on the line `row`.
    fn act(&mut self, row: usize, act: &Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.tree.item(row).cloned() else {
            return;
        };
        let (explorer, path) = (explorer::explorer(cx), item.path.clone());
        match act {
            Act::Open => {
                quick_look::close(window, cx);
                explorer.update(cx, |explorer, cx| explorer.open_entry(&item, cx).detach());
            }
            Act::OpenInTab => {
                explorer.update(cx, |explorer, cx| {
                    explorer.open_in_new_tab(Location::from_path(&path), cx);
                });
            }
            Act::Show => self.show(row, window, cx),
            Act::Copy => explorer.update(cx, |explorer: &mut Explorer, cx| {
                explorer.copy_to_clipboard(vec![path], ClipboardMode::Copy, cx).detach();
            }),
            Act::CopyPath => clipboard::copy_paths(&[into_text(path)], window, cx),
            Act::Properties => show_properties(vec![path], window, cx),
        }
    }

    /// The rows in view.
    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = self.focus.is_focused(window).then_some(self.at);
        let dated = dated(&self.scroll, window);
        range
            .map(|row| self.row(row, on == Some(row), dated, window, cx))
            .collect()
    }

    /// One line: an item, or what there is to say of an open folder instead of its items or after them.
    fn row(&self, row: usize, on: bool, dated: Option<i64>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = self.tree.lines().get(row) else {
            return Empty.into_any_element();
        };
        let in_tree = self.tree.has_folders();
        let item = match &shown.what {
            What::Item(item) => item.clone(),
            What::Empty => return note(row, shown.depth, in_tree, t!("Empty"), None, cx),
            What::More(more) => return note(row, shown.depth, in_tree, t!("and {n} more", n = *more), None, cx),
            What::Failed(why) => {
                let text = t!("Can't look inside");
                return note(row, shown.depth, in_tree, text, Some(why.clone()), cx);
            }
        };
        let (view, depth) = (cx.entity(), shown.depth);
        let known = self.tree.opened(&item.path);
        let branch = in_tree.then(|| Branch {
            depth,
            arrow: item.dir.then(|| Self::arrow(row, &item, known, cx)),
        });
        let line = item_row(
            &item,
            Drawn { row, on, dated, branch },
            // A name is told apart from those beside it in its folder.
            move |cx, away| {
                let tree = &view.read(cx).tree;
                let beside = row.checked_add_signed(away)?;
                let is_beside = tree.lines().get(beside)?.depth == depth;
                tree.item(beside).filter(|_| is_beside).map(Rc::as_ref)
            },
            window,
            cx,
        );
        line.when(in_tree, |line| line.role(Role::TreeItem).aria_level(depth + 1))
            .when(item.dir && in_tree, |line| line.aria_expanded(known.is_some()))
            .on_click(cx.listener(move |this, _, window, cx| this.show(row, window, cx)))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.is_secondary() {
                    // The preview around it has a menu too.
                    cx.stop_propagation();
                    this.open_menu(row, event.position(), window, cx);
                }
            }))
            .test_support()
            .into_any_element()
    }

    /// What opens `folder` on the line `row` and closes it, of which so much is `known` while it is open.
    fn arrow(row: usize, folder: &FileEntry, known: Option<&Open>, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (hover, pressed) = (t.accent, t.pressed);
        let arrow = if matches!(known, Some(Open::Reading { is_late: true })) {
            Spinner::new().xsmall().into_any_element()
        } else {
            // By the folder: the lines under an opened one are other lines afterwards.
            let turn = SharedString::from(format!("inside-turn-{}", folder.path.display()));
            fold_arrow(turn, known.is_some(), rems(0.875)).into_any_element()
        };
        div()
            .id(("preview-inside-arrow", row))
            .test_support()
            .size(space(4.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::size::RADIUS_SM)
            .text_color(t.muted_foreground)
            .hover(move |arrow| arrow.bg(hover))
            .active(move |arrow| arrow.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The line under it can be pressed too.
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                this.toggle(row, cx);
            }))
            .child(arrow)
            .into_any_element()
    }
}

/// The rows of the menu of `item`.
fn menu_of(item: &FileEntry) -> Vec<Node> {
    let is_entered = item.dir || is_archive_file(item);
    let open = if is_entered {
        IconName::FolderOpen
    } else {
        IconName::ExternalLink
    };
    let in_tab = is_entered.then(|| Entry::pick(t!("Open in new tab"), IconName::SquarePlus, Act::OpenInTab));
    let sections = [
        [Entry::pick(t!("Open"), open, Act::Open)]
            .into_iter()
            .chain(in_tab)
            .chain([Entry::pick(t!("Open file location"), IconName::FolderSearch, Act::Show)])
            .collect::<Vec<_>>(),
        vec![
            Entry::pick(t!("Copy"), IconName::Copy, Act::Copy).hint_of(Command::Copy),
            Entry::pick(t!("Copy path"), IconName::ClipboardCopy, Act::CopyPath),
        ],
        vec![Entry::pick(t!("Properties"), IconName::Info, Act::Properties)],
    ];
    let sections = sections.into_iter();
    sections
        .flat_map(|section| section.into_iter().map(Node::Item).chain([Node::Separator]))
        .collect()
}

/// When it is now, for a list whose items show their dates: one that has room for them.
pub(super) fn dated(scroll: &UniformListScrollHandle, window: &Window) -> Option<i64> {
    let width = scroll.0.borrow().base_handle.bounds().size.width;
    (width >= rems(WITH_DATES).to_pixels(window.rem_size())).then(now_ms)
}

/// The row `row`, with nothing in it.
fn line(row: usize) -> Stateful<Div> {
    row_start()
        .id(("preview-inside-row", row))
        .h(space(ROW))
        .w_full()
        .flex_none()
        .gap(space(2.))
        .px(space(3.))
        .text_size(theme::size::SM)
}

/// The row `row`, which says `text` of the folder that it is in, `depth` folders deep, and `why` while the pointer rests on it.
/// Where the list is a tree, it stands under the pictures of the items.
fn note(
    row: usize,
    depth: usize,
    in_tree: bool,
    text: SharedString,
    why: Option<SharedString>,
    cx: &App,
) -> AnyElement {
    let start = if in_tree { Branch::start(depth) + STEP + 1. } else { 3. };
    line(row)
        .ps(start)
        .role(Role::Label)
        .aria_label(text.clone())
        .text_color(theme::tokens(cx).muted_foreground)
        .when_some(why, |line, why| {
            line.tooltip(move |window, cx| tooltip(why.clone(), window, cx))
        })
        .child(text)
        .test_support()
        .into_any_element()
}

/// How a row of the list is drawn.
pub(super) struct Drawn {
    pub row: usize,
    /// The keys are on it, which shows once one was pressed.
    pub on: bool,
    /// Where there is room for the items' dates, when it is now.
    pub dated: Option<i64>,
    /// Where the item is in a tree.
    pub branch: Option<Branch>,
}

/// A row's place in a tree: how many folders it is in, and what opens the one that it is.
pub(super) struct Branch {
    depth: usize,
    arrow: Option<AnyElement>,
}

impl Branch {
    /// How far in a row starts that is in `depth` folders, in parts of [`space`].
    fn start(depth: usize) -> f32 {
        1. + nearest_f32(depth) * STEP
    }
}

/// The row with `item`, as it is `drawn`: its picture, its name and its size, and where there is room for it its date. `beside`
/// gives the item that many rows further down, whose name one that is cut is told apart from.
pub(super) fn item_row(
    item: &FileEntry,
    drawn: Drawn,
    beside: impl for<'a> Fn(&'a App, isize) -> Option<&'a FileEntry> + 'static,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let Drawn { row, on, dated, branch } = drawn;
    let t = theme::tokens(cx);
    let ringed = on && window.last_input_was_keyboard();
    let (kind, over) = (kind_of(item), t.accent);
    let picture = picture_of(item, (theme::rem_size(cx) * 1.125).round(), cx);
    let small = |text: SharedString, wide: f32| {
        div()
            .w(rems(wide))
            .flex_none()
            .truncate()
            .text_end()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(isolate(text))
    };
    let date = dated.map(|now| format_date_shared(item.modified, now, i18n::language()));
    let size = (!item.dir).then(|| format_size(item.size));
    let (name, tip) = name_line(item, beside, cx);
    let start = branch.as_ref().map(|branch| Branch::start(branch.depth));
    let picture = match branch {
        None => picture.into_any_element(),
        Some(branch) => row_start()
            .flex_none()
            .gap(space(1.))
            // A file has the room of an arrow, so that its picture is under those of the folders.
            .child(
                branch
                    .arrow
                    .unwrap_or_else(|| div().w(space(STEP)).flex_none().into_any_element()),
            )
            .child(picture)
            .into_any_element(),
    };
    line(row)
        .when_some(start, Logical::ps)
        .role(Role::ListBoxOption)
        .aria_label(shown_name(item, cx).to_owned())
        .when(on, StatefulInteractiveElement::aria_active_descendant)
        .tooltip(tip)
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(if ringed { t.ring } else { transparent_black() })
        .hover(move |line| line.bg(over))
        .child(picture)
        .child(name.flex_1().when_some(theme::name_tone(kind, cx), Styled::text_color))
        .children(date.map(|date| small(date.into(), 9.)))
        .child(small(size.unwrap_or_default().into(), 4.5))
}

/// What is around such a list, which a screen reader is told is a `role` and whose `count` rows `rows` draws: it takes the
/// keyboard with `focus`, and `on_key_down` is what its keys do.
pub(super) fn list_of<R: Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static>(
    (role, count, rows): (Role, usize, R),
    on_key_down: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    focus: &FocusHandle,
    scroll: &UniformListScrollHandle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let rows = uniform_list("preview-inside-rows", count, rows)
        .track_scroll(scroll)
        .size_full();
    div()
        .id("preview-inside")
        .role(role)
        .aria_label(t!("Files"))
        .test_support()
        .track_focus(focus)
        .on_key_down(on_key_down)
        .relative()
        .size_full()
        .child(keeps_wheel(scroll))
        .child(rows)
        .children(focus_ring(focus, window, cx))
        .vertical_scrollbar(scroll)
        .into_any_element()
}

impl Focusable for Inside {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Inside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (count, rows) = (self.tree.lines().len(), cx.processor(Self::rows));
        let role = if self.tree.has_folders() {
            Role::Tree
        } else {
            Role::ListBox
        };
        let list = list_of(
            (role, count, rows),
            cx.listener(Self::on_key_down),
            &self.focus,
            &self.scroll,
            window,
            cx,
        );
        div()
            .size_full()
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| this.open_menu_by_key(window, cx)))
            .child(list)
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}
