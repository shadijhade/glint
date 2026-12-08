//! How a folder tile and a drive tile are drawn, and what each does.

use super::{DriveTile, FOLDER_GROUP, KnownTile, ThisPc, ThisPcEvent, model};
use crate::explorer::DriveKind;
use crate::kit::prelude::*;
use crate::{t, theme};
use std::rc::Rc;

impl ThisPc {
    /// A folder tile: a click opens it, a middle click opens it in a new tab, a right click asks for the menu.
    /// Files dragged over it light it, and a drop copies them into it.
    pub(super) fn render_folder(
        &self,
        index: usize,
        tile: &KnownTile,
        card: Pixels,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let open_path = tile.path.clone();
        let middle_path = tile.path.clone();
        let menu_path = tile.path.clone();
        let tip = SharedString::from(tile.path.clone());
        let drag_path = tile.path.clone();
        let drop_path = tile.path.clone();
        let drag_name = tile.name.clone();
        let lit = Rc::clone(&self.drop_over);
        let (primary, accent, ring) = (t.primary, t.accent, t.ring);
        // The folder's icon: a tinted square.
        let glyph = crate::art::known_folder(tile.id, (theme::rem_size(cx) * 2.5).round(), cx);

        div()
            .id(("this-pc-folder", index))
            .role(Role::Button)
            .aria_label(tile.name.clone())
            .aria_description(SharedString::from(tile.path.clone()))
            .tooltip(move |window, cx| crate::kit::tooltip(tip.clone(), window, cx))
            .test_support()
            .track_focus(&tile.focus)
            .focus(|style| style.border_color(ring))
            .flex()
            .items_center()
            .gap(space(3.))
            .w(card)
            .min_w_0()
            .flex_grow(0.)
            .flex_shrink(1.)
            .p(space(3.))
            .rounded(theme::size::RADIUS_XL)
            .border_1()
            .border_color(t.stroke)
            .bg(t.glass)
            .cursor_pointer()
            .hover(|style| style.border_color(primary.opacity(0.4)).bg(accent))
            .active(|style| style.border_color(primary.opacity(0.65)))
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                if lit.get() == Some(index) {
                    style.border_color(primary).bg(primary.opacity(0.15))
                } else {
                    style
                }
            })
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                this.drag_over_tile(index, &drag_path, &drag_name, false, event, cx);
            }))
            .on_drop(cx.listener(move |this, dropped: &ExternalPaths, _, cx| {
                this.drop_on_tile(&drop_path, false, dropped, cx);
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(&open_path, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| this.open_in_new_tab(&middle_path, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(ThisPcEvent::ContextMenu {
                        path: menu_path.clone(),
                        position: event.position,
                    });
                }),
            )
            // The folder's picture comes toward the eye under the pointer, and gives under a press.
            .group(FOLDER_GROUP)
            .child(
                div()
                    .id(("this-pc-folder-picture", index))
                    .flex_none()
                    .when(!cx.reduce_motion(), |picture| {
                        picture
                            .group_hover(FOLDER_GROUP, |style| style.paint_scale(theme::motion::LIFT))
                            .group_active(FOLDER_GROUP, |style| style.paint_scale(theme::motion::PRESS))
                    })
                    .child(glyph),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::SM)
                    .font_weight(FontWeight::MEDIUM)
                    .child(tile.name.clone()),
            )
    }

    /// The name line: the name, the badges (WSL, file system), and the used share at the end.
    fn drive_name_line(index: usize, tile: &DriveTile, t: &theme::Tokens, tone: Hsla) -> Div {
        let wsl_tip = t!("Windows Subsystem for Linux distribution");
        let linux = (tile.kind == DriveKind::Wsl).then(move || {
            div()
                .id(("this-pc-linux", index))
                .flex_none()
                .rounded(theme::size::RADIUS_SM)
                .px(space(1.5))
                .bg(t.warning.opacity(0.15))
                .text_color(t.warning)
                .text_size(theme::size::XXS)
                .tooltip(move |window, cx| crate::kit::tooltip(wsl_tip.clone(), window, cx))
                .child(t!("Linux"))
        });
        let file_system = (tile.kind != DriveKind::Wsl && !tile.fs.is_empty()).then(|| {
            div()
                .flex_none()
                .rounded(theme::size::RADIUS_SM)
                .px(space(1.5))
                .bg(t.muted)
                .text_color(t.muted_foreground)
                .text_size(theme::size::XXS)
                .child(SharedString::from(tile.fs.clone()))
        });
        let used = (tile.total > 0).then(|| {
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(theme::size::XXS)
                .text_color(tone)
                .child(SharedString::from(format!("{}%", tile.percent)))
        });
        row_start()
            .w_full()
            .items_center()
            .justify_between()
            .gap(space(1.5))
            .child(
                row_start()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(space(1.5))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::size::SM)
                            .font_weight(FontWeight::MEDIUM)
                            .child(tile.title.clone()),
                    )
                    .children(linux)
                    .children(file_system),
            )
            .children(used)
    }

    /// The drive's chip: red when it is nearly full, as its bar is.
    fn drive_glyph(tile: &DriveTile, nearly: bool, cx: &App) -> Div {
        let chip_tone = if nearly {
            theme::tokens(cx).destructive
        } else if tile.kind == DriveKind::Wsl {
            theme::place_tone(theme::Place::Wsl, cx)
        } else {
            theme::place_tone(theme::Place::Drive, cx)
        };
        div().mt(space(0.5)).child(crate::art::chip(
            (theme::rem_size(cx) * 2.5).round(),
            chip_tone,
            drive_icon(tile.kind),
            cx,
        ))
    }

    /// The text of a drive tile: the name line, the capacity bar, the free space and the quick actions.
    fn drive_details(
        index: usize,
        tile: &DriveTile,
        group: &SharedString,
        focus_within: bool,
        tone: Hsla,
        t: &theme::Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let name_line = Self::drive_name_line(index, tile, t, tone);
        let actions =
            model::has_actions(tile.kind, tile.total).then(|| Self::tile_actions(index, tile, group, focus_within, cx));
        let subtitle = div()
            .min_w_0()
            .truncate()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(tile.subtitle.clone());
        col()
            .flex_1()
            .min_w_0()
            .align_start()
            .text_start()
            .child(name_line)
            .child(
                div()
                    .my(space(2.))
                    .w_full()
                    .children(capacity_bar(tile.total, tile.free, space(1.5), false, cx)),
            )
            .child(
                row_start()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(space(2.))
                    .child(subtitle)
                    .children(actions),
            )
    }

    /// What a drive tile does for the pointer: lights while files are dragged over it and takes a drop, opens on a
    /// click, opens in a new tab on a middle click, and asks for its menu on a right click.
    fn drive_events<E: StatefulInteractiveElement>(
        &self,
        tile_box: E,
        index: usize,
        tile: &DriveTile,
        cx: &Context<Self>,
    ) -> E {
        let open_path = tile.path.clone();
        let middle_path = tile.path.clone();
        let menu_path = tile.path.clone();
        let drag_path = tile.path.clone();
        let drop_path = tile.path.clone();
        let drag_name = tile.title.clone();
        let disc = tile.kind == DriveKind::Cdrom;
        let lit = Rc::clone(&self.drop_over);
        let primary = theme::tokens(cx).primary;
        tile_box
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                if lit.get() == Some(index) {
                    style.border_color(primary).bg(primary.opacity(0.15))
                } else {
                    style
                }
            })
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                this.drag_over_tile(index, &drag_path, &drag_name, disc, event, cx);
            }))
            .on_drop(cx.listener(move |this, dropped: &ExternalPaths, _, cx| {
                this.drop_on_tile(&drop_path, disc, dropped, cx);
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(&open_path, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| this.open_in_new_tab(&middle_path, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(ThisPcEvent::ContextMenu {
                        path: menu_path.clone(),
                        position: event.position,
                    });
                }),
            )
    }

    /// A drive tile: its icon, name, file system, health, used share, capacity bar, free space and quick actions.
    /// Files dragged over it light it, and a drop copies them into it, unless it is a CD or DVD drive.
    pub(super) fn render_drive(
        &self,
        index: usize,
        tile: &DriveTile,
        card: Pixels,
        t: &theme::Tokens,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        // The quick actions show when the tile is hovered or has the focus inside it.
        let group = SharedString::from(format!("this-pc-drive-{index}"));
        let focus_within = tile.focus.contains_focused(window, cx);
        let (primary, accent, ring, muted_fg, destructive, foreground) = (
            t.primary,
            t.accent,
            t.ring,
            t.muted_foreground,
            t.destructive,
            t.foreground,
        );
        let nearly = model::nearly_full(tile.percent);
        let tone = if nearly { destructive } else { muted_fg };

        let glyph = Self::drive_glyph(tile, nearly, cx);

        let lift_group = group.clone();
        let details = Self::drive_details(index, tile, &group, focus_within, tone, t, cx);
        let tile_box = div()
            .id(("this-pc-drive", index))
            .group(group)
            .role(Role::Button)
            .aria_label(tile.title.clone())
            .aria_description(tile.subtitle.clone())
            .test_support()
            .track_focus(&tile.focus)
            .focus(|style| style.border_color(ring))
            .flex()
            .items_start()
            .gap(space(3.))
            .w(card)
            .min_w_0()
            .flex_grow(0.)
            .flex_shrink(1.)
            .p(space(3.))
            .rounded(theme::size::RADIUS_XL)
            .border_1()
            .border_color(t.stroke)
            .bg(t.glass)
            .cursor_pointer()
            .hover(|style| style.border_color(primary.opacity(0.4)).bg(accent))
            .active(|style| style.border_color(primary.opacity(0.65)));
        self.drive_events(tile_box, index, tile, cx)
            .child(
                div()
                    .id(("this-pc-drive-picture", index))
                    .flex_none()
                    .when(!cx.reduce_motion(), |picture| {
                        picture
                            .group_hover(lift_group.clone(), |style| style.paint_scale(theme::motion::LIFT))
                            .group_active(lift_group, |style| style.paint_scale(theme::motion::PRESS))
                    })
                    .child(glyph),
            )
            .child(details)
            .text_color(foreground)
    }

    /// The quick actions of a drive: eject (removable and disc drives), then map, recent changes and duplicates
    /// (drives with a size). Each is its own tab stop, and a click on one doesn't open the drive. They are hidden
    /// until the tile is hovered or has the focus inside it.
    fn tile_actions(
        index: usize,
        tile: &DriveTile,
        group: &SharedString,
        focus_within: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = tile.title.clone();
        let eject_path = tile.path.clone();
        let eject_name = name.clone();
        let usage_path = tile.path.clone();
        let recent_path = tile.path.clone();

        let eject = model::is_ejectable(tile.kind).then(|| {
            let label = t!("Safely eject {name}", name = name.clone());
            Button::new(("this-pc-eject", index))
                .ghost()
                .xsmall()
                .icon(IconName::Unplug)
                .accessibility_label(label.clone())
                .tooltip(label)
                .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    Self::eject(&eject_path, eject_name.clone(), window, cx);
                }))
        });
        let (map, recent) = if tile.total > 0 {
            let map = Button::new(("this-pc-map", index))
                .ghost()
                .xsmall()
                .icon(IconName::LayoutDashboard)
                .accessibility_label(t!("Map disk usage"))
                .tooltip(t!("Map disk usage"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.map_usage(usage_path.clone(), cx);
                }));
            let recent = Button::new(("this-pc-recent", index))
                .ghost()
                .xsmall()
                .icon(IconName::FileClock)
                .accessibility_label(t!("Recent changes"))
                .tooltip(t!("Recent changes"))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ThisPcEvent::RecentChanges {
                        path: recent_path.clone(),
                    });
                }));
            (Some(map), Some(recent))
        } else {
            (None, None)
        };

        row_start()
            .flex_none()
            .items_center()
            .gap(space(0.5))
            .opacity(if focus_within { 1. } else { 0. })
            .group_hover(group.clone(), |style| style.opacity(1.))
            .children(eject)
            .children(map)
            .children(recent)
    }
}
