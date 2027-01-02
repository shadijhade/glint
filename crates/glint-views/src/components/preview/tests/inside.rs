//! The list of what is in a folder, on its card.

use super::*;
use crate::components::preview::cards::FolderCard;
use glint_model::store::ViewMode;

/// Shows the card of a folder that holds `items`, made for its path.
fn look_into(env: &mut Env, items: impl FnOnce(&str) -> Vec<FileEntry>) -> String {
    let sub = env.path("sub");
    env.disk.folder(&sub, items(&sub));
    env.select("sub");
    sub
}

/// Whether the row `row` of the list is drawn.
fn has_row(env: &mut Env, row: usize) -> bool {
    let id = ("preview-inside-row", row);
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

/// The folder the tab is in, and what is selected there.
fn stands(env: &Env) -> (String, Vec<PathBuf>) {
    env.explorer.read_with(&env.visual, |explorer, _| {
        let tab = explorer.active_tab().expect("a tab is open");
        (tab.location.text().into_owned(), explorer.selected_paths())
    })
}

#[gpui_kit::test]
fn a_folder_lists_what_is_in_it_and_a_click_goes_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let sub = look_into(&mut env, |sub| {
        let mut hidden = file(sub, "a.tmp", 10, 1);
        hidden.attrs |= attr::HIDDEN;
        vec![folder(sub, "Letters"), hidden, file(sub, "plan.txt", 2_048, 1)]
    });
    assert!(env.has("1 folder and 2 files"), "the counts are on the card as before");
    assert!(env.has("Letters") && env.has("plan.txt"));
    assert!(!env.has("a.tmp"), "it is hidden in the folder too");
    env.click(("preview-inside-row", 1_usize));
    env.settle();
    assert_eq!(stands(&env), (sub.clone(), vec![Path::new(&sub).join("plan.txt")]));
}

/// A folder that holds a file and a folder, which has two files in it. Gives the paths of both folders.
fn look_into_nested(env: &mut Env) -> (String, String) {
    let sub = look_into(env, |sub| vec![folder(sub, "Letters"), file(sub, "plan.txt", 2_048, 1)]);
    let letters = format!("{sub}\\Letters");
    env.disk.folder(&letters, files_in(&letters, &["a.txt", "b.txt"]));
    (sub, letters)
}

fn files_in(folder: &str, names: &[&str]) -> Vec<FileEntry> {
    names.iter().map(|name| file(folder, name, 10, 1)).collect()
}

/// What the lines of the list in the pane say, from the top.
fn lines(env: &mut Env) -> Vec<String> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let line = |row: usize| window.try_find(("preview-inside-row", row));
        (0..)
            .map_while(line)
            .map(|line| line.label().unwrap_or_default().to_owned())
            .collect()
    })
}

/// [#228](https://github.com/shadijhade/glint/issues/228)
#[gpui_kit::test]
fn a_folder_opens_right_in_the_list_and_a_click_on_what_is_in_it_goes_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (_, letters) = look_into_nested(&mut env);
    let arrow = ("preview-inside-arrow", 0_usize);
    let before = stands(&env);
    assert_eq!(lines(&mut env), ["Letters", "plan.txt"]);
    env.click(arrow);
    env.settle();
    assert_eq!(lines(&mut env), ["Letters", "a.txt", "b.txt", "plan.txt"]);
    assert_eq!(stands(&env), before, "the tab stays where it is");
    env.click(arrow);
    assert_eq!(lines(&mut env), ["Letters", "plan.txt"]);
    env.click(arrow);
    env.settle();
    env.click(("preview-inside-row", 2_usize));
    env.settle();
    assert_eq!(stands(&env), (letters.clone(), vec![Path::new(&letters).join("b.txt")]));
}

#[gpui_kit::test]
fn a_folder_with_nothing_in_it_says_so_in_the_list_and_so_does_one_that_cannot_be_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (_, letters) = look_into_nested(&mut env);
    for (is_there, says) in [(true, "Empty"), (false, "Can't look inside")] {
        if is_there {
            env.disk.folder(&letters, Vec::new());
        } else {
            env.disk.remove(&letters);
        }
        env.click(("preview-inside-arrow", 0_usize));
        env.settle();
        assert_eq!(lines(&mut env), ["Letters", says, "plan.txt"]);
        env.click(("preview-inside-arrow", 0_usize));
    }
}

