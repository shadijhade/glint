//! Tests of the sidebar that opens on hover, in the window.

use super::{CLOSES_AFTER, Drawn, OPENS_AFTER};
use crate::actions;
use crate::components::settings::tests::{self as settings, Fake};
use crate::components::shown::shown_in;
use crate::components::{hop, preview};
use crate::dialogs;
use crate::drops;
use crate::explorer;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, DropAnswers, DropEvent};
use crate::state;
use crate::testing::{self, bounds_of};
use crate::theme::{self, Looks};
use crate::workspace::pane_tests::open_workspace;
use crate::workspace::{SIDEBAR_START, Workspace};
use glint_model::location::{Location, Place};
use glint_model::store::FontSize;
use glint_model::style::{SheetShape, SidebarAt, TabsAt};
use gpui_kit::test::{TestEventExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How wide the strip is.
const STRIP: Pixels = px(48.);
/// Longer than anything here waits.
const LONG: Duration = Duration::from_secs(1);

/// A window on one folder, whose sidebar opens on hover.
struct World {
    visual: VisualTestContext,
    workspace: Entity<Workspace>,
}

impl World {
    /// The window as it is, with nothing chosen.
    fn usual(cx: &mut TestAppContext) -> Self {
        let (visual, workspace) = open_workspace(cx);
        World { visual, workspace }
    }

    fn new(cx: &mut TestAppContext) -> Self {
        Self::mirrored(cx, false, SidebarAt::Start)
    }

    fn mirrored(cx: &mut TestAppContext, rtl: bool, side: SidebarAt) -> Self {
        let mut world = Self::usual(cx);
        testing::set_rtl(rtl);
        world.set(|s| {
            s.rail.opens_on_hover = true;
            s.style.sidebar = side;
        });
        world
    }

    fn set(&mut self, f: impl FnOnce(&mut glint_model::store::Settings)) {
        self.visual.update(|_, cx| state::update(cx, f));
        self.rest(Duration::ZERO);
    }

    /// Lets `time` go by, and draws what is there then.
    fn rest(&mut self, time: Duration) {
        self.visual.run_until_parked();
        self.visual.executor().advance_clock(time);
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    fn drawn(&self) -> Option<Drawn> {
        self.workspace
            .read_with(&self.visual, |workspace, _| workspace.slim_now())
    }

    /// How wide the sidebar is now.
    fn wide(&self) -> Pixels {
        self.drawn().expect("a sidebar that opens on hover").now
    }

    /// The point `x` from the sidebar's side of the window, half way down.
    fn across(&mut self, x: f32) -> Point<Pixels> {
        self.visual.update(|window, cx| {
            let room = window.viewport_size();
            let x = if Workspace::rail_is_right(cx) {
                room.width - px(x)
            } else {
                px(x)
            };
            point(x, room.height * 0.5)
        })
    }

    /// Moves the pointer there, with `button` held.
    fn moves(&mut self, x: f32, button: Option<MouseButton>) {
        let at = self.across(x);
        self.visual.update(|window, cx| window.pointer_move(at, button, cx));
    }

    /// The pointer comes to the sidebar, which opens.
    fn opens(&mut self) {
        self.moves(20., None);
        self.rest(OPENS_AFTER);
        assert_eq!(self.wide(), SIDEBAR_START);
    }

    /// Moves the pointer to the files, and waits until the sidebar would have closed.
    fn leaves(&mut self) {
        self.moves(600., None);
        self.rest(CLOSES_AFTER);
    }

    /// Whether the keyboard is in the sidebar.
    fn is_keyed(&mut self) -> bool {
        let workspace = self.workspace.clone();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            workspace.read(cx).slim_has_keyboard(window)
        })
    }

    /// Whether the files have the keyboard.
    fn files_are_keyed(&mut self) -> bool {
        let workspace = self.workspace.clone();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            workspace.read(cx).view_focused(0, shown_in(0, cx), window, cx)
        })
    }

    /// Goes on with Tab until the keyboard is in the sidebar.
    fn tabs_into_it(&mut self) {
        let came = (0..100).any(|_| {
            testing::press(&mut self.visual, "tab");
            self.is_keyed()
        });
        assert!(came, "Tab goes through the sidebar");
    }

    /// Where the bin is in the sidebar, a place that every PC has.
    fn bin(&mut self) -> Bounds<Pixels> {
        let bin = testing::element(&mut self.visual, "Recycle Bin");
        bin.expect("the bin is in the sidebar").bounds()
    }

    /// Clicks the bin.
    fn clicks_the_bin(&mut self) {
        let bin = self.bin().center();
        testing::press_at(&mut self.visual, bin, 1);
        assert_eq!(self.place_shown(), Location::Place(Place::RecycleBin));
    }

    /// What the files are of.
    fn place_shown(&self) -> Location {
        self.visual
            .read(|cx| explorer::explorer(cx).read(cx).current_location().clone())
    }
}

