//! What removed features left on users' PCs: 0.12's photo, speech and meaning search's downloads and what they
//! learned, paired devices' key and pairings, and the built-in Typst's previews; 0.13's retired tools; 0.14's book
//! reader's saved places and the mail viewer's saved attachments; 0.14's content index; the live portals of 0.15 to
//! 0.18 and the remotes shown in File Explorer until 0.18; the tools and Whisper's model that features removed after
//! 0.18 downloaded, what the MCP server kept, the copies of committed files that comparing and Time Machine made until
//! 0.18, and the handler of the `glint://` links of 0.15 to 0.18. [`sweep`] deletes exactly those, once per start, on a
//! background thread (startup.rs in glint-ui), and nothing else.

use glint_model::cut::after_prefix;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// Under Glint's local data folder ([`crate::tools::data_dir`]). A `.new` is a download that was being put in
/// place (`Path::with_extension("new")`, so ONNX Runtime's is `onnxruntime-1.31.new`) or a library being
/// saved when Glint stopped.
const RETIRED: &[&str] = &[
    // Photo search (photos.rs): OpenAI's CLIP and ONNX Runtime, about 240 MB.
    "models/clip-vit-base-patch32",
    "models/clip-vit-base-patch32.new",
    "models/onnxruntime-1.31.1",
    "models/onnxruntime-1.31.new",
    // Meaning search (meaning.rs, multilingual.rs): Model2Vec's potion models, 30 and 128 MB.
    "models/potion-base-8M",
    "models/potion-base-8M.new",
    "models/potion-multilingual-128M",
    "models/potion-multilingual-128M.new",
    // What photo and speech search learned of each file (media_ai.rs), and their settings.
    "photos.jsonl",
    "photos.new",
    "speech.jsonl",
    "speech.new",
    "media-ai.json",
    // Paired devices (devices.rs): this PC's secret key and the PCs paired with it.
    "devices.json",
    // The built-in Typst's pictures of .typ files' pages (docconvert.rs).
    "typst-previews",
    // Tools 0.13 no longer offers, as Glint downloaded them: Kingfisher and YARA-X (Check's secrets and YARA
    // rules), c2patool and Magika (File X-Ray's Content Credentials and real type), ab-av1, libjxl and Ghostscript
    // (Make smaller's VMAF search, JPEG XL and PDF pictures). One installed with winget is the person's own.
    "tools/kingfisher",
    "tools/yara-x",
    "tools/c2patool",
    "tools/magika",
    "tools/ab-av1",
    "tools/libjxl",
    "tools/ghostscript",
    // The content index (Search inside files instantly): tantivy's files and the list of folders it kept, which
    // were only ever copies of what the files hold.
    "content",
    "content.json",
    // 0.14's sendme and dufs (Send to another PC, Share on this network), as Glint downloaded them.
    "tools/sendme",
    "tools/dufs",
    // 0.14's ast-grep, onefetch, tokei, zoxide, just, uv, Bun and Nushell, as Glint downloaded them. One installed
    // with winget or Scoop is the person's own.
    "tools/ast-grep",
    "tools/onefetch",
    "tools/tokei",
    "tools/zoxide",
    "tools/just",
    "tools/uv",
    "tools/bun",
    "tools/nushell",
    // Tools of features removed after 0.18, as Glint downloaded them: Czkawka (Clean up's look-alikes), whisper.cpp
    // and its model (subtitles), rimage, pdfcpu, ExifTool, pandoc and Typst (converting and cleaning files),
    // restic (Back up), rclone (clouds) and DuckDB (the MCP server's queries). One installed with winget is the
    // person's own.
    "tools/czkawka",
    "tools/whisper",
    "models/whisper-base",
    "models/whisper-base.new",
    "tools/rimage",
    "tools/pdfcpu",
    "tools/exiftool",
    "tools/pandoc",
    "tools/typst",
    "tools/restic",
    "tools/rclone",
    "tools/duckdb",
    // The MCP server (mcp.rs, agents.rs): what agents changed, and the manifest for Windows' agent registry.
    "agent-actions.json",
    "mcp",
    // The Color Wheel's palette of each picture (color_index.rs), made from thumbnails.
    "color-palettes.bin",
];

/// Under Glint's roaming data folder (beside `state.json`), as [`RETIRED`] is under the local one.
const RETIRED_ROAMING: &[&str] = &[
    // The e-book reader's last places and text size (book_places.rs), and its temporary copy.
    "books.json",
    "books.json.tmp",
];

