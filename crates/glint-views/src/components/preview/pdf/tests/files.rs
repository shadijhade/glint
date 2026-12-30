//! When a PDF has its file open: only while there is something to draw, and not while core works on it.

use super::super::worker::IDLE;
use super::*;
use async_channel::Receiver;
use glint_core::host::previews;
use glint_model::paths::into_text;
use std::time::Instant;

/// Has page `page` drawn, and gives it once it is.
fn drawn(session: &Session, replies: &Receiver<Reply>, page: usize) -> Arc<RenderImage> {
    session.want(vec![small(page)]);
    loop {
        match replies.recv_blocking().expect("the thread runs") {
            Reply::Page { want, image } if want.page == page => return image.expect("the page is drawn"),
            Reply::Failed(error) => panic!("{error:?}"),
            _ => {}
        }
    }
}

fn small(page: usize) -> Want {
    Want {
        page,
        width: 200,
        height: 100,
    }
}

/// Waits until `done` is true.
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(IDLE / 10);
    }
}

/// Windows neither recycled a PDF nor let it be written anew for as long as it was previewed (#161).
#[test]
fn the_file_of_a_pdf_is_free_for_glint_at_once_and_for_others_when_nothing_is_drawn() {
    let dir = Scratch::new("pdf-let-go");
    let path = dir.join("تقرير.pdf");
    let pdf = written_pdf(3, 200, 100);
    std::fs::write(&path, &pdf).expect("a temp file");
    let (session, replies) = Session::start(Arc::new(WindowsPdf), path.clone(), None);
    drawn(&session, &replies, 0);

    // In a folder that Glint works on.
    let freed = previews::release(&[dir.to_string_lossy().into_owned()]);
    std::fs::write(&path, "another").expect("the PDF let go of the file");
    std::fs::write(&path, &pdf).expect("the PDF let go of the file");
    session.want(vec![small(1)]);
    std::thread::sleep(IDLE * 2);
    let mut heard = std::iter::from_fn(|| replies.try_recv().ok());
    let is_read = heard.any(|reply| matches!(reply, Reply::Page { .. }));
    assert!(!is_read, "the page waits until Glint is done");
    std::fs::write(&path, &pdf).expect("the PDF let go of the file");
    drop(freed);
    let page = drawn(&session, &replies, 1);
    let middle = (50 * 200 + 100) * 4;
    let bytes = page.as_bytes(0).expect("pixels");
    assert_eq!(bytes[middle..middle + 4], [255, 0, 0, 255], "blue in the middle");

    wait_until("the PDF lets go of the file", || std::fs::write(&path, &pdf).is_ok());
    drawn(&session, &replies, 2);
}

/// Core works on a file only once nothing reads it, though the page being drawn takes long or its view is gone.
#[test]
fn core_waits_for_the_page_that_is_drawn() {
    for is_left in [false, true] {
        let fake = Fake::letter(2);
        let path = PathBuf::from(format!("C:\\docs\\drawn-{is_left}.pdf"));
        let (session, replies) = Session::start(Arc::new(fake.clone()), path.clone(), None);
        drawn(&session, &replies, 0);
        wait_until("the PDF lets go of the file", || !fake.has_file());
        let gate = lock(&fake.screen);
        session.want(vec![small(1)]);
        wait_until("the page is begun", || fake.has_file());
        let session = (!is_left).then_some(session);
        let asked = std::thread::spawn(move || previews::release(&[into_text(path)]));
        std::thread::sleep(IDLE);
        assert!(!asked.is_finished(), "the page is still being drawn");
        assert!(fake.has_file());
        drop(gate);
        let freed = asked.join().expect("no panic");
        assert!(!fake.has_file());
        drop((freed, session));
    }
}
