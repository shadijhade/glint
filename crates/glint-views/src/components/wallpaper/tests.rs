//! The wallpaper in a window: what the settings ask for is listed, made and shown.

use super::*;
use crate::components::preview::sources::{self, Sources, ThumbnailError};
use crate::testing::pictures::{gif, png};
use crate::testing::{self, Scratch};
use glint_model::wallpaper::{Every, Percent, Placing};
use gpui_kit::{ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, div};
use std::rc::Rc;

/// A window's root as the workspace has it: the wallpaper under everything, and a pane over it.
struct Root;

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .children(backdrop(window, cx))
            .child(div().absolute().top_10().left_10().size_40().children(pane(cx)))
    }
}

/// A window whose settings show `pictures`, and the folder the test's files are in.
fn window_showing(
    cx: &mut TestAppContext,
    files: &[(&str, Vec<u8>)],
    set: impl FnOnce(&Path, &mut WallpaperSettings),
) -> (VisualTestContext, Scratch) {
    let folder = Scratch::new("wallpaper");
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).expect("the picture is written");
    }
    cx.update(|cx| {
        testing::init(cx);
        // Windows has no picture of a file that can't be read here.
        let none: sources::ThumbFn = Rc::new(|_, _, _| Box::pin(async { Err(ThumbnailError::NoEngine) }));
        let core = Sources::core(cx);
        sources::init_with(
            cx,
            Sources {
                thumbnail: none,
                ..core
            },
        );
        state::update(cx, |settings| {
            settings.wallpaper.on = true;
            set(&folder, &mut settings.wallpaper);
        });
    });
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Root));
    // The window the user works in, on a PC where things may move: tests start without either.
    visual.update(|window, cx| {
        cx.set_reduce_motion(false);
        window.activate_window();
    });
    (visual, folder)
}

/// Lets what was started come to its end: the picture is read, made and drawn.
fn settle(visual: &mut VisualTestContext) {
    for _ in 0..4 {
        visual.executor().advance_clock(RESIZED_IN + SETTLES_IN);
        visual.run_until_parked();
    }
}

fn shown(visual: &mut VisualTestContext) -> Option<(String, usize)> {
    visual.update(|_, cx| {
        showing(cx).map(|showing| (into_text(showing.path.file_name().unwrap_or_default()), showing.of))
    })
}

fn photo() -> Vec<u8> {
    png(64, 48, |x, _| {
        if x < 32 {
            [240, 240, 240, 255]
        } else {
            [20, 20, 20, 255]
        }
    })
}

#[gpui_kit::test]
fn a_picture_chosen_shows_made_for_the_window_with_a_blurred_one_for_the_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _folder) = window_showing(cx, &[("sea.png", photo())], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("sea.png")];
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("sea.png".into(), 1)));
    visual.update(|window, cx| {
        assert_eq!(trouble(cx), None);
        assert!(pane(cx).is_some());
        let wallpaper = held(cx).unwrap();
        let shown = wallpaper.showing.as_ref().unwrap();
        // A picture smaller than the window is kept as it is, for the GPU to make larger.
        assert_eq!(shown.sharp.get().unwrap().size(0).width.0, 64);
        assert_eq!((shown.own, shown.repeats, shown.moves()), ((64., 48.), (1, 1), false));
        assert!(shown.frosted.is_some(), "frosted under the panes by default");
        assert!(shown.tone.is_some());
        assert!(wallpaper.turn.is_none(), "one picture has no turn to end");
        assert!(window.has_image_atlas_entry(shown.sharp.get().unwrap()), "it was drawn");
        assert!(
            window.has_image_atlas_entry(shown.frosted.as_ref().unwrap().get().unwrap()),
            "and so was the pane's"
        );
    });
}