/// Under the temp folder. Whatever is still open in an app stays until Windows clears it.
const RETIRED_TEMP: &[&str] = &[
    // Where the mail viewer saved an attachment to open it with its app (attachments.rs, marked as from the
    // internet), one folder a time.
    "Glint attachments",
    // Files as they were in a Git commit: copied to compare them with the ones on disk (git.rs), and by Time
    // Machine, read-only.
    "Glint/head",
    "Glint/TimeMachine",
];

/// Deletes what the removed features left in Glint's data folders, if they're there, and the links' handler. A portable
/// copy is newer than all of those features, so what is there is another Glint's.
pub fn sweep() {
    if crate::portable::is_portable() {
        return;
    }
    sweep_sync_roots();
    // Windows keeps a packaged copy's registry writes to itself. The Store's copy declared its handler instead.
    if !crate::packaged() {
        let _ = sweep_link_handler(r"Software\Classes", crate::verbs::installed_exe().as_deref());
    }
    if let Some(data) = crate::tools::data_dir() {
        sweep_in(&data, RETIRED);
    }
    if let Ok(roaming) = crate::host::PathResolver.app_data_dir() {
        sweep_in(&roaming, RETIRED_ROAMING);
    }
    sweep_in(&std::env::temp_dir(), RETIRED_TEMP);
}

/// Deletes `retired`'s paths under `data`; returns those it deleted. A link is deleted, never what it points to.
fn sweep_in(data: &Path, retired: &[&str]) -> Vec<PathBuf> {
    let mut gone = Vec::new();
    for relative in retired {
        let path = relative
            .split('/')
            .fold(data.to_path_buf(), |path, part| path.join(part));
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let removed = if meta.file_type().is_symlink() {
            fs::remove_dir(&path).or_else(|_| fs::remove_file(&path))
        } else if meta.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if removed.is_ok() {
            gone.push(path);
        }
    }
    gone
}

/// A Cloud Files sync root as its list kept it: where it was (`portals.json`'s `mountPath`, `ondemand.json`'s
/// `folder`).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldRoot {
    #[serde(alias = "folder")]
    mount_path: String,
}

/// The live portals of 0.15 to 0.18 and the remotes shown in File Explorer until 0.18 ([`sweep_list`]).
fn sweep_sync_roots() {
    sweep_list("portals.json", "Glint portals");
    sweep_list("ondemand.json", "Glint remotes");
}

/// Sync roots of one kind: each was in a folder of its own under `%USERPROFILE%\<parent>`, listed in `list` in the
/// local data folder. One that is a direct child of the parent folder is forgotten by Windows, and its folder goes;
/// then the list goes, and the parent folder once it is empty. What a portal showed stays where it is.
fn sweep_list(list: &str, parent: &str) {
    let Some(file) = crate::tools::data_dir().map(|d| d.join(list)) else {
        return;
    };
    let root = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(parent));
    sweep_list_at(&file, root, forget_sync_root);
}

/// [`sweep_list`] of the list at `file`, of the folders under `root` (none for a PC without a USERPROFILE): one that
/// is a direct child of it is forgotten by `forget` and removed. Then the list goes, and the parent folder once it is
/// empty.
fn sweep_list_at(file: &Path, root: Option<PathBuf>, mut forget: impl FnMut(&str)) {
    let Ok(bytes) = fs::read(file) else {
        return;
    };
    for old in serde_json::from_slice::<Vec<OldRoot>>(&bytes).unwrap_or_default() {
        if root
            .as_deref()
            .is_some_and(|root| is_sync_root_folder(&old.mount_path, root))
        {
            forget(&old.mount_path);
            crate::fsx::tidy(fs::remove_dir_all(&old.mount_path));
        }
    }
    crate::fsx::tidy(fs::remove_file(file));
    if let Some(root) = root {
        // Only once nothing else is in it.
        crate::fsx::tidy(fs::remove_dir(root));
    }
}

/// Whether `mount_path` is a folder Glint made for a sync root: a direct child of `root`. The path comes from a list
/// anything can edit: a path anywhere else is never deleted.
fn is_sync_root_folder(mount_path: &str, root: &Path) -> bool {
    let path = Path::new(mount_path);
    path.parent()
        .is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(root))
        && path.file_name().is_some_and(|name| name != "." && name != "..")
}

fn forget_sync_root(path: &str) {
    let _ = glint_win::files::unregister_sync_root(Path::new(path));
}

/// The value that tells Glint's handler from one another app registered.
const LINK_HANDLER: &str = "URL:Glint link";

