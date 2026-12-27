use super::*;
use crate::process::is_admin;
use crate::security::{owner_sid, user_sid};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::time::Instant;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// Where the process that a test starts writes what it was given. It names the file in its environment.
const SAYS: &str = "GLINT_WIN_TEST_SAYS";

/// This program, for a script that hands on to it what it gets.
const PROGRAM: &str = "GLINT_WIN_TEST_PROGRAM";

/// What only administrators may write.
const FORBIDDEN: &str = r"C:\Windows\glint-win-test-ordinary.txt";

type Way = fn(Launch) -> io::Result<Started>;

/// As the standard library starts a program, and as it is started here. Both come to the same, but for the rights.
const WAYS: [(&str, Way); 2] = [("library", Launch::start), ("here", Launch::start_lowered)];

/// The process that the tests below start: not a test of its own, so it does nothing when run as one.
#[test]
#[ignore = "the process other tests start"]
fn says_what_it_was_given() {
    let Some(file) = env::var_os(SAYS) else {
        return;
    };
    let args: Vec<_> = env::args_os().skip_while(|arg| arg != "--").skip(1).collect();
    let has_written = fs::write(FORBIDDEN, "it could").is_ok();
    let _ = fs::remove_file(FORBIDDEN);
    let rights = (is_admin(), has_written);
    let said = format!("{args:?}\n{}\n{rights:?}", env::current_dir().unwrap().display());
    fs::write(file, said).unwrap();
}

/// A folder of its own for a test, deleted when dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("glint-win launch & {name} {}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What starts `program` with `args` in `folder`, without a window.
fn launch(program: impl Into<PathBuf>, args: &[&str], folder: &Folder) -> Launch {
    Launch {
        program: program.into(),
        args: args.iter().map(OsString::from).collect(),
        folder: Some(folder.0.clone()),
        flags: CREATE_NO_WINDOW.0,
        input: Stream::Nothing,
        output: Stream::Nothing,
        errors: Stream::Nothing,
        ..Launch::default()
    }
}

/// What Command Prompt does with `line`, which it gets as it is.
fn prompted(line: &str, folder: &Folder) -> Launch {
    Launch {
        rest: line.into(),
        ..launch(prompt().unwrap(), &["/d", "/c"], folder)
    }
}

/// All that `from` still has.
fn all(from: Option<Box<dyn Read + Send>>) -> String {
    let mut text = Vec::new();
    from.expect("a pipe").read_to_end(&mut text).unwrap();
    String::from_utf8_lossy(&text).into_owned()
}

/// The arguments with which the test program says what it was given.
const TO_SAY: [&str; 4] = [
    "--exact",
    "--ignored",
    "process::launch::tests::says_what_it_was_given",
    "--",
];

#[test]
fn a_program_and_a_script_get_each_argument_as_it_is() {
    let folder = Folder::new("args");
    let own = env::current_exe().unwrap();
    let script = folder.0.join("hand on.cmd");
    fs::write(&script, format!("@\"%{PROGRAM}%\" {} %*", TO_SAY.join(" "))).unwrap();
    let given = [
        "plain",
        "",
        "a b",
        r"C:\a b\",
        r"C:\a\",
        "\"",
        "say \"so\"",
        r#"\""#,
        "%PATH%",
        "100%",
        "%%x",
        "a&b|c>d<e^f",
        "(1);2,3=4",
        "!x!",
        "é漢字",
        "--exact",
        "tab\there",
    ];
    for (way, start) in WAYS {
        for is_script in [false, true] {
            let said = folder.0.join("said.txt");
            let before = if is_script { &[][..] } else { &TO_SAY };
            let start_it = Launch {
                env: vec![
                    (SAYS.into(), Some(said.clone().into())),
                    (PROGRAM.into(), Some(own.clone().into())),
                ],
                ..launch(
                    if is_script { &script } else { &own },
                    &[before, &given].concat(),
                    &folder,
                )
            };
            let ended = start(start_it).unwrap().child.wait().unwrap();
            assert!(ended.success(), "{way}, script {is_script}: {ended}");
            let text = fs::read_to_string(&said).unwrap();
            let lines: Vec<_> = text.lines().collect();
            assert_eq!(lines[0], format!("{given:?}"), "{way}, script {is_script}");
            assert_eq!(lines[1], folder.0.to_str().unwrap(), "{way}, script {is_script}");
            fs::remove_file(said).unwrap();
        }
    }
}

/// Beside an administrator, as CI is, that is more than what it has anyway.
#[test]
fn one_with_an_ordinary_programs_rights_has_no_more_and_owns_what_it_makes() {
    let folder = Folder::new("rights");
    let said = folder.0.join("said.txt");
    let start_it = Launch {
        env: vec![(SAYS.into(), Some(said.clone().into()))],
        ..launch(env::current_exe().unwrap(), &TO_SAY, &folder)
    };
    assert!(start_it.start_lowered().unwrap().child.wait().unwrap().success());
    let text = fs::read_to_string(&said).unwrap();
    assert_eq!(text.lines().nth(2), Some("(false, false)"));
    assert_eq!(owner_sid(&said).unwrap(), user_sid().unwrap());
}

#[test]
fn a_program_finds_the_same_in_its_environment_either_way() {
    let folder = Folder::new("env");
    let changes = [
        ("GLINT_WIN_B", Some("2")),
        ("GLINT_WIN_a", Some("1=1")),
        ("pathext", None),
    ];
    let of = |start: Way, is_env_bare: bool| {
        let env = changes.map(|(name, value)| (OsString::from(name), value.map(OsString::from)));
        let start_it = Launch {
            env: env.into(),
            is_env_bare,
            output: Stream::Pipe,
            ..prompted("set", &folder)
        };
        all(start(start_it).unwrap().output)
    };
    for is_bare in [false, true] {
        let [library, here] = WAYS.map(|(_, start)| of(start, is_bare));
        assert_eq!(library, here);
        assert!(here.contains("GLINT_WIN_a=1=1\r\nGLINT_WIN_B=2\r\n"), "{here}");
        assert_eq!(here.contains("USERPROFILE="), !is_bare, "{here}");
    }
}

