//! Groups that fold, in the list.

use super::*;

/// Two folders and three files of two types in `C:\x`, grouped by type: `d1 d2`, `a.txt b.txt` and `c.png`.
fn grouped(cx: &mut TestAppContext) -> Ui {
    let disk = FakeDisk::new();
    let files = ["a.txt", "b.txt", "c.png"].map(|name| file("C:\\x", name, 1, 0));
    let folders = ["d1", "d2"].map(|name| folder("C:\\x", name));
    disk.folder("C:\\x", folders.into_iter().chain(files).collect());
    let mut ui = open(cx, &disk, "C:\\x");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_group(GroupBy::Type, cx));
    ui.frame();
    ui
}

impl Ui {
    /// Which group `name` is in, counted from the top.
    fn group_of(&self, name: &str) -> usize {
        self.explorer.read_with(&self.visual, |e, _| {
            let rows = &e.active_tab().expect("a tab").rows;
            let at = rows.iter().position(|entry| entry.name == name).expect("a row");
            let of =
                |header: &glint_model::groups::GroupHeader| (header.first..header.first + header.count).contains(&at);
            rows.headers().iter().position(of).expect("a group")
        })
    }

    fn click_on(&mut self, id: &'static str, group: usize) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click((id, group), cx);
        });
        self.frame();
    }

    /// A press of the right button on the title of `group`.
    fn right_click_title(&mut self, group: usize) {
        let at = testing::by_id(&mut self.visual, ("file-group-title", group))
            .bounds()
            .center();
        self.visual
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        self.visual
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.frame();
    }

    fn has_title_menu(&self) -> bool {
        self.list.read_with(&self.visual, |list, _| list.title_menu.is_some())
    }
}

#[gpui_kit::test]
fn the_arrow_of_a_title_folds_its_group_and_says_whether_it_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    let all = ui.labels();
    let texts = ui.group_of("a.txt");
    ui.click(all.iter().position(|name| name == "c.png").expect("it is there"));
    let selected = ui.selected();
    let arrow = |ui: &mut Ui| {
        let arrow = testing::by_id(&mut ui.visual, ("file-group-arrow", texts));
        (arrow.role(), arrow.label().map(str::to_owned), arrow.expanded())
    };
    let button = |name: &str, open| (Some(Role::Button), Some(name.to_owned()), Some(open));
    assert_eq!(arrow(&mut ui), button("Collapse group", true));
    ui.click_on("file-group-arrow", texts);
    assert_eq!(arrow(&mut ui), button("Expand group", false));
    let left: Vec<String> = ["d1", "d2", "c.png"].map(String::from).into();
    assert_eq!(ui.labels(), left);
    assert_eq!(ui.selected(), selected, "folding selects nothing");
    let title = testing::by_id(&mut ui.visual, ("file-group", texts));
    assert_eq!(
        title.description(),
        Some("2 items · 2 B"),
        "it still says how many there are"
    );
    ui.click_on("file-group-arrow", texts);
    assert_eq!(ui.labels(), all);
    // The words still select it, folded or not.
    ui.click_on("file-group-arrow", texts);
    ui.click_on("file-group-title", texts);
    assert_eq!(ui.selected(), ["a.txt", "b.txt"]);
}

