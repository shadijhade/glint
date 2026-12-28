//! Editing the sidebar where it stands ([#35](https://github.com/shadijhade/glint/issues/35)).
//!
//! While it is edited, the sidebar lists every section and every place it could show, the hidden ones faded. A press on
//! a row hides it, or shows it again, as its eye says. A section or a pinned place can be dragged, as it always can by
//! its title ([`super::order`]), and has a grip that says so. Each change is made at once and the sidebar is as it will
//! be, so there is nothing to confirm: *Done* or Escape ends it, and *Reset* puts back the sidebar Glint came with.
//!
//! *Edit sidebar* ([`actions::EditSidebar`]) is on the menu of a section's title and of the sidebar's empty part, in
//! Settings → Files, and in Ctrl+K.
//!
//! [`actions::EditSidebar`]: crate::actions::EditSidebar

use super::draw::{Command, Look, title_gap};
use super::order::Movable;
use super::rows::{Edit, Row};
use super::{Sidebar, hidden, ring, row_name, row_pad};
use crate::components::slim::Along;
use crate::kit::prelude::*;
use crate::{art, state, t, theme};
use glint_model::sidebar::SidebarFoot;
use glint_model::store::RailSettings;
use gpui_kit::Toggled;
use theme::Tokens;

/// How much of what is hidden is seen while the sidebar is edited.
const FADED: f32 = 0.45;

