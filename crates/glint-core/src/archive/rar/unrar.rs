//! UnRAR, RARLAB's own C++ library, through `unrar_sys`. Only the worker process calls it (worker.rs).
//!
//! It only ever runs in test mode: it decompresses and checks each file and hands the bytes to a callback, and never
//! writes a file or makes a link itself.

use super::worker::{Ask, Header, Say, Trouble, What, data, say};
use glint_model::paths::into_text;
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
// unrar_sys builds UnRAR and links it; its constants are right, but its structs aren't (see `ffi`).
use unrar_sys as codes;

/// UnRAR's DLL interface as its dll.hpp (UnRAR 7.1) declares it. Its structs are byte-packed
/// (`#pragma pack(1)`), which `unrar_sys`'s own aren't: every field after the first pointer lands 4
/// bytes off there, and UnRAR then writes through a pointer half made of another field.
mod ffi {
    use std::ffi::c_void;

    /// UnRAR's `UNRARCALLBACK`: its integers are pointers for some messages.
    pub(super) type Callback = unsafe extern "system" fn(msg: u32, user: isize, p1: isize, p2: isize) -> i32;

    #[repr(C, packed)]
    pub(super) struct OpenData {
        pub arc_name: *const u8,
        pub arc_name_w: *const u16,
        pub open_mode: u32,
        pub open_result: u32,
        pub cmt_buf: *mut u8,
        pub cmt_buf_size: u32,
        pub cmt_size: u32,
        pub cmt_state: u32,
        pub flags: u32,
        pub callback: Option<Callback>,
        pub user_data: isize,
        pub op_flags: u32,
        pub cmt_buf_w: *mut u16,
        pub reserved: [u32; 25],
    }

    #[repr(C, packed)]
    pub(super) struct Header {
        pub arc_name: [u8; 1024],
        pub arc_name_w: [u16; 1024],
        pub file_name: [u8; 1024],
        pub file_name_w: [u16; 1024],
        pub flags: u32,
        pub pack_size: u32,
        pub pack_size_high: u32,
        pub unp_size: u32,
        pub unp_size_high: u32,
        pub host_os: u32,
        pub file_crc: u32,
        pub file_time: u32,
        pub unp_ver: u32,
        pub method: u32,
        pub file_attr: u32,
        pub cmt_buf: *mut u8,
        pub cmt_buf_size: u32,
        pub cmt_size: u32,
        pub cmt_state: u32,
        pub dict_size: u32,
        pub hash_type: u32,
        pub hash: [u8; 32],
        pub redir_type: u32,
        pub redir_name: *mut u16,
        pub redir_name_size: u32,
        pub dir_target: u32,
        pub mtime_low: u32,
        pub mtime_high: u32,
        pub ctime_low: u32,
        pub ctime_high: u32,
        pub atime_low: u32,
        pub atime_high: u32,
        pub arc_name_ex: *mut u16,
        pub arc_name_ex_size: u32,
        pub file_name_ex: *mut u16,
        pub file_name_ex_size: u32,
        pub reserved: [u32; 982],
    }

    // As dll.hpp lays them out.
    const _: () = assert!(size_of::<OpenData>() == 176 && size_of::<Header>() == 10244);

    unsafe extern "system" {
        #[link_name = "RAROpenArchiveEx"]
        pub(super) fn rar_open_archive_ex(data: *mut OpenData) -> *mut c_void;
        #[link_name = "RARCloseArchive"]
        pub(super) fn rar_close_archive(handle: *mut c_void) -> i32;
        #[link_name = "RARReadHeaderEx"]
        pub(super) fn rar_read_header_ex(handle: *mut c_void, header: *mut Header) -> i32;
        #[link_name = "RARProcessFileW"]
        pub(super) fn rar_process_file_w(
            handle: *mut c_void,
            operation: i32,
            dest_path: *const u16,
            dest_name: *const u16,
        ) -> i32;
    }
}

/// The longest link target read (Windows' paths stop well before).
const MAX_TARGET: usize = 32 << 10;

/// Answers `ask` on `out`. The archive is closed before the last thing said, so whoever asked may then move or delete
/// it. An error is `out` gone: whoever asked has what it wanted.
///
/// # Errors
///
/// When `out` can't be written to (whoever asked is gone).
pub(super) fn answer(ask: &Ask, out: &mut dyn Write) -> io::Result<()> {
    let last = match Opened::open(ask, &mut *out) {
        Ok(mut archive) => Say::Done(match &ask.what {
            What::List => list(&mut archive)?,
            What::Read { headers, solid } => read(&mut archive, headers, *solid)?,
        }),
        Err(why) => Say::NotOpened(why),
    };
    say(out, &last)
}

