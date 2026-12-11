//! A file's X-Ray: its SHA-256, BLAKE3 and CRC32, and a pasted checksum compared with them.
//!
//! - [`XRay`], a model entity; [`open`].
//! - [`Backend::inspect`]: the hashing.
//! - [`XRayDialog`]: the view.
//!
//! `MenuEvent::XRay { path }` is `dialogs::xray::open(window, cx, path)`.

use super::action_run::{CoreError, Fut};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{clipboard, core_bridge, t, theme};
use glint_core::xray::FileXRayReport;
use glint_model::paths::base_name;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The calls an X-Ray makes. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// `inspect_file_xray`: hashes the first 256 MB, or the whole file when `full`, until `stop` is set.
    fn inspect(&self, path: String, full: bool, stop: Arc<AtomicBool>) -> Fut<FileXRayReport, CoreError>;
}

/// glint-core.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn inspect(&self, path: String, full: bool, stop: Arc<AtomicBool>) -> Fut<FileXRayReport, CoreError> {
        Box::pin(async move {
            glint_core::xray::inspect_file_xray(path.into(), full, stop)
                .await
                .map_err(CoreError::failed)
        })
    }
}

/// Which checksum a pasted one is: SHA-256, BLAKE3 or CRC32, compared without case or surrounding space.
#[must_use]
pub fn matched_algo(report: &FileXRayReport, pasted: &str) -> Option<&'static str> {
    let wanted = pasted.trim().to_lowercase();
    if wanted.is_empty() {
        None
    } else if wanted == report.sha256.to_lowercase() {
        Some("SHA-256")
    } else if wanted == report.blake3.to_lowercase() {
        Some("BLAKE3")
    } else if wanted == report.crc32.to_lowercase() {
        Some("CRC32")
    } else {
        None
    }
}

/// Where the X-Ray itself stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    Loading,
    Failed(CoreError),
    Ready,
}

/// The X-Ray of one file.
pub struct XRay {
    path: String,
    full: bool,
    load: Load,
    report: Option<FileXRayReport>,
    backend: Arc<dyn Backend>,
    /// The number of the inspection whose answer counts.
    run: u64,
    /// Stops that inspection. Each has its own, so a stopped one never stops the one after it.
    stop: Arc<AtomicBool>,
}

