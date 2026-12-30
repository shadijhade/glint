//! A previewer that a test plays on a thread of its own. COM reaches it as it does those of other programs, so it can
//! keep its caller waiting, refuse a file, or be gone.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interfaces named here"
)]

use super::Previewer;
use crate::com::Sta;
use crate::message;
use crate::window::{Hwnd, Rect};
use std::ffi::c_void;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, HWND, RECT, RPC_E_SERVER_DIED, RPC_E_SERVERCALL_RETRYLATER};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoDisconnectObject, CoRegisterClassObject, CoRevokeClassObject, IClassFactory,
    IClassFactory_Impl, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithFile_Impl};
use windows::Win32::UI::Shell::{IPreviewHandler, IPreviewHandler_Impl};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MSG, WINDOW_EX_STYLE, WS_CHILD, WS_VISIBLE,
};
use windows::core::{BOOL, Error, GUID, IUnknown, IUnknownImpl, Interface, PCWSTR, Ref, Result, implement, w};

/// How long the played previewer's thread sleeps between two looks at its messages.
const NAP: Duration = Duration::from_millis(1);

/// What a host asks of a previewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// To be started.
    Create,
    /// To take the file.
    Initialize,
    /// To draw in a window.
    SetWindow,
    /// To draw in a part of the window.
    SetRect,
    /// To draw.
    DoPreview,
    /// To let go of the file.
    Unload,
}

/// How the played previewer answers a call it doesn't simply do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It can't.
    Refuses,
    /// It can't now, as something else keeps it busy.
    Busy,
    /// It doesn't, until the [`Stage`] goes.
    Hangs,
    /// Its process ends.
    Ends,
}

impl Answer {
    /// What the call fails with.
    fn error(self) -> Error {
        match self {
            Self::Refuses | Self::Hangs => E_FAIL,
            Self::Busy => RPC_E_SERVERCALL_RETRYLATER,
            Self::Ends => RPC_E_SERVER_DIED,
        }
        .into()
    }
}

/// A previewer played on a thread of its own, until this is dropped.
#[derive(Debug)]
pub struct Stage {
    previewer: Previewer,
    script: Arc<Script>,
    thread: Option<JoinHandle<()>>,
}

impl Default for Stage {
    fn default() -> Self {
        Self::new()
    }
}

impl Stage {
    /// A previewer that does what it is asked, with a class of its own.
    ///
    /// # Panics
    ///
    /// When COM doesn't take the class.
    #[must_use]
    pub fn new() -> Self {
        let class = GUID::new().expect("Windows makes a new id");
        let script = Arc::new(Script::default());
        let (open, opened) = channel();
        let played = Arc::clone(&script);
        let thread = std::thread::spawn(move || play(class, &played, &open));
        opened.recv().expect("COM takes the class");
        Self {
            previewer: Previewer(class),
            script,
            thread: Some(thread),
        }
    }

    /// The previewer, to start.
    #[must_use]
    pub fn previewer(&self) -> Previewer {
        self.previewer
    }

    /// Has the previewer give `answer` each time it is asked for `call`.
    pub fn on(&self, call: Call, answer: Answer) {
        lock(&self.script.answers).push((call, answer));
    }

    /// Has the previewer simply do `call` again, whatever [`Self::on`] had it answer.
    pub fn does(&self, call: Call) {
        lock(&self.script.answers).retain(|(on, _)| *on != call);
    }

    /// Has the previewer's program do nothing more until this is dropped, between calls too.
    pub fn hang(&self) {
        self.script.hung.store(true, Ordering::SeqCst);
    }

    /// Has `happens` run on the previewer's thread the next time it is asked for `call`, before it answers.
    pub fn during(&self, call: Call, happens: impl FnOnce() + Send + 'static) {
        self.during_nth((call, 1), happens);
    }

    /// As [`Self::during`], but not before the previewer was asked for the call as many times as that from now on.
    pub fn during_nth(&self, (call, nth): (Call, usize), happens: impl FnOnce() + Send + 'static) {
        lock(&self.script.events).push((call, nth, Box::new(happens)));
    }

    /// What the previewer was asked since the last time this was, in order.
    #[must_use]
    pub fn asked(&self) -> Vec<Call> {
        std::mem::take(&mut lock(&self.script.asked))
    }

    /// How many were started and not let go of.
    #[must_use]
    pub fn alive(&self) -> usize {
        self.script.alive.load(Ordering::SeqCst)
    }

