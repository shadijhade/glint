use super::*;
use crate::host::async_runtime::block_on;
use crate::shell::transfer;
use crate::testing::Scratch;
use std::sync::{Mutex, PoisonError};

/// A folder with files that a plan is about. What it recycles goes to a folder beside, and never to the PC's own bin.
struct World {
    scratch: Scratch,
    /// The operations that were asked for, by what each is and how many items it is for.
    asked: Mutex<Vec<(&'static str, usize)>>,
    /// How many are done, each time that was said.
    at: Mutex<Vec<usize>>,
}

impl World {
    fn new(name: &str, files: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        for file in files {
            let path = scratch.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, file).unwrap();
        }
        fs::create_dir(scratch.path().join("bin")).unwrap();
        Self {
            scratch,
            asked: Mutex::default(),
            at: Mutex::default(),
        }
    }

    fn at(&self, inside: &str) -> PathBuf {
        self.scratch.path().join(inside.replace('/', r"\"))
    }

    fn step(&self, path: &str, what: Deed) -> Step {
        let path = self.at(path);
        Step {
            is_folder: path.is_dir(),
            path,
            what,
        }
    }

    fn recycle(&self, path: &str) -> Step {
        self.step(path, Deed::Recycle)
    }

    fn rename(&self, path: &str, to: &str) -> Step {
        self.step(path, Deed::Rename(to.into()))
    }

    fn shift(&self, path: &str, to: &str) -> Step {
        self.step(path, Deed::Move(self.at(to)))
    }

    fn copy(&self, path: &str, to: &str) -> Step {
        self.step(path, Deed::Copy(self.at(to)))
    }

    /// Does an operation at once.
    ///
    /// # Errors
    ///
    /// As it has them.
    fn operates(&self, op: FileOp) -> Result<Performed, shell::Error> {
        let asked = match &op {
            FileOp::Delete { paths, .. } => ("recycle", paths.len()),
            FileOp::MoveBack { items } => ("move", items.len()),
            FileOp::CopyInto { items } => ("copy", items.len()),
            _ => panic!("no plan does this: {op:?}"),
        };
        lock(&self.asked).push(asked);
        let FileOp::Delete { paths, .. } = op else {
            return transfer(0, op, Mover::Glint);
        };
        let (mut done, mut too_big) = (Vec::new(), Vec::new());
        for from in paths {
            if from.ends_with("big") {
                too_big.push(from);
                continue;
            }
            let to = self.at("bin").join(from.file_name().unwrap());
            fs::rename(&from, &to).unwrap();
            done.push(Done { from, to: Some(to) });
        }
        if too_big.is_empty() {
            Ok(Performed {
                completed: true,
                cancelled: false,
                items: done,
                uncarried: Vec::new(),
            })
        } else {
            Err(shell::Error::incomplete(done, shell::Error::TooBig(too_big)))
        }
    }

    /// Does these steps, all of the plan.
    fn carry_out(&self, steps: Vec<Step>) -> Carried {
        self.carry_out_until(steps, &AtomicBool::new(false))
    }

    fn carry_out_until(&self, steps: Vec<Step>, stop: &AtomicBool) -> Carried {
        let said = std::sync::Arc::new(Mutex::new(Vec::new()));
        let hears = said.clone();
        let at = Channel::new(move |done| {
            lock(&hears).push(done);
            Ok(())
        });
        let operate = |op| std::future::ready(self.operates(op));
        let steps = steps.into_iter().enumerate().collect();
        let carried = block_on(carry_out_by(operate, steps, stop, &at));
        lock(&self.at).append(&mut lock(&said));
        carried
    }

    /// The paths of all files, from the folder on.
    fn files(&self) -> Vec<String> {
        fn walk(folder: &Path, root: &Path, files: &mut Vec<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, files);
                } else {
                    files.push(into_text(path.strip_prefix(root).unwrap()).replace('\\', "/"));
                }
            }
        }
        let mut files = Vec::new();
        walk(self.scratch.path(), self.scratch.path(), &mut files);
        files.sort();
        files
    }

    fn read(&self, inside: &str) -> String {
        fs::read_to_string(self.at(inside)).unwrap()
    }

    fn asked(&self) -> Vec<(&'static str, usize)> {
        mem::take(&mut lock(&self.asked))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn names_go_from_one_item_to_another() {
    let world = World::new("doing-names", &["a.txt", "b.txt", "c.txt", "d.txt"]);
    let steps = vec![
        world.rename("a.txt", "b.txt"),
        world.rename("b.txt", "a.txt"),
        world.rename("c.txt", "C.TXT"),
        world.rename("d.txt", "a.txt"),
    ];
    let carried = world.carry_out(steps);
    assert_eq!((carried.done, carried.trouble), (vec![0, 1, 2, 3], None));
    assert_eq!(world.files(), ["C.TXT", "a (2).txt", "a.txt", "b.txt"]);
    assert_eq!(
        (world.read("a.txt"), world.read("b.txt")),
        ("b.txt".into(), "a.txt".into())
    );
    assert_eq!(world.read("a (2).txt"), "d.txt");
    // What puts them back is one thing, as they changed all at once.
    let [Change::Renamed(pairs)] = &carried.changes[..] else {
        panic!("{:?}", carried.changes);
    };
    assert_eq!(pairs.len(), 4);
}

/// Each step means the item that was there when the plan was made.
#[test]
fn a_step_finds_its_item_wherever_the_ones_before_took_it() {
    let world = World::new("doing-order", &["in/a.txt", "in/b.txt", "in/sub/c.txt", "d.txt"]);
    let steps = vec![
        world.rename("in", "Album"),
        world.shift("in/a.txt", "in/2026/12"),
        world.rename("in/a.txt", "first.txt"),
        world.shift("in/sub", "new"),
        world.recycle("in/sub/c.txt"),
        world.rename("d.txt", "a.txt"),
        world.copy("in/b.txt", "in/2026/12"),
    ];
    let carried = world.carry_out(steps);
    assert_eq!((carried.done, carried.trouble), ((0..7).collect(), None));
    let files = [
        "Album/2026/12/b.txt",
        "Album/2026/12/first.txt",
        "Album/b.txt",
        "a.txt",
        "bin/c.txt",
    ];
    assert_eq!(world.files(), files);
    assert!(world.at("new/sub").is_dir());
    let made: Vec<&PathBuf> = carried
        .changes
        .iter()
        .filter_map(|change| match change {
            Change::Made(folders) => Some(folders),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        made,
        [&world.at("Album/2026"), &world.at("Album/2026/12"), &world.at("new")]
    );
    assert_eq!(world.asked(), [("move", 1), ("move", 1), ("recycle", 1), ("copy", 1)]);
    // Those that something is in stay.
    let made = made.into_iter().cloned().chain([world.at("none")]).collect();
    fs::remove_dir(world.at("new/sub")).unwrap();
    assert!(block_on(remove_made(made)).is_ok());
    assert!(world.at("Album/2026/12").is_dir() && !world.at("new").exists());
}

#[test]
fn nothing_is_replaced() {
    let files = [
        "a/x.txt",
        "b/x.txt",
        "c/x.txt",
        "to/x.txt",
        "to/x (3).txt",
        "to/y/z.txt",
        "y/w.txt",
    ];
    let world = World::new("doing-taken", &files);
    let steps = vec![
        world.shift("a/x.txt", "to"),
        world.shift("b/x.txt", "to"),
        world.shift("y", "to"),
        world.shift("to/x.txt", "to"),
        world.copy("c/x.txt", "to"),
        world.copy("c/x.txt", "c"),
    ];
    let carried = world.carry_out(steps);
    assert_eq!((carried.done, carried.trouble), ((0..6).collect(), None));
    let read =
        ["x.txt", "x (2).txt", "x (3).txt", "x (4).txt", "x (5).txt"].map(|name| world.read(&format!("to/{name}")));
    assert_eq!(read, ["to/x.txt", "a/x.txt", "to/x (3).txt", "b/x.txt", "c/x.txt"]);
    assert_eq!(
        (world.read("to/y (2)/w.txt"), world.read("c/x (2).txt")),
        ("y/w.txt".into(), "c/x.txt".into())
    );
}

#[test]
fn it_ends_with_what_cannot_be_done() {
    let world = World::new("doing-ends", &["a/b/c.txt", "d.txt", "e.txt"]);
    let steps = vec![world.recycle("d.txt"), world.shift("a", "a/b"), world.recycle("e.txt")];
    let carried = world.carry_out(steps);
    assert_eq!(carried.done, [0]);
    assert_eq!(carried.trouble.as_deref(), Some("“a” can't go into itself"));
    assert_eq!(world.files(), ["a/b/c.txt", "bin/d.txt", "e.txt"]);
    let gone = Step {
        path: world.at("none.txt"),
        is_folder: false,
        what: Deed::Rename("x.txt".into()),
    };
    let steps = vec![world.recycle("a"), world.shift("a/b/c.txt", "new"), gone];
    let carried = world.carry_out(steps);
    assert_eq!(carried.done, [0]);
    assert_eq!(carried.trouble.as_deref(), Some("c.txt: It isn't there anymore."));
    assert!(!world.at("new").exists());
}

/// It isn't deleted for good either.
#[test]
fn what_the_bin_has_no_room_for_stays_and_the_rest_goes_on() {
    let world = World::new("doing-big", &["a.txt", "big", "c.txt"]);
    let mut steps = vec![world.recycle("a.txt"), world.recycle("big"), world.recycle("c.txt")];
    steps.push(world.rename("big", "huge"));
    let carried = world.carry_out(steps);
    assert_eq!(carried.done, [0, 2, 3]);
    assert_eq!(carried.trouble.as_deref(), Some("Too big for the Recycle Bin"));
    assert_eq!(world.files(), ["bin/a.txt", "bin/c.txt", "huge"]);
}

#[test]
fn many_items_go_in_parts_and_it_can_be_stopped_between_them() {
    let names: Vec<String> = (0..=MOST_AT_ONCE).map(|number| format!("in/{number}.txt")).collect();
    let world = World::new("doing-many", &names.iter().map(String::as_str).collect::<Vec<_>>());
    let steps = |to| names.iter().map(|name| world.shift(name, to)).collect();
    let stop = AtomicBool::new(true);
    let carried = world.carry_out_until(steps("out"), &stop);
    assert_eq!((carried.done.len(), carried.trouble), (0, None));
    assert!(!world.at("out").exists());
    let carried = world.carry_out(steps("out"));
    assert_eq!(carried.done.len(), MOST_AT_ONCE + 1);
    assert_eq!(world.asked(), [("move", MOST_AT_ONCE), ("move", 1)]);
    assert_eq!(*lock(&world.at), [MOST_AT_ONCE, MOST_AT_ONCE + 1]);
}

/// A folder and what is in it can't go at the same time: where the one is depends on the other.
#[test]
fn items_in_one_another_take_turns() {
    let world = World::new("doing-turns", &["a/b.txt", "a/c.txt", "d.txt"]);
    let steps = vec![
        world.shift("a/b.txt", "to"),
        world.shift("d.txt", "a"),
        world.shift("a", "to"),
        world.shift("a/c.txt", "to"),
    ];
    let carried = world.carry_out(steps);
    assert_eq!((carried.done, carried.trouble), (vec![0, 1, 2, 3], None));
    assert_eq!(world.files(), ["to/a/d.txt", "to/b.txt", "to/c.txt"]);
    assert_eq!(world.asked(), [("move", 2), ("move", 1), ("move", 1)]);
}
