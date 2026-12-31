use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use glint_core::media::MediaDetails;
use glint_model::entries::attr;

fn facts(width: u32, height: u32, duration: f64) -> MediaFacts {
    MediaFacts {
        width: Some(width),
        height: Some(height),
        duration: Some(duration),
        ..MediaFacts::default()
    }
}

#[test]
fn photos_and_videos_can_be_taken_and_songs_only_have_details() {
    let picture = file("C:\\p", "a.jpg", 1, 0);
    let video = file("C:\\p", "a.mp4", 1, 0);
    let song = file("C:\\p", "a.mp3", 1, 0);
    let text = file("C:\\p", "a.txt", 1, 0);
    assert!(can_be_taken(&picture) && can_be_taken(&video) && !can_be_taken(&song) && !can_be_taken(&text));
    assert!(has_details(&picture) && has_details(&video) && has_details(&song) && !has_details(&text));
    assert!(
        !has_details(&folder("C:\\p", "a.jpg")),
        "a folder named like a picture is not one"
    );
    assert!(Media::All.reads(&song) && !Media::None.reads(&picture));
}

#[test]
fn a_path_is_found_in_any_case_among_the_spellings_it_was_met_in() {
    let mut spellings = Spellings::default();
    spellings.add("C:\\x\\Report.txt");
    spellings.add("C:\\x\\Report.txt");
    // A folder can hold names that differ only in case: both are kept.
    spellings.add("C:\\x\\REPORT.txt");
    assert_eq!(
        spellings.of("c:\\X\\report.TXT").collect::<Vec<_>>(),
        ["C:\\x\\Report.txt", "C:\\x\\REPORT.txt"]
    );
    assert_eq!(spellings.of("C:\\x\\other.txt").count(), 0, "a path never met");
    // Met again, a path is the text that was kept of it.
    let (first, again) = (spellings.add("C:\\x\\a.txt"), spellings.add("C:\\x\\a.txt"));
    assert!(Rc::ptr_eq(&first, &again));
}

#[test]
fn dimensions_and_durations_read_as_people_write_them() {
    assert_eq!(dimensions_text(&facts(1920, 1080, 0.)), "1920 × 1080");
    assert_eq!(
        dimensions_text(&facts(0, 1080, 0.)),
        "",
        "a side that is zero is unknown, so nothing is said"
    );
    assert_eq!(dimensions_text(&MediaFacts::default()), "");
    assert_eq!(duration_text(&facts(1, 1, 185.)), "3:05");
    assert_eq!(duration_text(&facts(1, 1, 3723.)), "1:02:03");
    assert_eq!(duration_text(&facts(1, 1, 0.)), "");
    assert_eq!(duration_text(&MediaFacts::default()), "");
    assert_eq!(duration_text(&facts(1, 1, f64::NAN)), "");
    let rate = |frame_rate| {
        frame_rate_text(&MediaFacts {
            frame_rate,
            ..MediaFacts::default()
        })
    };
    assert_eq!([Some(59_940), Some(0), None].map(rate), ["59.94 fps", "", ""]);
}

#[test]
fn details_become_facts_and_a_date_that_is_not_a_number_is_dropped() {
    let mut details = MediaDetails::default();
    details.taken = Some(1_700_000_000_000.);
    details.width = Some(4000);
    details.height = Some(3000);
    details.artist = Some("Nour".into());
    let got = MediaFacts::from(&details);
    assert_eq!(got.taken, Some(1_700_000_000_000));
    assert_eq!((got.width, got.height), (Some(4000), Some(3000)));
    assert_eq!(got.artist.as_deref(), Some("Nour"));
    details.taken = Some(f64::NAN);
    assert_eq!(MediaFacts::from(&details).taken, None);
}

#[test]
fn cells_are_empty_until_read_and_a_picture_falls_back_to_its_modified_date() {
    let picture = file("C:\\p", "a.jpg", 1, 1_700_000_000_000);
    assert_eq!(
        media_cells(&picture, MediaState::Unread),
        MediaCells::default(),
        "unread"
    );
    // Read, and the file says nothing: the modified date, muted, with the reason as its title.
    let silent = media_cells(&picture, MediaState::Silent);
    assert_eq!(silent.taken, format_date(1_700_000_000_000, None, i18n::language()));
    assert!(!silent.taken_says);
    assert!(
        silent
            .taken_title
            .as_deref()
            .is_some_and(|t| t.starts_with("It doesn't say when"))
    );
    assert_eq!(silent.dimensions, "");
    // Read, and the file says when: that date, with "Taken …" as its title.
    let said = MediaFacts {
        taken: Some(1_600_000_000_000),
        width: Some(10),
        height: Some(20),
        artist: Some("Nour".into()),
        album: Some("Dawn".into()),
        ..MediaFacts::default()
    };
    let cells = media_cells(&picture, MediaState::Said(&said));
    assert_eq!(cells.taken, format_date(1_600_000_000_000, None, i18n::language()));
    assert!(cells.taken_says);
    assert!(cells.taken_title.as_deref().is_some_and(|t| t.starts_with("Taken ")));
    assert_eq!(
        (cells.dimensions.as_str(), cells.artist.as_str(), cells.album.as_str()),
        ("10 × 20", "Nour", "Dawn")
    );
    assert_eq!((cells.width.as_str(), cells.height.as_str()), ("10", "20"));
    // A song has no date to fall back to; a folder says nothing at all.
    let song = file("C:\\p", "a.mp3", 1, 1_700_000_000_000);
    assert_eq!(media_cells(&song, MediaState::Silent).taken, "");
    assert_eq!(
        media_cells(&folder("C:\\p", "d"), MediaState::Said(&said)),
        MediaCells::default()
    );
}

