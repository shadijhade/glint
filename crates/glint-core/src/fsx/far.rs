//! Looks into the folders of other computers that nobody waits for, such as those for the pictures that stand in them.
//!
//! One computer that is slow, or that doesn't answer, would hold up the threads which look into the folders of this PC.
//! So each has a few to itself, and one that took long is left alone for a while.

use crate::host::async_runtime::spawn_blocking;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Component, Path, Prefix};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

/// How many folders of one computer are looked into at once.
const AT_ONCE: usize = 3;

/// A computer that takes longer than this for one folder is slow.
const PATIENCE: Duration = Duration::from_secs(2);

/// How long a slow one is left alone.
const LEFT_ALONE: Duration = Duration::from_secs(60);

/// Another computer, as far as these looks are concerned.
#[derive(Debug)]
struct Far {
    turns: Arc<Semaphore>,
    patience: Duration,
    /// When it was slow last.
    slow_at: Mutex<Option<Instant>>,
}

impl Far {
    fn new(patience: Duration) -> Self {
        Self {
            turns: Arc::new(Semaphore::new(AT_ONCE)),
            patience,
            slow_at: Mutex::new(None),
        }
    }

    fn is_left_alone(&self) -> bool {
        let slow_at = *self.slow_at.lock().unwrap_or_else(PoisonError::into_inner);
        slow_at.is_some_and(|at| at.elapsed() < LEFT_ALONE)
    }

    /// What `look` finds, once it is its turn. Nothing when the computer is left alone by then.
    async fn in_turn<T: Default + Send + 'static>(self: Arc<Self>, look: impl FnOnce() -> T + Send + 'static) -> T {
        let Ok(turn) = self.turns.clone().acquire_owned().await else {
            return T::default();
        };
        if self.is_left_alone() {
            return T::default();
        }
        let found = spawn_blocking(move || {
            let start = Instant::now();
            let found = look();
            if start.elapsed() > self.patience {
                *self.slow_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            }
            drop(turn);
            found
        });
        found.await.unwrap_or_default()
    }
}

/// The other computers that were looked at. They are the same ones for every window's views.
fn far_of(folder: &Path) -> Arc<Far> {
    static KNOWN: OnceLock<Mutex<HashMap<OsString, Arc<Far>>>> = OnceLock::new();
    let mut known = KNOWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let far = known
        .entry(computer_of(folder))
        .or_insert_with(|| Arc::new(Far::new(PATIENCE)));
    far.clone()
}

/// What tells the computer that `folder` is on from others: its name, or the letter that one of its folders has here.
fn computer_of(folder: &Path) -> OsString {
    let Some(Component::Prefix(root)) = folder.components().next() else {
        return OsString::new();
    };
    match root.kind() {
        Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => server.to_ascii_lowercase(),
        _ => root.as_os_str().to_ascii_lowercase(),
    }
}

/// What `look` finds in `folder`, which is on another computer, once it is its turn there. Nothing when that computer
/// was slow just now. A look whose future is dropped before its turn is never taken.
pub async fn look_far<T: Default + Send + 'static>(folder: &Path, look: impl FnOnce() -> T + Send + 'static) -> T {
    far_of(folder).in_turn(look).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::block_on;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::task::JoinSet;

    #[test]
    fn a_computer_has_a_few_looks_at_once() {
        let far = Arc::new(Far::new(PATIENCE));
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let found: usize = block_on(async {
            let mut looks = JoinSet::new();
            for _ in 0..12 {
                let (now, most) = (now.clone(), most.clone());
                looks.spawn(far.clone().in_turn(move || {
                    most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    now.fetch_sub(1, Ordering::SeqCst);
                    1
                }));
            }
            looks.join_all().await.into_iter().sum()
        });
        assert_eq!(found, 12);
        assert!(most.load(Ordering::SeqCst) <= AT_ONCE);
    }

    #[test]
    fn a_slow_computer_is_left_alone() {
        let far = Arc::new(Far::new(Duration::from_millis(1)));
        let slow = || {
            std::thread::sleep(Duration::from_millis(20));
            1
        };
        assert_eq!(block_on(far.clone().in_turn(slow)), 1, "what it said still counts");
        assert_eq!(block_on(far.in_turn(|| 1)), 0);
    }

    #[test]
    fn a_computer_is_known_by_its_name_or_the_letter_of_its_drive() {
        let of = |folder: &str| computer_of(Path::new(folder));
        assert_eq!(of(r"\\NAS\photos\2024"), of(r"\\?\UNC\nas\films"));
        assert_ne!(of(r"\\nas\photos"), of(r"\\pc\photos"));
        assert_eq!(of(r"Z:\photos"), of(r"z:\"));
        assert_ne!(of(r"Z:\photos"), of(r"Y:\photos"));
    }
}
