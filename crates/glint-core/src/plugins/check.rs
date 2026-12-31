//! Looks at a plugin while it is being made, as the marketplace does before it takes one: at its files, its manifest, its
//! code and its types, whether it starts, and at its tests. `plugin-sdk/check` does that, in what runs plugins.

use super::running::Engine;
use super::{Error, engine, folder, real};
use crate::host::async_runtime::spawn_blocking;
use crate::host::ipc::Channel;
use crate::ordinary;
use glint_model::plugins::check::{Looked, Step};
use glint_model::text::shortened;
use glint_win::job_objects::Job;
use glint_win::process::launch::{Child, Launch, Stream};
use std::io::{self, BufRead as _, BufReader, PipeReader};
use std::path::Path;

/// The most characters of what went wrong that are said.
const LONGEST_WHY: usize = 300;

/// Looks at the plugin in the folder called `id`: makes these `steps`, or all of them when there are none. `made` hears of
/// each once it is made. Dropping this ends it.
///
/// # Errors
///
/// When the plugin or what runs it isn't there, or that ended before all was looked at.
pub async fn check(id: String, steps: &'static [Step], made: Channel<Looked>) -> Result<(), Error> {
    let begun = spawn_blocking(move || {
        let folder = folder()?.join(id);
        let folder = real(&folder).map_err(|_| Error::Gone)?;
        begin(&engine::for_checks()?, &folder, steps).map_err(Error::Start)
    });
    let (job, child, says) = begun.await??;
    let heard = spawn_blocking(move || hear(&child, says, &made)).await;
    // Held until here: all that still runs ends with it.
    drop(job);
    heard?
}

/// Has `engine` look at the plugin in `folder`. The answer is what ends all of it once it is dropped, the process, and
/// what it says.
///
/// # Errors
///
/// When Windows can't start it.
fn begin(engine: &Engine, folder: &Path, steps: &[Step]) -> io::Result<(Job, Child, PipeReader)> {
    let (says, told) = io::pipe()?;
    let mut launch = Launch {
        input: Stream::Nothing,
        // What it can't say as a step comes the same way.
        output: Stream::To(told.try_clone()?.into()),
        errors: Stream::To(told.into()),
        ..engine.launch()
    };
    launch.args.push(folder.into());
    if !steps.is_empty() {
        let names: Vec<_> = steps.iter().map(|step| step.id()).collect();
        launch.args.push(names.join(",").into());
    }
    let job = Job::ending().map_err(io::Error::other)?;
    let child = ordinary::start(launch)?.child;
    if let Err(error) = job.assign(&child) {
        // It goes on as long as Glint waits for what it says, and nobody will.
        let _ = child.kill();
        return Err(io::Error::other(error));
    }
    Ok((job, child, says))
}

