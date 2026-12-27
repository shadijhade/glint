//! Installing the offered version: by itself, at quitting, or after a start in the tray.

use super::super::files::{forget_ready, remove};
use super::super::installer::{LaunchError, Relaunch, installer_parameters};
use super::super::signature::verify_file;
use super::scoop;
use super::{By, InstallError, MarkError, Policy, SETTLE, Stage, Start, Starter, Updater, UpdaterEvent, note_left};
use crate::kit::prelude::*;
use crate::{core_bridge, persistence};
use std::rc::Rc;
use std::sync::Arc;

impl Updater {
    /// Install, Restart now, Update: a checked download restarts into it now (after the questions before quitting); one
    /// coming in the background restarts once it's in, with its progress showing; otherwise the setup program downloads
    /// with progress and then restarts. A Scoop copy hands over to Scoop, and a copy that can't install it opens the
    /// release page.
    pub(crate) fn install(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = &self.offer else {
            return;
        };
        match self.config.policy {
            Policy::Store | Policy::Off => return,
            Policy::Scoop if self.config.scoop.is_some() => return self.go_ahead(Relaunch::Window, cx),
            Policy::SelfUpdating if offer.available.installer.is_some() => {}
            _ => return cx.open_url(&offer.available.url),
        }
        let percent = self.install_state().percent();
        let Some(offer) = &mut self.offer else {
            return;
        };
        match &mut offer.stage {
            Stage::Downloading { job, .. } | Stage::Checking { job } if job.by == By::Glint => {
                job.by = By::Person;
                cx.emit(UpdaterEvent::Downloading {
                    version: offer.available.version.clone(),
                    percent,
                });
                cx.notify();
            }
            Stage::Downloading { .. } | Stage::Checking { .. } | Stage::Launching { .. } => {}
            Stage::Ready(_) => self.go_ahead(Relaunch::Window, cx),
            Stage::Idle => self.download(By::Person, cx),
        }
    }

    /// Asks what quitting asks, and on yes starts the setup program (or Scoop). On no it stays [`Install::Ready`](super::Install::Ready):
    /// Install asks again without downloading again. A newer version found before the answer waits for the next
    /// look ([`Updater::takes_place`]).
    pub(super) fn go_ahead(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        let confirm = self.hooks.confirm_quit.clone();
        let asking = self.asking.upgrade().unwrap_or_else(|| {
            let asking = Rc::new(());
            self.asking = Rc::downgrade(&asking);
            asking
        });
        // After this update ends: a hook that has nothing to ask calls straight back into the model.
        cx.defer(move |cx| {
            confirm(
                cx,
                Box::new(move |cx| {
                    me.update(cx, |this, cx| {
                        if let Err(error) = this.launch(relaunch, cx) {
                            this.failed(error, false, cx);
                        }
                    })
                    .ok();
                    // Answered: from now on a newer version may take the offer's place.
                    drop(asking);
                }),
            );
        });
    }

