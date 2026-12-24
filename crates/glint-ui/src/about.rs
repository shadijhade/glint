//! Settings → About: Glint's name and version, updates, the shortcuts sheet, diagnostics, the settings' folder and file, and
//! Reset.
//!
//! **Updates** are `crate::updater`'s model: the row shows "Check for updates" with how the last check went (and
//! when it was), or the newer version with What's new and its button: Install (a percent while it downloads),
//! Restart now once it has come in by itself, Update for a copy Scoop installed. Below it, Install updates
//! automatically (the setting the model follows). It reads the shared model lazily, so a Settings opened before
//! the model exists (tests) draws the check and waits.

use crate::components::settings::transfer::Transfer;
use crate::components::settings::widgets::{self, bad, good};
use crate::components::settings::{AboutSlot, Backend};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{actions, clipboard, explorer, persistence, state, t, theme};
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::{Image, ImageFormat};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::i18n::{self, Separator};
use crate::updater::{self, Available, Install, Policy, Status, Updater, Waits};
use std::time::SystemTime;

/// Glint's page, for the GitHub button (`REPO_URL`).
pub(crate) const REPO_URL: &str = "https://github.com/shadijhade/glint";

/// Puts this card in Settings, through its [`AboutSlot`].
pub(crate) fn init(cx: &mut App) {
    cx.set_global(AboutSlot(|backend, store, cx| {
        cx.new(|cx| About::new(backend, store, cx)).into()
    }));
}

/// The About card.
pub(crate) struct About {
    backend: Arc<dyn Backend>,
    transfer: Entity<Transfer>,
    version: SharedString,
    /// The Microsoft Store's copy: the Store keeps it up to date, so there is nothing to check.
    store: bool,
    /// The update model, once the app has made one.
    updater: Option<Entity<Updater>>,
    /// Redraws this card when the update model changes.
    watching: Keep<Subscription>,
}

impl About {
    /// The card; `store` is whether this is the Microsoft Store's copy.
    pub(crate) fn new(backend: Arc<dyn Backend>, store: bool, cx: &mut Context<Self>) -> Self {
        let transfer = cx.new(|_| Transfer::new(backend.clone()));
        // Only the updater feature changes it.
        let mut about = Self {
            backend,
            transfer,
            version: env!("CARGO_PKG_VERSION").into(),
            store,
            updater: None,
            watching: Keep::default(),
        };
        about.attach_updater(cx);
        about
    }

    /// Starts watching the shared update model, once it exists.
    fn attach_updater(&mut self, cx: &mut Context<Self>) {
        if self.updater.is_some() {
            return;
        }
        if let Some(updater) = updater::try_shared(cx) {
            self.watching.hold(cx.observe(&updater, |_, _, cx| cx.notify()));
            self.updater = Some(updater);
        }
    }

    /// The settings file's row, for tests to drive.
    #[cfg(test)]
    pub(crate) fn transfer(&self) -> &Entity<Transfer> {
        &self.transfer
    }

    /// Copies versions, tools and instant search's state for a bug report.
    fn copy_diagnostics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.backend.diagnostics();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |_, window, cx| match answer {
                Ok(text) => match clipboard::copy_text(cx, text) {
                    Ok(()) => good(
                        window,
                        cx,
                        t!("Diagnostics copied"),
                        Some(t!("Paste them into your bug report.")),
                    ),
                    Err(clipboard::NotCopied) => {
                        window.push_notification(clipboard::not_copied(t!("Couldn't copy diagnostics")), cx);
                    }
                },
                Err(error) => bad(window, cx, t!("Couldn't copy diagnostics"), error.to_string()),
            })
            .ok();
        })
        .detach();
    }

    /// Closes Settings, which "sits above everything", and shows the shortcuts sheet.
    fn show_shortcuts(window: &mut Window, cx: &mut App) {
        crate::dialogs::hand_over(Box::new(actions::ShowShortcuts), window, cx);
    }
}

