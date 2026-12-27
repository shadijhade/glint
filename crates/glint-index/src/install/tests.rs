use super::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

#[test]
fn an_explicit_sid_is_the_user_who_is_signed_in() {
    let signed_in = "S-1-5-21-1-2-3-1001".to_string();
    assert!(only_signed_in(&[], &signed_in).is_ok());
    assert!(only_signed_in(std::slice::from_ref(&signed_in), &signed_in).is_ok());
    let other = vec!["S-1-5-21-1-2-3-1002".to_string()];
    assert!(only_signed_in(&other, &signed_in).is_err());
}

#[test]
fn a_service_that_stopped_is_not_waited_for() {
    use std::cell::Cell;
    use windows::Win32::System::Services::SERVICE_START_PENDING;
    let states = [SERVICE_START_PENDING, SERVICE_STOPPED];
    let asked = Cell::new(0);
    let result = wait_until(
        || {
            let at = asked.get();
            asked.set(at + 1);
            Ok(states[at.min(states.len() - 1)])
        },
        SERVICE_RUNNING,
        Some(SERVICE_STOPPED),
        Duration::from_millis(250),
    );
    let error = result.unwrap_err();
    assert!(error.to_string().contains("stopped"), "{error}");
}

#[test]
fn the_service_command_line_keeps_a_path_that_isnt_valid_unicode() {
    use std::os::windows::ffi::OsStringExt;
    // "C:\\Program Files\\x\u{D800}\\glint-index.exe", with an unpaired surrogate.
    let mut units: Vec<u16> = r"C:\Program Files\x".encode_utf16().collect();
    units.push(0xD800);
    units.extend(r"\glint-index.exe".encode_utf16());
    let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
    let command = service_command(&path);
    assert_eq!(command.first(), Some(&u16::from(b'"')));
    assert_eq!(command.last(), Some(&0));
    assert!(!command.contains(&0xFFFD), "no unit is replaced");
    assert!(
        command.windows(units.len()).any(|window| window == units),
        "the path stays whole"
    );
}

#[test]
fn exit_codes_carry_the_step_and_the_error() {
    let failed = StepError::new(Step::Copy, io::Error::from_raw_os_error(5));
    assert_eq!(failed.exit_code(), 0x0003_0005);
    assert!(
        failed
            .to_string()
            .starts_with("Couldn't copy the service to Program Files: ")
    );
    for failed in [failed, StepError::new(Step::Remove, io::Error::from_raw_os_error(2))] {
        let back = StepError::from_exit_code(failed.exit_code().cast_unsigned());
        assert_eq!(back.to_string(), failed.to_string());
    }
    // Without a Windows error, the step alone; a code of no step (a crash's) says only that.
    assert_eq!(
        StepError::from_exit_code(4 << 16).to_string(),
        "Couldn't register the service"
    );
    assert_eq!(
        StepError::from_exit_code(0xC000_0000).to_string(),
        "Something went wrong"
    );
}

#[test]
fn a_folder_goes_only_when_it_is_empty_and_one_that_isnt_is_no_failure() {
    let dir = std::env::temp_dir().join(format!("glint-index-install-{}", std::process::id()));
    crate::remove_test_files(&dir);
    fs::create_dir_all(dir.join("inner")).unwrap();
    fs::write(dir.join("inner").join("kept.txt"), b"x").unwrap();
    remove_if_empty(&dir).unwrap();
    assert!(dir.join("inner").join("kept.txt").exists());
    fs::remove_file(dir.join("inner").join("kept.txt")).unwrap();
    remove_if_empty(&dir.join("inner")).unwrap();
    remove_if_empty(&dir).unwrap();
    assert!(!dir.exists());
    // A folder that is gone already is no failure either.
    remove_if_empty(&dir).unwrap();
}

/// A registered service, as the fake service manager keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Registered {
    display: String,
    exe: PathBuf,
    running: bool,
}

