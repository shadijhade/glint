use super::*;
use crate::updater::scoop;
use crate::updater::tests::temp_dir;
use std::time::Duration;

// ---- The installer's command line

fn parameters(relaunch: Relaunch) -> String {
    String::from_utf16(&installer_parameters(relaunch)).expect("utf-16")
}

/// Restart now's command line with `args` passed on to Glint.
fn quoted(args: &[&str]) -> String {
    let args: Vec<Vec<u16>> = args.iter().map(|arg| wide(arg)).collect();
    String::from_utf16(&command_line("/P", Some(&args))).expect("utf-16")
}

#[test]
fn the_installer_shows_its_progress_to_restart_now_and_is_silent_otherwise() {
    assert_eq!(parameters(Relaunch::Window), "/P /UPDATE /R /ARGS");
    assert_eq!(parameters(Relaunch::Tray), "/S /UPDATE /R /ARGS --tray");
    assert_eq!(parameters(Relaunch::No), "/S /UPDATE");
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
    assert!(super::runs(std::process::id(), &exe));
    assert!(!super::runs(std::process::id(), Path::new(r"C:\Windows\notepad.exe")));
    assert!(!super::runs(u32::MAX - 1, &exe), "no such process");
    // Nothing else runs this test program.
    assert!(!other_glints());
}

#[test]
fn the_helper_starts_with_no_window_in_the_folder_given() {
    let dir = temp_dir("spawn");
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
    let _ = std::fs::remove_dir_all(dir);
}
