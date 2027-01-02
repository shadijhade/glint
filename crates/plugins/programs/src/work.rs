//! Has winget and Scoop update, install and remove programs: one after another, as Windows installs only one at a time. What fails
//! doesn't stop the others.

use crate::program::{Manager, Program, Wrong};
use crate::scoop::RENEWS;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How far something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Others come first.
    Waits,
    /// It is being done.
    Runs,
    /// It is done.
    Done,
    /// It couldn't be done.
    Failed,
    /// The person wanted no more before it began.
    Left,
}

/// One thing that is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The program that it is about, as a person calls it.
    pub name: String,
    /// What happens to it.
    pub what: String,
    /// Who does it.
    pub manager: Manager,
    /// What that one is told.
    pub args: Vec<String>,
    /// How far it is.
    pub state: State,
    /// What there is to say of how it ended.
    pub outcome: String,
    /// Whether the program has terms that the person has to agree to first.
    pub has_terms: bool,
    /// What winget or Scoop wrote meanwhile.
    pub lines: Vec<String>,
}

/// Several steps, and how far they are.
#[derive(Debug)]
pub struct Work {
    /// What is to be done, in order.
    pub steps: RefCell<Vec<Step>>,
    /// Whether the person wants no more of it than the step that runs.
    pub is_stopped: Cell<bool>,
    /// Whether nothing is done any more.
    pub is_over: Cell<bool>,
}

/// winget's name for the Glint that this runs in, and Scoop's. Glint closes when it is updated, so that comes last.
const GLINT: [&str; 2] = ["shadijhade.Glint", "glint"];

/// Whether it is Glint itself.
#[must_use]
pub fn is_glint(program: &Program) -> bool {
    GLINT.contains(&program.id.as_str())
}

impl Step {
    fn new(name: &str, what: String, manager: Manager, args: Vec<String>) -> Self {
        Self {
            name: name.to_owned(),
            what,
            manager,
            args,
            state: State::Waits,
            outcome: String::new(),
            has_terms: false,
            lines: Vec::new(),
        }
    }
}

/// What updates these programs.
#[must_use]
pub fn updating(programs: &[Rc<Program>]) -> Vec<Step> {
    let mut programs = programs.to_vec();
    programs.sort_by_key(|program| is_glint(program));
    let step = |program: &Rc<Program>| {
        let version = program.newer.as_deref().unwrap_or_default();
        let what = say!("Update to {version}", version = version);
        Step::new(&program.name, what, program.manager, program.update())
    };
    programs.iter().map(step).collect()
}

/// What installs a program.
#[must_use]
pub fn installing(program: &Program) -> Step {
    Step::new(&program.name, say!("Install"), program.manager, program.install())
}

/// What removes a program. When it `purges`, Scoop removes the program's settings, too.
#[must_use]
pub fn removing(program: &Program, purges: bool) -> Step {
    let mut args = program.remove();
    if purges {
        args.push("--purge".into());
    }
    Step::new(&program.name, say!("Remove"), program.manager, args)
}

/// What gets Scoop's lists of programs anew.
#[must_use]
pub fn renewing() -> Step {
    let args = RENEWS.map(str::to_owned).to_vec();
    Step::new(Manager::Scoop.title(), say!("Get new lists"), Manager::Scoop, args)
}

/// What adds the bucket called `name`.
#[must_use]
pub fn adding_bucket(name: &str, address: &str) -> Step {
    let args = ["bucket", "add", name, address].map(str::to_owned).to_vec();
    Step::new(name, say!("Add this bucket to Scoop"), Manager::Scoop, args)
}

/// How it ended, in one sentence.
#[must_use]
pub fn end_of(steps: &[Step]) -> String {
    let done = steps.iter().filter(|step| step.state == State::Done).count();
    match steps {
        _ if done == steps.len() => say!("All is done"),
        [step] => say!("{name}: {what}", name = &step.name, what = &step.outcome),
        _ => say!("{done} of {all} are done", done = done, all = steps.len()),
    }
}

/// The `steps` that are not done, to be tried again. When the person `agrees`, they agree to the programs' terms.
#[must_use]
pub fn again(steps: &[Step], agrees: bool) -> Vec<Step> {
    let left = steps.iter().filter(|step| step.state != State::Done);
    let anew = |step: &Step| {
        let mut args = step.args.clone();
        if agrees && step.has_terms {
            args.push("--accept-package-agreements".into());
        }
        Step::new(&step.name, step.what.clone(), step.manager, args)
    };
    left.map(anew).collect()
}

impl Work {
    /// These `steps`, of which none is done yet.
    #[must_use]
    pub fn new(steps: Vec<Step>) -> Rc<Self> {
        Rc::new(Self {
            steps: RefCell::new(steps),
            is_stopped: Cell::new(false),
            is_over: Cell::new(false),
        })
    }

    fn at(&self, number: usize, does: impl FnOnce(&mut Step)) {
        if let Some(step) = self.steps.borrow_mut().get_mut(number) {
            does(step);
        }
    }

    /// Does the steps. `changed` is called whenever there is something new to see.
    pub async fn does(&self, changed: &dyn Fn() -> Done) -> Done {
        let count = self.steps.borrow().len();
        for number in 0..count {
            if self.is_stopped.get() {
                self.at(number, |step| step.state = State::Left);
                continue;
            }
            self.at(number, |step| step.state = State::Runs);
            changed()?;
            self.run(number, changed).await?;
            changed()?;
        }
        self.is_over.set(true);
        changed()
    }

    async fn run(&self, number: usize, changed: &dyn Fn() -> Done) -> Done {
        let Some(Step {
            name, manager, args, ..
        }) = self.steps.borrow().get(number).cloned()
        else {
            return Ok(());
        };
        let heard = |line: &str| {
            self.at(number, |step| step.lines.push(line.to_owned()));
            changed()
        };
        let came = match manager.does(args, &heard, &name).await {
            Ok(came) => Ok(came),
            Err(Wrong::NotStarted(why)) => Err(why),
            Err(wrong) => return Err(wrong.into()),
        };
        self.at(number, |step| match came {
            Ok((outcome, ended)) => {
                step.state = if outcome.is_done { State::Done } else { State::Failed };
                step.outcome = outcome.text;
                step.has_terms = outcome.has_terms;
                step.lines = ended.lines;
            }
            Err(why) => {
                step.state = State::Failed;
                step.outcome = why;
            }
        });
        Ok(())
    }
}