/// A service manager in memory that, like Windows, keeps names and display names unique, and fails the one call it is
/// told to. It logs each call that changes something.
#[derive(Default)]
struct Fake {
    services: RefCell<BTreeMap<String, Registered>>,
    parameters: RefCell<BTreeMap<String, Parameters>>,
    log: RefCell<Vec<String>>,
    fails: Option<&'static str>,
}

impl Fake {
    fn register(&self, names: &Names, exe: &Path, running: bool, parameters: Parameters) {
        let registered = Registered {
            display: crate::SERVICE_DISPLAY_NAME.to_string(),
            exe: exe.to_path_buf(),
            running,
        };
        self.services.borrow_mut().insert(names.service.to_string(), registered);
        self.parameters
            .borrow_mut()
            .insert(names.service.to_string(), parameters);
    }

    fn service(&self, name: &str) -> Option<Registered> {
        self.services.borrow().get(name).cloned()
    }

    /// Logs `call`, and fails it if it is the one to fail.
    ///
    /// # Errors
    ///
    /// When `call` is the one to fail.
    fn call(&self, call: String) -> io::Result<()> {
        let fails = self.fails == Some(call.as_str());
        self.log.borrow_mut().push(call);
        if fails {
            Err(io::Error::other("failed on purpose"))
        } else {
            Ok(())
        }
    }

    /// Whether `display` is free for the service `name`, as Windows checks.
    ///
    /// # Errors
    ///
    /// `ERROR_DUPLICATE_SERVICE_NAME` when another service goes by `display` already, or is called that.
    fn display_free(&self, name: &str, display: &str) -> io::Result<()> {
        let services = self.services.borrow();
        let taken = services
            .iter()
            .any(|(other, s)| other != name && (s.display == display || other == display));
        if taken {
            Err(io::Error::from_raw_os_error(1078))
        } else {
            Ok(())
        }
    }

    /// Where `call` is in the log.
    fn at(&self, call: &str) -> usize {
        let log = self.log.borrow();
        log.iter()
            .position(|c| c == call)
            .unwrap_or_else(|| panic!("no {call:?} in {log:?}"))
    }
}

impl Manager for Fake {
    type Service = String;

    fn open(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.services.borrow().contains_key(name).then(|| name.to_string()))
    }

    fn running(&self, service: &String) -> io::Result<bool> {
        Ok(self.service(service).is_some_and(|s| s.running))
    }

    fn stop(&self, service: &String) -> io::Result<()> {
        self.call(format!("stop {service}"))?;
        if let Some(s) = self.services.borrow_mut().get_mut(service) {
            s.running = false;
        }
        Ok(())
    }

    fn start(&self, service: &String) -> io::Result<()> {
        self.call(format!("start {service}"))?;
        if let Some(s) = self.services.borrow_mut().get_mut(service) {
            s.running = true;
        }
        Ok(())
    }

    fn create(&self, names: &Names, display: &str, exe: &Path) -> io::Result<String> {
        self.call(format!("create {}", names.service))?;
        self.display_free(names.service, display)?;
        let registered = Registered {
            display: display.to_string(),
            exe: exe.to_path_buf(),
            running: false,
        };
        self.services.borrow_mut().insert(names.service.to_string(), registered);
        Ok(names.service.to_string())
    }

    fn change(&self, service: &String, exe: Option<&Path>, display: &str) -> io::Result<()> {
        self.call(format!("change {service} to {display}"))?;
        self.display_free(service, display)?;
        let mut services = self.services.borrow_mut();
        let Some(s) = services.get_mut(service) else {
            return Err(io::Error::from_raw_os_error(1060));
        };
        s.display = display.to_string();
        if let Some(exe) = exe {
            s.exe = exe.to_path_buf();
        }
        Ok(())
    }

    fn configure(&self, service: &String) -> io::Result<()> {
        self.call(format!("configure {service}"))
    }

    fn delete(&self, service: String) -> io::Result<()> {
        self.call(format!("delete {service}"))?;
        self.services.borrow_mut().remove(&service);
        self.parameters.borrow_mut().remove(&service);
        Ok(())
    }

    fn parameters(&self, names: &Names) -> io::Result<Parameters> {
        Ok(self.parameters.borrow().get(names.service).cloned().unwrap_or_default())
    }

    fn set_parameters(&self, names: &Names, parameters: &Parameters) -> io::Result<()> {
        self.call(format!("record {}", names.service))?;
        self.parameters
            .borrow_mut()
            .insert(names.service.to_string(), parameters.clone());
        Ok(())
    }
}