/// Says each header, and what ended the list early, if anything did.
///
/// # Errors
///
/// When `out` can't be written to.
fn list(archive: &mut Opened<'_>) -> io::Result<Option<Trouble>> {
    let solid = archive.flags & codes::ROADF_SOLID != 0;
    archive.say(&Say::Opened { solid })?;
    loop {
        match archive.next() {
            Ok(Some(header)) => archive.say(&Say::Header(header))?,
            Ok(None) => return Ok(None),
            Err(why) => return Ok(Some(why)),
        }
        if let Err(why) = archive.process(codes::RAR_SKIP) {
            archive.say(&Say::End(Some(why)))?;
            return Ok(None);
        }
    }
}

/// Tests each header wanted, in order, sending its bytes; reads through (a solid archive) or skips the rest.
///
/// # Errors
///
/// When `out` can't be written to.
fn read(archive: &mut Opened<'_>, headers: &[usize], solid: bool) -> io::Result<Option<Trouble>> {
    let Some(&last) = headers.last() else {
        return Ok(None);
    };
    let mut next = 0;
    for index in 0..=last {
        match archive.next() {
            Ok(Some(_)) => {}
            Ok(None) => return Ok(None),
            Err(why) => return Ok(Some(why)),
        }
        let gone_past = if headers.get(next) == Some(&index) {
            archive.say(&Say::Begin(next))?;
            next += 1;
            archive.feed().serving = true;
            let tested = archive.process(codes::RAR_TEST);
            archive.feed().serving = false;
            archive.say(&Say::End(tested.err()))?;
            Ok(())
        } else if solid {
            // Read through: what's wanted later depends on it. Its bytes count for progress.
            archive.process(codes::RAR_TEST)
        } else {
            archive.process(codes::RAR_SKIP)
        };
        if let Err(why) = gone_past {
            return Ok(Some(why));
        }
    }
    Ok(None)
}

/// UTF-16 up to its NUL, as text: an archive's tree names its entries as text, and a missing volume is named in a
/// message.
fn text(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    into_text(OsString::from_wide(&units[..end]))
}

/// What UnRAR's callback works with.
struct Feed<'a> {
    out: &'a mut dyn Write,
    /// Whether the data now coming is an entry wanted (else it's read through, in a solid archive).
    serving: bool,
    /// A volume UnRAR asked for that isn't there.
    missing: Option<String>,
    /// What UnRAR gets when it asks for the password (UTF-16, without its NUL); without one, it's told no.
    password: Option<Vec<u16>>,
}

