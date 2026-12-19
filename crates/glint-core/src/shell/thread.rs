//! Threads for what the shell does slowly, and for what goes on once a call has returned: Windows' menus, which are
//! read with what every app adds to them, and the Properties window.
//!
//! The shell can take a second over such a job, and most of a minute where a share doesn't answer. A window that it
//! opened may also go on using the thread that asked for it. So the UI thread gives the job to one of these: it does one
//! after another, handles its messages between them, and lasts as long as the app. One that a job holds up is left
//! behind, and the next job gets a new one.

use glint_win::message::{self, AppMessage, Poster, Procedure, Window};
use glint_win::window::Hwnd;
use glint_win::{CallError, com};
use std::cell::Cell;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A job for such a thread. It gets the thread's window, for what it shows, or why the thread couldn't be set up.
pub(crate) type Job = Box<dyn FnOnce(Result<&Window, CallError>) + Send>;

/// Posted to a thread's window when there is something new to look at: a job, or something for the one it has.
pub(crate) const WAKE: AppMessage = AppMessage::app(1);

/// A thread that does one of the shell's jobs at a time.
#[derive(Default)]
pub(crate) struct ShellThread(Mutex<Desk>);

// Nothing of what it does: a job has no form to show.
impl fmt::Debug for ShellThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShellThread").finish_non_exhaustive()
    }
}

/// What a thread is given.
#[derive(Default)]
struct Desk {
    /// The next job.
    job: Option<Job>,
    /// Where the thread is woken, once it has set itself up.
    bell: Option<Poster>,
}

/// The threads with nothing to do. Process-wide, as any window's job may go to any of them. There is one in all but for
/// those that a command, or an app's extension, or a share keeps busy.
static FREE: Mutex<Vec<Arc<ShellThread>>> = Mutex::new(Vec::new());

/// What `held` holds, after a panic elsewhere too.
fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ShellThread {
    /// Gives `job` to a thread with nothing to do: one that waits, or a new one.
    pub(crate) fn give(job: Job) -> Arc<Self> {
        let waiting = lock(&FREE).pop();
        let is_new = waiting.is_none();
        let thread = waiting.unwrap_or_default();
        lock(&thread.0).job = Some(job);
        if is_new {
            let own = thread.clone();
            crate::named_thread("glint-shell", move || own.run());
        } else {
            thread.wake();
        }
        thread
    }

    /// Has the thread look at what it was given, or its job at what is new for it ([`on_wake`]). One that is still setting
    /// itself up looks by itself.
    pub(crate) fn wake(&self) {
        if let Some(bell) = lock(&self.0).bell {
            // It fails only when the thread has ended, and what it was doing with it.
            let _ = bell.post(WAKE, 0, 0);
        }
    }

    /// The thread: sets itself up for the shell, then does the jobs it is given.
    fn run(self: Arc<Self>) {
        // What a test's jobs show is up where nobody sees it.
        #[cfg(test)]
        glint_win::desktop::leave_the_screen();
        let set_up = || {
            com::ole()?;
            Window::hidden::<Bell>("GlintShell", "Glint shell thread")
        };
        match set_up() {
            Ok(own) => self.work(&own),
            Err(error) => {
                let job = lock(&self.0).job.take();
                if let Some(job) = job {
                    job(Err(error));
                }
            }
        }
    }

    /// Does one job after another, for as long as the app runs.
    fn work(self: &Arc<Self>, own: &Window) -> ! {
        lock(&self.0).bell = Some(own.poster());
        loop {
            let job = lock(&self.0).job.take();
            let Some(job) = job else {
                wait();
                continue;
            };
            job(Ok(own));
            ON_WAKE.set(None);
            lock(&FREE).push(self.clone());
        }
    }
}

/// Waits for the thread's next message and handles it. What the shell runs may ask the thread to quit, as a program does
/// when its window closes. The thread isn't its own, and goes on for the next job.
pub(crate) fn wait() {
    let _ = message::next();
}

thread_local! {
    /// What the job under way on this thread does when the thread is woken.
    static ON_WAKE: Cell<Option<fn()>> = const { Cell::new(None) };
}

/// Has `look` run on the calling thread whenever it is woken, also inside a loop of Windows' own, until the job that is
/// under way on it ends.
pub(crate) fn on_wake(look: fn()) {
    ON_WAKE.set(Some(look));
}

/// The threads' windows, which hear [`WAKE`] whatever loop the thread is in.
struct Bell;

impl Procedure for Bell {
    fn handle(_: Hwnd, message: AppMessage, _: usize, _: isize) -> Option<isize> {
        (message == WAKE).then(|| {
            if let Some(look) = ON_WAKE.get() {
                look();
            }
            0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::thread;
    use std::time::Duration;

    /// How long a test waits for what has to come.
    const COMES: Duration = Duration::from_secs(10);

    #[test]
    fn a_job_has_a_window_and_isnt_on_the_thread_that_gave_it() {
        let (tell, told) = channel();
        ShellThread::give(Box::new(move |own| {
            let _ = tell.send((own.is_ok(), thread::current().id()));
        }));
        let (has_window, on) = told.recv_timeout(COMES).expect("the job runs");
        assert!(has_window && on != thread::current().id());
    }

    #[test]
    fn a_job_that_takes_long_holds_up_no_other() {
        let (go, wait) = channel::<()>();
        let (tell, told) = channel();
        let second = tell.clone();
        ShellThread::give(Box::new(move |_| {
            let _ = wait.recv();
            let _ = tell.send("slow");
        }));
        ShellThread::give(Box::new(move |_| {
            let _ = second.send("quick");
        }));
        assert_eq!(told.recv_timeout(COMES), Ok("quick"));
        drop(go);
        assert_eq!(told.recv_timeout(COMES), Ok("slow"));
        assert_eq!(told.recv_timeout(COMES), Err(RecvTimeoutError::Disconnected));
    }
}
