//! The host with a handler that the tests play ([`Stage`]), over a window that nobody sees.

use super::*;
use crate::core_bridge::{pump_until, take_message_window};
use async_channel::{Receiver, TryRecvError};
use glint_model::paths::into_text;
use glint_win::message::{pump, send_close};
use glint_win::preview::stage::{Answer, Call, Stage};
use glint_win::window::each_top_level;
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::MutexGuard;
use std::time::Instant;
use windows::Win32::Foundation::E_FAIL;

/// Where the pane is in its window.
const PANE: Logical = Logical {
    x: 25.0,
    y: 15.0,
    width: 160.0,
    height: 90.0,
};

/// The handler that never gets a file, and keeps the program running for the next one from the first preview on.
const SPARE: usize = 1;

/// A window with a pane, and a handler that the test plays.
struct Scene {
    stage: Stage,
    window: Popup,
    /// The thread of the handler's program posts its jobs to this one.
    _jobs: MutexGuard<'static, ()>,
}

impl Scene {
    fn new() -> Self {
        let jobs = take_message_window();
        ui_ready();
        let scene = Self {
            stage: Stage::new(),
            window: window(),
            _jobs: jobs,
        };
        install_subclass(scene.window.handle());
        scene
    }

    fn owner(&self) -> Hwnd {
        self.window.handle()
    }

    /// Asks for a preview of `path` as a view does, up to the job that opens it.
    fn request(&self, path: &Path) -> (Request, Receiver<Event>) {
        let (view, events) = async_channel::unbounded();
        (Request::new(self.owner(), Some(PANE), path, false, view), events)
    }

    /// Runs the job that opens a preview, up to the start of its handler's program.
    fn open(&self, request: Request) {
        let previewer = self.stage.previewer();
        serialized(move || open_job(request, Ok(previewer)));
    }

    /// Opens a preview of `path` for a view, up to the first thing the view hears.
    fn show(&self, path: &Path) -> (Token, Receiver<Event>) {
        let (request, events) = self.request(path);
        let token = request.token;
        self.open(request);
        hears(&events);
        (token, events)
    }

    /// Waits until the handler was asked for `call` that many times. False when that takes too long.
    fn is_asked(&self, call: Call, times: usize) -> bool {
        let so_far = Cell::new(0);
        pump_until(|| {
            let more = self.stage.asked().into_iter().filter(|asked| *asked == call).count();
            so_far.set(so_far.get() + more);
            so_far.get() >= times
        })
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        close_current(HUNG);
        HOST.with(|host| host.borrow_mut().programs.end(HUNG));
    }
}

/// Waits until a view hears of its preview, or that it gets none.
fn hears(events: &Receiver<Event>) {
    let heard = pump_until(|| !events.is_empty() || events.is_closed());
    assert!(heard, "the view hears of its preview");
}

/// A window to the right of and below every monitor. It is a pop-up, which has no taskbar button and leaves the user's
/// windows alone.
fn window() -> Popup {
    glint_win::com::sta();
    let monitors = glint_win::window::monitors();
    let left = monitors.iter().map(|m| m.right).max().unwrap_or(0).saturating_add(4000);
    let top = monitors
        .iter()
        .map(|m| m.bottom)
        .max()
        .unwrap_or(0)
        .saturating_add(4000);
    let at = Rect {
        left,
        top,
        right: left + 800,
        bottom: top + 600,
    };
    let window = Popup::new(None, at, LIGHT_BACKGROUND).expect("a test window");
    window.handle().show_in(at).expect("the test window shows");
    window
}

/// A path of the test's own, as the files that previews have are the process's.
fn file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("glint-host-{}-{name}", std::process::id()))
}

/// The pop-up on screen.
fn popup() -> Option<Hwnd> {
    HOST.with(|host| Some(host.borrow().shown.as_ref()?.drawing.popup.handle()))
}