#[gpui_kit::test]
fn nothing_is_made_and_nothing_drawn_while_the_wallpaper_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _folder) = window_showing(cx, &[("sea.png", photo())], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("sea.png")];
        wallpaper.on = false;
    });
    settle(&mut visual);
    visual.update(|window, cx| {
        assert!(cx.try_global::<Shared>().is_none(), "not even the wallpaper itself");
        assert!(backdrop(window, cx).is_none() && pane(cx).is_none());
    });
    // Turned on, it shows. Turned off again, all of it is let go of.
    visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.on = true));
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("sea.png".into(), 1)));
    visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.on = false));
    settle(&mut visual);
    visual.update(|_, cx| {
        assert_eq!(showing(cx), None);
        let wallpaper = held(cx).unwrap();
        assert!(wallpaper.making.is_none() && wallpaper.files.is_none());
    });
}

#[gpui_kit::test]
fn a_folders_pictures_take_turns_in_the_order_of_their_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files = [
        ("10.png", photo()),
        ("9.png", photo()),
        ("notes.txt", b"not a picture".to_vec()),
        ("b.PNG", photo()),
    ];
    let (mut visual, _folder) = window_showing(cx, &files, |folder, wallpaper| {
        wallpaper.pictures = vec![folder.to_path_buf()];
        wallpaper.every = Every::NEVER;
    });
    settle(&mut visual);
    // Only when asked: the first, and each one after it when the next is asked for.
    assert_eq!(shown(&mut visual), Some(("9.png".into(), 3)));
    for name in ["10.png", "b.PNG", "9.png"] {
        visual.update(|_, cx| next(cx));
        settle(&mut visual);
        assert_eq!(shown(&mut visual), Some((name.into(), 3)));
    }
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(wallpaper.leaving.is_some(), "the one before gives way to it");
        assert!(wallpaper.turn.is_none(), "and nothing waits for a turn to end");
    });
}

#[gpui_kit::test]
fn a_turn_ends_by_the_clock_and_the_next_picture_comes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files = [("a.png", photo()), ("b.png", photo())];
    let (mut visual, _folder) = window_showing(cx, &files, |folder, wallpaper| {
        wallpaper.pictures = vec![folder.to_path_buf()];
        wallpaper.every = Every::minutes(1);
    });
    settle(&mut visual);
    let (first, _) = shown(&mut visual).unwrap();
    visual.update(|_, cx| assert!(held(cx).unwrap().turn.is_some(), "the turn's end is waited for"));
    assert!(["a.png", "b.png"].contains(&first.as_str()));
    // The test's clock runs ahead of the real one, which says whose turn it is: asked a minute's worth early,
    // the picture whose turn it is by the real one shows, and its turn is waited for again.
    visual.executor().advance_clock(Duration::from_secs(61));
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(wallpaper.showing.is_some() && wallpaper.turn.is_some());
        assert!(!wallpaper.turn_ended);
    });
    // With the window in the background nothing is made: the next picture waits for it to be back.
    visual.deactivate_window();
    settle(&mut visual);
    visual.executor().advance_clock(Duration::from_secs(61));
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(
            wallpaper.seen.is_some_and(|seen| !seen.active),
            "the frame saw the window leave"
        );
        assert!(wallpaper.turn_ended && wallpaper.showing.is_some());
    });
    visual.update(|window, _| window.activate_window());
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(!wallpaper.turn_ended && wallpaper.turn.is_some());
    });
}

#[gpui_kit::test]
fn a_folder_is_read_again_for_the_pictures_that_came_to_it_or_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, folder) = window_showing(cx, &[("a.png", photo())], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.to_path_buf()];
        wallpaper.every = Every::minutes(1);
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("a.png".into(), 1)));
    std::fs::write(folder.join("b.png"), photo()).unwrap();
    // The same picture made again, as for another fit, reads no folder.
    visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.placing = Placing::Fit));
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("a.png".into(), 1)));
    // One picture has no turn to end, and its folder is still read after as long as one lasts.
    visual.executor().advance_clock(Duration::from_secs(61));
    settle(&mut visual);
    assert_eq!(shown(&mut visual).map(|(_, of)| of), Some(2));
    // Asking for the next one reads it too: a picture that left is not waited for.
    std::fs::remove_file(folder.join("b.png")).unwrap();
    visual.update(|_, cx| next(cx));
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("a.png".into(), 1)));
    // A folder left empty says so, and what comes to it shows by itself.
    std::fs::remove_file(folder.join("a.png")).unwrap();
    visual.executor().advance_clock(Duration::from_secs(61));
    settle(&mut visual);
    assert_eq!(shown(&mut visual), None);
    visual.update(|_, cx| assert_eq!(trouble(cx), Some(Trouble::NoPictures)));
    std::fs::write(folder.join("c.png"), photo()).unwrap();
    visual.executor().advance_clock(Duration::from_secs(61));
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("c.png".into(), 1)));
    visual.update(|_, cx| assert_eq!(trouble(cx), None));
}

