//! Tests of the Studio as a whole: what a press on each of its parts does to the look.

use super::keep;
use super::{Studio, StudioEvent};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent};
use crate::testing::{self, Scratch, click, has, has_id, press};
use crate::{art, persistence, state, theme};
use glint_model::store::{AppState, Settings, Theme};
use glint_model::style::{Corners as Round, Motif, StickOn, Sticker, Stickers, Style, TabsAt, ThemeFile};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Corners, Modifiers, TestAppContext, VisualTestContext, size};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// A window with the Studio in it, as wide as it is in Glint's.
struct Held {
    studio: Entity<Studio>,
    closed: Rc<Cell<bool>>,
    _heard: Subscription,
}

impl Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(div().w(Studio::width()).h_full().child(self.studio.clone()))
            .children(art::stickers(theme::stickers(cx), StickOn::Top, Corners::default(), cx))
            .children(self.studio.read(cx).overlay())
    }
}

/// The Studio in a window, in the dark, and whether it asked to be closed.
fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Studio>, Rc<Cell<bool>>) {
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |s| s.theme = Theme::Dark));
    let closed = Rc::new(Cell::new(false));
    let tells = closed.clone();
    let mut held = None;
    let (visual, _) = testing::open_window(cx, |window, cx| {
        let studio = cx.new(|cx| Studio::new(window, cx));
        held = Some(studio.clone());
        cx.new(|cx| Held {
            _heard: cx.subscribe(&studio, |this: &mut Held, _, StudioEvent::Closed, _| {
                this.closed.set(true);
            }),
            closed: tells,
            studio,
        })
    });
    visual.simulate_resize(size(px(900.), px(2400.)));
    (visual, held.expect("it was made"), closed)
}

fn style(visual: &mut VisualTestContext) -> Style {
    visual.update(|_, cx| state::settings(cx).style.clone())
}

fn settings(visual: &mut VisualTestContext) -> Settings {
    visual.update(|_, cx| state::settings(cx).clone())
}

/// Shows a tab.
fn tab(visual: &mut VisualTestContext, slot: &str) {
    click(visual, SharedString::from(format!("studio-tab-{slot}")));
}

#[gpui_kit::test]
fn each_tab_has_what_it_is_called(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    for (slot, there) in [
        ("start", "settings-button-start-surprise"),
        ("colors", "settings-color-window"),
        ("background", "settings-choice-weather-kind-1"),
        ("shape", "settings-choice-corners-4"),
        ("files", "settings-choice-icon-look-6"),
        ("bars", "settings-choice-bar-edge-0"),
        ("text", "settings-font"),
        ("stickers", "studio-chooser"),
    ] {
        tab(&mut visual, slot);
        assert!(has_id(&mut visual, there), "{slot} has no {there}");
    }
}

#[gpui_kit::test]
fn an_idea_is_put_on_with_one_press_and_undone_with_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    assert_eq!(style(&mut visual), Style::default(), "opening it changes nothing");
    click(&mut visual, "settings-button-start-surprise");
    let first = style(&mut visual);
    assert_ne!(first, Style::default(), "the first idea is on");
    click(&mut visual, ("studio-idea", 3_usize));
    let fourth = style(&mut visual);
    assert_ne!(fourth, first);
    press(&mut visual, "ctrl-z");
    assert_eq!(style(&mut visual), first);
    press(&mut visual, "ctrl-z");
    assert_eq!(style(&mut visual), Style::default());
    press(&mut visual, "ctrl-y");
    press(&mut visual, "ctrl-shift-z");
    assert_eq!(style(&mut visual), fourth);
    // Glint as it comes, from the foot of the tab.
    click(&mut visual, "settings-button-start-plain");
    assert_eq!(style(&mut visual), Style::default());
}

#[gpui_kit::test]
fn a_word_a_color_and_the_look_itself_make_ideas(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    click(&mut visual, "start-color-teal");
    let teal = style(&mut visual);
    assert_ne!(teal, Style::default());
    // Others like it, and it stays as it is.
    click(&mut visual, "settings-button-start-alike");
    assert_eq!(style(&mut visual), teal);
    click(&mut visual, ("studio-idea", 0_usize));
    let other = style(&mut visual);
    assert_ne!(other, teal, "one part of it is another");
    assert_eq!(
        (other.head, other.bar.edge),
        (teal.head, teal.bar.edge),
        "the rest is not"
    );
    // A word, with Enter.
    let before = style(&mut visual);
    click(&mut visual, "settings-button-start-words");
    assert_eq!(style(&mut visual), before, "there is nothing to begin with yet");
}

