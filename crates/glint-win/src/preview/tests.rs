#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::stage::{Answer, Call, Stage};
use super::*;
use crate::com::{CallCanceller, sta};
use crate::popup::Popup;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, E_NOINTERFACE, E_NOTIMPL};
use windows::Win32::UI::Shell::{IPreviewHandlerFrame_Impl, PREVIEWHANDLERFRAMEINFO};
use windows::Win32::UI::WindowsAndMessaging::MSG;
use windows::core::implement;

/// A frame that wants no keys.
#[implement(IPreviewHandlerFrame)]
struct Frame;

impl IPreviewHandlerFrame_Impl for Frame_Impl {
    fn GetWindowContext(&self) -> windows::core::Result<PREVIEWHANDLERFRAMEINFO> {
        Ok(PREVIEWHANDLERFRAMEINFO::default())
    }

    fn TranslateAccelerator(&self, _message: *const MSG) -> windows::core::Result<()> {
        Ok(())
    }
}

const AREA: Rect = Rect {
    left: 0,
    top: 0,
    right: 60,
    bottom: 40,
};

/// Starts what `stage` plays, with a file to show in `host`.
fn start(stage: &Stage, host: &Popup) -> (PreviewHandler, Result<(), CallError>) {
    let previewer = PreviewHandler::start(stage.previewer()).expect("the previewer starts");
    previewer
        .load(Path::new("report.docx"))
        .expect("the previewer takes the file");
    let shown = previewer.show(host.handle(), AREA, &Frame.into(), None);
    (previewer, shown)
}

/// A host's window, and this thread ready for COM.
fn host() -> Popup {
    sta();
    Popup::new(None, AREA, 0).expect("Windows makes the pop-up")
}

#[test]
fn text_files_have_a_previewer_and_made_up_types_have_none() {
    assert!(Previewer::for_extension("txt").is_some());
    assert_eq!(Previewer::for_extension("glint-no-such-type"), None);
}

#[test]
fn a_previewer_that_hangs_one_that_is_gone_and_one_that_refuses_are_told_apart() {
    let of = |code: HRESULT| {
        let failed = windows::core::Result::<()>::Err(code.into()).named("SetRect");
        Lost::from_error(&failed.expect_err("a failed call"))
    };
    assert_eq!(of(RPC_E_CALL_CANCELED), Some(Lost::Hung));
    for code in [
        RPC_E_DISCONNECTED,
        RPC_E_SERVERFAULT,
        RPC_E_SERVER_DIED,
        CO_E_OBJNOTCONNECTED,
        HRESULT(0x8007_06BA_u32.cast_signed()),
        HRESULT(0x8007_06BE_u32.cast_signed()),
    ] {
        assert_eq!(of(code), Some(Lost::Ended), "{code:?}");
    }
    for code in [E_FAIL, E_NOTIMPL, E_NOINTERFACE, E_ACCESSDENIED] {
        assert_eq!(of(code), None, "{code:?}");
    }
}

#[test]
fn a_busy_previewer_is_told_from_one_that_fails_and_takes_the_file_later() {
    let failed = |code: HRESULT| {
        let failed = windows::core::Result::<()>::Err(code.into()).named("CoCreateInstance");
        failed.expect_err("a failed call")
    };
    for code in [
        RPC_E_CALL_REJECTED,
        RPC_E_SERVERCALL_RETRYLATER,
        RPC_E_SERVERCALL_REJECTED,
    ] {
        let error = failed(code);
        assert!(is_busy(&error) && Lost::from_error(&error).is_none(), "{code:?}");
    }
    for code in [E_FAIL, E_ACCESSDENIED, RPC_E_CALL_CANCELED, RPC_E_SERVER_DIED] {
        assert!(!is_busy(&failed(code)), "{code:?}");
    }

    let (host, stage) = (host(), Stage::new());
    stage.on(Call::Create, Answer::Busy);
    let busy = PreviewHandler::start(stage.previewer()).expect_err("it is busy");
    assert!(is_busy(&busy));
    stage.does(Call::Create);
    let (_, shown) = start(&stage, &host);
    shown.expect("the previewer draws the file");
}

/// One that is told its area only after it drew would lay the file out a second time.
#[test]
fn a_previewer_knows_its_file_and_its_area_before_it_draws() {
    let (host, stage) = (host(), Stage::new());
    let (previewer, shown) = start(&stage, &host);
    shown.expect("the previewer draws the file");
    assert_eq!(
        stage.asked(),
        [
            Call::Create,
            Call::Initialize,
            Call::SetWindow,
            Call::SetRect,
            Call::DoPreview
        ]
    );
    assert!(host.handle().guest().is_some(), "it draws in the pop-up");

    previewer.unload().expect("the previewer lets go of the file");
    assert_eq!(stage.asked(), [Call::Unload]);
    assert_eq!(host.handle().guest(), None);
    assert_eq!(stage.alive(), 0, "and is released");
}

#[test]
fn a_previewer_that_hung_is_waited_for_once_and_left_behind_with_its_pop_up() {
    let (host, stage) = (host(), Stage::new());
    stage.on(Call::DoPreview, Answer::Hangs);
    let canceller = CallCanceller::enable().expect("COM lets calls be cancelled");
    let watchdog = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        // The call may not have started yet on a busy PC.
        while canceller.cancel().is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let (previewer, shown) = start(&stage, &host);
    watchdog.join().expect("the call is cancelled");
    let failed = shown.expect_err("it hangs");
    assert_eq!(Lost::from_error(&failed), Some(Lost::Hung));
    assert_eq!(stage.asked().last(), Some(&Call::DoPreview));

    // With no one to cancel it, one more wait would last for good.
    let started = Instant::now();
    let again = previewer.set_rect(AREA).expect_err("it is lost");
    assert_eq!(
        (again.call(), again.code()),
        ("IPreviewHandler::SetRect", RPC_E_CALL_CANCELED)
    );
    assert!(previewer.unload().is_err());
    let left = host.handle();
    drop(host);
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert!(left.is_window() && !left.is_visible());
    assert_eq!((stage.asked(), stage.alive()), (Vec::new(), 1));
}

#[test]
fn a_previewer_that_ended_is_not_asked_again_and_one_that_refuses_is() {
    let (host, stage) = (host(), Stage::new());
    stage.on(Call::DoPreview, Answer::Ends);
    let (gone, shown) = start(&stage, &host);
    assert_eq!(Lost::from_error(&shown.expect_err("it ends")), Some(Lost::Ended));
    assert_eq!(stage.asked().last(), Some(&Call::DoPreview));
    assert!(gone.unload().is_err());
    assert_eq!(stage.asked(), []);

    let stage = Stage::new();
    stage.on(Call::DoPreview, Answer::Refuses);
    let (refusing, shown) = start(&stage, &host);
    assert_eq!(Lost::from_error(&shown.expect_err("it can't draw the file")), None);
    assert_eq!(stage.asked().last(), Some(&Call::DoPreview));
    refusing.unload().expect("it still lets go of the file");
    assert_eq!((stage.asked(), stage.alive()), (vec![Call::Unload], 0));
}
