//! Connections to the service kept for the next request, and the call that uses them.

use super::{Error, connect};
use crate::win::Handle;
use std::io;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const POOL_MAX: usize = 4;
const POOL_IDLE: Duration = Duration::from_secs(20);

pub(super) struct PooledPipe {
    pub(super) pipe: Handle,
    last_used: Instant,
}

/// Process-wide, because every thread's requests take their connection from here and give it back.
pub(super) static POOL: Mutex<Vec<PooledPipe>> = Mutex::new(Vec::new());

fn pool_take() -> Option<Handle> {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    while let Some(entry) = pool.pop() {
        if entry.last_used.elapsed() < POOL_IDLE {
            return Some(entry.pipe);
        }
    }
    None
}

pub(super) fn pool_put(pipe: Handle) {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    pool.retain(|entry| now.saturating_duration_since(entry.last_used) < POOL_IDLE);
    if pool.len() < POOL_MAX {
        pool.push(PooledPipe { pipe, last_used: now });
    }
}

pub(super) fn pool_clear() {
    POOL.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

/// Runs a framed read-only request on a pooled keepalive connection. If a reused pipe was closed, because of an
/// idle timeout, a service restart, or an older service that disconnects after each reply, it retries once on a
/// fresh connection. A connection returns to the pool only after a complete answer or the service's own error.
/// After any other error, including a timeout, it may be partway through an answer.
///
/// # Errors
///
/// Any error from connecting, and any from `f` on the fresh connection. An error from a reused pipe that isn't the
/// service's own is retried on a fresh connection first, unless the service stopped answering (`TimedOut`).
pub(super) fn call_pooled<T>(mut f: impl FnMut(&Handle) -> Result<T, Error>) -> Result<T, Error> {
    if let Some(pipe) = pool_take() {
        match f(&pipe) {
            Ok(val) => {
                pool_put(pipe);
                return Ok(val);
            }
            Err(Error::Service(msg)) => {
                pool_put(pipe);
                return Err(Error::Service(msg));
            }
            // A hung service would hang again on a new connection.
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::TimedOut => return Err(Error::Io(e)),
            Err(Error::Io(_) | Error::NotRunning) => {}
            Err(other) => return Err(other),
        }
    }
    let pipe = connect()?;
    match f(&pipe) {
        Ok(val) => {
            pool_put(pipe);
            Ok(val)
        }
        Err(Error::Service(msg)) => {
            pool_put(pipe);
            Err(Error::Service(msg))
        }
        Err(e) => Err(e),
    }
}
