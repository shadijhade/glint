//! What an Undo step is called in each sentence that names it: the notices once Ctrl+Z has taken it back or couldn't,
//! the slow-work notice while it runs, and the Undo command of the menus, the palette and the batch rename dialog.
//! Each kind of step has a whole sentence of its own in each, so a language words it as its grammar needs.

use super::items;
use crate::explorer::UndoWhat;
use crate::t;
use glint_model::format::plural;
use gpui_kit::SharedString;

/// The notice once Ctrl+Z has taken the step back: "Undid the move of 3 items".
#[must_use]
// For translators: said once Undo (Ctrl+Z) has taken back what was done. {what} is a count such as "3 items", {name}
// a file's or folder's name.
pub fn undid(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => t!("Undid the copy of {what}", what = items(*n)),
        UndoWhat::Move(n) => t!("Undid the move of {what}", what = items(*n)),
        UndoWhat::Sync(n) => t!("Undid the sync of {what}", what = items(*n)),
        UndoWhat::Restore(n) => t!("Undid the restore of {what}", what = items(*n)),
        UndoWhat::Delete(n) => t!("Undid the deletion of {what}", what = items(*n)),
        UndoWhat::Rename(name) => t!("Undid the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Undid the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Undid the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Undid the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Undid the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Undid the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Undid the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => t!("Undid the conversion of {files} to UTF-8", files = plural(*n, "file")),
        UndoWhat::BatchRename(n) => t!("Undid the rename of {what}", what = items(*n)),
        UndoWhat::Label(n) => t!("Undid the label of {what}", what = items(*n)),
        UndoWhat::Tags(n) => t!("Undid the tags of {what}", what = items(*n)),
        UndoWhat::Comment(n) => t!("Undid the comment of {what}", what = items(*n)),
        UndoWhat::Marks(n) => t!("Undid the marks of {what}", what = items(*n)),
        UndoWhat::Import(n) => t!("Undid the import of {what}", what = items(*n)),
        UndoWhat::ImportLabels => t!("Undid the import of labels"),
    }
}

/// The title of the notice that says why Ctrl+Z couldn't take the step back: "Couldn't undo the move of 3 items".
#[must_use]
// For translators: the title of an error, when Undo (Ctrl+Z) couldn't take back what was done. {what} is a count such
// as "3 items", {name} a file's or folder's name.
pub fn failed(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => t!("Couldn't undo the copy of {what}", what = items(*n)),
        UndoWhat::Move(n) => t!("Couldn't undo the move of {what}", what = items(*n)),
        UndoWhat::Sync(n) => t!("Couldn't undo the sync of {what}", what = items(*n)),
        UndoWhat::Restore(n) => t!("Couldn't undo the restore of {what}", what = items(*n)),
        UndoWhat::Delete(n) => t!("Couldn't undo the deletion of {what}", what = items(*n)),
        UndoWhat::Rename(name) => t!("Couldn't undo the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Couldn't undo the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Couldn't undo the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Couldn't undo the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Couldn't undo the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Couldn't undo the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Couldn't undo the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => t!(
            "Couldn't undo the conversion of {files} to UTF-8",
            files = plural(*n, "file")
        ),
        UndoWhat::BatchRename(n) => t!("Couldn't undo the rename of {what}", what = items(*n)),
        UndoWhat::Label(n) => t!("Couldn't undo the label of {what}", what = items(*n)),
        UndoWhat::Tags(n) => t!("Couldn't undo the tags of {what}", what = items(*n)),
        UndoWhat::Comment(n) => t!("Couldn't undo the comment of {what}", what = items(*n)),
        UndoWhat::Marks(n) => t!("Couldn't undo the marks of {what}", what = items(*n)),
        UndoWhat::Import(n) => t!("Couldn't undo the import of {what}", what = items(*n)),
        UndoWhat::ImportLabels => t!("Couldn't undo the import of labels"),
    }
}

