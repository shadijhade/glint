//! A Windows share as a connection (`\\nas\photos`, [#10](https://github.com/shadijhade/glint/issues/10)): Glint signs
//! in to it with Windows' own SMB client, the one File Explorer uses, and then reads and writes it at its own path, as
//! any folder on this PC. The sign-in is deviceless (`WNetAddConnection2` with no local name): no drive letter, nothing
//! in File Explorer, and Windows doesn't bring it back at the next logon, so Glint signs in again, once a session, the
//! first time it lists, opens or changes something there ([`ensure`]).
//!
//! A connection may also be for a whole server (`\\nas`, [#72](https://github.com/shadijhade/glint/issues/72)): it opens
//! as the list of what the server shares, and its account opens every share there that has no connection of its own.
//! Such a sign-in is one for the server (`WNetAddConnection2` with its name alone), which Windows then uses for each
//! share. "Place" below is either of the two, a share or a server.
//!
//! The user name is the connection's; the password is in Windows Credential Manager (`"<app>/remote/<id>"`), never in
//! Glint's settings. Where Windows' client stops, Glint goes on: another account on the same server through another
//! name of it ([`aliases`]), a refused password not tried again until it changes, why a share won't open ([`Trouble`]),
//! and a sleeping NAS, reported at once and woken with Wake-on-LAN ([`asleep`], [`wake`]).

use super::{Connection, SecretError, connections, secrets};
use crate::host::async_runtime::JoinError;
use crate::said;
use glint_model::cut::after_prefix;
use glint_model::english;
use glint_model::paths::is_network_path;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows' answers about a share, as the numbers its calls give: Win32 errors, and the NTSTATUS some SMB answers
/// come as (the same 32 bits).
mod win {
    use windows::Win32::Foundation as w;

    pub(super) const NO_ERROR: u32 = w::NO_ERROR.0;
    pub(super) const ERROR_ACCESS_DENIED: u32 = w::ERROR_ACCESS_DENIED.0;
    pub(super) const ERROR_BAD_NETPATH: u32 = w::ERROR_BAD_NETPATH.0;
    pub(super) const ERROR_UNEXP_NET_ERR: u32 = w::ERROR_UNEXP_NET_ERR.0;
    pub(super) const ERROR_NETNAME_DELETED: u32 = w::ERROR_NETNAME_DELETED.0;
    pub(super) const ERROR_NETWORK_ACCESS_DENIED: u32 = w::ERROR_NETWORK_ACCESS_DENIED.0;
    pub(super) const ERROR_BAD_NET_NAME: u32 = w::ERROR_BAD_NET_NAME.0;
    pub(super) const ERROR_INVALID_PASSWORD: u32 = w::ERROR_INVALID_PASSWORD.0;
    pub(super) const ERROR_SEM_TIMEOUT: u32 = w::ERROR_SEM_TIMEOUT.0;
    pub(super) const ERROR_SESSION_CREDENTIAL_CONFLICT: u32 = w::ERROR_SESSION_CREDENTIAL_CONFLICT.0;
    pub(super) const ERROR_NO_NETWORK: u32 = w::ERROR_NO_NETWORK.0;
    pub(super) const ERROR_NETWORK_UNREACHABLE: u32 = w::ERROR_NETWORK_UNREACHABLE.0;
    pub(super) const ERROR_HOST_UNREACHABLE: u32 = w::ERROR_HOST_UNREACHABLE.0;
    pub(super) const ERROR_CONNECTION_ABORTED: u32 = w::ERROR_CONNECTION_ABORTED.0;
    pub(super) const ERROR_NOT_AUTHENTICATED: u32 = w::ERROR_NOT_AUTHENTICATED.0;
    pub(super) const ERROR_SMB_GUEST_LOGON_BLOCKED: u32 = w::ERROR_SMB_GUEST_LOGON_BLOCKED.0;
    pub(super) const ERROR_LOGON_FAILURE: u32 = w::ERROR_LOGON_FAILURE.0;
    pub(super) const ERROR_ACCOUNT_RESTRICTION: u32 = w::ERROR_ACCOUNT_RESTRICTION.0;
    pub(super) const ERROR_PASSWORD_EXPIRED: u32 = w::ERROR_PASSWORD_EXPIRED.0;
    pub(super) const ERROR_ACCOUNT_DISABLED: u32 = w::ERROR_ACCOUNT_DISABLED.0;
    pub(super) const ERROR_LOGON_TYPE_NOT_GRANTED: u32 = w::ERROR_LOGON_TYPE_NOT_GRANTED.0;
    pub(super) const ERROR_ACCOUNT_EXPIRED: u32 = w::ERROR_ACCOUNT_EXPIRED.0;
    pub(super) const ERROR_PASSWORD_MUST_CHANGE: u32 = w::ERROR_PASSWORD_MUST_CHANGE.0;
    pub(super) const ERROR_ACCOUNT_LOCKED_OUT: u32 = w::ERROR_ACCOUNT_LOCKED_OUT.0;
    pub(super) const ERROR_BAD_USERNAME: u32 = w::ERROR_BAD_USERNAME.0;
    pub(super) const STATUS_INVALID_SIGNATURE: u32 = w::STATUS_INVALID_SIGNATURE.0.cast_unsigned();
    pub(super) const STATUS_SMB_GUEST_LOGON_BLOCKED: u32 = w::STATUS_SMB_GUEST_LOGON_BLOCKED.0.cast_unsigned();
    pub(super) const STATUS_SMB_NO_SIGNING_ALGORITHM_OVERLAP: u32 =
        w::STATUS_SMB_NO_SIGNING_ALGORITHM_OVERLAP.0.cast_unsigned();
}

/// A place Glint signed in to this session: the connection's id, and the place as it was reached (itself, or the same
/// place on another name of its server).
#[derive(Clone, Debug)]
struct Signed {
    id: String,
    reached: String,
}

/// The places Glint signed in to this session, by the place asked for (lower case).
/// Process-wide, as Windows keeps a sign-in for the whole logon session, whichever tab made it.
static SIGNED_IN: LazyLock<Mutex<HashMap<String, Signed>>> = LazyLock::new(Default::default);

/// What Windows said to a connection's user name and password: the connection's id, which user name and password
/// were tried (a fingerprint, in memory only), and the answer.
type Tried = (String, u64, Refusal);

/// What was refused, by the place asked for (lower case), kept because a NAS may lock an account after a few
/// wrong passwords.
static REFUSED: LazyLock<Mutex<HashMap<String, Tried>>> = LazyLock::new(Default::default);

/// A sign-in under way, and its answer once there: the place as reached, or why not.
type Flight = Arc<OnceLock<Result<String, Refusal>>>;

/// The sign-ins under way, by the place asked for (lower case) and the user name and password tried (a
/// fingerprint). Tabs opening one place together sign in once: those that come while it runs wait for its answer,
/// so a wrong password is tried once, not once a tab.
static FLIGHTS: LazyLock<Mutex<HashMap<(String, u64), Flight>>> = LazyLock::new(Default::default);

/// Why Glint couldn't sign in to a share or a server, or open it, said for people in the interface's language (Windows'
/// words in it as Windows gives them), and the kind of trouble it is when the folder view can do something about it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    /// What kind of trouble it is. None when the folder view can't do anything about it.
    pub trouble: Option<Trouble>,
    /// The refusal in words for the person.
    pub message: String,
}

impl Refusal {
    fn of(trouble: Option<Trouble>, message: String) -> Self {
        Refusal { trouble, message }
    }
}

/// Why a connection that was tried doesn't work ([`test()`]).
#[derive(Debug, thiserror::Error)]
pub enum TestError {
    /// The connection names no server.
    #[error(
        "{}",
        said(
            english!("Which server or share? Its address goes in the connection, as \\\\server or \\\\server\\share"),
            &[]
        )
    )]
    NoAddress,
    /// The share or the server refused the sign-in, or the password kept for it couldn't be read.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// Windows signed in, but the folder or the server's list of shares couldn't be read.
    #[error("{}", crate::fsx::describe(.0))]
    Folder(#[source] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What kind of trouble Windows has opening a share, when the folder view can help with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It wants a user name and password: none was given, and this account isn't one it takes.
    SignIn,
    /// The user name and password Glint keeps for it were refused.
    WrongPassword,
    /// The connection names a user, and Credential Manager here keeps no password for it: a portable copy's settings
    /// went to another PC, say. It wants one.
    NoPassword,
    /// The account is known there, but may not open the share, or see what the server shares.
    NotAllowed,
    /// The account is locked out: too many wrong passwords.
    Locked,
    /// The account is turned off at the server.
    Disabled,
    /// The account's password has expired.
    Expired,
    /// Windows is signed in to the server as someone else, and no other name of it was found.
    OtherAccount,
    /// The server lets in guests only, and this Windows doesn't sign in as a guest.
    GuestOnly,
    /// The server doesn't sign what it sends, which this Windows requires.
    Unsigned,
    /// The server doesn't answer: asleep, off, or on another network. `wakeable`: Glint knows its network card.
    Asleep {
        /// Glint has seen the server's network card, so Wake-on-LAN can be tried.
        wakeable: bool,
    },
    /// Credential Manager couldn't give the password Glint keeps for it, so Glint didn't sign in.
    PasswordUnreadable,
}

