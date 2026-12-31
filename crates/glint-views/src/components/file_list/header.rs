//! The list's header: a button per column that sorts by it, the edges that resize the columns, and the menu on a
//! right-click. A column is put elsewhere by its button too (`order.rs`).

use super::order::{Moves, OpenedOn};
use super::sideways::Across;
use super::{Added, FileList, FileListEvent, Frame, Line, Resize, Source, TabView, Track, layout};
use crate::components::menus::{Entry, Glyph, MenuViewEvent, Node, OpenMenu, Opens, visible_items};
use crate::dialogs::plugin::allow;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::plugins::Stands;
use crate::plugins::draw::is_at_its_end;
use crate::plugins::showing::waits_for_engine;
use crate::theme::{self, Tokens};
use crate::{i18n, state, t};
use glint_model::columns::{COLUMN_ORDER, ColumnId, DESCENDING, FolderKind, with_column};
use glint_model::entries::{FoldersAt, Sort, SortKey};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_model::num::nearest_f32;
use glint_model::plugins::{OfPlugin, Plugin};
use glint_model::store::Column;
use std::time::{Duration, Instant};

/// A press on the header that closed its menu is the same press as the click that would open it again.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// The room between two heads and at both ends of them, in spacing units.
pub(super) const ROOM: f32 = 3.;

/// The strip along a column's start edge that takes the drag (`w-2`), and how far it sits outside the column
/// (`-start-2.5`), in spacing units: it is in the middle of the room between two columns.
const EDGE_WIDTH: f32 = 2.;
const EDGE_OUTSET: f32 = 2.5;

/// What the edge at the end of the last column is called, where the list scrolls sideways.
const LAST_EDGE: &str = "end";

/// How far from the column the middle is where there is twice that room ([`Track::Column`]'s `apart`).
const EDGE_OUTSET_APART: f32 = 4.;

/// Whether the columns of `view` are always the same ones: a search's and the Recycle Bin's are.
pub(super) fn is_fixed(view: &TabView) -> bool {
    view.find.is_some() || view.source.recycled()
}

/// What the head of the column `id` says, which is `added` where it is a plugin's.
fn head_label(id: ColumnId, source: Source, added: Option<&Added>) -> SharedString {
    match source {
        // The date there is when each was deleted, taken or last used.
        Source::RecycleBin if id == ColumnId::Modified => t!("Date deleted"),
        Source::Gallery if id == ColumnId::Modified => t!("Date"),
        Source::Recent if id == ColumnId::Modified => t!("Last used"),
        _ => added.map_or_else(|| i18n::translate(id.def().label), |added| added.name.clone()),
    }
}

