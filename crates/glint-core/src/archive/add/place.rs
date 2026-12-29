//! The folder of an archive that files are added to: its top, or a folder that the window shows in it.

use super::super::Failure;
use super::super::tree::{clean_name, clean_path};
use glint_model::marks::BESIDE_NAME;
use std::collections::HashSet;

/// A folder of an archive, as the window shows it and as the archive's entries write it.
#[derive(Debug, Default)]
pub(super) struct Place {
    /// The folders that lead to it, itself last, as the archive's tree shows them, in lowercase. None for the top.
    shown: Vec<String>,
    /// Its path as the entries write it, with `/` between folders, or nothing for the top. What is added to it is then in
    /// one folder with them for every program, also where the window shows another name because Windows can't have the one
    /// in the archive.
    stored: String,
}

impl Place {
    /// The folder that the window shows at `folder` (`2024\summer`, or nothing for the top), found among `entries`, each
    /// given as its path and whether it is a folder.
    ///
    /// # Errors
    ///
    /// [`Failure::NotFound`] when the archive has no such folder.
    pub(super) fn find<'a>(folder: &str, entries: impl IntoIterator<Item = (&'a str, bool)>) -> Result<Place, Failure> {
        let shown: Vec<String> = clean_path(folder).iter().map(|name| name.to_lowercase()).collect();
        if shown.is_empty() {
            return Ok(Place::default());
        }
        let stored = entries.into_iter().find_map(|(path, dir)| {
            // The parts that name something, each beside the name that the window shows for it.
            let mut parts = path
                .split(['/', '\\'])
                .filter_map(|stored| Some((stored, clean_name(stored)?)));
            let mut names = Vec::with_capacity(shown.len());
            for folder in &shown {
                let (stored, name) = parts.next()?;
                if name.to_lowercase() != *folder {
                    return None;
                }
                names.push(stored);
            }
            // A file of its name is not the folder.
            (dir || parts.next().is_some()).then(|| names.join("/"))
        });
        stored.map(|stored| Place { shown, stored }).ok_or(Failure::NotFound)
    }

    /// Its path as the archive's entries write it, or nothing for the top.
    pub(super) fn stored(&self) -> &str {
        &self.stored
    }

    /// The names that lead from the folder to the entry at `path`, its own last. None for an entry that isn't in it.
    fn below(&self, path: &str) -> Vec<String> {
        let mut names = clean_path(path);
        let is_in = names.len() > self.shown.len()
            && names
                .iter()
                .zip(&self.shown)
                .all(|(name, folder)| name.to_lowercase() == *folder);
        if is_in {
            names.drain(..self.shown.len());
            names
        } else {
            Vec::new()
        }
    }

    /// The lowercase names of what the folder holds, of an archive whose entries have `paths`.
    pub(super) fn names<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
        paths
            .into_iter()
            .filter_map(|path| self.below(path).into_iter().next())
            .map(|name| name.to_lowercase())
            .collect()
    }

    /// Whether an entry at `path` is the folder's `.glint-marks`.
    pub(super) fn is_marks(&self, path: &str) -> bool {
        matches!(self.below(path).as_slice(), [name] if name.eq_ignore_ascii_case(BESIDE_NAME))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRIES: [(&str, bool); 6] = [
        ("readme.md", false),
        ("Photos/2024/x.jpg", false),
        ("a:b\\c?/one.txt", false),
        ("empty/", true),
        ("./notes/today.txt", false),
        ("photos/.GLINT-MARKS", false),
    ];

    fn paths() -> impl Iterator<Item = &'static str> {
        ENTRIES.iter().map(|&(path, _)| path)
    }

    #[test]
    fn a_folder_is_found_as_the_window_shows_it_and_written_as_the_archive_has_it() {
        for (folder, stored) in [
            ("", ""),
            ("photos", "Photos"),
            ("PHOTOS\\2024", "Photos/2024"),
            ("a_b\\c_", "a:b/c?"),
            ("empty", "empty"),
            ("notes", "notes"),
        ] {
            let place = Place::find(folder, ENTRIES).unwrap();
            assert_eq!(place.stored(), stored, "{folder}");
        }
        for folder in ["readme.md", "photos\\2023", "photos\\2024\\x.jpg", "gone"] {
            let found = Place::find(folder, ENTRIES);
            assert!(matches!(found, Err(Failure::NotFound)), "{folder}: {found:?}");
        }
    }

    #[test]
    fn a_folder_knows_its_own_names_and_marks_from_those_of_other_folders() {
        let names = |folder: &str| {
            let mut names: Vec<_> = Place::find(folder, ENTRIES)
                .unwrap()
                .names(paths())
                .into_iter()
                .collect();
            names.sort();
            names
        };
        assert_eq!(names("photos"), [".glint-marks", "2024"]);
        assert_eq!(names("photos\\2024"), ["x.jpg"]);
        assert_eq!(names("empty"), Vec::<String>::new());
        assert_eq!(names(""), ["a_b", "empty", "notes", "photos", "readme.md"]);

        let marks = |folder: &str| {
            let place = Place::find(folder, ENTRIES).unwrap();
            paths().filter(|path| place.is_marks(path)).collect::<Vec<_>>()
        };
        assert_eq!(marks("photos"), ["photos/.GLINT-MARKS"]);
        assert!(marks("").is_empty() && marks("photos\\2024").is_empty());
    }
}
