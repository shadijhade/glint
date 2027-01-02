//! Dialogs: one file each, all built the way [`timeline`] is. Read that file first.
//!
//! 1. A model entity holds the data and its state (loading, failed, ready), and calls glint-core through
//!    `core_bridge::call`, so the UI thread never waits. A model other views share is kept in a global.
//! 2. A view renders the model with kit controls, theme tokens and `t!`, mirrored for right to left, with an
//!    accessibility role and name on everything that has meaning.
//! 3. `open(window, cx)` shows the view in the window's dialog layer with [`show`].
//! 4. A headless test opens it with fake data from a `Source` the model takes, so no test touches the real core.
//! 5. An action (`ShowRecentChanges`), and where it makes sense a button, opens it; the workspace handles the action.

use crate::components::moved::{LINE, Moves, edges};
use crate::kit::breaks_at_folders;
use crate::kit::prelude::*;
use crate::{i18n, theme};
use glint_model::num::nearest_f32;
use std::path::Path;

pub mod action_run;
pub mod batch_rename;
pub mod check_sums;
pub mod cleanup;
pub mod comment;
pub mod compare_files;
pub mod folder_icon;
pub mod history;
pub mod marks_export;
pub mod marks_import;
pub mod media_tools;
pub mod password;
pub mod plugin;
pub mod remote;
pub mod shortcuts;
pub mod submit_theme;
pub mod tags;
pub mod timeline;
pub mod versions;
pub mod xray;

/// Makes F5 in `window` run `refresh` on `view` for as long as the view lives: in a dialog with a Refresh button the key
/// does what the button does. The dialog layer sits outside the workspace, so the window's own F5 never reaches a dialog;
/// and no focus has to be inside the view, as with the dialog's own buttons.
pub fn refresh_on_f5<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    refresh: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    let (view, of) = (cx.weak_entity(), window.window_handle());
    let keys = cx.intercept_keystrokes(move |event, window, cx| {
        let modifiers = event.keystroke.modifiers;
        // The keys of every window come by here.
        if event.keystroke.key != "f5" || modifiers.modified() || window.window_handle() != of {
            return;
        }
        cx.stop_propagation();
        view.update(cx, |this, cx| refresh(this, window, cx)).ok();
    });
    // Alive as long as the view: released with it.
    cx.on_release(move |_, _| drop(keys)).detach();
}

/// What Enter does in a dialog: its main button's action, kept per dialog view.
type MainAction = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// The main actions of the dialogs on screen, by their view's id. A dialog declares its own while it renders
/// ([`main_action`]); the dialog layer's Enter ([`show`]) runs the one of its view.
#[derive(Default)]
struct MainActions(std::collections::HashMap<EntityId, MainAction>);

impl Global for MainActions {}

/// Declares what Enter does in the dialog `cx` renders: the same as its main button (the one at the footer's end),
/// `enabled` while that button can be pressed. Call it in `render`, next to the button, with the same closure the
/// button's click runs, so Enter and the click can't drift apart. Enter in a text box belongs to the box (the
/// dialog listens to its `PressEnter` itself); Enter on a button presses that button.
pub fn main_action<V: 'static>(
    cx: &mut Context<V>,
    enabled: bool,
    run: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    let id = cx.entity_id();
    if !enabled {
        cx.default_global::<MainActions>().0.remove(&id);
        return;
    }
    let view = cx.weak_entity();
    let action: MainAction = std::rc::Rc::new(move |window, cx| {
        if let Some(view) = view.upgrade() {
            view.update(cx, |this, cx| run(this, window, cx));
        }
    });
    cx.default_global::<MainActions>().0.insert(id, action);
}

/// Says the dialog `cx` renders has no main action now (a render calls it first, then [`main_action`] for the state
/// that has one), so what an earlier state declared doesn't stay.
pub fn no_main<V: 'static>(cx: &mut Context<V>) {
    let id = cx.entity_id();
    cx.default_global::<MainActions>().0.remove(&id);
}

/// Runs the main action of the dialog `view`, if it has one that can be pressed now. Whether it did.
pub fn run_main(view: EntityId, window: &mut Window, cx: &mut App) -> bool {
    let action = cx.default_global::<MainActions>().0.get(&view).cloned();
    match action {
        Some(action) => {
            action(window, cx);
            true
        }
        None => false,
    }
}

