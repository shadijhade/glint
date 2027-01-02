//! Passwords asked for or set: an archive's, and the one to compress with.
//!
//! An archive's password is kept by glint-core, encrypted in memory, until Glint forgets it (the explorer's `passwords` says
//! when that is). The password to compress with is never kept: it lives in the dialog's two boxes, which go with the
//! dialog.

use crate::components::segments::{Segment, segmented};
use crate::explorer::{Explorer, Subject};
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::{core_bridge, explorer, t, theme};
use glint_core::host::async_runtime::JoinError;
use glint_model::archives::CompressFormat;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_win::CallError;
use glint_win::security::secret::Secret;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

/// Why a password didn't open what it was tried on.
#[derive(Debug, thiserror::Error)]
pub enum UnlockError {
    #[error(transparent)]
    Archive(#[from] glint_core::archive::Error),
    /// Windows couldn't encrypt it, to keep it.
    #[error(transparent)]
    Windows(#[from] CallError),
    /// The call on core's runtime panicked or was stopped.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A boxed core call.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, UnlockError>> + Send>>;

/// The call into glint-core. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// Tries `password` on what `path` leads to in an archive (`archive_unlock`): kept if it opens it.
    fn unlock(&self, path: String, password: Secret) -> Fut<()>;
}

/// glint-core's archive passwords.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn unlock(&self, path: String, password: Secret) -> Fut<()> {
        Box::pin(async move { Ok(glint_core::archive::archive_unlock(path, password).await?) })
    }
}

/// Said by [`unlocks`] when a password opened something: what failed for want of one is read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unlocked;

/// Counts the passwords that opened something, and holds the call into core.
pub struct Unlocks {
    backend: Arc<dyn Backend>,
    count: usize,
}

impl EventEmitter<Unlocked> for Unlocks {}

impl Unlocks {
    /// How many passwords have opened something.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }
}

struct SharedUnlocks(Entity<Unlocks>);

impl Global for SharedUnlocks {}

/// Makes the shared model with `backend` (tests pass a fake). [`unlocks`] makes one on core if this was not called.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    let unlocks = cx.new(|_| Unlocks { backend, count: 0 });
    cx.set_global(SharedUnlocks(unlocks));
}

/// The shared model.
pub fn unlocks(cx: &mut App) -> Entity<Unlocks> {
    if let Some(shared) = cx.try_global::<SharedUnlocks>() {
        return shared.0.clone();
    }
    init_with(cx, Arc::new(CoreBackend));
    cx.global::<SharedUnlocks>().0.clone()
}

/// What runs once a password opened what it was for.
type OnUnlocked = Rc<dyn Fn(&mut Window, &mut App)>;

/// The password for what `path` leads to in an archive (a file in it, or an archive whose list of files is
/// encrypted), tried as it is given: kept once it opens it, until Glint forgets it. By default the folder
/// shown is read again after, without the locks (`PasswordForm`). The previews of an encrypted archive or file embed
/// it, and read again when [`unlocks`] emits [`Unlocked`].
pub struct PasswordForm {
    path: PathBuf,
    input: Entity<InputState>,
    unlocks: Entity<Unlocks>,
    busy: bool,
    error: Option<SharedString>,
    on_unlocked: OnUnlocked,
    _subscriptions: Vec<Subscription>,
}

impl PasswordForm {
    /// A form for `path` that reads the folder on screen again once it unlocks.
    pub fn new(path: impl Into<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_callback(path, reload_active_tab, window, cx)
    }

    /// A form for `path` that runs `on_unlocked` once it unlocks.
    pub fn with_callback(
        path: impl Into<PathBuf>,
        on_unlocked: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = password_box(t!("Password"), window, cx);
        let on_input = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        let unlocks = unlocks(cx);
        Self {
            path: path.into(),
            input,
            unlocks,
            busy: false,
            error: None,
            on_unlocked: Rc::new(on_unlocked),
            _subscriptions: vec![on_input],
        }
    }

