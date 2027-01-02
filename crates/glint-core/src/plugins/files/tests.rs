use super::paths::is_like;
use super::*;
use crate::testing::{Scratch, name_with};
use crate::xray::zone_of;
use glint_win::files::{make_junction, set_attributes};
use std::fs;
use std::os::windows::fs::OpenOptionsExt as _;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_OFFLINE;

/// A folder with things in it, for the code of a plugin that may do so much.
struct World {
    scratch: Scratch,
    files: Files,
}

impl World {
    /// `may` as a manifest has it: `read:chosen`. `name` is one that no other test has.
    fn new(name: &str, may: &[Grant]) -> Self {
        let scratch = Scratch::new(name);
        for folder in ["chosen/inside", "elsewhere"] {
            fs::create_dir_all(scratch.path().join(folder)).unwrap();
        }
        for file in [
            "chosen/a.txt",
            "chosen/inside/b.txt",
            "elsewhere/c.txt",
            "d.txt",
            "e.txt",
        ] {
            fs::write(scratch.path().join(file), file).unwrap();
        }
        let permission = Permission {
            grants: may.to_vec(),
            reason: "To test".into(),
        };
        Self {
            files: Files::new(&[permission], &[], Vec::new()),
            scratch,
        }
    }

    /// The path of `inside`, as code writes one.
    fn at(&self, inside: &str) -> String {
        into_text(self.scratch.path().join(inside.replace('/', r"\")))
    }

    fn target(&self, inside: &str) -> Target {
        let path = PathBuf::from(self.at(inside));
        let is_folder = path.is_dir();
        Target { path, is_folder }
    }

    /// Hands over `chosen` for the command `call`.
    fn choose(&self, call: u64, chosen: &[&str]) -> Vec<Item> {
        self.give(call, How::Chosen, chosen)
    }

    fn give(&self, call: u64, how: How, given: &[&str]) -> Vec<Item> {
        let targets: Vec<Target> = given.iter().map(|inside| self.target(inside)).collect();
        self.files.give(call, how, &targets).expect("they are named in text")
    }

    /// What is in the file at `inside`, as the code reads it.
    ///
    /// # Errors
    ///
    /// Why it can't.
    fn read(&self, inside: &str) -> Result<String, Failure> {
        let (size, bytes) = self.files.read(&self.at(inside), 0, None)?;
        assert_eq!(size, bytes.len() as u64);
        Ok(String::from_utf8(bytes).unwrap())
    }

    /// Writes `text` as the code writes a file at `inside`, and answers the name it got.
    ///
    /// # Errors
    ///
    /// Why it can't.
    fn write(&self, inside: &str, text: &str, over: bool) -> Result<String, Failure> {
        let (number, _) = self.files.create(&self.at(inside), over, Written::default())?;
        for part in text.as_bytes().chunks(3) {
            self.files.write(number, part)?;
        }
        self.files.finish(number).map(|item| item.name)
    }

    /// What is in the file at `inside`, whoever may read it.
    fn on_disk(&self, inside: &str) -> String {
        fs::read_to_string(self.at(inside)).unwrap()
    }

    /// The names of all that is in the folder at `inside`.
    fn names(&self, inside: &str) -> Vec<String> {
        let entries = fs::read_dir(self.at(inside)).unwrap();
        let mut names: Vec<_> = entries.map(|entry| into_text(entry.unwrap().file_name())).collect();
        names.sort();
        names
    }
}

const READ: Grant = Grant::Read(Read::Chosen);
const BESIDE: Grant = Grant::Write(Write::Beside);
const REPLACE: Grant = Grant::Write(Write::Chosen);

/// How a program writes a file.
const BY_PROGRAM: Written = Written {
    by_program: true,
    modified: None,
    downloaded: false,
};

#[track_caller]
fn is_refused<T: std::fmt::Debug>(answer: Result<T, Failure>) {
    let why = answer.expect_err("the plugin may not do that");
    assert!(matches!(why, Failure::Refused(_)), "{why:?}");
}

#[test]
fn only_whole_paths_on_drives_and_shares_are_any() {
    for whole in [r"C:\a\b.txt", r"C:\", r"\\server\share\a", r"\\server\share\", "C:/a/b"] {
        assert!(plain(whole).is_some(), "{whole}");
    }
    let others = [
        "",
        "a.txt",
        r"\a.txt",
        "C:a.txt",
        r"C:\a\..\b",
        r"C:\a\b.txt:stream",
        r"C:\a\b.txt::$DATA",
        r"\\?\C:\a",
        r"\\.\pipe\a",
        r"\\?\UNC\server\share\a",
        "C:\\a\0b",
    ];
    for other in others {
        assert_eq!(plain(other), None, "{other}");
    }
    assert_eq!(plain("C:/a//b/./c/"), Some(r"C:\a\b\c".into()));
}

#[test]
fn a_path_is_taken_as_it_stands() {
    assert_eq!(verbatim(Path::new(r"C:\a\nul")), Path::new(r"\\?\C:\a\nul"));
    assert_eq!(verbatim(Path::new(r"C:\")), Path::new(r"\\?\C:\"));
    assert_eq!(
        verbatim(Path::new(r"\\server\share\a. ")),
        Path::new(r"\\?\UNC\server\share\a. ")
    );
}

#[test]
fn the_code_reads_what_was_chosen_and_nothing_else() {
    let world = World::new("wall-read", &[READ]);
    is_refused(world.read("d.txt"));
    let items = world.choose(1, &["chosen", "d.txt"]);
    let told: Vec<_> = items
        .iter()
        .map(|item| (&*item.name, item.is_folder, item.size))
        .collect();
    assert_eq!(told, [("chosen", true, 0), ("d.txt", false, 5)]);
    assert!(items[1].modified > 0);
    for inside in ["d.txt", "chosen/a.txt", "chosen/inside/b.txt"] {
        assert_eq!(world.read(inside), Ok(inside.to_owned()));
    }
    // Windows doesn't mind how they are written.
    assert_eq!(
        world
            .files
            .stat(&world.at("CHOSEN/A.TXT"))
            .unwrap()
            .map(|item| item.size),
        Some(12)
    );
    assert_eq!(world.files.stat(&world.at("chosen/none.txt")), Ok(None));
    assert!(matches!(world.read("chosen/none.txt"), Err(Failure::Said(_))));
    assert!(matches!(world.read("chosen/inside"), Err(Failure::Broken(_))));
    for other in [
        "",
        "e.txt",
        "elsewhere",
        "elsewhere/c.txt",
        "elsewhere/none.txt",
        "chosen2",
        "d.txt.txt",
    ] {
        is_refused(world.files.stat(&world.at(other)));
        is_refused(world.files.list(&world.at(other)));
        is_refused(world.files.read(&world.at(other), 0, None));
    }
    is_refused(world.files.stat(&format!(r"{}\..\e.txt", world.at("chosen"))));
    is_refused(world.files.stat(&format!("{}:Zone.Identifier", world.at("d.txt"))));
    let mut listed: Vec<_> = world.files.list(&world.at("chosen")).unwrap();
    listed.sort_by(|a, b| a.name.cmp(&b.name));
    let told: Vec<_> = listed
        .iter()
        .map(|item| (&*item.path, item.is_folder, item.size))
        .collect();
    assert_eq!(
        told,
        [
            (&*world.at("chosen/a.txt"), false, 12),
            (&*world.at("chosen/inside"), true, 0)
        ]
    );
}

#[test]
fn a_part_of_a_file_is_read() {
    let world = World::new("wall-part", &[READ]);
    world.choose(1, &["d.txt"]);
    let part = |from, length| world.files.read(&world.at("d.txt"), from, length);
    assert_eq!(part(1, Some(3)), Ok((5, b".tx".to_vec())));
    assert_eq!(part(3, None), Ok((5, b"xt".to_vec())));
    assert_eq!(part(9, None), Ok((5, Vec::new())));
}

#[test]
fn a_file_that_is_held_for_a_moment_is_read_once_it_is_let_go() {
    let world = World::new("wall-held", &[READ]);
    world.choose(1, &["d.txt"]);
    // As a virus scanner can open it: nobody else reads it meanwhile.
    let mut alone = fs::OpenOptions::new();
    let held = alone.read(true).share_mode(0).open(world.at("d.txt")).unwrap();
    assert_eq!(
        world.read("d.txt"),
        Err(Failure::Said(
            "d.txt: Another app is using this file, so it can't be read right now.".to_owned()
        ))
    );
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            drop(held);
        });
        assert!(world.read("d.txt").is_ok());
    });
}

#[test]
fn what_was_chosen_is_there_until_its_command_is_over() {
    let world = World::new("wall-over", &[READ]);
    world.choose(1, &["d.txt"]);
    world.choose(2, &["d.txt", "e.txt"]);
    world.files.over(2);
    assert!(world.read("d.txt").is_ok());
    is_refused(world.read("e.txt"));
    world.files.over(1);
    is_refused(world.read("d.txt"));
}

#[test]
fn what_is_dropped_on_a_page_is_there_as_what_was_chosen_for_it() {
    let world = World::new("dropped", &[Grant::Read(Read::Chosen)]);
    world.choose(1, &["d.txt"]);
    is_refused(world.read("e.txt"));
    let dropped = world.files.give_more(1, vec![world.at("e.txt").into()]).unwrap();
    assert_eq!(dropped[0].name, "e.txt");
    assert!(world.read("d.txt").is_ok() && world.read("e.txt").is_ok());
    world.files.over(1);
    is_refused(world.read("e.txt"));
}

#[test]
fn a_plugin_that_may_not_read_reads_nothing() {
    let world = World::new("wall-none", &[BESIDE]);
    let items = world.choose(1, &["chosen", "d.txt"]);
    assert_eq!(items.len(), 2, "it knows what was chosen");
    is_refused(world.read("d.txt"));
    is_refused(world.files.list(&world.at("chosen")));
    is_refused(world.files.to_open(&world.at("d.txt")));
}

/// A link in a folder leads where the person didn't mean to send anybody. One that they chose is what they meant.
#[test]
fn a_link_leads_no_further_than_what_was_chosen() {
    let world = World::new("wall-link", &[READ, BESIDE, REPLACE]);
    let link = |at: &str, to: &str| make_junction(Path::new(&world.at(at)), Path::new(&world.at(to))).unwrap();
    link("chosen/out", "elsewhere");
    link("chosen/in", "chosen/inside");
    link("link", "elsewhere");
    world.choose(1, &["chosen"]);
    is_refused(world.read("chosen/out/c.txt"));
    is_refused(world.files.stat(&world.at("chosen/out")));
    is_refused(world.files.list(&world.at("chosen/out")));
    is_refused(world.write("chosen/out/new.txt", "x", false));
    is_refused(world.write("chosen/out/c.txt", "x", true));
    assert_eq!(world.read("chosen/in/b.txt"), Ok("chosen/inside/b.txt".into()));
    let listed = world.files.list(&world.at("chosen")).unwrap();
    let is_link = |name: &str| listed.iter().any(|item| item.name == name && item.is_link);
    assert!(is_link("out") && is_link("in") && !is_link("inside") && !is_link("a.txt"));
    world.files.over(1);
    let items = world.choose(2, &["link"]);
    assert!(items[0].is_link);
    assert_eq!(world.read("link/c.txt"), Ok("elsewhere/c.txt".into()));
    is_refused(world.read("elsewhere/c.txt"));
}

#[test]
fn glints_own_folders_are_never_among_what_was_chosen() {
    let world = World::new("wall-own", &[READ, BESIDE, REPLACE]);
    let permission = Permission {
        grants: vec![READ, BESIDE, REPLACE],
        reason: "To test".into(),
    };
    let own = [world.at("chosen/inside").into(), world.at("not there").into()];
    let picked = vec![(world.at("chosen/inside").into(), true)];
    let files = Files::new(&[permission], &own, picked);
    let chosen = [world.target("chosen"), world.target("chosen/inside/b.txt")];
    files.give(1, How::Chosen, &chosen).unwrap();
    assert!(files.read(&world.at("chosen/a.txt"), 0, None).is_ok());
    is_refused(files.read(&world.at("chosen/inside/b.txt"), 0, None));
    is_refused(files.create(&world.at("chosen/inside/new.txt"), false, Written::default()));
    is_refused(files.create(&world.at("chosen/inside/b.txt"), true, Written::default()));
    let place = |inside: &str| make_junction(Path::new(&world.at(inside)), Path::new(&world.at("chosen/inside")));
    place("chosen/way").unwrap();
    is_refused(files.list(&world.at("chosen/way")));
}

#[test]
fn a_new_file_goes_beside_what_was_chosen_under_a_free_name() {
    let world = World::new("wall-beside", &[BESIDE]);
    is_refused(world.write("new.txt", "one", false));
    world.choose(1, &["d.txt"]);
    assert_eq!(world.write("new.txt", "some text", false), Ok("new.txt".into()));
    assert_eq!(world.on_disk("new.txt"), "some text");
    assert_eq!(world.write("d.txt", "other", false), Ok("d (2).txt".into()));
    is_refused(world.write("d.txt", "other", true));
    assert_eq!(world.on_disk("d.txt"), "d.txt");
    assert_eq!(world.write("other.txt", "over nothing", true), Ok("other.txt".into()));
    for elsewhere in ["chosen/new.txt", "elsewhere/new.txt", "none/new.txt"] {
        is_refused(world.write(elsewhere, "x", false));
    }
    // What it has made itself is its own.
    assert_eq!(world.read("new.txt"), Ok("some text".into()));
    assert_eq!(world.write("new.txt", "anew", true), Ok("new.txt".into()));
    assert_eq!(world.on_disk("new.txt"), "anew");
    is_refused(world.read("d.txt"));
    let made = world.files.make(&world.at("made")).unwrap();
    assert!(made.is_folder);
    assert_eq!(world.files.make(&world.at("made")).unwrap().name, "made (2)");
    assert_eq!(world.write("made/a.txt", "in it", false), Ok("a.txt".into()));
    assert_eq!(world.files.list(&world.at("made")).unwrap().len(), 1);
    world.files.over(1);
    is_refused(world.read("new.txt"));
    is_refused(world.write("made/b.txt", "x", false));
}

#[test]
fn what_was_chosen_is_written_anew_when_the_plugin_may() {
    let world = World::new("wall-replace", &[READ, REPLACE]);
    world.choose(1, &["d.txt", "chosen"]);
    assert_eq!(world.write("d.txt", "anew", true), Ok("d.txt".into()));
    assert_eq!(world.on_disk("d.txt"), "anew");
    assert_eq!(world.write("chosen/a.txt", "anew", true), Ok("a.txt".into()));
    assert_eq!(world.write("chosen/new.txt", "new", true), Ok("new.txt".into()));
    assert_eq!(world.write("chosen/inside/new.txt", "new", false), Ok("new.txt".into()));
    is_refused(world.write("e.txt", "x", true));
    is_refused(world.write("new.txt", "x", false));
    is_refused(world.write("chosen", "x", true));
    is_refused(world.write("chosen/inside", "x", true));
    assert_eq!(world.names("chosen"), ["a.txt", "inside", "new.txt"]);
    // Nobody agreed to lose a file that came meanwhile.
    let late = world
        .files
        .create(&world.at("chosen/late.txt"), true, Written::default());
    let (number, _) = late.unwrap();
    fs::write(world.at("chosen/late.txt"), "the person's").unwrap();
    assert_eq!(world.files.finish(number).unwrap().name, "late (2).txt");
    assert_eq!(world.on_disk("chosen/late.txt"), "the person's");
}

#[test]
fn nothing_is_left_of_a_file_that_was_not_finished() {
    let world = World::new("wall-unfinished", &[BESIDE]);
    let before = world.names("");
    world.choose(1, &["d.txt"]);
    let begin = || {
        let begun = world.files.create(&world.at("new.txt"), false, Written::default());
        let (number, _) = begun.unwrap();
        world.files.write(number, b"half").unwrap();
        number
    };
    let dropped = begin();
    assert_eq!(
        world.names("").len(),
        before.len() + 1,
        "it is written beside its place"
    );
    world.files.drop(dropped);
    assert_eq!(world.names(""), before);
    let left = begin();
    world.files.over(1);
    assert_eq!(world.names(""), before);
    for gone in [dropped, left] {
        assert!(matches!(world.files.write(gone, b"x"), Err(Failure::Broken(_))));
        assert!(matches!(world.files.finish(gone), Err(Failure::Broken(_))));
    }
    world.choose(2, &["d.txt"]);
    for _ in 0..MOST_BEGUN {
        begin();
    }
    let more = world.files.create(&world.at("new.txt"), false, Written::default());
    assert!(matches!(more, Err(Failure::Broken(_))), "{more:?}");
    drop(world.files);
    assert_eq!(fs::read_dir(world.scratch.path()).unwrap().count(), before.len());
}

#[test]
fn no_plugin_writes_what_runs_by_itself() {
    let world = World::new("wall-programs", &[READ, BESIDE, REPLACE]);
    fs::write(world.at("chosen/old.exe"), "").unwrap();
    world.choose(1, &["d.txt", "chosen"]);
    let programs = [
        "a.exe",
        "a.EXE",
        "version.dll",
        "a.lnk",
        "a.b.scr",
        "Desktop.ini",
        "autorun.inf",
        ".env",
        ".Gemini",
        "opencode.json",
        "setup.exe.config",
        "chosen/old.exe",
    ];
    for name in programs {
        is_refused(world.files.create(&world.at(name), false, Written::default()));
        is_refused(world.files.create(&world.at(name), true, BY_PROGRAM));
    }
    for odd in ["nul", "a?.txt", "a.txt.", "a.txt ", "a\tb"] {
        let made = world.files.create(&world.at(odd), false, Written::default());
        assert!(
            matches!(made, Err(Failure::Refused(_) | Failure::Broken(_))),
            "{odd}: {made:?}"
        );
    }
    for name in ["app.config", "exe", "notes.txt"] {
        assert_eq!(world.write(name, "x", false), Ok(name.into()));
        assert_eq!(zone_of(Path::new(&world.at(name))).unwrap(), None);
    }
    for name in ["run.CMD", "page.js"] {
        assert_eq!(world.write(name, "x", false), Ok(name.into()));
        assert_eq!(
            zone_of(Path::new(&world.at(name))).unwrap(),
            Some(3),
            "Windows asks before it runs {name}"
        );
    }
}

#[test]
fn what_would_run_is_not_opened() {
    let world = World::new("wall-open", &[READ]);
    for name in ["chosen/a.exe", "chosen/a.vbs"] {
        fs::write(world.at(name), "").unwrap();
    }
    world.choose(1, &["chosen"]);
    let open = |inside: &str| world.files.to_open(&world.at(inside));
    assert_eq!(open("chosen"), Ok((world.at("chosen").into(), true)));
    assert_eq!(open("chosen/a.txt"), Ok((world.at("chosen/a.txt").into(), false)));
    is_refused(open("chosen/a.exe"));
    is_refused(open("chosen/a.vbs"));
    is_refused(open("d.txt"));
    assert!(matches!(open("chosen/none.txt"), Err(Failure::Said(_))));
    let names = ["a.txt", "a.EXE", "a.vbs", "a.exe.config", "a.config"];
    assert_eq!(names.map(is_opened), [true, false, false, false, true]);
}

#[test]
fn a_name_that_is_no_text_is_refused_and_an_odd_one_is_not() {
    let world = World::new("wall-names", &[READ]);
    let exact = verbatim(&world.scratch.path().join("chosen"));
    for name in ["nul", "ends with a dot."] {
        fs::write(exact.join(name), name).unwrap();
    }
    world.choose(1, &["chosen"]);
    for name in ["nul", "ends with a dot."] {
        assert_eq!(world.read(&format!("chosen/{name}")), Ok(name.to_owned()));
    }
    assert_eq!(world.files.list(&world.at("chosen")).unwrap().len(), 4);
    let odd = world.scratch.path().join("chosen").join(name_with("odd", 0xD800, ""));
    fs::write(&odd, "").unwrap();
    assert!(matches!(world.files.list(&world.at("chosen")), Err(Failure::Said(_))));
    let chosen = [Target {
        path: odd,
        is_folder: false,
    }];
    assert!(matches!(
        world.files.give(2, How::Chosen, &chosen),
        Err(Error::OddName(_))
    ));
}

#[test]
fn many_items_of_a_folder_are_told_of_as_each_alone() {
    let world = World::new("wall-many", &[READ]);
    let mut names = Vec::new();
    for number in 0..=MANY {
        let name = format!("chosen/{number}.txt");
        fs::write(world.at(&name), "x".repeat(number)).unwrap();
        names.push(name);
    }
    names.push("d.txt".into());
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let together = world.choose(1, &names);
    let alone: Vec<Item> = names.iter().flat_map(|name| world.choose(2, &[name])).collect();
    assert_eq!(together, alone);
    assert_eq!(together[MANY].size, MANY as u64);
}

#[test]
fn a_place_is_a_file_or_several_under_a_known_folder() {
    assert!(is_like("recent.xml", "recent.xml"));
    assert!(is_like("IntelliJIdea2026.1", "*"));
    assert!(is_like("Rider2026.3", "rider*"));
    assert!(is_like("a.b.c", "a*b*c"));
    for (name, like) in [
        ("recent.xml", "recent"),
        ("b", "a*"),
        ("ab", "a*b*c"),
        ("a", "a*a"),
        ("xa", "a*"),
    ] {
        assert!(!is_like(name, like), "{name} is no {like}");
    }
    let local = std::env::var("LOCALAPPDATA").expect("Windows sets it").to_lowercase();
    let is_at = |inside: &str, place: &str| is_at(Path::new(&format!(r"{local}\{inside}")), place);
    assert!(is_at(r"a\b\c.xml", "%LOCALAPPDATA%/A/*/c.xml"));
    assert!(
        !is_at(r"a\b\b\c.xml", "%LOCALAPPDATA%/A/*/c.xml"),
        "a star is for one name"
    );
    assert!(!is_at(r"a\c.xml", "%LOCALAPPDATA%/A/*/c.xml"));
    assert!(!is_at(r"a\b\c.xml", "%APPDATA%/A/*/c.xml"));
}

#[test]
fn the_places_of_a_manifest_are_read_and_nothing_beside_them() {
    let scratch = Scratch::new("wall-places");
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .expect("Windows sets it");
    // Where %TEMP% is somewhere else, there is nothing to try this on.
    let Ok(inside) = scratch.path().strip_prefix(&local) else {
        return;
    };
    for app in ["One", "Two"] {
        fs::create_dir(scratch.path().join(app)).unwrap();
        for file in ["recent.xml", "secret.xml"] {
            fs::write(scratch.path().join(app).join(file), app).unwrap();
        }
    }
    fs::create_dir(scratch.path().join("Empty")).unwrap();
    let inside = into_text(inside).replace('\\', "/");
    let place = format!("%LOCALAPPDATA%/{inside}/*/recent.xml");
    let permission = Permission {
        grants: vec![Grant::Read(Read::At(place.clone()))],
        reason: "To test".into(),
    };
    let files = Files::new(&[permission], &[], Vec::new());
    assert_eq!(files.named(&place), Ok(Vec::new()), "nobody waits for anything");
    files.give(1, How::Chosen, &[]).unwrap();
    let mut named = files.named(&place).unwrap();
    named.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(named.len(), 2);
    assert_eq!(files.read(&named[0].path, 0, None), Ok((3, b"One".to_vec())));
    is_refused(files.named("%LOCALAPPDATA%/*"));
    is_refused(files.read(&named[0].path.replace("recent", "secret"), 0, None));
    is_refused(files.create(&named[0].path, true, Written::default()));
}

/// A plugin that marks what is listed in a window is given those items, and nobody asked it to do anything with them.
#[test]
fn what_is_only_shown_is_for_a_right_of_its_own() {
    let world = World::new("wall-shown", &[READ, BESIDE, REPLACE]);
    world.give(1, How::Shown, &["d.txt", "chosen"]);
    is_refused(world.read("d.txt"));
    is_refused(world.write("new.txt", "x", false));
    is_refused(world.write("chosen/new.txt", "x", false));
    let world = World::new("wall-shown-2", &[Grant::Read(Read::Shown), BESIDE, REPLACE]);
    world.give(1, How::Shown, &["d.txt", "chosen"]);
    assert_eq!(world.read("d.txt"), Ok("d.txt".into()));
    assert_eq!(world.read("chosen/inside/b.txt"), Ok("chosen/inside/b.txt".into()));
    is_refused(world.read("e.txt"));
    is_refused(world.write("new.txt", "x", false));
    is_refused(world.write("d.txt", "x", true));
}

/// A drawing names the file with its colors, and a film has its subtitles beside it.
#[test]
fn what_lies_beside_what_was_chosen_is_for_a_right_of_its_own() {
    let world = World::new("wall-near", &[Grant::Read(Read::Beside)]);
    is_refused(world.read("e.txt"));
    world.choose(1, &["d.txt"]);
    for inside in ["d.txt", "e.txt", "chosen/a.txt", "elsewhere/c.txt"] {
        assert_eq!(world.read(inside), Ok(inside.to_owned()));
    }
    assert_eq!(world.files.stat(&world.at("none.txt")), Ok(None));
    let listed = world.files.list(&world.at("")).unwrap();
    assert!(listed.iter().any(|item| item.name == "e.txt"));
    is_refused(world.write("new.txt", "x", false));
    is_refused(world.write("e.txt", "x", true));
    // It doesn't go on from there, neither by a link nor by looking through all of it.
    is_refused(world.read("chosen/inside/b.txt"));
    make_junction(Path::new(&world.at("way")), Path::new(&world.at("chosen/inside"))).unwrap();
    is_refused(world.read("way/b.txt"));
    is_refused(world.files.to_search(&world.at("")));
    is_refused(world.files.to_search(&world.at("chosen")));
    is_refused(world.files.total(&world.at("chosen")));
    assert_eq!(world.files.total(&world.at("e.txt")), Ok((5, 1)));
    is_refused(
        world
            .files
            .stat(&into_text(Path::new(&world.at("d.txt")).ancestors().nth(2).unwrap())),
    );
    world.files.over(1);
    world.give(2, How::Shown, &["d.txt"]);
    is_refused(world.read("e.txt"));
}

/// A model has its colors in another file.
#[test]
fn what_lies_beside_what_is_shown_is_only_read() {
    let world = World::new(
        "wall-near-shown",
        &[Grant::Read(Read::Shown), Grant::Read(Read::Beside)],
    );
    world.give(1, How::Shown, &["d.txt"]);
    assert_eq!(world.read("d.txt"), Ok("d.txt".to_owned()));
    is_refused(world.read("chosen/inside/b.txt"));
    assert!(!world.files.has_looked_beside(1));
    assert_eq!(world.files.stat(&world.at("none.txt")), Ok(None));
    assert!(world.files.has_looked_beside(1), "it may be there next time");
    for inside in ["e.txt", "chosen/a.txt"] {
        assert_eq!(world.read(inside), Ok(inside.to_owned()));
    }
    // Nobody waits for a download, nor for a look through all that is there.
    set_attributes(Path::new(&world.at("e.txt")), FILE_ATTRIBUTE_OFFLINE.0).unwrap();
    is_refused(world.read("e.txt"));
    is_refused(world.files.to_search(&world.at("chosen")));
    is_refused(world.write("new.txt", "x", false));
    world.files.over(1);
    is_refused(world.read("chosen/a.txt"));
    assert!(!world.files.has_looked_beside(1));
}

#[test]
fn what_was_picked_is_there_for_each_call() {
    let world = World::new("wall-picked", &[Grant::Read(Read::Picked)]);
    world.files.pick(vec![(world.at("elsewhere").into(), true)]);
    is_refused(world.read("elsewhere/c.txt"));
    world.choose(1, &["d.txt"]);
    assert_eq!(world.read("elsewhere/c.txt"), Ok("elsewhere/c.txt".into()));
    is_refused(world.read("d.txt"));
    is_refused(world.write("elsewhere/new.txt", "x", false));
    let picked = ["e.txt", "none.txt"].map(|file| (world.at(file).into(), false));
    world.files.pick(picked.into());
    is_refused(world.read("elsewhere/c.txt"));
    assert_eq!(world.read("e.txt"), Ok("e.txt".into()));
    is_refused(world.read("d.txt"));
    // What isn't there now may be on a drive that isn't.
    let names = |folders| -> Vec<String> {
        let picked = world.files.picked(folders);
        picked.into_iter().map(|item| item.name).collect()
    };
    assert_eq!((names(false), names(true)), (vec!["e.txt".to_owned()], Vec::new()));
    let world = World::new("wall-picked-2", &[Grant::Write(Write::Picked)]);
    world.files.pick(vec![(world.at("elsewhere").into(), true)]);
    world.choose(1, &[]);
    is_refused(world.read("elsewhere/c.txt"));
    assert_eq!(world.write("elsewhere/new.txt", "x", false), Ok("new.txt".into()));
    assert_eq!(world.write("elsewhere/c.txt", "anew", true), Ok("c.txt".into()));
    is_refused(world.write("e.txt", "x", true));
}

/// Where a plugin puts something, it can say where that is, though it can't look into anything there.
#[test]
fn a_folder_that_something_goes_to_can_be_shown() {
    let world = World::new("wall-show", &[BESIDE, Grant::Write(Write::Picked)]);
    world.files.pick(vec![(world.at("elsewhere").into(), true)]);
    world.choose(1, &["d.txt", "chosen"]);
    let shown = |inside: &str| world.files.to_show(&world.at(inside)).map(|(_, item)| item.name);
    assert_eq!(shown("elsewhere"), Ok("elsewhere".into()));
    assert_eq!(shown("chosen/inside"), Ok("inside".into()));
    assert_eq!(
        world
            .files
            .to_open(&world.at("elsewhere"))
            .map(|(_, is_folder)| is_folder),
        Ok(true)
    );
    is_refused(shown("d.txt"));
    is_refused(shown("elsewhere/c.txt"));
    is_refused(world.files.list(&world.at("elsewhere")));
}

#[test]
fn a_new_file_goes_into_a_chosen_folder_and_replaces_nothing_there() {
    let world = World::new("wall-into", &[BESIDE]);
    world.choose(1, &["chosen"]);
    assert_eq!(world.write("chosen/new.txt", "x", false), Ok("new.txt".into()));
    assert_eq!(world.write("chosen/inside/b.txt", "x", false), Ok("b (2).txt".into()));
    is_refused(world.write("chosen/inside/b.txt", "x", true));
    is_refused(world.write("elsewhere/new.txt", "x", false));
}

#[test]
fn a_file_has_the_date_that_the_code_gives_it() {
    let world = World::new("wall-dates", &[BESIDE, REPLACE]);
    world.choose(1, &["d.txt"]);
    // Windows' own dates begin in 1601.
    let old = -1_000_000_500;
    for (inside, over, by_program) in [
        ("new.js", false, false),
        ("d.txt", true, false),
        ("new.txt", false, true),
    ] {
        let how = Written {
            by_program,
            modified: Some(old),
            ..Written::default()
        };
        let (number, _) = world.files.create(&world.at(inside), over, how).unwrap();
        assert_eq!(world.files.finish(number).unwrap().modified, old, "{inside}");
    }
    let how = Written {
        modified: Some(i64::MIN),
        ..Written::default()
    };
    let none = world.files.create(&world.at("none.txt"), false, how);
    assert!(matches!(none, Err(Failure::Said(_))), "{none:?}");
}

#[test]
fn what_a_stranger_sent_is_marked_as_a_download() {
    let world = World::new("wall-mark", &[BESIDE]);
    world.choose(1, &["d.txt"]);
    for (name, by_program, downloaded) in [
        ("offer.docm", false, true),
        ("sheet.xlsx", true, true),
        ("own.docm", false, false),
    ] {
        let how = Written {
            by_program,
            modified: Some(5_000),
            downloaded,
        };
        let (number, _) = world.files.create(&world.at(name), false, how).unwrap();
        let made = world.files.finish(number).unwrap();
        assert_eq!(
            zone_of(Path::new(&made.path)).unwrap(),
            downloaded.then_some(3),
            "{name}"
        );
        assert_eq!(made.modified, 5_000, "the mark comes before the date");
    }
}

#[test]
fn two_names_of_a_file_are_known_for_one() {
    let world = World::new("wall-identity", &[READ]);
    fs::hard_link(world.at("d.txt"), world.at("chosen/also.txt")).unwrap();
    world.choose(1, &["d.txt", "chosen"]);
    let identity = |inside: &str| world.files.identity(&world.at(inside));
    let (id, links) = identity("d.txt").unwrap();
    assert_eq!(links, 2);
    assert_eq!(identity("chosen/also.txt"), Ok((id.clone(), 2)));
    let (other, links) = identity("chosen/a.txt").unwrap();
    assert!(other != id && links == 1);
    assert_ne!(identity("chosen").unwrap().0, id);
    is_refused(identity("e.txt"));
}

#[test]
fn a_temporary_folder_goes_with_its_call() {
    let world = World::new("wall-temporary", &[READ]);
    assert_eq!(
        world.files.temporary(None),
        Err(Failure::Cancelled),
        "nobody waits for it"
    );
    world.choose(1, &["d.txt"]);
    assert_eq!(world.files.temporary(Some(2)), Err(Failure::Cancelled));
    let folders = [Some(1), None].map(|owner| world.files.temporary(owner).unwrap().path);
    for folder in &folders {
        let file = format!(r"{folder}\a.txt");
        let (number, _) = world.files.create(&file, false, Written::default()).unwrap();
        world.files.write(number, b"some text").unwrap();
        world.files.finish(number).unwrap();
        assert_eq!(world.files.read(&file, 0, None), Ok((9, b"some text".to_vec())));
    }
    world.choose(2, &["d.txt"]);
    world.files.over(1);
    let are_there = || folders.each_ref().map(|folder| Path::new(folder).exists());
    assert_eq!(are_there(), [false, true]);
    world.files.over(2);
    assert_eq!(are_there(), [false, false]);
}

/// A folder that is only looked at mustn't download all there is in it.
#[test]
fn what_is_only_online_is_read_for_somebody_who_asked_for_it() {
    let offline = |world: &World, inside: &str| {
        set_attributes(Path::new(&world.at(inside)), FILE_ATTRIBUTE_OFFLINE.0).unwrap();
    };
    let world = World::new("wall-online", &[READ, Grant::Read(Read::Shown)]);
    offline(&world, "d.txt");
    let items = world.give(1, How::Shown, &["d.txt", "e.txt"]);
    assert!(items[0].is_online && !items[1].is_online);
    assert!(world.files.stat(&world.at("d.txt")).unwrap().unwrap().is_online);
    is_refused(world.read("d.txt"));
    is_refused(world.files.hash(&world.at("d.txt"), 0, None));
    is_refused(world.files.contents(&world.at("d.txt")));
    assert!(world.read("e.txt").is_ok());
    world.choose(2, &["d.txt"]);
    assert!(world.read("d.txt").is_ok());
}

#[test]
fn how_much_is_in_a_folder_and_what_only_the_same_bytes_have() {
    let world = World::new("wall-total", &[READ]);
    make_junction(Path::new(&world.at("chosen/out")), Path::new(&world.at("elsewhere"))).unwrap();
    world.choose(1, &["chosen", "d.txt"]);
    let size = "chosen/a.txt".len() + "chosen/inside/b.txt".len();
    assert_eq!(world.files.total(&world.at("chosen")), Ok((size as u64, 2)));
    assert_eq!(world.files.total(&world.at("d.txt")), Ok((5, 1)));
    is_refused(world.files.total(&world.at("elsewhere")));
    let hash = |inside: &str, from, length| world.files.hash(&world.at(inside), from, length);
    assert_eq!(hash("d.txt", 0, None), Ok(blake3::hash(b"d.txt").to_hex().to_string()));
    assert_eq!(hash("d.txt", 1, Some(3)), Ok(blake3::hash(b".tx").to_hex().to_string()));
    assert_eq!(hash("d.txt", 9, Some(3)), Ok(blake3::hash(b"").to_hex().to_string()));
    let long: Vec<u8> = (0..=250).cycle().take(PIECE + 1).collect();
    fs::write(world.at("chosen/long"), &long).unwrap();
    assert_eq!(
        hash("chosen/long", 0, None),
        Ok(blake3::hash(&long).to_hex().to_string())
    );
    is_refused(hash("e.txt", 0, None));
}

/// Many a program wants to make the file itself, and goes by the end of its name.
#[test]
fn a_program_writes_a_file_that_the_code_begins() {
    let world = World::new("wall-by-program", &[READ, BESIDE, REPLACE]);
    world.choose(1, &["d.txt"]);
    let begin = |inside: &str, over| world.files.create(&world.at(inside), over, BY_PROGRAM).unwrap();
    let (number, path) = begin("new.jpg", false);
    let at = Path::new(&path);
    assert_eq!(at.parent(), Some(world.scratch.path()));
    assert!(at.extension().is_some_and(|end| end == "jpg") && at.exists());
    assert!(matches!(world.files.write(number, b"x"), Err(Failure::Broken(_))));
    fs::remove_file(at).unwrap();
    fs::write(at, "from a program").unwrap();
    assert_eq!(world.files.finish(number).unwrap().name, "new.jpg");
    assert_eq!(world.on_disk("new.jpg"), "from a program");
    assert!(!at.exists());
    let (number, path) = begin("d.txt", true);
    fs::write(path, "anew").unwrap();
    assert_eq!(world.files.finish(number).unwrap().name, "d.txt");
    assert_eq!(world.on_disk("d.txt"), "anew");
    // One that the program took away, and one that nobody wants.
    let (number, path) = begin("gone", false);
    fs::remove_file(path).unwrap();
    assert!(matches!(world.files.finish(number), Err(Failure::Said(_))));
    let before = world.names("");
    let (number, _) = begin("unwanted", false);
    world.files.drop(number);
    assert_eq!(world.names(""), before);
}

/// Windows ends a program only a moment after Glint has asked for that, and its files are held until then.
#[test]
fn what_a_program_holds_still_goes_once_it_lets_go() {
    /// Lets others read and write the file, and not remove it: `FILE_SHARE_READ | FILE_SHARE_WRITE`.
    const SHARED_BUT_TO_STAY: u32 = 0x3;
    let world = World::new("held-by-program", &[BESIDE]);
    world.choose(1, &["d.txt"]);
    let before = world.names("");
    let (number, path) = world.files.create(&world.at("half.mp4"), false, BY_PROGRAM).unwrap();
    let mut options = fs::OpenOptions::new();
    let held = options.write(true).share_mode(SHARED_BUT_TO_STAY).open(&path).unwrap();
    world.files.drop(number);
    assert!(Path::new(&path).exists());
    drop(held);
    // Nobody says when it is gone.
    for _ in 0..800 {
        if !Path::new(&path).exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(world.names(""), before);
}

#[test]
fn a_program_runs_in_any_folder_that_is_there() {
    let world = World::new("run-in", &[]);
    let folder = world.at("elsewhere");
    is_refused(world.files.stat(&folder));
    assert_eq!(to_run_in(&folder).unwrap(), Path::new(&folder));
    assert!(matches!(
        to_run_in(&world.at("elsewhere/c.txt")),
        Err(Failure::Broken(_))
    ));
    assert!(matches!(to_run_in("elsewhere"), Err(Failure::Broken(_))));
    assert!(matches!(to_run_in(&world.at("gone")), Err(Failure::Said(_))));
}

#[test]
fn nothing_goes_on_once_nobody_waits() {
    let world = World::new("wall-end", &[READ, BESIDE, Grant::Read(Read::Picked)]);
    world.files.pick(vec![(world.at("elsewhere").into(), true)]);
    let before = world.names("");
    world.choose(1, &["d.txt"]);
    for (inside, how) in [("new.txt", Written::default()), ("other.txt", BY_PROGRAM)] {
        world.files.create(&world.at(inside), false, how).unwrap();
    }
    world.files.end();
    assert_eq!(world.names(""), before);
    is_refused(world.read("d.txt"));
    is_refused(world.read("elsewhere/c.txt"));
}
