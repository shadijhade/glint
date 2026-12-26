//! Folders read ahead.

use super::{HOVER_FOR, PREFETCH_ENTRIES, PREFETCH_FRESH, PREFETCH_MOST};
use crate::explorer::model::Explorer;
use crate::explorer::types::{ExplorerEvent, ListError, Listed};
use crate::unheard::{Unheard, unheard};
use glint_model::location::Location;
use gpui_kit::Context;
use std::path::Path;
use std::time::Instant;

/// A folder read ahead: the listing, once it's in, and the folder's own date from before it was read.
pub(in crate::explorer) struct PrefetchEntry {
    /// The folder, as it was asked for.
    path: Location,
    at: Instant,
    stamp: Option<f64>,
    state: PrefetchState,
    /// What the folder held when it was last read ahead, kept while it is read again: what its row says of it
    /// ([`Explorer::peeks`]) stays put meanwhile.
    seen: Option<Listed>,
}

impl PrefetchEntry {
    /// How many entries it holds: those of the listing that is in, and of the one before it while the folder is read
    /// again.
    fn held(&self) -> usize {
        let ready = match &self.state {
            PrefetchState::Ready(listed) => listed.as_ref(),
            PrefetchState::Pending(_) => None,
        };
        let listings = [ready, self.seen.as_ref()];
        listings.into_iter().flatten().map(|listed| listed.entries.len()).sum()
    }
}

pub(super) enum PrefetchState {
    /// Still being read; callers that need it wait on a channel.
    Pending(Vec<async_channel::Sender<(Option<f64>, Option<Listed>)>>),
    Ready(Option<Listed>),
}

/// What `navigate` takes from the prefetches. A listing that is in already is boxed, since it is far bigger than a
/// channel.
pub(super) enum Claim {
    Ready(Option<f64>, Option<Box<Listed>>),
    Waiting(async_channel::Receiver<(Option<f64>, Option<Listed>)>),
}

