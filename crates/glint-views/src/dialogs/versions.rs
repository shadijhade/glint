//! Previous versions of a file or folder: Windows' shadow copies (restore points).
//!
//! [`Versions`] is the model, [`VersionsDialog`] the view and [`Source`] where the answers come from. The view turns
//! each [`VersionsEvent`] into a notification, and each [`Request`] goes to the callback [`open`] takes. A version's
//! file is opened from a copy in a temp folder.
//!
//! The list is short, one entry per shadow copy that differs, so it is a plain scrolling column.

use super::action_run::{CoreError, Fut, undo_action};
use crate::explorer::{MoveItem, UndoWhat, try_explorer};
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::{core_bridge, t, theme};
use glint_core::versions::{Restore, Restored, Version};
use glint_model::format::{format_full_date, format_size};
use glint_model::location::Location;
use glint_model::paths::{base_name, set_shadow_name};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Where the answers come from: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Source {
    /// Shadow copies that have the path (`previous_versions`).
    pub previous: Arc<dyn Fn(String) -> Fut<Vec<Version>, CoreError> + Send + Sync>,
    /// `restore(from, to, how)`: copies a version out; where it went.
    pub restore: Arc<dyn Fn(PathBuf, PathBuf, Restore) -> Fut<Restored, CoreError> + Send + Sync>,
    /// A version file copied to a temp folder, for its app to open: where the copy is.
    pub version_copy: Arc<dyn Fn(PathBuf) -> Fut<PathBuf, CoreError> + Send + Sync>,
    /// Opens a file as a double-click does.
    pub open_item: Arc<dyn Fn(PathBuf) -> Fut<(), CoreError> + Send + Sync>,
}

/// Why a version wasn't restored, under the notice's title "Couldn't restore it": for an old file that couldn't be
/// put back, only why, in Windows' words, as the title says the rest.
fn why_not_restored(error: glint_core::versions::Error) -> CoreError {
    match error {
        glint_core::versions::Error::Restore(why) => CoreError::failed(why),
        error => CoreError::failed(error),
    }
}

/// glint-core's functions, as a [`Source`]. The ones that need a window for shell dialogs use the main one;
/// without it (it never happens in the running app) they fail with [`CoreError::NoWindow`].
pub fn core_source(cx: &App) -> Source {
    let host = core_bridge::main_window(cx);
    let need = move || host.clone().ok_or(CoreError::NoWindow);
    let (h1, h2) = (need.clone(), need);
    Source {
        previous: Arc::new(|path| {
            Box::pin(async {
                glint_core::versions::previous_versions(path)
                    .await
                    .map_err(CoreError::failed)
            })
        }),
        restore: Arc::new(move |from, to, how| {
            let window = h1();
            Box::pin(async move {
                glint_core::versions::restore_version(window?, from, to, how)
                    .await
                    .map_err(why_not_restored)
            })
        }),
        version_copy: Arc::new(|path| {
            Box::pin(async {
                glint_core::versions::version_copy(path)
                    .await
                    .map(PathBuf::from)
                    .map_err(CoreError::failed)
            })
        }),
        open_item: Arc::new(move |path| {
            let window = h2();
            Box::pin(async move {
                glint_core::shell::open_item(window?, path)
                    .await
                    .map(drop)
                    .map_err(CoreError::failed)
            })
        }),
    }
}

/// "About" for a time found from the copy itself rather than told by VSS.
#[must_use]
pub fn when(v: &Version) -> SharedString {
    if v.created != 0 {
        let date = format_full_date(v.created);
        if v.exact {
            date.into()
        } else {
            format!("≈ {date}").into()
        }
    } else {
        t!("When isn't known")
    }
}

/// Where the list stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Loading,
    Failed(CoreError),
    Ready,
}

/// Said by the model; the view turns each into a notification. How a restore went is said by the dialog's
/// `restore`, which outlives the dialog.
#[derive(Clone, Debug)]
pub enum VersionsEvent {
    /// A busy toast: `Copying out “x”…`.
    Working(String),
    /// Something failed: `title` with the reason as description.
    Failed { title: String, reason: CoreError },
}

/// The versions of one path.
pub struct Versions {
    path: String,
    found: Vec<Version>,
    state: State,
    /// Bumped by every load; an older answer is dropped.
    generation: u64,
    source: Source,
}

impl EventEmitter<VersionsEvent> for Versions {}

impl Versions {
    /// A model for `path`, loading at once.
    pub fn new(path: String, source: Source, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            path,
            found: Vec::new(),
            state: State::Loading,
            generation: 0,
            source,
        };
        this.load(cx);
        this
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn versions(&self) -> &[Version] {
        &self.found
    }

