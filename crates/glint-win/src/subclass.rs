//! Window subclasses, which let safe code see the messages of a window this thread made, such as GPUI's, before or
//! after the window handles them.

use crate::window::Hwnd;
use std::marker::PhantomData;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{WM_NCDESTROY, WM_SETTINGCHANGE};

/// The subclass's id among a window's subclasses. Each [`Subclass`] type has a procedure of its own, which already
/// tells them apart.
const ID: usize = 0;

/// The most UTF-16 units read from the name of a setting area. Windows' own names, such as `ImmersiveColorSet`,
/// are far shorter.
const LONGEST_AREA: usize = 64;

/// What a subclass does with the messages of the windows it is on. A subclass is a type, not a value, and keeps any
/// state it needs in a static or a thread local. A panic in either method ends the process, as it can't unwind through
/// Windows.
pub trait Subclass {
    /// Handles `message` for `window`. [`Next::pass`] hands it on to the window and returns the window's answer, which
    /// the subclass can do before or after its own work. A subclass that answers the message alone returns without
    /// calling it.
    fn message(window: Hwnd, message: &Message, next: Next<'_>) -> isize;

    /// `window` is being destroyed (`WM_NCDESTROY`). The subclass is already off it, and the message goes on to the
    /// window after this returns.
    fn destroyed(window: Hwnd);
}

/// A message to a subclassed window.
///
/// Only the subclass procedure makes one, and a subclass sees it by reference during the call, so what its LPARAM
/// points to is still there while the subclass can read it.
#[derive(Debug)]
pub struct Message {
    id: u32,
    wparam: usize,
    lparam: isize,
}

impl Message {
    /// The message, such as `WM_COMMAND` or a registered one.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The message's WPARAM.
    #[must_use]
    pub fn wparam(&self) -> usize {
        self.wparam
    }

    /// The message's LPARAM, as a number.
    #[must_use]
    pub fn lparam(&self) -> isize {
        self.lparam
    }

    /// For `WM_SETTINGCHANGE`, the name of the area whose settings changed, such as `ImmersiveColorSet`, when the
    /// sender gave one.
    ///
    /// The name is only read from a message whose WPARAM is zero, which is how Windows sends an area's name, and at
    /// most 64 units from memory that is readable in this process. Any process can send the message with any LPARAM,
    /// and for `SPI_SETWORKAREA` it points to a `RECT`, not text.
    #[must_use]
    pub fn setting_area(&self) -> Option<String> {
        if self.id != WM_SETTINGCHANGE || self.wparam != 0 || self.lparam == 0 {
            return None;
        }
        let mut text = Vec::new();
        let mut at = self.lparam.cast_unsigned();
        while text.len() < LONGEST_AREA {
            let take = readable_step(at, LONGEST_AREA - text.len())?;
            for index in 0..take {
                // SAFETY: `readable_step` found the `take` units from `at` in this process's committed, readable,
                // non-guard memory. Another thread of this process could free them in between, which no check can
                // rule out, but the read stays inside the range that was found, and a unit is read with no
                // alignment requirement.
                let unit =
                    unsafe { std::ptr::with_exposed_provenance::<u16>(at + index * size_of::<u16>()).read_unaligned() };
                if unit == 0 {
                    return String::from_utf16(&text).ok();
                }
                text.push(unit);
            }
            at += take * size_of::<u16>();
        }
        None
    }
}

/// How many UTF-16 units to read at `at`, at most `room`. `None` when there is nothing to read: a region's last byte
/// leaves no whole unit, and a step of zero would ask again at the same address forever.
fn readable_step(at: usize, room: usize) -> Option<usize> {
    match readable_units(at)? {
        0 => None,
        units => Some(units.min(room)),
    }
}

/// How many UTF-16 units from the address `at` can be read before the end of their memory region, or `None` when it
/// is not in memory this process can read.
fn readable_units(at: usize) -> Option<usize> {
    let mut info = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `info` is a local of the size passed, which the call fills.
    let written = unsafe {
        VirtualQuery(
            Some(std::ptr::with_exposed_provenance(at)),
            &raw mut info,
            size_of::<MEMORY_BASIC_INFORMATION>(),
        )
    };
    if written == 0 || info.State != MEM_COMMIT {
        return None;
    }
    let protection = info.Protect.0;
    let readable = protection
        & (PAGE_READONLY.0
            | PAGE_READWRITE.0
            | PAGE_WRITECOPY.0
            | PAGE_EXECUTE_READ.0
            | PAGE_EXECUTE_READWRITE.0
            | PAGE_EXECUTE_WRITECOPY.0);
    if readable == 0 || protection & (PAGE_GUARD.0 | PAGE_NOACCESS.0) != 0 {
        return None;
    }
    let base = info.BaseAddress as usize;
    let end = base.checked_add(info.RegionSize)?;
    if at < base || at >= end {
        return None;
    }
    Some((end - at) / size_of::<u16>())
}

/// The window's own handling of a message, for the subclass to hand the message on to, at most once.
#[derive(Debug)]
pub struct Next<'call> {
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    call: PhantomData<&'call ()>,
}

