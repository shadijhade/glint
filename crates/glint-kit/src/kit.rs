//! The kit: the one place views get their controls and layout helpers from.
//!
//! Views import `crate::kit::prelude::*` and nothing from gpui-component. The kit re-exports the pieces Glint uses
//! under Glint's names and adds its own helpers, so a change in gpui-component's API changes only this file.
//!
//! The Arabic interface is mirrored, so a view never says "left" or "right". It says [`row_start`],
//! [`Logical::align_start`], [`Logical::ps`] and so on. [`isolate`] wraps a string whose first letter is right to
//! left so DirectWrite orders it as its own paragraph. [`space`] turns `n` into `n` × 0.25 rem, Tailwind's unit.
//! [`icon`] is a Lucide icon at the text size; icons that point mirror with [`back_icon`] and [`forward_icon`].

use crate::{i18n, theme};
use glint_model::num::nearest_f64;
use glint_model::text::{self, is_direction_control, is_line_break, is_rtl_letter};
use glint_win::memory::{Wiping, wipe_stack};
use gpui_kit::accesskit::{Live, Role};
use gpui_kit::component::{h_flex, v_flex};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

mod edit_menu;
mod follows;
mod ground;
pub mod joined;
pub mod parts;
mod presence;

pub use follows::{FollowsKeyboard, follows_keyboard};
pub use ground::{OnGround, on_ground};
#[cfg(any(test, feature = "test-support"))]
pub use presence::leaving;
pub use presence::{
    Arrival, FoldArrow, Leaves, Uncovered, afterimages, arrives, fold_arrow, leaves, settling, uncovered,
};

/// Gives the kit's controls what they take from Glint, in the interface's language: the menu of a text box, what the
/// button is called that closes a dialog or a notice, and the lines signs are drawn with. It comes after `gpui_kit::init`.
pub fn init(cx: &mut App) {
    gpui_kit::component::set_icon_resolver(cx, crate::art::path_for);
    gpui_kit::component::input::set_context_menu(edit_menu::of, cx);
    gpui_kit::component::set_close_name(|| crate::t!("Close"), cx);
}

/// What `build` makes for the box it is given, built once that box is laid out: in the same frame, so it is
/// made for the room it has now. A view that reads its own size back from the frame before is a frame late
/// when its room changes at once (a pane opens beside it), and shows that one frame laid out for the room it
/// had. The box itself is laid out like any other (give it a size), and what is built fills it.
#[must_use]
pub fn fitted(
    build: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) -> gpui_kit::AnyElement + 'static,
) -> Canvas<gpui_kit::AnyElement> {
    canvas(
        move |bounds, window, cx| {
            let mut made = build(bounds, window, cx);
            made.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
            made
        },
        |_, mut made, window, cx| made.paint(window, cx),
    )
}

/// Everything a view imports.
pub mod prelude {
    pub use super::{Arrival, afterimages, arrives, fitted, fold_arrow, follows_keyboard, leaves, settling, uncovered};
    pub use super::{
        Button, ButtonCustomVariant, ButtonVariants, Checkbox, Column, DataTable, DialogFooter, Disableable, Icon,
        IconName, Input, InputEvent, InputState, Kbd, Notification, ScrollableElement, Selectable, Sizable, Spinner,
        Switch, TableDelegate, TableState, TitleBar, WindowExt,
    };
    pub use super::{
        CapacityTone, LineAt, Logical, Page, Picture, ReadOut, Z_FLYOUT, Z_HINTS, Z_PEEK, align_row, back_icon,
        bring_into_view, capacity_bar, clears_on_escape, col, drive_icon, edge_line, escape_clears, focus_ring,
        forward_icon, free_of, icon, is_nearly_full, isolate, keeps_wheel, kind_icon, known_icon, loading_sweep,
        menu_max_height, password_box, release_images, release_images_everywhere, release_returned, row, row_start,
        rows_in_sight, space, text_box, tooltip,
    };
    pub use super::{Confirm, IndexPath, Select, SelectEvent, SelectState};
    pub use super::{h_resizable, resizable_panel, v_resizable};
    pub use crate::theme::glass::Floats as _;
    pub use gpui_kit::prelude::*;
    pub use gpui_kit::*;
    // With gpui-kit's test-support, `gpui_kit::*` brings GPUI's own `test` macro, which would shadow Rust's
    // `#[test]` in every module that imports this prelude (and make `#[gpui_kit::test]` expand into itself
    // until the compiler gives up). An explicit re-export wins over the glob and keeps `#[test]` Rust's. It is
    // in every build because the crates above compile this one without `cfg(test)` for their tests.
    pub use core::prelude::v1::test;
}

pub use gpui_kit::assets::IconName;

/// A one-line tooltip for any element with an id: `.tooltip(move |window, cx| kit::tooltip(text.clone(), window, cx))`.
/// Buttons take `.tooltip(text)` directly.
pub fn tooltip(text: SharedString, window: &mut Window, cx: &mut App) -> gpui_kit::AnyView {
    gpui_kit::component::tooltip::Tooltip::new(breaks_at_folders(text)).build(window, cx)
}

/// `text` with a place behind each backslash where a row can end. A path has no other, so a long one was cut in the
/// middle of a folder's name. The two backslashes before a server's name stay with it. Visual text only, as with
/// [`isolate`].
#[must_use]
pub fn breaks_at_folders(text: SharedString) -> SharedString {
    if text.contains('\\') {
        text.replace('\\', "\\\u{200B}")
            .replace("\\\u{200B}\\\u{200B}", "\\\u{2060}\\")
            .into()
    } else {
        text
    }
}

