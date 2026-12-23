//! The commands that packaged apps add to File Explorer's own menu (`IExplorerCommand`), each in a process of its app's
//! that Windows starts for it.

use super::ShellItems;
use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use std::ffi::OsString;
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoAllowSetForegroundWindow, CoCreateInstance, IBindCtx};
use windows::Win32::UI::Shell::{
    ECF_HASSUBCOMMANDS, ECF_ISSEPARATOR, ECS_CHECKED, ECS_DISABLED, ECS_HIDDEN, IExplorerCommand,
};
use windows::core::{GUID, PWSTR};

#[cfg(any(test, feature = "test-support"))]
pub mod stage;

/// The most commands read from one command's menu, against a list that doesn't end.
const MOST: usize = 64;

/// The class of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommandClass(GUID);

impl CommandClass {
    /// The class that `id` names, such as `CA6CC9F1-867A-481E-951E-A28C5E4F01EA`, in braces or not. `None` when that is
    /// no class id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let bare = id.strip_prefix('{').and_then(|id| id.strip_suffix('}'));
        GUID::try_from(bare.unwrap_or(id)).ok().map(Self)
    }
}

/// A command of a packaged app.
#[derive(Clone, Debug)]
pub struct ExplorerCommand(IExplorerCommand);

/// What a command is in a menu for some items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandFace {
    /// Not there at all.
    Hidden,
    /// A line between commands.
    Line,
    /// An item.
    Item(CommandItem),
}

/// A command as an item of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandItem {
    /// What it says. The letter after an `&` chooses it.
    pub title: String,
    /// Where its picture is, as [`Icon::at`](crate::icon::Icon::at) takes it.
    pub icon: Option<OsString>,
    /// Whether it can be chosen now.
    pub enabled: bool,
    /// Whether it has a tick.
    pub checked: bool,
    /// Whether it opens a menu of [`commands`](ExplorerCommand::commands) instead of doing something itself.
    pub opens: bool,
}

impl ExplorerCommand {
    /// The command of `class`, in its app's process, which is started when it isn't running.
    ///
    /// # Errors
    ///
    /// When no package of this user's has the class, or its process doesn't start.
    pub fn of(class: CommandClass) -> Result<Self, CallError> {
        // SAFETY: a class id that lives until the call returns, and no outer object. Only a process of its own is asked
        // for, so none of the app's code is loaded into this one.
        unsafe { CoCreateInstance(&raw const class.0, None, CLSCTX_LOCAL_SERVER) }
            .named("CoCreateInstance")
            .map(Self)
    }

    /// What the command is for `items`. One that can't say so is hidden.
    #[must_use]
    pub fn face(&self, items: &ShellItems) -> CommandFace {
        // SAFETY: a method of a live command.
        let flags = unsafe { self.0.GetFlags() }.unwrap_or_default();
        if flags & ECF_ISSEPARATOR.0.cast_unsigned() != 0 {
            return CommandFace::Line;
        }
        let array = items.get();
        // SAFETY: a method of a live command, given a live array. It may take its time: this isn't a thread of a window's.
        let state = match unsafe { self.0.GetState(array, true) } {
            Ok(state) => state,
            // It has nothing to say about it, and is there.
            Err(error) if error.code() == E_NOTIMPL => 0,
            Err(_) => return CommandFace::Hidden,
        };
        let has = |flag: i32| state & flag.cast_unsigned() != 0;
        if has(ECS_HIDDEN.0) {
            return CommandFace::Hidden;
        }
        // SAFETY: as above, and the text is this call's to free.
        let title = text(unsafe { self.0.GetTitle(array) });
        #[expect(clippy::disallowed_methods, reason = "a title is text to show")]
        let title = title.map(|title| title.to_string_lossy().into_owned());
        let Some(title) = title else {
            return CommandFace::Hidden;
        };
        CommandFace::Item(CommandItem {
            title,
            // SAFETY: as above.
            icon: text(unsafe { self.0.GetIcon(array) }),
            enabled: !has(ECS_DISABLED.0),
            checked: has(ECS_CHECKED.0),
            opens: flags & ECF_HASSUBCOMMANDS.0.cast_unsigned() != 0,
        })
    }

    /// The commands in the command's own menu. Ask for its [`face`](Self::face) first: some only learn there which they
    /// are.
    #[must_use]
    pub fn commands(&self) -> Vec<Self> {
        // SAFETY: a method of a live command.
        let Ok(list) = (unsafe { self.0.EnumSubCommands() }) else {
            return Vec::new();
        };
        let next = || {
            let mut one = [None];
            // SAFETY: a method of a live list, given room for one command, which it is told by the slice.
            let _ = unsafe { list.Next(&mut one, None) };
            let [one] = one;
            one.map(Self)
        };
        std::iter::from_fn(next).take(MOST).collect()
    }