#[gpui_kit::test]
fn mixing_it_up_changes_what_the_tab_is_about_and_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    tab(&mut visual, "shape");
    // What a die throws can be what was there before, once.
    let thrown = (0..6).any(|_| {
        click(&mut visual, "settings-button-studio-throw");
        style(&mut visual).corners != Round::default()
    });
    assert!(thrown, "six throws and the corners are what they were");
    let style = style(&mut visual);
    let usual = Style::default();
    assert_eq!((&style.dark, &style.light), (&usual.dark, &usual.light));
    assert_eq!(
        (style.tabs, style.head, style.scene),
        (usual.tabs, usual.head, usual.scene)
    );
}

#[gpui_kit::test]
fn the_colors_are_those_of_the_mode_that_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    tab(&mut visual, "colors");
    assert!(has(&mut visual, "Colors of the dark theme"));
    click(&mut visual, "settings-button-studio-mode");
    assert_eq!(settings(&mut visual).theme, Theme::Light);
    assert!(has(&mut visual, "Colors of the light theme"));
    // The mode is a part of the look, so it is undone as the rest is.
    press(&mut visual, "ctrl-z");
    assert_eq!(settings(&mut visual).theme, Theme::Dark);
}

/// The next theme for both modes was put on in the mode that the last one had brought.
#[gpui_kit::test]
fn whose_choice_the_mode_is_comes_back_with_the_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    visual.update(|_, cx| {
        persistence::init_with(cx, AppState::default());
        keep::choose_mode(Theme::Dark, cx);
    });
    let mode = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let now = state::settings(cx).theme;
            (now, persistence::theme_memory(cx).own_mode(now))
        })
    };
    let puts_on = |visual: &mut VisualTestContext, mode: Theme| {
        let theme = ThemeFile {
            mode: Some(mode),
            ..keep::plain()
        };
        visual.update(|_, cx| keep::put_on(&theme, cx));
        visual.run_until_parked();
    };
    puts_on(&mut visual, Theme::Light);
    assert_eq!(mode(&mut visual), (Theme::Light, Theme::Dark));
    puts_on(&mut visual, Theme::Dark);
    assert_eq!(mode(&mut visual), (Theme::Dark, Theme::Dark));
    press(&mut visual, "ctrl-z");
    assert_eq!(mode(&mut visual), (Theme::Light, Theme::Dark));
    press(&mut visual, "ctrl-y");
    assert_eq!(mode(&mut visual), (Theme::Dark, Theme::Dark));
    press(&mut visual, "ctrl-z");
    // A look at the other mode chooses none.
    click(&mut visual, "settings-button-studio-mode");
    assert_eq!(mode(&mut visual).0, Theme::Dark);
    click(&mut visual, "settings-button-studio-mode");
    assert_eq!(mode(&mut visual), (Theme::Light, Theme::Dark));
}

#[gpui_kit::test]
fn escape_goes_one_step_out_at_a_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, closed) = open(cx);
    click(&mut visual, "settings-button-studio-point");
    assert!(has_id(&mut visual, "studio-pointing"));
    press(&mut visual, "escape");
    assert!(!has_id(&mut visual, "studio-pointing"), "it stopped pointing");
    click(&mut visual, "settings-button-studio-save");
    assert!(has(&mut visual, "Save this look"));
    press(&mut visual, "escape");
    assert!(has(&mut visual, "Surprise me"), "back at the tab");
    assert!(!closed.get());
    press(&mut visual, "escape");
    assert!(closed.get());
}

#[gpui_kit::test]
fn a_look_is_saved_under_the_name_that_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    click(&mut visual, "start-color-blue");
    click(&mut visual, "settings-button-studio-save");
    // The keyboard is in the box for the name, whose text it is instead of.
    press(&mut visual, "ctrl-a");
    visual.simulate_input("Harbor");
    click(&mut visual, "settings-button-theme-save");
    let settings = settings(&mut visual);
    let names: Vec<&str> = settings.themes.iter().map(|theme| theme.name.as_str()).collect();
    assert_eq!(names, ["Harbor"]);
    assert!(settings.themes[0].is_on(&settings), "it is the look that is on");
}