/// `text` on one line, with a blank between lines of its own. Where it doesn't fit, it ends in "…". A tooltip has all of
/// a text that isn't drawn as it is.
pub fn one_line(id: impl Into<ElementId>, text: SharedString) -> impl IntoElement {
    one_line_with(id, text, tooltip)
}

/// [`one_line`], with what `whole` makes of the text in place of the tooltip.
fn one_line_with(
    id: impl Into<ElementId>,
    text: SharedString,
    whole: impl Fn(SharedString, &mut Window, &mut App) -> gpui_kit::AnyView + 'static,
) -> impl IntoElement {
    let line = without_breaks(&text);
    stacked(id, text, [line], whole).overflow_hidden()
}

/// The first `most` lines of `text` under one another. Each ends in "…" where it doesn't fit, and the last one also when
/// there are more. A tooltip has all of a text that isn't drawn whole. Letters taller than their line are drawn whole,
/// where [`one_line`] cuts them.
pub fn first_lines(id: impl Into<ElementId>, text: SharedString, most: usize) -> impl IntoElement {
    first_lines_with(id, text, most, tooltip)
}

/// [`first_lines`], with what `whole` makes of the text in place of the tooltip.
fn first_lines_with(
    id: impl Into<ElementId>,
    text: SharedString,
    most: usize,
    whole: impl Fn(SharedString, &mut Window, &mut App) -> gpui_kit::AnyView + 'static,
) -> impl IntoElement {
    let lines = Vec::from_iter(text::first_lines(&text, most).map(SharedString::from));
    stacked(id, text, lines, whole)
}

/// `lines` under one another, each cut with "…" where it doesn't fit. Over them is what `whole` makes of `text`, unless
/// all the lines of `text` are drawn as they are.
fn stacked(
    id: impl Into<ElementId>,
    text: SharedString,
    lines: impl IntoIterator<Item = SharedString>,
    whole: impl Fn(SharedString, &mut Window, &mut App) -> gpui_kit::AnyView + 'static,
) -> Div {
    let id = id.into();
    let lines = Vec::from_iter(lines.into_iter().map(StyledText::new));
    let drawn = Vec::from_iter(lines.iter().map(|line| line.layout().clone()));
    let tooltip = Rc::new(move |window: &mut Window, cx: &mut App| {
        let is_whole = drawn.iter().map(TextLayout::text).eq(text::lines(&text));
        (!is_whole).then(|| whole(text.clone(), window, cx))
    });
    let lines = lines.into_iter().enumerate().map(|(at, line)| {
        let id = match at {
            0 => id.clone(),
            _ => (id.clone(), at.to_string()).into(),
        };
        let tooltip = tooltip.clone();
        InteractiveText::new(id, line).tooltip(move |_, window, cx| tooltip(window, cx))
    });
    div().min_w_0().whitespace_nowrap().text_ellipsis().children(lines)
}

/// `text` with a blank between its lines.
fn without_breaks(text: &SharedString) -> SharedString {
    if !text.contains(is_line_break) {
        return text.clone();
    }
    let lines: Vec<&str> = text.split(is_line_break).filter(|line| !line.is_empty()).collect();
    lines.join(" ").into()
}

/// Overlay priorities (`deferred(..).with_priority(..)`) rise from this one and stay below tooltips (200). This
/// one is for panels that hang off a field (the address's suggestions, the find box's options) and the autoscroll
/// marker.
pub const Z_HINTS: usize = 10;
/// The peek card shown for the item under the pointer.
pub const Z_PEEK: usize = 15;
/// The address bar's folder flyouts.
pub const Z_FLYOUT: usize = 20;
/// Menus and pop-ups, at gpui-kit's own priority for them.
pub const Z_POPUP: usize = gpui_kit::base::POPUP_PRIORITY;
/// Hop mode's letter badges, over every menu.
pub const Z_HOP: usize = Z_POPUP + 20;

/// The tallest a menu, dropdown or popover may be, so no menu takes the whole window (what doesn't fit scrolls
/// inside it): three quarters of the window's height, never more than 600 px; in a small window up to 80 % of it,
/// at most 480 px. A picture's menu, the longest of a file's (head, strips, twelve rows), is about 515 px, so it shows
/// whole in a window 690 px tall or more. A very short window gets at most its own height. Every menu uses this one
/// rule: the right-click menus, the dock's menus, the kit's popup menus
/// (`vendor/gpui-component-0.9.1/src/menu/popup_menu.rs` has a copy), flyouts.
#[must_use]
pub fn menu_max_height(window: &Window) -> Pixels {
    menu_height_cap(window.viewport_size().height)
}

/// [`menu_max_height`] for a window `height` tall.
#[must_use]
pub fn menu_height_cap(height: Pixels) -> Pixels {
    (height * 0.75)
        .max((height * 0.8).min(px(480.)))
        .min(px(600.))
        .max(px(160.).min(height))
}

/// How many rows tall a list of `rows` is where there is room for `most`. One that goes on ends in the middle of a row, which
/// says so.
#[must_use]
pub fn rows_in_sight(rows: usize, most: f32) -> f32 {
    let rows = glint_model::num::nearest_f32(rows);
    if rows <= most {
        rows
    } else {
        ((most - 0.5).floor() + 0.5).max(1.)
    }
}

/// A known folder's icon, as the sidebar, This PC and the address bar draw it.
#[must_use]
pub fn known_icon(id: glint_model::paths::KnownId) -> IconName {
    use glint_model::paths::KnownId as K;
    match id {
        K::Home => IconName::House,
        K::Desktop => IconName::Monitor,
        K::Documents => IconName::FileText,
        K::Downloads => IconName::Download,
        K::Pictures => IconName::Image,
        K::Music => IconName::Music,
        K::Videos => IconName::Film,
    }
}

