//! The cache of what was found out, and looking ahead.
//!
//! This file is the bookkeeping only, with no GPUI in it: what is kept per path, what is still to ask, and what
//! to let go of. [`super::Aware`] drives it. Everything takes the time as an argument so a test can say what
//! "thirty seconds later" is.

use glint_model::aware::{Kind, Part, Probed, SumsWant, Want, want_for};
use glint_model::entries::FileEntry;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The most paths kept; past it the 64 asked about longest ago are let go.
pub(super) const MOST_KEPT: usize = 512;
/// How many are let go at once when [`MOST_KEPT`] is passed.
const LET_GO: usize = 64;
/// A folder's inside is asked again once its last ask is older than this. Its last count shows meanwhile, until
/// the new one is done or has outgrown it ([`Probed::take`]).
pub(super) const INSIDE_FRESH: Duration = Duration::from_secs(30);
/// The app a file opens in is asked again once its last ask is older than this, so a default app changed in
/// Windows' settings is named within a minute (the old name is shown meanwhile).
pub(super) const OPENS_WITH_FRESH: Duration = Duration::from_secs(60);

/// What is kept about one path.
struct Kept {
    /// The entry's size and modified time when it was asked about: another pair means another file.
    size: u64,
    modified: i64,
    probed: Probed,
    /// What has been asked for already.
    asked: Want,
    /// When a folder's inside was last asked for.
    inside_at: Option<Instant>,
    /// When the app the file opens in was last asked for.
    opens_with_at: Option<Instant>,
    /// Which look asked about it last (bigger is later): the order things are let go in.
    tick: u64,
}

/// What has been found out about files, by lower-case path.
#[derive(Default)]
pub(super) struct Cache {
    kept: HashMap<String, Kept>,
    tick: u64,
}

fn key(path: &str) -> String {
    path.to_lowercase()
}

/// The key of what is kept about `entry`. The engine names files by text, so nothing is kept about an item whose
/// path isn't Unicode.
fn key_of(entry: &FileEntry) -> Option<String> {
    entry.path.to_str().map(key)
}

impl Cache {
    /// What is still to ask about `entry`: what is worth knowing about it (and `sums`, the checksums to compare it
    /// with a copied one), less what is known and what was asked already. A file that changed since it was last
    /// asked about is forgotten first. A folder's inside comes round again once its last ask is older than
    /// [`INSIDE_FRESH`], and the app a file opens in once its last ask is older than [`OPENS_WITH_FRESH`].
    pub(super) fn plan(&mut self, entry: &FileEntry, now: Instant, sums: SumsWant) -> Want {
        let mut wanted = want_for(entry);
        if wanted.is_empty() {
            return wanted;
        }
        wanted.sums = sums;
        let Some(id) = key_of(entry) else {
            return Want::default();
        };
        if self
            .kept
            .get(&id)
            .is_some_and(|k| k.size != entry.size || k.modified != entry.modified)
        {
            self.kept.remove(&id);
        }
        let Some(kept) = self.kept.get(&id) else {
            return wanted;
        };
        let left = wanted.minus(&kept.probed).without(kept.asked);
        let due = |kind: Kind, at: Option<Instant>, fresh: Duration| {
            wanted.has(kind)
                && match at {
                    Some(at) => now.saturating_duration_since(at) >= fresh,
                    None => !kept.asked.has(kind),
                }
        };
        left.set(Kind::Inside, due(Kind::Inside, kept.inside_at, INSIDE_FRESH))
            .set(
                Kind::OpensWith,
                due(Kind::OpensWith, kept.opens_with_at, OPENS_WITH_FRESH),
            )
    }