impl Explorer {
    /// Reads a folder ahead: the one under the pointer (after a moment, or at once on the first click of a
    /// double-click) and the one the arrow keys land on. Opening it then shows that listing at once, as long
    /// as it's fresh: under two seconds old, and the folder's own date (which every add, delete and rename
    /// in it changes) as it was.
    pub fn prefetch_folder(&mut self, folder: impl AsRef<Path>, cx: &mut Context<Self>) {
        let folder = Location::from_path(folder.as_ref());
        // Only a folder on disk is read ahead: not a place, nor a folder in an archive.
        if !matches!(folder, Location::Disk(_)) {
            return;
        }
        let key = folder.lower_key();
        if self
            .prefetched
            .get(&key)
            .is_some_and(|known| known.at.elapsed() < PREFETCH_FRESH)
        {
            return;
        }
        let at = Instant::now();
        // What it held the last time it was read ahead stays to be peeked at while it is read again.
        self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
        let seen = self.prefetched.remove(&key).and_then(|known| match known.state {
            PrefetchState::Ready(listed) => listed,
            PrefetchState::Pending(_) => known.seen,
        });
        self.prefetched.insert(
            key.clone(),
            PrefetchEntry {
                path: folder.clone(),
                at,
                stamp: None,
                state: PrefetchState::Pending(Vec::new()),
                seen,
            },
        );
        // A few at most: they're for the next click.
        self.shed_prefetched(cx);
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let stamp = source.stamp(&folder).await;
            this.update(cx, |this, _| {
                if let Some(entry) = this.prefetched.get_mut(&key).filter(|e| e.at == at) {
                    entry.stamp = stamp;
                }
            })
            .ok();
            let listed = source.list(&folder).await.ok();
            this.update(cx, |this, cx| {
                this.prefetch_gen = this.prefetch_gen.wrapping_add(1);
                let Some(entry) = this.prefetched.get_mut(&key).filter(|e| e.at == at) else {
                    return;
                };
                let stamp = entry.stamp;
                entry.seen = None;
                // Anyone waiting for it gets it now (and it's theirs: taken, so it's used once).
                if let PrefetchState::Pending(waiting) =
                    std::mem::replace(&mut entry.state, PrefetchState::Ready(listed.clone()))
                    && !waiting.is_empty()
                {
                    for waiter in waiting {
                        // A waiter that went elsewhere meanwhile no longer needs it.
                        unheard(waiter.try_send((stamp, listed.clone())), Unheard::Left);
                    }
                    this.prefetched.remove(&key);
                    return;
                }
                this.shed_prefetched(cx);
                // Its row can say what is in it now, or no longer: said to who draws rows, tiles and cards, not to
                // everyone.
                cx.emit(ExplorerEvent::PrefetchReady);
            })
            .ok();
        })
        .detach();
    }

    /// Lets go of the folders read ahead that are past what is kept: the oldest while there are more than
    /// [`PREFETCH_MOST`], then the biggest of those nothing needs now while they hold more than
    /// [`PREFETCH_ENTRIES`] entries between them. A folder is needed while its listing may still open it (it is fresh,
    /// or still being read) and while its row says what is in it: the pointer rests on it, or the keyboard is on it in
    /// a tab on screen.
    pub(super) fn shed_prefetched(&mut self, cx: &mut Context<Self>) {
        let mut gone = Vec::new();
        while self.prefetched.len() > PREFETCH_MOST {
            let oldest = self.prefetched.iter().min_by_key(|(_, e)| e.at).map(|(k, _)| k.clone());
            let Some(entry) = oldest.and_then(|oldest| self.prefetched.remove(&oldest)) else {
                break;
            };
            gone.push(entry);
        }
        let on_screen = self.visible_tabs();
        let focused = on_screen.iter().filter_map(|id| self.tabs.get(id)?.selection.focus());
        let in_use: Vec<String> = focused
            .chain(self.hovered.as_deref())
            .map(|path| Location::from_path(path).lower_key())
            .collect();
        let mut spare: Vec<(usize, String)> = self
            .prefetched
            .iter()
            .filter(|(key, entry)| {
                let read = matches!(entry.state, PrefetchState::Ready(_));
                read && entry.at.elapsed() > PREFETCH_FRESH && !in_use.contains(key)
            })
            .map(|(key, entry)| (entry.held(), key.clone()))
            .collect();
        spare.sort_unstable();
        let mut held: usize = spare.iter().map(|(held, _)| held).sum();
        while held > PREFETCH_ENTRIES
            && let Some((most, key)) = spare.pop()
        {
            held -= most;
            gone.extend(self.prefetched.remove(&key));
        }
        if gone.is_empty() {
            return;
        }
        self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
        for entry in gone {
            let ready = match entry.state {
                PrefetchState::Ready(listed) => listed,
                PrefetchState::Pending(_) => None,
            };
            for listed in [entry.seen, ready] {
                crate::explorer::model::let_go(listed.map(|listed| listed.entries), cx);
            }
        }
    }

    /// Makes the folders that have been read ahead `by` older, as if that long had passed since.
    #[cfg(test)]
    pub(in crate::explorer) fn age_prefetched(&mut self, by: std::time::Duration) {
        let read = |entry: &&mut PrefetchEntry| matches!(entry.state, PrefetchState::Ready(_));
        for entry in self.prefetched.values_mut().filter(read) {
            entry.at = entry.at.checked_sub(by).unwrap_or(entry.at);
        }
    }

    /// The folders read ahead and what each holds, newest read first: a folder's row says what is in it while the
    /// pointer or the keyboard is on it, before it is opened. A few at most (`PREFETCH_MOST`), each as it was
    /// when the pointer last came to it.
    #[must_use]
    pub fn peeks(&self) -> Vec<(&Location, &Listed)> {
        let mut known: Vec<&PrefetchEntry> = self.prefetched.values().collect();
        known.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        known
            .into_iter()
            .filter_map(|entry| {
                let listed = match &entry.state {
                    PrefetchState::Ready(listed) => listed.as_ref(),
                    PrefetchState::Pending(_) => entry.seen.as_ref(),
                };
                listed.map(|listed| (&entry.path, listed))
            })
            .collect()
    }

    /// Whether `folder` is being read ahead right now.
    #[must_use]
    pub fn is_peeking(&self, folder: &Location) -> bool {
        let known = self.prefetched.get(&folder.lower_key());
        known.is_some_and(|known| matches!(known.state, PrefetchState::Pending(_)))
    }

    /// A number that is the same for as long as [`Explorer::peeks`] says the same: a view that drew from the peeks
    /// at one number needs to ask again only when it is another.
    #[must_use]
    pub fn prefetch_generation(&self) -> u64 {
        self.prefetch_gen
    }

    /// Takes the listing read ahead for `target`, if there is a fresh one: it's used once.
    pub(super) fn claim_prefetch(&mut self, target: &Location) -> Option<Claim> {
        let key = target.lower_key();
        let entry = self.prefetched.get_mut(&key)?;
        if entry.at.elapsed() > PREFETCH_FRESH {
            self.prefetched.remove(&key);
            self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
            return None;
        }
        match &mut entry.state {
            PrefetchState::Pending(waiting) => {
                let (sender, receiver) = async_channel::bounded(1);
                waiting.push(sender);
                Some(Claim::Waiting(receiver))
            }
            PrefetchState::Ready(_) => {
                self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
                let entry = self.prefetched.remove(&key)?;
                let PrefetchState::Ready(listed) = entry.state else {
                    return None;
                };
                Some(Claim::Ready(entry.stamp, listed.map(Box::new)))
            }
        }
    }

    /// The pointer rests on a folder: read it ahead after a moment.
    pub fn hover_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        let path = path.to_path_buf();
        self.hovered = Some(path.clone());
        // Replacing the task cancels the older wait, as clearTimeout did.
        self.hover_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_FOR).await;
            this.update(cx, |this, cx| this.prefetch_folder(&path, cx)).ok();
        }));
    }

    /// The pointer left the folder.
    pub fn leave_folder(&mut self) {
        self.hover_task = None;
        self.hovered = None;
    }
}

/// Reads a folder: the listing read ahead if it's still as the folder is, else a fresh one.
///
/// # Errors
///
/// The [`ListError`] of reading the folder, when no listing read ahead can be used.
pub(super) async fn read_folder(
    source: &dyn crate::explorer::source::Source,
    target: &Location,
    claim: Option<Claim>,
) -> Result<Listed, ListError> {
    if let Some(claim) = claim {
        let (stamp, listed) = match claim {
            Claim::Ready(stamp, listed) => (stamp, listed.map(|listed| *listed)),
            Claim::Waiting(receiver) => receiver.recv().await.unwrap_or((None, None)),
        };
        if let (Some(listed), Some(then)) = (listed, stamp) {
            // Good only while the folder's own date is what it was when the read began.
            if source.stamp(target).await == Some(then) {
                return Ok(listed);
            }
        }
    }
    source.list(target).await
}