impl Trouble {
    /// About the account tried: what was tried isn't tried again until it changes.
    fn about_account(self) -> bool {
        matches!(
            self,
            Trouble::SignIn
                | Trouble::WrongPassword
                | Trouble::NoPassword
                | Trouble::Locked
                | Trouble::Disabled
                | Trouble::Expired
        )
    }
}

/// What Windows' answer `code` (a Win32 error, or the NTSTATUS some SMB answers come as) says about a share.
#[must_use]
pub fn trouble_of(code: u32) -> Option<Trouble> {
    Some(match code {
        // ERROR_ACCOUNT_RESTRICTION: an empty password, say.
        win::ERROR_LOGON_FAILURE
        | win::ERROR_INVALID_PASSWORD
        | win::ERROR_BAD_USERNAME
        | win::ERROR_NOT_AUTHENTICATED
        | win::ERROR_ACCOUNT_RESTRICTION
        | win::ERROR_LOGON_TYPE_NOT_GRANTED => Trouble::SignIn,
        win::ERROR_ACCESS_DENIED | win::ERROR_NETWORK_ACCESS_DENIED => Trouble::NotAllowed,
        win::ERROR_ACCOUNT_LOCKED_OUT => Trouble::Locked,
        win::ERROR_ACCOUNT_DISABLED => Trouble::Disabled,
        win::ERROR_PASSWORD_EXPIRED | win::ERROR_PASSWORD_MUST_CHANGE | win::ERROR_ACCOUNT_EXPIRED => Trouble::Expired,
        win::ERROR_SESSION_CREDENTIAL_CONFLICT => Trouble::OtherAccount,
        // STATUS_SMB_NO_SIGNING_ALGORITHM_OVERLAP is Windows 11 24H2's answer to a guest-only server: a guest can't
        // sign.
        win::ERROR_SMB_GUEST_LOGON_BLOCKED
        | win::STATUS_SMB_GUEST_LOGON_BLOCKED
        | win::STATUS_SMB_NO_SIGNING_ALGORITHM_OVERLAP => Trouble::GuestOnly,
        // The server doesn't sign, and Windows requires it.
        win::STATUS_INVALID_SIGNATURE => Trouble::Unsigned,
        _ => return None,
    })
}

/// Windows 11 24H2 or later, which requires SMB signing by default and signs in as a guest on no edition: the folder
/// view says so when a server lets in guests only or doesn't sign.
#[must_use]
pub fn strict_windows() -> bool {
    windows_version::OsVersion::current().build >= 26100
}

/// Windows' answers that mean the server didn't answer, or wasn't found.
fn unanswered(code: u32) -> bool {
    matches!(
        code,
        win::ERROR_BAD_NETPATH
            | win::ERROR_UNEXP_NET_ERR
            | win::ERROR_NETNAME_DELETED
            | win::ERROR_SEM_TIMEOUT
            | win::ERROR_NETWORK_UNREACHABLE
            | win::ERROR_HOST_UNREACHABLE
            | win::ERROR_CONNECTION_ABORTED
    )
}

/// The share a path is on (`\\server\share`, as the path spells it); None for a path that isn't on one, a server
/// on its own included, and for this PC's `\\?\` and `\\.\` paths and WSL's.
#[must_use]
pub fn share_of(path: &str) -> Option<String> {
    let name = name_of(path);
    (is_network_path(path) && !name.is_empty()).then(|| format!(r"\\{}\{name}", server_of(path)))
}

/// The places whose sign-in opens `path`, in the order their connections count: the share it's on, then the whole of
/// its server. Only the server for one on its own, and nothing for a path that isn't on another computer.
pub fn places_of(path: &str) -> impl Iterator<Item = String> {
    let server = is_network_path(path).then(|| format!(r"\\{}", server_of(path)));
    share_of(path).into_iter().chain(server)
}

/// The place a path is at: its share (`\\nas\photos` for `\\nas\photos\2024`), or the server it names on its own
/// (`\\nas`). None for a path that isn't on another computer.
#[must_use]
pub fn place_of(path: &str) -> Option<String> {
    places_of(path).next()
}

/// An address as it's typed as Glint's path for it: a server's (`nas`, `\\192.168.1.6`), or a share's or a folder's in
/// one (`\\nas\photos`, `//nas/photos`, `smb://nas/photos/2024`, `nas\photos\`). None when it names no server.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let rest = after_prefix(typed, "smb://").unwrap_or(typed);
    let names: Vec<&str> = rest
        .split(['\\', '/'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    // A server is a name or an address; "C:" is a drive (an IPv6 address is written as Windows' literal, with dashes).
    let server = names.first().filter(|server| !server.contains(':'));
    let path = server.map(|_| format!(r"\\{}", names.join(r"\")))?;
    is_network_path(&path).then_some(path)
}

/// The server of a place or a path on one (`nas` for `\\nas` and for `\\nas\photos\a`).
#[must_use]
pub fn server_of(path: &str) -> &str {
    path.trim_start_matches('\\').split('\\').next().unwrap_or(path)
}

/// The share's own name (`photos` for `\\nas\photos`), and nothing for a server on its own.
fn name_of(path: &str) -> &str {
    path.trim_start_matches('\\').split('\\').nth(1).unwrap_or_default()
}

/// The place of a connection's address.
fn place_of_connection(connection: &Connection) -> Option<String> {
    address(&connection.endpoint).and_then(|a| place_of(&a))
}

/// The connection that's for `place` (compared in any case): the one added for it, else one for the same place on
/// another name of its server (an address it has, or the name it has): a tab left there after Windows was signed in to
/// the server as someone else, or the address typed for a share added by name.
fn connection_for(place: &str) -> Option<Connection> {
    // Copied: whether two names are one server may be asked of the network, with nothing locked.
    let connections = connections().clone();
    connection_among(&connections, place).cloned()
}

/// [`connection_for`] among `connections`.
fn connection_among<'a>(connections: &'a [Connection], place: &str) -> Option<&'a Connection> {
    let for_it = |is_it: &dyn Fn(&str) -> bool| {
        connections
            .iter()
            .find(|c| place_of_connection(c).is_some_and(|its| is_it(&its)))
    };
    // Two names of a server are the same one when they have an address in common, which can take seconds to find out: a
    // connection for a whole server is asked about for every path on another one, so there one of the two is an address.
    let (server, name) = (server_of(place), name_of(place));
    let worth_asking = |its: &str| !name.is_empty() || ip_of(its).is_some() != ip_of(server).is_some();
    for_it(&|its| its.eq_ignore_ascii_case(place)).or_else(|| {
        for_it(&|its| {
            let theirs = server_of(its);
            name_of(its).eq_ignore_ascii_case(name) && worth_asking(theirs) && same_server(theirs, server)
        })
    })
}

/// A user name and password, as a number to tell a change by (kept in memory only).
fn fingerprint(user: &str, password: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (user.trim().to_lowercase(), password).hash(&mut hasher);
    hasher.finish()
}

/// `path` with `server` in place of the server it names.
fn on_server(path: &str, server: &str) -> String {
    format!(
        r"\\{server}{}",
        path.get(2 + server_of(path).len()..).unwrap_or_default()
    )
}

/// `path` on the server of the place that was reached; None when that's the server it names.
fn rebase(path: &str, reached: &str) -> Option<String> {
    let server = server_of(reached);
    (!server.eq_ignore_ascii_case(server_of(path))).then(|| on_server(path, server))
}

/// Before Glint reads or changes `path`: when a connection is for its share, or for the whole of its server, signs in
/// there with the connection's user name and password, once a session. Nothing for any other path (Windows answers
/// those as it would File Explorer). Returns `path` as it's reached when that's on another name of its server (Windows
/// was signed in to it as someone else), else None.
///
/// # Errors
///
/// A `Refusal` when Windows doesn't let this account in (a wrong user name or password, say) or can't reach the server,
/// or the password kept for it can't be read.
pub fn ensure(path: &str) -> Result<Option<String>, Refusal> {
    for place in places_of(path) {
        if let Some(reached) = reach(&place)? {
            return Ok(rebase(path, &reached));
        }
    }
    Ok(None)
}

/// Signs in to `place` with the connection that's for it, once a session, and returns it as reached. None when no
/// connection is for it.
///
/// # Errors
///
/// As [`ensure`].
fn reach(place: &str) -> Result<Option<String>, Refusal> {
    if let Some(signed) = lock(&SIGNED_IN).get(&place.to_lowercase()) {
        return Ok(Some(signed.reached.clone()));
    }
    // A place on another name of the connection's server signs in at that name.
    let Some(connection) = connection_for(place) else {
        return Ok(None);
    };
    sign_in(place, &connection, secrets::read(&connection.id), connect).map(Some)
}

/// The password kept for `connection`, or an empty one when Credential Manager keeps none.
///
/// # Errors
///
/// A `Refusal` ([`Trouble::PasswordUnreadable`]) when Credential Manager has one it can't give.
pub(crate) fn kept_password(connection: &Connection) -> Result<String, Refusal> {
    let place = place_of_connection(connection).unwrap_or_else(|| connection.endpoint.clone());
    password_of(&place, secrets::read(&connection.id))
}

/// The password `kept` holds for `place`, or an empty one when none is kept.
///
/// # Errors
///
/// A `Refusal` ([`Trouble::PasswordUnreadable`]) when it couldn't be read.
fn password_of(place: &str, kept: Result<Option<String>, SecretError>) -> Result<String, Refusal> {
    kept.map(Option::unwrap_or_default).map_err(|error| {
        let message = match error {
            SecretError::NotText => said(
                english!("Glint couldn't read the password it keeps for {share} in Credential Manager: it isn't text"),
                &[("share", place)],
            ),
            SecretError::Unreadable(error) => said(
                english!("Glint couldn't read the password it keeps for {share} in Credential Manager: {error}"),
                &[("share", place), ("error", &error.to_string())],
            ),
        };
        Refusal::of(Some(Trouble::PasswordUnreadable), message)
    })
}

/// Signs in to `place` with `connection`'s user name and the password in `kept` (what Credential Manager gave) through
/// `connect`, and returns the place as reached. A user name and password refused before aren't tried again, and while
/// a sign-in with them runs, the same sign-in asked for again waits for its answer.
///
/// # Errors
///
/// A `Refusal` when the password can't be read or the sign-in is refused.
fn sign_in(
    place: &str,
    connection: &Connection,
    kept: Result<Option<String>, SecretError>,
    connect: impl FnOnce(&str, &str, &str) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    let unkept = matches!(kept, Ok(None));
    let password = password_of(place, kept)?;
    let key = place.to_lowercase();
    let tried = fingerprint(&connection.user, &password);
    let flight = {
        let mut flights = lock(&FLIGHTS);
        if let Some(flight) = flights.get(&(key.clone(), tried)) {
            flight.clone()
        } else {
            // A sign-in that ended before this one came left its answer here.
            if let Some(signed) = lock(&SIGNED_IN).get(&key) {
                return Ok(signed.reached.clone());
            }
            if let Some((_, was, refusal)) = lock(&REFUSED).get(&key)
                && *was == tried
            {
                return Err(refusal.clone());
            }
            let flight = Flight::default();
            flights.insert((key.clone(), tried), flight.clone());
            flight
        }
    };
    let answer = flight
        .get_or_init(|| {
            let account = Account {
                connection,
                password: &password,
                unkept,
                tried,
            };
            attempt(place, &account, connect)
        })
        .clone();
    // Its answer is kept above: the next sign-in asked for is a new one.
    let mut flights = lock(&FLIGHTS);
    if flights
        .get(&(key.clone(), tried))
        .is_some_and(|f| Arc::ptr_eq(f, &flight))
    {
        flights.remove(&(key, tried));
    }
    answer
}

/// Who a sign-in is as.
struct Account<'a> {
    /// The connection, which names the user.
    connection: &'a Connection,
    password: &'a str,
    /// Credential Manager keeps no password for the connection, not even an empty one.
    unkept: bool,
    /// The fingerprint of the user name and the password.
    tried: u64,
}

impl Account<'_> {
    /// What it is that the server refused, when its answer says that it wants somebody else. An account can be one
    /// without a password, so it is tried without one too.
    fn refused(&self) -> Trouble {
        let named = !self.connection.user.trim().is_empty();
        match (named, self.unkept) {
            (true, true) => Trouble::NoPassword,
            (false, _) if self.password.is_empty() => Trouble::SignIn,
            _ => Trouble::WrongPassword,
        }
    }
}

