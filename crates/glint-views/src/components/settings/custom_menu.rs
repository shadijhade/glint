//! Settings → Files → Right-click menu: the commands a person adds to the right-click menus, made, changed, put in
//! order, switched off and taken out.
//!
//! A command is edited in its own row, in two boxes and a few choices. A choice is kept as it is made. What is typed is
//! kept on Enter, on leaving its box, on Done and as Settings closes; a text that can't be kept says why under its box,
//! and the command stays as it was. The edits of the list itself are functions of it ([`added`], [`move_by`],
//! [`taken_out`]), so they are tested without a window.

use super::widgets::{self, Named, named};
use crate::components::menus::custom::{ICONS, icon_of};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::custom::{
    self, CustomCommand, Kinds, LONGEST_LABEL, MOST_ARGS, MOST_COMMANDS, Problem, Repeat, Scope,
};

actions!(
    glint_settings_commands,
    [
        /// Escape in a box: the command's own text comes back in place of what is typed, or the boxes close when
        /// nothing is.
        DropTyped
    ]
);

/// Set once the key is bound.
struct Bound;
impl Global for Bound {}

/// Binds Escape in the boxes, once per app (a box would take it for itself, as the labels' do).
fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([KeyBinding::new("escape", DropTyped, Some("CommandRow > Input"))]);
}

/// Puts a new command at the end of `commands`, and answers its id: an example that works, to be made into another.
/// None when there are [`MOST_COMMANDS`] already.
fn added(commands: &mut Vec<CustomCommand>) -> Option<String> {
    let example = CustomCommand {
        label: t!("New command").into(),
        program: "wt.exe".into(),
        args: vec!["-d".into(), "{folder}".into()],
        ..CustomCommand::default()
    };
    custom::add(commands, example)
}

/// Moves command `id` one place up (-1) or down (1). At the ends nothing changes.
fn move_by(commands: &mut [CustomCommand], id: &str, by: isize) {
    let at = commands.iter().position(|command| command.id == id);
    let to = at.and_then(|at| at.checked_add_signed(by));
    if let (Some(at), Some(to)) = (at, to.filter(|to| *to < commands.len())) {
        commands.swap(at, to);
    }
}

/// Takes command `id` out of `commands`, and answers it with the place it had.
fn taken_out(commands: &mut Vec<CustomCommand>, id: &str) -> Option<(usize, CustomCommand)> {
    let at = commands.iter().position(|command| command.id == id)?;
    Some((at, commands.remove(at)))
}

/// Changes command `id` in Settings.
fn change(cx: &mut App, id: &str, change: impl FnOnce(&mut CustomCommand)) {
    state::update(cx, |settings| {
        if let Some(command) = settings.custom_commands.iter_mut().find(|command| command.id == id) {
            change(command);
        }
    });
}

/// Why a text can't be kept, as its box says it.
fn words(problem: &Problem) -> SharedString {
    let braced = |token: &str| format!("{{{token}}}");
    match problem {
        Problem::EmptyLabel => t!("Give the command a name"),
        Problem::LongLabel => t!("A command's name is {count} characters at most", count = LONGEST_LABEL),
        Problem::DuplicateLabel => t!("Another command is called that"),
        Problem::EmptyProgram => t!("Start with a program, such as wt.exe"),
        Problem::ProgramHasToken(token) => {
            t!(
                "{token} can be in the arguments, not in the program",
                token = braced(token)
            )
        }
        Problem::TooManyArgs => t!("A command has {count} arguments at most", count = MOST_ARGS),
        Problem::OpenQuote => t!("A quote is open: close it, or take it out"),
        Problem::UnknownToken(token) => t!(
            "Glint doesn't know {token}. Double its braces to keep it as it is.",
            token = braced(token)
        ),
        Problem::ListInsideText(token) => {
            t!("{token} has to be an argument of its own", token = braced(token))
        }
        Problem::EscapedToken(token) => t!(
            "Take out the ^ before {token}: because of it, Command Prompt could run a part of a name",
            token = braced(token)
        ),
    }
}