/// What UnRAR calls as it reads an archive: with the data it unpacked, a volume it needs, or for the password.
///
/// # Safety
///
/// `user` is the address of a live `Feed` that nothing else uses during the call. UnRAR passes the one the archive was
/// opened with, and calls this only from within its own functions. `p1` is null or, as UnRAR passes it for `msg`:
/// - `UCM_PROCESSDATA`: the address of the `p2` bytes it unpacked, when `p2` is positive;
/// - `UCM_CHANGEVOLUMEW`: the address of the NUL-ended name of the volume it looked for;
/// - `UCM_NEEDPASSWORDW`: the address of a buffer of at least `p2` UTF-16 units for the password.
unsafe extern "system" fn callback(msg: u32, user: isize, p1: isize, p2: isize) -> i32 {
    // SAFETY: as this function's contract says, `user` is a live `Feed` that nothing else uses during the call.
    let feed = unsafe { &mut *(user as *mut Feed<'_>) };
    match msg {
        codes::UCM_PROCESSDATA => {
            let unpacked: &[u8] = match usize::try_from(p2) {
                Ok(len) if len > 0 && p1 != 0 => {
                    // SAFETY: as this function's contract says, `p1` is the address of the `len` bytes UnRAR just
                    // unpacked, which stay where they are until this returns. A null address or a size that isn't
                    // positive is no data, checked above.
                    unsafe { std::slice::from_raw_parts(p1 as *const u8, len) }
                }
                _ => &[],
            };
            let sent = if feed.serving {
                data(feed.out, unpacked)
            } else {
                say(feed.out, &Say::Through(unpacked.len() as u64))
            };
            if sent.is_ok() { 1 } else { -1 }
        }
        codes::UCM_CHANGEVOLUMEW | codes::UCM_CHANGEVOLUME if p2 == codes::RAR_VOL_NOTIFY => 1,
        // UnRAR always names the volume it looked for. Were it not to, there would be none to report: it is told to
        // stop, and says why itself.
        codes::UCM_CHANGEVOLUMEW if p1 == 0 => -1,
        codes::UCM_CHANGEVOLUMEW => {
            let start = p1 as *const u16;
            let mut len = 0;
            // SAFETY: as this function's contract says, for this message `p1` is the NUL-ended name of the volume
            // UnRAR looked for, and it isn't null (checked above): it is read up to the NUL, and no further than a path
            // can be.
            while len < 2048 && unsafe { *start.add(len) } != 0 {
                len += 1;
            }
            // SAFETY: the `len` units before the NUL, which the loop above has just read.
            let name = text(unsafe { std::slice::from_raw_parts(start, len) });
            feed.missing = Some(
                Path::new(&name)
                    .file_name()
                    .and_then(OsStr::to_str)
                    .map_or_else(|| name.clone(), str::to_owned),
            );
            -1
        }
        codes::UCM_NEEDPASSWORDW => match &feed.password {
            Some(password) if p1 != 0 && password.len().cast_signed() < p2 => {
                // SAFETY: as this function's contract says, `p1` is a buffer of at least `p2` UTF-16 units, and it
                // isn't null (checked above); the password and its NUL fit in it.
                unsafe {
                    let dest = p1 as *mut u16;
                    std::ptr::copy_nonoverlapping(password.as_ptr(), dest, password.len());
                    *dest.add(password.len()) = 0;
                }
                1
            }
            _ => -1,
        },
        // Nor the narrow-string versions of these.
        _ => -1,
    }
}

/// An archive opened with UnRAR, closed when dropped.
struct Opened<'a> {
    handle: *mut c_void,
    flags: u32,
    /// The feed UnRAR's callback was given the address of: a leaked box, taken back once the archive is closed.
    feed: *mut Feed<'a>,
    /// Room for a long name (UnRAR 7's `FileNameEx`) and a link's target.
    name: Vec<u16>,
    target: Vec<u16>,
}

impl<'a> Opened<'a> {
    /// Opens the archive asked about, its data going to `out`.
    ///
    /// # Errors
    ///
    /// The trouble UnRAR reports when it can't open the archive.
    fn open(ask: &Ask, out: &'a mut dyn Write) -> Result<Opened<'a>, Trouble> {
        let name: Vec<u16> = ask.path.iter().copied().chain([0]).collect();
        let feed = Box::into_raw(Box::new(Feed {
            out,
            serving: false,
            missing: None,
            password: ask.password.as_ref().map(|p| p.encode_utf16().collect()),
        }));
        // SAFETY: an all-zero OpenData is a valid one (null pointers, no callback).
        let mut data: ffi::OpenData = unsafe { std::mem::zeroed() };
        data.arc_name_w = name.as_ptr();
        data.open_mode = match ask.what {
            What::List => codes::RAR_OM_LIST,
            What::Read { .. } => codes::RAR_OM_EXTRACT,
        };
        data.callback = Some(callback);
        data.user_data = feed as isize;
        // SAFETY: `data` and the name it points to live through the call; UnRAR copies the name.
        let handle = unsafe { ffi::rar_open_archive_ex(&raw mut data) };
        let code = data.open_result.cast_signed();
        if handle.is_null() || code != 0 {
            if !handle.is_null() {
                // SAFETY: `handle` was just returned by `RAROpenArchiveEx`, isn't null, and isn't used after this.
                unsafe { ffi::rar_close_archive(handle) };
            }
            // SAFETY: `feed` came from `Box::into_raw` above, and UnRAR no longer has an archive to call it for.
            let missing = unsafe { Box::from_raw(feed) }.missing;
            return Err(Trouble { code, missing });
        }
        Ok(Opened {
            handle,
            flags: data.flags,
            feed,
            name: vec![0; MAX_TARGET],
            target: vec![0; MAX_TARGET],
        })
    }

    fn feed(&mut self) -> &mut Feed<'a> {
        // SAFETY: `feed` is the leaked box this archive owns, used only here and by the callback, which UnRAR calls
        // only within its own functions: never while this borrow lives.
        unsafe { &mut *self.feed }
    }

    /// Says `what` to whoever asked.
    ///
    /// # Errors
    ///
    /// When the output can't be written to.
    fn say(&mut self, what: &Say) -> io::Result<()> {
        say(self.feed().out, what)
    }

    fn trouble(&mut self, code: i32) -> Trouble {
        Trouble {
            code,
            missing: self.feed().missing.clone(),
        }
    }

    /// The next header; None at the end.
    ///
    /// # Errors
    ///
    /// The trouble UnRAR reports when the next header can't be read.
    fn next(&mut self) -> Result<Option<Header>, Trouble> {
        // SAFETY: an all-zero Header is a valid one; boxed, as it's 10 KB.
        let mut raw: Box<ffi::Header> = Box::new(unsafe { std::mem::zeroed() });
        self.name.fill(0);
        self.target.fill(0);
        raw.file_name_ex = self.name.as_mut_ptr();
        raw.file_name_ex_size = u32::try_from(self.name.len()).unwrap_or(u32::MAX);
        raw.redir_name = self.target.as_mut_ptr();
        raw.redir_name_size = u32::try_from(self.target.len()).unwrap_or(u32::MAX);
        // SAFETY: the header and the buffers it points to live through the call.
        match unsafe { ffi::rar_read_header_ex(self.handle, &raw mut *raw) } {
            codes::ERAR_SUCCESS => {}
            codes::ERAR_END_ARCHIVE => return Ok(None),
            code => return Err(self.trouble(code)),
        }
        // Fields are copied out: the struct is packed, so they can't be borrowed.
        let short_name = raw.file_name_w;
        let long_name = text(&self.name);
        let low_high = |low: u32, high: u32| u64::from(low) | (u64::from(high) << 32);
        Ok(Some(Header {
            name: if long_name.is_empty() {
                text(&short_name)
            } else {
                long_name
            },
            target: text(&self.target),
            flags: raw.flags,
            size: low_high(raw.unp_size, raw.unp_size_high),
            packed: low_high(raw.pack_size, raw.pack_size_high),
            host_os: raw.host_os,
            attrs: raw.file_attr,
            redir_type: raw.redir_type,
            filetime: low_high(raw.mtime_low, raw.mtime_high),
        }))
    }

    /// Skips the current file (a seek, or in a solid archive a decompression), or tests it (its
    /// data to the callback, its checksum checked).
    ///
    /// # Errors
    ///
    /// The trouble UnRAR reports when the file can't be skipped or tested.
    fn process(&mut self, operation: i32) -> Result<(), Trouble> {
        // SAFETY: `self.handle` is the archive this `Opened` holds open until it is dropped; UnRAR takes null for both
        // paths when nothing is written to disk.
        match unsafe { ffi::rar_process_file_w(self.handle, operation, std::ptr::null(), std::ptr::null()) } {
            0 => Ok(()),
            code => Err(self.trouble(code)),
        }
    }
}

impl Drop for Opened<'_> {
    fn drop(&mut self) {
        // SAFETY: `handle` is open and `feed` is the leaked box it was opened with (an `Opened` is only made with
        // both); each is ended once, here, the feed only when UnRAR can't call it any more.
        unsafe {
            ffi::rar_close_archive(self.handle);
            drop(Box::from_raw(self.feed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the callback answers for `len` bytes UnRAR unpacked at `at`, with a feed that writes to `out`.
    ///
    /// # Safety
    ///
    /// As the callback's for `UCM_PROCESSDATA`: `at` is null, or the address of `len` bytes when `len` is positive.
    unsafe fn unpacked(out: &mut Vec<u8>, serving: bool, at: isize, len: isize) -> i32 {
        let mut feed = Feed {
            out,
            serving,
            missing: None,
            password: None,
        };
        // SAFETY: `feed` lives through the call, and the caller vouches for `at` and `len`.
        unsafe { callback(codes::UCM_PROCESSDATA, (&raw mut feed) as isize, at, len) }
    }

    /// What the callback answers for `msg` with `p1` and `p2`, and the volume it then says is missing, with a feed
    /// that has `password`.
    ///
    /// # Safety
    ///
    /// `p1` and `p2` are as the callback's contract says for `msg`.
    unsafe fn answer(msg: u32, p1: isize, p2: isize, password: Option<&str>) -> (i32, Option<String>) {
        let mut out = Vec::new();
        let mut feed = Feed {
            out: &mut out,
            serving: true,
            missing: None,
            password: password.map(|p| p.encode_utf16().collect()),
        };
        // SAFETY: `feed` lives through the call, and the caller vouches for `p1` and `p2`.
        let answered = unsafe { callback(msg, (&raw mut feed) as isize, p1, p2) };
        (answered, feed.missing)
    }

    #[test]
    fn a_volume_asked_for_is_named_and_one_without_a_name_stops_the_read() {
        let name: Vec<u16> = r"D:\sets\photos.part2.rar".encode_utf16().chain([0]).collect();
        // SAFETY: `name` is NUL-ended and lives through the call.
        let named = unsafe {
            answer(
                codes::UCM_CHANGEVOLUMEW,
                name.as_ptr() as isize,
                codes::RAR_VOL_ASK,
                None,
            )
        };
        assert_eq!(named, (-1, Some("photos.part2.rar".to_string())));
        // SAFETY: a null name, which the callback checks for.
        let nameless = unsafe { answer(codes::UCM_CHANGEVOLUMEW, 0, codes::RAR_VOL_ASK, None) };
        assert_eq!(nameless, (-1, None));
        // SAFETY: a null name, which a volume found doesn't read.
        let found = unsafe { answer(codes::UCM_CHANGEVOLUMEW, 0, codes::RAR_VOL_NOTIFY, None) };
        assert_eq!(found, (1, None), "a volume found");
    }

    #[test]
    fn a_password_goes_only_into_a_buffer_that_is_there_and_fits_it() {
        let mut buffer = [0xFFFF_u16; 8];
        let at = buffer.as_mut_ptr() as isize;
        // SAFETY: `at` is a buffer of 8 units, which lives through the call.
        let fits = unsafe { answer(codes::UCM_NEEDPASSWORDW, at, 8, Some("secret")) };
        assert_eq!(fits.0, 1);
        let written: Vec<u16> = "secret".encode_utf16().chain([0]).collect();
        assert_eq!(buffer[..7], written[..]);
        // SAFETY: `at` is a buffer of 8 units, more than the 6 said, and lives through the call.
        let short = unsafe { answer(codes::UCM_NEEDPASSWORDW, at, 6, Some("secret")) };
        assert_eq!(short.0, -1, "no room for its NUL");
        // SAFETY: a null buffer, which the callback checks for.
        let missing = unsafe { answer(codes::UCM_NEEDPASSWORDW, 0, 8, Some("secret")) };
        assert_eq!(missing.0, -1, "no buffer");
        // SAFETY: `at` is a buffer of 8 units, which lives through the call.
        let without = unsafe { answer(codes::UCM_NEEDPASSWORDW, at, 8, None) };
        assert_eq!(without.0, -1, "no password");
    }

    #[test]
    fn data_unpacked_is_sent_whole() {
        let bytes = [1_u8, 2, 3];
        let mut sent = Vec::new();
        // SAFETY: `bytes` holds the 3 bytes said, and lives through the call.
        assert_eq!(unsafe { unpacked(&mut sent, true, bytes.as_ptr() as isize, 3) }, 1);
        let mut whole = Vec::new();
        data(&mut whole, &bytes).unwrap();
        assert_eq!(sent, whole);
    }

    #[test]
    fn data_without_an_address_or_a_size_is_none() {
        let bytes = [1_u8, 2, 3];
        let mut sent = Vec::new();
        // SAFETY: each call gives a null address or a size that isn't positive, which the callback doesn't read.
        let answers = unsafe {
            [
                unpacked(&mut sent, true, 0, 0),
                unpacked(&mut sent, true, 0, 16),
                unpacked(&mut sent, true, bytes.as_ptr() as isize, -1),
            ]
        };
        assert_eq!(answers, [1; 3]);
        let mut none = Vec::new();
        data(&mut none, &[]).unwrap();
        assert_eq!(sent, none);
        let mut said = Vec::new();
        // SAFETY: a null address, which the callback doesn't read.
        assert_eq!(unsafe { unpacked(&mut said, false, 0, 16) }, 1);
        let mut through = Vec::new();
        say(&mut through, &Say::Through(0)).unwrap();
        assert_eq!(said, through, "read through nothing");
    }
}
