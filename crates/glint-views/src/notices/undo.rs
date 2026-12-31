//! What an Undo step is called in each sentence that names it: the notices once Ctrl+Z has taken it back or couldn't,
//! the slow-work notice while it runs, the Undo command of the menus, the palette and the batch rename dialog, and what
//! Ctrl+Y does again. Each kind of step has a whole sentence of its own in each, so a language words it as its grammar
//! needs.

use crate::explorer::UndoWhat;
use crate::t;
use glint_model::format::{plural, plural_sentence};
use gpui_kit::SharedString;

/// The notice once Ctrl+Z has taken the step back: "Undid the move of 3 items".
#[must_use]
// For translators: said once Undo (Ctrl+Z) has taken back what was done. {n} is a count of items or files, {name} a
// file's or folder's name.
pub fn undid(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => {
            plural_sentence(*n, "Undid the copy of {n} item", "Undid the copy of {n} items", &[]).into()
        }
        UndoWhat::Move(n) => {
            plural_sentence(*n, "Undid the move of {n} item", "Undid the move of {n} items", &[]).into()
        }
        UndoWhat::Sync(n) => {
            plural_sentence(*n, "Undid the sync of {n} item", "Undid the sync of {n} items", &[]).into()
        }
        UndoWhat::Restore(n) => plural_sentence(
            *n,
            "Undid the restore of {n} item",
            "Undid the restore of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Delete(n) => plural_sentence(
            *n,
            "Undid the deletion of {n} item",
            "Undid the deletion of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Rename(name) => t!("Undid the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Undid the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Undid the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Undid the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Undid the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Undid the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Undid the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => plural_sentence(
            *n,
            "Undid the conversion of {n} file to UTF-8",
            "Undid the conversion of {n} files to UTF-8",
            &[],
        )
        .into(),
        UndoWhat::BatchRename(n) => {
            plural_sentence(*n, "Undid the rename of {n} item", "Undid the rename of {n} items", &[]).into()
        }
        UndoWhat::Label(n) => {
            plural_sentence(*n, "Undid the label of {n} item", "Undid the label of {n} items", &[]).into()
        }
        UndoWhat::Tags(n) => {
            plural_sentence(*n, "Undid the tags of {n} item", "Undid the tags of {n} items", &[]).into()
        }
        UndoWhat::Comment(n) => plural_sentence(
            *n,
            "Undid the comment of {n} item",
            "Undid the comment of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Marks(n) => {
            plural_sentence(*n, "Undid the marks of {n} item", "Undid the marks of {n} items", &[]).into()
        }
        // For translators: {name} is a folder's name, which was given another icon.
        UndoWhat::FolderIcon(name) => t!("Undid the icon of “{name}”", name = name),
        UndoWhat::Import(n) => {
            plural_sentence(*n, "Undid the import of {n} item", "Undid the import of {n} items", &[]).into()
        }
        UndoWhat::ImportLabels => t!("Undid the import of labels"),
        // For translators: {name} is a plugin's name here.
        UndoWhat::Plugin { name, count } => SharedString::from(plural_sentence(
            *count,
            "Undid what “{name}” did with {n} item",
            "Undid what “{name}” did with {n} items",
            &[("name", name)],
        )),
    }
}

