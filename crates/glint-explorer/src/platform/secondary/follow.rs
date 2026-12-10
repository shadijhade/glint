//! How a secondary window follows the main one. [`watch_file`] tells when `state.json` changes, and
//! [`follow_main_process`] closes the window when the main process ends.

use super::current;
use crate::kit::prelude::*;
use crate::unheard::{Unheard, unheard};
use glint_win::files::FolderChanges;
use glint_win::process::{OpenError, Process};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// A running [`watch_file`]; dropping it ends the watching.
pub struct FileWatch {
    stop: Arc<AtomicBool>,
}

impl Drop for FileWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// What tells that a file changed: its size and when it was written (None: it isn't there).
fn signature(file: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// How long the watching thread waits before looking at its stop flag again.
const WATCH_TICK: Duration = Duration::from_millis(300);
/// A write is several events (create, write, rename); `changed` is called once they have settled.
const SETTLE: Duration = Duration::from_millis(80);

/// Calls `changed` (on the watching thread) whenever `file` is written, replaced or removed, with Windows' own
/// change notification on its folder (the file is replaced by renaming over it, so the folder is what is
/// watched). `None` when Windows won't watch the folder. The watching has begun when this returns.
pub fn watch_file(file: &Path, changed: impl Fn() + Send + 'static) -> Option<FileWatch> {
    let folder = file.parent()?.to_path_buf();
    let file = file.to_path_buf();
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_in, ready) = std::sync::mpsc::channel();
    let flag = stop.clone();
    std::thread::Builder::new()
        .name("glint-follow".into())
        .spawn(move || watch_folder(&folder, &file, &flag, &changed, &ready_in))
        .ok()?;
    if ready.recv_timeout(Duration::from_secs(5)) == Ok(true) {
        Some(FileWatch { stop })
    } else {
        stop.store(true, Ordering::SeqCst);
        None
    }
}

fn watch_folder(
    folder: &Path,
    file: &Path,
    stop: &AtomicBool,
    changed: &dyn Fn(),
    ready: &std::sync::mpsc::Sender<bool>,
) {
    // The window stops waiting to hear after a while, and then follows without this watch, or not at all.
    let Ok(watch) = FolderChanges::watch(folder) else {
        unheard(ready.send(false), Unheard::Left);
        return;
    };
    let mut seen = signature(file);
    unheard(ready.send(true), Unheard::Left);
    while !stop.load(Ordering::SeqCst) {
        match watch.wait(WATCH_TICK) {
            Ok(true) => {
                // A folder that can't be watched any further, such as one that was removed, has no more changes to
                // tell. The waits after this time out until the watch is stopped.
                let _ = watch.watch_next();
                std::thread::sleep(SETTLE);
                let now = signature(file);
                if now != seen {
                    seen = now;
                    changed();
                }
            }
            Ok(false) => {}
            Err(_) => break,
        }
    }
}

/// Why a process can't be watched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum WatchError {
    /// There is no such process (it has already ended).
    Gone,
    /// Windows wouldn't let it be watched.
    Other(String),
}

/// A running [`watch_process`]; dropping it ends the watching without calling anything.
pub(super) struct ProcessWatch {
    stop: Arc<AtomicBool>,
}

impl Drop for ProcessWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Calls `gone` (on the watching thread) when process `pid` ends. Fails with [`WatchError::Gone`] when there is
/// no such process now.
///
/// # Errors
///
/// [`WatchError::Gone`] when there is no such process; [`WatchError::Other`] when Windows won't let it be watched.
pub(super) fn watch_process(pid: u32, gone: impl FnOnce() + Send + 'static) -> Result<ProcessWatch, WatchError> {
    let process = Process::open_to_wait(pid).map_err(|error| match error {
        OpenError::NoSuchProcess => WatchError::Gone,
        OpenError::Call(error) => WatchError::Other(error.message()),
    })?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::Builder::new()
        .name("glint-main-watch".into())
        .spawn(move || {
            let ended = loop {
                if flag.load(Ordering::SeqCst) {
                    break false;
                }
                match process.wait(WATCH_TICK) {
                    Ok(true) => break true,
                    Ok(false) => {}
                    Err(_) => break false,
                }
            };
            drop(process);
            if ended {
                gone();
            }
        })
        .map_err(|error| WatchError::Other(error.to_string()))?;
    Ok(ProcessWatch { stop })
}

/// Keeps the main process's watch, and the one strong end of its channel, for as long as the app runs. The watching
/// thread only holds a weak end, so the channel is closed (and the task waiting on it woken) by the thread that
/// owns the app, never by the watching thread as it ends.
struct MainWatch {
    _watch: Option<ProcessWatch>,
    _ended: Arc<async_channel::Sender<()>>,
}

impl Global for MainWatch {}

/// Closes this window (`quit`) when the main Glint process ends, and at once when it already has. Does nothing
/// without a `--main` pid. A process that can't be watched leaves the window open.
pub fn follow_main_process(cx: &mut App, quit: impl Fn(&mut App) + 'static) {
    let Some(pid) = current().and_then(|window| window.main) else {
        return;
    };
    follow_process(cx, pid, quit);
}

