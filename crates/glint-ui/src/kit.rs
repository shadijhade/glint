//! The kit: the one place views get their controls and layout helpers from.
//!
//! **Views import `crate::kit::prelude::*` and nothing from gpui-component.** The kit re-exports the
//! gpui-component pieces Glint uses (Button, Input, Select, tables…) under Glint's names, and adds
//! Glint's own helpers below. When gpui-component's API changes (it does), only this file changes.
//! If a view needs a control the kit lacks, add it here, don't reach around it.
//!
//! The prelude is GPUI itself (`div`, `px`, `Context`, `Render`, `SharedString`…), the kit's controls and
//! the helpers, so one `use` line is all a view needs:
//!
//! ```ignore
//! use crate::kit::prelude::*;
//! use crate::{t, theme};
//! ```
//!
//! **Layout without left and right.** The Arabic interface is mirrored, so a view never says "left" or
//! "right". It says [`row_start`] (a row that reverses in right to left), [`Logical::align_start`],
//! [`Logical::ps`] (padding at the start edge) and so on. Text that GPUI lays out is handled by the
//! RTL-fixed GPUI itself; [`isolate`] wraps a string whose first letter is right to left so DirectWrite
//! orders it as its own right-to-left paragraph (file names mixed into English sentences).
//!
//! **Spacing and icons.** [`space`]`(n)` is `n` × 0.25 rem, Tailwind's unit (`space(3.)` is `gap-3`).
//! [`icon`] is a Lucide icon at the text size; icons that point (back, forward) mirror with [`back_icon`]
//! and [`forward_icon`].

use crate::{i18n, theme};
use glint_model::num::nearest_f64;
use gpui_kit::component::{h_flex, v_flex};

/// Everything a view imports.
pub mod prelude {
    pub use super::{
        Button, ButtonCustomVariant, ButtonVariants, Checkbox, Column, DataTable, DialogFooter, Disableable, Icon,
        IconName, Input, InputEvent, InputState, Kbd, Notification, ScrollableElement, Selectable, Sizable, Spinner,
        Switch, TableDelegate, TableState, TitleBar, WindowExt,
    };
    pub use super::{Confirm, IndexPath, Select, SelectEvent, SelectState};
    pub use super::{
        Logical, Z_FLYOUT, Z_HINTS, Z_PEEK, align_row, back_icon, capacity_bar, col, drive_icon, forward_icon, free_of,
        icon, isolate, keeps_wheel, kind_icon, known_icon, loading_sweep, menu_max_height, row, row_start, space,
        tooltip, tooltip_under,
    };
    pub use super::{h_resizable, resizable_panel};
    pub use gpui_kit::prelude::*;
    pub use gpui_kit::*;
    // With gpui-kit's test-support, `gpui_kit::*` brings GPUI's own `test` macro, which would shadow Rust's
    // `#[test]` in every module that imports this prelude (and make `#[gpui_kit::test]` expand into itself
    // until the compiler gives up). An explicit re-export wins over the glob and keeps `#[test]` Rust's.
    #[cfg(test)]
    pub use core::prelude::v1::test;
}

pub use gpui_kit::assets::IconName;

/// A one-line tooltip for any element with an id: `.tooltip(move |window, cx| kit::tooltip(text.clone(), window, cx))`.
/// Buttons take `.tooltip(text)` directly.
pub fn tooltip(text: SharedString, window: &mut Window, cx: &mut App) -> gpui_kit::AnyView {
    gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
}

/// Overlay stacking order (`deferred(..).with_priority(..)`), below tooltips (`200`).
pub const Z_HINTS: usize = 10;
pub const Z_PEEK: usize = 15;
pub const Z_FLYOUT: usize = 20;
pub const Z_POPUP: usize = gpui_kit::base::POPUP_PRIORITY;
pub const Z_HOP: usize = Z_POPUP + 20;

/// The tooltip of something a menu opens over (a row of the list, a tile): [`tooltip`], and nothing while a menu
/// is on screen or about to be. GPUI asks for a tooltip half a second after the pointer came to rest, and the
/// pointer rests where the right-click was: without this the row's name opens over the menu's rows.
pub fn tooltip_under(text: SharedString, window: &mut Window, cx: &mut App) -> gpui_kit::AnyView {
    if crate::components::menus::showing(cx) || crate::components::tab_strip::menu::is_open(cx) {
        return cx.new(|_| NoTooltip).into();
    }
    tooltip(text, window, cx)
}