#[gpui_kit::test]
fn a_picture_that_wasnt_there_is_tried_again_when_the_window_is_come_back_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, folder) = window_showing(cx, &[], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("later.png")];
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), None);
    visual.update(|_, cx| assert_eq!(trouble(cx), Some(Trouble::Unreadable(folder.join("later.png")))));
    std::fs::write(folder.join("later.png"), photo()).unwrap();
    visual.deactivate_window();
    settle(&mut visual);
    assert_eq!(shown(&mut visual), None);
    visual.update(|window, _| window.activate_window());
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("later.png".into(), 1)));
    visual.update(|_, cx| assert_eq!(trouble(cx), None));
}

#[gpui_kit::test]
fn what_cant_be_read_is_passed_over_and_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files = [("a.png", b"\x89PNG and nothing after".to_vec()), ("b.png", photo())];
    let (mut visual, folder) = window_showing(cx, &files, |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("a.png"), folder.join("b.png")];
        wallpaper.every = Every::NEVER;
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), Some(("b.png".into(), 2)));
    visual.update(|_, cx| assert_eq!(trouble(cx), Some(Trouble::Unreadable(folder.join("a.png")))));
    // Nothing that can be read: no picture, and why.
    visual.update(|_, cx| {
        let unread = vec![folder.join("a.png"), folder.join("gone.png")];
        state::update(cx, |settings| settings.wallpaper.pictures = unread);
    });
    settle(&mut visual);
    visual.update(|window, cx| {
        assert_eq!(showing(cx), None);
        assert_eq!(trouble(cx), Some(Trouble::Unreadable(folder.join("a.png"))));
        assert!(backdrop(window, cx).is_none());
    });
    // A folder with no pictures in it.
    let empty = folder.join("empty");
    std::fs::create_dir(&empty).unwrap();
    visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.pictures = vec![empty]));
    settle(&mut visual);
    visual.update(|_, cx| assert_eq!(trouble(cx), Some(Trouble::NoPictures)));
}

#[gpui_kit::test]
fn a_gif_plays_in_the_window_worked_in_and_is_one_picture_when_it_isnt_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _folder) = window_showing(
        cx,
        &[("loop.gif", gif((40, 30), (40, 30), 4, &[]))],
        |folder, wallpaper| {
            wallpaper.pictures = vec![folder.join("loop.gif")];
        },
    );
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        let shown = wallpaper.showing.as_ref().unwrap();
        assert_eq!(shown.delays, vec![100; 4]);
        assert_eq!(shown.sharp.get().unwrap().frame_count(), 4);
        assert_eq!(shown.frosted.as_ref().unwrap().get().unwrap().frame_count(), 4);
        assert!(wallpaper.plays() && wallpaper.ticking.is_some() && shown.clock.stopped.is_none());
    });
    // It stands still while the window is in the background, and goes on when it is back.
    visual.deactivate_window();
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(wallpaper.ticking.is_none() && wallpaper.showing.as_ref().unwrap().clock.stopped.is_some());
    });
    visual.update(|window, _| window.activate_window());
    settle(&mut visual);
    visual.update(|_, cx| assert!(held(cx).unwrap().ticking.is_some()));
    // Where Windows asks for nothing to move, it is one picture.
    visual.update(|_, cx| cx.set_reduce_motion(true));
    visual.update(|window, _| window.refresh());
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        assert!(!wallpaper.showing.as_ref().unwrap().moves() && wallpaper.ticking.is_none());
    });
    visual.update(|_, cx| cx.set_reduce_motion(false));
    visual.update(|window, _| window.refresh());
    settle(&mut visual);
    visual.update(|_, cx| assert!(held(cx).unwrap().showing.as_ref().unwrap().moves()));
    visual.update(|_, cx| state::update(cx, |settings| settings.wallpaper.animate = false));
    settle(&mut visual);
    visual.update(|_, cx| {
        let wallpaper = held(cx).unwrap();
        let shown = wallpaper.showing.as_ref().unwrap();
        assert!(!shown.moves() && wallpaper.ticking.is_none());
        assert_eq!(shown.sharp.get().unwrap().frame_count(), 1);
        assert!(
            wallpaper.leaving.is_none(),
            "the same picture made anew takes its place at once"
        );
    });
}

