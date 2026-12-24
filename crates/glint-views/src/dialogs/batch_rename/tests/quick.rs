//! Tests of dates with formats and of the quick names: "Rename as" in one press, and quick folders' names.

use super::super::engine::{Moment, Moments, format_moment, put_moments};
use super::super::quick::{folder_name, preview, rename_as_with};
use super::*;

/// 2024-02-29 12:34:56.789 UTC.
const LEAP_DAY: i64 = 1_709_210_096_789;

#[test]
fn a_format_writes_each_part_of_the_date_and_keeps_the_rest() {
    let at = Moment {
        year: 2026,
        month: 12,
        day: 5,
        hour: 9,
        minute: 7,
        second: 3,
    };
    assert_eq!(format_moment(at, "yyyyMMdd_HHmmss"), "20261205_090703");
    assert_eq!(format_moment(at, "yy-M-d H.m.s"), "26-12-5 9.7.3");
    assert_eq!(format_moment(at, "yyyy年MM月dd日"), "2026年12月05日");
    // A letter that stands for nothing is kept, however many there are.
    assert_eq!(format_moment(at, "~Bak_yyyyMMdd"), "~Bak_20261205");
    assert_eq!(format_moment(at, ""), "");
}

#[test]
fn a_moment_in_utc_has_its_clock_too() {
    assert_eq!(
        Moment::utc(LEAP_DAY),
        Moment {
            year: 2024,
            month: 2,
            day: 29,
            hour: 12,
            minute: 34,
            second: 56,
        }
    );
    // Before the epoch, the clock still runs forward within the day.
    assert_eq!(Moment::utc(-1000).second, 59);
    assert_eq!(Moment::utc(-1000).day, 31);
    // 0 is "unknown": the epoch itself, wherever the PC is.
    assert_eq!(Moment::local(0), Moment::utc(0));
}

#[test]
fn dates_fill_bare_or_with_a_format_and_other_braces_stay() {
    let local = Moment::local(LEAP_DAY);
    let moments = Moments {
        date: Moment::local(0),
        taken: Moment::local(0),
        now: local,
    };
    let year = local.year.to_string();
    assert_eq!(
        put_moments("{date}|{taken:yyyy}|{now:yyyy}|{other}|{now", moments),
        format!("1970-01-01|1970|{year}|{{other}}|{{now")
    );
    assert_eq!(put_moments("{now}", moments), iso_date(local));
    assert_eq!(put_moments("{{now:yyyy}}", moments), format!("{{{year}}}"));
    assert_eq!(put_moments("no braces", moments), "no braces");
}

#[test]
fn a_pattern_names_items_by_their_dates_and_the_time_now() {
    let mut photo = item("C:\\Photos", "trip.jpg");
    photo.modified = LEAP_DAY;
    let changed = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd_HHmm");
    let now = LEAP_DAY + 86_400_000;
    let today = format_moment(Moment::local(now), "yyyyMMdd");
    let sim = simulate(
        &[photo],
        &HashSet::new(),
        &rules("{now:yyyyMMdd}_{name} {date:yyyyMMdd_HHmm}"),
        None,
        None,
        now,
    );
    assert_eq!(names(&sim), [format!("{today}_trip {changed}.jpg")]);
}

#[test]
fn taken_with_a_format_falls_back_to_the_date_modified() {
    let mut photo = item("C:\\Photos", "trip.jpg");
    photo.modified = LEAP_DAY;
    let media: HashMap<String, Option<Media>> = [(
        photo.path.clone(),
        Some(Media {
            taken: Some(Moment::local(1_000_000_000_000)),
            ..Media::default()
        }),
    )]
    .into_iter()
    .collect();
    let taken = format_moment(Moment::local(1_000_000_000_000), "yyyyMMdd");
    let changed = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd");
    // With a format, it still has the files read.
    assert!(wants_details("{taken:yyyyMMdd}") && !wants_details("{date:yyyyMMdd}"));
    let pattern = rules("{taken:yyyyMMdd}");
    let read = simulate(
        std::slice::from_ref(&photo),
        &HashSet::new(),
        &pattern,
        Some(&media),
        None,
        0,
    );
    let unread = simulate(&[photo], &HashSet::new(), &pattern, None, None, 0);
    assert_eq!(names(&read), [format!("{taken}.jpg")]);
    assert_eq!(names(&unread), [format!("{changed}.jpg")]);
}

