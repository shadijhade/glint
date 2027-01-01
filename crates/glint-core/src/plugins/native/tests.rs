//! Signatures that a key of the tests' own made of [`PROGRAM`], for the plugin `theme-test` in its version 1.2.3. The
//! key signs nothing else: its secret half comes from a text that everybody can read (`scripts/sign-plugin.mjs`
//! says how such a signature is made).

use super::*;
use crate::ordinary;
use crate::testing::Scratch;
use glint_win::process::launch::Launch;
use std::sync::Barrier;
use std::thread;

/// The public half of the tests' key, as `update-pubkey.txt` has the one of Glint's updates.
pub(in crate::plugins) const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDA4MDcwNjA1MDQwMzAyMDEKUldRQkFnTUVCUVlIQ0ZvVndvbG5YRE5yem84dnpKSnhsanoxZm5ZVmw5V2NzMWhQcjlMc3g0b28K";
/// The public half of another key.
const OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDE4MTcxNjE1MTQxMzEyMTEKUldRUkVoTVVGUllYR0FIMDllVDZBREZRTHY4VmMzQUpuTkNoRStHcmtXMlBFWWVvNmozTXZmVEwK";
/// What stands for a program: it is never started.
pub(in crate::plugins) const PROGRAM: &str =
    "MZ: a program that the tests of Glint's plugins sign, and that never runs\n";
