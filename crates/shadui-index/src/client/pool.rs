//! The connections to the service that are kept for the next request, and the call that uses them.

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

/// Process-wide: every thread's requests take their connection from here and give it back.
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

/// Runs a framed read-only RPC on a pooled keepalive connection, transparently retrying once on a
/// fresh connection if a reused pipe was closed (idle timeout, service restart, or an older 1-shot
/// service that disconnects after each reply). Only a connection whose answer came whole (or as the service's error)
/// goes back to the pool: after any other error, a timeout too, it may be partway through one.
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
            // A hung service would only hang again, on a new connection.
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
