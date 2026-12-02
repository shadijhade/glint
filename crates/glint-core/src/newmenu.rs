//! Windows' New menu: the kinds of file File Explorer offers to make in a folder (Word, Excel and
//! PowerPoint documents, a zip, Google Drive's documents…), as the PC's apps registered them under a
//! `ShellNew` key, and making one as File Explorer does: a copy of the app's template, an empty file,
//! the bytes the app gave, or the app's own command. Kinds a COM handler makes (shortcuts, libraries)
//! are left out, and so are folders and text documents, which Glint makes itself.

use crate::fsx::{self, expand_vars};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::shell::{self, WindowsError};
use std::io;

/// Why the kinds couldn't be listed, or a new file couldn't be made.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Windows doesn't make this kind of file any more")]
    NoSuchKind,
    #[error("Its app didn't start: {0}")]
    StartApp(WindowsError),
    #[error(transparent)]
    File(#[from] fsx::Error),
    #[error(transparent)]
    Shell(#[from] shell::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A kind of file the New menu makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKind {
    /// Its extension with the dot (".docx"): what `new_file` is asked for.
    pub ext: String,
    /// What the menu says: "Microsoft Word Document".
    pub name: String,
    /// Its icon as File Explorer shows it.
    pub icon: Option<std::sync::Arc<crate::thumbs::Pixels>>,
    /// Its app makes it (with a command of its own), and may open a window to: not renamed right away.
    pub by_app: bool,
}

/// The kinds File Explorer's New menu has on this PC, in its order.
///
/// # Errors
///
/// When the shell's New menu can't be read, or the task fails.
pub async fn new_kinds() -> Result<Vec<NewKind>, Error> {
    Ok(spawn_blocking(|| shell::in_sta(imp::kinds)).await??)
}

/// Makes a file of the kind with extension `ext` in `folder`, named as File Explorer names it ("New
/// Microsoft Word Document.docx", numbered when that's taken): its path. One its app makes is waited
/// for a few seconds: None when it hasn't appeared by then.
///
/// # Errors
///
/// Any error from making the file: see `make`, or from the task that runs it.
pub async fn new_file(folder: String, ext: String) -> Result<Option<String>, Error> {
    spawn_blocking(move || imp::make(&folder, &ext)).await?
}

/// "&Shortcut" → "Shortcut": a menu's text without its access key.
fn without_access_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A command with `%1` (or `%L`) as the new file's path, as File Explorer runs it.
fn with_path(command: &str, path: &str) -> String {
    let command = expand_vars(command);
    if command.contains("%1") || command.contains("%L") || command.contains("%l") {
        command.replace("%1", path).replace("%L", path).replace("%l", path)
    } else {
        format!("{command} \"{path}\"")
    }
}

mod imp {
    use super::{Error, NewKind, with_path, without_access_key};
    use crate::fsx;
    use crate::thumbs::Pixels;
    use glint_model::num::size_u32;
    use std::collections::HashSet;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_VALUE_TYPE, RRF_RT_ANY, RegCloseKey,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
    };
    use windows::Win32::UI::Shell::{
        ASSOCF_NONE, ASSOCSTR_FRIENDLYDOCNAME, AssocQueryStringW, FOLDERID_CommonTemplates, FOLDERID_Templates,
        KF_FLAG_DEFAULT, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
        SHGetKnownFolderPath, SHLoadIndirectString,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    /// What File Explorer keeps of its New menu after reading every file type, in its order.
    const EXPLORER_LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew";

    /// A value as it's stored (strings with their environment variables filled in): its type and bytes.
    fn value(root: HKEY, key: &str, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY: the key and the value's name are NUL-terminated `HSTRING`s that outlive the call; with no data buffer
        // the call only writes the type and the size, into two locals.
        if unsafe {
            RegGetValueW(
                root,
                &key,
                &name,
                RRF_RT_ANY,
                Some(&raw mut kind),
                None,
                Some(&raw mut size),
            )
        } != ERROR_SUCCESS
        {
            return None;
        }
        for _ in 0..3 {
            let mut data = vec![0u8; size as usize + 2];
            size = u32::try_from(data.len()).unwrap_or(u32::MAX);
            // SAFETY: as above, and the data pointer goes with `size`, set to the buffer's own length just before.
            match unsafe {
                RegGetValueW(
                    root,
                    &key,
                    &name,
                    RRF_RT_ANY,
                    Some(&raw mut kind),
                    Some(data.as_mut_ptr().cast()),
                    Some(&raw mut size),
                )
            } {
                ERROR_SUCCESS => {
                    data.truncate(size as usize);
                    return Some((kind, data));
                }
                ERROR_MORE_DATA => {}
                _ => return None,
            }
        }
        None
    }

    fn utf16(data: &[u8]) -> Vec<u16> {
        data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
    }

    fn text(data: &[u8]) -> String {
        let units = utf16(data);
        String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())])
    }

    fn string(root: HKEY, key: &str, name: &str) -> Option<String> {
        value(root, key, name).map(|(_, data)| text(&data))
    }

    fn exists(root: HKEY, key: &str) -> bool {
        let mut opened = HKEY::default();
        // SAFETY: the key's name is a NUL-terminated `HSTRING` that lives until the call returns; `opened` is a local
        // the call writes.
        let found =
            unsafe { RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &raw mut opened) } == ERROR_SUCCESS;
        if found {
            // SAFETY: `opened` was just opened, and is closed once.
            let _ = unsafe { RegCloseKey(opened) };
        }
        found
    }

    /// A string such as "@shell32.dll,-30397" as it reads ("New shortcut"); plain text as it is.
    fn indirect(text: &str) -> Option<String> {
        if !text.starts_with('@') {
            return Some(text.to_string());
        }
        let mut out = [0u16; 512];
        // SAFETY: the text is a NUL-terminated `HSTRING` that lives until the call returns; the output goes as a slice,
        // with its length.
        unsafe { SHLoadIndirectString(&HSTRING::from(text), &mut out, None) }.ok()?;
        Some(String::from_utf16_lossy(
            &out[..out.iter().position(|&u| u == 0).unwrap_or(0)],
        ))
    }

    /// A file type's name, as File Explorer's Type column has it ("Microsoft Word Document").
    fn friendly(ext: &str) -> Option<String> {
        let mut out = [0u16; 512];
        let mut len = u32::try_from(out.len()).unwrap_or(u32::MAX);
        // SAFETY: the extension is a NUL-terminated `HSTRING` that lives until the call returns; `out` is 512 units
        // long and `len` says so.
        unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_FRIENDLYDOCNAME,
                &HSTRING::from(ext),
                PCWSTR::null(),
                Some(PWSTR(out.as_mut_ptr())),
                &raw mut len,
            )
        }
        .ok()
        .ok()?;
        let name = String::from_utf16_lossy(&out[..out.iter().position(|&u| u == 0).unwrap_or(0)]);
        (!name.is_empty()).then_some(name)
    }

    /// Where a file type's New menu entry is: under the type its extension names (`.docx\Word.Document.12\ShellNew`), or the extension's own.
    fn shell_new(ext: &str) -> Option<String> {
        let progid = string(HKEY_CLASSES_ROOT, ext, "").filter(|p| !p.is_empty() && !p.contains('\\'));
        progid
            .map(|p| format!(r"{ext}\{p}\ShellNew"))
            .into_iter()
            .chain([format!(r"{ext}\ShellNew")])
            .find(|key| exists(HKEY_CLASSES_ROOT, key))
    }

    /// The extensions File Explorer's New menu lists: its own list, or (before File Explorer has made
    /// one) every file type with a `ShellNew` key.
    fn listed() -> Vec<String> {
        if let Some((_, data)) = value(HKEY_CURRENT_USER, EXPLORER_LIST, "Classes") {
            let names: Vec<String> = utf16(&data)
                .split(|&u| u == 0)
                .filter(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect();
            if !names.is_empty() {
                return names;
            }
        }
        let mut found = Vec::new();
        let mut name = [0u16; 256];
        for i in 0.. {
            let mut len = u32::try_from(name.len()).unwrap_or(u32::MAX);
            // SAFETY: `name` is 256 units long and `len` is set to that before each call.
            match unsafe {
                RegEnumKeyExW(
                    HKEY_CLASSES_ROOT,
                    i,
                    Some(PWSTR(name.as_mut_ptr())),
                    &raw mut len,
                    None,
                    None,
                    None,
                    None,
                )
            } {
                ERROR_SUCCESS => {
                    let ext = String::from_utf16_lossy(&name[..len as usize]);
                    if ext.starts_with('.') && shell_new(&ext).is_some() {
                        found.push(ext);
                    }
                }
                ERROR_MORE_DATA => {}
                _ => break,
            }
        }
        found
    }

    /// How a kind is made.
    enum How {
        Empty,
        Copy(PathBuf),
        Bytes(Vec<u8>),
        Run(String),
    }

    struct Entry {
        name: String,
        /// The new file's name, without its extension: "New Microsoft Word Document".
        item: String,
        how: How,
    }

    /// A template named in a `ShellNew` key: as it is when it's a full path, else in this account's
    /// Templates folder, all accounts', or Windows' `ShellNew` folder.
    fn template(file: &str) -> Option<PathBuf> {
        let named = Path::new(file);
        if named.is_absolute() {
            return named.is_file().then(|| named.to_path_buf());
        }
        // SAFETY: the path Windows returns is a NUL-terminated string it allocated for us: it is copied, then freed
        // once with `CoTaskMemFree`, as the call documents.
        let known = |id| unsafe {
            let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let text = path.to_string().ok();
            CoTaskMemFree(Some(path.0 as *const _));
            text.map(PathBuf::from)
        };
        let windows = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("ShellNew"));
        [known(&FOLDERID_Templates), known(&FOLDERID_CommonTemplates), windows]
            .into_iter()
            .flatten()
            .map(|dir| dir.join(named))
            .find(|p| p.is_file())
    }

    /// What a file type's `ShellNew` key says; None for a kind a COM handler makes, or one whose template is gone.
    fn entry(ext: &str) -> Option<Entry> {
        let key = shell_new(ext)?;
        let get = |name: &str| value(HKEY_CLASSES_ROOT, &key, name);
        if get("Handler").is_some() {
            return None;
        }
        let how = if let Some(command) = string(HKEY_CLASSES_ROOT, &key, "Command").filter(|c| !c.trim().is_empty()) {
            How::Run(command)
        } else if let Some((kind, data)) = get("Data") {
            How::Bytes(if kind == REG_BINARY {
                data
            } else {
                text(&data).into_bytes()
            })
        } else if let Some(file) = string(HKEY_CLASSES_ROOT, &key, "FileName").filter(|f| !f.is_empty()) {
            How::Copy(template(&file)?)
        } else if get("NullFile").is_some() {
            How::Empty
        } else {
            return None;
        };
        let read = |name: &str| {
            string(HKEY_CLASSES_ROOT, &key, name)
                .and_then(|t| indirect(&t))
                .map(|t| without_access_key(&t))
                .filter(|t| !t.trim().is_empty())
        };
        let friendly = friendly(ext);
        let name = read("MenuText").or_else(|| friendly.clone())?;
        let item = read("ItemName").or_else(|| friendly.map(|f| format!("New {f}")))?;
        Some(Entry { name, item, how })
    }

    /// A file type's icon, as File Explorer shows it.
    fn icon(ext: &str) -> Option<std::sync::Arc<Pixels>> {
        let mut info = SHFILEINFOW::default();
        // SAFETY: the extension is a NUL-terminated `HSTRING` that lives until the call returns; `info` is a local of
        // the size passed.
        let found = unsafe {
            SHGetFileInfoW(
                &HSTRING::from(ext),
                FILE_ATTRIBUTE_NORMAL,
                Some(&raw mut info),
                size_u32::<SHFILEINFOW>(),
                SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
            )
        };
        if found == 0 || info.hIcon.is_invalid() {
            return None;
        }
        // SAFETY: `info.hIcon` is the icon `SHGetFileInfoW` just made (checked above), destroyed only on the next line.
        let pixels = unsafe { icon_pixels(info.hIcon) };
        // SAFETY: with `SHGFI_ICON` the icon is the caller's to destroy; this is the one place, after its last use.
        let _ = unsafe { DestroyIcon(info.hIcon) };
        pixels.map(std::sync::Arc::new)
    }

    /// A bitmap's pixels, top-down 32-bit BGRA.
    ///
    /// # Safety
    /// `bitmap` must be a bitmap that stays valid for the call, and `w` by `h` its size in pixels, small enough
    /// that `w * h * 4` doesn't overflow (an icon's is 256 by 256 at most).
    unsafe fn pixels(bitmap: HBITMAP, w: u32, h: u32) -> Option<Vec<u8>> {
        // SAFETY: `bitmap` is a live bitmap of the caller's, and `bgra` has room for the `w` by `h` 32-bit pixels
        // `info` asks GetDIBits for.
        unsafe {
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_u32::<BITMAPINFOHEADER>(),
                    biWidth: w.cast_signed(),
                    biHeight: -h.cast_signed(),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; w as usize * h as usize * 4];
            let dc = CreateCompatibleDC(None);
            let got = GetDIBits(
                dc,
                bitmap,
                0,
                h,
                Some(bgra.as_mut_ptr().cast()),
                &raw mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(dc);
            (got != 0).then_some(bgra)
        }
    }

    /// An icon's pixels: its colors with their alpha, or (an old icon without one) its mask's.
    ///
    /// # Safety
    /// `icon` must be an icon that stays valid for the call.
    unsafe fn icon_pixels(icon: HICON) -> Option<Pixels> {
        // SAFETY: `icon` is a live icon of the caller's; the two bitmaps GetIconInfo makes are deleted before this
        // returns.
        unsafe {
            let mut info = ICONINFO::default();
            GetIconInfo(icon, &raw mut info).ok()?;
            let pixels = (|| {
                let mut bm = BITMAP::default();
                if GetObjectW(
                    HGDIOBJ(info.hbmColor.0),
                    size_u32::<BITMAP>().cast_signed(),
                    Some((&raw mut bm).cast()),
                ) == 0
                {
                    return None;
                }
                let (w, h) = (bm.bmWidth.unsigned_abs(), bm.bmHeight.unsigned_abs());
                if w == 0 || h == 0 || w > 256 || h > 256 {
                    return None;
                }
                let bgra = pixels(info.hbmColor, w, h)?;
                let mask = bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 0)
                    .then(|| pixels(info.hbmMask, w, h))
                    .flatten();
                let mut out = Vec::with_capacity(w as usize * h as usize * 4);
                for (i, p) in bgra.as_chunks::<4>().0.iter().enumerate() {
                    let alpha = match &mask {
                        Some(mask) => {
                            if mask[i * 4] == 0 {
                                255
                            } else {
                                0
                            }
                        }
                        None => p[3],
                    };
                    out.extend([p[0], p[1], p[2], alpha]);
                }
                Some(Pixels {
                    width: w,
                    height: h,
                    bgra: out,
                })
            })();
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
            pixels
        }
    }

    pub fn kinds() -> Vec<NewKind> {
        let mut names = HashSet::new();
        listed()
            .into_iter()
            .filter(|ext| ext.starts_with('.') && !ext.eq_ignore_ascii_case(".txt"))
            .filter_map(|ext| {
                let entry = entry(&ext)?;
                // Two types of one app's (Access's .accdb and .mdb) can share a name: the first is kept.
                names.insert(entry.name.to_lowercase()).then(|| NewKind {
                    icon: icon(&ext),
                    by_app: matches!(entry.how, How::Run(_)),
                    ext,
                    name: entry.name,
                })
            })
            .collect()
    }

    /// Makes the file of the kind with extension `ext` in `folder`.
    ///
    /// # Errors
    ///
    /// When no kind has the extension, `folder` is a read-only archive or the name is invalid, no free name is left,
    /// or the file can't be made.
    pub fn make(folder: &str, ext: &str) -> Result<Option<String>, Error> {
        let entry = entry(ext).ok_or(Error::NoSuchKind)?;
        if crate::archive::is_read_only(folder) {
            return Err(fsx::Error::ReadOnlyArchive.into());
        }
        let name = format!("{}{ext}", entry.item.trim());
        if name.contains(['\\', '/', ':']) {
            return Err(fsx::Error::BadName.into());
        }
        match entry.how {
            How::Empty => Ok(Some(fsx::create_numbered(folder, &name, false)?)),
            How::Copy(template) => written(folder, &name, |file| {
                std::io::copy(&mut std::fs::File::open(&template)?, file).map(|_| ())
            }),
            How::Bytes(bytes) => written(folder, &name, |file| file.write_all(&bytes)),
            How::Run(command) => {
                let path = (1..10_000)
                    .map(|n| Path::new(folder).join(fsx::numbered(&name, false, n)))
                    .find(|p| !p.exists())
                    .ok_or(fsx::Error::NoFreeName)?;
                let path = path.to_string_lossy().into_owned();
                run(&with_path(&command, &path), folder)?;
                // Its app makes it, in its own time.
                let until = Instant::now() + Duration::from_secs(4);
                while Instant::now() < until {
                    if Path::new(&path).exists() {
                        return Ok(Some(path));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Ok(None)
            }
        }
    }

    /// A new file named `name` in `folder` (numbered when that's taken), filled by `fill`: its path. It
    /// goes again if filling it fails.
    ///
    /// # Errors
    ///
    /// When no free name is left or the file can't be made or filled.
    fn written(
        folder: &str,
        name: &str,
        fill: impl Fn(&mut std::fs::File) -> std::io::Result<()>,
    ) -> Result<Option<String>, Error> {
        for n in 1..10_000 {
            let path = Path::new(folder).join(fsx::numbered(name, false, n));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut created) => {
                    let filled = fill(&mut created);
                    drop(created);
                    return match filled {
                        Ok(()) => Ok(Some(path.to_string_lossy().into_owned())),
                        Err(e) => {
                            let _ = std::fs::remove_file(&path);
                            Err(e.into())
                        }
                    };
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(fsx::Error::NoFreeName.into())
    }

    /// Runs a command line as File Explorer would, in `folder`, without waiting for it.
    ///
    /// # Errors
    ///
    /// When the command can't be started.
    fn run(command: &str, folder: &str) -> Result<(), Error> {
        let mut line: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
        let startup = STARTUPINFOW {
            cb: size_u32::<STARTUPINFOW>(),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: `line` is a NUL-terminated buffer of its own, which `CreateProcessW` may write to; the folder is a
        // NUL-terminated `HSTRING`; `startup` has its size set and `process` is a local the call fills; all outlive the
        // call.
        unsafe {
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_UNICODE_ENVIRONMENT,
                None,
                &HSTRING::from(folder),
                &raw const startup,
                &raw mut process,
            )
        }
        .map_err(|e| Error::StartApp(e.into()))?;
        // SAFETY: `CreateProcessW` just gave this caller both handles; each is closed once.
        unsafe {
            let _ = CloseHandle(process.hThread);
            let _ = CloseHandle(process.hProcess);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_menus_and_commands_as_explorer_does() {
        assert_eq!(without_access_key("&Shortcut"), "Shortcut");
        assert_eq!(without_access_key("Fish && &Chips"), "Fish & Chips");
        // SAFETY: sound on Windows, the one system this builds for: it keeps the environment behind its own lock, so a
        // test on another thread may read it meanwhile.
        unsafe { std::env::set_var("GLINT_NEWMENU_TEST", r"C:\Apps") };
        assert_eq!(
            expand_vars(r"%GLINT_NEWMENU_TEST%\app.exe %1 %NOT_SET_HERE%"),
            r"C:\Apps\app.exe %1 %NOT_SET_HERE%"
        );
        assert_eq!(
            with_path(r#""%GLINT_NEWMENU_TEST%\a.exe" --new="%1""#, r"D:\x\New.gdoc"),
            r#""C:\Apps\a.exe" --new="D:\x\New.gdoc""#
        );
        assert_eq!(
            with_path("app.exe /new", r"D:\x\New.db"),
            r#"app.exe /new "D:\x\New.db""#
        );
    }

    #[test]
    #[ignore = "reads this PC's registry"]
    fn lists_this_pcs_kinds() {
        let kinds = crate::shell::in_sta(imp::kinds).unwrap();
        for kind in &kinds {
            println!(
                "{} {} {} icon {}",
                kind.ext,
                kind.name,
                kind.by_app,
                kind.icon.as_ref().map_or(0, |i| i.bgra.len())
            );
        }
        assert!(kinds.iter().all(|k| k.ext.starts_with('.') && !k.name.is_empty()));
    }
}
