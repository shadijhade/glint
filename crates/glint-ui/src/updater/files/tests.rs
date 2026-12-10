use super::*;
use crate::updater::tests::{INSTALLER, PUBKEY, SIG_GOOD, temp_dir, version};
use crate::updater::{RELEASES, scoop};

#[test]
fn download_names_are_safe_exe_names() {
    assert_eq!(
        file_name("https://x/releases/download/v1/Glint_1.0.0_x64-setup.exe"),
        "Glint_1.0.0_x64-setup.exe"
    );
    assert_eq!(file_name("https://x/a/b.exe?token=1"), "b.exe");
    assert_eq!(file_name("https://x/a/..%2f..%2fevil"), "2f..2fevil.exe");
    assert_eq!(file_name("https://x/"), "Glint-setup.exe");
    assert_eq!(file_name("https://x/a/.."), "Glint-setup.exe");
    assert_eq!(file_name("https://x/a/setup"), "setup.exe");
}

#[test]
fn a_piece_that_cannot_go_into_the_part_says_why() {
    let dir = temp_dir("part");
    let (progress, _heard) = async_channel::unbounded();
    let mut target = Target::new(&dir, "Glint-setup.exe");
    assert!(matches!(
        target.take(Piece::Bytes(b"MZ"), &progress),
        Err(PartError::NotStarted)
    ));
    let too_big = Piece::Start {
        from: 0,
        total: Some(MAX_INSTALLER + 1),
    };
    assert!(matches!(target.take(too_big, &progress), Err(PartError::TooBig)));
    // An earlier try kept 2 bytes, not the 10 this one takes up from.
    std::fs::write(dir.join("Glint-setup.exe.part"), b"MZ").expect("write");
    let resume = Piece::Start {
        from: 10,
        total: Some(20),
    };
    assert!(matches!(target.take(resume, &progress), Err(PartError::Resume)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_part_that_cannot_be_flushed_to_disk_says_so() {
    let dir = temp_dir("flush");
    let part = dir.join("Glint-setup.exe.part");
    std::fs::write(&part, b"MZ").expect("a part");
    // A handle that may only read can't be flushed.
    let file = std::fs::File::open(&part).expect("the part");
    let mut target = Target::written(&dir, "Glint-setup.exe", file, 2);
    assert!(matches!(target.close(), Err(PartError::Flush(_))));
    assert!(matches!(target.close(), Ok(None)), "closed once");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_already_gone_counts_as_removed_and_one_that_stays_is_named() {
    let dir = temp_dir("remove");
    assert!(remove(&dir.join("gone.exe")).is_ok());
    let stuck = dir.join("Glint-setup.exe.part");
    std::fs::create_dir(&stuck).expect("a folder in the part's place");
    let error = remove(&stuck).expect_err("a folder isn't removed as a file");
    assert_eq!(error.path, stuck);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clearing_a_download_tries_every_file_it_left() {
    let dir = temp_dir("clear");
    let name = "Glint-setup.exe";
    std::fs::create_dir(dir.join(format!("{name}.part"))).expect("a folder in the part's place");
    std::fs::write(dir.join(name), b"MZ").expect("the checked file");
    std::fs::write(dir.join(READY_FILE), b"{}").expect("its record");
    let error = clear_download(&dir, name).expect_err("the part stays");
    assert_eq!(error.path, dir.join(format!("{name}.part")));
    assert!(!dir.join(name).exists() && !dir.join(READY_FILE).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sweep_removes_only_old_glint_update_folders() {
    let dir = temp_dir("sweep");
    let ours = dir.join(format!("{WORK_PREFIX}1-2"));
    let theirs = dir.join("something-else");
    std::fs::create_dir_all(&ours).expect("dir");
    std::fs::create_dir_all(&theirs).expect("dir");
    std::fs::write(ours.join("setup.exe"), b"MZ").expect("write");
    sweep(&dir, Duration::from_secs(3600));
    assert!(ours.exists(), "a fresh folder stays");
    sweep(&dir, Duration::ZERO);
    assert!(!ours.exists());
    assert!(theirs.exists(), "folders that are not ours stay");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_updates_folder_keeps_a_newer_checked_update_a_fresh_part_and_scoops_files() {
    let dir = temp_dir("keep");
    let name = "Glint_0.99.0_x64-setup.exe";
    let url = format!("{RELEASES}/download/v0.99.0/{name}");
    std::fs::write(dir.join(name), INSTALLER).expect("write");
    let record = ReadyRecord {
        version: "0.99.0".into(),
        file: name.into(),
        url: url.clone(),
        signature: SIG_GOOD.into(),
    };
    std::fs::write(dir.join(READY_FILE), serde_json::to_string(&record).unwrap()).unwrap();
    std::fs::write(dir.join("Glint_1.0.0_x64-setup.exe.part"), b"MZ half").unwrap();
    std::fs::write(dir.join(scoop::RESULT), "{}").unwrap();
    std::fs::write(dir.join("Glint_0.98.0_x64-setup.exe"), b"MZ the one installed before").unwrap();
    let kept = keep_or_clear(&dir, &version("0.9.5"), PUBKEY).expect("the checked update stays");
    assert_eq!(kept.1, dir.join(name));
    for stays in [name, READY_FILE, "Glint_1.0.0_x64-setup.exe.part", scoop::RESULT] {
        assert!(dir.join(stays).exists(), "{stays} should stay");
    }
    assert!(
        !dir.join("Glint_0.98.0_x64-setup.exe").exists(),
        "an old setup program goes"
    );
    // Once that version runs, its setup program and record go.
    assert_eq!(keep_or_clear(&dir, &version("0.99.0"), PUBKEY), None);
    assert!(!dir.join(name).exists() && !dir.join(READY_FILE).exists());
    // A file that no longer matches its signature isn't kept either.
    std::fs::write(dir.join(name), b"MZ swapped").unwrap();
    std::fs::write(dir.join(READY_FILE), serde_json::to_string(&record).unwrap()).unwrap();
    assert_eq!(keep_or_clear(&dir, &version("0.9.5"), PUBKEY), None);
    assert!(!dir.join(name).exists());
    let _ = std::fs::remove_dir_all(dir);
}
