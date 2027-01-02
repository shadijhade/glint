//! Settings' tests: headless windows, a fake backend (so nothing touches the real service, registry or
//! dialogs), what is drawn, what clicks and keys do to `state::settings`, and the Arabic interface.
//!
//! Built for glint-ui's tests too (`test-support`), so the About card's tests and the accessibility sweep open
//! Settings over the same fake backend.

use super::backend::{self, Backend, Fut, IndexInfo, IndexState, Origin, RemoveToolError, ToolInfo, Volume};
use super::{Page, SettingsView, open_with};
#[cfg(test)]
use super::{QUICK_SHORTCUT_PRESETS, handed_to_main};
use crate::components::status_bar::index::IndexError;
use crate::core_bridge::CallError;
#[cfg(test)]
use crate::kit::prelude::{Role, ScrollDelta, ScrollEvent, WindowExt, point};
use crate::persistence;
use crate::platform::pickers::PickerError;
use crate::state;
#[cfg(test)]
pub(super) use crate::testing::type_into;
use crate::testing::{self, Host};
use glint_core::host::async_runtime::JoinError;
use glint_core::index::{VolumeSource, VolumeState};
use glint_core::themes::OfferError;
use glint_core::{everything, openers, verbs};
#[cfg(test)]
use glint_model::entries::FoldersAt;
use glint_model::store::{AppState, Backdrop};
#[cfg(test)]
use glint_model::store::{Theme, ThemeMemory, ViewMode};
use glint_model::style::{Listed, ThemeFile, ThemeFileError};
use glint_win::fonts::Family;
use glint_win::window::Hwnd;
#[cfg(test)]
use gpui_kit::test::ElementSnapshot;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString, TestAppContext, VisualTestContext, px};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
#[cfg(test)]
use std::time::Duration;

pub(super) fn ready<T: Send + 'static, E: Send + 'static>(value: Result<T, E>) -> Fut<T, E> {
    Box::pin(async move { value })
}

/// What answers the app in the place of glint-core.
struct StandsIn(Arc<dyn Backend>);

impl Global for StandsIn {}

/// Has `fake` answer all that the app itself asks for from here on.
pub fn stand_in(cx: &mut App, fake: &Arc<Fake>) {
    cx.set_global(StandsIn(fake.clone()));
}

/// What was told to [`stand_in`].
pub(super) fn stands_in(cx: &App) -> Option<Arc<dyn Backend>> {
    cx.try_global::<StandsIn>().map(|stands_in| stands_in.0.clone())
}

pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A backend with canned answers that remembers what it was asked.
pub struct Fake {
    pub calls: Mutex<Vec<String>>,
    pub index: Mutex<IndexInfo>,
    pub tools: Mutex<Vec<ToolInfo>>,
    /// The next answers of the pickers, in order (`None` is "cancelled").
    pub picks: Mutex<VecDeque<Option<String>>>,
    /// How the next picker fails, before any answer in `picks` is taken.
    pub fail_pick: Mutex<Option<PickerError>>,
    pub integration_available: bool,
    pub fail_next: Mutex<Option<IndexError>>,
    /// The community's themes; none of them is a list that couldn't be read.
    pub community: Mutex<Option<Vec<Listed>>>,
    /// Those that were there the last time.
    pub kept_themes: Mutex<Vec<Listed>>,
    /// What the themes are whose drawings the list left out, by their files. Any other can't be had.
    pub whole_themes: Mutex<Vec<(String, ThemeFile)>>,
    /// Whether they can only be downloaded, and not be looked at before that.
    pub hides_whole_themes: Mutex<bool>,
    /// They can be looked at only once the sender of this is gone.
    pub holds_whole_themes: Mutex<Option<async_channel::Receiver<()>>>,
    /// What becomes of the themes that are sent, one after another. Any after those is taken, as number 7.
    pub offers: Mutex<VecDeque<Result<u64, OfferError>>>,
    /// The texts and the keys of those that were sent.
    pub offered: Mutex<Vec<(String, String)>>,
    /// How turning instant search off fails next.
    pub fail_disable: Mutex<Option<CallError>>,
    /// How the Everything on the PC does.
    pub everything: Mutex<fn() -> everything::Info>,
}

