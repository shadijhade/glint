//! The keys that run Glint's commands: those of [`BINDINGS`], with the ones that a person gave in Settings → Keyboard
//! shortcuts laid over them. What can be given, and what gives way then, are [`glint_model::shortcuts`]'s rules.
//!
//! Whatever shows a command's keys asks here for those that work now ([`key_of`], [`keys_of`], [`rows`]). So does a view
//! that hears the files' keys itself, as its own keys go before the bindings ([`in_files`]).

use crate::actions::{BINDINGS, Binding};
use commands::name_of;
use glint_model::keys::Keys;
use glint_model::shortcuts::{Area, Assigned, Own, OwnKeys, Shortcuts, is_for_text};
use gpui_kit::{
    Action, App, KeyBinding, KeyBindingContextPredicate, KeyBindingMetaIndex, KeybindingKeystroke, Keystroke, NoAction,
};
use std::cell::RefCell;
use std::rc::Rc;

pub use commands::{COMMANDS, Command, Group, named};

mod commands;
#[cfg(test)]
mod tests;

thread_local! {
    /// The keys in use. All windows of the app are on one thread, and a test's are on its own. Those who ask have no `App`
    /// at hand.
    static IN_USE: RefCell<Rc<Table>> = RefCell::new(Rc::new(Table::new(Shortcuts::default(), Keys::clone)));
}

/// The mark of the bindings made here, by which they are found again. A text box's own have none, and rank before them:
/// what is switched off with this mark ([`NoAction`]) is switched off for Glint's commands alone.
const OURS: KeyBindingMetaIndex = KeyBindingMetaIndex(1);

/// The commands that no key runs while a name is typed. F7 and Ctrl+Shift+A, which some of them have, are for no text.
const NOT_IN_A_NAME: [&str; 4] = ["QuickLook", "DeletePermanently", "PutInNewFolder", "Reselect"];

/// The keys in use, and what they were made of.
struct Table {
    own: Rc<Own>,
    chosen: Shortcuts,
    rows: Rc<[Row]>,
    assigned: Rc<[Assigned]>,
}

/// Keys that run a command.
#[derive(Clone)]
pub struct Row {
    /// The command's name.
    pub command: &'static str,
    /// Where they are heard.
    pub area: Area,
    /// The keys.
    pub keys: Keys,
    /// What the command does there, in the words of Glint's own binding of it ([`Binding::what`]), which several commands
    /// can share. None for one that has no keys of Glint's own.
    pub what: Option<&'static str>,
    /// Makes the action that they run.
    pub action: fn() -> Box<dyn Action>,
    /// What the keyboard sends for them.
    sent: Keys,
}

impl Table {
    /// The table for the `chosen` keys, on a keyboard that sends for keys what `sent` says ([`Own::new`]).
    fn new(chosen: Shortcuts, sent: impl Fn(&Keys) -> Keys + 'static) -> Self {
        let (mut bindings, mut keys) = (Vec::new(), Vec::new());
        for binding in BINDINGS {
            if let (Some(command), Some(area)) = (name_of(&*(binding.action)()), area_of(binding.context)) {
                bindings.push(binding);
                keys.push(OwnKeys {
                    command,
                    area,
                    keys: Keys::of_stroke(binding.keys),
                });
            }
        }
        let own = Own::new(COMMANDS.iter().map(Command::name).collect(), keys, sent);
        let in_use = own.in_use(&chosen).into_iter().filter_map(|in_use| {
            let binding = in_use.own.and_then(|at| bindings.get(at));
            let of_it = |binding: &&&Binding| name_of(&*(binding.action)()) == Some(in_use.command);
            let there = |binding: &&&Binding| area_of(binding.context) == Some(in_use.area);
            let words = binding
                .or_else(|| bindings.iter().filter(of_it).find(there))
                .or_else(|| bindings.iter().find(of_it));
            Some(Row {
                command: in_use.command,
                area: in_use.area,
                action: match binding {
                    Some(binding) => binding.action,
                    None => named(in_use.command)?.action,
                },
                what: words.map(|binding| binding.what),
                sent: own.sent(&in_use.keys),
                keys: in_use.keys,
            })
        });
        Self {
            rows: in_use.collect(),
            assigned: own.assigned(&chosen).into(),
            own: Rc::new(own),
            chosen,
        }
    }
}

