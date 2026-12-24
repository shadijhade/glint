//! Files held over a program, or over a shortcut to one.

use super::*;
use crate::aware;
use glint_core::fsx::{Drive, DriveKind};
use glint_model::aware::Part;

impl Ui {
    /// What the pill says once `photo.png` was held over the row at `index` for a moment.
    fn held_over(&mut self, answers: &DropAnswers, index: usize) -> Option<String> {
        let at = self.row_at(index).center();
        self.over(answers, &[r"C:\a\photo.png"], at);
        self.frame();
        // What the shortcut leads to is known now: the pointer has to rest on it from here on.
        self.dispatch(
            answers,
            DropEvent::Over {
                x: f32::from(at.x) + 1.,
                y: f32::from(at.y),
            },
        );
        self.visual
            .background_executor
            .advance_clock(Duration::from_millis(260));
        self.frame();
        self.frame_of().drop_pill.as_ref().map(|(_, words)| words.clone())
    }
}

#[gpui_kit::test]
fn files_held_over_a_program_or_a_shortcut_to_one_open_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names = ["Notes.lnk", "Paint.lnk", "zoom.exe"];
    disk.folder(r"C:\tools", names.map(|name| file(r"C:\tools", name, 10, 0)).to_vec());
    disk.set_drives(vec![Drive {
        path: r"C:\".into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    }]);
    let mut ui = open(cx, &disk, r"C:\tools");
    let task = ui.explorer.update(cx, Explorer::refresh_drives);
    cx.foreground_executor().block_test(task);
    let leads_to = |shortcut: &str| match shortcut {
        r"C:\tools\Paint.lnk" => r"C:\paint\paint.exe",
        _ => r"C:\notes.txt",
    };
    let still = aware::Sources::still();
    let probe: aware::Probe = Rc::new(move |asks, _, _| {
        let senders = RefCell::new(Vec::new());
        let (sender, answers) = async_channel::unbounded();
        senders.borrow_mut().push(sender);
        for ask in asks {
            let target = Part::Target(leads_to(&ask.path).into());
            testing::send_answer(&senders, 0, &ask.path, target);
        }
        answers
    });
    cx.update(|cx| aware::init_with(cx, aware::Sources { probe, ..still }));
    ui.frame();
    let answers = DropAnswers::default();
    assert_eq!(ui.held_over(&answers, 0), None, "it leads to a document");
    assert_eq!(ui.held_over(&answers, 2).as_deref(), Some("Open in zoom"));
    assert_eq!(ui.held_over(&answers, 1).as_deref(), Some("Open in Paint"));

    let at = ui.row_at(1).center();
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: vec![r"C:\a\photo.png".into()],
            x: f32::from(at.x),
            y: f32::from(at.y),
            drag: testing::drag_for(DropEffect::Copy),
        },
    );
    ui.frame();
    let opened = LegoAction::OpenIn {
        files: vec![r"C:\a\photo.png".into()],
        program: r"C:\tools\Paint.lnk".into(),
    };
    assert!(ui.events().contains(&FileListEvent::FileLego(opened)));
}
