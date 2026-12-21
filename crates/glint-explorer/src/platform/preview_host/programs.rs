//! The programs that previewers are in. Excel's previewer is Excel itself, and PowerPoint's is PowerPoint: each takes a
//! while to start, and ends with the last previewer it gave out.
//!
//! So a program is started on a thread of its own, where no window waits for it. The thread keeps it running for the
//! next files too, by a previewer that never gets one.

use glint_win::CallError;
use glint_win::preview::{PreviewHandler, Previewer};
use std::convert::Infallible;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a program runs on after its last preview. Word stays for longer than that by itself.
const KEPT: Duration = Duration::from_secs(120);

/// Hears that a program runs, or why it can't, on the program's thread.
type Up = Box<dyn FnOnce(Result<Use, CallError>) + Send>;

/// The programs of the previewers used of late.
pub(super) struct Programs {
    running: Vec<Program>,
    /// How long one runs on after its last preview.
    kept: Duration,
}

impl Programs {
    pub(super) const fn new() -> Self {
        Self::kept_for(KEPT)
    }

    const fn kept_for(kept: Duration) -> Self {
        Self {
            running: Vec::new(),
            kept,
        }
    }

    /// Has the program of `previewer` run, which `up` hears with the use of it for one preview. A program can take
    /// seconds to start, and of those that wait for it only the last to ask hears.
    pub(super) fn run(&mut self, previewer: Previewer, up: impl FnOnce(Result<Use, CallError>) + Send + 'static) {
        let up: Up = Box::new(up);
        let up = match self.running.iter().find(|program| program.previewer == previewer) {
            Some(program) => program.desk.ask(up),
            None => Some(up),
        };
        if let Some(up) = up {
            self.forget(previewer);
            self.running.push(Program::start(previewer, self.kept, up));
        }
    }

    /// Lets go of the program of `previewer`, and waits for nothing.
    pub(super) fn forget(&mut self, previewer: Previewer) {
        for program in self.running.extract_if(.., |program| program.previewer == previewer) {
            program.desk.close();
        }
    }

    /// Lets go of every program, and waits for that as long as `patience`.
    pub(super) fn end(&mut self, patience: Duration) {
        let until = Instant::now() + patience;
        for program in &self.running {
            program.desk.close();
        }
        for program in self.running.drain(..) {
            // Nothing is ever sent: the wait ends when the thread does.
            let _ = program
                .gone
                .recv_timeout(until.saturating_duration_since(Instant::now()));
        }
    }
}

/// A program, and the thread that keeps it running.
struct Program {
    previewer: Previewer,
    desk: Arc<Desk>,
    /// Closes once the thread has let go of the program.
    gone: Receiver<Infallible>,
}

impl Program {
    /// Starts the program of `previewer`, which `up` hears.
    fn start(previewer: Previewer, kept: Duration, up: Up) -> Self {
        let desk = Arc::new(Desk::new(up));
        let (there, gone) = channel();
        let served = Arc::clone(&desk);
        glint_core::named_thread("glint-previewer", move || {
            keep(previewer, kept, &served);
            drop(there);
        });
        Self { previewer, desk, gone }
    }
}

/// Has the program of `previewer` run for those at `desk`, and lets go of it `kept` after the last of them.
fn keep(previewer: Previewer, kept: Duration, desk: &Arc<Desk>) {
    glint_win::com::mta();
    let mut spare = None;
    while let Some(up) = desk.next(kept) {
        // A new one each time, as the program may have ended since. It is there before the one before it goes.
        let started = PreviewHandler::start(previewer);
        up(started.map(|new| {
            drop(spare.replace(new));
            Use::new(desk)
        }));
    }
}

/// Where the UI thread says what previews need of a program, to the program's thread.
struct Desk {
    needs: Mutex<Needs>,
    changed: Condvar,
}

/// What previews need of a program.
struct Needs {
    /// How many of them use it.
    uses: usize,
    /// The last one to ask for it, until it is served.
    asks: Option<Up>,
    /// The program is let go of, so there is nothing to ask for any more.
    over: bool,
}

impl Desk {
    fn new(asks: Up) -> Self {
        Self {
            needs: Mutex::new(Needs {
                uses: 0,
                asks: Some(asks),
                over: false,
            }),
            changed: Condvar::new(),
        }
    }

    /// Asks for the program, in place of whoever still waits for it. Gives `up` back once the program is let go of.
    fn ask(&self, up: Up) -> Option<Up> {
        let mut needs = self.needs();
        if needs.over {
            return Some(up);
        }
        let before = needs.asks.replace(up);
        drop(needs);
        self.changed.notify_one();
        // Only now that the desk is free, as it may hold anything.
        drop(before);
        None
    }

