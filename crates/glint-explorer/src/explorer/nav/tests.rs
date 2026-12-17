use super::*;
use glint_model::entries::{RawEntry, with_details};
use gpui_kit::TestAppContext;
use std::path::Path;
use std::sync::Arc;

fn entry(path: &str) -> glint_model::entries::FileEntry {
    let (dir, name) = path.rsplit_once('\\').unwrap_or(("", path));
    with_details(
        RawEntry {
            name: name.into(),
            ..Default::default()
        },
        dir,
    )
}

#[test]
fn selection_finds_paths_ignoring_case_and_trailing_separators() {
    let entries = [entry("C:\\Docs\\Report.TXT"), entry("C:\\Docs\\other.txt")];
    let found = match_selection(
        &entries,
        &["c:\\docs\\report.txt".into(), "C:\\Docs\\other.txt\\".into()],
    );
    // The path as the listing spells it, in the order asked.
    assert_eq!(found, ["C:\\Docs\\Report.TXT", "C:\\Docs\\other.txt"].map(Path::new));
    assert_eq!(
        match_selection(&entries, &["C:\\Docs\\missing.txt".into()]),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn failures_are_told_by_their_kind_and_message() {
    let select = None;
    let other = ListKind::Other;
    assert_eq!(
        failure_notice(
            ListKind::Cancelled,
            "cancelled",
            &Location::parse("C:\\a.zip"),
            TabId(1),
            select.as_ref()
        ),
        None
    );
    let locked = "It is password-protected";
    assert!(matches!(
        failure_notice(
            ListKind::Password,
            locked,
            &Location::parse("C:\\a.zip"),
            TabId(1),
            select.as_ref()
        ),
        Some(Notice::ArchivePassword { .. })
    ));
    // The kind decides, not the words.
    assert!(matches!(
        failure_notice(other, locked, &Location::parse("C:\\a.zip"), TabId(1), select.as_ref()),
        Some(Notice::CannotOpen { .. })
    ));
    assert!(matches!(
        failure_notice(
            ListKind::NoSevenZip,
            "7-Zip isn't installed",
            &Location::parse("C:\\a.iso"),
            TabId(1),
            select.as_ref()
        ),
        Some(Notice::NeedsSevenZip { .. })
    ));
    assert!(matches!(
        failure_notice(
            other,
            "7-Zip isn't installed",
            &Location::parse("C:\\a.iso"),
            TabId(1),
            select.as_ref()
        ),
        Some(Notice::CannotOpen { .. })
    ));
    assert!(matches!(
        failure_notice(
            other,
            "Access is denied",
            &Location::parse("C:\\x"),
            TabId(1),
            select.as_ref()
        ),
        Some(Notice::CannotOpen { .. })
    ));
}

#[gpui_kit::test]
fn a_superseded_listing_is_let_go_of_a_moment_later(cx: &mut TestAppContext) {
    let _guard = crate::testing::lock();
    let (explorer, _disk, _events) = crate::explorer::fake::explorer_on_disk(cx);
    let entries: Arc<[glint_model::entries::FileEntry]> = Arc::from(
        (0..5000)
            .map(|i| entry(&format!("C:\\x\\f{i}.txt")))
            .collect::<Vec<_>>(),
    );
    let tab = explorer.read_with(cx, |e, _| e.active_tab_id());
    let target = Location::parse("C:\\x");
    let options = NavOptions::default();
    let listing = Some(Listed {
        path: target.clone(),
        entries: entries.clone(),
        elapsed: 0.0,
        archive: None,
        from_index: false,
    });
    let arrival = explorer.update(cx, |e, cx| {
        let nav = Navigation {
            id: tab,
            seq: u64::MAX,
            started: Instant::now(),
            target: &target,
            options: &options,
        };
        e.plan_arrival(&nav, listing, None, cx)
    });
    assert!(arrival.is_none(), "a tab that moved on shows nothing of it");
    assert_eq!(
        Arc::strong_count(&entries),
        2,
        "a big listing is held for a background thread to free"
    );
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert_eq!(Arc::strong_count(&entries), 1);
}

#[gpui_kit::test]
fn a_second_watch_for_a_tab_is_kept_for_another_place(cx: &mut TestAppContext) {
    let _guard = crate::testing::lock();
    let (explorer, _disk, _events) = crate::explorer::fake::explorer_on_disk(cx);
    let tab = explorer.read_with(cx, |e, _| e.active_tab_id());
    let one = Location::parse("\\\\server\\one");
    let two = Location::parse("\\\\server\\two");
    let before = reload::watched();
    explorer.update(cx, |_, cx| {
        Explorer::watch_server(tab, one.clone(), cx);
        Explorer::watch_server(tab, one, cx);
        Explorer::watch_server(tab, two, cx);
    });
    assert_eq!(
        reload::watched() - before,
        2,
        "one watch for each place, not one for the tab"
    );
}
