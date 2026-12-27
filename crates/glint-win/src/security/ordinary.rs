//! The rights of an ordinary program: whether Windows has them for the user at all, and a token with them where it hasn't.

use super::{Descriptor, process_token, set_integrity, user_sid};
use crate::error::{CallError, Named};
use glint_num::size_u32;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    ACL, CreateRestrictedToken, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation, LUA_TOKEN,
    PSID, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DEFAULT_DACL, TOKEN_DUPLICATE,
    TOKEN_ELEVATION_TYPE, TOKEN_OWNER, TOKEN_QUERY, TokenDefaultDacl, TokenElevationType, TokenElevationTypeDefault,
    TokenOwner,
};
use windows::Win32::System::SystemServices::SECURITY_MANDATORY_MEDIUM_RID;
use windows::core::BOOL;

/// The account of Windows itself. Its rights are its own, and no token of it is without them.
const SYSTEM: &str = "S-1-5-18";

/// Whether Windows has the same rights for all programs of the user of this process. User Account Control splits an
/// administrator's token in two, and gives ordinary programs the one without an administrator's rights.
///
/// # Errors
///
/// When the process's token can't be opened or read.
pub(crate) fn has_one_token() -> Result<bool, CallError> {
    let token = process_token(TOKEN_QUERY)?;
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut len = 0;
    // SAFETY: `token` is open. `kind`, of the size passed, and `len` are live locals that the call fills in.
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenElevationType,
            Some((&raw mut kind).cast()),
            size_u32::<TOKEN_ELEVATION_TYPE>(),
            &raw mut len,
        )
    }
    .named("GetTokenInformation")?;
    Ok(kind == TokenElevationTypeDefault && user_sid()? != SYSTEM)
}

/// A copy of this process's token without an administrator's rights, as an ordinary program of the user has one where
/// User Account Control is on.
///
/// # Errors
///
/// When the process's token can't be opened, or Windows can't make such a copy.
pub(crate) fn token() -> Result<OwnedHandle, CallError> {
    let own = process_token(TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT)?;
    let mut token = HANDLE::default();
    // SAFETY: `own` is open, and `token` is a live local that the call fills in.
    unsafe { CreateRestrictedToken(HANDLE(own.as_raw_handle()), LUA_TOKEN, None, None, None, &raw mut token) }
        .named("CreateRestrictedToken")?;
    // SAFETY: a handle just made, which nothing else owns or closes.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    // What a program makes would still belong to the administrators, and be for them alone: it couldn't open that itself.
    let user = user_sid()?;
    give(
        &token,
        &Descriptor::read(&format!("O:{user}D:(A;;GA;;;{user})(A;;GA;;;SY)"))?,
    )?;
    set_integrity(&token, SECURITY_MANDATORY_MEDIUM_RID)?;
    Ok(token)
}

/// Has all that is made with `token` belong to the owner in `security`, and be for those in its list, unless whoever makes
/// it says otherwise.
///
/// # Errors
///
/// When Windows doesn't let the token have these.
fn give(token: &OwnedHandle, security: &Descriptor) -> Result<(), CallError> {
    let mut owner = PSID::default();
    let mut list = std::ptr::null_mut::<ACL>();
    let (mut is_there, mut is_default) = (BOOL::default(), BOOL::default());
    // SAFETY: the descriptor is a valid one as long as `security`, and the others are live locals that the call fills in.
    unsafe { GetSecurityDescriptorOwner(security.as_ptr(), &raw mut owner, &raw mut is_default) }
        .named("GetSecurityDescriptorOwner")?;
    // SAFETY: as above.
    unsafe { GetSecurityDescriptorDacl(security.as_ptr(), &raw mut is_there, &raw mut list, &raw mut is_default) }
        .named("GetSecurityDescriptorDacl")?;
    let (owner, list) = (TOKEN_OWNER { Owner: owner }, TOKEN_DEFAULT_DACL { DefaultDacl: list });
    let token = HANDLE(token.as_raw_handle());
    // SAFETY: `token` is open. `owner` and the SID in `security` that it points to outlive the call, which only reads them.
    unsafe { SetTokenInformation(token, TokenOwner, (&raw const owner).cast(), size_u32::<TOKEN_OWNER>()) }
        .named("SetTokenInformation")?;
    // SAFETY: as above, for the list.
    unsafe {
        SetTokenInformation(
            token,
            TokenDefaultDacl,
            (&raw const list).cast(),
            size_u32::<TOKEN_DEFAULT_DACL>(),
        )
    }
    .named("SetTokenInformation")
}