/// A photo knows the time it was where it was taken, whatever the time was here. A video knows only the moment.
#[test]
fn a_photo_was_taken_when_its_camera_says_it_was() {
    let there = "2024-06-15T23:30:00".parse().expect("it is a date");
    let taken = |ms, clock| {
        let mut details = glint_core::media::MediaDetails::default();
        (details.taken, details.clock) = (Some(ms), clock);
        Media::from(details).taken
    };
    // Twelve hours on from there, by this PC: another day in most of its zones.
    let photo = taken(1_718_537_400_000.0, Some(there)).expect("it says when");
    assert_eq!(format_moment(photo, "yyyyMMdd_HHmmss"), "20240615_233000");
    let video = taken(1_718_537_400_000.0, None);
    assert_eq!(video, Some(Moment::local(1_718_537_400_000)));
    assert_eq!(taken(f64::NAN, None), None);
}

#[test]
fn a_menu_row_previews_the_first_items_new_name_unless_the_files_must_be_read() {
    let doc = item("C:\\Docs", "report.pdf");
    let day = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd");
    assert_eq!(
        preview(&doc, "{now:yyyyMMdd}_{name}", LEAP_DAY),
        Some(format!("{day}_report.pdf"))
    );
    assert_eq!(preview(&doc, "{name} {n}", LEAP_DAY).as_deref(), Some("report 1.pdf"));
    assert_eq!(preview(&doc, "{camera} {name}", LEAP_DAY), None);
    assert_eq!(preview(&doc, "{label} {name}", LEAP_DAY), None);
}

#[test]
fn a_quick_folder_is_named_now_in_its_folder_or_not_at_all() {
    let local = Moment::local(LEAP_DAY);
    let day = format_moment(local, "yyyy-MM-dd");
    assert_eq!(folder_name("{now:yyyy-MM-dd}", "C:\\Work", LEAP_DAY), Some(day.clone()));
    // A new folder's own date is now too.
    assert_eq!(folder_name("{date}", "C:\\Work", LEAP_DAY), Some(iso_date(local)));
    assert_eq!(
        folder_name("  {parent} backup {now:yyyy-MM-dd}  ", "C:\\Work", LEAP_DAY),
        Some(format!("Work backup {day}"))
    );
    // What Windows refuses is no name: a colon, nothing at all, a device's name.
    assert_eq!(folder_name("{now:HH:mm}", "C:\\Work", LEAP_DAY), None);
    assert_eq!(folder_name("   ", "C:\\Work", LEAP_DAY), None);
    assert_eq!(folder_name("CON", "C:\\Work", LEAP_DAY), None);
}