#[gpui_kit::test]
fn the_arrows_to_the_sides_open_and_close_the_folders_of_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    look_into_nested(&mut env);
    env.look();
    let list = env.looked_as::<FolderCard>();
    let list = list.read_with(&env.visual, |card, _| card.list().expect("what is in it is listed"));
    env.focus(&list);
    // Into a folder is the way that the text runs.
    for (rtl, into, out) in [(false, "right", "left"), (true, "left", "right")] {
        testing::set_rtl(rtl);
        env.press("home");
        let heard = [into, into, out, out, out, "down"].map(|key| {
            env.press(key);
            env.settle();
            let heard = testing::heard(&mut env.visual);
            heard.split(',').next().unwrap_or_default().to_owned()
        });
        testing::set_rtl(false);
        assert_eq!(
            heard,
            ["Letters", "a.txt", "Letters", "Letters", "Letters", "plan.txt"],
            "{into}"
        );
    }
    assert_eq!(
        env.looked_at().as_deref(),
        Some("sub"),
        "they don't go on to the next item"
    );
}

/// Delete would be for the whole folder that is looked at.
#[gpui_kit::test]
fn an_item_of_the_list_is_copied_and_delete_does_nothing_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (sub, letters) = look_into_nested(&mut env);
    for (looks, name) in [(false, "a.txt"), (true, "b.txt")] {
        let card = if looks {
            env.look();
            env.looked_as::<FolderCard>()
        } else {
            let view = env.entry_view().expect("the folder is previewed");
            let card = view.read_with(&env.visual, |view, _| view.body_view());
            card.downcast::<FolderCard>().expect("it has a folder's card")
        };
        let list = card.read_with(&env.visual, |card, _| card.list().expect("what is in it is listed"));
        env.focus(&list);
        env.press("right");
        env.settle();
        for key in std::iter::repeat_n("down", 1 + usize::from(looks)).chain(["ctrl-c", "delete"]) {
            env.press(key);
            env.settle();
        }
        let copied = env.disk.clipboard().expect("a file is on the clipboard");
        assert_eq!(copied.paths, [Path::new(&letters).join(name)]);
        assert!(env.disk.bin_names().is_empty() && env.disk.exists(&sub));
        assert_eq!(env.dialog_open(), looks);
    }
}

/// Whether the menu that is open has a row called `name`.
fn menu_has(env: &mut Env, name: &str) -> bool {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let named = window.find_all_by_label(name);
        named.iter().any(|row| row.role() == Some(Role::MenuItem))
    })
}

#[gpui_kit::test]
fn an_item_of_the_list_has_a_menu_with_the_right_button_and_by_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (sub, letters) = look_into_nested(&mut env);
    env.click(("preview-inside-arrow", 0_usize));
    env.settle();
    let of_file = ["Open", "Open file location", "Copy", "Copy path", "Properties"];
    let row = testing::by_id(&mut env.visual, ("preview-inside-row", 1_usize));
    env.right_click_on(&row);
    for name in of_file {
        assert!(menu_has(&mut env, name), "{name}");
    }
    assert!(
        !menu_has(&mut env, "Open in new tab") && !menu_has(&mut env, "File X-Ray"),
        "the preview's own menu stays shut"
    );
    env.choose("Copy path");
    assert_eq!(
        testing::clipboard_text(&mut env.visual),
        Some(format!("{letters}\\a.txt"))
    );
    // The keys are on that line now.
    env.press("up");
    env.press("shift-f10");
    assert!(menu_has(&mut env, "Open in new tab"));
    env.choose("Copy");
    env.settle();
    let copied = env.disk.clipboard().expect("a folder is on the clipboard");
    assert_eq!(copied.paths, [PathBuf::from(&letters)]);
    let row = testing::by_id(&mut env.visual, ("preview-inside-row", 3_usize));
    env.right_click_on(&row);
    env.choose("Open file location");
    env.settle();
    assert_eq!(stands(&env), (sub.clone(), vec![Path::new(&sub).join("plan.txt")]));
}

/// Something in the folder changed, which makes its entry another, or something further in, which doesn't.
#[gpui_kit::test]
fn what_is_open_in_the_list_stays_so_and_follows_what_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (sub, letters) = look_into_nested(&mut env);
    env.click(("preview-inside-arrow", 0_usize));
    env.settle();
    env.disk
        .folder(&letters, files_in(&letters, &["a.txt", "b.txt", "c.txt"]));
    env.explorer.update(&mut env.visual, |explorer, cx| {
        explorer.refresh(cx);
    });
    env.settle();
    assert_eq!(lines(&mut env), ["Letters", "a.txt", "b.txt", "c.txt", "plan.txt"]);

    let mut inside = vec![folder(&sub, "Letters")];
    inside.extend(files_in(&sub, &["new.txt", "plan.txt"]));
    env.disk.folder(&sub, inside);
    let mut changed = folder(&env.folder, "sub");
    changed.modified += 60_000;
    env.disk.folder(&env.folder, vec![changed]);
    env.explorer
        .update(&mut env.visual, |explorer, cx| explorer.reload(None, cx).detach());
    env.settle();
    assert_eq!(
        lines(&mut env),
        ["Letters", "a.txt", "b.txt", "c.txt", "new.txt", "plan.txt"]
    );
}