/// Removes Glint's handler of `glint://` links under `classes` if it runs `this_copy` or a program that is gone. One
/// that runs another copy stays, because an older Glint still opens its links.
///
/// # Errors
///
/// When the registry keys can't be read or deleted.
fn sweep_link_handler(classes: &str, this_copy: Option<&Path>) -> std::io::Result<()> {
    use glint_win::registry;
    let key = format!(r"{classes}\glint");
    if registry::get_string(&key, "").as_deref() != Some(LINK_HANDLER) {
        return Ok(());
    }
    let command = registry::get_string(&format!(r"{key}\shell\open\command"), "").unwrap_or_default();
    // The command is the program in quotes, then "%1".
    let program = command.strip_prefix('"').and_then(|rest| rest.split('"').next());
    let Some(program) = program.map(Path::new) else {
        return Ok(());
    };
    let ours = this_copy.is_some_and(|exe| exe.as_os_str().eq_ignore_ascii_case(program.as_os_str()));
    if ours || !program.exists() {
        registry::delete_tree(&key)?;
    }
    Ok(())
}

/// The handler as Glint 0.15 to 0.18 registered it, for the tests here and those of the uninstallers (verbs.rs).
///
/// # Errors
///
/// When the registry keys can't be written.
#[cfg(test)]
pub(crate) fn register_link_handler(classes: &str, exe: &Path) -> std::io::Result<()> {
    use glint_win::registry;
    let key = format!(r"{classes}\glint");
    let command = format!("\"{}\" \"%1\"", exe.display());
    registry::set_string(&key, "", LINK_HANDLER)?;
    registry::set_string(&key, "URL Protocol", "")?;
    registry::set_string(&format!(r"{key}\shell\open\command"), "", &command)
}

/// Whether `arg` is a `glint://` link, which an old handler still passes to Glint.
#[must_use]
pub fn is_link(arg: &str) -> bool {
    after_prefix(arg, "glint://").is_some()
}