fn table() -> Rc<Table> {
    IN_USE.with_borrow(Rc::clone)
}

/// All keys in use, in the order of [`BINDINGS`]. The first of a command is the one to show for it.
#[must_use]
pub fn rows() -> Rc<[Row]> {
    table().rows.clone()
}

/// What every command has, in the order of [`COMMANDS`].
#[must_use]
pub fn assigned() -> Rc<[Assigned]> {
    table().assigned.clone()
}

/// Glint's own keys, and the rules for others in their place.
#[must_use]
pub fn own() -> Rc<Own> {
    table().own.clone()
}

/// The command that `action` runs.
#[must_use]
pub fn command_of(action: &dyn Action) -> Option<&'static Command> {
    named(name_of(action)?)
}

/// The keys of the command that `action` runs, each once.
#[must_use]
pub fn keys_of(action: &dyn Action) -> Vec<Keys> {
    let command = name_of(action);
    let table = table();
    let assigned = table.assigned.iter().find(|assigned| Some(assigned.command) == command);
    assigned.map(|assigned| assigned.keys.clone()).unwrap_or_default()
}

/// The keys to show for the command that `action` runs, if it has any.
#[must_use]
pub fn key_of(action: &dyn Action) -> Option<Keys> {
    let command = name_of(action)?;
    let table = table();
    let row = table.rows.iter().find(|row| row.command == command)?;
    Some(row.keys.clone())
}

/// What `keystroke` runs in the files, for a view beside them that has some of their keys too and hears them itself: bound
/// there, they would be taken from the text boxes in it.
#[must_use]
pub fn in_files(keystroke: &Keystroke) -> Option<Box<dyn Action>> {
    let sent = sent(keystroke)?;
    let table = table();
    let in_files = |row: &&Row| matches!(row.area, Area::Files | Area::Window);
    let row = table.rows.iter().filter(in_files).find(|row| row.sent == sent)?;
    Some((row.action)())
}

/// Whether `keystroke` runs `action` in the files ([`in_files`]).
#[must_use]
pub fn runs(keystroke: &Keystroke, action: &dyn Action) -> bool {
    in_files(keystroke).is_some_and(|run| run.partial_eq(action))
}

/// The keys of a press, as they are written on the keyboard. None with the Windows key, which Windows has for itself.
#[must_use]
pub fn pressed(keystroke: &Keystroke, cx: &App) -> Option<Keys> {
    sent(keystroke)?;
    let mapped = KeybindingKeystroke::new_with_mapper(keystroke.clone(), false, cx.keyboard_mapper().as_ref());
    let held = mapped.modifiers();
    Some(Keys {
        ctrl: held.control,
        alt: held.alt,
        shift: held.shift,
        key: mapped.key().to_owned(),
    })
}

/// A press as the keyboard sent it. None with the Windows key.
fn sent(keystroke: &Keystroke) -> Option<Keys> {
    let held = keystroke.modifiers;
    (!held.platform).then(|| Keys {
        ctrl: held.control,
        alt: held.alt,
        shift: held.shift,
        key: keystroke.key.clone(),
    })
}

/// Start-up step 4: binds the keys in use. They follow the keyboard's layout, which says what is sent for them.
pub fn init(cx: &mut App) {
    put(table().chosen.clone(), cx);
    bind(cx);
    cx.on_keyboard_layout_change(|cx| {
        put(table().chosen.clone(), cx);
        bind(cx);
    })
    .detach();
}