/// [`follow_main_process`] for process `pid`.
pub(super) fn follow_process(cx: &mut App, pid: u32, quit: impl Fn(&mut App) + 'static) {
    let (ended_in, ended) = async_channel::bounded::<()>(1);
    let ended_in = Arc::new(ended_in);
    let weak = Arc::downgrade(&ended_in);
    let watch = match watch_process(pid, move || {
        // One "ended" waiting is enough.
        if let Some(ended_in) = weak.upgrade() {
            unheard(ended_in.try_send(()), Unheard::Skippable);
        }
    }) {
        Ok(watch) => Some(watch),
        Err(WatchError::Gone) => {
            unheard(ended_in.try_send(()), Unheard::Skippable);
            None
        }
        Err(WatchError::Other(reason)) => {
            glint_core::crash::note(format_args!(
                "can't tell when the main Glint ends ({reason}); this window stays open"
            ));
            return;
        }
    };
    cx.set_global(MainWatch {
        _watch: watch,
        _ended: ended_in,
    });
    cx.spawn(async move |cx| {
        if ended.recv().await.is_ok() {
            cx.update(|cx| quit(cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::secondary::{as_secondary, window_on};
    use crate::testing;
    use gpui_kit::TestAppContext;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn a_file_replaced_by_renaming_over_it_is_noticed_and_an_untouched_one_is_not() {
        let dir = std::env::temp_dir().join(format!("glint-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("state.json");
        std::fs::write(&file, "one").expect("writes");
        let (heard_in, heard) = std::sync::mpsc::channel();
        let watch = watch_file(&file, move || {
            let _ = heard_in.send(());
        })
        .expect("Windows watches the folder");
        // Another file in the folder is not this one.
        std::fs::write(dir.join("other.txt"), "x").expect("writes");
        assert!(heard.recv_timeout(Duration::from_millis(600)).is_err());
        // The way the main window saves: a temp file, renamed over.
        let temp = dir.join("state.json.1.tmp");
        std::fs::write(&temp, "two, longer").expect("writes");
        std::fs::rename(&temp, &file).expect("renames");
        assert!(
            heard.recv_timeout(Duration::from_secs(5)).is_ok(),
            "the replacement is noticed"
        );
        // Dropping the watch ends its thread, which closes this channel.
        drop(watch);
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_whose_folder_name_is_not_valid_unicode_is_followed() {
        use std::os::windows::ffi::OsStringExt;
        let top = std::env::temp_dir().join(format!("glint-follow-surrogate-{}", std::process::id()));
        // An unpaired surrogate, which a folder's name can hold and text can't.
        let dir = top.join(std::ffi::OsString::from_wide(&[0x0066, 0xD800, 0x0067]));
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("state.json");
        std::fs::write(&file, "one").expect("writes");
        let (heard_in, heard) = std::sync::mpsc::channel();
        let watch = watch_file(&file, move || {
            let _ = heard_in.send(());
        })
        .expect("Windows watches the folder");
        std::fs::write(&file, "two, longer").expect("writes");
        assert!(
            heard.recv_timeout(Duration::from_secs(5)).is_ok(),
            "the change is noticed"
        );
        drop(watch);
        let _ = std::fs::remove_dir_all(&top);
    }

    /// Starts a process that ends by itself after about a second.
    fn short_lived() -> std::process::Child {
        std::process::Command::new("cmd")
            .args(["/C", "ping -n 2 127.0.0.1 >nul"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("cmd starts")
    }

    #[test]
    fn a_process_that_ends_is_noticed() {
        let mut child = short_lived();
        let (ended_in, ended) = std::sync::mpsc::channel();
        let _watch = watch_process(child.id(), move || {
            let _ = ended_in.send(());
        })
        .expect("a running process can be watched");
        assert!(ended.recv_timeout(Duration::from_secs(20)).is_ok());
        let _ = child.wait();
    }

    #[test]
    fn a_process_that_is_already_gone_is_not_watched_or_is_seen_to_end_at_once() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .expect("cmd starts");
        let pid = child.id();
        let _ = child.wait();
        drop(child);
        let (ended_in, ended) = std::sync::mpsc::channel();
        match watch_process(pid, move || {
            let _ = ended_in.send(());
        }) {
            // The usual answer: no such process.
            Err(WatchError::Gone) => {}
            // A process object Windows still holds for someone: it is over, and says so.
            Ok(_watch) => assert!(ended.recv_timeout(Duration::from_secs(5)).is_ok()),
            Err(other) => panic!("unexpected: {other:?}"),
        }
    }

    #[gpui_kit::test]
    fn the_window_closes_when_the_main_process_ends_and_at_once_if_it_already_has(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.executor().allow_parking();
        cx.update(testing::init);
        let mut child = short_lived();
        let quit = Rc::new(Cell::new(false));
        let flag = quit.clone();
        cx.update(|cx| follow_process(cx, child.id(), move |_| flag.set(true)));
        cx.run_until_parked();
        assert!(!quit.get(), "the main process is still running");
        let mut ended = false;
        for _ in 0..4000 {
            cx.run_until_parked();
            if quit.get() {
                ended = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ended, "the window quit once the process ended");
        let _ = child.wait();
        // A process that is gone already: the window goes at once.
        let again = Rc::new(Cell::new(false));
        let flag = again.clone();
        cx.update(|cx| follow_process(cx, child.id(), move |_| flag.set(true)));
        for _ in 0..1000 {
            cx.run_until_parked();
            if again.get() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(again.get());
        // Without a main pid (started by hand), the window follows nothing.
        let alone = Rc::new(Cell::new(false));
        let flag = alone.clone();
        {
            let _secondary = as_secondary(window_on("C:\\Work"));
            cx.update(|cx| follow_main_process(cx, move |_| flag.set(true)));
        }
        cx.run_until_parked();
        assert!(!alone.get());
    }
}
