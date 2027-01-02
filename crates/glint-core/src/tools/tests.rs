use super::command_line::reason;
use super::download::{download, download_file};
use super::replace::{aside_of, fresh_folder, replace, sweep_in};
use super::status::{VERSION_FILE, older, recorded_version, version_args, version_in, waited};
use super::unpack::{place, unpack, unpack_tarball};
use super::winget::{self, bytes_of};
use super::*;
use crate::host::ipc::Channel;
use std::fs::{self, File};
use std::io::Write;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Two installs of one tool in one process download to different files: one removing its file must not
/// pull it from under the other.
#[test]
fn two_downloads_of_one_tool_do_not_share_a_file() {
    let dir = std::env::temp_dir();
    let (one, two) = (download_file(&dir, "jaq"), download_file(&dir, "jaq"));
    assert_ne!(one, two);
    assert_eq!(one.parent(), Some(dir.as_path()));
}

/// Two installs of one tool fill folders of their own: one removing its folder must not delete the other's
/// half-written files.
#[test]
fn two_installs_of_one_tool_stage_in_folders_of_their_own() {
    let dir = std::env::temp_dir().join(format!("glint-tools-staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let into = dir.join("tool");
    let (written, half) = std::sync::mpsc::channel();
    let both = std::sync::Barrier::new(2);
    let kept = AtomicBool::new(false);
    let into = &into;
    let both = &both;
    let kept = &kept;
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let filled = fresh_folder(into, |fresh| {
                fs::write(fresh.join("half.txt"), "half").unwrap();
                written.send(()).unwrap();
                both.wait();
                kept.store(fresh.join("half.txt").exists(), Ordering::Relaxed);
                Err(Error::Cancelled)
            });
            assert!(filled.is_err());
        });
        scope.spawn(move || {
            half.recv().unwrap();
            let filled = fresh_folder(into, |_fresh| {
                both.wait();
                Err(Error::Cancelled)
            });
            assert!(filled.is_err());
        });
    });
    let _ = fs::remove_dir_all(&dir);
    assert!(
        kept.load(Ordering::Relaxed),
        "a second install removed the first's half-written files"
    );
}