/// Tells `made` of each step that `child` says it has made, until it ends.
///
/// # Errors
///
/// When it ended by a fault of its own.
fn hear(child: &Child, says: PipeReader, made: &Channel<Looked>) -> Result<(), Error> {
    let mut last = String::new();
    for line in BufReader::new(says).split(b'\n') {
        let line = line.map_err(Error::Start)?;
        let line = String::from_utf8_lossy(line.trim_ascii());
        if let Some(looked) = Looked::read(&line) {
            // Nobody may wait for it any more.
            let _ = made.send(looked);
        } else if last.is_empty() || line.contains("error") {
            last = shortened(&line, LONGEST_WHY).into_owned();
        }
    }
    let ended = child.wait().map_err(Error::Start)?;
    if ended.success() {
        Ok(())
    } else {
        Err(Error::NotLooked(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::engine::checks_in;
    use crate::plugins::running::Patience;
    use crate::testing::Scratch;
    use std::fs;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// A made-up check: a script in `scratch` with these `lines`.
    fn made_up(scratch: &Scratch, lines: &str) -> Engine {
        let script = scratch.path().join("check.cmd");
        fs::write(&script, format!("@echo off\r\n{lines}\r\n")).unwrap();
        Engine {
            program: script,
            arguments: Vec::new(),
            environment: Vec::new(),
            patience: Patience::default(),
            _held: None,
        }
    }

    /// The steps that `engine` says it has made in `folder` when it is to make `steps`, and how that ends.
    fn looks(engine: &Engine, folder: &Path, steps: &[Step]) -> (Vec<Looked>, Result<(), Error>) {
        let (_job, child, says) = begin(engine, folder, steps).unwrap();
        let steps_made = Arc::new(Mutex::new(Vec::new()));
        let tells = steps_made.clone();
        let made = Channel::new(move |looked| {
            tells.lock().unwrap().push(looked);
            Ok(())
        });
        let end = hear(&child, says, &made);
        let steps = std::mem::take(&mut *steps_made.lock().unwrap());
        (steps, end)
    }

    #[test]
    fn each_step_is_told_of_as_it_is_made() {
        let scratch = Scratch::new("plugin check");
        let lines = "{\"name\":\"files\",\"faults\":[]}\r\nWarning: a line of no step\r\n\
                     {\"name\":\"code\",\"faults\":[{\"text\":\"no\",\"file\":\"main.ts\",\"line\":3}]}\r\n";
        fs::write(scratch.path().join("said.txt"), lines).unwrap();
        let engine = made_up(&scratch, "type \"%~dp0said.txt\"");
        let (steps, end) = looks(&engine, scratch.path(), &[]);
        assert!(end.is_ok(), "{end:?}");
        let made: Vec<_> = steps.iter().map(|looked| looked.step).collect();
        assert_eq!(made, [Step::Files, Step::Code]);
        assert_eq!(steps[1].faults[0].place().as_deref(), Some("main.ts:3"));
    }

    #[test]
    fn a_check_that_fails_by_itself_says_why() {
        let scratch = Scratch::new("plugin check fails");
        let lines = "echo Checking\r\necho error: no %2 in %1 1>&2\r\necho     at a.js:1 1>&2\r\nexit /b 1";
        let engine = made_up(&scratch, lines);
        let (steps, end) = looks(&engine, Path::new(r"C:\Plugin"), &[Step::Code, Step::Types]);
        assert_eq!(steps, []);
        let Err(Error::NotLooked(why)) = end else {
            panic!("{end:?}");
        };
        // A script has the comma for the end of an argument, and quotes around one that has it.
        assert_eq!(why, "error: no \"code,types\" in C:\\Plugin");
    }

    #[test]
    fn it_ends_with_who_waits_for_it() {
        let scratch = Scratch::new("plugin check ends");
        let engine = made_up(&scratch, "ping -n 60 127.0.0.1 >nul");
        let (job, child, says) = begin(&engine, scratch.path(), &[]).unwrap();
        let hears = std::thread::spawn(move || hear(&child, says, &Channel::new(|_| Ok(()))));
        drop(job);
        let until = Instant::now() + Duration::from_secs(20);
        while !hears.is_finished() {
            assert!(
                Instant::now() < until,
                "what looks at a plugin outlived who waited for it"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "needs Deno, which GLINT_PLUGIN_ENGINE says"]
    fn deno_looks_at_a_plugin() {
        let deno = std::env::var_os("GLINT_PLUGIN_ENGINE").expect("where Deno is");
        let scratch = Scratch::new("plugin check in deno");
        let engine = checks_in(&scratch.path().join("engine"), deno.into()).unwrap();
        let plugin = scratch.path().join("word-count, (new)");
        fs::create_dir(&plugin).unwrap();
        fs::write(plugin.join("main.ts"), "const a: number = 'b';\nexport default a;\n").unwrap();
        let (steps, end) = looks(&engine, &plugin, &[Step::Code, Step::Types]);
        assert!(end.is_ok(), "{end:?}");
        let made: Vec<_> = steps.iter().map(|looked| (looked.step, looked.faults.len())).collect();
        assert_eq!(made, [(Step::Code, 0), (Step::Types, 1)]);
        assert_eq!(steps[1].faults[0].place().as_deref(), Some("main.ts:1"));
    }
}