/// The only sticker there is.
fn sticker(visual: &mut VisualTestContext) -> Sticker {
    let stickers = style(visual).stickers;
    assert_eq!(stickers.len(), 1);
    stickers[0].clone()
}

#[gpui_kit::test]
fn a_sticker_is_added_and_moved_and_taken_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    // Without one, what one is chosen in is open at once.
    tab(&mut visual, "stickers");
    click(&mut visual, "studio-motif-art:cat-sitting");
    let added = sticker(&mut visual);
    assert_eq!(added.draw, Motif::Art("cat-sitting".into()));
    // It is chosen, so the keys are its own.
    click(&mut visual, "settings-choice-sticker-on-3");
    let from = sticker(&mut visual);
    assert_eq!(from.on, StickOn::Top);
    press(&mut visual, "left");
    press(&mut visual, "shift-up");
    let moved = sticker(&mut visual);
    assert_eq!(
        (moved.x - from.x, moved.y - from.y),
        (1, 10),
        "it is at the foot and the end"
    );
    click(&mut visual, "settings-button-sticker-flip");
    assert!(sticker(&mut visual).flip);
    press(&mut visual, "ctrl-d");
    assert_eq!(style(&mut visual).stickers.len(), 2, "and Ctrl+D sticks another one on");
    press(&mut visual, "delete");
    let kept = sticker(&mut visual);
    press(&mut visual, "ctrl-z");
    assert_eq!(style(&mut visual).stickers.len(), 2);
    press(&mut visual, "ctrl-y");
    assert_eq!(sticker(&mut visual), kept);
    // None is chosen now, and Delete has nothing to take off.
    press(&mut visual, "delete");
    assert_eq!(style(&mut visual).stickers.len(), 1);
}

#[gpui_kit::test]
fn a_drag_moves_a_sticker_to_where_it_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            let mut one = Sticker::new(Motif::Sign("cat".into()));
            one.on = StickOn::Top;
            s.style.stickers = Stickers::default().with(|all| all.push(one));
        });
    });
    tab(&mut visual, "stickers");
    let handle = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("sticker-handle", 0_usize)).bounds()
    });
    let (from, to) = (handle.center(), handle.center() - point(px(120.), px(200.)));
    let none = Modifiers::default();
    visual.simulate_mouse_down(from, MouseButton::Left, none);
    visual.simulate_mouse_move(from - point(px(20.), px(20.)), Some(MouseButton::Left), none);
    visual.simulate_mouse_move(to, Some(MouseButton::Left), none);
    visual.simulate_mouse_up(to, MouseButton::Left, none);
    let moved = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("sticker-handle", 0_usize)).bounds()
    });
    let off = moved.center() - to;
    assert!(off.x.abs() < px(3.) && off.y.abs() < px(3.), "{off:?}");
}

/// Drags what is called `id` in the window by `by`.
fn drag(visual: &mut VisualTestContext, id: &'static str, by: Point<Pixels>) {
    let from = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    });
    let none = Modifiers::default();
    visual.simulate_mouse_move(from, None, none);
    visual.simulate_mouse_down(from, MouseButton::Left, none);
    visual.simulate_mouse_move(from + by * 0.5, Some(MouseButton::Left), none);
    visual.simulate_mouse_move(from + by, Some(MouseButton::Left), none);
    visual.simulate_mouse_up(from + by, MouseButton::Left, none);
}

#[gpui_kit::test]
fn a_sticker_is_sized_and_turned_by_its_dots(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    tab(&mut visual, "stickers");
    click(&mut visual, "studio-motif-art:fox");
    // The one layer this window has.
    click(&mut visual, "settings-choice-sticker-on-3");
    let first = sticker(&mut visual);
    drag(&mut visual, "sticker-sizes", point(px(40.), px(30.)));
    let larger = sticker(&mut visual);
    assert!(larger.size > first.size, "{larger:?}");
    drag(&mut visual, "sticker-turns", point(px(60.), px(20.)));
    let turned = sticker(&mut visual);
    assert!(turned.turn > 0, "{turned:?}");
    assert_eq!(turned.size, larger.size);
}

