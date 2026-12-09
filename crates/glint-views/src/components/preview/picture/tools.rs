//! The tools under a picture: the chips that fit in the row, and the rest in the "..." menu.

use super::{Load, PictureView, Ready, more};
use crate::components::menus::Node;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::is_archived;
#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    /// A test that is about the menu, not the width, fixes how many chips stay in the row.
    static FORCE_INLINE: Cell<Option<usize>> = const { Cell::new(None) };
}

/// Fixes how many chips stay in the row (tests).
#[cfg(test)]
pub(crate) fn force_inline(count: Option<usize>) {
    FORCE_INLINE.with(|f| f.set(count));
}

/// A chip under the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Rotate,
    Colors,
    CopyText,
    Wallpaper,
    Backdrop,
}

/// How many chips stay in the row under the picture; the rest are under "...".
const INLINE_TOOLS: usize = 2;

impl Tool {
    /// Its id, icon, words and tooltip (`busy`: it is working, so its icon spins).
    fn look(self, busy: bool) -> (&'static str, IconName, SharedString, SharedString) {
        match self {
            Tool::Rotate => (
                "preview-rotate",
                if busy {
                    IconName::LoaderCircle
                } else {
                    IconName::RotateCwSquare
                },
                t!("Rotate"),
                t!("Turn it a quarter clockwise, in place (a photo keeps its quality: only its orientation changes)"),
            ),
            Tool::Colors => (
                "preview-colors",
                IconName::Pipette,
                t!("Colors"),
                t!("A magnifier that shows each pixel's color: click the picture to copy it (#RRGGBB)"),
            ),
            Tool::CopyText => (
                "preview-copy-text",
                if busy {
                    IconName::LoaderCircle
                } else {
                    IconName::ScanText
                },
                t!("Copy text"),
                t!("Copy the text in this picture, read by Windows' OCR"),
            ),
            Tool::Wallpaper => (
                "preview-wallpaper",
                IconName::Wallpaper,
                t!("Wallpaper"),
                t!("Set as desktop background"),
            ),
            Tool::Backdrop => (
                "preview-backdrop",
                IconName::Layers,
                t!("Backdrop"),
                t!("What shows through a transparent picture: checks, dark or light"),
            ),
        }
    }
}

