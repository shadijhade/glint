//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it. The ones that need only the kit and GPUI, the lock among them, are `glint_kit::testing`'s,
//! and those that need nothing above the explorer's modules are `glint_explorer::testing`'s. Both are re-exported
//! here, so a test process has one lock.

#[cfg(test)]
pub mod allocations;
#[cfg(test)]
pub mod around;
#[cfg(test)]
pub mod pictures;
pub mod written;

pub use crate::plugins::none::{AtWork, idle as idle_plugin};
pub use glint_explorer::testing::{
    Board, drag_for, entry_of, marks, name_of, page_of, plain_drag, read_of, send_answer, share, under,
};
pub use glint_kit::testing::{
    Host, assert_comes_with_tab, bounds_of, by_id, choose_keys, click, click_label, drags_out, element, frame_after,
    frames, has, has_id, heard, lock, mirror, on_scrollbar, open_window, passes_on, press, press_at, press_with_at,
    role_of, second_click_at, set_rtl, set_windows_accent, settle, settle_notifications, tab_reaches, type_into, until,
};

use crate::clipboard::{NotCopied, Refusing, refusing};
#[cfg(test)]
use crate::components::file_grid::thumbnail::GIVEN_ICON;
use crate::components::status_bar::index::{Index, IndexState, Volume};
#[cfg(test)]
use crate::explorer::fake::{FakeDisk, folder};
use crate::kit::prelude::{Role, WindowExt};
use crate::platform::secondary::{SecondaryGuard, as_secondary, window_on};
#[cfg(test)]
use crate::{state, theme};
#[cfg(test)]
use glint_core::data_lens::{ColumnKind, TableColumn, TablePreview};
use glint_core::fsx::{Unreported, unreported};
#[cfg(test)]
use glint_core::thumbs::{FolderIcon, Pixels as IconPixels};
#[cfg(test)]
use glint_model::entries::{FileEntry, attr};
use glint_model::store::AppState;
#[cfg(test)]
use glint_model::style::{Color, Style};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, AppContext as _, ClipboardItem, TestAppContext, VisualTestContext};
#[cfg(test)]
use gpui_kit::{ElementId, Hsla, Modifiers, Pixels, Point, Window, WindowControlArea, point, px};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(test)]
use std::time::Duration;

/// The top crate's part of the start, which [`init`] runs once it is set (glint-ui's About card).
static TOP_INIT: OnceLock<fn(&mut App)> = OnceLock::new();

/// Has every later [`init`] in this process also run `top`, the top crate's part of the start. glint-ui's tests set
/// About's, which this crate can't make, so that the views' fixtures (Settings' `open_settings`) open what the app
/// opens.
pub fn set_top_init(top: fn(&mut App)) {
    TOP_INIT.get_or_init(|| top);
}

/// Whether a tooltip comes once the pointer has rested at `at` for a while.
#[cfg(test)]
pub fn has_a_tip(visual: &mut VisualTestContext, at: Point<Pixels>) -> bool {
    // The caret of a text box comes and goes meanwhile.
    let blocks = |window: &mut Window, cx: &mut App| {
        window.render_frame(cx);
        let quads = window.painted_quads();
        let wide = quads.iter().filter(|quad| quad.bounds.size.width > px(6.).scale(1.));
        wide.count()
    };
    // From the far corner, where nothing stands that is looked at in tests.
    let corner = visual.update(|window, _| window.viewport_size());
    for at in [point(corner.width - px(1.), corner.height - px(1.)), at] {
        visual.simulate_mouse_move(at, None, Modifiers::none());
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
    }
    let before = visual.update(blocks);
    visual.background_executor.advance_clock(Duration::from_secs(1));
    visual.run_until_parked();
    visual.update(blocks) > before
}

/// The views' part of the app's start, minus what needs the real PC: the explorer's part
/// (`glint_explorer::testing::init`, the kit's part among it) with hop mode off, then the top crate's part if one is
/// set ([`set_top_init`]). After this a test can open windows.
pub fn init(cx: &mut App) {
    glint_explorer::testing::init(cx);
    crate::plugins::none::init(cx);
    // Hop mode's switch is the process's too: a test that ended with it on would hide the next one's cards.
    crate::components::hop::off_for_tests();
    if let Some(top) = TOP_INIT.get() {
        top(cx);
    }
}

/// An app with the skeleton's globals and a window with an empty [`Host`] view.
pub fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(init);
    open_window(cx, |_, cx| cx.new(|_| Host)).0
}

