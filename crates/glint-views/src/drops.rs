//! Files dragged over a Glint window from File Explorer or another app, handed to GPUI as its own file drops
//! (`ExternalPaths`), so a view takes them with GPUI's element listeners: `drag_over` to highlight the place under the
//! pointer, `on_drag_move` to say what a drop there would do ([`answer`]), and `on_drop` to take the files ([`action`]
//! says what the drop does, by File Explorer's rule). Glint's drop target (`platform::dragdrop`) shows Windows' cursor and
//! drag picture; this module turns its events into GPUI's, and carries the view's answer back.

use crate::explorer::DropAction;
use crate::platform::dragdrop::{
    Answer, DropAnswers, DropEffect, DropEvent, DropPlace, Under, drive_of_all, effect_for,
};
use crate::t;
use glint_win::window::drop::Drag;
use gpui_kit::{
    App, Context, DragMoveEvent, ExternalPaths, FileDropEvent, Global, Hsla, PlatformInput, StyleRefinement, Styled,
    Window, point, px,
};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The drag in progress over a window: where the views' answers go, and how the files were dragged once they are dropped.
struct Drops {
    answers: DropAnswers,
    dropped: Option<Drag>,
}

impl Global for Drops {}

/// What the drop being made does with `files` in the folder `dest`: copy, move or link them. It is worked out for the
/// folder that takes them, as the dragged picture may still be of the place the pointer was over just before. `None`
/// only outside a drop: a refused drop isn't handed over, so a view's `on_drop` always has one.
pub fn action(files: &[PathBuf], dest: &Path, cx: &App) -> Option<DropAction> {
    let drag = cx.try_global::<Drops>()?.dropped?;
    match effect_for(&drag, drive_of_all(files).as_deref(), &DropPlace::of(dest)) {
        DropEffect::None => None,
        DropEffect::Copy => Some(DropAction::Copy),
        DropEffect::Move => Some(DropAction::Move),
        DropEffect::Link => Some(DropAction::Link),
    }
}

/// What a drop at the pointer would do, from the view under it. Call it from `on_drag_move` when the pointer is inside
/// your element (`event.bounds.contains(&event.event.position)`: GPUI calls every listener on each move). The next
/// answer to Windows uses it: the cursor and the drag picture's words follow. Nothing answering means no drop there:
/// each move starts refused.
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
    let input = match event {
        DropEvent::Enter { paths, x, y } => {
            cx.set_global(Drops {
                answers: answers.clone(),
                dropped: None,
            });
            answers.set(Answer::Refuse);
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
        DropEvent::Leave => FileDropEvent::Exited,
        DropEvent::Drop { x, y, drag, .. } => {
            if cx.has_global::<Drops>() {
                cx.global_mut::<Drops>().dropped = Some(drag);
            }
            window.dispatch_event(
                PlatformInput::FileDrop(FileDropEvent::Submit { position: at(x, y) }),
                cx,
            );
            FileDropEvent::Exited
        }
    };
    window.dispatch_event(PlatformInput::FileDrop(input), cx);
}

/// What the dragged picture says for a drop into the folder `dest`, called `name`: "Copy to Documents", "Move to
/// Documents".
pub fn into_folder(name: impl Into<String>, dest: &Path) -> Under {
    Under {
        name: name.into(),
        copy: t!("Copy to %1").to_string(),
        moves: t!("Move to %1").to_string(),
        place: DropPlace::of(dest),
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
                            if event.bounds.contains(&event.event.position) {
                                answer(cx, Answer::Accept(into_folder(folder, Path::new(folder))));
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
    fn the_keys_held_at_the_drop_are_the_action_a_view_takes(cx: &mut TestAppContext) {
        let files = [PathBuf::from(r"C:\Work.txt")];
        let into = Path::new(FOLDERS[1]);
        assert_eq!(cx.update(|cx| action(&files, into, cx)), None, "no drag yet");
        let actions = [DropEffect::Copy, DropEffect::Move, DropEffect::Link].map(|effect| {
            cx.update(|cx| {
                cx.set_global(Drops {
                    answers: DropAnswers::default(),
                    dropped: Some(drag_for(effect)),
                });
                action(&files, into, cx)
            })
        });
        assert_eq!(
            actions,
            [DropAction::Copy, DropAction::Move, DropAction::Link].map(Some)
        );
    }
}
