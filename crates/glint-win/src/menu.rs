//! Menus: a popup menu of commands, one that opens beside something while other threads go on, the keys it is given from
//! elsewhere, and whether menus are dark.

use crate::error::{CallError, Named};
use crate::gdi::{Bitmap, Pixels};
use crate::message::Window;
use crate::subclass::{self, Message, Next, Subclass};
use crate::system_information::windows_build;
use crate::text::{until_zero, wide};
use crate::window::{Hwnd, Point, Rect};
use glint_num::size_u32;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VIRTUAL_KEY, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, EndMenu, GetCursorPos, GetMenuItemCount, GetMenuState, GetMenuStringW, HMENU,
    InsertMenuItemW, MENUITEMINFOW, MF_BYPOSITION, MF_SEPARATOR, MF_STRING, MFS_CHECKED, MFS_DISABLED, MFT_SEPARATOR,
    MFT_STRING, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, MSGF_MENU, PostMessageW,
    TPM_BOTTOMALIGN, TPM_LAYOUTRTL, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TPM_VERTICAL,
    TPMPARAMS, TRACK_POPUP_MENU_FLAGS, TrackPopupMenu, TrackPopupMenuEx, WM_CHAR, WM_DRAWITEM, WM_ENTERIDLE,
    WM_INITMENUPOPUP, WM_KEYDOWN, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL, WM_UNINITMENUPOPUP, WindowFromPoint,
};
use windows::core::{HSTRING, Owned, PCSTR, PWSTR, w};

/// The window class of every menu Windows draws.
const CLASS: &str = "#32768";

/// A popup menu, destroyed when dropped.
#[derive(Debug)]
pub struct PopupMenu {
    menu: Owned<HMENU>,
    /// The pictures of what was [inserted](Self::insert), which the menu shows for as long as it is there.
    pictures: Vec<Bitmap>,
    /// The menus inserted with items of their own, which go with this one.
    inner: Vec<HMENU>,
}

/// What [`PopupMenu::insert`] puts in a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A line between items.
    Line,
    /// An item that chooses this command.
    Command(Look, u32),
    /// An item that opens a menu with these in it.
    Menu(Look, Vec<Self>),
}

/// How an item of a menu looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// What it says. The letter after an `&` is underlined, and chooses it.
    pub title: String,
    /// The picture before it, a square.
    pub picture: Option<Pixels>,
    /// Whether it can be chosen. One that can't is dimmed.
    pub enabled: bool,
    /// Whether it has a tick.
    pub checked: bool,
}

impl Look {
    /// An item that says `title` and nothing more.
    #[must_use]
    pub fn plain(title: String) -> Self {
        Self {
            title,
            picture: None,
            enabled: true,
            checked: false,
        }
    }
}

/// Where a menu opens beside something, such as the menu it belongs to. All of it on the screen, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beside {
    /// What the menu keeps clear of. It opens at the end side of this, or at the start side where there is no room.
    pub of: Rect,
    /// The top and the bottom of what it is level with, such as the row it hangs from. Its top goes to the first, or
    /// where it wouldn't fit below, its bottom to the second: the pointer gets to it straight across either way.
    pub level: (i32, i32),
    /// Whether the menu is laid out for a right-to-left language, whose end side is the left.
    pub right_to_left: bool,
}

/// Where [`PopupMenu::track`] shows a menu.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Place {
    /// With a corner at this point of the screen.
    At(Point),
    /// Beside something.
    Beside(Beside),
}

/// What fills a menu's submenus as they open and draws the items a program draws itself: given the window's message, it
/// answers it, or not.
pub(crate) type Filler = Rc<dyn Fn(&Message) -> Option<isize>>;

/// A key for the menu that is open on a thread ([`press`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    /// The arrow up.
    Up,
    /// The arrow down.
    Down,
    /// The arrow to the left.
    Left,
    /// The arrow to the right.
    Right,
    /// Home.
    Home,
    /// End.
    End,
    /// Enter, which chooses the item or opens its submenu.
    Enter,
    /// Escape, which closes the innermost level.
    Escape,
    /// A letter, for the item that has it underlined.
    Letter(char),
}