/// A tooltip that draws nothing.
struct NoTooltip;

impl gpui_kit::Render for NoTooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

/// The tallest a menu, dropdown or popover may be, so no menu takes the whole window (what doesn't fit scrolls
/// inside it): three quarters of the window's height, never more than 600 px; in a small window up to 80 % of it,
/// at most 480 px. A file's menu (head, strip, twelve rows) is about 550 px, so it shows whole in a window 740 px
/// tall or more. A very short window still gets 160 px. Every menu uses this one rule: the right-click menus, the
/// dock's menus, the kit's popup menus (`vendor/gpui-component-0.9.1/src/menu/popup_menu.rs` has a copy), flyouts.
pub fn menu_max_height(window: &Window) -> Pixels {
    menu_height_cap(window.viewport_size().height)
}

/// [`menu_max_height`] for a window `height` tall.
pub fn menu_height_cap(height: Pixels) -> Pixels {
    (height * 0.75)
        .max((height * 0.8).min(px(480.)))
        .min(px(600.))
        .max(px(160.).min(height))
}

/// A known folder's icon, as the sidebar, This PC and the address bar draw it.
pub fn known_icon(id: crate::explorer::KnownId) -> IconName {
    use crate::explorer::KnownId as K;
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
pub fn drive_icon(kind: crate::explorer::DriveKind) -> IconName {
    use crate::explorer::DriveKind as K;
    match kind {
        K::Fixed | K::Ram | K::Unknown => IconName::HardDrive,
        K::Removable => IconName::Usb,
        K::Network => IconName::Server,
        K::Cdrom => IconName::Disc,
        K::Wsl => IconName::SquareTerminal,
    }
}

/// The used-space bar of a drive (or a cloud), red when nearly full like Explorer's: `height` tall, filling from the
/// reading direction's start. None when the total isn't known. `quiet` is for a bar among rows of other things (the
/// rail's drives): gray, so the accent stays for what is chosen there; a drive's own card has it in the accent.
pub fn capacity_bar(total: u64, free: u64, height: Rems, quiet: bool, cx: &App) -> Option<Div> {
    if total == 0 {
        return None;
    }
    let t = theme::tokens(cx);
    let used = (nearest_f64(total.saturating_sub(free)) / nearest_f64(total)).clamp(0., 1.);
    // One even color for a drive with room; plain red for one nearly full (matching
    // `this_pc::model::nearly_full`), quiet or not.
    let fill = if (used * 100. + 0.5).floor() >= 90. {
        t.destructive
    } else if quiet {
        t.muted_foreground.opacity(0.7)
    } else {
        t.primary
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
pub fn loading_sweep(id: impl Into<gpui_kit::ElementId>, cx: &App) -> gpui_kit::AnyElement {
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
                    Animation::new(std::time::Duration::from_millis(1100))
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
/// A read-only (or editable) code view with syntax highlighting (syntect's grammars), virtualized: the text
/// and code previews. And a multi-line text box.
pub use gpui_kit::component::input::{Editor, EditorState, Textarea, TextareaState};
pub use gpui_kit::component::input::{Input, InputEvent, InputState};
pub use gpui_kit::component::kbd::Kbd;
#[cfg(test)]
pub use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
pub use gpui_kit::component::notification::Notification;
/// A scrolling element's scrollbar: `.overflow_y_scrollbar()` makes an element scroll with one, and
/// `.vertical_scrollbar(&handle)` lays one over an element whose list scrolls by `handle`. Never the base `Scrollbar`
/// as a plain child: a `div()` lays that out after its other children, below the list, where nobody sees it (#14).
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
            let (list, kept) = (hitbox.id, std::rc::Rc::new(std::cell::Cell::new(false)));
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if !list.should_handle_scroll(window) {
                    return;
                }
                if phase == DispatchPhase::Capture {
                    // The offset runs from 0 at the top down to minus what is out of sight.
                    let turn = event.delta.pixel_delta(window.line_height());
                    let hidden = (handle.content_size().height - handle.viewport_bounds().size.height).max(px(0.));
                    let at = handle.offset().y;
                    let moves = turn.y.abs() >= turn.x.abs()
                        && ((turn.y > px(0.) && at < px(0.)) || (turn.y < px(0.) && at > -hidden));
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
/// A drop-down list (`Select` over a `SelectState<Vec<SharedString>>` entity; it emits `SelectEvent::Confirm`).
pub use gpui_kit::component::select::{Select, SelectEvent, SelectState};
pub use gpui_kit::component::spinner::Spinner;
pub use gpui_kit::component::switch::Switch;
pub use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
/// Rendered Markdown (CommonMark and GitHub's extensions) and plain rich text: the Markdown preview, notes.
pub use gpui_kit::component::text::{TextView, TextViewState};
pub use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, TitleBar, WindowExt};
pub use gpui_kit::component::{h_resizable, resizable_panel};

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, IntoElement, Pixels, Rems, SharedString, Window, div, px, rems};

/// A horizontal flex row, children centred vertically (`flex items-center`).
pub fn row() -> Div {
    h_flex()
}

/// A vertical flex column (`flex flex-col`).
pub fn col() -> Div {
    v_flex()
}

/// A row that starts at the reading direction's start edge: left to right in English, right to left in
/// Arabic. Use it wherever a row's order carries meaning (an icon then its label, back/forward/up, a
/// toolbar). Children are written in logical order; the row reverses itself.
pub fn row_start() -> Div {
    let row = h_flex();
    if i18n::is_rtl() { row.flex_row_reverse() } else { row }
}

/// A row with its children at the start edge, spread as `gap` apart, in logical order.
pub fn align_row(gap: f32) -> Div {
    row_start().gap(space(gap))
}

/// `n` × 0.25 rem: Tailwind's spacing unit, so `space(3.)` is `gap-3`: 12 px at the usual 16 px rem, and it scales with
/// the text-size setting.
pub fn space(n: f32) -> Rems {
    rems(n * 0.25)
}

/// A Lucide icon at the surrounding text size, in the surrounding text color.
pub fn icon(name: IconName) -> Icon {
    Icon::from(name)
}

/// The "back" arrow: points left in English, right in Arabic.
pub fn back_icon() -> IconName {
    if i18n::is_rtl() {
        IconName::ArrowRight
    } else {
        IconName::ArrowLeft
    }
}

/// The "forward" arrow: points right in English, left in Arabic.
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
    fn align_start(self) -> Self {
        if i18n::is_rtl() {
            self.items_end()
        } else {
            self.items_start()
        }
    }

    /// Text starts at the start edge.
    fn text_start(self) -> Self {
        if i18n::is_rtl() {
            self.text_right()
        } else {
            self.text_left()
        }
    }

    /// Text ends at the end edge (numbers in a column, for one).
    fn text_end(self) -> Self {
        if i18n::is_rtl() {
            self.text_left()
        } else {
            self.text_right()
        }
    }

    /// Padding at the start edge, in 4 px units (Tailwind's `ps-*`).
    fn ps(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.pr(space(n))
        } else {
            self.pl(space(n))
        }
    }

    /// Padding at the end edge (`pe-*`).
    fn pe(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.pl(space(n))
        } else {
            self.pr(space(n))
        }
    }

    /// Margin at the start edge (`ms-*`).
    fn ms(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.mr(space(n))
        } else {
            self.ml(space(n))
        }
    }

    /// Margin at the end edge (`me-*`).
    fn me(self, n: f32) -> Self {
        if i18n::is_rtl() {
            self.ml(space(n))
        } else {
            self.mr(space(n))
        }
    }
}

