#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;
use crate::updater::scoop;
use crate::updater::tests::Scratch;
use glint_win::sync::NamedMutex;
use std::path::PathBuf;
use std::time::Duration;

/// The name `head`, then the unpaired surrogate `unit`, then `tail`, which Windows allows and a `String` can't hold.
fn name_with(head: &str, unit: u16, tail: &str) -> OsString {
    let units: Vec<u16> = head.encode_utf16().chain([unit]).chain(tail.encode_utf16()).collect();
    OsString::from_wide(&units)
}

fn parameters(relaunch: Relaunch) -> String {
    String::from_utf16(&installer_parameters(relaunch, None)).expect("utf-16")
}

/// Restart now's command line with `args` passed on to Glint.
fn quoted(args: &[&str]) -> String {
    let args: Vec<Vec<u16>> = args.iter().map(|arg| wide(arg)).collect();
    String::from_utf16(&command_line("/P", Some(&args), None)).expect("utf-16")
}

#[test]
fn the_installer_shows_its_progress_to_restart_now_and_is_silent_otherwise() {
    assert_eq!(parameters(Relaunch::Window), "/P /UPDATE /R /ARGS");
    assert_eq!(parameters(Relaunch::Tray), "/S /UPDATE /R /ARGS --tray");
    assert_eq!(parameters(Relaunch::No), "/S /UPDATE");
}