    /// Runs the command on `items`, as choosing it in File Explorer's menu does. What it opens may come to the front
    /// when this process is there. Returns once the app says it is done, which can take as long as a window of its is
    /// open.
    ///
    /// # Errors
    ///
    /// When the command fails, or its process has ended.
    pub fn run(&self, items: &ShellItems) -> Result<(), CallError> {
        // SAFETY: a live command, and the reserved argument left out. Refused, what the command opens stays behind.
        let _ = unsafe { CoAllowSetForegroundWindow(&self.0, None) };
        // SAFETY: a method of a live command, given a live array and no bind context.
        unsafe { self.0.Invoke(items.get(), None::<&IBindCtx>) }.named("IExplorerCommand::Invoke")
    }
}

/// The text that a command gave, freed. `None` when it has none, or it is empty.
fn text(given: windows::core::Result<PWSTR>) -> Option<OsString> {
    // SAFETY: the methods that give a text allocate it with `CoTaskMemAlloc` for whoever asked, or give null.
    let given = unsafe { CoTaskString::new(given.ok()?) };
    Some(given.to_os_string()).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::stage::Played;
    use super::*;
    use crate::com::Sta;
    use std::path::PathBuf;
    use std::sync::mpsc::channel;

    /// Windows' own folder, as the shell's items.
    fn items() -> ShellItems {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        ShellItems::from_paths(&[windows]).expect("the shell finds Windows' folder")
    }

    #[test]
    fn a_class_is_read_with_braces_and_without() {
        let bare = CommandClass::from_id("CA6CC9F1-867A-481E-951E-A28C5E4F01EA").expect("a class");
        assert_eq!(
            CommandClass::from_id("{ca6cc9f1-867a-481e-951e-a28c5e4f01ea}"),
            Some(bare)
        );
        for wrong in [
            "",
            "Notepad",
            "{CA6CC9F1-867A-481E-951E-A28C5E4F01EA",
            "CA6CC9F1-867A-481E-951E",
        ] {
            assert_eq!(CommandClass::from_id(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_class_that_no_package_has_is_an_error() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let class = CommandClass::from_id("7D1B3A52-5C0E-4C6B-9C6E-0F6E5A3B2C1D").expect("a class");
        let missing = ExplorerCommand::of(class).expect_err("nobody has it");
        assert_eq!(missing.call(), "CoCreateInstance");
    }

    #[test]
    fn a_command_says_what_it_is_and_runs_on_the_items() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let items = items();
        let (ran, runs) = channel();
        let scan = Played::new("Scan with &Test", ran.clone()).icon(r"C:\Test\scan.exe,-2");
        let command = scan.clone().command();
        assert_eq!(
            command.face(&items),
            CommandFace::Item(CommandItem {
                title: "Scan with &Test".into(),
                icon: Some(r"C:\Test\scan.exe,-2".into()),
                enabled: true,
                checked: false,
                opens: false,
            })
        );
        command.run(&items).expect("it runs");
        assert_eq!(runs.try_recv().as_deref(), Ok("Scan with &Test"));

        let failing = Played::new("Fails", ran).command();
        assert_eq!(
            failing.run(&items).expect_err("it fails").call(),
            "IExplorerCommand::Invoke"
        );
    }

    #[test]
    fn a_command_is_hidden_dimmed_or_ticked_as_it_says() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let items = items();
        let (ran, _runs) = channel();
        let face = |state| Played::new("A", ran.clone()).state(state).command().face(&items);
        assert_eq!(face(Ok(ECS_HIDDEN)), CommandFace::Hidden);
        assert_eq!(face(Err(windows::Win32::Foundation::E_FAIL)), CommandFace::Hidden);
        let item = |state| match face(state) {
            CommandFace::Item(item) => (item.enabled, item.checked),
            other => panic!("{other:?}"),
        };
        assert_eq!(item(Err(E_NOTIMPL)), (true, false));
        assert_eq!(item(Ok(ECS_DISABLED)), (false, false));
        assert_eq!(item(Ok(ECS_CHECKED)), (true, true));
        assert_eq!(
            Played::new("", ran.clone()).command().face(&items),
            CommandFace::Hidden,
            "nothing to show"
        );
    }

    #[test]
    fn a_menu_of_its_own_gives_its_commands_and_lines_in_order() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let items = items();
        let (ran, runs) = channel();
        let menu = Played::new("Test", ran.clone())
            .with(vec![
                Played::new("One", ran.clone()),
                Played::line(ran.clone()),
                Played::new("Two", ran),
            ])
            .command();
        let CommandFace::Item(item) = menu.face(&items) else {
            panic!("it is an item");
        };
        assert!(item.opens);
        let commands = menu.commands();
        let titles: Vec<String> = commands
            .iter()
            .map(|command| match command.face(&items) {
                CommandFace::Item(item) => item.title,
                CommandFace::Line => "-".into(),
                CommandFace::Hidden => String::new(),
            })
            .collect();
        assert_eq!(titles, ["One", "-", "Two"]);
        commands.last().expect("three").run(&items).expect("it runs");
        assert_eq!(runs.try_recv().as_deref(), Ok("Two"));
    }
}
