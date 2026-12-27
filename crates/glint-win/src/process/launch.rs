//! Starting a program, with the rights of this process or with those of an ordinary one.
//!
//! The standard library starts all with the rights of this process. Where these are an administrator's, a program without
//! them needs a token of its own, which the library can't give it. So that way of starting one is here, with all that the
//! library does besides: the command line, the environment and the pipes.

mod text;

use super::is_always_admin;
use crate::security::ordinary;
use crate::sync::wait;
use crate::text::{from_wide, wide_path};
use glint_num::size_u32;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::marker::PhantomData;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::{CommandExt as _, ExitStatusExt as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, MAX_PATH, SetHandleInformation};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, STARTUPINFOW, TerminateProcess, UpdateProcThreadAttribute,
};
use windows::core::{PCWSTR, PWSTR};

/// Where there is nothing to read, and what is written is gone.
const NOTHING: &str = r"\\.\NUL";

/// A program to start. It can't be printed: there can be a key in its environment.
#[derive(Default)]
pub struct Launch {
    /// The file it is in, with its folder.
    pub program: PathBuf,
    /// What it is started with. It gets each as it is.
    pub args: Vec<OsString>,
    /// What comes after these on its command line, as it is written there.
    pub rest: OsString,
    /// The folder it runs in. Without one it is this process's.
    pub folder: Option<PathBuf>,
    /// What it finds in its environment beside what this process has in its own. A name without a value is one that it
    /// doesn't find there. The last one for a name counts.
    pub env: Vec<(OsString, Option<OsString>)>,
    /// Whether it finds nothing there but that.
    pub is_env_bare: bool,
    /// How Windows makes its process, such as with `CREATE_NO_WINDOW`.
    pub flags: u32,
    /// What it reads.
    pub input: Stream,
    /// What it writes to.
    pub output: Stream,
    /// What it writes errors to.
    pub errors: Stream,
}

/// What a program reads, or writes to.
#[derive(Debug, Default)]
pub enum Stream {
    /// What this process has for that. If it has nothing, a console of the program's own has.
    #[default]
    Shared,
    /// Nothing: there is nothing to read, and what is written is gone.
    Nothing,
    /// A pipe, whose other end is in [`Started`].
    Pipe,
    /// This.
    To(OwnedHandle),
}

/// A program that was started, with this process's ends of its pipes.
pub struct Started {
    /// The program.
    pub child: Child,
    /// What is written here, it reads.
    pub input: Option<Box<dyn Write + Send>>,
    /// What it writes.
    pub output: Option<Box<dyn Read + Send>>,
    /// What it writes of errors.
    pub errors: Option<Box<dyn Read + Send>>,
}

impl Launch {
    /// Starts it with the rights of this process.
    ///
    /// # Errors
    ///
    /// When Windows can't start it.
    pub fn start(self) -> io::Result<Started> {
        let mut command = Command::new(self.program);
        command.args(self.args).creation_flags(self.flags);
        if !self.rest.is_empty() {
            command.raw_arg(self.rest);
        }
        if let Some(folder) = self.folder {
            command.current_dir(folder);
        }
        if self.is_env_bare {
            command.env_clear();
        }
        for (name, value) in self.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        command.stdin(self.input).stdout(self.output).stderr(self.errors);
        let mut child = command.spawn()?;
        Ok(Started {
            input: child.stdin.take().map(|pipe| Box::new(pipe) as _),
            output: child.stdout.take().map(|pipe| Box::new(pipe) as _),
            errors: child.stderr.take().map(|pipe| Box::new(pipe) as _),
            child: Child(child.into()),
        })
    }

    /// Starts it for those who shall not have an administrator's rights: where this process has them only because all
    /// programs of the user do ([`is_always_admin`]), it gets an ordinary program's. That keeps it from changing what
    /// only administrators may. It doesn't shut it in: the user's other programs are administrators there, and do what
    /// it has them do.
    ///
    /// Everywhere else it has the rights of this process. One that was started as administrator can't use this for that:
    /// what it starts could get its rights back.
    ///
    /// # Errors
    ///
    /// When Windows can't start it.
    pub fn start_ordinary(self) -> io::Result<Started> {
        if is_always_admin() {
            self.start_lowered()
        } else {
            self.start()
        }
    }