impl FileList {
    /// The header row: the Name button, where each item is (in a list of items from many folders), and a
    /// button for each column, in the widths the rows use.
    pub(super) fn header_row(&self, frame: &Frame, view: &TabView, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let sort = view.sort;
        let held = self.resizing.as_ref().map(|resize| resize.line);
        let mut cells: Vec<AnyElement> = Vec::new();
        // The column that ends where the next one starts, and what it is called.
        let mut before: Option<(Column, SharedString)> = None;
        for track in &frame.tracks {
            match *track {
                Track::Name => cells.push(
                    Self::sort_cell(SortKey::Name, &t!("Name"), sort, t, cx)
                        .flex_1()
                        .min_w_0()
                        .when_some(frame.across, |cell, across| across.named(cell))
                        .test_support()
                        .into_any_element(),
                ),
                Track::Where => cells.push(Self::where_head(view)),
                Track::Column { id, width, apart } => {
                    if apart {
                        cells.push(super::cells::apart().into_any_element());
                    }
                    let def = id.def();
                    let added = frame.added.iter().find(|added| ColumnId::Plugin(added.of) == id);
                    let label = head_label(id, view.source, added);
                    let outset = if apart { EDGE_OUTSET_APART } else { EDGE_OUTSET };
                    let (line, name) = if frame.across.is_some() {
                        Self::end_of(before.take())
                    } else {
                        let (before, after) = (before.take().map(|(column, _)| column), def.width);
                        (Line::Between { before, after }, label.clone())
                    };
                    let edge = Self::column_edge(id.as_str(), line, (outset, held), &name, t, cx);
                    let name = label.clone();
                    let cell = match added {
                        Some(added) => self.added_cell(frame, added, sort, t, cx),
                        None => Self::sort_cell(def.sort, &label, sort, t, cx),
                    };
                    cells.push(
                        Self::dragged_by(cell, (id, label), view, cx)
                            // The header opens the menu, after this.
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _: &MouseDownEvent, _, _| this.on_head = Some(id)),
                            )
                            .w(width)
                            .flex_none()
                            .when(
                                added.map_or(def.end, |added| is_at_its_end(added.kind)),
                                Logical::pack_end,
                            )
                            .child(edge)
                            .test_support()
                            .into_any_element(),
                    );
                    before = Some((def.width, name));
                }
            }
        }
        if let Some(across) = frame.across {
            // The last column has an edge at its end too, or it could be no wider.
            let (line, name) = Self::end_of(before);
            let edge = Self::column_edge(LAST_EDGE, line, (EDGE_WIDTH, held), &name, t, cx);
            cells = Self::heads_across(across, cells, edge, cx);
        }
        let header = row_start()
            .id("file-list-header")
            .relative()
            .role(Role::Row)
            .aria_label(t!("Columns"))
            .aria_description(t!("Right-click for the columns to show and what to sort by"))
            .test_support()
            .h(rems(2.))
            .flex_none()
            .gap(space(ROOM))
            .px(space(ROOM))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted_foreground)
            .children(cells)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let on = this.on_head.take().map_or(OpenedOn::Header, OpenedOn::Column);
                    this.open_header_menu(event.position, on, window, cx);
                }),
            );
        self.takes_columns(header, t, cx).into_any_element()
    }

    /// The head over where each item is.
    fn where_head(view: &TabView) -> AnyElement {
        let label = if view.source.recycled() {
            t!("Deleted from")
        } else {
            t!("Folder")
        };
        let head = div()
            .id("file-list-where")
            .role(Role::ColumnHeader)
            .aria_label(label.clone());
        super::cells::where_track(head)
            .truncate()
            .child(label)
            .test_support()
            .into_any_element()
    }

    /// The line at the end of `column` where the list scrolls sideways, or of the names, and what ends there is called.
    fn end_of(column: Option<(Column, SharedString)>) -> (Line, SharedString) {
        match column {
            Some((column, name)) => (Line::After(Some(column)), name),
            None => (Line::After(None), t!("Name")),
        }
    }

    /// The heads of a list that scrolls sideways, of `cells`: the names' stays, and the others go by with their columns,
    /// `edge` after the last of them. The wheel does it over them too.
    fn heads_across(
        across: Across,
        mut cells: Vec<AnyElement>,
        edge: impl IntoElement,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let end = div().relative().flex_none().w(px(0.)).h_full().ms(-ROOM);
        cells.push(end.child(edge).into_any_element());
        let strip = across.strip("file-list-heads").children(cells.split_off(1));
        cells.push(across.window(strip).into_any_element());
        let list = cx.weak_entity();
        let wheel = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| Self::hears_sideways(list, hitbox.id, window),
        );
        cells.insert(0, wheel.absolute().size_full().into_any_element());
        cells
    }

    /// A header cell: a button that sorts by `key`, with the arrow when it is the sort.
    fn sort_cell(key: SortKey, label: &SharedString, sort: Sort, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = sort.key == key;
        let arrow = if sort.desc {
            IconName::ChevronDown
        } else {
            IconName::ChevronUp
        };
        let tip = t!("Sort by {name}", name = label.clone());
        head(key, label, tip, active, t)
            .on_click(cx.listener(move |this, _, _, cx| this.sort_by(key, cx)))
            .when(active, |this| this.child(icon(arrow).size(rems(0.875)).flex_none()))
    }

    /// The header cell of a plugin's column. It sorts as any other does, and has a sign where there is something to say of
    /// the column: all of it is being read for the sort, the plugin's code fails, or the person has to agree to the plugin
    /// first.
    fn added_cell(
        &self,
        frame: &Frame,
        added: &Added,
        sort: Sort,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let of = added.of;
        let key = SortKey::Plugin(of);
        let active = sort.key == key;
        let sign = |name| icon(name).size(rems(0.875)).flex_none();
        match self.columns.read(cx).stands(&frame.facts_key, of, cx) {
            Stands::Well => Self::sort_cell(key, &added.name, sort, t, cx),
            Stands::Reads => {
                let tip = t!("Sort by {name}", name = added.name.clone());
                let reads = div()
                    .id("file-list-column-reads")
                    .role(Role::ProgressIndicator)
                    .aria_label(t!("Loading {name}", name = added.name))
                    .test_support()
                    .flex_none()
                    .child(Spinner::new().xsmall());
                head(key, &added.name, tip, active, t)
                    .on_click(cx.listener(move |this, _, _, cx| this.sort_by(key, cx)))
                    .child(reads)
            }
            Stands::Fails(why) => head(key, &added.name, why, active, t)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.columns
                        .update(cx, |columns, cx| columns.renew(|column| column == of, cx));
                    if !active {
                        this.sort_by(key, cx);
                    }
                }))
                .child(sign(IconName::TriangleAlert).text_color(t.warning)),
            Stands::Asks => {
                let known = self.columns.read(cx).known(cx);
                let plugin = known.column(of).map(|(plugin, _)| plugin);
                let title = plugin.map_or_else(|| of.plugin(), Plugin::title);
                let title = SharedString::from(title.to_owned());
                let tip = if plugin.is_some_and(|plugin| known.is_agreed(plugin) && known.needs_engine(plugin)) {
                    waits_for_engine(&title)
                } else {
                    t!("The plugin “{name}” fills this column once you allow it.", name = title)
                };
                head(key, &added.name, tip, active, t)
                    .on_click(move |_, window, cx| allow(of.plugin().to_owned(), title.clone(), window, cx))
                    .child(sign(IconName::Puzzle))
            }
        }
    }

    /// The edge that is `line`, `outset` from the column after it, whose widths it changes as it is dragged ([`Line`]). A
    /// double-click gives the columns their usual widths back. A faint line shows where it is. All of it is lit under the
    /// pointer and while it is the one that is `held`, when the pointer may be elsewhere.
    fn column_edge(
        id: &str,
        line: Line,
        (outset, held): (f32, Option<Line>),
        label: &SharedString,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let held = held == Some(line);
        let lit = t.primary.opacity(0.4);
        let edge_id = SharedString::from(format!("file-list-edge-{id}"));
        let edge = div()
            .id(edge_id.clone())
            .role(Role::Splitter)
            .aria_orientation(Orientation::Vertical)
            .aria_label(t!("{name} column width", name = label))
            .aria_description(t!("double-click: as it was"))
            .tooltip(|window, cx| tooltip(t!("double-click: as it was"), window, cx))
            .absolute()
            .top_0()
            .h_full()
            .w(space(EDGE_WIDTH))
            .flex()
            .items_center()
            .justify_center()
            // The last column ends where the list does.
            .when(id != LAST_EDGE, |edge| {
                edge.child(div().w(px(1.)).h(rems(0.875)).bg(t.border))
            })
            .cursor_col_resize()
            .when(held, |edge| edge.bg(lit))
            .hover(|style| style.bg(lit));
        let edge = if i18n::is_rtl() {
            edge.right(space(-outset))
        } else {
            edge.left(space(-outset))
        };
        edge.on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                // Not a click on the button it sits on: that would sort.
                cx.stop_propagation();
                if window.clicks_on(edge_id.clone(), event.click_count) >= 2 {
                    let (before, after) = line.columns();
                    state::update(cx, |settings| {
                        for column in before.into_iter().chain(after) {
                            layout::set_saved_width(&mut settings.columns, column, None);
                        }
                        if line == Line::After(None) {
                            settings.columns.name = None;
                        }
                    });
                    return;
                }
                this.start_resize(line, event.position.x, window, cx);
            }),
        )
        .test_support()
    }

    /// A press on the edge `line`: the drag starts from the widths now of the columns beside it.
    fn start_resize(&mut self, line: Line, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let width = |column| f32::from(self.column_width(column, window, cx));
        let (before, after) = line.columns();
        let before = if line == Line::After(None) {
            // As wide as it is: a narrow pane has less for it than it asks for.
            self.frame.across.map(|across| f32::from(across.name))
        } else {
            before.map(width)
        };
        self.resizing = Some(Resize {
            line,
            from: x,
            start: (before, after.map(width)),
            now: None,
        });
        cx.notify();
    }

    /// The least that the names' column takes where the list scrolls sideways: being dragged, else as dragged before, else
    /// the room it keeps in any list.
    pub(super) fn name_width(&self, window: &Window, cx: &App) -> Pixels {
        let dragged = self
            .resizing
            .as_ref()
            .filter(|resize| resize.line == Line::After(None))
            .and_then(|resize| resize.now?.0);
        let saved = || state::settings(cx).columns.name.map(nearest_f32);
        match dragged.or_else(saved) {
            Some(width) => px(layout::clamp_name(width)),
            None => rems(layout::NAME_ROOM).to_pixels(window.rem_size()),
        }
    }

    /// A column's width now: being dragged, else as dragged before, else the usual one.
    pub(super) fn column_width(&self, name: Column, window: &Window, cx: &App) -> Pixels {
        if let Some(resize) = &self.resizing
            && let Some((before, after)) = resize.now
        {
            let columns = resize.line.columns();
            if let Some(after) = after.filter(|_| columns.1 == Some(name)) {
                return px(after);
            }
            if let Some(before) = before.filter(|_| columns.0 == Some(name)) {
                return px(before);
            }
        }
        if let Some(width) = layout::saved_width(&state::settings(cx).columns, name) {
            return px(nearest_f32(width));
        }
        let usual = match name {
            Column::Plugin(of) => {
                let (name, kind) = self.columns.read(cx).known(cx).about(of);
                layout::added_rems(&name, kind)
            }
            _ => layout::default_rems(name),
        };
        rems(usual).to_pixels(window.rem_size())
    }

    /// The pointer moved while an edge is held: the edge follows it, the columns beside it kept between the limits.
    pub(super) fn drag_resize(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.as_mut() else { return };
        // Dragged towards the start edge (left in English) the column widens, away from it the column narrows.
        let travelled = if i18n::is_rtl() {
            x - resize.from
        } else {
            resize.from - x
        };
        let travelled = f32::from(travelled);
        resize.now = Some(match (resize.line, resize.start) {
            (Line::After(None), (Some(name), _)) => (Some(layout::clamp_name(name - travelled)), None),
            (_, (Some(before), None)) => (Some(layout::clamp_width(before - travelled)), None),
            (_, (before, Some(after))) => {
                let (before, after) = layout::drag_line(before, after, travelled);
                (before, Some(after))
            }
            (_, (None, None)) => return,
        });
        cx.notify();
    }

    /// The edge is let go: the widths are kept, with the other settings.
    pub(super) fn end_resize(&mut self, cx: &mut Context<Self>) {
        let Some(resize) = self.resizing.take() else { return };
        if let Some((before, after)) = resize.now {
            let columns = resize.line.columns();
            state::update(cx, |settings| {
                for (column, width) in [(columns.0, before), (columns.1, after)] {
                    if let Some(column) = column {
                        layout::set_saved_width(&mut settings.columns, column, width.map(f64::from));
                    }
                }
                if resize.line == Line::After(None) {
                    settings.columns.name = before.map(f64::from);
                }
            });
        }
        cx.notify();
    }

    /// A click on a header button: the first click sorts by it (the biggest, longest or newest first where that is what
    /// is wanted), the next turns the order round.
    pub(super) fn sort_by(&mut self, key: SortKey, cx: &mut Context<Self>) {
        let Some(current) = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.sort) else {
            return;
        };
        let next = Sort {
            key,
            desc: match key {
                _ if current.key == key => !current.desc,
                SortKey::Plugin(of) => {
                    let (_, kind) = self.columns.read(cx).known(cx).about(of);
                    kind.begins_with_greatest()
                }
                _ => DESCENDING.contains(&key),
            },
        };
        self.arrange(cx, |explorer, cx| explorer.set_sort(next, cx));
    }

    /// Sorts or groups this list, or chooses its columns. That acts on the pane the keyboard is in: a choice at this header
    /// makes it that pane.
    pub(super) fn arrange(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            change(explorer, cx);
        });
    }

    /// What the header's menu is made of, opened `on` that, taken now so the menu can be built later.
    fn header_menu_data(&self, view: &TabView, on: OpenedOn, cx: &App) -> HeaderMenu {
        let plugins = self.columns.read(cx).known(cx).plugins().iter();
        let plugins = plugins.filter(|plugin| !plugin.columns.is_empty());
        let in_sight = self.frame.tracks.iter().filter_map(|track| match *track {
            Track::Column { id, .. } if !is_fixed(view) => {
                let added = self.frame.added.iter().find(|added| ColumnId::Plugin(added.of) == id);
                Some((id, head_label(id, view.source, added)))
            }
            _ => None,
        });
        HeaderMenu {
            moves: Moves {
                in_sight: in_sight.collect(),
                on,
            },
            added: plugins
                .map(|plugin| {
                    let column = |label: &String| {
                        let of = OfPlugin::new(&plugin.id, label)?;
                        Some((ColumnId::Plugin(of), plugin.say(label).to_owned().into()))
                    };
                    OfOne {
                        plugin: plugin.id.clone().into(),
                        title: plugin.title().to_owned().into(),
                        columns: plugin.columns.iter().filter_map(|about| column(&about.label)).collect(),
                    }
                })
                .collect(),
            columns: view.columns.clone(),
            sort: view.sort,
            folders_at: view.folders_at,
            group: view.group,
            // A search's or the Recycle Bin's columns are fixed; so is Group by in the grid.
            fixed: is_fixed(view),
            on_disk: {
                let tab = self.explorer.read(cx).pane_tab(self.pane);
                tab.is_some_and(|tab| tab.says_on_disk(state::settings(cx)))
            },
            like_others: view.own_view.then(|| like_others(view.kind)),
        }
    }

    /// Opens the header's menu under its start, where the right-click that opens it can't be made.
    pub fn choose_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.get();
        let inset = space(6.).to_pixels(window.rem_size());
        let start = if i18n::is_rtl() {
            area.right() - inset
        } else {
            area.left() + inset
        };
        self.open_header_menu(point(start, area.top()), OpenedOn::Keyboard, window, cx);
    }

    /// A right-click `on` a part of the header: its menu opens at the pointer, taking the keyboard.
    pub(super) fn open_header_menu(
        &mut self,
        at: Point<Pixels>,
        on: OpenedOn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The press that closed this menu is this click's own: it closes the menu, not opens it again.
        if self
            .header_dismissed
            .take()
            .is_some_and(|when| when.elapsed() < SAME_PRESS)
        {
            return;
        }
        let Some(view) = self.read_tab(cx) else { return };
        self.close_header_menu(cx);
        let data = self.header_menu_data(&view, on, cx);
        let nodes = visible_items(data.nodes());
        let menu = OpenMenu::open(nodes, t!("Columns"), at, Opens::Down, window, cx, Self::on_header_menu);
        self.header_menu = Some(HeaderOpen { menu, data });
        cx.notify();
    }

    /// Closes the header's menu without choosing anything.
    pub(super) fn close_header_menu(&mut self, cx: &mut Context<Self>) {
        if self.header_menu.take().is_some() {
            cx.notify();
        }
    }

    fn on_header_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.header_menu.take() else { return };
        cx.notify();
        match event {
            MenuViewEvent::Chose(run) => {
                if let Some(&pick) = run.picked::<HeaderPick>() {
                    self.header_pick(pick, &open.data, window, cx);
                }
            }
            MenuViewEvent::Dismissed => {
                // A press on the header closed the menu: that press's right-click is not to open it again.
                let area = self.area.get();
                let at = window.mouse_position();
                let height = rems(2.).to_pixels(window.rem_size());
                let on_header =
                    at.x >= area.left() && at.x <= area.right() && at.y < area.top() && at.y >= area.top() - height;
                if on_header {
                    self.header_dismissed = Some(Instant::now());
                }
            }
        }
    }

    /// Does what a chosen row of the header's menu says.
    fn header_pick(&mut self, pick: HeaderPick, data: &HeaderMenu, window: &mut Window, cx: &mut Context<Self>) {
        match pick {
            HeaderPick::Column(id) => {
                let is_shown = data.columns.contains(&id);
                let next = if is_shown {
                    data.columns.iter().copied().filter(|&c| c != id).collect()
                } else {
                    with_column(&data.columns, id)
                };
                cx.emit(FileListEvent::SetColumns { columns: next });
                // Nothing is in it before the person has agreed to the plugin.
                let known = self.columns.read(cx).known(cx);
                if let ColumnId::Plugin(of) = id
                    && !is_shown
                    && !known.runs(of.plugin())
                    && let Some((plugin, _)) = known.column(of)
                {
                    let title = plugin.title().to_owned().into();
                    allow(of.plugin().to_owned(), title, window, cx);
                }
            }
            HeaderPick::Move { id, to } => self.move_column(&data.columns, id, to, cx),
            HeaderPick::LikeOthers => cx.emit(FileListEvent::ResetFolderView),
            HeaderPick::Group(by) => self.arrange(cx, |explorer, cx| explorer.set_group(by, cx)),
            HeaderPick::Folders(at) => self.arrange(cx, |explorer, cx| explorer.set_folders_at(at, cx)),
            HeaderPick::Sort { key, column } => {
                if data.sort.key != key {
                    self.sort_by(key, cx);
                }
                // Sorted by a column that isn't shown: it shows.
                if let Some(id) = column.filter(|id| !data.fixed && !data.columns.contains(id)) {
                    cx.emit(FileListEvent::SetColumns {
                        columns: with_column(&data.columns, id),
                    });
                }
            }
        }
    }

    /// The header's menu, drawn in a layer over the window at the pointer, outside the list's flow.
    pub(super) fn header_menu_layer(&self) -> Option<AnyElement> {
        let open = self.header_menu.as_ref()?;
        Some(open.menu.layer().into_any_element())
    }

    /// The header's menu, for tests.
    #[cfg(test)]
    pub(super) fn header_menu_view(&self) -> Option<&Entity<crate::components::menus::MenuView>> {
        self.header_menu.as_ref().map(|open| open.menu.view())
    }
}

