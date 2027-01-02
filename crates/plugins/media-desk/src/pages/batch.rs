//! Works on files one after another. One that fails doesn't stop the others, and is named at the end.

use crate::clip::{Clip, clip_of};
use crate::ffmpeg::{Command, Tell, make, need_ffmpeg, reason_of};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::page::{Block, Cell as Value, ui};
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{format, run, say};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Files with what is wrong with them.
#[derive(Debug, Clone, Default)]
pub struct Failures(Vec<(Item, String)>);

impl Failures {
    /// This is wrong with a `file` from now on.
    pub fn set(&mut self, file: &Item, why: String) {
        match self.0.iter_mut().find(|(failed, _)| failed.path == file.path) {
            Some((_, had)) => *had = why,
            None => self.0.push((file.clone(), why)),
        }
    }

    /// Nothing is wrong with a `file` any more.
    pub fn remove(&mut self, file: &Item) {
        self.0.retain(|(failed, _)| failed.path != file.path);
    }

    /// Whether nothing is wrong with any file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A table of the files with something wrong, if there are any.
    #[must_use]
    pub fn shown(&self) -> Block {
        if self.is_empty() {
            return Block::Nothing;
        }
        ui::table(self.0.clone())
            .column(say!("File"), |(file, _)| Value::from(file))
            .column(say!("What is wrong"), |(_, why)| why.clone())
            .into()
    }
}

/// How many files are looked into at once.
const AT_ONCE: usize = 6;

/// Looks into the chosen files. What can't be read is among the failures, unless that is all there is.
///
/// # Errors
///
/// When there is no ffmpeg, or none of the files can be read.
pub async fn open_clips(stay: &Stay) -> Done<(Vec<Rc<Clip>>, Failures)> {
    need_ffmpeg().await?;
    let (done, all) = (Cell::new(0), count_of(stay.items.len()));
    let opened = run::each(stay.items.clone(), AT_ONCE, |_, item| async {
        let far = (count_of(done.get()), all);
        stay.progress(Some(far), Some(&item.name)).await?;
        let clip = clip_of(&item).await;
        done.set(done.get() + 1);
        Done::Ok((item, clip))
    });
    let (mut clips, mut failures) = (Vec::new(), Failures::default());
    for end in opened.await {
        let (item, clip) = end?;
        match clip {
            Ok(clip) => clips.push(Rc::new(clip)),
            Err(fault) => failures.set(&item, reason_of(fault)?),
        }
    }
    match failures.0.first() {
        Some((_, why)) if clips.is_empty() => Err(Fault::said(why)),
        _ => Ok((clips, failures)),
    }
}

/// A count as the page has its numbers.
fn count_of(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::MAX, f64::from)
}

/// What makes a file, and says on its way how far it is.
pub type Work = Box<dyn FnOnce(Tell) -> Going<Done<Item>>>;

/// A file that is to be made of another.
pub struct Job {
    /// The other one.
    pub of: Item,
    /// How long it should become, in seconds.
    pub seconds: f64,
    /// What makes it.
    pub work: Work,
}

/// A new file.
#[derive(Debug, Clone)]
pub struct Made {
    /// The number of its job.
    number: usize,
    /// What it was made of.
    pub of: Item,
    /// The file.
    pub file: Item,
}

/// What came of several jobs so far.
#[derive(Default)]
pub struct Outcome(RefCell<Came>);

#[derive(Default)]
struct Came {
    /// What they were done of, and with which settings.
    order: Option<(Json, Vec<String>)>,
    count: usize,
    made: Vec<Made>,
    /// What is wrong with the others, by the numbers of their jobs. Several of them can be of one file.
    failures: Vec<(usize, Item, String)>,
}

impl Outcome {
    /// The new files.
    #[must_use]
    pub fn made(&self) -> Vec<Made> {
        self.0.borrow().made.clone()
    }