/// Has the commands have the `chosen` keys from now on. Before [`init`] nothing is bound yet, and it only remembers them.
pub fn set(cx: &mut App, chosen: &Shortcuts) {
    if table().chosen == *chosen {
        return;
    }
    put(chosen.clone(), cx);
    if cx.key_bindings().borrow().bindings().any(is_ours) {
        bind(cx);
    }
}

fn is_ours(binding: &KeyBinding) -> bool {
    binding.meta() == Some(OURS)
}

/// Makes the table for the `chosen` keys on the keyboard as it is now.
fn put(chosen: Shortcuts, cx: &App) {
    let (keyboard, os) = (cx.keyboard_mapper().clone(), cx.platform_info().os);
    let table = Table::new(chosen, move |keys| {
        let Ok(keystroke) = Keystroke::parse_with_os(&keys.stroke(), os) else {
            return keys.clone();
        };
        let mapped = KeybindingKeystroke::new_with_mapper(keystroke, false, keyboard.as_ref());
        sent(mapped.inner()).unwrap_or_else(|| keys.clone())
    });
    IN_USE.set(Rc::new(table));
}

/// Binds the keys in use, where those from before were: which of two bindings is heard goes by their order too.
fn bind(cx: &mut App) {
    let (ours, refused) = load(cx);
    for problem in refused {
        glint_core::crash::note(format_args!("skipping a key binding GPUI can't parse: {problem}"));
    }
    let mut before: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    let Some(at) = before.iter().position(is_ours) else {
        cx.bind_keys(ours);
        return;
    };
    let mut after = before.split_off(at);
    after.retain(|binding| !is_ours(binding));
    cx.clear_key_bindings();
    cx.bind_keys(before.into_iter().chain(ours).chain(after));
}

/// GPUI's bindings for the keys in use, and the text of each one that it refused. Nothing here panics on a bad one.
fn load(cx: &App) -> (Vec<KeyBinding>, Vec<String>) {
    let (mut bindings, mut refused) = (Vec::new(), Vec::new());
    let mut add = |keys: &Keys, context: &str, action: Box<dyn Action>| {
        let loaded = KeyBindingContextPredicate::parse(context)
            .map_err(|e| e.to_string())
            .and_then(|context| {
                KeyBinding::load(&keys.stroke(), action, Some(Rc::new(context)), false, None, cx)
                    .map_err(|e| e.to_string())
            });
        match loaded {
            Ok(loaded) => bindings.push(loaded.with_meta(OURS)),
            Err(error) => refused.push(format!("{keys} in {context:?}: {error}")),
        }
    };
    let table = table();
    for row in table.rows.iter() {
        add(&row.keys, context_of(row.area), (row.action)());
        // What the files have for a key that types is off in the box of a name, which is in them.
        if row.area == Area::Files && (is_for_text(&row.keys) || NOT_IN_A_NAME.contains(&row.command)) {
            add(&row.keys, "RenameBox > Input", Box::new(NoAction));
        }
        // The palette is over the window, whose keys it doesn't hear. Those that opened it close it.
        if row.area == Area::Window && row.command == "CommandPalette" {
            for context in ["Palette", "Palette > Input"] {
                add(&row.keys, context, (row.action)());
            }
        }
    }
    (bindings, refused)
}

/// The key context of an area.
const fn context_of(area: Area) -> &'static str {
    match area {
        Area::Window => "Workspace",
        Area::Files => "FileList",
        Area::SearchBox => "AddressFind",
        Area::QuickLook => "QuickLook",
        Area::Preview => "Preview",
        Area::Comparison => "Compare",
    }
}

/// The area of a key context.
fn area_of(context: &str) -> Option<Area> {
    const ALL: [Area; 6] = [
        Area::Window,
        Area::Files,
        Area::SearchBox,
        Area::QuickLook,
        Area::Preview,
        Area::Comparison,
    ];
    ALL.into_iter().find(|area| context_of(*area) == context)
}
