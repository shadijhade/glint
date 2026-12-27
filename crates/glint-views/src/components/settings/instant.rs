//! Settings → Instant search: turning the NTFS index service on and off, and how it is doing.
//!
//! The service runs elevated, so turning it on or off makes Windows ask for administrator approval; that
//! prompt belongs to the main window (core takes it as the owner). A declined prompt says nothing. Turning on
//! fails with [`IndexError::Cancelled`] for one, and turning off with [`CallError::Cancelled`].
//!
//! Turning it on or off runs as the views' one turn ([`IndexModel::turn_with`]), so that no other view starts one
//! meanwhile and every view shows how it went. The card reads the service again whenever the shared model changes,
//! which asks while a drive is being read.
//!
//! A portable copy only shows how an installed Glint's service does ([`can_change`]).

use super::backend::{Backend, IndexInfo, IndexState, Volume};
use super::widgets::{self, bad, good};
use crate::components::status_bar::index::{IndexError, IndexModel, shared_model};
use crate::core_bridge::CallError;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::index::{ONLY_ASKS, VolumeSource, VolumeState, can_change};
use glint_model::format::{format_duration, format_size, plural};
use glint_model::num::usize_from_u64;
use std::sync::Arc;

/// The Instant search card.
pub struct InstantSearch {
    backend: Arc<dyn Backend>,
    info: Option<IndexInfo>,
    /// Counts the status questions, so an older answer can't replace a newer one.
    asking: u64,
    /// A turn on or off from this card is under way (a spinner shows and the buttons wait).
    working: bool,
    /// The Microsoft Store's copy: uninstalling it runs nothing of Glint's.
    store: bool,
    /// The views' shared model of instant search, through which every turn on or off runs.
    index: Entity<IndexModel>,
    _index_changed: Subscription,
}

impl InstantSearch {
    /// Reads the service's state at once, and again whenever the views' shared model of it changes.
    pub fn new(backend: Arc<dyn Backend>, store: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let index = shared_model(cx);
        let index_changed = cx.observe_in(&index, window, |this, _, window, cx| this.refresh(window, cx));
        let mut this = Self {
            backend,
            info: None,
            asking: 0,
            working: false,
            store,
            index,
            _index_changed: index_changed,
        };
        this.refresh(window, cx);
        this
    }

    /// The last answer.
    #[must_use]
    pub fn info(&self) -> Option<&IndexInfo> {
        self.info.as_ref()
    }

    /// Whether a turn on or off is under way, from this card or another view.
    #[must_use]
    pub fn working(&self, cx: &App) -> bool {
        self.working || self.index.read(cx).turning()
    }

