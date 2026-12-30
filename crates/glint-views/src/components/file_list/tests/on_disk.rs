//! What files and folders take up on the disk (#167): a column, its rows and the header's menu.

use super::*;
use crate::explorer::Measured;
use glint_core::sizes::SizesOnDisk;
use glint_model::entries::{FileEntry, OnDisk};

/// `C:\x` with a file that takes up more than its size, and one that is only in the cloud.
fn disk() -> FakeDisk {
    let taking = |entry: FileEntry, bytes| FileEntry {
        on_disk: OnDisk::of(bytes),
        ..entry
    };
    let disk = small_disk();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            taking(file("C:\\x", "alpha.txt", 100, 0), 4096),
            taking(file("C:\\x", "cloud.txt", 20_000, 0), 0),
        ],
    );
    disk
}

/// What measuring `C:\x` gives.
fn measured(on_disk: SizesOnDisk) -> Measured {
    Measured {
        total: 20_101,
        sizes: vec![("docs".into(), 1)],
        on_disk: Some(on_disk),
        elapsed: 1.,
        engine: "index".into(),
    }
}

impl Ui {
    fn say_on_disk(&mut self, on: bool) {
        self.visual
            .update(|_, cx| state::update(cx, |settings| settings.say_on_disk(on)));
        self.frame();
    }

    fn measure(&mut self) {
        let explorer = self.explorer.clone();
        self.visual.update(|_, cx| explorer.update(cx, Explorer::calc_sizes));
        self.frame();
    }

    /// The header menu's rows for columns, or below its submenu `name`.
    fn header_rows(&mut self, name: Option<&str>) -> Vec<String> {
        use crate::components::menus::Node;
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.right_click("file-list-header", cx);
        });
        self.frame();
        let menu = self
            .list
            .read_with(&self.visual, |list, _| list.header_menu_view().cloned());
        let menu = menu.expect("the header's menu opened");
        let mut nodes = menu.read_with(&self.visual, |menu, _| menu.nodes().to_vec());
        if let Some(name) = name {
            nodes = nodes
                .into_iter()
                .find_map(|node| match node {
                    Node::Menu { label, items, .. } if label == name => Some(items),
                    _ => None,
                })
                .unwrap_or_default();
        }
        self.list.update(&mut self.visual, FileList::close_header_menu);
        nodes
            .into_iter()
            .filter_map(|node| match node {
                Node::Item(entry) => Some(entry.label.to_string()),
                _ => None,
            })
            .collect()
    }
}

#[gpui_kit::test]
fn rows_say_what_they_take_up_on_the_disk_beside_their_size_where_settings_has_it_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.set_measured("C:\\x", measured(SizesOnDisk::Reading));
    let mut ui = open(cx, &disk, "C:\\x");
    assert_eq!(ui.role_of("Size on disk"), None);
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B"));
    ui.say_on_disk(true);
    assert_eq!(ui.role_of("Size on disk"), ui.role_of("Size"));
    assert_eq!(ui.said(0).as_deref(), Some("File folder"));
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B, 4.0 KB on disk"));
    assert_eq!(
        ui.said(2).as_deref(),
        Some("TXT file, 20 KB, 0 B on disk"),
        "in the cloud"
    );
    // A folder says it once it has been measured and read.
    ui.measure();
    assert_eq!(ui.said(0).as_deref(), Some("File folder, 1 B"));
    let sizes = vec![8192];
    disk.set_measured("C:\\x", measured(SizesOnDisk::Known { total: 12_288, sizes }));
    ui.measure();
    assert_eq!(ui.said(0).as_deref(), Some("File folder, 1 B, 8.0 KB on disk"));
    // Without its column, a row doesn't say it.
    set_columns(&mut ui, vec![ColumnId::Size]);
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B"));
}

#[gpui_kit::test]
fn the_headers_menu_has_the_size_on_disk_where_settings_has_it_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let on_disk = "Size on disk".to_string();
    assert!(!ui.header_rows(None).contains(&on_disk));
    assert!(!ui.header_rows(Some("Sort by")).contains(&on_disk));
    ui.say_on_disk(true);
    assert!(ui.header_rows(None).contains(&on_disk));
    ui.header_menu(&["Sort by", "Size on disk"]);
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    let key = SortKey::OnDisk;
    assert_eq!(sort, Some(Sort { key, desc: true }));
    assert_eq!(ui.labels(), ["docs", "alpha.txt", "cloud.txt"]);
    ui.header_menu(&["Size on disk"]);
    let columns = vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size];
    assert_eq!(ui.events().last(), Some(&FileListEvent::SetColumns { columns }));
}
