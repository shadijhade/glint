//! The row under a picture: its zoom, its size and its tools, as many as there is room for, and the menu that has the
//! rest of them.

use super::viewport::Zoom;
use super::{Load, PictureView, Ready, say_copied};
use crate::components::menus::{Entry, Node, Opens};
use crate::components::preview::more;
use crate::components::preview::previewer::Previewer as _;
use crate::components::preview::toolbar::{ZoomCommand, tool_button, zoom_level};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::ocr;
use glint_model::entries::is_off_disk;
use glint_model::file_types::{is_metafile, is_photoshop, is_postscript};
use glint_model::format::format_dimensions;
use gpui_kit::{AvailableSpace, size};

/// The room between two things in the row, in quarters of a rem.
const GAP: f32 = 1.5;
/// The room at each end of the row in Quick Look, where the picture goes to the edges.
pub(super) const ENDS: f32 = 2.5;

/// What can be done with the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Rotate,
    Colors,
    Copy,
    CopyText,
    Wallpaper,
    Backdrop,
}

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Tool(Tool),
    Zoom(ZoomCommand),
    /// Zooms the picture until it covers its space.
    Fill,
}

/// What the row has room for; the menu has the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct InRow {
    zoom: bool,
    size: bool,
    /// How many of the tools, from the first.
    tools: usize,
}

/// How wide the things are that the row can have.
struct Widths {
    zoom: Pixels,
    size: Pixels,
    tools: Vec<Pixels>,
    /// The menu's button, which is always there.
    menu: Pixels,
    gap: Pixels,
}

impl Widths {
    /// What there is room for in a row `room` wide, in order of use.
    fn fit(&self, room: Pixels) -> InRow {
        let mut left = room - self.menu;
        let mut takes = |width: Pixels| {
            let fits = width + self.gap <= left;
            if fits {
                left -= width + self.gap;
            }
            fits
        };
        InRow {
            zoom: takes(self.zoom),
            size: takes(self.size),
            tools: self.tools.iter().take_while(|&&width| takes(width)).count(),
        }
    }
}

/// How wide `part` is when it has all the room it wants.
fn width_of(part: impl IntoElement, window: &mut Window, cx: &mut App) -> Pixels {
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    part.into_any_element().layout_as_root(room, window, cx).width
}

impl PictureView {
    /// The row under the picture, and what it has room for.
    pub(super) fn tools(&self, ready: &Ready, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, InRow) {
        let tools = self.tools_for(ready);
        // Like the overflow menu, keep playback reachable even in a narrow pane.
        let gap = space(GAP).to_pixels(window.rem_size());
        let ends = if self.room.is_quick_looks() { ENDS * 2. } else { 0. };
        let row_width = self.space_for(window).width - space(ends).to_pixels(window.rem_size());
        let player_width = self
            .play_button(cx)
            .map_or(px(0.), |button| width_of(button, window, cx) + gap);
        let in_row = Widths {
            zoom: width_of(self.zoom_buttons(ready, cx), window, cx),
            size: width_of(size_of(ready), window, cx),
            tools: tools
                .iter()
                .map(|&tool| width_of(self.chip(tool, cx), window, cx))
                .collect(),
            menu: width_of(self.menu_button(cx), window, cx),
            gap,
        }
        .fit(row_width - player_width);
        let row = row_start()
            .id("preview-picture-tools")
            .role(Role::Toolbar)
            .aria_label(t!("Picture tools"))
            .test_support()
            .size_full()
            .justify_center()
            .gap(space(GAP))
            .children(self.play_button(cx))
            .when(in_row.size, |row| row.child(size_of(ready)))
            .when(in_row.zoom, |row| row.child(self.zoom_buttons(ready, cx)))
            .children(tools[..in_row.tools].iter().map(|&tool| self.chip(tool, cx)))
            .child(self.menu_button(cx));
        (row.into_any_element(), in_row)
    }

    /// The tools there are for this picture, most used first. The colors lens is the first while it is on: that is
    /// where it is turned off.
    pub(super) fn tools_for(&self, ready: &Ready) -> Vec<Tool> {
        let mut tools = Vec::new();
        if self.rotatable() {
            tools.push(Tool::Rotate);
        }
        tools.push(Tool::Colors);
        // Windows reads the file for these, and reads none of Photoshop's and no EPS drawing.
        if !is_off_disk(&self.entry) && !is_photoshop(&self.entry) && !is_postscript(&self.entry) {
            if ocr::PICTURES.contains(&self.entry.ext()) || is_metafile(&self.entry) {
                tools.push(Tool::Copy);
            }
            tools.push(Tool::CopyText);
        }
        if self.can_be_wallpaper() {
            tools.push(Tool::Wallpaper);
        }
        if ready.see_through {
            tools.push(Tool::Backdrop);
        }
        if self.colors {
            tools.sort_by_key(|tool| *tool != Tool::Colors);
        }
        tools
    }

