//! Adding and editing a connection to a Windows share (`\\nas\photos`) or to everything a server shares (`\\nas`), and
//! removing one.
//!
//! [`open_add`], [`open_edit`] (by id), [`remove_remote`] and [`sign_in_to_share`] open the dialogs. [`Form`] is the
//! form's model, [`RemoteDialog`] its view, and [`Backend`] the test and the secrets in Credential Manager.
//!
//! The connections are kept by `persistence::try_update_app` before their secrets are kept or forgotten, so a window
//! that may not change them (a secondary one) touches no secret. [`push_to_core`] sends them to core after every
//! change made here, at start, and whenever `AppState.remotes` changes elsewhere. A removed connection's tabs leave
//! through `Explorer::leave_place`.

use super::action_run::{CoreError, Fut};
use crate::components::sidebar::hidden;
use crate::kit::prelude::*;
use crate::notices::kept::{self, Change};
use crate::persistence::NotChanged;
use crate::{core_bridge, explorer, persistence, t, theme};
use glint_core::remote::smb::Connected;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::base_name;
use glint_model::sidebar::SidebarSection;
use glint_model::store::RemoteConnection;
use std::rc::Rc;
use std::sync::Arc;

/// What the dialog asks of the PC. [`CoreBackend`] is the real one; tests give a fake.
pub trait Backend: Send + Sync {
    /// Tries a connection as it is typed: `secret` is what was typed, or (`None`) the one kept; what is there, or why
    /// it didn't connect (`remote_test`).
    fn test(&self, connection: RemoteConnection, secret: Option<String>) -> Fut<Connected, CoreError>;
    /// Whether a connection has a secret kept in Credential Manager (`remote_secret_saved`).
    fn secret_saved(&self, id: String) -> Fut<bool, CoreError>;
    /// Keeps a connection's secret (`remote_secret_set`).
    fn secret_set(&self, id: String, secret: String) -> Fut<(), CoreError>;
    /// Forgets a connection's secret (`remote_secret_delete`).
    fn secret_delete(&self, id: String) -> Fut<(), CoreError>;
}

/// core's connection for a saved one.
fn to_core(connection: &RemoteConnection) -> glint_core::remote::Connection {
    glint_core::remote::Connection {
        id: connection.id.clone(),
        endpoint: connection.endpoint.clone(),
        user: connection.user.clone(),
    }
}

/// glint-core's connections.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn test(&self, connection: RemoteConnection, secret: Option<String>) -> Fut<Connected, CoreError> {
        let trying = glint_core::remote::remote_test(to_core(&connection), secret);
        core_bridge::call(async move { trying.await.map_err(CoreError::failed) })
    }

    fn secret_saved(&self, id: String) -> Fut<bool, CoreError> {
        core_bridge::call(async move { glint_core::remote::remote_secret_saved(&id).map_err(CoreError::failed) })
    }

    fn secret_set(&self, id: String, secret: String) -> Fut<(), CoreError> {
        core_bridge::call(async move { glint_core::remote::remote_secret_set(&id, &secret).map_err(CoreError::failed) })
    }

    fn secret_delete(&self, id: String) -> Fut<(), CoreError> {
        core_bridge::call(async move { glint_core::remote::remote_secret_delete(&id).map_err(CoreError::failed) })
    }
}

struct SharedBackend(Arc<dyn Backend>);

impl Global for SharedBackend {}

/// Sets the backend the dialogs use (tests pass a fake). [`backend`] makes core's if this was never called.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    cx.set_global(SharedBackend(backend));
}

/// The backend in use.
pub fn backend(cx: &mut App) -> Arc<dyn Backend> {
    if let Some(shared) = cx.try_global::<SharedBackend>() {
        return shared.0.clone();
    }
    let backend: Arc<dyn Backend> = Arc::new(CoreBackend);
    init_with(cx, backend.clone());
    backend
}

/// Tells core the connections there are now. The call runs on core's runtime, so the UI thread doesn't wait on its
/// lock.
pub fn push_to_core(cx: &App) {
    let all: Vec<glint_core::remote::Connection> = persistence::app(cx)
        .map(|app| app.remotes.iter().map(to_core).collect())
        .unwrap_or_default();
    // The call is made as it is spawned; the answer (there is none) isn't waited for.
    drop(glint_core::host::async_runtime::spawn(async move {
        glint_core::remote::remote_configure(all);
    }));
}

/// What a test that connected found, in words.
fn connected_text(connected: Connected) -> SharedString {
    match connected {
        Connected::Share { items: 0 } => t!("Connected: there's nothing there yet"),
        Connected::Share { items } => t!("Connected: {items} at its top", items = plural(items, "item")),
        Connected::Server { shares: 0 } => t!("Connected: it shares no folders"),
        Connected::Server { shares } => t!("Connected: it shares {folders}", folders = plural(shares, "folder")),
    }
}

/// A new connection's id, made from its name: lower-case letters and digits with single dashes, at most 32
/// characters, and a number added when `taken` has it. An accented letter becomes a dash, which only matters for a
/// name that has one.
#[must_use]
pub fn remote_id(name: &str, taken: &[String]) -> String {
    let mut base = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            base.push(ch);
        } else if !base.ends_with('-') {
            base.push('-');
        }
    }
    let base: String = base.trim_matches('-').chars().take(32).collect();
    let base = base.trim_matches('-').to_string();
    let base = if base.is_empty() { "remote".to_string() } else { base };
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        let suffix = format!("-{n}");
        // The number counts toward the 32 characters: the name gives way so the whole stays within them.
        let keep = 32usize.saturating_sub(suffix.len());
        let shortened: String = base.chars().take(keep).collect();
        id = format!("{}{suffix}", shortened.trim_end_matches('-'));
        n += 1;
    }
    id
}

/// What runs once a connection is gone.
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// Removes a connection (asking first): its secret leaves Credential Manager, its tabs go to This PC. Nothing on
/// the share changes.
pub fn remove_remote(window: &mut Window, cx: &mut App, id: &str) {
    remove_remote_then(window, cx, id, |_, _| {});
}

/// [`remove_remote`], and `then` runs once the connection is gone (the form closes itself).
pub fn remove_remote_then(window: &mut Window, cx: &mut App, id: &str, then: impl Fn(&mut Window, &mut App) + 'static) {
    let backend = backend(cx);
    remove_with(window, cx, backend, id, Rc::new(then));
}

/// [`remove_remote_then`] with a backend of your own.
pub fn remove_with(window: &mut Window, cx: &mut App, backend: Arc<dyn Backend>, id: &str, then: Then) {
    let Some(remote) = persistence::app(cx).and_then(|app| app.remotes.iter().find(|r| r.id == id).cloned()) else {
        return;
    };
    let message = t!(
        "Remove the connection “{name}”? Its secret goes from Credential Manager; nothing on it changes.",
        name = remote.name
    );
    super::confirm(
        window,
        cx,
        t!("Remove the connection"),
        message,
        t!("Remove"),
        super::Question::Danger,
        move |window, cx| finish_removal(window, cx, &*backend, remote.clone(), then.clone()),
    );
}

