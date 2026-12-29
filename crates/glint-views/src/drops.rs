//! Files dragged over a Glint window from File Explorer or another app, handed to GPUI as its own file drops
//! (`ExternalPaths`), so a view takes them with GPUI's element listeners: `drag_over` to highlight the place under the
//! pointer, `on_drag_move` to say what a drop there would do ([`answer`]), and `on_drop` to take the files ([`action`]
//! says what the drop does, by File Explorer's rule). Glint's drop target (`platform::dragdrop`) shows Windows' cursor and
//! drag picture; this module turns its events into GPUI's, and carries the view's answer back.

use crate::explorer::{DropAction, Opening, droppable, explorer, try_explorer};
use crate::platform::dragdrop::{
    Answer, DropAnswers, DropEffect, DropEvent, DropPlace, Under, are_promised, drive_of_all, effect_for,
};
use crate::t;
use glint_model::location::Location;
use glint_model::paths::in_archive_path;
use glint_win::window::drop::Drag;
use gpui_kit::{
    App, AppContext as _, Context, DragMoveEvent, ExternalPaths, FileDropEvent, Global, Hsla, Pixels, PlatformInput,
    Point, StyleRefinement, Styled, Window, point, px,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The drag in progress over a window: where the views' answers go, and how the files were dragged once they are dropped.
struct Drops {
    answers: DropAnswers,
    dropped: Option<Drag>,
    /// The folder that opens under the files.
    opened: Option<Opened>,
}

/// A folder that opens under the files, or has, until the pointer moves on.
struct Opened {
    folder: Location,
    opening: Opening,
    /// Where the pointer was when it had opened, and when that was.
    at: Option<(Point<Pixels>, Instant)>,
}

/// How far, in pixels, the pointer moves from where a folder opened under the files before they are over what came up
/// there.
const MOVED_ON: f32 = 6.;
/// How long it takes a person to see that a folder has opened: a move made before that was meant for the folder.
pub(crate) const SEEN: Duration = Duration::from_millis(400);

impl Global for Drops {}

/// The most folders that are opened side by side at once.
pub(crate) const MOST_FOLDERS: usize = 8;

/// The folders that are dragged over a window now, while they are all that is.
#[derive(Default)]
struct FolderDrag {
    /// Which drag it is, to know the one a look at the disk was for.
    serial: usize,
    folders: Vec<PathBuf>,
}

impl Global for FolderDrag {}

/// The folders being dragged over a window from File Explorer, another app or a list of Glint's: empty when anything
/// else is dragged with them, and until the disk has said that they are folders.
pub fn folders(cx: &App) -> &[PathBuf] {
    cx.try_global::<FolderDrag>()
        .map(|drag| drag.folders.as_slice())
        .unwrap_or_default()
}

/// Whether the files that are dragged are over the element that hears `event`, with nothing over it there that takes the
/// mouse, as a menu or a dialog does. Only then does it light and [`answer`]: files that are let go anywhere else in its
/// bounds aren't dropped on it.
#[must_use]
pub fn are_over(event: &DragMoveEvent<ExternalPaths>) -> bool {
    event.is_hovered
}

/// A drag of `files` has come over a window: whether they are folders is found out off the UI thread, as a share that is
/// asleep can take its time to say.
fn look_for_folders(files: &[PathBuf], cx: &mut App) {
    let serial = cx.default_global::<FolderDrag>().serial.wrapping_add(1);
    cx.set_global(FolderDrag {
        serial,
        ..FolderDrag::default()
    });
    if files.is_empty() || files.len() > MOST_FOLDERS || are_promised(files) {
        return;
    }
    let files = files.to_vec();
    let looking = cx.background_spawn(async move { files.iter().all(|path| path.is_dir()).then_some(files) });
    cx.spawn(async move |cx| {
        let Some(folders) = looking.await else {
            return;
        };
        cx.update(|cx| {
            let now = cx.default_global::<FolderDrag>();
            if now.serial == serial {
                now.folders = folders;
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// The drag has left the window, or was dropped.
fn forget_folders(cx: &mut App) {
    let over = cx.default_global::<FolderDrag>();
    over.serial = over.serial.wrapping_add(1);
    if !std::mem::take(&mut over.folders).is_empty() {
        cx.refresh_windows();
    }
}

/// What `dest` is to a drop: a folder, the Recycle Bin, or an archive that files are added to.
fn place(dest: &Path, cx: &App) -> DropPlace {
    match try_explorer(cx) {
        Some(explorer) => explorer.read(cx).drop_place(dest, cx),
        None => DropPlace::of(dest),
    }
}

/// Whether a drop of `files` into `dest` is taken, for a place of which no more is known than its path: a folder that
/// they aren't all in already, nor in one of them, or an archive that files can be added to. A folder that is only called
/// like an archive that takes none is refused too.
#[must_use]
pub fn are_taken(files: &[PathBuf], dest: &Path, cx: &App) -> bool {
    // Paths inside an archive are text.
    let is_archived = dest.to_str().is_some_and(in_archive_path);
    let Some(explorer) = try_explorer(cx).map(|explorer| explorer.read(cx)) else {
        return !is_archived && files.iter().any(|file| droppable(file, dest));
    };
    (!is_archived || explorer.adds_to_archive(dest)) && explorer.takes_drop(files, dest)
}

/// What the drop being made does with `files` in `dest`, a folder or an archive: copy, move or link them. It is worked out
/// for the place that takes them, as the dragged picture may still be of the one the pointer was over just before. `None`
/// only outside a drop: a refused drop isn't handed over, so a view's `on_drop` always has one.
pub fn action(files: &[PathBuf], dest: &Path, cx: &App) -> Option<DropAction> {
    let drag = cx.try_global::<Drops>()?.dropped?;
    if are_promised(files) {
        return Some(DropAction::Fetch);
    }
    match effect_for(&drag, drive_of_all(files).as_deref(), &place(dest, cx)) {
        DropEffect::None => None,
        DropEffect::Copy => Some(DropAction::Copy),
        DropEffect::Move => Some(DropAction::Move),
        DropEffect::Link => Some(DropAction::Link),
    }
}

/// What a drop at the pointer would do, from the view under it. Call it from `on_drag_move` when the files are over your
/// element ([`are_over`]: GPUI calls every listener on each move). Windows is told of it at once: the cursor and the drag
/// picture's words follow, and a drop goes nowhere if it was refused. Nothing answering means no drop there: each move
/// starts refused.
pub fn answer(cx: &App, answer: Answer) {
    if let Some(drops) = cx.try_global::<Drops>() {
        drops.answers.set(answer);
    }
}

/// The files being dragged, from the event an `on_drag_move` listener gets.
pub fn dragged(event: &DragMoveEvent<ExternalPaths>) -> &[PathBuf] {
    event
        .dragged_item()
        .downcast_ref::<ExternalPaths>()
        .map(ExternalPaths::paths)
        .unwrap_or_default()
}

/// Hands one of the drop target's events to GPUI. Call it with the window, outside any entity update (GPUI
/// runs the views' listeners from here).
pub fn dispatch(event: DropEvent, answers: &DropAnswers, window: &mut Window, cx: &mut App) {
    let at = |x: f32, y: f32| point(px(x), px(y));
    // Not a drop: it goes where the last answer said.
    if let DropEvent::Over { x, y } = event {
        moved_to(at(x, y), cx);
    }
    let input = match event {
        DropEvent::Enter { paths, x, y } => {
            cx.set_global(Drops {
                answers: answers.clone(),
                dropped: None,
                opened: None,
            });
            answers.set(Answer::Refuse);
            look_for_folders(&paths, cx);
            let paths = ExternalPaths(paths.into_iter().collect());
            FileDropEvent::Entered {
                position: at(x, y),
                paths,
            }
        }
        DropEvent::Over { x, y } => {
            // Only the view under the pointer answers; anywhere else takes nothing.
            answers.set(Answer::Refuse);
            FileDropEvent::Pending { position: at(x, y) }
        }
        DropEvent::Leave => {
            stay(cx);
            forget_folders(cx);
            FileDropEvent::Exited
        }
        DropEvent::Drop { x, y, drag, .. } => {
            if cx.has_global::<Drops>() {
                cx.global_mut::<Drops>().dropped = Some(drag);
            }
            window.dispatch_event(
                PlatformInput::FileDrop(FileDropEvent::Submit { position: at(x, y) }),
                cx,
            );
            stay(cx);
            forget_folders(cx);
            FileDropEvent::Exited
        }
    };
    window.dispatch_event(PlatformInput::FileDrop(input), cx);
}

/// The files are held where they were, but other things are there now: the view under them answers once more. Call it as
/// [`dispatch`].
pub(crate) fn again(window: &mut Window, cx: &mut App) {
    let Some(answers) = cx.try_global::<Drops>().map(|drops| drops.answers.clone()) else {
        return;
    };
    if cx.has_active_drag() {
        let at = window.mouse_position();
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        dispatch(DropEvent::Over { x, y }, &answers, window, cx);
    }
}

/// `folder` is on its way under the files that are held, and [`opened`] says when it has opened. In between its files can
/// be there already as the drop comes.
pub(crate) fn opens(folder: Location, opening: Opening, cx: &mut App) {
    if cx.has_global::<Drops>() {
        cx.global_mut::<Drops>().opened = Some(Opened {
            folder,
            opening,
            at: None,
        });
    }
}

/// The files are no longer over the folder that is on its way under them, or are gone: it doesn't open, as a drop meant for
/// something else would go into it. One that has opened stays.
pub(crate) fn stay(cx: &mut App) {
    let opened = cx.try_global::<Drops>().and_then(|drops| drops.opened.as_ref());
    if let Some(opening) = opened.map(|opened| opened.opening)
        && explorer(cx).update(cx, |explorer, cx| explorer.stop_opening(opening, cx))
    {
        cx.global_mut::<Drops>().opened = None;
    }
}

/// [`again`], once a person can have seen what has changed under the files. They may have moved on by the time that counts,
/// and rest.
pub(crate) fn again_once_seen(window: &mut Window, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(SEEN).await;
            cx.update(again).ok();
        })
        .detach();
}

/// The folder that `pane` shows has opened under the files. Call it as [`dispatch`].
pub(crate) fn opened(pane: usize, window: &mut Window, cx: &mut App) {
    let folder = explorer(cx).read(cx).pane_tab(pane).map(|tab| tab.location.clone());
    if cx.has_active_drag() && cx.has_global::<Drops>() {
        let now = cx.background_executor().now();
        if let Some((opened, folder)) = cx.global_mut::<Drops>().opened.as_mut().zip(folder) {
            opened.folder = folder;
            opened.at = Some((window.mouse_position(), now));
        }
        again(window, cx);
        again_once_seen(window, cx);
    }
}

/// Whether what is under the pointer in `pane` came up there as a folder opened under the files. It takes nothing then:
/// the folder does.
pub(crate) fn opened_here(pane: usize, cx: &App) -> bool {
    let opened = cx.try_global::<Drops>().and_then(|drops| drops.opened.as_ref());
    opened.is_some_and(|opened| {
        let tab = explorer(cx).read(cx).pane_tab(pane);
        tab.is_some_and(|tab| tab.location == opened.folder)
    })
}

/// The files are at `at` now, which may be away from where a folder opened under them a while ago.
fn moved_to(at: Point<Pixels>, cx: &mut App) {
    let opened = cx.try_global::<Drops>().and_then(|drops| drops.opened.as_ref()?.at);
    if opened.is_some_and(|(there, since)| is_away(at, there) && can_be_seen(since, cx)) {
        cx.global_mut::<Drops>().opened = None;
    }
}

/// Whether files at `at` have been moved from `there`, and not only trembled.
pub(crate) fn is_away(at: Point<Pixels>, there: Point<Pixels>) -> bool {
    f32::from(at.x - there.x).hypot(f32::from(at.y - there.y)) >= MOVED_ON
}

/// Whether a person can have seen what changed at `since`.
pub(crate) fn can_be_seen(since: Instant, cx: &App) -> bool {
    cx.background_executor().now().saturating_duration_since(since) >= SEEN
}

/// Which drag over a window this is: another once the files have left it or were dropped.
pub(crate) fn serial(cx: &App) -> usize {
    cx.try_global::<FolderDrag>().map_or(0, |drag| drag.serial)
}

/// What the dragged picture says for a drop into `dest`, a folder or an archive called `name`: "Copy to Documents", "Move
/// to Documents", "Add to photos.zip".
pub fn into_folder(name: impl Into<String>, dest: &Path, cx: &App) -> Under {
    let place = place(dest, cx);
    let copy = match place {
        // For translators: said beside files held over an archive, %1 being its name, such as "photos.zip".
        DropPlace::Archive { .. } => t!("Add to %1"),
        DropPlace::Aside | DropPlace::Folder { .. } | DropPlace::RecycleBin => t!("Copy to %1"),
    };
    Under {
        name: name.into(),
        copy: copy.to_string(),
        moves: t!("Move to %1").to_string(),
        place,
    }
}

/// The tile of a view that a drag is over and would drop into, so that tile lights. Clones share one value, for
/// the closures that draw the tiles.
#[derive(Clone, Default)]
pub struct Lit(Rc<Cell<Option<usize>>>);

impl Lit {
    /// The tile lit, if any.
    #[must_use]
    pub fn get(&self) -> Option<usize> {
        self.0.get()
    }

    /// Lights tile `index`, and redraws the view when that changed which tile is lit.
    pub fn enter<V: 'static>(&self, index: usize, cx: &mut Context<V>) {
        if self.0.replace(Some(index)) != Some(index) {
            cx.notify();
        }
    }

    /// Stops lighting tile `index` if it is lit, and redraws the view when it was.
    pub fn leave<V: 'static>(&self, index: usize, cx: &mut Context<V>) {
        if self.0.get() == Some(index) {
            self.0.set(None);
            cx.notify();
        }
    }

    /// Lights no tile. The caller redraws.
    pub fn clear(&self) {
        self.0.set(None);
    }

    /// The `drag_over` style of tile `index`: `color`'s border and a wash of it while the tile is lit.
    pub fn style(
        &self,
        index: usize,
        color: Hsla,
    ) -> impl Fn(StyleRefinement, &ExternalPaths, &mut Window, &mut App) -> StyleRefinement + 'static {
        let lit = self.clone();
        move |style, _, _, _| {
            if lit.get() == Some(index) {
                style.border_color(color).bg(color.opacity(0.15))
            } else {
                style
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::FakeDisk;
    use crate::explorer::init_with;
    use crate::kit::prelude::*;
    use crate::testing::{self, drag_for, plain_drag};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{DragMoveEvent, TestAppContext, VisualTestContext};
    use std::path::Path;

    /// The folders of a [`Target`]'s two halves.
    const FOLDERS: [&str; 2] = [r"C:\Docs", r"D:\Docs"];

    /// A view that takes drops into a folder on C: over its left half and into one on D: over its right half, and answers
    /// for them, as two rows of the sidebar do.
    struct Target {
        dropped: Vec<(Vec<PathBuf>, &'static str, Option<DropAction>)>,
    }

    impl Render for Target {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let halves = FOLDERS.map(|folder| {
                div()
                    .id(folder)
                    .flex_1()
                    .on_drag_move::<ExternalPaths>(cx.listener(
                        move |_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                            if are_over(event) {
                                let under = into_folder(folder, Path::new(folder), cx);
                                answer(cx, Answer::Accept(under));
                            }
                        },
                    ))
                    .on_drop::<ExternalPaths>(cx.listener(move |this, drop: &ExternalPaths, _, cx| {
                        let action = action(drop.paths(), Path::new(folder), cx);
                        this.dropped.push((drop.paths().to_vec(), folder, action));
                    }))
            });
            div().flex().size_full().children(halves)
        }
    }

    /// A window with a [`Target`], drawn once.
    fn target(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Target>) {
        cx.update(testing::init);
        let (mut visual, view) = testing::open_window(cx, |_, cx| cx.new(|_| Target { dropped: Vec::new() }));
        visual.update(Window::render_frame);
        (visual, view)
    }

    #[gpui_kit::test]
    fn a_drop_reaches_the_view_under_the_pointer_with_its_effect(cx: &mut TestAppContext) {
        a_drop_reaches_the_view(cx, false);
    }

    /// Bug found by the end-to-end checks: after a key press the drop from File Explorer was ignored until the
    /// mouse had moved over the window (the vendored GPUI kept the keyboard modality, and with it hover, off).
    #[gpui_kit::test]
    fn a_drop_reaches_the_view_after_a_key_was_pressed(cx: &mut TestAppContext) {
        a_drop_reaches_the_view(cx, true);
    }

    fn a_drop_reaches_the_view(cx: &mut TestAppContext, key_first: bool) {
        let _guard = testing::lock();
        let (mut visual, view) = target(cx);
        let answers = DropAnswers::default();
        let files = vec![PathBuf::from(r"C:\Work.txt"), PathBuf::from(r"C:\Work\ملف.txt")];
        visual.update(|window, cx| {
            if key_first {
                // Any key press: GPUI then treats the input as keyboard, and hover is off until the mouse moves.
                window.press("a", cx);
                assert!(window.last_input_was_keyboard());
            }
            dispatch(
                DropEvent::Enter {
                    paths: files.clone(),
                    x: 50.,
                    y: 50.,
                },
                &answers,
                window,
                cx,
            );
            dispatch(DropEvent::Over { x: 60., y: 60. }, &answers, window, cx);
        });
        assert!(
            matches!(answers.get(), Answer::Accept(under) if under.name == FOLDERS[0]),
            "the view under the pointer answered"
        );
        visual.update(|window, cx| {
            dispatch(
                DropEvent::Drop {
                    paths: files.clone(),
                    x: 60.,
                    y: 60.,
                    drag: plain_drag(),
                },
                &answers,
                window,
                cx,
            );
        });
        visual.run_until_parked();
        let dropped = visual.update(|_, cx| view.read(cx).dropped.clone());
        assert_eq!(dropped, vec![(files, FOLDERS[0], Some(DropAction::Move))]);
    }

    /// The target can answer Windows with what it was told of the place the pointer has just left: the files of C:
    /// would then move to D:.
    #[gpui_kit::test]
    fn a_drop_does_what_the_folder_that_takes_it_says_not_the_place_passed_before(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, view) = target(cx);
        let answers = DropAnswers::default();
        let files = vec![PathBuf::from(r"C:\Work.txt")];
        visual.update(|window, cx| {
            let (width, y) = (f32::from(window.viewport_size().width), 50.);
            let paths = files.clone();
            dispatch(DropEvent::Enter { paths, x: 50., y }, &answers, window, cx);
            assert!(matches!(answers.get(), Answer::Accept(under) if under.name == FOLDERS[0]));
            let (paths, x) = (files.clone(), width - 50.);
            let drag = plain_drag();
            dispatch(DropEvent::Drop { paths, x, y, drag }, &answers, window, cx);
        });
        visual.run_until_parked();
        let dropped = visual.update(|_, cx| view.read(cx).dropped.clone());
        assert_eq!(dropped, vec![(files, FOLDERS[1], Some(DropAction::Copy))]);
    }

    #[gpui_kit::test]
    fn an_archive_takes_files_where_it_can_be_written_and_says_that_they_are_added(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| init_with(cx, FakeDisk::new().source()));
        let files = [PathBuf::from(r"C:\Docs\report.pdf")];
        cx.update(|cx| {
            let taken = |dest: &str| are_taken(&files, Path::new(dest), cx);
            assert!(taken(r"C:\Docs\photos.zip") && taken(r"C:\Docs\photos.7z\2024"));
            assert!(!taken(r"C:\Docs\photos.rar") && !taken(r"C:\Docs\photos.zip\inner.zip"));
            let under = into_folder("photos.zip", Path::new(r"C:\Docs\photos.zip"), cx);
            assert_eq!((under.copy.as_str(), under.moves.as_str()), ("Add to %1", "Move to %1"));
            assert_eq!(under.place, DropPlace::Archive { moves: false });
        });
    }

    #[gpui_kit::test]
    fn the_keys_held_at_the_drop_are_the_action_a_view_takes(cx: &mut TestAppContext) {
        let files = [PathBuf::from(r"C:\Work.txt")];
        let into = Path::new(FOLDERS[1]);
        assert_eq!(cx.update(|cx| action(&files, into, cx)), None, "no drag yet");
        let actions = [DropEffect::Copy, DropEffect::Move, DropEffect::Link].map(|effect| {
            cx.update(|cx| {
                cx.set_global(Drops {
                    answers: DropAnswers::default(),
                    dropped: Some(drag_for(effect)),
                    opened: None,
                });
                action(&files, into, cx)
            })
        });
        assert_eq!(
            actions,
            [DropAction::Copy, DropAction::Move, DropAction::Link].map(Some)
        );
        let named = [PathBuf::from("photo.jpg")];
        assert_eq!(cx.update(|cx| action(&named, into, cx)), Some(DropAction::Fetch));
    }
}