impl Sidebar {
    /// Starts editing the sidebar. The keyboard stays on the row it was on.
    pub fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.set_editing(true, cx);
    }

    /// Whether the sidebar is being edited.
    #[must_use]
    pub fn is_edited(&self) -> bool {
        self.editing
    }

    /// Edits the sidebar, or ends that.
    pub(super) fn set_editing(&mut self, editing: bool, cx: &mut Context<Self>) {
        if self.editing != editing {
            self.editing = editing;
            self.switched += 1;
            self.refresh(cx);
            cx.notify();
        }
    }

    /// Hides what a row of the edit stands for, or shows it again.
    pub(super) fn toggle_shown(edit: &Edit, cx: &mut App) {
        if let Some(part) = &edit.part {
            hidden::set(part, edit.shown, cx);
        }
    }

    /// Shows everything again, in the order it comes in.
    pub(super) fn reset(cx: &mut App) {
        state::update(cx, |s| {
            s.sidebar_hidden.clear();
            s.sidebar_order.clear();
            s.sidebar_foot_order.clear();
            s.rail.compact_footer = RailSettings::default().compact_footer;
        });
    }

    /// The line over the list while the sidebar is edited, where the Workspaces button is otherwise.
    pub(super) fn draw_edit_head(cx: &mut Context<Self>) -> AnyElement {
        row_start()
            .id("sidebar-editing")
            .role(Role::Group)
            .aria_label(t!("Edit sidebar"))
            .test_support()
            .w_full()
            .h(space(7.5))
            .ps(2.)
            .pe(1.)
            .gap(space(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(t!("Edit sidebar")),
            )
            .child(
                Button::new("sidebar-edit-done")
                    .primary()
                    .xsmall()
                    .label(t!("Done"))
                    .on_click(cx.listener(|this, _, _, cx| this.set_editing(false, cx))),
            )
            .into_any_element()
    }

    /// A row of the edit: a section's title or a place, as it is drawn otherwise, with what can be done with it at its
    /// end.
    pub(super) fn draw_edit(
        &self,
        ix: usize,
        edit: &Edit,
        t: &Tokens,
        look: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = SharedString::from(row_name(&edit.row));
        let movable = Movable::of(&edit.row).is_some();
        let (accent, pressed) = (t.accent, t.pressed);
        let row = row_start()
            .id(("edit", ix))
            .aria_label(name.clone())
            .when(movable, |row| {
                row.aria_description(t!("Alt+Shift+Up and Alt+Shift+Down move it"))
            })
            .map(|row| match edit.part {
                Some(_) => row
                    .role(Role::Switch)
                    .aria_toggled(if edit.shown { Toggled::True } else { Toggled::False }),
                None => row.role(Role::ListItem),
            })
            .when(look.focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .w_full()
            .items_center()
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .border_color(ring(t, look.focused))
            .hover(move |s| s.bg(accent))
            .when(edit.part.is_some(), |row| {
                row.cursor_pointer()
                    .active(move |s| s.bg(pressed))
                    .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            })
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx));
        // Beside a tile's name there is little room: both are a step smaller, so that the longest names still fit.
        let tile = matches!(&*edit.row, Row::Place(place) if place.tile);
        let sign = |sign: IconName| {
            let side = space(if tile { 3. } else { 3.5 });
            icon(sign).size(side).flex_none().text_color(t.muted_foreground)
        };
        let signs = row_start()
            .flex_none()
            .gap(space(1.))
            .children(movable.then(|| sign(IconName::GripVertical)))
            .children(
                edit.part
                    .is_some()
                    .then(|| sign(if edit.shown { IconName::Eye } else { IconName::EyeOff })),
            );
        let words = Self::place_name(&name, tile).when(tile, |words| words.text_size(theme::size::XS));
        let faded = |el: Div| el.when(!edit.shown, |el| el.opacity(FADED));
        match &*edit.row {
            Row::Place(place) => {
                let mut along = Self::along_place(place);
                if tile {
                    // The signs stand beside its name as well.
                    along.gap = 1.;
                }
                let picture = faded(self.glyph_art(place, theme::rem_size(cx) * 1.125, false, t, cx));
                let words = [faded(words).into_any_element(), signs.into_any_element()];
                let row = along.lay(row.py(row_pad()), look.slim, picture, words, cx);
                let row = Self::dragged_by(row, &edit.row);
                div().w_full().pb(space(0.25)).child(row).into_any_element()
            }
            Row::Workspaces | Row::AddConnection | Row::Foot(_) => {
                self.draw_edit_chrome(ix, edit, row, faded(words), signs, t, look, cx)
            }
            heading => {
                let first = matches!(heading, Row::Heading { first: true, .. });
                let words = words
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.muted_foreground);
                let row = row
                    .gap(space(2.))
                    .px(space(2.))
                    .py(space(0.5))
                    .child(faded(words))
                    .child(signs);
                let row = Self::dragged_by(row, &edit.row);
                div().w_full().pt(title_gap(first)).child(row).into_any_element()
            }
        }
    }

    #[expect(clippy::too_many_arguments, reason = "local row body helper split from draw_edit")]
    fn draw_edit_chrome<E: StatefulInteractiveElement + ParentElement + Styled + IntoElement + 'static>(
        &self,
        ix: usize,
        edit: &Edit,
        row: E,
        words: Div,
        signs: Div,
        t: &Tokens,
        look: Look,
        cx: &App,
    ) -> AnyElement {
        let faded = |el: Div| el.when(!edit.shown, |el| el.opacity(FADED));
        let (along, picture, gap_top, gap_bottom, draggable) = match &*edit.row {
            Row::Workspaces => (
                Along {
                    start: 2.,
                    icon: 4.5,
                    gap: 2.,
                    end: 2.,
                },
                faded(art::emblem(
                    art::Emblem::Workspaces,
                    theme::rem_size(cx) * 1.125,
                    t.primary,
                    false,
                    cx,
                )),
                None,
                space(1.),
                false,
            ),
            Row::AddConnection => (
                Along {
                    start: 2.,
                    icon: 4.,
                    gap: 2.5,
                    end: 2.,
                },
                faded(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(IconName::Plus).size_4().text_color(t.muted_foreground)),
                ),
                Some(title_gap(false)),
                space(0.25),
                false,
            ),
            Row::Foot(foot) => {
                let emblem = match foot {
                    SidebarFoot::Plugins => art::Emblem::Plugins,
                    SidebarFoot::Themes => art::Emblem::Themes,
                    SidebarFoot::Settings => art::Emblem::Settings,
                };
                let first_foot = ix
                    .checked_sub(1)
                    .and_then(|prev| self.rows.get(prev))
                    .is_some_and(|prev| !matches!(prev.plain(), Row::Foot(_)));
                (
                    Along {
                        start: 2.,
                        icon: 4.5,
                        gap: 2.,
                        end: 2.,
                    },
                    faded(art::emblem(
                        emblem,
                        theme::rem_size(cx) * 1.125,
                        theme::page_tone(cx),
                        false,
                        cx,
                    )),
                    first_foot.then(|| title_gap(false)),
                    space(0.25),
                    true,
                )
            }
            _ => unreachable!("called only for Workspaces, AddConnection, and Foot"),
        };
        let laid = along.lay(
            row.py(row_pad()),
            look.slim,
            picture,
            [words.into_any_element(), signs.into_any_element()],
            cx,
        );
        let laid = if draggable {
            Self::dragged_by(laid, &edit.row)
        } else {
            laid
        };
        div()
            .w_full()
            .when_some(gap_top, Styled::pt)
            .pb(gap_bottom)
            .child(laid)
            .into_any_element()
    }

    /// The last row of the edit, while there is something to put back.
    pub(super) fn draw_reset(ix: usize, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let command = Command {
            id: "reset",
            sign: IconName::RotateCcw,
            label: t!("Reset"),
            name: t!("Reset"),
        };
        let reset = Self::draw_command(ix, command, t, look, cx);
        // Apart from the last section, which it isn't of.
        div().w_full().pt(title_gap(false)).child(reset).into_any_element()
    }
}
