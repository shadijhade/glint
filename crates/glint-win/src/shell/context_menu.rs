//! The shell's right-click menu of items, or of the empty space in a folder: showing it, and running its verbs.

use super::open::pointer_to;
use super::{ShellItem, ShellItems};
use crate::error::{CallError, Named};
use crate::menu::{Beside, Entry, Filler, Place, PopupMenu};
use crate::message::Window;
use crate::window::{Hwnd, Point, Rect};
use glint_num::size_u32;
use std::ffi::CStr;
use std::ops::BitOr;
use std::path::Path;
use std::rc::Rc;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::Ole::{IObjectWithSite, IOleWindow};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, BHID_SFViewObject, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_CONTROL_DOWN,
    CMIC_MASK_PTINVOKE, CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu,
    IContextMenu2, IContextMenu3, SEE_MASK_NOASYNC,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNORMAL, WM_INITMENUPOPUP, WM_MENUCHAR};
use windows::core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR};

mod site;
#[cfg(any(test, feature = "test-support"))]
pub mod stage;

/// The command ids the shell may give its items.
const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
/// The first id of the items that aren't the shell's ([`FilledMenu::add`]).
const ADDED: u32 = LAST + 1;
/// Strings in the command info are UTF-16 too (`SEE_MASK_UNICODE`; the crate doesn't name it for menus).
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;

/// The shell's right-click menu of items, or of the empty space in a folder.
#[derive(Clone, Debug)]
pub struct ContextMenu {
    handler: IContextMenu,
    /// The folder that the items or the empty space are in, where what a command starts begins.
    folder: Option<HSTRING>,
}

/// What the shell puts in a menu besides its usual items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuItems(u32);

impl MenuItems {
    /// The usual items only.
    pub const NORMAL: Self = Self(CMF_NORMAL);
    /// Rename, which the shell adds only when the caller can rename items.
    pub const RENAME: Self = Self(CMF_CANRENAME);
    /// The items File Explorer adds while Shift is held, such as Copy as path.
    pub const EXTENDED: Self = Self(CMF_EXTENDEDVERBS);
}

impl BitOr for MenuItems {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// The shell's menu with its items in it, each program's included, ready to be shown as often as it takes.
#[derive(Debug)]
pub struct FilledMenu {
    menu: ContextMenu,
    popup: PopupMenu,
}

/// An item chosen in a [`FilledMenu`], which has to last until the item has run.
#[derive(Clone, Copy, Debug)]
pub struct Chosen {
    offset: usize,
    at: Point,
}

impl Chosen {
    /// The item whose command is `command`, in the menu shown at `at`.
    fn of(command: Option<u32>, at: Point) -> Option<Self> {
        let offset = command?.checked_sub(FIRST)? as usize;
        Some(Self { offset, at })
    }

    /// The command that [`FilledMenu::add`] gave the item. `None` when the item is the shell's.
    #[must_use]
    pub fn added(self) -> Option<u32> {
        u32::try_from(self.offset).ok()?.checked_sub(ADDED - FIRST)
    }
}

impl ContextMenu {
    /// The menu of `items`, as the shell makes it.
    ///
    /// # Errors
    ///
    /// When the shell can't make it.
    pub fn of(items: &ShellItems) -> Result<Self, CallError> {
        // SAFETY: a method of a live array, with no bind context and the id of a handler.
        let handler = unsafe { items.get().BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject) }
            .named("IShellItemArray::BindToHandler")?;
        Ok(Self {
            handler,
            folder: items.folder().cloned(),
        })
    }

    /// The menu of the empty space in `folder`, as the shell makes it: what can be made there, and what programs do with the
    /// folder. What a window of File Explorer adds for itself, such as Sort by and Paste, isn't in it.
    ///
    /// # Errors
    ///
    /// When the shell can't find the folder, or can't make the menu.
    pub fn of_space(folder: &Path) -> Result<Self, CallError> {
        let item = ShellItem::from_path(folder)?;
        // SAFETY: a method of a live item, with no bind context and the id of a handler.
        let handler = unsafe { item.get().BindToHandler(None::<&IBindCtx>, &BHID_SFViewObject) }
            .named("IShellItem::BindToHandler")?;
        Ok(Self {
            handler,
            folder: Some(HSTRING::from(folder)),
        })
    }

