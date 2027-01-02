//! The page of what is being done: each step, how it ended, and what winget or Scoop wrote meanwhile.

use super::desk::Desk;
use crate::work::{State, Step, Work, again, end_of};
use glint_plugin::page::{Block, Cell, Leaf, Pick, ui};
use glint_plugin::{does, say};
use std::cell::Cell as Held;
use std::rc::Rc;

/// The page.
pub struct Working {
    desk: Rc<Desk>,
    work: Rc<Work>,
    /// The step whose words the person wants to read.
    chosen: Held<Option<usize>>,
}

/// What a row shows of a step.
#[derive(Clone)]
struct Row {
    number: usize,
    name: String,
    what: String,
    state: State,
    outcome: String,
}

impl Working {
    /// That of this `work`.
    #[must_use]
    pub fn of(desk: &Rc<Desk>, work: &Rc<Work>) -> Rc<Self> {
        Rc::new(Self {
            desk: Rc::clone(desk),
            work: Rc::clone(work),
            chosen: Held::new(None),
        })
    }

    /// The page as it is now.
    #[must_use]
    pub fn view(self: &Rc<Self>) -> Leaf {
        let steps = self.work.steps.borrow();
        let first = |state| steps.iter().find(|step| step.state == state);
        let running = first(State::Runs);
        let chosen = self.chosen.get().and_then(|number| steps.get(number));
        let step = chosen
            .or(running)
            .or_else(|| first(State::Failed))
            .or_else(|| steps.first());
        let is_over = self.work.is_over.get();
        let left = again(&steps, false);
        let mut blocks = if is_over {
            let tone = if left.is_empty() { "good" } else { "warn" };
            vec![ui::note_in(end_of(&steps), tone)]
        } else {
            far_of(&steps, running)
        };
        blocks.push(self.table(&steps));
        if let Some(step) = step.filter(|step| !step.lines.is_empty()) {
            let about = say!("What was written for {name}", name = &step.name);
            blocks.push(ui::text(format!("**{about}**")));
            blocks.push(ui::code(&step.lines.join("\n"), ""));
        }
        if is_over {
            self.add_next(&mut blocks, &steps, left);
        } else {
            let work = &self.work;
            let wants_no_more = does!(
                [work] || {
                    work.is_stopped.set(true);
                    Ok(())
                }
            );
            let button = ui::button(say!("Stop after this one"), wants_no_more).icon("square");
            blocks.push(button.off(work.is_stopped.get()).into());
        }
        ui::page(say!("Programs"), blocks)
    }

    fn table(self: &Rc<Self>, steps: &[Step]) -> Block {
        let row = |(number, step): (usize, &Step)| Row {
            number,
            name: step.name.clone(),
            what: step.what.clone(),
            state: step.state,
            outcome: step.outcome.clone(),
        };
        let (this, chosen) = (Rc::clone(self), self.chosen.get());
        ui::table(steps.iter().enumerate().map(row).collect())
            .column(say!("Program"), |row: &Row| row.name.clone())
            .column(say!("What"), |row| row.what.clone())
            .column(say!("State"), |row| state_of(row.state))
            .column(say!("What came of it"), |row| row.outcome.clone())
            .pick(Pick::One)
            .picked(|row| Some(row.number) == chosen)
            .on_change(does!(
                [this] | picked: Vec<Row> | {
                    this.chosen.set(picked.first().map(|row| row.number));
                    Ok(())
                }
            ))
            .into()
    }

    /// Adds what the person can do once all has ended.
    fn add_next(&self, blocks: &mut Vec<Block>, steps: &[Step], left: Vec<Step>) {
        let desk = &self.desk;
        blocks.push(desk.back_button(left.is_empty()));
        let starts = |steps: Vec<Step>| {
            does!(
                [desk, steps] || {
                    desk.start(steps);
                    Ok(())
                }
            )
        };
        if steps.iter().any(|step| step.has_terms) {
            let agrees = starts(again(steps, true));
            let label = say!("Agree to the terms and try again");
            blocks.push(ui::button(label, agrees).icon("check").into());
        }
        if !left.is_empty() {
            let button = ui::button(say!("Try the rest again"), starts(left));
            blocks.push(button.icon("rotate-ccw").into());
        }
    }
}

/// How far the steps are, of which one is `running`.
fn far_of(steps: &[Step], running: Option<&Step>) -> Vec<Block> {
    let is_past = |step: &&Step| matches!(step.state, State::Done | State::Failed);
    let past = steps.iter().filter(is_past).count();
    let what = running.map(|step| say!("{name}: {what}", name = &step.name, what = &step.what));
    let far = glint_num::nearest_f64;
    vec![
        ui::progress_of(far(past), far(steps.len()), what.as_deref()),
        ui::text(say!(
            "Keep this page open until all is done. Windows can ask for your permission in between."
        )),
    ]
}

fn state_of(state: State) -> Cell {
    match state {
        State::Waits => Cell::chip(say!("waits")),
        State::Runs => Cell::chip(say!("under way")).tone("info"),
        State::Done => Cell::chip(say!("done")).tone("good"),
        State::Failed => Cell::chip(say!("failed")).tone("bad"),
        State::Left => Cell::chip(say!("not begun")).tone("warn"),
    }
}