/// Drops the connection, sends its tabs to This PC and forgets its secret. A connection that can't be dropped here
/// keeps its secret, and `window` says why.
fn finish_removal(window: &mut Window, cx: &mut App, backend: &dyn Backend, remote: RemoteConnection, then: Then) {
    if !kept::make(Change::RemoveConnection, window, cx, |app| {
        app.remove_remote(&remote.id);
    }) {
        return;
    }
    // Core signs out of a share whose connection went (remote/smb.rs).
    push_to_core(cx);
    if let Some(tabs) = explorer::try_explorer(cx) {
        tabs.update(cx, |e, cx| e.leave_place(&remote.endpoint, cx));
    }
    let forgetting = backend.secret_delete(remote.id);
    window
        .spawn(cx, async move |cx| {
            let forgotten = forgetting.await;
            cx.update(|window, cx| {
                // The connection is gone all the same. Its secret is still in Credential Manager, and the person is
                // warned.
                if let Err(error) = forgotten {
                    window.push_notification(
                        Notification::warning(error.to_string())
                            .title(t!("Couldn't take the secret out of Credential Manager")),
                        cx,
                    );
                }
                then(window, cx);
            })
            .ok();
        })
        .detach();
}

/// The form's text boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Endpoint,
    User,
    Secret,
}

impl Field {
    /// Every box, in the order they are made.
    pub const ALL: [Field; 4] = [Field::Name, Field::Endpoint, Field::User, Field::Secret];
}

/// How a test of the connection stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Test {
    /// Connecting…
    Running,
    /// Connected, and found this.
    Ok(Connected),
    /// Why it didn't connect.
    Failed(CoreError),
}

/// What the form emits to the view.
#[derive(Clone, Debug, PartialEq)]
pub enum FormEvent {
    /// Saved, its secret kept: close, and (for a new one) open it.
    Saved(Box<RemoteConnection>),
    /// The connection couldn't be kept here, so nothing was saved and no secret was kept.
    NotKept(NotChanged),
    /// The secret couldn't be kept in Credential Manager, so nothing was saved.
    SecretFailed(CoreError),
}

/// A connection being added or edited: what is typed, the test, and saving.
pub struct Form {
    backend: Arc<dyn Backend>,
    editing: Option<RemoteConnection>,
    texts: [String; 4],
    /// A secret is kept in Credential Manager for the connection being edited.
    kept: bool,
    test: Option<Test>,
    /// Counts edits, so the answer of a test of an earlier state is dropped.
    serial: u64,
    taken_ids: Vec<String>,
    /// A save is under way: Save is ignored (and shown disabled) until it fails, so two quick presses can't keep
    /// the secret twice, say "Saved" twice or close the dialog from under the second.
    saving: bool,
}

impl EventEmitter<FormEvent> for Form {}

