//! Jumping a file dialog to a folder: any app's Open or Save As dialog, put in the folder Glint shows
//! (Ctrl+Alt+G or Ctrl+G with the dialog in front), or in a folder chosen in quick search (summoned over the
//! dialog: Enter on a folder). It's done as you'd do it by hand: the folder typed in the dialog's file
//! name box and Enter pressed, then the name that was there put back.
//!
//! The keys are Glint's only while a file dialog is in front, and the Glint window used last answers them, with its
//! own folder: every Glint (a second window is a second Glint.exe) hears which window comes to the front
//! ([`listen`]) and holds the keys while a file dialog is, when it's its turn ([`Keys`]). Ctrl+G is also Listary's
//! Quick Switch key, which takes the dialog to File Explorer's folder: a Glint holds it only when its window was used
//! after every File Explorer window, and leaves it to Listary otherwise.

use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use windows::Win32::Foundation::HWND;

/// The folder this Glint's window shows, as its page last said.
static FOLDER: Mutex<String> = Mutex::new(String::new());
/// The file dialog that was in front when quick search was summoned (its window handle), or 0.
static DIALOG: AtomicIsize = AtomicIsize::new(0);

/// How often a dialog box in front is looked at again until it shows a file dialog's parts (about 200 ms after it came
/// to the front, here)…
const LOOK_AGAIN_MS: u32 = 100;
/// …and for how many looks: 5 s.
const LOOKS: u32 = 50;

thread_local! {
    /// The keys held: `dialog-hotkey`'s, the thread that holds them and hears which window is in front.
    static HELD: Cell<Keys> = const { Cell::new(Keys::NONE) };
    /// The dialog box in front that doesn't show a file dialog's parts yet, looked at again for a while.
    static LOOKING: Cell<Option<Looking>> = const { Cell::new(None) };
}

/// A dialog box in front that may be a file dialog not laid out yet: it comes to the front before its file name box
/// shows.
struct Looking {
    /// Its window handle.
    dialog: isize,
    /// How many more looks it gets.
    left: u32,
    /// Makes the looks come; they end with it.
    _timer: win::LookAgain,
}

/// A window above the file dialog that has a say in which Glint holds the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Above {
    /// This Glint's window.
    Mine,
    /// Another Glint's window.
    Glint,
    /// A File Explorer window.
    Explorer,
}

/// The keys a Glint holds while a file dialog is in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keys {
    ctrl_alt_g: bool,
    /// Listary's Quick Switch key too.
    ctrl_g: bool,
}

impl Keys {
    const NONE: Self = Self {
        ctrl_alt_g: false,
        ctrl_g: false,
    };

    /// The keys this Glint holds, from the windows above the dialog that have a say, the highest (the one used last)
    /// first: Ctrl+Alt+G when its window is the Glint window used last, or when no Glint window is shown (its own is
    /// in the tray); Ctrl+G when its window was used after every File Explorer window too.
    fn above(windows: impl IntoIterator<Item = Above>) -> Self {
        let mut windows = windows.into_iter().peekable();
        let ctrl_g = windows.peek() == Some(&Above::Mine);
        let last_glint = windows.find(|window| *window != Above::Explorer);
        Self {
            ctrl_alt_g: last_glint != Some(Above::Glint),
            ctrl_g,
        }
    }
}

/// Why a file dialog couldn't be put in a folder.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("That dialog has no file name box")]
    NoNameBox,
    /// The dialog couldn't be sent Enter.
    #[error(transparent)]
    Windows(#[from] windows::core::Error),
}

/// The page tells which folder its tab shows (on every navigation).
pub fn report_folder(path: String) {
    *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = path;
}

/// The folder a dialog goes to, once the page has said one.
fn folder() -> Option<String> {
    let folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner);
    (!folder.is_empty()).then(|| folder.clone())
}

/// This program's file name (`Glint.exe`), which tells another Glint's windows from other GPUI apps'.
fn program() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .unwrap_or_default()
    })
}