    /// Starts it with the rights of an ordinary program, whatever this process has.
    ///
    /// # Errors
    ///
    /// When Windows can't start it.
    fn start_lowered(self) -> io::Result<Started> {
        // As Windows reads it, without dots and spaces at its end: `list.cmd.` is a script too.
        let program = std::path::absolute(&self.program)?;
        let (program, line) = if is_script(&program) {
            (prompt()?, text::script_line(&program, &self.args, &self.rest)?)
        } else {
            let line = text::program_line(&program, &self.args, &self.rest)?;
            (program, line)
        };
        let (reads, input) = self.input.read()?;
        let (writes, output) = self.output.written(io::stdout())?;
        let (writes_errors, errors) = self.errors.written(io::stderr())?;
        let new = New {
            program: wide_path(&program),
            line,
            folder: self.folder.map(|folder| text::ended(folder.as_os_str())).transpose()?,
            environment: text::environment(self.is_env_bare, &self.env)?,
            flags: PROCESS_CREATION_FLAGS(self.flags),
            streams: [reads, writes, writes_errors],
        };
        Ok(Started {
            child: Child(new.process()?),
            input: input.map(|pipe| Box::new(pipe) as _),
            output: output.map(|pipe| Box::new(pipe) as _),
            errors: errors.map(|pipe| Box::new(pipe) as _),
        })
    }
}

impl From<Stream> for Stdio {
    fn from(stream: Stream) -> Self {
        match stream {
            Stream::Shared => Self::inherit(),
            Stream::Nothing => Self::null(),
            Stream::Pipe => Self::piped(),
            Stream::To(handle) => handle.into(),
        }
    }
}

impl Stream {
    /// What a program gets to read, if anything, and this process's end of it if that is a pipe.
    ///
    /// # Errors
    ///
    /// When Windows can't make it.
    fn read(self) -> io::Result<(Option<OwnedHandle>, Option<PipeWriter>)> {
        Ok(match self {
            Self::Shared => (shared(io::stdin().as_handle())?, None),
            Self::Nothing => (Some(File::open(NOTHING)?.into()), None),
            Self::Pipe => {
                let (theirs, ours) = io::pipe()?;
                (Some(theirs.into()), Some(ours))
            }
            Self::To(handle) => (Some(handle), None),
        })
    }

    /// What a program gets to write to, if anything, and this process's end of it if that is a pipe. `own` is what this
    /// process has.
    ///
    /// # Errors
    ///
    /// When Windows can't make it.
    fn written(self, own: impl AsHandle) -> io::Result<(Option<OwnedHandle>, Option<PipeReader>)> {
        Ok(match self {
            Self::Shared => (shared(own.as_handle())?, None),
            Self::Nothing => (Some(File::options().write(true).open(NOTHING)?.into()), None),
            Self::Pipe => {
                let (ours, theirs) = io::pipe()?;
                (Some(theirs.into()), Some(ours))
            }
            Self::To(handle) => (Some(handle), None),
        })
    }
}

/// A handle of its own for what this process reads or writes to. `None` when there is nothing: what Windows has then is no
/// handle to that, and a copy of it would be one to this process itself.
///
/// # Errors
///
/// When Windows can't make it.
fn shared(own: BorrowedHandle<'_>) -> io::Result<Option<OwnedHandle>> {
    let is_one = !HANDLE(own.as_raw_handle()).is_invalid();
    is_one.then(|| own.try_clone_to_owned()).transpose()
}

/// Whether Command Prompt runs what is at `path`.
fn is_script(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|own| own.eq_ignore_ascii_case("cmd") || own.eq_ignore_ascii_case("bat"))
}

/// Command Prompt, wherever Windows has it.
///
/// # Errors
///
/// When Windows doesn't say.
fn prompt() -> io::Result<PathBuf> {
    let mut folder = [0; MAX_PATH as usize];
    // SAFETY: the buffer is a live local.
    let length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    match folder.get(..length) {
        Some(folder @ [_, ..]) => Ok(PathBuf::from(from_wide(folder)).join("cmd.exe")),
        _ => Err(io::Error::last_os_error()),
    }
}

/// All that Windows needs for a process. The texts end in a zero, and the environment in two.
struct New {
    program: Vec<u16>,
    line: Vec<u16>,
    folder: Option<Vec<u16>>,
    environment: Vec<u16>,
    flags: PROCESS_CREATION_FLAGS,
    /// What it reads and what it writes to, where there is anything.
    streams: [Option<OwnedHandle>; 3],
}

