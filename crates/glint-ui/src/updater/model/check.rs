//! Looking for a newer version, and what its answer makes of the offer.

use super::super::feed::{Available, parse_version};
use super::super::files::{download_files, file_name};
use super::super::source::{CheckError, find};
use super::note_left;
use super::{Answer, Answers, By, Offer, Offered, Policy, Stage, Status, Updater, UpdaterEvent};
use crate::core_bridge;
use crate::kit::prelude::*;
use std::sync::Arc;

impl Updater {
    /// Looks for a newer version, also when one is known already (a newer release takes its place). On its own (at
    /// start and by the clock) it says so once per version; asked from Settings (`manual`), the outcome shows there.
    /// Nothing happens while checking or installing, or in a copy that never updates.
    pub(crate) fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if crate::platform::secondary::is_secondary() {
            return;
        }
        if matches!(self.status, Status::Checking | Status::Store | Status::Off) || self.install_state().working() {
            return;
        }
        self.status = Status::Checking;
        self.last_check = Some(self.now());
        cx.notify();
        let source = self.source.clone();
        let policy = self.config.policy;
        let current = self.current.clone();
        let finding = core_bridge::call(async move { find(&*source, policy, &current).await });
        cx.spawn(async move |this, cx| {
            let result = finding.await;
            this.update(cx, |this, cx| this.found(result, manual, cx)).ok();
        })
        .detach();
    }

    pub(super) fn found(
        &mut self,
        result: Result<Option<Available>, CheckError>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        if let Answers::Hold(held) = &mut self.answers {
            *held = Some(Answer { result, manual });
            return;
        }
        match result {
            Ok(Some(found)) => {
                self.status = Status::Idle;
                self.last_failed = false;
                if self.takes_place(&found) {
                    self.offer(found, manual, cx);
                }
            }
            Ok(None) => {
                self.status = Status::Latest;
                self.last_failed = false;
            }
            Err(error) => {
                self.status = Status::Failed(Arc::new(error));
                self.last_failed = true;
            }
        }
        cx.notify();
    }

    /// Whether `found` takes the place of the version on offer: it is newer, or it is the same version with a setup
    /// program other than the offer's (the feed answered where GitHub's fallback answered before, or the release's
    /// setup program was signed or uploaded again). An offer without a setup program never pushes out one with a
    /// setup program. GitHub's fallback answers only while the feed can't be read, so the newer version takes the place
    /// at a later look that reads the feed, or is offered once the older one is installed. A version that is being
    /// installed keeps its place until Glint has quit or the install didn't start, and one the person is asked about
    /// installing keeps it until they answer.
    fn takes_place(&self, found: &Available) -> bool {
        match &self.offer {
            None => true,
            Some(Offered {
                stage: Stage::Launching { .. },
                ..
            }) => false,
            Some(_) if self.asking.strong_count() > 0 => false,
            Some(Offered { available: known, .. }) if known.installer.is_some() && found.installer.is_none() => false,
            Some(Offered { available: known, .. }) => {
                is_newer(&found.version, &known.version)
                    || (is_same(&found.version, &known.version) && found.installer != known.installer)
            }
        }
    }

    /// Offers `found` in place of the version offered so far, whose download stops and whose files go. It then comes
    /// in by itself when it can (and says so once it's in), installs at once after a start in the tray (Scoop), or is
    /// told about once. A download the person asked for of the same version goes on with `found`'s setup program.
    fn offer(&mut self, found: Available, manual: bool, cx: &mut Context<Self>) {
        let mut asked = false;
        if let Some(old) = self.offer.take() {
            self.withdraw(&old, cx);
            if let Stage::Downloading { job, .. } | Stage::Checking { job } = old.stage
                && job.by == By::Person
            {
                asked = is_same(&old.available.version, &found.version);
                if !asked {
                    cx.emit(UpdaterEvent::Replaced);
                }
            }
        }
        self.install_error = None;
        let version = found.version.clone();
        self.offer = Some(Offered {
            available: found,
            stage: Stage::Idle,
        });
        if asked {
            self.download(By::Person, cx);
        } else if self.can_fetch_quietly() {
            self.download(By::Glint, cx);
        } else if self.config.policy == Policy::Scoop && self.install_if_untouched(cx) {
            // Handed to Scoop before anyone looks.
        } else if !manual && self.first_notice(&version, cx) {
            cx.emit(UpdaterEvent::Found {
                version,
                offer: self.offer_kind(),
            });
        }
    }

    /// Clears away what the offer `old` left: its download may no longer write, and its part, its checked file and
    /// `ready.json` are removed on a background thread, before any later download starts ([`Tickets`](crate::updater::files::Tickets)).
    fn withdraw(&self, old: &Offered, cx: &mut Context<Self>) {
        if let Some(installer) = &old.available.installer {
            let name = file_name(&installer.url);
            self.tickets.void(download_files(&self.config.work_dir, &name));
            let tickets = self.tickets.clone();
            cx.background_spawn(async move { tickets.clear().iter().for_each(note_left) })
                .detach();
        }
    }

    /// Whether the offered update can come in without asking: updates install by themselves, this is the setup
    /// program's copy, the feed names a setup program (not one refused before), and the connection isn't metered.
    pub(super) fn can_fetch_quietly(&self) -> bool {
        self.auto
            && self.config.policy == Policy::SelfUpdating
            && self.available().is_some_and(|available| {
                available
                    .installer
                    .as_ref()
                    .is_some_and(|installer| self.refused.as_ref() != Some(installer))
            })
            && !self.source.metered()
    }

    pub(super) fn offer_kind(&self) -> Offer {
        match self.config.policy {
            Policy::SelfUpdating if self.available().is_some_and(|a| a.installer.is_some()) => Offer::Install,
            Policy::Scoop => Offer::Scoop,
            _ => Offer::Download,
        }
    }
}

/// Whether version `a` is newer than `b` (both readable).
fn is_newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
}

/// Whether versions `a` and `b` are the same (both readable).
fn is_same(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a == b)
}