#[gpui_kit::test]
fn the_sidebar_stays_as_it_is_until_a_person_asks_for_this(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::usual(cx);
    w.moves(20., None);
    w.rest(LONG);
    assert_eq!(w.drawn(), None);
    assert_eq!(bounds_of(&mut w.visual, "sidebar").size.width, SIDEBAR_START);
    assert_eq!(bounds_of(&mut w.visual, "content").left(), SIDEBAR_START);
    // Switched on it is a strip at once, with the pointer elsewhere, and switched off it is as it was.
    w.moves(600., None);
    w.set(|s| s.rail.opens_on_hover = true);
    assert_eq!((w.wide(), bounds_of(&mut w.visual, "content").left()), (STRIP, STRIP));
    w.set(|s| s.rail.opens_on_hover = false);
    assert_eq!(w.drawn(), None);
    assert_eq!(bounds_of(&mut w.visual, "content").left(), SIDEBAR_START);
}

/// [#210](https://github.com/shadijhade/glint/issues/210)
#[gpui_kit::test]
fn a_key_makes_the_sidebar_a_strip_and_whole_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::usual(cx);
    w.moves(600., None);
    testing::press(&mut w.visual, "alt-s");
    w.rest(Duration::ZERO);
    assert_eq!((w.wide(), bounds_of(&mut w.visual, "content").left()), (STRIP, STRIP));
    testing::press(&mut w.visual, "alt-s");
    w.rest(Duration::ZERO);
    assert_eq!(w.drawn(), None);
    assert_eq!(bounds_of(&mut w.visual, "content").left(), SIDEBAR_START);
    // The keyboard in it doesn't hold it open: that goes on with the files.
    w.clicks_the_bin();
    w.moves(600., None);
    testing::press(&mut w.visual, "alt-s");
    w.rest(LONG);
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

#[gpui_kit::test]
fn it_opens_over_the_files_while_the_pointer_is_on_it_and_nothing_of_them_moves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (rtl, side) in [
        (false, SidebarAt::Start),
        (false, SidebarAt::End),
        (true, SidebarAt::Start),
        (true, SidebarAt::End),
    ] {
        let mut w = World::mirrored(cx, rtl, side);
        let files = |w: &mut World| {
            let list = bounds_of(&mut w.visual, "file-list-header");
            [
                bounds_of(&mut w.visual, "content"),
                bounds_of(&mut w.visual, "dock"),
                list,
            ]
        };
        let room = w.visual.update(|window, _| window.viewport_size());
        let before = files(&mut w);
        assert_eq!(
            before[0].size.width,
            room.width - STRIP,
            "they have all the room but the strip's"
        );
        let is_right = rtl != (side == SidebarAt::End);
        assert_eq!(
            if is_right {
                room.width - before[0].right()
            } else {
                before[0].left()
            },
            STRIP
        );
        let place = w.bin();

        w.opens();
        assert_eq!(files(&mut w), before, "{rtl} {side:?}");
        assert_eq!(w.bin().top(), place.top());
        // On what it has uncovered it stays open.
        w.moves(f32::from(SIDEBAR_START) - 10., None);
        w.rest(LONG);
        assert_eq!(w.wide(), SIDEBAR_START);
        w.leaves();
        assert_eq!((w.wide(), files(&mut w)), (STRIP, before));
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_pointer_that_only_crosses_it_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    let half = |time: Duration| time / 2;
    w.moves(20., None);
    w.rest(half(OPENS_AFTER));
    w.moves(600., None);
    w.rest(LONG);
    assert_eq!(w.wide(), STRIP, "it was on its way to something else");
    w.opens();
    w.moves(600., None);
    w.rest(half(CLOSES_AFTER));
    assert_eq!(w.wide(), SIDEBAR_START, "it may come back");
    w.moves(100., None);
    w.rest(LONG);
    assert_eq!(w.wide(), SIDEBAR_START);
}