/// Bug: nothing showed the rest of a name that was cut.
#[gpui_kit::test]
fn a_name_that_is_cut_is_whole_in_its_tooltip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let long = format!("{}.txt", "a long name".repeat(30));
    look_into(&mut env, |sub| {
        vec![file(sub, &long, 1, 1), file(sub, "plan.txt", 1, 1)]
    });
    assert!(env.has("plan.txt"));
    for (row, is_cut) in [(0_usize, true), (1, false)] {
        let id = ("preview-inside-row", row);
        let at = env.visual.update(|window, _| window.find(id).bounds().center());
        assert_eq!(testing::has_a_tip(&mut env.visual, at), is_cut, "{row}");
    }
}

#[gpui_kit::test]
fn quick_look_scrolls_the_list_and_enter_on_an_item_goes_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let sub = look_into(&mut env, |sub| {
        (0..1_200).map(|n| file(sub, &format!("{n:04}.txt"), 10, 1)).collect()
    });
    env.look();
    let list = env.looked_as::<FolderCard>();
    let list = list.read_with(&env.visual, |card, _| card.list().expect("what is in it is listed"));
    // The pane under Quick Look has a list of its own, which stays where it is.
    let top = |env: &Env| list.read_with(&env.visual, |list, _| list.top());
    assert_eq!(top(&env), px(0.));
    env.press("pagedown");
    assert!(top(&env) < px(0.));

    env.focus(&list);
    env.press("end");
    assert!(has_row(&mut env, 1_000), "the last line counts what isn't listed");
    assert_eq!(list.read_with(&env.visual, |list, _| list.more()), 200);
    env.press("up");
    let heard = testing::heard(&mut env.visual);
    assert!(heard.starts_with("0998.txt, ListBoxOption"), "{heard}");
    env.press("enter");
    env.settle();
    assert!(!env.dialog_open());
    assert_eq!(stands(&env), (sub.clone(), vec![Path::new(&sub).join("0998.txt")]));
}

#[gpui_kit::test]
fn a_folder_is_only_a_card_where_there_is_no_list_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    look_into(&mut env, |sub| vec![file(sub, "plan.txt", 10, 1)]);
    assert!(env.has_id("preview-inside"));
    // In a low room there is none for a list.
    env.visual.simulate_resize(size(px(900.), px(230.)));
    assert!(!env.has_id("preview-inside") && env.has_id("preview-folder"));
    env.visual.simulate_resize(size(px(900.), px(700.)));
    assert!(env.has_id("preview-inside"));
    // The Columns view lists the folder beside the pane.
    env.explorer.update(&mut env.visual, |explorer, cx| {
        explorer.set_view(ViewMode::Columns, None, cx);
        explorer.select_only(None, cx);
    });
    env.settle();
    env.select("sub");
    assert!(!env.has_id("preview-inside") && env.has_id("preview-folder"));
}

/// In a narrow pane the card's words have all of its width, under the picture, and the list is under them.
#[gpui_kit::test]
fn in_a_narrow_pane_a_folders_words_are_under_its_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    look_into(&mut env, |sub| vec![file(sub, "plan.txt", 10, 1)]);
    // Whether there is a list, and where in the card its words begin.
    let mut card = |wide: f32, high: f32| {
        env.visual.simulate_resize(size(px(wide), px(high)));
        env.settle();
        let list = env.has_id("preview-inside");
        let card = testing::by_id(&mut env.visual, "preview-folder").bounds();
        let words = testing::by_id(&mut env.visual, "preview-folder-counts").bounds();
        (list, words.origin - card.origin)
    };
    let picture = px(80.);
    let (list, at) = card(300., 700.);
    assert!(list && at.x > picture && at.y < picture, "{at:?}");
    let (list, at) = card(180., 700.);
    assert!(list && at.x < picture && at.y > picture, "{at:?}");
    // In a lower room there is none for a list under all that.
    assert!(!card(180., 400.).0 && card(300., 400.).0);
}

/// One that Windows can count and not list shows its card, with nothing to wait for.
#[gpui_kit::test]
fn a_folder_that_could_not_be_read_ahead_has_no_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.disk.remove(&env.path("sub"));
    env.select("sub");
    assert!(env.has("1 folder and 2 files"));
    assert!(!env.has_id("preview-inside"));
}