impl Fake {
    #[must_use]
    #[expect(clippy::new_without_default, reason = "tests make the fake with new")]
    pub fn new() -> Self {
        Fake {
            calls: Mutex::new(Vec::new()),
            index: Mutex::new(IndexInfo {
                state: IndexState::Off,
                version: None,
                app_version: "0.10.0".into(),
                volumes: Vec::new(),
                error: None,
            }),
            tools: Mutex::new(vec![
                tool("rg", "ripgrep", Some(Origin::Bundled)),
                tool("jaq", "jaq", None),
                tool("7zip", "7-Zip", None),
            ]),
            picks: Mutex::new(VecDeque::new()),
            fail_pick: Mutex::new(None),
            integration_available: true,
            fail_next: Mutex::new(None),
            community: Mutex::new(None),
            kept_themes: Mutex::new(Vec::new()),
            whole_themes: Mutex::new(Vec::new()),
            hides_whole_themes: Mutex::new(false),
            holds_whole_themes: Mutex::new(None),
            offers: Mutex::new(VecDeque::new()),
            offered: Mutex::new(Vec::new()),
            fail_disable: Mutex::new(None),
            everything: Mutex::new(everything::Info::default),
        }
    }

    fn said(&self, what: impl Into<String>) {
        lock(&self.calls).push(what.into());
    }

    pub fn calls(&self) -> Vec<String> {
        lock(&self.calls).clone()
    }

    fn pick(&self, what: &str) -> Fut<Option<String>, PickerError> {
        self.said(what);
        if let Some(error) = lock(&self.fail_pick).take() {
            return ready(Err(error));
        }
        ready(Ok(lock(&self.picks).pop_front().flatten()))
    }

    /// The theme in `file` with all its drawings.
    fn whole(&self, file: &str) -> Option<ThemeFile> {
        let whole = lock(&self.whole_themes);
        let whole = whole.iter().find(|(whole, _)| whole == file);
        whole.map(|(_, theme)| theme.clone())
    }

    fn failure(&self) -> Option<IndexError> {
        lock(&self.fail_next).take()
    }
}

pub(crate) fn tool(id: &str, name: &str, origin: Option<Origin>) -> ToolInfo {
    ToolInfo {
        id: id.into(),
        name: name.into(),
        used_for: "Searching inside files",
        source: "release".into(),
        origin,
        lacks: None,
        path: origin.map(|_| format!("C:\\tools\\{id}.exe")),
        version: origin.map(|_| "1.0.0".into()),
        pinned: Some("1.0.0".into()),
        update: None,
        removable: origin == Some(Origin::Downloaded),
    }
}

impl Backend for Fake {
    fn index_status(&self) -> Fut<IndexInfo, IndexError> {
        ready(Ok(lock(&self.index).clone()))
    }

    fn index_enable(&self) -> Fut<IndexInfo, IndexError> {
        self.said("index_enable");
        if let Some(reason) = self.failure() {
            return ready(Err(reason));
        }
        let mut index = lock(&self.index);
        index.state = IndexState::On;
        index.version = Some(index.app_version.clone());
        index.volumes = vec![Volume {
            drive: "C:".into(),
            state: VolumeState::Ready,
            files: 900,
            folders: 100,
            memory: 5 << 20,
            source: VolumeSource::Scan,
            build_ms: 1234.0,
            ..Default::default()
        }];
        ready(Ok(index.clone()))
    }

    fn index_disable(&self) -> Fut<IndexInfo, CallError> {
        self.said("index_disable");
        let failure = lock(&self.fail_disable).take();
        if let Some(error) = failure {
            return ready(Err(error));
        }
        let mut index = lock(&self.index);
        index.state = IndexState::Off;
        index.volumes.clear();
        ready(Ok(index.clone()))
    }

    fn everything_status(&self) -> Fut<everything::Info, JoinError> {
        ready(Ok(lock(&self.everything)()))
    }

    fn tools_status(&self) -> Fut<Vec<ToolInfo>, JoinError> {
        ready(Ok(lock(&self.tools).clone()))
    }

    /// Four that Windows comes with, in no order.
    fn fonts(&self, _: String) -> Fut<Vec<Family>, backend::FontsError> {
        let family = |name: &str, monospaced| Family {
            name: name.into(),
            title: name.into(),
            monospaced,
        };
        ready(Ok(vec![
            family("Georgia", false),
            family("Consolas", true),
            family("Arial", false),
            family("Courier New", true),
        ]))
    }

    fn tool_install(&self, id: String, progress: async_channel::Sender<backend::Fetch>) -> Fut<(), CallError> {
        self.said(format!("tool_install {id}"));
        progress
            .try_send(backend::Fetch {
                stage: "Downloading".into(),
                done: 1,
                total: 2,
            })
            .ok();
        for tool in lock(&self.tools).iter_mut().filter(|t| t.id == id) {
            tool.origin = Some(Origin::Downloaded);
            tool.removable = true;
        }
        ready(Ok(()))
    }

    fn tool_remove(&self, id: String) -> Fut<(), RemoveToolError> {
        self.said(format!("tool_remove {id}"));
        ready(Ok(()))
    }

    fn cancel_install(&self, id: String) {
        self.said(format!("cancel_install {id}"));
    }