/// Windows is asked at each frame whether the pointer is on the window at all: no move says that it left.
#[gpui_kit::test]
fn a_pointer_that_leaves_the_window_from_it_leaves_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.opens();
    // The windows of the tests are never under the pointer, for Windows.
    w.workspace.update(&mut w.visual, |workspace, cx| {
        workspace.slim.was.pointed_at = true;
        cx.notify();
    });
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), SIDEBAR_START);
    w.rest(CLOSES_AFTER);
    assert_eq!(w.wide(), STRIP);
}

/// What a press began goes on wherever the pointer is: a selection by a rectangle, or the scrollbar at the sidebar's edge.
#[gpui_kit::test]
fn a_button_held_changes_nothing_until_it_is_let_go_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.moves(20., Some(MouseButton::Left));
    w.rest(LONG);
    assert_eq!(w.wide(), STRIP);
    w.opens();
    w.moves(600., Some(MouseButton::Left));
    w.rest(LONG);
    assert_eq!(w.wide(), SIDEBAR_START);
    w.leaves();
    assert_eq!(w.wide(), STRIP);
}

#[gpui_kit::test]
fn a_click_in_it_leaves_the_keyboard_with_the_files_once_it_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.opens();
    w.clicks_the_bin();
    assert!(w.is_keyed(), "the keys go on from the place that was clicked");
    w.leaves();
    assert_eq!(w.wide(), STRIP);
    assert!(!w.is_keyed() && w.files_are_keyed());
}

#[gpui_kit::test]
fn the_keyboard_opens_it_and_escape_goes_back_to_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.moves(600., None);
    w.tabs_into_it();
    assert_eq!(w.wide(), SIDEBAR_START, "at once: a key is no accident");
    // The pointer is on the files the whole time, and moves there.
    w.moves(700., None);
    w.rest(LONG);
    assert_eq!(w.wide(), SIDEBAR_START);
    assert!(
        !testing::passes_on(&mut w.visual, "escape"),
        "the window isn't minimized"
    );
    w.rest(CLOSES_AFTER);
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

#[gpui_kit::test]
fn a_pointer_that_leaves_it_closes_it_with_the_keyboard_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.opens();
    w.clicks_the_bin();
    testing::press(&mut w.visual, "down");
    w.rest(LONG);
    assert_eq!(w.wide(), SIDEBAR_START);
    w.leaves();
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

#[gpui_kit::test]
fn nothing_moves_under_a_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.opens();
    let bin = w.bin().center();
    w.visual
        .simulate_mouse_down(bin, MouseButton::Right, Modifiers::default());
    w.visual
        .simulate_mouse_up(bin, MouseButton::Right, Modifiers::default());
    testing::settle(&mut w.visual, "the place's menu", |visual| {
        testing::has(visual, "Open in new tab")
    });
    w.moves(600., None);
    w.rest(LONG);
    assert_eq!(w.wide(), SIDEBAR_START);
    testing::press(&mut w.visual, "escape");
    w.rest(LONG);
    w.leaves();
    assert_eq!(w.wide(), STRIP);
    // And a menu of the files that reaches over the strip opens nothing.
    w.visual.update(|window, cx| {
        w.workspace
            .update(cx, |workspace, cx| workspace.focus_files(window, cx));
    });
    testing::press(&mut w.visual, "menu");
    testing::settle(&mut w.visual, "the folder's menu", |visual| {
        testing::has(visual, "Paste")
    });
    w.moves(20., None);
    w.rest(LONG);
    assert_eq!(w.wide(), STRIP);
}

