//! Windows' question before a delete, read and answered from another thread, on a desktop that nobody sees.

use super::*;
use crate::desktop::unseen;
use crate::file_dialog::testing::wait;
use crate::operation_window::testing::{Work, done, from_and_to, window_where};
use windows::Win32::UI::WindowsAndMessaging::WM_NEXTDLGCTL;

#[test]
fn a_window_that_is_no_dialog_box_asks_nothing() {
    let nothing = Hwnd::from_raw(0x7FFF_0000);
    assert_eq!(about(nothing), None);
    assert!(!is_question_box(nothing));
    assert_eq!(keyboard_on(nothing), None);
    assert!(give(nothing, Answer::No).is_err());
}

#[test]
fn windows_has_a_title_for_every_kind_of_delete() {
    let of = |about: About| titles().iter().filter(|(_, of)| *of == about).count();
    let all = [About::File, About::Folder, About::Item, About::Several];
    assert_eq!(all.map(of), [1, 1, 2, 2], "{:?}", titles());
    assert!(titles().iter().all(|(title, _)| !title.is_empty()));
}

#[test]
fn questions_of_a_process_on_a_desktop_that_nobody_sees() {
    unseen("delete_question::tests::a_delete_asks_and_goes_by_the_answer");
}

#[test]
#[ignore = "the test before runs it in a process on a desktop that nobody sees"]
fn a_delete_asks_and_goes_by_the_answer() {
    let folder = std::env::temp_dir().join(format!("glint-delete-question-{}", std::process::id()));
    let asked = |files: usize, kind: About, answer: Answer| {
        std::thread::scope(|threads| {
            let deletes = threads.spawn(|| done(Work::Delete, &folder, files, Duration::ZERO));
            let window = wait("the question", || window_where(|window| about(window).is_some()));
            assert_eq!(about(window), Some(kind));
            assert!(is_question_box(window));
            let said = read(window).expect("the dialog box answers");
            wait("the keyboard", || keyboard_on(window).filter(|on| *on == Answer::Yes));
            // SAFETY: Windows checks the handle. The message is what Tab comes to, and carries no pointer.
            unsafe { PostMessageW(Some(window.get()), WM_NEXTDLGCTL, WPARAM(0), LPARAM(0)) }.expect("it is there");
            wait("the other button", || {
                keyboard_on(window).filter(|on| *on == Answer::No)
            });
            give(window, answer).expect("the dialog box is there");
            assert_eq!(deletes.join().expect("the delete ends"), answer == Answer::Yes);
            wait("its end", || (!window.is_window()).then_some(()));
            let left = std::fs::read_dir(from_and_to(&folder).0).expect("the folder").count();
            assert_eq!(left, if answer == Answer::Yes { 0 } else { files });
            said
        })
    };
    let one = asked(1, About::File, Answer::No);
    let several = asked(3, About::Several, Answer::Yes);
    let _ = std::fs::remove_dir_all(&folder);

    for said in [&one, &several] {
        let all = [&said.title, &said.text, &said.yes, &said.no];
        assert!(all.into_iter().all(|text| !text.is_empty()), "{said:?}");
    }
    assert!(several.item.is_empty() && several.details.is_empty(), "{several:?}");
    // Windows can leave out the extension.
    assert!(one.item.to_str().expect("text").starts_with("file 000"), "{one:?}");
    assert!(!one.details.is_empty(), "{one:?}");
}