/// Starts a quick rename of `items` by `pattern` at [`LEAP_DAY`].
fn rename_as(cx: &mut VisualTestContext, fake: &Fake, items: Vec<Item>, existing: &[&str], pattern: &str) {
    let source = fake.source();
    let existing: HashSet<String> = existing.iter().map(ToString::to_string).collect();
    let pattern = pattern.to_string();
    cx.update(|window, cx| rename_as_with(window, cx, items, existing, source, pattern, LEAP_DAY));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_quick_rename_renames_every_item_at_once_and_offers_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| cx.set_global(LastBatch(None)));
    let (explorer, _runner) = with_explorer(&mut visual);
    let fake = Fake::default();
    let items = vec![item("C:\\Docs", "a.txt"), item("C:\\Docs", "b.txt")];
    rename_as(&mut visual, &fake, items, &[], "{now:yyyyMMdd}_{name}");

    settle(&mut visual, "the rename", |_| !fake.batches().is_empty());
    let day = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd");
    let batches = fake.batches();
    let pairs: Vec<(String, String)> = batches[0].iter().map(|p| (p.from.clone(), p.to.clone())).collect();
    assert_eq!(
        pairs,
        [
            ("C:\\Docs\\a.txt".to_string(), format!("C:\\Docs\\{day}_a.txt")),
            ("C:\\Docs\\b.txt".to_string(), format!("C:\\Docs\\{day}_b.txt")),
        ]
    );
    assert!(!is_open(&mut visual), "nothing needed the dialog");
    settle(&mut visual, "the notification", |cx| has(cx, "Undo"));
    assert_eq!(
        next_undo(&mut visual, &explorer),
        Some(explorer::UndoWhat::BatchRename(2))
    );
}

#[gpui_kit::test]
fn a_quick_rename_names_a_folder_whole_and_a_file_by_its_own_date(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let mut notes = item("C:\\Docs", "notes.v2.txt");
    notes.modified = LEAP_DAY;
    let items = vec![folder_item("C:\\Docs", "v1.2"), notes];
    rename_as(&mut visual, &fake, items, &[], "{name}_{date:yyyyMMdd}");

    settle(&mut visual, "the rename", |_| !fake.batches().is_empty());
    let day = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd");
    let batches = fake.batches();
    let pairs: Vec<(String, String)> = batches[0].iter().map(|p| (p.from.clone(), p.to.clone())).collect();
    assert_eq!(
        pairs,
        [
            // A folder has no extension to keep, and one of no known date is named by 1970's first day.
            ("C:\\Docs\\v1.2".to_string(), "C:\\Docs\\v1.2_19700101".to_string()),
            (
                "C:\\Docs\\notes.v2.txt".to_string(),
                format!("C:\\Docs\\notes.v2_{day}.txt")
            ),
        ]
    );
}

#[gpui_kit::test]
fn a_quick_rename_with_a_clash_opens_the_dialog_with_its_pattern(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    // Both would be called by the same date: the dialog shows them, the pattern in its box.
    let items = vec![item("C:\\Docs", "a.txt"), item("C:\\Docs", "b.txt")];
    rename_as(&mut visual, &fake, items, &[], "{now:yyyyMMdd}");

    settle(&mut visual, "the dialog", is_open);
    assert!(fake.batches().is_empty(), "nothing is renamed meanwhile");
    let day = format_moment(Moment::local(LEAP_DAY), "yyyyMMdd");
    assert_eq!(
        role_of(
            &mut visual,
            &format!("a.txt → {day}.txt: Duplicate target name in batch")
        ),
        Some(Role::ListItem)
    );
}

#[gpui_kit::test]
fn a_quick_rename_by_marks_that_cant_be_read_renames_nothing_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let backend = FakeMarks {
        fails: true,
        ..FakeMarks::default()
    };
    visual.update(|_, cx| explorer::tags::init_with(cx, Arc::new(backend)));
    let fake = Fake::default();
    rename_as(
        &mut visual,
        &fake,
        vec![item("C:\\Docs", "a.txt")],
        &[],
        "{tags}_{name}",
    );

    settle(&mut visual, "the notice", |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            !window.find_all_by_role(Role::Alert).is_empty()
        })
    });
    assert!(fake.batches().is_empty(), "no names without their tags");
    assert!(!is_open(&mut visual));
}

#[gpui_kit::test]
fn a_quick_rename_that_changes_nothing_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    rename_as(&mut visual, &fake, vec![item("C:\\Docs", "a.txt")], &[], "{name}");

    settle(&mut visual, "the notice", |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            !window.find_all_by_role(Role::Alert).is_empty()
        })
    });
    assert!(fake.batches().is_empty());
    assert!(!is_open(&mut visual));
}
