//! Files dropped into an archive: on its row, and in the list that shows what is in it.

use super::*;
use crate::explorer::{AddRequest, FileOp};
use crate::platform::dragdrop::DropPlace;
use glint_win::window::drop::Drag;

const ZIP: &str = r"C:\pack\photos.zip";
const RAR: &str = r"C:\pack\old.rar";
const REPORT: &str = r"D:\Work\report.docx";

/// `C:\pack` with a rar and a zip, each with a folder in it.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    let files = ["notes.txt", "old.rar", "photos.zip"];
    disk.folder(r"C:\pack", files.map(|name| file(r"C:\pack", name, 10, 0)).to_vec());
    for archive in [ZIP, RAR] {
        let inside = vec![folder(archive, "2024"), file(archive, "readme.txt", 1, 0)];
        disk.archive_folder(archive, archive, inside);
    }
    disk.folder(r"D:\Work", vec![file(r"D:\Work", "report.docx", 5, 0)]);
    disk
}

/// The report, added to `folder` of the zip. `check` says that it is to go once the zip is known to hold it.
fn request(folder: &str, check: bool) -> AddRequest {
    AddRequest {
        paths: vec![REPORT.into()],
        archive: ZIP.into(),
        folder: folder.into(),
        check,
    }
}

fn added(disk: &FakeDisk) -> Vec<AddRequest> {
    disk.additions().into_iter().map(|(request, _)| request).collect()
}

/// Whether the report was deleted.
fn is_gone(disk: &FakeDisk) -> bool {
    let gone = |op: &FileOp| matches!(op, FileOp::Delete { paths, .. } if paths == &[PathBuf::from(REPORT)]);
    disk.ops().iter().any(gone)
}

impl Ui {
    /// Lets the report go at `at`, where it is already.
    fn let_go(&mut self, answers: &DropAnswers, at: Point<Pixels>, drag: Drag) {
        let event = DropEvent::Drop {
            paths: vec![REPORT.into()],
            x: f32::from(at.x),
            y: f32::from(at.y),
            drag,
        };
        self.dispatch(answers, event);
        self.visual.run_until_parked();
        self.frame();
    }

    fn below_the_rows(&mut self) -> Point<Pixels> {
        let area = self.area();
        point(area.center().x, area.bottom() - px(20.))
    }
}

/// Issue #148.
#[gpui_kit::test]
fn files_dropped_in_an_open_zip_go_into_the_folder_under_the_pointer_else_the_one_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, ZIP);
    let answers = DropAnswers::default();
    let (row, below) = (ui.row_at(0).center(), ui.below_the_rows());
    for (at, name, lit, folder) in [
        (row, "2024", Some(PathBuf::from(ZIP).join("2024")), "2024"),
        (below, "photos.zip", None, ""),
    ] {
        let Answer::Accept(under) = ui.over(&answers, &[REPORT], at) else {
            panic!("{name} takes files");
        };
        assert_eq!((under.name.as_str(), under.copy.as_str()), (name, "Add to %1"));
        assert_eq!(under.place, DropPlace::Archive { moves: false });
        assert_eq!(ui.frame_of().drop_row, lit);
        ui.let_go(&answers, at, testing::plain_drag());
        assert_eq!(added(&disk).last(), Some(&request(folder, false)));
    }
    assert_eq!(disk.ops(), [], "the originals stay");
}

#[gpui_kit::test]
fn shift_moves_files_into_a_zip_and_so_does_any_drop_once_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let answers = DropAnswers::default();
    for settings_say_so in [false, true] {
        let disk = disk();
        let mut ui = open(cx, &disk, ZIP);
        ui.visual.update(|_, cx| {
            state::update(cx, |settings| settings.archives.deletes_originals = settings_say_so);
        });
        let drag = if settings_say_so {
            testing::plain_drag()
        } else {
            testing::drag_for(DropEffect::Move)
        };
        let at = ui.below_the_rows();
        let place = DropPlace::Archive { moves: settings_say_so };
        assert!(matches!(ui.over(&answers, &[REPORT], at), Answer::Accept(under) if under.place == place));
        ui.let_go(&answers, at, drag);
        assert_eq!(added(&disk), [request("", true)]);
        assert!(is_gone(&disk), "{:?}", disk.ops());
    }
}

#[gpui_kit::test]
fn an_archive_that_cant_be_written_refuses_files_open_or_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, RAR);
    let answers = DropAnswers::default();
    for at in [ui.row_at(0).center(), ui.below_the_rows()] {
        assert_eq!(ui.over(&answers, &[REPORT], at), Answer::Refuse);
        ui.let_go(&answers, at, testing::plain_drag());
    }
    // On its row in a folder, the files go into that folder.
    let mut ui = open(cx, &disk, r"C:\pack");
    let row = ui.row_at(1).center();
    ui.over(&answers, &[REPORT], row);
    ui.visual.background_executor.advance_clock(Duration::from_millis(300));
    ui.frame();
    assert_eq!(answers.get(), under("pack"));
    assert_eq!(added(&disk), []);
}

#[gpui_kit::test]
fn a_file_dropped_on_a_zips_row_is_added_to_it_and_shift_moves_it_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let answers = DropAnswers::default();
    for (drag, moves) in [
        (testing::plain_drag(), false),
        (testing::drag_for(DropEffect::Move), true),
    ] {
        let disk = disk();
        let mut ui = open(cx, &disk, r"C:\pack");
        let row = ui.row_at(2).center();
        ui.over(&answers, &[REPORT], row);
        ui.visual.background_executor.advance_clock(Duration::from_millis(300));
        ui.frame();
        ui.let_go(&answers, row, drag);
        assert_eq!(added(&disk), [request("", moves)]);
        assert_eq!(is_gone(&disk), moves);
        assert!(disk.compressions().is_empty(), "no new archive is made");
        let is_lego = |event: &FileListEvent| matches!(event, FileListEvent::FileLego(_));
        assert!(!ui.events().iter().any(is_lego), "the window has nothing left to do");
    }
}