impl New {
    /// Makes the process, with the rights of an ordinary program.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    fn process(mut self) -> io::Result<OwnedHandle> {
        let token = ordinary::token().map_err(io::Error::other)?;
        let handle = |stream: &OwnedHandle| HANDLE(stream.as_raw_handle());
        let streams = self.streams.each_ref();
        // Zero says that there is none. With `INVALID_HANDLE_VALUE`, Command Prompt ends a script where it first says
        // something or has a pipe.
        let streams = streams.map(|stream| stream.as_ref().map(handle).unwrap_or_default());
        let shared: Vec<_> = streams.into_iter().filter(|handle| !handle.is_invalid()).collect();
        for handle in &shared {
            // Until this returns: whatever the standard library starts at that moment gets it too.
            // SAFETY: the handle is open as long as `self`.
            unsafe { SetHandleInformation(*handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
                .map_err(|_| io::Error::last_os_error())?;
        }
        let only = Inherited::only(&shared)?;
        let [input, output, errors] = streams;
        let mut startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_u32::<STARTUPINFOEXW>(),
                hStdInput: input,
                hStdOutput: output,
                hStdError: errors,
                ..Default::default()
            },
            lpAttributeList: only.list,
        };
        if !shared.is_empty() {
            startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        }
        let folder = self
            .folder
            .as_ref()
            .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr()));
        let mut made = PROCESS_INFORMATION::default();
        // SAFETY: the token is open. The texts are of `self` and end as they must, and `line` is a buffer that the call
        // may write to. `startup` says its size, and the list and the handles in it are alive. `made` is a live local that
        // the call fills in. All of them outlive it.
        unsafe {
            CreateProcessAsUserW(
                Some(HANDLE(token.as_raw_handle())),
                PCWSTR(self.program.as_ptr()),
                Some(PWSTR(self.line.as_mut_ptr())),
                None,
                None,
                !shared.is_empty(),
                self.flags | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                Some(self.environment.as_ptr().cast()),
                folder,
                (&raw const startup).cast(),
                &raw mut made,
            )
        }
        .map_err(|_| io::Error::last_os_error())?;
        // SAFETY: the call gave this caller both handles, which nothing else owns or closes.
        let (process, _thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(made.hProcess.0),
                OwnedHandle::from_raw_handle(made.hThread.0),
            )
        };
        Ok(process)
    }
}

/// Says which handles a new process gets of this one: some alone, whatever others there are that it could get.
struct Inherited<'a> {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    /// Where the list is. It has pointers in it.
    _memory: Vec<usize>,
    /// The list points to the handles.
    handles: PhantomData<&'a [HANDLE]>,
}

impl<'a> Inherited<'a> {
    /// It gets the `handles` alone.
    ///
    /// # Errors
    ///
    /// When Windows can't make that list.
    fn only(handles: &'a [HANDLE]) -> io::Result<Self> {
        let mut size = 0;
        // It fails, and tells how many bytes a list for one thing to say takes.
        // SAFETY: there is no list yet, and `size` is a live local that the call fills in.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &raw mut size) };
        let mut memory = vec![0_usize; size.div_ceil(size_of::<usize>())];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(memory.as_mut_ptr().cast());
        // SAFETY: `memory` has the `size` bytes that the call asked for.
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &raw mut size) }
            .map_err(|_| io::Error::last_os_error())?;
        let this = Self {
            list,
            _memory: memory,
            handles: PhantomData,
        };
        if !handles.is_empty() {
            // SAFETY: the list was just made, for one thing. The handles, whose size is passed, are borrowed as long as it.
            unsafe {
                UpdateProcThreadAttribute(
                    list,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    Some(handles.as_ptr().cast()),
                    size_of_val(handles),
                    None,
                    None,
                )
            }
            .map_err(|_| io::Error::last_os_error())?;
        }
        Ok(this)
    }
}

impl Drop for Inherited<'_> {
    fn drop(&mut self) {
        // SAFETY: `only` has made the list, and its memory is freed after this.
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}

/// A program that this process has started. It goes on when this is dropped.
#[derive(Debug)]
pub struct Child(OwnedHandle);

impl Child {
    /// How it has ended, once it has.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say.
    pub fn wait(&self) -> io::Result<ExitStatus> {
        wait(self.0.as_handle(), Duration::MAX).map_err(io::Error::other)?;
        let mut code = 0;
        // SAFETY: the process is open, and `code` is a live local that the call fills in.
        unsafe { GetExitCodeProcess(HANDLE(self.0.as_raw_handle()), &raw mut code) }
            .map_err(|_| io::Error::last_os_error())?;
        Ok(ExitStatus::from_raw(code))
    }

    /// Whether it has ended.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        wait(self.0.as_handle(), Duration::ZERO).unwrap_or_default()
    }

    /// Ends it, if it hasn't ended already.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    pub fn kill(&self) -> io::Result<()> {
        // SAFETY: the process is open.
        let ended = unsafe { TerminateProcess(HANDLE(self.0.as_raw_handle()), 1) };
        ended.or_else(|_| {
            let error = io::Error::last_os_error();
            if self.has_ended() { Ok(()) } else { Err(error) }
        })
    }
}

impl AsHandle for Child {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

#[cfg(test)]
mod tests;