#[gpui_kit::test]
fn the_keyboard_stops_once_on_a_folded_group_and_folds_with_the_arrows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    let names = ui.labels();
    let texts = ui.group_of("a.txt");
    let first = names.iter().position(|name| name == "a.txt").expect("it is there");
    ui.click(first);
    ui.press("left");
    assert!(!ui.labels().contains(&"a.txt".to_owned()));
    assert_eq!(
        (ui.selected(), ui.focused()),
        (Vec::new(), Some("a.txt".into())),
        "the keyboard is on the title"
    );
    // One key goes past it either way, and one comes back.
    ui.press("up");
    assert_eq!(ui.selected(), [names[first - 1].clone()]);
    ui.press("down");
    assert_eq!(ui.selected(), Vec::<String>::new());
    // Enter, Space and the other arrow unfold it.
    for key in ["enter", "space", "right"] {
        ui.press(key);
        assert_eq!(ui.labels(), names, "{key}");
        assert_eq!(ui.selected(), ["a.txt"], "{key}");
        ui.press("left");
        assert_eq!(ui.labels().len(), names.len() - 2, "{key}");
    }
    // Typing a name in it unfolds it, and so does Shift with what it takes in.
    ui.press("b");
    assert_eq!((ui.labels(), ui.selected()), (names.clone(), vec!["b.txt".into()]));
    ui.press("left");
    ui.press("up");
    ui.press("shift-down");
    assert_eq!(ui.selected(), [names[first - 1].as_str(), "a.txt", "b.txt"]);
    assert_eq!(ui.labels().len(), names.len() - 2, "a whole group stays folded");
    // In a mirrored window Left and Right change places.
    ui.press("escape");
    ui.click_on("file-group-arrow", texts);
    ui.click(first);
    testing::mirror(&mut ui.visual, true);
    ui.press("right");
    let is_folded = !ui.labels().contains(&"a.txt".to_owned());
    testing::mirror(&mut ui.visual, false);
    assert!(is_folded);
}

#[gpui_kit::test]
fn a_titles_menu_folds_all_groups_and_has_the_keys_while_it_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    let texts = ui.group_of("a.txt");
    ui.right_click_title(texts);
    assert!(ui.has_title_menu());
    let menus = |ui: &Ui| {
        let events = ui.events();
        events
            .iter()
            .any(|event| matches!(event, FileListEvent::ContextMenu { .. }))
    };
    assert!(!menus(&ui), "not the folder's menu too");
    testing::click_label(&mut ui.visual, "Collapse all groups");
    ui.frame();
    assert!(!ui.has_title_menu());
    assert_eq!(ui.labels(), Vec::<String>::new());
    // The menu key has it on a folded title, and Enter chooses in it.
    ui.press("home");
    ui.press("shift-f10");
    assert!(ui.has_title_menu() && !menus(&ui));
    ui.press("enter");
    assert!(!ui.has_title_menu());
    assert_eq!(ui.labels(), ["d1", "d2"], "the first row is Expand group");
    ui.right_click_title(texts);
    testing::click_label(&mut ui.visual, "Expand all groups");
    ui.frame();
    assert_eq!(ui.labels().len(), 5);
}

#[gpui_kit::test]
fn what_is_at_the_top_stays_there_as_groups_above_it_fold(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let folders = (0..60).map(|i| folder("C:\\g", &format!("d{i:02}")));
    let pictures = (0..60).map(|i| file("C:\\g", &format!("p{i:02}.png"), 1, 0));
    disk.folder("C:\\g", folders.chain(pictures).collect());
    let mut ui = open(cx, &disk, "C:\\g");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_group(GroupBy::Kind, cx));
    ui.frame();
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    let scroll = |ui: &mut Ui, to: f32| {
        ui.list.update(&mut ui.visual, |list, cx| {
            let handle = list.scroll.0.borrow().base_handle.clone();
            handle.set_offset(point(px(0.), px(-to)));
            cx.notify();
        });
        ui.frame();
    };
    let folders = ui.explorer.read_with(&ui.visual, |e, _| {
        e.active_tab().expect("a tab").rows.headers()[0].key.clone()
    });
    let fold = |ui: &mut Ui, folded: bool| {
        ui.explorer.update(&mut ui.visual, |e, cx| {
            e.fold_group(e.active_tab_id(), &folders, folded, cx);
        });
        ui.frame();
    };
    // Ten rows into the pictures: the sixty folders above them go.
    scroll(&mut ui, 72. * 32. + 5.);
    fold(&mut ui, true);
    assert!((top(&ui) - (12. * 32. + 5.)).abs() < 0.5, "{}", top(&ui));
    fold(&mut ui, false);
    assert!((top(&ui) - (72. * 32. + 5.)).abs() < 0.5, "{}", top(&ui));
    // In the group that folds: its title is at the top then.
    scroll(&mut ui, 20. * 32.);
    fold(&mut ui, true);
    assert!(top(&ui).abs() < 0.5, "{}", top(&ui));
}