/// A drive's icon by its kind, as the sidebar, This PC and the address bar draw it.
#[must_use]
pub fn drive_icon(kind: glint_core::fsx::DriveKind) -> IconName {
    use glint_core::fsx::DriveKind as K;
    match kind {
        K::Fixed | K::Ram | K::Unknown => IconName::HardDrive,
        K::Removable => IconName::Usb,
        K::Device => IconName::Smartphone,
        K::Network => IconName::Server,
        K::Cdrom => IconName::Disc,
        K::Wsl => IconName::SquareTerminal,
    }
}

/// The color of a capacity bar for a drive with room, where the theme has none for these bars (one nearly full is red
/// whatever it is).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapacityTone {
    /// Gray, for a bar among rows of other things (the rail's drives), so the accent stays for what is chosen there.
    Quiet,
    /// The accent, as on a drive's own card.
    Accent,
}

impl CapacityTone {
    /// What a bar of this tone is filled with: the color that the theme has for these bars, or else its own.
    #[must_use]
    pub fn fill(self, t: &theme::Tokens) -> gpui_kit::Hsla {
        t.drive_bar.unwrap_or_else(|| match self {
            Self::Quiet => t.muted_foreground.opacity(0.7),
            Self::Accent => t.primary,
        })
    }
}

/// Whether a drive's used share rounds to 90% or more (its bar and status LED turn destructive red).
#[must_use]
pub fn is_nearly_full(total: u64, free: u64) -> bool {
    if total == 0 {
        return false;
    }
    let used = (nearest_f64(total.saturating_sub(free)) / nearest_f64(total)).clamp(0., 1.);
    (used * 100. + 0.5).floor() >= 90.
}

/// The used-space bar of a drive (or a cloud), red when nearly full like Explorer's, else in the theme's color for these
/// bars or in `tone`: `height` tall, filling from the reading direction's start. None when the total isn't known.
pub fn capacity_bar(total: u64, free: u64, height: Rems, tone: CapacityTone, cx: &App) -> Option<Div> {
    if total == 0 {
        return None;
    }
    let t = theme::tokens(cx);
    let used = (nearest_f64(total.saturating_sub(free)) / nearest_f64(total)).clamp(0., 1.);
    // One even color for a drive with room; plain red for one nearly full (matching
    // `this_pc::model::nearly_full`), whatever the tone.
    let fill = if is_nearly_full(total, free) {
        t.destructive
    } else {
        tone.fill(t)
    };
    Some(
        row_start()
            .h(height)
            .w_full()
            .overflow_hidden()
            .rounded_full()
            // See-through, so the empty part shows on the chrome as well as on the sheet.
            .bg(t.pressed)
            .child(
                div()
                    .h_full()
                    .w(gpui_kit::relative(glint_model::num::nearest_f32(used)))
                    .rounded_full()
                    .bg(fill),
            ),
    )
}

/// A thin bar that says something is being read: the glint sweeping from the start edge to the end, again and
/// again, over a faint track. With motion off it is the glint, still. Give it a width where it is used.
pub fn loading_sweep(id: impl Into<ElementId>, cx: &App) -> gpui_kit::AnyElement {
    use gpui_kit::{Animation, AnimationExt as _, px, relative};
    let track = div()
        .w_full()
        .h(px(2.))
        .overflow_hidden()
        .bg(theme::tokens(cx).primary.opacity(0.16));
    if cx.reduce_motion() {
        return track
            .child(div().size_full().bg(theme::glint_fill(cx)))
            .into_any_element();
    }
    let rtl = i18n::is_rtl();
    track
        .child(
            div()
                .h_full()
                .w(relative(0.4))
                .rounded_full()
                .bg(theme::glint_fill(cx))
                .with_animation(
                    id,
                    Animation::new(Duration::from_millis(1100))
                        .repeat()
                        .with_easing(gpui_kit::ease_in_out),
                    move |bar, delta| {
                        // From just off the start edge to just off the end.
                        let at = relative(-0.4 + 1.4 * delta);
                        if rtl { bar.right(at) } else { bar.left(at) }
                    },
                ),
        )
        .into_any_element()
}

/// "12 GB free of 476 GB", or nothing when the total isn't known.
#[must_use]
pub fn free_of(total: u64, free: u64) -> SharedString {
    if total == 0 {
        return SharedString::default();
    }
    crate::t!(
        "{free} free of {total}",
        free = glint_model::format::format_size(free),
        total = glint_model::format::format_size(total)
    )
}

