//! Tests of the data's place, its file and the copy to another one.

use super::home::{Entry, FILE, NAME};
use super::*;
use crate::testing::{Scratch, name_with};
use glint_win::files::make_junction;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};

/// A saved state that isn't the same as another one's.
fn settings(of: &str) -> String {
    format!(r#"{{"state":{{}},"version":0,"of":"{of}"}}"#)
}

/// A person's folders in a scratch one, and another drive's.
struct Person {
    scratch: Scratch,
    home: Home,
}

impl Person {
    /// One with a Glint that has saved something of each kind.
    fn new(test: &str) -> Self {
        let scratch = Scratch::new(&format!("data-folder-{test}"));
        let home = Home {
            roaming: scratch.path().join("Roaming").join("glint"),
            local: scratch.path().join("Local").join("glint"),
            program: None,
            recycle: |items| {
                for item in items {
                    let gone = if item.is_dir() {
                        fs::remove_dir_all(item)
                    } else {
                        fs::remove_file(item)
                    };
                    gone.unwrap();
                }
                Ok(())
            },
        };
        let person = Self { scratch, home };
        person.put("Roaming/glint/state.json", &settings("this person"));
        for (file, text) in [
            ("Roaming/glint/updater.json", "version"),
            ("Roaming/glint/plugins/clock/index.js", "a clock"),
            ("Roaming/glint/plugin-data/clock.json", "twelve"),
            ("Local/glint/marks.jsonl", "marks"),
            ("Local/glint/tools/ffmpeg/ffmpeg.exe", "a program"),
            // What isn't copied.
            ("Local/glint/tools/.ffprobe.exe.7.0.glint-tmp", "half a"),
            ("Local/glint/plugin-engine/cache/of/it", "made again"),
            ("Local/glint/EBWebView/old", "a web view"),
        ] {
            person.put(file, text);
        }
        person
    }

    fn path(&self, inside: &str) -> PathBuf {
        inside
            .split('/')
            .fold(self.scratch.path().to_path_buf(), |path, part| path.join(part))
    }

    fn put(&self, inside: &str, text: &str) {
        let path = self.path(inside);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn folder(&self, inside: &str) -> Place {
        let folder = self.path(inside);
        fs::create_dir_all(&folder).unwrap();
        Place::Chosen(folder)
    }

    /// Every file in the folder at `inside` with its text.
    fn files(&self, inside: &str) -> BTreeMap<String, String> {
        let top = self.path(inside);
        let (mut files, mut unread) = (BTreeMap::new(), vec![top.clone()]);
        while let Some(folder) = unread.pop() {
            for entry in fs::read_dir(folder).unwrap().flatten() {
                if entry.file_type().unwrap().is_dir() {
                    unread.push(entry.path());
                } else {
                    let inside = into_text(entry.path().strip_prefix(&top).unwrap()).replace('\\', "/");
                    files.insert(inside, fs::read_to_string(entry.path()).unwrap());
                }
            }
        }
        files
    }

    /// What it is to move the data to `picked`.
    ///
    /// # Errors
    ///
    /// As [`Home::plan`].
    fn plan(&self, picked: Place) -> Result<Plan, Error> {
        self.home.plan(&self.home.read().place, picked, None)
    }

    /// The first go to `place`, by a Glint that has ended.
    fn copy_to(&self, place: &Place) {
        self.home
            .begin(place, self.home.has_data(place), &|_| ControlFlow::Continue(()))
            .unwrap();
        self.has_ended();
    }

    /// A Glint that has ended was told to use what is at `place`.
    fn use_at(&self, place: &Place) {
        self.home.go_to(place, Step::Found).unwrap();
        self.has_ended();
    }

    /// The Glint that began the move has ended: no process has the id 0.
    fn has_ended(&self) {
        let mut entry = self.home.read();
        entry.next.as_mut().unwrap().by = 0;
        self.home.write(entry).unwrap();
    }

    /// The next start.
    ///
    /// # Errors
    ///
    /// As [`Home::finish`].
    fn finish(&self) -> Result<(), Error> {
        self.home.finish().expect("a move was begun").result
    }
}

/// Stops a copy once more than so many bytes are copied. Then it stays stopped.
fn stop_after(bytes: u64) -> impl Fn(u64) -> ControlFlow<()> {
    let most = std::cell::Cell::new(0);
    move |copied| {
        most.set(copied.max(most.get()));
        if most.get() > bytes {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// What a copy of [`Person::new`]'s data in one folder is.
fn all() -> BTreeMap<String, String> {
    [
        ("glint.lock", ""),
        ("marks.jsonl", "marks"),
        ("plugin-data/clock.json", "twelve"),
        ("plugins/clock/index.js", "a clock"),
        ("state.json", &settings("this person")),
        ("tools/ffmpeg/ffmpeg.exe", "a program"),
        ("updater.json", "version"),
    ]
    .map(|(file, text)| (file.to_owned(), text.to_owned()))
    .into()
}

#[test]
fn the_data_goes_to_one_folder_and_back_to_the_two_usual_ones() {
    let person = Person::new("there-and-back");
    let there = person.folder("D/Glint");
    let before = (person.files("Roaming/glint"), person.files("Local/glint/tools"));
    assert!(!person.plan(there.clone()).unwrap().has_data);
    person.copy_to(&there);
    assert_eq!(
        person.home.read().place,
        Place::Usual,
        "it is the one in use until the next start"
    );
    person.finish().unwrap();
    assert_eq!(person.files("D/Glint"), all());
    assert_eq!(
        (person.files("Roaming/glint"), person.files("Local/glint/tools")),
        before,
        "what was there stays"
    );
    let entry = person.home.read();
    assert_eq!(
        (entry.place, entry.next, entry.left),
        (there.clone(), None, Some(Place::Usual))
    );
    assert!(person.home.finish().is_none(), "there is nothing left to do");

    // What the folder has by now goes back to where each part belongs, in the place of what is still there.
    person.put("D/Glint/state.json", &settings("a later day"));
    person.put("Local/glint/window.json", "small");
    person.put("Local/glint/a letter.txt", "dear");
    assert!(person.plan(Place::Usual).unwrap().has_data);
    person.copy_to(&Place::Usual);
    person.finish().unwrap();
    assert_eq!(person.home.read().place, Place::Usual);
    let back = person.files("Roaming/glint");
    assert_eq!(back.get("state.json"), Some(&settings("a later day")));
    assert_eq!(back.keys().collect::<Vec<_>>(), before.0.keys().collect::<Vec<_>>());
    let back: Vec<String> = person.files("Local/glint").into_keys().collect();
    let expected = ["a letter.txt", FILE, "marks.jsonl", "tools/ffmpeg/ffmpeg.exe"];
    assert_eq!(back, expected, "what the person put there stays");
}

#[test]
fn what_was_left_goes_when_the_person_says_so_and_nothing_else_does() {
    let person = Person::new("left");
    person.copy_to(&person.folder("D/Glint"));
    person.finish().unwrap();
    person.put("Roaming/glint/a letter.txt", "dear");
    person.home.delete_left().unwrap();
    let names = |inside: &str| person.files(inside).into_keys().collect::<Vec<_>>();
    assert_eq!(names("Roaming/glint"), ["a letter.txt"]);
    assert_eq!(names("Local/glint"), [FILE], "that says where the data is");
    assert_eq!(person.home.read().left, None);
    assert_eq!(person.files("D/Glint"), all());

    // A folder that the person chose goes with it, unless something else is in it.
    person.copy_to(&person.folder("E/Glint"));
    person.finish().unwrap();
    person.home.delete_left().unwrap();
    assert!(!person.path("D/Glint").exists());
    person.copy_to(&person.folder("D/Glint"));
    person.finish().unwrap();
    person.put("E/Glint/a letter.txt", "dear");
    person.home.delete_left().unwrap();
    assert_eq!(names("E/Glint"), ["a letter.txt"]);
}

#[test]
fn uninstalling_without_the_data_deletes_it_where_the_person_had_it_and_nothing_else() {
    let mut person = Person::new("uninstall");
    let program = person.path("D/program");
    fs::create_dir_all(&program).unwrap();
    person.home.program = Some(program.clone());
    assert!(
        person.home.chosen().is_empty(),
        "the usual folders are the uninstaller's"
    );
    assert_eq!(person.home.remove(), Vec::<String>::new());

    for folder in ["D/one", "D/two"] {
        person.copy_to(&person.folder(folder));
        person.finish().unwrap();
    }
    let plugin = person.path("a plugin");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("index.js"), "being written").unwrap();
    make_junction(&person.path("D/two/plugins/mine"), &plugin).unwrap();
    person.put("D/one/a letter.txt", "dear");
    // A copy that waits for the next start.
    person.copy_to(&person.folder("D/three"));
    assert_eq!(person.home.chosen(), [person.path("D/two"), person.path("D/one")]);

    // Another Glint has one of them, as one on another PC can.
    let held = take(&person.path("D/two"), Duration::ZERO).unwrap().unwrap();
    let said = person.home.remove();
    let expected = format!("{}: {}", person.path("D/two").display(), Error::InUse);
    assert_eq!(said, [expected]);
    drop(held);
    assert!(person.path("D/two/state.json").exists());
    let left: Vec<String> = person.files("D/one").into_keys().collect();
    assert_eq!(left, ["a letter.txt"]);
    assert!(fs::read_dir(person.path("D/three")).unwrap().next().is_none());
    assert!(!program.join(FILE).exists() && !person.home.local.join(FILE).exists());
    assert_eq!(person.home.read(), Entry::default());

    person.use_at(&Place::Chosen(person.path("D/two")));
    person.finish().unwrap();
    assert_eq!(person.home.remove(), Vec::<String>::new());
    assert!(!person.path("D/two").exists());
    assert!(plugin.join("index.js").exists(), "only the link to it went");
    person.use_at(&Place::Chosen(person.path("D/one")));
    let mut entry = person.home.read();
    entry.place = Place::Chosen(person.path("unplugged"));
    person.home.write(entry).unwrap();
    let expected = format!("{}: {}", person.path("unplugged").display(), Error::Gone);
    assert_eq!(person.home.remove(), [expected]);
}

#[test]
fn what_changes_after_the_first_go_is_there_after_the_second() {
    let person = Person::new("second-go");
    let there = person.folder("D/Glint");
    // Open so that nobody else can read it, as a program does with a file it writes.
    let held = {
        use std::os::windows::fs::OpenOptionsExt as _;
        person.put("Local/glint/themes.json", "themes");
        File::options()
            .read(true)
            .share_mode(0)
            .open(person.path("Local/glint/themes.json"))
            .unwrap()
    };
    person.copy_to(&there);
    assert!(!person.path("D/Glint/themes.json").exists());
    drop(held);
    person.put("Roaming/glint/state.json", &settings("this person, later"));
    person.put("Roaming/glint/plugins/weather/index.js", "rain");
    fs::remove_dir_all(person.path("Roaming/glint/plugins/clock")).unwrap();
    // A folder where a file was.
    fs::remove_file(person.path("Local/glint/marks.jsonl")).unwrap();
    person.put("Local/glint/marks.jsonl/new", "marks");
    // It isn't Glint's, whatever it does there.
    person.put("D/Glint/a letter.txt", "dear");
    person.finish().unwrap();
    let files = person.files("D/Glint");
    let text = |file: &str| files.get(file).map(String::as_str);
    assert_eq!(text("state.json"), Some(&*settings("this person, later")));
    assert_eq!(text("plugins/weather/index.js"), Some("rain"));
    assert_eq!(text("marks.jsonl/new"), Some("marks"));
    assert_eq!(text("themes.json"), Some("themes"));
    assert_eq!(text("a letter.txt"), Some("dear"));
    assert!(!person.path("D/Glint/plugins/clock").exists());
    assert!(!person.path("D/Glint/glint.copying").exists());
}

#[test]
fn a_copy_that_is_stopped_or_fails_leaves_nothing_there() {
    let person = Person::new("stopped");
    let there = person.folder("D");
    let place = Place::Chosen(person.path("D").join(NAME));
    let stopped = person.home.begin(&place, false, &stop_after(10));
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert_eq!(fs::read_dir(person.path("D")).unwrap().count(), 0);
    assert_eq!(person.home.read().next, None, "the next start has nothing to finish");

    // A folder of the person's own stays, and so does what is in it.
    person.put("D/a letter.txt", "dear");
    fs::create_dir_all(person.path("D/tools")).unwrap();
    fs::write(person.path("D/tools/ffmpeg"), "in the way").unwrap();
    let failed = person.home.begin(&there, false, &|_| ControlFlow::Continue(()));
    assert!(matches!(failed, Err(Error::Uncopied { .. })), "{failed:?}");
    let left: Vec<String> = person.files("D").into_keys().collect();
    assert_eq!(left, ["a letter.txt", "tools/ffmpeg"]);
}

#[test]
fn a_copy_that_was_cut_short_goes_at_the_next_start() {
    let person = Person::new("cut-short");
    person.put("D/a letter.txt", "dear");
    let place = Place::Chosen(person.path("D").join(NAME));
    // The program is ended in the middle of the copy, when nothing has said yet that it is one.
    person.home.go_to(&place, Step::Copying).unwrap();
    let ends = person.home.copy_first(&Place::Usual, &place, &stop_after(10));
    assert!(matches!(ends, Err(Error::Cancelled)));
    assert!(person.path("D/Glint data/marks.jsonl").exists());
    person.has_ended();
    assert!(person.home.finish().is_none(), "nobody asked for half a copy");
    assert_eq!(person.files("D").into_keys().collect::<Vec<_>>(), ["a letter.txt"]);
    let entry = person.home.read();
    assert_eq!((entry.place, entry.next), (Place::Usual, None));
}

#[test]
fn a_move_that_is_called_off_is_as_if_it_never_was() {
    let person = Person::new("called-off");
    let place = Place::Chosen(person.path("D").join(NAME));
    fs::create_dir_all(person.path("D")).unwrap();
    person.copy_to(&place);
    assert!(person.path("D/Glint data/state.json").exists());
    person.home.call_off().unwrap();
    assert_eq!(fs::read_dir(person.path("D")).unwrap().count(), 0);
    assert!(person.home.finish().is_none());
    assert_eq!(person.home.read().place, Place::Usual);
}

#[test]
fn a_move_waits_for_the_glint_that_began_it_and_stays_undone_without_its_folder() {
    let person = Person::new("fails");
    let there = person.folder("D/Glint");
    person.copy_to(&there);
    let mut entry = person.home.read();
    let this_program = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "data_folder::tests::waits_to_be_ended"])
        .stdout(std::process::Stdio::null())
        .spawn();
    let mut other = this_program.unwrap();
    entry.next.as_mut().unwrap().by = other.id();
    person.home.write(entry).unwrap();
    assert!(person.home.finish().is_none(), "that Glint still runs");
    other.kill().unwrap();
    other.wait().unwrap();

    // The drive is unplugged.
    fs::rename(person.path("D"), person.path("unplugged")).unwrap();
    assert!(matches!(person.finish(), Err(Error::Gone)));
    let entry = person.home.read();
    assert_eq!((entry.place, entry.next, entry.left), (Place::Usual, None, None));
    assert_eq!(person.files("Roaming/glint").len(), 4, "nothing of the old one is gone");
}

/// Not a test: the other Glint of the one above.
#[test]
#[ignore = "it only waits"]
fn waits_to_be_ended() {
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_copy_isnt_brought_up_to_date_with_a_drive_that_was_put_back_or_is_gone() {
    let mut person = Person::new("put-back");
    let program = person.path("D/program");
    fs::create_dir_all(&program).unwrap();
    person.home.program = Some(program);
    let there = person.folder("D/Glint");
    let before = person.files("Roaming/glint");
    person.copy_to(&there);
    // C: is as it was a week ago: other settings, no plugins, and no word of a move.
    fs::remove_dir_all(person.path("Roaming")).unwrap();
    person.put("Roaming/glint/state.json", "old settings");
    fs::remove_file(person.path("Local/glint").join(FILE)).unwrap();
    person.finish().unwrap();
    assert_eq!(
        person.home.read().place,
        there,
        "it is written down beside the program too"
    );
    assert_eq!(person.files("D/Glint"), all());

    // From there on to another folder, and the first one is gone before the next start.
    let elsewhere = person.folder("E/Glint");
    person.copy_to(&elsewhere);
    fs::remove_dir_all(person.path("D/Glint")).unwrap();
    person.finish().unwrap();
    assert_eq!(person.files("E/Glint"), all());
    assert_eq!(before.len(), 4);
}

#[test]
fn the_later_word_counts_and_each_person_has_their_own() {
    let mut person = Person::new("words");
    let program = person.path("D/program");
    fs::create_dir_all(&program).unwrap();
    let entry = |place: &Place| Entry {
        place: place.clone(),
        ..Entry::default()
    };
    let (one, two) = (person.folder("D/one"), person.folder("D/two"));
    // Written before there was a file beside the program, then with it, then again without.
    person.home.write(entry(&one)).unwrap();
    std::thread::sleep(Duration::from_millis(3));
    person.home.program = Some(program.clone());
    person.home.write(entry(&two)).unwrap();
    assert_eq!(person.home.read().place, two);
    person.home.program = None;
    std::thread::sleep(Duration::from_millis(3));
    person.home.write(entry(&one)).unwrap();
    person.home.program = Some(program);
    assert_eq!(person.home.read().place, one);
    // However the folder is written, it is the same person's. Another's says nothing about it.
    let shouted = PathBuf::from(into_text(&person.home.local).to_uppercase());
    let same = Home {
        local: shouted,
        ..person.home.clone()
    };
    assert_eq!(same.read().place, one);
    let other = Home {
        local: person.path("Local/other"),
        ..person.home.clone()
    };
    assert_eq!(other.read(), Entry::default());
    other.write(entry(&two)).unwrap();
    assert_eq!((other.read().place, person.home.read().place), (two, one));
    fs::write(person.home.local.join(FILE), "{ not what it was").unwrap();
    person.home.program = None;
    assert_eq!(person.home.read(), Entry::default());
}

#[test]
fn an_empty_folder_is_used_as_it_is_and_any_other_gets_one_of_its_own() {
    let person = Person::new("places");
    let empty = person.folder("D/empty");
    assert_eq!(person.plan(empty.clone()).unwrap().to, empty);
    let new = Place::Chosen(person.path("D/not there yet"));
    assert_eq!(person.plan(new.clone()).unwrap().to, new);
    person.put("D/photos/a.jpg", "a cat");
    let own = Place::Chosen(person.path("D/photos").join(NAME));
    let plan = person.plan(person.folder("D/photos")).unwrap();
    assert_eq!((&plan.to, plan.has_data), (&own, false));
    let bytes = all().values().map(|text| text.len() as u64).sum::<u64>();
    assert_eq!(plan.bytes, Some(bytes), "without what nothing reads any more");
    assert!(
        plan.fits()
            && !Plan {
                free: Some(bytes - 1),
                ..plan
            }
            .fits()
    );
    person.put("D/photos/Glint data/b.jpg", "a dog");
    assert!(matches!(person.plan(person.folder("D/photos")), Err(Error::Occupied)));
    // A folder with Glint's data in it, as the one of a portable copy, or its own for that.
    person.put("D/portable/data/glint.lock", "");
    let portable = person.folder("D/portable/data");
    let plan = person.plan(portable.clone()).unwrap();
    assert_eq!((plan.to, plan.has_data), (portable, true));
    person.put("D/music/Glint data/state.json", &settings("this person"));
    assert!(person.plan(person.folder("D/music")).unwrap().has_data);
    // Another program has a file of that name.
    person.put("D/other/state.json", r#"{"state":"idle"}"#);
    let plan = person.plan(person.folder("D/other")).unwrap();
    assert_eq!(
        (plan.to, plan.has_data),
        (Place::Chosen(person.path("D/other").join(NAME)), false)
    );
    // What a copy that wasn't finished left is no data, and nobody else's either.
    person.put("D/cut short/tools/ffmpeg.exe", "half a");
    person.put(
        "D/cut short/glint.copying",
        r#"{"tools":"folder","tools\\ffmpeg.exe":{"file":[9,1]}}"#,
    );
    let cut_short = person.folder("D/cut short");
    let plan = person.plan(cut_short.clone()).unwrap();
    assert_eq!((&plan.to, plan.has_data), (&cut_short, false));
    person.copy_to(&cut_short);
    person.finish().unwrap();
    assert_eq!(person.files("D/cut short"), all());
}

#[test]
fn a_folder_that_wont_do_is_refused_with_a_reason() {
    let person = Person::new("refused");
    assert!(matches!(person.plan(Place::Usual), Err(Error::Same)));
    // The usual folders are the usual place, whichever is picked.
    assert!(matches!(person.plan(person.folder("Local/glint")), Err(Error::Same)));
    assert!(matches!(
        person.plan(person.folder("Local/glint/tools/new")),
        Err(Error::Nested)
    ));
    let there = person.folder("D/Glint");
    person.copy_to(&there);
    person.finish().unwrap();
    assert!(matches!(person.plan(there.clone()), Err(Error::Same)));
    // Reached by another way, it is the same folder.
    let way = person.path("way");
    make_junction(&way, &person.path("D/Glint")).unwrap();
    assert!(matches!(person.plan(Place::Chosen(way)), Err(Error::Same)));
    assert!(matches!(
        person.plan(person.folder("D/Glint/more/of/it")),
        Err(Error::Nested)
    ));
    assert!(matches!(
        person.plan(person.folder("Local/glint/more")),
        Err(Error::Nested)
    ));
    let plan = person.plan(Place::Usual).unwrap();
    assert!(plan.has_data && plan.is_old, "what was left there");
    // One with the data in it can't take its place, though Glint has been there too.
    person.put("D/state.json", &settings("this person"));
    assert!(matches!(person.plan(person.folder("D")), Err(Error::Nested)));

    let scoops = person.folder("scoop/apps/glint/1.0.0");
    let Place::Chosen(program) = &scoops else {
        unreachable!()
    };
    let refused = person.home.plan(&Place::Usual, scoops.clone(), Some(program));
    assert!(matches!(refused, Err(Error::Scoops)));
    let odd = person.path("D").join(name_with("x", 0xD800, "y"));
    assert!(matches!(person.plan(Place::Chosen(odd)), Err(Error::Unnamable)));
    let used = person.folder("D/used");
    let Place::Chosen(folder) = &used else { unreachable!() };
    let lock = take(folder, Duration::ZERO).unwrap();
    assert!(matches!(person.plan(used.clone()), Err(Error::InUse)));
    drop(lock);
    let plan = person.plan(used).unwrap();
    assert!(plan.has_data && !plan.is_old);
    // Once its drive is unplugged, there is nothing to copy, and any folder can still be used.
    fs::rename(person.path("D/Glint"), person.path("unplugged")).unwrap();
    let plan = person.plan(person.folder("E")).unwrap();
    assert!(plan.bytes.is_none() && plan.fits());
}

#[test]
fn data_that_is_there_is_used_as_it_is() {
    let person = Person::new("used");
    person.put("D/Glint/state.json", &settings("another PC"));
    let there = person.folder("D/Glint");
    person.use_at(&there);
    person.finish().unwrap();
    let entry = person.home.read();
    assert_eq!(
        (entry.place, entry.left),
        (there, None),
        "the old data is still its own"
    );
    assert_eq!(person.files("D/Glint").len(), 2, "that, and what says who has it");
    let gone = Place::Chosen(person.path("E/Glint"));
    person.use_at(&gone);
    assert!(matches!(person.finish(), Err(Error::Gone)));
    // The usual place will do without any, as the way out when the folder can't be found.
    fs::remove_dir_all(person.path("Roaming/glint")).unwrap();
    person.use_at(&Place::Usual);
    person.finish().unwrap();
    assert_eq!(person.home.read().place, Place::Usual);
}

#[test]
fn a_plugin_that_is_being_written_is_still_the_same_folder() {
    let person = Person::new("links");
    person.put("source/my plugin/index.js", "mine");
    make_junction(
        &person.path("Roaming/glint/plugins/mine"),
        &person.path("source/my plugin"),
    )
    .unwrap();
    person.copy_to(&person.folder("D/Glint"));
    let link = person.path("D/Glint/plugins/mine");
    assert_eq!(crate::fsx::link_target(&link), Some(person.path("source/my plugin")));
    person.home.call_off().unwrap();
    assert!(!link.exists());
    assert!(
        person.path("source/my plugin/index.js").exists(),
        "the link goes, and never what it leads to"
    );
}

#[test]
fn a_chosen_folder_has_all_of_the_data_and_is_named_when_it_is_missing() {
    use crate::host::PathResolver;
    let folder = Path::new(r"E:\Glint data");
    {
        let _chosen = testing::as_chosen(folder, true);
        assert_eq!(PathResolver.app_data_dir().unwrap(), folder);
        assert_eq!(PathResolver.app_local_data_dir().unwrap(), folder);
        assert_eq!((chosen(), is_missing()), (Some(folder), false));
        assert_eq!(usual_folders().len(), 2, "plugins are kept out of those as well");
        assert_eq!(PathResolver.temp_dir(), std::env::temp_dir().join("Glint"));
    }
    let _missing = testing::as_chosen(folder, false);
    assert!(is_missing());
    let why = PathResolver.app_data_dir().unwrap_err().to_string();
    assert_eq!(why, r"Glint's data folder isn't there: E:\Glint data");
    assert!(crate::tools::local_data_dir().is_none());
}

#[test]
fn any_other_run_goes_by_the_usual_folders() {
    assert_eq!((chosen(), is_missing()), (None, false));
    assert_eq!(usual_folders(), [] as [PathBuf; 0]);
    assert!(matches!(hold(), Hold::Held));
    assert!(can_change());
    let _portable = crate::portable::testing::as_portable(r"E:\Glint");
    assert!(!can_change(), "its data goes where it goes");
}

#[test]
fn a_folder_is_there_when_glint_has_been_in_it() {
    let scratch = Scratch::new("data-folder-there");
    assert!(!is_there(scratch.path()), "another drive's, with the same name");
    fs::write(scratch.path().join(LOCK), "").unwrap();
    assert!(is_there(scratch.path()));
    assert_eq!(scratch.path().join(LOCK).file_name(), Some(OsStr::new("glint.lock")));
}
