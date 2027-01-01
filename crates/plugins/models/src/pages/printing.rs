//! "Check for printing…": what a printer would have trouble with, shown on the model, and a mended copy of it.

use super::batch::Outcome;
use super::frame::{Ups, frame_of};
use super::numbers::{sides_of, sides_text};
use super::opened::opened;
use super::printer::{self, Measures, Printer};
use super::stage::{Scene, Stage};
use super::verdict::{compared_faults, faults_facts, result_of, verdict_of};
use super::{says, says_only};
use crate::check::faults::{Counts, Faults, faults_of};
use crate::check::repair::repaired;
use crate::draw::coats::Coat;
use crate::draw::marks::Mark;
use crate::model::measure::Bounds;
use crate::model::placed::Frame;
use crate::model::{Model, Vector};
use crate::ordered::Ordered;
use crate::pause::{Pause, within};
use crate::read::{Source, read_model};
use crate::write::{Format, Wanted, write_model};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell as Value, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, apart};
use glint_plugin::{does, math, say};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// What is found in a model.
#[derive(Debug, Clone, Copy)]
struct Found {
    counts: Counts,
    measures: Measures,
    /// Whether it is so small that its numbers may be no millimeters, though nothing says what they are.
    is_speck: bool,
}

/// The mended copy of a file.
#[derive(Clone)]
struct Copy {
    file: Item,
    found: Found,
}

/// What the page has. Only one model is in memory at a time, as they can be large.
struct Checking {
    stay: Stay,
    stage: Rc<Stage>,
    ups: Ups,
    printer: Rc<RefCell<Printer>>,
    /// Whether the files are still gone over.
    is_busy: Cell<bool>,
    /// What is found in the files, by their paths.
    found: RefCell<Ordered<String, (Item, Found)>>,
    checks: Outcome,
    copies: RefCell<HashMap<String, Copy>>,
    repairs: Outcome,
    /// The file that is looked at, and what is seen of it, or of its mended copy.
    looked: RefCell<Item>,
    scene: RefCell<Option<Scene>>,
}

/// A model whose longest side has less than so many millimeters is a speck.
const SPECK: f64 = 2.0;

/// The colors of what is marked on a model.
const RED: Vector = [0.93, 0.2, 0.2];
const ORANGE: Vector = [0.95, 0.6, 0.1];