/// The icon a kind of file gets (`glint_model::file_types::kind_of(entry).icon`). Its colors come from
/// `theme::kind_tone`.
#[must_use]
pub fn kind_icon(icon: glint_model::file_types::Icon) -> IconName {
    use glint_model::file_types::Icon as K;
    match icon {
        K::AppWindow => IconName::AppWindow,
        K::BookOpen => IconName::BookOpen,
        K::Database => IconName::Database,
        K::Disc => IconName::Disc,
        K::File => IconName::File,
        K::FileArchive => IconName::FileArchive,
        K::FileAudio => IconName::FileHeadphone, // lucide renamed file-audio
        K::FileCode => IconName::FileCode,
        K::FileCog => IconName::FileCog,
        K::FileImage => IconName::FileImage,
        K::FileJson => IconName::FileBraces, // lucide renamed file-json
        K::FileLock => IconName::FileLock,
        K::FileSpreadsheet => IconName::FileSpreadsheet,
        K::FileText => IconName::FileText,
        K::FileType => IconName::FileType,
        K::FileVideo => IconName::FilePlay, // lucide renamed file-video
        K::Folder => IconName::Folder,
        K::Link => IconName::Link,
        K::Presentation => IconName::Presentation,
        K::SquareTerminal => IconName::SquareTerminal,
    }
}
/// The action Enter makes in a dialog (`on_action(cx.listener(|this, _: &Confirm, ..| ..))`).
pub use gpui_kit::base::actions::Confirm;
/// A row in a list (`SelectState::set_selected_index(Some(IndexPath::new(row)), ..)`).
pub use gpui_kit::component::IndexPath;
pub use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
pub use gpui_kit::component::checkbox::Checkbox;
pub use gpui_kit::component::dialog::DialogFooter;
/// The full name of the grammar an [`Editor`] highlights a language with, if it has one, and what that makes of some code
/// in a theme.
#[cfg(any(test, feature = "test-support"))]
pub use gpui_kit::component::highlighter::{HighlightTheme, grammar_name, highlight_code};
/// A text box's own Redo, for a box inside something that has keys of its own for Redo.
pub use gpui_kit::component::input::Redo as RedoTyping;
/// A read-only (or editable) code view with syntax highlighting (syntect's grammars), virtualized: the text
/// and code previews. And a multi-line text box.
pub use gpui_kit::component::input::{Editor, EditorState, Textarea, TextareaState};
pub use gpui_kit::component::input::{Enter, Input, InputEvent, InputState, Paste};
/// What marks ranges of an [`Editor`]'s text, such as the matches of a search, and what tells where a text's lines begin.
pub use gpui_kit::component::input::{RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt};
pub use gpui_kit::component::kbd::Kbd;
#[cfg(any(test, feature = "test-support"))]
pub use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
pub use gpui_kit::component::notification::{Notification, NotificationType};
/// A scrolling element's scrollbar: `.overflow_y_scrollbar()` makes an element scroll with one, and
/// `.vertical_scrollbar(&handle)` lays one over an element whose list scrolls by `handle`. Never over the element that
/// scrolls, as its bar would go away with what it scrolls (#77). And never the base `Scrollbar` as a plain child: a
/// `div()` lays that out after its other children, below the list, where nobody sees it (#14).
pub use gpui_kit::component::scroll::ScrollableElement;

