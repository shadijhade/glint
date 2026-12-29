//! Do the rest: the offered names are given in one batch, with one Undo after.

use super::super::rest::do_the_rest_with;
use super::*;
use std::path::Path;

const PHOTOS: &str = "C:\\photos";

/// An explorer on `C:\photos` with five photos of a camera, two of them renamed by hand.
fn two_renamed(cx: &mut VisualTestContext) -> Entity<explorer::Explorer> {
    let disk = FakeDisk::new();
    let photos = (412..417).map(|n| file(PHOTOS, &format!("IMG_0{n}.jpg"), 100, 0));
    disk.folder(PHOTOS, photos.collect());
    let explorer = cx.update(|_, cx| {
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx)
    });
    let going = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path(PHOTOS), explorer::NavOptions::default(), cx)
    });
    assert!(cx.foreground_executor().block_test(going));
    for (from, to) in [("IMG_0412.jpg", "Paris 0412.jpg"), ("IMG_0413.jpg", "Paris 0413.jpg")] {
        let renaming = explorer.update(cx, |e, cx| {
            e.begin_rename(Some(&Path::new(PHOTOS).join(from)), cx);
            e.commit_rename_in(e.active_tab_id(), to, cx)
        });
        assert!(cx.foreground_executor().block_test(renaming), "{from} to {to}");
        cx.run_until_parked();
    }
    explorer
}

#[gpui_kit::test]
fn the_offered_names_are_given_at_once_and_taken_back_as_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let explorer = two_renamed(&mut visual);
    let tab = explorer.read_with(&visual, |e, _| e.active_tab_id());
    assert_eq!(
        explorer.read_with(&visual, |e, _| e.rest_of(tab).map(|offer| offer.names.len())),
        Some(3)
    );

    // The offer is said, with the button that takes it.
    visual.update(|window, cx| crate::notices::rest(tab, window, cx));
    settle(&mut visual, "the offer", |cx| has(cx, "Rename (Ctrl+D)"));
    assert_eq!(testing::notices(&mut visual), 1);

    let fake = Fake::default();
    assert!(visual.update(|window, cx| do_the_rest_with(tab, &fake.source(), window, cx)));
    settle(&mut visual, "the rename", |_| !fake.batches().is_empty());
    let batches = fake.batches();
    let pairs: Vec<(&str, &str)> = batches[0].iter().map(|p| (p.from.as_str(), p.to.as_str())).collect();
    assert_eq!(
        pairs,
        [
            ("C:\\photos\\IMG_0414.jpg", "C:\\photos\\Paris 0414.jpg"),
            ("C:\\photos\\IMG_0415.jpg", "C:\\photos\\Paris 0415.jpg"),
            ("C:\\photos\\IMG_0416.jpg", "C:\\photos\\Paris 0416.jpg"),
        ]
    );
    settle(&mut visual, "the notification", |cx| has(cx, "Undo"));
    assert_eq!(
        next_undo(&mut visual, &explorer),
        Some(explorer::UndoWhat::BatchRename(3))
    );
    // It was taken: there is nothing more to do, and nothing more is said of it.
    assert!(explorer.read_with(&visual, |e, _| e.rest_of(tab).is_none()));
    assert!(!visual.update(|window, cx| do_the_rest_with(tab, &fake.source(), window, cx)));
    assert_eq!(fake.batches().len(), 1);
    visual.update(|window, cx| crate::notices::rest(tab, window, cx));
    settle(&mut visual, "the offer to go", |cx| !has(cx, "Rename (Ctrl+D)"));
}

#[gpui_kit::test]
fn nothing_offered_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (explorer, _runner) = with_explorer(&mut visual);
    let tab = explorer.read_with(&visual, |e, _| e.active_tab_id());
    let fake = Fake::default();
    assert!(!visual.update(|window, cx| do_the_rest_with(tab, &fake.source(), window, cx)));
    visual.run_until_parked();
    assert!(fake.batches().is_empty());
}