/// Of `theme-test/studio.exe@1.2.3`.
pub(in crate::plugins) const HELD: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRQkFnTUVCUVlIQ0dybUd4aThqYlFCR25nWGhpTXlYTzEyR295QWRnMVpLdVliLy96QWNCWEJTVG94WDkwOG9sYmpIQnZIdXpKNis3dFJmd2xSbUdUekMwQnRpWGVqNVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6dGhlbWUtdGVzdC9zdHVkaW8uZXhlQDEuMi4zCk5rYXZ0bklYMTI5RnJFWElHK2Z1ZnR0TmNObTZiM28zeUlRYW54MzVySXRjWlNpZmFhcSttTVUxc29IZEZSdGdpMi9wZUo0bGVndm1yYVVMYnc3TUJnPT0K";
/// [`HELD`] as minisign writes it.
const HELD_AS_TEXT: &str = "untrusted comment: signature of a test\nRUQBAgMEBQYHCGrmGxi8jbQBGngXhiMyXO12GoyAdg1ZKuYb//zAcBXBSToxX908olbjHBvHuzJ6+7tRfwlRmGTzC0BtiXej5QI=\ntrusted comment: timestamp:1798675200\tfile:theme-test/studio.exe@1.2.3\nNkavtnIX129FrEXIG+fufttNcNm6b3o3yIQanx35rItcZSifaaq+mMU1soHdFRtgi2/peJ4legvmraULbw7MBg==";
/// Of `theme-test/studio.exe@1.2.4`.
const OTHER_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRQkFnTUVCUVlIQ0dybUd4aThqYlFCR25nWGhpTXlYTzEyR295QWRnMVpLdVliLy96QWNCWEJTVG94WDkwOG9sYmpIQnZIdXpKNis3dFJmd2xSbUdUekMwQnRpWGVqNVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6dGhlbWUtdGVzdC9zdHVkaW8uZXhlQDEuMi40CjhsemE0WTNab3BmaEpGejE4YzdjM1BtT0htMWp2dW1CNEJEWlFUL0RxbUpuZjBtbEZWTEt3dUJXQUYzV1dGMnZ1YzF3b1ZCTEtGdGM3a2JTSGZIc0J3PT0K";
/// Of `theme-test/studio.exe@1.2.3`, and with `version:1.2.3` as the signature of an update has it.
const AS_UPDATE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRQkFnTUVCUVlIQ0dybUd4aThqYlFCR25nWGhpTXlYTzEyR295QWRnMVpLdVliLy96QWNCWEJTVG94WDkwOG9sYmpIQnZIdXpKNis3dFJmd2xSbUdUekMwQnRpWGVqNVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6dGhlbWUtdGVzdC9zdHVkaW8uZXhlQDEuMi4zCXZlcnNpb246MS4yLjMKMVJkUmlxVzlaUDUweGZnZWJqc25XdU0rdGpsQU9GdGhKdTBrelVwM1J3VVpDNkhoeUo2c3BBdWhkWnRxUHc1UDJmaWZGS1dpK1RPUy96bC9tZ09GQmc9PQo=";
/// Of `studio.exe` in the version 1.2.3, as an update is signed.
const OF_A_FILE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRQkFnTUVCUVlIQ0dybUd4aThqYlFCR25nWGhpTXlYTzEyR295QWRnMVpLdVliLy96QWNCWEJTVG94WDkwOG9sYmpIQnZIdXpKNis3dFJmd2xSbUdUekMwQnRpWGVqNVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6c3R1ZGlvLmV4ZQl2ZXJzaW9uOjEuMi4zCnRGTGo4bEhoZjlaRHgxSC9WUCtXR2FnaEdyQi9CUkx3OE50S0ttRy9ZbEp4TzZUQ0lMRWE1Z1lLSXV6ZTJQRGRDUmdMRVd4MWNBek5qRndlYWVCT0J3PT0K";
/// Of `other/studio.exe@1.2.3`.
const OTHER_PLUGIN: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRQkFnTUVCUVlIQ0dybUd4aThqYlFCR25nWGhpTXlYTzEyR295QWRnMVpLdVliLy96QWNCWEJTVG94WDkwOG9sYmpIQnZIdXpKNis3dFJmd2xSbUdUekMwQnRpWGVqNVFJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6b3RoZXIvc3R1ZGlvLmV4ZUAxLjIuMwo0QUVQWHRTbWdlc2VyMmd0NTFHVHh4NVZFbHZZVm9SdXoxcnFOV2RoN1JNTlJXazVGS2plOTM2OUpkelVMaDFDWnRBWXo0TDFna3hSUlNRKytxY1hEdz09Cg==";
/// Of `theme-test/studio.exe@1.2.3`, made with the other key.
const BY_OTHER: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBvZiBhIHRlc3QKUlVRUkVoTVVGUllYR0Z1Z1puR2taZnF4Q05EdGJNSnV5b3RTbWtEQmtvcFhPdnN0WmhuWjBxMjJyaTlGSnhoZlFWakNtMkgwNkNqRDVDNzlFcXpWSEV5Y204NXRaZFQzOWd3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4Njc1MjAwCWZpbGU6dGhlbWUtdGVzdC9zdHVkaW8uZXhlQDEuMi4zCmlmS0lUdzZic2huYTZkRWZUYklTVzRRejlOeUc5ZU9uam1jWWFWSERXbENuc3BvZkkvcTYvUzhxeEZ5T0ZOZHRyQWp2SDFQS0NVcVhWYnRack9nRkFnPT0K";

/// What a manifest has of a program that is called as the tests' is, with this signature.
fn native(sig: &str) -> Native {
    Native {
        exe: "studio.exe".into(),
        sig: sig.into(),
    }
}

/// The folder of the plugin `theme-test` in `scratch`, with a program in it that has this text.
fn folder_with(scratch: &Scratch, program: &str) -> PathBuf {
    let folder = scratch.path().join("theme-test");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("studio.exe"), program).unwrap();
    folder
}