/// A scratch Program Files and LocalSystem profile, and the build being installed (beside them, as the app's copy
/// is).
struct Scratch {
    root: PathBuf,
    places: Places,
    build: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("glint-index-put-{tag}-{}", std::process::id()));
        crate::remove_test_files(&root);
        let place = |names: &Names| Place {
            dir: root.join("Program Files").join(names.folder),
            data: root.join("systemprofile").join(names.folder).join("Index"),
        };
        let places = Places {
            current: place(&Names::CURRENT),
            former: place(&Names::FORMER),
        };
        let build = root.join("app").join(Names::CURRENT.exe);
        fs::create_dir_all(build.parent().unwrap()).unwrap();
        fs::write(&build, b"0.22").unwrap();
        Scratch { root, places, build }
    }

    /// A service under the former names, installed with its snapshots, and registered with `manager`.
    fn former(&self, manager: &Fake, running: bool, parameters: Parameters) {
        let exe = self.places.former.dir.join(Names::FORMER.exe);
        fs::create_dir_all(&self.places.former.dir).unwrap();
        fs::write(&exe, b"0.21").unwrap();
        fs::write(
            self.places.former.dir.join(format!("{}.old", Names::FORMER.exe)),
            b"0.20",
        )
        .unwrap();
        fs::create_dir_all(&self.places.former.data).unwrap();
        fs::write(self.places.former.data.join("service.log"), b"0.21 ran").unwrap();
        manager.register(&Names::FORMER, &exe, running, parameters);
    }

    fn install(&self, manager: &Fake, record: &Record) -> (Result<(), StepError>, Vec<String>) {
        let notes = RefCell::new(Vec::new());
        let result = put_in_place(manager, &self.places, &self.build, record, &|text| {
            notes.borrow_mut().push(text.to_string());
        });
        (result, notes.into_inner())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        crate::remove_test_files(&self.root);
    }
}

const ME: &str = "S-1-5-21-1-2-3-1001";
const OTHER: &str = "S-1-5-21-1-2-3-1002";
const PACKAGE: &str = "Glint.Test_4cqh9yg7jc6m4";

fn users(sids: &[&str]) -> Vec<String> {
    sids.iter().map(ToString::to_string).collect()
}

#[test]
fn installs_where_there_was_nothing() {
    let (scratch, manager) = (Scratch::new("fresh"), Fake::default());
    let allow = users(&[ME]);
    let (result, notes) = scratch.install(
        &manager,
        &Record::Install {
            allow: &allow,
            by: TurnedOnBy::Store(PACKAGE),
        },
    );
    result.unwrap();
    assert_eq!(notes, Vec::<String>::new());
    let target = scratch.places.current.dir.join(Names::CURRENT.exe);
    assert_eq!(fs::read(&target).unwrap(), b"0.22");
    let service = manager.service(Names::CURRENT.service).unwrap();
    assert_eq!(
        service,
        Registered {
            display: crate::SERVICE_DISPLAY_NAME.into(),
            exe: target,
            running: true
        }
    );
    assert_eq!(
        manager.parameters(&Names::CURRENT).unwrap(),
        Parameters {
            users: allow,
            package: Some(PACKAGE.into()),
            ..Parameters::default()
        }
    );
}