    /// Does all `jobs`. This says what came of them, also when the person stops it halfway. After that, only those are done
    /// that are left, unless the `settings` have changed.
    ///
    /// # Errors
    ///
    /// When the person stops it.
    pub async fn does(&self, jobs: Vec<Job>, stay: &Stay, settings: Json) -> Done {
        self.begins(&jobs, settings);
        let all: f64 = jobs.iter().map(|job| job.seconds).sum();
        let mut before = 0.0;
        for (number, Job { of, seconds, work }) in jobs.into_iter().enumerate() {
            let begins = before;
            before += seconds;
            if self.0.borrow().made.iter().any(|made| made.number == number) {
                continue;
            }
            self.0.borrow_mut().failures.retain(|(failed, ..)| *failed != number);
            let tell = tells(stay, &of.name, seconds, begins, all);
            tell(0.0, 0.0).await?;
            let end = match work(tell).await {
                Ok(file) => {
                    // It is there from now on, also when the person stops this while it is looked at.
                    let made = Made {
                        number,
                        of: of.clone(),
                        file: file.clone(),
                    };
                    self.0.borrow_mut().made.push(made);
                    check_length(&file, seconds).await
                }
                Err(fault) => Err(fault),
            };
            if let Err(fault) = end {
                let why = reason_of(fault)?;
                let mut came = self.0.borrow_mut();
                came.failures.push((number, of, why));
                came.made.retain(|made| made.number != number);
            }
        }
        Ok(())
    }

    /// Forgets what came of other jobs than these.
    fn begins(&self, jobs: &[Job], settings: Json) {
        let order = Some((settings, jobs.iter().map(|job| job.of.path.clone()).collect()));
        let mut came = self.0.borrow_mut();
        if came.order != order || came.made.len() == jobs.len() {
            *came = Came {
                order,
                count: jobs.len(),
                ..Came::default()
            };
        }
    }

    /// Closes the page when all jobs are done.
    pub fn close_when_done(&self, stay: &Stay) {
        let came = self.0.borrow();
        if came.failures.is_empty() {
            stay.notify(&say!("{n} files are made", n = came.made.len()));
            stay.close();
        }
    }

    /// What is shown once there is something: how many files are there, and what is wrong with the others.
    #[must_use]
    pub fn shown(&self) -> Block {
        let came = self.0.borrow();
        if came.count == 0 {
            return Block::Nothing;
        }
        let note = if came.made.len() == came.count {
            ui::note_in(say!("{n} files are made", n = came.count), "good")
        } else {
            let (made, count) = (came.made.len(), came.count);
            ui::note_in(say!("{made} of {n} files are made", made = made, n = count), "warn")
        };
        // What keeps several files from being made of one is mostly the same, and stands there once.
        let mut failures = Failures::default();
        for (_, of, why) in &came.failures {
            failures.set(of, why.clone());
        }
        vec![note, failures.shown()].into()
    }
}

/// What says how far a file is that is made of the one with this `name`, where others take so many seconds before it.
fn tells(stay: &Stay, name: &str, seconds: f64, before: f64, all: f64) -> Tell {
    let (stay, name) = (stay.clone(), name.to_owned());
    Rc::new(move |done, speed| {
        let text = if speed > 0.0 {
            let left = (all - before - done) / speed;
            say!("{name}, {time} left", name = &name, time = format::duration(left, 0))
        } else {
            name.clone()
        };
        let (stay, done) = (stay.clone(), before + done.min(seconds));
        Box::pin(async move { stay.progress(Some((done, all)), Some(&text)).await })
    })
}

/// Fails when a new file is much too short. ffmpeg doesn't mind when the old one ends before it should.
async fn check_length(file: &Item, seconds: f64) -> Done {
    let made = clip_of(file).await?.seconds;
    if made > seconds * 0.9 || made > seconds - 1.0 {
        return Ok(());
    }
    Err(Fault::said(say!(
        "Only {short} of {long} could be made. The file breaks off, as after a download that was cut off",
        short = format::duration(made, 0),
        long = format::duration(seconds, 0),
    )))
}

/// Has ffmpeg write a file beside another, which is called `name` and is of the type `kind`.
///
/// # Errors
///
/// When ffmpeg can't.
pub async fn write(beside: &Item, name: &str, kind: &str, command: Command, tell: Tell) -> Done<Item> {
    let by = |path: String| async move { make(&path, command, &tell).await.map(|_| ()) };
    let place = beside.beside(&format!("{name}.{kind}"))?;
    place.write_by(by, Writes::default()).await
}
