//! Settings → Right-click menu: the rows of Glint's menus, each with a switch, in an order that can be changed.
//!
//! The list is folded away until it is asked for. It has the rows of one menu at a time, with the lines and headings
//! between them, and below its heading what is under More. A row goes up or down by its two buttons, by Alt+Shift with Up
//! or Down, or by dragging it: a line shows where it would land, and near the page's edge it scrolls the page.
//!
//! What may stand where, and what a menu does with it, is [`glint_model::menu_rows`].

use super::widgets;
use crate::actions::CommandPalette;
use crate::components::autoscroll;
use crate::components::held_files::edge_speed;
use crate::components::keyed::keyed;
use crate::components::sidebar::chip;
use crate::frames::{Frames, each_frame};
use crate::kit::prelude::*;
use crate::plugins;
use crate::{i18n, state, t, theme};
use glint_model::menu_rows::{MenuLayout, MenuRow, RowMenu, Slot, Spot};
use glint_model::plugins::Plugin;
use std::time::Duration;

/// The section's name.
pub(super) const SECTION: &str = "menu-rows";

/// Whether `section` ("settings-menu-rows" or "menu-rows") is this one.
pub(super) fn is_section(section: &str) -> bool {
    section.strip_prefix("settings-").unwrap_or(section) == SECTION
}
/// How far a row is pulled before it is dragged, so that a press on it stays a press.
const DRAG_AFTER: f32 = 4.;

actions!(
    glint_settings_menu_rows,
    [
        /// Puts the row that the keyboard is in one place up.
        RowUp,
        /// The same, down.
        RowDown
    ]
);

/// Set once the keys are bound.
struct Bound;
impl Global for Bound {}

/// Binds the keys that move a row, once per app.
fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("alt-shift-up", RowUp, Some("MenuRow")),
        KeyBinding::new("alt-shift-down", RowDown, Some("MenuRow")),
    ]);
}

/// A row that is dragged (GPUI's drag payload).
struct DraggedRow {
    /// Its place in the menu's whole order.
    from: usize,
    name: SharedString,
}

/// What follows the pointer while a row is dragged.
struct RowChip(SharedString);

impl Render for RowChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        chip(None, self.0.clone(), cx)
    }
}

/// The page scrolls under a row that is dragged to its edge.
struct Scrolling {
    /// Pixels a second, up below zero.
    speed: f32,
    _frames: Frames,
}

/// The list of the menus' rows.
pub(crate) struct MenuRowList {
    /// Whether the list is unfolded.
    open: bool,
    /// The menu whose rows it has.
    menu: RowMenu,
    /// The gap that the row being dragged would land in, counted in the whole order.
    lands: Option<usize>,
    scrolling: Option<Scrolling>,
    /// The page's scroll.
    scroll: ScrollHandle,
}

/// What the list says of one row.
struct RowWords {
    code: String,
    title: SharedString,
    when: Option<SharedString>,
    icon: IconName,
}

impl RowWords {
    fn of(row: MenuRow, when: Option<&'static str>) -> Self {
        Self {
            code: row.code().to_owned(),
            title: i18n::translate(row.title()),
            when: when.map(i18n::translate),
            icon: icon_of(row),
        }
    }
}