/// One sign-in to `place` through `connect`, as `account`: what it reached is kept as signed in, and a refusal of the
/// account as refused.
///
/// # Errors
///
/// A `Refusal` when the sign-in is refused.
fn attempt(
    place: &str,
    account: &Account,
    connect: impl FnOnce(&str, &str, &str) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    let key = place.to_lowercase();
    let &Account {
        connection,
        password,
        tried,
        ..
    } = account;
    match connect(place, &connection.user, password) {
        Ok(reached) => {
            lock(&REFUSED).remove(&key);
            lock(&SIGNED_IN).insert(
                key,
                Signed {
                    id: connection.id.clone(),
                    reached: reached.clone(),
                },
            );
            Ok(reached)
        }
        // Windows reaches the server as someone else and it has no other name: that account it is (it may be let in).
        Err(refusal) if refusal.trouble == Some(Trouble::OtherAccount) => {
            lock(&SIGNED_IN).insert(
                key,
                Signed {
                    id: connection.id.clone(),
                    reached: place.to_owned(),
                },
            );
            Ok(place.to_owned())
        }
        Err(mut refusal) => {
            if refusal.trouble == Some(Trouble::SignIn) {
                let trouble = account.refused();
                refusal.trouble = Some(trouble);
                if trouble == Trouble::NoPassword {
                    refusal.message = said(
                        english!("Glint has no password for {share} on this PC"),
                        &[("share", place)],
                    );
                }
            }
            // Not tried again until the user name or password changes: a NAS may lock the account after a few.
            if refusal.trouble.is_some_and(Trouble::about_account) {
                lock(&REFUSED).insert(key, (connection.id.clone(), tried, refusal.clone()));
            }
            Err(refusal)
        }
    }
}

/// [`ensure`] for each place among `paths`, once each.
///
/// # Errors
///
/// The first `Refusal` from `ensure`.
pub fn ensure_all<'a>(paths: impl IntoIterator<Item = &'a str>) -> Result<(), Refusal> {
    let mut seen = HashSet::new();
    for path in paths {
        if let Some(place) = place_of(path)
            && seen.insert(place.to_lowercase())
        {
            ensure(path)?;
        }
    }
    Ok(())
}

/// Forgets that Glint signed in to the places of these connections and signs out of them (Windows' connection, not
/// anything open there), so the next use signs in with what they say now; and forgets what was refused.
pub(crate) fn forget(connections: &[Connection]) {
    let ids: HashSet<&str> = connections.iter().map(|c| c.id.as_str()).collect();
    if ids.is_empty() {
        return;
    }
    lock(&REFUSED).retain(|_, (id, _, _)| !ids.contains(id.as_str()));
    let mut gone = Vec::new();
    lock(&SIGNED_IN).retain(|_, signed| {
        let keep = !ids.contains(signed.id.as_str());
        if !keep && !gone.contains(&signed.reached) {
            gone.push(signed.reached.clone());
        }
        keep
    });
    for place in gone {
        disconnect(&place);
    }
}

/// The connections that are gone from `now`, or changed in it (another address or user name).
pub(crate) fn changed(before: &[Connection], now: &[Connection]) -> Vec<Connection> {
    before
        .iter()
        .filter(|c| {
            !now.iter()
                .any(|n| n.id == c.id && n.endpoint == c.endpoint && n.user == c.user)
        })
        .cloned()
        .collect()
}

/// What a connection that was tried found ([`test()`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connected {
    /// A share: how many items are at its top, or in the folder in it that the connection names.
    Share {
        /// How many there are.
        items: usize,
    },
    /// A whole server.
    Server {
        /// How many folders it shares, without the ones File Explorer hides (`C$`, `ADMIN$`).
        shares: usize,
    },
}

/// Tries a connection as typed: signs in with `password` (Glint's own earlier sign-in there signed out first, so these
/// are the ones tried) and counts what's at the share's top, or what the server shares, or says why it didn't connect.
///
/// # Errors
///
/// `TestError::NoAddress` when the connection names no server, `Refused` when Windows doesn't sign in there (or the
/// server doesn't say what it shares), and `Folder` when its top can't be read.
pub fn test(connection: &Connection, password: &str) -> Result<Connected, TestError> {
    let path = address(&connection.endpoint).ok_or(TestError::NoAddress)?;
    let place = place_of(&path).ok_or(TestError::NoAddress)?;
    if !connection.id.is_empty() {
        forget(std::slice::from_ref(connection));
    }
    // A sign-in there for a connection as it was named before (a new one's id follows its name).
    let earlier = lock(&SIGNED_IN).remove(&place.to_lowercase());
    if let Some(earlier) = earlier {
        disconnect(&earlier.reached);
    }
    lock(&REFUSED).remove(&place.to_lowercase());
    let reached = connect(&place, &connection.user, password)?;
    lock(&SIGNED_IN).insert(
        place.to_lowercase(),
        Signed {
            id: connection.id.clone(),
            reached: reached.clone(),
        },
    );
    let at = rebase(&path, &reached).unwrap_or(path);
    if share_of(&at).is_some() {
        let items = std::fs::read_dir(&at).map_err(TestError::Folder)?.count();
        return Ok(Connected::Share { items });
    }
    let shares = glint_win::network::shares(server_of(&at)).map_err(|error| {
        // Signed in, so "access denied" is about this account.
        let code = error.raw_os_error().map(i32::cast_unsigned);
        match code.filter(|&code| trouble_of(code).is_some()) {
            Some(code) => TestError::Refused(refusal(&at, code)),
            None => TestError::Folder(error),
        }
    })?;
    Ok(Connected::Server {
        shares: shares.iter().filter(|share| !share.hidden).count(),
    })
}