/// The title, the sentence under it and the button's label for a newer version, by where the install stands and what
/// the update waits for once it is in (`waits`).
fn install_words(
    available: &Available,
    policy: Policy,
    install: &Install,
    quiet: bool,
    waits: Option<Waits>,
) -> (SharedString, SharedString, SharedString) {
    let version = available.version.clone();
    let is_out = t!("Version {version} is available", version = version.clone());
    let installable = available.installer.is_some() && policy == Policy::SelfUpdating;
    let restarts = t!("Installing it restarts the app");
    let downloading = match install.percent() {
        Some(percent) => t!("Downloading {percent}%", percent = percent),
        None => t!("Downloading…"),
    };
    match install {
        _ if policy == Policy::Scoop => (
            is_out,
            t!("Glint updates through Scoop, then starts again"),
            if *install == Install::Launching {
                t!("Updating…")
            } else {
                t!("Update")
            },
        ),
        Install::Ready if installable => (
            t!("Version {version} is ready to install", version = version.clone()),
            match waits {
                Some(Waits::Quit) => t!("It installs when you quit Glint, or restart now"),
                Some(Waits::Retry) => t!("It didn't install last time. Restart now to try again"),
                Some(Waits::Restart) | None => t!("Restart Glint to install it"),
            },
            t!("Restart now"),
        ),
        Install::Downloading { .. } if quiet => (
            t!("Version {version} is coming in", version = version.clone()),
            if waits == Some(Waits::Quit) {
                t!("It installs when you quit Glint")
            } else {
                restarts
            },
            downloading,
        ),
        Install::Downloading { .. } => (is_out, restarts, downloading),
        Install::Verifying => (is_out, restarts, t!("Checking…")),
        Install::Launching => (is_out, restarts, t!("Installing…")),
        _ if installable => (is_out, restarts, t!("Install")),
        _ if glint_core::portable::is_portable() => (
            is_out,
            t!("Get Glint-portable.zip, quit Glint, and unpack the zip over Glint's folder"),
            t!("Download"),
        ),
        _ => (is_out, t!("Download the installer from GitHub"), t!("Download")),
    }
}

/// The row of the check for updates, with how the last check went.
fn check_row(status: &Status, checked: Option<SystemTime>, model: Entity<Updater>, t: &theme::Tokens) -> AnyElement {
    let hint: Option<SharedString> = match status {
        Status::Idle | Status::Store | Status::Off => None,
        Status::Checking => Some(t!("Checking…")),
        Status::Latest => Some(match checked {
            Some(checked) => i18n::join(
                &[t!("You have the latest version"), checked_ago(checked)],
                Separator::Dot,
            )
            .into(),
            None => t!("You have the latest version"),
        }),
        Status::Failed(error) if error.looks_offline() => Some(t!("Couldn't reach GitHub to check. Are you online?")),
        Status::Failed(error) => Some(t!("Couldn't check: {reason}", reason = error.message())),
    };
    let checking = matches!(status, Status::Checking);
    widgets::setting_row(
        t!("Updates"),
        hint,
        vec![
            widgets::button("about-update", t!("Check for updates"), Some(IconName::RefreshCw))
                .loading(checking)
                .disabled(checking)
                .on_click(move |_, _, cx| model.update(cx, |updater, cx| updater.check(true, cx)))
                .into_any_element(),
        ],
        t,
    )
}

