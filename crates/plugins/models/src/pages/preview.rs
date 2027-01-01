//! The preview "Model": the model to turn, and what there is to know about it.

use super::frame::{Ups, frame_of, is_silent, up_field};
use super::numbers::{sides_of, sides_text, surface_text, volume_text};
use super::opened::{Look, Opened, opened};
use super::says;
use super::says_only;
use super::stage::{Scene, Stage};
use crate::check::faults::faults_of;
use crate::model::Up;
use crate::model::placed::Frame;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::apart;
use glint_plugin::{does, math, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// What takes a while to find out, in the unit of the file.
#[derive(Clone, Copy)]
struct Found {
    holes: usize,
    surface: f64,
    volume: f64,
}

struct Preview {
    shown: Opened,
    stage: Rc<Stage>,
    ups: RefCell<Ups>,
    look: Cell<Look>,
    found: Cell<Option<Found>>,
    /// Why nothing is found out.
    trouble: RefCell<Option<String>>,
}

/// Shows a model.
pub async fn model(stay: Stay) -> Done<Option<View>> {
    let item = stay.item()?;
    let shown = opened(&item, &says(&stay, &item.name)).await?;
    let preview = Rc::new(Preview {
        stage: Stage::new(),
        ups: RefCell::new(Ups::kept().await?),
        look: Cell::new(Look::Own),
        found: Cell::new(None),
        trouble: RefCell::default(),
        shown,
    });
    let me = Rc::clone(&preview);
    let view: View = Rc::new(move || me.page());
    // The person can turn it already while the rest is calculated.
    stay.show(Rc::clone(&view))?;
    if preview.shown.model.is_cloud() {
        return Ok(Some(view));
    }
    let model = Arc::clone(&preview.shown.model);
    let says = says_only(&stay, say!("Looking for holes"));
    match apart(&says, move |home| faults_of(&model, &|done, of| home.says(done, of))).await {
        Ok(faults) => preview.found.set(Some(Found {
            holes: faults.counts.holes,
            surface: faults.surface,
            volume: faults.volume,
        })),
        Err(fault) if fault.is_for_person() => *preview.trouble.borrow_mut() = Some(fault.to_string()),
        Err(fault) => return Err(fault),
    }
    Ok(Some(view))
}

impl Preview {
    fn page(self: &Rc<Self>) -> Leaf {
        let (me, shown) = (Rc::clone(self), &self.shown);
        let (item, model) = (&shown.item, &shown.model);
        let frame = frame_of(&model.about, &item.kind(), &self.ups.borrow(), 1.0);
        let look = self.look.get();
        let scene = Scene::of(&shown.drawing, frame.up, shown.dressed(look));
        let stands = || up_field(say!("Up axis"), frame.up, does!([me] | up: Up | { me.stand(up).await }));
        let blocks: Vec<Block> = vec![
            self.stage.show(scene, &item.name),
            shown.look_field(
                look,
                does!([me] | look: Look | {
                    me.look.set(look);
                    Ok(())
                }),
            ),
            ui::facts(self.facts(frame)),
            self.trouble.borrow().as_ref().map(ui::note).into(),
            shown.notes(),
            is_silent(&model.about).then(stands).into(),
        ];
        Leaf { title: None, blocks }
    }

    async fn stand(&self, up: Up) -> Done {
        let ups = self.ups.borrow().with(&self.shown.item.kind(), up);
        *self.ups.borrow_mut() = ups.clone();
        ups.keep().await
    }

    fn facts(&self, frame: Frame) -> Vec<(String, Value)> {
        let model = &self.shown.model;
        let about = &model.about;
        let names = model.materials.iter().map(|material| shortened(&material.name));
        let names: Vec<String> = names.filter(|name| !name.is_empty()).collect();
        let text = |text: &Option<String>| Value::from(text.as_deref().map(shortened));
        let count = if model.is_cloud() {
            (say!("Points"), (model.points.len() / 3).into())
        } else {
            (say!("Triangles"), model.count().into())
        };
        let materials = match names.len() {
            0 => Value::default(),
            1..=3 => names.join(", ").into(),
            count => count.into(),
        };
        let mut facts = vec![
            (
                say!("Dimensions"),
                sides_text(sides_of(&self.shown.drawing.bounds, frame)).into(),
            ),
            count,
            (say!("Parts"), Some(model.parts.len()).filter(|count| *count > 1).into()),
            (say!("Materials"), materials),
            (say!("Made with"), text(&about.made_with)),
            (say!("Title"), text(&about.title)),
            (say!("Author"), text(&about.author)),
        ];
        let Some(Found { holes, surface, volume }) = self.found.get() else {
            return facts;
        };
        let unit = frame.unit;
        let is_closed = holes == 0;
        let holds = is_closed.then(|| volume_text(volume * math::pow(unit, 3.0)));
        facts.extend([
            (say!("Surface"), surface_text(surface * (unit * unit)).into()),
            (say!("Volume"), holds.into()),
            (
                say!("Closed"),
                if is_closed {
                    say!("Yes").into()
                } else {
                    Value::chip(say!("{n} holes", n = holes)).tone("warn")
                },
            ),
        ]);
        facts
    }
}

/// What a file says of itself. Some say so much that nothing else would be seen.
fn shortened(text: &str) -> String {
    const MOST: usize = 80;
    if text.chars().count() <= MOST {
        return text.to_owned();
    }
    text.chars().take(MOST).chain(['…']).collect()
}