/// Whether the keyboard is in a text box: Enter there belongs to the box (and the dialog's own listener of it). The
/// text boxes' key context is gpui-base's "Input", and `contains` matches a whole name, never part of one.
pub(crate) fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains("Input"))
}

/// Whether the keyboard is on a button: Enter there presses that button, a dialog's Cancel among them. gpui-base's
/// buttons and links have the key context "Button", and nothing lies deeper.
fn on_a_button(window: &Window) -> bool {
    window
        .context_stack()
        .last()
        .is_some_and(|context| context.contains("Button"))
}

/// What the dialog layer knows the dialogs on screen by, by their view's id.
#[derive(Default)]
struct Layers(std::collections::HashMap<EntityId, usize>);

impl Global for Layers {}

/// Closes the dialog of `view`, also while another lies over it: what took a while has ended, and by then the newest
/// dialog can be another one. A dialog's own buttons, which nothing lies over, close the newest.
pub fn close(view: EntityId, window: &mut Window, cx: &mut App) {
    if let Some(layer) = cx.default_global::<Layers>().0.get(&view).copied() {
        window.close_dialog_by_id(layer, cx);
    }
}

/// Whether the dialog of `view` is open and no other lies over it.
fn is_newest(view: EntityId, window: &mut Window, cx: &mut App) -> bool {
    let layer = cx.default_global::<Layers>().0.get(&view).copied();
    layer.is_some() && window.newest_dialog(cx) == layer
}

/// Marks that what the window is told to do just now came from a dialog that was over it.
struct HandedOver;

impl Global for HandedOver {}

/// What gives the keyboard of a window to what is under its dialogs.
type GivesBack = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// [`GivesBack`] of the windows that have one.
#[derive(Default)]
struct Under(std::collections::HashMap<WindowId, GivesBack>);

impl Global for Under {}

/// Has `give_back` give the keyboard of `window` to what is under its dialogs, where what had it before them is gone by the
/// time they close.
pub fn gives_back(window: &Window, cx: &mut App, give_back: impl Fn(&mut Window, &mut App) + 'static) {
    let open: Vec<WindowId> = cx.windows().iter().map(AnyWindowHandle::window_id).collect();
    let under = &mut cx.default_global::<Under>().0;
    under.retain(|id, _| open.contains(id));
    under.insert(window.window_handle().window_id(), std::rc::Rc::new(give_back));
}

/// Has the window do `action` once its dialogs have closed. The keyboard is where it was before them. Where that is gone, as
/// the menu is that they were opened from, or the box that a path or a name is typed in, the window would hear of nothing
/// that is said there: what is under the dialogs takes the keyboard then.
pub fn dispatch(action: Box<dyn Action>, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let under = cx.try_global::<Under>().and_then(|under| under.0.get(&id).cloned());
    if let Some(give_back) = under.filter(|_| !window.is_action_available(&*action, cx)) {
        give_back(window, cx);
    }
    window.dispatch_action(action, cx);
}

/// Closes all that is over the window and has the window itself do `action`: from inside a dialog it wouldn't hear of it.
pub fn hand_over(action: Box<dyn Action>, window: &mut Window, cx: &mut App) {
    window.close_all_dialogs(cx);
    cx.set_global(HandedOver);
    dispatch(action, window, cx);
    // The window has done it by then.
    cx.defer(|cx| {
        if cx.has_global::<HandedOver>() {
            cx.remove_global::<HandedOver>();
        }
    });
}

/// Whether what the window does just now came from a dialog ([`hand_over`]): what somebody asks for there is opened, and
/// never closed because it is open.
#[must_use]
pub fn was_handed_over(cx: &App) -> bool {
    cx.has_global::<HandedOver>()
}

/// Shows `view` in the window's dialog layer, titled `title`, `width` wide.
///
/// Every dialog shows the same way: it opens with the dialog layer's quiet pop and leaves with a fade, Escape
/// closes it, it is never taller than the window (its body scrolls), and Enter, when the keyboard isn't in a text
/// box or on another button, does what its main button does ([`main_action`]).
///
/// gpui-component keeps the dialog's builder and calls it again when the dialog layer rebuilds, so the
/// view is created once, before this call, and the builder only clones its handle.
pub fn show<V: Render>(window: &mut Window, cx: &mut App, title: SharedString, width: Pixels, view: Entity<V>) {
    show_unless(window, cx, title, width, view, |_| false);
}