/// Checks the files that the person chose.
pub async fn check(stay: Stay) -> Done<Option<View>> {
    let first = stay.item()?;
    let page = Rc::new(Checking {
        stage: Stage::new(),
        ups: Ups::kept().await?,
        printer: Rc::new(RefCell::new(Printer::kept().await?)),
        is_busy: Cell::new(true),
        found: RefCell::default(),
        checks: Outcome::default(),
        copies: RefCell::default(),
        repairs: Outcome::default(),
        looked: RefCell::new(first),
        scene: RefCell::default(),
        stay: stay.clone(),
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    page.check_all().await?;
    Ok(Some(view))
}

fn read(item: &Item, home: &Home, pause: Pause<'_>) -> Done<Model> {
    read_model(&Source {
        item,
        home,
        pause,
        is_alone: false,
    })
}

/// What is found in a file, which is read for it.
fn found_in(file: &Item, ups: &Ups, home: &Home, pause: Pause<'_>) -> Done<Found> {
    let model = read(file, home, &within(pause, 0.0, 0.5))?;
    has_surface(&model)?;
    let faults = faults_of(&model, &within(pause, 0.5, 1.0))?;
    Ok(Found::of(
        &model,
        &faults,
        frame_of(&model.about, &file.kind(), ups, 1.0),
    ))
}

fn has_surface(model: &Model) -> Done {
    if model.is_cloud() {
        return Err(Fault::said(say!(
            "It has only points, and no surface that could be printed"
        )));
    }
    Ok(())
}

impl Found {
    fn of(model: &Model, faults: &Faults, frame: Frame) -> Self {
        let sides = sides_of(&Bounds::of(model), frame);
        let unit = frame.unit;
        Self {
            counts: faults.counts,
            measures: Measures {
                sides,
                surface: faults.surface * (unit * unit),
                volume: faults.volume * math::pow(unit, 3.0),
            },
            is_speck: model.about.unit.is_none() && sides.iter().all(|side| *side < SPECK),
        }
    }
}

/// Writes a mended copy of a file next to it.
fn mend(item: &Item, name: &str, ups: &Ups, home: &Home, pause: Pause<'_>) -> Done<Item> {
    let model = read(item, home, &within(pause, 0.0, 0.3))?;
    let from = frame_of(&model.about, &item.kind(), ups, 1.0);
    let format = Format::by(&item.kind()).unwrap_or(Format::Glb);
    let mended = repaired(&model, &within(pause, 0.3, 0.8))?;
    drop(model);
    let wanted = Wanted {
        format,
        from,
        to: format.room().frame.unwrap_or(from),
    };
    write_model(&mended, &wanted, item, name, home, &within(pause, 0.8, 1.0))
}

/// What shows the faults on a model: what it wears, and what is marked on it. One without any looks as it is.
fn marked(faults: Faults, scene: &mut Scene) {
    if faults.counts.is_sound() {
        return;
    }
    scene.coat = Arc::new(Coat::faults(Arc::new(faults.is_turned)));
    scene.marks = Arc::new(vec![
        Mark {
            color: ORANGE,
            edges: faults.crowded_edges,
            places: Vec::new(),
        },
        Mark {
            color: RED,
            edges: faults.open_edges,
            places: faults.holes_at,
        },
    ]);
}

impl Checking {
    /// Goes over the files that aren't checked yet, and shows the first that needs something. One alone is just shown.
    async fn check_all(self: &Rc<Self>) -> Done {
        self.is_busy.set(true);
        let end = self.go_over().await;
        self.is_busy.set(false);
        end
    }

    async fn go_over(self: &Rc<Self>) -> Done {
        if let [item] = &*self.stay.items {
            return self.look(item.clone()).await;
        }
        let work = |item: Item, says| async move {
            let (own, ups) = (item.clone(), self.ups.clone());
            let found = apart(&says, move |home| {
                found_in(&own, &ups, home, &|done, of| home.says(done, of))
            });
            let found = found.await?;
            self.found.borrow_mut().insert(item.path.clone(), (item, found));
            self.stay.renew()
        };
        self.checks.for_each(&self.stay, self.unchecked(), work).await?;
        match self.first_to_see() {
            Some(first) => self.look(first).await,
            None => Ok(()),
        }
    }

    fn unchecked(&self) -> Vec<Item> {
        let found = self.found.borrow();
        self.stay
            .items
            .iter()
            .filter(|item| !found.has(&item.path))
            .cloned()
            .collect()
    }

    /// The first file with something that a printer would have trouble with, or else the first that could be read.
    fn first_to_see(&self) -> Option<Item> {
        let found = self.found.borrow();
        let all = || found.iter().map(|(_, found)| found);
        let first = all()
            .find(|(_, found)| !found.counts.is_sound())
            .or_else(|| all().next());
        first.map(|(item, _)| item.clone())
    }

    /// Shows an `item` or its mended copy, and what is wrong with it.
    async fn look(&self, item: Item) -> Done {
        let copy = self.copies.borrow().get(&item.path).map(|copy| copy.file.clone());
        let (is_copy, file) = (copy.is_some(), copy.unwrap_or_else(|| item.clone()));
        *self.looked.borrow_mut() = item.clone();
        self.scene.take();
        self.stay.renew()?;
        if self.checks.failure(&item).is_some() {
            return Ok(());
        }
        let shown = opened(&file, &says(&self.stay, &file.name)).await?;
        has_surface(&shown.model)?;
        let frame = frame_of(&shown.model.about, &file.kind(), &self.ups, 1.0);
        let mut scene = Scene::of(&shown.drawing, frame.up, (Arc::clone(&shown.own), false));
        *self.scene.borrow_mut() = Some(scene.clone());
        self.stay.renew()?;
        let model = Arc::clone(&shown.model);
        let says = says_only(&self.stay, say!("Looking for faults"));
        let faults = apart(&says, move |home| faults_of(&model, &|done, of| home.says(done, of))).await?;
        if !is_copy {
            let found = Found::of(&shown.model, &faults, frame);
            self.found.borrow_mut().insert(item.path.clone(), (item, found));
        }
        marked(faults, &mut scene);
        *self.scene.borrow_mut() = Some(scene);
        Ok(())
    }

    /// Writes a mended copy next to each file that needs one, and shows that of the file that is looked at.
    async fn repair(self: &Rc<Self>) -> Done {
        // The one that is looked at would take its room in memory meanwhile.
        self.scene.take();
        self.stay.renew()?;
        let work = |item: Item, says| async move {
            let (own, ups) = (item.clone(), self.ups.clone());
            let name = say!("{name} repaired", name = item.stem());
            let copy = apart(&says, move |home| {
                let pause = |done, of| home.says(done, of);
                let file = mend(&own, &name, &ups, home, &within(&pause, 0.0, 0.8))?;
                // It is read again, so what the page says is true for the file.
                let found = found_in(&file, &ups, home, &within(&pause, 0.8, 1.0))?;
                Ok(Copy { file, found })
            });
            let copy = copy.await?;
            self.copies.borrow_mut().insert(item.path, copy);
            self.stay.renew()
        };
        self.repairs.for_each(&self.stay, self.broken(), work).await?;
        let looked = self.looked.borrow().clone();
        self.look(looked).await
    }

    /// The files with something that can be mended, and that isn't mended yet.
    fn broken(&self) -> Vec<Item> {
        let (found, copies) = (self.found.borrow(), self.copies.borrow());
        let all = found.iter().map(|(_, found)| found);
        all.filter(|(item, found)| found.counts.is_mendable() && !copies.contains_key(&item.path))
            .map(|(item, _)| item.clone())
            .collect()
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let (is_busy, looked) = (self.is_busy.get(), self.looked.borrow().clone());
        let (broken, trouble) = (self.broken().len(), self.checks.failure(&looked));
        let is_complete = self.unchecked().len() == self.checks.failed();
        let scene = self.scene.borrow().clone();
        let has_scene = scene.is_some();
        let seen = scene.map(|scene| {
            let legend = (!scene.marks.is_empty()).then(|| {
                ui::text(say!(
                    "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share."
                ))
            });
            ui::columns(vec![
                vec![self.stage.show(scene, &looked.name), legend.into()],
                self.result(&looked),
            ])
        });
        // These two are there when the person has stopped something.
        let go_on = (!is_busy && !is_complete)
            .then(|| ui::button(say!("Go on checking"), does!([me] || { me.check_all().await })));
        let show = (!is_busy && is_complete && !has_scene && trouble.is_none()).then(|| {
            ui::button(
                say!("Show it"),
                does!(
                    [me] || {
                        let looked = me.looked.borrow().clone();
                        me.look(looked).await
                    }
                ),
            )
        });
        ui::page(
            say!("Check {n} models for printing", n = self.stay.items.len()),
            vec![
                if self.repairs.failed() > 0 {
                    self.repairs.shown()
                } else {
                    Block::Nothing
                },
                if self.stay.items.len() > 1 {
                    self.list(&looked)
                } else {
                    Block::Nothing
                },
                seen.into(),
                trouble.map(|trouble| ui::note_in(trouble, "bad")).into(),
                go_on.into(),
                show.into(),
                ui::button(
                    say!("Repair {n} models", n = broken.max(1)),
                    does!([me] || { me.repair().await }),
                )
                .main()
                .off(is_busy || broken == 0)
                .into(),
            ],
        )
    }

    /// The last thing that is known of an item: of its mended copy, if there is one.
    fn latest(&self, item: &Item) -> Option<Found> {
        let copy = self.copies.borrow().get(&item.path).map(|copy| copy.found);
        copy.or_else(|| self.found.borrow().get(&item.path).map(|(_, found)| *found))
    }

    /// What is known of the file that is looked at, and the printer.
    fn result(&self, looked: &Item) -> Vec<Block> {
        let before = self.found.borrow().get(&looked.path).map(|(_, found)| *found);
        let now = self.latest(looked);
        let copy = self.copies.borrow().get(&looked.path).cloned();
        let has_copy = copy.is_some();
        let said = match (copy, before) {
            (Some(copy), Some(before)) => about_copy(&copy, &before),
            _ => now.map(|now| verdict_of(&now.counts)).into(),
        };
        let mut blocks = vec![said];
        if let Some(now) = &now {
            if now.is_speck {
                let text = say!("It is tiny. If its numbers aren't millimeters, convert it and choose its unit there");
                blocks.push(ui::note_in(text, "warn"));
            }
            let mut facts: Vec<(String, Value)> = vec![
                (say!("Dimensions"), sides_text(now.measures.sides).into()),
                (
                    say!("Loose parts"),
                    Some(now.counts.loose).filter(|count| *count > 1).into(),
                ),
            ];
            if !has_copy {
                facts.extend(faults_facts(&now.counts));
            }
            blocks.push(ui::facts(facts));
        }
        blocks.push(printer::fields(&self.printer));
        if let Some(now) = now {
            blocks.push(ui::facts(vec![
                (
                    say!("Fits the printer"),
                    self.printer.borrow().fit_text(now.measures.sides),
                ),
                (say!("Plastic"), self.plastic_for(&[now]).into()),
            ]));
        }
        blocks
    }

    /// How much plastic the models take, or nothing when that can't be told, as one of them has holes.
    fn plastic_for(&self, models: &[Found]) -> Option<String> {
        let measures: Vec<Measures> = models.iter().map(|found| found.measures).collect();
        let is_closed = models.iter().all(|found| found.counts.holes == 0);
        is_closed.then(|| self.printer.borrow().plastic_text(&measures))
    }

    /// All files with what is found in them. One can be chosen to be looked at.
    fn list(self: &Rc<Self>, looked: &Item) -> Block {
        let me = Rc::clone(self);
        let items = &self.stay.items;
        let known: Vec<Found> = items.iter().filter_map(|item| self.latest(item)).collect();
        let all = if known.len() > 1 {
            self.plastic_for(&known)
        } else {
            None
        };
        let of = |value: &dyn Fn(Found) -> Value, item: &Item| self.latest(item).map(value).unwrap_or_default();
        let mut table = ui::table(items.clone())
            .column(say!("File"), |item| Value::from(item))
            .column(say!("Result"), |item| match self.checks.failure(item) {
                Some(failure) => failure.into(),
                None => of(&|found| result_of(&found.counts), item),
            })
            .column(say!("Dimensions"), |item| {
                of(&|found| sides_text(found.measures.sides).into(), item)
            })
            .column(say!("Fits the printer"), |item| {
                of(&|found| self.printer.borrow().fit_text(found.measures.sides), item)
            })
            .column(say!("Plastic"), |item| {
                of(&|found| self.plastic_for(&[found]).into(), item)
            });
        if !self.is_busy.get() {
            table = table
                .pick(Pick::One)
                .picked(|item| item.path == looked.path)
                .on_change(does!([me] | items: Vec<Item> | {
                    match items.into_iter().next() {
                        Some(item) => me.look(item).await,
                        None => Ok(()),
                    }
                }))
                .on_open(does!([me] | item: Item | { me.look(item).await }));
        }
        let all = all.map(|all| ui::facts(vec![(say!("Plastic for all of them"), all.into())]));
        vec![table.into(), all.into()].into()
    }
}

fn about_copy(copy: &Copy, before: &Found) -> Block {
    let (name, counts) = (&copy.file.name, copy.found.counts);
    let note = if counts.is_sound() {
        ui::note_in(
            say!("“{name}” is written, and a printer can make it", name = name),
            "good",
        )
    } else {
        ui::note_in(
            say!("“{name}” is written, but not everything could be mended", name = name),
            "warn",
        )
    };
    vec![note, compared_faults(before.counts, counts)].into()
}
