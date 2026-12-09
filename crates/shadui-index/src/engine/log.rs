//! The service's log, one line per event, in its data folder.

use super::now_ms;
use std::fs;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// A line-per-event log in the data folder, echoed to the console when run there.
pub(crate) struct Log {
    pub(super) file: Mutex<Option<fs::File>>,
    pub(super) echo: bool,
}

impl Log {
    pub(crate) fn open(path: &Path, echo: bool) -> Log {
        // Start over past 1 MiB, so the log stays bounded.
        let restarted = if fs::metadata(path).is_ok_and(|m| m.len() > 1 << 20) {
            fs::rename(path, path.with_extension("old.log"))
        } else {
            Ok(())
        };
        let opened = fs::OpenOptions::new().create(true).append(true).open(path);
        let (file, unopened) = match opened {
            Ok(file) => (Some(file), None),
            Err(e) => (None, Some(e)),
        };
        let log = Log {
            file: Mutex::new(file),
            echo,
        };
        if let Err(e) = restarted {
            log.line(&format!("couldn't start a new log: {e}"));
        }
        if let Some(e) = unopened {
            log.line(&format!("couldn't open {}: {e}", path.display()));
        }
        log
    }

    pub(crate) fn line(&self, text: &str) {
        let secs = now_ms() / 1000;
        let (days, rest) = (secs / 86_400, secs % 86_400);
        let line = format!(
            "day {days} {:02}:{:02}:{:02} UTC  {text}\n",
            rest / 3600,
            rest / 60 % 60,
            rest % 60
        );
        if self.echo {
            eprint!("{line}");
        }
        if let Some(file) = self.file.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
            && let Err(e) = file.write_all(line.as_bytes())
            && self.echo
        {
            // The log can't report its own failure to the file.
            eprintln!("couldn't write the log: {e}");
        }
    }

    /// Runs `work`. If it panics, this logs the panic and returns `None`, so the calling thread can continue.
    pub(crate) fn catch<T>(&self, what: &str, work: impl FnOnce() -> T) -> Option<T> {
        let panic = match catch_unwind(AssertUnwindSafe(work)) {
            Ok(done) => return Some(done),
            Err(panic) => panic,
        };
        let text = panic.downcast_ref::<&str>().copied();
        let text = text.or_else(|| panic.downcast_ref::<String>().map(String::as_str));
        self.line(&format!("{what} panicked: {}", text.unwrap_or("no message")));
        None
    }
}