/// The button that is the head of the column called `label`, and does what `tip` says.
fn head(key: SortKey, label: &SharedString, tip: SharedString, is_active: bool, t: &Tokens) -> Stateful<Div> {
    row_start()
        .id(SharedString::from(format!("file-list-sort-{key:?}")))
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_description(tip.clone())
        .relative()
        .h_full()
        .gap(space(1.))
        .cursor_pointer()
        .hover(|style| style.text_color(t.foreground))
        .when(is_active, |this| this.text_color(t.foreground))
        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        .child(div().min_w_0().truncate().child(isolate(label.clone())))
}

/// What gives a folder the view that others of its `kind` have.
fn like_others(kind: FolderKind) -> SharedString {
    if kind == FolderKind::General {
        t!("Like other folders again")
    } else {
        t!(
            "Like other {kind} folders again",
            kind = i18n::translate(kind.def().label)
        )
    }
}

/// The header's menu on screen.
pub(super) struct HeaderOpen {
    menu: OpenMenu,
    data: HeaderMenu,
}

/// What a row of the header's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeaderPick {
    /// Shows or hides a column.
    Column(ColumnId),
    /// Puts the column `id` where `to` stands.
    Move {
        id: ColumnId,
        to: ColumnId,
    },
    /// "Like other folders again".
    LikeOthers,
    Group(GroupBy),
    /// Sorts by `key`; `column` is the column that sort is of, shown if it wasn't.
    Sort {
        key: SortKey,
        column: Option<ColumnId>,
    },
    /// Puts the folders there among the files.
    Folders(FoldersAt),
}