#[test]
fn only_items_on_this_disk_are_asked_about() {
    let mut inside = file("C:\\z.zip", "a.txt", 1, 0);
    inside.attrs |= attr::IN_ARCHIVE;
    let mut gone = file("C:\\x", "a.txt", 1, 0);
    gone.attrs |= attr::RECYCLED;
    assert!(on_this_disk(&file("C:\\x", "a.txt", 1, 0)));
    assert!(on_this_disk(&folder("C:\\x", "docs")));
    assert!(!on_this_disk(&inside));
    assert!(!on_this_disk(&gone));
}

#[test]
fn rows_on_other_computers_are_not_asked_for_tags() {
    assert!(on_network(r"\\server\share\a.txt"));
    assert!(on_network(r"\\?\UNC\server\share\a.txt"));
    assert!(!on_network(r"\\?\C:\x\a.txt"), "a long local path");
    assert!(!on_network(r"C:\x\a.txt"), "this PC's system drive");
}

use super::fake;
use crate::testing;
use gpui_kit::TestAppContext;

const DIR: &str = "dir:C:\\x";

/// The shared model on fakes, in an app with no window.
fn app(cx: &mut TestAppContext, tags: &Arc<fake::Tags>, media: &Arc<fake::Media>) -> Entity<RowFacts> {
    cx.update(testing::init);
    let backend: Arc<dyn Backend> = tags.clone();
    let source: Arc<dyn MediaSource> = media.clone();
    cx.update(|cx| {
        tags::init_with(cx, backend);
        init_with(cx, source);
        shared(cx)
    })
}

fn entries(count: usize) -> Vec<FileEntry> {
    (0..count)
        .map(|i| file("C:\\x", &format!("f{i:04}.jpg"), 1, 1000 + i64::try_from(i).unwrap()))
        .collect()
}

fn want_all() -> Want {
    Want {
        tags: true,
        media: Media::All,
    }
}

fn tags_only() -> Want {
    Want {
        tags: true,
        media: Media::None,
    }
}

fn tags_are(facts: &Entity<RowFacts>, cx: &mut TestAppContext, path: &str, wanted: &[&str]) -> bool {
    facts.read_with(cx, |f, _| {
        f.tags_of(DIR, path)
            .is_some_and(|tags| tags.iter().map(String::as_str).eq(wanted.iter().copied()))
    })
}

#[gpui_kit::test]
fn what_a_frame_asks_for_goes_out_together_and_is_asked_only_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[("C:\\x\\f0001.jpg", &["Red", "Work"])]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(5);
    facts.update(cx, |f, cx| {
        // Two asks in one moment (two views, or one view's two ranges) make one read.
        f.ask(DIR, list.iter().take(3), want_all(), cx);
        f.ask(DIR, list.iter(), want_all(), cx);
    });
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0004.jpg", &[]));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.media_of(DIR, &list[4]).is_read()));
    assert_eq!(tags.calls().len(), 1, "one call for the five");
    assert_eq!(tags.calls()[0].len(), 5);
    assert_eq!(media.calls().len(), 1);
    assert!(tags_are(&facts, cx, "C:\\x\\f0001.jpg", &["Red", "Work"]));
    facts.read_with(cx, |f, _| {
        assert_eq!(f.tags_of(DIR, "C:\\x\\nope.jpg"), None, "never asked for");
        assert!(
            matches!(f.media_of(DIR, &list[0]), MediaState::Silent),
            "read: says nothing"
        );
    });
    // Asking again for what is read reads nothing.
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), want_all(), cx));
    fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    assert_eq!((tags.calls().len(), media.calls().len()), (1, 1));
}

#[gpui_kit::test]
fn a_long_ask_is_read_in_batches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(450);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 450);
    let sizes: Vec<usize> = tags.calls().iter().map(Vec::len).collect();
    assert_eq!(sizes, [200, 200, 50]);
    assert_eq!(media.calls().len(), 0, "no media column: no media read");
}

#[gpui_kit::test]
fn tags_changed_are_read_again_and_the_old_dots_stay_until_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[("C:\\x\\f0000.jpg", &["Red"])]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 2);
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0000.jpg", &["Red"]));
    // The tags change; `set_tags` says so, naming the path in another case.
    tags.put("C:\\x\\f0000.jpg", &["Blue"]);
    let hub = cx.update(tags::hub);
    hub.update(cx, |_, cx| {
        cx.emit(TagsChanged {
            paths: vec!["c:\\X\\F0000.JPG".to_string()],
        });
    });
    assert!(tags_are(&facts, cx, "C:\\x\\f0000.jpg", &["Red"]), "no blink");
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 3);
    assert_eq!(tags.calls()[1], ["C:\\x\\f0000.jpg"], "only the path that changed");
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0000.jpg", &["Blue"]));
}

#[gpui_kit::test]
fn a_folder_listed_again_reads_its_tags_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(3);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 3);
    tags.put("C:\\x\\f0002.jpg", &["Green"]);
    facts.update(cx, |f, cx| {
        f.listed_again(DIR, cx);
        f.listed_again("dir:C:\\elsewhere", cx);
        f.ask(DIR, list.iter(), tags_only(), cx);
    });
    fake::settle(cx, |_| tags.paths_read() == 6);
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0002.jpg", &["Green"]));
}

