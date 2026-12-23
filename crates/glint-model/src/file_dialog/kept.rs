//! What Glint keeps about file dialogs between runs: what the person chose in Settings, and where each program's
//! dialogs were used last. And what it offers beside a dialog for that ([`Offered`]).

use crate::location::Location;
use crate::paths::into_text;
use crate::store::{Session, lenient_deserialize};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::Path;

/// The most programs whose folders are kept.
const MOST_PROGRAMS: usize = 40;
/// The most folders that are kept for one program.
const MOST_FOLDERS: usize = 5;
/// The most folders open in Glint that are offered beside a dialog.
const MOST_OPEN: usize = 4;
/// The most folders that the program used.
const MOST_USED: usize = 3;

/// Glint's dialog in place of Windows' own, as Settings has it. Saved as one object of the settings, `fileDialogs`, and
/// only once something was chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDialogSettings {
    /// Whether Glint's dialog opens for other programs, off by default. It can only while Glint runs.
    pub on: bool,
    /// The programs whose dialogs stay Windows' own, by [`program_name`], in the order they were chosen.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_to_windows: Vec<String>,
}

lenient_deserialize!(FileDialogSettings {
    "on" => on,
    "leftToWindows" => left_to_windows,
});

impl FileDialogSettings {
    /// Whether Glint's dialog opens for `program`, named as [`program_name`] does.
    #[must_use]
    pub fn opens_for(&self, program: &str) -> bool {
        self.on && !self.left_to_windows.iter().any(|left| left == program)
    }

    /// Leaves the dialogs of `program` to Windows from now on.
    pub fn leave_to_windows(&mut self, program: &str) {
        if !program.is_empty() && !self.left_to_windows.iter().any(|left| left == program) {
            self.left_to_windows.push(program.to_owned());
        }
    }
}

/// What a program is called where Glint keeps something about it: its file name in lower case. A program that updates
/// itself into another folder keeps it.
#[must_use]
pub fn program_name(program: &Path) -> String {
    program
        .file_name()
        .map(|name| into_text(name).to_lowercase())
        .unwrap_or_default()
}

/// Where the dialogs that Glint answered for other programs were used. Saved as `fileDialogs`, and only once one was.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogMemory {
    /// The width and height of Glint's dialog in pixels at 100 %, as it was left. `None` before it was used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<(u32, u32)>,
    /// Whether the preview was shown in it. Off until it is asked for, as there is less room than in the main window.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
    /// The programs and their folders, the program used last first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<ProgramFolders>,
}

/// The folders one program's dialogs were used in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramFolders {
    /// The program, by [`program_name`].
    pub program: String,
    /// The folders, the one used last first.
    pub folders: Vec<Location>,
}

lenient_deserialize!(DialogMemory { "size" => size, "preview" => preview, "programs" => programs });
lenient_deserialize!(ProgramFolders { "program" => program, "folders" => folders });

impl DialogMemory {
    /// The folders `program` used, the one used last first.
    #[must_use]
    pub fn folders(&self, program: &str) -> &[Location] {
        self.programs
            .iter()
            .find(|kept| kept.program == program)
            .map_or(&[], |kept| &kept.folders)
    }

    /// Remembers that `program` got its answer from `folder`. The programs and the folders used longest ago are
    /// forgotten first.
    pub fn used(&mut self, program: &str, folder: &Location) {
        if program.is_empty() {
            return;
        }
        let mut kept = match self.programs.iter().position(|kept| kept.program == program) {
            Some(at) => self.programs.remove(at),
            None => ProgramFolders {
                program: program.to_owned(),
                folders: Vec::new(),
            },
        };
        kept.folders.retain(|known| known != folder);
        kept.folders.insert(0, folder.clone());
        kept.folders.truncate(MOST_FOLDERS);
        self.programs.insert(0, kept);
        self.programs.truncate(MOST_PROGRAMS);
    }
}

/// The folders that are offered beside a dialog, each of them once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// The ones that are open in Glint, the one in front first.
    pub open: Vec<Location>,
    /// The ones that the program's dialogs were used in, the last one first.
    pub used: Vec<Location>,
}

impl Offered {
    /// What to offer when Glint has the tabs of `session` open and the program `used` these folders. Only folders on a
    /// disk: a program can save nothing in an archive.
    #[must_use]
    pub fn of(session: Option<&Session>, used: &[Location]) -> Self {
        let mut offered = Self::default();
        if let Some(session) = session {
            let front = session.panes.get(session.active_pane);
            let shown = front.and_then(|pane| pane.paths.get(pane.active));
            let panes = front.into_iter().chain(&session.panes);
            let tabs = shown.into_iter().chain(panes.flat_map(|pane| &pane.paths));
            add(&mut offered.open, tabs, &[], MOST_OPEN);
        }
        add(&mut offered.used, used.iter(), &offered.open, MOST_USED);
        offered
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.open.is_empty() && self.used.is_empty()
    }
}