/// The title of the notice that says why Ctrl+Z couldn't take the step back: "Couldn't undo the move of 3 items".
#[must_use]
#[expect(clippy::too_many_lines, reason = "a sentence for each kind of step")]
// For translators: the title of an error, when Undo (Ctrl+Z) couldn't take back what was done. {n} is a count of
// items or files, {name} a file's or folder's name.
pub fn failed(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => plural_sentence(
            *n,
            "Couldn't undo the copy of {n} item",
            "Couldn't undo the copy of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Move(n) => plural_sentence(
            *n,
            "Couldn't undo the move of {n} item",
            "Couldn't undo the move of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Sync(n) => plural_sentence(
            *n,
            "Couldn't undo the sync of {n} item",
            "Couldn't undo the sync of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Restore(n) => plural_sentence(
            *n,
            "Couldn't undo the restore of {n} item",
            "Couldn't undo the restore of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Delete(n) => plural_sentence(
            *n,
            "Couldn't undo the deletion of {n} item",
            "Couldn't undo the deletion of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Rename(name) => t!("Couldn't undo the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Couldn't undo the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Couldn't undo the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Couldn't undo the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Couldn't undo the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Couldn't undo the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Couldn't undo the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => plural_sentence(
            *n,
            "Couldn't undo the conversion of {n} file to UTF-8",
            "Couldn't undo the conversion of {n} files to UTF-8",
            &[],
        )
        .into(),
        UndoWhat::BatchRename(n) => plural_sentence(
            *n,
            "Couldn't undo the rename of {n} item",
            "Couldn't undo the rename of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Label(n) => plural_sentence(
            *n,
            "Couldn't undo the label of {n} item",
            "Couldn't undo the label of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Tags(n) => plural_sentence(
            *n,
            "Couldn't undo the tags of {n} item",
            "Couldn't undo the tags of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Comment(n) => plural_sentence(
            *n,
            "Couldn't undo the comment of {n} item",
            "Couldn't undo the comment of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Marks(n) => plural_sentence(
            *n,
            "Couldn't undo the marks of {n} item",
            "Couldn't undo the marks of {n} items",
            &[],
        )
        .into(),
        UndoWhat::FolderIcon(name) => t!("Couldn't undo the icon of “{name}”", name = name),
        UndoWhat::Import(n) => plural_sentence(
            *n,
            "Couldn't undo the import of {n} item",
            "Couldn't undo the import of {n} items",
            &[],
        )
        .into(),
        UndoWhat::ImportLabels => t!("Couldn't undo the import of labels"),
        // For translators: {name} is a plugin's name here.
        UndoWhat::Plugin { name, count } => SharedString::from(plural_sentence(
            *count,
            "Couldn't undo what “{name}” did with {n} item",
            "Couldn't undo what “{name}” did with {n} items",
            &[("name", name)],
        )),
    }
}