/// What an install leaves beside a tool is swept at the next start, under its own name and the older one.
#[test]
fn the_sweep_takes_an_installs_leftovers() {
    let dir = std::env::temp_dir().join(format!("glint-tools-sweep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let leftovers = ["pinger.new", "pinger.old", "pinger-1-0.new", "pinger-1-0.old"];
    for name in leftovers {
        fs::create_dir_all(dir.join(name)).unwrap();
    }
    sweep_in(&dir, Duration::ZERO);
    for name in leftovers {
        assert!(!dir.join(name).exists(), "{name} was not swept");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_update_is_offered_only_for_a_known_older_version() {
    assert!(older("0.16.3", "0.16.4"));
    assert!(older("0.9.10", "0.10.0"), "by number, not by text");
    assert!(!older("0.10.0", "0.9.10"));
    assert!(!older("0.19.1", "0.19.1"));
    assert!(!older("3.14", "3.13"), "a newer copy isn't offered the older pin");
    assert!(older("b5000", "b5454"), "build numbers");
    assert!(!older("b5454", "b5454"));
    assert!(older("13.6", "13.61"), "minor numbers are numbers too");
}

#[test]
fn asks_each_program_for_its_version_the_way_it_answers() {
    // 7-Zip says its version only when run with nothing.
    assert_eq!(version_args("7z"), Vec::<&str>::new());
    assert_eq!(version_args("7Z"), Vec::<&str>::new());
    assert_eq!(version_args("difft"), &["--version"]);
    assert_eq!(
        version_in("restic 0.19.1 compiled with go1.26.4 on windows/amd64").as_deref(),
        Some("0.19.1")
    );
    assert_eq!(
        version_in("version: 0.16.4\n commit: 0f5ac76d").as_deref(),
        Some("0.16.4")
    );
    assert_eq!(version_in("13.61").as_deref(), Some("13.61"));
    assert_eq!(
        version_in("\n7-Zip 26.06 (x64) : Copyright (c) 1999-2026 Igor Pavlov : 2026-11-06").as_deref(),
        Some("26.06")
    );
}

#[test]
fn a_downloaded_copy_says_its_version_from_the_file_glint_wrote() {
    let dir = std::env::temp_dir().join(format!("glint-tools-version-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join("jaq.exe");
    fs::write(&program, b"not a program").unwrap();
    assert_eq!(recorded_version(&program), None);
    fs::write(dir.join(VERSION_FILE), "2.0.0\r\n").unwrap();
    assert_eq!(recorded_version(&program).as_deref(), Some("2.0.0"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_running_tool_is_updated_and_its_old_copy_swept_later() {
    let dir = std::env::temp_dir().join(format!("glint-tools-running-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let into = dir.join("pinger");
    fs::create_dir_all(&into).unwrap();
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    fs::copy(Path::new(&system).join(r"System32\PING.EXE"), into.join("pinger.exe")).unwrap();
    fs::write(into.join("old.txt"), "old").unwrap();
    // The old copy runs while the new one goes in, as FFmpeg making a copy would.
    let mut running = Command::new(into.join("pinger.exe"))
        .args(["-n", "6", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let fresh = dir.join("pinger.new");
    fs::create_dir_all(&fresh).unwrap();
    fs::write(fresh.join("pinger.exe"), b"the new program").unwrap();
    fs::write(fresh.join(VERSION_FILE), "2.0").unwrap();
    replace(&into, &fresh).unwrap();
    assert_eq!(fs::read(into.join("pinger.exe")).unwrap(), b"the new program");
    assert!(
        !into.join("old.txt").exists(),
        "the old copy's other files went aside too"
    );
    assert!(!fresh.exists());
    assert!(running.try_wait().unwrap().is_none(), "the old copy kept running");
    running.kill().unwrap();
    let _ = running.wait();
    // What couldn't be deleted while it ran goes at the next start.
    sweep_in(&dir, Duration::ZERO);
    assert!(!aside_of(&fresh).exists());
    assert!(into.join("pinger.exe").exists(), "the new copy stays");
    let _ = fs::remove_dir_all(&dir);
}

/// A wait that fails ends the program too: it is killed and reaped, not left running.
#[test]
fn a_failed_wait_ends_the_program() {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut child = Command::new(Path::new(&system).join(r"System32\PING.EXE"))
        .args(["-n", "30", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let ended = waited(&mut child, deadline, |_| Err(io::Error::other("wait failed")));
    assert!(!ended);
    let left = child.try_wait().unwrap().is_none();
    if left {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert!(!left, "a wait error left the program running");
}

#[test]
fn reads_versions_from_what_tools_say() {
    assert_eq!(
        version_in("ripgrep 15.2.0 (rev 4519153e5e)\n\nfeatures:+pcre2").as_deref(),
        Some("15.2.0")
    );
    assert_eq!(version_in("fd 10.5.0").as_deref(), Some("10.5.0"));
    assert_eq!(
        version_in("Difftastic 0.71.0 (built with rustc 1.91.0)").as_deref(),
        Some("0.71.0")
    );
    assert_eq!(version_in("yr v1.22.0").as_deref(), Some("1.22.0"));
    assert_eq!(
        version_in("tokei 12.1.2 compiled with serialization support: json").as_deref(),
        Some("12.1.2")
    );
    assert_eq!(
        version_in("ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright (c) 2000-2026 the FFmpeg developers")
            .as_deref(),
        Some("9.0.2")
    );
    assert_eq!(
        version_in("uv 0.13.6 (a1b2c3d4e 2026-10-27)").as_deref(),
        Some("0.13.6")
    );
    assert_eq!(version_in("usage: tool [options]"), None);
    // Bug: an FFmpeg built from its newest source was said to have the version of its compiler.
    let newest =
        "ffmpeg version N-119000-g0a1b2c3d4e Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc 16.2.0";
    assert_eq!(version_in(newest), None);
}

#[test]
fn reads_bytes_from_winget_progress_bars() {
    assert_eq!(
        bytes_of("██████████████▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒  2.00 MB / 4.00 MB"),
        Some((2 << 20, 4 << 20))
    );
    assert_eq!(bytes_of("████████  512 KB / 1.00 MB"), Some((512 << 10, 1 << 20)));
    assert_eq!(bytes_of("Successfully verified installer hash"), None);
}

/// Every tool installs on a PC without winget too: from a release on GitHub, pinned by its SHA-256,
/// whose program (and what it needs beside it) Glint knows how to take out.
#[test]
fn every_tool_installs_without_winget() {
    for tool in TOOLS.iter().chain([&ENGINE]) {
        let release = &tool.release;
        let github = release.url.starts_with("https://github.com/") && release.url.contains("/releases/download/");
        assert!(github, "{}'s release is on GitHub", tool.id);
        assert!(
            release.url.contains(release.version),
            "{}'s address is its version's",
            tool.id
        );
        assert!(
            release.sha256.len() == 64 && release.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "{}'s SHA-256",
            tool.id
        );
        let exe = has_extension(release.url, "exe");
        // An .exe that names a member is a 7z self-extractor (7-Zip's installer), unpacked by Glint.
        let self_extractor = exe && !release.member.is_empty();
        let program = exe && !self_extractor;
        assert!(
            exe || has_extension(release.url, "zip") || release.url.ends_with(".tar.gz"),
            "{}'s download is a program, a zip or a tarball",
            tool.id
        );
        assert_eq!(
            release.member.is_empty(),
            program,
            "{}: an archive names its program, a program needs no name",
            tool.id
        );
        assert!(
            release.member.is_empty() || has_extension(release.member, "exe"),
            "{}'s member is a program",
            tool.id
        );
        assert!(
            release
                .with
                .iter()
                .all(|m| !program && (has_extension(m, "exe") || has_extension(m, "dll") || m.ends_with('/'))),
            "{}'s other files (programs, the DLLs it loads, a folder it needs) come from its archive",
            tool.id
        );
    }
}

/// The installer's Extra tools page (crates/glint/installer/tools.nsh) lists every tool that doesn't come with
/// Glint, with its program and package folder as here, plus instant search.
#[test]
fn the_installer_offers_every_tool() {
    let rows: Vec<Vec<&str>> = include_str!("../../../glint/installer/tools.nsh")
        .lines()
        .filter_map(|line| line.trim().strip_prefix("!insertmacro ${ROW} "))
        .map(|row| {
            // index id "Name" group kind exe package \
            let (start, rest) = row.split_once(" \"").expect("a name in quotes");
            let (_, rest) = rest.split_once("\" ").expect("a name in quotes");
            start
                .split(' ')
                .chain(rest.split(' ').filter(|word| *word != "\\"))
                .collect()
        })
        .collect();
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row[0], i.to_string(), "{}'s index", row[1]);
    }
    let mut offered: Vec<(&str, &str, &str, &str)> = rows.iter().map(|row| (row[1], row[3], row[4], row[5])).collect();
    let mut expected = vec![("instant-search", "service", "\"\"", "\"\"")];
    expected.extend(
        TOOLS
            .iter()
            .filter(|tool| !tool.bundled)
            .map(|tool| (tool.id, "tool", tool.exe, tool.package)),
    );
    offered.sort_unstable();
    expected.sort_unstable();
    assert_eq!(
        offered, expected,
        "installer/tools.nsh's rows (id, kind, program, package) differ from TOOLS"
    );
}

/// Bug: an FFmpeg that another program had brought along without its ffprobe was said to be ready, and nothing of Glint's
/// could use it.
#[test]
fn an_ffmpeg_lacks_its_ffprobe_until_that_is_on_the_pc() {
    let release = |id: &str| &get(id).expect("a tool").release;
    let dir = std::env::temp_dir().join(format!("glint-tools-lacking-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join("ffmpeg.exe");
    fs::write(&program, b"ffmpeg").unwrap();
    assert_eq!(release("ffmpeg").lacking(&program, |_| false), Some("ffprobe.exe"));
    // Anywhere on the PC is as good.
    assert_eq!(release("ffmpeg").lacking(&program, |name| name == "ffprobe"), None);
    fs::write(dir.join("ffprobe.exe"), b"ffprobe").unwrap();
    assert_eq!(release("ffmpeg").lacking(&program, |_| false), None);
    // 7-Zip's library isn't looked for: of a program of Scoop's, only a stand-in is on the PATH.
    assert_eq!(release("7zip").lacking(&dir.join("7z.exe"), |_| false), None);
    fs::remove_dir_all(&dir).unwrap();
}

/// Another Deno that is on the PC is the person's own, and a plugin that may start that isn't given Glint's.
#[test]
fn what_runs_plugins_is_the_one_that_glint_downloaded() {
    assert!(get("deno").is_some_and(|tool| std::ptr::eq(tool, &raw const ENGINE)));
    assert!(by_exe("deno").is_none());
    assert!(ENGINE.located().is_none(), "there is no folder for tools in tests");
}

#[test]
fn every_tool_has_its_own_name_and_program() {
    let all: Vec<_> = TOOLS.iter().chain([&ENGINE]).collect();
    for (i, tool) in all.iter().enumerate() {
        assert!(
            all[i + 1..]
                .iter()
                .all(|other| other.id != tool.id && other.exe != tool.exe),
            "{} is listed twice",
            tool.id
        );
        assert_eq!(
            tool.package,
            tool.package.to_ascii_lowercase(),
            "{}'s package folder is matched in lowercase",
            tool.id
        );
    }
}

/// A tool's use names the command as the menus do, so a reader can find it.
#[test]
fn a_tools_use_names_its_command_as_the_menus_do() {
    let difft = TOOLS
        .iter()
        .find(|tool| tool.id == "difftastic")
        .expect("difftastic is offered");
    assert!(difft.used_for.contains("Compare files"), "{}", difft.used_for);
}

#[test]
fn says_why_an_install_failed() {
    use std::os::windows::process::ExitStatusExt;
    let winget = winget::failed("No package found matching input criteria.", ExitStatus::from_raw(1));
    let failed = Error::AllFailed(vec![Error::WrongChecksum("FFmpeg"), winget]);
    assert_eq!(
        failed.to_string(),
        "The download didn't match FFmpeg's published checksum, so it was thrown away; \
             then winget couldn't install it: No package found matching input criteria."
    );
    // winget's own codes as people look them up.
    let stopped = |code: u32| winget::failed("", ExitStatus::from_raw(code)).to_string();
    assert_eq!(stopped(0x8A15_0014), "winget stopped with exit code 0x8a150014");
    assert_eq!(stopped(2), "winget stopped with exit code 2");
    // The installer's own words for two of them.
    assert_eq!(reason(&Error::Unknown("nope".into())), "No tool is called nope");
    assert_eq!(
        reason(&Error::Cancelled),
        "it stopped making progress, so it was stopped"
    );
    assert_eq!(reason(&Error::NoDataFolder), "Glint's data folder isn't available");
    // The installer reads them in English, whatever language the interface speaks.
    assert_eq!(
        glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || reason(&Error::NoDataFolder)),
        "Glint's data folder isn't available"
    );
}

/// Glint's words for an install, update or removal that failed are in the interface's language. What winget, the
/// HTTP client and Windows say goes in as they say it.
#[test]
fn why_an_install_failed_is_said_in_the_interfaces_language() {
    use super::download::client;
    use glint_model::i18n::{Language, speaking};
    let http = || {
        client(false)
            .expect("an HTTP client")
            .get("not an address")
            .build()
            .expect_err("no request is made to it")
    };
    let said = speaking(Language::Pseudo, || {
        [
            Error::Unknown("nope".into()),
            Error::NotInstalled("FFmpeg"),
            Error::NotFound("FFmpeg"),
            Error::AllFailed(vec![Error::NoArchive, Error::NoDataFolder]),
            Error::NoDataFolder,
            Error::Unreachable {
                name: "FFmpeg",
                error: http(),
            },
            Error::Refused {
                name: "FFmpeg",
                error: http(),
            },
            Error::BrokeOff {
                name: "FFmpeg",
                error: http(),
            },
            Error::TooBig("FFmpeg"),
            Error::GrewTooBig("FFmpeg"),
            Error::WrongChecksum("FFmpeg"),
            Error::NoArchive,
            Error::NotInDownload("ffmpeg.exe".into()),
            Error::FileTooBig("ffmpeg.exe".into()),
            Error::InUse(io::Error::from_raw_os_error(32)),
            Error::NotDownloaded("FFmpeg"),
            Error::NotRemoved {
                name: "FFmpeg",
                error: io::Error::from_raw_os_error(5),
            },
        ]
        .map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let windows = io::Error::other("Access is denied.");
    assert_eq!(
        speaking(Language::Pseudo, || Error::Io(windows).to_string()),
        "Access is denied."
    );
    assert_eq!(speaking(Language::Pseudo, || Error::Cancelled.to_string()), "cancelled");
}

/// What winget printed goes in a sentence of Glint's, in the interface's language, as does the code it stopped with.
#[test]
fn why_winget_failed_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    use std::os::windows::process::ExitStatusExt;
    let said = speaking(Language::Pseudo, || {
        winget::failed("No package found matching input criteria.", ExitStatus::from_raw(1)).to_string()
    });
    assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
    assert!(said.contains("No package found matching input criteria."), "{said}");
    let stopped = speaking(Language::Pseudo, || {
        winget::failed("", ExitStatus::from_raw(1)).to_string()
    });
    assert!(stopped.starts_with('[') && stopped.ends_with(']'), "{stopped}");
}

#[test]
fn unpacks_only_the_program_and_replaces_the_old_copy() {
    let dir = std::env::temp_dir().join(format!("glint-tools-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("difftastic")).unwrap();
    fs::write(dir.join("difftastic").join("old.txt"), "old").unwrap();
    let zip_path = dir.join("release.zip");
    let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("difft-1.0/difft.exe", options).unwrap();
    zip.write_all(b"the program").unwrap();
    zip.start_file("difft-1.0/../../evil.exe", options).unwrap();
    zip.write_all(b"not wanted").unwrap();
    zip.finish().unwrap();
    unpack(
        &zip_path,
        &[("difft-1.0\\difft.exe", "difft.exe")],
        &dir.join("difftastic"),
    )
    .unwrap();
    assert_eq!(
        fs::read(dir.join("difftastic").join("difft.exe")).unwrap(),
        b"the program"
    );
    assert!(
        !dir.join("difftastic").join("old.txt").exists(),
        "the old copy's folder was replaced"
    );
    assert!(!dir.join("evil.exe").exists() && !std::env::temp_dir().join("evil.exe").exists());
    let missing = unpack(&zip_path, &[("missing.exe", "x.exe")], &dir.join("x"));
    assert!(matches!(missing, Err(Error::NotInDownload(name)) if name == "missing.exe"));
    assert!(
        !fs::read_dir(&dir)
            .unwrap()
            .any(|entry| has_extension(entry.unwrap().file_name(), "new")),
        "a folder that couldn't be filled is removed"
    );
    // A program and what it needs beside it (FFmpeg's ffprobe), and nothing else.
    let ffmpeg = dir.join("ffmpeg.zip");
    let mut zip = zip::ZipWriter::new(File::create(&ffmpeg).unwrap());
    for name in ["ffmpeg", "ffprobe", "ffplay"] {
        zip.start_file(format!("ffmpeg-9.0/bin/{name}.exe"), options).unwrap();
        zip.write_all(name.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    unpack(
        &ffmpeg,
        &[
            ("ffmpeg-9.0/bin/ffmpeg.exe", "ffmpeg.exe"),
            ("ffmpeg-9.0/bin/ffprobe.exe", "ffprobe.exe"),
        ],
        &dir.join("ffmpeg"),
    )
    .unwrap();
    assert_eq!(fs::read(dir.join("ffmpeg").join("ffmpeg.exe")).unwrap(), b"ffmpeg");
    assert_eq!(fs::read(dir.join("ffmpeg").join("ffprobe.exe")).unwrap(), b"ffprobe");
    assert!(!dir.join("ffmpeg").join("ffplay.exe").exists());
    // A release that's the program itself (jaq's) goes in the same way.
    fs::write(dir.join("jaq-x86_64-pc-windows-msvc.exe"), b"jaq").unwrap();
    place(
        &dir.join("jaq-x86_64-pc-windows-msvc.exe"),
        &dir.join("difftastic"),
        "jaq",
    )
    .unwrap();
    assert_eq!(fs::read(dir.join("difftastic").join("jaq.exe")).unwrap(), b"jaq");
    assert!(!dir.join("difftastic").join("difft.exe").exists());
    // A tarball: "./prog.exe" in it, gzip-compressed.
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(4);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, "./prog.exe", &b"prog"[..]).unwrap();
    let mut gz = flate2::write::GzEncoder::new(
        File::create(dir.join("prog-win.tar.gz")).unwrap(),
        flate2::Compression::default(),
    );
    gz.write_all(&tar.into_inner().unwrap()).unwrap();
    gz.finish().unwrap();
    unpack_tarball(
        &dir.join("prog-win.tar.gz"),
        &[("prog.exe", "prog.exe")],
        &dir.join("prog"),
    )
    .unwrap();
    assert_eq!(fs::read(dir.join("prog").join("prog.exe")).unwrap(), b"prog");
    let missing = unpack_tarball(&dir.join("prog-win.tar.gz"), &[("other.exe", "y.exe")], &dir.join("y"));
    assert!(matches!(missing, Err(Error::Tar(archive::MemberError::NotFound(name))) if name == "other.exe"));
    fs::remove_dir_all(&dir).unwrap();
}

/// Every pinned release downloads, matches its SHA-256 and unpacks to its program. About 400 MB, so
/// only when asked, after changing a pin: cargo test --lib -- --ignored `pinned_releases`
#[test]
#[ignore = "downloads about 400 MB"]
fn pinned_releases_download_and_unpack() {
    let dir = std::env::temp_dir().join(format!("glint-releases-{}", std::process::id()));
    set_dir(dir.join("tools"));
    let quiet = Channel::new(|_| Ok(()));
    let only = std::env::var("TOOLS").ok();
    let failed: Vec<String> = TOOLS
        .iter()
        .chain([&ENGINE])
        .filter(|tool| only.as_deref().is_none_or(|ids| ids.split(',').any(|id| id == tool.id)))
        .filter_map(|tool| {
            let stop = AtomicBool::new(false);
            let program = folder_of(tool.id).map(|folder| folder.join(format!("{}.exe", tool.exe)));
            match crate::host::async_runtime::block_on(download(tool, &stop, &quiet)) {
                Ok(()) if program.is_some_and(|p| p.is_file()) => None,
                Ok(()) => Some(format!("{}: no {}.exe after unpacking", tool.id, tool.exe)),
                Err(e) => Some(format!("{}: {e}", tool.id)),
            }
        })
        .collect();
    let _ = fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{failed:#?}");
}

/// An install's stage is said in the interface's language in the window, and in English, as ASCII, to the installer
/// that ran `tools install`.
#[test]
fn an_install_says_its_stage_in_the_interfaces_language_and_in_english_to_the_installer() {
    use super::installs::Stage;
    use glint_model::i18n::{Language, speaking};
    let stages = [
        Stage::Downloading,
        Stage::Unpacking,
        Stage::TryingWinget,
        Stage::DownloadingWithWinget,
        Stage::InstallingWithWinget,
    ];
    for stage in stages {
        let said = speaking(Language::Pseudo, || stage.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(stage.english().is_ascii(), "{}", stage.english());
        assert_eq!(speaking(Language::Pseudo, || stage.english()), stage.english());
    }
}
