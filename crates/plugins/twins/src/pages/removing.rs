//! What goes to the Recycle Bin: of each group all files but the first, unless the person decides otherwise.

use crate::finding::copies::bytes_of;
use crate::finding::files::File;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::item_at;
use glint_plugin::page::{Block, Button, ui};
use glint_plugin::plan::{self, Step};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, run, say};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;

/// How many files are looked at at once, whether they have changed.
const AT_ONCE: usize = 32;

/// Files of which one is enough. The first is the one to keep.
pub type Group = Rc<[File]>;

/// What the person decided.
#[derive(Debug, Clone, Default)]
pub struct Choices {
    /// The files that they ticked or unticked.
    own: HashMap<File, bool>,
    /// Whether groups may go of which nothing is left.
    may_lose_all: bool,
}

/// What the page and all that is pressed there have together.
pub type Chosen = Rc<RefCell<Choices>>;

impl Choices {
    /// What is left of them when another file of each group is kept: only what the person wants to stay.
    #[must_use]
    pub fn only_staying(&self) -> Self {
        let staying = self.own.iter().filter(|(_, goes)| !**goes);
        Self {
            own: staying.map(|(file, goes)| (file.clone(), *goes)).collect(),
            may_lose_all: false,
        }
    }

    /// Whether a file of this `group` is to go.
    #[must_use]
    pub fn is_ticked(&self, file: &File, group: &[File]) -> bool {
        self.own
            .get(file)
            .copied()
            .unwrap_or_else(|| group.first() != Some(file))
    }

    /// A file goes from now on, or it stays. What the person agreed to was about other groups than there may be now.
    pub fn tick(&mut self, file: &File, goes: bool) {
        self.own.insert(file.clone(), goes);
        self.may_lose_all = false;
    }

    /// Notes what the person has changed in the `groups` that they see, of which these files are `picked` now.
    pub fn decide(&mut self, groups: &[Group], picked: &HashSet<File>) {
        for group in groups {
            for file in &**group {
                if self.is_ticked(file, group) != picked.contains(file) {
                    self.own.insert(file.clone(), picked.contains(file));
                }
            }
        }
        self.may_lose_all = false;
    }

    /// Ticks all files of the `group` but this one.
    pub fn keep_only(&mut self, file: &File, group: &Group) {
        let others = group.iter().filter(|other| *other != file);
        self.decide(std::slice::from_ref(group), &others.cloned().collect());
    }

    /// The person is asked once more before nothing is left of a group: what they agreed to is done.
    pub const fn ask_again(&mut self) {
        self.may_lose_all = false;
    }

    /// The groups in which every file is ticked.
    fn lost<'a>(&self, groups: &'a [Group]) -> Vec<&'a Group> {
        let is_lost = |group: &&Group| group.iter().all(|file| self.is_ticked(file, group));
        groups.iter().filter(is_lost).collect()
    }

    /// The files of the `groups` that are ticked.
    fn ticked<'a>(&self, groups: &'a [Group]) -> Vec<&'a File> {
        let ticked = groups
            .iter()
            .flat_map(|group| group.iter().map(move |file| (file, group)));
        let ticked = ticked.filter(|(file, group)| self.is_ticked(file, group));
        ticked.map(|(file, _)| file).collect()
    }

    /// Whether what is ticked in the `groups` can go.
    fn let_go(&self, groups: &[Group]) -> bool {
        self.may_lose_all || self.lost(groups).is_empty()
    }
}

/// Warns of the `groups` of which nothing would be left, and asks whether that is wanted.
#[must_use]
pub fn warning(groups: &[Group], choices: &Chosen) -> Block {
    let held = choices.borrow();
    let lost = held.lost(groups);
    let Some(file) = lost.first().and_then(|group| group.first()) else {
        return Block::Nothing;
    };
    let text = say!(
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        n = lost.len(),
        name = &file.name
    );
    let allow = ui::switch(say!("Recycle the last ones, too"), held.may_lose_all);
    let allow = allow.on_switch(does!([choices] | may: bool | {
        choices.borrow_mut().may_lose_all = may;
        Ok(())
    }));
    vec![ui::note_in(text, "bad"), allow.into()].into()
}

