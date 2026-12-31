//! The columns drawn: the rows of a side column, its list, the frames and headers, and the three columns.

use super::{
    AnyElement, App, ClickEvent, ColumnsView, Context, Div, DropOver, FileEntry, FluentBuilder as _, FontWeight,
    IconName, InteractiveElement as _, IntoElement as _, KeyDownEvent, MouseButton, MouseDownEvent, NEXT_WIDTH,
    PARENT_WIDTH, ParentElement as _, Path, Range, Role, ScrollableElement as _, SharedString, Spinner, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Which, Window, WindowControlArea, calm, col, div,
    explorer, faded, format_count, i18n, icon, into_text, isolate, rems, row_start, same_item, space, state, t, theme,
    uniform_list,
};
use crate::components::dragged_mark;
use crate::components::file_grid::thumbnail::picture_of;
use crate::components::file_list::name_line::name_line;
use crate::components::held_files::spring_bar;
use crate::components::menus::tooltip_under;
use crate::components::shown_name::shown_name;
use crate::kit::{LineAt, ReadOut as _, edge_line};
use crate::theme::{Region, region};
use glint_model::file_types::kind_of;

/// What sets a row apart from the others.
struct Marks {
    /// The keyboard is on it.
    under_cursor: bool,
    /// It is the folder that the tab shows.
    current: bool,
    /// How faint it is, if at all: a hidden item, or one that was cut.
    faint: Option<f32>,
}

impl ColumnsView {
    /// The rows `range` of a side column.
    pub(super) fn rows(
        &mut self,
        which: Which,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let cut = explorer(cx).read(cx).cut_paths().clone();
        let side = self.side(which);
        let has_keyboard = side.focus.is_focused(window);
        range
            .filter_map(|index| {
                let entry = side.entry(index)?;
                let marks = Marks {
                    under_cursor: has_keyboard && side.cursor == index,
                    current: which == Which::Parent && self.holds_the_tab(entry),
                    faint: faded(entry, &cut, None),
                };
                // What is marked with a whole color is made in the colors that go with that.
                if marks.current && theme::marks_are_solid(cx) {
                    let row = region::on(Region::Mark, || {
                        let t = theme::tokens(cx).clone();
                        self.row(which, (index, entry), &marks, &t, cx)
                    });
                    return Some(row.into_any_element());
                }
                Some(self.row(which, (index, entry), &marks, &t, cx))
            })
            .collect()
    }

    /// Whether `entry` is the folder the tab shows.
    fn holds_the_tab(&self, entry: &FileEntry) -> bool {
        self.tab_location
            .as_ref()
            .is_some_and(|open| same_item(&entry.path, Path::new(&open.os_text())))
    }

    /// One row of a side column: the item's picture and name.
    fn row(
        &self,
        which: Which,
        (index, entry): (usize, &FileEntry),
        &Marks {
            under_cursor,
            current,
            faint,
        }: &Marks,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art_px = (theme::rem_size(cx) * 1.125).round();
        let rtl = i18n::is_rtl();
        let lit = self.drop_over == Some(DropOver::Row(which, index));
        let name = shown_name(entry, cx);
        let label = match which {
            Which::Parent => t!("{name}, in the folder above", name = name),
            Which::Next => t!("{name}, in the focused folder", name = name),
        };
        let (id, light) = match which {
            Which::Parent => ("columns-parent-row", "columns-parent-mark"),
            Which::Next => ("columns-next-row", "columns-next-mark"),
        };
        let (id, light) = ((id, index), (light, index));
        let glyph = picture_of(entry, art_px, cx);
        let here = theme::selected_mark(false, cx);
        let view = cx.entity();
        let (accent, ring, primary, muted) = (t.accent, t.ring, t.primary, t.muted_foreground);
        let opening = lit && self.held.waits_for() == Some(entry.path.as_path());
        let (name, tip) = name_line(
            entry,
            move |cx, away| view.read(cx).side(which).entry(index.checked_add_signed(away)?),
            cx,
        );
        Self::pressable(row_start().id(id), which, index, cx)
            .role(Role::ListBoxOption)
            .aria_selected(current)
            .when(under_cursor, StatefulInteractiveElement::aria_active_descendant)
            .aria_label(label)
            .aria_description(SharedString::from(into_text(entry.path.clone())))
            .tooltip(tip)
            .test_support()
            .h(space(7.))
            .w_full()
            .flex_none()
            .gap(space(2.))
            .px(space(2.))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(if under_cursor {
                ring
            } else {
                gpui_kit::transparent_black()
            })
            .text_size(theme::size::SM)
            .cursor_pointer()
            .hover(move |style| style.bg(accent))
            .when(current, |row| {
                row.bg(here.fill)
                    .font_weight(FontWeight::MEDIUM)
                    .children(here.line.map(|line| edge_line(line, LineAt::Start)))
                    .children(here.trim(theme::size::RADIUS_SM.now(), cx))
            })
            .when(current && !under_cursor, |row| row.border_color(here.edge))
            .when(lit, |row| row.bg(primary.opacity(0.3)).border_color(primary))
            .when(!entry.dir, |row| row.text_color(muted))
            .when_some(theme::name_tone(kind_of(entry), cx), Styled::text_color)
            .when_some(faint, Styled::opacity)
            .when(opening, |row| row.child(spring_bar("columns-spring", primary)))
            .children(dragged_mark::light(
                light,
                (entry, false),
                self.onto.as_ref().filter(|(of, _)| *of == which).map(|(_, onto)| onto),
                theme::size::RADIUS_SM.now(),
                cx,
            ))
            .child(glyph)
            .child(name.flex_1())
            .when(entry.dir, |row| {
                row.child(
                    icon(if rtl {
                        IconName::ChevronLeft
                    } else {
                        IconName::ChevronRight
                    })
                    .size(rems(0.875))
                    .opacity(0.5)
                    .flex_none(),
                )
            })
            .into_any_element()
    }