impl Form {
    /// A form for a new connection (`editing` None) or for editing one.
    pub fn new(
        backend: Arc<dyn Backend>,
        editing: Option<RemoteConnection>,
        taken_ids: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut texts: [String; 4] = Default::default();
        if let Some(r) = &editing {
            texts[Field::Name as usize].clone_from(&r.name);
            texts[Field::Endpoint as usize].clone_from(&r.endpoint);
            texts[Field::User as usize].clone_from(&r.user);
        }
        let asking = editing.as_ref().map(|r| backend.secret_saved(r.id.clone()));
        let this = Self {
            backend,
            editing,
            texts,
            kept: false,
            test: None,
            serial: 0,
            taken_ids,
            saving: false,
        };
        if let Some(asking) = asking {
            cx.spawn(async move |this, cx| {
                // A secret Credential Manager can't say anything about counts as kept: a test then asks core for the
                // kept one, which says why it can't be read, instead of trying an empty password on the share.
                let kept = asking.await.unwrap_or(true);
                this.update(cx, |this, cx| {
                    this.kept = kept;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        this
    }

    /// The connection being edited.
    #[must_use]
    pub fn editing(&self) -> Option<&RemoteConnection> {
        self.editing.as_ref()
    }

    /// Whether a secret is kept for the connection being edited.
    #[must_use]
    pub fn kept(&self) -> bool {
        self.kept
    }

    /// How the test stands.
    #[must_use]
    pub fn test(&self) -> Option<&Test> {
        self.test.as_ref()
    }

    /// What is typed in a box.
    #[must_use]
    pub fn text(&self, field: Field) -> &str {
        &self.texts[field as usize]
    }

    fn forget_test(&mut self) {
        self.serial += 1;
        self.test = None;
    }

    /// A box changed (`change`).
    pub fn set_text(&mut self, field: Field, text: String, cx: &mut Context<Self>) {
        if self.texts[field as usize] == text {
            return;
        }
        self.texts[field as usize] = text;
        self.forget_test();
        cx.notify();
    }

    /// A new connection for `place`, a share (`\\nas\photos`) or a server (`\\nas`), named after it.
    pub fn preset_place(&mut self, place: &str) {
        self.texts[Field::Endpoint as usize] = place.to_string();
        self.texts[Field::Name as usize] = base_name(place).to_string();
    }

    /// A save is under way.
    #[must_use]
    pub fn saving(&self) -> bool {
        self.saving
    }

    /// A name, and an address that names a share or a server (`ready`).
    #[must_use]
    pub fn ready(&self) -> bool {
        !self.text(Field::Name).trim().is_empty()
            && glint_core::remote::smb::address(self.text(Field::Endpoint)).is_some()
    }

    /// The connection as typed (`connection`).
    #[must_use]
    pub fn connection(&self) -> RemoteConnection {
        let trimmed = |field: Field| self.text(field).trim().to_string();
        let name = trimmed(Field::Name);
        RemoteConnection {
            id: match &self.editing {
                Some(r) => r.id.clone(),
                None => remote_id(&name, &self.taken_ids),
            },
            name,
            // A share's address as Glint's path for it (`smb://nas/photos` is `\\nas\photos`).
            endpoint: glint_core::remote::smb::address(self.text(Field::Endpoint))
                .unwrap_or_else(|| trimmed(Field::Endpoint)),
            user: trimmed(Field::User),
        }
    }

    /// What is typed, or (editing, nothing typed) the secret kept: `None` (`typed`).
    #[must_use]
    pub fn typed_secret(&self) -> Option<String> {
        let secret = self.text(Field::Secret);
        if !secret.is_empty() {
            Some(secret.to_string())
        } else if self.editing.is_some() && self.kept {
            None
        } else {
            Some(String::new())
        }
    }

    /// Tries the connection as typed.
    pub fn run_test(&mut self, cx: &mut Context<Self>) {
        self.forget_test();
        self.test = Some(Test::Running);
        cx.notify();
        let serial = self.serial;
        let asking = self.backend.test(self.connection(), self.typed_secret());
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            this.update(cx, |this, cx| {
                if this.serial != serial {
                    return;
                }
                this.test = Some(match answer {
                    Ok(connected) => Test::Ok(connected),
                    Err(error) => Test::Failed(error),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Keeps the connection, then the secret typed in Credential Manager, and says it is saved (`save`). A connection
    /// that can't be kept here keeps no secret, and one whose secret can't be kept is put back as it was.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if !self.ready() || self.saving {
            return;
        }
        let made = self.connection();
        let before = persistence::app(cx).and_then(|app| app.remotes.iter().find(|r| r.id == made.id).cloned());
        if let Err(why) = persistence::try_update_app(cx, |app| app.save_remote(made.clone())) {
            cx.emit(FormEvent::NotKept(why));
            return;
        }
        push_to_core(cx);
        self.saving = true;
        cx.notify();
        let secret = self.text(Field::Secret).to_string();
        let keeping = (!secret.is_empty()).then(|| self.backend.secret_set(made.id.clone(), secret));
        cx.spawn(async move |this, cx| {
            if let Some(keeping) = keeping
                && let Err(error) = keeping.await
            {
                // What was kept a moment ago goes back as it was, whatever became of the form. This window could
                // keep it, so it can put it back.
                cx.update(|cx| {
                    persistence::update_app(cx, |app| match before {
                        Some(before) => app.save_remote(before),
                        None => app.remove_remote(&made.id),
                    });
                    push_to_core(cx);
                });
                this.update(cx, |this, cx| {
                    this.saving = false;
                    cx.notify();
                    cx.emit(FormEvent::SecretFailed(error));
                })
                .ok();
                return;
            }
            // Saved stays "saving": the dialog closes on it.
            this.update(cx, |_, cx| cx.emit(FormEvent::Saved(Box::new(made)))).ok();
        })
        .detach();
    }
}

/// A label, its box and its hint (`Field`).
fn field(label: SharedString, hint: Option<SharedString>, content: impl IntoElement, t: &theme::Tokens) -> Div {
    let slot = format!("remote-hint-{label}");
    row_start()
        .items_start()
        .gap(space(3.))
        .child(
            // Level with its box, whatever stands under that.
            row_start().w(space(28.)).h(space(6.)).flex_none().child(label),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(space(1.))
                .child(content)
                .when_some(hint, |this, hint| {
                    // Named, so a screen reader reads the hint with its field.
                    this.child(
                        div()
                            .id(SharedString::from(slot))
                            .role(Role::Group)
                            .aria_label(hint.clone())
                            .test_support()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(hint),
                    )
                }),
        )
}

/// Adding or editing a connection.
pub struct RemoteDialog {
    form: Entity<Form>,
    boxes: Vec<Entity<InputState>>,
    /// The folder it was opened from, to sign in there: saved, that folder opens again.
    signs_in_for: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl RemoteDialog {
    /// A dialog over `form`.
    pub fn new(form: Entity<Form>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = vec![cx.observe_in(&form, window, |this, _, window, cx| {
            this.sync_placeholder(window, cx);
            cx.notify();
        })];
        let mut boxes = Vec::new();
        for field in Field::ALL {
            let placeholder: SharedString = Self::placeholder(field, form.read(cx));
            let initial = form.read(cx).text(field).to_string();
            let input = if field == Field::Secret {
                password_box(placeholder, window, cx)
            } else {
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
            };
            if !initial.is_empty() {
                input.update(cx, |input, cx| input.set_value(initial, window, cx));
            }
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, input, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        let text = input.read(cx).value().to_string();
                        this.form.update(cx, |form, cx| form.set_text(field, text, cx));
                    }
                    // Enter saves.
                    InputEvent::PressEnter { .. } => this.form.update(cx, Form::save),
                    _ => {}
                },
            ));
            boxes.push(input);
        }
        // Saved: the dialog closes, a new one opens.
        subscriptions.push(
            cx.subscribe_in(&form, window, |this, form, event: &FormEvent, window, cx| match event {
                FormEvent::Saved(made) => {
                    let new = form.read(cx).editing().is_none();
                    this.finish_save(window, cx, made, new);
                }
                FormEvent::NotKept(why) => window.push_notification(kept::notice(Change::SaveConnection, *why), cx),
                FormEvent::SecretFailed(error) => window.push_notification(
                    Notification::error(error.to_string()).title(t!("Couldn't keep the secret in Credential Manager")),
                    cx,
                ),
            }),
        );
        Self {
            form,
            boxes,
            signs_in_for: None,
            _subscriptions: subscriptions,
        }
    }

    /// The password box's hint follows whether a secret is kept.
    fn sync_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = Self::placeholder(Field::Secret, self.form.read(cx));
        self.boxes[Field::Secret as usize].update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
    }

    fn placeholder(field: Field, form: &Form) -> SharedString {
        match field {
            Field::Name => t!("My NAS"),
            // A server's address is a path, the same in every language.
            Field::Endpoint => r"\\192.168.1.6".into(),
            Field::Secret if form.kept() => t!("Kept in Credential Manager: type to change it"),
            _ => SharedString::default(),
        }
    }

    /// The box of a field, for a test to type into.
    #[must_use]
    pub fn input(&self, field: Field) -> &Entity<InputState> {
        &self.boxes[field as usize]
    }

    /// Closes the dialog once a connection is saved, and opens the folder it was opened from to sign in, or the address
    /// of a new one.
    fn finish_save(&mut self, window: &mut Window, cx: &mut Context<Self>, made: &RemoteConnection, new: bool) {
        super::close(cx.entity_id(), window, cx);
        if new {
            hidden::show_section(SidebarSection::Network, cx);
        }
        let back = self.signs_in_for.as_deref();
        if (new || back.is_some())
            && let Some(tabs) = explorer::try_explorer(cx)
        {
            // The address may have been changed to another one since. A connection keeps its path as text.
            let folder = back.filter(|folder| lies_in(folder, &made.endpoint));
            let folder = Location::parse(folder.unwrap_or(&made.endpoint));
            tabs.update(cx, |e, cx| e.navigate(folder, explorer::NavOptions::default(), cx));
        }
    }

    fn text_box(&self, field: Field, label: SharedString) -> Input {
        Input::new(self.input(field)).small().aria_label(label)
    }
}

impl RemoteDialog {
    /// The fields of the form, the test's result and what to know about where the password goes.
    fn fields(&self, test: Option<&Test>, t: &theme::Tokens) -> Div {
        let mut fields = col()
            .gap(space(4.))
            .child(field(t!("Name"), None, self.text_box(Field::Name, t!("Name")), t))
            .child(field(
                t!("Address"),
                Some(t!(
                    "The server, to see everything it shares, or one share or folder on it, as File Explorer's address bar takes it."
                )),
                self.text_box(Field::Endpoint, t!("Address")),
                t,
            ))
            .child(field(
                t!("User name"),
                Some(t!(
                    "Empty to sign in as you, or as Windows already does for that server. A NAS's own account can be NAS\\name."
                )),
                self.text_box(Field::User, t!("User name")),
                t,
            ))
            .child(field(
                t!("Password"),
                None,
                self.text_box(Field::Secret, t!("Password")),
                t,
            ));

        if let Some(test) = test {
            fields = fields.child(Self::test_row(test, t));
        }

        let safe = if glint_core::remote::forgets_passwords() {
            t!(
                "Windows' own SMB client opens it, without a drive letter or a place in File Explorer. Windows Credential Manager keeps the password until you sign out of Windows. It's never in Glint's folder."
            )
        } else {
            t!(
                "Windows' own SMB client opens it, without a drive letter or a place in File Explorer. The password stays in Windows Credential Manager, never in Glint's settings."
            )
        };
        fields = fields.child(
            div()
                .id("remote-safe")
                .role(Role::Group)
                .aria_label(safe.clone())
                .test_support()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(safe),
        );

        fields
    }

    /// The line that says how the test of the connection stands.
    fn test_row(test: &Test, t: &theme::Tokens) -> impl IntoElement {
        let (line, tone, mark): (SharedString, Hsla, AnyElement) = match test {
            Test::Running => (t!("Connecting…"), t.muted_foreground, Spinner::new().into_any_element()),
            Test::Failed(error) => (
                error.to_string().into(),
                t.destructive,
                icon(IconName::TriangleAlert).size_3p5().into_any_element(),
            ),
            Test::Ok(connected) => (
                connected_text(*connected),
                t.muted_foreground,
                icon(IconName::CircleCheck)
                    .size_3p5()
                    .text_color(t.success)
                    .into_any_element(),
            ),
        };
        align_row(2.)
            .id("remote-test")
            .tells(
                if matches!(test, Test::Failed(_)) {
                    Role::Alert
                } else {
                    Role::Status
                },
                line.clone(),
            )
            .test_support()
            .items_start()
            .text_size(theme::size::XS)
            .text_color(tone)
            .child(div().flex_none().mt(space(0.5)).child(mark))
            .child(div().flex_1().min_w_0().child(line))
    }

    /// Test, Remove for a saved connection, Cancel and Save. `state` is whether the form is `ready`, whether it is
    /// `saving` and whether a test is `running`.
    fn footer(
        editing: Option<&RemoteConnection>,
        (ready, saving, running): (bool, bool, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut footer = align_row(2.).pt(space(4.)).child(
            Button::new("remote-test-button")
                .outline()
                .icon(IconName::PlugZap)
                .label(t!("Test"))
                .disabled(!ready || running)
                .on_click(cx.listener(|this, _, _, cx| this.form.update(cx, Form::run_test))),
        );
        if let Some(editing) = editing {
            let id = editing.id.clone();
            let dialog = cx.entity_id();
            footer = footer.child(
                Button::new("remote-remove")
                    .ghost()
                    .danger()
                    .icon(IconName::Trash)
                    .label(t!("Remove"))
                    .on_click(move |_, window, cx| {
                        // Gone: the form closes too.
                        remove_remote_then(window, cx, &id, move |window, cx| super::close(dialog, window, cx));
                    }),
            );
        }
        footer = footer
            .child(div().flex_1())
            .child(super::cancel_button("remote-cancel"))
            .child(
                Button::new("remote-save")
                    .primary()
                    .label(if editing.is_some() {
                        t!("Save")
                    } else {
                        t!("Add and open")
                    })
                    .disabled(!ready || saving)
                    .on_click(cx.listener(|this, _, _, cx| this.form.update(cx, Form::save))),
            );

        footer
    }
}

impl Render for RemoteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let form = self.form.read(cx);
        let editing = form.editing().cloned();
        let ready = form.ready();
        let saving = form.saving();
        let test = form.test().cloned();
        let title = title_of(editing.as_ref());

        let fields = self.fields(test.as_ref(), &t);

        // Enter outside a box is Save, as it is in one.
        super::main_action(cx, ready && !saving, |this, _, cx| this.form.update(cx, Form::save));
        let running = matches!(test, Some(Test::Running));
        let footer = Self::footer(editing.as_ref(), (ready, saving, running), cx);

        let subtitle = t!("It opens like a folder on this PC: read, write, copy and drag as anywhere else");
        col()
            .id("remote")
            .role(Role::Group)
            .aria_label(title)
            .test_support()
            .text_start()
            .text_size(theme::size::SM)
            .child(
                div()
                    .id("remote-body")
                    .max_h(rems(34.))
                    // Room for the ring around the box that has the keyboard, outside the dialog's own margins.
                    .mx(px(-3.))
                    .overflow_y_scrollbar()
                    .child(
                        col()
                            .px(px(3.))
                            .pb(px(3.))
                            .gap(space(4.))
                            .child(
                                div()
                                    .id("remote-subtitle")
                                    .role(Role::Group)
                                    .aria_label(subtitle.clone())
                                    .test_support()
                                    .text_size(theme::size::XS)
                                    .text_color(t.muted_foreground)
                                    .child(subtitle),
                            )
                            .child(fields),
                    ),
            )
            .child(footer)
    }
}

/// Opens the dialog that adds a connection.
pub fn open_add(window: &mut Window, cx: &mut App) {
    let backend = backend(cx);
    open_with(window, cx, backend, None);
}

/// Opens the dialog that edits the connection `id`. Nothing opens for an id that isn't saved.
pub fn open_edit(window: &mut Window, cx: &mut App, id: &str) {
    let Some(remote) = persistence::app(cx).and_then(|app| app.remotes.iter().find(|r| r.id == id).cloned()) else {
        return;
    };
    let backend = backend(cx);
    open_with(window, cx, backend, Some(remote));
}

/// The saved connection that signs in to `path` (compared in any case): the one of its share, else of its server.
fn connection_of(cx: &App, path: &str) -> Option<RemoteConnection> {
    use glint_core::remote::smb::{address, place_of, places_of};
    let remotes = &persistence::app(cx)?.remotes;
    let made_for = |place: String| {
        remotes.iter().find(|r| {
            let its = address(&r.endpoint).and_then(|a| place_of(&a));
            its.is_some_and(|its| its.eq_ignore_ascii_case(&place))
        })
    };
    places_of(path).find_map(made_for).cloned()
}

/// Whether `folder` is `address` or a folder below it (compared in any case).
fn lies_in(folder: &str, address: &str) -> bool {
    let (folder, address) = (folder.to_lowercase(), address.to_lowercase());
    folder
        .strip_prefix(address.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// "Sign in…" on a share or a server that needs a user name and password (or another one): the dialog of the connection
/// that signs in to it, to type them again, or of a new one made for it. Saved, the folder `path` opens again.
pub fn sign_in_to_share(window: &mut Window, cx: &mut App, path: &str) {
    let editing = connection_of(cx, path);
    let place = editing
        .is_none()
        .then(|| glint_core::remote::smb::place_of(path))
        .flatten();
    let address = editing
        .as_ref()
        .map_or_else(|| path.to_string(), |r| r.endpoint.clone());
    let title = t!(
        "Sign in to {server}",
        server = glint_core::remote::smb::server_of(&address)
    );
    let backend = backend(cx);
    let (_, view) = open_to_sign_in(window, cx, backend, editing, place.as_deref(), path, title);
    // The user name is what's typed first.
    let user = view.read(cx).input(Field::User).clone();
    window.focus(&user.focus_handle(cx), cx);
}

/// The connection dialog for the folder `path` on a server: `editing` the connection that signs in to it, or a new one for
/// `place`; once saved it opens the folder.
fn open_to_sign_in(
    window: &mut Window,
    cx: &mut App,
    backend: Arc<dyn Backend>,
    editing: Option<RemoteConnection>,
    place: Option<&str>,
    path: &str,
    title: SharedString,
) -> (Entity<Form>, Entity<RemoteDialog>) {
    let taken = taken_ids(cx);
    let form = cx.new(|cx| {
        let mut form = Form::new(backend, editing, taken, cx);
        if let Some(place) = place {
            form.preset_place(place);
        }
        form
    });
    let view = cx.new(|cx| {
        let mut dialog = RemoteDialog::new(form.clone(), window, cx);
        dialog.signs_in_for = Some(path.to_owned());
        dialog
    });
    super::show(window, cx, title, px(576.), view.clone());
    (form, view)
}

/// [`open_add`] / [`open_edit`] with a backend of your own (tests pass a fake). Returns the form and the view.
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    backend: Arc<dyn Backend>,
    editing: Option<RemoteConnection>,
) -> (Entity<Form>, Entity<RemoteDialog>) {
    let taken = taken_ids(cx);
    let title = title_of(editing.as_ref());
    let form = cx.new(|cx| Form::new(backend, editing, taken, cx));
    let view = cx.new(|cx| RemoteDialog::new(form.clone(), window, cx));
    super::show(window, cx, title, px(576.), view.clone());
    // The name is what's typed first.
    let name = view.read(cx).input(Field::Name).clone();
    window.focus(&name.focus_handle(cx), cx);
    (form, view)
}

/// The ids of the connections there are.
fn taken_ids(cx: &App) -> Vec<String> {
    persistence::app(cx)
        .map(|app| app.remotes.iter().map(|r| r.id.clone()).collect())
        .unwrap_or_default()
}

/// The dialog's title.
fn title_of(editing: Option<&RemoteConnection>) -> SharedString {
    match editing {
        Some(r) => t!("Edit “{name}”", name = r.name),
        None => t!("Add a remote connection"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host, has, role_of, settle, share as saved, type_into};
    use glint_model::store::AppState;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Log {
        calls: Vec<String>,
        test: Vec<Result<Connected, CoreError>>,
        kept: bool,
        /// Whether a secret is kept can't be told (Credential Manager won't read it).
        kept_unreadable: bool,
        secret_fails: bool,
    }

    struct Fake(Mutex<Log>);

    impl Fake {
        fn new() -> Arc<Fake> {
            Arc::new(Fake(Mutex::new(Log {
                test: vec![Ok(Connected::Share { items: 3 })],
                ..Default::default()
            })))
        }

        fn with(&self, change: impl FnOnce(&mut Log)) {
            change(&mut self.0.lock().unwrap());
        }

        fn calls(&self) -> Vec<String> {
            self.0.lock().unwrap().calls.clone()
        }

        fn log(&self, what: String) {
            self.0.lock().unwrap().calls.push(what);
        }
    }

    impl Backend for Fake {
        fn test(&self, connection: RemoteConnection, secret: Option<String>) -> Fut<Connected, CoreError> {
            self.log(format!(
                "test {} {} {}",
                connection.id,
                connection.endpoint,
                match &secret {
                    Some(s) => format!("secret={s}"),
                    None => "kept".to_string(),
                }
            ));
            let mut log = self.0.lock().unwrap();
            let answer = if log.test.len() > 1 {
                log.test.remove(0)
            } else {
                log.test[0].clone()
            };
            Box::pin(async move { answer })
        }

        fn secret_saved(&self, _: String) -> Fut<bool, CoreError> {
            let log = self.0.lock().unwrap();
            let kept = if log.kept_unreadable {
                Err(CoreError::failed("Access is denied."))
            } else {
                Ok(log.kept)
            };
            Box::pin(async move { kept })
        }

        fn secret_set(&self, id: String, secret: String) -> Fut<(), CoreError> {
            self.log(format!("secret-set {id} {secret}"));
            let fails = self.0.lock().unwrap().secret_fails;
            Box::pin(async move {
                if fails {
                    Err(CoreError::failed("Credential Manager said no"))
                } else {
                    Ok(())
                }
            })
        }

        fn secret_delete(&self, id: String) -> Fut<(), CoreError> {
            self.log(format!("secret-delete {id}"));
            let fails = self.0.lock().unwrap().secret_fails;
            Box::pin(async move {
                if fails {
                    Err(CoreError::failed("Credential Manager said no"))
                } else {
                    Ok(())
                }
            })
        }
    }

    /// An app with a saved state that holds `remotes`, and a window.
    fn window(cx: &mut TestAppContext, remotes: Vec<RemoteConnection>) -> VisualTestContext {
        cx.update(|cx| {
            testing::init(cx);
            persistence::init_with(
                cx,
                AppState {
                    remotes,
                    ..AppState::default()
                },
            );
        });
        testing::open_window(cx, |_, cx| cx.new(|_| Host)).0
    }

    /// [`window`] as a secondary window reads it: the connections are the main window's.
    fn secondary_window(
        cx: &mut TestAppContext,
        remotes: Vec<RemoteConnection>,
    ) -> (VisualTestContext, crate::platform::secondary::SecondaryGuard) {
        let mut visual = window(cx, remotes);
        let state = visual
            .update(|_, cx| persistence::app(cx).cloned())
            .expect("a saved state");
        let secondary = visual.update(|_, cx| testing::secondary_state(cx, state));
        (visual, secondary)
    }

    fn stored(cx: &mut VisualTestContext) -> Vec<RemoteConnection> {
        cx.update(|_, cx| persistence::app(cx).map(|a| a.remotes.clone()).unwrap_or_default())
    }

    fn click(cx: &mut VisualTestContext, id: &'static str) {
        testing::click(cx, id);
    }

    fn open(
        cx: &mut VisualTestContext,
        fake: &Arc<Fake>,
        editing: Option<RemoteConnection>,
    ) -> (Entity<Form>, Entity<RemoteDialog>) {
        let backend: Arc<dyn Backend> = fake.clone();
        let opened = cx.update(|window, cx| {
            init_with(cx, backend.clone());
            open_with(window, cx, backend, editing)
        });
        cx.run_until_parked();
        opened
    }

    /// Types a share's name, address and password into a new connection's form.
    fn fill(cx: &mut VisualTestContext, view: &Entity<RemoteDialog>, name: &str, address: &str, secret: &str) {
        let (name_box, address_box, secret_box) = view.read_with(cx, |v, _| {
            (
                v.input(Field::Name).clone(),
                v.input(Field::Endpoint).clone(),
                v.input(Field::Secret).clone(),
            )
        });
        type_into(cx, &name_box, name);
        type_into(cx, &address_box, address);
        type_into(cx, &secret_box, secret);
    }

    #[test]
    fn the_icons_this_file_draws_are_embedded() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        for name in [
            IconName::PlugZap,
            IconName::Trash,
            IconName::CircleCheck,
            IconName::TriangleAlert,
        ] {
            let path = name.path();
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }

    #[gpui_kit::test]
    fn a_windows_share_takes_its_address_as_a_path_and_keeps_its_password(cx: &mut TestAppContext) {
        // Issue #10: a NAS's share in Add connection, signed in to by Glint, read and write, no drive letter.
        let _guard = testing::lock();
        let mut visual = window(cx, vec![saved("nshare", "nShare", r"\\nas\other")]);
        let fake = Fake::new();
        let (form, view) = open(&mut visual, &fake, None);
        assert_eq!(role_of(&mut visual, "Add a remote connection"), Some(Role::Group));
        assert!(has(
            &mut visual,
            "It opens like a folder on this PC: read, write, copy and drag as anywhere else"
        ));
        let (name, address, user, secret) = view.read_with(&visual, |v, _| {
            (
                v.input(Field::Name).clone(),
                v.input(Field::Endpoint).clone(),
                v.input(Field::User).clone(),
                v.input(Field::Secret).clone(),
            )
        });
        type_into(&mut visual, &name, "nShare");
        type_into(&mut visual, &address, r"\\");
        assert!(!form.read_with(&visual, |f, _| f.ready()), "it names no server");
        type_into(&mut visual, &address, "smb://192.168.1.6/share/");
        type_into(&mut visual, &user, r"NAS\helius");
        type_into(&mut visual, &secret, "pa55");
        assert!(form.read_with(&visual, |f, _| f.ready()));
        // Test: the share as Glint's path (its id not one that is taken), with the password typed.
        click(&mut visual, "remote-test-button");
        settle(&mut visual, "the test", |cx| {
            form.read_with(cx, |f, _| matches!(f.test(), Some(Test::Ok(_))))
        });
        assert_eq!(fake.calls(), [r"test nshare-2 \\192.168.1.6\share secret=pa55"]);
        assert_eq!(
            role_of(&mut visual, "Connected: 3 items at its top"),
            Some(Role::Status)
        );
        // Editing any field clears the result.
        type_into(&mut visual, &user, r"NAS\ali");
        assert!(form.read_with(&visual, |f, _| f.test().is_none()));
        // Add and open: the connection is kept, then its password, and it opens at the share's own path.
        click(&mut visual, "remote-save");
        settle(&mut visual, "the save", |cx| stored(cx).len() == 2);
        let made = stored(&mut visual).remove(1);
        assert_eq!(
            (
                made.id.as_str(),
                made.name.as_str(),
                made.endpoint.as_str(),
                made.user.as_str()
            ),
            ("nshare-2", "nShare", r"\\192.168.1.6\share", r"NAS\ali")
        );
        assert_eq!(fake.calls()[1], "secret-set nshare-2 pa55");
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "it closes"));
        // Core gets the share and the account, for its sign-in.
        let core = to_core(&made);
        assert_eq!(
            (core.id.as_str(), core.endpoint.as_str(), core.user.as_str()),
            ("nshare-2", r"\\192.168.1.6\share", r"NAS\ali")
        );
    }

    #[gpui_kit::test]
    fn the_name_can_be_typed_as_the_dialog_opens(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, Vec::new());
        let (_, view) = open(&mut visual, &Fake::new(), None);
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.input("NAS", cx);
        });
        let name = view.read_with(&visual, |view, _| view.input(Field::Name).clone());
        assert_eq!(name.read_with(&visual, |name, _| name.value()), "NAS");
    }

