//! Files dragged over a Glint window from File Explorer or another app, handed to GPUI as its own file drops
//! (`ExternalPaths`), so a view takes them with GPUI's element listeners: `drag_over` to highlight the place under the
//! pointer, `on_drag_move` to say what a drop there would do ([`answer`]), and `on_drop` to take the files ([`action`]
//! says what the drop does). Glint's drop target (`platform::dragdrop`) decides the effect (copy by default, Shift
//! moves, Alt links) and shows Windows' cursor and drag picture; this module turns its events into GPUI's, and
//! carries the view's answer back.

use crate::explorer::DropAction;
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, Under};
use crate::t;
use gpui_kit::{
    App, Context, DragMoveEvent, ExternalPaths, FileDropEvent, Global, Hsla, PlatformInput, StyleRefinement, Styled,
    Window, point, px,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// The drag in progress over a window: what a drop would do, and where the views' answers go.
struct Drops {
    answers: DropAnswers,
    effect: DropEffect,
}

impl Global for Drops {}

/// What the drop being made does with its files: copy, move or link them (from the keys held and what the source
/// allows). `None` only outside a drop: a refused drop isn't handed over, so a view's `on_drop` always has one.
pub fn action(cx: &App) -> Option<DropAction> {
    match cx.try_global::<Drops>()?.effect {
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
        DropEvent::Enter { paths, x, y, effect } => {
            cx.set_global(Drops {
                answers: answers.clone(),
                effect,
            });
            answers.set(Answer::Refuse);
            let paths = ExternalPaths(paths.into_iter().collect());
            FileDropEvent::Entered {
                position: at(x, y),
                paths,
            }
        }
        DropEvent::Over { x, y, effect } => {
            if cx.has_global::<Drops>() {
                cx.global_mut::<Drops>().effect = effect;
            }
            // Only the view under the pointer answers; anywhere else takes nothing.
            answers.set(Answer::Refuse);
            FileDropEvent::Pending { position: at(x, y) }
        }
        DropEvent::Leave => FileDropEvent::Exited,
        DropEvent::Drop { x, y, effect, .. } => {
            // Only a drop that was taken where it landed is handed over.
            if effect != DropEffect::None {
                if cx.has_global::<Drops>() {
                    cx.global_mut::<Drops>().effect = effect;
                }
                window.dispatch_event(
                    PlatformInput::FileDrop(FileDropEvent::Submit { position: at(x, y) }),
                    cx,
                );
            }
            FileDropEvent::Exited
        }
    };
    window.dispatch_event(PlatformInput::FileDrop(input), cx);
}

/// What the dragged picture says for a drop into the folder called `name`: "Copy to Documents", "Move to
/// Documents". `always_move`: the Recycle Bin, where every drop moves.
pub fn into_folder(name: impl Into<String>, always_move: bool) -> Under {
    Under {
        name: name.into(),
        copy: t!("Copy to %1").to_string(),
        moves: t!("Move to %1").to_string(),
        always_move,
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
    use crate::platform::dragdrop::Under;
    use crate::testing;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{DragMoveEvent, TestAppContext};

    /// A view that takes drops over its whole area and answers for them, as the file list will.
    struct Target {
        dropped: Vec<(Vec<PathBuf>, Option<DropAction>)>,
    }

    impl Render for Target {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("target")
                .size_full()
                .on_drag_move::<ExternalPaths>(cx.listener(|_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                    if event.bounds.contains(&event.event.position) {
                        answer(
                            cx,
                            Answer::Accept(Under {
                                name: "here".into(),
                                copy: "Copy to %1".into(),
                                moves: "Move to %1".into(),
                                always_move: false,
                            }),
                        );
                    }
                }))
                .on_drop::<ExternalPaths>(cx.listener(|this, drop: &ExternalPaths, _, cx| {
                    this.dropped.push((drop.paths().to_vec(), action(cx)));
                }))
        }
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
        cx.update(testing::init);
        let (mut visual, view) = testing::open_window(cx, |_, cx| cx.new(|_| Target { dropped: Vec::new() }));
        let answers = DropAnswers::default();
        let files = vec![PathBuf::from(r"C:\Work.txt"), PathBuf::from(r"C:\Work\ملف.txt")];
        visual.update(|window, cx| {
            window.render_frame(cx);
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
                    effect: DropEffect::Copy,
                },
                &answers,
                window,
                cx,
            );
            dispatch(
                DropEvent::Over {
                    x: 60.,
                    y: 60.,
                    effect: DropEffect::Move,
                },
                &answers,
                window,
                cx,
            );
        });
        assert!(
            matches!(answers.get(), Answer::Accept(_)),
            "the view under the pointer answered"
        );
        visual.update(|window, cx| {
            dispatch(
                DropEvent::Drop {
                    paths: files.clone(),
                    x: 60.,
                    y: 60.,
                    effect: DropEffect::Move,
                },
                &answers,
                window,
                cx,
            );
        });
        visual.run_until_parked();
        let dropped = visual.update(|_, cx| view.read(cx).dropped.clone());
        assert_eq!(dropped, vec![(files, Some(DropAction::Move))]);
    }

    #[gpui_kit::test]
    fn the_drop_targets_effect_is_the_action_a_view_takes(cx: &mut TestAppContext) {
        assert_eq!(cx.update(|cx| action(cx)), None, "no drag yet");
        let actions = [DropEffect::None, DropEffect::Copy, DropEffect::Move, DropEffect::Link].map(|effect| {
            cx.update(|cx| {
                cx.set_global(Drops {
                    answers: DropAnswers::default(),
                    effect,
                });
                action(cx)
            })
        });
        assert_eq!(
            actions,
            [
                None,
                Some(DropAction::Copy),
                Some(DropAction::Move),
                Some(DropAction::Link)
            ]
        );
    }
}