/// The columns of one plugin.
#[derive(Clone)]
struct OfOne {
    /// Its id.
    plugin: SharedString,
    title: SharedString,
    /// With the names they go by.
    columns: Vec<(ColumnId, SharedString)>,
}

/// The header's right-click menu: the columns to show and their order, Group by, Sort by.
#[derive(Clone)]
struct HeaderMenu {
    moves: Moves,
    /// The columns of each plugin that has some.
    added: Vec<OfOne>,
    columns: Vec<ColumnId>,
    sort: Sort,
    folders_at: Option<FoldersAt>,
    group: GroupBy,
    fixed: bool,
    /// What is taken up on the disk is said here.
    on_disk: bool,
    like_others: Option<SharedString>,
}

impl HeaderMenu {
    /// The rows, each carrying what choosing it does.
    fn nodes(&self) -> Vec<Node> {
        let mut nodes = self.moves.of_the_head();
        let row =
            |nodes: &mut Vec<Node>, label: SharedString, icon: IconName, check: Option<bool>, pick: HeaderPick| {
                let mut entry = Entry::pick(label, icon, pick);
                entry.check = check;
                nodes.push(Node::Item(entry));
            };
        let submenu = |label: SharedString, icon: Glyph, items: Vec<Node>| Node::Menu {
            label,
            icon: Some(icon),
            disabled: false,
            items,
        };
        let shown = |id: ColumnId| self.columns.contains(&id);
        let added = || self.added.iter().flat_map(|of_one| &of_one.columns);
        let own = COLUMN_ORDER.into_iter();
        let own = own.filter(|id| *id != ColumnId::OnDisk || self.on_disk);
        if !self.fixed {
            nodes.push(Node::Heading(t!("Columns")));
            for id in own.clone() {
                row(
                    &mut nodes,
                    i18n::translate(id.def().label),
                    IconName::Check,
                    Some(shown(id)),
                    HeaderPick::Column(id),
                );
            }
            for OfOne { plugin, title, columns } in &self.added {
                let mut items = Vec::new();
                for (id, name) in columns {
                    let pick = HeaderPick::Column(*id);
                    row(&mut items, name.clone(), IconName::Check, Some(shown(*id)), pick);
                }
                nodes.push(submenu(title.clone(), Glyph::Plugin(plugin.clone()), items));
            }
            nodes.extend(self.moves.of_any());
        }
        if let Some(label) = &self.like_others {
            row(
                &mut nodes,
                label.clone(),
                IconName::RotateCcw,
                None,
                HeaderPick::LikeOthers,
            );
        }
        // Sort by and Group by are submenus: the columns are what a right-click on the header is for.
        let mut grouping = Vec::new();
        for option in GROUP_BYS {
            row(
                &mut grouping,
                i18n::translate(option.label),
                IconName::Check,
                Some(self.group == option.by),
                HeaderPick::Group(option.by),
            );
        }
        let mut sorting = Vec::new();
        let mut keys: Vec<(SortKey, SharedString, Option<ColumnId>)> = vec![(SortKey::Name, t!("Name"), None)];
        for id in own.filter(|&id| !self.fixed || shown(id)) {
            keys.push((id.def().sort, i18n::translate(id.def().label), Some(id)));
        }
        // Plugins can have many, and most aren't for the files here: only those that are shown.
        keys.extend(
            added()
                .filter(|(id, _)| shown(*id))
                .map(|(id, name)| (id.def().sort, name.clone(), Some(*id))),
        );
        for (key, label, column) in keys {
            row(
                &mut sorting,
                label,
                IconName::Check,
                Some(self.sort.key == key),
                HeaderPick::Sort { key, column },
            );
        }
        if let Some(now) = self.folders_at {
            sorting.push(Node::Separator);
            for at in FoldersAt::ALL {
                row(
                    &mut sorting,
                    i18n::translate(at.label()),
                    IconName::Check,
                    Some(at == now),
                    HeaderPick::Folders(at),
                );
            }
        }
        nodes.push(submenu(t!("Sort by"), IconName::ArrowUpDown.into(), sorting));
        nodes.push(submenu(t!("Group by"), IconName::Layers.into(), grouping));
        nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    #[test]
    fn the_kind_of_the_other_folders_is_said_in_the_same_language() {
        let said = |language| speaking(language, || like_others(FolderKind::Music));
        assert_eq!(said(Language::En), "Like other Music folders again");
        assert_eq!(said(Language::Ru), "Снова как другие папки вида «Музыка»");
    }

    #[test]
    fn the_columns_menu_lists_label_tags_and_comment_and_group_by_lists_label() {
        let menu = HeaderMenu {
            moves: Moves {
                in_sight: Vec::new(),
                on: OpenedOn::Header,
            },
            added: Vec::new(),
            columns: vec![ColumnId::Modified],
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            folders_at: None,
            group: GroupBy::None,
            fixed: false,
            on_disk: false,
            like_others: None,
        };
        let nodes = menu.nodes();
        let top: Vec<String> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Item(entry) => Some(entry.label.to_string()),
                _ => None,
            })
            .collect();
        for column in ["Label", "Tags", "Comment"] {
            assert!(top.iter().any(|label| label == column), "{column} in {top:?}");
        }
        let group_by: Vec<String> = nodes
            .iter()
            .find_map(|node| match node {
                Node::Menu { label, items, .. } if label.as_ref() == "Group by" => Some(items),
                _ => None,
            })
            .map(|items| {
                items
                    .iter()
                    .filter_map(|node| match node {
                        Node::Item(entry) => Some(entry.label.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert!(group_by.iter().any(|label| label == "Label"), "{group_by:?}");
    }
}