impl MenuKey {
    /// The key as Windows numbers it. A letter has none here: it goes as what it types.
    fn code(self) -> Option<VIRTUAL_KEY> {
        Some(match self {
            Self::Up => VK_UP,
            Self::Down => VK_DOWN,
            Self::Left => VK_LEFT,
            Self::Right => VK_RIGHT,
            Self::Home => VK_HOME,
            Self::End => VK_END,
            Self::Enter => VK_RETURN,
            Self::Escape => VK_ESCAPE,
            Self::Letter(_) => return None,
        })
    }
}

/// The menu open on a thread.
struct Open {
    /// The window that gets the menu's messages.
    owner: Hwnd,
    filler: Option<Filler>,
    /// Told where the menu is, once it is on the screen.
    shown: Option<Box<dyn FnOnce(Rect)>>,
    /// How many of its levels are open: one for the menu alone.
    levels: usize,
    right_to_left: bool,
}

thread_local! {
    /// The menu open on this thread.
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

impl PopupMenu {
    /// An empty menu.
    ///
    /// # Errors
    ///
    /// When Windows won't make the menu.
    pub fn new() -> Result<Self, CallError> {
        // SAFETY: no arguments.
        let menu = unsafe { CreatePopupMenu() }.named("CreatePopupMenu")?;
        Ok(Self {
            // SAFETY: a menu just made, which nothing else owns or destroys.
            menu: unsafe { Owned::new(menu) },
            pictures: Vec::new(),
            inner: Vec::new(),
        })
    }

    /// The menu as windows-rs takes it.
    pub(crate) fn handle(&self) -> HMENU {
        *self.menu
    }

    /// Adds an item that says `text` and chooses `command`. Command 0 is taken: it is what [`choose`](Self::choose)
    /// sees when nothing is chosen.
    ///
    /// # Errors
    ///
    /// When Windows won't add the item.
    pub fn append(&mut self, command: usize, text: &str) -> Result<(), CallError> {
        // SAFETY: a menu this owns, and text that lives until the call returns.
        unsafe { AppendMenuW(self.handle(), MF_STRING, command, &HSTRING::from(text)) }.named("AppendMenuW")
    }

    /// Puts `entry` before the item at `place`, counted from zero, or at the end when there is none. A picture that
    /// can't be shown is left out.
    ///
    /// # Errors
    ///
    /// When Windows won't add the item, or can't make a menu in it.
    pub fn insert(&mut self, place: u32, entry: &Entry) -> Result<(), CallError> {
        let mut info = MENUITEMINFOW {
            cbSize: size_u32::<MENUITEMINFOW>(),
            fMask: MIIM_FTYPE,
            fType: MFT_SEPARATOR,
            ..Default::default()
        };
        let mut inner = None;
        let look = match entry {
            Entry::Line => None,
            Entry::Command(look, command) => {
                info.fMask |= MIIM_ID;
                info.wID = *command;
                Some(look)
            }
            Entry::Menu(look, entries) => {
                let mut menu = Self::new()?;
                for (place, entry) in (0..).zip(entries) {
                    menu.insert(place, entry)?;
                }
                info.fMask |= MIIM_SUBMENU;
                info.hSubMenu = menu.handle();
                inner = Some(menu);
                Some(look)
            }
        };
        let mut title = wide(look.map(|look| look.title.as_str()).unwrap_or_default());
        let picture = look.and_then(|look| Bitmap::weighed(look.picture.as_ref()?));
        if let Some(look) = look {
            info.fMask |= MIIM_STRING | MIIM_STATE;
            info.fType = MFT_STRING;
            info.dwTypeData = PWSTR(title.as_mut_ptr());
            if !look.enabled {
                info.fState |= MFS_DISABLED;
            }
            if look.checked {
                info.fState |= MFS_CHECKED;
            }
        }
        if let Some(picture) = &picture {
            info.fMask |= MIIM_BITMAP;
            info.hbmpItem = picture.get();
        }
        // SAFETY: a menu this owns, and a record of its size whose text, picture and menu outlive the call. Windows
        // copies the text, and the picture is kept below for as long as the menu.
        unsafe { InsertMenuItemW(self.handle(), place, true, &raw const info) }.named("InsertMenuItemW")?;
        self.pictures.extend(picture);
        if let Some(Self { menu, pictures, inner }) = inner {
            // From here on Windows destroys it with the menu it is in.
            self.inner.push(Owned::into_raw(menu));
            self.pictures.extend(pictures);
            self.inner.extend(inner);
        }
        Ok(())
    }

    /// The menus that were [inserted](Self::insert).
    pub(crate) fn inner(&self) -> &[HMENU] {
        &self.inner
    }

    /// Where the menu's first line is, or its end when it has none.
    pub(crate) fn first_line(&self) -> u32 {
        let count = self.count();
        (0..count).find(|&item| self.is_line(item)).unwrap_or(count)
    }

    /// Whether one of the menu's own items says `title`, whichever letter chooses either.
    pub(crate) fn says(&self, title: &str) -> bool {
        let title = without_letter(title);
        (0..self.count()).any(|item| without_letter(&self.title(item)) == title)
    }

    /// How many items the menu has, its lines included.
    fn count(&self) -> u32 {
        // SAFETY: a menu this owns.
        u32::try_from(unsafe { GetMenuItemCount(Some(self.handle())) }).unwrap_or(0)
    }

    /// Whether the item at `place` is a line.
    fn is_line(&self, place: u32) -> bool {
        // SAFETY: a menu this owns, and the number of one of its items. One that is gone gives all the flags.
        let state = unsafe { GetMenuState(self.handle(), place, MF_BYPOSITION) };
        state != u32::MAX && state & MF_SEPARATOR.0 != 0
    }

    /// What the item at `place` says, cut at 255 units. Empty for a line, or an item that its program draws.
    #[expect(clippy::disallowed_methods, reason = "what an item says is text")]
    fn title(&self, place: u32) -> String {
        let mut title = [0u16; 256];
        // SAFETY: a menu this owns, and a buffer whose length the call is told by the slice.
        unsafe { GetMenuStringW(self.handle(), place, Some(&mut title), MF_BYPOSITION) };
        String::from_utf16_lossy(until_zero(&title))
    }

    /// Shows the menu at `at`, or at the pointer for `None`, and waits for a choice: the command chosen, or `None`
    /// when the menu was closed without one. `right_to_left` lays it out for a right-to-left language.
    ///
    /// The menu belongs to `owner`, which comes to the front first, as only then does a click elsewhere close the
    /// menu. Afterwards `owner` is posted a message that does nothing, which lets the menu close the next time it is
    /// shown. Windows documents both steps for the menu of a tray icon.
    #[must_use]
    pub fn choose(&self, owner: &Window, at: Option<Point>, right_to_left: bool) -> Option<usize> {
        let at = at.unwrap_or_else(pointer);
        owner.handle().bring_to_front();
        let owner = owner.handle().get();
        let mut flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
        if right_to_left {
            flags |= TPM_LAYOUTRTL;
        }
        follow_theme();
        // SAFETY: a menu this owns and a window of this thread, as a `Window` isn't `Send`; no rectangle to avoid.
        let chosen = unsafe { TrackPopupMenu(self.handle(), flags, at.x, at.y, None, owner, None) };
        // SAFETY: `WM_NULL` carries nothing and does nothing. A refused post only leaves the next menu as it was.
        let _ = unsafe { PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) };
        usize::try_from(chosen.0).ok().filter(|&command| command != 0)
    }

    /// Shows the menu at `place` for `owner`, a window of the calling thread, and waits for a choice: the command chosen,
    /// or `None` when it closed without one.
    ///
    /// `owner` isn't brought to the front. When another window of this process is there, that one keeps the keyboard, its
    /// own clicks and its own pointer moves while the menu is up, and nothing it gets closes the menu: [`end`] does, and
    /// [`press`] gives it keys, both called on this thread by what `owner` is posted meanwhile.
    ///
    /// `shown` is told where the menu is, once it is on the screen. `filler` answers for the program whose menu it is.
    #[must_use]
    pub(crate) fn track(
        &self,
        owner: Hwnd,
        place: Place,
        filler: Option<Filler>,
        shown: Option<Box<dyn FnOnce(Rect)>>,
    ) -> Option<u32> {
        let mut flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let (at, right_to_left, clear) = match place {
            Place::At(at) => (at, false, None),
            Place::Beside(Beside {
                of,
                level: (top, bottom),
                right_to_left,
            }) => {
                // The menu keeps its height on the screen, and goes to the other side of `of` where this one has no room.
                flags |= TPM_VERTICAL;
                if right_to_left {
                    flags |= TPM_RIGHTALIGN | TPM_LAYOUTRTL;
                }
                let x = if right_to_left { of.left } else { of.right };
                // Windows itself would put the bottom where the top was to go, and so above what it is level with.
                let below = owner.monitor_work_area().is_ok_and(|area| {
                    i64::from(area.bottom) - i64::from(top) >= i64::from(self.height_at_most(owner.dpi()))
                });
                let top = if below {
                    top
                } else {
                    flags |= TPM_BOTTOMALIGN;
                    bottom
                };
                let clear = TPMPARAMS {
                    cbSize: size_u32::<TPMPARAMS>(),
                    rcExclude: of.into(),
                };
                (Point { x, y: top }, right_to_left, Some(clear))
            }
        };
        OPEN.set(Some(Open {
            owner,
            filler,
            shown,
            levels: 0,
            right_to_left,
        }));
        follow_theme();
        // Without the subclass the menu still works, less what fills itself in and the keys from elsewhere.
        let _ = subclass::add::<Follow>(owner);
        let chosen = self.shown_for(owner, flags, at, clear.as_ref());
        subclass::remove::<Follow>(owner);
        OPEN.set(None);
        (chosen != 0).then_some(chosen)
    }

    /// How tall the menu is at `dpi` at the very most: Windows tells the true height only once it is up. Its items are 22
    /// pixels tall at 96 dots per inch, a little more with a picture, and its lines 9.
    fn height_at_most(&self, dpi: u32) -> u32 {
        const ITEM: u32 = 26;
        const LINE: u32 = 11;
        let count = self.count();
        let lines = (0..count).filter(|&item| self.is_line(item)).count();
        let lines = u32::try_from(lines).unwrap_or(0);
        ((count - lines) * ITEM + lines * LINE) * dpi.max(96) / 96
    }

    /// The command chosen while the menu is up, or 0.
    fn shown_for(&self, owner: Hwnd, flags: TRACK_POPUP_MENU_FLAGS, at: Point, clear: Option<&TPMPARAMS>) -> u32 {
        let clear = clear.map(std::ptr::from_ref);
        // SAFETY: a menu this owns, a window handle that Windows checks, and no rectangle to keep clear of or one that
        // lives until the call returns, with its size in it.
        unsafe { TrackPopupMenuEx(self.handle(), flags.0, at.x, at.y, owner.get(), clear) }
            .0
            .cast_unsigned()
    }
}

