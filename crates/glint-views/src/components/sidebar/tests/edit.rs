//! Editing the sidebar where it stands.

use super::order::full;
use super::*;
use glint_model::sidebar::SidebarFoot;

impl World {
    /// What the sidebar lists while it is edited: "+" for what it shows and "-" for what it doesn't.
    fn press_row(&mut self, key: &str) {
        let ix = self.row_of(key);
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(("edit", ix), cx);
        });
        self.cx.run_until_parked();
        self.frame();
    }

    fn editing(&mut self) -> bool {
        self.sidebar.read_with(&self.cx, |s, _| s.editing)
    }

    /// Whether the row with the key is switched on, for a screen reader.
    fn is_on(&mut self, key: &str) -> Option<bool> {
        let ix = self.row_of(key);
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find(("edit", ix));
            assert_eq!(row.role(), Some(Role::Switch), "{:?}", row.label());
            row.checked()
        })
    }

    /// How opaque the most opaque thing that a row or a button filled in the last frame is.
    fn filled(&mut self) -> f32 {
        self.cx.update(|window, _| {
            let row = px(40.).scale(window.scale_factor());
            let quads = window.painted_quads().into_iter();
            quads
                .filter(|quad| quad.bounds.size.height < row)
                .filter_map(|quad| quad.background.as_solid())
                .fold(0., |most, fill| fill.a.max(most))
        })
    }
}

#[gpui_kit::test]
fn what_is_listed_comes_in_as_the_edit_begins_and_as_it_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.cx.update(|_, cx| cx.set_reduce_motion(false));
    w.rest(400);
    let before = w.filled();
    for editing in [true, false] {
        w.sidebar.update(&mut w.cx, |s, cx| s.set_editing(editing, cx));
        w.frame();
        let coming = w.filled();
        w.rest(400);
        let there = w.filled();
        assert!(coming > 0. && coming < there * 0.9, "{coming} of {there}");
        // What is done in it is simply there.
        w.press("end");
        w.frame();
        assert!(w.filled() > there * 0.99);
    }
    assert!((w.filled() - before).abs() < 0.01);
}

#[gpui_kit::test]
fn the_sidebar_is_edited_in_place_each_press_hiding_or_showing_a_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let title = w.row_of("h:This PC");
    w.right_click(("heading", title));
    w.choose("Edit sidebar");
    assert!(w.editing() && w.has("Done") && !testing::has_id(&mut w.cx, "workspaces"));
    assert_eq!(
        w.names(),
        [
            "+ Workspaces",
            "+ Quick access",
            "+ Recent",
            "+ Gallery",
            "+ Home",
            "+ Documents",
            "+ Pinned",
            "+ Documents",
            "+ Work",
            "+ This PC",
            "+ Local Disk (C:)",
            "+ Photos (E:)",
            "+ Recycle Bin",
            "+ Network",
            r"+ photos (\\nas)",
            r"+ music (\\nas)",
            "+ Searches",
            "+ Add a connection",
            "+ Plugins",
            "+ Themes",
            "+ Settings",
        ]
    );
    // A place goes faded and stays to be shown again; a section takes its places along.
    w.press_row("p:shell:Recent");
    w.press_row("p:E:\\");
    w.press_row("h:Network");
    assert_eq!(w.hidden(), ["recent", "E:\\", "network"]);
    assert_eq!(w.is_on("p:shell:Recent"), Some(false));
    assert_eq!(w.is_on("h:Pinned"), Some(true));
    assert!(w.names().contains(&"- Network".to_string()));
    assert!(!w.names().iter().any(|name| name.contains("nas")));
    w.press_row("p:E:\\");
    assert_eq!(w.path(), HOME, "nothing is opened meanwhile");

    // Done: the sidebar is as it was edited.
    w.click("Done");
    w.frame();
    assert!(!w.editing() && w.has("Workspaces"));
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Searches"]);
    assert!(!w.names().contains(&"Recent".to_string()) && w.names().contains(&"Photos (E:)".to_string()));
}

#[gpui_kit::test]
fn the_edit_works_from_the_keyboard_and_reset_puts_everything_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.cursor_on("h:Pinned");
    w.sidebar.update(&mut w.cx, |s, cx| s.set_editing(true, cx));
    assert!(!w.has("Reset"), "there is nothing to put back");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Pinned"), "where it was");
    w.press("space");
    assert_eq!(w.hidden(), ["pinned"]);
    w.press("space");
    w.press("alt-shift-up");
    assert_eq!(w.order()[0], "pinned");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Pinned"));
    w.press("end");
    assert_eq!(w.cursor_row().as_deref(), Some("reset"));
    w.press("enter");
    assert_eq!((w.hidden(), w.order()), (Vec::new(), Vec::new()));
    w.focus();
    w.press("escape");
    assert!(!w.editing());
}

