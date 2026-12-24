//! What is said of each failure, and the card that says it.

use super::*;
use crate::components::preview::MIN_WIDTH;
use crate::testing::{self, clipboard_text, entry_of, has, has_id};
use glint_core::archive::{Damage, Refused};
use glint_core::fsx::ListError;
use glint_model::i18n::{Language, speaking};
use gpui_kit::accesskit::Live;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{ScrollDelta, TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::rc::Rc;

/// Windows' error `code`, as reading a file gives it.
fn windows(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

#[test]
fn a_file_that_cannot_be_read_is_told_in_words_with_windows_own_apart() {
    for (code, why) in [
        (2, "This file doesn't exist (anymore)."),
        (5, "You don't have permission to read this file."),
        (32, "Another app is using this file, so it can't be read right now."),
        (33, "Another app is using this file, so it can't be read right now."),
        // ERROR_CRC, for which only Windows has words.
        (23, "Something went wrong while reading it."),
    ] {
        let trouble = Trouble::from(&windows(code));
        assert_eq!(trouble.headline, "Can't show this file");
        assert_eq!(trouble.why, why);
        assert_eq!(trouble.raw.as_deref(), Some(&*windows(code).to_string()), "{code}");
        assert!(trouble.passing, "{code}: the next try may end otherwise");
    }
}

#[test]
fn an_archives_failure_is_tried_again_only_when_what_it_wants_may_come() {
    let missing = || "pack.r00".to_string();
    for failure in [
        Failure::NoSevenZip,
        Failure::NoSpace { need: 5000, free: 10 },
        Failure::NotFound,
        Failure::NoRarReader(windows(5).into()),
        Failure::Io(windows(32).into()),
        Failure::Unreadable(Unreadable::NextVolumeMissing(missing())),
        Failure::Unreadable(Unreadable::CabinetNotBeside(missing())),
    ] {
        assert!(Trouble::from(&failure).passing, "{failure}");
    }
    for failure in [
        Failure::Damaged(Damage::Zip("bad header".to_string())),
        Failure::Unsupported("Quantum".to_string()),
        Failure::Unreadable(Unreadable::SplitZip),
        Failure::TooManyEntries(1 << 30),
        Failure::TooBig {
            size: 1 << 40,
            refused: Refused::Preview,
        },
    ] {
        let trouble = Trouble::from(&failure);
        assert!(!trouble.passing, "{failure}");
        assert_eq!((trouble.why.to_string(), trouble.raw), (failure.to_string(), None));
    }
}

/// However an error is wrapped on its way here, the same is said of it.
#[test]
fn a_failure_is_told_the_same_from_wherever_it_comes() {
    let locked = Trouble::from(&windows(32));
    let in_archive = || archive::Error::Failure(Failure::Io(windows(32).into()));
    assert_eq!(Trouble::from(&fsx::Error::File(windows(32))), locked);
    assert_eq!(Trouble::from(&in_archive()), locked);
    assert_eq!(Trouble::from(&ArchiveError::Archive(in_archive())), locked);
    assert_eq!(Trouble::from(&Unread::Read(fsx::Error::Io(windows(32)))), locked);
    let folder = Trouble::from(&CountError::List(ListError::other("C:\\a", "Access is denied.")));
    assert_eq!(folder.line(), "Can't open this folder · Access is denied.");
}

#[test]
fn a_document_that_cannot_be_read_says_what_is_the_matter_with_it() {
    let of = |error: doctext::Error| Trouble::from(&Unread::Document(error));
    let worker = |error| of(doctext::Error::Worker(error));
    assert_eq!(of(doctext::Error::Io(windows(32))), Trouble::from(&windows(32)));
    assert_eq!(worker(WorkerError::Ended), Trouble::broken_off());
    for (trouble, why, raw, passing) in [
        (
            of(doctext::Error::TooBig),
            "The document is over 256 MB, too big to read.",
            None,
            false,
        ),
        (
            of(doctext::Error::Locked),
            "The document is locked with a password, or in an older format of Office.",
            None,
            false,
        ),
        (
            worker(WorkerError::Start(windows(5))),
            "Glint couldn't start the process that reads documents.",
            Some(windows(5).to_string()),
            true,
        ),
        (
            worker(WorkerError::Unread("invalid Zip archive".to_owned())),
            "This document is damaged, or isn't one inside.",
            Some("invalid Zip archive".to_owned()),
            false,
        ),
    ] {
        assert_eq!((&*trouble.why, trouble.raw.as_deref()), (why, raw.as_deref()));
        assert_eq!(trouble.passing, passing, "{why}");
    }
}

/// The card of `trouble`, and how often another try was asked for.
struct Shown {
    trouble: Trouble,
    tries: Rc<Cell<usize>>,
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tries = self.tries.clone();
        let told = Told::new(&self.trouble).or_again(move |_, _, _| tries.set(tries.get() + 1));
        div()
            .size_full()
            .child(cant_show(&entry_of("C:\\docs\\a.pdf"), told, cx))
    }
}

/// The card of `trouble` in a window of its own.
fn show(cx: &mut TestAppContext, trouble: Trouble) -> (VisualTestContext, Rc<Cell<usize>>) {
    cx.update(testing::init);
    let tries = Rc::<Cell<usize>>::default();
    let asked = tries.clone();
    let (visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Shown { trouble, tries: asked }));
    (visual, tries)
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(|window, cx| window.click(id, cx));
    testing::frames(visual);
}

