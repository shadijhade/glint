//! When the updater looks, and what it does at start, at each tick and when the window comes back.

use super::super::feed::{Available, InstallerRef, parse_version};
use super::super::files::{ReadyRecord, STALE_AFTER, keep_or_clear, read_marks, sweep};
use super::{Answer, Answers, By, Offer, Offered, Policy, Stage, Updater, UpdaterEvent};
use super::{CHECK_EVERY, LOOK_AGAIN_AFTER_AWAY, RETRY_AFTER, TICK, scoop};
use crate::kit::prelude::*;
use crate::persistence;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;

impl Updater {
    /// At start: reads what was remembered, greets a first start after an update, takes back a setup program a run
    /// before downloaded, hears how an update through Scoop went, brings a Scoop copy beside this one along, looks, and
    /// keeps looking by the clock. A check that answers before the marks are read waits for them ([`Answers::Hold`]),
    /// and counts as start-up's look.
    pub(crate) fn start(&mut self, cx: &mut Context<Self>) {
        // A secondary window leaves the updating (and the marks file) to the main process.
        if crate::platform::secondary::is_secondary() {
            return;
        }
        self.answers = Answers::Hold(None);
        let marks_path = self.config.marks.clone();
        let work_dir = self.config.work_dir.clone();
        let legacy_dir = self.config.legacy_dir.clone();
        let returning = self.config.returning;
        let policy = self.config.policy;
        let (current, key) = (self.current.clone(), self.config.public_key.clone());
        cx.spawn(async move |this, cx| {
            let (marks, kept, scoop_said) = cx
                .background_spawn(async move {
                    if let Some(legacy) = &legacy_dir {
                        sweep(legacy, STALE_AFTER);
                    }
                    // A crash mid-write leaves updater.json.<pid>.tmp behind for good otherwise.
                    if let Some(path) = marks_path.as_deref() {
                        persistence::sweep_scratch(path);
                    }
                    let saved = marks_path.as_deref().filter(|path| path.exists()).map(read_marks);
                    // The setup program's copy keeps its downloads in the folder; a Scoop copy shares it and leaves
                    // them be.
                    let kept = (policy == Policy::SelfUpdating)
                        .then(|| keep_or_clear(&work_dir, &current, &key))
                        .flatten();
                    let scoop_said = (policy == Policy::Scoop)
                        .then(|| scoop::take_outcome(&work_dir))
                        .flatten();
                    (saved.unwrap_or_default(), kept, scoop_said)
                })
                .await;
            let started = this.update(cx, |this, cx| {
                let held = this.answers.release();
                this.marks = marks;
                this.greet(returning, cx);
                if let Some((record, path)) = kept {
                    this.restore(record, path, cx);
                }
                if let Some(said) = scoop_said {
                    this.scoop_said(&said, cx);
                }
                this.bring_sibling_along(cx);
                match held {
                    Some(Answer { result, manual }) => this.found(result, manual, cx),
                    None => this.check(false, cx),
                }
            });
            if started.is_err() {
                return;
            }
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, Self::tick).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Every [`TICK`]: looks when an hour has gone by on the clock (ten minutes after a look that failed), tries
    /// again a download by itself that broke off, and installs an update nobody has looked at since a start in the
    /// tray once nothing is in the way.
    pub(crate) fn tick(&mut self, cx: &mut Context<Self>) {
        let wait = if self.last_failed { RETRY_AFTER } else { CHECK_EVERY };
        if self.since(self.last_check).is_none_or(|since| since >= wait) {
            self.check(false, cx);
        }
        if self.idle()
            && self.since(self.last_quiet_try).is_none_or(|since| since >= RETRY_AFTER)
            && self.can_fetch_quietly()
        {
            self.download(By::Glint, cx);
        }
        self.install_if_untouched(cx);
    }

    /// The window came to the front: nobody waits unseen any more, and after a long time away Glint looks again. An
    /// update whose install waited for start-up to settle is told about now.
    pub(crate) fn window_shown(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.tray.untouched, false) && self.tray.install_later {
            self.announce(cx);
        }
        if self
            .since(self.last_check)
            .is_some_and(|away| away >= LOOK_AGAIN_AFTER_AWAY)
        {
            self.check(false, cx);
        }
    }

    pub(super) fn now(&self) -> SystemTime {
        (self.config.clock)()
    }

    /// How long ago `then` was; a clock turned back makes it long ago.
    fn since(&self, then: Option<SystemTime>) -> Option<Duration> {
        then.map(|then| self.now().duration_since(then).unwrap_or(Duration::MAX))
    }

    /// Whether `version` is new for the notice, remembering that it was shown. Without storage a notice can repeat,
    /// which beats never showing it.
    pub(super) fn first_notice(&mut self, version: &str, cx: &mut Context<Self>) -> bool {
        if self.marks.noticed.as_deref() == Some(version) {
            return false;
        }
        self.marks.noticed = Some(version.to_string());
        self.save_marks(cx);
        true
    }

    /// Tells once about the offer whose notice was held back while its install after a start in the tray waited for
    /// start-up to settle: the update that is in and checked, or Scoop's.
    pub(super) fn announce(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = &self.offer else {
            return;
        };
        let version = offer.available.version.clone();
        let event = match &offer.stage {
            Stage::Ready(_) => UpdaterEvent::Ready {
                version: version.clone(),
                waits: self.waits(),
            },
            Stage::Idle if self.config.policy == Policy::Scoop => UpdaterEvent::Found {
                version: version.clone(),
                offer: Offer::Scoop,
            },
            _ => return,
        };
        if self.first_notice(&version, cx) {
            cx.emit(event);
        }
    }
    /// The first start after an update says so once, with the release's notes a click away. A fresh install has
    /// no earlier settings and says nothing; versions before 0.6 kept no version, so an update from one of them
    /// counts by its settings (`returning`). Going back to an older version (another copy of Glint on the PC) is
    /// not greeted.
    pub(super) fn greet(&mut self, returning: bool, cx: &mut Context<Self>) {
        let version = self.config.current.clone();
        let before = self.marks.last_version.clone();
        let mut changed = before.as_deref() != Some(&version);
        self.marks.last_version = Some(version.clone());
        // An install started last time that left an older version running didn't take (the setup program stopped,
        // or Scoop did): that version waits for Restart now, which shows what goes wrong.
        if let Some(installing) = self.marks.installing.clone() {
            if parse_version(&installing).is_some_and(|wanted| wanted > self.current) {
                self.failed_before = Some(installing);
            } else {
                self.marks.installing = None;
                changed = true;
            }
        }
        if changed {
            self.save_marks(cx);
        }
        let went_up = match before.as_deref().map(parse_version) {
            Some(Some(before)) => before < self.current,
            Some(None) => true,
            None => returning,
        };
        if went_up {
            cx.emit(UpdaterEvent::Updated { version });
        }
    }

    /// At start: the setup program a run before downloaded and checked (checked again just now) is ready at once,
    /// without the network. It was told about then; the header's button and Settings say it waits. A check's answer is
    /// weighed against it afterwards, as start-up holds answers until then ([`Answers::Hold`]).
    pub(super) fn restore(&mut self, record: ReadyRecord, path: PathBuf, cx: &mut Context<Self>) {
        // Nothing is offered before this. An offer that came first some other way would keep its place, and the file
        // would wait for the next start to take it back or clear it away.
        if self.offer.is_some() {
            return;
        }
        self.offer = Some(Offered {
            available: Available {
                url: Available::release_page(&record.version),
                version: record.version,
                notes: None,
                installer: Some(InstallerRef {
                    url: record.url,
                    signature: record.signature,
                }),
            },
            stage: Stage::Ready(path),
        });
        self.install_if_untouched(cx);
        cx.notify();
    }
}