/// [`show`] for a view that is the whole dialog, from edge to edge, and says itself what it is: Settings, whose list of
/// pages goes up to the dialog's corners. The dialog's close button lies over its top end corner.
pub fn show_whole<V: Render>(window: &mut Window, cx: &mut App, width: Pixels, view: Entity<V>) {
    show_with(window, cx, view, Around::view_alone(move |_, _| width));
}

/// [`show_whole`] for a view that is dragged by its top and pulled by its edges: Settings, beside which one sees what they
/// change. What is behind it is dimmed until then.
pub(crate) fn show_moving<V: Moves>(window: &mut Window, cx: &mut App, view: Entity<V>) {
    let (wide, moves, pulled) = (view.clone(), view.clone(), view.clone());
    let around = Around {
        over: Some(Box::new(move |_, cx| pulled.update(cx, |_, cx| edges(cx)))),
        moved: Some(Box::new(move |window, cx| moves.read(cx).moved_by(window, cx))),
        ..Around::view_alone(move |window, cx| wide.read(cx).size(window, cx).width + LINE * 2.)
    };
    show_with(window, cx, view, around);
}

/// [`show`] for a dialog about one item of the pane the keyboard is in: it opens out of that item's row or tile
/// (`Dialog::opens_from`, as Quick Look does), and plainly when the item isn't on screen.
pub fn show_out_of<V: Render>(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    width: Pixels,
    view: Entity<V>,
    path: String,
) {
    let mut around = Around::titled(title, width, |_| false);
    around.opens_from = Some(path);
    show_with(window, cx, view, around);
}

/// [`show`] for a dialog that can't be left while `busy` says so (a run under way): Escape, the close button and
/// the backdrop do nothing then.
pub fn show_unless<V: Render>(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    width: Pixels,
    view: Entity<V>,
    busy: impl Fn(&App) -> bool + 'static,
) {
    show_with(window, cx, view, Around::titled(title, width, busy));
}

/// A view whose dialog changes with it.
pub trait Live: Render {
    /// What stands at the dialog's top.
    fn head(&self, cx: &App) -> AnyElement;

    /// How wide the dialog is.
    fn width(&self, cx: &App) -> Pixels;

    /// Escape, the close button or a press beside the dialog. Whether it closes.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool;

    /// What lies over all of the dialog, and past its edges where it is placed there.
    fn over(&mut self, _: &mut Window, _: &mut Context<Self>) -> Vec<AnyElement> {
        Vec::new()
    }
}

/// [`show`] for a view whose title and width aren't the same for as long as it is open, or that has something to do
/// before it closes.
pub fn show_live<V: Live>(window: &mut Window, cx: &mut App, view: Entity<V>) {
    let (head, width, left, over) = (view.clone(), view.clone(), view.clone(), view.clone());
    let around = Around {
        title: Some(Box::new(move |cx| head.read(cx).head(cx))),
        width: Box::new(move |_, cx| width.read(cx).width(cx)),
        leave: std::rc::Rc::new(move |window, cx| left.update(cx, |view, cx| view.leave(window, cx))),
        over: Some(Box::new(move |window, cx| {
            over.update(cx, |view, cx| view.over(window, cx))
        })),
        opens_from: None,
        moved: None,
    };
    show_with(window, cx, view, around);
}

/// Something about a dialog that can be another at each frame.
type Now<T> = Box<dyn Fn(&App) -> T>;

/// What lies over all of a dialog ([`Live::over`]).
type Over = Box<dyn Fn(&mut Window, &mut App) -> Vec<AnyElement>>;

/// How wide a dialog is.
type Width = Box<dyn Fn(&Window, &App) -> Pixels>;

/// How far a dialog was moved from where it is by itself, if it was.
type MovedBy = Box<dyn Fn(&Window, &App) -> Option<Point<Pixels>>>;

/// What a person's wish to leave a dialog comes to. Whether it closes.
type Leaving = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> bool>;

/// What a dialog is beside its view. It is asked for at each frame, as the dialog is made anew then.
struct Around {
    /// What stands at its top. Without it the view is the whole dialog, from edge to edge.
    title: Option<Now<AnyElement>>,
    width: Width,
    leave: Leaving,
    over: Option<Over>,
    /// The path of the item it opens out of.
    opens_from: Option<String>,
    /// It can be dragged, and is so far from where it was.
    moved: Option<MovedBy>,
}