    fn openers(&self) -> Fut<Vec<openers::Opener>, JoinError> {
        ready(Ok(vec![
            openers::Opener {
                id: "vscode",
                name: "VS Code",
                terminal: false,
                path: "C:\\Code.exe".into(),
            },
            openers::Opener {
                id: "wt",
                name: "Windows Terminal",
                terminal: true,
                path: "C:\\wt.exe".into(),
            },
        ]))
    }

    fn explorer_integration(&self) -> Fut<verbs::Integration, JoinError> {
        ready(Ok(verbs::Integration {
            available: self.integration_available,
            ..Default::default()
        }))
    }

    fn set_explorer_integration(&self, on: verbs::Entries) -> Fut<verbs::Integration, verbs::Error> {
        let all = [
            (on.menu, "menu"),
            (on.by_default, "default"),
            (on.open, "open"),
            (on.win_e, "win+e"),
        ];
        let names: Vec<&str> = all.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
        self.said(format!("set_explorer_integration [{}]", names.join(" ")));
        ready(Ok(verbs::Integration {
            available: true,
            store: false,
            on,
        }))
    }

    fn diagnostics(&self) -> Fut<String, JoinError> {
        ready(Ok("Glint 0.10.0\nrg 14".into()))
    }

    fn pick_folder(
        &self,
        title: String,
        start: Option<String>,
        _owner: Option<Hwnd>,
    ) -> Fut<Option<String>, PickerError> {
        let start = start.map(|start| format!(" from {start}")).unwrap_or_default();
        self.pick(&format!("pick_folder {title}{start}"))
    }

    fn community_themes(&self) -> Fut<Vec<Listed>, glint_core::themes::Error> {
        self.said("community_themes");
        ready(
            lock(&self.community)
                .clone()
                .ok_or_else(|| ThemeFileError::NotTheme.into()),
        )
    }

    fn kept_themes(&self) -> Fut<glint_core::themes::Kept, glint_core::themes::Error> {
        self.said("kept_themes");
        ready(Ok(glint_core::themes::Kept {
            themes: lock(&self.kept_themes).clone(),
            at: None,
        }))
    }

    fn whole_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        self.said(format!("whole_theme {}", listed.file));
        let whole = self.whole(&listed.file).filter(|_| !*lock(&self.hides_whole_themes));
        let held = lock(&self.holds_whole_themes).clone();
        Box::pin(async move {
            if let Some(held) = held {
                held.recv().await.ok();
            }
            whole.ok_or_else(|| ThemeFileError::NotTheme.into())
        })
    }

    fn community_theme(&self, listed: Listed) -> Fut<ThemeFile, glint_core::themes::Error> {
        self.said(format!("community_theme {}", listed.file));
        ready(if listed.file.is_empty() {
            Err(ThemeFileError::NotTheme.into())
        } else {
            Ok(self.whole(&listed.file).unwrap_or(listed.theme))
        })
    }

    fn offer_theme(&self, text: String, key: String) -> Fut<u64, OfferError> {
        lock(&self.offered).push((text, key));
        ready(lock(&self.offers).pop_front().unwrap_or(Ok(7)))
    }

    fn pick_settings_file(&self, _owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
        self.pick("pick_settings_file")
    }

    fn save_settings_file(&self, file_name: String, _owner: Option<Hwnd>) -> Fut<Option<String>, PickerError> {
        self.pick(&format!("save_settings_file {file_name}"))
    }
}

/// An app with the skeleton's globals and a saved state, a window, and Settings open over `fake`.
pub fn open_settings(
    cx: &mut TestAppContext,
    fake: &Arc<Fake>,
    section: Option<&str>,
) -> (VisualTestContext, Entity<SettingsView>) {
    cx.update(|cx| {
        testing::init(cx);
        persistence::init_with(cx, AppState::default());
        state::update(cx, |s| s.backdrop = Backdrop::Solid);
    });
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let backend: Arc<dyn Backend> = fake.clone();
    let view = visual.update(|window, cx| open_with(window, cx, backend, false, section));
    settle(&mut visual, |_| true);
    (visual, view)
}

/// Lets the backend's answers (futures that are ready at once) come back to the views.
///
/// # Panics
///
/// As [`testing::settle`]: when `done` is still false after a minute.
#[track_caller]
pub fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "Settings' state", done);
}

pub fn frame(cx: &mut VisualTestContext) {
    cx.update(TestWindowExt::render_frame);
}

pub fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        !window.find_all_by_label(label).is_empty()
    })
}

/// The role of the first element with this accessible name.
#[cfg(test)]
pub(super) fn role_of(cx: &mut VisualTestContext, label: &str) -> Option<Role> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(label).first().and_then(ElementSnapshot::role)
    })
}