    /// The menu as one that opens in `owner`. Some programs add their items only to a menu that is in a window, as
    /// Microsoft Defender does its scan.
    #[must_use]
    pub fn shown_in(self, owner: Hwnd) -> Self {
        if let Ok(menu) = self.handler.cast::<IObjectWithSite>() {
            let site: IOleWindow = site::Site::new(owner).into();
            // SAFETY: a method of a live menu, given a live object, which the menu keeps for itself. A menu that takes
            // none is filled without those items.
            let _ = unsafe { menu.SetSite(&site) };
        }
        self
    }

    /// Runs `verb` as choosing it in the menu does, for `owner`. With `wait` it returns once the verb has done its
    /// work. A verb that shows a window needs a single-threaded apartment.
    ///
    /// # Errors
    ///
    /// When the menu has no such verb, or the verb fails.
    pub fn invoke(&self, owner: Option<Hwnd>, verb: &CStr, wait: bool) -> Result<(), CallError> {
        let popup = PopupMenu::new()?;
        // Some handlers set themselves up only when they fill a menu, even for a verb run by name. A menu they can't
        // fill shows as the verb's failure.
        // SAFETY: a method of the menu, given a live popup menu and numbers.
        let _ = unsafe {
            self.handler
                .QueryContextMenu(popup.handle(), 0, FIRST, LAST, CMF_NORMAL)
        };
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_u32::<CMINVOKECOMMANDINFO>(),
            // CMIC_MASK_NOASYNC, the same bit as SEE_MASK_NOASYNC.
            fMask: if wait { SEE_MASK_NOASYNC } else { 0 },
            hwnd: owner.map(Hwnd::get).unwrap_or_default(),
            lpVerb: PCSTR(verb.as_ptr().cast()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: a method of the menu, given `info`, whose verb is a NUL-terminated string that outlives the call.
        unsafe { self.handler.InvokeCommand(&raw const info) }.named("IContextMenu::InvokeCommand")
    }

    /// The menu with the usual items in it and `items` besides. Every program that adds items to it is loaded and asked
    /// for them here, which can take a second.
    ///
    /// # Errors
    ///
    /// When Windows can't make the menu, or the shell can't fill it.
    pub fn fill(self, items: MenuItems) -> Result<FilledMenu, CallError> {
        let popup = PopupMenu::new()?;
        // SAFETY: a method of the menu, given a live popup menu and numbers.
        unsafe { self.handler.QueryContextMenu(popup.handle(), 0, FIRST, LAST, items.0) }
            .ok()
            .named("IContextMenu::QueryContextMenu")?;
        Ok(FilledMenu { menu: self, popup })
    }
}

impl FilledMenu {
    /// Adds `entries` to the end of the menu's first group, where programs have their items. [`Chosen::added`] gives
    /// back the command of the one that is chosen.
    ///
    /// # Errors
    ///
    /// When Windows won't add one. Those before it stay.
    pub fn add(&mut self, entries: Vec<Entry>) -> Result<(), CallError> {
        let end = self.popup.first_line();
        for (place, entry) in (end..).zip(entries) {
            self.popup.insert(place, &with_id(entry))?;
        }
        Ok(())
    }

    /// Adds `entry` at the very end of the menu, after a line. [`Chosen::added`] gives back its command.
    ///
    /// # Errors
    ///
    /// When Windows won't add it.
    pub fn add_last(&mut self, entry: Entry) -> Result<(), CallError> {
        /// No menu has an item there, which is what puts it at the end.
        const END: u32 = u32::MAX;
        self.popup.insert(END, &Entry::Line)?;
        self.popup.insert(END, &with_id(entry))
    }