/// A dialog closes it, and gives the keyboard back to what had it: a place that was clicked. Nobody asked for the sidebar.
#[gpui_kit::test]
fn a_dialog_closes_it_and_doesnt_bring_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.opens();
    w.clicks_the_bin();
    w.visual.update(dialogs::shortcuts::open);
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), STRIP, "at once");
    // The pointer comes to where the sidebar was, which is under the dialog.
    w.moves(200., None);
    w.rest(LONG);
    testing::press(&mut w.visual, "escape");
    w.rest(LONG);
    assert!(!w.visual.update(WindowExt::has_active_dialog));
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

#[gpui_kit::test]
fn the_keyboard_that_was_in_it_is_there_again_after_a_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.moves(600., None);
    w.tabs_into_it();
    w.visual.update(dialogs::shortcuts::open);
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), STRIP);
    testing::press(&mut w.visual, "escape");
    w.rest(LONG);
    assert!(w.is_keyed());
    assert_eq!(w.wide(), SIDEBAR_START);
}

/// Files can be dragged to any place: the strip opens under them, and what they are over there is the place.
#[gpui_kit::test]
fn files_dragged_to_the_strip_open_it_and_are_over_its_places(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    let place = w.bin();
    let answers = DropAnswers::default();
    let over = |w: &mut World, x: f32, answers: &DropAnswers| {
        let (x, y) = (f32::from(w.across(x).x), f32::from(place.center().y));
        w.visual
            .update(|window, cx| drops::dispatch(DropEvent::Over { x, y }, answers, window, cx));
        let answer = answers.get();
        w.rest(Duration::ZERO);
        answer
    };
    let paths = vec![PathBuf::from("D:\\a.txt")];
    let enter = DropEvent::Enter {
        paths,
        x: 600.,
        y: 300.,
    };
    w.visual
        .update(|window, cx| drops::dispatch(enter, &answers, window, cx));
    // Beside the strip they are over the folder.
    let into = |answer: Answer| match answer {
        Answer::Accept(under) => under.name,
        Answer::Refuse | Answer::Unknown => String::new(),
    };
    assert_eq!(into(over(&mut w, 150., &answers)), "Work");
    assert_eq!(into(over(&mut w, 20., &answers)), "Recycle Bin");
    w.rest(OPENS_AFTER);
    assert_eq!(w.wide(), SIDEBAR_START);
    assert_eq!(into(over(&mut w, 150., &answers)), "Recycle Bin");
    // Past its edge they are over the folder again, and it closes.
    assert_eq!(into(over(&mut w, 300., &answers)), "Work");
    w.rest(CLOSES_AFTER);
    assert_eq!(w.wide(), STRIP);
    w.visual
        .update(|window, cx| drops::dispatch(DropEvent::Leave, &answers, window, cx));
}

#[gpui_kit::test]
fn its_edge_is_dragged_once_it_is_open_and_not_the_strips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    let drag = |w: &mut World, from: Pixels, to: f32| {
        let (from, to) = (w.across(f32::from(from)), w.across(to));
        w.visual.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
        });
        w.rest(LONG);
    };
    drag(&mut w, STRIP, 90.);
    assert_eq!(
        w.workspace.read_with(&w.visual, |workspace, _| workspace.sidebar_width),
        SIDEBAR_START
    );
    let at = w.across(90.);
    w.visual
        .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
    w.leaves();

    w.opens();
    drag(&mut w, SIDEBAR_START, 300.);
    assert_eq!(w.wide(), px(300.));
    // Let go of, it is under the pointer still.
    let at = w.across(300.);
    w.visual
        .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
    w.rest(LONG);
    assert_eq!(w.wide(), px(300.));
    // Faster than the edge, which stops at its limit.
    drag(&mut w, px(300.), 900.);
    assert!(w.wide() > px(300.), "it is held, and stays open");
    let at = w.across(900.);
    w.visual
        .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
    w.leaves();
    assert_eq!(w.wide(), STRIP);
    assert_eq!(bounds_of(&mut w.visual, "content").left(), STRIP);
}