    /// What clicking, pressing and hovering the row `index` do.
    fn pressable(row: Stateful<Div>, which: Which, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        row.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.row_clicked(which, index, event, window, cx);
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, _| {
                this.row_pressed(which, index, event.position);
            }),
        )
        .window_control_area(WindowControlArea::DragOut)
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.row_menu(which, index, event.position, event.modifiers.shift, window, cx);
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                this.middle_down(which, Some(index), event.position, window, cx);
            }),
        )
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.rest_on_row(which, index, *hovered, cx);
        }))
    }

    /// What a column says where it has no rows: that its folder is still read, why it can't be, or that nothing is in it.
    /// The same looks as the list's and the grid's messages.
    fn message(&self, which: Which, cx: &App) -> Option<AnyElement> {
        let t = theme::tokens(cx);
        let side = self.side(which);
        let message = if let Some(why) = side.failure.clone() {
            // A folder that cannot be read is not an empty one, as the list says.
            calm::centered(t, "columns-failed")
                .tells(Role::Alert, t!("Can't open this folder"))
                .aria_description(why.clone())
                .test_support()
                .child(icon(IconName::TriangleAlert).size(rems(1.5)).text_color(t.destructive))
                .child(calm::title(t, t!("Can't open this folder")))
                .child(div().max_w(rems(24.)).child(isolate(why)))
                .into_any_element()
        } else if side.is_reading() {
            let reading = row_start()
                .gap(space(2.))
                .child(Spinner::new().color(t.primary))
                .child(t!("Loading…"));
            let reading = calm::centered(t, "columns-loading")
                .role(Role::Status)
                .aria_label(t!("Loading…"))
                .test_support()
                .child(reading);
            calm::after_a_beat("columns-loading", reading, cx.reduce_motion())
        } else if which == Which::Next
            && let Some(rows) = side.rows.as_ref().filter(|rows| rows.is_empty())
        {
            let (picture, text) = if rows.hidden > 0 {
                (IconName::EyeOff, t!("This folder only has hidden items."))
            } else {
                (IconName::Folder, t!("It's empty"))
            };
            calm::centered(t, "columns-empty")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(calm::faded(t, picture))
                .child(calm::title(t, text))
                .into_any_element()
        } else {
            return None;
        };
        Some(div().absolute().inset_0().child(message).into_any_element())
    }

    /// A side column's list: virtualized, with its scrollbar, and the cursor keys. It is there without rows too, so that
    /// the keyboard isn't lost while a folder is read, and files can be dropped.
    pub(super) fn list(&mut self, which: Which, cx: &mut Context<Self>) -> AnyElement {
        let side = self.side(which);
        let count = side.count();
        let (scroll, typed) = (side.scroll.clone(), side.typed.clone());
        let (id, list_id, drop_id, label) = match which {
            Which::Parent => (
                "columns-parent-box",
                "columns-parent-list",
                "columns-parent-drop",
                t!("Items in the folder above"),
            ),
            Which::Next => (
                "columns-next-box",
                "columns-next-list",
                "columns-next-drop",
                t!("Items in the focused folder"),
            ),
        };
        let list = uniform_list(
            list_id,
            count,
            cx.processor(move |this, range, window, cx| this.rows(which, range, window, cx)),
        )
        .track_scroll(&scroll)
        .size_full();
        let focus = side.focus.clone();
        let (ring, dropping) = (theme::tokens(cx).ring, self.drop_over == Some(DropOver::Column(which)));
        let list = dragged_mark::takes(Self::takes_files(div().id(drop_id), which, cx), which, cx)
            .test_support()
            .size_full()
            .child(list);
        div()
            .id(id)
            .role(Role::ListBox)
            .aria_label(label)
            .test_support()
            .track_focus(&focus)
            .key_context("ColumnsColumn")
            .on_key_down(
                cx.listener(move |this, event: &KeyDownEvent, window, cx| this.on_key(which, event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.column_menu(which, event.position, event.modifiers.shift, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.middle_down(which, None, event.position, window, cx);
                }),
            )
            .border_1()
            .border_color(if dropping { ring } else { gpui_kit::transparent_black() })
            .relative()
            .min_h_0()
            .flex_1()
            .p(space(1.))
            .child(list)
            .children(self.message(which, cx))
            .child(typed)
            .vertical_scrollbar(&scroll)
            .into_any_element()
    }

    /// A column's frame: its width, which gives way in a pane too narrow for the three columns
    /// ([`super::CENTER_WIDTH`]), and a border on its end edge (`faces_end`, the parent's `border-e`) or its start edge
    /// (the next column's `border-s`).
    pub(super) fn frame(id: &'static str, label: SharedString, width: f32, faces_end: bool, cx: &App) -> Stateful<Div> {
        let t = theme::tokens(cx);
        let mut frame = col()
            .id(id)
            .role(Role::Group)
            .aria_label(label)
            .h_full()
            .w(rems(width))
            .min_w_0()
            .flex_grow_0()
            .flex_shrink(1.)
            .overflow_hidden()
            .border_color(t.border);
        // `border-e` / `border-s`: the right edge in English for the end, the left in Arabic.
        frame = if faces_end == i18n::is_rtl() {
            frame.border_l_1()
        } else {
            frame.border_r_1()
        };
        frame
    }

    /// A column's title: `px-3 py-1.5 text-xs font-semibold`, truncated.
    pub(super) fn header(id: &'static str, text: String, tip: String, cx: &App) -> Stateful<Div> {
        let t = theme::tokens(cx);
        let (label, tip) = (SharedString::from(text.clone()), isolate(tip));
        div()
            .id(id)
            .role(Role::Heading)
            .aria_label(label)
            .tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
            .flex_none()
            .border_b_1()
            .border_color(t.border)
            .px(space(3.))
            .py(space(1.5))
            .truncate()
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.muted_foreground)
            .child(isolate(text))
    }

    pub(super) fn parent_column(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let parent = self.parent.location.as_ref()?;
        // The header shows the folder's name, and its path in the tip.
        let path = parent.text().into_owned();
        let name = match parent.base_name() {
            name if name.is_empty() => path.clone(),
            name => name.into_owned(),
        };
        let is_headed = !state::settings(cx).hides.column_heads;
        let header = is_headed.then(|| Self::header("columns-parent-header", name.clone(), path, cx).test_support());
        let list = self.list(Which::Parent, cx);
        Some(
            Self::frame(
                "columns-parent",
                t!("The folder above: {name}", name = name),
                PARENT_WIDTH,
                true,
                cx,
            )
            .children(header)
            .child(list)
            .test_support()
            .into_any_element(),
        )
    }

    pub(super) fn next_column(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let label = t!("What's in the focused folder");
        let body: AnyElement = match self.focused.clone() {
            Some(entry) if entry.dir => {
                let mut title = entry.name.clone();
                if let Some(rows) = &self.next.rows {
                    title = format!("{title} ({})", format_count(rows.len()));
                }
                let is_headed = !state::settings(cx).hides.column_heads;
                // The tip shows the folder's path as text.
                let path = into_text(entry.path);
                let header = is_headed.then(|| Self::header("columns-next-header", title, path, cx).test_support());
                col()
                    .size_full()
                    .children(header)
                    .child(self.list(Which::Next, cx))
                    .into_any_element()
            }
            Some(entry) => self.inspector(&entry, window, cx),
            // A folder of this column that opened under held files left the column with this.
            None => Self::takes_files(div().id("columns-hint"), Which::Next, cx)
                .role(Role::Status)
                .aria_label(t!("← and → move between the columns."))
                .test_support()
                .size_full()
                .p(space(3.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(t!("← and → move between the columns."))
                .into_any_element(),
        };
        Self::frame("columns-next", label, NEXT_WIDTH, false, cx)
            .child(body)
            .test_support()
            .into_any_element()
    }
}