    #[gpui_kit::test]
    fn a_server_on_its_own_is_an_address_too(cx: &mut TestAppContext) {
        // Issue #72: a NAS's address alone, to pick one of its shares once signed in.
        let _guard = testing::lock();
        let mut visual = window(cx, Vec::new());
        let fake = Fake::new();
        fake.with(|l| l.test = vec![Ok(Connected::Server { shares: 5 })]);
        let (form, view) = open(&mut visual, &fake, None);
        fill(&mut visual, &view, "NAS", "192.168.1.6", "pa55");
        assert!(form.read_with(&visual, |f, _| f.ready()));
        click(&mut visual, "remote-test-button");
        settle(&mut visual, "the test", |cx| {
            form.read_with(cx, |f, _| matches!(f.test(), Some(Test::Ok(_))))
        });
        assert_eq!(fake.calls(), [r"test nas \\192.168.1.6 secret=pa55"]);
        assert_eq!(
            role_of(&mut visual, "Connected: it shares 5 folders"),
            Some(Role::Status)
        );
        click(&mut visual, "remote-save");
        settle(&mut visual, "the save", |cx| stored(cx).len() == 1);
        assert_eq!(stored(&mut visual)[0].endpoint, r"\\192.168.1.6");
        visual.run_until_parked();
        // It signs in to every share there: refused in one, it is the connection that is edited.
        visual.update(|window, cx| sign_in_to_share(window, cx, r"\\192.168.1.6\films\2024"));
        visual.run_until_parked();
        assert_eq!(role_of(&mut visual, "Edit “NAS”"), Some(Role::Group));
    }