/// What Glint says when Windows answered `code` to signing in to (or opening) `place`; a server that doesn't answer
/// is asked once more (a quick knock) to tell asleep from not found.
#[must_use]
pub fn refusal(place: &str, code: u32) -> Refusal {
    let (server, name) = (server_of(place), name_of(place));
    let trouble = trouble_of(code);
    let on_server = |text| said(text, &[("server", server)]);
    let message = match trouble {
        Some(Trouble::SignIn | Trouble::WrongPassword) => {
            on_server(english!("{server} didn't take that user name and password"))
        }
        Some(Trouble::NotAllowed) if name.is_empty() => {
            on_server(english!("{server} doesn't show that account what it shares"))
        }
        Some(Trouble::NotAllowed) => said(
            english!("{server} doesn't let that account into “{name}”"),
            &[("server", server), ("name", name)],
        ),
        Some(Trouble::Locked) => on_server(english!("{server} locked that account after too many wrong passwords")),
        Some(Trouble::Disabled) => on_server(english!("That account is turned off on {server}")),
        Some(Trouble::Expired) => on_server(english!("That account's password has expired on {server}")),
        Some(Trouble::OtherAccount) => on_server(english!(
            "Windows is already signed in to {server} as someone else (in File Explorer, or a mapped drive), and lets this PC use one account per server"
        )),
        Some(Trouble::GuestOnly) => on_server(english!(
            "{server} lets in guests only, and Windows here doesn't sign in as a guest"
        )),
        Some(Trouble::Unsigned) => on_server(english!(
            "{server} doesn't sign what it sends, which Windows here requires"
        )),
        // `trouble_of` never gives these three.
        Some(Trouble::Asleep { .. } | Trouble::PasswordUnreadable | Trouble::NoPassword) | None => match code {
            win::ERROR_BAD_NET_NAME if !name.is_empty() => said(
                english!("{server} has no share named “{name}”"),
                &[("server", server), ("name", name)],
            ),
            win::ERROR_NO_NETWORK => said(english!("This PC isn't on a network"), &[]),
            code if unanswered(code) => {
                return match knock(server) {
                    Knock::Silent { wakeable } => Refusal::of(
                        Some(Trouble::Asleep { wakeable }),
                        on_server(english!(
                            "{server} isn't answering: it may be asleep, off, or on another network"
                        )),
                    ),
                    Knock::Unknown => {
                        Refusal::of(None, on_server(english!("Glint can't find {server} on this network")))
                    }
                    Knock::Answered => Refusal::of(
                        None,
                        said(
                            english!("Glint can't reach {server}: {error}"),
                            &[("server", server), ("error", &message_of(code))],
                        ),
                    ),
                };
            }
            code => said(
                english!("Windows couldn't open {share}: {error}"),
                &[("share", place), ("error", &message_of(code))],
            ),
        },
    };
    Refusal::of(trouble, message)
}

/// Windows' own words for an error code.
fn message_of(code: u32) -> String {
    windows::core::Error::from_hresult(windows::Win32::Foundation::WIN32_ERROR(code).to_hresult())
        .message()
        .trim_end_matches(['.', ' ', '\r', '\n'])
        .to_string()
}

/// Why Windows wouldn't list `path` (its error `code`), when it's on a share or names a server: the trouble the
/// folder view can help with, or None to say it as before.
#[must_use]
pub fn listing_refused(path: &str, code: u32) -> Option<Refusal> {
    let place = place_of(path)?;
    // A folder that isn't there (anymore) and the like keep their own words.
    if trouble_of(code).is_none() && !unanswered(code) && code != win::ERROR_BAD_NET_NAME {
        return None;
    }
    // "Access denied" is also what Windows says of a server that doesn't know this account. With no connection for the
    // server, nobody signed in there yet, and that's what helps.
    let unknown = code == win::ERROR_ACCESS_DENIED && name_of(&place).is_empty() && connection_for(&place).is_none();
    Some(refusal(&place, if unknown { win::ERROR_LOGON_FAILURE } else { code }))
}

/// Before the shell is given `path`, which doesn't say why it can't find something, and takes most of a minute where a
/// server doesn't answer: signs in where `path` is, as [`ensure`] does, and has Windows find `path` there.
/// Returns `path` as it's reached when that's on another name of its server, else None.
///
/// # Errors
///
/// A `Refusal` when the server doesn't answer, or Windows doesn't let this account into the share.
pub(crate) fn find(path: &str) -> Result<Option<String>, Refusal> {
    if let Some(refusal) = asleep(path) {
        return Err(refusal);
    }
    let moved = ensure(path)?;
    let at = moved.as_deref().unwrap_or(path);
    if share_of(at).is_some()
        && let Err(error) = std::fs::metadata(at)
        && let Some(code) = error.raw_os_error()
        && let Some(refusal) = listing_refused(at, code.cast_unsigned())
    {
        return Err(refusal);
    }
    Ok(moved)
}

/// Signs in to `place` (`\\server\share`, or `\\server` for everything it shares) with Windows' SMB client, deviceless
/// and not remembered: with `user` and `password`, or with neither as this account (or what Windows keeps for the
/// server). Returns the place as reached: itself, or the same place on another name of its server when Windows was
/// signed in there as someone else.
///
/// # Errors
///
/// A `Refusal` when Windows doesn't sign in to the place.
pub fn connect(place: &str, user: &str, password: &str) -> Result<String, Refusal> {
    let user = user.trim();
    // Neither: this account's sign-in, or what Windows keeps for the server.
    let own = user.is_empty() && password.is_empty();
    match add(place, user, password, own) {
        win::NO_ERROR => Ok(place.to_string()),
        // Signed in already as someone else; with nothing of our own to sign in with, that's the one to use.
        win::ERROR_SESSION_CREDENTIAL_CONFLICT if own => Ok(place.to_string()),
        // Windows' client tells servers apart by name: the same server by another name has no sign-in yet.
        win::ERROR_SESSION_CREDENTIAL_CONFLICT => {
            for alias in aliases(server_of(place)) {
                let other = on_server(place, &alias);
                match add(&other, user, password, own) {
                    win::NO_ERROR => return Ok(other),
                    win::ERROR_SESSION_CREDENTIAL_CONFLICT => {}
                    code => return Err(refusal(&other, code)),
                }
            }
            Err(refusal(place, win::ERROR_SESSION_CREDENTIAL_CONFLICT))
        }
        code => Err(refusal(place, code)),
    }
}

/// `WNetAddConnection2` for `place`, deviceless and not remembered: Windows' answer.
fn add(place: &str, user: &str, password: &str, own: bool) -> u32 {
    let user = (!user.is_empty()).then_some(user);
    // None asks Windows for its own; a user name with an empty password is an empty one.
    let password = (!own).then_some(password);
    match glint_win::network::connect(place, user, password) {
        Ok(()) => win::NO_ERROR,
        // Each error `connect` gives has Windows' code.
        Err(error) => error.raw_os_error().map_or(u32::MAX, i32::cast_unsigned),
    }
}

/// Signs out of `place`'s deviceless connections in this session; a drive letter mapped to it stays, and so does
/// anything open there (Windows then keeps the connection until it's closed).
pub fn disconnect(place: &str) {
    let _ = glint_win::network::disconnect(place);
}

/// The addresses names resolved to this session (with their IPv6 zones), and when: a name that doesn't resolve can
/// take seconds to say so.
static RESOLVED: LazyLock<Mutex<HashMap<String, Resolved>>> = LazyLock::new(Default::default);

/// When a name was resolved, and to what.
type Resolved = (Instant, Vec<SocketAddr>);

/// How long an answer about a name is used before it's asked again.
const RESOLVED_FOR: Duration = Duration::from_secs(120);

/// What the name `server` resolves to, IPv4 first; nothing when it doesn't resolve within two seconds.
fn resolve(server: &str) -> Vec<SocketAddr> {
    let key = server.to_lowercase();
    if let Some((at, found)) = lock(&RESOLVED).get(&key)
        && at.elapsed() < RESOLVED_FOR
    {
        return found.clone();
    }
    let (tx, rx) = mpsc::channel();
    let name = server.to_string();
    crate::named_thread("smb-resolve", move || {
        let found: Vec<SocketAddr> = (name.as_str(), 445)
            .to_socket_addrs()
            .map(Iterator::collect)
            .unwrap_or_default();
        let _ = tx.send(found);
    });
    let mut found = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    found.sort_by_key(SocketAddr::is_ipv6);
    found.dedup();
    lock(&RESOLVED).insert(key, (Instant::now(), found.clone()));
    found
}

/// The addresses of `server` (a name or an address), IPv4 first. An address is its own.
fn addresses(server: &str) -> Vec<IpAddr> {
    if let Some(ip) = ip_of(server) {
        return vec![ip];
    }
    let mut found: Vec<IpAddr> = resolve(server).iter().map(SocketAddr::ip).collect();
    found.dedup();
    found
}

/// `server` as an address: dotted IPv4, or Windows' IPv6 literal (`fe80--1s12.ipv6-literal.net`).
fn ip_of(server: &str) -> Option<IpAddr> {
    if let Ok(ip) = server.parse::<Ipv4Addr>() {
        return Some(IpAddr::V4(ip));
    }
    let literal = server.to_ascii_lowercase();
    let body = literal.strip_suffix(".ipv6-literal.net")?;
    let without_zone = body.split('s').next()?;
    without_zone.replace('-', ":").parse::<Ipv6Addr>().ok().map(IpAddr::V6)
}

