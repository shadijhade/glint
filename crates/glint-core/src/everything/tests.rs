//! Everything's part of folder sizes, and what Settings says of it, against a stand-in.

use super::stand_in::{Known, Reply, StandIn, World};
use super::*;
use crate::testing::Scratch;
use std::fs;

fn known(path: &str, dir: bool, size: u64) -> Known {
    Known {
        path: path.trim_end_matches('\\').to_owned(),
        dir,
        size,
        modified: 133_500_000_000_000_000,
        attrs: 0,
    }
}

/// A folder with two folders and a file in it, and what an Everything that has it knows.
fn a_folder(name: &str) -> (Scratch, String, Vec<Known>) {
    let scratch = Scratch::new(name);
    for (folder, size) in [("Photos", 700), ("Музыка", 250)] {
        fs::create_dir(scratch.path().join(folder)).unwrap();
        fs::write(scratch.path().join(folder).join("one.bin"), vec![0; size]).unwrap();
    }
    fs::write(scratch.path().join("note.txt"), [0; 50]).unwrap();
    let real = real_path(scratch.path().to_str().unwrap()).unwrap();
    let files = vec![
        known(&real, true, 1000),
        known(&joined(&real, "Photos"), true, 700),
        known(&joined(&real, "Музыка"), true, 250),
        known(&joined(&real, "note.txt"), false, 50),
    ];
    (scratch, real, files)
}

fn sorted(sizes: Option<Sizes>) -> Option<Sizes> {
    sizes.map(|mut sizes| {
        sizes.folders.sort();
        sizes
    })
}

#[test]
fn a_folders_sizes_come_from_everything() {
    let (scratch, _, files) = a_folder("everything-sizes");
    let stand_in = StandIn::start(World {
        files,
        ..World::default()
    });
    // However the folder is written.
    let written = scratch.path().to_str().unwrap();
    for path in [written.to_owned(), written.to_uppercase(), format!("{written}\\")] {
        let sizes = sorted(sizes_behind(&stand_in.door, &path)).unwrap();
        assert_eq!(sizes.total, 1000);
        assert_eq!(sizes.folders, [("Photos".to_owned(), 700), ("Музыка".to_owned(), 250)]);
    }
}

#[test]
fn half_an_answer_is_none() {
    let (scratch, real, files) = a_folder("everything-half");
    let path = scratch.path().to_str().unwrap();
    let without = |name: &str| {
        let name = joined(&real, name);
        files
            .iter()
            .filter(|file| file.path != name)
            .cloned()
            .collect::<Vec<_>>()
    };
    let bigger = || {
        let mut files = without("Photos");
        files.push(known(&joined(&real, "Photos"), true, 1001));
        files
    };
    // A folder that is new, sizes that aren't in its index, and a folder that is bigger than the one it is in.
    let worlds = [
        World {
            files: without("Photos"),
            ..World::default()
        },
        World {
            files: files.clone(),
            knows_sizes: false,
            ..World::default()
        },
        World {
            files: bigger(),
            ..World::default()
        },
        World {
            files: files.clone(),
            instead: |ask, _| (ask == 8).then(|| Reply::Say(vec![(200, vec![0; 4])])),
            ..World::default()
        },
        World {
            files: files.clone(),
            instead: |ask, _| (ask == 18).then_some(Reply::Silence),
            ..World::default()
        },
        World {
            files,
            instead: |ask, _| (ask == 18).then(|| Reply::Say(vec![(200, vec![7; 3])])),
            ..World::default()
        },
    ];
    for (number, world) in worlds.into_iter().enumerate() {
        let stand_in = StandIn::start(world);
        assert_eq!(sizes_behind(&stand_in.door, path), None, "{number}");
    }
}

#[test]
fn a_link_in_a_folder_isnt_counted() {
    let (scratch, _, files) = a_folder("everything-link");
    let elsewhere = Scratch::new("everything-link-to");
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([scratch.path().join("Linked"), elsewhere.path().to_owned()])
        .output()
        .unwrap();
    assert!(made.status.success());
    let stand_in = StandIn::start(World {
        files,
        ..World::default()
    });
    let sizes = sorted(sizes_behind(&stand_in.door, scratch.path().to_str().unwrap())).unwrap();
    assert_eq!(sizes.folders.first(), Some(&("Linked".to_owned(), 0)));
    assert_eq!(sizes.folders.len(), 3);
}