/// A box over a text of a command.
struct TextBox {
    input: Entity<InputState>,
    /// What the command holds. The box shows it until something else is typed.
    kept: String,
    /// Why what is typed can't be kept.
    refusal: Option<SharedString>,
}

impl TextBox {
    fn new(kept: String, placeholder: &'static str, window: &mut Window, cx: &mut App) -> Self {
        let shown = kept.clone();
        Self {
            input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(shown)
            }),
            kept,
            refusal: None,
        }
    }

    /// What is typed, when it isn't what the command holds.
    fn typed(&self, cx: &App) -> Option<SharedString> {
        Some(self.input.read(cx).value()).filter(|typed| *typed != self.kept)
    }

    /// Shows what the command holds in place of what is typed.
    fn put_back(&mut self, window: &mut Window, cx: &mut App) {
        self.refusal = None;
        if self.typed(cx).is_some() {
            let kept = self.kept.clone();
            self.input.update(cx, |input, cx| input.set_value(kept, window, cx));
        }
    }

    /// Shows `now`, what the command holds, unless the box was told so already: what is typed over it stays.
    fn follow(&mut self, now: String, window: &mut Window, cx: &mut App) {
        if self.kept != now {
            self.kept = now;
            self.put_back(window, cx);
        }
    }
}

/// A command being edited: its name and its command line, each in a box.
struct Editing {
    id: String,
    name: TextBox,
    line: TextBox,
    _subscriptions: [Subscription; 2],
}

impl Editing {
    fn new(command: &CustomCommand, window: &mut Window, cx: &mut Context<CommandRows>) -> Self {
        let name = TextBox::new(command.label.clone(), "", window, cx);
        let line = TextBox::new(command.command_line(), "wt.exe -d {folder}", window, cx);
        let subscriptions = [&name, &line].map(|text_box| {
            let id = command.id.clone();
            cx.subscribe_in(
                &text_box.input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    let is_done = match event {
                        InputEvent::PressEnter { .. } => true,
                        // Not when another window came to the front: the person may be back with the rest of it.
                        InputEvent::Blur => window.is_window_active(),
                        _ => false,
                    };
                    if is_done {
                        this.keep(&id, cx);
                    }
                },
            )
        });
        Self {
            id: command.id.clone(),
            name,
            line,
            _subscriptions: subscriptions,
        }
    }

    /// Keeps what is typed, or says under its box why it can't be. True when nothing was refused.
    fn keep(&mut self, cx: &mut App) -> bool {
        let commands = &state::settings(cx).custom_commands;
        let label = self
            .name
            .typed(cx)
            .map(|typed| custom::check_label(commands, &self.id, &typed));
        let line = self.line.typed(cx).map(|typed| custom::read_command_line(&typed));
        let (label, line) = (label.transpose(), line.transpose());
        self.name.refusal = label.as_ref().err().map(words);
        self.line.refusal = line.as_ref().err().map(words);
        let kept = label.is_ok() && line.is_ok();
        let (label, line) = (label.ok().flatten(), line.ok().flatten());
        if label.is_some() || line.is_some() {
            change(cx, &self.id, |command| {
                if let Some(label) = label {
                    command.label = label;
                }
                if let Some((program, args)) = line {
                    command.program = program;
                    command.args = args;
                }
            });
        }
        kept
    }
}