#[gpui_kit::test]
fn a_failed_read_says_nothing_and_is_asked_again_a_few_times(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    if let Ok(mut fails) = tags.fails.lock() {
        *fails = true;
    }
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 2);
    // Nothing is kept as "no marks": the rows stay unread.
    facts.read_with(cx, |f, _| {
        assert_eq!(f.marks_of(DIR, "C:\\x\\f0000.jpg"), None);
        assert_eq!(f.tags_of(DIR, "C:\\x\\f0000.jpg"), None);
    });
    // Asking again tries again, up to the limit...
    for _ in 0..READ_RETRIES {
        facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
        cx.run_until_parked();
    }
    assert_eq!(tags.calls().len(), 1 + usize::from(READ_RETRIES));
    // ... after which only a new listing asks again.
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    cx.run_until_parked();
    assert_eq!(tags.calls().len(), 1 + usize::from(READ_RETRIES));
    // The backend answers again: the next listing reads the rows.
    if let Ok(mut fails) = tags.fails.lock() {
        *fails = false;
    }
    facts.update(cx, |f, cx| {
        f.listed_again(DIR, cx);
        f.ask(DIR, list.iter(), tags_only(), cx);
    });
    fake::settle(cx, |_| tags.paths_read() == 2 * (2 + usize::from(READ_RETRIES)));
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0000.jpg", &[]));
}

#[gpui_kit::test]
fn a_short_marks_answer_leaves_the_paths_it_lacks_unread(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[("C:\\x\\f0000.jpg", &["Red"])]);
    if let Ok(mut short) = tags.short.lock() {
        *short = true;
    }
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 2);
    facts.read_with(cx, |f, _| {
        assert_eq!(f.tags_of(DIR, "C:\\x\\f0000.jpg"), Some(&["Red".to_string()][..]));
        assert_eq!(f.marks_of(DIR, "C:\\x\\f0001.jpg"), None, "not kept as no marks");
    });
}

#[gpui_kit::test]
fn a_failed_media_read_is_not_kept_as_saying_nothing_and_is_asked_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let said = facts(10, 20, 0.);
    let media = fake::Media::with(vec![("C:\\x\\f0000.jpg", said.clone())]);
    if let Ok(mut fails) = media.fails.lock() {
        *fails = true;
    }
    let tags = fake::Tags::with(&[]);
    let facts = app(cx, &tags, &media);
    let list = entries(1);
    let want = Want {
        tags: false,
        media: Media::All,
    };
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), want, cx));
    fake::settle(cx, |_| media.paths_read() == 1);
    facts.read_with(cx, |f, _| {
        assert!(!f.media_of(DIR, &list[0]).is_read(), "unread, not silent");
    });
    if let Ok(mut fails) = media.fails.lock() {
        *fails = false;
    }
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), want, cx));
    fake::settle(cx, |_| media.paths_read() == 2);
    fake::settle(cx, |cx| {
        facts.read_with(
            cx,
            |f, _| matches!(f.media_of(DIR, &list[0]), MediaState::Said(found) if *found == said),
        )
    });
}

#[gpui_kit::test]
fn a_file_that_changed_has_its_details_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let said = MediaFacts {
        width: Some(10),
        height: Some(20),
        ..MediaFacts::default()
    };
    let media = fake::Media::with(vec![("C:\\x\\f0000.jpg", said)]);
    let tags = fake::Tags::with(&[]);
    let facts = app(cx, &tags, &media);
    let mut list = entries(1);
    let want = Want {
        tags: false,
        media: Media::All,
    };
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), want, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.media_of(DIR, &list[0]).is_read()));
    // Saved again: the read is for the old version, so it is unread until the new one is.
    list[0].modified += 5;
    facts.read_with(cx, |f, _| assert!(!f.media_of(DIR, &list[0]).is_read()));
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), want, cx));
    fake::settle(cx, |_| media.paths_read() == 2);
    assert_eq!(tags.calls().len(), 0, "tags were not wanted");
}

#[gpui_kit::test]
fn only_the_latest_folders_are_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(1);
    for i in 0..12 {
        facts.update(cx, |f, cx| f.ask(&format!("dir:C:\\{i}"), list.iter(), tags_only(), cx));
    }
    fake::settle(cx, |cx| {
        facts.read_with(cx, |f, _| f.tags_of("dir:C:\\11", "C:\\x\\f0000.jpg").is_some())
    });
    facts.read_with(cx, |f, _| {
        assert_eq!(f.folders_kept(), KEEP_FOLDERS);
        assert!(
            f.tags_of("dir:C:\\0", "C:\\x\\f0000.jpg").is_none(),
            "the oldest is let go"
        );
        assert!(f.tags_of("dir:C:\\11", "C:\\x\\f0000.jpg").is_some());
    });
}

#[gpui_kit::test]
fn items_in_archives_and_the_recycle_bin_are_never_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let mut inside = file("C:\\z.zip", "a.jpg", 1, 0);
    inside.attrs |= attr::IN_ARCHIVE;
    let list = [inside];
    facts.update(cx, |f, cx| f.ask("dir:C:\\z.zip", list.iter(), want_all(), cx));
    fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    assert_eq!((tags.calls().len(), media.calls().len()), (0, 0));
}

#[gpui_kit::test]
fn the_menus_read_the_tags_the_rows_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[("C:\\x\\f0000.jpg", &["Red"]), ("C:\\x\\f0001.jpg", &["Red", "Blue"])]);
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(3);
    facts.update(cx, |f, cx| {
        f.ask_tags_of(DIR, list.iter().take(2).map(|e| e.path.to_str().unwrap()), cx);
    });
    fake::settle(cx, |_| tags.paths_read() == 2);
    fake::settle(cx, |cx| tags_are(&facts, cx, "C:\\x\\f0001.jpg", &["Red", "Blue"]));
    let mut data = crate::components::menus::MenuData::default();
    cx.update(|cx| data.read_tags(cx, list.iter().map(|e| e.path.to_str().unwrap())));
    assert_eq!(
        data.tags.get("c:\\x\\f0001.jpg"),
        Some(&vec!["Red".to_string(), "Blue".to_string()])
    );
    assert_eq!(data.tags.get("c:\\x\\f0000.jpg"), Some(&vec!["Red".to_string()]));
    assert!(!data.tags.contains_key("c:\\x\\f0002.jpg"), "not read: left out");
}