    #[gpui_kit::test]
    fn a_share_windows_refused_is_signed_in_to_from_its_folder(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, Vec::new());
        let fake = Fake::new();
        let backend: Arc<dyn Backend> = fake.clone();
        // "Sign in…" on a share with no connection: a new one, made for it and named after it.
        let (form, view) = visual.update(|window, cx| {
            init_with(cx, backend.clone());
            open_to_sign_in(
                window,
                cx,
                backend.clone(),
                None,
                Some(r"\\nas\photos"),
                r"\\nas\photos\2024",
                "Sign in to nas".into(),
            )
        });
        visual.run_until_parked();
        let made = form.read_with(&visual, |f, _| f.connection());
        assert_eq!(
            (made.id.as_str(), made.name.as_str(), made.endpoint.as_str()),
            ("photos", "photos", r"\\nas\photos")
        );
        assert!(form.read_with(&visual, |f, _| f.ready()));
        assert_eq!(
            view.read_with(&visual, |v, cx| v.input(Field::Endpoint).read(cx).value().to_string()),
            r"\\nas\photos"
        );
        // Saved: kept, and the dialog closes.
        click(&mut visual, "remote-save");
        settle(&mut visual, "the save", |cx| stored(cx).len() == 1);
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "it closes"));
        // The share has a connection now: signing in again edits that one.
        visual.update(|window, cx| sign_in_to_share(window, cx, r"\\NAS\Photos\2024"));
        visual.run_until_parked();
        assert_eq!(role_of(&mut visual, "Edit “photos”"), Some(Role::Group));
    }

    #[gpui_kit::test]
    fn editing_keeps_the_secret_unless_a_new_one_is_typed_and_the_id_through_a_rename(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let nas = saved("nas", "My NAS", r"\\nas\photos");
        let mut visual = window(cx, vec![nas.clone()]);
        let fake = Fake::new();
        fake.with(|l| l.kept = true);
        let (form, view) = open(&mut visual, &fake, Some(nas));
        settle(&mut visual, "the kept secret", |cx| form.read_with(cx, |f, _| f.kept()));
        assert_eq!(role_of(&mut visual, "Edit “My NAS”"), Some(Role::Group));
        // The secret box says so in its placeholder (set from the form once the secret is known to be kept).
        assert_eq!(
            form.read_with(&visual, |f, _| RemoteDialog::placeholder(Field::Secret, f)),
            "Kept in Credential Manager: type to change it"
        );
        click(&mut visual, "remote-test-button");
        settle(&mut visual, "the test", |cx| {
            form.read_with(cx, |f, _| f.test().is_some_and(|t| *t != Test::Running))
        });
        assert_eq!(fake.calls(), [r"test nas \\nas\photos kept"]);
        let name = view.read_with(&visual, |v, _| v.input(Field::Name).clone());
        type_into(&mut visual, &name, "Home NAS");
        click(&mut visual, "remote-save");
        settle(&mut visual, "the save", |cx| stored(cx)[0].name == "Home NAS");
        // Same id, no secret written (none was typed).
        assert_eq!(stored(&mut visual).len(), 1);
        assert_eq!(stored(&mut visual)[0].id, "nas");
        assert!(!fake.calls().iter().any(|c| c.starts_with("secret-set")));
    }

    #[gpui_kit::test]
    fn a_kept_secret_that_cannot_be_read_is_tested_as_the_kept_one_not_an_empty_one(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let nas = saved("nas", "My NAS", r"\\nas\photos");
        let mut visual = window(cx, vec![nas.clone()]);
        let fake = Fake::new();
        fake.with(|l| l.kept_unreadable = true);
        let (form, _) = open(&mut visual, &fake, Some(nas));
        click(&mut visual, "remote-test-button");
        settle(&mut visual, "the test", |cx| {
            form.read_with(cx, |f, _| f.test().is_some_and(|t| *t != Test::Running))
        });
        assert_eq!(fake.calls(), [r"test nas \\nas\photos kept"]);
    }

    #[gpui_kit::test]
    fn two_quick_saves_keep_the_secret_and_store_the_connection_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, vec![]);
        let fake = Fake::new();
        let (form, view) = open(&mut visual, &fake, None);
        fill(&mut visual, &view, "NAS", r"\\nas\photos", "pw");
        // Both presses land before the first save has finished.
        visual.update(|_, cx| {
            form.update(cx, |form, cx| {
                form.save(cx);
                assert!(form.saving());
                form.save(cx);
            });
        });
        settle(&mut visual, "the save", |cx| !stored(cx).is_empty());
        visual.run_until_parked();
        assert_eq!(stored(&mut visual).len(), 1, "stored once");
        assert_eq!(
            fake.calls().iter().filter(|c| c.starts_with("secret-set")).count(),
            1,
            "the secret was kept once"
        );
    }

    #[gpui_kit::test]
    fn a_secret_that_cannot_be_kept_saves_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, vec![]);
        let fake = Fake::new();
        fake.with(|l| l.secret_fails = true);
        let (_, view) = open(&mut visual, &fake, None);
        fill(&mut visual, &view, "NAS", r"\\nas\photos", "pw");
        click(&mut visual, "remote-save");
        settle(&mut visual, "the attempt", |_| fake.calls().len() == 1);
        visual.run_until_parked();
        assert_eq!(stored(&mut visual), Vec::new());
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the form stays"));
    }

    #[gpui_kit::test]
    fn an_edit_whose_secret_cannot_be_kept_leaves_the_connection_as_it_was(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let nas = saved("nas", "My NAS", r"\\nas\photos");
        let mut visual = window(cx, vec![nas.clone()]);
        let fake = Fake::new();
        fake.with(|l| l.secret_fails = true);
        let (_, view) = open(&mut visual, &fake, Some(nas.clone()));
        let (name, secret) = view.read_with(&visual, |v, _| {
            (v.input(Field::Name).clone(), v.input(Field::Secret).clone())
        });
        type_into(&mut visual, &name, "Home NAS");
        type_into(&mut visual, &secret, "new");
        click(&mut visual, "remote-save");
        settle(&mut visual, "the attempt", |_| {
            fake.calls().iter().any(|c| c.starts_with("secret-set"))
        });
        visual.run_until_parked();
        assert_eq!(stored(&mut visual), [nas]);
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the form stays"));
    }

    #[gpui_kit::test]
    fn a_connection_a_secondary_window_cannot_keep_keeps_no_secret_and_says_why(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _secondary) = secondary_window(cx, vec![saved("nas", "NAS", r"\\nas\photos")]);
        let fake = Fake::new();
        let (_, view) = open(&mut visual, &fake, None);
        fill(&mut visual, &view, "Other", r"\\pc\share", "pw");
        click(&mut visual, "remote-save");
        visual.run_until_parked();
        assert_eq!(stored(&mut visual).len(), 1, "nothing was added");
        assert_eq!(fake.calls(), Vec::<String>::new(), "no secret was kept");
        assert_eq!(
            visual.update(|window, cx| window.notifications(cx).len()),
            1,
            "the window says why"
        );
        visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the form stays"));
    }

    #[gpui_kit::test]
    fn a_connection_a_secondary_window_cannot_remove_keeps_its_secret_and_says_why(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _secondary) = secondary_window(cx, vec![saved("nas", "NAS", r"\\nas\photos")]);
        let fake = Fake::new();
        let backend: Arc<dyn Backend> = fake.clone();
        let then = Rc::new(std::cell::Cell::new(false));
        let ran = then.clone();
        visual.update(|window, cx| remove_with(window, cx, backend, "nas", Rc::new(move |_, _| ran.set(true))));
        click(&mut visual, "confirm-ok");
        visual.run_until_parked();
        assert_eq!(stored(&mut visual).len(), 1, "the connection stays");
        assert_eq!(fake.calls(), Vec::<String>::new(), "and so does its secret");
        assert_eq!(
            visual.update(|window, cx| window.notifications(cx).len()),
            1,
            "the window says why"
        );
        assert!(!then.get(), "what follows a removal didn't run");
    }

    #[gpui_kit::test]
    fn a_failed_test_is_an_alert(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, vec![]);
        let fake = Fake::new();
        fake.with(|l| l.test = vec![Err(CoreError::failed("nas didn't take that user name and password"))]);
        let (_, view) = open(&mut visual, &fake, None);
        fill(&mut visual, &view, "X", r"\\nas\photos", "");
        click(&mut visual, "remote-test-button");
        settle(&mut visual, "the failure", |cx| {
            has(cx, "nas didn't take that user name and password")
        });
        assert_eq!(
            role_of(&mut visual, "nas didn't take that user name and password"),
            Some(Role::Alert)
        );
    }

    #[gpui_kit::test]
    fn removing_asks_first_and_closes_the_form(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let nas = saved("nas", "NAS", r"\\nas\photos");
        let mut visual = window(cx, vec![nas.clone(), saved("other", "Other", r"\\pc\share")]);
        let fake = Fake::new();
        let (_, _) = open(&mut visual, &fake, Some(nas));
        click(&mut visual, "remote-remove");
        assert_eq!(role_of(&mut visual, "Remove the connection"), Some(Role::Group));
        // Nothing is removed until it is confirmed.
        assert_eq!(stored(&mut visual).len(), 2);
        click(&mut visual, "confirm-ok");
        settle(&mut visual, "the removal", |cx| stored(cx).len() == 1);
        assert_eq!(stored(&mut visual)[0].id, "other");
        assert_eq!(fake.calls(), ["secret-delete nas"]);
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the form closed with it"));
    }

    #[gpui_kit::test]
    fn a_question_that_comes_up_while_the_secret_is_kept_or_forgotten_stays_when_the_form_closes(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let nas = saved("nas", "NAS", r"\\nas\photos");
        let mut visual = window(cx, vec![nas.clone()]);
        let fake = Fake::new();
        let interrupted = |visual: &mut VisualTestContext, press: &'static str, call: &str| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.click(press, cx);
                crate::dialogs::interrupt(window, cx);
            });
            settle(visual, "the change", |_| fake.calls().iter().any(|made| made == call));
            testing::frames(visual);
            assert!(has(visual, "Sure?"), "{press}");
            assert!(!has(visual, "Edit “NAS”"), "{press}");
            click(visual, "confirm-cancel");
            visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        };
        // Save.
        let (_, view) = open(&mut visual, &fake, Some(nas.clone()));
        let secret = view.read_with(&visual, |v, _| v.input(Field::Secret).clone());
        type_into(&mut visual, &secret, "new");
        interrupted(&mut visual, "remote-save", "secret-set nas new");
        // Remove, which asks first.
        open(&mut visual, &fake, Some(nas));
        click(&mut visual, "remote-remove");
        interrupted(&mut visual, "confirm-ok", "secret-delete nas");
    }

    #[gpui_kit::test]
    fn a_secret_that_cannot_be_forgotten_is_said_and_the_connection_still_goes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, vec![saved("nas", "NAS", r"\\nas\photos")]);
        let fake = Fake::new();
        fake.with(|l| l.secret_fails = true);
        let backend: Arc<dyn Backend> = fake.clone();
        visual.update(|window, cx| remove_with(window, cx, backend, "nas", Rc::new(|_, _| {})));
        click(&mut visual, "confirm-ok");
        settle(&mut visual, "the removal", |cx| stored(cx).is_empty());
        assert_eq!(fake.calls(), ["secret-delete nas"]);
        assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 1);
    }

    #[gpui_kit::test]
    fn cancelling_the_confirmation_removes_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, vec![saved("nas", "NAS", r"\\nas\photos")]);
        let fake = Fake::new();
        let backend: Arc<dyn Backend> = fake.clone();
        visual.update(|window, cx| remove_with(window, cx, backend, "nas", Rc::new(|_, _| {})));
        click(&mut visual, "confirm-cancel");
        visual.run_until_parked();
        assert_eq!(stored(&mut visual).len(), 1);
        assert_eq!(fake.calls(), Vec::<String>::new());
    }

    #[gpui_kit::test]
    fn escape_closes_the_form_and_an_unknown_id_opens_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = window(cx, Vec::new());
        let fake = Fake::new();
        visual.update(|window, cx| {
            init_with(cx, fake.clone());
            open_edit(window, cx, "missing");
            assert!(!window.has_active_dialog(cx), "nothing opens for an unknown id");
        });
        let (_, _) = open(&mut visual, &fake, None);
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx));
            window.render_frame(cx);
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    }

    #[gpui_kit::test]
    fn arabic_names_and_the_mirrored_layout_render(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let nas = saved("nas", "جهاز التخزين", r"\\nas\صور");
        let mut visual = window(cx, vec![nas.clone()]);
        testing::set_rtl(true);
        let fake = Fake::new();
        let (form, view) = open(&mut visual, &fake, Some(nas));
        assert_eq!(role_of(&mut visual, "Edit “جهاز التخزين”"), Some(Role::Group));
        assert_eq!(role_of(&mut visual, "Name"), Some(Role::TextInput));
        let name = view.read_with(&visual, |v, _| v.input(Field::Name).clone());
        type_into(&mut visual, &name, "مجلد الصور");
        assert_eq!(form.read_with(&visual, |f, _| f.connection().name), "مجلد الصور");
        testing::set_rtl(false);
    }

    #[test]
    fn what_a_test_that_connected_found_is_worded_in_the_interface_language() {
        let _guard = testing::lock();
        let said = |items| connected_text(Connected::Share { items });
        assert_eq!(said(0), "Connected: there's nothing there yet");
        assert_eq!(said(1), "Connected: 1 item at its top");
        assert_eq!(said(1200), "Connected: 1,200 items at its top");
        let shared = |shares| connected_text(Connected::Server { shares });
        assert_eq!(shared(0), "Connected: it shares no folders");
        assert_eq!(shared(1), "Connected: it shares 1 folder");
        assert_eq!(shared(12), "Connected: it shares 12 folders");
        // The count takes the language's forms, such as Arabic's for two.
        let (arabic, two) =
            glint_model::i18n::speaking(glint_model::i18n::Language::Ar, || (said(2), plural(2, "item")));
        assert!(arabic.contains(&two), "{arabic}");
    }

    #[test]
    fn a_folder_signed_in_for_opens_again_when_the_connection_leads_to_it() {
        assert!(lies_in(r"\\nas\photos\2024", r"\\NAS\Photos"));
        assert!(lies_in(r"\\nas\photos", r"\\nas"));
        assert!(lies_in(r"\\nas", r"\\nas"));
        // Another server, or another share, was typed in its place.
        assert!(!lies_in(r"\\nas\photos", r"\\nas2"));
        assert!(!lies_in(r"\\nas2\photos", r"\\nas"));
        assert!(!lies_in(r"\\nas\photos-old", r"\\nas\photos"));
    }

    #[test]
    fn a_new_connections_id_is_made_from_its_name_and_not_one_that_is_taken() {
        assert_eq!(remote_id("My NAS", &[]), "my-nas");
        assert_eq!(remote_id("  Photos -- 2024!  ", &[]), "photos-2024");
        assert_eq!(remote_id("صور", &[]), "remote");
        assert_eq!(remote_id("nas", &["nas".into(), "nas-2".into()]), "nas-3");
        assert_eq!(remote_id(&"x".repeat(40), &[]).len(), 32);
        // A number counts toward the 32 characters: the name gives way so the whole stays within them.
        let long = "x".repeat(32);
        let numbered = remote_id(&"x".repeat(40), std::slice::from_ref(&long));
        assert_eq!(numbered.len(), 32, "{numbered}");
        assert!(numbered.ends_with("-2"), "{numbered}");
        assert_ne!(numbered, long);
        let thirty = "x".repeat(30);
        assert_eq!(
            remote_id(&"x".repeat(40), &[long, format!("{thirty}-2")]),
            format!("{thirty}-3")
        );
    }
}