/// The command lines of removed features that are still run:
///
/// - `Glint.exe portals remove`, by the setup's and Scoop's uninstallers (not their updates): what's left of the live
///   portals and the remotes shown in File Explorer leaves Windows (`sweep_sync_roots`), as no program would be
///   left to fill their placeholders in.
/// - `Glint.exe mcp`, by an AI agent still set up to start the MCP server: it ends with an error instead of opening
///   a window each time the agent starts.
#[must_use]
pub fn cli() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args.iter().map(|arg| arg.to_str()).collect::<Vec<_>>().as_slice() {
        [Some("portals"), Some("remove")] => {
            crate::tools::init_outside_app();
            sweep_sync_roots();
            Some(0)
        }
        [Some("portals"), ..] => Some(2),
        [Some("mcp"), ..] => {
            eprintln!("Glint no longer has an MCP server: remove glint from this agent's MCP servers.");
            Some(1)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_handler_goes_only_when_it_is_ours_or_its_program_is_gone() {
        use glint_win::registry;
        let classes = format!(r"Software\GlintTests-links-{}", std::process::id());
        let key = format!(r"{classes}\glint");
        let this = std::env::current_exe().unwrap();
        let other = Path::new(r"C:\Windows\explorer.exe");
        let gone = Path::new(r"C:\Gone\Glint-glint-test.exe");

        // Nothing registered.
        sweep_link_handler(&classes, Some(&this)).unwrap();
        for (exe, this_copy, stays) in [
            (&*this, Some(&*this), false),
            (gone, None, false),
            // Another copy that is there keeps its handler, whether this copy is installed or not.
            (other, Some(&*this), true),
            (&*this, None, true),
        ] {
            register_link_handler(&classes, exe).unwrap();
            sweep_link_handler(&classes, this_copy).unwrap();
            assert_eq!(registry::exists(&key), stays, "{exe:?} with {this_copy:?}");
        }
        // Another app's handler of the same name is never touched.
        register_link_handler(&classes, gone).unwrap();
        registry::set_string(&key, "", "URL:Another app").unwrap();
        sweep_link_handler(&classes, Some(&this)).unwrap();
        assert!(registry::exists(&key));
        registry::delete_tree(&classes).unwrap();
    }

    #[test]
    fn only_glints_links_are_links() {
        assert!(is_link("glint://open?vol=1&id=2") && is_link("GLINT://open"));
        for other in [r"C:\glint", "glint:", "http://glint", r"D:\公司相关", ""] {
            assert!(!is_link(other), "{other}");
        }
    }

    #[test]
    fn only_a_folder_made_for_a_portal_is_ever_deleted() {
        let root = Path::new("C:\\Users\\me\\Glint portals");
        assert!(is_sync_root_folder("C:\\Users\\me\\Glint portals\\Repo", root));
        assert!(is_sync_root_folder("c:\\users\\ME\\glint portals\\تقارير", root));
        // A hand-edited portals.json must not turn the sweep into "delete my documents".
        assert!(!is_sync_root_folder("C:\\Users\\me\\Documents", root));
        assert!(!is_sync_root_folder("C:\\Users\\me\\Glint portals", root));
        assert!(!is_sync_root_folder("C:\\Users\\me\\Glint portals\\a\\b", root));
        assert!(!is_sync_root_folder("C:\\Users\\me\\Glint portals\\..", root));
        assert!(!is_sync_root_folder("C:\\", root));
        assert!(!is_sync_root_folder("", root));
        // Under a profile named with an unpaired surrogate, a folder in the one named with U+FFFD in its place is
        // another person's.
        let root = Path::new("C:\\Users")
            .join(crate::testing::name_with("a", 0xD800, "b"))
            .join("Glint portals");
        assert!(!is_sync_root_folder(
            "C:\\Users\\a\u{FFFD}b\\Glint portals\\Repo",
            &root
        ));
    }

    /// The list anything can edit names the folders to unregister: only the ones in Glint's own portal folder are.
    #[test]
    fn only_a_portal_of_glints_own_folder_is_unregistered_and_deleted() {
        let scratch = std::env::temp_dir().join(format!("glint-retired-portals-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let root = scratch.join("Glint portals");
        let ours = root.join("Repo");
        let elsewhere = scratch.join("OneDrive");
        fs::create_dir_all(&ours).unwrap();
        fs::create_dir_all(&elsewhere).unwrap();
        let file = scratch.join("portals.json");
        let listed = serde_json::json!([
            { "mountPath": glint_model::paths::into_text(ours.as_os_str()) },
            { "mountPath": glint_model::paths::into_text(elsewhere.as_os_str()) },
        ]);
        fs::write(&file, listed.to_string()).unwrap();

        let mut forgotten: Vec<String> = Vec::new();
        sweep_list_at(&file, Some(root.clone()), |path| forgotten.push(path.to_string()));

        assert_eq!(forgotten, [glint_model::paths::into_text(ours.as_os_str())]);
        assert!(!ours.exists(), "Glint's own portal is removed");
        assert!(elsewhere.exists(), "another app's folder stays");
        assert!(!file.exists(), "the list goes");
        assert!(!root.exists(), "the empty parent goes");
        let _ = fs::remove_dir_all(&scratch);
    }

    /// A PC with no USERPROFILE has no Glint portal folder to be sure of: nothing is unregistered or removed, and the
    /// list goes as it always did.
    #[test]
    fn without_a_root_folder_nothing_is_unregistered_or_removed() {
        let scratch = std::env::temp_dir().join(format!("glint-retired-no-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(&scratch).unwrap();
        let listed = scratch.join("Somewhere");
        fs::create_dir_all(&listed).unwrap();
        let file = scratch.join("ondemand.json");
        let text = serde_json::json!([{ "mountPath": glint_model::paths::into_text(listed.as_os_str()) }]);
        fs::write(&file, text.to_string()).unwrap();

        let mut forgotten: Vec<String> = Vec::new();
        sweep_list_at(&file, None, |path| forgotten.push(path.to_string()));

        assert!(forgotten.is_empty(), "nothing is unregistered: {forgotten:?}");
        assert!(listed.exists(), "and nothing is removed");
        assert!(!file.exists(), "the list goes");
        let _ = fs::remove_dir_all(&scratch);
    }

    #[test]
    fn deletes_what_the_removed_features_left_and_nothing_else() {
        let data = std::env::temp_dir().join(format!("glint-retired-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        let models = data.join("models");
        for folder in [
            "clip-vit-base-patch32",
            "onnxruntime-1.31.1",
            "potion-base-8M",
            "potion-multilingual-128M.new",
        ] {
            fs::create_dir_all(models.join(folder).join("sub")).unwrap();
            fs::write(models.join(folder).join("sub").join("weights.bin"), "w").unwrap();
        }
        for tool in [
            "sendme", "dufs", "ast-grep", "onefetch", "tokei", "zoxide", "just", "uv", "bun", "nushell", "rclone",
            "duckdb",
        ] {
            fs::create_dir_all(data.join("tools").join(tool)).unwrap();
            fs::write(data.join("tools").join(tool).join(format!("{tool}.exe")), "x").unwrap();
        }
        fs::create_dir_all(data.join("typst-previews").join("ab12")).unwrap();
        fs::write(data.join("typst-previews").join("ab12").join("1.png"), "p").unwrap();
        for file in [
            "photos.jsonl",
            "speech.jsonl",
            "media-ai.json",
            "devices.json",
            "agent-actions.json",
        ] {
            fs::write(data.join(file), "{}").unwrap();
        }
        // The book reader's places live in the roaming folder, which has state.json in it.
        let roaming = std::env::temp_dir().join(format!("glint-retired-roaming-{}", std::process::id()));
        let _ = fs::remove_dir_all(&roaming);
        fs::create_dir_all(&roaming).unwrap();
        fs::write(roaming.join("books.json"), "{}").unwrap();
        fs::write(roaming.join("state.json"), "{}").unwrap();
        // Whisper's model goes too; what stays: the tools in use, the state, a model of someone else's.
        fs::create_dir_all(models.join("whisper-base")).unwrap();
        fs::write(models.join("whisper-base").join("ggml-base-q5_1.bin"), "m").unwrap();
        fs::create_dir_all(models.join("mine")).unwrap();
        fs::create_dir_all(data.join("tools").join("jaq")).unwrap();
        // What the content index left, with the list of folders it kept.
        fs::create_dir_all(data.join("content").join("meta")).unwrap();
        fs::write(data.join("content").join("meta").join("segment.idx"), "i").unwrap();
        fs::write(data.join("content.json"), "{}").unwrap();
        // The manifest the MCP server's registration wrote.
        fs::create_dir_all(data.join("mcp")).unwrap();
        fs::write(data.join("mcp").join("manifest.json"), "{}").unwrap();
        fs::write(data.join("state.json"), "{}").unwrap();

        let gone = sweep_in(&data, RETIRED);

        assert_eq!(gone.len(), 26, "{gone:?}");
        assert_eq!(sweep_in(&roaming, RETIRED_ROAMING), [roaming.join("books.json")]);
        // A mail attachment saved to the temp folder, with the mark Windows puts on files from the internet.
        let temp = std::env::temp_dir().join(format!("glint-retired-temp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(temp.join("Glint attachments").join("1a2b")).unwrap();
        fs::write(temp.join("Glint attachments").join("1a2b").join("report.pdf"), "%PDF").unwrap();
        // A file as it was in its last commit, beside what opening archives still puts there.
        let (head, archives) = (temp.join("Glint").join("head"), temp.join("Glint").join("archives"));
        fs::create_dir_all(head.join("4321-0")).unwrap();
        fs::write(head.join("4321-0").join("notes.txt"), "before").unwrap();
        let staged = temp.join("Glint").join("TimeMachine");
        let version = staged.join("4321-1").join("notes.txt");
        fs::create_dir_all(staged.join("4321-1")).unwrap();
        fs::write(&version, "older").unwrap();
        let mut permissions = fs::metadata(&version).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&version, permissions).unwrap();
        fs::create_dir_all(&archives).unwrap();
        fs::write(temp.join("other.txt"), "mine").unwrap();
        assert_eq!(
            sweep_in(&temp, RETIRED_TEMP),
            [temp.join("Glint attachments"), head, staged]
        );
        assert!(
            archives.exists() && temp.join("other.txt").exists(),
            "nothing else in the temp folder goes"
        );
        fs::remove_dir_all(&temp).unwrap();
        assert!(roaming.join("state.json").exists(), "the state stays");
        fs::remove_dir_all(&roaming).unwrap();
        for relative in RETIRED {
            assert!(!data.join(relative).exists(), "{relative} is still there");
        }
        for kept in ["models/mine", "tools/jaq", "state.json"] {
            assert!(data.join(kept).exists(), "{kept} went");
        }
        assert!(
            sweep_in(&data, RETIRED).is_empty(),
            "a second start has nothing to delete"
        );
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_data_folder_without_them_is_left_as_it_is() {
        let data = std::env::temp_dir().join(format!("glint-retired-none-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        assert!(sweep_in(&data, RETIRED).is_empty(), "no data folder at all");
        fs::create_dir_all(data.join("models")).unwrap();
        assert_eq!(sweep_in(&data, RETIRED), Vec::<PathBuf>::new());
        assert!(data.join("models").is_dir());
        fs::remove_dir_all(&data).unwrap();
    }
}