#[gpui_kit::test]
fn a_look_changes_what_is_painted_and_only_what_a_picture_is_made_of_makes_it_anew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _folder) = window_showing(cx, &[("sea.png", photo())], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("sea.png")];
    });
    settle(&mut visual);
    let held_now = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            held(cx)
                .unwrap()
                .showing
                .as_ref()
                .unwrap()
                .sharp
                .get()
                .cloned()
                .unwrap()
        })
    };
    let first = held_now(&mut visual);
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            let look = &mut settings.wallpaper.look;
            (look.dim, look.grain, look.vignette, look.gray) = (Percent::new(60), Percent::new(40), Percent::ALL, true);
            look.texture = Texture::Grid;
        });
    });
    settle(&mut visual);
    assert!(
        Arc::ptr_eq(&first, &held_now(&mut visual)),
        "the same pixels, painted otherwise"
    );
    visual.update(|_, cx| {
        let scene = wallpaper(cx).update(cx, |wallpaper, cx| wallpaper.scene(cx)).unwrap();
        assert!(scene.gray);
        assert_eq!(scene.edges.len(), 1);
        assert_eq!(scene.tiles.len(), 2, "the grid and the grain");
        assert!(scene.washes[0].a >= 0.6, "dimmed as chosen, at least");
        assert_eq!(scene.layers.len(), 1);
    });
    // Blurred, it is made anew, held small, and needs no other for the panes.
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.wallpaper.look.blur = Percent::ALL;
            settings.wallpaper.placing = Placing::Stretch;
        });
    });
    settle(&mut visual);
    let blurred = held_now(&mut visual);
    assert!(!Arc::ptr_eq(&first, &blurred));
    assert!(blurred.size(0).width.0 < 64);
    visual.update(|_, cx| assert!(held(cx).unwrap().showing.as_ref().unwrap().frosted.is_none()));
}

#[gpui_kit::test]
fn what_is_drawn_in_the_themes_colors_is_made_once_for_each_theme_as_it_turns(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let _guard = testing::lock();
    let (mut visual, _folder) = window_showing(cx, &[("sea.png", photo())], |folder, wallpaper| {
        wallpaper.pictures = vec![folder.join("sea.png")];
        let look = &mut wallpaper.look;
        (look.vignette, look.grain) = (Percent::new(50), Percent::new(40));
        (look.texture, look.texture_strength) = (Texture::Dots, Percent::ALL);
    });
    let wear = |visual: &mut VisualTestContext, theme: glint_model::store::Theme| {
        visual.update(|_, cx| {
            state::update(cx, |settings| settings.theme = theme);
            let looks = theme::Looks::from(state::settings(cx));
            theme::set_looks(cx, looks);
            theme::apply(cx);
        });
    };
    // The pictures there are once `on` more has passed, and how much of the edges' ones shows.
    let after = |visual: &mut VisualTestContext, on: Duration| {
        visual.executor().advance_clock(on);
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            let scene = wallpaper(cx).update(cx, |wallpaper, cx| wallpaper.scene(cx)).unwrap();
            let shows: Vec<f32> = scene.edges.iter().map(|(_, shows)| *shows).collect();
            (held(cx).unwrap().over.keys(), shows)
        })
    };
    wear(&mut visual, glint_model::store::Theme::Light);
    settle(&mut visual);
    let (light, shows) = after(&mut visual, Duration::ZERO);
    assert_eq!((light.len(), shows), (3, vec![0.5]), "edges, dots and grain");
    wear(&mut visual, glint_model::store::Theme::Dark);
    let part = theme::motion::SLOW / 4;
    let (first, some) = after(&mut visual, part);
    let (second, more) = after(&mut visual, part);
    assert_eq!(first.len(), 5, "the grain has no color of the theme's: {first:?}");
    assert!(light.iter().all(|key| first.contains(key)));
    assert_eq!(first, second, "none is made for the colors between the two");
    assert!(more[0] < some[0] && more[1] > some[1], "{some:?} and then {more:?}");
    let (dark, shows) = after(&mut visual, theme::motion::SLOW);
    assert_eq!((dark.len(), shows), (3, vec![0.5]));
    assert_eq!(dark.iter().filter(|key| light.contains(key)).count(), 1);
}

