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