#[test]
fn updates_the_service_there_and_adds_the_user() {
    let (scratch, manager) = (Scratch::new("update"), Fake::default());
    let target = scratch.places.current.dir.join(Names::CURRENT.exe);
    fs::create_dir_all(&scratch.places.current.dir).unwrap();
    fs::write(&target, b"0.21").unwrap();
    let had = Parameters {
        users: users(&[OTHER]),
        package: Some(PACKAGE.into()),
        ..Parameters::default()
    };
    manager.register(&Names::CURRENT, &target, true, had);
    let allow = users(&[ME, "not a SID"]);
    let (result, _) = scratch.install(
        &manager,
        &Record::Install {
            allow: &allow,
            by: TurnedOnBy::Installed,
        },
    );
    result.unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"0.22");
    assert!(manager.service(Names::CURRENT.service).unwrap().running);
    // Not a Store install, so the service no longer goes with the Store's package.
    assert_eq!(
        manager.parameters(&Names::CURRENT).unwrap(),
        Parameters {
            users: users(&[OTHER, ME]),
            package: None,
            ..Parameters::default()
        }
    );
    assert!(
        manager.at(&format!("stop {}", Names::CURRENT.service))
            < manager.at(&format!("start {}", Names::CURRENT.service))
    );
}

#[test]
fn goes_with_the_portable_copies_that_turned_it_on_until_an_installed_glint_does() {
    let (scratch, manager) = (Scratch::new("portable"), Fake::default());
    let stick = "E:/Glint/Glint.exe".replace('/', "\\");
    let disk = "D:/Tools/Glint/Glint.exe".replace('/', "\\");
    let turn_on = |by| {
        let record = Record::Install { allow: &[], by };
        scratch.install(&manager, &record).0.unwrap();
        let recorded = manager.parameters(&Names::CURRENT).unwrap();
        (recorded.package, recorded.copies)
    };
    let both = vec![disk.clone(), stick.clone()];
    assert_eq!(turn_on(TurnedOnBy::Portable(&disk)), (None, vec![disk.clone()]));
    assert_eq!(turn_on(TurnedOnBy::Portable(&stick)), (None, both.clone()));
    // Its own update leaves what it goes with as it is.
    scratch.install(&manager, &Record::Keep).0.unwrap();
    assert_eq!(manager.parameters(&Names::CURRENT).unwrap().copies, both);

    // Another Glint's service doesn't go with a portable copy that turns it on again.
    for (by, package) in [
        (TurnedOnBy::Installed, None),
        (TurnedOnBy::Store(PACKAGE), Some(PACKAGE.to_owned())),
    ] {
        assert_eq!(turn_on(by), (package.clone(), vec![]));
        assert_eq!(turn_on(TurnedOnBy::Portable(&stick)), (package, vec![]));
    }
}

#[test]
fn moves_a_service_under_the_former_names_over() {
    let (scratch, manager) = (Scratch::new("move"), Fake::default());
    let formerly = Parameters {
        users: users(&[OTHER]),
        package: Some(PACKAGE.into()),
        ..Parameters::default()
    };
    scratch.former(&manager, true, formerly.clone());
    let (result, notes) = scratch.install(&manager, &Record::Keep);
    result.unwrap();
    assert_eq!(notes, Vec::<String>::new());

    // The new service runs under the former one's display name, with its users, package and snapshots.
    let service = manager.service(Names::CURRENT.service).unwrap();
    assert_eq!(
        (service.display.as_str(), service.running),
        (crate::SERVICE_DISPLAY_NAME, true)
    );
    assert_eq!(manager.parameters(&Names::CURRENT).unwrap(), formerly);
    let log = scratch.places.current.data.join("service.log");
    assert_eq!(fs::read(log).unwrap(), b"0.21 ran");

    // The former one is gone, with its folders.
    assert_eq!(manager.service(Names::FORMER.service), None);
    assert!(!scratch.places.former.dir.exists());
    assert!(!scratch.places.former.data.parent().unwrap().exists());

    // Stopped before anything moved, its display name given up before the new service took it, and removed once
    // that ran.
    let [former, current] = [Names::FORMER.service, Names::CURRENT.service];
    let order = [
        format!("stop {former}"),
        format!("change {former} to {former}"),
        format!("create {current}"),
        format!("record {current}"),
        format!("start {current}"),
        format!("delete {former}"),
    ];
    let at: Vec<usize> = order.iter().map(|call| manager.at(call)).collect();
    assert!(at.is_sorted(), "{:?}", manager.log.borrow());
}