    /// Saves, stops the tools (the setup program replaces rg, fd and the sizing workers' Glint.exe, which it can't
    /// while they run), checks the file once more and runs it, or hands over to Scoop; then quits. Anything that
    /// goes wrong leaves Glint running.
    ///
    /// # Errors
    ///
    /// When the install would run unattended and its installing mark can't be saved; nothing starts then.
    fn launch(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) -> Result<(), InstallError> {
        // The offer asked about keeps its place until the answer, so nothing is ready only after an earlier yes to it
        // (Install pressed twice), which started the install or said why it couldn't.
        let Some(Starter { version, start, file }) = self.starter(relaunch) else {
            return Ok(());
        };
        let before = match self.mark_installing(&version) {
            Ok(before) => before,
            Err(error) if relaunch.unattended() => return Err(error.into()),
            // The person asked for it and sees the setup program's progress and errors, and updates keep working
            // while the data folder can't be written.
            Err(error) => {
                glint_core::crash::note(format_args!("installing {version} as asked, without its mark: {error}"));
                self.marks.installing.clone()
            }
        };
        self.set_stage(Stage::Launching { file });
        cx.emit(UpdaterEvent::Installing { version });
        cx.notify();
        // Settings, the history and the rest are written now, before anything can end the process.
        persistence::save_now(cx);
        let app = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let stopping = glint_core::host::async_runtime::spawn(async move {
            use glint_core::host::Manager;
            match app.as_ref().and_then(Manager::try_state::<glint_core::AppState>) {
                Some(state) => glint_core::stop_tools(state).await,
                None => Ok(()),
            }
        });
        let launcher = self.launcher.clone();
        let quit = self.hooks.quit.clone();
        cx.spawn(async move |this, cx| {
            // The tools were told to stop either way. An install that fails on one still running is marked as tried.
            if let Err(error) = stopping.await.and_then(|stopped| stopped) {
                glint_core::crash::note(format_args!(
                    "couldn't wait for the tools to stop before installing: {error}"
                ));
            }
            let started = cx.background_spawn(async move { start(&*launcher) }).await;
            match started {
                Ok(()) => {
                    cx.update(|cx| quit(cx));
                }
                Err(error) => {
                    // Glint keeps running, and the notice says why. Without the model Glint is closing, and the
                    // installing mark left on disk keeps the next start from installing this version unattended.
                    this.update(cx, |this, cx| {
                        this.not_started(&error, before);
                        this.failed(error, false, cx);
                    })
                    .ok();
                }
            }
        })
        .detach();
        Ok(())
    }

    /// How the offered version installs as things stand: the checked setup program, checked once more because it
    /// has waited in a folder since, or Scoop's helper. None when it is ready for neither.
    fn starter(&self, relaunch: Relaunch) -> Option<Starter> {
        let offer = self.offer.as_ref()?;
        let version = offer.available.version.clone();
        let (start, file): (Start, _) = match (self.config.policy, &offer.stage) {
            (Policy::SelfUpdating, Stage::Ready(path)) => {
                let installer = offer.available.installer.clone()?;
                let (file, key, wanted) = (path.clone(), self.config.public_key.clone(), version.clone());
                let (path, parameters, dir) = (
                    path.clone(),
                    installer_parameters(relaunch, self.config.portable.as_deref()),
                    self.config.work_dir.clone(),
                );
                let start: Start = Box::new(move |launcher| {
                    if let Err(refused) = verify_file(&path, &installer.signature, &key, &wanted) {
                        // The next start checks a file left here again, and refuses it again.
                        for left in [remove(&path), forget_ready(&dir)] {
                            if let Err(error) = left {
                                note_left(&error);
                            }
                        }
                        return Err(InstallError::Refused(refused));
                    }
                    launcher.launch(&path, &parameters).map_err(InstallError::Launch)
                });
                (start, Some(file))
            }
            (Policy::Scoop, Stage::Idle) => {
                let job = self.scoop_job(&version, relaunch)?;
                let dir = self.config.work_dir.clone();
                let start: Start = Box::new(move |launcher| {
                    scoop::start(&dir, scoop::JOB, &job, launcher).map_err(InstallError::Helper)
                });
                (start, None)
            }
            _ => return None,
        };
        Some(Starter { version, start, file })
    }

    /// Marks `version` as installing, on disk before anything starts, and says what the mark was before.
    ///
    /// # Errors
    ///
    /// When the mark can't be saved. It stays as it was then, and `version` doesn't install unattended for the rest of
    /// this run.
    fn mark_installing(&mut self, version: &str) -> Result<Option<String>, MarkError> {
        let before = self.marks.installing.replace(version.to_string());
        match self.save_marks_now() {
            Ok(()) => Ok(before),
            Err(error) => {
                self.marks.installing = before;
                self.unmarked = Some(version.to_string());
                Err(error)
            }
        }
    }

