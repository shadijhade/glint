//! Fetching the offered setup program: its progress, its check, and what becomes of it.

use super::super::files::{PartError, ReadyRecord, Target, file_name};
use super::super::installer::Relaunch;
use super::super::source::Sink;
use super::RELEASES;
use super::{By, Ending, InstallError, Job, Stage, Updater, UpdaterEvent, locked, note_left, percent};
use crate::core_bridge;
use crate::kit::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

impl Updater {
    /// Downloads the offered setup program into the updates folder (`<name>.part`, picked up where an earlier try
    /// stopped), checks its signature on a background thread before anything else touches it, and keeps it there
    /// with `ready.json`. The download writes with a ticket of its own, so once a newer version takes the offer's
    /// place it stops, and what it comes to changes nothing. The folder is only touched off this thread.
    pub(super) fn download(&mut self, by: By, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let Some(installer) = offer.available.installer.clone() else {
            return;
        };
        let version = offer.available.version.clone();
        let job = Job {
            ticket: self.tickets.take(),
            by,
        };
        offer.stage = Stage::Downloading {
            job,
            received: 0,
            total: None,
        };
        self.install_error = None;
        match by {
            By::Glint => self.last_quiet_try = Some(self.now()),
            By::Person => cx.emit(UpdaterEvent::Downloading {
                version: version.clone(),
                percent: Some(0),
            }),
        }
        cx.notify();

        let name = file_name(&installer.url);
        let target = Target::new(&self.config.work_dir, &name);
        let part = target.part().to_path_buf();
        let target = Arc::new(Mutex::new(target));
        let (progress_in, progress_out) = async_channel::unbounded::<(u64, Option<u64>)>();
        let sink: Sink = {
            let (tickets, target) = (self.tickets.clone(), target.clone());
            Box::new(move |piece| {
                tickets
                    .write(job.ticket, || locked(&target).take(piece, &progress_in))
                    .unwrap_or(Err(PartError::Withdrawn))
            })
        };
        cx.spawn(async move |this, cx| {
            while let Ok((received, total)) = progress_out.recv().await {
                if this
                    .update(cx, |this, cx| this.progress(job.ticket, received, total, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let (source, url, tickets) = (self.source.clone(), installer.url.clone(), self.tickets.clone());
        let ending = Ending {
            target,
            tickets: self.tickets.clone(),
            ticket: job.ticket,
            record: ReadyRecord {
                version,
                file: name,
                url: installer.url,
                signature: installer.signature,
            },
            key: self.config.public_key.clone(),
            dir: self.config.work_dir.clone(),
        };
        cx.spawn(async move |this, cx| {
            let begun = cx.background_spawn(async move {
                let (from, stay) = tickets.begin(job.ticket, &part);
                stay.iter().for_each(note_left);
                from
            });
            // A newer offer took this one's place meanwhile, so nothing is asked for.
            let Some(from) = begun.await else {
                return;
            };
            let downloaded = core_bridge::call(source.download(url, from, sink)).await;
            if downloaded.is_ok() {
                this.update(cx, |this, cx| this.checking(job.ticket, cx)).ok();
            }
            let ended = cx.background_spawn(async move { ending.end(downloaded) }).await;
            this.update(cx, |this, cx| this.fetched(job.ticket, ended, cx)).ok();
        })
        .detach();
    }

    /// The download with `ticket` has `received` bytes of `total`, applied while it is still the one coming in.
    fn progress(&mut self, ticket: u64, received: u64, total: Option<u64>, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let Stage::Downloading {
            job,
            received: had,
            total: of,
        } = &mut offer.stage
        else {
            return;
        };
        if job.ticket != ticket {
            return;
        }
        let before = of.map(|of| percent(*had, of));
        (*had, *of) = (received, total);
        let now = total.map(|total| percent(received, total));
        if job.by == By::Person && (now != before || total.is_none()) {
            cx.emit(UpdaterEvent::Downloading {
                version: offer.available.version.clone(),
                percent: now,
            });
        }
        cx.notify();
    }

    /// The download with `ticket` is in, and its signature is being checked.
    fn checking(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if let Some(offer) = &mut self.offer
            && let Stage::Downloading { job, .. } = offer.stage
            && job.ticket == ticket
        {
            offer.stage = Stage::Checking { job };
            cx.notify();
        }
    }

    /// What the download with `ticket` came to: its checked file, or why there is none. A download the offer has
    /// moved on from (none: it stopped writing) changes nothing, and [`Updater::withdraw`] cleared its files.
    fn fetched(&mut self, ticket: u64, ended: Option<Result<PathBuf, InstallError>>, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let (Stage::Downloading { job, .. } | Stage::Checking { job }) = offer.stage else {
            return;
        };
        let Some(ended) = ended.filter(|_| job.ticket == ticket) else {
            return;
        };
        let version = offer.available.version.clone();
        match ended {
            Ok(path) => {
                offer.stage = Stage::Ready(path);
                self.now_ready(version, job.by, cx);
            }
            Err(error) => {
                offer.stage = Stage::Idle;
                if matches!(error, InstallError::Refused(_)) {
                    self.refused.clone_from(&offer.available.installer);
                }
                self.failed(error, job.by == By::Glint, cx);
            }
        }
    }

    /// The download is in and checked: Glint restarts into it if the person asked; after a start in the tray that
    /// nobody has looked at, it installs unseen; otherwise it waits, and says so once, with what it waits for.
    fn now_ready(&mut self, version: String, by: By, cx: &mut Context<Self>) {
        if by == By::Person {
            cx.emit(UpdaterEvent::Ready { version, waits: None });
            cx.notify();
            return self.go_ahead(Relaunch::Window, cx);
        }
        cx.notify();
        if self.install_if_untouched(cx) {
            return;
        }
        if let Some(waits) = self.waits()
            && self.first_notice(&version, cx)
        {
            cx.emit(UpdaterEvent::Ready {
                version,
                waits: Some(waits),
            });
        }
    }

    /// Installing didn't work. A download Glint started by itself (`quiet`) fails quietly: the update is offered as
    /// it would have been (once), and the clock tries the download again. Otherwise the notice says why, and the
    /// crash log keeps the cause in English.
    pub(super) fn failed(&mut self, error: InstallError, quiet: bool, cx: &mut Context<Self>) {
        let error = Arc::new(error);
        self.install_error = Some(error.clone());
        match self.available().cloned() {
            Some(available) if quiet => {
                if self.first_notice(&available.version, cx) {
                    cx.emit(UpdaterEvent::Found {
                        version: available.version,
                        offer: self.offer_kind(),
                    });
                }
            }
            available => {
                glint_core::crash::note(format_args!("couldn't install the update: {error}"));
                cx.emit(UpdaterEvent::Failed {
                    error,
                    url: available.map_or_else(|| RELEASES.to_string(), |a| a.url),
                });
            }
        }
        cx.notify();
    }
}