/// What an item says as it is read, to compare: in lower case, without the `&` before the letter that chooses it, the
/// "(&O)" that a language without Latin letters has for it, and the keys after a tab.
fn without_letter(title: &str) -> String {
    let said = title.split('\t').next().unwrap_or_default().trim();
    let said = match said.rsplit_once("(&") {
        Some((before, letter)) if letter.chars().count() == 2 && letter.ends_with(')') => before.trim_end(),
        _ => said,
    };
    let mut plain = String::with_capacity(said.len());
    let mut letters = said.chars();
    while let Some(letter) = letters.next() {
        // Two of them are one that is shown.
        plain.extend(if letter == '&' { letters.next() } else { Some(letter) });
    }
    plain.to_lowercase()
}

/// Closes the menu that is open on the calling thread, and the submenus of it: what waits for a choice gets none. Nothing
/// happens when there is no menu.
pub fn end() {
    // SAFETY: no arguments. It fails when no menu is open, and then there is nothing to close.
    let _ = unsafe { EndMenu() };
}

/// Gives the menu open beside something on the calling thread `key`, as if it had been pressed there, for a menu whose
/// thread isn't the one that gets the keyboard. The arrow that leads back closes the menu where it would do nothing, in
/// the menu itself: it goes back to what the menu is beside.
pub fn press(key: MenuKey) {
    let open = OPEN.with_borrow(|open| open.as_ref().map(|open| (open.owner, open.levels, open.right_to_left)));
    let Some((owner, levels, right_to_left)) = open else {
        return;
    };
    let back = if right_to_left { MenuKey::Right } else { MenuKey::Left };
    if key == back && levels <= 1 {
        end();
        return;
    }
    match (key.code(), key) {
        (Some(code), _) => post_key(owner, WM_KEYDOWN, usize::from(code.0)),
        (None, MenuKey::Letter(letter)) => {
            for unit in letter.encode_utf16(&mut [0; 2]) {
                post_key(owner, WM_CHAR, usize::from(*unit));
            }
        }
        (None, _) => {}
    }
}