impl Around {
    fn titled(title: SharedString, width: Pixels, busy: impl Fn(&App) -> bool + 'static) -> Self {
        Self {
            title: Some(Box::new(move |_| title.clone().into_any_element())),
            leave: std::rc::Rc::new(move |_, cx| !busy(cx)),
            ..Self::view_alone(move |_, _| width)
        }
    }

    fn view_alone(width: impl Fn(&Window, &App) -> Pixels + 'static) -> Self {
        Self {
            title: None,
            width: Box::new(width),
            leave: std::rc::Rc::new(|_, _| true),
            over: None,
            opens_from: None,
            moved: None,
        }
    }
}

/// What the others share.
fn show_with<V: Render>(window: &mut Window, cx: &mut App, view: Entity<V>, around: Around) {
    let id = view.entity_id();
    // The entries go with the view, so a closed dialog leaves nothing behind.
    cx.observe_release(&view, move |_, cx| {
        cx.default_global::<MainActions>().0.remove(&id);
        cx.default_global::<Layers>().0.remove(&id);
    })
    .detach();
    window.open_dialog(cx, move |dialog, window, cx| {
        // Out of the row or tile of the item it is about, when that is on screen.
        let spot = around.opens_from.as_deref().and_then(|path| {
            let explorer = crate::explorer::try_explorer(cx)?;
            let pane = explorer.read(cx).active_pane();
            crate::stage::spot_of(pane, Path::new(path), window, cx)
        });
        let dialog = match spot {
            Some(spot) => dialog.opens_from(spot),
            None => dialog,
        };
        // Enter in a text box belongs to the box (the dialog listens to its PressEnter), and on a button to the
        // button; anywhere else in the dialog it is the main button. Returning false keeps the dialog open: the main
        // action closes it itself.
        let dialog = match &around.title {
            Some(title) => dialog.title(title(cx)),
            None => dialog.p_0(),
        };
        let dialog = match &around.over {
            Some(over) => dialog.over(over(window, cx)),
            None => dialog,
        };
        let dialog = match &around.moved {
            Some(moved) => {
                let by = moved(window, cx);
                // Whoever moves it wants to see what is behind it.
                let dark = usize::from(by.is_none());
                let share = nearest_f32(dark) + settling(("dialog-dims", id), dark, true, window, cx);
                dialog.moved_by(by.unwrap_or_default()).dims_by(share)
            }
            None => dialog,
        };
        let leave = around.leave.clone();
        dialog
            .right_to_left(i18n::is_rtl())
            .w((around.width)(window, cx))
            .on_cancel(move |_, window, cx| leave(window, cx))
            .on_ok(move |_, window, cx| {
                // The key goes on to the button the keyboard is on, and also where there is no main action.
                if !typing(window) && (on_a_button(window) || !run_main(id, window, cx)) {
                    cx.propagate();
                }
                false
            })
            .child(view.clone())
    });
    if let Some(layer) = window.newest_dialog(cx) {
        cx.default_global::<Layers>().0.insert(id, layer);
    }
}

/// A dialog's Cancel: the quiet button before its main one, which closes it as Escape does.
#[must_use]
pub fn cancel_button(id: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .label(crate::t!("Cancel"))
        .on_click(|_, window, cx| window.close_dialog(cx))
}

/// A dialog's last line: `buttons` at its end, the main one last.
pub fn last_line(buttons: impl IntoIterator<Item = Button>) -> Div {
    row_start().pack_end().gap(space(2.)).pt(space(1.)).children(buttons)
}

/// Something in small print.
pub(crate) fn hint(words: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .text_start()
        .text_color(t.muted_foreground)
        .child(words)
}

/// A box after its `label`, and `more` about it under that.
pub(crate) fn field(
    label: SharedString,
    text: &Entity<InputState>,
    more: Option<AnyElement>,
    t: &theme::Tokens,
) -> Div {
    let name = row_start()
        .w(space(25.))
        .h(space(6.))
        .flex_none()
        .text_color(t.muted_foreground)
        .child(label.clone());
    let text = col()
        .flex_1()
        .min_w_0()
        .gap(space(1.))
        .child(Input::new(text).small().aria_label(label))
        .children(more);
    row_start().items_start().gap(space(3.)).child(name).child(text)
}