    /// How often the last one was let go of, with which a program such as Excel ends.
    #[must_use]
    pub fn ended(&self) -> usize {
        self.script.ended.load(Ordering::SeqCst)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.script.over.store(true, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else { return };
        // The end of a window in one of this thread's sends this one messages.
        while !thread.is_finished() {
            message::pump();
            std::thread::sleep(NAP);
        }
        // A panic there was said when it happened.
        let _ = thread.join();
    }
}

/// Something that happens while the previewer is asked for a call, and in how many of them.
type Event = (Call, usize, Box<dyn FnOnce() + Send>);

/// What a test told the previewer, and what came of it.
#[derive(Default)]
struct Script {
    asked: Mutex<Vec<Call>>,
    answers: Mutex<Vec<(Call, Answer)>>,
    events: Mutex<Vec<Event>>,
    alive: AtomicUsize,
    ended: AtomicUsize,
    hung: AtomicBool,
    over: AtomicBool,
}

impl fmt::Debug for Script {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Script")
            .field("asked", &self.asked)
            .field("answers", &self.answers)
            .field("alive", &self.alive)
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Script {
    /// Notes `call`, and how it is to be answered when not simply done. Comes back from a hang only when it is over.
    fn asks(&self, call: Call) -> Option<Answer> {
        lock(&self.asked).push(call);
        let events: Vec<_> = lock(&self.events)
            .extract_if(.., |(on, left, _)| {
                *left -= usize::from(*on == call);
                *left == 0
            })
            .collect();
        for (_, _, happens) in events {
            happens();
        }
        let answer = lock(&self.answers)
            .iter()
            .find(|(on, _)| *on == call)
            .map(|(_, answer)| *answer);
        while answer == Some(Answer::Hangs) && !self.over.load(Ordering::SeqCst) {
            std::thread::sleep(NAP);
        }
        answer
    }
}

/// Plays the previewer of the class `class`, until its script is over. Tells `open` once COM has the class.
fn play(class: GUID, script: &Arc<Script>, open: &Sender<()>) {
    let Ok(_apartment) = Sta::enter() else { return };
    let factory: IClassFactory = Factory(Arc::clone(script)).into();
    // SAFETY: the id and the factory live until the call returns. COM keeps the factory until it is told to let go,
    // below, on this thread.
    let registered =
        unsafe { CoRegisterClassObject(&raw const class, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) };
    let Ok(registered) = registered else { return };
    // The test that waits may be gone, and then the script is over.
    let _ = open.send(());
    while !script.over.load(Ordering::SeqCst) {
        if !script.hung.load(Ordering::SeqCst) {
            message::pump();
        }
        std::thread::sleep(NAP);
    }
    // SAFETY: what this thread registered above.
    let _ = unsafe { CoRevokeClassObject(registered) };
}

/// Starts the previewer as often as it is asked to.
#[implement(IClassFactory, Agile = false)]
struct Factory(Arc<Script>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, _outer: Ref<'_, IUnknown>, iid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        if let Some(answer) = self.0.asks(Call::Create) {
            return Err(answer.error());
        }
        self.0.alive.fetch_add(1, Ordering::SeqCst);
        let played: IPreviewHandler = Played {
            script: Arc::clone(&self.0),
            window: Mutex::new(None),
        }
        .into();
        // SAFETY: COM vouches for both pointers, and `query` writes an interface of the one asked for, or null.
        unsafe { played.query(iid, object) }.ok()
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// The previewer. Not agile, so that COM calls it on its own thread from any other.
#[implement(IPreviewHandler, IInitializeWithFile, Agile = false)]
struct Played {
    script: Arc<Script>,
    /// What it draws in, in the host's window.
    window: Mutex<Option<Hwnd>>,
}

impl Played {
    /// Destroys the window it draws in.
    fn clear(&self) {
        if let Some(window) = lock(&self.window).take() {
            // SAFETY: a window this thread made. It may have gone with the host's.
            let _ = unsafe { DestroyWindow(window.get()) };
        }
    }
}

impl Drop for Played {
    fn drop(&mut self) {
        self.clear();
        if self.script.alive.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.script.ended.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Played_Impl {
    /// Answers `call` as the script says.
    ///
    /// # Errors
    ///
    /// When the script has it refuse the call, be busy, hang or end.
    fn answer(&self, call: Call) -> Result<()> {
        let Some(answer) = self.script.asks(call) else {
            return Ok(());
        };
        if answer == Answer::Ends {
            self.clear();
            // SAFETY: an object of this thread's apartment. Every later call to it fails as if its process had ended.
            unsafe { CoDisconnectObject(&self.to_interface::<IUnknown>(), None) }?;
        }
        Err(answer.error())
    }
}

impl IInitializeWithFile_Impl for Played_Impl {
    fn Initialize(&self, _path: &PCWSTR, _mode: u32) -> Result<()> {
        self.answer(Call::Initialize)
    }
}

impl IPreviewHandler_Impl for Played_Impl {
    fn SetWindow(&self, host: HWND, area: *const RECT) -> Result<()> {
        self.answer(Call::SetWindow)?;
        // SAFETY: COM vouches for the rectangle.
        let area = unsafe { *area };
        // SAFETY: a window of a system class, with static strings and no creation data, in the window the host gave.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WS_CHILD | WS_VISIBLE,
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                Some(host),
                None,
                None,
                None,
            )
        }?;
        *lock(&self.window) = Some(window.into());
        Ok(())
    }

    fn SetRect(&self, area: *const RECT) -> Result<()> {
        self.answer(Call::SetRect)?;
        // SAFETY: COM vouches for the rectangle.
        let area = Rect::from(unsafe { *area });
        if let Some(window) = *lock(&self.window) {
            window.move_to(area)?;
        }
        Ok(())
    }

    fn DoPreview(&self) -> Result<()> {
        self.answer(Call::DoPreview)
    }

    fn Unload(&self) -> Result<()> {
        self.answer(Call::Unload)?;
        self.clear();
        Ok(())
    }

    fn SetFocus(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryFocus(&self) -> Result<HWND> {
        Err(E_NOTIMPL.into())
    }

    fn TranslateAccelerator(&self, _message: *const MSG) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}
