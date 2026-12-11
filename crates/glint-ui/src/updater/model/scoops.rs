//! Updates of a copy Scoop installed, and of a Scoop copy beside this one.

use super::super::feed::{Available, parse_version};
use super::super::installer::Relaunch;
use super::{InstallError, Policy, SIBLING_AGAIN, Updater, UpdaterEvent};
use super::{RELEASES, scoop};
use crate::kit::prelude::*;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

impl Updater {
    /// At start: how this copy's last update through Scoop went. A failure is said; the update is still offered.
    pub(super) fn scoop_said(&mut self, outcome: &scoop::Outcome, cx: &mut Context<Self>) {
        let arrived = parse_version(&outcome.target).is_some_and(|target| self.current >= target);
        if outcome.ok || arrived || self.marks.scoop_told.as_deref() == Some(outcome.target.as_str()) {
            return;
        }
        self.marks.scoop_told = Some(outcome.target.clone());
        self.save_marks(cx);
        let said = outcome
            .message
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(|line| line.chars().take(240).collect::<String>());
        let error = Arc::new(InstallError::Scoop { said });
        self.install_error = Some(error.clone());
        let url = if parse_version(&outcome.target).is_some() {
            Available::release_page(&outcome.target)
        } else {
            RELEASES.to_string()
        };
        cx.emit(UpdaterEvent::Failed { error, url });
    }

    /// The setup program's copy: a Scoop copy beside it that is behind is brought along by Scoop, so that Scoop
    /// (and UniGetUI, which reads it) stops listing the old version. Nothing waits and nothing starts; once per
    /// version, and again after a while if it is still behind (Scoop's bucket lags the release by minutes, and
    /// Scoop skips a copy that is running).
    pub(super) fn bring_sibling_along(&mut self, cx: &mut Context<Self>) {
        if !self.auto || self.config.policy != Policy::SelfUpdating {
            return;
        }
        let Some(sibling) = self.config.sibling.clone() else {
            return;
        };
        let behind = sibling
            .version
            .as_deref()
            .and_then(parse_version)
            .is_some_and(|version| version < self.current);
        if !behind {
            return;
        }
        let now = unix_seconds(self.now());
        let tried_lately = self.marks.sibling_tried.as_deref() == Some(self.config.current.as_str())
            && self
                .marks
                .sibling_tried_at
                .is_some_and(|at| now.saturating_sub(at) < SIBLING_AGAIN.as_secs());
        if tried_lately {
            return;
        }
        self.marks.sibling_tried = Some(self.config.current.clone());
        self.marks.sibling_tried_at = Some(now);
        self.save_marks(cx);
        let job = scoop::Job::new(
            &sibling,
            &self.config.current,
            self.config.work_dir.join(scoop::SIBLING_RESULT),
        );
        let (dir, launcher) = (self.config.work_dir.clone(), self.launcher.clone());
        cx.background_spawn(async move {
            if let Err(error) = scoop::start(&dir, scoop::SIBLING_JOB, &job, &*launcher) {
                glint_core::crash::note(format_args!("couldn't bring Scoop's copy of Glint along: {error}"));
            }
        })
        .detach();
    }

    /// The Scoop helper's job for this copy: to `version`, waiting for this process, then starting Glint again as
    /// `relaunch` says.
    pub(super) fn scoop_job(&self, version: &str, relaunch: Relaunch) -> Option<scoop::Job> {
        let copy = self.config.scoop.as_ref()?;
        let mut job = scoop::Job::new(copy, version, self.config.work_dir.join(scoop::RESULT));
        job.wait_for = self.config.pid;
        if relaunch != Relaunch::No {
            job.relaunch = Some(copy.current_exe());
        }
        if relaunch == Relaunch::Tray {
            job.relaunch_args = vec!["--tray".to_string()];
        }
        Some(job)
    }
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