/// Settings → Files → Right-click menu: a row a command, those being edited with their boxes and choices under them.
pub(crate) struct CommandRows {
    editing: Vec<Editing>,
    /// The command taken out last and the place it had, while it can be put back there.
    removed: Option<(usize, CustomCommand)>,
    /// The command last closed or put back.
    left: Option<String>,
    /// Where the keyboard goes when what it was in is gone: the row of `left`, or the section when there is no such
    /// row. Nowhere, and Escape wouldn't close Settings.
    focus: FocusHandle,
    /// The command whose boxes just opened or closed, until it is drawn.
    changed: Option<String>,
    /// The page's scroll, which brings `changed` into view.
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl CommandRows {
    pub(super) fn new(scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        ensure_bound(cx);
        // Settings can close with the keyboard still in a box.
        cx.on_release(|this, cx| {
            for editing in &mut this.editing {
                editing.keep(cx);
            }
        })
        .detach();
        Self {
            editing: Vec::new(),
            removed: None,
            left: None,
            focus: cx.focus_handle(),
            changed: None,
            scroll,
            _subscription: cx.observe_global_in::<state::UiState>(window, Self::follow),
        }
    }

    /// Brings the boxes up to the commands as they are now, whatever changed them: the boxes, Undo, an import.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let commands = state::settings(cx).custom_commands.clone();
        self.editing.retain_mut(|editing| {
            let command = commands.iter().find(|command| command.id == editing.id);
            if let Some(command) = command {
                editing.name.follow(command.label.clone(), window, cx);
                editing.line.follow(command.command_line(), window, cx);
            }
            command.is_some()
        });
        // Undo goes when there is no room for the command, or when it is back another way. One added since can have its
        // id without being it.
        let has_room = commands.len() < MOST_COMMANDS;
        self.removed = self
            .removed
            .take()
            .filter(|(_, command)| has_room && !commands.contains(command));
        cx.notify();
    }

    /// Keeps what is typed in the boxes of command `id` (`Editing::keep`).
    fn keep(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.editing
            .iter_mut()
            .filter(|editing| editing.id == id)
            .all(|editing| editing.keep(cx))
    }

    /// Opens the boxes of command `id`, its name ready to be typed over.
    fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let commands = &state::settings(cx).custom_commands;
        let Some(command) = commands.iter().find(|command| command.id == id).cloned() else {
            return;
        };
        let editing = Editing::new(&command, window, cx);
        editing.name.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        self.editing.push(editing);
        self.changed = Some(id.to_owned());
        cx.notify();
    }

    /// Closes the boxes of command `id`, dropping what is typed.
    fn close(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.editing.retain(|editing| editing.id != id);
        self.left = Some(id.to_owned());
        self.changed.clone_from(&self.left);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Closes the boxes of command `id` once what is typed is kept.
    fn done(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.keep(id, cx) {
            self.close(id, window, cx);
        }
    }

    /// Escape in a box of command `id`: drops what is typed in either, or closes them when nothing is.
    fn escape(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.editing.iter_mut().find(|editing| editing.id == id);
        match editing.filter(|editing| editing.name.typed(cx).is_some() || editing.line.typed(cx).is_some()) {
            Some(editing) => {
                editing.name.put_back(window, cx);
                editing.line.put_back(window, cx);
                cx.notify();
            }
            None => self.close(id, window, cx),
        }
    }

    /// Adds a command and opens its boxes.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut id = None;
        state::update(cx, |settings| id = added(&mut settings.custom_commands));
        if let Some(id) = id {
            self.open(&id, window, cx);
        }
    }

    /// Takes command `id` out, with what is typed in its boxes. A row in its place offers it back.
    fn remove(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(id, cx);
        state::update(cx, |settings| {
            self.removed = taken_out(&mut settings.custom_commands, id);
        });
        window.focus(&self.focus, cx);
    }

    /// Puts the command taken out last back.
    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((at, command)) = self.removed.take() {
            state::update(cx, |settings| {
                self.left = custom::insert(&mut settings.custom_commands, at, command);
            });
            window.focus(&self.focus, cx);
        }
    }

    /// The boxes of command `id`, its name's and its command line's, for tests.
    #[cfg(test)]
    pub(super) fn boxes(&self, id: &str) -> Option<[Entity<InputState>; 2]> {
        let editing = self.editing.iter().find(|editing| editing.id == id)?;
        Some([editing.name.input.clone(), editing.line.input.clone()])
    }
}