#[gpui_kit::test]
fn pictures_set_from_a_menu_are_the_only_ones_chosen_and_undo_puts_back_what_was(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let _guard = testing::lock();
    let files = [("sea.png", photo()), ("sky.png", photo()), ("sun.png", photo())];
    let (mut visual, folder) = window_showing(cx, &files, |folder, wallpaper| {
        wallpaper.on = false;
        wallpaper.pictures = vec![folder.join("sea.png")];
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), None, "the wallpaper is off");
    let chosen = vec![folder.join("sky.png"), folder.join("sun.png")];
    visual.update(|window, cx| set(chosen.clone(), window, cx));
    settle(&mut visual);
    assert_eq!(
        shown(&mut visual).map(|(_, of)| of),
        Some(2),
        "they show, and take turns"
    );
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).wallpaper.pictures.clone()),
        chosen
    );
    assert_eq!(testing::notices(&mut visual), 1);
    let undo = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("wallpaper-undo").bounds().center()
    });
    testing::press_at(&mut visual, undo, 1);
    let wallpaper = visual.update(|_, cx| state::settings(cx).wallpaper.clone());
    assert!(!wallpaper.on, "off again");
    assert_eq!(wallpaper.pictures, [folder.join("sea.png")]);
    // No pictures: nothing is asked for, and nothing said.
    let before = testing::notices(&mut visual);
    visual.update(|window, cx| set(Vec::new(), window, cx));
    assert_eq!(visual.update(|_, cx| state::settings(cx).wallpaper.clone()), wallpaper);
    assert_eq!(testing::notices(&mut visual), before);
}

#[test]
fn a_clock_stops_where_it_was_and_goes_on_from_there() {
    let mut clock = Clock::new(false);
    assert_eq!(clock.played(), Duration::ZERO);
    clock.set_running(true);
    clock.since = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
    assert!(clock.played() >= Duration::from_secs(5));
    clock.set_running(false);
    let stopped = clock.played();
    assert_eq!(clock.played(), stopped, "it stands still");
    clock.set_running(true);
    assert!(clock.played() >= stopped && clock.played() < stopped + Duration::from_secs(2));
}

#[test]
fn the_pictures_of_what_was_chosen_are_listed_folders_by_name() {
    let folder = Scratch::new("wallpaper-list");
    for name in ["b.jpg", "A.png", "a2.gif", "a10.gif", "readme.md"] {
        std::fs::write(folder.join(name), b"").unwrap();
    }
    std::fs::create_dir(folder.join("more.png")).unwrap();
    let single = folder.join("readme.md");
    let listed = list(&[single.clone(), folder.to_path_buf(), folder.join("gone")]);
    let names: Vec<String> = listed.iter().map(|path| into_text(path.file_name().unwrap())).collect();
    // A file chosen by itself is taken whatever it is, and so is what isn't there, which reading it will say.
    assert_eq!(names, ["readme.md", "A.png", "a2.gif", "a10.gif", "b.jpg", "gone"]);
}
