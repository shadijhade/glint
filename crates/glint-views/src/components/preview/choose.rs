//! Which previewer a file gets, as a pure function.
//!
//! The decision is a function of the entry and the chosen view, so it is tested without a window. [`choose`] says what
//! is drawn ([`Body`]). Plugins have views of their own for some types (`crate::plugins`), beside Glint's.

use super::player::Kind as PlayerKind;
use crate::components::menus::on_disk;
use crate::kit::isolate;
use crate::plugins::Known;
use crate::t;
use glint_core::doctext;
use glint_model::entries::{FileEntry, attr, is_archive_file, is_closed, is_locked, is_off_disk, is_online_only};
use glint_model::file_types::{
    DELIMITED, DataFormat, JSON_LINES, PreviewKind, WORKBOOKS, data_format, is_known_type, is_markdown, kind_of,
};
use glint_model::plugins::OfPlugin;
use gpui_kit::SharedString;

/// JSON bigger than this isn't a tree (`DATA_MAX`).
const DATA_MAX: u64 = 64 * 1024 * 1024;

/// A file's other views (`View`): as it is, as written, a video's cover, its bytes, or as a plugin shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// The file as it reads (Rendered, Tree, Table) or as it is.
    #[default]
    File,
    /// The values of JSON Lines as a tree. As they read, they are a table.
    Tree,
    /// The file as written (Markdown's source, a tree's text), or as Windows' previewer shows it (a workbook, a
    /// document).
    Source,
    /// A video, to be played. It isn't `File`, so that what is chosen for videos stays theirs.
    Video,
    /// The picture that Windows has of a video, until it is played.
    Cover,
    /// Its bytes, in hexadecimal.
    Hex,
    /// What a plugin's code makes of it.
    Plugin(OfPlugin),
}

/// One button of the header's "Show" group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewChoice {
    pub view: View,
    pub label: SharedString,
    pub title: SharedString,
}

/// What is drawn for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    /// A folder: what is directly in it.
    Folder,
    /// A OneDrive-style placeholder: opening it downloads it.
    OnlineOnly,
    /// In a folder Windows keeps closed to this account.
    Closed,
    /// In an archive and can't be read: password-protected, or why not.
    Locked,
    /// An archive: what is in it, and Open like a folder.
    Archive,
    /// A picture, drawn here (from a temp copy when it is in an archive or on a phone, as all that needs one below).
    Picture,
    /// Text and code: the start of the file, highlighted (`preview::text`). A file whose start isn't text goes
    /// to Windows' previewer, or its bytes.
    Text,
    /// Markdown, rendered (`preview::markdown`).
    Markdown,
    /// What is written in a Word document or a presentation, made into Markdown and rendered as that (a copy first for
    /// one in an archive).
    Document,
    /// JSON, YAML and TOML: the values as a tree (`preview::data`).
    Tree(DataFormat),
    /// CSV, TSV and JSON Lines: the rows as a table (`preview::delimited`).
    Table,
    /// A workbook's sheets as tables (`preview::sheet`; a copy first for one in an archive).
    Sheet,
    /// The bytes (`preview::hex`).
    Hex,
    /// Video or sound played with Media Foundation (`preview::player`; a copy first for one in an archive).
    Player(PlayerKind),
    /// That player over a video it hasn't opened: it shows the cover, and plays the video once that is pressed.
    Cover,
    /// PDF pages drawn with Windows.Data.Pdf (`preview::pdf`; a copy first for one in an archive).
    Pdf,
    /// Windows' own previewer for the type, over the kind's icon.
    Shell,
    /// In an archive or on a phone, and of a type only Windows' own previewers show, which can't look in there.
    OutOfReach,
    /// The page a plugin's code shows of it (`preview::plugin`).
    Plugin(OfPlugin),
}

/// Whether the file's contents can be looked at (`readable`).
#[must_use]
pub fn readable(entry: &FileEntry) -> bool {
    !entry.dir && !is_online_only(entry) && !is_closed(entry) && !is_locked(entry)
}

fn one_of(entry: &FileEntry, list: &[&str]) -> bool {
    !entry.dir && list.contains(&entry.ext())
}

/// Markdown that has a rendered view (a readable file).
fn rendered_markdown(entry: &FileEntry) -> bool {
    readable(entry) && is_markdown(entry)
}

/// A file of rows.
fn is_table(entry: &FileEntry) -> bool {
    readable(entry) && (one_of(entry, DELIMITED) || one_of(entry, JSON_LINES))
}