/// Keeps the mouse wheel for a list inside another scrolling area. One of the kit's (a dialog's body, which scrolls
/// when the window is too short for the dialog) takes the wheel before anything in it hears of it, whenever it has
/// somewhere to scroll to, so a list in a dialog taller than its window never scrolled by the wheel: the dialog did.
/// A plain one (Settings' page, around its lists of chips) hears the same turn after the list, and the two moved at
/// once.
///
/// Give it `handle`, which the list scrolls by, and make it the first child of the (relative) element the list
/// fills, so that it is painted before the list. While the list can still move the way the wheel turns, the areas
/// around are told the list has the wheel (the kit's own `claim_scroll`, as its lists and text boxes do), the list
/// scrolls by its own listener, and nothing behind it scrolls as well. At the list's end the wheel goes on to the
/// area around it, as in a web page.
pub fn keeps_wheel<H: gpui_kit::base::ScrollbarHandle + Clone>(handle: &H) -> impl IntoElement + use<H> {
    use gpui_kit::{DispatchPhase, HitboxBehavior, ScrollEvent, canvas, px};
    let handle = handle.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let (list, kept) = (hitbox.id, Rc::new(std::cell::Cell::new(false)));
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !list.should_handle_scroll(window) {
                    return;
                }
                if phase == DispatchPhase::Capture {
                    // The offset runs from 0 at the top down to minus what is out of sight.
                    let turn = event.delta.pixel_delta(window.line_height());
                    let hidden = (handle.content_size().height - handle.viewport_bounds().size.height).max(px(0.));
                    let at = handle.offset().y;
                    // Half a pixel is no way to go. `Pixels` tell 0 from -0, and a list that is all in sight has either.
                    let left = if turn.y > px(0.) { -at } else { hidden + at };
                    let moves = turn.y.abs() >= turn.x.abs() && left > px(0.5);
                    kept.set(moves);
                    if moves {
                        gpui_kit::base::claim_scroll(list, cx);
                    }
                } else if kept.get() {
                    // The list's own listener, registered after this one, has scrolled it by now: the scrolling
                    // elements behind hear nothing, or they would scroll too.
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Drawn over an item of a list that scrolls by `scroll`: scrolls the list until all of the item shows, or its top and as
/// much as fits. `view` is the view the list is in. Styled to reach past the item (`.top(space(-2.))`), it shows as much
/// beside the item too.
#[must_use]
pub fn bring_into_view(scroll: ScrollHandle, view: EntityId) -> impl IntoElement + Styled {
    use gpui_kit::{canvas, point, px};
    canvas(
        move |item, window, _| {
            let list = scroll.bounds();
            let by = (item.bottom() - list.bottom()).max(px(0.)).min(item.top() - list.top());
            if by != px(0.) {
                scroll.set_offset(scroll.offset() - point(px(0.), by));
                // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame, it counts.
                window.on_next_frame(move |_, cx| cx.notify(view));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}
/// Rendered Markdown (CommonMark and GitHub's extensions) and plain rich text: the Markdown preview, notes.
pub use gpui_kit::base::text::{CODE_BLOCK_GROUP, CodeBlock, TABLE_GROUP};
/// A drop-down list (`Select` over a `SelectState<Vec<SharedString>>` entity; it emits `SelectEvent::Confirm`).
pub use gpui_kit::component::select::{Select, SelectEvent, SelectState};
pub use gpui_kit::component::spinner::Spinner;
pub use gpui_kit::component::switch::Switch;
pub use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableEvent, TableSelection, TableState};
pub use gpui_kit::component::text::{
    MarkdownExtensions, MarkdownNode, MissingImage, RangeHighlight, RenderedText, TableData, TextView, TextViewState,
    markdown_ast,
};
pub use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, TitleBar, WindowExt};
pub use gpui_kit::component::{h_resizable, resizable_panel, v_resizable};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Canvas, Div, ElementId, EntityId, FocusHandle, InteractiveText, IntoElement, Pixels, Rems,
    ScrollHandle, SharedString, StyledText, TestSupportExt as _, TextLayout, Window, canvas, div, px, rems,
};

/// A horizontal flex row, children centred vertically (`flex items-center`).
#[must_use]
pub fn row() -> Div {
    h_flex()
}

/// A vertical flex column (`flex flex-col`).
#[must_use]
pub fn col() -> Div {
    v_flex()
}

/// A row that starts at the reading direction's start edge: left to right in English, right to left in
/// Arabic. Use it wherever a row's order carries meaning (an icon then its label, back/forward/up, a
/// toolbar). Children are written in logical order; the row reverses itself.
#[must_use]
pub fn row_start() -> Div {
    let row = h_flex();
    if i18n::is_rtl() { row.flex_row_reverse() } else { row }
}

/// A row with its children at the start edge, spread as `gap` apart, in logical order.
#[must_use]
pub fn align_row(gap: f32) -> Div {
    row_start().gap(space(gap))
}

/// `parts` drawn one after another with the separator's words around them as [`i18n::join`] puts them, each word an
/// element of its own without the spaces at its ends, which the row's gap stands for.
#[must_use]
pub fn set_apart(
    parts: impl IntoIterator<Item = gpui_kit::AnyElement>,
    separator: i18n::Separator,
) -> Vec<gpui_kit::AnyElement> {
    i18n::set_apart(parts.into_iter().collect(), separator, |words| {
        let words = words.trim();
        (!words.is_empty()).then(|| div().child(words).into_any_element())
    })
}

/// `n` × 0.25 rem: Tailwind's spacing unit, so `space(3.)` is `gap-3`: 12 px at the usual 16 px rem, and it scales with
/// the text-size setting.
#[must_use]
pub fn space(n: f32) -> Rems {
    rems(n * 0.25)
}

/// A Lucide icon at the surrounding text size, in the surrounding text color.
#[must_use]
pub fn icon(name: IconName) -> Icon {
    Icon::from(name)
}

/// The "back" arrow: points left in English, right in Arabic.
#[must_use]
pub fn back_icon() -> IconName {
    if i18n::is_rtl() {
        IconName::ArrowRight
    } else {
        IconName::ArrowLeft
    }
}

/// The "forward" arrow: points right in English, left in Arabic.
#[must_use]
pub fn forward_icon() -> IconName {
    if i18n::is_rtl() {
        IconName::ArrowLeft
    } else {
        IconName::ArrowRight
    }
}

/// Layout in the reading direction's terms. Implemented for every styled element, so
/// `col().align_start().ps(3.)` reads the same in both directions.
pub trait Logical: Styled + Sized {
    /// Children of a column sit at the start edge (left in English, right in Arabic).
    #[must_use]
    fn align_start(self) -> Self {
        if i18n::is_rtl() {
            self.items_end()
        } else {
            self.items_start()
        }
    }

    /// Children of a row sit at the end edge (right in English, left in Arabic). `justify_end` is the right edge in
    /// both, in a mirrored row too.
    #[must_use]
    fn pack_end(self) -> Self {
        if i18n::is_rtl() {
            self.justify_start()
        } else {
            self.justify_end()
        }
    }

    /// Text starts at the start edge.
    #[must_use]
    fn text_start(self) -> Self {
        if i18n::is_rtl() {
            self.text_right()
        } else {
            self.text_left()
        }
    }

    /// Text ends at the end edge (numbers in a column, for one).
    #[must_use]
    fn text_end(self) -> Self {
        if i18n::is_rtl() {
            self.text_left()
        } else {
            self.text_right()
        }
    }

    /// Padding at the start edge, in 4 px units (Tailwind's `ps-*`).
    #[must_use]
    fn ps(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.pr(space(n))
        } else {
            self.pl(space(n))
        }
    }

    /// Padding at the end edge (`pe-*`).
    #[must_use]
    fn pe(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.pl(space(n))
        } else {
            self.pr(space(n))
        }
    }

    /// Margin at the start edge (`ms-*`).
    #[must_use]
    fn ms(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.mr(space(n))
        } else {
            self.ml(space(n))
        }
    }

    /// Margin at the end edge (`me-*`).
    #[must_use]
    fn me(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.ml(space(n))
        } else {
            self.mr(space(n))
        }
    }
}

impl<T: Styled + Sized> Logical for T {}

/// What a screen reader reads out by itself, wherever the keyboard is.
pub trait ReadOut: StatefulInteractiveElement {
    /// Read out as it comes and as its name changes, while `is_so`. The row that the arrows are on is one, where the
    /// keyboard stays in the box beside it.
    #[must_use]
    fn read_out(self, is_so: bool) -> Self {
        if is_so { self.aria_live(Live::Polite) } else { self }
    }