    #[must_use]
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Reads the shadow copies, on core's runtime.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.state = State::Loading;
        cx.notify();
        let previous = (self.source.previous)(self.path.clone());
        let drive = self.path.get(..2).unwrap_or("").to_uppercase();
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(previous).await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(versions) => {
                        for v in &versions {
                            set_shadow_name(&v.root, &shadow_name(&drive, v.created, v.exact));
                        }
                        this.found = versions;
                        this.state = State::Ready;
                    }
                    Err(error) => {
                        this.found = Vec::new();
                        this.state = State::Failed(error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Copies a shadow copy's item out, beside what's there or in its place (see [`Restore`]), then reads the list
    /// again, as what's there may have changed either way. The task gives how it went, so that it can be said once
    /// the dialog has closed.
    pub fn restore(
        &mut self,
        version: &Version,
        how: Restore,
        cx: &mut Context<Self>,
    ) -> Task<Result<Restored, CoreError>> {
        let work = (self.source.restore)(PathBuf::from(&version.path), PathBuf::from(&self.path), how);
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(work).await;
            // Once the dialog has closed there is no list to read again.
            this.update(cx, Self::load).ok();
            result
        })
    }

    /// Opens a file version: a read-only copy in a temp folder, opened by its app.
    pub fn open_file(&mut self, version_path: &str, cx: &mut Context<Self>) {
        let name = base_name(version_path).to_string();
        let version_path = PathBuf::from(version_path);
        cx.emit(VersionsEvent::Working(
            t!("Copying out “{name}”…", name = name).to_string(),
        ));
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(async move {
                let copy = (source.version_copy)(version_path).await?;
                (source.open_item)(copy).await
            })
            .await;
            if let Err(reason) = result {
                this.update(cx, |_, cx| {
                    cx.emit(VersionsEvent::Failed {
                        title: t!("Couldn't open “{name}”", name = name).to_string(),
                        reason,
                    });
                })
                .ok();
            }
        })
        .detach();
    }

    /// Opens Windows' System Protection settings (the empty state's button).
    pub fn open_system_protection(&mut self, cx: &mut Context<Self>) {
        let work = (self.source.open_item)(system_protection(std::env::var_os("SystemRoot")));
        cx.spawn(async move |this, cx| {
            if let Err(reason) = core_bridge::call(work).await {
                this.update(cx, |_, cx| {
                    cx.emit(VersionsEvent::Failed {
                        title: t!("Couldn't open System Protection").to_string(),
                        reason,
                    });
                })
                .ok();
            }
        })
        .detach();
    }
}

/// Windows' System Protection settings, in the Windows folder `windows` (`SystemRoot`), or in `C:\Windows` when that
/// isn't set. A full path: a bare program name is looked for in the current folder first.
fn system_protection(windows: Option<OsString>) -> PathBuf {
    windows
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join(r"System32\SystemPropertiesProtection.exe")
}

/// What the shadow copy is called in tabs and crumbs: `C: on Oct 3, 2026 4:15:00 PM`.
fn shadow_name(drive: &str, created: i64, exact: bool) -> String {
    let drive = if drive.is_empty() {
        t!("Drive").to_string()
    } else {
        drive.to_string()
    };
    if created != 0 {
        let approx = if exact { "" } else { "≈ " };
        t!(
            "{drive} on {when}",
            drive = drive,
            when = format!("{approx}{}", format_full_date(created))
        )
        .to_string()
    } else {
        t!("{drive} (shadow copy)", drive = drive).to_string()
    }
}

/// Keeps how to take back a restore at `asked`, for Ctrl+Z: what it made goes, and what was there (`replaces`) comes
/// back. When that was deleted for good, nothing is kept, as it can't come back.
fn remember_restore(restored: &Restored, asked: &Path, replaces: bool, cx: &mut App) {
    if replaces && restored.recycled.is_none() {
        return;
    }
    let Some(explorer) = try_explorer(cx) else {
        return;
    };
    let was_there = restored.recycled.clone().and_then(|bin| MoveItem::back(asked, bin));
    let action = undo_action(vec![restored.at.clone()], was_there.into_iter().collect());
    explorer.update(cx, |explorer, cx| {
        explorer.remember_undo(UndoWhat::Restore(1), action, cx);
    });
}

/// Says how a restore went: where the version went, with Show to go to it, or why it wasn't restored.
fn say_restored(window: &mut Window, cx: &mut App, result: Result<Restored, CoreError>, request: OnRequest) {
    let restored = match result {
        Ok(restored) => restored,
        Err(reason) => {
            let said = Notification::error(SharedString::from(reason.to_string())).title(t!("Couldn't restore it"));
            window.push_notification(said, cx);
            return;
        }
    };
    let at = Location::from_path(restored.at.clone());
    let name = at.base_name().into_owned();
    let title = if restored.own_name {
        t!("Restored “{name}”", name = name)
    } else {
        t!("Restored a copy: “{name}”", name = name)
    };
    let said = if restored.recycled.is_some() {
        Notification::success(t!("What was there is in the Recycle Bin.")).title(title)
    } else {
        Notification::success(title)
    };
    let (folder, select) = (at.parent(), restored.at);
    let show = move |_: &mut Notification, _: &mut Window, _: &mut Context<Notification>| {
        let (request, folder, select) = (request.clone(), folder.clone(), select.clone());
        Button::new("versions-show")
            .label(t!("Show"))
            .on_click(move |_, window, cx| {
                let show = Request::Show {
                    folder: folder.clone(),
                    select: select.clone(),
                };
                request(show, window, cx);
            })
    };
    window.push_notification(said.action(show).hide_after(OFFER_FOR), cx);
}