/// What the keys type on an English and on an Arabic keyboard, for a person who has both and the English one on: the
/// rows from the top, the same with Shift, and the space bar.
#[must_use]
pub fn english_and_arabic() -> Vec<Vec<String>> {
    let english = "1 2 3 4 5 6 7 8 9 0 - = q w e r t y u i o p [ ] a s d f g h j k l ; ' ` \\ z x c v b n m , . /
        ! @ # $ % ^ & * ( ) _ + Q W E R T Y U I O P { } A S D F G H J K L : \" ~ | Z X C V B N M < > ?";
    let arabic = "1 2 3 4 5 6 7 8 9 0 - = ض ص ث ق ف غ ع ه خ ح ج د ش س ي ب ل ا ت ن م ك ط ذ \\ ئ ء ؤ ر لا ى ة و ز ظ
        ! @ # $ % ^ & * ) ( _ + \u{64e} \u{64b} \u{64f} \u{64c} لإ إ ‘ ÷ × ؛ < > \u{650} \u{64d} ] [ لأ أ ـ ، / :
        \" \u{651} | ~ \u{652} } { لآ آ ’ , . ؟";
    let keys = |texts: &str| texts.split_whitespace().chain([" "]).map(str::to_owned).collect();
    vec![keys(english), keys(arabic)]
}

/// A table that was read whole, of a workbook if nothing says otherwise.
#[cfg(test)]
#[must_use]
pub fn table_of(format: &'static str, columns: &[(&str, ColumnKind)], rows: &[&[&str]]) -> TablePreview {
    let column = |&(name, kind): &(&str, ColumnKind)| TableColumn {
        name: name.to_owned(),
        kind,
    };
    TablePreview {
        format,
        columns: columns.iter().map(column).collect(),
        named: true,
        rows: rows
            .iter()
            .map(|row| row.iter().map(|&cell| cell.to_owned()).collect())
            .collect(),
        first: 1,
        total_rows: rows.len() as u64,
        total_columns: columns.len() as u64,
        goes_on: false,
        read_as: None,
        elapsed_ms: 2.5,
    }
}

/// Chooses the row `name` of the menu that is open, by typing it.
#[cfg(test)]
pub fn choose(visual: &mut VisualTestContext, name: &str) {
    for letter in name.chars() {
        visual.update(|window, cx| window.input(&letter.to_string(), cx));
    }
    visual.run_until_parked();
    press(visual, "enter");
}

/// Gives the folder at `path` an icon in Windows, which is there in every size.
#[cfg(test)]
pub fn give_icon(disk: &FakeDisk, path: &str) {
    crate::art::read_folders_with(|_, size| {
        let pixels = usize::try_from(size * size).ok()?;
        Some(IconPixels {
            width: size,
            height: size,
            bgra: [0, 0, 255, 255].repeat(pixels),
        })
    });
    disk.give_icon(path, Some(FolderIcon::in_file("C:\\icons.dll", 1)));
}

/// The folder `name` in `dir` as a listing has it once it was given an icon ([`give_icon`]).
#[cfg(test)]
#[must_use]
pub fn folder_with_icon(dir: &str, name: &str) -> FileEntry {
    let mut folder = folder(dir, name);
    folder.attrs |= attr::READONLY;
    folder
}

/// Renders a frame, then says whether a folder is drawn by the icon it was given.
#[cfg(test)]
pub fn has_given_icon(cx: &mut VisualTestContext) -> bool {
    has_id(cx, GIVEN_ICON)
}

/// Gives the bars that show how full a drive is a color of their own, as a theme can, and says which.
#[cfg(test)]
pub fn color_drive_bars(cx: &mut VisualTestContext) -> Hsla {
    let own = Color([59, 130, 246]);
    cx.update(|_, cx| {
        state::update(cx, |s| {
            (s.style.light.drive_bar, s.style.dark.drive_bar) = (Some(own), Some(own));
        });
        theme::set_looks(cx, theme::Looks::from(state::settings(cx)));
        theme::apply(cx);
    });
    theme::of_color(own)
}

/// Has the window wear what `change` makes of the style there is, as a theme does that is put on.
#[cfg(test)]
pub fn restyle(cx: &mut VisualTestContext, change: impl FnOnce(&mut Style)) {
    cx.update(|_, cx| {
        state::update(cx, |s| change(&mut s.style));
        theme::set_looks(cx, theme::Looks::from(state::settings(cx)));
        theme::apply(cx);
    });
    cx.run_until_parked();
}