#[gpui_kit::test]
fn the_empty_part_of_the_sidebar_has_a_menu_that_edits_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    let places = w.bounds_of("places");
    let below = point(places.center().x, places.bottom() - px(4.));
    w.cx.simulate_mouse_down(below, MouseButton::Right, Modifiers::default());
    w.cx.simulate_mouse_up(below, MouseButton::Right, Modifiers::default());
    w.frame();
    let names: Vec<String> = w.title_rows().into_iter().map(|(_, name, _)| name).collect();
    let move_preview = "Move the preview to the sidebar";
    let on_hover = "Expand the sidebar on hover";
    let pins = "Add File Explorer's pins";
    assert_eq!(
        names,
        ["Edit sidebar", move_preview, on_hover, pins, "Add a connection"]
    );
    w.choose("Add a connection");
    assert_eq!(w.events.borrow().last(), Some(&SidebarEvent::AddConnection));
}

/// What is asked for is seen: a folder pinned while the pinned ones are hidden would go nowhere.
#[gpui_kit::test]
fn a_place_pinned_to_a_hidden_section_shows_the_section_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.sidebar_hidden = ["pinned", "network", "recent"].map(String::from).to_vec();
        });
    });
    let pin = |w: &mut World, place: &str| {
        let place = Location::parse(place);
        w.cx.update(|window, cx| pins::toggle(&place, window, cx));
        w.cx.run_until_parked();
    };
    pin(&mut w, DOCS);
    assert_eq!(w.hidden(), ["network", "recent"]);
    pin(&mut w, r"\\nas\photos");
    assert_eq!(w.hidden(), ["recent"]);
    // Taken out again, it hides nothing.
    w.cx.update(|_, cx| hidden::set(&SidebarPart::Section(SidebarSection::Pinned), true, cx));
    pin(&mut w, DOCS);
    assert_eq!(w.hidden(), ["recent", "pinned"]);
}

/// As File Explorer's Quick access takes a folder dropped on it. Files are pinned too, and nothing is copied or moved.
#[gpui_kit::test]
fn what_is_dropped_on_the_title_of_pinned_or_quick_access_is_pinned(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    // Whether something is a folder is asked of the disk.
    let scratch = testing::Scratch::new("sidebar-pins");
    let (folder, file) = (scratch.join("Plans"), scratch.join("a.txt"));
    std::fs::create_dir(&folder).expect("a folder is made");
    std::fs::write(&file, "a").expect("a file is written");
    let answers = DropAnswers::default();
    let title = w.row_of("h:Quick access");
    let hold = |w: &mut World, files: &[PathBuf]| {
        // What is dragged is looked at once, and the next move knows.
        w.drag_over(&answers, files, ("heading", title));
        w.settle(|w| {
            w.sidebar
                .read_with(&w.cx, |s, _| s.dragged_pins.as_ref().is_some_and(|(of, _)| of == files))
        });
        w.drag_over(&answers, files, ("heading", title));
        answers.get()
    };
    let gone = scratch.join("gone.txt");
    assert_eq!(hold(&mut w, &[gone]), Answer::Refuse, "nothing is there to pin");
    assert_eq!(w.lit(), None);

    let both = [folder.clone(), file];
    w.drag_over(&answers, &both, ("heading", title));
    testing::until(
        &mut w,
        "the folder to be told from the file",
        |w| w.cx.run_until_parked(),
        |w| {
            w.sidebar.read_with(&w.cx, |s, _| {
                s.dragged_pins.as_ref().is_some_and(|(_, pins)| !pins.is_empty())
            })
        },
    );
    assert!(matches!(hold(&mut w, &both), Answer::Accept(says) if says.copy == "Pin to Quick access"));
    assert_eq!(w.lit().as_deref(), Some("h:Quick access"));
    w.drop_at(&answers, &both, ("heading", title), DropEffect::Copy);
    w.frame();
    let place = Location::from_path(&folder);
    let place = place.text().into_owned();
    assert_eq!(w.pinned(), std::slice::from_ref(&place));
    assert_eq!(
        w.names()[..7],
        [
            "# Quick access",
            "Recent",
            "Gallery",
            "Home",
            "Documents",
            "Plans",
            "a.txt"
        ]
    );
    assert!(folder.is_dir() && both[1].is_file(), "they stay where they are");
    // On Pinned's title it goes there, as it is pinned already. Once more, and it isn't taken out.
    w.pin(DOCS);
    for _ in 0..2 {
        let title = w.row_of("h:Pinned");
        w.drag_over(&answers, &both, ("heading", title));
        testing::until(
            &mut w,
            "the folder to be told from the file",
            |w| w.cx.run_until_parked(),
            |w| {
                w.sidebar.read_with(&w.cx, |s, _| {
                    s.dragged_pins.as_ref().is_some_and(|(_, pins)| !pins.is_empty())
                })
            },
        );
        w.drop_at(&answers, &both, ("heading", title), DropEffect::Copy);
        w.frame();
        assert_eq!(
            w.names()[4..9],
            ["Documents", "# Pinned", "Documents", "Plans", "a.txt"]
        );
        assert_eq!(w.pinned(), [DOCS.to_string(), place.clone()]);
    }
}