/// The button that recycles what is ticked in the `groups`. It is off as long as the [`warning`] has no answer.
#[must_use]
pub fn remove_button<F>(groups: &[Group], choices: &Chosen, remove: impl Fn() -> F + 'static) -> Button
where
    F: Future<Output = Done> + 'static,
{
    let choices = choices.borrow();
    let files = choices.ticked(groups);
    let size = format::size(bytes_of(files.iter().copied()));
    let label = say!("Recycle {n} files and free {size}", n = files.len(), size = size);
    let is_off = files.is_empty() || !choices.let_go(groups);
    ui::button(label, remove).main().off(is_off).icon("trash")
}

/// What came of it.
#[derive(Debug, Clone, Default)]
pub struct Removed {
    gone: Vec<File>,
    /// Files that aren't as they were when they were compared.
    changed: Vec<File>,
}

/// Has Glint recycle what is ticked in the `groups`, once the person agrees.
pub async fn remove(groups: &[Group], choices: &Chosen, stay: &Stay) -> Done<Removed> {
    let choices = choices.borrow().clone();
    let mut removed = Removed::default();
    // The last file of a group can have been ticked by the same press.
    if !choices.let_go(groups) {
        return Ok(removed);
    }
    let mut going: Vec<File> = Vec::new();
    for (number, group) in groups.iter().enumerate() {
        let goes: HashSet<&File> = group.iter().filter(|file| choices.is_ticked(file, group)).collect();
        if goes.is_empty() {
            continue;
        }
        let far = (nearest_f64(number), nearest_f64(groups.len()));
        stay.progress(Some(far), None).await?;
        let same = unchanged(group).await?;
        removed
            .changed
            .extend(group.iter().filter(|file| !same.contains(*file)).cloned());
        // Without the one that stays, a copy is the last that there is.
        let stays = |file: &File| same.contains(file) && !goes.contains(file);
        if goes.len() == group.len() || group.iter().any(stays) {
            going.extend(
                group
                    .iter()
                    .filter(|file| goes.contains(file) && same.contains(*file))
                    .cloned(),
            );
        }
    }
    if going.is_empty() {
        return Ok(removed);
    }
    let steps: Vec<Step> = going.iter().map(|file| Step::Recycle(file.path.clone())).collect();
    let done = plan::plan(&say!("Recycle {n} files", n = going.len()), &steps).await?;
    removed.gone = done
        .into_iter()
        .filter_map(|number| going.get(number).cloned())
        .collect();
    Ok(removed)
}

/// Those of the files that are as they were when they were compared.
async fn unchanged(files: &Group) -> Done<HashSet<File>> {
    let each = run::each(files.to_vec(), AT_ONCE, |_, file| async move {
        let now = item_at(&file.path).await?;
        let is_same = now.is_some_and(|now| {
            now.size.total_cmp(&file.size).is_eq() && now.modified.total_cmp(&file.modified).is_eq()
        });
        Ok(is_same.then_some(file))
    });
    let each: Vec<Option<File>> = each.await.into_iter().collect::<Done<_>>()?;
    Ok(each.into_iter().flatten().collect())
}

impl Removed {
    /// The files that are out of the question by now: they are gone, or nobody knows any more what is in them.
    #[must_use]
    pub fn out(&self) -> HashSet<File> {
        self.gone.iter().chain(&self.changed).cloned().collect()
    }

    /// What the page says once something was removed.
    #[must_use]
    pub fn shown(&self) -> Block {
        let mut shown = Vec::new();
        if !self.gone.is_empty() {
            let size = format::size(bytes_of(&self.gone));
            let text = say!(
                "{size} are in the Recycle Bin, and free once it is emptied",
                size = size
            );
            shown.push(ui::note_in(text, "good"));
        }
        if let Some(file) = self.changed.first() {
            let text = say!(
                "{n} files have changed since they were compared, such as “{name}”. They stay",
                n = self.changed.len(),
                name = &file.name
            );
            shown.push(ui::note_in(text, "warn"));
        }
        shown.into()
    }
}