    /// Whether one of the menu's own items says `title`, whichever letter chooses either. The items of its submenus don't
    /// count.
    #[must_use]
    pub fn says(&self, title: &str) -> bool {
        self.popup.says(title)
    }

    /// Shows the menu at `at` in `owner`'s client area, and waits for a choice: `None` when the menu closed without
    /// one. While the menu is up, the shell gets `owner`'s messages for the submenus that fill themselves in as they open
    /// (Send to, Open with, apps' own), which works only for a window of this thread.
    #[must_use]
    pub fn choose(&self, owner: Hwnd, at: Point) -> Option<Chosen> {
        // A point that can't be put on the screen is used as it is.
        let at = owner.client_to_screen(at).unwrap_or(at);
        let command = self.popup.track(owner, Place::At(at), Some(self.filler()), None);
        Chosen::of(command, at)
    }

    /// Shows the menu beside something that another thread draws, such as a menu of this process's own, and waits for a
    /// choice, as [`choose`](Self::choose) does. The window in front stays there, with the keyboard:
    /// [`menu::end`](crate::menu::end) and [`menu::press`](crate::menu::press) reach the menu from what `owner` is
    /// posted. `shown` is told where the menu is on the screen, once it is there.
    #[must_use]
    pub fn choose_beside(&self, owner: &Window, beside: Beside, shown: impl FnOnce(Rect) + 'static) -> Option<Chosen> {
        let at = Point {
            x: if beside.right_to_left {
                beside.of.left
            } else {
                beside.of.right
            },
            y: beside.level.0,
        };
        let command = self.popup.track(
            owner.handle(),
            Place::Beside(beside),
            Some(self.filler()),
            Some(Box::new(shown)),
        );
        Chosen::of(command, at)
    }

    /// What has the shell fill in the submenus that are empty until they open, and draw the items with a picture of their
    /// own.
    fn filler(&self) -> Filler {
        let third: Option<IContextMenu3> = self.menu.handler.cast().ok();
        let second: Option<IContextMenu2> = self.menu.handler.cast().ok();
        let added: Vec<isize> = self.popup.inner().iter().map(|menu| menu.0 as isize).collect();
        Rc::new(move |message| {
            // The shell knows nothing of the menus that were added to its own.
            let of = match message.id() {
                WM_INITMENUPOPUP => message.wparam().cast_signed(),
                WM_MENUCHAR => message.lparam(),
                _ => 0,
            };
            if added.contains(&of) {
                return None;
            }
            let (id, wparam, lparam) = (message.id(), WPARAM(message.wparam()), LPARAM(message.lparam()));
            if let Some(menu) = &third {
                let mut result = LRESULT(0);
                // SAFETY: a live menu of this thread, whose popup is up. The message is the one Windows gave the
                // subclass, which is still handling it, and `result` is a local the call writes.
                return unsafe { menu.HandleMenuMsg2(id, wparam, lparam, Some(&raw mut result)) }
                    .ok()
                    .map(|()| result.0);
            }
            let menu = second.as_ref()?;
            // SAFETY: a live menu of this thread, whose popup is up, and the message is the one Windows gave the
            // subclass, which is still handling it.
            unsafe { menu.HandleMenuMsg(id, wparam, lparam) }.ok().map(|()| 0)
        })
    }