    /// The password box, so the owner can focus it.
    #[must_use]
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    /// Tries the password.
    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value();
        if typed.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        // glint-core takes the path as text.
        let unlock = |password| self.unlocks.read(cx).backend.unlock(into_text(&self.path), password);
        let call = Secret::new(&typed).map(unlock);
        cx.spawn_in(window, async move |this, cx| {
            let result = match call {
                Ok(call) => core_bridge::call(call).await,
                Err(error) => Err(error.into()),
            };
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.input.update(cx, |input, cx| input.set_value("", window, cx));
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, Explorer::password_given);
                    }
                    this.unlocks.update(cx, |unlocks, cx| {
                        unlocks.count += 1;
                        cx.emit(Unlocked);
                        cx.notify();
                    });
                    // The form stays busy: what it was for goes away or reloads.
                    let on_unlocked = this.on_unlocked.clone();
                    on_unlocked(window, cx);
                }
                Err(reason) => {
                    this.error = Some(reason.to_string().into());
                    this.busy = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Reads the folder on screen again (`reload()`), the form's default once it unlocks.
fn reload_active_tab(_window: &mut Window, cx: &mut App) {
    if let Some(explorer) = explorer::try_explorer(cx) {
        explorer.update(cx, |explorer, cx| explorer.reload(None, cx).detach());
    }
}

impl Render for PasswordForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let empty = self.input.read(cx).value().is_empty();
        super::main_action(cx, !empty && !self.busy, PasswordForm::submit);
        col()
            .id("password-form")
            .w_full()
            .max_w(space(72.))
            .gap(space(1.5))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                align_row(1.5)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_key_down(clears_on_escape(&self.input))
                            .child(Input::new(&self.input).aria_label(t!("Password"))),
                    )
                    .child(
                        Button::new("password-open")
                            .primary()
                            .label(t!("Open"))
                            .when(!self.busy, |b| b.icon(IconName::KeyRound))
                            .loading(self.busy)
                            .disabled(empty || self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .id("password-error")
                        .tells(Role::Alert, error.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_color(t.destructive)
                        .child(error),
                )
            })
    }
}

/// "“name” is password-protected": a form for `path`, then `retry` once it opens (`PasswordDialog`).
pub struct PasswordDialog {
    title: SharedString,
    form: Entity<PasswordForm>,
}

impl Render for PasswordDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter outside the box is the form's Open.
        let form = self.form.clone();
        let can = {
            let form = form.read(cx);
            !form.input().read(cx).value().is_empty()
        };
        super::main_action(cx, can, move |_, window, cx| {
            form.update(cx, |form, cx| form.submit(window, cx));
        });
        // As many minutes as the explorer's `KEPT_FOR`.
        let kept = t!(
            "The password is forgotten when Glint's window closes, when the PC sleeps, and after 15 minutes without use."
        );
        col()
            .id("password-dialog")
            .role(Role::Group)
            .aria_label(spoken(self.title.clone()))
            .aria_description(kept.clone())
            .test_support()
            // Room for the ring around the box, which is the last row.
            .pb(px(3.))
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(kept),
            )
            .child(self.form.clone())
    }
}

/// Asks for the password of what `path` leads to in an archive, then runs `retry`.
pub fn ask_archive_password(
    window: &mut Window,
    cx: &mut App,
    path: PathBuf,
    retry: impl Fn(&mut Window, &mut App) + 'static,
) {
    // The name is only shown.
    let name = base_name(&into_text(&path)).to_string();
    // The dialog is made of the form, which closes it.
    let view = cx.reserve_entity::<PasswordDialog>();
    let dialog = view.entity_id();
    let form = cx.new(|cx| {
        PasswordForm::with_callback(
            path,
            move |window, cx| {
                super::close(dialog, window, cx);
                retry(window, cx);
            },
            window,
            cx,
        )
    });
    let input = form.read(cx).input().clone();
    let title = t!("“{name}” is password-protected", name = isolate(name));
    let view = cx.insert_entity(view, |_| PasswordDialog {
        title: title.clone(),
        form,
    });
    super::show(window, cx, title, px(384.), view);
    input.update(cx, |input, cx| input.focus(window, cx));
}

/// Answers `Notice::ArchivePassword`: asks for the password of `location`, then opens it again in `tab`,
/// selecting `select` (what `navigate` was doing when it failed).
pub fn ask_for_notice(
    window: &mut Window,
    cx: &mut App,
    location: Location,
    tab: explorer::TabId,
    select: Option<Vec<PathBuf>>,
) {
    let path = location.to_path_buf();
    ask_archive_password(window, cx, path, move |_, cx| {
        if let Some(explorer) = explorer::try_explorer(cx) {
            let options = explorer::NavOptions {
                select: select.clone(),
                tab: Some(tab),
                ..Default::default()
            };
            explorer.update(cx, |explorer, cx| explorer.navigate(location.clone(), options, cx));
        }
    });
}