#[test]
fn what_a_program_reads_and_writes_goes_where_it_should() {
    let folder = Folder::new("streams");
    for (way, start) in WAYS {
        let mut started = start(Launch {
            input: Stream::Pipe,
            output: Stream::Pipe,
            errors: Stream::Pipe,
            ..prompted("findstr b& echo wrong>&2& exit 7", &folder)
        })
        .unwrap();
        let mut input = started.input.take().unwrap();
        input.write_all(b"abc\r\nxyz\r\n").unwrap();
        drop(input);
        assert_eq!(all(started.output), "abc\r\n", "{way}");
        assert_eq!(all(started.errors), "wrong\r\n", "{way}");
        assert_eq!(started.child.wait().unwrap().code(), Some(7), "{way}");

        // Nothing to read ends at once, and two can go to one place.
        let (reads, writes) = io::pipe().unwrap();
        let started = start(Launch {
            output: Stream::To(writes.try_clone().unwrap().into()),
            errors: Stream::To(writes.into()),
            ..prompted("findstr b& echo one& echo two>&2", &folder)
        })
        .unwrap();
        assert!(started.input.is_none() && started.output.is_none() && started.errors.is_none());
        assert_eq!(all(Some(Box::new(reads))), "one\r\ntwo\r\n", "{way}");
    }
}

#[test]
fn a_program_runs_until_it_is_ended() {
    let folder = Folder::new("ended");
    for (way, start) in WAYS {
        let began = Instant::now();
        let child = start(prompted("ping -n 60 127.0.0.1", &folder)).unwrap().child;
        assert!(!child.has_ended(), "{way}");
        child.kill().unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1), "{way}");
        assert!(child.has_ended() && began.elapsed() < Duration::from_secs(40), "{way}");
        child.kill().expect("it has ended already");
    }
}

/// A handle that something else was to get would be held open as long as the program runs.
#[test]
fn a_program_gets_no_other_handle() {
    let folder = Folder::new("handles");
    let (mut reads, writes) = io::pipe().unwrap();
    // SAFETY: the pipe is open.
    unsafe {
        SetHandleInformation(
            HANDLE(writes.as_raw_handle()),
            HANDLE_FLAG_INHERIT.0,
            HANDLE_FLAG_INHERIT,
        )
    }
    .unwrap();
    let child = prompted("ping -n 60 127.0.0.1", &folder).start_lowered().unwrap().child;
    drop(writes);
    assert_eq!(reads.read(&mut [0]).unwrap(), 0);
    assert!(!child.has_ended());
    child.kill().unwrap();
}

/// Windows says that there is none with what is also this process's handle to itself. An administrator's would be one with
/// which the program could do all that an administrator can.
#[test]
fn a_stream_that_isnt_there_is_none_for_a_program() {
    for handle in [INVALID_HANDLE_VALUE, HANDLE::default()] {
        // SAFETY: neither is a handle that anything could close.
        let own = unsafe { BorrowedHandle::borrow_raw(handle.0) };
        assert!(shared(own).unwrap().is_none(), "{handle:?}");
    }
    let (reads, _writes) = io::pipe().unwrap();
    let copy = shared(reads.as_handle()).unwrap().expect("a pipe is one");
    assert_ne!(copy.as_raw_handle(), reads.as_raw_handle());
}

/// Glint has a window and no streams, so what it starts can have something to read and nothing to write to.
#[test]
fn a_script_runs_to_its_end_without_streams_to_write_to() {
    let folder = Folder::new("no output");
    let (script, said) = (folder.0.join("say.cmd"), folder.0.join("said.txt"));
    let lines = [
        "@echo off",
        "echo one| findstr o> %1",
        "(echo x> missing\\x.txt) 2>nul || echo two>> %1",
        "echo nobody hears this",
        "echo nor this>&2",
        "echo three>> %1",
    ];
    fs::write(&script, lines.join("\r\n")).unwrap();
    let new = New {
        program: wide_path(&prompt().unwrap()),
        line: text::script_line(&script, &[said.clone().into()], OsStr::new("")).unwrap(),
        folder: Some(text::ended(folder.0.as_os_str()).unwrap()),
        environment: text::environment(false, &[]).unwrap(),
        flags: CREATE_NO_WINDOW,
        streams: [Some(File::open(NOTHING).unwrap().into()), None, None],
    };
    let code = Child(new.process().unwrap()).wait().unwrap().code();
    let said = fs::read_to_string(&said).unwrap_or_default();
    assert_eq!((code, said.as_str()), (Some(0), "one\r\ntwo\r\nthree\r\n"));
}

#[test]
fn what_cant_be_started_says_why() {
    let folder = Folder::new("refused");
    let not_one = folder.0.join("text.txt");
    fs::write(&not_one, "text").unwrap();
    for program in [folder.0.join("missing.exe"), not_one] {
        let [library, here] = WAYS.map(|(_, start)| start(launch(&program, &[], &folder)).err().unwrap());
        assert_eq!(here.raw_os_error(), library.raw_os_error(), "{library} {here}");
    }
    let nowhere = Launch {
        folder: Some(folder.0.join("missing")),
        ..prompted("exit", &folder)
    };
    assert!(nowhere.start_lowered().is_err());
}