impl Next<'_> {
    /// Hands the message on to the window, and returns the window's answer.
    #[must_use = "the window's answer is the message's result"]
    pub fn pass(self) -> isize {
        // SAFETY: the arguments are the ones Windows gave the subclass procedure, which is still running.
        unsafe { DefSubclassProc(self.window, self.message, self.wparam, self.lparam) }.0
    }
}

/// A subclass wasn't put on a window, which isn't a window of the calling thread, or is gone.
#[derive(Debug, thiserror::Error)]
#[error("SetWindowSubclass refused the window")]
pub struct Refused;

/// Puts subclass `S` on `window`, a window of the calling thread, until the window is destroyed or [`remove`] takes
/// it off. A window that already has it keeps one.
///
/// # Errors
///
/// When the window isn't one of the calling thread's, or is gone.
pub fn add<S: Subclass>(window: Hwnd) -> Result<(), Refused> {
    // Windows forbids subclassing a window across threads. Only its own thread can destroy the window, so it is still
    // this thread's at the call.
    if !window.is_on_this_thread() {
        return Err(Refused);
    }
    // SAFETY: a window of this thread, and `procedure::<S>` has the signature of a subclass procedure and lives as long
    // as the program.
    let added = unsafe { SetWindowSubclass(window.get(), Some(procedure::<S>), ID, 0) };
    if added.as_bool() { Ok(()) } else { Err(Refused) }
}

/// Takes subclass `S` off `window`, a window of the calling thread. Any other window is left as it is.
pub fn remove<S: Subclass>(window: Hwnd) {
    if window.is_on_this_thread() {
        // SAFETY: a window of this thread. Windows looks the subclass up by its procedure and id, and does nothing
        // when the window doesn't have it.
        let _ = unsafe { RemoveWindowSubclass(window.get(), Some(procedure::<S>), ID) };
    }
}