    /// Says `words`, as a `role`. What went wrong ([`Role::Alert`]) is read out.
    #[must_use]
    fn tells(self, role: Role, words: impl Into<SharedString>) -> Self {
        self.role(role).aria_label(words).read_out(role == Role::Alert)
    }
}

impl<T: StatefulInteractiveElement> ReadOut for T {}

/// Right-to-left isolate: RLI … PDI around `text` when its first letter is right to left, so DirectWrite
/// orders it as its own right-to-left paragraph whatever surrounds it (an Arabic file name in an English
/// row). Text that starts with a left-to-right letter, or has none, comes back unchanged. Visual text only:
/// never put the wrapped string in a path, an input's value or an accessibility label ([`spoken`] takes the controls
/// out of a label made of drawn text).
pub fn isolate(text: impl Into<SharedString>) -> SharedString {
    if i18n::is_rtl() {
        // Beside other text that reads the same way: an embedding, which the window's text honours to the end of the
        // line, where it leaves an ellipsis or an extension after an isolate at the wrong side.
        return rtl_line(text);
    }
    enclose_if_rtl(text.into(), '\u{2067}', '\u{2069}')
}

/// `text` between `open` and `close` when its first letter reads right to left, else unchanged.
fn enclose_if_rtl(text: SharedString, open: char, close: char) -> SharedString {
    let first_strong = text.chars().find(|ch| ch.is_alphabetic());
    if first_strong.is_some_and(is_rtl_letter) {
        format!("{open}{text}{close}").into()
    } else {
        text
    }
}

/// A name or a folder inside a line, "{old} → {new}", as an isolate of its own: FSI … PDI around `text` when any
/// letter of it reads right to left, so an Arabic name keeps its order beside the arrow and the name next to it,
/// whatever direction either has. Other text comes back unchanged. Visual text only, as with [`isolate`].
pub fn isolate_name(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if text.chars().any(is_rtl_letter) {
        format!("\u{2068}{text}\u{2069}").into()
    } else {
        text
    }
}

/// A line of words, numbers and units ("6 folders · 15 files · 13 MB") as its own right-to-left paragraph when its
/// first letter is right to left: RLE … PDF around it. [`isolate`] is not enough for these: a line that begins with
/// a number keeps the number at the left of an isolate, as the left-to-right paragraph it sits in puts it, while an
/// embedding sets the whole line from the right. Text that starts with a left-to-right letter comes back unchanged.
/// Visual text only, as with [`isolate`].
pub fn rtl_line(text: impl Into<SharedString>) -> SharedString {
    enclose_if_rtl(text.into(), '\u{202B}', '\u{202C}')
}

/// A number and its unit ("158 KB", "72 ms") kept in their reading order inside a right-to-left language's line:
/// LRE … PDF around `text` while the interface's language is written right to left (Arabic), else as it is.
/// Without it, "158 KB" at the end of an Arabic line reads "KB 158": the bidirectional algorithm sets the number
/// apart from its unit. An embedding, as [`rtl_line`] uses: the window's text doesn't honour the newer isolates
/// for this (LRI … PDI changed nothing on screen). Visual text only, as with [`isolate`]. What `format_size` and
/// `format_duration` give is in order already, and stays as it is.
pub fn ltr_unit(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if glint_model::i18n::is_rtl(i18n::language()) && !text.starts_with('\u{202A}') {
        format!("\u{202A}{text}\u{202C}").into()
    } else {
        text
    }
}

/// `code` as it is drawn: with blanks for its tabs, and each line from the left, whatever letters it begins with. An
/// embedding keeps it so, as in [`ltr_unit`]. Visual text only, as with [`isolate`].
#[must_use]
pub fn as_code(code: &str) -> SharedString {
    let code = text::without_tabs(code);
    if !code.chars().any(is_rtl_letter) {
        return code.into_owned().into();
    }
    let lines: Vec<String> = code.split('\n').map(|line| format!("\u{202A}{line}\u{202C}")).collect();
    lines.join("\n").into()
}

/// `text` without the direction controls [`isolate`], [`rtl_line`] and [`ltr_unit`] put in and the marks of an Arabic
/// line ([`glint_model::i18n::from_its_side`], [`glint_model::i18n::put`]), for an accessibility label made of drawn
/// text. A screen reader reads text in its logical order, which needs none of them, and NVDA passes invisible direction
/// characters on to a braille display, each in a cell of its own (nvaccess/nvda#10634).
#[must_use]
pub fn spoken(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if text.chars().any(is_direction_control) {
        text.chars()
            .filter(|&ch| !is_direction_control(ch))
            .collect::<String>()
            .into()
    } else {
        text
    }
}

/// An accessible name made of a label and its value, "Size: 2 KB", with the words the interface's language puts
/// between the two (Chinese "：") and without the direction controls of drawn text ([`spoken`]).
#[must_use]
pub fn label_and_value(label: &str, value: &str) -> SharedString {
    // For translators: an accessible name made of a label and its value, as "Size: 2 KB" or "SHA-256: 3a7f…".
    spoken(crate::t!("{label}: {value}", label = label, value = value))
}

/// Which way Page Up or Page Down moves what scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Toward the start: Page Up.
    Up,
    /// Toward the end: Page Down.
    Down,
}

impl Page {
    /// Which way `keystroke` moves what scrolls, when it is one of the two keys by itself.
    #[must_use]
    pub fn of(keystroke: &gpui_kit::Keystroke) -> Option<Self> {
        match keystroke.key.as_str() {
            _ if keystroke.modifiers.modified() => None,
            "pageup" => Some(Page::Up),
            "pagedown" => Some(Page::Down),
            _ => None,
        }
    }