    /// The chosen item's verb in lower case, the same in every language ("rename", "delete", "properties"…), when it
    /// has one. What makes a file of a kind has that kind's extension (".txt"). An item that was added has none.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "a verb is a name such as `open`, which is text"
    )]
    pub fn verb(&self, chosen: Chosen) -> Option<String> {
        if chosen.added().is_some() {
            return None;
        }
        let mut name = [0u16; 128];
        // SAFETY: `name` is 128 UTF-16 units long and the call is told so (`GCS_VERBW` counts in those); the `PSTR`
        // cast is the parameter's type.
        unsafe {
            self.menu.handler.GetCommandString(
                chosen.offset,
                GCS_VERBW,
                None,
                PSTR(name.as_mut_ptr().cast::<u8>()),
                u32::try_from(name.len()).unwrap_or(u32::MAX),
            )
        }
        .ok()?;
        let len = name.iter().position(|&c| c == 0)?;
        (len > 0).then(|| String::from_utf16_lossy(&name[..len]).to_ascii_lowercase())
    }

    /// Runs the chosen item, one of the shell's, for `owner` as clicking it does, with Shift and Ctrl down as `shift` and
    /// `control` say.
    ///
    /// # Errors
    ///
    /// When the item fails.
    pub fn run(&self, owner: Hwnd, chosen: Chosen, shift: bool, control: bool) -> Result<(), CallError> {
        let info = self.command(owner, chosen, shift, control);
        // SAFETY: a method of the menu, given `info`, a local whose two verb fields hold the item's offset, as the call
        // reads a small number there, and whose folder is null or a NUL-terminated `HSTRING` that `self` keeps. It is
        // the `EX` form of the structure the call is declared with, which its size and mask say.
        unsafe {
            self.menu
                .handler
                .InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>())
        }
        .named("IContextMenu::InvokeCommand")
    }

    /// What the shell is given to run the chosen item. It points to the folder in `self`.
    fn command(&self, owner: Hwnd, chosen: Chosen, shift: bool, control: bool) -> CMINVOKECOMMANDINFOEX {
        let Chosen { offset, at } = chosen;
        let mut mask = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE;
        if shift {
            mask |= CMIC_MASK_SHIFT_DOWN;
        }
        if control {
            mask |= CMIC_MASK_CONTROL_DOWN;
        }
        // The item by its offset, which the shell reads from the verb's place.
        CMINVOKECOMMANDINFOEX {
            cbSize: size_u32::<CMINVOKECOMMANDINFOEX>(),
            fMask: mask,
            hwnd: owner.get(),
            lpVerb: PCSTR(offset as *const u8),
            lpVerbW: PCWSTR(offset as *const u16),
            lpDirectoryW: pointer_to(self.menu.folder.as_ref()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: at.into(),
            ..Default::default()
        }
    }
}