/// The handle is as wide on the files as on the sidebar, and the files are right under it there.
#[gpui_kit::test]
fn a_press_on_its_edge_is_not_one_on_the_file_under_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for shape in [SheetShape::Joined, SheetShape::Islands] {
        let mut w = World::new(cx);
        w.set(|s| s.style.sheet = shape);
        let selected = |w: &World| {
            w.visual.read(|cx| {
                let tab = explorer::explorer(cx).read(cx).active_tab();
                tab.is_some_and(|tab| !tab.selection.is_empty())
            })
        };
        let row = testing::element(&mut w.visual, "notes.txt").expect("the file").bounds();
        w.opens();
        let press = |w: &mut World, x: Pixels| {
            testing::press_at(&mut w.visual, point(x, row.center().y), 1);
            selected(w)
        };
        assert!(!press(&mut w, SIDEBAR_START + px(2.)), "{shape:?}");
        assert!(press(&mut w, SIDEBAR_START + px(20.)), "{shape:?}: that is the file");
    }
}

#[gpui_kit::test]
fn it_stays_open_while_it_is_edited(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.workspace.update_in(&mut w.visual, |workspace, window, cx| {
        workspace.sidebar.update(cx, |sidebar, cx| sidebar.edit(window, cx));
    });
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), SIDEBAR_START);
    w.moves(100., None);
    w.leaves();
    assert_eq!(w.wide(), SIDEBAR_START);
    testing::press(&mut w.visual, "escape");
    w.moves(100., None);
    w.leaves();
    assert_eq!(w.wide(), STRIP);
}

/// A hint on the strip is a click on the place: the sidebar has no reason to open for it.
#[gpui_kit::test]
fn a_hint_on_the_strip_opens_the_place_and_not_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.visual.update(|window, cx| {
        w.workspace
            .update(cx, |workspace, cx| workspace.focus_files(window, cx));
    });
    testing::press(&mut w.visual, "alt-j");
    w.visual.update(|window, cx| {
        window.render_frame(cx);
        let hop = w.workspace.read(cx).hop.clone();
        hop.update(cx, |hop, cx| hop.freeze(window, cx));
        window.render_frame(cx);
    });
    let offered = hop::offered(&mut w.visual);
    let (hint, ..) = offered
        .iter()
        .find(|(_, kind, name)| *kind == hop::Kind::Place && name == "Recycle Bin")
        .unwrap_or_else(|| panic!("the bin is offered: {offered:?}"));
    for letter in hint.chars() {
        testing::press(&mut w.visual, &letter.to_string());
    }
    w.rest(LONG);
    assert_eq!(w.place_shown(), Location::Place(Place::RecycleBin));
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

/// On its way it is as wide as it is far, on whole pixels of the screen, and the files are cut there.
#[gpui_kit::test]
fn it_moves_quickly_and_the_files_stay_where_they_are_on_the_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.visual.update(|_, cx| cx.set_reduce_motion(false));
    w.rest(LONG);
    let files = bounds_of(&mut w.visual, "file-list-header");
    let scale = w.visual.update(|window, _| window.scale_factor());
    w.moves(20., None);
    w.rest(OPENS_AFTER);
    let mut last = w.wide();
    let mut frames = 0;
    while w.wide() < SIDEBAR_START {
        w.rest(Duration::from_millis(10));
        let now = w.wide();
        assert!(now >= last, "{now:?} after {last:?}");
        assert_eq!(now * scale, (now * scale).round());
        assert_eq!(bounds_of(&mut w.visual, "file-list-header"), files);
        last = now;
        frames += 1;
        assert!(frames < 20, "it takes a tenth of a second");
    }
    assert!(frames > 3, "it is seen on its way: {frames}");
    // It turns back from where it is.
    w.moves(600., None);
    w.rest(CLOSES_AFTER);
    w.rest(Duration::from_millis(30));
    let turned = w.wide();
    assert!(turned > STRIP && turned < SIDEBAR_START, "{turned:?}");
    w.rest(LONG);
    assert_eq!(w.wide(), STRIP);
}

