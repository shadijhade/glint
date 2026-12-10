//! The taskbar button's Jump List, with its tasks and categories of links, built whole and then put in place of the
//! old list.

use crate::error::{CallError, Named};
use std::path::Path;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface as _, create_instance};

/// The property a link's text in a Jump List comes from (`PKEY_Title`).
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

/// The longest arguments a link keeps, in UTF-16 units with the NUL (`INFOTIPSIZE`).
const ARGUMENTS: usize = 1024;

/// A link in a Jump List: a program to start with arguments, and how the link looks.
#[derive(Clone, Copy, Debug)]
pub struct Link<'a> {
    /// The program it starts.
    pub program: &'a Path,
    /// The program's command-line arguments.
    pub arguments: &'a str,
    /// The link's text in the list.
    pub title: &'a str,
    /// The link's tooltip.
    pub description: &'a str,
    /// The file whose icon the link shows.
    pub icon: &'a Path,
    /// The icon's index in that file, or its resource id when negative.
    pub icon_index: i32,
}

/// Links for a Jump List's tasks or for one of its categories.
#[derive(Debug)]
pub struct Links {
    collection: IObjectCollection,
    empty: bool,
}

impl Links {
    /// No links yet.
    ///
    /// # Errors
    ///
    /// When COM isn't set up on this thread.
    pub fn new() -> Result<Self, CallError> {
        Ok(Self {
            collection: create_instance(&EnumerableObjectCollection).named("CoCreateInstance")?,
            empty: true,
        })
    }

    /// Adds `link` after the others.
    ///
    /// # Errors
    ///
    /// When the link can't be made, as when one of its texts is too long. The links added before stay.
    pub fn add(&mut self, link: &Link<'_>) -> Result<(), CallError> {
        let shell_link: IShellLinkW = create_instance(&ShellLink).named("CoCreateInstance")?;
        // SAFETY: methods of the link just made, with NUL-terminated strings that outlive each call.
        unsafe {
            shell_link
                .SetPath(&HSTRING::from(link.program.as_os_str()))
                .named("IShellLinkW::SetPath")?;
            shell_link
                .SetArguments(&HSTRING::from(link.arguments))
                .named("IShellLinkW::SetArguments")?;
            shell_link
                .SetDescription(&HSTRING::from(link.description))
                .named("IShellLinkW::SetDescription")?;
            shell_link
                .SetIconLocation(&HSTRING::from(link.icon.as_os_str()), link.icon_index)
                .named("IShellLinkW::SetIconLocation")?;
        }
        let store: IPropertyStore = shell_link.cast().named("QueryInterface")?;
        // SAFETY: methods of the link's property store, with a key and a value that outlive the call.
        unsafe {
            store
                .SetValue(&PKEY_TITLE, &PROPVARIANT::from(link.title))
                .named("IPropertyStore::SetValue")?;
            store.Commit().named("IPropertyStore::Commit")?;
        }
        // SAFETY: a method of the collection, which takes its own reference to the link.
        unsafe { self.collection.AddObject(&shell_link) }.named("IObjectCollection::AddObject")?;
        self.empty = false;
        Ok(())
    }

    /// Whether no link was added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.empty
    }
}

/// A Jump List being built for this process's taskbar button. [`JumpList::commit`] puts it in place of the old one.
#[derive(Debug)]
pub struct JumpList {
    list: ICustomDestinationList,
    slots: u32,
    removed: Vec<String>,
}

impl JumpList {
    /// Starts a list. Windows wants the calling thread in a single-threaded apartment.
    ///
    /// # Errors
    ///
    /// When COM isn't set up on this thread, or Windows won't start a list.
    pub fn begin() -> Result<Self, CallError> {
        let list: ICustomDestinationList = create_instance(&DestinationList).named("CoCreateInstance")?;
        let mut slots = 0;
        // SAFETY: a method of the list just made; `slots` is a local the call writes.
        let removed: IObjectArray =
            unsafe { list.BeginList(&raw mut slots) }.named("ICustomDestinationList::BeginList")?;
        Ok(Self {
            list,
            slots,
            removed: arguments(&removed),
        })
    }

    /// How many links Windows shows in a category, as the user set it.
    #[must_use]
    pub fn slots(&self) -> u32 {
        self.slots
    }

    /// The arguments of the links the user removed from the list. Windows refuses a category that has one of them
    /// again.
    #[must_use]
    pub fn removed(&self) -> &[String] {
        &self.removed
    }

    /// Makes `links` the list's tasks.
    ///
    /// # Errors
    ///
    /// When Windows won't take them.
    pub fn set_tasks(&mut self, links: &Links) -> Result<(), CallError> {
        let array: IObjectArray = links.collection.cast().named("QueryInterface")?;
        // SAFETY: a method of the list, which reads the array during the call.
        unsafe { self.list.AddUserTasks(&array) }.named("ICustomDestinationList::AddUserTasks")
    }

    /// Adds a category called `name`, with `links`.
    ///
    /// # Errors
    ///
    /// When Windows won't take it, as when a link is one the user removed.
    pub fn add_category(&mut self, name: &str, links: &Links) -> Result<(), CallError> {
        let array: IObjectArray = links.collection.cast().named("QueryInterface")?;
        // SAFETY: a method of the list, which reads the name and the array during the call.
        unsafe { self.list.AppendCategory(&HSTRING::from(name), &array) }
            .named("ICustomDestinationList::AppendCategory")
    }

    /// Puts the list in place of the old one.
    ///
    /// # Errors
    ///
    /// When Windows won't save it.
    pub fn commit(self) -> Result<(), CallError> {
        // SAFETY: a method of the list, without arguments.
        unsafe { self.list.CommitList() }.named("ICustomDestinationList::CommitList")
    }
}

/// The arguments of the links in `items`, the ones the user removed.
#[expect(
    clippy::disallowed_methods,
    reason = "a link's arguments are set from text, and compared with text"
)]
fn arguments(items: &IObjectArray) -> Vec<String> {
    // SAFETY: a method of the array, without arguments. An array that can't be counted counts as empty.
    let count = unsafe { items.GetCount() }.unwrap_or(0);
    (0..count)
        // SAFETY: a method of the array, with an index below its count.
        .filter_map(|index| unsafe { items.GetAt::<IShellLinkW>(index) }.ok())
        .filter_map(|link| {
            let mut buffer = [0u16; ARGUMENTS];
            // SAFETY: a method of the link, which writes at most the buffer's length, a NUL included.
            unsafe { link.GetArguments(&mut buffer) }.ok()?;
            let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(ARGUMENTS);
            Some(String::from_utf16_lossy(buffer.get(..length)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    /// A link to `program`: the test's own, which is there on any PC, wherever Windows is installed.
    fn link<'a>(program: &'a Path, arguments: &'a str) -> Link<'a> {
        Link {
            program,
            arguments,
            title: "Title",
            description: "A link",
            icon: program,
            icon_index: 0,
        }
    }

    #[test]
    fn links_are_made_in_memory_and_their_arguments_read_back() {
        let _apartment = Sta::enter().expect("a single-threaded apartment");
        let program = std::env::current_exe().expect("the test's own program");
        let mut links = Links::new().expect("a collection");
        assert!(links.is_empty());
        links.add(&link(&program, "--first")).expect("a link");
        links.add(&link(&program, r#""C:\Folder\\""#)).expect("a link");
        assert!(!links.is_empty());
        let array: IObjectArray = links.collection.cast().expect("an array");
        assert_eq!(arguments(&array), ["--first", r#""C:\Folder\\""#]);
    }
}