/// Posts a key's message to `owner`, whose menu takes it from the thread's queue.
fn post_key(owner: Hwnd, message: u32, key: usize) {
    // SAFETY: numbers only, and Windows checks the handle. LPARAM says that the key was pressed once. A key that can't
    // be posted is one the menu doesn't get.
    let _ = unsafe { PostMessageW(Some(owner.get()), message, WPARAM(key), LPARAM(1)) };
}

/// Whether the pointer is on a menu that Windows draws for this process.
#[must_use]
pub fn has_pointer() -> bool {
    // SAFETY: a point only.
    let under = Hwnd::from(unsafe { WindowFromPoint(pointer().into()) });
    under.process_id() == std::process::id() && under.class_name() == CLASS
}

/// Whether the menus that Windows draws for this process are to be dark. Process-wide, as the setting is for Windows.
static DARK: AtomicBool = AtomicBool::new(false);

/// Has the menus that Windows draws for this process be dark or light from now on, as the app is.
pub fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

/// Has Windows draw the menu that is about to be shown as [`set_dark`] said.
///
/// Windows documents no way to ask. This is the one its own programs use, looked up when it is first needed, and a
/// Windows without it goes on drawing its menus as it did.
fn follow_theme() {
    /// The first Windows whose function takes a mode: 10 1903.
    const WITH_MODES: u32 = 18362;

    /// Sets whether the process's menus are dark, and returns what was set before.
    type SetMode = unsafe extern "system" fn(i32) -> i32;
    /// Has the menus drawn from now on be as they were set.
    type Refresh = unsafe extern "system" fn();

    /// The two functions, which uxtheme.dll gives by number only.
    fn functions() -> Option<(SetMode, Refresh)> {
        const SET_MODE: usize = 135;
        const REFRESH: usize = 136;
        // SAFETY: a literal for a name, and only Windows' own folder is searched. The module is never let go.
        let module = unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
        // SAFETY: a live module, and numbers where the call takes a name or a number.
        let set = unsafe { GetProcAddress(module, PCSTR(SET_MODE as *const u8)) }?;
        // SAFETY: as above.
        let refresh = unsafe { GetProcAddress(module, PCSTR(REFRESH as *const u8)) }?;
        // SAFETY: from Windows 10 1809 on, which is the oldest Glint runs on, the functions with these numbers have
        // these signatures: the first takes a number of 32 bits and gives one back, the second takes nothing.
        Some(unsafe {
            (
                std::mem::transmute::<unsafe extern "system" fn() -> isize, SetMode>(set),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Refresh>(refresh),
            )
        })
    }
    // Process-wide, as the setting is.
    static FUNCTIONS: OnceLock<Option<(SetMode, Refresh)>> = OnceLock::new();

    let Some((set, refresh)) = FUNCTIONS.get_or_init(functions) else {
        return;
    };
    // Windows 10 1809 takes whether dark menus are allowed, and later ones a mode: dark whatever Windows is set to, or
    // light.
    let dark = DARK.load(Ordering::Relaxed);
    let mode = match (windows_build().is_ok_and(|build| build >= WITH_MODES), dark) {
        (true, true) => 2,
        (true, false) => 3,
        (false, dark) => i32::from(dark),
    };
    // SAFETY: the functions as `functions` found them, given a number.
    unsafe {
        set(mode);
        refresh();
    }
}

