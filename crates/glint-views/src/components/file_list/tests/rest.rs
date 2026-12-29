//! Do the rest in the list: the names it offers stand after the names the rows have, until Escape.

use super::*;

const PHOTOS: &str = "C:\\photos";

/// `C:\photos` with five photos of a camera and a note.
fn photos() -> FakeDisk {
    let disk = FakeDisk::new();
    let mut items = vec![file(PHOTOS, "notes.txt", 1, 0)];
    items.extend((412..417).map(|n| file(PHOTOS, &format!("IMG_0{n}.jpg"), 100, 0)));
    disk.folder(PHOTOS, items);
    disk
}

impl Ui {
    /// Renames `from` to `to`, as the rename box does on Enter.
    fn rename_by_hand(&mut self, from: &str, to: &str) {
        let path = Path::new(PHOTOS).join(from);
        let renaming = self.explorer.update(&mut self.visual, |e, cx| {
            e.begin_rename(Some(&path), cx);
            e.commit_rename_in(e.active_tab_id(), to, cx)
        });
        assert!(self.visual.foreground_executor().block_test(renaming), "{from} to {to}");
        self.frame();
    }

    /// What the rows say of the names they are offered, by the row's place in the list.
    fn ghosts(&mut self) -> Vec<(usize, String)> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let said = |i: usize| Some((i, window.try_find(("file-list-rest", i))?.label()?.to_owned()));
            (0..8).filter_map(said).collect()
        })
    }
}

#[gpui_kit::test]
fn two_renames_by_hand_show_the_rest_their_names_until_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &photos(), PHOTOS);
    ui.rename_by_hand("IMG_0412.jpg", "Paris 0412.jpg");
    assert_eq!(ui.ghosts(), [], "one rename is no rule");
    ui.rename_by_hand("IMG_0413.jpg", "Paris 0413.jpg");
    until(&mut ui, "the offered names", |ui| !ui.ghosts().is_empty());
    let names = ["Paris 0414.jpg", "Paris 0415.jpg", "Paris 0416.jpg"];
    let offered: Vec<(usize, String)> = (0..3).map(|i| (i, format!("New name: {}", names[i]))).collect();
    assert_eq!(ui.ghosts(), offered);
    // The rows are still named as their files are.
    let labels = ui.labels();
    assert_eq!(
        labels[..4],
        ["IMG_0414.jpg", "IMG_0415.jpg", "IMG_0416.jpg", "notes.txt"]
    );

    // Escape turns the offer down, and only that: the file renamed last is still selected.
    ui.press("escape");
    assert_eq!(ui.ghosts(), []);
    assert_eq!(ui.selected(), ["Paris 0413.jpg"]);
    ui.press("escape");
    assert_eq!(ui.selected(), Vec::<String>::new());
}
