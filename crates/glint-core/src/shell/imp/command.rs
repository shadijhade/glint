//! Starting the commands a person added to the right-click menus (`glint_model::custom`), and those of plugins.

use super::super::Error;
use super::open::CREATE_NEW_CONSOLE;
use crate::ordinary;
use glint_model::custom::{self, CustomCommand, Run, Target, TooManyRuns};
use glint_win::process::launch::Launch;
use std::ffi::{OsStr, OsString};
use std::iter::once;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The extensions of what starts by its name alone, in the order a prompt tries them.
const RUNNABLE: [&str; 4] = ["com", "exe", "bat", "cmd"];

/// The longest command line Windows takes, in UTF-16 units.
const LONGEST_LINE: usize = 32_767;

/// The longest line Command Prompt takes, less the words it starts a script with. Past it, its window opens, says so
/// and closes before that can be read.
const LONGEST_PROMPT_LINE: usize = 8_191 - 41;

/// Runs `command` on `targets`. What it starts is left running, whatever becomes of Glint. `plugin` is the folder of the
/// plugin that it is a command of, if it is one's.
///
/// # Errors
///
/// When there are too many targets, or its program can't be found or started. Runs after one that fails aren't started.
pub(crate) fn run_custom_command(
    command: &CustomCommand,
    targets: &[Target],
    plugin: Option<&Path>,
) -> Result<(), Error> {
    let runs = custom::runs(command, targets, plugin).map_err(|TooManyRuns| Error::TooManyRuns)?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let name = command.program_in(plugin);
    let Some(program) = find_program(&name, &path) else {
        return Err(Error::NoProgram(name));
    };
    for run in &runs {
        let launch = Launch {
            flags: CREATE_NEW_CONSOLE,
            ..launch_for(&program, command, run)?
        };
        let started = match plugin {
            Some(_) => ordinary::start(launch),
            None => launch.start(),
        };
        started.map_err(|error| Error::Program {
            name: name.clone(),
            error,
        })?;
    }
    Ok(())
}

