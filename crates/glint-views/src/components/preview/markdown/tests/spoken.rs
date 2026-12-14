//! What a screen reader finds of a document.

use super::*;
use gpui_kit::test::ElementSnapshot;

/// What is on screen of the document `text`, as a screen reader is told of it.
fn told(cx: &mut TestAppContext, text: &str) -> Vec<ElementSnapshot> {
    let (view, mut visual) = open(cx, "C:\\docs\\a.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::frames(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.elements().into_iter().filter(|e| e.role().is_some()).collect()
    })
}

/// The names of those of `told` with the role `role`.
fn names(told: &[ElementSnapshot], role: Role) -> Vec<&str> {
    let found = told.iter().filter(|e| e.role() == Some(role));
    found.filter_map(|e| e.label()).collect()
}

#[gpui_kit::test]
fn each_block_says_what_it_is_and_its_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let told = told(
        cx,
        "# A *title*\n\nSome `code` and a [link](x.md).\n\n## Below\n\n> A quote\n\n- [x] done\n- [ ] open\n- item\n\n```\nlet a;\n```\n\n| Name | Size |\n| --- | --- |\n| a | 1 |\n",
    );
    assert_eq!(names(&told, Role::Document), ["a.md"]);
    assert_eq!(names(&told, Role::Heading), ["A title", "Below"]);
    let texts: Vec<_> = told.iter().filter(|e| e.role() == Some(Role::Label)).collect();
    let expected = ["Some code and a link.", "A quote", "done", "open", "item"];
    assert_eq!(texts.iter().filter_map(|e| e.label()).collect::<Vec<_>>(), expected);
    // Windows is told a plain text as the value of its element: its name is never asked for.
    assert_eq!(texts.iter().filter_map(|e| e.value()).collect::<Vec<_>>(), expected);
    assert_eq!(names(&told, Role::Code), ["let a;"]);
    assert_eq!(names(&told, Role::ColumnHeader), ["Name", "Size"]);
    assert_eq!(names(&told, Role::Cell), ["a", "1"]);
    let count = |role| told.iter().filter(|e| e.role() == Some(role)).count();
    assert_eq!((count(Role::Table), count(Role::Row)), (1, 2));
    assert_eq!((count(Role::List), count(Role::Blockquote)), (1, 1));
    let tasks = told.iter().filter(|e| e.role() == Some(Role::ListItem));
    assert_eq!(
        tasks.map(ElementSnapshot::checked).collect::<Vec<_>>(),
        [Some(true), Some(false), None]
    );
}

#[gpui_kit::test]
fn a_block_is_told_inside_the_one_that_holds_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let told = told(cx, "> [!TIP]\n> - one\n>\n>   1. two\n\n<div>\n\nthree\n\n</div>\n");
    let path = |of: &dyn Fn(&ElementSnapshot) -> bool| {
        let found = told.iter().find(|e| of(e));
        found.expect("it is there").path().to_vec()
    };
    let label = |words: &'static str| path(&move |e| e.role() == Some(Role::Label) && e.label() == Some(words));
    let alert = path(&|e| e.role() == Some(Role::Group));
    let list = path(&|e| e.role() == Some(Role::List));
    assert!(label("Tip").starts_with(&alert));
    assert!(list.starts_with(&alert) && label("one").starts_with(&list) && label("two").starts_with(&list));
    assert!(!label("three").starts_with(&alert));
}

#[gpui_kit::test]
fn pictures_are_told_by_their_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // On their own each is an element, and in a text its words are part of it.
    let told = told(
        cx,
        "![Build](https://example.com/a.svg) [![Docs](https://example.com/b.svg)](https://example.com/docs)\n\nPress ![the button](button.png) twice.\n",
    );
    assert_eq!(names(&told, Role::Link), ["Build", "Docs"]);
    assert_eq!(names(&told, Role::Label), ["Press the button twice."]);
}