    /// The install didn't start: the mark goes back to what it was (`before`), and the checked file waits again
    /// unless `error` says it was refused or is gone.
    fn not_started(&mut self, error: &InstallError, before: Option<String>) {
        if self.marks.installing != before {
            self.marks.installing = before;
            // Left on disk, the mark makes the next start wait for Restart now, which is the safe way to be wrong.
            if let Err(error) = self.save_marks_now() {
                glint_core::crash::note(format_args!("couldn't take back the installing mark: {error}"));
            }
        }
        if let Some(offer) = &mut self.offer
            && let Stage::Launching { file } = &mut offer.stage
        {
            let intact = matches!(
                error,
                InstallError::Launch(LaunchError::Denied | LaunchError::Failed(_))
            );
            offer.stage = file.take().filter(|_| intact).map_or(Stage::Idle, Stage::Ready);
        }
    }

    /// Whether `version` may install without anyone asking: not in a copy whose updates wait for Restart now, not one
    /// whose install didn't take before, nor one whose installing mark couldn't be saved.
    pub(super) fn unattended(&self, version: &str) -> bool {
        !self.config.waits_for_restart
            && self.failed_before.as_deref() != Some(version)
            && self.unmarked.as_deref() != Some(version)
    }

    /// Glint is quitting (from `on_app_quit`, before the process ends): a checked update installs now, silently,
    /// starting nothing after it, and a Scoop copy hands its update to Scoop. Only when updates install by
    /// themselves, never while Windows signs out or shuts down, and never while another Glint process runs this
    /// exe. True when it started, false when there was nothing to start.
    ///
    /// # Errors
    ///
    /// When the installing mark can't be saved, so nothing starts, or the setup program or Scoop's helper didn't start.
    pub(crate) fn install_on_quit(&mut self) -> Result<bool, InstallError> {
        if crate::platform::secondary::is_secondary()
            || !self.auto
            || self.launcher.session_ending()
            || self.launcher.others_running()
        {
            return Ok(false);
        }
        if !self
            .available()
            .is_some_and(|available| self.unattended(&available.version))
        {
            return Ok(false);
        }
        let Some(Starter { version, start, file }) = self.starter(Relaunch::No) else {
            return Ok(false);
        };
        let before = self.mark_installing(&version)?;
        self.set_stage(Stage::Launching { file });
        // Checked and started right here, as the app is going. The process ends once this returns, and a check left
        // to another thread could be cut off after the installing mark is saved, which leaves the update waiting for
        // the person at the next start.
        start(&*self.launcher)
            .map(|()| true)
            .inspect_err(|error| self.not_started(error, before))
    }

    /// After a start in the tray, while nobody has opened the window: a ready update installs now, silently, and
    /// Glint starts again in the tray (a Scoop copy's goes to Scoop), unless something is going on or another Glint
    /// process runs. Start-up settles first ([`SETTLE`]), and an update that can't install by then is told about.
    /// True when it is installing, or will be shortly, so the caller says nothing.
    pub(super) fn install_if_untouched(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.tray.untouched || !self.auto || crate::platform::secondary::is_secondary() {
            return false;
        }
        let ready = self.offer.as_ref().is_some_and(|offer| {
            self.unattended(&offer.available.version)
                && match (self.config.policy, &offer.stage) {
                    (Policy::SelfUpdating, Stage::Ready(_)) => true,
                    (Policy::Scoop, Stage::Idle) => self.config.scoop.is_some(),
                    _ => false,
                }
        });
        if !ready || (self.hooks.busy)(cx) || self.launcher.others_running() {
            return false;
        }
        let since_start = self.now().duration_since(self.started_at).unwrap_or_default();
        if since_start < SETTLE {
            if !self.tray.install_later {
                self.tray.install_later = true;
                let wait = SETTLE.saturating_sub(since_start);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update(cx, |this, cx| {
                        this.tray.install_later = false;
                        if !this.install_if_untouched(cx) {
                            this.announce(cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            return true;
        }
        match self.launch(Relaunch::Tray, cx) {
            Ok(()) => true,
            Err(error) => {
                // About says why it waits, and the crash log keeps it.
                glint_core::crash::note(format_args!("{error}"));
                self.install_error = Some(Arc::new(error));
                false
            }
        }
    }
}