impl<T: Styled + Sized> Logical for T {}

/// Whether `ch` is a letter of a right-to-left script (Hebrew, Arabic, Syriac, Thaana, NKo and their
/// presentation forms).
fn is_rtl_letter(ch: char) -> bool {
    matches!(ch as u32,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
        && ch.is_alphabetic()
}

/// Right-to-left isolate: RLI … PDI around `text` when its first letter is right to left, so DirectWrite
/// orders it as its own right-to-left paragraph whatever surrounds it (an Arabic file name in an English
/// row). Text that starts with a left-to-right letter, or has none, comes back unchanged. Visual text only:
/// never put the wrapped string in a path, an input's value or an accessibility label.
pub fn isolate(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    let first_strong = text.chars().find(|ch| ch.is_alphabetic());
    if first_strong.is_some_and(is_rtl_letter) {
        format!("\u{2067}{text}\u{2069}").into()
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
    let text = text.into();
    let first_strong = text.chars().find(|ch| ch.is_alphabetic());
    if first_strong.is_some_and(is_rtl_letter) {
        format!("\u{202B}{text}\u{202C}").into()
    } else {
        text
    }
}

/// A number and its unit ("158 KB", "72 ms") kept in their reading order inside a right-to-left language's line:
/// LRE … PDF around `text` while the interface's language is written right to left (Arabic), else as it is.
/// Without it, "158 KB" at the end of an Arabic line reads "KB 158": the bidirectional algorithm sets the number
/// apart from its unit. An embedding, as [`rtl_line`] uses: the window's text doesn't honour the newer isolates
/// for this (LRI … PDI changed nothing on screen). Visual text only, as with [`isolate`].
pub fn ltr_unit(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if glint_model::i18n::is_rtl(i18n::language()) {
        format!("\u{202A}{text}\u{202C}").into()
    } else {
        text
    }
}

/// After this frame (the focus isn't changed mid-render), gives the keyboard to `view` when nothing has it, or when
/// what has it is `input`, a box that has gone. Focus the person moved anywhere else stays there.
pub fn take_focus_back(view: &gpui_kit::FocusHandle, input: gpui_kit::FocusHandle, window: &mut Window, cx: &mut App) {
    let view = view.clone();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_menu_is_as_tall_as_the_window() {
        // A small window: up to 80 %, at most 480.
        assert_eq!(menu_height_cap(px(630.)), px(480.));
        // A taller one: three quarters (a file's menu, about 550 px, shows whole).
        assert_eq!(menu_height_cap(px(780.)), px(585.));
        // A big one: never more than 600.
        assert_eq!(menu_height_cap(px(1400.)), px(600.));
        // A small one: 80 %.
        assert_eq!(menu_height_cap(px(300.)), px(240.));
        for height in [300., 500., 630., 800., 1000., 1400.] {
            assert!(menu_height_cap(px(height)) <= px(height * 0.8), "{height}");
        }
    }

    #[test]
    fn space_is_a_quarter_rem_a_unit() {
        assert_eq!(space(0.), rems(0.));
        assert_eq!(space(3.), rems(0.75));
        assert_eq!(space(0.5), rems(0.125));
    }

    /// Every icon the views draw.
    const ICONS_THE_SKELETON_DRAWS: &[IconName] = &[
        IconName::Activity,
        IconName::AppWindow,
        // Marks: the note mark, Comment… and Clear marks.
        IconName::StickyNote,
        IconName::MessageSquare,
        IconName::Eraser,
        IconName::Archive,
        IconName::ArchiveRestore,
        IconName::ArrowLeft,
        IconName::ArrowLeftRight,
        IconName::ArrowRight,
        IconName::ArrowRightLeft,
        IconName::ArrowUp,
        IconName::AudioLines,
        IconName::Binary,
        IconName::BookOpen,
        IconName::Bookmark,
        IconName::BookmarkCheck,
        IconName::Box,
        IconName::Braces,
        IconName::BrushCleaning,
        IconName::CalendarClock,
        IconName::CalendarDays,
        IconName::Captions,
        IconName::CaseSensitive,
        IconName::Check,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::ChevronUp,
        IconName::ChevronsDownUp,
        IconName::ChevronsUpDown,
        IconName::Circle,
        IconName::CircleCheck,
        IconName::CircleDot,
        IconName::Clapperboard,
        IconName::ClipboardCopy,
        IconName::ClipboardPaste,
        IconName::Clock,
        IconName::ClockArrowLeft,
        IconName::Cloud,
        IconName::CloudDownload,
        IconName::CloudOff,
        IconName::CloudUpload,
        IconName::Code,
        IconName::Cog,
        IconName::Columns2,
        IconName::Columns3,
        IconName::Command,
        IconName::Copy,
        IconName::CopyPlus,
        IconName::CornerDownLeft,
        IconName::Cpu,
        IconName::Database,
        IconName::DatabaseBackup,
        IconName::Disc,
        IconName::Disc3,
        IconName::Download,
        IconName::Ellipsis,
        IconName::Expand,
        IconName::ExternalLink,
        IconName::Eye,
        IconName::EyeOff,
        IconName::File,
        IconName::FileArchive,
        IconName::FileBox,
        IconName::FileBraces,
        IconName::FileCheck,
        IconName::FileClock,
        IconName::FileCode,
        IconName::FileCog,
        IconName::FileDown,
        IconName::FileExclamationPoint,
        IconName::FileHeadphone,
        IconName::FileImage,
        IconName::FileLock,
        IconName::FilePen,
        IconName::FilePlay,
        IconName::FilePlus,
        IconName::FileSearch,
        IconName::FileSpreadsheet,
        IconName::FileStack,
        IconName::FileText,
        IconName::FileType,
        IconName::FileUp,
        IconName::FileX,
        IconName::Files,
        IconName::Film,
        IconName::FingerprintPattern,
        IconName::Flame,
        IconName::Folder,
        IconName::FolderCog,
        IconName::FolderInput,
        IconName::FolderLock,
        IconName::FolderOpen,
        IconName::FolderOutput,
        IconName::FolderPlus,
        IconName::FolderSearch,
        IconName::FolderX,
        IconName::Funnel,
        IconName::GitCompareArrows,
        IconName::Globe,
        IconName::HardDrive,
        IconName::Hash,
        IconName::Heart,
        IconName::HeartPulse,
        IconName::Hourglass,
        IconName::House,
        IconName::Image,
        IconName::ImageDown,
        IconName::Images,
        IconName::Info,
        IconName::KeyRound,
        IconName::Keyboard,
        IconName::Languages,
        IconName::Laptop,
        IconName::Layers,
        IconName::LayoutDashboard,
        IconName::LayoutGrid,
        IconName::Link,
        IconName::Link2,
        IconName::List,
        IconName::ListChecks,
        IconName::ListFilter,
        IconName::ListTree,
        IconName::LoaderCircle,
        IconName::Lock,
        IconName::LockOpen,
        IconName::LogOut,
        IconName::Mail,
        IconName::MapPin,
        IconName::Maximize2,
        IconName::Minimize2,
        IconName::Minus,
        IconName::Monitor,
        IconName::Moon,
        IconName::MoveHorizontal,
        IconName::Music,
        IconName::Network,
        IconName::OctagonX,
        IconName::Package,
        IconName::PanelLeft,
        IconName::PanelRight,
        IconName::Paperclip,
        IconName::Pause,
        IconName::PenLine,
        IconName::PencilOff,
        IconName::Pin,
        IconName::PinOff,
        IconName::Pipette,
        IconName::Play,
        IconName::PlugZap,
        IconName::Plus,
        IconName::Presentation,
        IconName::Radar,
        IconName::RefreshCw,
        IconName::Regex,
        IconName::Replace,
        IconName::RotateCcw,
        IconName::RotateCcwClock,
        IconName::RotateCcwSquare,
        IconName::RotateCw,
        IconName::RotateCwSquare,
        IconName::Rows3,
        IconName::Save,
        IconName::ScanSearch,
        IconName::ScanText,
        IconName::Scissors,
        IconName::ScrollText,
        IconName::Search,
        IconName::SearchX,
        IconName::Send,
        IconName::Server,
        IconName::Settings,
        IconName::Share2,
        IconName::Shield,
        IconName::ShieldAlert,
        IconName::ShieldCheck,
        IconName::ShieldQuestionMark,
        IconName::ShieldX,
        IconName::Sigma,
        IconName::SlidersHorizontal,
        IconName::Smartphone,
        IconName::Sparkles,
        IconName::Square,
        IconName::SquarePlus,
        IconName::SquareTerminal,
        IconName::Stamp,
        IconName::Sun,
        IconName::Table2,
        IconName::Tag,
        IconName::TextSearch,
        IconName::TextWrap,
        IconName::Thermometer,
        IconName::ToggleLeft,
        IconName::Trash,
        IconName::TrendingUp,
        IconName::TriangleAlert,
        IconName::Type,
        IconName::Undo2,
        IconName::UnfoldVertical,
        IconName::Unplug,
        IconName::Usb,
        IconName::User,
        IconName::Video,
        IconName::Volume1,
        IconName::Volume2,
        IconName::VolumeX,
        IconName::Wallpaper,
        IconName::WandSparkles,
        IconName::WholeWord,
        IconName::Wifi,
        IconName::Wrench,
        IconName::X,
        IconName::Zap,
        IconName::ZoomIn,
        IconName::ZoomOut,
    ];

    #[test]
    fn every_icon_the_skeleton_draws_is_in_the_embedded_assets() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        // A missing icon draws nothing and says nothing, so each one the views use is checked here: add yours.
        for &name in ICONS_THE_SKELETON_DRAWS {
            let path = name.path();
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }

    #[test]
    fn isolate_wraps_only_text_that_starts_right_to_left() {
        // Arabic and Hebrew names get RLI … PDI.
        assert_eq!(isolate("تقرير الربع 1.pdf"), "\u{2067}تقرير الربع 1.pdf\u{2069}");
        assert_eq!(isolate("קובץ.txt"), "\u{2067}קובץ.txt\u{2069}");
        // A digit or symbol first doesn't decide: the first letter does.
        assert_eq!(isolate("1 - صلاة الفجر.mp3"), "\u{2067}1 - صلاة الفجر.mp3\u{2069}");
        // English, empty, and letterless text are left alone, even with Arabic later.
        assert_eq!(isolate("Quarterly report"), "Quarterly report");
        assert_eq!(isolate("Report تقرير"), "Report تقرير");
        assert_eq!(isolate(""), "");
        assert_eq!(isolate("12345"), "12345");
    }

    #[test]
    fn rtl_line_sets_a_line_of_counts_from_the_right_when_its_words_are_arabic() {
        // RLE … PDF: the number the line begins with goes to the right with the rest of it.
        assert_eq!(rtl_line("10 ملفات · 8.7 MB"), "\u{202B}10 ملفات · 8.7 MB\u{202C}");
        // English lines, sizes alone and nothing at all are left as they are.
        assert_eq!(rtl_line("6 folders · 15 files · 13 MB"), "6 folders · 15 files · 13 MB");
        assert_eq!(rtl_line("13 MB"), "13 MB");
        assert_eq!(rtl_line(""), "");
    }

    #[test]
    fn back_and_forward_arrows_mirror_in_arabic() {
        // Direction is process-wide state; i18n's own test flips it, so only the English side is asserted
        // here without holding the test lock the view tests use.
        let _guard = crate::testing::lock();
        crate::testing::set_rtl(false);
        assert!(matches!(back_icon(), IconName::ArrowLeft) && matches!(forward_icon(), IconName::ArrowRight));
        crate::testing::set_rtl(true);
        assert!(matches!(back_icon(), IconName::ArrowRight) && matches!(forward_icon(), IconName::ArrowLeft));
        crate::testing::set_rtl(false);
    }

    /// Scrollbars over what they scroll (issue #14). Showing while the pointer moves is the vendored scrollbar's
    /// (`docs/gpui/VENDOR.md`), whose own tests no build of Glint runs: these hold it.
    /// A list inside one of the kit's scroll areas, as a dialog's list is when the window is too short for the
    /// dialog: the area took every turn of the wheel and the list never scrolled.
    mod wheel {
        use crate::kit::keeps_wheel;
        use crate::kit::prelude::*;
        use crate::testing;
        use gpui_kit::test::TestWindowExt;
        use gpui_kit::{InputEvent as _, TestAppContext, VisualTestContext};
        use std::ops::Range;

        /// A dialog's body, 2500 px of it in a window far shorter, with a list of 100 rows 200 px down it.
        struct Body {
            list: UniformListScrollHandle,
            keeps: bool,
        }

        impl Render for Body {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let rows = uniform_list(
                    "rows",
                    100,
                    cx.processor(|_, range: Range<usize>, _, _| {
                        range
                            .map(|row| div().h(px(20.)).child(row.to_string()))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.list)
                .size_full();
                let list = div()
                    .id("list")
                    .relative()
                    .flex_none()
                    .h(px(300.))
                    .when(self.keeps, |list| list.child(keeps_wheel(&self.list)))
                    .child(rows)
                    .vertical_scrollbar(&self.list)
                    .test_support();
                div().size_full().child(
                    div()
                        .id("body")
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(div().flex_none().h(px(200.)))
                        .child(list)
                        .child(div().flex_none().h(px(2000.))),
                )
            }
        }

        struct Shown {
            visual: VisualTestContext,
            list: UniformListScrollHandle,
        }

        fn open(cx: &mut TestAppContext, keeps: bool) -> Shown {
            cx.update(testing::init);
            let list = UniformListScrollHandle::new();
            let body = Body {
                list: list.clone(),
                keeps,
            };
            let (visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| body));
            let mut shown = Shown { visual, list };
            shown.frames();
            shown
        }

        impl Shown {
            /// Enough frames for a turn of the wheel to glide to its place.
            fn frames(&mut self) {
                for _ in 0..40 {
                    self.visual.run_until_parked();
                    self.visual.update(TestWindowExt::render_frame);
                    self.visual
                        .executor()
                        .advance_clock(std::time::Duration::from_millis(16));
                }
            }

            /// How far down the body the list's top is on screen: less once the body has scrolled.
            fn list_top(&mut self) -> Pixels {
                self.visual.update(|window, _| window.find("list").bounds().top())
            }

            /// How far down the list is scrolled.
            fn scrolled(&self) -> Pixels {
                -self.list.0.borrow().base_handle.offset().y
            }

            /// The wheel turned over the list: three lines is a notch, towards you below zero.
            fn turn(&mut self, lines: f32) {
                let at = self.visual.update(|window, _| window.find("list").bounds().center());
                self.visual.update(|window, cx| {
                    window.dispatch_event(
                        ScrollEvent {
                            position: at,
                            delta: ScrollDelta::Lines(point(0., lines)),
                            ..Default::default()
                        }
                        .to_platform_input(),
                        cx,
                    );
                });
                self.frames();
            }
        }

        #[gpui_kit::test]
        fn a_list_in_a_scrolling_dialog_keeps_the_wheel_while_it_can_move(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut shown = open(cx, true);
            let top = shown.list_top();
            shown.turn(-3.);
            assert!(shown.scrolled() > px(0.), "the list scrolls");
            assert_eq!(shown.list_top(), top, "and the dialog around it stays");

            // Back up, the list again. At its end, the wheel turned further down is the dialog's.
            shown.turn(3.);
            assert_eq!(shown.scrolled(), px(0.));
            assert_eq!(shown.list_top(), top);
            let end = px(100. * 20. - 300.);
            shown.list.0.borrow().base_handle.set_offset(point(px(0.), -end));
            shown.frames();
            shown.turn(-3.);
            assert_eq!(shown.scrolled(), end);
            assert!(shown.list_top() < top, "the dialog scrolls on from the list's end");
        }

        /// What `keeps_wheel` is for: without it the dialog takes the wheel and the list stays where it is.
        #[gpui_kit::test]
        fn without_it_the_dialog_takes_the_wheel_from_the_list(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut shown = open(cx, false);
            let top = shown.list_top();
            shown.turn(-3.);
            assert_eq!(shown.scrolled(), px(0.));
            assert!(shown.list_top() < top);
        }
    }

    mod scrollbars {
        use crate::kit::prelude::*;
        use crate::testing;
        use gpui_kit::base::ScrollbarMode;
        use gpui_kit::component::Theme;
        use gpui_kit::test::{TestEventExt as _, TestWindowExt};
        use gpui_kit::{MouseButton, TestAppContext, VisualTestContext};
        use std::cell::RefCell;
        use std::rc::Rc;

        /// A page far taller than its window with its scrollbar, as the lists have theirs, and maybe an element over a
        /// part of it (as a menu or a dialog would be).
        struct Long {
            scroll: ScrollHandle,
            cover: Option<Bounds<Pixels>>,
            /// The presses that reached the page.
            heard: Rc<RefCell<Vec<MouseButton>>>,
        }

        impl Render for Long {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let cover = self.cover.map(|cover| {
                    div()
                        .absolute()
                        .left(cover.left())
                        .top(cover.top())
                        .w(cover.size.width)
                        .h(cover.size.height)
                        .occlude()
                });
                div()
                    .id("long")
                    .relative()
                    .size_full()
                    .child(
                        div()
                            .id("long-page")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .on_any_mouse_down({
                                let heard = self.heard.clone();
                                move |event, _, _| heard.borrow_mut().push(event.button)
                            })
                            .child(div().h(px(5000.))),
                    )
                    .vertical_scrollbar(&self.scroll)
                    .children(cover)
                    .test_support()
            }
        }

        struct Page {
            visual: VisualTestContext,
            scroll: ScrollHandle,
            heard: Rc<RefCell<Vec<MouseButton>>>,
        }

        fn open(cx: &mut TestAppContext, mode: ScrollbarMode, cover: Option<Bounds<Pixels>>) -> Page {
            cx.update(testing::init);
            let scroll = ScrollHandle::new();
            let heard = Rc::new(RefCell::new(Vec::new()));
            let long = Long {
                scroll: scroll.clone(),
                cover,
                heard: heard.clone(),
            };
            let (mut visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| long));
            visual.update(|_, cx| Theme::set_scrollbar_mode(mode, cx));
            let mut page = Page { visual, scroll, heard };
            page.frame();
            page
        }

        impl Page {
            fn frame(&mut self) {
                self.visual.run_until_parked();
                self.visual.update(TestWindowExt::render_frame);
            }

            fn area(&mut self) -> Bounds<Pixels> {
                self.visual.update(|window, _| window.find("long").bounds())
            }

            /// A point on the bar's track, far below the thumb of a page at its top.
            fn track(&mut self) -> Point<Pixels> {
                let area = self.area();
                point(area.right() - px(5.), area.bottom() - px(30.))
            }

            fn move_to(&mut self, at: Point<Pixels>) {
                self.visual.update(|window, cx| window.pointer_move(at, None, cx));
                self.frame();
            }

            fn press(&mut self, at: Point<Pixels>) {
                self.press_with(MouseButton::Left, at);
            }

            fn press_with(&mut self, button: MouseButton, at: Point<Pixels>) {
                self.visual.update(|window, cx| window.pointer_down(at, button, cx));
                self.frame();
                self.visual.update(|window, cx| window.pointer_up(at, button, cx));
                self.frame();
            }

            /// How far down the page is scrolled.
            fn top(&self) -> Pixels {
                -self.scroll.offset().y
            }

            /// The presses that reached the page since the last look.
            fn heard(&self) -> Vec<MouseButton> {
                self.heard.take()
            }
        }

        #[gpui_kit::test]
        fn a_scrollbar_lies_over_its_area_and_takes_a_press_at_the_areas_edge(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut page = open(cx, ScrollbarMode::Always, None);
            let track = page.track();
            page.press(track);
            assert!(page.top() > px(1000.), "{:?}", page.top());
            // The press was the bar's alone.
            assert_eq!(page.heard(), vec![]);
        }

        #[gpui_kit::test]
        fn a_scrollbar_leaves_the_right_and_the_middle_button_to_what_is_under_it(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut page = open(cx, ScrollbarMode::Always, None);
            let track = page.track();
            for button in [MouseButton::Right, MouseButton::Middle] {
                page.press_with(button, track);
                assert_eq!(page.top(), px(0.), "{button:?}");
                assert_eq!(page.heard(), vec![button], "{button:?}");
            }
        }

        #[gpui_kit::test]
        fn a_scrollbar_that_hides_shows_while_the_pointer_moves_over_its_area(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut page = open(cx, ScrollbarMode::Scrolling, None);
            let (track, middle) = (page.track(), page.area().center());
            // Hidden, the bar takes no press.
            page.press(track);
            assert_eq!(page.top(), px(0.));
            // The pointer moves over the page, away from the bar: it shows, and its track takes a press.
            page.move_to(middle);
            page.press(track);
            assert!(page.top() > px(1000.), "{:?}", page.top());
        }

        #[gpui_kit::test]
        fn the_pointer_moving_over_an_element_above_the_area_leaves_the_scrollbar_hidden(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let cover = Bounds::new(point(px(100.), px(100.)), size(px(300.), px(200.)));
            let mut page = open(cx, ScrollbarMode::Scrolling, Some(cover));
            let track = page.track();
            page.move_to(cover.center());
            page.press(track);
            assert_eq!(page.top(), px(0.));
        }

        #[gpui_kit::test]
        fn a_scrollbar_shown_on_hover_waits_for_the_pointer_on_its_track(cx: &mut TestAppContext) {
            let _guard = testing::lock();
            let mut page = open(cx, ScrollbarMode::Hover, None);
            let (track, middle) = (page.track(), page.area().center());
            page.move_to(middle);
            page.press(track);
            assert_eq!(page.top(), px(0.));
            page.move_to(track);
            page.press(track);
            assert!(page.top() > px(1000.), "{:?}", page.top());
        }
    }
}