impl PictureView {
    /// The row under the picture: its size, the zoom, Colors, what shows through, and Windows' tools.
    pub(super) fn tools(&self, ready: &Ready, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let small = |id: &'static str, glyph: IconName, label: SharedString, hint: SharedString| {
            Button::new(id)
                .ghost()
                .small()
                .icon(glyph)
                .label(label.clone())
                .accessibility_label(label)
                .tooltip(hint)
        };
        let dimensions = format!("{} × {}", ready.width, ready.height);
        let dims = t!("{size} px", size = dimensions);
        let zoom_chip = (self.zoom > 1.).then(|| {
            Button::new("preview-zoom")
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(t.primary.opacity(0.15))
                        .foreground(t.primary)
                        .hover(t.primary.opacity(0.25))
                        .active(t.primary.opacity(0.3)),
                )
                .compact()
                .label(format!("{:.1}×", self.zoom))
                .accessibility_label(t!("Zoom: {zoom}×", zoom = format!("{:.1}", self.zoom)))
                .tooltip(t!("Click to reset zoom to 1×"))
                .on_click(cx.listener(|this, _, _, cx| this.reset_zoom(cx)))
        });
        let order = self.tool_order(ready.alpha);
        let inline = self.inline_count(&order, dims.chars().count());
        let chips: Vec<Button> = order[..inline]
            .iter()
            .map(|tool| self.chip(*tool, &small, cx))
            .collect();
        let more = (order.len() > inline).then(|| {
            let label = t!("More picture tools");
            Button::new("preview-picture-more")
                .ghost()
                .small()
                .icon(IconName::Ellipsis)
                .accessibility_label(label.clone())
                .tooltip(label)
                .selected(self.menu.is_some())
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.open_tools(more::below(event), window, cx);
                }))
        });
        row_start()
            .flex_none()
            .overflow_hidden()
            .justify_center()
            .gap(space(1.5))
            .child(
                div()
                    .id("preview-dimensions")
                    .role(Role::Status)
                    .aria_label(dims.clone())
                    .test_support()
                    .me(1.)
                    .text_size(theme::size::XS)
                    .child(dims),
            )
            .children(zoom_chip)
            .children(chips)
            .children(more)
    }

    /// The tools that apply to this picture, most used first. The Colors lens comes first while it is on, so it
    /// is where it can be turned off.
    fn tool_order(&self, alpha: bool) -> Vec<Tool> {
        let mut tools = Vec::new();
        if self.rotatable() {
            tools.push(Tool::Rotate);
        }
        tools.push(Tool::Colors);
        if !is_archived(&self.entry) {
            tools.push(Tool::CopyText);
        }
        if self.can_be_wallpaper() {
            tools.push(Tool::Wallpaper);
        }
        if alpha {
            tools.push(Tool::Backdrop);
        }
        if self.loupe_on {
            tools.sort_by_key(|tool| *tool != Tool::Colors);
        }
        tools
    }

    /// How many chips fit in the row beside the size (`dims_chars` long), the zoom chip and the "..." button, by the
    /// width the picture's area was measured at: the row never wraps, what doesn't fit is under "...". Before the
    /// first measure it is [`INLINE_TOOLS`].
    fn inline_count(&self, order: &[Tool], dims_chars: usize) -> usize {
        #[cfg(test)]
        if let Some(count) = FORCE_INLINE.with(Cell::get) {
            return order.len().min(count);
        }
        let width = f32::from(self.area.get().width);
        if width <= 0. {
            return order.len().min(INLINE_TOOLS);
        }
        // Logical pixels, as the small buttons are drawn: a character about 7, an icon and the padding 30, a gap 6.
        let gap = 6.;
        let mut left = width - glint_model::num::nearest_f32(dims_chars) * 6.5 - 8.;
        if self.zoom > 1. {
            left -= 44. + gap;
        }
        let more = 28. + gap;
        let mut fit = 0;
        for (i, tool) in order.iter().enumerate() {
            let cost = glint_model::num::nearest_f32(tool.look(false).2.chars().count()) * 7. + 30. + gap;
            let rest = if i + 1 < order.len() { more } else { 0. };
            if left - cost < rest {
                break;
            }
            left -= cost;
            fit += 1;
        }
        fit
    }

    fn busy(&self, tool: Tool) -> bool {
        match tool {
            Tool::Rotate => self.rotating,
            Tool::CopyText => self.reading,
            _ => false,
        }
    }

    /// A chip of the row under the picture.
    fn chip(
        &self,
        tool: Tool,
        small: &impl Fn(&'static str, IconName, SharedString, SharedString) -> Button,
        cx: &mut Context<Self>,
    ) -> Button {
        let busy = self.busy(tool);
        let (id, glyph, label, hint) = tool.look(busy);
        let button = small(id, glyph, label, hint);
        // The backdrop's own name says which it is on now.
        let button = if tool == Tool::Backdrop {
            button
                .label(self.backdrop.label())
                .accessibility_label(t!("Backdrop: {name}", name = self.backdrop.label()))
        } else {
            button
        };
        button
            .selected(tool == Tool::Colors && self.loupe_on)
            .disabled(busy)
            .on_click(cx.listener(move |this, _, window, cx| this.run_tool(tool, window, cx)))
    }

    /// What a chip does.
    fn run_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        match tool {
            Tool::Rotate => self.rotate(window, cx),
            Tool::Colors => {
                self.loupe_on = !self.loupe_on;
                self.loupe = None;
                cx.notify();
            }
            Tool::CopyText => self.copy_text(window, cx),
            Tool::Wallpaper => self.set_wallpaper(window, cx),
            Tool::Backdrop => {
                self.backdrop = self.backdrop.next();
                cx.notify();
            }
        }
    }

    /// The tools that did not fit the row, as a menu under the click.
    fn open_tools(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Load::Ready(ready) = &self.load else { return };
        let order = self.tool_order(ready.alpha);
        let dims = format!("{} × {} px", ready.width, ready.height);
        let inline = self.inline_count(&order, dims.chars().count());
        let spare = order.get(inline..).unwrap_or_default().to_vec();
        let nodes: Vec<Node> = spare
            .iter()
            .map(|tool| {
                let busy = self.busy(*tool);
                let (id, glyph, label, _) = tool.look(busy);
                let mut row = more::row_of(id, label, glyph).disabled(busy);
                if *tool == Tool::Backdrop {
                    row.label = t!("Backdrop: {name}", name = self.backdrop.label());
                }
                if *tool == Tool::Colors {
                    row = row.checked(self.loupe_on);
                }
                Node::Item(row)
            })
            .collect();
        self.menu = more::open(
            nodes,
            t!("More picture tools"),
            at,
            window,
            cx,
            move |this, id, window, cx| {
                this.menu = None;
                cx.notify();
                if let Some(tool) = id.and_then(|id| spare.iter().copied().find(|tool| tool.look(false).0 == id)) {
                    this.run_tool(tool, window, cx);
                }
            },
        );
        cx.notify();
    }
}

impl PictureView {
    /// The labels of the rows of the "..." menu while it is open.
    #[cfg(test)]
    pub fn menu_labels(&self, cx: &App) -> Vec<String> {
        self.menu.as_ref().map_or_else(Vec::new, |open| {
            open.view()
                .read(cx)
                .nodes()
                .iter()
                .filter_map(|node| match node {
                    Node::Item(entry) => Some(entry.label.to_string()),
                    _ => None,
                })
                .collect()
        })
    }

    /// How many chips would stay in the row at this width (logical px), for tests.
    #[cfg(test)]
    #[must_use]
    pub fn chips_fitting(&self, width: f32) -> usize {
        self.area.set(Size {
            width: px(width),
            height: px(200.),
        });
        force_inline(None);
        let alpha = matches!(&self.load, Load::Ready(r) if r.alpha);
        self.inline_count(&self.tool_order(alpha), "640 × 420 px".chars().count())
    }
}