/// The format of a file's values, when they can be shown as a tree: up to the 64 MB it reads.
fn tree_of(entry: &FileEntry) -> Option<DataFormat> {
    let format = data_format(entry).or_else(|| one_of(entry, JSON_LINES).then_some(DataFormat::Json));
    format.filter(|_| readable(entry) && entry.size <= DATA_MAX)
}

/// A workbook.
fn is_sheet(entry: &FileEntry) -> bool {
    readable(entry) && one_of(entry, WORKBOOKS)
}

/// A document whose text Glint reads: Word's, PowerPoint's and OpenDocument's.
fn is_document(entry: &FileEntry) -> bool {
    readable(entry) && one_of(entry, doctext::READABLE)
}

/// The views the header offers (more than one shows the "Show" group): Glint's own, and those that plugins have for the
/// file. The first is the one shown unless another was chosen. That is a plugin's where Glint has nothing of its own to
/// show, and the person agreed to what the plugin does: what they see of a file by selecting it runs no plugin that they
/// weren't asked about. Of a video it is the cover where `covers_first`.
#[must_use]
pub(crate) fn views(entry: &FileEntry, known: &Known, covers_first: bool) -> Vec<ViewChoice> {
    let mut views = own_views(entry, covers_first);
    if !readable(entry) || !on_disk(entry) {
        return views;
    }
    let is_first = !has_a_previewer(entry);
    let mut first = Vec::new();
    for plugin in known.plugins().iter() {
        let runs = is_first && known.may_run(plugin);
        for preview in plugin.previews.iter().filter(|preview| preview.is_for(entry.ext())) {
            let Some(of) = OfPlugin::new(&plugin.id, &preview.label) else {
                continue;
            };
            let choice = ViewChoice {
                view: View::Plugin(of),
                label: isolate(plugin.say(&preview.label).to_owned()),
                title: t!(
                    "As the plugin “{name}” shows it",
                    name = isolate(plugin.title().to_owned())
                ),
            };
            if runs { &mut first } else { &mut views }.push(choice);
        }
    }
    first.append(&mut views);
    first
}

/// Whether Glint has a preview of its own for files of this type: not only a try at a text, or Windows' previewer.
fn has_a_previewer(entry: &FileEntry) -> bool {
    match choose(entry, View::File) {
        Body::Shell => false,
        Body::Text => is_known_type(entry),
        _ => true,
    }
}

/// Glint's own views: the file as it reads, as written, its bytes (`views`).
fn own_views(entry: &FileEntry, covers_first: bool) -> Vec<ViewChoice> {
    let mut views = Vec::new();
    let choice = |view, label: SharedString, title: SharedString| ViewChoice { view, label, title };
    if rendered_markdown(entry) {
        views.push(choice(View::File, t!("Rendered"), t!("The Markdown as it reads")));
        views.push(choice(View::Source, t!("Source"), t!("The Markdown as written")));
    } else if is_table(entry) || tree_of(entry).is_some() {
        let tree = |view| choice(view, t!("Tree"), t!("Its values as a tree, with a jq filter"));
        if is_table(entry) {
            views.push(choice(View::File, t!("Table"), t!("Its rows, read by Glint")));
            views.extend(tree_of(entry).map(|_| tree(View::Tree)));
        } else {
            views.push(tree(View::File));
        }
        views.push(choice(View::Source, t!("Text"), t!("The file as written")));
    } else if is_sheet(entry) || is_document(entry) {
        let (read, of_windows) = if is_sheet(entry) {
            (
                choice(View::File, t!("Table"), t!("Its rows, read by Glint")),
                t!("As Windows' previewer for it shows it (Excel's, with Office installed)"),
            )
        } else {
            (
                choice(View::File, t!("Text"), t!("Its text and pictures, read by Glint")),
                t!("As Windows' previewer for it shows it (Office's, with Office installed)"),
            )
        };
        views.push(read);
        // Offered whether or not Windows has a previewer for it: without one, the view says so. None of them looks
        // inside an archive or at a phone.
        if !is_off_disk(entry) {
            views.push(choice(View::Source, t!("Previewer"), of_windows));
        }
    } else if choose(entry, View::File) == Body::Player(PlayerKind::Video) {
        let video = choice(View::Video, t!("Video"), t!("The video itself"));
        let cover = choice(
            View::Cover,
            t!("Cover"),
            t!("The cover in the file, or a picture from the video, as in File Explorer"),
        );
        views.extend(if covers_first { [cover, video] } else { [video, cover] });
    } else {
        views.push(choice(View::File, t!("File"), t!("The file as it is")));
    }
    if readable(entry) {
        views.push(choice(View::Hex, t!("Hex"), t!("Its bytes, in hexadecimal")));
    }
    views
}