/// Holds `files` over the middle of the panel, as from File Explorer, and drops them there. What was said beside the pointer.
fn drop_files(visual: &mut VisualTestContext, files: &[PathBuf]) -> Option<String> {
    let answers = DropAnswers::default();
    let mut send = |event| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            crate::drops::dispatch(event, &answers, window, cx);
        });
        visual.run_until_parked();
    };
    let (x, y) = (200., 600.);
    let paths = files.to_vec();
    send(DropEvent::Enter { paths, x, y });
    send(DropEvent::Over { x, y });
    let said = match answers.get() {
        Answer::Accept(under) => Some(under.copy),
        Answer::Refuse | Answer::Unknown => None,
    };
    let (paths, drag) = (files.to_vec(), testing::drag_for(DropEffect::Copy));
    send(DropEvent::Drop { paths, x, y, drag });
    said
}

/// A folder with a theme, a picture and two drawings in it, and a file that is none of those.
fn files() -> Scratch {
    let folder = Scratch::new("studio-drop");
    let mut theme = ThemeFile {
        name: "Pebble".to_owned(),
        ..ThemeFile::default()
    };
    theme.style.corners = Round::Square;
    let drawing = |color| format!(r#"<svg viewBox="0 0 10 10"><circle cx="5" cy="5" r="4" fill="{color}"/></svg>"#);
    let picture = [b"P6 8 8 255\n".as_slice(), &[30, 120, 200].repeat(64)].concat();
    for (name, bytes) in [
        ("pebble.json", theme.text().expect("a theme's text").into_bytes()),
        ("sea.ppm", picture),
        ("sun.svg", drawing("#ffcc00").into_bytes()),
        ("moon.svg", drawing("#8899ff").into_bytes()),
        ("broken.svg", b"no drawing".to_vec()),
        ("notes.txt", b"notes".to_vec()),
    ] {
        std::fs::write(folder.join(name), bytes).expect("a file");
    }
    folder
}

#[gpui_kit::test]
fn a_theme_a_picture_and_drawings_can_be_dropped_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    let folder = files();
    // Somebody's theme is on, and kept.
    assert_eq!(
        drop_files(&mut visual, &[folder.join("pebble.json")]).as_deref(),
        Some("Import a theme")
    );
    assert_eq!(style(&mut visual).corners, Round::Square);
    assert_eq!(settings(&mut visual).themes[0].name, "Pebble");
    // Drawings are stickers, all of them, and one step back takes them off again.
    let both = [folder.join("sun.svg"), folder.join("moon.svg")];
    assert_eq!(drop_files(&mut visual, &both).as_deref(), Some("Add a sticker"));
    let with = style(&mut visual);
    assert_eq!((with.stickers.len(), with.drawings.iter().count()), (2, 2));
    assert_ne!(with.stickers.iter().next(), with.stickers.iter().last());
    press(&mut visual, "ctrl-z");
    let without = style(&mut visual);
    assert_eq!((without.stickers.len(), without.drawings.iter().count()), (0, 0));
    // A picture's colors make themes, the first of which is on.
    assert_eq!(
        drop_files(&mut visual, &[folder.join("sea.ppm")]).as_deref(),
        Some("Make a theme of its colors")
    );
    assert_ne!(style(&mut visual), without);
}

#[gpui_kit::test]
fn what_is_nothing_to_it_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    let folder = files();
    assert_eq!(
        drop_files(&mut visual, &[folder.join("notes.txt")]),
        None,
        "it isn't taken"
    );
    // Called a drawing, it is taken, and then said not to be one.
    drop_files(&mut visual, &[folder.join("broken.svg")]);
    assert_eq!(style(&mut visual), Style::default());
}

#[gpui_kit::test]
fn a_theme_that_is_put_on_can_be_gone_back_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, _) = open(cx);
    let theme = ThemeFile {
        name: "Tabs".into(),
        style: Style {
            tabs: TabsAt::Top,
            ..Style::default()
        },
        ..ThemeFile::default()
    };
    visual.update(|_, cx| keep::put_on(&theme, cx));
    assert_eq!(style(&mut visual).tabs, TabsAt::Top);
    press(&mut visual, "ctrl-z");
    assert_eq!(style(&mut visual).tabs, TabsAt::Sidebar);
    assert!(visual.update(|_, cx| theme::is_dark(cx)), "and nothing else moved");
}