/// What `command` has rows for, as its own row says it. None for one that is everywhere, as most are.
fn shown_on(command: &CustomCommand) -> Option<SharedString> {
    match (command.scope, command.kinds) {
        (Scope::Folders, _) => Some(t!("Empty space")),
        (_, Kinds::Files) => Some(t!("Files")),
        (_, Kinds::Folders) => Some(t!("Folders")),
        (Scope::Items, Kinds::Any) => Some(t!("Files and folders")),
        (Scope::Both, Kinds::Any) => None,
    }
}

/// What `command` is called, and under it the line it runs.
fn label_and_line(command: &CustomCommand, t: &theme::Tokens, cx: &App) -> Div {
    let text = || div().w_full().truncate().text_start();
    col()
        .flex_1()
        .min_w_0()
        .align_start()
        .child(
            text()
                .when(!command.enabled, |label| label.text_color(t.muted_foreground))
                .child(isolate(command.label.clone())),
        )
        .child(
            text()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .font_family(theme::mono_font(cx))
                .child(isolate(command.command_line())),
        )
}

/// A box under its name, and under it why what is typed can't be kept.
fn field(slot: &str, text_box: &TextBox, name: SharedString, input: Input, t: &theme::Tokens) -> Div {
    let refusal = text_box.refusal.clone();
    col()
        .gap(space(1.))
        .px(space(4.))
        .py(space(1.5))
        .child(div().text_start().child(name.clone()))
        .child(input.aria_label(name))
        .children(refusal.map(|words| widgets::refusal(&["settings-command-error", slot], words, t)))
}

/// One of the choices of a command, kept by `set` as it is made.
fn choice<T: PartialEq + Clone + 'static>(
    command: &CustomCommand,
    name: Named,
    current: &T,
    options: Vec<(T, SharedString)>,
    set: fn(&mut CustomCommand, T),
    t: &theme::Tokens,
    cx: &App,
) -> AnyElement {
    let id = command.id.clone();
    let slot = format!("command-{}-{id}", name.slot);
    let keep = move |chosen, _: &mut Window, cx: &mut App| change(cx, &id, |command| set(command, chosen));
    let options = widgets::segmented(&slot, name.label.clone(), current, options, keep, cx);
    widgets::setting_row(name.label, name.hint, vec![options], t)
}

/// The icons a command can have, its own pressed.
fn icons(command: &CustomCommand, t: &theme::Tokens) -> AnyElement {
    let current = icon_of(command).key;
    let signs = ICONS.iter().map(|sign| {
        let id = command.id.clone();
        widgets::icon_button(&format!("command-icon-{id}-{}", sign.key), sign.icon, sign.name())
            .role(Role::RadioButton)
            .toggled(sign.key == current)
            .selected(sign.key == current)
            .on_click(move |_, _, cx| change(cx, &id, |command| command.icon = Some(sign.key.to_owned())))
    });
    let signs = row_start()
        .id(widgets::id(&["settings-command-icons", &command.id]))
        .role(Role::RadioGroup)
        .aria_label(t!("Icon"))
        .test_support()
        .flex_wrap()
        .gap(space(0.5))
        .children(signs);
    widgets::setting_row(t!("Icon"), None, vec![signs.into_any_element()], t)
}