fn marked(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(String::from),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: comment.map(String::from),
    }
}

/// The shared model on a backend that knows marks.
fn marks_app(cx: &mut TestAppContext, backend: &Arc<fake::MarksBackend>) -> Entity<RowFacts> {
    cx.update(testing::init);
    let backend: Arc<dyn Backend> = backend.clone();
    let media: Arc<dyn MediaSource> = fake::Media::with(vec![]);
    cx.update(|cx| {
        tags::init_with(cx, backend);
        init_with(cx, media);
        shared(cx)
    })
}

fn marks_are(facts: &Entity<RowFacts>, cx: &mut TestAppContext, path: &str, wanted: &Marks) -> bool {
    facts.read_with(cx, |f, _| f.marks_of(DIR, path) == Some(wanted))
}

fn changed(cx: &mut TestAppContext, paths: &[&str]) {
    let hub = cx.update(tags::hub);
    let paths = paths.iter().map(ToString::to_string).collect();
    hub.update(cx, |_, cx| cx.emit(TagsChanged { paths }));
}

#[gpui_kit::test]
fn marks_are_none_until_read_and_then_a_label_tags_and_a_comment_and_an_item_with_none_reads_empty(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let full = marked(Some("Red"), &["Work", "Blue"], Some("see the totals"));
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0001.jpg", full.clone())]);
    let facts = marks_app(cx, &backend);
    let list = entries(3);
    facts.read_with(cx, |f, _| {
        assert_eq!(f.marks_of(DIR, "C:\\x\\f0001.jpg"), None, "unread: draw nothing");
        assert_eq!(f.tags_of(DIR, "C:\\x\\f0001.jpg"), None);
    });
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| backend.paths_read() == 3);
    fake::settle(cx, |cx| marks_are(&facts, cx, "C:\\x\\f0001.jpg", &full));
    facts.read_with(cx, |f, _| {
        assert_eq!(
            f.tags_of(DIR, "C:\\x\\f0001.jpg"),
            Some(&["Work".to_string(), "Blue".to_string()][..])
        );
        assert_eq!(
            f.marks_of(DIR, "C:\\x\\f0002.jpg"),
            Some(&Marks::default()),
            "none: empty, not unread"
        );
        assert_eq!(f.tags_of(DIR, "C:\\x\\f0002.jpg"), Some(&[][..]));
    });
}

#[gpui_kit::test]
fn a_frames_rows_are_read_with_one_read_marks_call_and_read_is_never_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = fake::MarksBackend::with(&[]);
    let facts = marks_app(cx, &backend);
    let list = entries(5);
    facts.update(cx, |f, cx| {
        f.ask(DIR, list.iter().take(2), tags_only(), cx);
        f.ask(DIR, list.iter(), tags_only(), cx);
    });
    fake::settle(cx, |_| backend.paths_read() == 5);
    assert_eq!(backend.calls().len(), 1, "one call for the frame");
    assert_eq!(*backend.tags_reads.lock().unwrap(), 0, "read is never asked");
}

#[gpui_kit::test]
fn a_tags_only_backend_reads_the_same_rows_with_one_read_call_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let list = entries(5);
    let tags = fake::Tags::with(&[("C:\\x\\f0001.jpg", &["Red"])]);
    let media = fake::Media::with(vec![]);
    let plain = app(cx, &tags, &media);
    plain.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 5);
    assert_eq!(tags.calls().len(), 1);
    fake::settle(cx, |cx| tags_are(&plain, cx, "C:\\x\\f0001.jpg", &["Red"]));
}

#[gpui_kit::test]
fn a_mark_changed_is_read_again_and_the_old_marks_show_until_the_new_ones_arrive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (red, blue) = (marked(Some("Red"), &[], None), marked(Some("Blue"), &["x"], None));
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0000.jpg", red.clone())]);
    let facts = marks_app(cx, &backend);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| backend.paths_read() == 2);
    fake::settle(cx, |cx| marks_are(&facts, cx, "C:\\x\\f0000.jpg", &red));
    backend.put("C:\\x\\f0000.jpg", blue.clone());
    changed(cx, &["c:\\X\\F0000.JPG"]);
    assert!(marks_are(&facts, cx, "C:\\x\\f0000.jpg", &red), "no blink");
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| backend.paths_read() == 3);
    assert_eq!(backend.calls()[1], ["C:\\x\\f0000.jpg"], "only the path that changed");
    fake::settle(cx, |cx| marks_are(&facts, cx, "C:\\x\\f0000.jpg", &blue));
}

#[gpui_kit::test]
fn a_failed_or_short_answer_says_nothing_for_the_paths_it_lacks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let tags = fake::Tags::with(&[]);
    if let Ok(mut fails) = tags.fails.lock() {
        *fails = true;
    }
    let media = fake::Media::with(vec![]);
    let facts = app(cx, &tags, &media);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| tags.paths_read() == 2);
    // Nothing is kept for them: they stay unread, to be asked again.
    facts.read_with(cx, |f, _| {
        assert_eq!(f.marks_of(DIR, "C:\\x\\f0000.jpg"), None);
        assert_eq!(f.marks_of(DIR, "C:\\x\\f0001.jpg"), None);
    });
}