    /// Asks the service how it does. A failed question keeps the last answer, and an answer to an older question is
    /// dropped.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking += 1;
        let asking = self.asking;
        let asked = self.backend.index_status();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update(cx, |this, cx| {
                if this.asking != asking {
                    return;
                }
                if let Ok(info) = answer {
                    this.info = Some(info);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Turns instant search on, starts it, or updates its service. Nothing starts while a turn is under way, from
    /// this card or another view.
    pub fn turn_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let updating = self.info.as_ref().is_some_and(IndexInfo::outdated);
        let backend = self.backend.clone();
        let Some(asked) = self
            .index
            .update(cx, |index, cx| index.turn_with(|| backend.index_enable(), cx))
        else {
            return;
        };
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                match answer {
                    Ok(info) => {
                        let version = info.app_version.clone();
                        this.info = Some(info);
                        if updating {
                            good(
                                window,
                                cx,
                                t!("Instant search is updated"),
                                Some(t!("Its service now runs version {version}.", version = version)),
                            );
                        } else {
                            good(
                                window,
                                cx,
                                t!("Instant search is on"),
                                Some(t!("Each drive is searched with the index as soon as it has been read.")),
                            );
                        }
                        this.refresh(window, cx);
                    }
                    Err(IndexError::Cancelled) => {}
                    Err(reason) => bad(
                        window,
                        cx,
                        if updating {
                            t!("Couldn't update instant search")
                        } else {
                            t!("Couldn't turn on instant search")
                        },
                        reason.to_string(),
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Stops and removes the service and its index files. Nothing starts while a turn is under way, from this card
    /// or another view.
    pub fn turn_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let backend = self.backend.clone();
        let Some(asked) = self
            .index
            .update(cx, |index, cx| index.turn_with(|| backend.index_disable(), cx))
        else {
            return;
        };
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                match answer {
                    Ok(info) => {
                        this.info = Some(info);
                        good(
                            window,
                            cx,
                            t!("Instant search is off"),
                            Some(t!("The service and its index files were removed.")),
                        );
                    }
                    Err(CallError::Cancelled) => {}
                    Err(CallError::Failed(reason)) => bad(window, cx, t!("Couldn't turn off instant search"), reason),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// One drive in a few words.
#[must_use]
pub fn describe_volume(v: &Volume) -> SharedString {
    match v.state {
        VolumeState::Scanning if v.progress_total != 0 => {
            // Done in 128 bits: the product of two 64-bit counts doesn't fit in 64.
            let percent = u128::from(v.progress) * 100 / u128::from(v.progress_total);
            t!("{volume} reading {percent}%…", volume = v.drive, percent = percent)
        }
        VolumeState::Scanning => t!("{volume} reading…", volume = v.drive),
        VolumeState::Error => match &v.error {
            Some(error) => t!("{volume} unavailable ({error})", volume = v.drive, error = error),
            None => t!("{volume} unavailable", volume = v.drive),
        },
        VolumeState::Ready | VolumeState::Unknown => t!(
            "{volume} {items}",
            volume = v.drive,
            items = plural(usize_from_u64(v.files.saturating_add(v.folders)), "item")
        ),
    }
}

/// What the tooltip lists: each drive's memory and how its index was built.
fn details(volumes: &[Volume]) -> String {
    volumes
        .iter()
        .map(|v| {
            if v.state == VolumeState::Ready {
                let source = if v.source == VolumeSource::Scan {
                    t!("the MFT")
                } else {
                    t!("its snapshot")
                };
                t!(
                    "{volume} {memory} in memory, built from {source} in {time}",
                    volume = v.drive,
                    memory = format_size(v.memory),
                    source = source,
                    time = format_duration(v.build_ms)
                )
                .to_string()
            } else {
                format!("{} {}", v.drive, v.error.clone().unwrap_or_else(|| v.state.to_string()))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the row says under its title, by the state of the index.
pub(super) fn state_hint(state: IndexState, volumes: &[Volume], info: Option<&IndexInfo>) -> SharedString {
    match state {
        IndexState::On if volumes.is_empty() => t!("Starting…"),
        IndexState::On => i18n::join(&volumes.iter().map(describe_volume).collect::<Vec<_>>(), Separator::Dot).into(),
        IndexState::Stopped if !can_change() => {
            t!("Installed, but the service isn't running. An installed Glint can start it again.")
        }
        IndexState::Stopped => t!("Installed, but the service isn't running. Turning it on starts it again."),
        IndexState::NoAccess if !can_change() => {
            t!("Another account on this PC turned it on. An installed Glint can allow yours too.")
        }
        IndexState::NoAccess => t!("Another account on this PC turned it on. Allow yours too to use it."),
        IndexState::Untrusted => match info.and_then(|i| i.error.clone()) {
            Some(error) => error.into(),
            None => t!("Something else is using the service's name, so it isn't trusted."),
        },
        IndexState::Off => t!(
            "Searches whole drives by name in milliseconds, and shows every folder's size as it opens, like Everything and WizTree."
        ),
    }
}

/// The row's title: On, with a word when the service can be updated, or what the setting is.
fn state_title(state: IndexState, outdated: bool) -> SharedString {
    if state == IndexState::On {
        if outdated {
            t!("On · an update for the service is ready")
        } else {
            t!("On")
        }
    } else {
        t!("Index file names and folder sizes")
    }
}

/// The label of the button that turns the service on, starts it or updates it.
fn enable_label(state: IndexState) -> SharedString {
    match state {
        IndexState::On => t!("Update"),
        IndexState::Stopped => t!("Start"),
        IndexState::NoAccess => t!("Allow me"),
        IndexState::Untrusted | IndexState::Off => t!("Turn on"),
    }
}

impl InstantSearch {
    /// What turning it on does, and what removes it. A portable copy says when it uses an installed Glint's service.
    pub(super) fn explanation(&self) -> String {
        if !can_change() {
            return i18n::translate(ONLY_ASKS).to_string();
        }
        let mut text = t!(
            "Turning it on asks for administrator approval once: a small Windows service reads your NTFS drives' file tables, follows their change journals, and answers only your account and administrators. Like Everything, it knows the name, size and date of every file on those drives, including files your account can't open. Turning it off removes the service and its index files."
        )
        .to_string();
        if self.store {
            text.push(' ');
            text.push_str(&t!(
                "Uninstalling Glint from the Microsoft Store removes it too, within the hour, unless another copy of Glint here uses it."
            ));
        }
        if glint_core::portable::is_portable() {
            text.push(' ');
            text.push_str(&t!(
                "The service is installed in Windows, not in Glint's folder. It removes itself a few hours after that folder is deleted, or after a week without Glint when the folder is on a USB stick or a network drive."
            ));
        }
        text
    }
}

impl Render for InstantSearch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let info = self.info.clone();
        let state = info.as_ref().map_or(IndexState::Off, |i| i.state);
        let volumes = info.as_ref().map(|i| i.volumes.clone()).unwrap_or_default();
        let can_change = can_change();
        let outdated = can_change && info.as_ref().is_some_and(IndexInfo::outdated);
        let hint = state_hint(state, &volumes, info.as_ref());
        let title = state_title(state, outdated);
        let enable_label = enable_label(state);
        let details_text = details(&volumes);
        let working = self.working(cx);
        let note = self.explanation();
        col()
            .id("settings-instant-search-body")
            .child(
                row_start()
                    .id("settings-instant-search-state")
                    .role(Role::Group)
                    .aria_label(title.clone())
                    .aria_description(hint.clone())
                    .test_support()
                    .justify_between()
                    .gap(space(6.))
                    .px(space(4.))
                    .py(space(3.))
                    .child(
                        row_start()
                            .flex_1()
                            .min_w_0()
                            .items_start()
                            .gap(space(3.))
                            .child(
                                icon(IconName::Zap)
                                    .size_4()
                                    .mt(space(0.5))
                                    .flex_none()
                                    .text_color(if state == IndexState::On {
                                        t.primary
                                    } else {
                                        t.muted_foreground
                                    }),
                            )
                            .child(
                                col()
                                    .id("settings-instant-search-text")
                                    .min_w_0()
                                    .align_start()
                                    .when(!details_text.is_empty(), |this| {
                                        let tip: SharedString = details_text.clone().into();
                                        this.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                                    })
                                    .child(div().text_size(theme::size::SM).text_start().child(title))
                                    .child(
                                        div()
                                            .mt(space(0.5))
                                            .text_size(theme::size::XS)
                                            .text_start()
                                            .text_color(t.muted_foreground)
                                            .child(hint),
                                    ),
                            ),
                    )
                    .child(
                        row_start()
                            .flex_none()
                            .gap(space(1.5))
                            .when(working, |this| {
                                this.child(div().size_4().text_color(t.muted_foreground).child(Spinner::new()))
                            })
                            .when(can_change && (state != IndexState::On || outdated), |this| {
                                this.child(
                                    widgets::primary_button("instant-on", enable_label, Some(IconName::ShieldCheck))
                                        .disabled(working)
                                        .tooltip(if outdated {
                                            t!("The service updates itself when it can; otherwise Windows asks for administrator approval")
                                        } else {
                                            t!("Windows asks for administrator approval")
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| this.turn_on(window, cx))),
                                )
                            })
                            .when(can_change && matches!(state, IndexState::On | IndexState::Stopped), |this| {
                                this.child(
                                    widgets::button("instant-off", t!("Turn off"), None)
                                        .disabled(working)
                                        .tooltip(t!("Windows asks for administrator approval"))
                                        .on_click(cx.listener(|this, _, window, cx| this.turn_off(window, cx))),
                                )
                            }),
                    ),
            )
            .child(div().mx(space(4.)).h(px(1.)).bg(t.border))
            .child(widgets::note(note, &t))
    }
}

#[cfg(test)]
mod tests {
    use super::super::backend::{Fetch, Fut, RemoveToolError, ToolInfo};
    use super::super::tests::{Fake, lock as locked};
    use super::*;
    use crate::platform::pickers::PickerError;
    use crate::testing::{self, Host};
    use glint_core::host::async_runtime::JoinError;
    use glint_core::{openers, verbs};
    use glint_win::window::Hwnd;
    use gpui_kit::TestAppContext;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// The fake backend, with each index status answer held until the test lets it go, in the order asked.
    struct Held {
        inner: Fake,
        releases: Mutex<VecDeque<async_channel::Sender<()>>>,
        answers: Mutex<VecDeque<IndexInfo>>,
    }

    impl Held {
        fn new(answers: [IndexInfo; 2]) -> Self {
            Held {
                inner: Fake::new(),
                releases: Mutex::new(VecDeque::new()),
                answers: Mutex::new(answers.into_iter().collect()),
            }
        }
    }

    impl Backend for Held {
        fn index_status(&self) -> Fut<IndexInfo, IndexError> {
            let (release, released) = async_channel::bounded(1);
            locked(&self.releases).push_back(release);
            let answer = locked(&self.answers).pop_front().expect("an answer for each question");
            Box::pin(async move {
                // A release the test dropped answers all the same.
                released.recv().await.ok();
                Ok(answer)
            })
        }

        fn index_enable(&self) -> Fut<IndexInfo, IndexError> {
            self.inner.index_enable()
        }

        fn index_disable(&self) -> Fut<IndexInfo, CallError> {
            self.inner.index_disable()
        }

        fn tools_status(&self) -> Fut<Vec<ToolInfo>, JoinError> {
            self.inner.tools_status()
        }

        fn tool_install(&self, id: String, progress: async_channel::Sender<Fetch>) -> Fut<(), CallError> {
            self.inner.tool_install(id, progress)
        }

        fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError> {
            self.inner.tool_remove(id)
        }

        fn cancel_install(&self, id: String) {
            self.inner.cancel_install(id);
        }

        fn openers(&self) -> Fut<Vec<openers::Opener>, JoinError> {
            self.inner.openers()
        }

        fn explorer_integration(&self) -> Fut<verbs::Integration, JoinError> {
            self.inner.explorer_integration()
        }

        fn set_explorer_integration(
            &self,
            menu: bool,
            by_default: bool,
            win_e: Option<bool>,
        ) -> Fut<verbs::Integration, verbs::Error> {
            self.inner.set_explorer_integration(menu, by_default, win_e)
        }

        fn diagnostics(&self) -> Fut<String, JoinError> {
            self.inner.diagnostics()
        }

        fn pick_folder(
            &self,
            title: String,
            start: Option<String>,
            owner: Option<Hwnd>,
        ) -> Fut<Option<String>, PickerError> {
            self.inner.pick_folder(title, start, owner)
        }

        fn pick_settings_file(&self, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
            self.inner.pick_settings_file(owner)
        }

        fn save_settings_file(&self, file_name: String, owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
            self.inner.save_settings_file(file_name, owner)
        }
    }

    fn info(state: IndexState) -> IndexInfo {
        IndexInfo {
            state,
            version: None,
            app_version: "0.10.0".into(),
            volumes: Vec::new(),
            error: None,
        }
    }

    /// An answer to an older question can't replace the answer to a newer one.
    #[gpui_kit::test]
    fn an_older_status_answer_does_not_replace_a_newer_one(cx: &mut TestAppContext) {
        use crate::components::status_bar::index::{self, Index};
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
        // The shared model never answers, so only the card's own questions reach the held backend.
        let never = || -> index::Fut { Box::pin(std::future::pending::<Result<Index, IndexError>>()) };
        visual.update(|_, cx| {
            index::init_with(
                cx,
                index::Source {
                    status: Arc::new(never),
                    enable: Arc::new(never),
                },
            );
        });
        let held = Arc::new(Held::new([info(IndexState::Off), info(IndexState::On)]));
        let backend: Arc<dyn Backend> = held.clone();
        let instant = visual.update(|window, cx| cx.new(|cx| InstantSearch::new(backend, false, window, cx)));
        // A second question while the first is unanswered.
        visual.update(|window, cx| instant.update(cx, |instant, cx| instant.refresh(window, cx)));
        // The newer answer comes first, the older one after it.
        locked(&held.releases)[1].try_send(()).unwrap();
        visual.run_until_parked();
        locked(&held.releases)[0].try_send(()).unwrap();
        visual.run_until_parked();
        assert_eq!(
            instant.read_with(&visual, |instant, _| instant.info().map(|info| info.state)),
            Some(IndexState::On),
            "the older answer is dropped"
        );
    }
}