/// Work the dialog hands to the explorer, which owns tabs, comparing and navigating.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A folder as it was (in a shadow copy, or made from a backup), in a new tab.
    OpenFolderInNewTab(Location),
    /// The folder now beside how it was.
    CompareFolders { now: Location, then: Location },
    /// What changed in a file since.
    CompareFiles { then: String, now: String },
    /// Show: go to the restored item and select it.
    Show { folder: Location, select: PathBuf },
}

type OnRequest = Rc<dyn Fn(Request, &mut Window, &mut App)>;

/// Previous versions of a file or folder, with Open, Compare, Restore a copy and Restore for each.
pub struct VersionsDialog {
    versions: Entity<Versions>,
    on_request: OnRequest,
    /// The row asking "Replace what's there now?" (a version's path).
    replacing: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl VersionsDialog {
    pub fn new(versions: Entity<Versions>, on_request: OnRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        super::refresh_on_f5(cx, |this, _, cx| {
            this.versions.update(cx, Versions::load);
        });
        let redraw = cx.observe(&versions, |_, _, cx| cx.notify());
        let events = cx.subscribe_in(
            &versions,
            window,
            |_, _, event: &VersionsEvent, window, cx| match event {
                VersionsEvent::Working(text) => {
                    window.push_notification(Notification::info(SharedString::from(text.clone())), cx);
                }
                VersionsEvent::Failed { title, reason } => window.push_notification(
                    Notification::error(SharedString::from(reason.to_string()))
                        .title(SharedString::from(title.clone())),
                    cx,
                ),
            },
        );
        Self {
            versions,
            on_request,
            replacing: None,
            _subscriptions: vec![redraw, events],
        }
    }

    fn name_of(path: &str) -> SharedString {
        let name = base_name(path);
        (if name.is_empty() { path } else { name }).to_string().into()
    }

    /// Restores `version` (see [`Restore`]) and says in the window how it went, also when the dialog has closed by
    /// then.
    fn restore(&mut self, version: &Version, how: Restore, window: &mut Window, cx: &mut Context<Self>) {
        let asked = PathBuf::from(self.versions.read(cx).path());
        let replaces = how == Restore::Replace && !version.gone;
        let restoring = self.versions.update(cx, |model, cx| model.restore(version, how, cx));
        let request = self.on_request.clone();
        window
            .spawn(cx, async move |cx| {
                let result = restoring.await;
                if let Ok(restored) = &result {
                    cx.update(|_, cx| remember_restore(restored, &asked, replaces, cx)).ok();
                }
                // A window that has closed has nowhere to say it.
                cx.update(|window, cx| say_restored(window, cx, result, request)).ok();
            })
            .detach();
    }

    /// The "Replace what's there now?" question with its two answers.
    fn replace_question(
        id: usize,
        t: &theme::Tokens,
        on_replace: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on_replace = Rc::new(on_replace);
        row()
            .id(("versions-ask", id))
            .role(Role::Group)
            .aria_label(t!("Replace what's there now? It goes to the Recycle Bin."))
            .test_support()
            .flex_none()
            .gap(space(1.5))
            .text_size(theme::size::XS)
            .child(
                div()
                    .text_color(t.muted_foreground)
                    .child(t!("Replace what's there now? It goes to the Recycle Bin.")),
            )
            .child(
                Button::new(("versions-replace", id))
                    .danger()
                    .xsmall()
                    .label(t!("Replace"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.replacing = None;
                        on_replace(this, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new(("versions-replace-cancel", id))
                    .ghost()
                    .xsmall()
                    .label(t!("Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.replacing = None;
                        cx.notify();
                    })),
            )
    }

    /// A ghost button with an icon and a label, for a row's four actions.
    fn action(id: (&'static str, usize), name: IconName, label: SharedString, tip: SharedString) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(name)
            .label(label)
            .tooltip(tip.clone())
            .accessibility_label(tip)
    }

    /// The four actions of a row: Open, Compare, Restore a copy and Restore.
    fn version_actions(&self, ix: usize, v: &Version, now: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.open_button(ix, v, cx);
        let compare = (!v.gone).then(|| self.compare_button(ix, v, now));
        let copy = Self::copy_button(ix, v, cx);
        let restore = (!v.dir).then(|| Self::restore_button(ix, v, cx));
        row()
            .flex_none()
            .gap(space(1.))
            .child(open)
            .children(compare)
            .child(copy)
            .children(restore)
    }

    /// Opens the folder in a new tab, or a read-only copy of the file.
    fn open_button(&self, ix: usize, v: &Version, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (path, request, dir) = (v.path.clone(), self.on_request.clone(), v.dir);
        Self::action(
            ("versions-open", ix),
            if v.dir {
                IconName::FolderOpen
            } else {
                IconName::ExternalLink
            },
            t!("Open"),
            if v.dir {
                t!("Open the folder as it was, in a new tab")
            } else {
                t!("Open a read-only copy of it")
            },
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if dir {
                // glint-core names a version as text.
                request(Request::OpenFolderInNewTab(Location::parse(&path)), window, cx);
            } else {
                this.versions.update(cx, |m, cx| m.open_file(&path, cx));
            }
        }))
    }

    /// Compares the version with what is there now.
    fn compare_button(&self, ix: usize, v: &Version, now: &str) -> impl IntoElement + use<> {
        let (path, now, request, dir) = (v.path.clone(), now.to_string(), self.on_request.clone(), v.dir);
        Self::action(
            ("versions-compare", ix),
            IconName::Columns2,
            t!("Compare"),
            if dir {
                t!("This folder now beside how it was, compared")
            } else {
                t!("What changed in it since")
            },
        )
        .on_click(move |_, window, cx| {
            window.close_dialog(cx);
            request(
                if dir {
                    // glint-core names a version as text.
                    Request::CompareFolders {
                        now: Location::parse(&now),
                        then: Location::parse(&path),
                    }
                } else {
                    Request::CompareFiles {
                        then: path.clone(),
                        now: now.clone(),
                    }
                },
                window,
                cx,
            );
        })
    }

    /// Copies the version out beside what is there now.
    fn copy_button(ix: usize, v: &Version, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let v = v.clone();
        Self::action(
            ("versions-copy", ix),
            IconName::Copy,
            t!("Restore a copy"),
            t!("Copy it out beside what's there now, under a new name"),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.restore(&v, Restore::Beside, window, cx)))
    }

    /// Puts the version back where it was, after asking when something is there now.
    fn restore_button(ix: usize, v: &Version, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let v = v.clone();
        Self::action(
            ("versions-restore", ix),
            IconName::ArchiveRestore,
            t!("Restore"),
            if v.gone {
                t!("Put it back where it was")
            } else {
                t!("Put it back in place of what's there now")
            },
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if v.gone {
                this.restore(&v, Restore::Replace, window, cx);
            } else {
                this.replacing = Some(v.path.clone());
                cx.notify();
            }
        }))
    }

    fn version_row(
        &self,
        ix: usize,
        v: &Version,
        now: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let when = when(v);
        let detail: SharedString = if v.dir {
            t!("The folder as it was")
        } else {
            t!(
                "{size} · modified {date}",
                size = format_size(v.size),
                date = format_full_date(v.modified)
            )
        };
        let replacing = self.replacing.as_deref() == Some(v.path.as_str());

        let actions = if replacing {
            let v = v.clone();
            Self::replace_question(
                ix,
                t,
                move |this, window, cx| this.restore(&v, Restore::Replace, window, cx),
                cx,
            )
            .into_any_element()
        } else {
            self.version_actions(ix, v, now, cx).into_any_element()
        };

        row_start()
            .id(("versions-row", ix))
            .role(Role::Group)
            .aria_label(format!("{when}. {detail}"))
            .test_support()
            .gap(space(3.))
            .px(space(3.))
            .py(space(2.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .bg(t.card.opacity(0.4))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .child(div().font_weight(FontWeight::MEDIUM).child(when))
                    .child(
                        align_row(1.5)
                            .max_w_full()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(div().min_w_0().truncate().child(detail))
                            .children(v.gone.then(|| {
                                div()
                                    .flex_none()
                                    .px(space(1.5))
                                    .py(space(0.5))
                                    .rounded(theme::size::RADIUS_SM)
                                    .bg(t.warning.opacity(0.15))
                                    .text_color(theme::Tone::Amber.bar_text(t.dark))
                                    .child(t!("gone now"))
                            })),
                    ),
            )
            .child(actions)
    }

    /// What stands in for the list: the spinner, the failure or the note that nothing is kept.
    fn status(
        state: &State,
        no_versions: bool,
        name: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let nothing = *state == State::Ready && no_versions;
        match state {
            State::Loading if no_versions => Some(
                col()
                    .id("versions-loading")
                    .role(Role::Status)
                    .aria_label(t!("Looking for earlier versions…"))
                    .test_support()
                    .items_center()
                    .py(space(14.))
                    .child(Spinner::new().color(t.primary))
                    .into_any_element(),
            ),
            State::Failed(error) => Some(
                div()
                    .id("versions-error")
                    .role(Role::Alert)
                    .aria_label(error.to_string())
                    .test_support()
                    .py(space(12.))
                    .px(space(6.))
                    .text_center()
                    .text_color(t.destructive)
                    .child(error.to_string())
                    .into_any_element(),
            ),
            _ if nothing => {
                let first = t!("No earlier version of “{name}” is kept on this PC.", name = name);
                Some(
                    col()
                        .id("versions-none")
                        .role(Role::Status)
                        .aria_label(first.clone())
                        .test_support()
                        .items_center()
                        .gap(space(3.))
                        .py(space(10.))
                        .px(space(8.))
                        .text_center()
                        .text_color(t.muted_foreground)
                        .child(isolate(first))
                        .child(div().text_size(theme::size::XS).child(t!(
                            "Windows keeps them when System Protection is on for the drive (its restore points) or a backup makes shadow copies; then a file's versions show here from the next one on."
                        )))
                        .child(
                            Button::new("versions-protection")
                                .outline()
                                .small()
                                .label(t!("System Protection…"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.versions.update(cx, Versions::open_system_protection);
                                })),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        }
    }
}

impl Render for VersionsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let model = self.versions.read(cx);
        let path = model.path().to_string();
        let versions = model.versions().to_vec();
        let state = model.state().clone();
        let name = Self::name_of(&path);
        let near = versions.iter().any(|v| !v.exact);

        let intro = div()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(t!(
                "As Windows' shadow copies kept it: restore points and backups. They're read-only; restoring copies out of them."
            ));
        let refresh = Button::new("versions-refresh")
            .ghost()
            .xsmall()
            .icon(IconName::RefreshCw)
            .loading(state == State::Loading && !versions.is_empty())
            .tooltip(t!("Refresh (F5)"))
            .accessibility_label(t!("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| this.versions.update(cx, Versions::load)));

        let status = Self::status(&state, versions.is_empty(), &name, &t, cx);

        let list = (!versions.is_empty()).then(|| {
            col()
                .id("versions-list")
                .role(Role::List)
                .aria_label(t!("Previous versions"))
                .test_support()
                .gap(space(1.))
                .children(
                    versions
                        .iter()
                        .enumerate()
                        .map(|(ix, v)| self.version_row(ix, v, &path, &t, cx)),
                )
        });

        col()
            .id("versions")
            .role(Role::Group)
            .aria_label(t!("Previous versions of “{name}”", name = name))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(align_row(3.).child(div().flex_1().min_w_0().child(intro)).child(refresh))
            .child(
                div()
                    .id("versions-scroll")
                    .min_h(rems(12.))
                    .max_h(rems(28.))
                    .overflow_y_scrollbar()
                    .child(col().children(status).children(list)),
            )
            .children(near.then(|| {
                div()
                    .pt(space(2.))
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "Times marked ≈ are when the copy last changed, close to when it was taken. With instant search on, Windows says exactly."
                    ))
            }))
    }
}