/// The formats the dialog offers, as it offers them: AES-256 in a 7z (its file names are encrypted too) or in a zip
/// (its file names can be read without the password). A tar.zst can't have a password.
const PASSWORD_FORMATS: [CompressFormat; 2] = [CompressFormat::SevenZ, CompressFormat::Zip];

/// A format's choice in the dialog.
fn format_label(format: CompressFormat) -> SharedString {
    match format {
        CompressFormat::SevenZ => t!("7z (names hidden too)"),
        CompressFormat::Zip => t!("zip (names show)"),
        // Never offered (`PASSWORD_FORMATS`).
        CompressFormat::TarZst => t!("tar.zst file"),
    }
}

/// What runs when Compress is pressed: the format and the password.
type RunCompress = Rc<dyn Fn(CompressFormat, Secret, &mut Window, &mut App)>;

/// Compress with a password: the format, the password asked twice, and never kept (`CompressPasswordDialog`).
pub struct CompressPasswordDialog {
    format: CompressFormat,
    password: Entity<InputState>,
    again: Entity<InputState>,
    /// Why Windows couldn't encrypt the password, when it was to be handed over.
    error: Option<SharedString>,
    run: RunCompress,
    _subscriptions: Vec<Subscription>,
}

impl CompressPasswordDialog {
    /// A dialog that calls `run(format, password, ..)` on Compress, starting with `format` chosen, or a 7z where
    /// `format` can't have a password.
    pub fn new(
        format: CompressFormat,
        run: impl Fn(CompressFormat, Secret, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = password_box(t!("Password"), window, cx);
        let again = password_box(t!("The password again"), window, cx);
        let mut subscriptions = Vec::new();
        for input in [&password, &again] {
            subscriptions.push(
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    _ => {}
                }),
            );
        }
        Self {
            format: if format.can_have_password() {
                format
            } else {
                CompressFormat::SevenZ
            },
            password,
            again,
            error: None,
            run: Rc::new(run),
            _subscriptions: subscriptions,
        }
    }

    /// The first box, for focusing.
    #[must_use]
    pub fn password_input(&self) -> &Entity<InputState> {
        &self.password
    }

    /// The second box.
    #[cfg(test)]
    #[must_use]
    pub fn again_input(&self) -> &Entity<InputState> {
        &self.again
    }

    /// Both boxes hold the same, non-empty password.
    fn ready(&self, cx: &App) -> bool {
        let password = self.password.read(cx).value();
        !password.is_empty() && password == self.again.read(cx).value()
    }

    /// Compresses, if the two passwords are the same.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let password = match Secret::new(&self.password.read(cx).value()) {
            Ok(password) => password,
            Err(error) => {
                self.error = Some(error.to_string().into());
                cx.notify();
                return;
            }
        };
        let format = self.format;
        let run = self.run.clone();
        window.close_dialog(cx);
        run(format, password, window, cx);
    }
}

