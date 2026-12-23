//! A packaged app's command that a test plays, in this process.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::ExplorerCommand;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL, E_OUTOFMEMORY, S_FALSE, S_OK};
use windows::Win32::System::Com::{CoTaskMemAlloc, IBindCtx};
use windows::Win32::UI::Shell::{
    _EXPCMDSTATE, ECF_HASSUBCOMMANDS, ECF_ISSEPARATOR, ECS_ENABLED, IEnumExplorerCommand, IEnumExplorerCommand_Impl,
    IExplorerCommand, IExplorerCommand_Impl, IShellItemArray,
};
use windows::core::{BOOL, GUID, HRESULT, PWSTR, Ref, Result, implement};

/// A command to play. When it runs, its title is told to whoever listens, and one called "Fails" fails.
#[derive(Clone, Debug)]
pub struct Played {
    title: String,
    icon: Option<String>,
    state: std::result::Result<_EXPCMDSTATE, HRESULT>,
    line: bool,
    commands: Vec<Self>,
    ran: Sender<String>,
}

impl Played {
    /// A command that is there, and says `title`.
    #[must_use]
    pub fn new(title: &str, ran: Sender<String>) -> Self {
        Self {
            title: title.into(),
            icon: None,
            state: Ok(ECS_ENABLED),
            line: false,
            commands: Vec::new(),
            ran,
        }
    }

    /// A line between commands.
    #[must_use]
    pub fn line(ran: Sender<String>) -> Self {
        Self {
            line: true,
            ..Self::new("", ran)
        }
    }

    /// The command with a picture at `location`.
    #[must_use]
    pub fn icon(self, location: &str) -> Self {
        Self {
            icon: Some(location.into()),
            ..self
        }
    }

    /// The command in `state`, or with an error where it says which.
    #[must_use]
    pub fn state(self, state: std::result::Result<_EXPCMDSTATE, HRESULT>) -> Self {
        Self { state, ..self }
    }

    /// The command with `commands` in a menu of its own.
    #[must_use]
    pub fn with(self, commands: Vec<Self>) -> Self {
        Self { commands, ..self }
    }

    /// The command as the shell's own.
    #[must_use]
    pub fn command(self) -> ExplorerCommand {
        ExplorerCommand(Command(self).into())
    }
}

#[implement(IExplorerCommand)]
struct Command(Played);

/// `text` for whoever asked, to free.
///
/// # Errors
///
/// When there is no memory for it.
fn given(text: &str) -> Result<PWSTR> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: a number only.
    let memory = unsafe { CoTaskMemAlloc(size_of_val(units.as_slice())) }.cast::<u16>();
    if memory.is_null() {
        return Err(E_OUTOFMEMORY.into());
    }
    // SAFETY: room that was just made for all of `units`, and isn't theirs.
    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), memory, units.len()) };
    Ok(PWSTR(memory))
}

impl IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        given(&self.0.title)
    }

    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        given(self.0.icon.as_deref().ok_or(E_NOTIMPL)?)
    }

    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Err(E_NOTIMPL.into())
    }

    fn GetState(&self, _: Ref<IShellItemArray>, _: BOOL) -> Result<u32> {
        Ok(self.0.state?.0.cast_unsigned())
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        items.ok()?;
        // The test may have all it wanted.
        let _ = self.0.ran.send(self.0.title.clone());
        if self.0.title == "Fails" {
            Err(E_FAIL.into())
        } else {
            Ok(())
        }
    }

    fn GetFlags(&self) -> Result<u32> {
        let mut flags = 0;
        if self.0.line {
            flags |= ECF_ISSEPARATOR.0;
        }
        if !self.0.commands.is_empty() {
            flags |= ECF_HASSUBCOMMANDS.0;
        }
        Ok(flags.cast_unsigned())
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Ok(List {
            commands: self.0.commands.clone(),
            next: AtomicUsize::new(0),
        }
        .into())
    }
}

#[implement(IEnumExplorerCommand)]
struct List {
    commands: Vec<Played>,
    next: AtomicUsize,
}

impl IEnumExplorerCommand_Impl for List_Impl {
    fn Next(&self, count: u32, into: *mut Option<IExplorerCommand>, fetched: *mut u32) -> HRESULT {
        let command = self.commands.get(self.next.fetch_add(1, Ordering::Relaxed));
        let Some(command) = command.filter(|_| count != 0) else {
            return S_FALSE;
        };
        // SAFETY: the caller has room for `count` commands, which is at least one, and none is there yet.
        unsafe { into.write(Some(Command(command.clone()).into())) };
        if !fetched.is_null() {
            // SAFETY: a number of the caller's, when it gave one.
            unsafe { fetched.write(1) };
        }
        if count == 1 { S_OK } else { S_FALSE }
    }

    fn Skip(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Reset(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}