impl About {
    /// The updates row: what the update model knows, with its buttons.
    fn update_row(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let hint_only = |hint: SharedString| widgets::setting_row(t!("Updates"), Some(hint), Vec::new(), t);
        let Some(model) = self.updater.clone() else {
            // No model yet (a window made without the app's start-up): drawn, and waiting.
            if self.store {
                return hint_only(t!("The Microsoft Store keeps Glint up to date"));
            }
            return widgets::setting_row(
                t!("Updates"),
                None,
                vec![
                    widgets::button("about-update", t!("Check for updates"), Some(IconName::RefreshCw))
                        .disabled(true)
                        .into_any_element(),
                ],
                t,
            );
        };
        #[expect(
            clippy::redundant_closure_for_method_calls,
            reason = "`InstallError::message` can't be named here, as the error's type is private to the updater"
        )]
        let (policy, status, install, available, error, quiet, checked, waits) = {
            let model = model.read(cx);
            (
                model.policy(),
                model.status().clone(),
                model.install_state(),
                model.available().cloned(),
                model.install_error().map(|error| error.message()),
                model.fetching_quietly(),
                model.last_checked(),
                model.waits(),
            )
        };
        if self.store || policy == Policy::Store {
            return hint_only(t!("The Microsoft Store keeps Glint up to date"));
        }
        if policy == Policy::Off {
            return hint_only(t!("Updates are off in a debug build"));
        }
        if let Some(available) = available {
            let (title, base, label) = install_words(&available, policy, &install, quiet, waits);
            // A failed install is said plainly; otherwise the notes, when the release has words for them.
            let hint: SharedString = match &error {
                Some(reason) => t!("Couldn't install: {reason}", reason = reason.clone()),
                None => with_notes(base, available.notes.as_deref().and_then(updater::notes_text)),
            };
            let working = install.working();
            let url = available.url.clone();
            let install_model = model.clone();
            return widgets::setting_row(
                title,
                Some(hint),
                vec![
                    widgets::quiet_button("about-whats-new", t!("What's new"))
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .into_any_element(),
                    widgets::primary_button("about-install", label, Some(IconName::Sparkles))
                        .loading(working)
                        .disabled(working)
                        .on_click(move |_, _, cx| install_model.update(cx, Updater::install))
                        .into_any_element(),
                ],
                t,
            );
        }
        check_row(&status, checked, model, t)
    }

    /// Install updates automatically, for the copies that install them (the setup program's, Scoop's).
    fn auto_row(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Before the model exists (a window made without the app's start-up) the setting shows as it is.
        let policy = self.updater.as_ref().map(|model| model.read(cx).policy());
        if self.store || policy.is_some_and(|policy| !policy.installs()) {
            return None;
        }
        let hint = if policy == Some(Policy::Scoop) {
            t!("Scoop updates Glint when you quit it, or when it starts with Windows")
        } else {
            t!(
                "New versions download in the background and install when you quit Glint, or when it starts with Windows"
            )
        };
        Some(
            widgets::switch_row(
                "auto-update",
                t!("Install updates automatically"),
                Some(hint),
                state::settings(cx).app.auto_update,
                false,
                |on, _, cx| state::update(cx, |settings| settings.app.auto_update = on),
                t,
            )
            .into_any_element(),
        )
    }
}

/// "checked just now", "checked 5 min ago": when the last look was, by the clock.
fn checked_ago(checked: SystemTime) -> SharedString {
    let seconds = checked.elapsed().map_or(0, |ago| ago.as_secs());
    match seconds {
        0..60 => t!("checked just now"),
        60..3600 => t!("checked {minutes} min ago", minutes = seconds / 60),
        3600..86_400 => t!("checked {hours} h ago", hours = seconds / 3600),
        _ => t!("checked {days} d ago", days = seconds / 86_400),
    }
}

/// Glint's logo (src/assets/logo.svg, drawn at 128 px, which GPUI rasterizes at twice that: it is shown at under 50,
/// and the full 1024 would hold 4 MB).
const LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="back" x1="0" y1="168" x2="0" y2="832" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#f4a62a"/>
      <stop offset="1" stop-color="#e07f06"/>
    </linearGradient>
    <linearGradient id="front" x1="0" y1="344" x2="0" y2="856" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#ffd966"/>
      <stop offset="1" stop-color="#ffb526"/>
    </linearGradient>
    <linearGradient id="spark" x1="584" y1="76" x2="944" y2="476" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#ff8fd0"/>
      <stop offset="0.55" stop-color="#ec4899"/>
      <stop offset="1" stop-color="#c026d3"/>
    </linearGradient>
  </defs>
  <!-- Folder: the back with its tab, then the front panel, as in Windows 11's folder icons. -->
  <path d="M176 168 H366 C398 168 420 180 440 202 L486 252 H848 Q928 252 928 332 V776 Q928 856 848 856 H176 Q96 856 96 776 V248 Q96 168 176 168 Z" fill="url(#back)"/>
  <rect x="96" y="344" width="832" height="512" rx="80" fill="url(#front)"/>
  <rect x="96" y="344" width="832" height="10" rx="5" fill="#fff1b8" opacity="0.9"/>
  <!-- The glint: a four-point sparkle on the corner, and a small one beside it. -->
  <path d="M764 76 C790 215 839 264 976 290 C839 316 790 365 764 504 C738 365 689 316 552 290 C689 264 738 215 764 76 Z" fill="url(#spark)"/>
  <path d="M764 214 C773 263 791 281 840 290 C791 299 773 317 764 366 C755 317 737 299 688 290 C737 281 755 263 764 214 Z" fill="#ffffff" opacity="0.35"/>
  <path d="M586 92 C592 124.5 603.5 136 636 142 C603.5 148 592 159.5 586 192 C580 159.5 568.5 148 536 142 C568.5 136 580 124.5 586 92 Z" fill="#ff8fd0"/>