    /// A vertical scroll offset moved `step` this way. Offsets go below zero toward the end, as GPUI keeps them.
    #[must_use]
    pub fn moved(self, offset: Pixels, step: Pixels) -> Pixels {
        match self {
            Page::Up => offset + step,
            Page::Down => offset - step,
        }
    }
}

/// Scrolls what `handle` is of a page (0.85 of what shows) the way `page` says. Returns whether it moved.
#[must_use]
pub fn page_scroll(handle: &ScrollHandle, page: Page) -> bool {
    let max = handle.max_offset().y;
    if max <= px(0.) {
        return false;
    }
    let offset = handle.offset();
    let step = handle.bounds().size.height * 0.85;
    let top = page.moved(offset.y, step).clamp(-max, px(0.));
    if top == offset.y {
        return false;
    }
    handle.set_offset(gpui_kit::point(offset.x, top));
    true
}

/// [`page_scroll`] for a `uniform_list`.
#[must_use]
pub fn page_list(handle: &gpui_kit::UniformListScrollHandle, page: Page) -> bool {
    page_scroll(&handle.0.borrow().base_handle, page)
}

/// [`page_list`], then redraws the view `cx` is for when the list moved. Returns whether it moved.
pub fn page_view<V: 'static>(handle: &gpui_kit::UniformListScrollHandle, page: Page, cx: &mut Context<V>) -> bool {
    let moved = page_list(handle, page);
    if moved {
        cx.notify();
    }
    moved
}

/// The one dialog view of type `T` that is open (the palette, Quick Look), kept as a global so actions reach it.
pub struct DialogView<T: 'static>(gpui_kit::WeakEntity<T>);

impl<T: 'static> gpui_kit::Global for DialogView<T> {}

impl<T: 'static> DialogView<T> {
    /// Records `view` as the open dialog of its type.
    pub fn set(view: &gpui_kit::Entity<T>, cx: &mut App) {
        cx.set_global(Self(view.downgrade()));
    }

    /// The view recorded, while it lives.
    #[must_use]
    pub fn get(cx: &App) -> Option<gpui_kit::Entity<T>> {
        cx.try_global::<Self>().and_then(|open| open.0.upgrade())
    }

    /// Whether the view recorded lives and `window` has a dialog open.
    pub fn is_showing(window: &mut Window, cx: &mut App) -> bool {
        Self::get(cx).is_some() && window.has_active_dialog(cx)
    }
}

/// After this frame (the focus isn't changed mid-render), gives the keyboard to `view` when nothing has it, or when
/// what has it is `input`, a box that has gone. Focus the person moved anywhere else stays there.
pub fn take_focus_back(view: &FocusHandle, input: &impl gpui_kit::Focusable, window: &mut Window, cx: &mut App) {
    let (view, input) = (view.clone(), input.focus_handle(cx));
    window.defer(cx, move |window, cx| {
        let free = match window.focused(cx) {
            None => true,
            Some(focused) => focused == input || view.contains_focused(window, cx),
        };
        if free && !view.is_focused(window) {
            view.focus(window, cx);
        }
    });
}

/// Which edge the line is at that marks something ([`edge_line`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineAt {
    /// Where reading starts: of a row.
    Start,
    /// Under it: of a tile, and of a tab in a row.
    Foot,
    /// Over it: of a tab that is a part of what is under it.
    Head,
}

/// The line that marks what is selected or shown, where the person has lines mark it ([`theme::Mark::line`]): the last
/// child of what it marks, at its edge. It takes no room.
#[must_use]
pub fn edge_line(color: gpui_kit::Hsla, at: LineAt) -> Div {
    let line = div().absolute().rounded(theme::size::RADIUS_PILL).bg(color);
    match at {
        LineAt::Start => {
            let short = || gpui_kit::relative(0.2);
            let line = line.top(short()).bottom(short()).w(px(3.));
            if i18n::is_rtl() { line.right_0() } else { line.left_0() }
        }
        LineAt::Foot => line.bottom_0().left(space(2.5)).right(space(2.5)).h(px(3.)),
        LineAt::Head => line.top_0().left(space(2.5)).right(space(2.5)).h(px(2.)),
    }
}

/// The ring of a large element that takes the keyboard (pages, a picture), while `focus` has it: its last child, over the
/// rest of it. It takes no room, so nothing in the element moves when the keyboard arrives. A press that brought the
/// keyboard shows none, as [`InteractiveElement::focus_visible`] does.
///
/// `focus` has to be a tab stop itself (`cx.focus_handle().tab_stop(true)`): GPUI doesn't look at the element's own
/// `tab_stop` when that tracks a handle, so Tab would pass it by.
#[must_use]
pub fn focus_ring(focus: &FocusHandle, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
    let shown = focus.is_focused(window) && window.last_input_was_keyboard();
    shown.then(|| {
        div()
            .id("focus-ring")
            .test_support()
            .absolute()
            .inset_0()
            .rounded(theme::size::RADIUS_SM)
            .border_2()
            .border_color(theme::tokens(cx).ring)
    })
}

/// What Escape does in a text box: clears it, which its view hears as it hears typing, and goes no further. In an empty
/// box the key goes on to what is around it. Put it on the element the box is in: `.on_key_down(clears_on_escape(&box))`.
pub fn clears_on_escape(
    input: &gpui_kit::Entity<InputState>,
) -> impl Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App) + 'static {
    let input = input.clone();
    move |event, window, cx| {
        let escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if escape && !input.read(cx).value().is_empty() {
            input.update(cx, |input, cx| input.clean(window, cx));
            cx.stop_propagation();
        }
    }
}