#[gpui_kit::test]
fn workspaces_add_connection_and_foot_buttons_can_be_hidden_reordered_and_reset(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.sidebar.update(&mut w.cx, |s, cx| s.set_editing(true, cx));
    w.press_row("workspaces");
    w.press_row("add");
    w.press_row("foot:themes");
    assert_eq!(w.hidden(), ["workspaces", "addConnection", "foot:themes"]);
    assert_eq!(w.is_on("workspaces"), Some(false));
    assert_eq!(w.is_on("add"), Some(false));
    assert_eq!(w.is_on("foot:themes"), Some(false));

    // Move Settings up above Themes (foot items reorder among themselves).
    w.cursor_on("foot:settings");
    w.press("alt-shift-up");
    let foot_order = w.cx.update(|_, cx| state::settings(cx).sidebar_foot_order.clone());
    assert_eq!(foot_order, ["foot:plugins", "foot:settings", "foot:themes"]);

    // Icons in place of the rows with names are a change too, and Reset takes all of them back.
    w.cx.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = true));
    w.frame();
    w.press("end");
    assert_eq!(w.cursor_row().as_deref(), Some("reset"));
    w.press("enter");
    let (hidden, order, foot_order, compact) = w.cx.update(|_, cx| {
        let s = state::settings(cx);
        (
            s.sidebar_hidden.clone(),
            s.sidebar_order.clone(),
            s.sidebar_foot_order.clone(),
            s.rail.compact_footer,
        )
    });
    assert_eq!(
        (hidden, order, foot_order, compact),
        (Vec::new(), Vec::new(), Vec::new(), false)
    );
    // Each of the two is reason enough for it, and a sidebar as Glint comes has none.
    let offers_reset = |w: &mut World| w.sidebar.read_with(&w.cx, |s, _| s.rows.contains(&Row::Reset));
    w.frame();
    assert!(!offers_reset(&mut w));
    w.cx.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = true));
    w.frame();
    assert!(offers_reset(&mut w));
}

#[gpui_kit::test]
fn a_button_at_the_foot_is_moved_along_its_row_or_up_and_down_among_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut w = full(cx);
        testing::set_rtl(rtl);
        w.cx.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = true));
        w.frame();
        let menu = |w: &mut World, foot: SidebarFoot| {
            w.sidebar.update_in(&mut w.cx, |sidebar, window, cx| {
                sidebar.open_foot_menu(foot, point(px(5.), px(5.)), window, cx);
            });
            w.frame();
            w.title_rows().into_iter().map(|(_, name, _)| name).collect::<Vec<_>>()
        };
        let rest = ["Hide from sidebar", "Compact sidebar footer", "Edit sidebar"];
        let (before, after) = if rtl {
            ("Move right", "Move left")
        } else {
            ("Move left", "Move right")
        };
        assert_eq!(
            menu(&mut w, SidebarFoot::Themes),
            [&[before, after], &rest[..]].concat()
        );
        assert_eq!(menu(&mut w, SidebarFoot::Plugins), [&[after], &rest[..]].concat());
        assert_eq!(menu(&mut w, SidebarFoot::Settings), [&[before], &rest[..]].concat());
        w.choose(before);
        let order = w.cx.update(|_, cx| state::settings(cx).sidebar_foot_order.clone());
        assert_eq!(order, ["foot:plugins", "foot:settings", "foot:themes"]);
        // The same menu has the names back.
        menu(&mut w, SidebarFoot::Settings);
        w.choose("Compact sidebar footer");
        assert_eq!(
            menu(&mut w, SidebarFoot::Settings),
            [&["Move up", "Move down"], &rest[..]].concat()
        );
    }
    testing::set_rtl(false);
}