mod win {
    use super::{Above, Error, Keys};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EVENT_SYSTEM_FOREGROUND, EnumChildWindows, EnumWindows, GA_PARENT, GetAncestor, GetClassNameW,
        GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, KillTimer, OBJID_WINDOW, PostMessageW,
        SendMessageW, SetForegroundWindow, SetTimer, WINEVENT_OUTOFCONTEXT, WM_GETTEXT, WM_GETTEXTLENGTH, WM_KEYDOWN,
        WM_KEYUP, WM_SETTEXT,
    };
    use windows::core::{BOOL, PWSTR};

    /// GPUI's window class. Every GPUI app's windows have it (Zed's too): the program tells Glint's.
    const GPUI_WINDOW: &str = "Zed::Window";

    /// The keys' ids for `RegisterHotKey`.
    const CTRL_ALT_G: i32 = 7;
    const CTRL_G: i32 = 8;

    fn class(hwnd: HWND) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: the buffer goes as a slice, with its length; a handle whose window is gone makes the call answer 0.
        let len = usize::try_from(unsafe { GetClassNameW(hwnd, &mut buf) }).unwrap_or(0);
        String::from_utf16_lossy(&buf[..len])
    }

    /// The dialog's file name box: an edit field inside a combo box, shown.
    fn name_box(dialog: HWND) -> Option<HWND> {
        struct Found(Option<HWND>);
        /// Called by `EnumChildWindows` for each child of the dialog.
        ///
        /// # Safety
        /// `found` must be the address of a `Found` that is alive and that nothing else uses while this runs.
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
            // SAFETY: this function's contract: `found` is the `Found` that `name_box` lends for the enumeration.
            let found = unsafe { &mut *(found.0 as *mut Found) };
            // SAFETY: the call takes a window handle by value; one whose window is gone answers false.
            if class(hwnd) == "Edit" && unsafe { IsWindowVisible(hwnd) }.as_bool() {
                // SAFETY: the call takes a window handle by value; one whose window is gone answers null.
                let parent = unsafe { GetAncestor(hwnd, GA_PARENT) };
                if matches!(class(parent).as_str(), "ComboBox" | "ComboBoxEx32") {
                    found.0 = Some(hwnd);
                    return false.into();
                }
            }
            true.into()
        }
        let mut found = Found(None);
        // SAFETY: `found` outlives the call, and `each` runs only during it, on this thread: the pointer it gets is the
        // only use of `found` meanwhile.
        unsafe {
            let _ = EnumChildWindows(Some(dialog), Some(each), LPARAM(&raw mut found as isize));
        }
        found.0
    }

    /// Whether `hwnd` is an Open or Save As dialog: a dialog box with a folder view and a file name box.
    pub fn is_file_dialog(hwnd: HWND) -> bool {
        struct Seen(bool);
        /// Called by `EnumChildWindows` for each child of the window.
        ///
        /// # Safety
        /// `seen` must be the address of a `Seen` that is alive and that nothing else uses while this runs.
        unsafe extern "system" fn each(hwnd: HWND, seen: LPARAM) -> BOOL {
            // SAFETY: this function's contract: `seen` is the `Seen` that `is_file_dialog` lends for the enumeration.
            let seen = unsafe { &mut *(seen.0 as *mut Seen) };
            if matches!(class(hwnd).as_str(), "SHELLDLL_DefView" | "DirectUIHWND") {
                seen.0 = true;
                return false.into();
            }
            true.into()
        }
        if hwnd.0.is_null() || class(hwnd) != "#32770" {
            return false;
        }
        let mut seen = Seen(false);
        // SAFETY: `seen` outlives the call, and `each` runs only during it, on this thread: the pointer it gets is the
        // only use of `seen` meanwhile.
        unsafe {
            let _ = EnumChildWindows(Some(hwnd), Some(each), LPARAM(&raw mut seen as isize));
        }
        seen.0 && name_box(hwnd).is_some()
    }

    /// Whether `hwnd` is a dialog box (as an Open or Save As dialog is).
    pub fn is_dialog_box(hwnd: HWND) -> bool {
        !hwnd.0.is_null() && class(hwnd) == "#32770"
    }

    /// The thread's timer for looking at the dialog box in front again: a `WM_TIMER` comes to the thread's queue
    /// every so often while it lives. It isn't Send: only the thread that made it can kill it.
    pub struct LookAgain(usize, std::marker::PhantomData<*const ()>);

    impl LookAgain {
        /// Every `ms`; None when Windows has no timer for it.
        pub fn start(ms: u32) -> Option<Self> {
            // SAFETY: a thread timer (no window, no callback): Windows posts `WM_TIMER` to this thread's queue until
            // it's killed, by `drop`, on this thread.
            let id = unsafe { SetTimer(None, 0, ms, None) };
            (id != 0).then_some(Self(id, std::marker::PhantomData))
        }
    }

    impl Drop for LookAgain {
        fn drop(&mut self) {
            // SAFETY: the timer is this thread's, and is killed once, here.
            unsafe {
                let _ = KillTimer(None, self.0);
            }
        }
    }

    pub fn foreground() -> HWND {
        // SAFETY: the call takes nothing and returns a window handle, or null.
        unsafe { GetForegroundWindow() }
    }

    /// The windows above `dialog` that have a say in which Glint holds the keys, the highest first (`EnumWindows`
    /// goes from the top): the shown ones of a Glint, this one or another, and of File Explorer. It stops at the
    /// first Glint window: the ones below change nothing.
    pub fn above(dialog: HWND, program: &'static str) -> Vec<Above> {
        struct Walk {
            dialog: HWND,
            me: u32,
            program: &'static str,
            found: Vec<Above>,
        }
        /// Called by `EnumWindows` for each top-level window, the highest first.
        ///
        /// # Safety
        /// `walk` must be the address of a `Walk` that is alive and that nothing else uses while this runs.
        unsafe extern "system" fn each(window: HWND, walk: LPARAM) -> BOOL {
            // SAFETY: this function's contract: `walk` is the `Walk` that `above` lends for the enumeration.
            let walk = unsafe { &mut *(walk.0 as *mut Walk) };
            if window == walk.dialog {
                return true.into();
            }
            match kind(window, walk.me, walk.program) {
                Some(found) => {
                    walk.found.push(found);
                    (found == Above::Explorer).into()
                }
                None => true.into(),
            }
        }
        let mut walk = Walk {
            dialog,
            me: std::process::id(),
            program,
            found: Vec::new(),
        };
        // SAFETY: `walk` outlives the call, and `each` runs only during it, on this thread: the pointer it gets is the
        // only use of `walk` meanwhile.
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&raw mut walk as isize));
        }
        walk.found
    }

    /// What `window` is to the keys: a shown window of this Glint, of another (a GPUI window whose program has this
    /// one's name) or of File Explorer; `None` for any other.
    fn kind(window: HWND, me: u32, program: &str) -> Option<Above> {
        // SAFETY: the call takes a window handle by value; one whose window is gone answers false.
        if !unsafe { IsWindowVisible(window) }.as_bool() {
            return None;
        }
        match class(window).as_str() {
            "CabinetWClass" | "ExploreWClass" => Some(Above::Explorer),
            GPUI_WINDOW => {
                let mut owner = 0;
                // SAFETY: the window handle goes by value, and `owner` is a local the call writes.
                unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
                if owner == me {
                    Some(Above::Mine)
                } else {
                    program_name(owner)
                        .filter(|name| name.eq_ignore_ascii_case(program))
                        .map(|_| Above::Glint)
                }
            }
            _ => None,
        }
    }

    /// The file name of process `pid`'s program, when Windows lets it be read.
    pub fn program_name(pid: u32) -> Option<String> {
        let mut path = [0u16; 1024];
        let mut len = u32::try_from(path.len()).unwrap_or(u32::MAX);
        // SAFETY: the process handle is used only between its `OpenProcess` and its `CloseHandle`, both here; `path`
        // is as long as `len` says.
        let read = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut len);
            let _ = CloseHandle(process);
            read
        };
        read.ok()?;
        let path = String::from_utf16_lossy(path.get(..usize::try_from(len).ok()?)?);
        Some(std::path::Path::new(&path).file_name()?.to_string_lossy().into_owned())
    }

    /// Hears which window comes to the front while it lives: Windows calls [`super::follow`] with each, on the thread
    /// that made it, as that thread reads its messages.
    pub struct FrontHook(HWINEVENTHOOK);

    impl FrontHook {
        /// None when Windows doesn't set it up.
        pub fn new() -> Option<Self> {
            // SAFETY: an out-of-context hook loads nothing into other processes: Windows calls `front_changed` on this
            // thread, as it reads its messages, until the hook is let go (on this thread too: the hook isn't Send).
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(front_changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            (!hook.0.is_null()).then_some(Self(hook))
        }
    }

    impl Drop for FrontHook {
        fn drop(&mut self) {
            // SAFETY: the hook was set on this thread (the struct isn't Send), and is let go once, here.
            unsafe {
                let _ = UnhookWinEvent(self.0);
            }
        }
    }

    /// Called by Windows each time another window comes to the front, on the thread that set the hook, as it reads
    /// its messages.
    ///
    /// # Safety
    /// Nothing beyond the call's: it reads `window` and `object`, by value, and nothing else.
    unsafe extern "system" fn front_changed(
        _hook: HWINEVENTHOOK,
        _event: u32,
        window: HWND,
        object: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        if object == OBJID_WINDOW.0 {
            super::follow(window);
        }
    }

    /// Holds the keys `wanted` has and `held` hasn't, and lets go of those `held` has and `wanted` hasn't. What's held
    /// afterwards: a key another app holds can't be had.
    pub fn hold(held: Keys, wanted: Keys) -> Keys {
        Keys {
            ctrl_alt_g: hold_key(CTRL_ALT_G, MOD_CONTROL | MOD_ALT, held.ctrl_alt_g, wanted.ctrl_alt_g),
            ctrl_g: hold_key(CTRL_G, MOD_CONTROL, held.ctrl_g, wanted.ctrl_g),
        }
    }

    /// Holds G with `modifiers` (as `id`), or lets go of it; whether it's held afterwards.
    fn hold_key(id: i32, modifiers: HOT_KEY_MODIFIERS, held: bool, wanted: bool) -> bool {
        // SAFETY: the key is this thread's (no window): held and let go here, on it, and a press posts `WM_HOTKEY` to
        // its own queue.
        unsafe {
            match (held, wanted) {
                (false, true) => RegisterHotKey(None, id, modifiers | MOD_NOREPEAT, u32::from(b'G')).is_ok(),
                (true, false) => {
                    let _ = UnregisterHotKey(None, id);
                    false
                }
                (held, _) => held,
            }
        }
    }

    /// Puts `dialog` in `folder`, then gives its file name box back what it held.
    ///
    /// # Errors
    ///
    /// When the dialog has no file name box, or Windows doesn't take the keystrokes posted to it.
    pub fn jump(dialog: HWND, folder: &str) -> Result<(), Error> {
        let edit = name_box(dialog).ok_or(Error::NoNameBox)?;
        // SAFETY: every text sent ends in a NUL and is alive while its message is handled (`SendMessageW` returns only
        // then; the thread owns `kept`). `kept` is one unit longer than the length asked for and `WM_GETTEXT` is told
        // its size, so it ends in a NUL. The posted messages carry no pointers, and a handle whose window is gone makes
        // a call fail.
        unsafe {
            let len = SendMessageW(edit, WM_GETTEXTLENGTH, None, None)
                .0
                .max(0)
                .cast_unsigned();
            let mut kept = vec![0u16; len + 1];
            SendMessageW(
                edit,
                WM_GETTEXT,
                Some(WPARAM(kept.len())),
                Some(LPARAM(kept.as_mut_ptr() as isize)),
            );
            let path: Vec<u16> = glint_model::paths::nul_terminated(folder);
            let _ = SetForegroundWindow(dialog);
            SendMessageW(edit, WM_SETTEXT, None, Some(LPARAM(path.as_ptr() as isize)));
            PostMessageW(Some(edit), WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(0))?;
            PostMessageW(Some(edit), WM_KEYUP, WPARAM(VK_RETURN.0 as usize), LPARAM(0xC000_0001))?;
            // Once the dialog has moved there, the name typed before (a Save As's) is back.
            let edit_handle = edit.0 as isize;
            crate::named_thread("dialog-name", move || {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let edit = HWND(edit_handle as *mut _);
                SendMessageW(edit, WM_SETTEXT, None, Some(LPARAM(kept.as_ptr() as isize)));
            });
        }
        Ok(())
    }
}