/// The picture that a row has in the menus.
fn icon_of(row: MenuRow) -> IconName {
    use IconName as I;
    use MenuRow as R;
    match row {
        R::Buttons => I::Scissors,
        R::Labels | R::Marks => I::Tag,
        R::Open | R::Extracted => I::FolderOpen,
        R::FileLocation => I::FolderInput,
        R::ForgetRecent | R::History => I::ClockArrowLeft,
        R::Extract | R::ExtractInside | R::Versions => I::ArchiveRestore,
        R::ItsApp | R::OpenWith | R::ArchiveWith | R::NewWindow | R::OpenIn => I::AppWindow,
        R::NewTab | R::ArchiveInTab => I::SquarePlus,
        R::OtherPane => I::ArrowRightLeft,
        R::SideBySide => I::Columns2,
        R::Terminal | R::Commands => I::SquareTerminal,
        R::Editor => I::Code,
        R::QuickLook => I::Eye,
        R::RotateRight => I::RotateCwSquare,
        R::RotateLeft => I::RotateCcwSquare,
        R::Desktop => I::Wallpaper,
        R::TextInPicture => I::ScanText,
        R::AsAdmin => I::ShieldCheck,
        R::Unblock => I::LockOpen,
        R::Mount => I::Disc3,
        R::KeepOnDevice => I::CloudDownload,
        R::FreeSpace => I::CloudOff,
        R::SendTo | R::MoveAcross => I::FolderOutput,
        R::CopyAcross => I::CopyPlus,
        R::GroupMany | R::GroupOne | R::NewFolder => I::FolderPlus,
        R::TakeOut => I::FolderUp,
        R::Compress | R::AsArchive => I::FileArchive,
        R::Compare => I::GitCompareArrows,
        R::FolderIcon => I::Palette,
        R::RenameMany | R::RenameManyAs | R::RenameFolder | R::RenameOneAs | R::NamePin => I::PenLine,
        R::More | R::WindowsMenu => I::Ellipsis,
        R::Properties => I::Info,
        R::CopyPicture => I::Copy,
        R::Wallpaper => I::Images,
        R::ShowInExplorer | R::OpenInExplorer => I::FolderSearch,
        R::SlashedPath => I::ClipboardCopy,
        R::SearchHere => I::Search,
        R::DiskUsage => I::LayoutDashboard,
        R::Inspect => I::ScanSearch,
        R::CleanUp => I::BrushCleaning,
        R::EditConnection => I::PlugZap,
        R::RemoveConnection => I::Trash,
        R::New => I::FilePlus,
        R::Paste | R::PasteQueued => I::ClipboardPaste,
        R::SelectAll | R::Reselect => I::ListChecks,
        R::View => I::LayoutGrid,
        R::SortBy => I::ArrowUpDown,
        R::GroupBy => I::ListTree,
        R::FolderSizes => I::HardDrive,
        R::PasteLink => I::Link,
        R::TimeMachine => I::RotateCcwClock,
        R::Eject => I::Unplug,
        R::HidePlace => I::EyeOff,
        R::PinUp => I::ArrowUp,
        R::PinDown => I::ArrowDown,
        R::PinElsewhere => I::PanelLeft,
    }
}

/// The ids and names of the plugins, whose rows can be put in order too.
fn plugins_now(cx: &mut App) -> Vec<(String, SharedString)> {
    let known = plugins::known(cx);
    let named = |plugin: &Plugin| (plugin.id.clone(), plugin.title().to_owned().into());
    let plugins = known.read(cx).plugins();
    plugins
        .iter()
        .filter(|plugin| !plugin.commands.is_empty())
        .map(named)
        .collect()
}

fn ids(plugins: &[(String, SharedString)]) -> Vec<&str> {
    plugins.iter().map(|(id, _)| id.as_str()).collect()
}

/// Where a row that comes from `from` goes when it lands in the `gap`: it leaves room itself. None where it stands.
fn place_in(gap: usize, from: usize) -> Option<usize> {
    let to = if gap > from { gap - 1 } else { gap };
    (to != from).then_some(to)
}

impl MenuRowList {
    pub(super) fn new(scroll: ScrollHandle, open: bool, cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        cx.observe_global::<state::UiState>(|_, cx| cx.notify()).detach();
        Self {
            open,
            menu: RowMenu::Files,
            lands: None,
            scrolling: None,
            scroll,
        }
    }

    /// Unfolds the list.
    pub(super) fn unfold(&mut self, cx: &mut Context<Self>) {
        self.open = true;
        cx.notify();
    }

    /// Changes what is kept of the menu shown.
    fn change(&self, cx: &mut App, change: impl FnOnce(&mut MenuLayout)) {
        let menu = self.menu;
        state::update(cx, |settings| change(settings.menu_rows.of_mut(menu)));
    }

    /// Puts what is at `from` in the whole order at `to`.
    fn put(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let (menu, plugins) = (self.menu, plugins_now(cx));
        self.change(cx, |layout| layout.move_to(menu, &ids(&plugins), from, to));
        cx.notify();
    }

    /// A row is dragged at `y` over what is at `at` in the whole order, which is in `bounds`.
    fn dragged_over(&mut self, at: usize, y: Pixels, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let lands = Some(if y < bounds.center().y { at } else { at + 1 });
        if self.lands != lands {
            self.lands = lands;
            cx.notify();
        }
    }

    /// Scrolls the page under a row that is held near its top or bottom, at `y`.
    fn scroll_at(&mut self, y: Pixels, window: &Window, cx: &Context<Self>) {
        let (area, rem) = (self.scroll.bounds(), window.rem_size());
        let speed = edge_speed((y - area.origin.y) / rem, area.size.height / rem) * f32::from(rem);
        if speed == 0. {
            self.scrolling = None;
        } else if let Some(scrolling) = &mut self.scrolling {
            scrolling.speed = speed;
        } else {
            self.scrolling = Some(Scrolling {
                speed,
                _frames: each_frame(Self::step, window, cx),
            });
        }
    }

