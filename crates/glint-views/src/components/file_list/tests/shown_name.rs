//! Issue #190: names without their extension, in the list.

use super::*;
use crate::components::shown_name;

#[gpui_kit::test]
fn names_can_be_without_their_extension_where_that_misleads_nobody(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let whole = ["invoice.pdf.exe", "model.dwg", "Notes.txt", "Version 1.2"];
    let disk = FakeDisk::new();
    disk.folder("C:\\r", whole.iter().map(|name| file("C:\\r", name, 1, 0)).collect());
    let mut ui = open(cx, &disk, "C:\\r");
    ui.visual
        .update(|_, cx| shown_name::init_with(|| ["dwg".to_owned()].into(), cx));
    assert_eq!(ui.labels(), whole);
    let hide = |ui: &mut Ui, hides: bool| {
        ui.visual
            .update(|_, cx| state::update(cx, |s| s.naming.hides_extensions = hides));
    };
    hide(&mut ui, true);
    assert_eq!(
        ui.labels()[1..3],
        ["model.dwg", "Notes"],
        "what Windows knows isn't read yet"
    );
    ui.frame();
    assert_eq!(ui.labels(), ["invoice.pdf.exe", "model", "Notes", "Version 1.2"]);
    // A name that isn't all there has the whole one in its tooltip, and in the box that renames it.
    for (i, has_a_tip) in [(1, true), (3, false)] {
        let row = ui.row_at(i);
        let name = point(row.left() + px(50.), row.center().y);
        assert_eq!(testing::has_a_tip(&mut ui.visual, name), has_a_tip, "{i}");
    }
    ui.begin_rename("C:\\r\\Notes.txt");
    let typed = ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let input = window.find_by_label("New name");
        input.value().map(str::to_string)
    });
    assert_eq!(typed.as_deref(), Some("Notes.txt"));
    ui.close_rename();
    hide(&mut ui, false);
    assert_eq!(ui.labels(), whole);
}