/// An IPv6 address as a server name Windows' SMB client takes: colons as dashes, its zone after an "s".
fn literal(ip: Ipv6Addr, zone: u32) -> String {
    let zone = if zone == 0 { String::new() } else { format!("s{zone}") };
    format!("{}{zone}.ipv6-literal.net", ip.to_string().replace(':', "-"))
}

/// Other names of `server` that Windows' SMB client takes for another server, and that lead to the same one: the
/// addresses its name has, IPv4 first. Nothing for an address (it has no other name Glint can be sure of).
#[must_use]
pub fn aliases(server: &str) -> Vec<String> {
    if ip_of(server).is_some() {
        return Vec::new();
    }
    let mut names = Vec::new();
    for address in resolve(server) {
        let name = match address {
            SocketAddr::V4(v4) => v4.ip().to_string(),
            SocketAddr::V6(v6) => literal(*v6.ip(), v6.scope_id()),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.truncate(3);
    names
}

/// Whether two names (or addresses) are the same server: the same name, or names with an address in common.
fn same_server(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let theirs = addresses(a);
    !theirs.is_empty() && addresses(b).iter().any(|ip| theirs.contains(ip))
}

/// What Glint noted about a server once a share there opened: its IPv4 address, its network card (empty when it's
/// not on this PC's network), and when, in seconds since 1970.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Noted {
    ip: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    mac: String,
    #[serde(default)]
    at: u64,
}

/// The servers noted, by name in lower case (read from Glint's data folder when first asked).
/// Process-wide, as the file they come from is one for the app.
static NOTED: LazyLock<Mutex<Option<HashMap<String, Noted>>>> = LazyLock::new(Default::default);

/// When servers last answered this session, by name in lower case.
/// Shared by every tab, as a server answers the same for each.
static ANSWERED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// The servers looked at to be noted this session. Shared by every tab, so that each server is looked at once.
static LEARNED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// A server that answered this recently isn't knocked on again before Glint opens a share there.
const FRESH: Duration = Duration::from_secs(60);

/// How long a knock waits for an answer: a server on the network answers in milliseconds.
const KNOCK_WAIT: Duration = Duration::from_millis(1200);

fn noted_file() -> Option<std::path::PathBuf> {
    crate::tools::data_dir().map(|d| d.join("shares.json"))
}

/// The servers noted, read from `file` the first time they are needed, to look one up or to note one: a note never
/// starts from nothing, which would save over every server noted before.
fn noted_servers<'a>(
    all: &'a mut Option<HashMap<String, Noted>>,
    file: Option<&Path>,
) -> &'a mut HashMap<String, Noted> {
    all.get_or_insert_with(|| file.map(read_noted).unwrap_or_default())
}

/// The servers `file` notes: none when there is no such file, or when it can't be read (which the crash log says).
fn read_noted(file: &Path) -> HashMap<String, Noted> {
    let read = match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return HashMap::new(),
        Err(error) => Err(error),
    };
    read.unwrap_or_else(|error| {
        crate::crash::note(format_args!(
            "couldn't read the servers noted in {}: {error}",
            file.display()
        ));
        HashMap::new()
    })
}

fn noted(server: &str) -> Option<Noted> {
    let file = noted_file();
    noted_servers(&mut lock(&NOTED), file.as_deref())
        .get(&server.to_lowercase())
        .cloned()
}

fn note(server: &str, seen: Noted) {
    let file = noted_file();
    note_in(&mut lock(&NOTED), file.as_deref(), server, seen);
}

/// Notes `seen` for `server` among `all`, and saves them all to `file` when that changed them. The caller holds
/// `all`'s lock throughout, so the file is written in the order the notes were made.
fn note_in(all: &mut Option<HashMap<String, Noted>>, file: Option<&Path>, server: &str, seen: Noted) {
    let all = noted_servers(all, file);
    let key = server.to_lowercase();
    if all.get(&key) == Some(&seen) {
        return;
    }
    all.insert(key, seen);
    let Some(file) = file else { return };
    let saved = serde_json::to_vec_pretty(&*all)
        .map_err(io::Error::from)
        .and_then(|text| {
            file.parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| crate::fsx::write_whole(file, &text))
        });
    if let Err(error) = saved {
        crate::crash::note(format_args!("couldn't save what was seen of {server}: {error}"));
    }
}

/// A folder on a share opened (or a server's shares were listed): the server answered. The first time this session,
/// its address and network card are noted, on a thread of their own, for telling later whether it's asleep and for
/// waking it.
pub fn opened(path: &str) {
    if !path.starts_with(r"\\") {
        return;
    }
    let server = server_of(path).to_lowercase();
    if server.is_empty() || server == "?" || server == "." {
        return;
    }
    lock(&ANSWERED).insert(server.clone(), Instant::now());
    if !lock(&LEARNED).insert(server.clone()) {
        return;
    }
    crate::named_thread("smb-learn", move || learn(&server));
}

/// Notes `server`'s IPv4 address and, when it's on this PC's network, its network card: only once Glint has seen
/// it answer as an SMB server over TCP (445 or 139), so a server reached only otherwise is never taken for asleep.
fn learn(server: &str) {
    let Some(ip) = addresses(server).into_iter().find_map(|ip| match ip {
        IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
        _ => None,
    }) else {
        return;
    };
    if !probe(&[IpAddr::V4(ip)], KNOCK_WAIT) {
        return;
    }
    let mac = glint_win::network::mac_address(ip)
        .ok()
        .flatten()
        .map(|m| mac_text(&m))
        .unwrap_or_default();
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    note(
        server,
        Noted {
            ip: ip.to_string(),
            mac,
            at,
        },
    );
}

/// Where to knock for `server`: the addresses its name has now, and the one noted (a sleeping NAS doesn't answer
/// the questions that find it by name either).
fn targets(server: &str) -> (Vec<IpAddr>, Option<Noted>) {
    let seen = noted(server);
    let mut found = addresses(server);
    if let Some(ip) = seen.as_ref().and_then(|s| s.ip.parse::<IpAddr>().ok())
        && !found.contains(&ip)
    {
        found.push(ip);
    }
    (found, seen)
}

enum Knock {
    Answered,
    /// Nothing answered at its addresses; `wakeable`: its network card is noted.
    Silent {
        wakeable: bool,
    },
    /// No address for it at all.
    Unknown,
}

fn knock(server: &str) -> Knock {
    let (found, seen) = targets(server);
    if found.is_empty() {
        return Knock::Unknown;
    }
    if probe(&found, KNOCK_WAIT) {
        lock(&ANSWERED).insert(server.to_lowercase(), Instant::now());
        lock(&SILENT).remove(&server.to_lowercase());
        Knock::Answered
    } else {
        Knock::Silent {
            wakeable: seen.is_some_and(|s| !s.mac.is_empty()),
        }
    }
}

/// Before Glint opens `path`: when it's on a server noted before that hasn't answered in the last minute, knocks
/// (a second at most) and says it's asleep when nothing answers, instead of waiting on Windows' half-minute try.
/// None when it answered, or isn't a server Glint knows.
#[must_use]
pub fn asleep(path: &str) -> Option<Refusal> {
    if !path.starts_with(r"\\") || path.starts_with(r"\\?\") || path.starts_with(r"\\.\") {
        return None;
    }
    let server = server_of(path);
    if server.is_empty()
        || lock(&ANSWERED)
            .get(&server.to_lowercase())
            .is_some_and(|at| at.elapsed() < FRESH)
    {
        return None;
    }
    let seen = noted(server)?;
    let asleep = |wakeable: bool| {
        Refusal::of(
            Some(Trouble::Asleep { wakeable }),
            said(
                english!("{server} isn't answering: it may be asleep, off, or on another network"),
                &[("server", server)],
            ),
        )
    };
    // Knocked on a moment ago without an answer (checking a typed path, then opening it): not knocked on again.
    if lock(&SILENT)
        .get(&server.to_lowercase())
        .is_some_and(|at| at.elapsed() < SILENT_FOR)
    {
        return Some(asleep(!seen.mac.is_empty()));
    }
    match knock(server) {
        Knock::Silent { wakeable } => {
            lock(&SILENT).insert(server.to_lowercase(), Instant::now());
            Some(asleep(wakeable))
        }
        Knock::Answered | Knock::Unknown => None,
    }
}

/// Servers knocked on without an answer, and when: a typed path is checked and then opened, one knock for both.
static SILENT: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// How long a knock nothing answered stands for.
const SILENT_FOR: Duration = Duration::from_secs(5);

/// Whether `server` answers now, for the folder view to open a share there as soon as it does.
#[must_use]
pub fn answers(server: &str) -> bool {
    matches!(knock(server), Knock::Answered)
}