/// Drawn over a row: scrolls the page until all of the row shows, or its top and as much as fits.
fn bring_into_view(scroll: ScrollHandle, rows: EntityId) -> impl IntoElement {
    canvas(
        move |row, window, _| {
            let page = scroll.bounds();
            let by = (row.bottom() - page.bottom()).max(px(0.)).min(row.top() - page.top());
            if by != px(0.) {
                scroll.set_offset(scroll.offset() - point(px(0.), by));
                // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame, it counts.
                window.on_next_frame(move |_, cx| cx.notify(rows));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

impl CommandRows {
    /// The row of command `at` of `count`.
    fn row(
        &self,
        at: usize,
        count: usize,
        command: &CustomCommand,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = &command.id;
        let editing = self.editing.iter().find(|editing| editing.id == *id);
        let button = |what: &str, sign: IconName, name: SharedString| {
            widgets::icon_button(&format!("command-{what}-{id}"), sign, name)
        };
        let does = |act: fn(&mut Self, &str, &mut Window, &mut Context<Self>)| {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| act(this, &id, window, cx))
        };
        let name = || command.label.clone();
        let switched = id.clone();
        let switch = Switch::new(widgets::id(&["settings-switch-command", id]))
            .checked(command.enabled)
            .accessibility_label(t!("Show “{name}”", name = name()))
            .on_click(move |on, _, cx| change(cx, &switched, |command| command.enabled = *on));
        let shown_on = shown_on(command).map(|places| {
            div()
                .flex_none()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(places)
        });
        let head = row_start()
            .gap(space(2.))
            .px(space(4.))
            .py(space(2.))
            .items_center()
            .child(
                icon(icon_of(command).icon)
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(label_and_line(command, t, cx))
            .children(shown_on)
            .child(div().flex_none().child(switch))
            .when(count > 1, |head| {
                head.child(
                    button("up", IconName::ChevronUp, t!("Move up"))
                        .disabled(at == 0)
                        .on_click(does(|_, id, _, cx| {
                            state::update(cx, |settings| move_by(&mut settings.custom_commands, id, -1));
                        })),
                )
                .child(
                    button("down", IconName::ChevronDown, t!("Move down"))
                        .disabled(at + 1 == count)
                        .on_click(does(|_, id, _, cx| {
                            state::update(cx, |settings| move_by(&mut settings.custom_commands, id, 1));
                        })),
                )
            })
            .child(match editing {
                Some(_) => button("edit", IconName::Check, t!("Done")).on_click(does(Self::done)),
                None => {
                    button("edit", IconName::PenLine, t!("Edit “{name}”", name = name())).on_click(does(Self::open))
                }
            })
            .child(button("remove", IconName::X, t!("Remove “{name}”", name = name())).on_click(does(Self::remove)));
        let escaped = id.clone();
        col()
            .id(widgets::id(&["settings-commandrow", id]))
            .role(Role::Group)
            .aria_label(name())
            .test_support()
            .relative()
            .key_context("CommandRow")
            .on_action(cx.listener(move |this, _: &DropTyped, window, cx| this.escape(&escaped, window, cx)))
            .when(self.left.as_ref() == Some(id), |row| row.track_focus(&self.focus))
            .when(self.changed.as_ref() == Some(id), |row| {
                row.child(bring_into_view(self.scroll.clone(), cx.entity_id()))
            })
            .child(head)
            .children(editing.map(|editing| {
                Self::editor(editing, command, t, cx).child(
                    row_start().justify_end().px(space(4.)).py(space(1.5)).child(
                        widgets::button(&format!("command-done-{id}"), t!("Done"), None).on_click(does(Self::done)),
                    ),
                )
            }))
            .into_any_element()
    }

    /// The row in place of a command taken out: what it was called, and Undo. Not in a notice, as Undo is elsewhere:
    /// those are drawn under Settings.
    fn removed_row(command: &CustomCommand, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let words = t!("Removed “{name}”", name = command.label.clone());
        row_start()
            .gap(space(2.))
            .px(space(4.))
            .py(space(2.))
            .items_center()
            .child(
                div()
                    .id("settings-command-removed")
                    .role(Role::Status)
                    .aria_label(words.clone())
                    .test_support()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(words),
            )
            .child(
                widgets::button("command-undo", t!("Undo"), None)
                    .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
            )
            .into_any_element()
    }

    /// The boxes and the choices of a command being edited.
    fn editor(editing: &Editing, command: &CustomCommand, t: &theme::Tokens, cx: &App) -> Div {
        let in_items = command.scope != Scope::Folders;
        // For translators: in a language written right to left, start this with one of its own words. A text that starts
        // with {path} is set from the left.
        let tokens = t!(
            "{path} is the item, {name} its name and {parent} the folder it is in. {folder} is the folder itself, or the one the items are in. {paths} and {names} are every item selected. Names with spaces need no quotes.",
            path = "{path}",
            name = "{name}",
            parent = "{parent}",
            folder = "{folder}",
            paths = "{paths}",
            names = "{names}"
        );
        let name = Input::new(&editing.name.input);
        let line = Input::new(&editing.line.input).font_family(theme::mono_font(cx));
        col()
            // Under the command's own words.
            .ps(6.)
            .pb(space(1.5))
            .child(field("name", &editing.name, t!("Name"), name, t))
            .child(
                field("line", &editing.line, t!("Command"), line, t).child(
                    div()
                        .text_size(theme::size::XS)
                        .text_start()
                        .text_color(t.muted_foreground)
                        .child(tokens),
                ),
            )
            .child(choice(
                command,
                // For translators: which right-click menus have a command: "Everywhere", "Files and folders" or
                // "Empty space".
                named("scope", t!("Shown on"), None),
                &command.scope,
                vec![
                    (Scope::Both, t!("Everywhere")),
                    (Scope::Items, t!("Files and folders")),
                    (Scope::Folders, t!("Empty space")),
                ],
                |command, scope| command.scope = scope,
                t,
                cx,
            ))
            .when(in_items, |editor| {
                editor
                    .child(choice(
                        command,
                        named("kinds", t!("Kind of items"), None),
                        &command.kinds,
                        vec![
                            // For translators: any kind of items, beside "Files" and "Folders".
                            (Kinds::Any, t!("Any")),
                            (Kinds::Files, t!("Files")),
                            (Kinds::Folders, t!("Folders")),
                        ],
                        |command, kinds| command.kinds = kinds,
                        t,
                        cx,
                    ))
                    .child(choice(
                        command,
                        named("repeat", t!("With several selected"), None),
                        &command.repeat,
                        vec![(Repeat::Once, t!("Run once")), (Repeat::Each, t!("Run for each"))],
                        |command, repeat| command.repeat = repeat,
                        t,
                        cx,
                    ))
            })
            .child(icons(command, t))
    }
}

impl Render for CommandRows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let commands = state::settings(cx).custom_commands.clone();
        let full = commands.len() >= MOST_COMMANDS;
        let mut rows = vec![
            widgets::note(
                t!("Your own commands, in the right-click menus and the command palette"),
                &t,
            )
            .into_any_element(),
        ];
        for (at, command) in commands.iter().enumerate() {
            rows.push(self.row(at, commands.len(), command, &t, cx));
        }
        self.changed = None;
        if let Some((at, command)) = &self.removed {
            // The note is the first row.
            rows.insert(1 + commands.len().min(*at), Self::removed_row(command, &t, cx));
        }
        let most = t!("{count} commands at most", count = MOST_COMMANDS);
        rows.push(
            row_start()
                .px(space(4.))
                .py(space(3.))
                .gap(space(2.))
                .flex_wrap()
                .items_center()
                .child(
                    widgets::button("command-add", t!("Add a command"), Some(IconName::Plus))
                        .disabled(full)
                        .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                )
                .when(full, |row| {
                    row.child(
                        div()
                            .id("settings-command-full")
                            .role(Role::Label)
                            .aria_label(most.clone())
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(most),
                    )
                })
                .into_any_element(),
        );
        let left_is_here = commands.iter().any(|command| Some(&command.id) == self.left.as_ref());
        div()
            .w_full()
            .when(!left_is_here, |section| section.track_focus(&self.focus))
            .child(widgets::section("context-menu", t!("Right-click menu"), None, rows, &t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(ids: &[&str]) -> Vec<CustomCommand> {
        let command = |id: &&str| CustomCommand {
            id: (*id).to_owned(),
            label: (*id).to_owned(),
            program: "a.exe".to_owned(),
            ..CustomCommand::default()
        };
        ids.iter().map(command).collect()
    }

    fn ids(commands: &[CustomCommand]) -> Vec<&str> {
        commands.iter().map(|command| command.id.as_str()).collect()
    }

    #[test]
    fn a_new_command_works_as_it_is_under_a_name_no_other_has_and_the_51st_is_refused() {
        let mut list = Vec::new();
        assert_eq!(added(&mut list).as_deref(), Some("cmd-1"));
        assert_eq!(list[0].label, "New command");
        assert_eq!(
            custom::read_command_line(&list[0].command_line()),
            Ok((list[0].program.clone(), list[0].args.clone()))
        );
        assert!(list[0].enabled);
        added(&mut list);
        list[0].label = "NEW COMMAND 3".to_owned();
        added(&mut list);
        added(&mut list);
        let labels: Vec<&str> = list.iter().map(|command| command.label.as_str()).collect();
        assert_eq!(
            labels,
            ["NEW COMMAND 3", "New command 2", "New command", "New command 4"]
        );
        while added(&mut list).is_some() {}
        assert_eq!(list.len(), MOST_COMMANDS);
    }

    #[test]
    fn a_command_moves_a_place_at_a_time_and_stops_at_the_ends() {
        let mut list = commands(&["a", "b", "c"]);
        move_by(&mut list, "a", 1);
        assert_eq!(ids(&list), ["b", "a", "c"]);
        move_by(&mut list, "a", 1);
        move_by(&mut list, "a", 1);
        assert_eq!(ids(&list), ["b", "c", "a"]);
        move_by(&mut list, "b", -1);
        move_by(&mut list, "gone", -1);
        assert_eq!(ids(&list), ["b", "c", "a"]);
    }

    #[test]
    fn a_command_taken_out_comes_with_the_place_it_had() {
        let mut list = commands(&["a", "b", "c"]);
        let (at, taken) = taken_out(&mut list, "b").expect("it was there");
        assert_eq!((at, taken.id.as_str(), ids(&list)), (1, "b", vec!["a", "c"]));
        assert_eq!(taken_out(&mut list, "b"), None);
    }

    #[test]
    fn a_row_says_what_its_command_is_for_unless_that_is_everything() {
        let said = |scope: Scope, kinds: Kinds| {
            shown_on(&CustomCommand {
                scope,
                kinds,
                ..CustomCommand::default()
            })
        };
        assert_eq!(said(Scope::Both, Kinds::Any), None);
        assert_eq!(said(Scope::Items, Kinds::Any).as_deref(), Some("Files and folders"));
        assert_eq!(said(Scope::Items, Kinds::Files).as_deref(), Some("Files"));
        assert_eq!(said(Scope::Both, Kinds::Folders).as_deref(), Some("Folders"));
        // What items it is for means nothing where there are none.
        assert_eq!(said(Scope::Folders, Kinds::Files).as_deref(), Some("Empty space"));
    }

    #[test]
    fn each_refusal_says_what_to_do_about_it() {
        let said = |line: &str| words(&custom::read_command_line(line).expect_err(line)).to_string();
        assert_eq!(said(" "), "Start with a program, such as wt.exe");
        assert_eq!(said("{path}"), "{path} can be in the arguments, not in the program");
        assert_eq!(
            said("a.exe {fodler}"),
            "Glint doesn't know {fodler}. Double its braces to keep it as it is."
        );
        assert_eq!(said("a.exe --all={paths}"), "{paths} has to be an argument of its own");
        assert_eq!(said(r#"a.exe "b"#), "A quote is open: close it, or take it out");
        assert_eq!(
            said("cmd.exe /C echo ^{name}"),
            "Take out the ^ before {name}: because of it, Command Prompt could run a part of a name"
        );
        assert_eq!(
            said(&format!("a.exe{}", " x".repeat(MOST_ARGS + 1))),
            "A command has 32 arguments at most"
        );
    }
}