/// Entries of a folder that are asked for (a long list), and four that never are.
fn mixed(count: usize) -> (Vec<FileEntry>, Vec<String>) {
    let mut list = entries(count);
    let asked: Vec<String> = list.iter().map(|e| e.path.to_str().unwrap().to_owned()).collect();
    let mut inside = file("C:\\z.zip", "a.txt", 1, 0);
    inside.attrs |= attr::IN_ARCHIVE;
    let mut gone = file("C:\\x", "gone.txt", 1, 0);
    gone.attrs |= attr::RECYCLED;
    list.extend([inside, gone, file(r"\\server\share", "net.txt", 1, 0)]);
    (list, asked)
}

#[gpui_kit::test]
fn ask_all_reads_every_entry_in_one_call_says_when_it_landed_and_asks_nothing_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marked(Some("Red"), &[], None);
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0999.jpg", red.clone())]);
    let facts = marks_app(cx, &backend);
    let (list, asked) = mixed(1000);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    assert!(!facts.read_with(cx, |f, _| f.has_all(DIR)), "not before it lands");
    // Asking again while it is on its way calls nothing.
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(backend.calls(), [asked], "one call, with all of them and only them");
    assert!(marks_are(&facts, cx, "C:\\x\\f0999.jpg", &red));
    // Everything is fresh: nothing is called.
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    assert_eq!(backend.calls().len(), 1);
    // The folder listed again: not whole any more, and asked for again.
    facts.update(cx, |f, cx| f.listed_again(DIR, cx));
    assert!(!facts.read_with(cx, |f, _| f.has_all(DIR)));
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(backend.calls().len(), 2);
    assert_eq!(backend.calls()[1].len(), 1000);
    // A mark in it changes: not whole until the next read lands, which reads only what changed.
    changed(cx, &["C:\\x\\f0003.jpg"]);
    assert!(!facts.read_with(cx, |f, _| f.has_all(DIR)));
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(backend.calls()[2], ["C:\\x\\f0003.jpg"]);
}

/// A search's results come in batches under one view: asked first with none, the view was read whole at once,
/// and the file that came next was never read, so `label:red` in the box hid what the search had found.
#[gpui_kit::test]
fn entries_that_come_after_a_whole_read_are_read_before_it_is_whole_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marked(Some("Red"), &[], None);
    let backend = fake::MarksBackend::with(&[("C:\\x\\found.txt", red.clone())]);
    let facts = marks_app(cx, &backend);
    let view = "find:7";
    facts.update(cx, |f, cx| f.ask_all(view, &[], cx));
    assert!(facts.read_with(cx, |f, _| f.has_all(view)), "nothing to read yet");
    let found = vec![file("C:\\x", "found.txt", 1, 0)];
    facts.update(cx, |f, cx| f.ask_all(view, &found, cx));
    assert!(
        !facts.read_with(cx, |f, _| f.has_all(view)),
        "not whole while the new entry is read"
    );
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(view)));
    assert_eq!(backend.calls(), [["C:\\x\\found.txt"]]);
    assert_eq!(
        facts.read_with(cx, |f, _| f.marks_of(view, "C:\\x\\found.txt").cloned()),
        Some(red)
    );
    // The same entries again: nothing more is called.
    facts.update(cx, |f, cx| f.ask_all(view, &found, cx));
    cx.run_until_parked();
    assert_eq!(backend.calls().len(), 1);
}