/// Why a wake-up couldn't be sent ([`wake`]).
#[derive(Debug, thiserror::Error)]
pub enum WakeError {
    /// The server's network card hasn't been seen, so there is no address to wake. Holds the server.
    #[error("{}", said(english!("Glint hasn't seen {server}'s network card yet"), &[("server", .0.as_str())]))]
    NoCard(String),
    /// The server's IP address hasn't been seen. Holds the server.
    #[error("{}", said(english!("Glint hasn't seen {server}'s address yet"), &[("server", .0.as_str())]))]
    NoAddress(String),
    /// A UDP socket couldn't be made or set up.
    #[error("{}", said(english!("Glint couldn't send the wake-up: {error}"), &[("error", &.0.to_string())]))]
    Socket(io::Error),
    /// The packet left on no network.
    #[error("{}", said(english!("Glint couldn't send the wake-up on this network"), &[]))]
    NotSent,
}

/// Wakes `server` with a Wake-on-LAN packet to its noted network card: on this PC's network (sent from the address
/// this PC reaches it by), to its /24 network and straight to its address, on ports 9 and 7.
///
/// # Errors
///
/// When Glint hasn't seen `server`'s network card or address, or the packet can't be sent.
pub fn wake(server: &str) -> Result<(), WakeError> {
    let no_card = || WakeError::NoCard(server.to_string());
    let seen = noted(server).filter(|s| !s.mac.is_empty()).ok_or_else(no_card)?;
    let mac = unhex(&seen.mac).ok_or_else(no_card)?;
    let ip: Ipv4Addr = seen.ip.parse().map_err(|_| WakeError::NoAddress(server.to_string()))?;
    lock(&ANSWERED).remove(&server.to_lowercase());
    send_wake(ip, mac)
}

/// A Wake-on-LAN packet: six 0xFF bytes, then the network card's address sixteen times.
#[must_use]
pub fn magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut packet = [0xFF; 102];
    for copy in packet[6..].as_chunks_mut::<6>().0 {
        *copy = mac;
    }
    packet
}

/// Sends the magic packet for `mac` to the network of `ip`.
///
/// # Errors
///
/// When a socket can't be made or set up, or the packet reached no network.
fn send_wake(ip: Ipv4Addr, mac: [u8; 6]) -> Result<(), WakeError> {
    let packet = magic_packet(mac);
    // The address this PC reaches the server's network by (a UDP "connection" sends nothing), so a broadcast leaves
    // on that network rather than the default one.
    let local = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((ip, 9)).and_then(|()| s.local_addr()))
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |a| a.ip());
    let socket = UdpSocket::bind((local, 0)).map_err(WakeError::Socket)?;
    socket.set_broadcast(true).map_err(WakeError::Socket)?;
    let [a, b, c, _] = ip.octets();
    let mut sent = false;
    for target in [Ipv4Addr::BROADCAST, Ipv4Addr::new(a, b, c, 255), ip] {
        for port in [9, 7] {
            sent |= socket.send_to(&packet, (target, port)).is_ok();
        }
    }
    sent.then_some(()).ok_or(WakeError::NotSent)
}

/// Whether anything answers at `targets` as an SMB server over TCP (445, or 139 for SMB over NetBIOS) within
/// `wait`: all knocked on at once, the first answer is enough.
fn probe(targets: &[IpAddr], wait: Duration) -> bool {
    let (tx, rx) = mpsc::channel();
    for ip in targets.iter().take(3) {
        for port in [445, 139] {
            let (tx, address) = (tx.clone(), SocketAddr::new(*ip, port));
            crate::named_thread("smb-probe", move || {
                let _ = tx.send(TcpStream::connect_timeout(&address, wait).is_ok());
            });
        }
    }
    drop(tx);
    let until = Instant::now() + wait + Duration::from_millis(100);
    while let Ok(answered) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if answered {
            return true;
        }
    }
    false
}

/// A network card's address as the usual colon-separated text.
fn mac_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

