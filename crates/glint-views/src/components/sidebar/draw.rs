//! Drawing the sidebar's lines: rows, headings, places, the tree's folders, saved searches, labels and tags.

use super::rows::{self, Glyph, Label, LabelRow, Line, Place, Row, Why};
use super::{Shift, Sidebar, TREE_INDENT, TREE_STEP, TREE_TEXT, drop, ring, row_pad, shown_here};
use crate::components::dragged_mark::{self, DraggedMark};
use crate::components::file_grid::{given_icon, labeled_folder};
use crate::components::held_files::spring_bar;
use crate::components::mark_sign::mark_sign;
use crate::components::shortened::Shortened;
use crate::components::slim::{self, Along, Slim};
use crate::components::this_pc;
use crate::dialogs::tags;
use crate::kit::prelude::*;
use crate::kit::{isolate_name, ltr_unit, spoken};
use crate::{state, t, theme};
use glint_model::format::{format_size, plural};
use glint_model::location::Location;
use glint_model::sidebar::SidebarSection;
use glint_model::style::RailStyle;
use theme::{Region, Tokens, region};

/// How wide and high the place of a label's sign is (`space`).
const DOT: f32 = 5.;

/// The room over a section's title: the one at the rail's top has less than one between two sections.
pub(super) fn title_gap(first: bool) -> Rems {
    space(if first { 0.5 } else { 3. })
}

impl Sidebar {
    /// One line of the list: a row across the rail, two tiles, the labels' dots or the tags' chips.
    pub(super) fn draw_line(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(at).cloned() else {
            return div().into_any_element();
        };
        let drawn = self.draw_whole_line(&line, window, cx);
        self.on_its_way(at, drawn, cx)
    }

    /// Line `at` as a fold or an opening has it at this moment: shown as far as it has come in, or drawn as
    /// far down as it still is. The list isn't read here: it holds its own state while it draws.
    fn on_its_way(&self, at: usize, line: AnyElement, cx: &App) -> AnyElement {
        let Some(shift) = &self.shift else {
            return line;
        };
        let along = shift.along(cx.background_executor().now());
        match shift {
            Shift::In { from, tall, .. } => {
                let count = tall.borrow().len();
                let Some(nth) = at.checked_sub(*from).filter(|nth| *nth < count) else {
                    return line;
                };
                let (count, before) = (glint_model::num::nearest_f32(count), glint_model::num::nearest_f32(nth));
                let shown = (along * count - before).clamp(0., 1.);
                if shown >= 1. {
                    return line;
                }
                let full = tall.borrow().get(nth).copied().flatten();
                let tall = tall.clone();
                div()
                    .w_full()
                    .overflow_hidden()
                    .h(full.map_or(px(0.), |full| full * shown))
                    .on_children_prepainted(move |lines, _, _| {
                        if let (Some(line), Some(full)) = (lines.first(), tall.borrow_mut().get_mut(nth)) {
                            *full = Some(line.size.height);
                        }
                    })
                    .child(line)
                    .into_any_element()
            }
            Shift::Out { from, by, .. } if at >= *from && along < 1. => div()
                .w_full()
                .paint_offset(px(0.), *by * (1. - along))
                .child(line)
                .into_any_element(),
            Shift::Out { .. } => line,
        }
    }

    /// A line as it is at rest: a row across the rail, two tiles, the labels' dots or the tags' chips.
    fn draw_whole_line(&mut self, line: &Line, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let slim = self.slim.get();
        match *line {
            Line::One(ix) => {
                let row = self.draw_row(ix, window, cx);
                match slim {
                    // As wide as the sidebar is, whose list is laid out as wide as it will be. The edit opens it.
                    Some(slim) if !self.editing => slim.narrow(row, cx).into_any_element(),
                    _ => row,
                }
            }
            Line::Pair(first, second) => {
                let first = self.draw_row(first, window, cx);
                let Some(second) = second.map(|ix| self.draw_row(ix, window, cx)) else {
                    // One that is alone has room for a long name on one line.
                    let alone = div().flex_none().min_w(relative(0.5)).max_w_full().child(first);
                    return row_start().w_full().child(alone).into_any_element();
                };
                row_start()
                    .w_full()
                    .gap(space(0.5))
                    .child(div().flex_1().min_w_0().child(first))
                    .child(div().flex_1().min_w_0().child(second))
                    .into_any_element()
            }
            // The title starts the line and what it titles follows it, wrapping where there is more than a line of it.
            Line::Dots { heading, from, to } | Line::Chips { heading, from, to } => {
                let t = theme::tokens(cx).clone();
                let title = self
                    .rows
                    .get(heading)
                    .map(|row| Self::heading_title(heading, row, &t, false, cx));
                let first = matches!(self.rows.get(heading), Some(Row::Heading { first: true, .. }));
                let cells: Vec<AnyElement> = (from..to).map(|ix| self.draw_row(ix, window, cx)).collect();
                // Dots stand close, as one mark of several colors; chips need air between their edges.
                let dots = matches!(line, Line::Dots { .. });
                let cells = if dots {
                    // And they stay together: where they don't all fit after their title (a longer word in
                    // another language, a narrow rail) they all go under it, never the last of them alone.
                    let count = glint_model::num::nearest_f32(cells.len());
                    let together = row_start()
                        .flex_wrap()
                        .gap_x(space(0.5))
                        .gap_y(space(1.))
                        .flex_grow(1.)
                        .flex_shrink(1.)
                        .min_w_0()
                        .flex_basis(space(DOT * count + 0.5 * (count - 1.).max(0.)))
                        .children(cells);
                    vec![together.into_any_element()]
                } else {
                    cells
                };
                row_start()
                    .group("heading")
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .gap_x(space(if dots { 0.5 } else { 1. }))
                    .gap_y(space(1.))
                    .pt(title_gap(first))
                    .pb(space(0.5))
                    .px(space(2.))
                    .when_some(slim, |line, slim| slim.uncover(line))
                    .children(title.map(|title| {
                        div()
                            .flex_none()
                            .pe(1.)
                            .on_mouse_up(MouseButton::Right, Self::menu_at(heading, cx))
                            .child(title)
                    }))
                    .children(cells)
                    .into_any_element()
            }
        }
    }