/// What kind of question [`confirm`] or [`choose`] asks, which decides how its main button is drawn and whether Enter
/// presses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    /// A plain question: the main button is the primary one, and Enter presses it as a click does, unless the keyboard
    /// is on another button.
    Plain,
    /// A question before something that can't be taken back: the main button is a danger button, and only a
    /// deliberate click presses it (Enter does nothing there; it presses another button that the keyboard is on, and
    /// Escape still cancels).
    Danger,
}

/// A button of a question ([`choose`]).
#[derive(Clone)]
pub struct Choice {
    id: &'static str,
    label: SharedString,
    run: MainAction,
}

impl Choice {
    /// The button `id`, which says `label` and does `run` once the dialog is closed.
    pub fn new(id: &'static str, label: SharedString, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let run = std::rc::Rc::new(run);
        Self { id, label, run }
    }

    /// The button `id`, which says `label` and only closes the dialog, as Escape does.
    #[must_use]
    pub fn leave(id: &'static str, label: SharedString) -> Self {
        Self::new(id, label, |_, _| {})
    }

    fn take(&self, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        (self.run)(window, cx);
    }

    fn button(&self) -> Button {
        let choice = self.clone();
        Button::new(self.id)
            .label(self.label.clone())
            .on_click(move |_, window, cx| choice.take(window, cx))
    }
}

/// Asks before something that can't be taken back (deleting for good, emptying the Recycle Bin): `title`,
/// `message`, Cancel and `ok`, drawn and pressed as `question` says. `on_ok` runs after the dialog closes.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    message: SharedString,
    ok: SharedString,
    question: Question,
    on_ok: impl Fn(&mut Window, &mut App) + 'static,
) {
    let cancel = Choice::leave("confirm-cancel", crate::t!("Cancel"));
    let ok = Choice::new("confirm-ok", ok, on_ok);
    choose(window, cx, title, message, vec![cancel], ok, question);
}

/// Asks what to do: `title`, `message`, a button for each of `others`, and `main`, drawn and pressed as `question`
/// says.
pub fn choose(
    window: &mut Window,
    cx: &mut App,
    title: SharedString,
    message: SharedString,
    others: Vec<Choice>,
    main: Choice,
    question: Question,
) {
    let on_danger = cx.focus_handle();
    window.open_dialog(cx, move |dialog, _window, _cx| {
        let on_enter = main.clone();
        let main_button = match question {
            Question::Plain => main.button().primary(),
            Question::Danger => main.button().danger().track_focus(&on_danger),
        };
        let on_danger = on_danger.clone();
        dialog
            .title(title.clone())
            .right_to_left(i18n::is_rtl())
            .w(px(440.))
            .centered()
            // Enter is the button the keyboard is on, else the main one, unless that one destroys something that can't
            // be taken back: then only a deliberate click does it, and Enter does nothing there or beside the buttons
            // (Escape still cancels).
            .on_ok(move |_, window, cx| {
                match question {
                    Question::Plain if on_a_button(window) => cx.propagate(),
                    Question::Plain => on_enter.take(window, cx),
                    Question::Danger if on_a_button(window) && !on_danger.is_focused(window) => cx.propagate(),
                    Question::Danger => {}
                }
                false
            })
            .child(
                div()
                    .id("confirm")
                    .role(Role::Group)
                    .aria_label(title.clone())
                    .aria_description(message.clone())
                    .test_support()
                    .text_start()
                    .child(breaks_at_folders(message.clone())),
            )
            .footer(
                DialogFooter::new()
                    .when(i18n::is_rtl(), Styled::flex_row_reverse)
                    .pack_end()
                    .children(others.iter().map(Choice::button))
                    .child(main_button),
            )
    });
}