/// The view shown of a file that has these `views`: the one chosen when it is among them, else the first (`view`).
#[must_use]
pub fn effective_view(views: &[ViewChoice], chosen: Option<View>) -> View {
    let has = |view: &View| views.iter().any(|choice| choice.view == *view);
    let first = || views.first().map(|choice| choice.view);
    chosen.filter(has).or_else(first).unwrap_or_default()
}

/// Whether there is nothing in the file, as it is listed. A link and a file in an archive or on a phone can be listed with no
/// size.
pub(super) fn is_empty(entry: &FileEntry) -> bool {
    entry.size == 0 && !is_off_disk(entry) && entry.attrs & attr::REPARSE_POINT == 0
}

/// What to draw for `entry` in `view` (use [`effective_view`] for the view).
#[must_use]
pub fn choose(entry: &FileEntry, view: View) -> Body {
    match body_of(entry, view) {
        // These would call an empty file damaged. The text says that it is empty, or shows what was written to it by
        // then. The tables and the tree say so themselves, and keep their filter for what is written to it next.
        Body::Picture | Body::Player(_) | Body::Cover | Body::Pdf | Body::Shell if is_empty(entry) => Body::Text,
        body => body,
    }
}

/// [`choose`], whether there is something in the file or not.
fn body_of(entry: &FileEntry, view: View) -> Body {
    if let View::Plugin(of) = view {
        return Body::Plugin(of);
    }
    let off_disk = is_off_disk(entry);
    let readable = readable(entry);
    let source = view == View::Source;
    if view == View::Hex && readable {
        return Body::Hex;
    }
    if entry.dir {
        return Body::Folder;
    }
    if is_online_only(entry) {
        return Body::OnlineOnly;
    }
    if is_closed(entry) {
        return Body::Closed;
    }
    if is_locked(entry) {
        return Body::Locked;
    }
    if is_archive_file(entry) {
        return Body::Archive;
    }
    // In an archive and on a phone, pictures, video, sound, PDFs, workbooks and documents are shown from a temp copy; text
    // is read straight out of it.
    match kind_of(entry).preview {
        Some(PreviewKind::Image) => return Body::Picture,
        Some(PreviewKind::Video) if view == View::Cover => return Body::Cover,
        // The player, with the waveform (VideoPreview, AudioPreview).
        Some(PreviewKind::Video) => return Body::Player(PlayerKind::Video),
        Some(PreviewKind::Audio) => return Body::Player(PlayerKind::Audio),
        // PDF pages drawn natively (PdfPreview).
        Some(PreviewKind::Pdf) => return Body::Pdf,
        _ => {}
    }
    if is_sheet(entry) {
        // A workbook's Previewer view is Windows' own, over its icon.
        return if source && !off_disk { Body::Shell } else { Body::Sheet };
    }
    if is_document(entry) {
        return if source && !off_disk {
            Body::Shell
        } else {
            Body::Document
        };
    }
    if rendered_markdown(entry) {
        return if source { Body::Text } else { Body::Markdown };
    }
    let tree = tree_of(entry).map(Body::Tree);
    if is_table(entry) {
        return match view {
            View::Source => Body::Text,
            View::Tree => tree.unwrap_or(Body::Table),
            _ => Body::Table,
        };
    }
    if let Some(tree) = tree {
        return if source { Body::Text } else { tree };
    }
    // Unknown extensions get a text preview attempt; the probe spots binary files.
    if kind_of(entry).preview == Some(PreviewKind::Text) || !is_known_type(entry) {
        return Body::Text;
    }
    // Word's old documents, fonts…: Windows' own previewer, where there's one.
    if off_disk { Body::OutOfReach } else { Body::Shell }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};
    use glint_model::plugins::{Agreed, Plugin};
    use std::collections::BTreeMap;

    /// The views of `entry` where there are no plugins.
    fn views(entry: &FileEntry) -> Vec<ViewChoice> {
        super::views(entry, &Known::default(), false)
    }

    fn body(name: &str) -> Body {
        let entry = file("C:\\x", name, 10, 1);
        choose(&entry, effective_view(&views(&entry), None))
    }

    fn marked(name: &str, attrs: u32) -> FileEntry {
        let mut entry = file("C:\\x", name, 10, 1);
        entry.attrs = attrs;
        entry
    }

    #[test]
    fn each_kind_of_file_gets_its_previewer() {
        assert_eq!(body("photo.png"), Body::Picture);
        assert_eq!(body("a.jpg"), Body::Picture);
        assert_eq!(body("notes.md"), Body::Markdown);
        assert_eq!(body("data.json"), Body::Tree(DataFormat::Json));
        assert_eq!(body("settings.toml"), Body::Tree(DataFormat::Toml));
        assert_eq!(body("table.csv"), Body::Table);
        assert_eq!(body("table.tsv"), Body::Table);
        assert_eq!(body("main.rs"), Body::Text);
        assert_eq!(body("README"), Body::Text);
        // An extension nobody knows is tried as text; the probe tells binary from text.
        assert_eq!(body("thing.zzqq"), Body::Text);
        assert_eq!(body("pack.zip"), Body::Archive);
        assert_eq!(body("book.xlsx"), Body::Sheet);
        // Mail has no previewer of its own: the type is unknown, so the text probe looks (and hands a binary
        // .msg to Windows' previewer, or its bytes).
        assert_eq!(body("mail.eml"), Body::Text);
        assert_eq!(body("mail.msg"), Body::Text);
        // Graphviz sources are text: shown highlighted, not drawn.
        assert_eq!(body("graph.dot"), Body::Text);
        assert_eq!(body("graph.gv"), Body::Text);
        assert_eq!(body("flow.mmd"), Body::Text);
        assert_eq!(body("letter.doc"), Body::Shell);
        assert_eq!(body("letter.docx"), Body::Document);
        assert_eq!(body("letter.ott"), Body::Document);
        assert_eq!(body("talk.pptx"), Body::Document);
        assert_eq!(body("cover.psd"), Body::Picture);
        assert_eq!(body("logo.ai"), Body::Pdf);
        assert_eq!(body("tool.exe"), Body::Shell);
        // A notebook is JSON inside. Contacts and calendars are text.
        assert_eq!(body("lab.ipynb"), Body::Tree(DataFormat::Json));
        assert_eq!(body("card.vcf"), Body::Text);
        assert_eq!(body("invite.ics"), Body::Text);
        assert_eq!(body("font.ttf"), Body::Shell);
    }

    #[test]
    fn a_file_with_nothing_in_it_is_read_as_text_which_says_so() {
        let empty = |name: &str, view| choose(&file("C:\\x", name, 0, 1), view);
        for name in ["a.jpg", "a.mp4", "a.mp3", "a.pdf", "a.exe"] {
            assert_eq!(empty(name, View::File), Body::Text, "{name}");
        }
        assert_eq!(empty("a.xlsx", View::Source), Body::Text, "Windows' previewer");
        assert_eq!(empty("a.mp4", View::Cover), Body::Text);
        // They say so too, and are still there once something is written to it.
        assert_eq!(empty("a.csv", View::File), Body::Table);
        assert_eq!(empty("a.xlsx", View::File), Body::Sheet);
        assert_eq!(empty("a.json", View::File), Body::Tree(DataFormat::Json));
        let mut link = file("C:\\x", "a.jpg", 0, 1);
        link.attrs |= attr::REPARSE_POINT;
        assert_eq!(
            choose(&link, View::File),
            Body::Picture,
            "a link is listed with no size"
        );
        let inside = marked("a.jpg", attr::IN_ARCHIVE);
        assert_eq!(choose(&inside, View::File), Body::Picture);
    }

    #[test]
    fn e_books_and_3d_models_go_to_windows_previewer_or_the_text_probe() {
        let body_of = |name: &str| choose(&file("C:\\x", name, 10, 1), View::File);
        // Glint has no book reader: the kinds it knows are Windows' previewer over the icon, with no view of
        // their own beyond the file as it is.
        for book in ["book.epub", "book.mobi", "book.azw3", "comic.cbz"] {
            assert_eq!(body_of(book), Body::Shell, "{book}");
            let entry = file("C:\\x", book, 10, 1);
            assert_eq!(
                labels(&entry),
                pairs(&[(View::File, "File"), (View::Hex, "Hex")]),
                "{book}"
            );
        }
        // What has a previewer of its own.
        assert_eq!(body_of("movie.mp4"), Body::Player(PlayerKind::Video));
        assert_eq!(body_of("song.mp3"), Body::Player(PlayerKind::Audio));
        assert_eq!(body_of("paper.pdf"), Body::Pdf);
        // 3D models have no previewer of their own: their type is unknown, so the text probe looks, and hands a
        // binary file to Windows' previewer (or its bytes).
        for model in ["model.stl", "scene.glb", "scene.gltf", "mesh.ply", "part.3mf"] {
            assert_eq!(body_of(model), Body::Text, "{model}");
        }
    }

    #[test]
    fn the_states_come_before_the_kind() {
        assert_eq!(choose(&folder("C:\\x", "sub"), View::File), Body::Folder);
        assert_eq!(choose(&marked("a.png", attr::OFFLINE), View::File), Body::OnlineOnly);
        assert_eq!(choose(&marked("a.png", attr::CLOSED), View::File), Body::Closed);
        let in_archive = attr::IN_ARCHIVE | attr::ENCRYPTED;
        assert_eq!(choose(&marked("a.png", in_archive), View::File), Body::Locked);
        // One that Windows encrypts on the disk is read as any other.
        assert_eq!(
            choose(&marked("a.png", attr::ENCRYPTED), View::File),
            choose(&marked("a.png", 0), View::File)
        );
    }

    #[test]
    fn files_in_archives_are_shown_from_a_copy_or_as_text_and_never_by_windows() {
        let inside = |name: &str| marked(name, attr::IN_ARCHIVE);
        assert_eq!(choose(&inside("a.png"), View::File), Body::Picture);
        assert_eq!(choose(&inside("a.txt"), View::File), Body::Text);
        assert_eq!(choose(&inside("a.md"), View::File), Body::Markdown);
        assert_eq!(choose(&inside("a.doc"), View::File), Body::OutOfReach);
        // Video, sound, PDFs, workbooks and documents are played, drawn or read from a copy the view extracts itself.
        assert_eq!(choose(&inside("a.mp4"), View::File), Body::Player(PlayerKind::Video));
        assert_eq!(choose(&inside("a.pdf"), View::File), Body::Pdf);
        assert_eq!(choose(&inside("a.xlsx"), View::File), Body::Sheet);
        assert_eq!(choose(&inside("a.csv"), View::File), Body::Table);
        assert_eq!(choose(&inside("a.docx"), View::File), Body::Document);
        // Office's previewers aren't offered there, and not given when one was chosen for the file before.
        assert_eq!(choose(&inside("a.xlsx"), View::Source), Body::Sheet);
        assert_eq!(choose(&inside("a.docx"), View::Source), Body::Document);
        // It is the same for what is on a phone.
        for name in ["a.png", "a.txt", "a.doc", "a.mp4", "a.pdf", "a.xlsx", "a.docx"] {
            let on_phone = marked(name, attr::ON_DEVICE);
            for view in [View::File, View::Source] {
                assert_eq!(choose(&on_phone, view), choose(&inside(name), view), "{name}");
            }
        }
    }

    #[test]
    fn markdown_and_data_have_source_and_hex_views() {
        let md = file("C:\\x", "a.md", 10, 1);
        assert_eq!(
            labels(&md),
            pairs(&[(View::File, "Rendered"), (View::Source, "Source"), (View::Hex, "Hex")])
        );
        assert_eq!(choose(&md, View::Source), Body::Text);
        assert_eq!(choose(&md, View::Hex), Body::Hex);
        let json = file("C:\\x", "a.json", 10, 1);
        assert_eq!(views(&json)[0].label, "Tree");
        assert_eq!(choose(&json, View::Source), Body::Text);
        let csv = file("C:\\x", "a.csv", 10, 1);
        assert_eq!(views(&csv)[0].label, "Table");
        assert_eq!(choose(&csv, View::Source), Body::Text);
        // A plain file has File and Hex: a chosen Source view isn't one of them, so it is shown as it is.
        let txt = file("C:\\x", "a.txt", 10, 1);
        assert_eq!(views(&txt).len(), 2);
        assert_eq!(effective_view(&views(&txt), Some(View::Source)), View::File);
        assert_eq!(effective_view(&views(&txt), Some(View::Hex)), View::Hex);
        // A folder has no bytes to show.
        assert_eq!(
            effective_view(&views(&folder("C:\\x", "d")), Some(View::Hex)),
            View::File
        );
    }

    #[test]
    fn a_big_json_file_is_not_a_tree() {
        let big = |name| file("C:\\x", name, 65 * 1024 * 1024, 1);
        assert_eq!(route(&big("huge.json")), "File: Text, Hex: Hex");
        assert_eq!(route(&big("huge.jsonl")), "Table: Table, Text: Text, Hex: Hex");
    }

    /// Of the spreadsheets, only the workbooks Glint reads have a table. And a .key file is a key here, though Keynote's
    /// presentations end in that too.
    #[test]
    fn numbers_have_only_windows_previewer_and_keys_are_text() {
        use glint_model::file_types::type_label;
        for (name, label, route_of_it) in [
            ("a.numbers", "Spreadsheet", "File: Shell, Hex: Hex"),
            ("a.key", "Certificate or key", "File: Text, Hex: Hex"),
            ("a.xlsx", "Spreadsheet", "Table: Sheet, Previewer: Shell, Hex: Hex"),
        ] {
            let entry = file("C:\\x", name, 10, 1);
            assert_eq!(
                (type_label(&entry).as_str(), route(&entry).as_str()),
                (label, route_of_it),
                "{name}"
            );
        }
    }

    fn labels(entry: &FileEntry) -> Vec<(View, String)> {
        let views = views(entry).into_iter();
        views.map(|choice| (choice.view, choice.label.to_string())).collect()
    }

    fn pairs(list: &[(View, &str)]) -> Vec<(View, String)> {
        list.iter().map(|(view, label)| (*view, label.to_string())).collect()
    }

    #[test]
    fn a_workbook_has_a_table_and_windows_previewer() {
        let book = file("C:\\x", "a.xlsx", 10, 1);
        assert_eq!(
            labels(&book),
            pairs(&[(View::File, "Table"), (View::Source, "Previewer"), (View::Hex, "Hex")])
        );
        assert_eq!(choose(&book, View::File), Body::Sheet);
        assert_eq!(choose(&book, View::Source), Body::Shell);
    }

    #[test]
    fn a_document_has_its_text_and_windows_previewer() {
        let letter = file("C:\\x", "a.docx", 10, 1);
        assert_eq!(
            labels(&letter),
            pairs(&[(View::File, "Text"), (View::Source, "Previewer"), (View::Hex, "Hex")])
        );
        assert_eq!(choose(&letter, View::File), Body::Document);
        assert_eq!(choose(&letter, View::Source), Body::Shell);
    }

    #[test]
    fn a_terminal_recording_is_text() {
        // Glint has no player for asciinema recordings: a .cast file is highlighted text, with the usual views.
        let cast = file("C:\\x", "c.cast", 10, 1);
        assert_eq!(choose(&cast, View::File), Body::Text);
        assert_eq!(labels(&cast), pairs(&[(View::File, "File"), (View::Hex, "Hex")]));
    }

    /// What each view offered for `entry` draws, as "File: Picture, Hex: Hex".
    fn route(entry: &FileEntry) -> String {
        let drawn = |choice: ViewChoice| format!("{}: {:?}", choice.label, choose(entry, choice.view));
        views(entry).into_iter().map(drawn).collect::<Vec<_>>().join(", ")
    }

    /// The types Glint names, and some it doesn't, by what each of their views draws. A type given another previewer
    /// moves here too, so a change to the rules moves none by accident.
    const ROUTES: &[(&str, &str)] = &[
        (
            "File: Picture, Hex: Hex",
            "png jpg jpeg jpe jfif gif webp bmp dib ico svg svgz tif tiff pnm ppm pgm pbm psd psb",
        ),
        (
            "File: Picture, Hex: Hex",
            "avif heic heif hif jxl jxr wdp raw dng cr2 cr3 nef nrw arw srf sr2 raf orf rw2 pef iiq srw \
             eps wmf emf",
        ),
        (
            "Video: Player(Video), Cover: Cover, Hex: Hex",
            "mp4 webm m4v mov ogv mkv avi wmv flv mpg mpeg 3gp 3g2 m2ts m2t tp trp",
        ),
        (
            "File: Player(Audio), Hex: Hex",
            "mp3 wav ogg oga opus m4a m4b mka aac flac wma aiff aif aifc ape wv mpc spx",
        ),
        ("File: Pdf, Hex: Hex", "pdf ai"),
        (
            "File: Archive, Hex: Hex",
            "zip rar 7z tar gz tgz txz tbz tbz2 tzst bz2 xz zst lz4 cab vmdk dmg",
        ),
        (
            "Table: Sheet, Previewer: Shell, Hex: Hex",
            "xls xlsx xlsm xlsb xltx xltm xlam xla xlt ods",
        ),
        (
            "Text: Document, Previewer: Shell, Hex: Hex",
            "docx docm dotx dotm odt ott pptx pptm ppsx ppsm potx potm odp otp",
        ),
        ("Table: Table, Text: Text, Hex: Hex", "csv tsv"),
        ("Table: Table, Tree: Tree(Json), Text: Text, Hex: Hex", "jsonl ndjson"),
        (
            "Tree: Tree(Json), Text: Text, Hex: Hex",
            "json geojson webmanifest har ipynb",
        ),
        ("Tree: Tree(Yaml), Text: Text, Hex: Hex", "yaml yml"),
        ("Tree: Tree(Toml), Text: Text, Hex: Hex", "toml"),
        (
            "Rendered: Markdown, Source: Text, Hex: Hex",
            "md markdown mdown mkd mkdn",
        ),
        // Text, and the types nobody named, which are tried as text.
        (
            "File: Text, Hex: Hex",
            "rs ts mts py html xml ini txt log env properties cast jsonc json5 eml msg vcf ics dot pot stl glb qoi zzqq pem key \
             crt cer asc",
        ),
        // Windows' own previewer, or the type's icon.
        (
            "File: Shell, Hex: Hex",
            "doc rtf pages numbers ppt pps epub mobi azw3 cbz cbr mid midi",
        ),
        (
            "File: Shell, Hex: Hex",
            "exe msi com scr appx dll sys so cpl ttf otf woff woff2 eot fon iso img vhd vhdx lnk url db sqlite mdb \
             parquet pfx p12 gpg",
        ),
    ];

    #[test]
    fn every_type_keeps_its_route() {
        for (expected, extensions) in ROUTES {
            for extension in extensions.split_whitespace() {
                let entry = file("C:\\x", &format!("a.{extension}"), 10, 1);
                assert_eq!(route(&entry), *expected, "{extension}");
            }
        }
    }

    #[test]
    fn a_recording_with_a_name_of_typescripts_is_played() {
        let recording = file("C:\\x", "show.ts", 300 << 20, 1);
        assert_eq!(route(&recording), "Video: Player(Video), Cover: Cover, Hex: Hex");
    }

    /// What stands in the way of reading a file comes before its type, whatever the type, and leaves it no other view.
    #[test]
    fn every_state_keeps_its_route() {
        for (attrs, expected) in [
            (attr::OFFLINE, "File: OnlineOnly"),
            (attr::CLOSED, "File: Closed"),
            (attr::IN_ARCHIVE | attr::ENCRYPTED, "File: Locked"),
            (attr::IN_ARCHIVE | attr::UNREADABLE, "File: Locked"),
        ] {
            for name in ["a.png", "a.mp4", "a.mp3", "a.pdf", "a.zip", "a.xlsx", "a.txt", "a.docx"] {
                assert_eq!(route(&marked(name, attrs)), expected, "{name}");
            }
        }
        for (name, expected) in [
            ("a.png", "File: Picture, Hex: Hex"),
            ("a.zip", "File: Archive, Hex: Hex"),
            ("a.doc", "File: Shell, Hex: Hex"),
            ("a.docx", "Text: Document, Previewer: Shell, Hex: Hex"),
            ("a.csv", "Table: Table, Text: Text, Hex: Hex"),
        ] {
            assert_eq!(
                route(&marked(name, attr::RECYCLED)),
                expected,
                "{name} in the Recycle Bin"
            );
        }
        for (name, expected) in [
            ("a.png", "File: Picture, Hex: Hex"),
            ("a.mp4", "Video: Player(Video), Cover: Cover, Hex: Hex"),
            ("a.pdf", "File: Pdf, Hex: Hex"),
            ("a.txt", "File: Text, Hex: Hex"),
            ("a.md", "Rendered: Markdown, Source: Text, Hex: Hex"),
            ("a.json", "Tree: Tree(Json), Text: Text, Hex: Hex"),
            ("a.csv", "Table: Table, Text: Text, Hex: Hex"),
            ("a.jsonl", "Table: Table, Tree: Tree(Json), Text: Text, Hex: Hex"),
            ("a.xlsx", "Table: Sheet, Hex: Hex"),
            ("a.doc", "File: OutOfReach, Hex: Hex"),
            ("a.docx", "Text: Document, Hex: Hex"),
        ] {
            assert_eq!(route(&marked(name, attr::IN_ARCHIVE)), expected, "{name} in an archive");
        }
        assert_eq!(route(&folder("C:\\x", "a.png")), "File: Folder");
    }

    /// Issue #155.
    #[test]
    fn a_video_begins_with_its_cover_where_that_is_wanted() {
        let of = |entry: &FileEntry| {
            let views = super::views(entry, &Known::default(), true);
            Vec::from_iter(views.into_iter().map(|choice| choice.view))
        };
        assert_eq!(of(&marked("a.mp4", 0)), [View::Cover, View::Video, View::Hex]);
        // The others have none of that, and are as they were once a video's view is chosen.
        for name in ["a.mp3", "a.png", "a.txt"] {
            let other = marked(name, 0);
            assert_eq!(of(&other), [View::File, View::Hex], "{name}");
            for chosen in [View::Cover, View::Video] {
                assert_eq!(effective_view(&views(&other), Some(chosen)), View::File, "{name}");
            }
        }
        // Nor has a video with nothing in it, or out of reach.
        assert_eq!(of(&file("C:\\x", "a.mp4", 0, 1)), [View::File, View::Hex]);
        assert_eq!(of(&marked("a.mp4", attr::OFFLINE)), [View::File]);
    }

    /// The plugin "data" has the view "Rows" for some types. It reads the file, which the person agreed to if
    /// `is_agreed`.
    fn known(is_agreed: bool) -> Known {
        let data = r#"{"name": "Data", "main": "main.js", "may": [{"read": "chosen", "why": "To show it"}],
            "previews": [{"label": "Rows", "call": "rows", "types": ["parquet", "zzqq", "csv", "png", "log"]}]}"#;
        let data = Plugin::read("data", data).expect("a manifest without a fault");
        let agreed = Agreed::to(&data.may, None);
        let agreed = is_agreed.then(|| (data.id.clone(), agreed));
        Known::of(vec![data], BTreeMap::from_iter(agreed))
    }

    /// The labels of the views of `entry`, and in front of them that of the one shown.
    fn shown(entry: &FileEntry, known: &Known) -> String {
        let views = super::views(entry, known, false);
        let shown = effective_view(&views, None);
        let label = views.iter().find(|choice| choice.view == shown);
        let labels: Vec<&str> = views.iter().map(|choice| &*choice.label).collect();
        format!("{} of {}", label.expect("one of them").label, labels.join(", "))
    }

    #[test]
    fn a_plugin_shows_what_glint_has_no_preview_of() {
        let known = known(true);
        let shown = |name: &str| shown(&file("C:\\x", name, 10, 1), &known);
        // Windows' previewer, and a try at a text, stand behind it.
        assert_eq!(shown("a.parquet"), "Rows of Rows, File, Hex");
        assert_eq!(shown("a.zzqq"), "Rows of Rows, File, Hex");
        // Glint has these itself.
        assert_eq!(shown("a.csv"), "Table of Table, Text, Hex, Rows");
        assert_eq!(shown("a.png"), "File of File, Hex, Rows");
        assert_eq!(shown("a.log"), "File of File, Hex, Rows");
        assert_eq!(shown("a.txt"), "File of File, Hex");
        let rows = View::Plugin(OfPlugin::new("data", "Rows").expect("neither is empty"));
        let views = super::views(&file("C:\\x", "a.csv", 10, 1), &known, false);
        assert_eq!(effective_view(&views, Some(rows)), rows);
        assert_eq!(effective_view(&views[..3], Some(rows)), View::File, "no such view");
    }

    #[test]
    fn a_plugin_nobody_agreed_to_shows_nothing_by_itself() {
        let entry = file("C:\\x", "a.parquet", 10, 1);
        assert_eq!(shown(&entry, &known(false)), "File of File, Hex, Rows");
    }

    /// Its code reads the file by its path, and doesn't download one.
    #[test]
    fn plugins_show_only_what_is_on_the_disk() {
        for attrs in [
            attr::OFFLINE,
            attr::CLOSED,
            attr::RECYCLED,
            attr::IN_ARCHIVE,
            attr::IN_ARCHIVE | attr::ENCRYPTED,
        ] {
            let views = super::views(&marked("a.parquet", attrs), &known(true), false);
            assert!(views.iter().all(|choice| choice.label != "Rows"), "{attrs}");
        }
        assert_eq!(shown(&folder("C:\\x", "a.parquet"), &known(true)), "File of File");
    }
}