impl Render for CompressPasswordDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let again = self.again.read(cx).value();
        let mismatch = !again.is_empty() && again != self.password.read(cx).value();
        let trouble = if mismatch {
            Some(t!("The two aren't the same."))
        } else {
            self.error.clone()
        };
        let ready = self.ready(cx);
        super::main_action(cx, ready, CompressPasswordDialog::submit);
        let this = cx.weak_entity();
        let formats = segmented(
            "compress-format",
            t!("Format"),
            &self.format,
            PASSWORD_FORMATS
                .map(|format| Segment::new(format, format_label(format)))
                .into(),
            move |format, _, cx| {
                this.update(cx, |this, cx| {
                    this.format = format;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        col()
            .id("compress-password")
            .role(Role::Group)
            .aria_label(t!("Compress with a password"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "AES-256. Glint doesn't keep the password: without it, nothing in the archive can be read."
                    )),
            )
            .child(row_start().child(formats))
            .child(Input::new(&self.password).aria_label(t!("Password")))
            .child(Input::new(&self.again).aria_label(t!("The password again")))
            .when_some(trouble, |this, trouble| {
                this.child(
                    div()
                        .id("compress-trouble")
                        .tells(Role::Alert, trouble.clone())
                        .test_support()
                        .text_size(theme::size::XS)
                        .text_color(t.destructive)
                        .child(trouble),
                )
            })
            .child(super::last_line([
                super::cancel_button("compress-cancel"),
                Button::new("compress-go")
                    .primary()
                    .label(t!("Compress"))
                    .disabled(!ready)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ]))
    }
}

/// Asks for a password to compress `what` with, then calls `run(format, password)`, which starts the compression:
/// "Compress to > With a password…" (`MenuEvent::CompressWithPassword`, after the secrets check). `format` is the one
/// chosen to start with.
pub fn ask_compress_password(
    window: &mut Window,
    cx: &mut App,
    what: &Subject,
    format: CompressFormat,
    run: impl Fn(CompressFormat, Secret, &mut Window, &mut App) + 'static,
) {
    let view = cx.new(|cx| CompressPasswordDialog::new(format, run, window, cx));
    let input = view.read(cx).password_input().clone();
    super::show(window, cx, compress_title(what), px(384.), view);
    input.update(cx, |input, cx| input.focus(window, cx));
}

/// The title of the dialog that asks for a password to compress `what` with, which names one item in the sentence's
/// own quotes or counts several.
fn compress_title(what: &Subject) -> SharedString {
    match what {
        Subject::One(name) => t!("Compress “{name}” with a password", name = isolate(name.clone())),
        Subject::Many(count) => t!("Compress {what} with a password", what = plural(*count, "item")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::FakeDisk;
    use crate::testing::{self, Host, has, role_of, type_into};
    use glint_win::memory::testing::{MadeUp, Trace, leave_on_the_stack};
    use gpui_kit::accesskit::Live;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;
    use std::sync::Mutex;
    use std::time::Duration;

    /// One item is named in quotes that are part of the sentence, so each language writes its own; several are
    /// counted. The name went in English quotes into the sentence worded for a count.
    #[test]
    fn the_title_quotes_one_name_and_counts_several() {
        use glint_model::i18n::{Language, speaking};
        let _guard = testing::lock();
        let one = Subject::One("report.docx".into());
        assert_eq!(compress_title(&one), "Compress “report.docx” with a password");
        assert_eq!(compress_title(&Subject::Many(3)), "Compress 3 items with a password");
        // Spanish, Portuguese and Vietnamese quote a name as English does, so nothing could be told from them here.
        for language in [
            Language::De,
            Language::Ar,
            Language::ZhHans,
            Language::Ru,
            Language::Pl,
            Language::He,
            Language::Uk,
        ] {
            // The count's sentence is the one the catalogs word already.
            let counted = speaking(language, || compress_title(&Subject::Many(3)));
            assert!(!counted.starts_with("Compress"), "{counted}");
            // The name isn't glued in English quotes into that sentence.
            let glued = speaking(language, || {
                t!("Compress {what} with a password", what = "“report.docx”")
            });
            assert_ne!(speaking(language, || compress_title(&one)), glued);
        }
    }

    /// A backend that opens with one password and records what it was asked.
    struct Fake {
        right: &'static str,
        asked: Mutex<Vec<(String, String)>>,
    }

    impl Backend for Fake {
        fn unlock(&self, path: String, password: Secret) -> Fut<()> {
            let password = password.reveal().unwrap().to_string();
            if let Ok(mut asked) = self.asked.lock() {
                asked.push((path, password.clone()));
            }
            let right = self.right;
            Box::pin(async move {
                if password == right {
                    Ok(())
                } else {
                    Err(UnlockError::Archive(
                        glint_core::archive::Failure::WrongPassword(String::new()).into(),
                    ))
                }
            })
        }
    }

    fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
        testing::settle(cx, "the password dialog's state", done);
    }

    fn window(cx: &mut TestAppContext, right: &'static str) -> (VisualTestContext, Arc<Fake>) {
        cx.update(testing::init);
        let fake = Arc::new(Fake {
            right,
            asked: Mutex::new(Vec::new()),
        });
        let backend: Arc<dyn Backend> = fake.clone();
        cx.update(|cx| init_with(cx, backend));
        (testing::open_window(cx, |_, cx| cx.new(|_| Host)).0, fake)
    }

    #[test]
    fn the_icons_this_file_draws_are_embedded() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        let path = IconName::KeyRound.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }

    #[gpui_kit::test]
    fn the_dialog_asks_tries_and_says_when_the_password_is_wrong(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, fake) = window(cx, "s3cret");
        let retried = Rc::new(RefCell::new(0));
        let counted = retried.clone();
        visual.update(|window, cx| {
            ask_archive_password(window, cx, "C:\\a\\locked.7z".into(), move |_, _| {
                *counted.borrow_mut() += 1;
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
        assert_eq!(
            role_of(&mut visual, "“locked.7z” is password-protected"),
            Some(Role::Group)
        );
        // Bug: it said that Glint keeps the password until it closes, which in the tray can be days.
        let kept = format!("after {} minutes without use.", explorer::KEPT_FOR.as_secs() / 60);
        let dialog = testing::by_id(&mut visual, "password-dialog");
        assert!(
            dialog.description().is_some_and(|said| said.ends_with(&kept)),
            "{dialog:?}"
        );
        // The box is named, and Open waits for something typed.
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("password-open").disabled(), Some(true));
        });
        // Find the form's box through the shared model's last use: type via the focused input.
        visual.update(|window, cx| {
            window.press("ctrl-a", cx);
            window.input("wrong", cx);
            window.press("enter", cx);
        });
        settle(&mut visual, |cx| has(cx, "The password doesn't open it."));
        // Bug: it was only to be seen, and the dialog seemed not to answer.
        let refused = testing::by_id(&mut visual, "password-error");
        assert_eq!(refused.label(), Some("The password doesn't open it."));
        assert_eq!(
            (refused.role(), refused.live()),
            (Some(Role::Alert), Some(Live::Polite))
        );
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "a wrong password keeps the dialog"));
        visual.update(|window, cx| {
            window.press("ctrl-a", cx);
            window.input("s3cret", cx);
            window.press("enter", cx);
        });
        settle(&mut visual, |_| *retried.borrow() == 1);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the right one closes it"));
        let asked = fake.asked.lock().map(|a| a.clone()).unwrap_or_default();
        assert_eq!(
            asked,
            vec![
                ("C:\\a\\locked.7z".to_string(), "wrong".to_string()),
                ("C:\\a\\locked.7z".to_string(), "s3cret".to_string())
            ]
        );
        // The count of passwords that opened something went up once, for whoever reads again.
        let unlocks = visual.update(|_, cx| unlocks(cx));
        assert_eq!(unlocks.read_with(&visual, |u, _| u.count()), 1);
    }

    #[gpui_kit::test]
    fn a_question_that_comes_up_while_the_password_is_tried_stays_when_the_dialog_closes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "s3cret");
        let retried = Rc::new(RefCell::new(0));
        let counted = retried.clone();
        visual.update(|window, cx| {
            ask_archive_password(window, cx, "C:\\a\\locked.7z".into(), move |_, _| {
                *counted.borrow_mut() += 1;
            });
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.input("s3cret", cx);
            window.press("enter", cx);
            crate::dialogs::interrupt(window, cx);
        });
        settle(&mut visual, |_| *retried.borrow() == 1);
        assert!(has(&mut visual, "Sure?"));
        assert!(!has(&mut visual, "“locked.7z” is password-protected"));
    }

    #[gpui_kit::test]
    fn the_form_alone_waits_for_a_password_and_calls_back_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let done = Rc::new(RefCell::new(0));
        let counted = done.clone();
        cx.update(testing::init);
        let fake = Arc::new(Fake {
            right: "pw",
            asked: Mutex::new(Vec::new()),
        });
        let backend: Arc<dyn Backend> = fake;
        cx.update(|cx| init_with(cx, backend));
        // The form is the window's content, so typing reaches its box.
        let (mut visual, form) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| PasswordForm::with_callback(r"C:\x.zip", move |_, _| *counted.borrow_mut() += 1, window, cx))
        });
        let input = form.read_with(&visual, |f, _| f.input().clone());
        // Submitting nothing does nothing.
        visual.update(|window, cx| form.update(cx, |f, cx| f.submit(window, cx)));
        visual.run_until_parked();
        assert_eq!(*done.borrow(), 0);
        type_into(&mut visual, &input, "pw");
        visual.update(|window, cx| form.update(cx, |f, cx| f.submit(window, cx)));
        settle(&mut visual, |_| *done.borrow() == 1);
    }

    /// What opened it is glint-core's to keep, until the explorer has it forgotten.
    #[gpui_kit::test]
    fn a_password_is_out_of_the_box_and_will_be_forgotten_once_it_opens_something(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "s3cret");
        let disk = FakeDisk::new();
        visual.update(|_, cx| explorer::init_with(cx, disk.source()));
        let form = visual.update(|window, cx| {
            let form = cx.new(|cx| PasswordForm::with_callback(r"C:\x.zip", |_, _| {}, window, cx));
            crate::dialogs::show(window, cx, "Password".into(), px(384.), form.clone());
            form
        });
        let input = form.read_with(&visual, |form, _| form.input().clone());
        for (typed, opens) in [("wrong", false), ("s3cret", true)] {
            type_into(&mut visual, &input, typed);
            visual.update(|window, cx| form.update(cx, |form, cx| form.submit(window, cx)));
            settle(&mut visual, |cx| {
                let (unlocks, form) = cx.update(|_, cx| (unlocks(cx).read(cx).count(), form.read(cx).error.is_some()));
                if opens { unlocks == 1 } else { form }
            });
            let left = input.read_with(&visual, |input, _| input.value().to_string());
            assert_eq!(left, if opens { "" } else { typed }, "a wrong one can be corrected");
            visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::forget_passwords));
            assert_eq!(disk.forgettings().len(), usize::from(opens));
        }
    }

    /// A backend that every password is the right one for.
    struct Opens;

    impl Backend for Opens {
        fn unlock(&self, _: String, password: Secret) -> Fut<()> {
            let read = password.reveal().map(drop);
            Box::pin(async move { Ok(read?) })
        }
    }

    /// Types a password into the box that has the keyboard, and presses Enter. Once `gone` says that the box isn't there
    /// any more, nothing of the password is in memory either.
    fn leaves_nothing_in_memory(visual: &mut VisualTestContext, gone: impl FnMut(&mut VisualTestContext) -> bool) {
        let typed = MadeUp::new(0);
        // Its first letters are in all that was in the box from then on.
        let traces = Trace::of_text(typed.get(..10).unwrap());
        let found = || traces.each_ref().map(Trace::count);
        visual.update(|window, cx| {
            window.render_frame(cx);
            for letter in typed.chars() {
                window.input(letter.encode_utf8(&mut [0; 4]), cx);
                window.render_frame(cx);
            }
        });
        assert!(found()[0] > 1, "it is in the box");
        // A window's views are in one another, and drawing them goes far deeper than here.
        leave_on_the_stack(&typed, 512 << 10);
        visual.update(|window, cx| window.press("enter", cx));
        settle(visual, gone);
        visual.executor().advance_clock(Duration::from_secs(2));
        visual.run_until_parked();
        assert_eq!(found(), [1, 0], "where this test has it, and nowhere else");
    }

    /// Bug: every letter that was typed left another copy behind, in the box, its undo and what was drawn of it.
    #[gpui_kit::test]
    fn a_typed_password_is_nowhere_in_memory_once_the_dialog_has_closed(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "");
        visual.update(|window, cx| {
            init_with(cx, Arc::new(Opens));
            ask_archive_password(window, cx, r"C:\a\locked.7z".into(), |_, _| {});
        });
        visual.run_until_parked();
        leaves_nothing_in_memory(&mut visual, |cx| !cx.update(WindowExt::has_active_dialog));
    }

    /// A form in a view of its own, which goes once the password opens something, as in a preview.
    struct InPlace(Option<Entity<PasswordForm>>);

    impl Render for InPlace {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children(self.0.clone())
        }
    }

    /// Bug: the window kept the box that had the keyboard last, long after the preview showed the file instead.
    #[gpui_kit::test]
    fn a_box_that_goes_while_it_has_the_keyboard_leaves_nothing_in_memory_either(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| init_with(cx, Arc::new(Opens)));
        let (mut visual, view) = testing::open_window(cx, |window, cx| {
            cx.new(|cx: &mut Context<InPlace>| {
                let view = cx.weak_entity();
                let goes = move |_: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| {
                        view.0 = None;
                        cx.notify();
                    })
                    .ok();
                };
                InPlace(Some(cx.new(|cx| {
                    PasswordForm::with_callback(r"C:\a\locked.zip", goes, window, cx)
                })))
            })
        });
        let input = view.read_with(&visual, |view, cx| {
            view.0.as_ref().map(|form| form.read(cx).input().downgrade()).unwrap()
        });
        visual.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)).unwrap());
        visual.run_until_parked();
        leaves_nothing_in_memory(&mut visual, |_| input.upgrade().is_none());
    }

    #[gpui_kit::test]
    fn compress_waits_for_two_matching_passwords_and_hands_them_over(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "");
        let got: Rc<RefCell<Vec<(CompressFormat, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = got.clone();
        let view = visual.update(|window, cx| {
            let view = cx.new(|cx| {
                let sink = sink.clone();
                CompressPasswordDialog::new(
                    CompressFormat::Zip,
                    move |format, password, _, _| {
                        let password = password.reveal().unwrap().to_string();
                        sink.borrow_mut().push((format, password));
                    },
                    window,
                    cx,
                )
            });
            crate::dialogs::show(
                window,
                cx,
                t!("Compress {what} with a password", what = "3 items"),
                px(384.),
                view.clone(),
            );
            view
        });
        visual.run_until_parked();
        let (first, second) = view.read_with(&visual, |v, _| (v.password_input().clone(), v.again_input().clone()));
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("compress-go").disabled(), Some(true));
        });
        assert_eq!(role_of(&mut visual, "Format"), Some(Role::RadioGroup));
        assert_eq!(role_of(&mut visual, "zip (names show)"), Some(Role::RadioButton));
        type_into(&mut visual, &first, "kalimat-sirr");
        type_into(&mut visual, &second, "kalimat");
        assert_eq!(role_of(&mut visual, "The two aren't the same."), Some(Role::Alert));
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("compress-go").disabled(), Some(true));
        });
        // Enter on a mismatch does nothing.
        visual.update(|window, cx| window.press("enter", cx));
        visual.run_until_parked();
        assert!(got.borrow().is_empty());
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "Enter on a mismatch keeps it open"));
        type_into(&mut visual, &second, "kalimat-sirr");
        assert!(!has(&mut visual, "The two aren't the same."));
        // Pick 7z, then Compress.
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("compress-format-0", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("compress-go", cx);
        });
        visual.run_until_parked();
        assert_eq!(
            *got.borrow(),
            vec![(CompressFormat::SevenZ, "kalimat-sirr".to_string())]
        );
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    /// The dialog offers only the formats a password can protect, and starts on a 7z when asked to start on one it
    /// can't.
    #[gpui_kit::test]
    fn a_format_without_a_password_is_never_offered(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "");
        let view = visual.update(|window, cx| {
            let view = cx.new(|cx| CompressPasswordDialog::new(CompressFormat::TarZst, |_, _, _, _| {}, window, cx));
            crate::dialogs::show(window, cx, "Compress".into(), px(384.), view.clone());
            view
        });
        visual.run_until_parked();
        assert_eq!(view.read_with(&visual, |v, _| v.format), CompressFormat::SevenZ);
        assert!(has(&mut visual, "7z (names hidden too)") && has(&mut visual, "zip (names show)"));
        assert!(!has(&mut visual, "tar.zst file"));
    }

    #[gpui_kit::test]
    fn arabic_names_and_the_mirrored_layout_render_and_escape_closes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = window(cx, "x");
        testing::set_rtl(true);
        visual.update(|window, cx| ask_archive_password(window, cx, "C:\\ملفات\\أرشيف.7z".into(), |_, _| {}));
        visual.run_until_parked();
        // Drawn isolated; the accessible name has no direction controls.
        assert_eq!(
            role_of(&mut visual, "“أرشيف.7z” is password-protected"),
            Some(Role::Group)
        );
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx));
            window.render_frame(cx);
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Escape closes it"));
        visual.update(|window, cx| {
            let report = Subject::One("ملف التقرير".into());
            ask_compress_password(window, cx, &report, CompressFormat::SevenZ, |_, _, _, _| {});
        });
        visual.run_until_parked();
        assert!(has(&mut visual, "Compress with a password"));
        testing::set_rtl(false);
    }
}
