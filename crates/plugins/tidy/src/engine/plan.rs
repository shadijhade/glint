//! What proposals come to: how many of each kind there are, and the steps that Glint is asked to do.

use super::names::{is_within, joined, parent_of};
use super::{Action, Folders, Proposal};
use glint_plugin::now;
use glint_plugin::plan::Step;
use glint_plugin::say;
use glint_win::collation::Collator;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// How many changes of each kind there are.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    /// Those that only move.
    pub moves: usize,
    /// Those that only rename.
    pub renames: usize,
    /// Those that do both.
    pub both: usize,
    /// What goes to the Recycle Bin, with the folders that are empty then.
    pub recycles: usize,
    /// How many bytes that frees.
    pub freed: f64,
    /// How many folders are made.
    pub new_folders: usize,
    /// How many changes go to each place, the most first.
    pub places: Vec<(String, usize)>,
}

/// Where a change leads, as the page has it above those that lead there too.
#[must_use]
pub fn place_of(proposal: &Proposal) -> String {
    match proposal.action {
        Action::Recycle => say!("Recycle Bin"),
        Action::Rename => say!("Rename in place"),
        _ if proposal.shell.is_some() => say!("Lift to this folder"),
        _ if proposal.folder.is_empty() => say!("This folder"),
        _ => proposal.folder.clone(),
    }
}

/// The order of names, as people of this region have it.
pub struct Order(Option<Collator>);

impl Order {
    /// That of this PC.
    #[must_use]
    pub fn here() -> Self {
        Self(Collator::of(&now::app().region))
    }

    /// What a name goes by.
    #[must_use]
    pub fn key(&self, name: &str) -> Vec<u8> {
        self.0
            .as_ref()
            .map_or_else(|| name.as_bytes().to_vec(), |order| order.key(name))
    }
}

/// What `proposals` come to where `folders` are there already.
#[must_use]
pub fn summary_of<'a>(proposals: impl IntoIterator<Item = &'a Proposal>, folders: &Folders) -> Summary {
    let (mut summary, mut made) = (Summary::default(), HashSet::new());
    let (mut places, mut numbers) = (Vec::<(String, usize)>::new(), HashMap::new());
    for proposal in proposals {
        match proposal.action {
            Action::Move => summary.moves += 1,
            Action::Rename => summary.renames += 1,
            Action::Both => summary.both += 1,
            Action::Recycle => {
                summary.recycles += 1;
                summary.freed += proposal.item.size;
            }
        }
        summary.recycles += usize::from(proposal.shell.is_some());
        let place = place_of(proposal);
        let number = *numbers.entry(place.clone()).or_insert(places.len());
        if number == places.len() {
            places.push((place, 0));
        }
        places[number].1 += 1;
        if matches!(proposal.action, Action::Move | Action::Both) && !proposal.folder.is_empty() {
            let top = proposal.folder.split('\\').next().unwrap_or_default();
            // Nobody has looked what is in a folder that is there.
            if folders.get(top).is_none() || proposal.folder.contains('\\') {
                made.insert(proposal.folder.to_lowercase());
            }
        }
    }
    let order = Order::here();
    places.sort_by_cached_key(|(place, count)| (std::cmp::Reverse(*count), order.key(place)));
    summary.new_folders = made.len();
    summary.places = places;
    summary
}

/// The steps of a plan, in the order that they need: what gets another name gets it where it is, then things move, and at last
/// goes what is empty then.
#[must_use]
pub fn steps_of<'a>(proposals: impl IntoIterator<Item = &'a Proposal>) -> Vec<Step> {
    let (mut renames, mut moves, mut last, mut gone) = (Vec::new(), Vec::new(), Vec::new(), HashSet::new());
    let mut recycle = |path: &str| {
        if gone.insert(path.to_lowercase()) {
            last.push(Step::Recycle(path.to_owned()));
        }
    };
    for proposal in proposals {
        let item = &proposal.item;
        if proposal.action == Action::Recycle {
            recycle(&item.path);
            continue;
        }
        if matches!(proposal.action, Action::Rename | Action::Both) && proposal.to_name != item.name {
            renames.push(Step::Rename {
                from: item.path.clone(),
                to: proposal.to_name.clone(),
            });
        }
        if matches!(proposal.action, Action::Move | Action::Both) {
            let to = joined(&proposal.base, &proposal.folder);
            let is_there = parent_of(&item.path).to_lowercase() == to.to_lowercase();
            // A folder can't go into itself.
            let can_go = !(item.is_folder && is_within(&to, &item.path));
            if can_go && !is_there {
                moves.push(Step::Move {
                    from: item.path.clone(),
                    to,
                });
            }
        }
        if let Some(shell) = &proposal.shell {
            recycle(&shell.path);
        }
    }
    renames.into_iter().chain(moves).chain(last).collect()
}

/// How many of the steps that were done are of each kind: moves, renames, and what was recycled.
#[must_use]
pub fn count_of(steps: &[Step], done: &[usize]) -> (usize, usize, Vec<String>) {
    let (mut moved, mut renamed, mut recycled) = (0, 0, Vec::new());
    for step in done.iter().filter_map(|number| steps.get(*number)) {
        match step {
            Step::Move { .. } => moved += 1,
            Step::Rename { .. } => renamed += 1,
            Step::Recycle(path) => recycled.push(path.clone()),
            Step::Copy { .. } => {}
        }
    }
    (moved, renamed, recycled)
}

/// The proposals as the page has them: by where they lead, and then by name.
#[must_use]
pub fn in_order(proposals: &[Rc<Proposal>]) -> Vec<Rc<Proposal>> {
    let order = Order::here();
    let mut keyed: Vec<(Vec<u8>, Vec<u8>, &Rc<Proposal>)> = proposals
        .iter()
        .map(|own| (order.key(&place_of(own)), order.key(&own.item.name), own))
        .collect();
    keyed.sort_by(|one, other| match one.0.cmp(&other.0) {
        Ordering::Equal => one.1.cmp(&other.1),
        order => order,
    });
    keyed.into_iter().map(|(_, _, own)| Rc::clone(own)).collect()
}