#[gpui_kit::test]
fn a_folder_read_whole_keeps_more_than_most_per_folder_reads(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (first, last) = ("C:\\x\\f0000.jpg", format!("C:\\x\\f{:04}.jpg", MOST_PER_FOLDER + 99));
    let backend = fake::MarksBackend::with(&[
        (first, marked(Some("First"), &[], None)),
        (&last, marked(Some("Last"), &[], None)),
    ]);
    let facts = marks_app(cx, &backend);
    let batch = entries(MOST_PER_FOLDER + 100);
    facts.update(cx, |f, cx| f.ask_all(DIR, &batch, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    facts.read_with(cx, |f, _| {
        assert_eq!(f.marks_of(DIR, first).and_then(|m| m.label.as_deref()), Some("First"));
        assert_eq!(f.marks_of(DIR, &last).and_then(|m| m.label.as_deref()), Some("Last"));
    });
}

#[gpui_kit::test]
fn marks_among_gives_the_marks_read_by_path_in_lower_case_and_leaves_out_the_unread(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marked(Some("Red"), &["Work"], None);
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0001.jpg", red.clone())]);
    let facts = marks_app(cx, &backend);
    let list = entries(2);
    facts.update(cx, |f, cx| f.ask(DIR, list.iter(), tags_only(), cx));
    fake::settle(cx, |_| backend.paths_read() == 2);
    fake::settle(cx, |cx| marks_are(&facts, cx, "C:\\x\\f0001.jpg", &red));
    let asked = ["C:\\x\\f0001.jpg", "C:\\x\\f0000.jpg", "C:\\x\\nope.jpg"];
    let got = facts.read_with(cx, |f, _| f.marks_among(asked));
    assert_eq!(got.len(), 2);
    assert_eq!(got.get("c:\\x\\f0001.jpg"), Some(&red));
    assert_eq!(got.get("c:\\x\\f0000.jpg"), Some(&Marks::default()));
    assert_eq!(got.get("c:\\x\\nope.jpg"), None);
    // The caller's spelling need not match the listing's.
    let got = facts.read_with(cx, |f, _| f.marks_among(["c:\\X\\F0001.JPG"]));
    assert_eq!(got.get("c:\\x\\f0001.jpg"), Some(&red));
}

/// Whether the marks read for `path` in any folder are `wanted`.
fn marks_anywhere_are(facts: &Entity<RowFacts>, cx: &mut TestAppContext, path: &str, wanted: &Marks) -> bool {
    facts.read_with(cx, |f, _| f.marks_anywhere(path) == Some(wanted))
}

#[gpui_kit::test]
fn of_what_several_folders_have_of_an_item_what_was_read_since_it_changed_counts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (red, blue) = (marked(Some("Red"), &[], None), marked(Some("Blue"), &[], None));
    let trip = "C:\\x\\trip";
    let backend = fake::MarksBackend::with(&[(trip, red.clone())]);
    let facts = marks_app(cx, &backend);
    // Six searches found it.
    let searches: Vec<String> = (0..6).map(|i| format!("find:{i}")).collect();
    for search in &searches {
        facts.update(cx, |f, cx| f.ask_tags_of(search, [trip], cx));
    }
    fake::settle(cx, |cx| {
        facts.read_with(cx, |f, _| {
            searches.iter().all(|search| f.marks_of(search, trip) == Some(&red))
        })
    });
    backend.put(trip, blue.clone());
    changed(cx, &["c:\\X\\Trip"]);
    assert!(marks_anywhere_are(&facts, cx, trip, &red), "no blink");
    // One of them is on screen, and then another that has no row of it there.
    facts.update(cx, |f, cx| f.ask_tags_of("find:2", [trip], cx));
    fake::settle(cx, |cx| marks_anywhere_are(&facts, cx, trip, &blue));
    facts.update(cx, |f, cx| f.ask_tags_of("find:4", ["C:\\x\\notes"], cx));
    fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    assert!(marks_anywhere_are(&facts, cx, trip, &blue));
}

#[gpui_kit::test]
fn a_folder_drawn_by_itself_has_the_marks_of_its_row_until_its_own_are_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (red, blue) = (marked(Some("Red"), &[], None), marked(Some("Blue"), &[], None));
    let trip = "C:\\x\\trip";
    let backend = fake::MarksBackend::with(&[(trip, red.clone())]);
    let facts = marks_app(cx, &backend);
    facts.update(cx, |f, cx| f.ask_tags_of(DIR, [trip], cx));
    fake::settle(cx, |cx| marks_anywhere_are(&facts, cx, trip, &red));
    // Another program changed them, and the folder it is in wasn't listed again.
    backend.put(trip, blue.clone());
    facts.update(cx, |f, cx| f.ask_by_itself(trip, cx));
    assert!(marks_anywhere_are(&facts, cx, trip, &red));
    fake::settle(cx, |cx| marks_anywhere_are(&facts, cx, trip, &blue));
    let asked = backend.paths_read();
    facts.update(cx, |f, cx| {
        f.ask_by_itself(trip, cx);
        f.ask_by_itself("\\\\nas\\media", cx);
        assert!(!f.reading(), "read once, and never over the network");
    });
    assert_eq!(backend.paths_read(), asked);
}

#[gpui_kit::test]
fn a_folder_shown_as_a_small_icon_is_read_once_and_wakes_no_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (red, blue) = (marked(Some("Red"), &[], None), marked(Some("Blue"), &[], None));
    let (trip, old) = ("C:\\x\\trip", "E:\\old");
    let backend = fake::MarksBackend::with(&[(trip, red.clone()), (old, blue.clone())]);
    let facts = marks_app(cx, &backend);
    *backend.asleep.lock().unwrap() = Some('E');
    let ask = |cx: &mut TestAppContext| {
        facts.update(cx, |f, cx| {
            for folder in [trip, old, "\\\\nas\\media"] {
                f.ask_in_passing(folder, cx);
            }
        });
        fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    };
    let is = |cx: &mut TestAppContext, path: &str, wanted: Option<&Marks>| {
        facts.read_with(cx, |f, _| f.marks_in_passing(path) == wanted)
    };
    for _ in 0..5 {
        ask(cx);
        facts.update(cx, |f, cx| f.listed_again(BY_THEMSELVES, cx));
    }
    assert_eq!(backend.calls(), [[trip]]);
    assert!(is(cx, trip, Some(&red)) && is(cx, old, None));
    // What a list has read of the others counts.
    facts.update(cx, |f, cx| f.ask_tags_of(DIR, [old, "\\\\nas\\media"], cx));
    fake::settle(cx, |cx| is(cx, old, Some(&blue)));
    // A label that changes is read again.
    let calls = backend.calls().len();
    backend.put(trip, blue.clone());
    changed(cx, &[trip]);
    ask(cx);
    assert!(is(cx, trip, Some(&blue)));
    assert_eq!(backend.calls()[calls..], [[trip]]);
}

#[gpui_kit::test]
fn a_small_icon_follows_what_a_list_reads_and_the_drives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (red, blue) = (marked(Some("Red"), &[], None), marked(Some("Blue"), &[], None));
    let trip = "E:\\trip";
    let backend = fake::MarksBackend::with(&[]);
    cx.update(|cx| explorer::init_with(cx, FakeDisk::new().source()));
    let facts = marks_app(cx, &backend);
    let ask = |cx: &mut TestAppContext| {
        facts.update(cx, |f, cx| f.ask_in_passing(trip, cx));
        fake::settle(cx, |cx| !facts.read_with(cx, |f, _| f.reading()));
    };
    let is = |cx: &mut TestAppContext, wanted: &Marks| {
        facts.read_with(cx, |f, _| {
            f.marks_in_passing(trip) == Some(wanted) && f.marks_anywhere(trip) == Some(wanted)
        })
    };
    // The stick isn't in yet.
    ask(cx);
    assert!(is(cx, &Marks::default()));
    // It is now, and a list shows what is on it.
    backend.put(trip, red.clone());
    facts.update(cx, |f, cx| f.ask_tags_of(DIR, ["e:\\Trip", trip], cx));
    fake::settle(cx, |cx| is(cx, &red));
    ask(cx);
    assert!(is(cx, &red));
    // With no list there the drives say so.
    backend.put(trip, blue.clone());
    ask(cx);
    assert!(is(cx, &red), "it isn't read each time");
    cx.update(|cx| {
        explorer::explorer(cx).update(cx, |_, cx| cx.emit(ExplorerEvent::DrivesChanged));
    });
    ask(cx);
    assert!(is(cx, &blue));
}