/// The program `name` is at a prompt: the one at that path, or for a name alone the first in `path`, the folders on the
/// PATH. Either can leave its extension out, as `code` does for VS Code's `code.cmd`. A path that isn't whole names
/// none: it would be looked for wherever Glint was started.
pub(crate) fn find_program(name: &str, path: &[PathBuf]) -> Option<PathBuf> {
    // Command Prompt takes a `/` in its own path for the start of a switch.
    let name = name.replace('/', r"\");
    let written = Path::new(&name);
    let runs_as_it_is = written
        .extension()
        .is_some_and(|own| RUNNABLE.iter().any(|extension| own.eq_ignore_ascii_case(extension)));
    let extensions = if runs_as_it_is { &[] } else { RUNNABLE.as_slice() };
    // A whole path stays itself in any folder.
    let anywhere = [PathBuf::new()];
    let is_name = written.file_name() == Some(written.as_os_str());
    let folders = if is_name { path } else { &anywhere };
    let with_extension = folders.iter().flat_map(|folder| {
        extensions
            .iter()
            .map(|extension| folder.join(format!("{name}.{extension}")))
    });
    // A file without one comes after them all: beside `code.cmd` there is a `code` for other shells.
    with_extension
        .chain(folders.iter().map(|folder| folder.join(&name)))
        .find(|file| file.is_absolute() && file.is_file())
}

/// What starts `program`, the one of `command`, as `run` says.
///
/// # Errors
///
/// When its line would be longer than the program can be given, or it would start in another folder than it should.
fn launch_for(program: &Path, command: &CustomCommand, run: &Run) -> Result<Launch, Error> {
    let is_prompt = program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"));
    let is_script = program
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bat") || extension.eq_ignore_ascii_case("cmd"));
    let by_prompt = is_prompt || is_script;
    // Instead of a network folder, Command Prompt starts in Windows' own, and says so in a window that may close at once.
    let starts_elsewhere = by_prompt && run.folder.as_os_str().as_encoded_bytes().starts_with(br"\\");
    if starts_elsewhere && !command.has_paths() {
        return Err(Error::PromptInNetworkFolder);
    }
    // With command extensions off, the `%` of a name can't be kept from starting a variable, so it would run as one.
    let extensions_off = is_prompt && run.args.iter().any(|arg| arg.eq_ignore_ascii_case("/E:OFF"));
    if extensions_off && run.needs_extensions() {
        return Err(Error::PromptNeedsExtensions);
    }
    // Each word has a space before it and can have quotes around it. A script's `%` is passed on as `%%cd:~,%`.
    let length_of = |word: &OsStr| {
        let percents = word.encode_wide().filter(|unit| *unit == u16::from(b'%')).count();
        word.encode_wide().count() + 3 + if is_script { 7 * percents } else { 0 }
    };
    let length: usize = once(program.as_os_str())
        .chain(run.args.iter().map(OsString::as_os_str))
        .chain(once(run.prompt_line.as_os_str()))
        .map(length_of)
        .sum();
    let longest = if by_prompt { LONGEST_PROMPT_LINE } else { LONGEST_LINE };
    if length > longest {
        return Err(Error::LongCommandLine);
    }
    let its_own_line = is_prompt && names_its_own_line(&run.prompt_line);
    let env = its_own_line.then(|| (ITS_OWN_LINE.into(), Some("cmd.exe".into())));
    Ok(Launch {
        program: program.into(),
        args: run.args.clone(),
        rest: run.prompt_line.clone(),
        folder: Some(run.folder.clone()),
        env: env.into_iter().collect(),
        ..Launch::default()
    })
}

/// The variable in which Command Prompt has the line it was started with, unless there is an ordinary one of that name.
const ITS_OWN_LINE: &str = "CMDCMDLINE";

/// Whether `line` has [`ITS_OWN_LINE`] in it, as no name has by chance. Command Prompt reads a part of its line twice in
/// a `for /f`, a `cmd /c` or a pipe, and then fills in the variables of a name as well. Most do no harm there, but the
/// quotes in this one end those around the name: what comes after an `&` in it would run.
fn names_its_own_line(line: &OsStr) -> bool {
    let line = line.to_ascii_uppercase();
    let name = ITS_OWN_LINE.as_bytes();
    line.as_encoded_bytes().windows(name.len()).any(|part| part == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::name_with;
    use glint_model::plugins::Plugin;
    use glint_win::process::launch::{Started, Stream};
    use std::process::ExitStatus;
    use std::{fs, io};

    /// Keeps a console program's window off the screen.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// A folder of this test's own, with an `&` in its name, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-R&D-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: impl AsRef<Path>, text: &str) -> Target {
            let path = self.0.join(name);
            fs::write(&path, text).unwrap();
            Target { path, is_folder: false }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn custom(program: impl Into<String>, args: &[&str]) -> CustomCommand {
        CustomCommand {
            program: program.into(),
            args: args.iter().map(ToString::to_string).collect(),
            ..CustomCommand::default()
        }
    }

    /// What `run_custom_command` starts for `targets`, in one run.
    fn launch_of(program: &str, args: &[&str], targets: &[Target]) -> Launch {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path: Vec<PathBuf> = std::env::split_paths(&path).collect();
        let found = find_program(program, &path).expect("it is there");
        let custom = custom(program, args);
        let runs = custom::runs(&custom, targets, None).expect("few enough");
        launch_for(&found, &custom, &runs[0]).expect("it can run")
    }

    /// How what `launch` says has ended, once `start` has started it out of sight.
    fn end_of(launch: Launch, start: fn(Launch) -> io::Result<Started>) -> ExitStatus {
        let started = start(Launch {
            flags: CREATE_NO_WINDOW,
            input: Stream::Nothing,
            output: Stream::Nothing,
            errors: Stream::Nothing,
            ..launch
        });
        started.expect("it starts").child.wait().expect("it ends")
    }

    /// Runs `program` as `run_custom_command` does, and waits for it to end.
    fn run(program: &str, args: &[&str], targets: &[Target]) {
        let ended = end_of(launch_of(program, args, targets), Launch::start);
        assert!(ended.success(), "{program} {args:?} {targets:?}: {ended}");
    }

    fn read(dir: &TempDir, name: &str) -> String {
        fs::read_to_string(dir.0.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    #[test]
    fn it_starts_in_the_folder_the_command_is_for() {
        let dir = TempDir::new("folder");
        let inside = dir.0.join("sub folder");
        fs::create_dir(&inside).unwrap();
        let file = dir.file("a.txt", "");
        run("cmd", &["/C", "echo started>here.txt"], &[file]);
        assert_eq!(read(&dir, "here.txt").trim(), "started");
        let folder = Target {
            path: inside,
            is_folder: true,
        };
        run(
            "cmd.exe",
            &["/C", "echo inside>here.txt"],
            std::slice::from_ref(&folder),
        );
        assert_eq!(read(&dir, r"sub folder\here.txt").trim(), "inside");
        let slashed = std::env::var("ComSpec").unwrap().replace('\\', "/");
        run(&slashed, &["/C", "echo slashed>here.txt"], &[folder]);
        assert_eq!(read(&dir, r"sub folder\here.txt").trim(), "slashed");
    }

    /// Command Prompt ended a command at the `&` of a name and ran what came after it, in quotes too where a variable
    /// it filled in had some.
    #[test]
    fn command_prompt_gets_every_name_whole() {
        let dir = TempDir::new("prompt");
        dir.file("my copy.cmd", "@copy %1 %2 >nul");
        let names = [
            "a&md ran&.txt",
            "%CMDCMDLINE%&md ran&.txt",
            "b^(1);2,3=4.txt",
            "%TEMP% 100% % d.txt",
            "ملف.txt",
        ];
        for name in names
            .map(OsString::from)
            .into_iter()
            .chain([name_with("a", 0xD800, "b.txt")])
        {
            let file = dir.file(&name, "kept");
            for copy in [
                "copy {path} copied.txt >nul",
                "type {path}>copied.txt",
                r#""type {path} > copied.txt""#,
                "cd /d {folder}&&type {name} >copied.txt",
                r#"type "{folder}\{name}" > "copied.txt""#,
                r#""{folder}\my copy.cmd" {name} copied.txt"#,
                r#"""{folder}\my copy.cmd" "{name}" "copied.txt"""#,
            ] {
                run("cmd.exe", &["/C", copy], std::slice::from_ref(&file));
                assert_eq!(read(&dir, "copied.txt"), "kept", "{name:?} {copy}");
                fs::remove_file(dir.0.join("copied.txt")).unwrap();
            }
        }
        assert!(!dir.0.join("ran").exists());
        let drive = Target {
            path: r"C:\".into(),
            is_folder: true,
        };
        let says_where = format!(
            r#"cd /d {{folder}} && dir /b /ad {{folder}} >nul && cd>"{}""#,
            dir.0.join("where.txt").display()
        );
        run("cmd.exe", &["/C", &says_where], &[drive]);
        assert_eq!(read(&dir, "where.txt").trim(), r"C:\");
    }

    /// The command in a `for /f` is read twice, and a variable in a name filled in the second time. The quotes in
    /// `%CMDCMDLINE%` let what came after them run.
    #[test]
    fn a_name_made_to_run_something_runs_nothing_where_it_is_read_twice() {
        let dir = TempDir::new("twice");
        let file = dir.file("%cmdcmdline%&md ran&.txt", "kept");
        for line in [
            "for /f %l in ('type {name}') do @echo %l",
            "cmd /c type {name}",
            "cmd /c type {name} | findstr .",
            "type {path} | findstr .",
        ] {
            let launch = launch_of("cmd.exe", &["/C", line], std::slice::from_ref(&file));
            end_of(launch, Launch::start);
            assert!(!dir.0.join("ran").exists(), "{line}");
        }
    }

    #[test]
    fn a_script_gets_every_name_whole_and_is_found_without_its_extension() {
        let dir = TempDir::new("script");
        dir.file("keep it.cmd", "@copy %1 copied.txt >nul");
        let script = dir.0.join("keep it");
        for name in ["a&b.txt", "a b.txt", "100%.txt"] {
            let file = dir.file(name, name);
            run(script.to_str().unwrap(), &["{path}"], &[file]);
            assert_eq!(read(&dir, "copied.txt"), name);
        }
    }

    /// The folder has an `&` in its name, and a script is run by Command Prompt.
    #[test]
    fn a_plugins_own_program_is_found_in_its_folder_and_told_where_that_is() {
        let dir = TempDir::new("plugin");
        dir.file("where am i.cmd", "@echo %1>%2");
        let command = custom("{plugin}/where am i.cmd", &["{plugin}/data", "{parent}/told.txt"]);
        let plugin = Some(dir.0.as_path());
        let program = find_program(&command.program_in(plugin), &[]).expect("it is there");
        assert_eq!(program, dir.0.join("where am i.cmd"));
        let runs = custom::runs(&command, &[dir.file("a.txt", "")], plugin).expect("few enough");
        let launch = launch_for(&program, &command, &runs[0]).expect("it can run");
        assert!(end_of(launch, ordinary::start).success());
        assert_eq!(read(&dir, "told.txt").trim(), format!(r#""{}/data""#, dir.0.display()));

        let missing = custom("{plugin}/no such.exe", &[]);
        assert!(matches!(
            run_custom_command(&missing, &[], plugin),
            Err(Error::NoProgram(name)) if name == format!("{}/no such.exe", dir.0.display())
        ));
    }

    /// The first is the line docs/plugins.md has. Command Prompt takes a `/` in the path of a script for a switch.
    #[test]
    fn a_plugins_script_runs_from_a_line_of_command_prompts() {
        let dir = TempDir::new("plugin-line");
        let plugin = dir.0.join("R&D tools");
        fs::create_dir(&plugin).unwrap();
        for script in ["make list.cmd", "list.cmd"] {
            fs::write(plugin.join(script), "@echo %1>told.txt").unwrap();
        }
        let file = [dir.file("a b.txt", "")];
        let prompt = find_program("cmd.exe", &[r"C:\Windows\System32".into()]).expect("it is there");
        for (line, runs) in [
            (r#"cmd.exe /C \"{plugin}\\make list.cmd\" {folder}"#, true),
            (r"cmd.exe /C {plugin}\\list.cmd {folder}", true),
            ("cmd.exe /C {plugin}/list.cmd {folder}", false),
        ] {
            let manifest = format!(r#"{{"commands": [{{"label": "List", "run": "{line}"}}]}}"#);
            let read = Plugin::read("tools", &manifest).expect("a manifest without a fault");
            let command = &read.commands[0].command;
            let filled = custom::runs(command, &file, Some(&plugin)).expect("few enough");
            let launch = launch_for(&prompt, command, &filled[0]).expect("it can run");
            end_of(launch, ordinary::start);
            let told = fs::read_to_string(dir.0.join("told.txt")).ok();
            let folder = runs.then(|| format!(r#""{}""#, dir.0.display()));
            assert_eq!(told.as_deref().map(str::trim), folder.as_deref(), "{line}");
            let _ = fs::remove_file(dir.0.join("told.txt"));
        }
    }

    #[test]
    fn a_program_is_found_as_at_a_prompt() {
        let dir = TempDir::new("find");
        // VS Code's folder on the PATH has both: `code` is a script for other shells.
        for name in ["code", "code.cmd", "tool.v2.exe", "notes.txt"] {
            dir.file(name, "");
        }
        let path = [PathBuf::from("."), dir.0.clone()];
        let found = |name: &str| find_program(name, &path);
        let there = |name: &str| Some(dir.0.join(name));
        assert_eq!(found("code"), there("code.cmd"));
        assert_eq!(found("CODE.CMD"), there("CODE.CMD"));
        assert_eq!(found("tool.v2"), there("tool.v2.exe"));
        assert_eq!(
            found("notes.txt"),
            there("notes.txt"),
            "Windows says what is wrong with it"
        );
        assert_eq!(found("missing"), None);
        let whole = |name: &str| dir.0.join(name).into_os_string().into_string().unwrap();
        assert_eq!(found(&whole("code")), there("code.cmd"));
        assert_eq!(
            found(&whole("missing.cmd")),
            None,
            "Command Prompt would start without it"
        );
        assert_eq!(found(r".\code.cmd"), None);
        assert_eq!(found(""), None);
    }

    #[test]
    fn a_folders_programs_go_before_those_of_the_folders_after_it() {
        let dir = TempDir::new("order");
        for folder in ["first", "second"] {
            fs::create_dir(dir.0.join(folder)).unwrap();
        }
        for name in [
            r"first\build.cmd",
            r"second\build.exe",
            r"first\edit",
            r"second\edit.bat",
        ] {
            dir.file(name, "");
        }
        let path = ["first", "second"].map(|folder| dir.0.join(folder));
        let found = |name: &str| find_program(name, &path);
        assert_eq!(found("build"), Some(dir.0.join(r"first\build.cmd")));
        assert_eq!(
            found("edit"),
            Some(dir.0.join(r"second\edit.bat")),
            "a file without an extension may be no program at all"
        );
    }

    /// Command Prompt can't start in a network folder: it says so in a window that closes, and starts in C:\Windows.
    #[test]
    fn what_command_prompt_runs_in_a_network_folder_has_to_be_told_where_its_items_are() {
        let runs = |program: &str, args: &[&str], folder: &str| {
            let command = custom(program, args);
            let run = Run {
                args: Vec::new(),
                prompt_line: OsString::new(),
                folder: folder.into(),
            };
            match launch_for(Path::new(program), &command, &run) {
                Ok(_) => true,
                Err(Error::PromptInNetworkFolder) => false,
                Err(other) => panic!("{other}"),
            }
        };
        for folder in [r"\\nas\media", r"\\wsl.localhost\Ubuntu\home"] {
            assert!(!runs("cmd.exe", &["/K", "git status"], folder));
            assert!(!runs(r"C:\nodejs\npm.cmd", &["install"], folder));
            assert!(!runs("cmd.exe", &["/C", "del {names}"], folder));
            assert!(runs("cmd.exe", &["/K", "pushd {folder} && git status"], folder));
            assert!(runs(r"C:\code.cmd", &["{path}"], folder));
            assert!(runs("git.exe", &["status"], folder), "any other program can");
        }
        assert!(runs("cmd.exe", &["/K", "git status"], r"D:\work"));
    }

    #[test]
    fn what_cant_run_says_why_and_starts_nothing() {
        let dir = TempDir::new("refused");
        let file = dir.file("a.txt", "");
        let run = |command: &CustomCommand, targets: &[Target]| run_custom_command(command, targets, None).unwrap_err();
        let missing = custom("glint-has-no-such-program", &[]);
        assert!(matches!(
            run(&missing, std::slice::from_ref(&file)),
            Error::NoProgram(name) if name == "glint-has-no-such-program"
        ));
        let not_one = custom(file.path.to_str().unwrap(), &[]);
        assert!(
            matches!(run(&not_one, std::slice::from_ref(&file)), Error::Program { name, .. } if name == not_one.program)
        );

        // Each would leave its mark in the folder.
        let many = vec![file; 4_000];
        let long = custom("cmd.exe", &["/C", "echo.>ran.txt", "{paths}"]);
        assert!(matches!(run(&long, &many), Error::LongCommandLine));
        let each = CustomCommand {
            repeat: custom::Repeat::Each,
            ..custom("cmd.exe", &["/C", "echo.>ran.txt"])
        };
        assert!(matches!(run(&each, &many), Error::TooManyRuns));
        assert!(!dir.0.join("ran.txt").exists());
    }

    #[test]
    fn command_prompt_reads_fewer_characters_than_windows_passes_on() {
        let run = |args: usize, prompt_line: usize| Run {
            args: vec!["x".repeat(args).into()],
            prompt_line: "x".repeat(prompt_line).into(),
            folder: PathBuf::new(),
        };
        let fits = |program: &str, run: &Run| launch_for(Path::new(program), &custom(program, &[]), run).is_ok();
        assert!(fits(r"C:\code.exe", &run(32_000, 0)) && !fits(r"C:\code.exe", &run(32_767, 0)));
        for program in [r"C:\code.cmd", r"C:\code.BAT"] {
            assert!(
                fits(program, &run(8_000, 0)) && !fits(program, &run(8_191, 0)),
                "{program}"
            );
        }
        assert!(fits(r"C:\Windows\CMD.exe", &run(2, 8_000)) && !fits(r"C:\Windows\CMD.exe", &run(2, 8_191)));
    }

    /// The `%` of a name is passed on to a script as eight characters: its window opened and closed, and nothing ran.
    #[test]
    fn a_script_gets_as_many_names_as_fit_with_their_percent_signs_written_out() {
        let dir = TempDir::new("percents");
        dir.file("count.cmd", "@echo %~nx1>first.txt");
        let script = dir.0.join("count").into_os_string().into_string().unwrap();
        let named = |count: usize| -> Vec<Target> {
            let name = |n: usize| dir.0.join(format!("{n:03}%%%%%%%%%%.txt"));
            let target = |n| Target {
                path: name(n),
                is_folder: false,
            };
            (0..count).map(target).collect()
        };
        let path = find_program(&script, &[]).expect("it is there");
        let command = custom(&*script, &["{names}"]);
        let fits = |count: usize| {
            let run = custom::runs(&command, &named(count), None).expect("one run").remove(0);
            launch_for(&path, &command, &run).is_ok()
        };
        let most = (1..500).take_while(|count| fits(*count)).count();
        assert!(most > 50, "{most}");
        run(&script, &["{names}"], &named(most));
        assert_eq!(read(&dir, "first.txt").trim(), "000%%%%%%%%%%.txt");
    }

    /// The escape that keeps a `%` in a name whole starts a variable with command extensions off, so the command is
    /// refused rather than run as something else.
    #[test]
    fn a_percent_name_is_refused_where_command_extensions_are_off() {
        let prompt = Path::new("cmd.exe");
        let named = Target {
            path: r"D:\100% done.txt".into(),
            is_folder: false,
        };
        let check = |switches: &[&str], target: &Target| {
            let command = custom("cmd.exe", &[switches, &["/C", "echo {name}"]].concat());
            let run = custom::runs(&command, std::slice::from_ref(target), None)
                .expect("one run")
                .remove(0);
            launch_for(prompt, &command, &run)
        };
        assert!(matches!(check(&["/E:OFF"], &named), Err(Error::PromptNeedsExtensions)));
        // With extensions on, or a name with no `%`, it runs.
        assert!(check(&["/E:ON"], &named).is_ok());
        assert!(check(&[], &named).is_ok());
        let plain = Target {
            path: r"D:\plain.txt".into(),
            is_folder: false,
        };
        assert!(check(&["/E:OFF"], &plain).is_ok());
    }
}
