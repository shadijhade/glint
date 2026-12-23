//! Puts a plugin into a zip, for its maker to send it in to the marketplace.

use super::{Error, folder, market, open_file, read, real};
use crate::fsx::{tidy, write_whole};
use crate::host::async_runtime::spawn_blocking;
use glint_model::paths::into_text;
use glint_model::plugins::MANIFEST;
use glint_model::plugins::make::{for_repository, is_for_maker};
use std::fs;
use std::io::{self, Cursor, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// How long a zip is kept that was made: the clipboard or a page in the browser may still have its path.
const KEPT: Duration = Duration::from_hours(24);

/// The most bytes and files that go into one. What looks at a plugin allows less and says so.
const MOST_BYTES: u64 = 64 << 20;
const MOST_FILES: usize = 2_000;

/// Puts the plugin called `id` into a zip, as the marketplace takes it in: without what is only there for its maker. The
/// answer is where the zip is.
///
/// # Errors
///
/// When the plugin or one of its files can't be read, it is too large, there is a link in it, or the zip can't be written.
pub async fn pack(id: String) -> Result<PathBuf, Error> {
    spawn_blocking(move || {
        let place = folder()?.join(&id);
        let folder = real(&place).map_err(Error::file(place))?;
        let into = market::place()?.join("sent");
        fs::create_dir_all(&into).map_err(Error::file(&into))?;
        sweep_in(&into, KEPT);
        let zip = pack_in(&folder, &id, &into)?;
        // Other programs read it.
        real(&zip).map_err(Error::file(zip))
    })
    .await?
}

/// Deletes what is in the folder at `into` and older than `kept`.
fn sweep_in(into: &Path, kept: Duration) {
    for file in fs::read_dir(into).into_iter().flatten().flatten() {
        let written = file.metadata().and_then(|found| found.modified());
        if written.is_ok_and(|written| written.elapsed().is_ok_and(|age| age > kept)) {
            tidy(fs::remove_file(file.path()));
        }
    }
}

/// [`pack`] for the plugin in the folder at `folder`, into the folder at `into`.
///
/// # Errors
///
/// As [`pack`].
fn pack_in(folder: &Path, id: &str, into: &Path) -> Result<PathBuf, Error> {
    let (plugin, manifest) = read(folder, id).map_err(|_| Error::NotRead)?;
    let version = plugin
        .about
        .version
        .map_or_else(String::new, |version| format!("-{version}"));
    let name = format!("{id}{version}.zip");
    let place = into.join(&name);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut left = MOST_BYTES;
    for file in files_in(folder)? {
        let path = into_text(&*file).replace('\\', "/");
        let mut bytes = Vec::new();
        if path == MANIFEST {
            bytes.extend(for_repository(&manifest).bytes());
        } else {
            let there = folder.join(&file);
            open_file(&there)
                .and_then(|file| file.take(left + 1).read_to_end(&mut bytes))
                .map_err(Error::file(there))?;
        }
        left = left.checked_sub(bytes.len() as u64).ok_or(Error::TooMuch)?;
        // In a folder of its own, so that the zip says what the plugin is to be called.
        zip.start_file(format!("{id}/{path}"), SimpleFileOptions::default())
            .map_err(io::Error::other)
            .and_then(|()| zip.write_all(&bytes))
            .map_err(Error::file(&place))?;
    }
    let bytes = zip.finish().map_err(io::Error::other).map_err(Error::file(&place))?;
    // The one before may still be read by what sends it.
    write_whole(&place, bytes.get_ref()).map_err(Error::file(&place))?;
    Ok(place)
}

/// The files of the plugin in the folder at `folder`, by their paths from there and by name, but for those that are only
/// there for its maker.
///
/// # Errors
///
/// When a folder can't be read, there are too many, or something there is a link: it could lead to what nobody wants to
/// send anywhere.
fn files_in(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    let mut count = 0;
    while let Some(inside) = folders.pop() {
        let place = folder.join(&inside);
        for entry in fs::read_dir(&place).map_err(Error::file(&place))? {
            let entry = entry.map_err(Error::file(&place))?;
            let name = entry.file_name();
            if inside.as_os_str().is_empty() && name.to_str().is_some_and(is_for_maker) {
                continue;
            }
            count += 1;
            if count > MOST_FILES {
                return Err(Error::TooMuch);
            }
            let kind = entry.file_type().map_err(Error::file(entry.path()))?;
            let path = inside.join(name);
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() {
                files.push(path);
            } else {
                return Err(Error::Leads(into_text(path)));
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use glint_win::files::make_junction;
    use std::collections::BTreeMap;
    use zip::ZipArchive;

    /// A plugin's folder with these files in it.
    fn plugin(name: &str, files: &[(&str, &str)]) -> Scratch {
        let scratch = Scratch::new(name);
        for (path, text) in files {
            let path = scratch.path().join("notes").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        scratch
    }

    const PLUGIN: &str = r#"{
  "$schema": "./.glint/plugin.schema.json",
  "version": "1.2.0", "main": "main.ts",
  "commands": [{"label": "A", "call": "a"}]
}"#;

    #[test]
    fn a_plugin_goes_without_what_its_maker_has_beside_it() {
        let files = [
            ("plugin.json", PLUGIN),
            ("main.ts", "export {}"),
            ("src/deep/a.ts", "a"),
            ("test/main.test.ts", "test"),
            (".glint/glint.d.ts", "types"),
            (".git/HEAD", "ref"),
            ("node_modules/a/index.js", "a"),
            ("tsconfig.json", "{}"),
            ("AGENTS.md", "You"),
        ];
        let scratch = plugin("plugin pack", &files);
        let zip = pack_in(&scratch.path().join("notes"), "notes", scratch.path()).unwrap();
        assert_eq!(zip, scratch.path().join("notes-1.2.0.zip"));
        let mut zip = ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
        let mut there = BTreeMap::new();
        for at in 0..zip.len() {
            let mut file = zip.by_index(at).unwrap();
            let mut text = String::new();
            file.read_to_string(&mut text).unwrap();
            there.insert(file.name().unwrap().into_owned(), text);
        }
        let wanted = [
            ("notes/plugin.json", PLUGIN.replace("./.glint/", "../../sdk/")),
            ("notes/main.ts", "export {}".to_owned()),
            ("notes/src/deep/a.ts", "a".to_owned()),
            ("notes/test/main.test.ts", "test".to_owned()),
        ];
        assert_eq!(there, wanted.map(|(path, text)| (path.to_owned(), text)).into());
    }

    #[test]
    fn a_link_in_it_leads_nothing_out() {
        let scratch = plugin("plugin pack link", &[("plugin.json", PLUGIN), ("main.ts", "")]);
        let private = scratch.path().join("private");
        fs::create_dir(&private).unwrap();
        fs::write(private.join("diary.txt"), "").unwrap();
        make_junction(&scratch.path().join("notes/more"), &private).unwrap();
        let packed = pack_in(&scratch.path().join("notes"), "notes", scratch.path());
        assert!(
            matches!(&packed, Err(Error::Leads(name)) if name == "more"),
            "{packed:?}"
        );
    }

    #[test]
    fn a_zip_is_kept_for_a_while() {
        let scratch = Scratch::new("plugin pack kept");
        fs::write(scratch.path().join("a-1.0.0.zip"), "").unwrap();
        sweep_in(scratch.path(), KEPT);
        assert!(scratch.path().join("a-1.0.0.zip").exists());
        std::thread::sleep(Duration::from_millis(20));
        sweep_in(scratch.path(), Duration::ZERO);
        assert!(!scratch.path().join("a-1.0.0.zip").exists());
    }
}