/// The slow-work notice while Ctrl+Z takes the step back: "Undoing the move of 3 items…".
#[must_use]
// For translators: shown while Undo (Ctrl+Z) takes back what was done, when that takes a while. {what} is a count
// such as "3 items", {name} a file's or folder's name.
pub fn undoing(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => t!("Undoing the copy of {what}…", what = items(*n)),
        UndoWhat::Move(n) => t!("Undoing the move of {what}…", what = items(*n)),
        UndoWhat::Sync(n) => t!("Undoing the sync of {what}…", what = items(*n)),
        UndoWhat::Restore(n) => t!("Undoing the restore of {what}…", what = items(*n)),
        UndoWhat::Delete(n) => t!("Undoing the deletion of {what}…", what = items(*n)),
        UndoWhat::Rename(name) => t!("Undoing the rename to “{name}”…", name = name),
        UndoWhat::Paste(name) => t!("Undoing the paste of “{name}”…", name = name),
        UndoWhat::NewFolder(name) => t!("Undoing the new folder “{name}”…", name = name),
        UndoWhat::NewFile(name) => t!("Undoing the new file “{name}”…", name = name),
        UndoWhat::Link(name) => t!("Undoing the link “{name}”…", name = name),
        UndoWhat::Extract(name) => t!("Undoing the extraction of “{name}”…", name = name),
        UndoWhat::Compress(name) => t!("Undoing the compression into “{name}”…", name = name),
        UndoWhat::ConvertToUtf8(n) => t!(
            "Undoing the conversion of {files} to UTF-8…",
            files = plural(*n, "file")
        ),
        UndoWhat::BatchRename(n) => t!("Undoing the rename of {what}…", what = items(*n)),
        UndoWhat::Label(n) => t!("Undoing the label of {what}…", what = items(*n)),
        UndoWhat::Tags(n) => t!("Undoing the tags of {what}…", what = items(*n)),
        UndoWhat::Comment(n) => t!("Undoing the comment of {what}…", what = items(*n)),
        UndoWhat::Marks(n) => t!("Undoing the marks of {what}…", what = items(*n)),
        UndoWhat::Import(n) => t!("Undoing the import of {what}…", what = items(*n)),
        UndoWhat::ImportLabels => t!("Undoing the import of labels…"),
    }
}

/// The Undo command that takes the step back, as the menus, the palette and the batch rename dialog name it: "Undo
/// the move of 3 items".
#[must_use]
// For translators: a command that takes back what was done (Ctrl+Z). {what} is a count such as "3 items", {name} a
// file's or folder's name.
pub fn command(what: &UndoWhat) -> SharedString {
    match what {
        UndoWhat::Copy(n) => t!("Undo the copy of {what}", what = items(*n)),
        UndoWhat::Move(n) => t!("Undo the move of {what}", what = items(*n)),
        UndoWhat::Sync(n) => t!("Undo the sync of {what}", what = items(*n)),
        UndoWhat::Restore(n) => t!("Undo the restore of {what}", what = items(*n)),
        UndoWhat::Delete(n) => t!("Undo the deletion of {what}", what = items(*n)),
        UndoWhat::Rename(name) => t!("Undo the rename to “{name}”", name = name),
        UndoWhat::Paste(name) => t!("Undo the paste of “{name}”", name = name),
        UndoWhat::NewFolder(name) => t!("Undo the new folder “{name}”", name = name),
        UndoWhat::NewFile(name) => t!("Undo the new file “{name}”", name = name),
        UndoWhat::Link(name) => t!("Undo the link “{name}”", name = name),
        UndoWhat::Extract(name) => t!("Undo the extraction of “{name}”", name = name),
        UndoWhat::Compress(name) => t!("Undo the compression into “{name}”", name = name),
        UndoWhat::ConvertToUtf8(n) => t!("Undo the conversion of {files} to UTF-8", files = plural(*n, "file")),
        UndoWhat::BatchRename(n) => t!("Undo the rename of {what}", what = items(*n)),
        UndoWhat::Label(n) => t!("Undo the label of {what}", what = items(*n)),
        UndoWhat::Tags(n) => t!("Undo the tags of {what}", what = items(*n)),
        UndoWhat::Comment(n) => t!("Undo the comment of {what}", what = items(*n)),
        UndoWhat::Marks(n) => t!("Undo the marks of {what}", what = items(*n)),
        UndoWhat::Import(n) => t!("Undo the import of {what}", what = items(*n)),
        UndoWhat::ImportLabels => t!("Undo the import of labels"),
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
            (UndoWhat::Import(7), "import of 7 items"),
            (UndoWhat::ImportLabels, "import of labels"),
        ]
    }

    /// Whether `said` holds English that the pseudo-language would have changed: it accents each of these letters.
    fn has_english(said: &str) -> bool {
        said.chars().any(|c| "aceinorsuyzACDEGINORSTUYZdgklt".contains(c))
    }

    #[test]
    fn each_kind_of_step_has_its_own_words_in_each_sentence() {
        let _guard = testing::lock();
        speaking(Language::En, || {
            for (what, called) in every_kind() {
                assert_eq!(undid(&what).as_ref(), format!("Undid the {called}"));
                assert_eq!(failed(&what).as_ref(), format!("Couldn't undo the {called}"));
                assert_eq!(undoing(&what).as_ref(), format!("Undoing the {called}…"));
                assert_eq!(command(&what).as_ref(), format!("Undo the {called}"));
            }
        });
    }

    /// No sentence that names a step leaves its kind or its count in English (the names here have no English letters).
    #[test]
    fn every_sentence_that_names_a_step_is_wholly_in_the_interfaces_language() {
        let _guard = testing::lock();
        let said: Vec<SharedString> = speaking(Language::Pseudo, || {
            every_kind()
                .iter()
                .flat_map(|(what, _)| [undid(what), failed(what), undoing(what), command(what)])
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