#[test]
fn settings_say_where_it_stands() {
    let drive = DriveLetters::now().iter().next().unwrap();
    let world = || World {
        files: vec![known(&format!("{drive}:"), true, 5000)],
        ..World::default()
    };
    let stand_in = StandIn::start(world());
    let ready = info(&stand_in.door);
    assert!(matches!(ready.state, State::Ready));
    assert_eq!(ready.version.as_deref(), Some("1.5.0.1423"));
    assert_eq!(ready.program, std::env::current_exe().ok(), "whoever serves the pipe");
    assert_eq!((ready.drives, ready.knows_sizes), (vec![format!("{drive}:")], true));

    let stand_in = StandIn::start(World {
        knows_sizes: false,
        ..world()
    });
    assert!(!info(&stand_in.door).knows_sizes);

    let stand_in = StandIn::start(World {
        instead: |ask, _| (ask == 8).then(|| Reply::Say(vec![(200, vec![0; 4])])),
        ..world()
    });
    let reading = info(&stand_in.door);
    assert!(matches!(reading.state, State::Reading) && reading.drives.is_empty() && !reading.knows_sizes);

    let stand_in = StandIn::start(World {
        instead: |_, _| Some(Reply::Silence),
        ..world()
    });
    assert!(matches!(info(&stand_in.door).state, State::Failed(Failure::Silent)));

    let stand_in = StandIn::start(World {
        instead: |_, _| Some(Reply::Say(vec![(500, Vec::new())])),
        ..world()
    });
    assert!(matches!(
        info(&stand_in.door).state,
        State::Failed(Failure::Refused(500))
    ));

    let door = stand_in.door.clone();
    drop(stand_in);
    let gone = info(&door).state;
    assert!(
        matches!(gone, State::Away | State::TooOld | State::Failed(_)),
        "{gone:?}"
    );
}

/// Serves the folder in `GLINT_EVERYTHING` as Everything would, under its own name, for `GLINT_EVERYTHING_SECONDS`: for a
/// look at the window. Everything mustn't run then.
#[test]
#[ignore = "for a look at the window"]
fn serves_a_folder_as_everything_would() {
    let folder = std::env::var("GLINT_EVERYTHING").unwrap();
    let seconds = std::env::var("GLINT_EVERYTHING_SECONDS").unwrap().parse().unwrap();
    let mut files = Vec::new();
    add(Path::new(&folder), &mut files);
    // Whatever is above it too, with the size of what is in it.
    let size = files.last().unwrap().size;
    files.extend(
        Path::new(&folder)
            .ancestors()
            .skip(1)
            .map(|above| known(above.to_str().unwrap(), true, size)),
    );
    let session = glint_win::process::session().unwrap();
    let _task = StandIn::serve(
        &format!(r"\\.\pipe\Everything IPC Session {session}"),
        World {
            files,
            ..World::default()
        },
    );
    std::thread::sleep(std::time::Duration::from_secs(seconds));
}

/// Puts what is in `folder` into `files`, and then the folder itself. Its size.
fn add(folder: &Path, files: &mut Vec<Known>) -> u64 {
    use std::os::windows::fs::MetadataExt;
    let mut size = 0;
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let meta = entry.metadata().unwrap();
        if meta.is_dir() {
            size += add(&entry.path(), files);
        } else {
            size += meta.len();
            files.push(Known {
                modified: meta.last_write_time(),
                attrs: meta.file_attributes(),
                ..known(entry.path().to_str().unwrap(), false, meta.len())
            });
        }
    }
    let meta = fs::metadata(folder).unwrap();
    files.push(Known {
        modified: meta.last_write_time(),
        attrs: meta.file_attributes(),
        ..known(folder.to_str().unwrap(), true, size)
    });
    size
}