/// The open Settings view, if there is one.
fn open_view(cx: &mut VisualTestContext) -> Option<Entity<SettingsView>> {
    cx.update(|_, cx| cx.try_global::<super::Open>().and_then(|open| open.0.upgrade()))
}

/// Shows the page with the element `id` on it, if it isn't on the page shown: tests click what they want wherever
/// it is, as they did when every section was on one long page.
fn show_page_with(cx: &mut VisualTestContext, id: &str) {
    let id = SharedString::from(id.to_string());
    let present = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id.clone()).is_some()
        })
    };
    if present(cx) {
        return;
    }
    let Some(view) = open_view(cx) else { return };
    for page in Page::ALL {
        cx.update(|window, cx| view.update(cx, |view, cx| view.show_page(page, window, cx)));
        cx.run_until_parked();
        if present(cx) {
            return;
        }
    }
}

/// Scrolls the page until the element `id` on it can be clicked, if it's in Settings' page at all (dialogs over
/// Settings and the side list are left as they are).
fn scroll_into_view(cx: &mut VisualTestContext, id: &str) {
    let Some(view) = open_view(cx) else { return };
    let id = SharedString::from(id.to_string());
    for _ in 0..60 {
        let below = cx.update(|window, cx| {
            window.render_frame(cx);
            let Some(body) = window.try_find("settings-body").map(|b| b.bounds()) else {
                return false;
            };
            window.try_find(id.clone()).is_some_and(|e| {
                let b = e.bounds();
                b.left() >= body.left()
                    && b.right() <= body.right()
                    && b.top() >= body.top()
                    && b.bottom() > body.bottom() - px(24.)
            })
        });
        if !below {
            return;
        }
        cx.update(|_, cx| view.read(cx).scroll_by(px(120.)));
        cx.run_until_parked();
    }
}

/// Shows the page with the element `id` on it, and scrolls it down until the element can be clicked.
///
/// # Panics
///
/// When the element is not in view after 60 scrolls.
pub fn reveal(cx: &mut VisualTestContext, view: &Entity<SettingsView>, id: &str) {
    show_page_with(cx, id);
    for _ in 0..60 {
        let visible = cx.update(|window, cx| {
            window.render_frame(cx);
            let body = window.find("settings-body").bounds();
            // All of it inside the page, so its middle (where a click lands) is not under the edge.
            window.try_find(SharedString::from(id.to_string())).is_some_and(|e| {
                e.visible() && e.bounds().top() >= body.top() && e.bounds().bottom() <= body.bottom() - px(24.)
            })
        });
        if visible {
            return;
        }
        cx.update(|_, cx| view.read(cx).scroll_by(px(120.)));
        cx.run_until_parked();
    }
    panic!("{id} never came into view");
}

pub fn click(cx: &mut VisualTestContext, id: &str) {
    show_page_with(cx, id);
    scroll_into_view(cx, id);
    let id = SharedString::from(id.to_string());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Presses the button with `id` in a notice, which floats over the page and any open dialog.
pub fn press_notice(cx: &mut VisualTestContext, id: &str) {
    let at = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id.to_string()).bounds().center()
    });
    testing::press_at(cx, at, 1);
}

/// Opens the page with a section: by its name on the left, as a click does, or by the section's own id for one
/// that shares a page (Text search skips is on Inside files).
pub fn go_to(cx: &mut VisualTestContext, slot: &str) {
    // As the name's click does (the side list may be scrolled past it in a small test window).
    if let Some(view) = open_view(cx) {
        match Page::ALL.into_iter().find(|page| page.slot() == slot) {
            Some(page) => cx.update(|window, cx| view.update(cx, |view, cx| view.show_page(page, window, cx))),
            None => cx.update(|_, cx| view.update(cx, |view, cx| view.scroll_to(slot, cx))),
        }
    }
    frame(cx);
    cx.run_until_parked();
    frame(cx);
}

pub fn settings(cx: &mut VisualTestContext) -> glint_model::store::Settings {
    cx.update(|_, cx| state::settings(cx).clone())
}

/// Whether the element `id` is off, if it is drawn.
#[cfg(test)]
pub(super) fn disabled(cx: &mut VisualTestContext, id: &str) -> Option<bool> {
    let id = SharedString::from(id.to_string());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|e| e.disabled() == Some(true))
    })
}

/// Moves the keyboard focus to the page, which leaves whatever had it.
#[cfg(test)]
pub(super) fn leave(cx: &mut VisualTestContext, view: &Entity<SettingsView>) {
    let focus = cx.update(|_, cx| view.read(cx).focus.clone());
    cx.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    cx.run_until_parked();
}