/// The highest of the top-level windows that `is` one.
fn highest(is: impl Fn(Hwnd) -> bool) -> Option<Hwnd> {
    let mut found = None;
    each_top_level(|window| {
        found = is(window).then_some(window);
        if found.is_some() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    found
}

fn stopped(lost: Lost) -> Event {
    Event::Unavailable(Reason::Stopped(lost))
}

#[test]
fn a_preview_is_laid_out_once_over_its_pane_and_ends_with_its_view() {
    let scene = Scene::new();
    let (token, events) = scene.show(&file("once.docx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    assert_eq!(
        scene.stage.asked(),
        [
            // The spare one, before that for the file.
            Call::Create,
            Call::Create,
            Call::Initialize,
            Call::SetWindow,
            Call::SetRect,
            Call::DoPreview
        ]
    );
    let shown = popup().expect("a pop-up");
    assert!(shown.is_visible());
    assert_eq!(shown.rect().ok(), Some(PANE.on_screen(scene.owner())));

    unload(token);
    assert!(!shown.is_visible(), "it is out of sight at once");
    assert!(pump_until(|| scene.stage.alive() == SPARE), "the handler is let go of");
    assert!(!shown.is_window());
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
}

/// Office's previewers take the keyboard while they draw. The window comes to the front as it gets it back, and Windows
/// left the pop-up behind it, where nobody saw it until the window was next activated (#75).
#[test]
fn a_preview_is_over_a_window_that_came_to_the_front_while_it_was_drawn() {
    let scene = Scene::new();
    let owner = scene.owner();
    scene.stage.during(Call::DoPreview, move || {
        // The keyboard stays the user's here, so the window is put above the pop-up by hand.
        let drawn_in = |window: Hwnd| window.process_id() == std::process::id() && window.guest().is_some();
        if let Some(popup) = highest(drawn_in) {
            owner.put_above(popup);
        }
    });
    let (_, events) = scene.show(&file("behind.xlsx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    let shown = popup().expect("a pop-up");
    assert!(shown.is_visible());
    assert_eq!(highest(|window| window == shown || window == owner), Some(shown));
}

#[test]
fn what_an_older_view_asks_for_leaves_the_newer_ones_preview_alone() {
    let scene = Scene::new();
    let (before, heard_before) = scene.show(&file("before.docx"));
    let (_now, heard_now) = scene.show(&file("now.docx"));
    assert_eq!(heard_before.try_recv(), Ok(Event::Ready));
    assert_eq!(
        heard_before.try_recv(),
        Err(TryRecvError::Closed),
        "another view has it"
    );
    assert_eq!(heard_now.try_recv(), Ok(Event::Ready));

    hide(before);
    unload(before);
    pump();
    assert_eq!(scene.stage.alive(), SPARE + 1);
    assert!(popup().is_some_and(Hwnd::is_visible));
    assert_eq!(heard_now.try_recv(), Err(TryRecvError::Empty));
}

#[test]
fn another_view_of_the_same_file_takes_the_preview_over_unless_the_file_changed() {
    let scene = Scene::new();
    let path = file("same.docx");
    let (_, pane) = scene.show(&path);
    let shown = popup();
    let _ = scene.stage.asked();

    let (_, quick_look) = scene.show(&path);
    assert_eq!(scene.stage.asked(), [], "it is drawn already");
    assert_eq!(popup(), shown);
    assert_eq!(pane.try_recv(), Ok(Event::Ready));
    assert_eq!(pane.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(quick_look.try_recv(), Ok(Event::Ready));

    let (mut request, saved) = scene.request(&path);
    request.written = Some(SystemTime::now());
    scene.open(request);
    hears(&saved);
    assert!(
        scene.stage.asked().contains(&Call::DoPreview),
        "its new content is drawn"
    );
    assert_eq!(scene.stage.alive(), SPARE + 1);
    assert_eq!(saved.try_recv(), Ok(Event::Ready));
}

#[test]
fn a_request_that_was_overtaken_before_its_turn_starts_no_handler() {
    let scene = Scene::new();
    let (before, heard_before) = scene.request(&file("overtaken.docx"));
    let (now, heard_now) = scene.request(&file("overtakes.docx"));
    scene.open(before);
    assert_eq!(scene.stage.asked(), []);
    assert_eq!(heard_before.try_recv(), Err(TryRecvError::Closed));
    scene.open(now);
    hears(&heard_now);
    assert_eq!(heard_now.try_recv(), Ok(Event::Ready));
}

/// Excel's previewer is Excel, which takes a while to start and ends with the last handler it gave out (#75).
#[test]
fn the_next_file_finds_the_program_running() {
    let scene = Scene::new();
    let (first, events) = scene.show(&file("first.xlsx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    let (second, events) = scene.show(&file("second.xlsx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    unload(first);
    // As when a file that needs no handler is selected between two that do.
    unload(second);
    assert!(pump_until(|| popup().is_none()));
    let (_, events) = scene.show(&file("third.xlsx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    assert_eq!(scene.stage.ended(), 0, "it was started once");
}

#[test]
fn the_window_goes_on_while_a_program_starts_and_a_view_that_goes_gets_nothing() {
    let scene = Scene::new();
    let slow = || {
        let (go, starts) = channel::<()>();
        // The program starts once this thread, which would wait for it, says so.
        scene.stage.during(Call::Create, move || {
            let _ = starts.recv();
        });
        go
    };
    let go = slow();
    let (request, events) = scene.request(&file("slow.xlsx"));
    scene.open(request);
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty));
    drop(go);
    hears(&events);
    assert_eq!(events.try_recv(), Ok(Event::Ready));

    let _ = scene.stage.asked();
    let go = slow();
    let (request, events) = scene.request(&file("slow-and-gone.xlsx"));
    let token = request.token;
    scene.open(request);
    unload(token);
    drop(go);
    hears(&events);
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
    assert!(!scene.stage.asked().contains(&Call::Initialize));
    assert_eq!((popup(), scene.stage.alive()), (None, SPARE));
}

/// What a host calls to open a preview, and which time in a row: the first handler is the spare one. Other threads go on
/// meanwhile, and what they send to a window is handled.
const CALLS: [(Call, usize); 5] = [
    (Call::Create, 1),
    (Call::Create, 2),
    (Call::Initialize, 1),
    (Call::SetWindow, 1),
    (Call::DoPreview, 1),
];

#[test]
fn a_file_that_core_takes_back_is_let_go_of_after_whichever_call_the_handler_is_in() {
    let path = file("taken.docx");
    for call in CALLS {
        let scene = Scene::new();
        let paths = [into_text(&path)];
        scene.stage.during_nth(call, move || drop(held::take_back(&paths)));
        let (_, events) = scene.show(&path);
        assert_eq!(popup(), None, "{call:?}");
        // The view hears of it from within the call. In the first one another thread has yet to count the spare handler.
        assert!(pump_until(|| scene.stage.alive() == SPARE), "{call:?}");
        assert_eq!(events.try_recv(), Ok(Event::Released), "{call:?}");
        assert_eq!(events.try_recv(), Err(TryRecvError::Closed), "{call:?}");
    }
}

#[test]
fn a_window_that_closes_takes_its_preview_along_even_one_that_opens() {
    let scene = Scene::new();
    let (_, events) = scene.show(&file("closes.docx"));
    let shown = popup().expect("a pop-up");
    send_close(scene.owner());
    assert!(pump_until(|| popup().is_none()), "the preview goes with its window");
    assert_eq!(scene.stage.alive(), SPARE);
    assert!(!shown.is_window() && !scene.owner().is_window());
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
    drop(scene);

    for call in CALLS {
        let scene = Scene::new();
        let owner = scene.owner();
        scene.stage.during_nth(call, move || send_close(owner));
        let (_, events) = scene.show(&file("closes-early.docx"));
        assert!(!owner.is_window(), "{call:?}");
        assert_eq!(popup(), None, "{call:?}");
        assert!(pump_until(|| scene.stage.alive() == SPARE), "{call:?}");
        assert_eq!(events.try_recv(), Err(TryRecvError::Closed), "{call:?}");
    }
}

#[test]
fn a_handler_that_hangs_is_waited_for_once_and_not_used_again() {
    let scene = Scene::new();
    scene.stage.on(Call::DoPreview, Answer::Hangs);
    let began = Instant::now();
    let (_, events) = scene.show(&file("hangs.docx"));
    assert!(began.elapsed() >= HUNG && began.elapsed() < HUNG * 2);
    assert_eq!(events.try_recv(), Ok(stopped(Lost::Hung)));
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(popup(), None);
    let _ = scene.stage.asked();

    let began = Instant::now();
    let (_, events) = scene.show(&file("hangs-too.docx"));
    assert!(began.elapsed() < HUNG);
    assert_eq!(scene.stage.asked(), []);
    assert_eq!(events.try_recv(), Ok(stopped(Lost::Hung)));
}

/// Windows destroys a window's pop-ups with it, and waits for the program that draws in them.
#[test]
fn a_window_closes_at_once_over_a_handler_that_hangs() {
    let close = |owner: Hwnd| {
        let began = Instant::now();
        send_close(owner);
        assert!(!owner.is_window());
        assert!(began.elapsed() < HUNG / 2);
    };
    let scene = Scene::new();
    let _ = scene.show(&file("closes-over-hung.docx"));
    scene.stage.hang();
    close(scene.owner());
    assert!(pump_until(|| popup().is_none()), "it is let go of after that");
    drop(scene);

    let scene = Scene::new();
    let owner = scene.owner();
    let (started, closing) = channel();
    scene.stage.on(Call::DoPreview, Answer::Hangs);
    scene.stage.during(Call::DoPreview, move || {
        started
            .send(std::thread::spawn(move || close(owner)))
            .expect("the test waits");
    });
    let _ = scene.show(&file("closes-over-hung-early.docx"));
    let closing = closing.recv().expect("the window is closed");
    assert!(closing.join().is_ok(), "it closes while the handler hangs");
    assert_eq!(popup(), None);
}

#[test]
fn a_handler_whose_process_ended_gives_way_to_a_note_and_is_tried_again() {
    let scene = Scene::new();
    let (token, events) = scene.show(&file("ends.docx"));
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    scene.stage.on(Call::SetRect, Answer::Ends);
    let wider = Logical { width: 300.0, ..PANE };
    assert!(HOST.with(|host| host.borrow_mut().claims.place(token, wider)));
    apply();
    assert_eq!(events.try_recv(), Ok(stopped(Lost::Ended)));
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(popup(), None, "nothing is left over the pane");
    let _ = scene.stage.asked();

    let _ = scene.show(&file("ends-too.docx"));
    assert_eq!(scene.stage.asked().first(), Some(&Call::Create));
}

#[test]
fn a_handler_that_refuses_a_file_says_why_and_shows_the_next_one() {
    let scene = Scene::new();
    scene.stage.on(Call::Initialize, Answer::Refuses);
    let (_, events) = scene.show(&file("refused.docx"));
    let Ok(Event::Unavailable(Reason::Failed { why, error })) = events.try_recv() else {
        panic!("the view hears why");
    };
    assert_eq!(why, couldnt_show());
    assert!(
        error.contains("Initialize") && error.contains("0x80004005"),
        "the call, and Windows' words for what went wrong: {error}"
    );
    assert_eq!(scene.stage.alive(), SPARE);
    let _ = scene.stage.asked();
    let _ = scene.show(&file("refused-too.docx"));
    assert_eq!(scene.stage.asked().first(), Some(&Call::Create));
}

/// Word takes no calls while it asks the user something, and its preview gave up at once (#160).
#[test]
fn a_handler_whose_program_is_busy_is_asked_until_it_has_time() {
    for call in [Call::Create, Call::Initialize, Call::DoPreview] {
        let scene = Scene::new();
        scene.stage.on(call, Answer::Busy);
        let (request, events) = scene.request(&file("busy.docx"));
        scene.open(request);
        assert!(scene.is_asked(call, 3), "{call:?}");
        assert_eq!(events.try_recv(), Err(TryRecvError::Empty), "{call:?}");
        scene.stage.does(call);
        hears(&events);
        assert_eq!(events.try_recv(), Ok(Event::Ready), "{call:?}");
        assert_eq!(scene.stage.alive(), SPARE + 1, "{call:?}");
    }
}

#[test]
fn a_program_that_stays_busy_is_given_up_on_and_left_alone_once_nobody_waits() {
    let scene = Scene::new();
    scene.stage.on(Call::Create, Answer::Busy);
    let (mut request, events) = scene.request(&file("stays-busy.docx"));
    request.until = Instant::now() + PAUSE * 40;
    scene.open(request);
    hears(&events);
    let Ok(Event::Unavailable(Reason::Failed { why, error })) = events.try_recv() else {
        panic!("the view hears why");
    };
    assert_ne!(why, couldnt_show());
    assert!(error.contains("0x8001010A"), "{error}");
    assert!(scene.stage.asked().len() > 1);

    let (request, events) = scene.request(&file("busy-and-gone.docx"));
    let token = request.token;
    scene.open(request);
    assert!(scene.is_asked(Call::Create, 1));
    unload(token);
    hears(&events);
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed));
    let _ = scene.stage.asked();
    std::thread::sleep(PAUSE * 4);
    pump();
    assert_eq!(scene.stage.asked(), []);
}

#[test]
fn the_codes_that_only_handlers_give_have_words_of_their_own() {
    let codes = [
        E_PREVIEWHANDLER_DRM_FAIL,
        E_PREVIEWHANDLER_NOAUTH,
        E_PREVIEWHANDLER_NOTFOUND,
        E_PREVIEWHANDLER_CORRUPT,
        E_FAIL,
    ];
    let words: HashSet<SharedString> = codes.into_iter().map(in_words).collect();
    assert_eq!(words.len(), codes.len(), "{words:?}");
    assert_eq!(in_words(E_FAIL), couldnt_show());
}

#[test]
fn core_gets_a_file_back_before_it_changes_it_and_the_view_hears_once_it_is_done() {
    let scene = Scene::new();
    let path = file("renamed.docx");
    std::fs::write(&path, "x").expect("the file is made");
    let (_, events) = scene.show(&path);
    assert_eq!(events.try_recv(), Ok(Event::Ready));

    let paths = [into_text(&path)];
    let core = std::thread::spawn(move || release(&paths));
    assert!(pump_until(|| core.is_finished()));
    assert_eq!(scene.stage.alive(), SPARE, "the handler let go of it first");
    assert_eq!(popup(), None);
    assert_eq!(events.try_recv(), Ok(Event::Released));
    assert_eq!(events.try_recv(), Err(TryRecvError::Empty), "core has it still");
    drop(core.join());
    assert_eq!(events.try_recv(), Ok(Event::Returned));

    // On the UI thread there is no one else to wait for.
    let (_, events) = scene.show(&path);
    assert_eq!(events.try_recv(), Ok(Event::Ready));
    let freed = release(&[into_text(&path)]);
    assert_eq!(scene.stage.alive(), SPARE);
    std::fs::remove_file(&path).expect("the file goes");
    drop(freed);
    assert_eq!(events.try_recv(), Ok(Event::Released));
    assert_eq!(events.try_recv(), Err(TryRecvError::Closed), "it went for good");
}

#[test]
fn core_waits_for_a_preview_that_is_being_opened_on_the_file() {
    let scene = Scene::new();
    let path = file("renamed-early.docx");
    let paths = [into_text(&path)];
    let (request, events) = scene.request(&path);
    let told = events.clone();
    let (asks, asked) = channel();
    scene.stage.during(Call::Initialize, move || {
        let core = std::thread::spawn(move || release(&paths));
        while told.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        asks.send(core).expect("the test waits");
    });
    scene.open(request);
    hears(&events);
    let core = asked.recv().expect("core asked for the file");
    assert_eq!(scene.stage.alive(), SPARE);
    assert!(pump_until(|| core.is_finished()));
    assert_eq!(events.try_recv(), Ok(Event::Released));
    assert_eq!(popup(), None);
}

#[test]
fn a_file_no_preview_has_is_given_back_at_once() {
    // There is no job, so nothing to wait for: nobody pumps here.
    let began = Instant::now();
    let _freed = release(&[into_text(file("unseen.docx"))]);
    assert!(began.elapsed() < Duration::from_millis(500));
}

#[test]
fn the_pop_up_follows_its_window_and_hides_with_it_or_under_a_cover() {
    let scene = Scene::new();
    let (token, _events) = scene.show(&file("follows.docx"));
    let shown = popup().expect("a pop-up");
    let first = shown.rect().expect("it is somewhere");

    let owner = scene.owner();
    let at = owner.rect().expect("the window is somewhere");
    let moved = Point {
        x: at.left + 420,
        y: at.top + 310,
    };
    owner.show_at(moved).expect("the window moves");
    let now = shown.rect().expect("it is somewhere");
    assert_eq!(now, PANE.on_screen(owner), "it stays over the pane");
    assert_ne!(now, first);

    let covered = |covered| HOST.with(|host| host.borrow_mut().claims.cover(token, covered));
    assert!(covered(true));
    follow();
    assert!(!shown.is_visible());
    assert!(covered(false));
    follow();
    assert!(shown.is_visible());

    owner.show(Show::Hidden);
    assert!(!shown.is_visible());
}

#[test]
fn another_scale_has_the_handler_told_of_its_new_size() {
    let scene = Scene::new();
    let (_, _events) = scene.show(&file("scaled.docx"));
    let _ = scene.stage.asked();
    // As if the pane had been drawn for another scale before.
    HOST.with(|host| {
        if let Some(shown) = &mut host.borrow_mut().shown {
            shown.area.right += 80;
        }
    });
    after(WM_DPICHANGED);
    assert!(pump_until(|| !APPLY_QUEUED.with(Cell::get)));
    assert_eq!(scene.stage.asked(), [Call::SetRect]);
}

#[test]
fn the_handler_lets_go_of_the_file_as_glint_ends_and_its_program_ends_too() {
    let scene = Scene::new();
    let _ = scene.show(&file("ended.docx"));
    let _ = scene.stage.asked();
    shutdown();
    assert_eq!(scene.stage.asked(), [Call::Unload]);
    assert_eq!(scene.stage.alive(), 0);
}

#[test]
fn types_without_a_handler_or_with_a_browser_engine_have_none() {
    assert!(
        handler_for(Path::new(r"C:\notes\README.TXT")).is_some(),
        "case doesn't matter"
    );
    for name in [
        "no extension",
        "page.html",
        "mail.eml",
        "mail.msg",
        "logo.svgz",
        "unknown.zzqqxx",
    ] {
        assert_eq!(handler_for(Path::new(name)), None, "{name}");
        assert_eq!(
            previewer_for(Path::new(name), false),
            Err(Refusal::Unavailable(Reason::NoPreviewer)),
            "{name}"
        );
    }
}

#[test]
fn files_from_the_internet_and_those_whose_mark_cannot_be_read_are_kept_from_handlers() {
    for here in [None, Some(0), Some(1), Some(2)] {
        assert_eq!(check_mark(Ok(here)), Ok(()));
    }
    for elsewhere in [3, 4, u32::MAX] {
        assert_eq!(check_mark(Ok(Some(elsewhere))), Err(Refusal::Downloaded));
    }
    let unreadable = io::Error::from(io::ErrorKind::PermissionDenied);
    assert!(matches!(
        check_mark(Err(unreadable)),
        Err(Refusal::Unavailable(Reason::Failed { .. }))
    ));
}

#[test]
fn a_preview_on_screen_goes_when_its_file_is_refused() {
    let scene = Scene::new();
    let path = file("turned-off.docx");
    let (_, before) = scene.show(&path);
    assert_eq!(before.try_recv(), Ok(Event::Ready));
    let (request, events) = scene.request(&path);
    serialized(move || open_job(request, Err(Refusal::Downloaded)));
    assert_eq!(events.try_recv(), Ok(Event::Downloaded));
    assert_eq!(scene.stage.alive(), SPARE);
    assert_eq!(popup(), None);
    assert_eq!(before.try_recv(), Err(TryRecvError::Closed));
}

#[test]
fn handlers_turned_off_in_settings_or_for_file_explorer_are_off() {
    let with = |set: Option<(&'static str, &'static str, u32)>| {
        let number = |key: &str, name: &str| {
            set.and_then(|(at, called, number)| ((key, name) == (at, called)).then_some(number))
        };
        why_off(true, false, number).is_some()
    };
    assert!(!with(None));
    assert!(with(Some((POLICIES_KEY, "NoReadingPane", 1))));
    assert!(!with(Some((POLICIES_KEY, "NoReadingPane", 0))));
    assert!(with(Some((OPTIONS_KEY, "ShowPreviewHandlers", 0))));
    assert!(!with(Some((OPTIONS_KEY, "ShowPreviewHandlers", 1))));

    let [settings, administrator] = [(false, true), (true, true)]
        .map(|(allowed, admin)| why_off(allowed, admin, |_, _| None).expect("they are off"));
    assert_ne!(settings, administrator, "what the person can change comes first");
}

#[test]
fn logical_rectangles_become_physical_screen_rectangles() {
    use glint_model::num::{nearest_f32, saturating_i32};
    let window = window();
    let owner = window.handle();
    let origin = owner
        .client_to_screen(Point::default())
        .expect("the window's client area is on the screen");
    let scale = nearest_f32(owner.dpi().max(96)) / 96.0;
    let at = PANE.on_screen(owner);
    assert_eq!(at.left, origin.x + saturating_i32((PANE.x * scale).round()));
    assert_eq!(at.top, origin.y + saturating_i32((PANE.y * scale).round()));
    let right = saturating_i32(((PANE.x + PANE.width) * scale).round());
    assert_eq!(at.right, origin.x + right, "edges are rounded, not sizes");
}

#[test]
fn a_job_that_comes_during_another_runs_after_it() {
    let order = std::rc::Rc::new(RefCell::new(Vec::new()));
    let (a, b, c) = (order.clone(), order.clone(), order.clone());
    serialized(move || {
        a.borrow_mut().push(1);
        // As when a handler call lets a message in.
        serialized(move || b.borrow_mut().push(3));
        c.borrow_mut().push(2);
    });
    assert_eq!(*order.borrow(), [1, 2, 3]);
}