    /// Notes that `want` is being asked about `entry` now.
    pub(super) fn asking(&mut self, entry: &FileEntry, want: Want, now: Instant) {
        let Some(id) = key_of(entry) else {
            return;
        };
        self.tick += 1;
        let tick = self.tick;
        let kept = self.kept.entry(id).or_insert_with(|| Kept {
            size: entry.size,
            modified: entry.modified,
            probed: Probed::default(),
            asked: Want::default(),
            inside_at: None,
            opens_with_at: None,
            tick,
        });
        kept.asked = kept.asked.and(want);
        if want.has(Kind::Inside) {
            kept.inside_at = Some(now);
        }
        if want.has(Kind::OpensWith) {
            kept.opens_with_at = Some(now);
        }
        kept.tick = tick;
        if self.kept.len() > MOST_KEPT {
            self.let_go();
        }
    }

    /// A run that asked for `want` about `path` was stopped: what it didn't answer may be asked again, and is
    /// returned. A count that isn't done is unanswered too: it says only that the folder holds at least that
    /// much, and the walk that was to finish it was stopped. A folder's inside and a file's app otherwise come
    /// round only once their last ask is old; unanswered, they too may be asked again at once.
    pub(super) fn unasked(&mut self, path: &str, want: Want) -> Want {
        let Some(kept) = self.kept.get_mut(&key(path)) else {
            return Want::default();
        };
        let mut unanswered = want.minus(&kept.probed);
        if want.has(Kind::Inside) && kept.probed.inside.is_some_and(|inside| !inside.done) {
            unanswered = unanswered.set(Kind::Inside, true);
        }
        kept.asked = kept.asked.without(unanswered);
        if unanswered.has(Kind::Inside) {
            kept.inside_at = None;
        }
        if unanswered.has(Kind::OpensWith) {
            kept.opens_with_at = None;
        }
        unanswered
    }

    /// What of `asked` hasn't been answered about `entry`. Nothing when nothing is kept for it, or what is kept
    /// is about another file (it changed since).
    pub(super) fn unanswered(&self, entry: &FileEntry, asked: Want) -> Want {
        self.probed(entry)
            .map_or_else(Want::default, |probed| asked.minus(probed))
    }

    /// Takes in one answer, and says whether it was kept: not when nothing is kept for the path any more (it was
    /// forgotten meanwhile), nor when [`Probed::take`] passed it over.
    pub(super) fn take(&mut self, path: &str, part: Part) -> bool {
        self.kept.get_mut(&key(path)).is_some_and(|kept| kept.probed.take(part))
    }

    /// What is known about `entry`, if it is the file that was asked about.
    pub(super) fn probed(&self, entry: &FileEntry) -> Option<&Probed> {
        let kept = self.kept.get(&key_of(entry)?)?;
        (kept.size == entry.size && kept.modified == entry.modified).then_some(&kept.probed)
    }

    /// Drops what is kept for `path`.
    pub(super) fn forget(&mut self, path: &str) {
        self.kept.remove(&key(path));
    }

    /// Drops the app every kept file opens in, so each is asked again when it is next shown.
    pub(super) fn forget_apps(&mut self) {
        for kept in self.kept.values_mut() {
            kept.probed.opens_with = None;
            kept.asked = kept.asked.set(Kind::OpensWith, false);
            kept.opens_with_at = None;
        }
    }

    /// How many paths are kept.
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.kept.len()
    }

    /// Lets go of the [`LET_GO`] paths asked about longest ago.
    fn let_go(&mut self) {
        let mut ticks: Vec<u64> = self.kept.values().map(|k| k.tick).collect();
        ticks.sort_unstable();
        let Some(&cut) = ticks.get(LET_GO.min(ticks.len()).saturating_sub(1)) else {
            return;
        };
        self.kept.retain(|_, k| k.tick > cut);
    }
}

/// The drive roots a look may ask about: lower-case roots, each with whether the drive is a fixed disk.
pub(super) struct Roots(pub(super) Vec<(String, bool)>);

impl Roots {
    /// Whether `path` is on a fixed disk: the longest root it starts with decides, and no root means no.
    pub(super) fn fixed(&self, path: &str) -> bool {
        let lower = path.to_lowercase();
        self.0
            .iter()
            .filter(|(root, _)| lower.starts_with(root.as_str()))
            .max_by_key(|(root, _)| root.len())
            .is_some_and(|(_, fixed)| *fixed)
    }
}