    /// One step of the scrolling. The row is held over others then, so the list hears of it once more.
    fn step(&mut self, since: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let speed = self.scrolling.as_ref().map(|scrolling| scrolling.speed);
        let Some(speed) = speed.filter(|_| cx.has_active_drag()) else {
            self.scrolling = None;
            return;
        };
        if !autoscroll::scroll_by(&self.scroll, speed * since.as_secs_f32()) {
            return;
        }
        cx.notify();
        window.defer(cx, |window, cx| {
            if cx.has_active_drag() {
                let still = MouseMoveEvent {
                    position: window.mouse_position(),
                    pressed_button: Some(MouseButton::Left),
                    modifiers: window.modifiers(),
                };
                window.dispatch_event(PlatformInput::MouseMove(still), cx);
            }
        });
    }

    /// The switch of the row called `code`.
    fn switch(words: &RowWords, layout: &MenuLayout, cx: &Context<Self>) -> Switch {
        let code = words.code.clone();
        Switch::new(widgets::id(&["settings-switch-menurow", &words.code]))
            .checked(!layout.is_hidden(&words.code))
            .accessibility_label(t!("Show “{name}”", name = words.title.clone()))
            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                this.change(cx, |layout| layout.set_hidden(&code, !*on));
                cx.notify();
            }))
    }

    /// The box of a row with its picture and its words, without what can be done with it. One that isn't in the menu,
    /// `faded`, is paler.
    fn row_box(words: &RowWords, faded: bool, t: &theme::Tokens) -> Stateful<Div> {
        let title = div()
            .w_full()
            .truncate()
            .text_start()
            .text_size(theme::size::SM)
            .child(words.title.clone());
        let when = words.when.clone().map(|when| {
            div()
                .text_size(theme::size::XS)
                .text_start()
                .text_color(t.muted_foreground)
                .child(when)
        });
        let picture = icon(words.icon).size_4().flex_none().text_color(t.muted_foreground);
        let text = col().flex_1().min_w_0().align_start().child(title).children(when);
        row_start()
            .id(widgets::id(&["settings-menurow", &words.code]))
            .role(Role::Group)
            .aria_label(words.title.clone())
            .w_full()
            .gap(space(2.))
            .px(space(4.))
            .py(space(1.))
            .min_h(space(10.))
            .items_center()
            .child(picture.when(faded, |picture| picture.opacity(0.5)))
            .child(text.when(faded, |text| text.opacity(0.5)))
    }

    /// The row at `at` in the whole order, between those at `above` and `below` that the list shows.
    fn row(
        words: &RowWords,
        (above, at, below): (Option<usize>, usize, Option<usize>),
        faded: bool,
        layout: &MenuLayout,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let button = |what: &str, sign, name, to: Option<usize>, cx: &mut Context<Self>| {
            widgets::icon_button(&format!("menurow-{what}-{}", words.code), sign, name)
                .disabled(to.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(to) = to {
                        this.put(at, to, cx);
                    }
                }))
        };
        let group = widgets::id(&["settings-menurow-group", &words.code]);
        let buttons = row_start()
            .id(widgets::id(&["settings-menurow-buttons", &words.code]))
            .flex_none()
            .opacity(0.)
            .group_hover(group.clone(), |buttons| buttons.opacity(1.))
            .focus_within(|buttons| buttons.opacity(1.))
            .child(button("up", IconName::ChevronUp, t!("Move up"), above, cx))
            .child(button("down", IconName::ChevronDown, t!("Move down"), below, cx));
        let dragged = DraggedRow {
            from: at,
            name: words.title.clone(),
        };
        let accent = t.accent;
        Self::row_box(words, faded, t)
            .test_support()
            .group(group)
            .aria_description(t!("Alt+Shift+Up and Alt+Shift+Down move it"))
            .key_context("MenuRow")
            .on_action(cx.listener(move |this, _: &RowUp, _, cx| {
                if let Some(above) = above {
                    this.put(at, above, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &RowDown, _, cx| {
                if let Some(below) = below {
                    this.put(at, below, cx);
                }
            }))
            .hover(move |row| row.bg(accent))
            .cursor_grab()
            .drag_after(px(DRAG_AFTER))
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| RowChip(dragged.name.clone())))
            .child(buttons)
            .child(div().flex_none().child(Self::switch(words, layout, cx)))
            .child(
                icon(IconName::GripVertical)
                    .size(space(3.5))
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .into_any_element()
    }

    /// The words over a part of the list.
    fn heading(slot: &str, words: SharedString, t: &theme::Tokens) -> AnyElement {
        div()
            .id(widgets::id(&["settings-menurow-heading", slot]))
            .role(Role::Heading)
            .aria_label(words.clone())
            .test_support()
            .px(space(4.))
            .pt(space(2.))
            .pb(space(0.5))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_start()
            .text_color(t.muted_foreground)
            .child(words)
            .into_any_element()
    }

    /// The rows that stay at the top of `menu`, which can be hidden and not moved.
    fn first_rows(menu: RowMenu, layout: &MenuLayout, t: &theme::Tokens, cx: &Context<Self>) -> Vec<AnyElement> {
        let first = menu.usual().iter().filter_map(|slot| match *slot {
            Slot::Row(row, when) if row.is_first() => Some(RowWords::of(row, when)),
            _ => None,
        });
        first
            .map(|words| {
                let switch = div().flex_none().child(Self::switch(&words, layout, cx));
                Self::row_box(&words, layout.is_hidden(&words.code), t)
                    .test_support()
                    .child(switch)
                    // As wide as the sign that the rows below are dragged by.
                    .child(div().flex_none().w(space(3.5)))
                    .into_any_element()
            })
            .collect()
    }

    /// `content`, which is at `at` in the whole order, in a place that a dragged row can land before or, for the last one,
    /// after. `key` is its name.
    fn landing(
        &self,
        key: &str,
        at: usize,
        is_last: bool,
        content: AnyElement,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lands = self.lands.filter(|_| cx.has_active_drag());
        let line = |line: Div| {
            line.absolute()
                .left(space(4.))
                .right(space(4.))
                .h(px(2.))
                .rounded_full()
                .bg(t.primary)
        };
        div()
            .id(widgets::id(&["settings-menurow-place", key]))
            .relative()
            .w_full()
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedRow>, _, cx| {
                if event.is_hovered {
                    this.dragged_over(at, event.event.position.y, event.bounds, cx);
                }
            }))
            .child(content)
            .when(lands == Some(at), |place| place.child(line(div()).top(px(-1.))))
            .when(is_last && lands == Some(at + 1), |place| {
                place.child(line(div()).bottom(px(0.)))
            })
            .into_any_element()
    }

    /// The rows of the menu shown.
    fn list(&self, layout: &MenuLayout, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (menu, plugins) = (self.menu, plugins_now(cx));
        let order = layout.whole(menu, &ids(&plugins));
        let first = Self::first_rows(menu, layout, t, cx);
        let words_of = |code: &str| match menu.read(code) {
            Spot::Row(row, when) => Some(RowWords::of(row, when)),
            Spot::Plugin(id) => {
                let (_, title) = plugins.iter().find(|(here, _)| here == id)?;
                Some(RowWords {
                    code: code.to_owned(),
                    title: title.clone(),
                    when: Some(t!("Of a plugin, for the files or folders it is made for")),
                    icon: IconName::Puzzle,
                })
            }
            _ => None,
        };
        let shown = shown(menu, &order, |code| words_of(code).is_some());
        let mut rows: Vec<AnyElement> = Vec::new();
        for (nth, &at) in shown.iter().enumerate() {
            let Some(code) = order.get(at) else { continue };
            // A row takes the keyboard along to where it goes, so it is told by its name and not by its place.
            let mut key = code.clone();
            let content = match menu.read(code) {
                Spot::Line => {
                    key = format!("line-{at}");
                    div()
                        .py(space(1.))
                        .child(div().mx(space(4.)).h(px(1.)).bg(t.border))
                        .into_any_element()
                }
                Spot::Heading(heading) => Self::heading(code, i18n::translate(heading.title()), t),
                Spot::UnderMore => Self::heading(code, t!("Under More"), t),
                _ => {
                    let Some(words) = words_of(code) else { continue };
                    let above = nth.checked_sub(1).and_then(|above| shown.get(above)).copied();
                    let below = shown.get(nth + 1).copied();
                    let faded = layout.is_out(menu, &order, code);
                    Self::row(&words, (above, at, below), faded, layout, t, cx)
                }
            };
            rows.push(self.landing(&key, at, nth + 1 == shown.len(), content, t, cx));
        }
        col()
            .id("settings-menurow-list")
            .role(Role::Group)
            .aria_label(i18n::translate(menu.title()))
            .test_support()
            .w_full()
            .py(space(1.))
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedRow>, window, cx| {
                this.scroll_at(event.event.position.y, window, cx);
                if !event.is_hovered && this.lands.take().is_some() {
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedRow, _, cx| {
                this.scrolling = None;
                let to = this.lands.take().and_then(|gap| place_in(gap, dragged.from));
                if let Some(to) = to {
                    this.put(dragged.from, to, cx);
                }
                cx.notify();
            }))
            .children(first)
            .child(div().py(space(1.)).child(div().mx(space(4.)).h(px(1.)).bg(t.border)))
            .children(rows)
            .into_any_element()
    }
}