/// The accessible label of the element `id`, if it is drawn.
pub fn label_of(cx: &mut VisualTestContext, id: &str) -> Option<String> {
    let id = SharedString::from(id.to_string());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).and_then(|e| e.label().map(str::to_string))
    })
}

#[gpui_kit::test]
fn open_at_a_section_after_a_pages_first_scrolls_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    // "quick-names" is the Files page's last section: below the page's top once the page is laid out.
    let (mut visual, view) = open_settings(cx, &fake, Some("settings-quick-names"));
    for _ in 0..3 {
        frame(&mut visual);
        visual.run_until_parked();
    }
    assert_eq!(
        view.read_with(&visual, |v, _| v.sections().last().copied()),
        Some("quick-names")
    );
    let offset = view.read_with(&visual, |v, _| v.scroll_offset());
    assert_ne!(offset.y, px(0.), "the last section is shown, not the page's top");
}

/// The scrollbar went away with the page that it scrolls ([#77]). It stays beside it: a press under its thumb takes the
/// page further down, also from its middle.
///
/// [#77]: https://github.com/shadijhade/glint/issues/77
#[gpui_kit::test]
fn the_scrollbar_stays_where_it_is_as_the_page_scrolls(cx: &mut TestAppContext) {
    use gpui_kit::base::ScrollbarMode;
    use gpui_kit::component::Theme;

    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    visual.update(|_, cx| {
        Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
        view.read(cx).scroll_by(px(600.));
    });
    frame(&mut visual);
    let page_at = |visual: &VisualTestContext| view.read_with(visual, |v, _| v.scroll_offset().y);
    assert_eq!(page_at(&visual), px(-600.));
    let body = visual.update(|window, _| window.find("settings-body").bounds());
    let under_the_thumb = point(body.right() - px(5.), body.bottom() - px(30.));
    testing::press_at(&mut visual, under_the_thumb, 1);
    assert!(page_at(&visual) < px(-900.), "{:?}", page_at(&visual));
}

/// [#206](https://github.com/shadijhade/glint/issues/206)
#[gpui_kit::test]
fn the_picture_on_layout_stays_in_sight_as_the_page_scrolls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let places = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            let picture = window.try_find("settings-picture").map(|picture| picture.bounds());
            (picture, window.find("settings-body").bounds())
        })
    };
    go_to(&mut visual, "files");
    assert_eq!(places(&mut visual).0, None);
    go_to(&mut visual, "layout");
    let (picture, body) = places(&mut visual);
    let picture = picture.expect("the window in small");
    assert!(
        picture.bottom() <= body.top() && picture.size.height > px(100.),
        "{picture:?} over {body:?}"
    );
    visual.update(|_, cx| view.read(cx).scroll_by(px(600.)));
    assert_eq!(places(&mut visual), (Some(picture), body));
    // Low as they are here, Settings leave the room to what is chosen, and it scrolls with that.
    visual.simulate_resize(gpui_kit::size(px(1000.), px(420.)));
    let (picture, body) = places(&mut visual);
    let picture = picture.expect("it is on the page");
    assert!(picture.top() < body.top(), "{picture:?} and {body:?}");
}

/// A page with room for all of it has nowhere to scroll: the scrollbar's own layer counted as a part of it.
#[gpui_kit::test]
fn a_page_that_fits_does_not_scroll(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let mut fit = Vec::new();
    for page in Page::ALL {
        go_to(&mut visual, page.slot());
        let (room, further) = view.read_with(&visual, |v, _| (v.scroll.bounds(), v.scroll.max_offset().y));
        // About is the app's: here it is a page with nothing on it.
        let Some(last) = view.read_with(&visual, |v, _| v.order.len().checked_sub(1)) else {
            continue;
        };
        let last = view.read_with(&visual, |v, _| v.scroll.bounds_for_item(last));
        let ends = last.expect("the page's last part is drawn").bottom();
        // With the air that is under a page.
        if ends + px(32.) <= room.bottom() {
            assert_eq!(further, px(0.), "{}", page.slot());
            fit.push(page);
        }
    }
    assert!(!fit.is_empty(), "no page fits the window of the tests");
}