#[test]
fn a_portable_copys_folder_comes_last_and_without_quotes() {
    let parameters = |relaunch, folder: &OsStr| installer_parameters(relaunch, Some(Path::new(folder)));
    let said = |relaunch, folder: &str| String::from_utf16(&parameters(relaunch, OsStr::new(folder))).expect("utf-16");
    assert_eq!(
        said(Relaunch::Window, r"E:\Apps (mine)\Glint"),
        r"/P /UPDATE /UNPACK /R /ARGS /D=E:\Apps (mine)\Glint\glint-update"
    );
    assert_eq!(
        said(Relaunch::Tray, r"\\nas\tools\Glint"),
        r"/S /UPDATE /UNPACK /R /ARGS --tray /D=\\nas\tools\Glint\glint-update"
    );
    // At the top of a stick.
    assert_eq!(said(Relaunch::No, r"E:\"), r"/S /UPDATE /UNPACK /D=E:\glint-update");
    let odd = name_with(r"E:\Glint", 0xD800, "");
    assert!(parameters(Relaunch::No, &odd).contains(&0xD800), "as Windows has it");
}

#[test]
fn restart_arguments_are_quoted_the_way_nsis_wants() {
    assert_eq!(quoted(&["C:\\Photos"]), "/P /UPDATE /R /ARGS C:\\Photos");
    assert_eq!(
        quoted(&["C:\\My Folder\\"]),
        "/P /UPDATE /R /ARGS \"C:\\My Folder\\\\\""
    );
    // A slash would be read as one of the installer's own switches.
    assert_eq!(quoted(&["/x"]), "/P /UPDATE /R /ARGS \"/x\"");
    assert_eq!(quoted(&[""]), "/P /UPDATE /R /ARGS \"\"");
    assert_eq!(quoted(&["a\"b"]), "/P /UPDATE /R /ARGS a\\\"b");
    assert_eq!(quoted(&["one", "two words"]), "/P /UPDATE /R /ARGS one \"two words\"");
    // Arabic and spaces survive.
    assert_eq!(quoted(&["C:\\ملفات و صور"]), "/P /UPDATE /R /ARGS \"C:\\ملفات و صور\"");
}

#[test]
fn a_process_is_matched_by_the_program_it_runs() {
    let exe = std::env::current_exe().expect("this test's program");
    assert!(runs(std::process::id(), &exe));
    assert!(!runs(std::process::id(), Path::new(r"C:\Windows\notepad.exe")));
    assert!(!runs(u32::MAX - 1, &exe), "no such process");
    // Nothing else runs this test program.
    assert!(!other_glints());
}

/// An agent can keep one for as long as it is open itself, and no update would ever install.
#[test]
fn a_glint_that_serves_an_agent_is_not_waited_for() {
    let exe = std::env::current_exe().expect("this test's program");
    let all = process::running().expect("a list");
    let this = all.iter().find(|one| one.id == std::process::id());
    let this = this.expect("it runs");
    for me in [this.id, this.parent_id] {
        assert!(!is_other(this, me, &exe), "itself, or one that it started");
    }
    let me = u32::MAX - 1;
    assert!(is_other(this, me, &exe));
    let mark = NamedMutex::create(&format!(r"Local\Glint agent {}", this.id)).expect("Windows has room for it");
    assert!(!is_other(this, me, &exe));
    drop(mark);
    assert!(is_other(this, me, &exe));
}

#[test]
fn program_names_are_the_same_in_any_case() {
    assert!(same_name(OsStr::new("Glint.exe"), OsStr::new("GLINT.EXE")));
    assert!(same_name(OsStr::new("Ünïcode.exe"), OsStr::new("üNÏCODE.EXE")));
    assert!(!same_name(OsStr::new("Glint.exe"), OsStr::new("Glint2.exe")));
    assert!(same_name(
        &name_with("glint", 0xD800, ".exe"),
        &name_with("GLINT", 0xD800, ".EXE")
    ));
}

#[test]
fn program_names_that_differ_in_an_unpaired_surrogate_are_two() {
    // As text, each holds U+FFFD in place of its surrogate, and they would be one name.
    let name = name_with("glint", 0xD800, ".exe");
    assert!(!same_name(&name, &name_with("glint", 0xDC00, ".exe")));
    assert!(!same_name(&name, OsStr::new("glint\u{FFFD}.exe")));
}

#[test]
fn a_program_is_the_same_file_whatever_the_case_of_its_path() {
    let dir = Scratch::new("same-program");
    let file = dir.join("Glint.exe");
    std::fs::write(&file, b"MZ").expect("write");
    let same = same_program(&file, &dir.join("GLINT.EXE"));
    let other = same_program(&file, &dir.join("Other.exe"));
    assert!(same);
    assert!(!other);
}

#[test]
fn paths_that_cant_be_resolved_differ_in_every_unit_but_the_case_of_ascii_letters() {
    let missing = std::env::temp_dir().join(format!("glint-updater-no-such-folder-{}", std::process::id()));
    assert!(same_program(&missing.join("Glint.exe"), &missing.join("GLINT.EXE")));
    // As text, each holds U+FFFD in place of its surrogate, and they would be one path.
    let one = missing.join(name_with("glint", 0xD800, ".exe"));
    let other = missing.join(name_with("glint", 0xDC00, ".exe"));
    assert!(!same_program(&one, &other));
    assert!(!same_program(&one, &PathBuf::from(one.to_string_lossy().into_owned())));
}

#[test]
fn the_helper_starts_with_no_window_in_the_folder_given() {
    let dir = Scratch::new("spawn");
    let marker = dir.join("ran.txt");
    let script = format!(
        "Set-Content -LiteralPath '{}' -Value (Get-Location).Path",
        marker.display()
    );
    let args: Vec<OsString> = ["-NoProfile", "-NonInteractive", "-Command", &script]
        .iter()
        .map(OsString::from)
        .collect();
    Windows
        .spawn_hidden(&scoop::powershell(), &args, &dir)
        .expect("it starts");
    // A minute: on a busy machine PowerShell can take more than ten seconds to start.
    for _ in 0..1200 {
        if marker.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(200));
    let said = std::fs::read_to_string(&marker).expect("the helper ran");
    assert_eq!(
        Path::new(said.trim()).canonicalize().ok(),
        dir.canonicalize().ok(),
        "in the updates folder, never in Scoop's"
    );
}