/// Windows' previewers are windows of their own, which nothing of Glint's can be drawn over.
#[gpui_kit::test]
fn the_previewers_are_hidden_while_it_is_over_the_preview_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (side, covers) in [(SidebarAt::Start, false), (SidebarAt::End, true)] {
        let mut w = World::mirrored(cx, false, side);
        w.set(|s| s.preview.show_preview_pane = true);
        let pane = bounds_of(&mut w.visual, "preview-pane");
        let is_covered = |w: &World| {
            w.workspace
                .read_with(&w.visual, |workspace, _| workspace.slim.cover.is_some())
        };
        assert!(!is_covered(&w), "{side:?}");
        w.opens();
        assert_eq!(is_covered(&w), covers, "{side:?}");
        assert_eq!(bounds_of(&mut w.visual, "preview-pane"), pane);
        w.leaves();
        assert!(!is_covered(&w));
    }
}

/// The preview pane at the sidebar's foot has no room in the strip. It is beside the files, and goes back.
#[gpui_kit::test]
fn the_preview_of_the_sidebars_foot_is_beside_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::usual(cx);
    w.visual.update(|_, cx| preview::move_pane(cx));
    w.rest(LONG);
    let below = bounds_of(&mut w.visual, "preview-pane");
    assert!(below.right() <= SIDEBAR_START);
    w.set(|s| s.rail.opens_on_hover = true);
    let beside = bounds_of(&mut w.visual, "preview-pane");
    assert!(bounds_of(&mut w.visual, "content").contains(&beside.center()));
    w.set(|s| s.rail.opens_on_hover = false);
    assert_eq!(bounds_of(&mut w.visual, "preview-pane"), below);
}

/// The gallery of themes has all of the window, and the pointer may be anywhere once that is closed.
#[gpui_kit::test]
fn one_that_is_open_is_a_strip_after_the_gallery(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    let fake = Arc::new(Fake::new());
    w.visual.update(|_, cx| settings::stand_in(cx, &fake));
    w.opens();
    w.visual.dispatch_action(actions::OpenThemes);
    w.rest(LONG);
    assert!(testing::has_id(&mut w.visual, "theme-gallery"));
    assert_eq!(w.drawn(), None);
    w.moves(600., None);
    testing::press(&mut w.visual, "escape");
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), STRIP);
    assert!(w.files_are_keyed());
}

/// With cards that stand apart the strip is a card too, with the gap round it, and its icons have the room they have
/// anywhere.
#[gpui_kit::test]
fn a_strip_that_is_a_card_has_the_cards_gaps_round_its_icons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.set(|s| s.style.sheet = SheetShape::Islands);
    let strip = w.wide();
    assert!(strip > STRIP && strip < px(70.), "{strip:?}");
    let row = w.bin();
    let middle = w.drawn().expect("a strip").middle;
    assert!((row.center().x - middle).abs() <= px(1.), "{row:?} round {middle:?}");
    w.opens();
    assert_eq!(w.bin().origin, row.origin);
    w.leaves();
    assert_eq!(w.wide(), strip);
}

/// The tabs are in the sidebar or over the files, and the strip has them where they are in it.
#[gpui_kit::test]
fn the_tabs_go_by_it_only_where_they_are_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    let tabs_go_by = |w: &mut World| {
        w.workspace.read_with(&w.visual, |workspace, cx| {
            workspace.tabs.read(cx).slim().get().is_some()
        })
    };
    assert!(tabs_go_by(&mut w));
    assert!(bounds_of(&mut w.visual, "tab-1").right() <= STRIP);
    w.set(|s| s.style.tabs = TabsAt::Top);
    assert!(!tabs_go_by(&mut w));
    assert!(bounds_of(&mut w.visual, "tab-1").left() >= STRIP);
}

/// Text is as large as Settings has it, and so are the icons and the strip that they are in the middle of.
#[gpui_kit::test]
fn the_strip_is_wider_where_the_text_is_larger(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::new(cx);
    w.visual.update(|_, cx| {
        let looks = Looks::from(state::settings(cx));
        theme::set_looks(
            cx,
            Looks {
                font_size: FontSize::Large,
                ..looks
            },
        );
        theme::apply(cx);
    });
    w.rest(Duration::ZERO);
    assert_eq!(w.wide(), px(54.));
    assert_eq!(bounds_of(&mut w.visual, "content").left(), px(54.));
    assert!((w.bin().center().x - px(27.)).abs() <= px(1.));
}
