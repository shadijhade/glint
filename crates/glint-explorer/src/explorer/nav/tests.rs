use super::*;
use glint_model::entries::{RawEntry, with_details};
use std::path::Path;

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