/// `count` photos of a folder, and what has no details or is not read where it is listed: a text file, a folder named
/// like a photo, a photo inside an archive and one in the Recycle Bin.
fn photos_and_others(count: usize) -> Vec<FileEntry> {
    let mut list = entries(count);
    let mut inside = file("C:\\z.zip", "x.jpg", 1, 0);
    inside.attrs |= attr::IN_ARCHIVE;
    let mut gone = file("C:\\x", "gone.jpg", 1, 0);
    gone.attrs |= attr::RECYCLED;
    list.extend([
        file("C:\\x", "notes.txt", 1, 0),
        folder("C:\\x", "trip.jpg"),
        inside,
        gone,
    ]);
    list
}

fn has_all_media(facts: &Entity<RowFacts>, cx: &mut TestAppContext) -> bool {
    facts.read_with(cx, |f, _| f.has_all_media(DIR))
}

#[gpui_kit::test]
fn ask_all_media_reads_every_photo_once_says_when_all_landed_and_reads_a_file_again_only_when_it_changed(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let wide = facts(4000, 3000, 0.);
    let media = fake::Media::with(vec![("C:\\x\\f0699.jpg", wide.clone())]);
    let facts = app(cx, &fake::Tags::with(&[]), &media);
    let mut list = photos_and_others(700);
    let photos: Vec<String> = list
        .iter()
        .take(700)
        .map(|e| e.path.to_str().unwrap().to_owned())
        .collect();
    let on_screen = Want {
        tags: false,
        media: Media::All,
    };
    facts.update(cx, |f, cx| {
        // The rows on screen asked for theirs in the same moment: they are not read twice.
        f.ask(DIR, list.iter().take(20), on_screen, cx);
        f.ask_all_media(DIR, &list, cx);
    });
    assert!(!has_all_media(&facts, cx), "not before it lands");
    // Asking again while it is on its way puts nothing more in line.
    facts.update(cx, |f, cx| f.ask_all_media(DIR, &list, cx));
    fake::settle(cx, |cx| has_all_media(&facts, cx));
    assert_eq!(media.calls().concat(), photos, "every photo once, and nothing else");
    assert!(media.calls().iter().all(|batch| batch.len() <= MEDIA_BATCH));
    // What they say, by path; the photos that say nothing are left out.
    let said = facts.read_with(cx, |f, _| f.media_among(DIR, &list));
    assert_eq!(said.len(), 1);
    assert_eq!(said.get(Path::new("C:\\x\\f0699.jpg")), Some(&wide));
    // Every version is read: nothing more is read.
    let reads = media.calls().len();
    facts.update(cx, |f, cx| f.ask_all_media(DIR, &list, cx));
    cx.run_until_parked();
    assert_eq!(media.calls().len(), reads);
    // The folder listed again: not whole until asked, then whole at once, every file's version being read.
    facts.update(cx, |f, cx| f.listed_again(DIR, cx));
    assert!(!has_all_media(&facts, cx));
    facts.update(cx, |f, cx| f.ask_all_media(DIR, &list, cx));
    assert!(has_all_media(&facts, cx));
    assert_eq!(media.calls().len(), reads);
    // A photo saved again (and so listed again): it alone is read, and the folder isn't whole until it is.
    list[3].modified += 5;
    facts.update(cx, |f, cx| {
        f.listed_again(DIR, cx);
        f.ask_all_media(DIR, &list, cx);
    });
    assert!(!has_all_media(&facts, cx));
    fake::settle(cx, |cx| has_all_media(&facts, cx));
    assert_eq!(media.calls().last(), Some(&vec!["C:\\x\\f0003.jpg".to_string()]));
}

#[gpui_kit::test]
fn a_folder_read_whole_for_its_media_keeps_more_than_most_per_folder_reads(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (first, last) = ("C:\\x\\f0000.jpg", format!("C:\\x\\f{:04}.jpg", MOST_PER_FOLDER + 99));
    let media = fake::Media::with(vec![(first, facts(1, 1, 0.)), (&last, facts(2, 2, 0.))]);
    let facts = app(cx, &fake::Tags::with(&[]), &media);
    let all = entries(MOST_PER_FOLDER + 100);
    facts.update(cx, |f, cx| f.ask_all_media(DIR, &all, cx));
    fake::settle(cx, |cx| has_all_media(&facts, cx));
    let said = facts.read_with(cx, |f, _| f.media_among(DIR, &all));
    assert_eq!(said.get(Path::new(first)).and_then(|f| f.width), Some(1));
    assert_eq!(said.get(Path::new(&last)).and_then(|f| f.width), Some(2));
}

fn in_index(name: &str, label: Option<&str>, tags: &[&str], comment: bool) -> glint_core::marks::MarkedIn {
    glint_core::marks::MarkedIn {
        name: name.to_string(),
        label: label.map(String::from),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment,
    }
}