/// `entry` with its commands as ids that the shell's items don't have.
fn with_id(entry: Entry) -> Entry {
    match entry {
        Entry::Line => Entry::Line,
        Entry::Command(look, command) => Entry::Command(look, ADDED.saturating_add(command)),
        Entry::Menu(look, entries) => Entry::Menu(look, entries.into_iter().map(with_id).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::menu::Look;
    use crate::message::{AppMessage, Procedure};
    use std::path::PathBuf;
    use std::sync::mpsc::channel;

    #[test]
    fn a_command_starts_in_the_folder_its_items_are_in() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let drive = windows.parent().expect("Windows is in a folder of a drive");
        for (item, folder) in [
            (windows.join("explorer.exe"), Some(HSTRING::from(windows.as_os_str()))),
            (drive.to_path_buf(), None),
        ] {
            let items = ShellItems::from_paths(&[item]).expect("the shell finds the item");
            let filled = FilledMenu {
                menu: ContextMenu::of(&items).expect("the item's menu"),
                popup: PopupMenu::new().expect("a menu with nothing in it"),
            };
            let chosen = Chosen {
                offset: 0,
                at: Point { x: 0, y: 0 },
            };
            let info = filled.command(Hwnd::from_raw(0), chosen, false, false);
            assert_eq!(
                info.fMask & CMIC_MASK_UNICODE,
                CMIC_MASK_UNICODE,
                "the folder is UTF-16"
            );
            let given = info.lpDirectoryW;
            // SAFETY: the NUL-terminated text that `filled` keeps, or none, for which nothing is read.
            let given = (!given.is_null()).then(|| unsafe { given.to_hstring() });
            assert_eq!(given, folder);
        }
    }

    #[test]
    fn the_empty_space_of_a_folder_has_a_menu_whose_commands_start_in_it() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let menu = ContextMenu::of_space(&windows).expect("its menu");
        assert_eq!(menu.folder, Some(HSTRING::from(windows.as_os_str())));
        let error = ContextMenu::of_space(&windows.join("no-such-folder-here")).expect_err("nothing is there");
        assert_eq!(error.call(), "SHCreateItemFromParsingName");
    }

    #[test]
    fn what_is_added_goes_with_the_first_group_and_is_told_from_the_shells_items() {
        let items = [("Open", "open"), ("Rename", "rename")].map(|(name, verb)| stage::Item { name, verb });
        let mut filled = stage::menu(&items, channel().0)
            .fill(MenuItems::NORMAL)
            .expect("a menu");
        assert!(filled.says("&Open") && !filled.says("Scan"));
        let entry = |title: &str, command| Entry::Command(Look::plain(title.into()), command);
        let more = Entry::Menu(Look::plain("More".into()), vec![entry("Two", 2)]);
        filled.add(vec![entry("Scan", 0), more]).expect("they are added");
        assert!(filled.says("Scan") && filled.says("more") && !filled.says("Two"));

        let at = Point { x: 0, y: 0 };
        let chosen = |command| Chosen::of(Some(command), at).expect("an item");
        assert_eq!(filled.verb(chosen(FIRST + 1)).as_deref(), Some("rename"));
        assert_eq!(chosen(LAST).added(), None);
        for command in [0, 2] {
            let chosen = chosen(ADDED + command);
            assert_eq!(chosen.added(), Some(command));
            assert_eq!(filled.verb(chosen), None);
        }
        assert!(Chosen::of(None, at).is_none());
    }

    #[test]
    fn the_last_row_comes_after_all_else_behind_a_line() {
        let items = [("Open", "open"), ("Properties", "properties")].map(|(name, verb)| stage::Item { name, verb });
        let mut filled = stage::menu(&items, channel().0)
            .fill(MenuItems::NORMAL)
            .expect("a menu");
        let entry = |title: &str, command| Entry::Command(Look::plain(title.into()), command);
        filled.add_last(entry("More", 7)).expect("it is added");
        assert!(filled.says("More"));
        assert_eq!(filled.popup.first_line(), 2, "behind both of the shell's items");
        // What an app adds goes before that line all the same.
        filled.add(vec![entry("Scan", 0)]).expect("it is added");
        assert_eq!(filled.popup.first_line(), 3);
    }

    #[test]
    fn a_menu_that_opens_in_a_window_says_so_to_the_programs_that_ask() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let items = ShellItems::from_paths(&[windows]).expect("the shell finds Windows' folder");
        let window = Window::hidden::<Nothing>("GlintWinTestSite", "site").expect("a hidden window");
        let menu = ContextMenu::of(&items).expect("its menu").shown_in(window.handle());
        let menu: IObjectWithSite = menu.handler.cast().expect("the shell's menu takes a site");
        // SAFETY: a method of a live menu.
        let site: IOleWindow = unsafe { menu.GetSite() }.expect("the site it was given");
        // SAFETY: a method of a live object.
        assert_eq!(unsafe { site.GetWindow() }.ok(), Some(window.handle().get()));
    }

    /// A window that does nothing.
    struct Nothing;

    impl Procedure for Nothing {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    #[test]
    fn items_combine_into_the_flags_the_shell_reads() {
        assert_eq!((MenuItems::NORMAL | MenuItems::RENAME).0, CMF_CANRENAME);
        assert_eq!(
            (MenuItems::RENAME | MenuItems::EXTENDED).0,
            CMF_CANRENAME | CMF_EXTENDEDVERBS
        );
        assert_eq!(MenuItems::NORMAL | MenuItems::NORMAL, MenuItems::NORMAL);
    }
}