/// The slow-work notice while Ctrl+Z takes the step back: "Undoing the move of 3 items…".
#[must_use]
#[expect(clippy::too_many_lines, reason = "a sentence for each kind of step")]
// For translators: shown while Undo (Ctrl+Z) takes back what was done, when that takes a while. {n} is a count of
// items or files, {name} a file's or folder's name.
pub fn undoing(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => plural_sentence(
            *n,
            "Undoing the copy of {n} item…",
            "Undoing the copy of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Move(n) => plural_sentence(
            *n,
            "Undoing the move of {n} item…",
            "Undoing the move of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Sync(n) => plural_sentence(
            *n,
            "Undoing the sync of {n} item…",
            "Undoing the sync of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Restore(n) => plural_sentence(
            *n,
            "Undoing the restore of {n} item…",
            "Undoing the restore of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Delete(n) => plural_sentence(
            *n,
            "Undoing the deletion of {n} item…",
            "Undoing the deletion of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Rename(name) => t!("Undoing the rename to “{name}”…", name = name),
        UndoWhat::Paste(name) => t!("Undoing the paste of “{name}”…", name = name),
        UndoWhat::NewFolder(name) => t!("Undoing the new folder “{name}”…", name = name),
        UndoWhat::NewFile(name) => t!("Undoing the new file “{name}”…", name = name),
        UndoWhat::Link(name) => t!("Undoing the link “{name}”…", name = name),
        UndoWhat::Extract(name) => t!("Undoing the extraction of “{name}”…", name = name),
        UndoWhat::Compress(name) => t!("Undoing the compression into “{name}”…", name = name),
        UndoWhat::ConvertToUtf8(n) => plural_sentence(
            *n,
            "Undoing the conversion of {n} file to UTF-8…",
            "Undoing the conversion of {n} files to UTF-8…",
            &[],
        )
        .into(),
        UndoWhat::BatchRename(n) => plural_sentence(
            *n,
            "Undoing the rename of {n} item…",
            "Undoing the rename of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Label(n) => plural_sentence(
            *n,
            "Undoing the label of {n} item…",
            "Undoing the label of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Tags(n) => plural_sentence(
            *n,
            "Undoing the tags of {n} item…",
            "Undoing the tags of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Comment(n) => plural_sentence(
            *n,
            "Undoing the comment of {n} item…",
            "Undoing the comment of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::Marks(n) => plural_sentence(
            *n,
            "Undoing the marks of {n} item…",
            "Undoing the marks of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::FolderIcon(name) => t!("Undoing the icon of “{name}”…", name = name),
        UndoWhat::Import(n) => plural_sentence(
            *n,
            "Undoing the import of {n} item…",
            "Undoing the import of {n} items…",
            &[],
        )
        .into(),
        UndoWhat::ImportLabels => t!("Undoing the import of labels…"),
        // For translators: {name} is a plugin's name here.
        UndoWhat::Plugin { name, count } => SharedString::from(plural_sentence(
            *count,
            "Undoing what “{name}” did with {n} item…",
            "Undoing what “{name}” did with {n} items…",
            &[("name", name)],
        )),
    }
}

/// The Undo command that takes the step back, as the menus, the palette and the batch rename dialog name it: "Undo
/// the move of 3 items".
#[must_use]
// For translators: a command that takes back what was done (Ctrl+Z). {n} is a count of items or files, {name} a
// file's or folder's name.
pub fn command(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => plural_sentence(*n, "Undo the copy of {n} item", "Undo the copy of {n} items", &[]).into(),
        UndoWhat::Move(n) => plural_sentence(*n, "Undo the move of {n} item", "Undo the move of {n} items", &[]).into(),
        UndoWhat::Sync(n) => plural_sentence(*n, "Undo the sync of {n} item", "Undo the sync of {n} items", &[]).into(),
        UndoWhat::Restore(n) => {
            plural_sentence(*n, "Undo the restore of {n} item", "Undo the restore of {n} items", &[]).into()
        }
        UndoWhat::Delete(n) => plural_sentence(
            *n,
            "Undo the deletion of {n} item",
            "Undo the deletion of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Rename(name) => t!("Undo the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Undo the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Undo the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Undo the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Undo the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Undo the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Undo the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => plural_sentence(
            *n,
            "Undo the conversion of {n} file to UTF-8",
            "Undo the conversion of {n} files to UTF-8",
            &[],
        )
        .into(),
        UndoWhat::BatchRename(n) => {
            plural_sentence(*n, "Undo the rename of {n} item", "Undo the rename of {n} items", &[]).into()
        }
        UndoWhat::Label(n) => {
            plural_sentence(*n, "Undo the label of {n} item", "Undo the label of {n} items", &[]).into()
        }
        UndoWhat::Tags(n) => plural_sentence(*n, "Undo the tags of {n} item", "Undo the tags of {n} items", &[]).into(),
        UndoWhat::Comment(n) => {
            plural_sentence(*n, "Undo the comment of {n} item", "Undo the comment of {n} items", &[]).into()
        }
        UndoWhat::Marks(n) => {
            plural_sentence(*n, "Undo the marks of {n} item", "Undo the marks of {n} items", &[]).into()
        }
        UndoWhat::FolderIcon(name) => t!("Undo the icon of “{name}”", name = name),
        UndoWhat::Import(n) => {
            plural_sentence(*n, "Undo the import of {n} item", "Undo the import of {n} items", &[]).into()
        }
        UndoWhat::ImportLabels => t!("Undo the import of labels"),
        // For translators: {name} is a plugin's name here.
        UndoWhat::Plugin { name, count } => SharedString::from(plural_sentence(
            *count,
            "Undo what “{name}” did with {n} item",
            "Undo what “{name}” did with {n} items",
            &[("name", name)],
        )),
    }
}

/// What the step did, for Ctrl+Y to say what it did again, and for the Redo command to say what it would: "Moved 3
/// items".
#[must_use]
pub fn done(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => t!("Copied {what}", what = plural(*n, "item")),
        // For translators: {what} is a count of files and folders, as in "3 items".
        UndoWhat::Move(n) => t!("Moved {what}", what = plural(*n, "item")),
        UndoWhat::Sync(n) => t!("Synced {what}", what = plural(*n, "item")),
        UndoWhat::Restore(n) => t!("Restored {what}", what = plural(*n, "item")),
        UndoWhat::Delete(n) => t!("Moved {what} to the Recycle Bin", what = plural(*n, "item")),
        UndoWhat::Rename(name) => t!("Renamed to “{name}”", name = name),
        UndoWhat::Paste(name)
        | UndoWhat::NewFolder(name)
        | UndoWhat::NewFile(name)
        | UndoWhat::Link(name)
        | UndoWhat::Compress(name) => {
            // For translators: {name} is the name of a new file or folder.
            t!("Created “{name}”", name = name)
        }
        // For translators: {name} is the name of an archive, as in "photos.zip".
        UndoWhat::Extract(name) => t!("Extracted “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => t!("Converted {files} to UTF-8", files = plural(*n, "file")),
        // For translators: {what} is a count of files and folders, as in "3 items".
        UndoWhat::BatchRename(n) => t!("Renamed {what}", what = plural(*n, "item")),
        UndoWhat::Label(n) => plural_sentence(
            *n,
            "Changed the label of {n} item",
            "Changed the label of {n} items",
            &[],
        )
        .into(),
        UndoWhat::Tags(n) => {
            plural_sentence(*n, "Changed the tags of {n} item", "Changed the tags of {n} items", &[]).into()
        }
        UndoWhat::Comment(n) => plural_sentence(
            *n,
            "Changed the comment of {n} item",
            "Changed the comment of {n} items",
            &[],
        )
        .into(),
        UndoWhat::FolderIcon(name) => t!("Changed the icon of “{name}”", name = name),
        UndoWhat::Marks(n) | UndoWhat::Import(n) => plural_sentence(
            *n,
            "Changed the marks of {n} item",
            "Changed the marks of {n} items",
            &[],
        )
        .into(),
        UndoWhat::ImportLabels => t!("Labels changed"),
        // For translators: {name} is a plugin's name. Under the title "Done again", and after "Redo · " in a menu.
        UndoWhat::Plugin { name, count } => SharedString::from(plural_sentence(
            *count,
            "What “{name}” did with {n} item",
            "What “{name}” did with {n} items",
            &[("name", name)],
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{FakeDisk, file, folder};
    use crate::explorer::{Explorer, FileOp};
    use crate::testing;
    use glint_model::i18n::{Language, speaking};
    use gpui_kit::{AppContext as _, TestAppContext};

    /// Each kind of step, and what the English sentences call it.
    fn every_kind() -> Vec<(UndoWhat, &'static str)> {
        vec![
            (UndoWhat::Copy(2), "copy of 2 items"),
            (UndoWhat::Move(1), "move of 1 item"),
            (UndoWhat::Sync(3), "sync of 3 items"),
            (UndoWhat::Restore(2), "restore of 2 items"),
            (UndoWhat::Delete(4), "deletion of 4 items"),
            (UndoWhat::Rename("تقرير".into()), "rename to “تقرير”"),
            (UndoWhat::Paste("صورة".into()), "paste of “صورة”"),
            (UndoWhat::NewFolder("مجلد".into()), "new folder “مجلد”"),
            (UndoWhat::NewFile("ملف".into()), "new file “ملف”"),
            (UndoWhat::Link("رابط".into()), "link “رابط”"),
            (UndoWhat::Extract("أرشيف".into()), "extraction of “أرشيف”"),
            (UndoWhat::Compress("حزمة".into()), "compression into “حزمة”"),
            (UndoWhat::ConvertToUtf8(2), "conversion of 2 files to UTF-8"),
            (UndoWhat::BatchRename(5), "rename of 5 items"),
            (UndoWhat::Label(2), "label of 2 items"),
            (UndoWhat::Tags(1), "tags of 1 item"),
            (UndoWhat::Comment(3), "comment of 3 items"),
            (UndoWhat::Marks(2), "marks of 2 items"),
            (UndoWhat::FolderIcon("رحلة".into()), "icon of “رحلة”"),
            (UndoWhat::Import(7), "import of 7 items"),
            (UndoWhat::ImportLabels, "import of labels"),
            (
                UndoWhat::Plugin {
                    name: "فرز".into(),
                    count: 2,
                },
                "what “فرز” did with 2 items",
            ),
        ]
    }

    /// What each of [`every_kind`] did.
    const DONE: [&str; 22] = [
        "Copied 2 items",
        "Moved 1 item",
        "Synced 3 items",
        "Restored 2 items",
        "Moved 4 items to the Recycle Bin",
        "Renamed to “تقرير”",
        "Created “صورة”",
        "Created “مجلد”",
        "Created “ملف”",
        "Created “رابط”",
        "Extracted “أرشيف”",
        "Created “حزمة”",
        "Converted 2 files to UTF-8",
        "Renamed 5 items",
        "Changed the label of 2 items",
        "Changed the tags of 1 item",
        "Changed the comment of 3 items",
        "Changed the marks of 2 items",
        "Changed the icon of “رحلة”",
        "Changed the marks of 7 items",
        "Labels changed",
        "What “فرز” did with 2 items",
    ];

    /// Whether `said` holds English that the pseudo-language would have changed: it accents each of these letters.
    fn has_english(said: &str) -> bool {
        said.chars().any(|c| "aceinorsuyzACDEGINORSTUYZdgklt".contains(c))
    }

    #[test]
    fn each_kind_of_step_has_its_own_words_in_each_sentence() {
        let _guard = testing::lock();
        speaking(Language::En, || {
            for (what, called) in every_kind() {
                let the = if called.starts_with("what ") { "" } else { "the " };
                assert_eq!(undid(&what).as_ref(), format!("Undid {the}{called}"));
                assert_eq!(failed(&what).as_ref(), format!("Couldn't undo {the}{called}"));
                assert_eq!(undoing(&what).as_ref(), format!("Undoing {the}{called}…"));
                assert_eq!(command(&what).as_ref(), format!("Undo {the}{called}"));
            }
            let done: Vec<SharedString> = every_kind().iter().map(|(what, _)| done(what)).collect();
            assert_eq!(done, DONE);
        });
    }

    /// No sentence that names a step leaves its kind or its count in English (the names here have no English letters).
    #[test]
    fn every_sentence_that_names_a_step_is_wholly_in_the_interfaces_language() {
        let _guard = testing::lock();
        let said: Vec<SharedString> = speaking(Language::Pseudo, || {
            every_kind()
                .iter()
                .flat_map(|(what, _)| [undid(what), failed(what), undoing(what), command(what), done(what)])
                .collect()
        });
        for text in said {
            assert!(!has_english(&text), "{text}");
        }
    }

    /// Taking back a move says so wholly in the interface's language, the step's words included.
    #[gpui_kit::test]
    fn an_undo_notice_is_wholly_in_the_interfaces_language(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "one.txt", 1, 1), file("C:\\a", "two.txt", 1, 1)],
        );
        disk.folder("C:\\b", Vec::new());
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let op = FileOp::Move {
            sources: vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
            dest: "C:\\b".into(),
        };
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op, cx));
        assert!(matches!(cx.foreground_executor().block_test(task), Ok(true)));
        cx.run_until_parked();
        let what = explorer
            .read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()))
            .expect("the move is a step");
        let said = speaking(Language::Pseudo, || undid(&what));
        assert!(!has_english(&said), "{said}");
    }
}