fn unhex(text: &str) -> Option<[u8; 6]> {
    let digits: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    if digits.len() != 12 {
        return None;
    }
    let [_, _, mac @ ..] = u64::from_str_radix(&digits, 16).ok()?.to_be_bytes();
    Some(mac)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn a_share_is_its_server_and_name_and_typed_addresses_become_glints_paths() {
        assert_eq!(
            share_of(r"\\192.168.1.6\share").as_deref(),
            Some(r"\\192.168.1.6\share")
        );
        assert_eq!(share_of(r"\\nas\Photos\2024\a.jpg").as_deref(), Some(r"\\nas\Photos"));
        for not_one in [
            r"\\nas",
            r"\\nas\",
            r"\\?\C:\x",
            r"\\.\pipe\x",
            r"\\wsl.localhost\Ubuntu\home",
            r"C:\Users",
            "",
        ] {
            assert_eq!(share_of(not_one), None, "{not_one}");
        }
        for (path, place) in [
            (r"\\nas\Photos\2024", Some(r"\\nas\Photos")),
            (r"\\nas\", Some(r"\\nas")),
            (r"\\192.168.1.6", Some(r"\\192.168.1.6")),
            (r"\\?\C:\x", None),
            (r"\\wsl.localhost\Ubuntu", None),
            (r"C:\Users", None),
        ] {
            assert_eq!(place_of(path).as_deref(), place, "{path}");
        }
        for (typed, path) in [
            (r"\\192.168.1.6\share", r"\\192.168.1.6\share"),
            (r"  \\nas\photos\  ", r"\\nas\photos"),
            ("//nas/photos/2024", r"\\nas\photos\2024"),
            ("smb://nas/photos/2024/", r"\\nas\photos\2024"),
            ("SMB://nas/photos", r"\\nas\photos"),
            (r"nas\photos", r"\\nas\photos"),
            // A server on its own, which lists what it shares (issue #72).
            ("nas", r"\\nas"),
            (r"\\nas", r"\\nas"),
            (r" \\192.168.1.6\ ", r"\\192.168.1.6"),
            ("192.168.1.6", r"\\192.168.1.6"),
            ("smb://nas.local/", r"\\nas.local"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(path), "{typed}");
        }
        for nothing in [
            "",
            r"\\",
            "smb://",
            "C:",
            r"C:\x",
            "D:/photos",
            r"\\?\C:\x",
            r"\\wsl$\Ubuntu",
            "wsl.localhost",
        ] {
            assert_eq!(address(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn a_share_is_opened_by_its_own_connection_and_else_by_its_servers() {
        let to = |id: &str, endpoint: &str| Connection {
            id: id.into(),
            endpoint: endpoint.into(),
            user: String::new(),
        };
        let all = [
            to("server", r"\\localhost"),
            to("photos", r"\\localhost\photos"),
            to("typed", "smb://nas/films/2024"),
        ];
        let found = |place: &str| connection_among(&all, place).map(|c| c.id.as_str());
        assert_eq!(found(r"\\LOCALHOST\Photos"), Some("photos"));
        assert_eq!(found(r"\\localhost"), Some("server"));
        assert_eq!(found(r"\\nas\films"), Some("typed"));
        // By an address of the server, each for the same place there.
        assert_eq!(found(r"\\127.0.0.1"), Some("server"));
        assert_eq!(found(r"\\127.0.0.1\photos"), Some("photos"));
        assert_eq!(found(r"\\192.0.2.1"), None);
        // A share with none is signed in to by its server's, which is asked for next.
        assert_eq!(found(r"\\localhost\music"), None);
        let places = |path: &str| places_of(path).collect::<Vec<_>>();
        assert_eq!(
            places(r"\\localhost\music\a.mp3"),
            [r"\\localhost\music", r"\\localhost"]
        );
        assert_eq!(places(r"\\localhost\"), [r"\\localhost"]);
        assert_eq!(places(r"C:\Users"), Vec::<String>::new());
    }

    #[test]
    fn a_server_signed_in_to_opens_its_shares_where_it_was_reached() {
        let server = r"\\nas-whole-for-glint";
        let signed = |id: &str, reached: &str| Signed {
            id: id.into(),
            reached: reached.into(),
        };
        lock(&SIGNED_IN).insert(server.into(), signed("whole", r"\\192.0.2.7"));
        assert_eq!(ensure(server), Ok(Some(r"\\192.0.2.7".into())));
        assert_eq!(
            ensure(r"\\NAS-whole-for-glint\photos\2024"),
            Ok(Some(r"\\192.0.2.7\photos\2024".into()))
        );
        // A share its own connection signed in to stays where that one reached it.
        let films = format!(r"{server}\films");
        lock(&SIGNED_IN).insert(films.clone(), signed("films", &films));
        assert_eq!(ensure(&format!(r"{films}\a.mkv")), Ok(None));
        lock(&SIGNED_IN).remove(&films);
        lock(&SIGNED_IN).remove(server);
    }

    #[test]
    fn a_connection_that_changed_or_went_is_told_apart_from_one_that_did_not() {
        let share = |id: &str, endpoint: &str, user: &str| Connection {
            id: id.into(),
            endpoint: endpoint.into(),
            user: user.into(),
        };
        let before = vec![
            share("a", r"\\nas\a", "me"),
            share("b", r"\\nas\b", ""),
            share("c", r"\\nas\c", ""),
            share("d", r"\\nas\d", ""),
        ];
        let now = vec![
            share("a", r"\\nas\a", "me"),
            share("b", r"\\nas\b", "you"),
            share("d", r"\\nas\d", ""),
        ];
        let gone: Vec<String> = changed(&before, &now).into_iter().map(|c| c.id).collect();
        assert_eq!(gone, ["b", "c"], "another user or a removal signs out");
    }

    #[test]
    fn windows_answers_are_read_as_the_trouble_they_are() {
        // The numbers as Windows documents them, so a constant that names another answer is caught.
        for (code, trouble) in [
            (1326, Trouble::SignIn),
            (86, Trouble::SignIn),
            (2202, Trouble::SignIn),
            (1244, Trouble::SignIn),
            (1327, Trouble::SignIn),
            (1385, Trouble::SignIn),
            (5, Trouble::NotAllowed),
            (65, Trouble::NotAllowed),
            (1909, Trouble::Locked),
            (1331, Trouble::Disabled),
            (1330, Trouble::Expired),
            (1907, Trouble::Expired),
            (1793, Trouble::Expired),
            (1219, Trouble::OtherAccount),
            (1272, Trouble::GuestOnly),
            (0xC05D_0002, Trouble::GuestOnly),
            (0xC05D_0003, Trouble::GuestOnly),
            (0xC000_A000, Trouble::Unsigned),
        ] {
            assert_eq!(trouble_of(code), Some(trouble), "{code:#x}");
        }
        for neither in [0, 2, 3, 53, 67, 1222] {
            assert_eq!(trouble_of(neither), None, "{neither}");
        }
        for unanswered_code in [53, 59, 64, 121, 1231, 1232, 1236] {
            assert!(unanswered(unanswered_code), "{unanswered_code}");
        }
        for answered in [0, 5, 67, 1222, 1326] {
            assert!(!unanswered(answered), "{answered}");
        }
        let said = refusal(r"\\nas\photos", 1272);
        assert_eq!(said.trouble, Some(Trouble::GuestOnly));
        assert_eq!(
            said.message,
            "nas lets in guests only, and Windows here doesn't sign in as a guest"
        );
        assert_eq!(refusal(r"\\nas\photos", 67).message, "nas has no share named “photos”");
        assert_eq!(refusal(r"\\nas\photos", 67).trouble, None);
        // A listing's error: a share's trouble or Windows' words for a missing share; a missing folder keeps its own.
        assert_eq!(
            listing_refused(r"\\nas\photos\2024", 1272).and_then(|r| r.trouble),
            Some(Trouble::GuestOnly)
        );
        assert_eq!(
            listing_refused(r"\\nas\photos\2024", 5).and_then(|r| r.trouble),
            Some(Trouble::NotAllowed)
        );
        assert_eq!(
            listing_refused(r"\\nas\nope", 67).map(|r| r.message).as_deref(),
            Some("nas has no share named “nope”")
        );
        assert_eq!(listing_refused(r"\\nas\photos\gone", 3), None);
        assert_eq!(listing_refused(r"C:\Users", 1326), None, "only a share's path");
    }

    #[test]
    fn a_server_that_does_not_say_what_it_shares_wants_a_sign_in() {
        let refused = |code| listing_refused(r"\\nas-without-connection", code).and_then(|r| r.trouble);
        assert_eq!(refused(1326), Some(Trouble::SignIn));
        assert_eq!(refused(1272), Some(Trouble::GuestOnly));
        // Windows' answer to listing the shares of a server that doesn't know this account.
        assert_eq!(refused(5), Some(Trouble::SignIn));
        assert_eq!(refused(2), None, "said in Windows' words");
        // Signed in, the same answer is about the account.
        let said = refusal(r"\\nas", 5);
        assert_eq!(said.trouble, Some(Trouble::NotAllowed));
        assert_eq!(said.message, "nas doesn't show that account what it shares");
    }

    #[test]
    fn a_path_on_a_share_reached_by_another_name_moves_there() {
        assert_eq!(
            rebase(r"\\nas\photos\2024\a.jpg", r"\\192.168.1.6\photos").as_deref(),
            Some(r"\\192.168.1.6\photos\2024\a.jpg")
        );
        assert_eq!(
            rebase(r"\\nas\photos", r"\\192.168.1.6\photos").as_deref(),
            Some(r"\\192.168.1.6\photos")
        );
        assert_eq!(
            rebase(r"\\nas\photos", r"\\192.168.1.6").as_deref(),
            Some(r"\\192.168.1.6\photos"),
            "the whole server was signed in to"
        );
        assert_eq!(rebase(r"\\nas", r"\\192.168.1.6").as_deref(), Some(r"\\192.168.1.6"));
        assert_eq!(
            rebase(r"\\NAS\Photos\x", r"\\nas\photos"),
            None,
            "the same share in another case stays"
        );
    }

    #[test]
    fn addresses_are_their_own_and_ipv6_ones_are_windows_literals() {
        assert_eq!(ip_of("192.168.1.6"), Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 6))));
        assert_eq!(
            ip_of("fe80--1s12.ipv6-literal.net"),
            Some(IpAddr::V6("fe80::1".parse().unwrap()))
        );
        assert_eq!(ip_of("nas"), None);
        assert_eq!(literal("fe80::1".parse().unwrap(), 12), "fe80--1s12.ipv6-literal.net");
        assert_eq!(
            literal("2001:db8::7".parse().unwrap(), 0),
            "2001-db8--7.ipv6-literal.net"
        );
        assert!(
            aliases("192.168.1.6").is_empty(),
            "an address has no other name Glint is sure of"
        );
        assert!(same_server("NAS", "nas"));
        assert!(
            same_server("localhost", "127.0.0.1"),
            "a name and its address are one server"
        );
        assert!(!same_server("127.0.0.1", "192.0.2.1"));
    }

    #[test]
    fn a_wake_up_is_six_ffs_and_the_card_sixteen_times() {
        let mac = [0x00, 0x11, 0x32, 0xAA, 0xBB, 0xCC];
        let packet = magic_packet(mac);
        assert_eq!(packet[..6], [0xFF; 6]);
        assert!(packet[6..].chunks(6).all(|c| c == mac));
        assert_eq!(mac_text(&mac), "00:11:32:AA:BB:CC");
        assert_eq!(unhex("00:11:32:aa:bb:cc"), Some(mac));
        assert_eq!(unhex("00-11-32-AA-BB-CC"), Some(mac));
        assert_eq!(unhex("00:11"), None);
    }

    /// Windows' own SMB client on this PC's own admin share, as this account (no user name, no password), then the
    /// reasons it gives for a share that isn't there and an account that isn't, and the account tried by another
    /// name of the server once Windows is signed in to it as this one. Talks to Windows' network stack and signs out
    /// of what it signed in to: `cargo test -p glint-core --lib -- --ignored this_pcs_own_share`.
    #[test]
    #[ignore = "talks to Windows' network stack on this PC"]
    fn windows_signs_in_to_this_pcs_own_share_and_says_why_not_for_others() {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let share = format!(r"\\localhost\{}$", drive.trim_end_matches(':'));
        let connection = Connection {
            id: "smb-test".into(),
            endpoint: share.clone(),
            ..Default::default()
        };
        let connected = test(&connection, "").expect("signed in as this account");
        assert!(
            matches!(connected, Connected::Share { items: 1.. }),
            "a drive's top holds something: {connected:?}"
        );
        let missing = connect(r"\\localhost\no-such-share-for-glint", "", "").expect_err("no such share");
        assert_eq!(
            missing.message,
            "localhost has no share named “no-such-share-for-glint”"
        );
        // Windows reaches localhost as this account now: another account is tried at its address instead, which
        // then says what it says of an account it doesn't know (not that someone else is signed in).
        let stranger = connect(&share, "glint-test-nobody", "not-a-password").expect_err("no such account");
        assert_eq!(stranger.trouble, Some(Trouble::SignIn), "{stranger:?}");
        assert!(
            !stranger.message.starts_with("localhost"),
            "tried by another name: {stranger:?}"
        );
        disconnect(&share);
        lock(&SIGNED_IN).clear();
    }

    #[test]
    fn says_why_a_connection_or_a_server_cannot_be_tried() {
        let said = test(&Connection::default(), "").unwrap_err().to_string();
        assert_eq!(
            said,
            r"Which server or share? Its address goes in the connection, as \\server or \\server\share"
        );
        let said = wake("no-such-server-for-glint").unwrap_err().to_string();
        assert_eq!(said, "Glint hasn't seen no-such-server-for-glint's network card yet");
    }

    /// Glint's words for a share it couldn't sign in to, open or wake are in the interface's language. Windows' words
    /// go in as it gives them.
    #[test]
    fn what_a_share_refused_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let share = r"\\nas\photos";
        // Answers that don't knock on the server: each trouble, a missing share, no network, and any other.
        let codes = [1326, 5, 1909, 1331, 1330, 1219, 1272, 0xC000_A000, 67, 1222, 2];
        let denied = SecretError::Unreadable(crate::shell::WindowsError {
            code: windows::Win32::Foundation::E_ACCESSDENIED,
            message: "Access is denied.".into(),
        });
        let said = speaking(Language::Pseudo, || {
            let mut said: Vec<String> = codes.iter().map(|&code| refusal(share, code).message).collect();
            for kept in [Err(SecretError::NotText), Err(denied)] {
                said.push(password_of(share, kept).expect_err("unreadable").message);
            }
            said.extend([
                TestError::NoAddress.to_string(),
                refusal(r"\\nas", 5).message,
                WakeError::NoCard("nas".into()).to_string(),
                WakeError::NoAddress("nas".into()).to_string(),
                WakeError::Socket(io::Error::other("The network is unreachable.")).to_string(),
                WakeError::NotSent.to_string(),
            ]);
            said
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(
            said.iter().any(|text| text.contains(": Access is denied. ")),
            "{said:?}"
        );
    }

    /// A server that isn't there is told apart from one that doesn't answer, quickly.
    #[test]
    fn a_server_that_is_not_there_is_said_so_without_waiting_on_windows() {
        let started = Instant::now();
        assert!(
            !probe(&["192.0.2.1".parse().unwrap()], Duration::from_millis(300)),
            "TEST-NET-1 answers nothing"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(
            asleep(r"\\no-such-server-for-glint\share").is_none(),
            "a server never noted isn't called asleep"
        );
    }

    /// The shell would wait for such a server for most of a minute.
    #[test]
    fn a_server_that_sleeps_is_said_to_before_the_shell_looks_for_it() {
        let server = "nas-asleep-for-glint";
        let seen = Noted {
            ip: "192.0.2.1".into(),
            mac: "00:11:22:33:44:55".into(),
            at: 1,
        };
        lock(&NOTED).get_or_insert_default().insert(server.into(), seen);
        // Knocked on a moment ago, so it isn't again.
        lock(&SILENT).insert(server.into(), Instant::now());
        let photos = PathBuf::from(format!(r"\\{server}\photos\2026"));
        let asleep = Some(Trouble::Asleep { wakeable: true });
        let said = find(&format!(r"\\{server}\photos\2026")).expect_err("it doesn't answer");
        assert_eq!(said.trouble, asleep);
        let here = PathBuf::from(r"C:\Windows");
        let said = crate::shell::reached(vec![here, photos]).expect_err("one of them is there");
        assert_eq!(said.trouble, asleep);
        lock(&NOTED).get_or_insert_default().remove(server);
        lock(&SILENT).remove(server);
    }

    #[test]
    fn a_password_credential_manager_cannot_give_is_not_tried_as_an_empty_one() {
        let share = r"\\nas-unreadable-for-glint\photos";
        let connection = Connection {
            id: "unreadable".into(),
            endpoint: share.into(),
            user: "me".into(),
        };
        let denied = Err(SecretError::Unreadable(crate::shell::WindowsError {
            code: windows::Win32::Foundation::E_ACCESSDENIED,
            message: "Access is denied.".into(),
        }));
        let mut tried = false;
        let said = sign_in(share, &connection, denied, |_, _, _| {
            tried = true;
            Ok(share.to_owned())
        })
        .expect_err("nothing to sign in with");
        assert!(!tried, "the share isn't signed in to with an empty password instead");
        assert_eq!(said.trouble, Some(Trouble::PasswordUnreadable));
        assert_eq!(
            said.message,
            r"Glint couldn't read the password it keeps for \\nas-unreadable-for-glint\photos in Credential Manager: Access is denied."
        );
        // Nothing was refused: once the password reads, it's tried.
        let signed = sign_in(share, &connection, Ok(Some("pa55".into())), |_, user, password| {
            assert_eq!((user, password), ("me", "pa55"));
            Ok(share.to_owned())
        });
        assert_eq!(signed.as_deref(), Ok(share));
        lock(&SIGNED_IN).remove(&share.to_lowercase());
    }

    #[test]
    fn a_refusal_says_whether_there_was_a_password_to_refuse() {
        let share = r"\\nas-no-password-for-glint\photos";
        let asked = |user: &str, kept: Option<&str>| {
            let connection = Connection {
                id: "no-password".into(),
                endpoint: share.into(),
                user: user.into(),
            };
            let refused = sign_in(share, &connection, Ok(kept.map(str::to_owned)), |_, _, _| {
                Err(refusal(share, win::ERROR_LOGON_FAILURE))
            })
            .expect_err("the server refuses all of them");
            lock(&REFUSED).remove(&share.to_lowercase());
            refused
        };
        let none_here = asked("me", None);
        assert_eq!(none_here.trouble, Some(Trouble::NoPassword));
        assert_eq!(
            none_here.message,
            r"Glint has no password for \\nas-no-password-for-glint\photos on this PC"
        );
        // One that is kept, an empty one included, is one that was refused.
        for kept in ["", "pa55"] {
            assert_eq!(asked("me", Some(kept)).trouble, Some(Trouble::WrongPassword));
        }
        // This account of Windows is tried where the connection names nobody.
        assert_eq!(asked("", None).trouble, Some(Trouble::SignIn));
    }

    #[test]
    fn a_server_noted_before_any_was_looked_up_keeps_the_ones_noted_before() {
        let dir = std::env::temp_dir().join(format!("glint-shares-noted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the temp folder is made");
        let file = dir.join("shares.json");
        let nas = Noted {
            ip: "192.168.1.6".into(),
            mac: "00:11:22:33:44:55".into(),
            at: 1,
        };
        std::fs::write(
            &file,
            serde_json::to_vec(&HashMap::from([("nas".to_owned(), nas.clone())])).expect("json"),
        )
        .expect("the file is written");
        // Nothing has looked a server up this run, so nothing has read the file yet.
        let mut all = None;
        let other = Noted {
            ip: "192.168.1.7".into(),
            mac: String::new(),
            at: 2,
        };
        note_in(&mut all, Some(&file), "Other", other.clone());
        let saved: HashMap<String, Noted> =
            serde_json::from_slice(&std::fs::read(&file).expect("the file is there")).expect("it reads back");
        assert_eq!(
            saved,
            HashMap::from([("nas".to_owned(), nas), ("other".to_owned(), other)])
        );
        // A file that isn't the list is never taken for one: nothing is noted from it.
        std::fs::write(&file, b"{ not json").expect("the file is written");
        assert!(read_noted(&file).is_empty());
        assert!(read_noted(&dir.join("never-written.json")).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A tab opening `share` with the password "wrong": its own sign-in, on a thread of its own.
    fn tab(
        share: &'static str,
        connection: Connection,
        connect: impl FnOnce(&str, &str, &str) -> Result<String, Refusal> + Send + 'static,
    ) -> std::thread::JoinHandle<Result<String, Refusal>> {
        std::thread::spawn(move || sign_in(share, &connection, Ok(Some("wrong".into())), connect))
    }

    #[test]
    fn tabs_opening_one_share_together_try_a_wrong_password_once() {
        let share = r"\\nas-two-tabs-for-glint\photos";
        let connection = Connection {
            id: "two-tabs".into(),
            endpoint: share.into(),
            user: "me".into(),
        };
        let flight = (share.to_lowercase(), fingerprint("me", "wrong"));
        let (release, gate) = mpsc::channel::<()>();
        let tries = Arc::new(Mutex::new(0_u32));
        // A connect that waits to be let go, then says the password is wrong, as the NAS does.
        let refusing = |tries: Arc<Mutex<u32>>, gate: Option<mpsc::Receiver<()>>| {
            move |_: &str, _: &str, _: &str| {
                *tries.lock().unwrap_or_else(PoisonError::into_inner) += 1;
                if let Some(gate) = gate {
                    gate.recv().ok();
                }
                Err(Refusal::of(
                    Some(Trouble::SignIn),
                    "The user name or password is incorrect.".into(),
                ))
            }
        };
        let first = tab(share, connection.clone(), refusing(tries.clone(), Some(gate)));
        // The first tab is trying the password when the second asks.
        let deadline = Instant::now() + Duration::from_secs(30);
        while *tries.lock().unwrap_or_else(PoisonError::into_inner) == 0 {
            assert!(Instant::now() < deadline, "the first tab never tried");
            std::thread::yield_now();
        }
        let second = tab(share, connection.clone(), refusing(tries.clone(), None));
        // The second waits on the first's sign-in (held by the list, the first tab and the second), or tries its own.
        while lock(&FLIGHTS).get(&flight).map(Arc::strong_count) != Some(3) {
            assert_eq!(
                *tries.lock().unwrap_or_else(PoisonError::into_inner),
                1,
                "the second tab tried the password while the first was trying it"
            );
            assert!(Instant::now() < deadline, "the second tab never asked");
            std::thread::yield_now();
        }
        release.send(()).ok();
        let first = first.join().expect("the first tab's sign-in");
        let second = second.join().expect("the second tab's sign-in");
        assert_eq!(*tries.lock().unwrap_or_else(PoisonError::into_inner), 1, "tried once");
        assert_eq!(first.as_ref().map_err(|r| r.trouble), Err(Some(Trouble::WrongPassword)));
        assert_eq!(second, first, "the second has the first's answer");
        assert!(lock(&FLIGHTS).get(&flight).is_none(), "nothing is left under way");
        lock(&REFUSED).remove(&share.to_lowercase());
    }

    #[test]
    fn nothing_is_signed_in_to_for_a_path_no_connection_is_for() {
        assert!(ensure(r"\\no-such-server-for-glint\share\a").is_ok());
        assert!(ensure(r"C:\Windows").is_ok());
        assert!(ensure_all([r"D:\a", r"\\nas-without-connection\x\y"]).is_ok());
    }
}
