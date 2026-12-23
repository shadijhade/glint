//! What a plugin's code gives to something that takes it when it likes: a program that reads, or a request that is sent.

use crate::named_thread;
use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::mpsc::{Sender, channel};

/// Where the code puts it, piece by piece.
#[derive(Debug)]
pub(super) struct Input(Mutex<Option<Sender<Arc<[u8]>>>>);

impl Input {
    /// Nothing can be given.
    pub(super) const fn none() -> Self {
        Self(Mutex::new(None))
    }

    /// It goes to `to`, which can take its time: a thread waits for that, and nobody else.
    pub(super) fn to(mut to: impl Write + Send + 'static) -> Self {
        let (input, mut pieces) = channel::<Arc<[u8]>>(1);
        named_thread("plugin-input", move || {
            while let Some(piece) = pieces.blocking_recv() {
                if to.write_all(&piece).is_err() {
                    break;
                }
            }
        });
        Self(Mutex::new(Some(input)))
    }

    /// Gives `piece`, once those before it are taken. Whether anybody still wants it.
    pub(super) async fn give(&self, piece: Arc<[u8]>) -> bool {
        let to = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        match to {
            Some(to) => to.send(piece).await.is_ok(),
            None => false,
        }
    }

    /// That was all.
    pub(super) fn end(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}