impl XRay {
    /// The X-Ray of `path`, started.
    pub fn new(path: String, backend: Arc<dyn Backend>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            path,
            full: false,
            load: Load::Loading,
            report: None,
            backend,
            run: 0,
            stop: Arc::default(),
        };
        this.inspect(false, cx);
        this
    }

    /// Reads the file again, and stops the reading under way; `full` hashes all of it.
    pub fn inspect(&mut self, full: bool, cx: &mut Context<Self>) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        self.run += 1;
        let run = self.run;
        self.full = full;
        self.load = Load::Loading;
        self.report = None;
        cx.notify();
        let work = self.backend.inspect(self.path.clone(), full, self.stop.clone());
        cx.spawn(async move |this, cx| {
            let result = core_bridge::call(work).await;
            this.update(cx, |this, cx| {
                if this.run != run {
                    return;
                }
                match result {
                    Ok(report) => {
                        this.report = Some(report);
                        this.load = Load::Ready;
                    }
                    Err(error) => this.load = Load::Failed(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Drop for XRay {
    fn drop(&mut self) {
        // Closing stops the hashing.
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A file's checksums.
pub struct XRayDialog {
    xray: Entity<XRay>,
    expected: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl XRayDialog {
    /// The view of `xray`.
    pub fn new(xray: Entity<XRay>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        super::refresh_on_f5(cx, |this, _, cx| {
            this.xray.update(cx, |xray, cx| xray.inspect(false, cx));
        });
        let expected = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Paste a checksum to compare")));
        let subscriptions = vec![
            cx.observe(&xray, |_, _, cx| cx.notify()),
            cx.subscribe_in(&expected, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self {
            xray,
            expected,
            _subscriptions: subscriptions,
        }
    }

    fn card() -> Div {
        col().gap(space(2.5))
    }

    fn card_title(name: IconName, text: SharedString, t: &theme::Tokens) -> Div {
        align_row(1.5)
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon(name).size_3p5().text_color(t.primary))
            .child(text)
    }

    /// A bordered section of the body, named for a screen reader.
    fn section(
        id: &'static str,
        label: SharedString,
        t: &theme::Tokens,
    ) -> impl IntoElement + ParentElement + Styled + use<> {
        Self::card()
            .id(id)
            .role(Role::Group)
            .aria_label(label)
            .test_support()
            .p(space(3.5))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.card)
    }

    fn pill(text: SharedString, fill: Hsla, ink: Hsla) -> Div {
        div()
            .px(space(2.))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .font_weight(FontWeight::MEDIUM)
            .bg(fill)
            .text_color(ink)
            .child(text)
    }

    /// Whether the pasted checksum matches, doesn't, or couldn't be checked.
    fn verdict(matched: Option<&'static str>, complete: bool, t: &theme::Tokens) -> AnyElement {
        match matched {
            Some(algo) => {
                let text = t!("{algo} matches", algo = algo);
                div()
                    .id("xray-match")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .child(Self::pill(text, t.success.opacity(0.15), t.success))
                    .into_any_element()
            }
            None if complete => {
                let text = t!("Doesn't match");
                div()
                    .id("xray-mismatch")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .child(Self::pill(text, t.destructive.opacity(0.15), t.destructive))
                    .into_any_element()
            }
            None => {
                let text = t!("Not checked: hash the whole file first");
                div()
                    .id("xray-unchecked")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .child(Self::pill(text, t.warning.opacity(0.15), t.warning))
                    .into_any_element()
            }
        }
    }

    /// The three hashes, each with a button that copies it; the one that matches the pasted checksum stands out.
    fn hash_table(
        report: &FileXRayReport,
        matched: Option<&'static str>,
        mono: &SharedString,
        t: &theme::Tokens,
    ) -> Div {
        let rows = [
            ("SHA-256", report.sha256.clone()),
            ("BLAKE3", report.blake3.clone()),
            ("CRC32", report.crc32.clone()),
        ];
        col()
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .children(rows.into_iter().enumerate().map(|(ix, (name, value))| {
                let is_match = matched == Some(name);
                let copied = value.clone();
                row_start()
                    .id(("xray-hash", ix))
                    .role(Role::Group)
                    .aria_label(label_and_value(name, &value))
                    .test_support()
                    .items_center()
                    .gap(space(3.))
                    .px(space(2.5))
                    .py(space(1.5))
                    .when(ix > 0, |this| this.border_t_1().border_color(t.border))
                    .when(is_match, |this| this.bg(t.success.opacity(0.1)).text_color(t.success))
                    .child(
                        div()
                            .w(rems(5.5))
                            .flex_none()
                            .text_size(theme::size::XS)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if is_match { t.success } else { t.muted_foreground })
                            .child(name),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(theme::size::XXS)
                            .child(value),
                    )
                    .child(
                        Button::new(("xray-copy", ix))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Copy)
                            .tooltip(t!("Copy {name}", name = name))
                            .accessibility_label(t!("Copy {name}", name = name))
                            .on_click(move |_, window, cx| {
                                let notice = match clipboard::copy_text(cx, copied.clone()) {
                                    Ok(()) => Notification::success(t!("Copied {name}", name = name)),
                                    Err(clipboard::NotCopied) => {
                                        clipboard::not_copied(t!("Couldn't copy {name}", name = name))
                                    }
                                };
                                window.push_notification(notice, cx);
                            }),
                    )
            }))
    }

    /// The note that the hashes cover only the start of the file, with the button that hashes all of it.
    fn hash_all_note(t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        align_row(1.)
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.warning.opacity(0.15))
            .text_color(t.warning)
            .text_size(theme::size::XXS)
            .child(t!("Of the first 256 MB ·"))
            .child(
                Button::new("xray-hash-all")
                    .link()
                    .xsmall()
                    .label(t!("Hash the whole file"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.xray.update(cx, |xray, cx| xray.inspect(true, cx));
                    })),
            )
    }

    /// The path, how long the X-Ray took, and Refresh.
    fn header(
        path: &str,
        report: Option<&FileXRayReport>,
        loading: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .items_center()
            .gap(space(3.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(isolate(path.to_string())),
            )
            .children(report.as_ref().map(|r| {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("{ms} ms", ms = format!("{:.1}", r.elapsed_ms)))
            }))
            .child(
                Button::new("xray-refresh")
                    .ghost()
                    .xsmall()
                    .icon(IconName::RefreshCw)
                    .loading(loading)
                    .tooltip(t!("Refresh (F5)"))
                    .accessibility_label(t!("Refresh"))
                    .on_click(cx.listener(|this, _, _, cx| this.xray.update(cx, |xray, cx| xray.inspect(false, cx)))),
            )
    }

    /// The spinner while the file is read or hashed.
    fn loading_body(full: bool, t: &theme::Tokens) -> AnyElement {
        let words = if full {
            t!("Hashing the whole file…")
        } else {
            t!("Reading the file…")
        };
        col()
            .id("xray-loading")
            .role(Role::Status)
            .aria_label(words.clone())
            .test_support()
            .items_center()
            .gap(space(2.5))
            .py(space(16.))
            .text_color(t.muted_foreground)
            .child(Spinner::new().color(t.primary))
            .child(words)
            .into_any_element()
    }

    /// The message for an item that couldn't be X-Rayed.
    fn failed_body(error: &CoreError, t: &theme::Tokens) -> AnyElement {
        let reason = error.to_string();
        col()
            .id("xray-error")
            .role(Role::Alert)
            .aria_label(t!("Couldn't X-Ray this item. {reason}", reason = &reason))
            .test_support()
            .items_center()
            .gap(space(2.))
            .py(space(14.))
            .text_center()
            .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(t!("Couldn't X-Ray this item")),
            )
            .child(
                div()
                    .max_w(rems(28.))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason),
            )
            .into_any_element()
    }

    /// What the hashes cover, and Close.
    fn footer(report: Option<&FileXRayReport>, t: &theme::Tokens) -> impl IntoElement + use<> {
        let footer_note: SharedString = match report {
            Some(r) if r.hashes_complete => t!("SHA-256, BLAKE3 and CRC32 of the whole file"),
            Some(_) => t!("SHA-256, BLAKE3 and CRC32 of the first 256 MB"),
            None => "".into(),
        };
        row_start()
            .items_center()
            .justify_between()
            .pt(space(2.))
            .border_t_1()
            .border_color(t.border)
            .text_color(t.muted_foreground)
            .child(div().child(footer_note))
            .child(
                Button::new("xray-close")
                    .primary()
                    .small()
                    .label(t!("Close"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
    }

    /// The checksums card: the three hashes, a box to paste a published checksum and whether it matches.
    fn checksums(&self, report: &FileXRayReport, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let complete = report.hashes_complete;
        let pasted = self.expected.read(cx).value().to_string();
        let matched = matched_algo(report, &pasted);
        let mono = theme::mono_font(cx);
        let label = t!("Checksums");

        let verdict = (!pasted.trim().is_empty()).then(|| Self::verdict(matched, complete, t));

        let table = Self::hash_table(report, matched, &mono, t);

        Self::section("xray-checksums", label.clone(), t)
            .child(
                row_start()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(space(2.))
                    .child(
                        align_row(1.5)
                            .child(Self::card_title(IconName::FingerprintPattern, label, t))
                            .children((!complete).then(|| Self::hash_all_note(t, cx))),
                    )
                    .child(
                        align_row(2.)
                            .child(
                                div()
                                    .id("xray-expected")
                                    .w(rems(16.))
                                    .tooltip(|window, cx| {
                                        tooltip(
                                            t!("A SHA-256, BLAKE3 or CRC32 checksum, as a download page publishes it"),
                                            window,
                                            cx,
                                        )
                                    })
                                    .child(Input::new(&self.expected).aria_label(t!("Paste a checksum to compare"))),
                            )
                            .children(verdict),
                    ),
            )
            .child(table)
    }
}

impl Render for XRayDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter is the footer's one button.
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let xray = self.xray.read(cx);
        let path = xray.path.clone();
        let load = xray.load.clone();
        let full = xray.full;
        let report = xray.report.clone();
        let name = {
            let name = base_name(&path);
            if name.is_empty() {
                path.clone()
            } else {
                name.to_string()
            }
        };
        let title = t!("File X-Ray: {name}", name = name);

        let header = Self::header(&path, report.as_ref(), load == Load::Loading, &t, cx);

        let body: AnyElement = match (&load, &report) {
            (Load::Loading, _) => Self::loading_body(full, &t),
            (Load::Failed(error), _) => Self::failed_body(error, &t),
            (Load::Ready, Some(report)) => self.checksums(report, &t, cx).into_any_element(),
            _ => div().into_any_element(),
        };

        col()
            .id("xray")
            .role(Role::Group)
            .aria_label(title)
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::XS)
            .text_start()
            .pt(space(1.))
            .child(header)
            .child(
                div()
                    .id("xray-scroll")
                    .test_support()
                    .min_h(rems(14.))
                    .max_h(rems(34.))
                    .overflow_y_scrollbar()
                    .child(body),
            )
            .child(Self::footer(report.as_ref(), &t))
    }
}

/// Opens the X-Ray of `path` in `window`. Nothing opens for an empty path.
pub fn open(window: &mut Window, cx: &mut App, path: String) {
    if path.is_empty() {
        return;
    }
    open_with(window, cx, Arc::new(CoreBackend), path);
}

/// [`open`] with a backend of your own (tests pass a fake). Returns the view.
pub fn open_with(window: &mut Window, cx: &mut App, backend: Arc<dyn Backend>, path: String) -> Entity<XRayDialog> {
    let title = t!(
        "File X-Ray: {name}",
        name = {
            let name = base_name(&path);
            if name.is_empty() {
                path.clone()
            } else {
                name.to_string()
            }
        }
    );
    let xray = cx.new(|cx| XRay::new(path, backend, cx));
    let view = cx.new(|cx| XRayDialog::new(xray, window, cx));
    super::show(window, cx, title, px(760.), view.clone());
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, has, role_of, settle, window};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;

    fn report(path: &str) -> FileXRayReport {
        FileXRayReport {
            path: path.into(),
            sha256: "ab".repeat(32),
            blake3: "cd".repeat(32),
            crc32: "deadbeef".into(),
            hashes_complete: true,
            elapsed_ms: 12.34,
        }
    }

    struct Fake {
        report: Mutex<Result<FileXRayReport, CoreError>>,
        inspected: Mutex<Vec<bool>>,
        /// Each inspection's stop flag, in the order they were asked for.
        stops: Mutex<Vec<Arc<AtomicBool>>>,
        /// The inspection waits for this (the stop tests).
        gate: Mutex<Option<async_channel::Receiver<()>>>,
    }

    impl Fake {
        fn new(report: FileXRayReport) -> Self {
            Self {
                report: Mutex::new(Ok(report)),
                inspected: Mutex::new(Vec::new()),
                stops: Mutex::new(Vec::new()),
                gate: Mutex::new(None),
            }
        }

        /// Which inspections were stopped, in the order they were asked for.
        fn stopped(&self) -> Vec<bool> {
            let stops = self.stops.lock().unwrap();
            stops.iter().map(|stop| stop.load(Ordering::SeqCst)).collect()
        }
    }

    impl Backend for Fake {
        fn inspect(&self, _: String, full: bool, stop: Arc<AtomicBool>) -> Fut<FileXRayReport, CoreError> {
            self.inspected.lock().unwrap().push(full);
            self.stops.lock().unwrap().push(stop);
            let answer = self.report.lock().unwrap().clone();
            let gate = self.gate.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(gate) = gate {
                    let _ = gate.recv().await;
                }
                answer
            })
        }
    }

    fn open_fake(cx: &mut VisualTestContext, fake: &Arc<Fake>, path: &str) -> Entity<XRayDialog> {
        let backend: Arc<dyn Backend> = fake.clone();
        let path = path.to_string();
        cx.update(|window, cx| open_with(window, cx, backend, path))
    }

    #[test]
    fn a_pasted_checksum_is_compared_without_case_or_spaces() {
        let r = report("C:\\f.bin");
        assert_eq!(matched_algo(&r, &format!("  {}  ", "AB".repeat(32))), Some("SHA-256"));
        assert_eq!(matched_algo(&r, &"cd".repeat(32)), Some("BLAKE3"));
        assert_eq!(matched_algo(&r, "DEADBEEF"), Some("CRC32"));
        assert_eq!(matched_algo(&r, "nope"), None);
        assert_eq!(matched_algo(&r, "  "), None);
    }

    #[gpui_kit::test]
    fn the_x_ray_shows_loading_then_the_checksums(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = Arc::new(Fake::new(report("C:\\dl\\setup.exe")));
        open_fake(&mut visual, &fake, "C:\\dl\\setup.exe");
        visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
        assert_eq!(role_of(&mut visual, "Reading the file…"), Some(Role::Status));
        settle(&mut visual, "the report", |cx| has(cx, "Checksums"));
        assert_eq!(role_of(&mut visual, "File X-Ray: setup.exe"), Some(Role::Group));
        let sha = "ab".repeat(32);
        assert_eq!(role_of(&mut visual, &format!("SHA-256: {sha}")), Some(Role::Group));
        assert_eq!(
            role_of(&mut visual, &format!("BLAKE3: {}", "cd".repeat(32))),
            Some(Role::Group)
        );
        assert_eq!(role_of(&mut visual, "CRC32: deadbeef"), Some(Role::Group));
        // The words between a checksum's name and its value are the catalog's, which the pseudo-language brackets.
        glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
            visual.update(|window, _| window.refresh());
            assert_eq!(role_of(&mut visual, &format!("[SHA-256: {sha} ·]")), Some(Role::Group));
        });
        assert!(!has(&mut visual, "Reading the file…"));
        assert_eq!(*fake.inspected.lock().unwrap(), [false]);
        // A checksum's button copies it, or says that it couldn't, with the clipboard held by another program.
        testing::click(&mut visual, ("xray-copy", 0usize));
        assert_eq!(testing::clipboard_text(&mut visual), Some(sha));
        let _held = testing::held_clipboard(&mut visual, "before");
        testing::click(&mut visual, ("xray-copy", 0usize));
        assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
        assert!(testing::take_down_not_copied(&mut visual));
    }

    #[gpui_kit::test]
    fn a_pasted_checksum_says_whether_it_matches(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = Arc::new(Fake::new(report("C:\\f.txt")));
        let view = open_fake(&mut visual, &fake, "C:\\f.txt");
        settle(&mut visual, "the report", |cx| has(cx, "Checksums"));
        let input = view.read_with(&visual, |v, _| v.expected.clone());
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value("AB".repeat(32), window, cx)));
        settle(&mut visual, "the match", |cx| has(cx, "SHA-256 matches"));
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value("1234", window, cx)));
        settle(&mut visual, "the mismatch", |cx| has(cx, "Doesn't match"));
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value("", window, cx)));
        settle(&mut visual, "no verdict", |cx| !has(cx, "Doesn't match"));
    }

    #[gpui_kit::test]
    fn a_partial_hash_offers_the_whole_file_and_will_not_say_it_mismatches(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let mut partial = report("C:\\big.iso");
        partial.hashes_complete = false;
        let fake = Arc::new(Fake::new(partial));
        let view = open_fake(&mut visual, &fake, "C:\\big.iso");
        settle(&mut visual, "the report", |cx| has(cx, "Checksums"));
        let input = view.read_with(&visual, |v, _| v.expected.clone());
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value("1234", window, cx)));
        settle(&mut visual, "not checked", |cx| {
            has(cx, "Not checked: hash the whole file first")
        });
        // The whole file's hashing waits until its status has been seen: answered at once, as the fake does, it
        // could be over before the status is looked for, on a busy PC.
        let (release, gate) = async_channel::bounded::<()>(1);
        *fake.gate.lock().unwrap() = Some(gate);
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("xray-hash-all", cx);
        });
        settle(&mut visual, "the second inspection", |_| {
            fake.inspected.lock().unwrap().len() == 2
        });
        assert_eq!(*fake.inspected.lock().unwrap(), [false, true]);
        assert_eq!(role_of(&mut visual, "Hashing the whole file…"), Some(Role::Status));
        drop(release);
    }

    #[gpui_kit::test]
    fn a_failure_is_an_alert_and_refresh_reads_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = Arc::new(Fake::new(report("C:\\x")));
        *fake.report.lock().unwrap() = Err(CoreError::failed("Access is denied."));
        open_fake(&mut visual, &fake, "C:\\x");
        settle(&mut visual, "the error", |cx| {
            has(cx, "Couldn't X-Ray this item. Access is denied.")
        });
        assert_eq!(
            role_of(&mut visual, "Couldn't X-Ray this item. Access is denied."),
            Some(Role::Alert)
        );
        // One sentence for the translators, with Windows' words in it, so the pseudo-language marks all of it.
        glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
            visual.update(|window, _| window.refresh());
            let said = crate::t!("Couldn't X-Ray this item. {reason}", reason = "Access is denied.");
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
            assert_eq!(role_of(&mut visual, &said), Some(Role::Alert));
        });
        *fake.report.lock().unwrap() = Ok(report("C:\\x"));
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("xray-refresh", cx);
        });
        settle(&mut visual, "the retry", |cx| has(cx, "Checksums"));
        assert_eq!(fake.inspected.lock().unwrap().len(), 2);
    }

    #[gpui_kit::test]
    fn closing_while_it_hashes_cancels(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = Arc::new(Fake::new(report(r"C:\big.iso")));
        let (_tx, rx) = async_channel::bounded::<()>(1);
        *fake.gate.lock().unwrap() = Some(rx);
        let view = open_fake(&mut visual, &fake, r"C:\big.iso");
        visual.run_until_parked();
        assert_eq!(role_of(&mut visual, "Reading the file…"), Some(Role::Status));
        drop(view);
        visual.update(WindowExt::close_dialog);
        settle(&mut visual, "the stop", |_| fake.stopped() == [true]);
    }

    #[gpui_kit::test]
    fn refresh_while_the_whole_file_hashes_stops_that_hash(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let mut partial = report("C:\\big.iso");
        partial.hashes_complete = false;
        let fake = Arc::new(Fake::new(partial));
        open_fake(&mut visual, &fake, "C:\\big.iso");
        settle(&mut visual, "the report", |cx| has(cx, "Checksums"));
        let (_release, gate) = async_channel::bounded::<()>(1);
        *fake.gate.lock().unwrap() = Some(gate);
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("xray-hash-all", cx);
        });
        settle(&mut visual, "the whole file's hash", |cx| {
            has(cx, "Hashing the whole file…")
        });
        // F5 reads the file again while the whole of it is being hashed: that hash stops, and only the new read runs.
        visual.update(|window, cx| window.press("f5", cx));
        settle(&mut visual, "the new read", |_| {
            fake.inspected.lock().unwrap().len() == 3
        });
        assert_eq!(*fake.inspected.lock().unwrap(), [false, true, false]);
        assert_eq!(fake.stopped()[1..], [true, false]);
        assert_eq!(role_of(&mut visual, "Reading the file…"), Some(Role::Status));
    }

    #[gpui_kit::test]
    fn escape_closes_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        let fake = Arc::new(Fake::new(report(r"C:\f.bin")));
        open_fake(&mut visual, &fake, r"C:\f.bin");
        settle(&mut visual, "the report", |cx| has(cx, "Checksums"));
        visual.update(|window, cx| {
            assert!(window.focused(cx).is_some(), "focus moved into the dialog");
            window.render_frame(cx);
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn arabic_names_and_the_mirrored_layout_render(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx);
        testing::set_rtl(true);
        let path = "C:\\تنزيلات\\برنامج.exe";
        let fake = Arc::new(Fake::new(report(path)));
        open_fake(&mut visual, &fake, path);
        settle(&mut visual, "the Arabic report", |cx| has(cx, "File X-Ray: برنامج.exe"));
        settle(&mut visual, "the checksums", |cx| has(cx, "Checksums"));
        assert_eq!(role_of(&mut visual, "File X-Ray: برنامج.exe"), Some(Role::Group));
        testing::set_rtl(false);
    }
}
