//! The whole studio is gone through as chance had it: buttons are pressed, handles are moved, fields are filled in, files
//! are dropped, and time passes. After each step there is all that the studio's script had then: the look of the
//! window, the page, and what the studio has made of what lies around it.
//!
//! The script itself has written the list: Theme Studio 1.7.0, which is at the tag `theme-studio-1.7.0` of glint-plugins.
//! With `WALK_GOLD=<file>` another list of its is gone through, and with `WALK_OUT=<folder>` that has what there was
//! where something differs: it says there what the script had too.

use crate::making::options::before;
use crate::sdk::test::{State, Walk, World};
use serde_json::Value as Json;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{env, fs, thread};

/// A line of the list: what is done, and what stands for what there is then.
struct Step<'a> {
    tag: &'a str,
    deed: Json,
    made: Json,
}

fn step_in(line: &str) -> Step<'_> {
    let mut parts = line.splitn(3, '\t');
    let mut part = || parts.next().unwrap_or_else(|| panic!("no line of a list: {line}"));
    Step {
        tag: part(),
        deed: serde_json::from_str(part()).expect("JSON"),
        made: serde_json::from_str(part()).expect("JSON"),
    }
}

/// What there is in the script and not here, in the words of the list.
fn differs(state: &State, made: &Json) -> Vec<&'static str> {
    let here = state.print();
    let parts = ["theme", "isDark", "page", "around", "said"];
    parts
        .into_iter()
        .enumerate()
        .filter(|(at, _)| here[at] != made[at])
        .map(|(_, part)| part)
        .collect()
}

/// Goes along with a walk as long as nothing differs. What differs then.
fn goes_along(world: &World, steps: &[Step]) -> Result<(), String> {
    let number = &steps[0].deed["number"];
    let at = Cell::new(0);
    let goes = || {
        let mut walk = Walk::new(world, &steps[0].deed);
        for (nth, step) in steps.iter().enumerate() {
            at.set(nth);
            if nth > 0 {
                walk.takes(step.tag, &step.deed);
            }
            let state = walk.state();
            let parts = differs(&state, &step.made);
            if parts.is_empty() {
                continue;
            }
            if let Ok(out) = env::var("WALK_OUT") {
                let whole = serde_json::to_string_pretty(&state.whole()).expect("JSON");
                fs::write(format!("{out}/{number}-{nth}.json"), whole).expect("a file");
            }
            return Err(format!("{parts:?} {:?}", state.said));
        }
        Ok(())
    };
    let went = catch_unwind(AssertUnwindSafe(goes)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().cloned();
        let said = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
        Err(said.unwrap_or_default().chars().take(600).collect())
    });
    went.map_err(|why| {
        let step = &steps[at.get()];
        format!("{number}-{}: {} {}: {why}", at.get(), step.tag, step.deed)
    })
}

#[test]
fn the_studio_goes_wherever_its_script_went() {
    let own = env::var("WALK_GOLD").map(|path| fs::read_to_string(path).expect("a list"));
    let list = own.as_deref().unwrap_or(include_str!("../making/gold/walk.txt"));
    let mut world = World::default();
    let mut walks: Vec<Vec<Step>> = Vec::new();
    for step in list.lines().map(step_in) {
        match step.tag {
            "walk" => walks.push(vec![step]),
            tag if world.takes(tag, &step.deed, &step.made) => {}
            _ => walks.last_mut().expect("a walk").push(step),
        }
    }
    assert!(!walks.is_empty(), "nothing to go along with");
    let many = thread::available_parallelism().map_or(4, usize::from).min(walks.len());
    let differing: Vec<String> = thread::scope(|scope| {
        let (world, walks) = (&world, &walks);
        let works = (0..many).map(|first| {
            scope.spawn(move || {
                let _before = before::go_back();
                let own = walks.iter().skip(first).step_by(many);
                own.filter_map(|steps| goes_along(world, steps).err())
                    .collect::<Vec<_>>()
            })
        });
        let works: Vec<_> = works.collect();
        works
            .into_iter()
            .flat_map(|work| work.join().expect("the walks"))
            .collect()
    });
    let far = differing.len();
    assert!(
        far == 0,
        "{far} of {} walks differ:\n{}",
        walks.len(),
        differing.join("\n")
    );
}