/// Quick search is being summoned: the file dialog in front, if one is, is remembered for it.
pub fn note_dialog() {
    let front = win::foreground();
    DIALOG.store(
        if win::is_file_dialog(front) {
            front.0 as isize
        } else {
            0
        },
        Ordering::SeqCst,
    );
}

/// Whether quick search was summoned over a file dialog (which a folder chosen in it then goes to).
pub fn quick_dialog() -> bool {
    DIALOG.load(Ordering::SeqCst) != 0
}

/// Puts the file dialog quick search was summoned over in `folder`; false when there was none.
///
/// # Errors
///
/// Any error from putting the dialog in `folder`.
pub fn quick_jump(folder: &str) -> Result<bool, Error> {
    let dialog = DIALOG.swap(0, Ordering::SeqCst);
    if dialog == 0 {
        return Ok(false);
    }
    let hwnd = windows::Win32::Foundation::HWND(dialog as *mut _);
    if !win::is_file_dialog(hwnd) {
        return Ok(false);
    }
    win::jump(hwnd, folder)?;
    Ok(true)
}

/// Ctrl+Alt+G and Ctrl+G, on a thread of its own. It hears which window comes to the front and holds the keys while a
/// file dialog is, when it's this Glint's turn ([`Keys`]); a press puts the dialog in the folder this Glint shows.
/// When Windows won't say which window comes to the front, it holds Ctrl+Alt+G all along, and a press without a
/// dialog in front does nothing. Another app may hold a key: then this Glint doesn't have it, and quick search still
/// jumps dialogs.
pub fn listen() {
    crate::named_thread("dialog-hotkey", || {
        use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY, WM_TIMER};
        let hook = win::FrontHook::new();
        match hook {
            Some(_) => follow(win::foreground()),
            None => HELD.with(|held| {
                let wanted = Keys {
                    ctrl_alt_g: true,
                    ctrl_g: false,
                };
                held.set(win::hold(held.get(), wanted));
            }),
        }
        let mut message = MSG::default();
        // SAFETY: the keys and the hook are this thread's, whose own queue the loop reads (the hook's calls come while
        // it does); `message` is a local the call fills.
        while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
            match message.message {
                WM_HOTKEY => pressed(hook.is_some()),
                WM_TIMER => follow(win::foreground()),
                _ => {}
            }
        }
    });
}