/// The subclass procedure of `S`, which hands each message to it.
///
/// # Safety
///
/// For Windows to call, as the subclass procedure [`add`] puts on a window.
unsafe extern "system" fn procedure<S: Subclass>(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let handle = Hwnd::from(window);
    if message == WM_NCDESTROY {
        // Taken off before the window goes, as the documentation of RemoveWindowSubclass asks.
        remove::<S>(handle);
        S::destroyed(handle);
        // SAFETY: the arguments are the ones Windows gave this procedure.
        return unsafe { DefSubclassProc(window, message, wparam, lparam) };
    }
    let seen = Message {
        id: message,
        wparam: wparam.0,
        lparam: lparam.0,
    };
    let next = Next {
        window,
        message,
        wparam,
        lparam,
        call: PhantomData,
    };
    LRESULT(S::message(handle, &seen, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{AppMessage, Procedure, Window};
    use std::cell::{Cell, RefCell};
    use windows::Win32::UI::WindowsAndMessaging::SPI_SETWORKAREA;

    const ADD: AppMessage = AppMessage::app(1);
    const ANSWERED: AppMessage = AppMessage::app(2);

    thread_local! {
        /// The app messages that reached the window's own procedure, on this thread.
        static WINDOW_HEARD: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        /// How many windows were destroyed with the subclass on them, on this thread.
        static DESTROYED: Cell<usize> = const { Cell::new(0) };
    }

    /// The window's own procedure, which answers with the sum of WPARAM and LPARAM.
    struct Adder;

    impl Procedure for Adder {
        fn handle(_: Hwnd, message: AppMessage, wparam: usize, lparam: isize) -> Option<isize> {
            WINDOW_HEARD.with(|heard| heard.borrow_mut().push(message.id()));
            Some(lparam.wrapping_add_unsigned(wparam))
        }
    }

    /// Doubles the window's answer to `ADD`, and answers `ANSWERED` alone.
    struct Doubler;

    impl Subclass for Doubler {
        fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
            if message.id() == ANSWERED.id() {
                return 7;
            }
            let answer = next.pass();
            if message.id() == ADD.id() { answer * 2 } else { answer }
        }

        fn destroyed(_: Hwnd) {
            DESTROYED.with(|count| count.set(count.get() + 1));
        }
    }

    fn window_heard() -> Vec<u32> {
        WINDOW_HEARD.with(|heard| heard.borrow_mut().drain(..).collect())
    }

    fn window() -> Window {
        Window::hidden::<Adder>("GlintWinTestSubclass", "subclass").expect("a hidden window")
    }

    #[test]
    fn a_subclass_sees_messages_before_the_window_and_can_answer_them_alone() {
        let window = window();
        assert_eq!(window.send(ADD, 20, 1), 21);
        add::<Doubler>(window.handle()).expect("a window of this thread");
        add::<Doubler>(window.handle()).expect("again, which changes nothing");
        assert_eq!(window.send(ADD, 20, 1), 42, "doubled once");
        window_heard();
        assert_eq!(window.send(ANSWERED, 0, 0), 7);
        assert_eq!(window_heard(), Vec::<u32>::new(), "the window never got it");
        remove::<Doubler>(window.handle());
        assert_eq!(window.send(ADD, 20, 1), 21);
    }

    #[test]
    fn the_subclass_comes_off_as_the_window_is_destroyed() {
        let window = window();
        add::<Doubler>(window.handle()).expect("a window of this thread");
        drop(window);
        assert_eq!(DESTROYED.with(Cell::get), 1);
    }

    #[test]
    fn a_window_of_another_thread_is_refused() {
        let window = window();
        let handle = window.handle();
        let added = std::thread::spawn(move || add::<Doubler>(handle).is_ok())
            .join()
            .expect("the other thread");
        assert!(!added);
        assert_eq!(window.send(ADD, 20, 1), 21, "the window is as it was");
    }

    /// A work area change carries a `RECT` in LPARAM, whose eight units can hold no zero, so it must not be read as
    /// text.
    #[test]
    fn a_work_area_change_is_not_read_as_text() {
        // Four edges of 0x00010001: eight units, none of them a zero, then a zero within the buffer.
        let mut rect = [0x0001u16; 16];
        rect[8] = 0;
        let change = Message {
            id: WM_SETTINGCHANGE,
            wparam: usize::try_from(SPI_SETWORKAREA.0).expect("a small number"),
            lparam: rect.as_ptr().expose_provenance().cast_signed(),
        };
        assert_eq!(change.setting_area(), None);
    }

    /// A name can't run on past the longest real one: the read stops at the bound and gives nothing when there is no
    /// zero within it.
    #[test]
    fn a_setting_area_without_an_end_is_not_read_past_the_bound() {
        let mut area = [u16::from(b'x'); 164];
        area[100] = 0;
        let change = Message {
            id: WM_SETTINGCHANGE,
            wparam: 0,
            lparam: area.as_ptr().expose_provenance().cast_signed(),
        };
        assert_eq!(change.setting_area(), None);
    }

    /// Any process can send `WM_SETTINGCHANGE` with any LPARAM, so an address that isn't readable must give nothing
    /// rather than be read.
    #[test]
    fn a_setting_area_at_an_unreadable_address_is_none() {
        let change = Message {
            id: WM_SETTINGCHANGE,
            wparam: 0,
            lparam: 1,
        };
        assert_eq!(change.setting_area(), None);
    }

    /// The end of the readable region holding `at`, from the system's memory map.
    fn region_end(at: usize) -> usize {
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: `info` is a local of the size passed, which the call fills.
        let written = unsafe {
            VirtualQuery(
                Some(std::ptr::with_exposed_provenance(at)),
                &raw mut info,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        assert_ne!(written, 0, "a local is in memory");
        (info.BaseAddress as usize)
            .checked_add(info.RegionSize)
            .expect("a region inside the address space")
    }

    /// A region's last byte leaves no whole unit: that is no answer, not a step of zero that asks again at the same
    /// address forever.
    #[test]
    fn a_region_with_no_whole_unit_left_is_not_read() {
        let area = [0u16; 8];
        let last = region_end(area.as_ptr().expose_provenance()) - 1;
        assert_eq!(readable_step(last, LONGEST_AREA), None);
        assert_eq!(readable_step(last - 1, LONGEST_AREA), Some(1), "the unit before it");
        assert_eq!(readable_step(last - 3, 1), Some(1), "the room caps the step");
    }

    /// A crafted `WM_SETTINGCHANGE` whose LPARAM is a readable region's last byte gives nothing rather than spin.
    #[test]
    fn a_setting_area_at_a_regions_last_byte_is_not_read() {
        let area = [0u16; 8];
        let last = region_end(area.as_ptr().expose_provenance()) - 1;
        let change = Message {
            id: WM_SETTINGCHANGE,
            wparam: 0,
            lparam: last.cast_signed(),
        };
        assert_eq!(change.setting_area(), None);
    }

    #[test]
    fn the_area_of_a_setting_change_is_read() {
        let area: Vec<u16> = "ImmersiveColorSet\0".encode_utf16().collect();
        let address = area.as_ptr().expose_provenance().cast_signed();
        let change = Message {
            id: WM_SETTINGCHANGE,
            wparam: 0,
            lparam: address,
        };
        assert_eq!(change.setting_area().as_deref(), Some("ImmersiveColorSet"));
        let unnamed = Message {
            id: WM_SETTINGCHANGE,
            wparam: 0,
            lparam: 0,
        };
        assert_eq!(unnamed.setting_area(), None);
        let other = Message {
            id: WM_SETTINGCHANGE + 1,
            wparam: 0,
            lparam: address,
        };
        assert_eq!(other.setting_area(), None);
    }
}