/// The page and a list of chips taller than its room both scroll, one inside the other: a turn of the wheel over the
/// chips moved the two at once.
#[gpui_kit::test]
fn the_wheel_over_a_long_list_of_chips_scrolls_the_chips_and_leaves_the_page(cx: &mut TestAppContext) {
    use gpui_kit::InputEvent as _;

    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, Some("settings-quick-names"));
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.quick_renames = (0..150).map(|n| format!("{{name}} take {n:03}")).collect();
        });
    });
    // Enough frames for a turn of the wheel to glide to its place.
    let frames = |visual: &mut VisualTestContext| {
        for _ in 0..40 {
            visual.run_until_parked();
            frame(visual);
            visual.executor().advance_clock(Duration::from_millis(16));
        }
    };
    frames(&mut visual);
    go_to(&mut visual, "quick-names");
    let chips = view.read_with(&visual, |v, _| v.quick_renames.clone());
    let turn = |visual: &mut VisualTestContext, lines: f32| {
        let at = visual.update(|window, _| window.find("settings-chips-quick-renames").bounds().center());
        let event = ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..Default::default()
        };
        visual.update(|window, cx| window.dispatch_event(event.to_platform_input(), cx));
        frames(visual);
    };
    let page_at = |visual: &VisualTestContext| view.read_with(visual, |v, _| v.scroll_offset());
    let chips_at = |visual: &VisualTestContext| chips.read_with(visual, |chips, _| chips.chips_scrolled());

    let page = page_at(&visual);
    assert_ne!(page.y, px(0.), "the page is scrolled, so it could go back up");
    turn(&mut visual, -3.);
    let down = chips_at(&visual);
    assert!(down > px(0.), "the chips scroll");
    assert_eq!(page_at(&visual), page, "and the page behind stays");
    turn(&mut visual, 1.);
    assert!(chips_at(&visual) < down, "back up, the chips again");
    assert_eq!(page_at(&visual), page);

    // At their top the chips have nowhere to go: the wheel is the page's, as over the rest of it.
    turn(&mut visual, 3.);
    assert_eq!(chips_at(&visual), px(0.));
    assert_eq!(page_at(&visual), page);
    turn(&mut visual, 3.);
    assert!(page_at(&visual).y > page.y, "the page scrolls back up");
}

#[gpui_kit::test]
fn settings_opens_as_a_named_dialog_with_every_section_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    visual.update(|window, cx| {
        assert!(window.has_active_dialog(cx));
        window.render_frame(cx);
        assert!(!window.find_all_by_role(Role::Dialog).is_empty(), "no Dialog role");
    });
    assert_eq!(role_of(&mut visual, "Settings"), Some(Role::Group));
    // The pages on the left, one button each, in groups.
    for (slot, name) in [
        ("overview", "Overview"),
        ("appearance", "Appearance"),
        ("wallpaper", "Wallpapers"),
        ("files", "Files"),
        ("preview", "Preview"),
        ("copying", "Copying and deleting"),
        ("labels", "Labels"),
        ("context-menu", "Right-click menu"),
        ("shortcuts", "Keyboard shortcuts"),
        ("history", "History"),
        ("cleanup", "Clean up"),
        ("instant-search", "Instant search"),
        ("quick-search", "Quick search"),
        ("find-files-by-name", "Find files"),
        ("tools", "Tools"),
        ("file-explorer", "Windows"),
        ("about", "About"),
    ] {
        let found = visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(format!("settings-nav-{slot}"))
        });
        let found = found.unwrap_or_else(|| panic!("no name for {slot} on the left"));
        assert_eq!((found.role(), found.label()), (Some(Role::Tab), Some(name)), "{slot}");
    }
    assert_eq!(role_of(&mut visual, "Settings sections"), Some(Role::TabList));
    assert!(!has(&mut visual, "Check"), "Check went with YARA-X");
    assert!(!has(&mut visual, "Text search skips") || view.read_with(&visual, |v, _| v.page()) == Page::Find);
    // It opens on the Overview, one page at a time. Find files goes on inside the files.
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Overview);
    assert_eq!(view.read_with(&visual, |v, _| v.sections().to_vec()), ["overview"]);
    go_to(&mut visual, "search-text-ripgrep");
    let order = visual.update(|_, cx| view.read(cx).sections().to_vec());
    assert_eq!(
        order,
        ["find-files-by-name", "search-text-ripgrep", "text-search-skips"]
    );
    assert_eq!(SettingsView::all_sections().last().copied(), Some("about"));
}