    /// Smaller, how large it is, larger, and all of it.
    fn zoom_buttons(&self, ready: &Ready, cx: &Context<Self>) -> Div {
        let zooms = |command| {
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.zoom_with(command, cx);
            })
        };
        let fits = self.zoom == Zoom::Fit;
        row_start()
            .flex_none()
            .gap(space(GAP))
            .child(
                tool_button(
                    "preview-zoom-out",
                    IconName::ZoomOut,
                    t!("Zoom out"),
                    t!("Zoom out (-)"),
                )
                .disabled(fits)
                .on_click(zooms(ZoomCommand::Out)),
            )
            .child(zoom_level("preview-zoom-level", ready.viewport.times(self.zoom)))
            .child(
                tool_button("preview-zoom-in", IconName::ZoomIn, t!("Zoom in"), t!("Zoom in (+)"))
                    .on_click(zooms(ZoomCommand::In)),
            )
            .child(
                tool_button(
                    "preview-fit",
                    IconName::Fullscreen,
                    t!("Fit to pane"),
                    t!("Fit to the pane (0)"),
                )
                .selected(fits)
                .toggled(fits)
                .on_click(zooms(ZoomCommand::Fit)),
            )
    }

    fn menu_button(&self, cx: &Context<Self>) -> Button {
        let name = t!("More picture tools");
        tool_button("preview-picture-more", IconName::Ellipsis, name.clone(), name)
            .selected(self.menu.is_some())
            .aria_expanded(self.menu.is_some())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                this.open_menu(more::below(event), window, cx);
            }))
    }

    /// Whether `tool` is at work.
    fn busy(&self, tool: Tool) -> bool {
        match tool {
            Tool::Rotate => self.rotating,
            Tool::Copy | Tool::CopyText => self.copying == Some(tool),
            Tool::Colors | Tool::Wallpaper | Tool::Backdrop => false,
        }
    }

    /// The icon of `tool`, which turns while it is at work, and its name.
    pub(super) fn look(&self, tool: Tool) -> (IconName, SharedString) {
        let (glyph, name) = match tool {
            Tool::Rotate => (IconName::RotateCwSquare, t!("Rotate")),
            Tool::Colors if self.colors && self.playback.is_some() && self.sharpening.is_some() => {
                (IconName::LoaderCircle, t!("Colors"))
            }
            Tool::Colors => (IconName::Pipette, t!("Colors")),
            Tool::Copy => (IconName::Copy, t!("Copy picture")),
            Tool::CopyText => (IconName::ScanText, t!("Copy text")),
            Tool::Wallpaper => (IconName::Wallpaper, t!("Wallpaper")),
            Tool::Backdrop => (IconName::Layers, t!("Backdrop: {name}", name = self.backdrop.label())),
        };
        (if self.busy(tool) { IconName::LoaderCircle } else { glyph }, name)
    }

    /// `tool` as a button of the row.
    fn chip(&self, tool: Tool, cx: &Context<Self>) -> Button {
        let id = match tool {
            Tool::Rotate => "preview-rotate",
            Tool::Colors => "preview-colors",
            Tool::Copy => "preview-copy-picture",
            Tool::CopyText => "preview-copy-text",
            Tool::Wallpaper => "preview-wallpaper",
            Tool::Backdrop => "preview-backdrop",
        };
        let (glyph, name) = self.look(tool);
        // The backdrop's icon says what it is, so its label is only which it is.
        let label = if tool == Tool::Backdrop {
            self.backdrop.label()
        } else {
            name.clone()
        };
        let chip = tool_button(id, glyph, name, hint(tool))
            .label(label)
            .disabled(self.busy(tool))
            .on_click(cx.listener(move |this, _, window, cx| this.run(tool, window, cx)));
        if tool == Tool::Colors {
            chip.selected(self.colors).toggled(self.colors)
        } else {
            chip
        }
    }

    fn run(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        match tool {
            Tool::Rotate => self.rotate(window, cx),
            Tool::Colors => {
                self.colors = !self.colors;
                self.pointer = None;
                cx.notify();
            }
            Tool::Copy => self.copy(say_copied, window, cx),
            Tool::CopyText => self.copy_text(window, cx),
            Tool::Wallpaper => self.set_wallpaper(window, cx),
            Tool::Backdrop => {
                self.backdrop = self.backdrop.next();
                cx.notify();
            }
        }
    }

    /// The menu's rows: the tools and the zoom that the row under the picture has no room for, and how large the picture
    /// can be shown.
    fn menu_rows(&self, ready: &Ready) -> Vec<Node> {
        let tools = self.tools_for(ready);
        let spare = tools.get(self.in_row.tools..).unwrap_or_default();
        let tool_rows = spare.iter().map(|&tool| {
            let (glyph, name) = self.look(tool);
            let row = Entry::pick(name, glyph, Choice::Tool(tool)).disabled(self.busy(tool));
            if tool == Tool::Colors {
                row.checked(self.colors)
            } else {
                row
            }
        });
        let steps = [
            Entry::pick(t!("Zoom in"), IconName::ZoomIn, Choice::Zoom(ZoomCommand::In)).hinted("+"),
            Entry::pick(t!("Zoom out"), IconName::ZoomOut, Choice::Zoom(ZoomCommand::Out))
                .hinted("-")
                .disabled(self.zoom == Zoom::Fit),
        ];
        let step_rows = steps.into_iter().filter(|_| !self.in_row.zoom);
        let sizes = [
            Entry::pick(t!("Fit to pane"), IconName::Fullscreen, Choice::Zoom(ZoomCommand::Fit))
                .hinted("0")
                .checked(self.zoom == Zoom::Fit),
            Entry::pick(t!("Actual size"), IconName::Image, Choice::Zoom(ZoomCommand::Actual))
                .hinted("1")
                .checked(self.zoom == Zoom::Times(1.)),
            Entry::pick(t!("Fill the pane"), IconName::Expand, Choice::Fill).checked(self.zoom == Zoom::Fill),
        ];
        let mut rows: Vec<Node> = tool_rows.map(Node::Item).collect();
        if !rows.is_empty() {
            rows.push(Node::Separator);
        }
        rows.extend(step_rows.chain(sizes).map(Node::Item));
        rows
    }

    fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Load::Ready(ready) = &self.load else { return };
        let rows = self.menu_rows(ready);
        self.menu = more::open(
            rows,
            t!("More picture tools"),
            at,
            Opens::DownToStart,
            window,
            cx,
            |this, choice, window, cx| {
                this.menu = None;
                cx.notify();
                match choice {
                    Some(Choice::Tool(tool)) => this.run(tool, window, cx),
                    Some(Choice::Zoom(command)) => {
                        this.zoom_with(command, cx);
                    }
                    Some(Choice::Fill) => {
                        this.zoom_to(|_, _| Zoom::Fill, None, cx);
                    }
                    None => {}
                }
            },
        );
        cx.notify();
    }
}