#[gpui_kit::test]
fn the_card_says_what_and_why_and_the_error_itself_on_request(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tries) = show(cx, Trouble::from(&windows(5)));
    let words = testing::by_id(&mut visual, "preview-trouble");
    assert_eq!(words.role(), Some(Role::Alert));
    assert_eq!(words.live(), Some(Live::Polite), "a screen reader is told of it");
    assert_eq!(
        words.label(),
        Some("Can't show this file · You don't have permission to read this file.")
    );

    let error = windows(5).to_string();
    assert!(!has(&mut visual, &error));
    let opened = |visual: &mut VisualTestContext| testing::by_id(visual, "preview-error-details").expanded();
    assert_eq!(opened(&mut visual), Some(false));
    click(&mut visual, "preview-error-details");
    assert_eq!(opened(&mut visual), Some(true));
    assert!(has(&mut visual, &error));
    click(&mut visual, "preview-error-copy");
    assert_eq!(clipboard_text(&mut visual), Some(error.clone()));
    click(&mut visual, "preview-error-details");
    assert!(!has(&mut visual, &error));

    assert_eq!(tries.get(), 0);
    click(&mut visual, "preview-try-again");
    assert_eq!(tries.get(), 1);
}

#[gpui_kit::test]
fn the_card_has_no_buttons_that_do_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = show(cx, Trouble::new("It isn't a PDF inside."));
    assert!(has_id(&mut visual, "preview-trouble"));
    for id in ["preview-try-again", "preview-error-details"] {
        assert!(!has_id(&mut visual, id), "{id}");
    }
}

/// In a pane of the least width, and one too low for the card, everything is inside it or can be scrolled to.
#[gpui_kit::test]
fn the_card_keeps_inside_a_small_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, _) = show(cx, Trouble::from(&windows(32)));
        testing::set_rtl(rtl);
        click(&mut visual, "preview-error-details");
        visual.simulate_resize(size(px(MIN_WIDTH), px(150.)));
        let copy = |visual: &mut VisualTestContext| testing::by_id(visual, "preview-error-copy").bounds();
        let within = |bounds: Bounds<Pixels>| bounds.left() >= px(0.) && bounds.right() <= px(MIN_WIDTH);
        for id in [
            "preview-trouble",
            "preview-try-again",
            "preview-error-details",
            "preview-error-copy",
        ] {
            let bounds = testing::by_id(&mut visual, id).bounds();
            assert!(within(bounds), "{id}, right to left: {rtl}: {bounds:?}");
        }
        assert!(copy(&mut visual).bottom() > px(150.), "it is too high for the pane");
        visual.update(|window, cx| {
            window.scroll("preview-failed", ScrollDelta::Pixels(point(px(0.), px(-900.))), cx);
        });
        let scrolled = copy(&mut visual);
        testing::set_rtl(false);
        assert!(scrolled.bottom() <= px(150.), "right to left: {rtl}: {scrolled:?}");
    }
}

#[gpui_kit::test]
fn the_card_speaks_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    speaking(Language::Pseudo, || {
        let trouble = Trouble::from(&windows(23));
        let line = trouble.line();
        let (mut visual, _) = show(cx, trouble);
        assert_eq!(
            line,
            i18n::join(
                &[t!("Can't show this file"), t!("Something went wrong while reading it.")],
                Separator::Dot
            )
        );
        for text in [line, t!("Try again"), t!("Error details")] {
            assert!(has(&mut visual, &text), "{text}");
        }
    });
}

#[gpui_kit::test]
fn a_kind_without_a_preview_is_told_as_no_error(cx: &mut TestAppContext) {
    struct Unshown;
    impl Render for Unshown {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            no_preview(&entry_of("C:\\docs\\a.eps"), "There is none.".into(), cx)
        }
    }
    let _guard = testing::lock();
    cx.update(testing::init);
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Unshown));
    assert_eq!(testing::role_of(&mut visual, "There is none."), Some(Role::Status));
    assert!(!has_id(&mut visual, "preview-trouble"));
}
