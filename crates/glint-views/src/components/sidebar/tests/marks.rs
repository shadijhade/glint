//! Labels and tags in the sidebar: their signs, and dragging them and onto them.

use super::*;
use crate::components::dragged_mark;
use crate::dialogs::tags::tag_color;
use glint_model::file_dialog::Offered;

const RED: u32 = 0x00ef_4444;

/// A sidebar with the label Red and the tag Work, and where they are.
fn marked(cx: &mut TestAppContext, drag: bool) -> (World, usize, usize) {
    let mut w = world(cx);
    w.cx.update(|_, cx| state::update(cx, |s| s.marks.drag = drag));
    *w.fakes.tags.lock().unwrap() = Ok(vec![("Work".to_owned(), 4)]);
    w.sidebar.update(&mut w.cx, Sidebar::read_tags);
    w.set_labels(vec![mark_label("Red", RED, &[])]);
    w.settle(|w| w.tag_rows().len() == 1);
    let at = |w: &mut World, is: fn(&Row) -> bool| w.rows().iter().position(is).unwrap();
    let label = at(&mut w, |row| matches!(row, Row::Label(_)));
    let tag = at(&mut w, |row| matches!(row, Row::Tag(_)));
    (w, label, tag)
}

#[gpui_kit::test]
fn a_label_and_a_tag_are_ribbons_once_that_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, label, tag) = marked(cx, false);
    let signs = [
        (("label", label), theme::label_tone(RED)),
        (("tag", tag), tag_color("Work")),
    ];
    let dots = |w: &mut World| signs.map(|(id, tone)| testing::fills_in(&mut w.cx, id).contains(&tone));
    assert_eq!(dots(&mut w), [true; 2]);
    let before = signs.map(|(id, _)| w.bounds_of(id));
    w.cx.update(|_, cx| state::update(cx, |s| s.marks.ribbons = true));
    assert_eq!(
        dots(&mut w),
        [false; 2],
        "a ribbon is a picture, and no box in that color"
    );
    let after = signs.map(|(id, _)| w.bounds_of(id));
    assert_eq!(before[0], after[0], "the place of a label stays as it was");
    assert_eq!(
        before[1].size.height, after[1].size.height,
        "and so does the line of the tags"
    );
}

#[gpui_kit::test]
fn files_dropped_on_a_label_or_a_tag_get_it_once_that_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, label, tag) = marked(cx, false);
    let answers = DropAnswers::default();
    let files = [PathBuf::from(r"D:\Inbox\a.txt"), PathBuf::from(r"D:\Inbox\ملف.txt")];
    let places = [("label", label), ("tag", tag)];
    for place in places {
        w.drag_over(&answers, &files, place);
        assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None));
    }
    w.cx.update(|_, cx| state::update(cx, |s| s.marks.drag = true));
    for (place, name, words, key) in [
        (places[0], "Red", "Label as %1", w.rows()[label].key()),
        (places[1], "Work", "Tag as %1", w.rows()[tag].key()),
    ] {
        w.drag_over(&answers, &files, place);
        let Answer::Accept(says) = answers.get() else {
            panic!("it takes them, and not {:?}", answers.get());
        };
        assert_eq!([says.name, says.copy, says.moves], [name, words, words]);
        assert_eq!(says.place, DropPlace::Aside, "they stay where they are");
        assert_eq!(w.lit(), Some(key));
    }
    // What isn't a file on a disk has no marks.
    for elsewhere in [
        r"D:\old.zip\in.txt",
        r"shell:Devices\Pixel 8\Storage\a.jpg",
        "picture.png",
    ] {
        w.drag_over(&answers, &[PathBuf::from(elsewhere)], places[1]);
        assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None), "{elsewhere}");
    }
    w.drag_over(&answers, &files, places[1]);
    w.drop_at(&answers, &files, places[1], DropEffect::Copy);
    w.settle(|w| !w.fakes.sets.lock().unwrap().is_empty());
    let sets = w.fakes.sets.lock().unwrap().clone();
    let paths = files.map(|file| file.to_str().unwrap().to_owned()).to_vec();
    assert_eq!(sets, [(paths, vec!["Work".to_owned()], vec![])]);
    assert!(w.disk.ops().is_empty(), "nothing is copied");
    assert_eq!(*w.events.borrow(), [], "nor searched for");
}

#[gpui_kit::test]
fn a_label_and_a_tag_are_picked_up_once_that_was_chosen_and_a_click_still_searches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, label, tag) = marked(cx, false);
    let is_dragged = |w: &mut World| w.cx.update(|_, cx| dragged_mark::is_dragged(cx));
    let none = Modifiers::none();
    for drag in [false, true] {
        w.cx.update(|_, cx| state::update(cx, |s| s.marks.drag = drag));
        for place in [("label", label), ("tag", tag)] {
            let from = w.bounds_of(place).center();
            let away = from + point(px(0.), px(40.));
            w.cx.simulate_mouse_down(from, MouseButton::Left, none);
            w.cx.simulate_mouse_move(away, MouseButton::Left, none);
            assert_eq!(is_dragged(&mut w), drag, "{place:?}");
            w.cx.simulate_mouse_up(away, MouseButton::Left, none);
            assert!(!is_dragged(&mut w));
        }
        assert_eq!(*w.events.borrow(), []);
    }
    w.click("Work");
    assert_eq!(*w.events.borrow(), [SidebarEvent::RunSavedSearch(tag_search("Work"))]);
}

/// The window that answers a program's dialog keeps no labels, and its sidebar is there to go to a folder.
#[gpui_kit::test]
fn beside_a_programs_dialog_nothing_is_marked_by_dragging(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, label, _) = marked(cx, true);
    let offer = Offer {
        folders: Offered::default(),
        program: "Word".into(),
    };
    w.sidebar.update(&mut w.cx, |sidebar, cx| {
        sidebar.offer = Some(offer);
        cx.notify();
    });
    let answers = DropAnswers::default();
    w.drag_over(&answers, &[PathBuf::from(r"D:\Inbox\a.txt")], ("label", label));
    assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None));
}