/// The plugin `theme-test` in this version, whose code is the tests' program with this signature.
fn plugin(version: &str, sig: &str) -> Plugin {
    let manifest = format!(r#"{{"version": "{version}", "native": {{"exe": "studio.exe", "sig": "{sig}"}}}}"#);
    Plugin::read("theme-test", &manifest).expect("a plugin")
}

#[test]
fn a_program_runs_only_as_what_glints_makers_signed_it_as() {
    let scratch = Scratch::new("native signed");
    let folder = folder_with(&scratch, PROGRAM);
    let looked = |id: &str, version: &str, sig: &str, key: Option<&str>| {
        checked(&folder, id, Version::read(version), &native(sig), key).map(|bytes| bytes.len())
    };
    assert_eq!(looked("theme-test", "1.2.3", HELD, Some(KEY)), Ok(PROGRAM.len()));
    assert_eq!(
        looked("theme-test", "1.2.3", HELD_AS_TEXT, Some(KEY)),
        Ok(PROGRAM.len())
    );
    // A build without a key runs none.
    assert_eq!(looked("theme-test", "1.2.3", HELD, None), Err(Unsigned::NoKey));
    // Somebody else's signature, or none at all.
    for (sig, key) in [
        (BY_OTHER, KEY),
        (HELD, OTHER_KEY),
        (HELD, "RWQ="),
        ("RWQ=", KEY),
        ("untrusted comment: none", KEY),
        ("not base64", KEY),
    ] {
        let found = looked("theme-test", "1.2.3", sig, Some(key));
        assert_eq!(found, Err(Unsigned::DoesNotHold), "{sig}");
    }
    // Glint's makers signed it, as something else: an update has a version in its signature, and no plugin before the
    // name of its file.
    for (id, version, sig) in [
        ("theme-test", "1.2.4", HELD),
        ("theme-test", "", HELD),
        ("other", "1.2.3", HELD),
        ("theme-test", "1.2.3", OTHER_VERSION),
        ("theme-test", "1.2.3", OTHER_PLUGIN),
        ("theme-test", "1.2.3", AS_UPDATE),
        ("theme-test", "1.2.3", OF_A_FILE),
    ] {
        let found = looked(id, version, sig, Some(KEY));
        assert_eq!(found, Err(Unsigned::ForAnother), "{id} {version} {sig}");
    }
    // Windows finds the file by a name in other letters, and the signature is of one name.
    let other_letters = Native {
        exe: "Studio.exe".into(),
        sig: HELD.into(),
    };
    let found = checked(&folder, "theme-test", Version::read("1.2.3"), &other_letters, Some(KEY));
    assert_eq!(found, Err(Unsigned::ForAnother));

    let program = folder.join("studio.exe");
    fs::write(&program, PROGRAM.replace("never", "often")).unwrap();
    assert_eq!(
        looked("theme-test", "1.2.3", HELD, Some(KEY)),
        Err(Unsigned::DoesNotHold)
    );
    // More than any program of a plugin has isn't read to its end.
    File::create(&program).unwrap().set_len(LARGEST + 1).unwrap();
    assert_eq!(looked("theme-test", "1.2.3", HELD, Some(KEY)), Err(Unsigned::TooLarge));
    fs::remove_file(&program).unwrap();
    assert_eq!(looked("theme-test", "1.2.3", HELD, Some(KEY)), Err(Unsigned::Missing));
    fs::create_dir(&program).unwrap();
    let found = looked("theme-test", "1.2.3", HELD, Some(KEY));
    assert!(matches!(found, Err(Unsigned::Unreadable(_))), "{found:?}");
}

#[test]
fn what_was_found_of_a_program_is_remembered_while_its_file_looks_the_same() {
    let scratch = Scratch::new("native looked");
    let folder = folder_with(&scratch, PROGRAM);
    let program = folder.join("studio.exe");
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Ok(()));
    // The same file as another version's, or with another signature, is looked at anew.
    assert_eq!(holds(&folder, &plugin("1.2.4", HELD)), Err(Unsigned::ForAnother));
    assert_eq!(holds(&folder, &plugin("1.2.3", BY_OTHER)), Err(Unsigned::DoesNotHold));
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Ok(()));
    // A plugin whose code is a file has nothing to look at.
    let plain = Plugin::read("theme-test", r#"{"main": "main.ts"}"#).expect("a plugin");
    assert_eq!(holds(&folder, &plain), Ok(()));

    // Another program that looks the same from outside is told of as the one before. It doesn't start: all of it is
    // read then.
    let written = fs::metadata(&program).unwrap().modified().unwrap();
    fs::write(&program, PROGRAM.replace("never", "often")).unwrap();
    let file = OpenOptions::new().write(true).open(&program).unwrap();
    file.set_modified(written).unwrap();
    drop(file);
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Ok(()));
    let started = for_code_in(scratch.path(), &folder, &plugin("1.2.3", HELD));
    assert!(matches!(started, Err(Error::NotRead)), "{started:?}");

    fs::write(&program, "MZ: another program").unwrap();
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Err(Unsigned::DoesNotHold));
    // What isn't there may be there the next time.
    fs::remove_file(&program).unwrap();
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Err(Unsigned::Missing));
    fs::write(&program, PROGRAM).unwrap();
    assert_eq!(holds(&folder, &plugin("1.2.3", HELD)), Ok(()));
    let started = for_code_in(scratch.path(), &folder, &plugin("1.2.3", HELD)).expect("it is signed");
    assert_eq!(fs::read(started.program).unwrap(), PROGRAM.as_bytes());
}