/// Renders a frame, then gives each plain color that something inside the element `id` is filled with.
#[cfg(test)]
pub fn fills_in(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Vec<Hsla> {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let place = window.find(id).bounds().scale(window.scale_factor());
        let quads = window.painted_quads().into_iter();
        quads
            .filter(|quad| place.contains(&quad.bounds.center()))
            .filter_map(|quad| quad.background.as_solid())
            .collect()
    })
}

/// An index status with no version or error.
#[must_use]
pub fn index(state: IndexState, volumes: Vec<Volume>) -> Index {
    Index {
        state,
        version: None,
        volumes,
        error: None,
    }
}

/// Renders a frame, then gives the role and label of the peek card, if it is up.
pub fn card(cx: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("peek-card")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}

/// How many notices the window has, the ones on their way out among them.
pub fn notices(cx: &mut VisualTestContext) -> usize {
    cx.update(|window, cx| window.notifications(cx).len())
}

/// Takes down the notice that says a copy didn't happen (`clipboard::not_copied`), and says whether there was one.
/// Called once a notice is up: it moves the test clock on by a second, well before a notice that was just put up
/// would hide itself (five seconds), so no other notice leaves meanwhile.
pub fn take_down_not_copied(cx: &mut VisualTestContext) -> bool {
    // Notices already on their way out leave first.
    settle_notifications(cx);
    let before = notices(cx);
    cx.update(WindowExt::remove_notification::<NotCopied>);
    settle_notifications(cx);
    notices(cx) < before
}

/// Asserts that Windows takes the buttons `minimize` and `close` in the first row `title` of a window for its own, edge
/// to edge, and moves the window by the rest of the row.
#[cfg(test)]
pub fn assert_frame_buttons(
    cx: &mut VisualTestContext,
    title: &'static str,
    minimize: &'static str,
    close: &'static str,
) {
    let [row, minimize, close] = [title, minimize, close].map(|id| bounds_of(cx, id));
    let y = row.center().y;
    for (x, area) in [
        (row.left() + px(1.), WindowControlArea::Drag),
        (row.center().x, WindowControlArea::Drag),
        (minimize.left() - px(1.), WindowControlArea::Drag),
        (minimize.left() + px(1.), WindowControlArea::Min),
        (minimize.center().x, WindowControlArea::Min),
        (minimize.right() - px(1.), WindowControlArea::Min),
        (close.left() + px(1.), WindowControlArea::Close),
        (close.center().x, WindowControlArea::Close),
        (close.right() - px(1.), WindowControlArea::Close),
    ] {
        cx.simulate_mouse_move(point(x, y), None, Modifiers::none());
        let there = cx.update(|window, _| window.window_control_at_mouse());
        assert_eq!(
            there,
            Some(area),
            "at {x:?} of {row:?}, with {minimize:?} and {close:?}"
        );
    }
}

/// What the clipboard holds as text.
pub fn clipboard_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// Puts `before` on the clipboard and takes down the notices shown so far, then holds the clipboard as another
/// program would until the guard drops, so that no copy gets there (`clipboard::refusing`).
pub fn held_clipboard(cx: &mut VisualTestContext, before: &str) -> Refusing {
    cx.write_to_clipboard(ClipboardItem::new_string(before.to_string()));
    cx.update(WindowExt::clear_notifications);
    settle_notifications(cx);
    refusing()
}

/// A fresh folder for one test's files, deleted with what is in it when this drops, also when the test fails.
pub struct Scratch(PathBuf);

impl Scratch {
    /// A folder named for `name`. No other test gets the same one, even when it gives the same `name`.
    ///
    /// # Panics
    ///
    /// When the folder can't be made.
    #[must_use]
    pub fn new(name: &str) -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let made = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("glint-{name}-{}-{made}", std::process::id()));
        // Left by an earlier test process that had the same id.
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("the old folder of that name is deleted");
        }
        std::fs::create_dir_all(&dir).expect("the test's folder is made");
        Self(dir)
    }
}

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        unreported(std::fs::remove_dir_all(&self.0), Unreported::Scratch);
    }
}

/// Makes this thread a secondary window until the guard drops, with `state` as the saved state the main window left.
/// What the main window keeps can't be changed then.
pub fn secondary_state(cx: &mut App, state: AppState) -> SecondaryGuard {
    let secondary = as_secondary(window_on("C:\\"));
    crate::persistence::init_with(cx, state);
    secondary
}