/// Asks "Sure?" over what is on screen, for the tests of a dialog that closes while another lies over it.
#[cfg(test)]
pub(crate) fn interrupt(window: &mut Window, cx: &mut App) {
    let (title, message, ok) = ("Sure?".into(), "It goes.".into(), "Do it".into());
    confirm(window, cx, title, message, ok, Question::Plain, |_, _| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::OpenThemes;
    use crate::testing::{self, Host};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AccessibleAction, TestAppContext, VisualTestContext};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A dialog with a main action (counted), a body as tall as `rows` lines, and Cancel.
    struct Probe {
        main: Rc<Cell<usize>>,
        enabled: Rc<Cell<bool>>,
        rows: usize,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let counted = self.main.clone();
            main_action(cx, self.enabled.get(), move |_, _, _| counted.set(counted.get() + 1));
            col()
                .id("probe")
                .role(Role::Group)
                .aria_label("Probe")
                .test_support()
                .children((0..self.rows).map(|row| div().h(px(24.)).child(format!("row {row}"))))
                .child(last_line([cancel_button("probe-cancel")]))
        }
    }

    /// The window, how often the main action ran, whether it is enabled, and the dialog's view.
    type Opened = (VisualTestContext, Rc<Cell<usize>>, Rc<Cell<bool>>, Entity<Probe>);

    fn open(cx: &mut TestAppContext, rows: usize, enabled: bool) -> Opened {
        cx.update(testing::init);
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
        let (main, flag) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(enabled)));
        let view = {
            let (main, flag) = (main.clone(), flag.clone());
            visual.update(|window, cx| {
                let view = cx.new(|_| Probe {
                    main,
                    enabled: flag,
                    rows,
                });
                show(window, cx, "Probe".into(), px(400.), view.clone());
                view
            })
        };
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        (visual, main, flag, view)
    }

    /// The window under a dialog, which opens its gallery, and what it knew each time it was told to.
    struct Hears {
        focus: FocusHandle,
        handed: Rc<RefCell<Vec<(bool, bool)>>>,
    }

    impl Render for Hears {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let opens = cx.listener(|this, _: &OpenThemes, window, cx| {
                let told = (was_handed_over(cx), window.has_active_dialog(cx));
                this.handed.borrow_mut().push(told);
            });
            div().size_full().track_focus(&self.focus).on_action(opens)
        }
    }

    #[gpui_kit::test]
    fn what_a_dialog_has_the_window_do_is_heard_there(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let handed = Rc::<RefCell<Vec<(bool, bool)>>>::default();
        let (mut visual, view) = testing::open_window(cx, {
            let handed = handed.clone();
            |_, cx| {
                cx.new(|cx| Hears {
                    focus: cx.focus_handle(),
                    handed,
                })
            }
        });
        let opened = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                view.read(cx).focus.clone().focus(window, cx);
                let probe = cx.new(|_| Probe {
                    main: Rc::default(),
                    enabled: Rc::default(),
                    rows: 1,
                });
                show(window, cx, "Probe".into(), px(400.), probe);
            });
            testing::frames(visual);
        };
        opened(&mut visual);
        visual.update(|window, cx| hand_over(Box::new(OpenThemes), window, cx));
        testing::frames(&mut visual);
        assert_eq!(*handed.borrow(), [(true, false)], "the dialog is closed by then");
        assert!(!visual.update(|_, cx| was_handed_over(cx)), "that was for this once");
        visual.update(|window, cx| window.dispatch_action(Box::new(OpenThemes), cx));
        testing::frames(&mut visual);
        assert_eq!(handed.borrow().last(), Some(&(false, false)), "a key of the window's");
        // What is told to do something from inside a dialog, without this, is never heard.
        opened(&mut visual);
        visual.update(|window, cx| window.dispatch_action(Box::new(OpenThemes), cx));
        testing::frames(&mut visual);
        assert_eq!(handed.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn enter_runs_the_main_action_and_leaves_the_dialog_to_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, main, _, _) = open(cx, 3, true);
        visual.update(|window, cx| window.press("enter", cx));
        visual.run_until_parked();
        assert_eq!(main.get(), 1, "Enter did what the main button does");
        // The dialog stays until the action closes it.
        visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn enter_does_nothing_while_the_main_button_is_disabled(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, main, flag, view) = open(cx, 3, false);
        visual.update(|window, cx| window.press("enter", cx));
        assert_eq!(main.get(), 0);
        flag.set(true);
        visual.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
        });
        assert_eq!(main.get(), 1, "enabled again, Enter works");
    }

    /// The kit draws the button that closes a dialog; its name is Glint's, in the interface's language.
    #[gpui_kit::test]
    fn the_button_that_closes_it_is_named_in_the_interfaces_language(cx: &mut TestAppContext) {
        use glint_model::i18n::{Language, speaking};
        let _guard = testing::lock();
        let (mut visual, ..) = open(cx, 3, true);
        assert!(testing::has(&mut visual, "Close"));
        let named = speaking(Language::De, || {
            visual.update(|window, _| window.refresh());
            testing::has(&mut visual, "Schließen")
        });
        assert!(named);
    }

    #[gpui_kit::test]
    fn escape_closes_a_dialog(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, main, _, _) = open(cx, 3, true);
        visual.update(|window, cx| window.press("escape", cx));
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        assert_eq!(main.get(), 0, "Escape cancels: it doesn't do the main action");
    }

    #[gpui_kit::test]
    fn a_dialog_is_never_taller_than_the_window(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _, _, _) = open(cx, 200, true);
        let (surface, window_height) = visual.update(|window, _| {
            (
                window.find("surface").bounds().size.height,
                window.viewport_size().height,
            )
        });
        assert!(surface <= window_height, "{surface:?} fits in {window_height:?}");
    }

    #[gpui_kit::test]
    fn a_dialog_that_cannot_act_has_no_main_action(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _, flag, view) = open(cx, 3, true);
        let id = view.entity_id();
        visual.update(|_, cx| assert!(cx.default_global::<MainActions>().0.contains_key(&id)));
        flag.set(false);
        visual.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        visual.update(|_, cx| assert!(!cx.default_global::<MainActions>().0.contains_key(&id)));
    }

    /// Presses Tab until the element `id` has the keyboard.
    fn tab_to(visual: &mut VisualTestContext, id: &'static str) {
        let reached = (0..9).any(|_| {
            testing::press(visual, "tab");
            testing::by_id(visual, id).focused() == Some(true)
        });
        assert!(reached, "Tab reaches {id}");
    }

    #[gpui_kit::test]
    fn enter_on_a_dialogs_cancel_cancels_and_leaves_the_main_action_alone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, main, _, _) = open(cx, 3, true);
        tab_to(&mut visual, "probe-cancel");
        testing::press(&mut visual, "enter");
        assert_eq!(main.get(), 0, "the main action didn't run");
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn a_dialog_that_closes_late_closes_itself_and_not_the_one_over_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, main, _, view) = open(cx, 3, true);
        // While its work ran, a question came up over it.
        let ran = question(&mut visual, Question::Plain);
        visual.update(|window, cx| close(view.entity_id(), window, cx));
        testing::frames(&mut visual);
        assert!(!testing::has(&mut visual, "Probe"));
        assert!(testing::has(&mut visual, "Sure?"));
        // The keyboard is still the question's.
        testing::press(&mut visual, "enter");
        assert_eq!((ran.get(), main.get()), (1, 0));
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        // Told again to close, the dialog that is gone takes no other with it.
        question(&mut visual, Question::Plain);
        visual.update(|window, cx| close(view.entity_id(), window, cx));
        testing::frames(&mut visual);
        assert!(testing::has(&mut visual, "Sure?"));
    }

    fn ask(cx: &mut TestAppContext, asked: Question) -> (VisualTestContext, Rc<Cell<usize>>) {
        cx.update(testing::init);
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
        let ran = question(&mut visual, asked);
        (visual, ran)
    }

    /// Asks a question in the window, and gives how often its main button was pressed.
    fn question(visual: &mut VisualTestContext, question: Question) -> Rc<Cell<usize>> {
        let ran = Rc::new(Cell::new(0));
        let counted = ran.clone();
        visual.update(|window, cx| {
            confirm(
                window,
                cx,
                "Sure?".into(),
                "It goes.".into(),
                "Do it".into(),
                question,
                move |_, _| counted.set(counted.get() + 1),
            );
        });
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        ran
    }

    /// Issue #112.
    #[gpui_kit::test]
    fn a_question_is_in_the_middle_of_the_window(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = ask(cx, Question::Danger);
        let (middle, window) = visual.update(|window, _| {
            let surface = window.find("surface").bounds();
            (surface.center().y, window.viewport_size().height)
        });
        assert!((middle - window / 2.).abs() <= px(1.), "{middle:?} of {window:?}");
    }

    #[gpui_kit::test]
    fn enter_on_a_plain_questions_cancel_cancels(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, ran) = ask(cx, Question::Plain);
        tab_to(&mut visual, "confirm-cancel");
        testing::press(&mut visual, "enter");
        assert_eq!(ran.get(), 0, "the main button wasn't pressed");
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    /// A window with a button (its presses counted) as big as the question's Cancel, at the same place.
    struct Under {
        at: Bounds<Pixels>,
        pressed: Rc<Cell<usize>>,
    }

    impl Render for Under {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let pressed = self.pressed.clone();
            div().relative().size_full().child(
                div()
                    .id("under")
                    .role(Role::Button)
                    .aria_label("Under")
                    .test_support()
                    .absolute()
                    .left(self.at.left())
                    .top(self.at.top())
                    .w(self.at.size.width)
                    .h(self.at.size.height)
                    .on_click(move |_, _, _| pressed.set(pressed.get() + 1)),
            )
        }
    }

    #[gpui_kit::test]
    fn a_screen_readers_press_on_what_lies_under_a_dialog_presses_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let pressed = Rc::new(Cell::new(0));
        let counted = pressed.clone();
        let (mut visual, under) = testing::open_window(cx, |_, cx| {
            cx.new(|_| Under {
                at: Bounds::default(),
                pressed: counted,
            })
        });
        let ran = question(&mut visual, Question::Plain);
        let cancel = testing::bounds_of(&mut visual, "confirm-cancel");
        visual.update(|_, cx| {
            under.update(cx, |under, cx| {
                under.at = cancel;
                cx.notify();
            });
        });
        let button = testing::by_id(&mut visual, "under");
        assert_eq!(button.bounds(), cancel);
        visual.simulate_a11y_action(button.path(), AccessibleAction::Click);
        testing::frames(&mut visual);
        assert!(testing::has(&mut visual, "Sure?"), "Cancel wasn't pressed in its place");
        assert_eq!((pressed.get(), ran.get()), (0, 0));
        // With nothing over it, the button is pressed.
        testing::press(&mut visual, "escape");
        testing::frames(&mut visual);
        visual.simulate_a11y_action(button.path(), AccessibleAction::Click);
        assert_eq!((pressed.get(), ran.get()), (1, 0));
    }

    /// A row of which only the top is in sight, and what stands under its list, each with its presses counted.
    #[derive(Default)]
    struct HalfInSight {
        row: Rc<Cell<usize>>,
        below: Rc<Cell<usize>>,
    }

    impl Render for HalfInSight {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let part = |id, name, height, pressed: &Rc<Cell<usize>>| {
                let pressed = pressed.clone();
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(name)
                    .test_support()
                    .h(px(height))
                    .flex_none()
                    .on_click(move |_, _, _| pressed.set(pressed.get() + 1))
            };
            let list = div().h(px(40.)).flex_none().overflow_hidden();
            let list = list.child(part("row", "Row", 100., &self.row));
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(list)
                .child(part("below", "Below", 100., &self.below))
        }
    }

    #[gpui_kit::test]
    fn a_screen_readers_press_goes_to_the_part_of_a_row_that_is_in_sight(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let view = HalfInSight::default();
        let (row, below) = (view.row.clone(), view.below.clone());
        let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| view)).0;
        let half = testing::by_id(&mut visual, "row");
        visual.simulate_a11y_action(half.path(), AccessibleAction::Click);
        assert_eq!((row.get(), below.get()), (1, 0));
    }

    #[gpui_kit::test]
    fn enter_confirms_a_plain_question(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, ran) = ask(cx, Question::Plain);
        visual.update(|window, cx| window.press("enter", cx));
        visual.run_until_parked();
        assert_eq!(ran.get(), 1);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn enter_never_confirms_a_danger_question_but_escape_cancels(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, ran) = ask(cx, Question::Danger);
        visual.update(|window, cx| window.press("enter", cx));
        visual.run_until_parked();
        assert_eq!(ran.get(), 0, "Enter ran nothing");
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "and left it open"));
        visual.update(|window, cx| window.press("escape", cx));
        visual.run_until_parked();
        assert_eq!(ran.get(), 0);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn enter_presses_a_danger_questions_cancel_and_not_its_main_button(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, ran) = ask(cx, Question::Danger);
        let goes_to = |visual: &mut VisualTestContext, id: &'static str| {
            let reached = (0..10).any(|_| {
                testing::press(visual, "tab");
                testing::by_id(visual, id).focused() == Some(true)
            });
            assert!(reached, "Tab reaches {id}");
        };
        goes_to(&mut visual, "confirm-ok");
        testing::press(&mut visual, "enter");
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the red button leaves it open"));
        goes_to(&mut visual, "confirm-cancel");
        testing::press(&mut visual, "enter");
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        assert_eq!(ran.get(), 0);
    }
}