/// Another window came to the front, or the one in front is looked at again: the keys are held while a file dialog
/// is, when it's this Glint's turn and its page has said a folder, and let go of otherwise. A dialog box comes to the
/// front before it's laid out: one that doesn't show a file dialog's parts yet is looked at again for a while.
fn follow(front: HWND) {
    let dialog = win::is_file_dialog(front);
    let wanted = if dialog && folder().is_some() {
        Keys::above(win::above(front, program()))
    } else {
        Keys::NONE
    };
    HELD.with(|held| held.set(win::hold(held.get(), wanted)));
    LOOKING.with(|looking| {
        let was = looking.take();
        if dialog || !win::is_dialog_box(front) {
            return;
        }
        let handle = front.0 as isize;
        looking.set(match was {
            Some(same) if same.dialog == handle => same.left.checked_sub(1).map(|left| Looking { left, ..same }),
            _ => win::LookAgain::start(LOOK_AGAIN_MS).map(|timer| Looking {
                dialog: handle,
                left: LOOKS,
                _timer: timer,
            }),
        });
    });
}

/// A key was pressed: the file dialog in front goes to the folder this Glint shows. When there's none in front (it
/// went before this thread heard), the keys are let go of now, as hearing it would.
fn pressed(following: bool) {
    let front = win::foreground();
    match folder() {
        Some(folder) if win::is_file_dialog(front) => {
            // Off this thread: a dialog whose app hangs mustn't keep the keys held after it has gone.
            let dialog = front.0 as isize;
            crate::named_thread("dialog-jump", move || {
                let _ = win::jump(HWND(dialog as *mut _), &folder);
            });
        }
        _ if following => follow(front),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::Above::{Explorer, Glint, Mine};
    use super::{Above, Keys};

    /// Ctrl+Alt+G's and Ctrl+G's answers for the windows above the dialog, the highest first.
    fn keys(windows: &[Above]) -> (bool, bool) {
        let keys = Keys::above(windows.iter().copied());
        (keys.ctrl_alt_g, keys.ctrl_g)
    }

    #[test]
    fn the_glint_used_after_file_explorer_holds_both_keys() {
        assert_eq!(keys(&[Mine]), (true, true));
        assert_eq!(keys(&[Mine, Explorer, Glint]), (true, true));
    }

    #[test]
    fn ctrl_g_is_left_to_listary_when_file_explorer_was_used_after_glint() {
        assert_eq!(keys(&[Explorer, Mine]), (true, false));
        assert_eq!(keys(&[Explorer, Explorer, Mine]), (true, false));
    }

    #[test]
    fn another_glint_used_later_answers_instead() {
        assert_eq!(keys(&[Glint, Mine]), (false, false));
        assert_eq!(keys(&[Explorer, Glint, Mine]), (false, false));
    }

    #[test]
    fn a_glint_in_the_tray_holds_ctrl_alt_g_alone_while_no_glint_window_is_shown() {
        assert_eq!(keys(&[]), (true, false));
        assert_eq!(keys(&[Explorer]), (true, false));
    }

    #[test]
    fn a_process_program_is_read_by_its_id() {
        let name = super::win::program_name(std::process::id()).expect("this test's own program");
        assert!(
            name.eq_ignore_ascii_case(super::program()),
            "{name} vs {}",
            super::program()
        );
    }
}