#[gpui_kit::test]
fn a_switch_and_its_label_change_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    assert!(!settings(&mut visual).show_hidden);
    // The switch has a role and the row's name.
    let switch = testing::by_id(&mut visual, "settings-switch-show-hidden");
    assert_eq!(
        (switch.role(), switch.label()),
        (Some(Role::Switch), Some("Show hidden items"))
    );
    click(&mut visual, "settings-switch-show-hidden");
    assert!(settings(&mut visual).show_hidden);
    // The label toggles it too.
    click(&mut visual, "settings-label-show-hidden");
    assert!(!settings(&mut visual).show_hidden);
    // "Each folder keeps its own view" is on by default.
    assert!(settings(&mut visual).folder.per_folder_views);
    click(&mut visual, "settings-switch-per-folder-views");
    assert!(!settings(&mut visual).folder.per_folder_views);
    // Downloads in groups by date is off by default.
    assert!(!settings(&mut visual).list.group_downloads);
    click(&mut visual, "settings-switch-group-downloads");
    assert!(settings(&mut visual).list.group_downloads);
    // The folders have three places.
    for (i, at) in FoldersAt::ALL.into_iter().enumerate().rev() {
        click(&mut visual, &format!("settings-choice-folders-at-{i}"));
        assert_eq!(settings(&mut visual).folders_at, at);
    }
    // And a folder with no view of its own opens in any of the four.
    let views = [ViewMode::List, ViewMode::Grid, ViewMode::Photos, ViewMode::Columns];
    for (i, view) in views.into_iter().enumerate().rev() {
        click(&mut visual, &format!("settings-choice-folder-view-{i}"));
        assert_eq!(settings(&mut visual).view, view);
    }
}

#[gpui_kit::test]
fn the_size_on_disk_is_off_and_brings_its_column_when_it_is_switched_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    let before = settings(&mut visual);
    assert!(!before.list.on_disk);
    click(&mut visual, "settings-switch-size-on-disk");
    let after = settings(&mut visual);
    assert!(after.list.on_disk);
    assert_eq!(after.list_columns.last(), Some(&glint_model::columns::ColumnId::OnDisk));
    click(&mut visual, "settings-switch-size-on-disk");
    assert_eq!(settings(&mut visual).list_columns, before.list_columns);
}

/// [#211](https://github.com/shadijhade/glint/issues/211)
#[gpui_kit::test]
fn folders_on_the_network_are_measured_by_themselves_once_that_is_switched_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "files");
    assert!(!settings(&mut visual).list.network_sizes);
    click(&mut visual, "settings-switch-network-sizes");
    assert!(settings(&mut visual).list.network_sizes);
}

#[gpui_kit::test]
fn a_segmented_choice_marks_the_chosen_option_and_writes_the_setting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "appearance");
    let role = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("settings-choice-theme").role()
    });
    assert_eq!(role, Some(Role::RadioGroup));
    assert_eq!(settings(&mut visual).theme, Theme::System);
    // The dark isn't what a theme has brought any more.
    let brought = |memory: &mut ThemeMemory| memory.brought(Some(Theme::Dark), Theme::System);
    visual.update(|_, cx| persistence::change_theme_memory(cx, brought));
    click(&mut visual, "settings-choice-theme-1");
    assert_eq!(settings(&mut visual).theme, Theme::Dark);
    assert_eq!(visual.update(|_, cx| persistence::theme_memory(cx).mode), None);
    let checked = |cx: &mut VisualTestContext, i: usize| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(format!("settings-choice-theme-{i}")).checked()
        })
    };
    assert_eq!(
        (checked(&mut visual, 1), checked(&mut visual, 0)),
        (Some(true), Some(false))
    );
    click(&mut visual, "settings-choice-theme-0");
    assert_eq!(settings(&mut visual).theme, Theme::Light);
    // Whoever makes themes can have a switch between the two at hand.
    click(&mut visual, "settings-switch-mode-switch");
    assert!(settings(&mut visual).title_bar.mode_switch);
    // The text size and the language are choices too.
    click(&mut visual, "settings-choice-font-size-2");
    assert_eq!(settings(&mut visual).font_size, glint_model::store::FontSize::Large);
}

#[gpui_kit::test]
fn the_keyboards_ring_goes_round_each_card_of_the_theme(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "appearance");
    // The card with the ring round all of it, its picture and its name.
    let ringed = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            let (ring, scale) = (crate::theme::tokens(cx).ring, window.scale_factor());
            let quads = window.painted_quads();
            (0..3).find(|i| {
                let card = window.find(format!("settings-choice-theme-{i}")).bounds().scale(scale);
                quads
                    .iter()
                    .any(|quad| quad.border_color == ring && quad.bounds == card)
            })
        })
    };
    assert_eq!(ringed(&mut visual), None);
    let mut shown = Vec::new();
    for _ in 0..12 {
        visual.update(|window, cx| window.press("tab", cx));
        visual.run_until_parked();
        shown.extend(ringed(&mut visual));
    }
    assert_eq!(shown, [0, 1, 2]);
}