#[test]
fn a_new_service_that_doesnt_start_puts_the_former_one_back() {
    for was_running in [true, false] {
        let scratch = Scratch::new(if was_running { "back-running" } else { "back-stopped" });
        let manager = Fake {
            fails: Some("start GlintIndex"),
            ..Fake::default()
        };
        let formerly = Parameters {
            users: users(&[OTHER]),
            package: None,
            ..Parameters::default()
        };
        scratch.former(&manager, was_running, formerly.clone());
        let (result, notes) = scratch.install(&manager, &Record::Keep);
        let error = result.unwrap_err();
        assert_eq!(error.step, Step::Start);
        assert_eq!(notes, Vec::<String>::new());

        // Nothing of the new service is left, and it was stopped before it went, in case it came up after all.
        assert_eq!(manager.service(Names::CURRENT.service), None);
        assert!(manager.at("stop GlintIndex") < manager.at("delete GlintIndex"));
        assert!(!scratch.places.current.dir.exists());
        assert!(!scratch.places.current.data.exists());

        // The former one is as it was: its name, its snapshots and files, and running if it ran (finish-update starts
        // one that had stopped to take the update, once its executable is back).
        let former = manager.service(Names::FORMER.service).unwrap();
        assert_eq!(
            (former.display.as_str(), former.running),
            (crate::SERVICE_DISPLAY_NAME, was_running)
        );
        assert_eq!(manager.parameters(&Names::FORMER).unwrap(), formerly);
        assert_eq!(
            fs::read(scratch.places.former.data.join("service.log")).unwrap(),
            b"0.21 ran"
        );
        assert_eq!(
            fs::read(scratch.places.former.dir.join(Names::FORMER.exe)).unwrap(),
            b"0.21"
        );
    }
}

#[test]
fn a_failed_step_before_the_start_undoes_what_it_did() {
    for fails in ["configure GlintIndex", "record GlintIndex", "create GlintIndex"] {
        let scratch = Scratch::new(&fails.replace(' ', "-"));
        let manager = Fake {
            fails: Some(fails),
            ..Fake::default()
        };
        scratch.former(&manager, true, Parameters::default());
        let (result, _) = scratch.install(&manager, &Record::Keep);
        assert!(result.is_err(), "{fails}");
        assert_eq!(manager.service(Names::CURRENT.service), None, "{fails}");
        let former = manager.service(Names::FORMER.service).unwrap();
        assert_eq!(
            (former.display.as_str(), former.running),
            (crate::SERVICE_DISPLAY_NAME, true),
            "{fails}"
        );
        assert!(scratch.places.former.data.join("service.log").exists(), "{fails}");
    }
}

