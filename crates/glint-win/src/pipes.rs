//! Named pipes that no other user's programs get to, and none on another PC.

use crate::error::{CallError, Named};
use crate::security::user_sid;
use crate::text::wide;
use glint_num::size_u32;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{HANDLE, HLOCAL, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::core::{Owned, PCWSTR};

/// How many bytes Windows keeps for each end of a pipe until they are read.
const BUFFER: u32 = 1 << 16;

/// The name of a pipe of bytes, such as `\\.\pipe\glint`, which only this process serves for as long as this lives. Only
/// the programs of the user that it runs as can open the pipe.
///
/// It is the first instance of the pipe. Windows gives what that one has to all that come after it, so they are made as
/// any others are. This one takes no client.
#[derive(Debug)]
pub struct HeldName(OwnedHandle);

impl HeldName {
    /// Takes `name`, which begins with `\\.\pipe\`.
    ///
    /// # Errors
    ///
    /// When there is a pipe with this name already, whoever has it, or Windows can't make one.
    pub fn take(name: &str) -> Result<Self, CallError> {
        let user = user_sid()?;
        // It is the user's own, and nobody else is let in, whatever the folder of the pipes would add.
        let held = Self(instance(name, &format!("O:{user}D:P(A;;FA;;;{user})"))?);
        // Windows lets clients come to an instance from its beginning on, unless that says otherwise.
        // SAFETY: the pipe is open as long as `held`.
        unsafe { DisconnectNamedPipe(HANDLE(held.0.as_raw_handle())) }.named("DisconnectNamedPipe")?;
        Ok(held)
    }
}

/// The first instance of the pipe called `name`. `security` says whose it is and who may open it, as Windows writes a
/// security descriptor.
///
/// # Errors
///
/// When there is one already, or Windows can't make it.
fn instance(name: &str, security: &str) -> Result<OwnedHandle, CallError> {
    let (name, written) = (wide(name), wide(security));
    let mut security = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `written` ends in a zero and outlives the call, and `security` is a live local that it fills in.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(written.as_ptr()),
            SDDL_REVISION_1,
            &raw mut security,
            None,
        )
    }
    .named("ConvertStringSecurityDescriptorToSecurityDescriptorW")?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(security.0)) };
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_u32::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: security.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: `name` ends in a zero, and it and `attributes`, with the descriptor in that, outlive the call.
    let pipe = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER,
            BUFFER,
            0,
            Some(&raw const attributes),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(CallError::last("CreateNamedPipeW"));
    }
    // SAFETY: a handle just made, which nothing else owns or closes.
    Ok(unsafe { OwnedHandle::from_raw_handle(pipe.0) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::{has_medium_integrity, owner_of};
    use std::fs::{File, OpenOptions};
    use std::io::{self, Read as _, Write as _};
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY};
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION};
    use windows::core::PWSTR;

    /// The name of a pipe that only the test `of` has.
    fn name(of: &str) -> String {
        format!(r"\\.\pipe\glint-win-{of}-{}", std::process::id())
    }

    /// Opens the pipe called `name` as a program does that wants to talk.
    ///
    /// # Errors
    ///
    /// What Windows says when it doesn't.
    fn open(name: &str) -> io::Result<File> {
        OpenOptions::new().read(true).write(true).open(name)
    }

    /// Another instance of the pipe called `name`, as any program makes one that says nothing of its security.
    fn another(name: &str) -> OwnedHandle {
        let name = wide(name);
        // SAFETY: `name` ends in a zero and outlives the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                None,
            )
        };
        assert_ne!(pipe, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
        // SAFETY: a handle just made, which nothing else owns or closes.
        unsafe { OwnedHandle::from_raw_handle(pipe.0) }
    }

    /// Whose `pipe` is, and who may open it, as Windows writes that.
    fn security_of(pipe: &OwnedHandle) -> String {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let of = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
        let pipe = HANDLE(pipe.as_raw_handle());
        // SAFETY: the pipe is open, and `descriptor` is a live local that the call fills in.
        unsafe {
            GetSecurityInfo(
                pipe,
                SE_KERNEL_OBJECT,
                of,
                None,
                None,
                None,
                None,
                Some(&raw mut descriptor),
            )
        }
        .ok()
        .unwrap();
        // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
        let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
        let mut text = PWSTR::null();
        // SAFETY: the descriptor is a valid one, and `text` is a live local that the call fills in.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, SDDL_REVISION_1, of, &raw mut text, None)
        }
        .unwrap();
        // SAFETY: the call allocated `text` with `LocalAlloc`, and nothing else frees it.
        let _text = unsafe { Owned::new(HLOCAL(text.0.cast())) };
        // SAFETY: the call succeeded, so `text` ends in a zero, and it is freed after this.
        unsafe { text.to_string() }.unwrap()
    }

    #[test]
    fn a_name_is_held_by_one_and_free_after_it() {
        let name = name("held");
        let held = HeldName::take(&name).unwrap();
        let second = HeldName::take(&name).unwrap_err();
        assert_eq!(second.call(), "CreateNamedPipeW");
        assert_eq!(second.code(), ERROR_ACCESS_DENIED.to_hresult());
        drop(held);
        let gone = open(&name).unwrap_err().raw_os_error();
        assert_eq!(gone, Some(ERROR_FILE_NOT_FOUND.0.cast_signed()));
        HeldName::take(&name).unwrap();
    }

    #[test]
    fn a_held_name_takes_no_client_by_itself() {
        let name = name("busy");
        let _held = HeldName::take(&name).unwrap();
        for _ in 0..2 {
            let busy = open(&name).unwrap_err().raw_os_error();
            assert_eq!(busy, Some(ERROR_PIPE_BUSY.0.cast_signed()));
        }
        let mut instance = File::from(another(&name));
        let mut client = open(&name).unwrap();
        client.write_all(b"well").unwrap();
        let mut said = [0; 4];
        instance.read_exact(&mut said).unwrap();
        assert_eq!(&said, b"well");
    }

    #[test]
    fn all_instances_are_the_users_alone_whoever_made_them() {
        let name = name("whose");
        let held = HeldName::take(&name).unwrap();
        let user = user_sid().unwrap();
        let (first, second) = (security_of(&held.0), security_of(&another(&name)));
        // The built-in administrator, whom CI runs as, is written with two letters.
        let written = if user.ends_with("-500") { "LA" } else { user.as_str() };
        assert_eq!(first, format!("O:{written}D:P(A;;FA;;;{written})"));
        assert_eq!(second, first);
        let _instance = another(&name);
        assert_eq!(owner_of(open(&name).unwrap()).unwrap(), user);
    }

    #[test]
    fn a_pipe_of_low_integrity_is_known_though_it_is_the_users_too() {
        let user = user_sid().unwrap();
        let cases = [
            ("unlabeled", "", true),
            ("low", "S:(ML;;NW;;;LW)", false),
            ("medium", "S:(ML;;NW;;;ME)", true),
        ];
        for (of, label, is_medium) in cases {
            let name = name(of);
            let _pipe = instance(&name, &format!("O:{user}D:P(A;;FA;;;{user}){label}")).unwrap();
            let opened = open(&name).unwrap();
            assert_eq!(owner_of(&opened).unwrap(), user, "{of}");
            assert_eq!(has_medium_integrity(&opened).unwrap(), is_medium, "{of}");
        }
    }
}