/// A backend whose index covers C:\x and says every seventh of `count` entries is marked (the 4th has a comment).
fn indexed_backend(count: usize) -> Arc<fake::MarksBackend> {
    let backend = fake::MarksBackend::with(&[]);
    let items = (0..count)
        .step_by(7)
        .map(|i| in_index(&format!("F{i:04}.JPG"), Some("Red"), &["Work"], i % 28 == 0))
        .collect();
    backend.indexed(items);
    backend
}

#[gpui_kit::test]
fn the_index_gives_a_whole_folders_labels_and_tags_in_one_call_and_only_files_with_a_comment_are_read(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let backend = indexed_backend(10_000);
    let facts = marks_app(cx, &backend);
    let list = entries(10_000);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(backend.index_asked(), ["C:\\x"], "one question, about the folder");
    assert_eq!(
        backend.paths_read(),
        (0..10_000).step_by(28).count(),
        "only the items with a comment"
    );
    facts.read_with(cx, |f, _| {
        let red = f.marks_of(DIR, "C:\\x\\f0007.jpg").expect("read");
        assert_eq!(
            (red.label.as_deref(), red.tags.as_slice()),
            (Some("Red"), &["Work".to_string()][..])
        );
        assert_eq!(
            f.marks_of(DIR, "C:\\x\\f0008.jpg"),
            Some(&Marks::default()),
            "left out: no marks"
        );
    });
}

#[gpui_kit::test]
fn the_items_the_index_says_have_a_comment_are_read_from_their_files_and_no_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = indexed_backend(100);
    backend.put("C:\\x\\f0000.jpg", marked(Some("Red"), &["Work"], Some("first\nmore")));
    backend.put("C:\\x\\f0028.jpg", marked(Some("Red"), &["Work"], Some("second")));
    let facts = marks_app(cx, &backend);
    let list = entries(100);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    let mut asked = backend.calls();
    assert_eq!(asked.len(), 1, "one read");
    asked[0].sort();
    assert_eq!(
        asked[0],
        [
            "C:\\x\\f0000.jpg",
            "C:\\x\\f0028.jpg",
            "C:\\x\\f0056.jpg",
            "C:\\x\\f0084.jpg"
        ]
    );
    let first = facts.read_with(cx, |f, _| {
        f.marks_of(DIR, "C:\\x\\f0000.jpg").and_then(|m| m.comment.clone())
    });
    assert_eq!(first.as_deref(), Some("first\nmore"), "the text is in");
}

#[gpui_kit::test]
fn where_the_index_cannot_say_every_entry_is_read_from_its_file_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = marked(Some("Red"), &[], None);
    let backend = fake::MarksBackend::with(&[("C:\\x\\f0009.jpg", red.clone())]);
    let facts = marks_app(cx, &backend);
    let (list, asked) = mixed(50);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(backend.calls(), [asked]);
    assert!(marks_are(&facts, cx, "C:\\x\\f0009.jpg", &red));
}

#[gpui_kit::test]
fn a_path_named_by_tags_changed_after_the_index_answered_is_read_from_its_file_and_wins(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let backend = indexed_backend(30);
    let blue = marked(Some("Blue"), &[], None);
    backend.put("C:\\x\\f0007.jpg", blue.clone());
    let facts = marks_app(cx, &backend);
    let list = entries(30);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    assert_eq!(
        facts.read_with(cx, |f, _| f
            .marks_of(DIR, "C:\\x\\f0007.jpg")
            .and_then(|m| m.label.clone())),
        Some("Red".into())
    );
    changed(cx, &["C:\\x\\f0007.jpg"]);
    facts.update(cx, |f, cx| f.ask_all(DIR, &list, cx));
    fake::settle(cx, |cx| facts.read_with(cx, |f, _| f.has_all(DIR)));
    // The first read was the two with a comment.
    assert_eq!(backend.calls()[1..], [["C:\\x\\f0007.jpg"]], "that one, from its file");
    assert_eq!(backend.index_asked().len(), 1, "the index is not asked again for it");
    assert!(marks_are(&facts, cx, "C:\\x\\f0007.jpg", &blue));
}

/// Measures (`cargo test -p glint-views row_facts -- --ignored --nocapture`): 10,000 marked entries sorted by label,
/// from `ask_all` to `has_all`, with the index's answer in hand and with the files' read answering at once.
/// It cannot say what the real index or 10,000 real files cost: only what Glint's own side adds (the batch,
/// the map, the keeping of the marks).
#[gpui_kit::test]
#[ignore = "measures, prints"]
fn measured_ten_thousand_marked_entries_from_the_index_and_from_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let n = 10_000;
    let list = entries(n);
    let marks = marked(Some("Red"), &["Work"], None);
    for (name, from_index) in [("files", false), ("index", true)] {
        let backend = fake::MarksBackend::with(&[]);
        let items = (0..n)
            .map(|i| in_index(&format!("f{i:04}.jpg"), Some("Red"), &["Work"], false))
            .collect();
        if from_index {
            backend.indexed(items);
        }
        for e in &list {
            backend.put(e.path.to_str().unwrap(), marks.clone());
        }
        let dir = format!("dir:{name}");
        let facts = marks_app(cx, &backend);
        let start = std::time::Instant::now();
        facts.update(cx, |f, cx| f.ask_all(&dir, &list, cx));
        fake::settle(cx, |cx| facts.read_with(cx, |f, _| !f.reading()));
        let held = facts.read_with(cx, |f, _| f.has_all(&dir));
        let all: HashMap<_, _> = facts.read_with(cx, |f, _| {
            list.iter()
                .filter_map(|e| Some((e.path.clone(), f.marks_of(&dir, &e.path)?.clone())))
                .collect()
        });
        println!(
            "{name}: has_all={held}, {} rows' marks in {:?}, files read: {}",
            all.len(),
            start.elapsed(),
            backend.paths_read()
        );
    }
}