/// Adds the folders of `more` to `to`, `most` at the most, without the ones that are in it or in `known`.
fn add<'a>(to: &mut Vec<Location>, more: impl Iterator<Item = &'a Location>, known: &[Location], most: usize) {
    for folder in more.filter(|folder| matches!(folder, Location::Disk(_))) {
        if to.len() == most {
            return;
        }
        if !to.iter().chain(known).any(|known| known.same(folder)) {
            to.push(folder.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{AppState, SessionPane, load_persisted, persisted_json};

    #[test]
    fn a_program_is_known_by_its_file_name_in_lower_case() {
        assert_eq!(program_name(Path::new(r"C:\Program Files\App 1.2\App.EXE")), "app.exe");
        assert_eq!(program_name(Path::new("")), "");
    }

    #[test]
    fn a_program_left_to_windows_keeps_its_dialogs() {
        let mut settings = FileDialogSettings::default();
        assert!(!settings.opens_for("app.exe"), "off until chosen");
        settings.on = true;
        assert!(settings.opens_for("app.exe"));
        for _ in 0..2 {
            settings.leave_to_windows("app.exe");
        }
        settings.leave_to_windows("");
        assert_eq!(settings.left_to_windows, ["app.exe"]);
        assert!(!settings.opens_for("app.exe") && settings.opens_for("other.exe"));
    }

    #[test]
    fn the_folders_a_program_used_last_come_first_and_the_oldest_go() {
        let mut memory = DialogMemory::default();
        let folder = |n: usize| Location::parse(&format!(r"D:\Work\{n}"));
        for n in 0..MOST_FOLDERS + 2 {
            memory.used("app.exe", &folder(n));
        }
        memory.used("app.exe", &folder(4));
        let kept = memory.folders("app.exe");
        assert_eq!(kept.len(), MOST_FOLDERS);
        assert_eq!(kept.first(), Some(&folder(4)));
        assert_eq!(kept.iter().filter(|known| **known == folder(4)).count(), 1);
        for n in 0..MOST_PROGRAMS {
            memory.used(&format!("other {n}.exe"), &folder(0));
        }
        assert_eq!(memory.programs.len(), MOST_PROGRAMS);
        assert_eq!(
            memory.folders("app.exe"),
            [] as [Location; 0],
            "the program used longest ago"
        );
        memory.used("", &folder(0));
        assert_eq!(memory.folders(""), [] as [Location; 0]);
    }

    #[test]
    fn the_folder_in_front_is_offered_first_and_each_one_once() {
        let places = |paths: &[&str]| -> Vec<Location> { paths.iter().map(|path| Location::parse(path)).collect() };
        let pane = |paths: &[&str], active| SessionPane {
            paths: places(paths),
            active,
            ..Default::default()
        };
        let session = Session {
            dual: true,
            active_pane: 1,
            mosaic: None,
            panes: vec![
                pane(&["D:\\Left", "", "D:\\Work"], 0),
                pane(&["D:\\Work", "D:\\Photos"], 1),
            ],
            closed: Vec::new(),
        };
        let used = places(&["D:\\photos\\", "D:\\Scans", "D:\\a.zip\\inside"]);
        let offered = Offered::of(Some(&session), &used);
        assert_eq!(offered.open, places(&["D:\\Photos", "D:\\Work", "D:\\Left"]));
        assert_eq!(offered.used, places(&["D:\\Scans"]));
        assert!(Offered::of(None, &[]).is_empty() && !offered.is_empty());
        // A long list keeps the ones in front.
        let many: Vec<String> = (0..9).map(|n| format!("D:\\{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let session = Session {
            panes: vec![pane(&many, 6)],
            ..Default::default()
        };
        let offered = Offered::of(Some(&session), &places(&many));
        assert_eq!(offered.open, places(&["D:\\6", "D:\\0", "D:\\1", "D:\\2"]));
        assert_eq!(offered.used, places(&["D:\\3", "D:\\4", "D:\\5"]));
    }

    #[test]
    fn what_was_chosen_and_where_programs_were_is_saved_once_there_is_something() {
        let mut state = AppState::default();
        assert!(!persisted_json(&state).unwrap().contains("fileDialogs"));
        state.settings.file_dialogs.on = true;
        state.settings.file_dialogs.leave_to_windows("cad.exe");
        state.file_dialogs.size = Some((980, 640));
        state.file_dialogs.used("app.exe", &Location::parse(r"D:\Work"));
        assert!(!persisted_json(&state).unwrap().contains(r#""preview":"#));
        state.file_dialogs.preview = true;
        let json = persisted_json(&state).unwrap();
        for part in [
            r#""fileDialogs":{"on":true,"leftToWindows":["cad.exe"]}"#,
            r#""fileDialogs":{"size":[980,640],"preview":true,"programs":[{"program":"app.exe","folders":["D:\\Work"]}]}"#,
        ] {
            assert!(json.contains(part), "{json}");
        }
        assert_eq!(load_persisted(&json), state);
    }
}
