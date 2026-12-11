//! A folder handed to Glint, findable among the shell's windows for a while ([#13]).
//!
//! Apps reveal a file with `SHOpenFolderAndSelectItems`, which asks a shell window (`IShellWindows`) showing the folder
//! to select the file. With none, it opens the folder, which starts Glint, and waits for such a window. So after Glint
//! is handed a folder, a hidden stand-in with just enough of a shell window waits among them
//! ([`glint_win::shell_windows`]), and reports each call as a [`Heard`]. An app waits about 20 s for a stand-in that
//! isn't found, and Electron apps make their later shell calls wait behind that one.
//!
//! [#13]: https://github.com/shadijhade/glint/issues/13

use glint_model::paths::{base_name, into_text, join_path, parent_path, same_path};
use glint_win::shell_windows;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a folder handed to Glint can be found among the shell's windows. An app that asked for an item in it
/// finds the stand-in as it joins them: `SHOpenFolderAndSelectItems` looks once it opened the folder and again each
/// time a window joins, for about 20 s. A stand-in that was told its item goes a moment later; the rest is room for
/// an app that opens the folder first and asks for the item after.
pub const HOLD: Duration = Duration::from_secs(5);

/// What the stand-in for a folder heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The item to select in the folder, by its path.
    Selected(String),
    /// The shell brought the folder's window forward: the stand-in is hidden, so Glint's own window should come.
    Activated,
}

/// Puts a stand-in for `folder` among the shell's windows for `hold`, on a thread of its own, and hands what it hears
/// to `heard` there as it hears it (so `heard` mustn't block). It goes a moment after it was told an item. None when
/// the thread couldn't start.
pub fn stand_in(folder: String, hold: Duration, heard: impl Fn(Heard) + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("glint-shell-window".into())
        .spawn(move || {
            let path = PathBuf::from(&folder);
            let name = base_name(&folder).to_owned();
            let tell = move |what| {
                heard(match what {
                    shell_windows::Heard::Selected(item) => Heard::Selected(in_folder(&folder, &into_text(item))),
                    shell_windows::Heard::Activated => Heard::Activated,
                });
            };
            // Without a stand-in, an app looking for the folder waits until it gives up, as it did before Glint had
            // one.
            let _ = shell_windows::stand_in(&path, &name, hold, tell);
        })
        .ok()
}

/// The item's path as Glint spells it: `folder` as Glint has it, and the item's own name, when the item is in it (the
/// shell spells the folder from the disk, which may differ in case); the shell's path otherwise.
fn in_folder(folder: &str, item: &str) -> String {
    if same_path(&parent_path(item), folder) {
        join_path(folder, base_name(item))
    } else {
        item.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_spelled_from_the_folder_as_glint_has_it() {
        assert_eq!(
            in_folder(r"C:\work\Docs", r"C:\Work\docs\Report.md"),
            r"C:\work\Docs\Report.md"
        );
        assert_eq!(
            in_folder(r"\\nas\share\公司相关", r"\\NAS\share\公司相关\文档.txt"),
            r"\\nas\share\公司相关\文档.txt"
        );
        // Not in the folder: as the shell said.
        assert_eq!(in_folder(r"C:\work", r"D:\elsewhere\a.txt"), r"D:\elsewhere\a.txt");
    }
}
