//! Opens a plugin where its maker writes it.

use super::programs::apart;
use super::{Error, folder, real};
use crate::host::async_runtime::spawn_blocking;
use crate::openers;
use crate::shell::find_program;
use glint_model::editor::work_args;
use glint_model::paths::into_text;
use glint_model::plugins::MANIFEST;
use glint_model::plugins::wire::Spot;
use std::path::{Component, Path, PathBuf};

/// Opens the folder of the plugin called `id` in the program `editor`, or in the first editor that there is on this PC, at
/// `spot` in one of its files. Without one it is where its code starts.
///
/// # Errors
///
/// When the plugin isn't there any more, or Windows can't start the program.
pub async fn edit(id: String, spot: Option<Spot>, editor: Option<PathBuf>) -> Result<(), Error> {
    let editor = match editor {
        Some(editor) => editor,
        None => openers::editor().await,
    };
    spawn_blocking(move || {
        let place = folder()?.join(&id);
        let folder = real(&place).map_err(Error::file(place))?;
        let (file, line) = whereabouts(&folder, &id, spot.as_ref());
        let named = into_text(&*editor);
        let folders: Vec<_> = std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths)
            .collect();
        let program = find_program(&named, &folders).unwrap_or(editor);
        let args = work_args(&named, &folder, &file, line);
        let started = apart(&program, &args, &folder).start();
        started.map(drop).map_err(|error| {
            let name = program.file_stem().map_or(named, into_text);
            Error::Editor { name, error }
        })
    })
    .await?
}

/// The file to open of the plugin called `id` in the folder at `folder`, and the line in it, or 0 for none.
fn whereabouts(folder: &Path, id: &str, spot: Option<&Spot>) -> (PathBuf, u64) {
    let found = spot.and_then(|spot| Some((inside(folder, &spot.file)?, u64::from(spot.line))));
    found.unwrap_or_else(|| {
        let plugin = super::read(folder, id).ok();
        let main = plugin.and_then(|(plugin, _)| inside(folder, plugin.main.as_deref()?));
        (main.unwrap_or_else(|| folder.join(MANIFEST)), 0)
    })
}

/// The file called `name` in the folder at `folder`, with `/` between the names. `None` when there is none, or it is
/// somewhere else: what the code of a plugin says of itself isn't to open anything else.
fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let name = Path::new(name);
    let is_plain = name.components().all(|part| matches!(part, Component::Normal(_)));
    let file: PathBuf = folder.join(name).components().collect();
    (is_plain && file.is_file()).then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::fs;

    #[test]
    fn a_fault_opens_where_it_is_and_nothing_else_does() {
        let scratch = Scratch::new("plugin edit");
        let folder = scratch.path().join("mine");
        fs::create_dir_all(folder.join("src")).unwrap();
        fs::write(folder.join("src/tables.ts"), "").unwrap();
        fs::write(scratch.path().join("other.ts"), "").unwrap();
        let at = |file: &str| {
            let spot = Spot {
                file: file.to_owned(),
                line: 12,
                column: 5,
            };
            whereabouts(&folder, "mine", Some(&spot))
        };
        let manifest = (folder.join(MANIFEST), 0);
        assert_eq!(at("src/tables.ts"), (folder.join(r"src\tables.ts"), 12));
        for file in [
            "gone.ts",
            "../other.ts",
            "src/../../other.ts",
            r"C:\Windows\win.ini",
            "src",
            "",
            "src/tables.ts:x",
        ] {
            assert_eq!(at(file), manifest, "{file}");
        }
        // Without one it is its code, once it has any.
        fs::write(
            folder.join(MANIFEST),
            r#"{"main": "src/tables.ts", "commands": [{"label": "A", "call": "a"}]}"#,
        )
        .unwrap();
        assert_eq!(whereabouts(&folder, "mine", None), (folder.join(r"src\tables.ts"), 0));
        assert_eq!(at("gone.ts"), (folder.join(r"src\tables.ts"), 0));
    }
}