#[test]
fn the_new_service_keeps_its_own_snapshots_and_takes_the_former_ones_users() {
    // Both are registered, as a move cut short by a power loss leaves them: the former one has given its display name
    // up, and the new one has snapshots of its own.
    let (scratch, manager) = (Scratch::new("both"), Fake::default());
    let target = scratch.places.current.dir.join(Names::CURRENT.exe);
    fs::create_dir_all(&scratch.places.current.dir).unwrap();
    fs::write(&target, b"0.22").unwrap();
    fs::create_dir_all(&scratch.places.current.data).unwrap();
    fs::write(scratch.places.current.data.join("service.log"), b"0.22 ran").unwrap();
    let had = Parameters {
        users: users(&[ME]),
        package: None,
        ..Parameters::default()
    };
    manager.register(&Names::CURRENT, &target, false, had);
    scratch.former(
        &manager,
        true,
        Parameters {
            users: users(&[OTHER]),
            package: Some(PACKAGE.into()),
            ..Parameters::default()
        },
    );
    manager
        .services
        .borrow_mut()
        .get_mut(Names::FORMER.service)
        .unwrap()
        .display = Names::FORMER.service.into();
    let (result, _) = scratch.install(&manager, &Record::Keep);
    result.unwrap();
    assert_eq!(
        manager.parameters(&Names::CURRENT).unwrap(),
        Parameters {
            users: users(&[ME, OTHER]),
            package: None,
            ..Parameters::default()
        }
    );
    assert_eq!(
        fs::read(scratch.places.current.data.join("service.log")).unwrap(),
        b"0.22 ran"
    );
    assert!(!scratch.places.former.data.exists());
    assert_eq!(
        manager.service(Names::CURRENT.service).unwrap().display,
        crate::SERVICE_DISPLAY_NAME
    );
}

#[test]
fn uninstalling_removes_both_generations() {
    let (scratch, manager) = (Scratch::new("uninstall"), Fake::default());
    let target = scratch.places.current.dir.join(Names::CURRENT.exe);
    fs::create_dir_all(&scratch.places.current.data).unwrap();
    fs::create_dir_all(&scratch.places.current.dir).unwrap();
    fs::write(&target, b"0.22").unwrap();
    manager.register(&Names::CURRENT, &target, true, Parameters::default());
    scratch.former(&manager, true, Parameters::default());
    let failures = remove_both(&manager, &scratch.places, &scratch.build).unwrap();
    assert_eq!(failures, Vec::<String>::new());
    assert!(manager.services.borrow().is_empty());
    for place in [&scratch.places.current, &scratch.places.former] {
        assert!(!place.dir.exists() && !place.data.exists(), "{}", place.dir.display());
    }
}

#[test]
fn the_installed_executable_goes_with_what_its_updates_left() {
    let scratch = Scratch::new("installed");
    let dir = &scratch.places.former.dir;
    fs::create_dir_all(dir).unwrap();
    for suffix in SIBLINGS {
        fs::write(dir.join(format!("{}{suffix}", Names::FORMER.exe)), b"x").unwrap();
    }
    fs::write(dir.join("kept.txt"), b"not ours").unwrap();
    assert_eq!(
        remove_installed(dir, &Names::FORMER, &scratch.build),
        Vec::<String>::new()
    );
    let left: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["kept.txt"]);
}

#[test]
fn the_executable_this_process_runs_waits_for_a_restart() {
    let scratch = Scratch::new("running");
    let dir = &scratch.places.former.dir;
    fs::create_dir_all(dir).unwrap();
    // Among the rest, a .removed that an earlier removal left for a restart that hasn't come.
    for suffix in SIBLINGS {
        let file = dir.join(format!("{}{suffix}", Names::FORMER.exe));
        fs::write(file, format!("exe{suffix}")).unwrap();
    }
    let running = dir.join(Names::FORMER.exe);
    let aside_name = format!("{}.removed", Names::FORMER.exe);
    let aside = dir.join(&aside_name);
    let asked = RefCell::new(Vec::new());
    let failures = remove_installed_with(dir, &Names::FORMER, &running, &|path: &Path| {
        asked.borrow_mut().push(path.to_path_buf());
        Ok(())
    });
    assert_eq!(failures, Vec::<String>::new());
    // Only the running executable is left, moved aside for the restart to delete, and the folder after it.
    assert_eq!(fs::read_to_string(&aside).unwrap(), "exe");
    let left: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [aside_name.as_str()]);
    assert_eq!(*asked.borrow(), [aside, dir.clone()]);
}