/// Where the pointer is on the screen, or the screen's corner when Windows won't say.
fn pointer() -> Point {
    let mut at = POINT::default();
    // SAFETY: a local the call writes. When it fails, `at` stays at the corner.
    let _ = unsafe { GetCursorPos(&raw mut at) };
    at.into()
}

/// The subclass on the window that a menu is open for: it counts the menu's levels, says where the menu is, and hands its
/// program the messages for what that fills in and draws.
struct Follow;

impl Subclass for Follow {
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        let levels = |change: fn(usize) -> usize| {
            OPEN.with_borrow_mut(|open| {
                if let Some(open) = open {
                    open.levels = change(open.levels);
                }
            });
        };
        match message.id() {
            WM_INITMENUPOPUP => levels(|levels| levels + 1),
            WM_UNINITMENUPOPUP => levels(|levels| levels.saturating_sub(1)),
            WM_ENTERIDLE if u32::try_from(message.wparam()) == Ok(MSGF_MENU) => {
                // Sent once the menu has nothing left to do, so first when it has just come up. LPARAM is its window.
                let shown = OPEN.with_borrow_mut(|open| open.as_mut()?.shown.take());
                if let Some(shown) = shown
                    && let Ok(rect) = Hwnd::from_raw(message.lparam()).rect()
                {
                    shown(rect);
                }
            }
            _ => {}
        }
        if matches!(
            message.id(),
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
        ) {
            // Asked with nothing borrowed: what a program does for a submenu may come back here.
            let filler = OPEN.with_borrow(|open| open.as_ref()?.filler.clone());
            if let Some(answer) = filler.and_then(|filler| filler(message)) {
                return answer;
            }
        }
        next.pass()
    }

    fn destroyed(_: Hwnd) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{AppMessage, Procedure};
    use std::cell::Cell;
    use std::collections::VecDeque;
    use windows::Win32::UI::WindowsAndMessaging::GetMenuItemID;

    #[test]
    fn a_menu_takes_its_items_without_being_shown() {
        let mut menu = PopupMenu::new().expect("a menu");
        assert_eq!(menu.count(), 0);
        menu.append(1, "Open Glint").expect("an item");
        menu.append(2, "\u{0627}\u{0641}\u{062A}\u{062D}")
            .expect("an item in Arabic");
        assert_eq!(menu.count(), 2);
    }

    /// What the menu at `handle` has, as [`Entry`] puts it in: a line, or what an item says with its command.
    fn items(handle: HMENU) -> Vec<(String, u32)> {
        // Not this one's to destroy.
        let menu = std::mem::ManuallyDrop::new(PopupMenu {
            // SAFETY: a menu that is there, and never dropped here.
            menu: unsafe { Owned::new(handle) },
            pictures: Vec::new(),
            inner: Vec::new(),
        });
        let place = |place: u32| i32::try_from(place).expect("a small number");
        (0..menu.count())
            // SAFETY: a menu that is there, and the number of one of its items.
            .map(|item| (menu.title(item), unsafe { GetMenuItemID(handle, place(item)) }))
            .collect()
    }

    #[test]
    fn what_is_put_in_a_menu_is_where_it_was_asked_with_its_picture_and_its_own_menu() {
        let mut menu = PopupMenu::new().expect("a menu");
        for (command, name) in [(1, "Open"), (2, "Properties")] {
            menu.append(command, name).expect("an item");
        }
        assert_eq!(menu.first_line(), 2, "its end, without a line");
        menu.insert(1, &Entry::Line).expect("a line");
        assert_eq!(menu.first_line(), 1);
        let picture = Pixels {
            width: 16,
            height: 16,
            bgra: vec![200; 16 * 16 * 4],
        };
        let scan = Look {
            picture: Some(picture),
            ..Look::plain("&Scan".into())
        };
        let ticked = Look {
            checked: true,
            enabled: false,
            ..Look::plain("Ticked".into())
        };
        let entries = vec![
            Entry::Command(scan.clone(), 40),
            Entry::Line,
            Entry::Command(ticked, 41),
        ];
        menu.insert(1, &Entry::Menu(Look::plain("Antivirus".into()), entries))
            .expect("a menu");
        menu.insert(1, &Entry::Command(scan, 42)).expect("an item");
        assert_eq!(menu.pictures.len(), 2);

        let no_command = u32::MAX;
        assert_eq!(
            items(menu.handle()),
            [
                ("Open".into(), 1),
                ("&Scan".into(), 42),
                ("Antivirus".into(), no_command),
                (String::new(), 0),
                ("Properties".into(), 2)
            ]
        );
        let &[inner] = menu.inner() else {
            panic!("one menu: {:?}", menu.inner());
        };
        assert_eq!(
            items(inner),
            [("&Scan".into(), 40), (String::new(), 0), ("Ticked".into(), 41)]
        );
        // SAFETY: a menu that is there, and the number of one of its items.
        let state = unsafe { GetMenuState(inner, 2, MF_BYPOSITION) };
        assert_eq!(state, MFS_CHECKED.0 | MFS_DISABLED.0);
    }

    #[test]
    fn an_item_is_known_by_what_it_says_whichever_letter_chooses_it() {
        let mut menu = PopupMenu::new().expect("a menu");
        let titles = [
            "Open w&ith Code",
            "Cut && Paste\tCtrl+X",
            "用 Code 打开(&I)",
            "Copy (2)",
        ];
        for (command, title) in (1..).zip(titles) {
            menu.append(command, title).expect("an item");
        }
        for said in [
            "Open with Code",
            "&open with code",
            "Cut && P&aste",
            "用 Code 打开",
            "Copy (2)",
        ] {
            assert!(menu.says(said), "{said}");
        }
        for other in ["Open with", "Cut Paste", "Copy", ""] {
            assert!(!menu.says(other), "{other}");
        }
    }

    /// Posted to the menu's window to have its thread do something to the menu that is up.
    const DO: AppMessage = AppMessage::app(1);

    /// Something done to a menu that is up.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Press(MenuKey),
        End,
    }
    use Step::{End, Press};

    thread_local! {
        /// What is done to the menu once it is up, one for each [`DO`].
        static PLAN: RefCell<VecDeque<Step>> = const { RefCell::new(VecDeque::new()) };
        /// Where the menu said it is.
        static SHOWN: Cell<Option<Rect>> = const { Cell::new(None) };
    }

    /// Does the next thing of the plan for each [`DO`].
    struct Planned;

    impl Procedure for Planned {
        fn handle(_: Hwnd, message: AppMessage, _: usize, _: isize) -> Option<isize> {
            if message != DO {
                return None;
            }
            match PLAN.with_borrow_mut(VecDeque::pop_front) {
                Some(Press(key)) => press(key),
                Some(End) => end(),
                None => {}
            }
            Some(0)
        }
    }

    /// What a menu of three items gives, shown beside a rectangle in the middle of the screen while `plan` is done to it,
    /// and where it was. On a thread and a desktop of its own, so nobody sees it and no pointer is over it.
    fn shown_beside(right_to_left: bool, plan: &[Step]) -> (Option<u32>, Rect) {
        shown_at((OF.top, OF.top + 30), right_to_left, plan)
    }

    /// [`shown_beside`], level with what `level` says.
    fn shown_at(level: (i32, i32), right_to_left: bool, plan: &[Step]) -> (Option<u32>, Rect) {
        let plan = VecDeque::from(plan.to_vec());
        std::thread::spawn(move || {
            crate::desktop::leave_the_screen();
            let owner = Window::hidden::<Planned>("GlintWinTestMenu", "menu").expect("a hidden window");
            let mut menu = PopupMenu::new().expect("a menu");
            for (command, name) in [(1, "One"), (2, "Two"), (3, "Three")] {
                menu.append(command, name).expect("an item");
            }
            let steps = plan.len();
            PLAN.set(plan);
            let poster = owner.poster();
            let shown = move |rect| {
                SHOWN.set(Some(rect));
                for _ in 0..steps {
                    poster.post(DO, 0, 0).expect("the window is there");
                }
            };
            let place = Place::Beside(Beside {
                of: OF,
                level,
                right_to_left,
            });
            let chosen = menu.track(owner.handle(), place, None, Some(Box::new(shown)));
            (chosen, SHOWN.get().expect("the menu said where it is"))
        })
        .join()
        .expect("the menu's thread")
    }

    /// What the menus of the tests are beside.
    const OF: Rect = Rect {
        left: 300,
        top: 200,
        right: 500,
        bottom: 400,
    };

    #[test]
    fn a_menu_opens_beside_what_it_belongs_to_and_the_keys_it_is_given_choose_in_it() {
        let keys = [Press(MenuKey::Down), Press(MenuKey::Down), Press(MenuKey::Enter)];
        let (chosen, at) = shown_beside(false, &keys);
        assert_eq!(chosen, Some(2));
        assert_eq!((at.left, at.top), (OF.right, OF.top));
    }

    #[test]
    fn without_room_below_its_bottom_is_level_with_what_it_belongs_to() {
        let screen = crate::window::monitors().into_iter().next().expect("a monitor");
        let level = (screen.bottom - 60, screen.bottom - 30);
        let (chosen, at) = shown_at(level, false, &[Press(MenuKey::Escape)]);
        assert_eq!(chosen, None);
        assert_eq!((at.left, at.bottom), (OF.right, level.1));
    }

    #[test]
    fn a_letter_chooses_the_item_that_begins_with_it() {
        let (chosen, _) = shown_beside(false, &[Press(MenuKey::Letter('o'))]);
        assert_eq!(chosen, Some(1));
    }

    #[test]
    fn the_arrow_back_escape_and_the_end_each_close_it_with_nothing_chosen() {
        for close in [Press(MenuKey::Left), Press(MenuKey::Escape), End] {
            let (chosen, _) = shown_beside(false, &[Press(MenuKey::Down), close]);
            assert_eq!(chosen, None, "{close:?}");
        }
    }

    #[test]
    fn right_to_left_it_opens_to_the_left_and_the_arrow_to_the_right_is_the_one_back() {
        let keys = [Press(MenuKey::Down), Press(MenuKey::Left), Press(MenuKey::Enter)];
        let (chosen, at) = shown_beside(true, &keys);
        assert_eq!(chosen, Some(1), "the arrow to the left closes nothing");
        assert_eq!((at.right, at.top), (OF.left, OF.top));
        let (chosen, _) = shown_beside(true, &[Press(MenuKey::Down), Press(MenuKey::Right)]);
        assert_eq!(chosen, None);
    }

    #[test]
    fn keys_and_the_end_do_nothing_without_a_menu() {
        press(MenuKey::Down);
        end();
    }

    #[test]
    fn menus_can_be_made_dark_and_light_again() {
        for dark in [true, false] {
            set_dark(dark);
            follow_theme();
        }
    }
}