    /// Waits for someone to ask for the program. `None` when it is to be let go of: nobody needed it for as long as
    /// `kept`.
    fn next(&self, kept: Duration) -> Option<Up> {
        let mut needs = self.needs();
        loop {
            if needs.over {
                return None;
            }
            if let Some(up) = needs.asks.take() {
                return Some(up);
            }
            if needs.uses > 0 {
                needs = self.changed.wait(needs).unwrap_or_else(PoisonError::into_inner);
                continue;
            }
            let (after, wait) = self
                .changed
                .wait_timeout(needs, kept)
                .unwrap_or_else(PoisonError::into_inner);
            needs = after;
            // Said while the desk is locked, so that who asks from now on starts the program anew.
            needs.over |= wait.timed_out() && needs.uses == 0 && needs.asks.is_none();
        }
    }

    /// Has the program let go of.
    fn close(&self) {
        self.needs().over = true;
        self.changed.notify_one();
    }

    fn needs(&self) -> MutexGuard<'_, Needs> {
        self.needs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The use of a program for one preview, until this is dropped.
pub(super) struct Use(Arc<Desk>);

impl Use {
    fn new(desk: &Arc<Desk>) -> Self {
        desk.needs().uses += 1;
        Self(Arc::clone(desk))
    }
}

impl Drop for Use {
    fn drop(&mut self) {
        self.0.needs().uses -= 1;
        self.0.changed.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_win::preview::stage::{Answer, Call, Stage};

    /// A while that is over soon, and one that no test waits out.
    const SHORT: Duration = Duration::from_millis(60);
    const LONG: Duration = Duration::from_secs(20);

    /// Asks for the program of what `stage` plays, and gives where its answer comes.
    fn ask(programs: &mut Programs, stage: &Stage) -> Receiver<Result<Use, CallError>> {
        let (tell, told) = channel();
        programs.run(stage.previewer(), move |up| {
            // A test that doesn't care is gone by then.
            let _ = tell.send(up);
        });
        told
    }

    /// Has the program run for a preview.
    fn run(programs: &mut Programs, stage: &Stage) -> Use {
        let up = ask(programs, stage).recv_timeout(LONG).expect("there is an answer");
        up.expect("the program runs")
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let until = Instant::now() + LONG;
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Excel ends with the last previewer it gave out, and takes long to start again.
    #[test]
    fn a_program_runs_from_one_preview_to_the_next_and_a_while_after_the_last() {
        let stage = Stage::new();
        let mut programs = Programs::kept_for(SHORT);
        let first = run(&mut programs, &stage);
        std::thread::sleep(SHORT * 3);
        assert_eq!(stage.alive(), 1, "a preview uses it for as long as it likes");
        let second = run(&mut programs, &stage);
        drop(first);
        std::thread::sleep(SHORT * 3);
        assert_eq!(stage.alive(), 1, "and so does the next one");
        assert_eq!(stage.ended(), 0);
        drop(second);
        wait_until("the program is let go of", || stage.ended() == 1);

        let _third = run(&mut programs, &stage);
        assert_eq!(stage.alive(), 1, "it is started anew");
        programs.end(LONG);
        assert_eq!(stage.alive(), 0, "and let go of by the time that is said");
    }

    #[test]
    fn of_those_that_wait_for_a_program_to_start_the_last_one_hears() {
        let stage = Stage::new();
        let mut programs = Programs::kept_for(LONG);
        let (go, starts) = channel::<()>();
        stage.during(Call::Create, move || {
            let _ = starts.recv();
        });
        let first = ask(&mut programs, &stage);
        wait_until("the program is being started", || !stage.asked().is_empty());
        let second = ask(&mut programs, &stage);
        let third = ask(&mut programs, &stage);
        assert!(second.recv().is_err(), "another took its place");
        drop(go);
        for waits in [first, third] {
            assert!(waits.recv_timeout(LONG).is_ok_and(|up| up.is_ok()));
        }
        programs.end(LONG);
    }

    #[test]
    fn a_program_that_cannot_start_says_why_and_is_tried_again() {
        let stage = Stage::new();
        stage.on(Call::Create, Answer::Refuses);
        let mut programs = Programs::kept_for(LONG);
        for _ in 0..2 {
            let up = ask(&mut programs, &stage)
                .recv_timeout(LONG)
                .expect("there is an answer");
            assert_eq!(up.err().map(|error| error.call()), Some("CoCreateInstance"));
        }
        assert_eq!(stage.asked(), [Call::Create, Call::Create]);
        programs.end(LONG);
    }

    /// Nobody waits for one that hangs.
    #[test]
    fn a_program_that_is_forgotten_is_started_anew_for_the_next_preview() {
        let stage = Stage::new();
        let mut programs = Programs::kept_for(LONG);
        let _use = run(&mut programs, &stage);
        programs.forget(stage.previewer());
        wait_until("the program is let go of", || stage.ended() == 1);
        let _use = run(&mut programs, &stage);
        assert_eq!(stage.alive(), 1);
        programs.end(LONG);
    }
}