/// Opens Previous versions of `path` (a file or folder on one of this PC's drives) in `window`. `on_request`
/// does what the explorer owns: tabs, comparing and going to a restored item (see [`Request`]).
pub fn open(
    window: &mut Window,
    cx: &mut App,
    path: String,
    on_request: impl Fn(Request, &mut Window, &mut App) + 'static,
) {
    let source = core_source(cx);
    open_with(window, cx, path, source, on_request);
}

/// [`open`] with a given [`Source`] (tests pass fakes). Nothing opens for an empty path.
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    path: String,
    source: Source,
    on_request: impl Fn(Request, &mut Window, &mut App) + 'static,
) {
    if path.is_empty() {
        return;
    }
    let title = t!("Previous versions of “{name}”", name = VersionsDialog::name_of(&path));
    let model = cx.new(|cx| Versions::new(path, source, cx));
    let on_request: OnRequest = Rc::new(on_request);
    let view = cx.new(|cx| VersionsDialog::new(model, on_request, window, cx));
    super::show(window, cx, title, px(768.), view);
}

#[cfg(test)]
mod restore_words {
    use super::*;

    /// The notice's title already says the version wasn't restored: its body says only why.
    #[test]
    fn a_failed_restore_says_why_without_saying_again_what_failed() {
        let denied = std::io::Error::from_raw_os_error(5);
        let windows = denied.to_string();
        let said = why_not_restored(glint_core::versions::Error::Restore(denied));
        assert_eq!(said, CoreError::Failed(windows));
        let other = why_not_restored(glint_core::versions::Error::NoName);
        assert_eq!(other, CoreError::failed(glint_core::versions::Error::NoName));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::testing::{self, has, notices, role_of, settle, window};
    use async_channel::Receiver;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;
    use std::sync::Mutex;

    const FILE: &str = "C:\\Docs\\report.docx";
    /// Where the file is that a version was restored over.
    const IN_BIN: &str = "C:\\bin\\R1.docx";

    fn version(n: u32, dir: bool, exact: bool, gone: bool) -> Version {
        Version {
            path: format!("\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy{n}\\Docs\\report.docx"),
            root: format!("\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy{n}\\"),
            created: 1_700_000_000_000 + i64::from(n) * 86_400_000,
            exact,
            dir,
            size: 2048,
            modified: 1_699_000_000_000,
            gone,
        }
    }

    #[derive(Default)]
    struct Calls {
        restores: Vec<(PathBuf, PathBuf, Restore)>,
        opened: Vec<PathBuf>,
        copies: Vec<PathBuf>,
        /// How many times the list was read.
        lists: usize,
    }

    struct Fake {
        source: Source,
        calls: Arc<Mutex<Calls>>,
    }

    fn fake(versions: Result<Vec<Version>, CoreError>, restore_fails: bool) -> Fake {
        held(versions, restore_fails, None)
    }

    /// [`fake`], whose restores end only once `release` has an answer, when one is given.
    fn held(versions: Result<Vec<Version>, CoreError>, restore_fails: bool, release: Option<Receiver<()>>) -> Fake {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let (c0, c1, c2, c3) = (calls.clone(), calls.clone(), calls.clone(), calls.clone());
        let source = Source {
            previous: Arc::new(move |_| {
                c0.lock().unwrap().lists += 1;
                let answer = versions.clone();
                Box::pin(async move { answer })
            }),
            restore: Arc::new(move |from, to, how| {
                c1.lock().unwrap().restores.push((from, to.clone(), how));
                let release = release.clone();
                Box::pin(async move {
                    if let Some(release) = release {
                        release.recv().await.map_err(CoreError::failed)?;
                    }
                    match how {
                        _ if restore_fails => Err(CoreError::failed("Access is denied")),
                        Restore::Replace => Ok(Restored {
                            at: to,
                            own_name: true,
                            recycled: Some(PathBuf::from(IN_BIN)),
                        }),
                        Restore::Beside => Ok(Restored {
                            at: PathBuf::from("C:\\Docs\\report (2).docx"),
                            own_name: false,
                            recycled: None,
                        }),
                    }
                })
            }),
            version_copy: Arc::new(move |path| {
                c2.lock().unwrap().copies.push(path);
                Box::pin(async { Ok(PathBuf::from("C:\\Temp\\report.docx")) })
            }),
            open_item: Arc::new(move |path| {
                c3.lock().unwrap().opened.push(path);
                Box::pin(async { Ok(()) })
            }),
        };
        Fake { source, calls }
    }

    fn open_fake(visual: &mut VisualTestContext, path: &str, source: Source) -> Rc<RefCell<Vec<Request>>> {
        let requests = Rc::new(RefCell::new(Vec::new()));
        let log = requests.clone();
        let path = path.to_string();
        visual.update(|window, cx| open_with(window, cx, path, source, move |r, _, _| log.borrow_mut().push(r)));
        requests
    }

    fn click(cx: &mut VisualTestContext, id: (&'static str, usize)) {
        testing::click(cx, id);
    }

    fn row_label(v: &Version) -> String {
        let detail = if v.dir {
            "The folder as it was".to_string()
        } else {
            format!("{} · modified {}", format_size(v.size), format_full_date(v.modified))
        };
        format!("{}. {}", when(v), detail)
    }

    #[test]
    fn words_and_dates() {
        let _guard = testing::lock();
        let exact = version(1, false, true, false);
        let near = version(1, false, false, false);
        assert_eq!(when(&exact), format_full_date(exact.created));
        assert_eq!(when(&near), format!("≈ {}", format_full_date(near.created)));
        assert_eq!(when(&Version { created: 0, ..near }), "When isn't known");
        assert_eq!(shadow_name("C:", 0, true), "C: (shadow copy)");
        assert!(shadow_name("C:", 1_700_000_000_000, false).starts_with("C: on ≈ "));
    }

    #[gpui_kit::test]
    fn lists_versions_with_labelled_rows(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let (a, b, c) = (
            version(1, false, true, false),
            version(2, false, false, false),
            version(3, false, true, true),
        );
        let fake = fake(Ok(vec![a.clone(), b.clone(), c.clone()]), false);
        open_fake(&mut visual, FILE, fake.source);
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx));
            window.render_frame(cx);
            assert!(!window.find_all_by_role(Role::Dialog).is_empty());
        });
        settle(&mut visual, "the rows", |cx| has(cx, &row_label(&c)));
        assert_eq!(role_of(&mut visual, &row_label(&a)), Some(Role::Group));
        assert_eq!(role_of(&mut visual, &row_label(&b)), Some(Role::Group));
        // The shadow copies were named for tabs and crumbs.
        assert!(glint_model::paths::shadow_name(&a.path).starts_with("C: on "));
    }

    #[gpui_kit::test]
    fn restoring_over_a_file_asks_first_and_a_copy_does_not(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let v = version(1, false, true, false);
        let fake = fake(Ok(vec![v.clone()]), false);
        let calls = fake.calls.clone();
        open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));

        // Restore asks; Cancel puts the buttons back and restores nothing.
        click(&mut visual, ("versions-restore", 0));
        assert_eq!(
            role_of(&mut visual, "Replace what's there now? It goes to the Recycle Bin."),
            Some(Role::Group)
        );
        assert_eq!(calls.lock().unwrap().restores, Vec::new());
        click(&mut visual, ("versions-replace-cancel", 0));
        assert!(!has(
            &mut visual,
            "Replace what's there now? It goes to the Recycle Bin."
        ));
        assert_eq!(calls.lock().unwrap().restores, Vec::new());

        // Replace restores in place.
        click(&mut visual, ("versions-restore", 0));
        click(&mut visual, ("versions-replace", 0));
        settle(&mut visual, "the restore", |_| {
            calls.lock().unwrap().restores.len() == 1
        });
        assert_eq!(
            calls.lock().unwrap().restores[0],
            (PathBuf::from(&v.path), PathBuf::from(FILE), Restore::Replace)
        );

        // A copy goes beside it without asking.
        settle(&mut visual, "the row again", |cx| has(cx, &row_label(&v)));
        click(&mut visual, ("versions-copy", 0));
        settle(&mut visual, "the copy", |_| calls.lock().unwrap().restores.len() == 2);
        assert_eq!(calls.lock().unwrap().restores[1].2, Restore::Beside);
    }

    /// Ctrl+Z takes a restored copy away, and brings back what a version replaced.
    #[gpui_kit::test]
    fn a_restore_is_taken_back_with_ctrl_z(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let disk = FakeDisk::new();
        disk.folder("C:\\", Vec::new());
        disk.folder(
            "C:\\Docs",
            vec![
                file("C:\\Docs", "report.docx", 1, 1),
                file("C:\\Docs", "report (2).docx", 1, 1),
            ],
        );
        disk.folder("C:\\bin", vec![file("C:\\bin", "R1.docx", 1, 1)]);
        visual.update(|_, cx| explorer::init_with(cx, disk.source()));
        let undo = |visual: &mut VisualTestContext| {
            let explorer = visual.update(|_, cx| explorer::explorer(cx));
            settle(visual, "the step", |cx| {
                cx.update(|_, cx| explorer.read(cx).next_undo().is_some())
            });
            assert_eq!(
                visual.update(|_, cx| explorer.read(cx).next_undo().map(|(_, what)| what.clone())),
                Some(UndoWhat::Restore(1))
            );
            visual.update(|_, cx| explorer.update(cx, |e, cx| e.undo(None, cx)).detach());
            settle(visual, "the undo", |cx| {
                cx.update(|_, cx| explorer.read(cx).next_undo().is_none() && explorer.read(cx).next_redo().is_some())
            });
        };

        let v = version(1, false, true, false);
        open_fake(&mut visual, FILE, fake(Ok(vec![v.clone()]), false).source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        click(&mut visual, ("versions-copy", 0));
        undo(&mut visual);
        assert_eq!(disk.names("C:\\Docs"), ["report.docx"]);

        click(&mut visual, ("versions-restore", 0));
        click(&mut visual, ("versions-replace", 0));
        undo(&mut visual);
        assert_eq!(disk.names("C:\\Docs"), ["report.docx"]);
        assert!(!disk.exists(IN_BIN), "what was replaced came out of the bin");
    }

    #[gpui_kit::test]
    fn a_file_that_is_gone_is_put_back_without_asking(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let v = version(1, false, true, true);
        let fake = fake(Ok(vec![v.clone()]), true);
        let calls = fake.calls.clone();
        open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        assert_eq!(role_of(&mut visual, "Put it back where it was"), Some(Role::Button));
        click(&mut visual, ("versions-restore", 0));
        settle(&mut visual, "the restore", |_| {
            calls.lock().unwrap().restores.len() == 1
        });
        assert_eq!(calls.lock().unwrap().restores[0].2, Restore::Replace);
        // There is no Compare for what is gone.
        assert!(!has(&mut visual, "What changed in it since"));
    }

    #[gpui_kit::test]
    fn open_and_compare_go_to_the_right_place(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let (file, folder) = (version(1, false, true, false), version(2, true, true, false));
        let fake = fake(Ok(vec![file.clone(), folder.clone()]), false);
        let calls = fake.calls.clone();
        let requests = open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the rows", |cx| has(cx, &row_label(&folder)));

        // A file opens as a read-only copy, done here; a folder opens in a new tab, done by the explorer.
        click(&mut visual, ("versions-open", 0));
        settle(&mut visual, "the copy being opened", |_| {
            calls.lock().unwrap().opened == [PathBuf::from("C:\\Temp\\report.docx")]
        });
        assert_eq!(calls.lock().unwrap().copies, vec![PathBuf::from(&file.path)]);
        click(&mut visual, ("versions-open", 1));
        assert_eq!(
            *requests.borrow(),
            vec![Request::OpenFolderInNewTab(Location::parse(&folder.path))]
        );

        // Compare closes the dialog and hands over.
        click(&mut visual, ("versions-compare", 1));
        assert_eq!(
            requests.borrow().last(),
            Some(&Request::CompareFolders {
                now: Location::parse(FILE),
                then: Location::parse(&folder.path)
            })
        );
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn nothing_kept_says_so_and_offers_system_protection(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = fake(Ok(vec![]), false);
        let calls = fake.calls.clone();
        open_fake(&mut visual, FILE, fake.source);
        let label = "No earlier version of “report.docx” is kept on this PC.";
        settle(&mut visual, "the empty state", |cx| has(cx, label));
        assert_eq!(role_of(&mut visual, label), Some(Role::Status));
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("versions-protection", cx);
        });
        settle(&mut visual, "the settings app", |_| {
            !calls.lock().unwrap().opened.is_empty()
        });
        assert_eq!(
            calls.lock().unwrap().opened,
            [system_protection(std::env::var_os("SystemRoot"))]
        );
    }

    #[test]
    fn system_protection_is_opened_from_the_windows_folder() {
        assert_eq!(
            system_protection(Some("D:\\Win".into())),
            PathBuf::from("D:\\Win\\System32\\SystemPropertiesProtection.exe")
        );
        assert_eq!(
            system_protection(None),
            PathBuf::from("C:\\Windows\\System32\\SystemPropertiesProtection.exe")
        );
    }

    #[gpui_kit::test]
    fn an_error_is_announced_and_refresh_reads_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let reason = "Previous versions are for what's on this PC's drives";
        let fake = fake(Err(CoreError::failed(reason)), false);
        let calls = fake.calls.clone();
        open_fake(&mut visual, "\\\\server\\share\\a.txt", fake.source);
        settle(&mut visual, "the error", |cx| has(cx, reason));
        assert_eq!(role_of(&mut visual, reason), Some(Role::Alert));
        assert_eq!(calls.lock().unwrap().lists, 1);
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("versions-refresh", cx);
        });
        settle(&mut visual, "the list read again", |_| calls.lock().unwrap().lists == 2);
        settle(&mut visual, "the error again", |cx| has(cx, reason));
    }

    /// A restore that ends once the dialog has closed is still said, with Show going to where the version went.
    #[gpui_kit::test]
    fn a_restore_that_ends_after_the_dialog_closed_is_still_said(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let v = version(1, false, true, false);
        let (release, held_until) = async_channel::bounded(1);
        let fake = held(Ok(vec![v.clone()]), false, Some(held_until));
        let calls = fake.calls.clone();
        let requests = open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        click(&mut visual, ("versions-copy", 0));
        settle(&mut visual, "the restore", |_| {
            calls.lock().unwrap().restores.len() == 1
        });
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));

        release.try_send(()).unwrap();
        settle(&mut visual, "the notice", |cx| has(cx, "Show"));
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("versions-show", cx);
        });
        assert_eq!(
            *requests.borrow(),
            vec![Request::Show {
                folder: Location::parse("C:\\Docs"),
                select: PathBuf::from("C:\\Docs\\report (2).docx"),
            }]
        );
    }

    /// A failed restore is said and the list read again, as what's there may have changed; once the dialog has
    /// closed, it is still said.
    #[gpui_kit::test]
    fn a_failed_restore_is_said_and_the_list_read_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let v = version(1, false, true, false);
        let fake = fake(Ok(vec![v.clone()]), true);
        let calls = fake.calls.clone();
        open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        let before = notices(&mut visual);
        click(&mut visual, ("versions-copy", 0));
        settle(&mut visual, "the list read again", |_| calls.lock().unwrap().lists == 2);
        settle(&mut visual, "the notice", |cx| notices(cx) == before + 1);
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();

        let (release, held_until) = async_channel::bounded(1);
        let fake = held(Ok(vec![v.clone()]), true, Some(held_until));
        let calls = fake.calls.clone();
        open_fake(&mut visual, FILE, fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        click(&mut visual, ("versions-copy", 0));
        settle(&mut visual, "the restore", |_| {
            calls.lock().unwrap().restores.len() == 1
        });
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();
        let before = notices(&mut visual);
        release.try_send(()).unwrap();
        settle(&mut visual, "the notice once closed", |cx| notices(cx) == before + 1);
    }

    #[gpui_kit::test]
    fn escape_closes_it_and_an_empty_path_opens_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        open_fake(&mut visual, "", fake(Ok(vec![]), false).source);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        open_fake(&mut visual, FILE, fake(Ok(vec![]), false).source);
        visual.run_until_parked();
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx));
            assert!(window.focused(cx).is_some());
            window.render_frame(cx);
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn arabic_names_and_the_mirrored_layout_render_without_trouble(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(true);
        let v = version(1, false, true, false);
        let fake = fake(Ok(vec![v.clone()]), false);
        open_fake(&mut visual, "C:\\مستندات\\تقرير.docx", fake.source);
        settle(&mut visual, "the row", |cx| has(cx, &row_label(&v)));
        assert_eq!(role_of(&mut visual, &row_label(&v)), Some(Role::Group));
        testing::set_rtl(false);
    }
}