#[test]
fn the_program_that_starts_is_glints_own_copy_of_what_was_looked_at() {
    let scratch = Scratch::new("native copy");
    let root = scratch.path().join("of Ada, (new) ä");
    let engine = in_place(&root, "studio.exe", PROGRAM.as_bytes()).unwrap();
    assert_eq!(fs::read(&engine.program).unwrap(), PROGRAM.as_bytes());
    assert!(engine.arguments.is_empty() && engine.environment.is_empty());
    // Nothing is beside it that it could load.
    let folder = engine.program.parent().unwrap().to_path_buf();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(folder.parent(), Some(real(&root).unwrap().as_path()));

    // While it is held, it stays what was looked at.
    assert!(fs::write(&engine.program, "other").is_err());
    assert!(fs::remove_file(&engine.program).is_err());
    assert!(fs::rename(&engine.program, folder.join("other.exe")).is_err());
    assert!(fs::rename(&folder, root.join("other")).is_err());
    let again = in_place(&root, "studio.exe", PROGRAM.as_bytes()).unwrap();
    assert_eq!(again.program, engine.program);
    let program = engine.program.clone();
    drop((engine, again));

    // Whatever another program did to the copy meanwhile.
    fs::write(&program, "MZ: something else").unwrap();
    let engine = in_place(&root, "studio.exe", PROGRAM.as_bytes()).unwrap();
    assert_eq!(engine.program, program);
    assert_eq!(fs::read(&program).unwrap(), PROGRAM.as_bytes());
    // Another program is in a folder of its own, even one that is called the same.
    let other = in_place(&root, "studio.exe", b"MZ: another program").unwrap();
    assert_ne!(other.program, program);
    assert_eq!(fs::read_dir(real(&root).unwrap()).unwrap().count(), 2);
}

/// The thumbnails of a folder ask for several things at once, the first time too.
#[test]
fn all_that_want_a_program_at_once_get_the_same_copy() {
    let scratch = Scratch::new("native at once");
    for round in 0..8 {
        let root = scratch.path().join(round.to_string());
        let begins = Barrier::new(6);
        let wants = || {
            begins.wait();
            in_place(&root, "studio.exe", PROGRAM.as_bytes())
        };
        let engines: Vec<io::Result<Engine>> = thread::scope(|scope| {
            let all: Vec<_> = (0..6).map(|_| scope.spawn(wants)).collect();
            all.into_iter().map(|one| one.join().unwrap()).collect()
        });
        let programs: Vec<PathBuf> = engines
            .iter()
            .map(|engine| engine.as_ref().unwrap().program.clone())
            .collect();
        assert!(programs.iter().all(|program| *program == programs[0]), "{programs:?}");
        assert_eq!(fs::read_dir(programs[0].parent().unwrap()).unwrap().count(), 1);
    }
}

/// Windows starts a program that somebody holds open against writing and deleting.
#[test]
fn a_program_that_is_held_as_it_is_starts() {
    let scratch = Scratch::new("native starts");
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let prompt = fs::read(windows.join("System32").join("cmd.exe")).unwrap();
    let mut engine = in_place(scratch.path(), "prompt.exe", &prompt).unwrap();
    assert!(fs::write(&engine.program, "other").is_err(), "it is held");
    engine.arguments = vec!["/d".into(), "/c".into(), "exit 7".into()];
    let started = ordinary::start(Launch { ..engine.launch() }).unwrap();
    assert_eq!(started.child.wait().unwrap().code(), Some(7));
}