/// Bug: Tab went through all of the pages before it came to what is on the one shown, and from a card of the Overview
/// that was opened, the keyboard was nowhere.
#[gpui_kit::test]
fn tab_passes_the_pages_in_one_stop_and_the_arrows_go_through_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let press = |visual: &mut VisualTestContext, key: &'static str| {
        testing::press(visual, key);
        testing::heard(visual)
    };
    let shown = |visual: &VisualTestContext| view.read_with(visual, |v, _| v.page());

    testing::press(&mut visual, "ctrl-f");
    assert_eq!(press(&mut visual, "tab"), "Overview, Tab, selected, 1 of 20");
    assert_eq!(press(&mut visual, "up"), "Overview, Tab, selected, 1 of 20");
    assert_eq!(press(&mut visual, "down"), "Themes, Tab, selected, 2 of 20");
    assert_eq!(press(&mut visual, "end"), "About, Tab, selected, 20 of 20");
    assert_eq!(press(&mut visual, "down"), "About, Tab, selected, 20 of 20");
    assert_eq!(shown(&visual), Page::About);
    assert_eq!(press(&mut visual, "home"), "Overview, Tab, selected, 1 of 20");

    // Tab goes on into the page, here to its cards, and one that is opened leaves the keyboard on the new page.
    let mut card = press(&mut visual, "tab");
    for _ in 0..40 {
        if card.starts_with("Tools, Link") {
            break;
        }
        card = press(&mut visual, "tab");
    }
    assert_eq!(card, "Tools, Link");
    assert_eq!(press(&mut visual, "enter"), "Settings page, Group");
    assert_eq!(shown(&visual), Page::Tools);

    // While a search is on, Enter in the list goes back to the page that it stands over.
    testing::press(&mut visual, "ctrl-f");
    visual.update(|window, cx| window.input("theme", cx));
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |v, cx| v.search.read(cx).value()), "theme");
    while !press(&mut visual, "tab").starts_with("Tools, Tab") {}
    press(&mut visual, "enter");
    assert_eq!(view.read_with(&visual, |v, cx| v.search.read(cx).value()), "");
    assert_eq!(shown(&visual), Page::Tools);
}

/// Bug: a page that a second window asked for stayed behind what the search had found.
#[gpui_kit::test]
fn a_page_asked_for_from_elsewhere_ends_the_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let at = |visual: &VisualTestContext| view.read_with(visual, |v, cx| (v.search.read(cx).value(), v.page));
    testing::press(&mut visual, "ctrl-f");
    visual.update(|window, cx| window.input("dark", cx));
    visual.run_until_parked();
    assert_eq!(at(&visual), ("dark".into(), Page::Overview));
    visual.update(|window, cx| open_with(window, cx, fake, false, Some("preview")));
    visual.run_until_parked();
    assert_eq!(at(&visual), ("".into(), Page::Preview));
}

#[test]
fn no_key_of_the_window_is_one_quick_search_takes_from_every_app() {
    // Quick search's shortcut is Windows-wide, so the same chord bound in the window never arrives there
    // (Freeze order was on Ctrl+Alt+F, the default one, and did nothing).
    for preset in QUICK_SHORTCUT_PRESETS {
        let keys = preset.to_lowercase().replace('+', "-");
        assert!(
            crate::actions::BINDINGS.iter().all(|b| b.keys != keys),
            "{preset} is Quick search's"
        );
    }
}

#[gpui_kit::test]
fn settings_from_a_secondary_window_are_asked_of_the_main_one_and_a_silent_main_is_told(cx: &mut TestAppContext) {
    use crate::platform::secondary::{as_secondary, use_main_ask, window_on};
    use std::sync::atomic::{AtomicBool, Ordering};
    let _guard = testing::lock();
    cx.update(testing::init);
    let (mut window, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let answer = Arc::new(AtomicBool::new(true));
    {
        let (asked, answer) = (asked.clone(), answer.clone());
        window.update(|_, cx| {
            use_main_ask(
                cx,
                Arc::new(move |section: Option<String>| {
                    lock(&asked).push(section);
                    answer.load(Ordering::SeqCst)
                }),
            );
        });
    }
    // The main window opens its own Settings; only a secondary window asks.
    assert!(!window.update(|window, cx| handed_to_main(window, cx, None)));
    window.run_until_parked();
    assert!(lock(&asked).is_empty());
    {
        let _secondary = as_secondary(window_on("C:\\Work"));
        assert!(window.update(|window, cx| handed_to_main(window, cx, Some("settings-about"))));
        settle(&mut window, |_| !lock(&asked).is_empty());
        assert_eq!(lock(&asked).as_slice(), [Some("settings-about".to_string())]);
        assert_eq!(window.update(|window, cx| window.notifications(cx).len()), 0);
        assert!(!window.update(WindowExt::has_active_dialog), "no Settings of its own");
        // The main window doesn't answer: the person is told.
        answer.store(false, Ordering::SeqCst);
        assert!(window.update(|window, cx| handed_to_main(window, cx, None)));
        settle(&mut window, |window| {
            window.update(|window, cx| window.notifications(cx).len()) == 1
        });
    }
}
