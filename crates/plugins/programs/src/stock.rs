//! What is on this PC, as far as winget and Scoop have said it by now.

use crate::program::{Known, Manager, Program, Wrong};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::now;
use glint_plugin::run;
use glint_win::collation::Collator;
use std::cell::{Ref, RefCell};
use std::rc::Rc;

/// What one of the two has said.
#[derive(Debug, Default)]
pub struct Heard {
    /// What is there.
    pub programs: Vec<Rc<Program>>,
    /// See [`Known`].
    pub doubt: String,
    /// See [`Known`].
    pub is_cut: bool,
    /// Whether it is asked at this moment.
    pub is_asked: bool,
    /// Whether it isn't on this PC.
    pub is_missing: bool,
    /// Why it said nothing, or not all.
    pub trouble: String,
    /// The terms that it wants the person to agree to first.
    pub terms: String,
}

impl From<Known> for Heard {
    fn from(known: Known) -> Self {
        Self {
            programs: known.programs.into_iter().map(Rc::new).collect(),
            doubt: known.doubt,
            is_cut: known.is_cut,
            trouble: known.trouble,
            ..Self::default()
        }
    }
}

/// The programs on this PC.
pub struct Stock {
    winget: RefCell<Heard>,
    scoop: RefCell<Heard>,
    /// What is called whenever more of them are known.
    changed: Box<dyn Fn() -> Done>,
}

impl Stock {
    /// None is known yet. `changed` is called whenever that is another one.
    pub fn new(changed: impl Fn() -> Done + 'static) -> Self {
        Self {
            winget: RefCell::default(),
            scoop: RefCell::default(),
            changed: Box::new(changed),
        }
    }

    const fn held(&self, manager: Manager) -> &RefCell<Heard> {
        match manager {
            Manager::Winget => &self.winget,
            Manager::Scoop => &self.scoop,
        }
    }

    /// What one of the two has said.
    pub fn of(&self, manager: Manager) -> Ref<'_, Heard> {
        self.held(manager).borrow()
    }

    fn both(&self) -> [Ref<'_, Heard>; 2] {
        [self.winget.borrow(), self.scoop.borrow()]
    }

    /// Whether one of them is asked at this moment.
    pub fn is_asked(&self) -> bool {
        self.both().iter().any(|has| has.is_asked)
    }

    /// Whether all is known: each that is on this PC has said what it knows, without a doubt, and there is one.
    pub fn is_known(&self) -> bool {
        let both = self.both();
        let mut here = both.iter().filter(|has| !has.is_missing).peekable();
        let has_said_all = |has: &Ref<'_, Heard>| {
            !has.is_asked && [&has.doubt, &has.trouble, &has.terms].iter().all(|why| why.is_empty())
        };
        here.peek().is_some() && here.all(has_said_all)
    }

    fn each(&self) -> Vec<Rc<Program>> {
        self.both()
            .iter()
            .flat_map(|has| has.programs.iter().cloned())
            .collect()
    }

    /// All programs that are known, by their names.
    pub fn programs(&self) -> Vec<Rc<Program>> {
        let mut programs = self.each();
        // Names that differ only in capitals and accents stay as they came.
        if let Some(order) = Collator::numeric(&now::app().region).map(Collator::by_letters) {
            programs.sort_by_cached_key(|program| order.key(&program.name));
        }
        programs
    }

    /// The program as it is on this PC, if it is there.
    pub fn here(&self, program: &Program) -> Option<Rc<Program>> {
        let same: Vec<Rc<Program>> = self.each().into_iter().filter(|other| other.is(program)).collect();
        // It can be here in two versions.
        let right = same.iter().find(|other| other.version == program.version);
        right.or_else(|| same.first()).cloned()
    }

    /// Asks both anew.
    pub async fn look(&self) -> Done {
        let (one, other) = run::both(self.ask(Manager::Winget), self.ask(Manager::Scoop)).await;
        one.and(other)
    }

    async fn ask(&self, manager: Manager) -> Done {
        let held = self.held(manager);
        held.borrow_mut().is_asked = true;
        (self.changed)()?;
        let came = manager.look().await;
        {
            let mut has = held.borrow_mut();
            has.is_asked = false;
            match came {
                Ok(known) => *has = known.into(),
                Err(Wrong::NotStarted(_)) => has.is_missing = true,
                Err(Wrong::WantsAgreement(terms)) => has.terms = terms,
                Err(Wrong::Here(Fault::Said(why))) => has.trouble = why,
                Err(Wrong::Here(fault)) => return Err(fault),
            }
        }
        (self.changed)()
    }
}