/// The places in `order` that the list shows something for: a step up or down passes over the others, which are the rows of
/// plugins that aren't there and of another version, and a line right after a line. `is_there` answers for a plugin's row.
fn shown(menu: RowMenu, order: &[String], is_there: impl Fn(&str) -> bool) -> Vec<usize> {
    let mut shown = Vec::new();
    let mut after_line = true;
    for (at, code) in order.iter().enumerate() {
        let spot = menu.read(code);
        let is_line = spot == Spot::Line;
        let is_shown = match spot {
            Spot::Line => !after_line,
            Spot::Unknown => false,
            Spot::Plugin(_) => is_there(code),
            Spot::Row(..) | Spot::Heading(_) | Spot::UnderMore => true,
        };
        if is_shown {
            shown.push(at);
            after_line = is_line;
        }
    }
    shown
}

impl Render for MenuRowList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let layout = state::settings(cx).menu_rows.of(self.menu).clone();
        let open = self.open;
        let label = if open {
            t!("Hide the list")
        } else {
            t!("Choose the rows")
        };
        let fold = widgets::button("menu-rows", label, None).on_click(cx.listener(|this, _, _, cx| {
            this.open = !this.open;
            cx.notify();
        }));
        let mut rows = vec![widgets::setting_row(
            t!("Rows of the menu"),
            Some(keyed(
                "Switch off what you don't need, and drag the rows into the order you like. A row that is switched off still works by its keys, and {0} finds it",
                &[&CommandPalette],
            )),
            vec![fold.into_any_element()],
            &t,
        )];
        if open {
            let options = RowMenu::ALL.map(|menu| (menu, i18n::translate(menu.title())));
            let list = cx.entity().downgrade();
            let choice = widgets::segmented(
                "menu-rows",
                t!("Menu"),
                &self.menu,
                options.into(),
                move |menu, _, cx| {
                    list.update(cx, |this, cx| {
                        this.menu = menu;
                        cx.notify();
                    })
                    .ok();
                },
                cx,
            );
            let reset = widgets::button("menu-rows-reset", t!("Back to how it was"), Some(IconName::RotateCcw))
                .disabled(layout.is_usual())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change(cx, |layout| *layout = MenuLayout::default());
                    cx.notify();
                }));
            rows.push(
                row_start()
                    .flex_wrap()
                    .justify_between()
                    .gap(space(2.))
                    .px(space(4.))
                    .py(space(3.))
                    .child(choice)
                    .child(reset)
                    .into_any_element(),
            );
            rows.push(self.list(&layout, &t, cx));
        }
        rows.push(widgets::switch_row(
            "menus-past-window",
            t!("Menus may go past the window"),
            Some(t!(
                "In a low or narrow window, a right-click menu then opens at its full height, over what is beside Glint. While a screen reader runs, it stays in the window"
            )),
            state::settings(cx).right_click.past_window,
            false,
            |on, _, cx| state::update(cx, |s| s.right_click.past_window = on),
            &t,
        ));
        widgets::section(SECTION, t!("Glint's menu"), None, rows, &t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_passes_over_what_is_not_there_and_a_second_line() {
        let order = [
            "-",
            "open",
            "-",
            "plugin:gone",
            "-",
            "aRowOfLater",
            "plugin:git",
            "properties",
        ]
        .map(str::to_owned);
        let shown = shown(RowMenu::Files, &order, |code| code == "plugin:git");
        assert_eq!(shown, [1, 2, 6, 7]);
    }

    #[test]
    fn a_row_leaves_room_where_it_came_from() {
        assert_eq!(place_in(0, 3), Some(0));
        assert_eq!((place_in(3, 3), place_in(4, 3)), (None, None));
        assert_eq!(place_in(5, 3), Some(4));
    }
}