/// What the tooltip of `tool` says.
pub(super) fn hint(tool: Tool) -> SharedString {
    match tool {
        Tool::Rotate => {
            t!("Turn it a quarter clockwise, in place (a photo keeps its quality: only its orientation changes)")
        }
        Tool::Colors => t!("A magnifier that shows each pixel's color: click the picture to copy it (#RRGGBB)"),
        Tool::Copy => t!("Copy the picture itself, to paste it in a chat or a document"),
        Tool::CopyText => t!("Copy the text in this picture, read by Windows' OCR"),
        Tool::Wallpaper => t!("Set as desktop background"),
        Tool::Backdrop => t!("What shows through a transparent picture: checks, dark or light"),
    }
}

/// The picture's own size, as the row says it.
fn size_of(ready: &Ready) -> impl IntoElement {
    let own = ready.own.size.map(f32::round);
    let words = t!("{size} px", size = format_dimensions(own.width, own.height));
    div()
        .id("preview-dimensions")
        .role(Role::Status)
        .aria_label(words.clone())
        .test_support()
        .flex_none()
        .whitespace_nowrap()
        .text_size(theme::size::XS)
        .child(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a row `room` wide has of a zoom of 140, a size of 90 and tools of 70, 60 and 80, with 24 for the menu.
    fn fit(room: f32) -> (bool, bool, usize) {
        let widths = Widths {
            zoom: px(140.),
            size: px(90.),
            tools: vec![px(70.), px(60.), px(80.)],
            menu: px(24.),
            gap: px(6.),
        };
        let InRow { zoom, size, tools } = widths.fit(px(room));
        (zoom, size, tools)
    }

    #[test]
    fn the_row_has_what_there_is_room_for_in_order_of_use() {
        // All of it and the gaps between: 24 + 146 + 96 + 76 + 66 + 86.
        assert_eq!(fit(494.), (true, true, 3));
        assert_eq!(fit(493.9), (true, true, 2));
        assert_eq!(fit(408.), (true, true, 2));
        assert_eq!(fit(407.9), (true, true, 1));
        assert_eq!(fit(266.), (true, true, 0));
        assert_eq!(fit(170.), (true, false, 0));
    }

    #[test]
    fn what_is_too_wide_makes_room_for_what_comes_after_it() {
        assert_eq!(fit(169.9), (false, true, 0));
        assert_eq!(fit(110.), (false, false, 1), "the second tool waits for the first");
        assert_eq!(fit(99.), (false, false, 0));
        assert_eq!(fit(0.), (false, false, 0), "the menu alone, which has everything");
    }
}