</svg>"##;

/// The logo as a picture GPUI draws; made once per process, since it never changes.
fn logo() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, LOGO_SVG.as_bytes().to_vec())))
        .clone()
}

impl About {
    /// The logo, the name and version, and the GitHub button.
    fn identity_row(&self, t: &theme::Tokens, pink: Hsla) -> AnyElement {
        row_start()
            .gap(space(3.))
            .px(space(4.))
            .py(space(4.))
            .child(
                div()
                    .id("about-logo")
                    .role(Role::Image)
                    .aria_label(t!("Glint"))
                    .size(space(11.))
                    .flex_none()
                    .child(img(logo()).size_full()),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t!("Glint")))
                    .child(
                        row_start()
                            .gap(space(1.))
                            .flex_wrap()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("Version {version} ·", version = self.version))
                            .child(t!("Made with"))
                            .child(icon(IconName::Heart).size_3().text_color(pink))
                            .child(t!("by Shadi Saadi")),
                    )
                    .child(
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!("Powered by ripgrep, fd, pdu and an NTFS index")),
                    ),
            )
            .child(
                widgets::button("about-github", t!("GitHub"), Some(IconName::ExternalLink))
                    .on_click(|_, _, cx| cx.open_url(REPO_URL)),
            )
            .into_any_element()
    }

    /// The row that opens the shortcuts sheet.
    fn shortcuts_row(t: &theme::Tokens) -> AnyElement {
        widgets::setting_row(
            t!("Keyboard shortcuts"),
            Some(t!("Every one on a sheet: F1 or Ctrl+/ anywhere")),
            vec![
                widgets::button("about-shortcuts", t!("Show"), Some(IconName::Keyboard))
                    .on_click(|_, window, cx| Self::show_shortcuts(window, cx))
                    .into_any_element(),
            ],
            t,
        )
        .into_any_element()
    }

    /// The row that copies the diagnostics.
    fn diagnostics_row(t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        widgets::setting_row(
            t!("Diagnostics"),
            Some(t!(
                "Versions, tools and instant search's state, to paste into a bug report"
            )),
            vec![
                widgets::button("about-diagnostics", t!("Copy"), Some(IconName::ClipboardCopy))
                    .accessibility_label(t!("Copy diagnostics"))
                    .on_click(cx.listener(|this, _, window, cx| this.copy_diagnostics(window, cx)))
                    .into_any_element(),
            ],
            t,
        )
        .into_any_element()
    }

    /// The row that says where Glint keeps its settings, and opens the folder. A portable copy keeps everything there.
    /// None when Windows doesn't say where, and in the Microsoft Store's copy, whose folder is one that only it can see.
    fn folder_row(t: &theme::Tokens, cx: &App) -> Option<AnyElement> {
        if glint_core::packaged() {
            return None;
        }
        let folder = glint_core::host::PathResolver.app_data_dir().ok()?;
        let read_only = persistence::unsaved(cx).contains(&persistence::Unsaved::ReadOnly);
        let note = if read_only {
            Some(t!("Changes won't be saved"))
        } else if glint_core::portable::is_portable() {
            Some(t!(
                "A portable Glint keeps everything here. To back it up or take it along, copy the folder Glint is in"
            ))
        } else if glint_core::portable::mark_ignored() {
            Some(t!(
                "The .portable file beside Glint doesn't count, as an installer looks after this copy. The portable one is Glint-portable.zip, on GitHub"
            ))
        } else {
            None
        };
        // The path has a line of its own: it reads left to right in every language.
        let path = into_text(folder.clone());
        let hint = match note {
            Some(note) => format!("{path}\n{note}").into(),
            None => path.into(),
        };
        // Where nothing can be written the folder may never have been made, so the one it would be in is opened.
        let shown = glint_core::portable::folder()
            .filter(|_| read_only)
            .map_or(folder, Path::to_path_buf);
        let open = widgets::button("about-folder", t!("Open"), Some(IconName::FolderOpen))
            .accessibility_label(t!("Open the settings folder"))
            .on_click(move |_, window, cx| Self::open_folder(&shown, window, cx));
        Some(widgets::setting_row(
            t!("Settings folder"),
            Some(hint),
            vec![open.into_any_element()],
            t,
        ))
    }

    /// Closes Settings, and shows `folder` in a tab of its own.
    fn open_folder(folder: &Path, window: &mut Window, cx: &mut App) {
        window.close_dialog(cx);
        if let Some(tabs) = explorer::try_explorer(cx) {
            let folder = Location::from_path(folder);
            tabs.update(cx, |tabs, cx| tabs.new_tab(Some(folder), cx));
        }
    }

    /// Puts every setting back to its default, and says so with an Undo.
    fn reset(window: &mut Window, cx: &mut App) {
        let mut first = persistence::first_settings();
        // More searches than are kept by default stay only while the limit is as high as it was.
        let searches = persistence::app(cx).map_or(0, |app| app.history.len());
        if u32::try_from(searches).unwrap_or(u32::MAX) > first.max_history_items {
            first.max_history_items = first.max_history_items.max(state::settings(cx).max_history_items);
        }
        crate::components::settings::change_with_undo(
            "settings-undo-reset",
            t!("Settings reset"),
            |settings| settings,
            first,
            persistence::settings_taken_back,
            window,
            cx,
        );
    }

    /// The row that puts every setting back to its default.
    fn reset_row(t: &theme::Tokens) -> AnyElement {
        widgets::setting_row(
            t!("Reset settings"),
            Some(t!("Puts everything in Settings back to its default")),
            vec![
                widgets::button("about-reset", t!("Reset"), Some(IconName::RotateCcw))
                    .on_click(|_, window, cx| {
                        crate::dialogs::confirm(
                            window,
                            cx,
                            t!("Reset settings"),
                            // For translators: “Labels” are the colored ones that files can carry. The last sentence is
                            // about File Explorer's right-click menu, folders and Win+E.
                            t!(
                                "Reset all settings to their defaults? Themes, labels, right-click commands and lists you made go too. Your search history and what File Explorer opens in Glint stay."
                            ),
                            t!("Reset"),
                            crate::dialogs::Question::Plain,
                            Self::reset,
                        );
                    })
                    .into_any_element(),
            ],
            t,
        )
        .into_any_element()
    }
}

impl Render for About {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.attach_updater(cx);
        let t = theme::tokens(cx).clone();
        let pink = theme::Tailwind::Pink500.hsla();
        let mut rows: Vec<AnyElement> = Vec::new();
        rows.push(self.identity_row(&t, pink));
        rows.push(self.update_row(&t, cx));
        rows.extend(self.auto_row(&t, cx));
        rows.push(Self::shortcuts_row(&t));
        rows.push(Self::diagnostics_row(&t, cx));
        rows.extend(Self::folder_row(&t, cx));
        rows.push(self.transfer.clone().into_any_element());
        rows.push(Self::reset_row(&t));
        widgets::section("about", t!("About"), None, rows, &t)
    }
}

/// What installing a version does, then the release's notes when it has words for them, joined as the language
/// joins facts on one line.
fn with_notes(base: SharedString, notes: Option<&str>) -> SharedString {
    match notes {
        Some(notes) => i18n::join(&[base.as_ref(), notes], Separator::Dot).into(),
        None => base,
    }
}

#[cfg(test)]
mod tests;