/// [`clears_on_escape`] for a box in a dialog. A dialog's own Escape is a key binding, which runs before any listener, so
/// there the box itself takes the key while it has text, and lets an empty one's go on. It does for as long as the
/// subscription is kept.
pub fn escape_clears<V: 'static>(input: &gpui_kit::Entity<InputState>, cx: &mut Context<V>) -> gpui_kit::Subscription {
    cx.subscribe(input, |_, input, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            input.update(cx, |input, _| {
                let typed = !input.value().is_empty();
                input.set_clean_on_escape(typed);
            });
        }
    })
}

/// The state of a text box that shows what `words` gives while it is empty, worded again when another language is chosen.
/// For a box that can still be there once somebody has been in Settings.
pub fn text_box(
    words: impl Fn() -> SharedString + 'static,
    window: &mut Window,
    cx: &mut Context<InputState>,
) -> InputState {
    let state = InputState::new(window, cx).placeholder(words());
    cx.observe_global_in::<i18n::Spoken>(window, move |state, window, cx| {
        state.set_placeholder(words(), window, cx);
    })
    .detach();
    state
}

/// How long the heap goes on wiping once a [`password_box`] is gone: what the password was given to has let go of it by then,
/// and the stack is wiped.
const WIPES_ON: Duration = Duration::from_secs(1);

/// A text box for a password, whose letters it doesn't show. While there is one, and for a moment after, the heap wipes what
/// it takes back ([`Wiping`]): a password is copied many times on its way from the keyboard through the box and its undo.
///
/// The stack is wiped each time that what is in the box changes, and once it is gone. What is made next is put together on
/// the stack and moved from there with the bytes in it that nothing has set: a piece of a password that was still there
/// would go along, and stay for as long as that lives.
pub fn password_box(
    placeholder: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Entity<InputState> {
    let wiping = Wiping::start();
    let input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(placeholder));
    cx.observe(&input, |_, _| wipe_stack()).detach();
    let gone = cx.observe_release(&input, move |_, cx| {
        wipe_stack();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(WIPES_ON).await;
            wipe_stack();
            drop(wiping);
        })
        .detach();
    });
    gone.detach();
    input
}

/// Takes `images` out of `window`'s GPU atlas: pictures no view draws any more, such as those a cache let go of.
/// GPUI only removes their tiles, which doesn't fail. A failure all the same is noted, as the tiles would then stay
/// until the window closes. Pictures an [`Picture`] let go of since the last call are freed too.
pub fn release_images(window: &mut Window, images: impl IntoIterator<Item = Arc<gpui_kit::RenderImage>>) {
    let returned = RETURNED.with(|returned| std::mem::take(&mut *returned.borrow_mut()));
    for image in returned.into_iter().chain(images) {
        if let Err(error) = window.drop_image(image) {
            glint_core::crash::note(format_args!("couldn't free a picture's GPU memory: {error}"));
        }
    }
}

/// Frees the GPU atlas tiles of the pictures an [`Picture`] let go of since the last call. A view that draws
/// pictures calls it each frame, as it renders.
pub fn release_returned(window: &mut Window) {
    release_images(window, []);
}

/// [`release_images`] in every window, for a caller with no frame of its own to do it in: a timer that lets pictures go
/// while nothing is drawn. Until a picture's tile is freed, its pixels stay in memory as well.
pub fn release_images_everywhere(cx: &mut App, images: impl IntoIterator<Item = Arc<gpui_kit::RenderImage>>) {
    let returned = RETURNED.with(|returned| std::mem::take(&mut *returned.borrow_mut()));
    let images: Vec<_> = returned.into_iter().chain(images).collect();
    if images.is_empty() {
        return;
    }
    for window in cx.windows() {
        let freed = window.update(cx, |_, window, _| {
            for image in &images {
                if let Err(error) = window.drop_image(image.clone()) {
                    glint_core::crash::note(format_args!("couldn't free a picture's GPU memory: {error}"));
                }
            }
        });
        // A window that closed meanwhile has no atlas any more.
        freed.ok();
    }
}

thread_local! {
    /// Pictures their owner let go of, waiting for a frame to free their GPU atlas tiles: a drop has no window to
    /// take them from.
    static RETURNED: RefCell<Vec<Arc<gpui_kit::RenderImage>>> = const { RefCell::new(Vec::new()) };
}

/// A picture that owns its GPU atlas tile: when it is replaced or dropped, the tile is freed at the next
/// [`release_images`]. A view that keeps pictures across frames holds them like this instead of releasing each one
/// by hand, which a new one can be forgotten in.
#[derive(Default)]
pub struct Picture(Option<Arc<gpui_kit::RenderImage>>);

impl Picture {
    /// The longest side of a picture that can be drawn, in pixels: a GPU takes no larger textures.
    pub const MAX_SIDE: u32 = 16_384;

    /// Takes `image` to own.
    #[must_use]
    pub fn new(image: Arc<gpui_kit::RenderImage>) -> Self {
        Self(Some(image))
    }

    /// The picture, while it is drawn.
    #[must_use]
    pub fn get(&self) -> Option<&Arc<gpui_kit::RenderImage>> {
        self.0.as_ref()
    }

    /// Puts `image` in place of this one: the one it held is freed at the next [`release_images`].
    pub fn set(&mut self, image: Option<Arc<gpui_kit::RenderImage>>) {
        if let Some(old) = std::mem::replace(&mut self.0, image) {
            RETURNED.with(|returned| returned.borrow_mut().push(old));
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        self.set(None);
    }
}

#[cfg(test)]
mod tests;