    /// A right-click's handler on row `ix`: its menu, at the pointer.
    pub(super) fn menu_at(
        ix: usize,
        cx: &mut Context<Self>,
    ) -> impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &MouseUpEvent, window, cx| {
            this.right_click(ix, event.position, window, cx);
        })
    }

    fn draw_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let here = match self.rows.get(ix) {
            Some(Row::Place(place)) => place.active,
            Some(Row::Group(group)) => group.active,
            Some(Row::Folder(folder)) => folder.active,
            _ => false,
        };
        // What is marked with a whole color is made in the colors that go with that.
        if here && theme::marks_are_solid(cx) {
            return region::on(Region::Mark, || self.draw_plain(ix, window, cx)).into_any_element();
        }
        self.draw_plain(ix, window, cx)
    }

    /// Row `ix`, in the colors of the part of the window it is made in.
    fn draw_plain(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(ix) else {
            return div().into_any_element();
        };
        let t = theme::tokens(cx).clone();
        // The ring is for the keyboard: a row that was clicked is plain from its fill, and has none.
        let focused = self.cursor == Some(ix) && self.focus.is_focused(window) && window.last_input_was_keyboard();
        let dropping = self.drop_hover.as_ref().is_some_and(|key| *key == row.key());
        let look = Look {
            focused,
            dropping,
            shifted: dropping && self.over.is_shifted(cx),
            slim: self.slim.get(),
        };
        match row {
            Row::Heading { .. } => Self::draw_heading(ix, row, &t, look, cx),
            Row::Offer { why, first } => Self::draw_offer(ix, why, *first, &t),
            Row::Place(p) => {
                // A drive that can be ejected has a button of its own that Tab reaches.
                let eject = p.eject.is_some().then(|| {
                    let handle = self
                        .eject_focus
                        .entry(p.location.lower_key())
                        .or_insert_with(|| cx.focus_handle().tab_stop(true))
                        .clone();
                    let on = handle.is_focused(window);
                    (handle, on)
                });
                self.draw_place(ix, p, &t, look, eject, cx)
            }
            Row::Group(group) => Self::draw_group(ix, group, &t, look, cx),
            Row::Folder(f) => self.draw_folder(ix, f, &t, look, cx),
            Row::Note { depth, reason } => Self::draw_note(ix, *depth, reason, look.slim, &t, cx),
            Row::Search(s) => Self::draw_search(ix, s, &t, look, cx),
            Row::Label(label) => {
                let mark = DraggedMark::label(&label.name, label.color);
                let dot = Self::draw_label(ix, label, &t, focused, cx);
                self.marks_files(dot, (ix, mark), look, cx).into_any_element()
            }
            Row::Tag(tag) => {
                let mark = DraggedMark::tag(&tag.name);
                let chip = Self::draw_tag(ix, tag, &t, focused, cx);
                self.marks_files(chip, (ix, mark), look, cx).into_any_element()
            }
            Row::AddConnection => Self::draw_add(ix, &t, look, cx),
            Row::Workspaces | Row::Foot(_) => div().into_any_element(),
            Row::Edit(edit) => self.draw_edit(ix, edit, &t, look, cx),
            Row::Reset => Self::draw_reset(ix, &t, look, cx),
        }
    }

    /// The folder icon's colors (the amber of folders), read once per frame.
    fn folder_color(&self, t: &Tokens) -> Hsla {
        self.folder_tone.map_or(t.muted_foreground, |tone| tone.color)
    }

    /// A section's title on a line of its own: the title, and at the line's end what the section has to switch
    /// (tiles or a list, for the sections of places).
    fn draw_heading(ix: usize, row: &Row, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let Look {
            focused,
            dropping,
            shifted,
            slim,
        } = look;
        let Row::Heading {
            section,
            first,
            folded,
            tiles,
            ..
        } = row
        else {
            return div().into_any_element();
        };
        // Two places to a line would have no icon each in the strip.
        let tiles = tiles.filter(|_| slim.is_none());
        let switch = tiles.filter(|_| *folded != Some(true)).map(|on| {
            let section = *section;
            let (id, name) = match (section, on) {
                (SidebarSection::Pinned, true) => ("pinned-view", t!("Show Pinned as a list")),
                (SidebarSection::Pinned, false) => ("pinned-view", t!("Show Pinned as tiles")),
                (SidebarSection::ThisPc, true) => ("this-pc-view", t!("Show the drives as a list")),
                (SidebarSection::ThisPc, false) => ("this-pc-view", t!("Show the drives as tiles")),
                (SidebarSection::Network, true) => ("network-view", t!("Show Network as a list")),
                (SidebarSection::Network, false) => ("network-view", t!("Show Network as tiles")),
                (_, true) => ("quick-access-view", t!("Show Quick access as a list")),
                (_, false) => ("quick-access-view", t!("Show Quick access as tiles")),
            };
            let (hover, pressed, strong) = (t.accent, t.pressed, t.foreground);
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name.clone())
                .test_support()
                .p(space(0.5))
                .rounded(theme::size::RADIUS_SM)
                .cursor_pointer()
                .text_color(t.muted_foreground)
                // Quiet until the pointer is on the title's line, or the keyboard on the title. Settings → Files has the
                // same switch, for the keyboard.
                .opacity(if focused { 1. } else { 0.7 })
                .group_hover("heading", |s| s.opacity(1.))
                .hover(move |s| s.bg(hover).text_color(strong))
                .active(move |s| s.bg(pressed))
                .tooltip(tooltip_of(name, ""))
                .on_click(cx.listener(move |_, _, _, cx| Self::toggle_tiles(section, cx)))
                .child(icon(if on { IconName::List } else { IconName::LayoutGrid }).size_3p5())
        });
        let lit = t.primary.opacity(0.2);
        let line = row_start()
            .group("heading")
            .w_full()
            .items_center()
            .gap(space(1.))
            .pb(space(0.5))
            .px(space(2.))
            .rounded(theme::size::RADIUS_ROW)
            .cut_as(theme::Cornered::Rows, cx)
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            // A title that folders are pinned by.
            .when(drop::target_of(row).is_some(), |line| {
                line.on_drag_move::<ExternalPaths>(cx.listener(
                    move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| this.drag_over(ix, event, window, cx),
                ))
                .on_drop::<ExternalPaths>(
                    cx.listener(move |this, files: &ExternalPaths, window, cx| this.drop_on(ix, files, window, cx)),
                )
            })
            .when(dropping, move |line| {
                line.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(lit))
            })
            .when(shifted, move |line| line.bg(lit))
            .child(Self::heading_title(ix, row, t, focused, cx))
            .child(div().flex_1())
            .children(switch)
            .when_some(slim, |line, slim| slim.uncover(line));
        // The first is under the line that parts the places from the tabs.
        let rule = slim.filter(|_| !*first).map(|slim| slim.rule(t));
        // A theme's sidebar can be a column of print: each title has a line under it, as wide as the column.
        let ruled = (slim.is_none() && theme::rail_style(cx) == RailStyle::Ruled).then(|| {
            div()
                .id(("heading-rule", ix))
                .test_support()
                .mx(space(2.))
                .mb(space(1.))
                .h(theme::line_width(cx))
                .bg(t.stroke)
        });
        div()
            .relative()
            .w_full()
            .pt(title_gap(*first))
            .child(line)
            .children(ruled)
            .children(rule)
            .into_any_element()
    }

    /// The title over folders that are offered beside a program's dialog.
    fn draw_offer(ix: usize, why: &Why, first: bool, t: &Tokens) -> AnyElement {
        let words = match why {
            Why::OpenInGlint => t!("Open in Glint"),
            Why::UsedIn(program) => t!("Used in {program}", program = isolate_name(program.clone())),
        };
        let title = Self::title_words(ix, words, t, false).max_w_full().truncate();
        row_start()
            .w_full()
            .pt(title_gap(first))
            .pb(space(0.5))
            .px(space(2.))
            .child(title)
            .into_any_element()
    }

    /// A section's title, and after it the arrow that folds the section where it folds. The title opens what it
    /// names where it names a place (This PC); another that folds does so on a press as well, so the whole word is
    /// the target and the arrow is what a screen reader and the Tab key find.
    fn heading_title(ix: usize, row: &Row, t: &Tokens, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let Row::Heading {
            section,
            link,
            active,
            folded,
            ..
        } = row
        else {
            return div().into_any_element();
        };
        let (section, folded) = (*section, *folded);
        let name = t!(section.title());
        // The section is dragged by its title, to stand elsewhere.
        let text = if link.is_some() {
            let title = Self::heading_link(ix, name.clone(), *active, t, focused, cx);
            Self::dragged_by(title, row).into_any_element()
        } else {
            let title = Self::heading_words(ix, section, name.clone(), folded.is_some(), t, focused, cx);
            Self::dragged_by(title, row).into_any_element()
        };
        let arrow = folded.map(|folded| Self::fold_arrow(ix, section, &name, folded, t, focused, cx));
        row_start()
            .flex_none()
            .items_center()
            .gap(space(0.5))
            .child(text)
            .children(arrow)
            .into_any_element()
    }

    /// A title that names a place: pressing it opens the place.
    fn heading_link(
        ix: usize,
        name: SharedString,
        active: bool,
        t: &Tokens,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + IntoElement + use<> {
        div()
            .id(("heading", ix))
            .role(Role::TreeItem)
            .aria_label(name.clone())
            .aria_selected(active)
            .when(focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(ring(t, focused))
            .cursor_pointer()
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if active { t.foreground } else { t.muted_foreground })
            .hover({
                let color = t.foreground;
                move |s| s.text_color(color)
            })
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.open_in_new_tab(ix, window, cx)),
            )
            .child(name)
    }

    /// A title that is only words, which a press folds where the section folds.
    fn heading_words(
        ix: usize,
        section: SidebarSection,
        name: SharedString,
        folds: bool,
        t: &Tokens,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + IntoElement + use<> {
        let strong = t.foreground;
        Self::title_words(ix, name, t, focused).when(folds, |words| {
            words
                .cursor_pointer()
                .hover(move |s| s.text_color(strong))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(section, cx)))
        })
    }

    /// The words of a title, with nothing to press.
    fn title_words(
        ix: usize,
        name: SharedString,
        t: &Tokens,
        focused: bool,
    ) -> impl StatefulInteractiveElement + Styled + ParentElement + IntoElement + FluentBuilder + use<> {
        div()
            .id(("heading", ix))
            .role(Role::Heading)
            .aria_label(spoken(name.clone()))
            .aria_level(1)
            .when(focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(ring(t, focused))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.muted_foreground)
            .child(name)
    }

    /// The arrow after a title that folds its section.
    fn fold_arrow(
        ix: usize,
        section: SidebarSection,
        name: &SharedString,
        folded: bool,
        t: &Tokens,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let say = if folded {
            t!("Show {section}", section = name.clone())
        } else {
            t!("Fold {section}", section = name.clone())
        };
        let (hover, pressed, strong) = (t.accent, t.pressed, t.foreground);
        div()
            .id(("fold", ix))
            .role(Role::Button)
            .aria_label(say.clone())
            .aria_expanded(!folded)
            .test_support()
            .p(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .cursor_pointer()
            .text_color(t.muted_foreground)
            // A folded section says so; an open one shows its arrow to the pointer, and while the keyboard is
            // on its title (Left folds it from there, Right opens it).
            .opacity(if folded || focused { 1. } else { 0. })
            .group_hover("heading", |s| s.opacity(1.))
            .hover(move |s| s.bg(hover).text_color(strong))
            .active(move |s| s.bg(pressed))
            .tooltip(tooltip_of(say, ""))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(section, cx)))
            .child(fold_arrow(
                SharedString::from(format!("fold-turn-{}", section.title())),
                !folded,
                rems(0.75),
            ))
            .into_any_element()
    }

    /// The arrow by a place or a folder that opens it, in its `place`: softened while collapsed, clear on hover, open,
    /// or focus.
    fn arrow(
        ix: usize,
        folder: &Location,
        opens: rows::Opens,
        place: Div,
        focused: bool,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let (hover, pressed) = (t.accent, t.pressed);
        let arrow_el = if opens.loading {
            Spinner::new().xsmall().into_any_element()
        } else {
            // By the folder, not the row: the rows under an opened folder are other rows afterwards.
            let turn = SharedString::from(format!("turn-{}", folder.map_key()));
            fold_arrow(turn, opens.open, rems(0.875)).into_any_element()
        };
        place.child(
            div()
                .id(("arrow", ix))
                .test_support()
                .size(space(4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::size::RADIUS_SM)
                .cursor_pointer()
                .text_color(t.muted_foreground)
                .opacity(if opens.open || opens.loading || focused {
                    1.
                } else {
                    0.38
                })
                .group_hover("row", |s| s.opacity(1.))
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // The row under it is a button too.
                    cx.stop_propagation();
                    if let Some(folder) = this.rows.get(ix).and_then(Row::tree_path).cloned() {
                        this.fold(&folder, window, cx);
                    }
                }))
                .child(arrow_el),
        )
    }

    /// The picture of the folder at `place`: the icon it was given in Windows, or in the color of its label if it has one.
    fn folder_art(&self, place: &Location, across: Pixels, t: &Tokens, cx: &mut App) -> Div {
        let label = self.folders.label_of(place, cx);
        if let Some(icon) = given_icon(place, across, cx) {
            return icon;
        }
        match label {
            Some(_) => labeled_folder(label, &[], across, cx),
            None => crate::art::folder(across, self.folder_color(t), None, cx),
        }
    }

    /// A place's picture: a folder for a pinned folder, a file's own, else its sculpted emblem in its place color.
    pub(super) fn glyph_art(&self, place: &Place, across: Pixels, active: bool, t: &Tokens, cx: &mut App) -> Div {
        use crate::art::{Emblem, emblem};
        use crate::explorer::DriveKind;
        use theme::Place as Tone;
        let nearly = place.capacity.is_some_and(|(total, free)| is_nearly_full(total, free));
        let (mark, tone) = match &place.glyph {
            Glyph::Folder => return self.folder_art(&place.location, across, t, cx),
            Glyph::File => return self.file_art(&place.location, across, cx),
            Glyph::Plugin(sign) => return crate::art::place(*sign, across, t.primary, active, cx),
            Glyph::Recent => (Emblem::Recent, theme::place_tone(Tone::Recent, cx)),
            Glyph::Gallery => (Emblem::Gallery, theme::place_tone(Tone::Gallery, cx)),
            Glyph::Known(id) => {
                if let Some(icon) = given_icon(&place.location, across, cx) {
                    return icon;
                }
                (Emblem::for_known(*id), theme::place_tone(Tone::Known(*id), cx))
            }
            Glyph::Drive(kind) => {
                let path = place.location.text();
                let mark = Emblem::for_drive(*kind, &path, nearly);
                let tone = if nearly {
                    t.destructive
                } else if *kind == DriveKind::Wsl {
                    theme::place_tone(Tone::Wsl, cx)
                } else {
                    theme::place_tone(Tone::Drive, cx)
                };
                (mark, tone)
            }
            Glyph::Cloud => (Emblem::Cloud, theme::place_tone(Tone::Drive, cx)),
            Glyph::RecycleBin => (Emblem::RecycleBin, theme::place_tone(Tone::RecycleBin, cx)),
        };
        emblem(mark, across, tone, active || nearly, cx)
    }

    /// A place's name, how much room a drive has left, and the bar of it. For the Recycle Bin, how much is in it.
    fn place_text(&self, p: &Place, label: &SharedString, t: &Tokens, cx: &App) -> Div {
        // A drive whose size isn't known this moment (a refresh in between) keeps the bar's place as an empty
        // track, so the row doesn't shrink and grow back.
        let holds_place = p.capacity.is_none()
            && matches!(p.glyph, Glyph::Drive(kind) if kind.is_hard_disk() || kind == crate::explorer::DriveKind::Removable);
        let bar = p
            .capacity
            .and_then(|(total, free)| capacity_bar(total, free, space(1.), CapacityTone::Quiet, cx))
            .or_else(|| holds_place.then(|| div().h(space(1.)).w_full().rounded_full().bg(t.pressed)));
        let name = Self::place_name(label, p.tile);
        // How much room a drive has left, and how much the bin holds.
        let quiet = div()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .numbers(cx);
        let line = row_start().items_center().gap(space(2.));
        let line = match (&p.glyph, p.capacity, self.bin.held) {
            // A drive says how much room it has left at the end of its line, where the rail is wide enough for its
            // name too (one that can be ejected keeps that end for its button). A tile is too narrow for it.
            (Glyph::Drive(_), Some((_, free)), _) if self.frame.roomy && p.eject.is_none() && !p.tile => line
                .child(name)
                .child(quiet.flex_none().child(t!("{size} free", size = format_size(free)))),
            // Where the whole name leaves too little room for all of the size, that isn't there.
            (Glyph::RecycleBin, _, Some(held)) if held.bytes > 0 && !p.tile => {
                let size = ltr_unit(format_size(held.bytes));
                let size = Shortened::new(size, |_, _, _| Some(SharedString::default()));
                line.child(name.flex_auto().flex_shrink_0().max_w_full())
                    .child(quiet.min_w_0().truncate().child(size))
            }
            _ => line.child(name),
        };
        let bar = bar.map(|bar| div().mt(space(0.75)).child(bar));
        col().flex_1().min_w_0().child(line).children(bar)
    }

    /// A place's name, as wide as there is room. A tile's of two words or more ("Zuletzt verwendet", "مقاطع الفيديو")
    /// goes on to a second line rather than lose its end: a tile is half the rail wide, and other languages' names run
    /// longer than English's.
    pub(super) fn place_name(label: &SharedString, tile: bool) -> Div {
        let name = div().flex_1().min_w_0().child(isolate(label.clone()));
        if tile && label.trim().contains(' ') {
            name.text_ellipsis().line_clamp(2)
        } else {
            name.truncate()
        }
    }

    /// A drive's eject button, at the end of its line: seen while the pointer or the keyboard is on the row.
    fn eject_button(
        ix: usize,
        p: &Place,
        name: &str,
        (handle, on): (FocusHandle, bool),
        look: (Option<Slim>, &Tokens),
        cx: &mut Context<Self>,
    ) -> Div {
        let (place, label) = (p.location.clone(), SharedString::from(name.to_string()));
        let (slim, t) = look;
        let (hover, eject_pressed) = (t.accent, t.pressed);
        // Beside the drive's name, over its bar.
        slim::at_end(slim, slim::beside_arrow(slim, p.tree.is_some()), cx)
            .top(space(1.5))
            .items_start()
            .child(
                div()
                    .id(("eject", ix))
                    .role(Role::Button)
                    .aria_label(t!("Eject {name}", name = name))
                    .test_support()
                    .track_focus(&handle)
                    .p(space(1.))
                    .rounded(theme::size::RADIUS_SM)
                    .border_1()
                    .border_color(ring(t, on))
                    .cursor_pointer()
                    .text_color(t.muted_foreground)
                    .opacity(if on { 1. } else { 0. })
                    .group_hover("row", |s| s.opacity(1.))
                    .hover(move |s| s.bg(hover))
                    .active(move |s| s.bg(eject_pressed))
                    .tooltip(tooltip_of(t!("Safely eject {name}", name = name), ""))
                    .on_click(move |_, window, cx| {
                        // The row under it opens the drive.
                        cx.stop_propagation();
                        this_pc::eject(&place, label.clone(), window, cx);
                    })
                    .child(icon(IconName::Unplug).size_3p5()),
            )
    }

    fn draw_place(
        &self,
        ix: usize,
        p: &Place,
        t: &Tokens,
        look: Look,
        eject: Option<(FocusHandle, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Look {
            focused,
            dropping,
            shifted,
            slim,
        } = look;
        let label: SharedString = match &p.label {
            Label::Fixed(text) => t!(*text),
            Label::Plain(text) => text.clone(),
        };
        let text = self.place_text(p, &label, t, cx);
        let tip = tooltip_of(label.clone(), &p.detail);
        let (active, accent, is_file) = (p.active, t.accent, p.is_file());
        let (lit, lit_ring) = (t.primary.opacity(0.2), t.primary);
        let mut button = row_start()
            .id(("place", ix))
            .role(Role::TreeItem)
            .aria_label(label.clone())
            .aria_description(p.detail.clone())
            .aria_selected(p.active)
            .when(focused, StatefulInteractiveElement::aria_active_descendant);
        if let Some(opens) = p.tree {
            button = button.aria_expanded(opens.open);
        }
        let (pressed, foreground) = (t.pressed, t.foreground);
        let button = button
            .test_support()
            .relative()
            .w_full()
            .py(row_pad())
            .rounded(theme::size::RADIUS_ROW)
            .cut_as(theme::Cornered::Rows, cx)
            .border_1()
            .cursor_pointer()
            .text_color(t.foreground.opacity(0.9))
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            // The folder shown: marked, and its name in full strength.
            .when(active, |d| {
                shown_here(d, cx).text_color(foreground).font_weight(FontWeight::MEDIUM)
            })
            .when(focused || !active, |d| d.border_color(ring(t, focused)))
            .when(dropping, move |d| {
                d.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(lit).border_color(lit_ring))
            })
            .when(shifted, move |d| d.bg(lit).border_color(lit_ring))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // Someone who presses a file twice, as in a list, opens it once.
                if is_file && window.clicks_on(("place", ix), event.click_count()) != 1 {
                    return;
                }
                if event.modifiers().shift {
                    this.click_with_shift(ix, window, cx);
                } else {
                    this.click(ix, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.open_in_new_tab(ix, window, cx)),
            )
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .on_drag_move::<ExternalPaths>(cx.listener(
                move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| this.drag_over(ix, event, window, cx),
            ))
            .on_drop::<ExternalPaths>(
                cx.listener(move |this, files: &ExternalPaths, window, cx| this.drop_on(ix, files, window, cx)),
            )
            .tooltip(tip);
        let picture = self.glyph_art(p, theme::rem_size(cx) * 1.125, p.active, t, cx);
        let along = Self::along_place(p).before_arrow(slim, p.tree.is_some());
        let button = along.lay(button, slim, picture, [text.into_any_element()], cx);
        let button = Self::hop(button, ix, label, cx);
        let button = match self.rows.get(ix) {
            Some(row) => Self::dragged_by(button, row),
            None => button,
        };

        let mut cell = div().group("row").relative().w_full().pb(space(0.25)).child(button);
        cell = cell.children(self.opening_bar(ix, t));
        if let Some(opens) = p.tree {
            let place = slim::arrow_place(slim, 1., cx);
            cell = cell.child(Self::arrow(ix, &p.location, opens, place, focused, t, cx));
        }
        if let (Some(name), Some((handle, on))) = (&p.eject, eject) {
            cell = cell.child(Self::eject_button(ix, p, name, (handle, on), (slim, t), cx));
        }
        cell.into_any_element()
    }

    /// What the row of a place has along it but its words. A tile is half the rail wide: its picture and its name sit
    /// closer, and it keeps no room for an arrow.
    pub(super) fn along_place(place: &Place) -> Along {
        let (start, gap, end) = match (place.tile, place.gutter) {
            (true, _) => (1., 1.5, 1.),
            (false, true) => (slim::GUTTER, 2.5, 2.),
            (false, false) => (2., 2.5, 2.),
        };
        Along {
            start,
            icon: 4.5,
            gap,
            end,
        }
    }

    fn draw_folder(&self, ix: usize, f: &rows::Folder, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let Look {
            focused,
            dropping,
            shifted,
            slim,
        } = look;
        let has_arrow = f.has != Some(false);
        let along = Self::along_folder(f.depth).before_arrow(slim, has_arrow);
        let (lit, lit_ring) = (t.primary.opacity(0.2), t.primary);
        // The tooltip and the description show the path as text.
        let path = f.location.text();
        let tip = tooltip_of(f.name.clone(), &path);
        let (active, accent, pressed, foreground) = (f.active, t.accent, t.pressed, t.foreground);
        let button = row_start()
            .id(("folder", ix))
            .role(Role::TreeItem)
            .aria_label(f.name.clone())
            .aria_description(SharedString::from(path.into_owned()))
            .aria_level(f.depth)
            .aria_selected(f.active)
            .when(focused, StatefulInteractiveElement::aria_active_descendant)
            .when(has_arrow, |d| d.aria_expanded(f.open))
            .test_support()
            .relative()
            .w_full()
            .py(space(1.))
            .rounded(theme::size::RADIUS_ROW)
            .cut_as(theme::Cornered::Rows, cx)
            .border_1()
            .cursor_pointer()
            .text_size(TREE_TEXT)
            .text_color(t.foreground.opacity(0.85))
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            // The folder shown: marked, and its name in full strength.
            .when(active, |d| {
                shown_here(d, cx).text_color(foreground).font_weight(FontWeight::MEDIUM)
            })
            .when(focused || !active, |d| d.border_color(ring(t, focused)))
            .when(dropping, move |d| {
                d.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(lit).border_color(lit_ring))
            })
            .when(shifted, move |d| d.bg(lit).border_color(lit_ring))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // Someone who presses a folder twice, as in a list, opens it in the tree and doesn't close it again.
                if window.clicks_on(("folder", ix), event.click_count()) == 1 {
                    this.click(ix, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.open_in_new_tab(ix, window, cx)),
            )
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .on_drag_move::<ExternalPaths>(cx.listener(
                move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| this.drag_over(ix, event, window, cx),
            ))
            .on_drop::<ExternalPaths>(
                cx.listener(move |this, files: &ExternalPaths, window, cx| this.drop_on(ix, files, window, cx)),
            )
            .tooltip(tip);
        let picture = self.folder_art(&f.location, theme::rem_size(cx), t, cx);
        let name = div().flex_1().min_w_0().truncate().child(isolate(f.name.clone()));
        let button = along.lay(button, slim, picture, [name.into_any_element()], cx);
        let button = Self::hop(button, ix, f.name.clone(), cx);
        let button = match self.rows.get(ix) {
            Some(row) => Self::dragged_by(button, row),
            None => button,
        };

        // The lines of the tree are under the row, and not in a sidebar that opens on hover: its rows move.
        let lines = slim
            .is_none()
            .then(|| super::guides::guides(f.depth, super::guides::depth_of(self.rows.get(ix + 1)), cx))
            .flatten();
        let mut cell = div()
            .group("row")
            .relative()
            .w_full()
            .pb(space(0.25))
            .children(lines)
            .child(button);
        cell = cell.children(self.opening_bar(ix, t));
        if has_arrow {
            let opens = rows::Opens {
                open: f.open,
                loading: f.loading,
            };
            let place = slim::arrow_place(slim, along.start - 4.5, cx);
            cell = cell.child(Self::arrow(ix, &f.location, opens, place, focused, t, cx));
        }
        cell.into_any_element()
    }

    /// What fills along the foot of the row whose folder opens under the files that rest on it.
    fn opening_bar(&self, ix: usize, t: &Tokens) -> Option<impl IntoElement + use<>> {
        self.is_held_over(ix).then(|| spring_bar("places-spring", t.primary))
    }

    /// What the row of a folder `depth` levels below a place has along it but its name: it starts past the place's own
    /// icon, a step a level.
    fn along_folder(depth: usize) -> Along {
        Along {
            start: TREE_INDENT + glint_model::num::nearest_f32(depth) * TREE_STEP,
            icon: 4.,
            gap: 2.,
            end: 2.,
        }
    }

    /// "Can't look inside": a folder that couldn't be read, with the reason in its tooltip.
    fn draw_note(ix: usize, depth: usize, reason: &str, slim: Option<Slim>, t: &Tokens, cx: &App) -> AnyElement {
        let reason = SharedString::from(reason.to_string());
        let note = div()
            .id(("note", ix))
            .py(space(1.))
            .truncate()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .tooltip(tooltip_of(t!("Can't look inside"), &reason))
            .child(t!("Can't look inside"));
        Self::along_folder(depth).lay_words(note, slim, cx).into_any_element()
    }

    fn draw_search(ix: usize, s: &rows::Search, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let button = Self::hop(
            Self::search_button(ix, s, t, look, cx),
            ix,
            SharedString::from(s.query.clone()),
            cx,
        );
        div()
            .group("row")
            .relative()
            .w_full()
            .pb(space(0.25))
            .child(button)
            .child(Self::search_remove(ix, s, look.slim, t, cx))
            .into_any_element()
    }

    /// The row's button: what is searched for, where, and how many items it finds now.
    fn search_button(
        ix: usize,
        s: &rows::Search,
        t: &Tokens,
        look: Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + ParentElement + use<> {
        let where_ = if s.folder.is_this_pc() {
            t!("All drives")
        } else {
            SharedString::from(s.folder.base_name().into_owned())
        };
        let in_ = if s.folder.is_this_pc() {
            t!("every drive")
        } else {
            // The row shows the folder by its text.
            SharedString::from(s.folder.text().into_owned())
        };
        let query = SharedString::from(s.query.clone());
        let tip = tooltip_of(t!("Search for “{query}” in {place}", query = s.query, place = in_), "");
        let (accent, pressed) = (t.accent, t.pressed);
        let row = row_start()
            .id(("search", ix))
            .role(Role::Button)
            .aria_label(query.clone())
            .aria_description(where_.clone())
            .when(look.focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .w_full()
            .py(row_pad())
            .rounded(theme::size::RADIUS_ROW)
            .cut_as(theme::Cornered::Rows, cx)
            .border_1()
            .border_color(ring(t, look.focused))
            .cursor_pointer()
            .text_color(t.foreground.opacity(0.9))
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .tooltip(tip);
        let sign = icon(IconName::Search)
            .size_4()
            .flex_none()
            .text_color(t.muted_foreground);
        // One line: what is searched for, then where, which gives way first in a narrow rail.
        let mut words = vec![
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(isolate(query.clone()))
                .into_any_element(),
            div()
                .flex_shrink(1.)
                .min_w_0()
                .max_w(relative(0.4))
                .truncate()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(isolate(where_))
                .into_any_element(),
        ];
        words.extend(s.count.clone().map(|count| {
            div()
                .id(("search-count", ix))
                .flex_none()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .group_hover("row", Styled::invisible)
                .tooltip(tooltip_of(t!("Found now, by instant search"), ""))
                .child(SharedString::from(count))
                .into_any_element()
        }));
        let along = Along {
            start: 2.,
            icon: 4.,
            gap: 2.5,
            end: 7.,
        };
        along.lay(row, look.slim, sign, words, cx)
    }

    /// The button that takes the saved search out of the sidebar, at the row's end, shown while the pointer is on
    /// the row.
    fn search_remove(ix: usize, s: &rows::Search, slim: Option<Slim>, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let (hover, pressed) = (t.accent, t.pressed);
        slim::at_end(slim, 1., cx).child(
            div()
                .id(("search-remove", ix))
                .role(Role::Button)
                .aria_label(t!("Remove the saved search “{query}”", query = s.query))
                .test_support()
                .p(space(1.))
                .rounded(theme::size::RADIUS_SM)
                .cursor_pointer()
                .text_color(t.muted_foreground)
                .opacity(0.)
                .group_hover("row", |s| s.opacity(1.))
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
                .tooltip(tooltip_of(t!("Remove from the sidebar"), ""))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // The row under it runs the search.
                    cx.stop_propagation();
                    this.remove_search(ix, window, cx);
                }))
                .child(icon(IconName::X).size_3p5()),
        )
    }

    /// Has `sign`, which draws the label or the tag of row `ix`, take files, which get that mark, and be what it is dragged
    /// by onto files. Only while the settings have that on, and not beside a program's dialog.
    pub(super) fn marks_files<E: StatefulInteractiveElement + Styled + FluentBuilder>(
        &self,
        sign: E,
        (ix, mark): (usize, DraggedMark),
        look: Look,
        cx: &mut Context<Self>,
    ) -> E {
        if !state::settings(cx).marks.drag || self.offer.is_some() {
            return sign;
        }
        let tone = mark.tone();
        let lit = tone.opacity(0.25);
        dragged_mark::drags(sign, mark)
            .on_drag_move::<ExternalPaths>(cx.listener(
                move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| this.drag_over(ix, event, window, cx),
            ))
            .on_drop::<ExternalPaths>(
                cx.listener(move |this, files: &ExternalPaths, window, cx| this.drop_on(ix, files, window, cx)),
            )
            .when(look.dropping, move |sign| {
                sign.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(lit).border_color(tone))
            })
            .when(look.shifted, move |sign| sign.bg(lit).border_color(tone))
    }

    /// A label: its sign, in the line of them after their title. Its name and how many items have it are its tooltip
    /// and what a screen reader says; a press finds what has it, on every drive.
    fn draw_label(
        ix: usize,
        label: &LabelRow,
        t: &Tokens,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + Styled + FluentBuilder + IntoElement + use<> {
        let named = match label.count {
            Some(n) => t!("Label {name}, {n}", name = label.name.clone(), n = n),
            None => t!("Label {name}", name = label.name.clone()),
        };
        let title = t!("What's labeled “{label}”", label = label.name.clone());
        let how_many: SharedString = match label.count {
            Some(n) => plural(usize::try_from(n).unwrap_or(usize::MAX), "item").into(),
            None => SharedString::default(),
        };
        let (accent, pressed) = (t.accent, t.pressed);
        let dot = div()
            .id(("label", ix))
            .role(Role::Button)
            .aria_label(named)
            .aria_description(title)
            .when(focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .flex_none()
            // Seven of them and their title ("Labels") fit the rail's narrowest line.
            .size(space(DOT))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(ring(t, focused))
            .cursor_pointer()
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .tooltip(tooltip_of(label.name.clone().into(), &how_many))
            .child(mark_sign(theme::label_tone(label.color), space(3.), cx));
        Self::hop(dot, ix, label.name.clone(), cx)
    }

    /// A tag: a chip with the sign in its color, its name, and how many items have it where instant search says. A click
    /// finds what has it, on every drive.
    fn draw_tag(
        ix: usize,
        tag: &rows::Tag,
        t: &Tokens,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + Styled + FluentBuilder + IntoElement + use<> {
        let name = SharedString::from(tag.name.clone());
        let tagged = t!("What's tagged “{tag}”", tag = tag.name.clone());
        let title: SharedString = match tag.count {
            Some(count) => format!("{tagged} ({count})").into(),
            None => tagged,
        };
        let (accent, pressed) = (t.accent, t.pressed);
        let chip = row_start()
            .id(("tag", ix))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_description(title.clone())
            .when(focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .flex_none()
            .max_w_full()
            .items_center()
            .gap(space(1.5))
            .px(space(2.))
            .py(space(0.5))
            .rounded_full()
            .border_1()
            .border_color(if focused { t.ring } else { t.stroke })
            .cursor_pointer()
            .text_size(theme::size::XS)
            .text_color(t.foreground.opacity(0.9))
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .tooltip(tooltip_of(title, ""))
            .child(mark_sign(tags::tag_color(&tag.name), space(2.), cx))
            .child(div().min_w_0().truncate().child(isolate(name)))
            .children(tag.count.map(|count| {
                div()
                    .flex_none()
                    .text_color(t.muted_foreground)
                    .child(SharedString::from(count.to_string()))
            }));
        Self::hop(chip, ix, tag.name.clone(), cx)
    }

    fn draw_add(ix: usize, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let command = Command {
            id: "add",
            sign: IconName::Plus,
            label: t!("Add a connection"),
            name: t!("Add a remote connection"),
        };
        let tip = t!("Add a remote connection: a folder that a NAS or another PC shares");
        Self::draw_command(ix, command, t, look, cx)
            .tooltip(tooltip_of(tip, ""))
            .into_any_element()
    }

    /// The last row of the list, which does something.
    pub(super) fn draw_command(
        ix: usize,
        command: Command,
        t: &Tokens,
        look: Look,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + IntoElement + use<> {
        let (accent, pressed) = (t.accent, t.pressed);
        let row = row_start()
            .id((command.id, ix))
            .role(Role::Button)
            .aria_label(command.name)
            .when(look.focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .w_full()
            .mb(space(0.25))
            .py(row_pad())
            .rounded(theme::size::RADIUS_ROW)
            .cut_as(theme::Cornered::Rows, cx)
            .border_1()
            .border_color(ring(t, look.focused))
            .cursor_pointer()
            .text_color(t.muted_foreground)
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx));
        let along = Along {
            start: 2.,
            icon: 4.,
            gap: 2.5,
            end: 2.,
        };
        let sign = icon(command.sign).size_4().flex_none();
        let words = div().truncate().child(command.label);
        along.lay(row, look.slim, sign, [words.into_any_element()], cx)
    }
}

/// What the last row of the list says and does.
pub(super) struct Command {
    pub id: &'static str,
    pub sign: IconName,
    pub label: SharedString,
    /// What a screen reader calls it.
    pub name: SharedString,
}

/// How a row is drawn beyond what it is: the keyboard is on it, a drag of files that it would take is over it, and how far
/// open a sidebar is that opens on hover.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub focused: bool,
    pub dropping: bool,
    /// The files go to it, but it may not be under them any more.
    pub shifted: bool,
    pub slim: Option<Slim>,
}

/// The tooltip builder for `title` and `detail`: the kit's tooltip with the detail on a second line.
pub(super) fn tooltip_of(title: SharedString, detail: &str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let title = isolate(title);
    let text: SharedString = if detail.is_empty() {
        title
    } else {
        format!(
            "{title}
{detail}"
        )
        .into()
    };
    crate::components::tab_strip::menu::tip(text)
}
