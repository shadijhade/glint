//! "Convert…": writes models in another format next to the old ones, and shows what comes of them.

use super::batch::Outcome;
use super::frame::{Ups, frame_of, is_silent, unit_field, up_field};
use super::numbers::{sides_of, sides_text};
use super::opened::{Look, Opened, Sight};
use super::stage::{Scene, Stage};
use crate::model::Up;
use crate::model::placed::Frame;
use crate::pause::within;
use crate::read::{Source, read_model};
use crate::write::colors::{is_plain, is_tinted};
use crate::write::stl::can_stay;
use crate::write::{FORMATS, Format, Wanted, write_model};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::apart;
use glint_plugin::{does, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

/// The format of the new files, and what the numbers in them mean when the format doesn't say it.
#[derive(Debug, Clone, Copy)]
struct Target {
    format: Format,
    frame: Frame,
}

const KEY: &str = "convert";

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind())
    }
}

impl Target {
    /// What the person has converted to last. The first time it is what most need: 3MF has room for more than STL.
    async fn for_files(kind: &str) -> Done<Self> {
        let usual = if kind == "stl" { Format::ThreeMf } else { Format::Stl };
        let kept = store::get(KEY).await?;
        let frame = kept.get("frame");
        let unit = frame.and_then(|frame| frame.get("unit")).and_then(Json::as_f64);
        let up = frame.and_then(|frame| frame.get("up")).and_then(Json::as_str);
        let format = kept.get("type").and_then(Json::as_str).and_then(Format::by);
        Ok(Self {
            format: format.filter(|format| format.kind() != kind).unwrap_or(usual),
            frame: Frame {
                unit: unit.unwrap_or(1.0),
                up: up.and_then(Up::called).unwrap_or(Up::Z),
            },
        })
    }

    async fn keep(self) -> Done {
        let Self { format, frame } = self;
        let frame = json!({ "unit": js::num(frame.unit), "up": frame.up.to_string() });
        store::set(KEY, &json!({ "type": format.kind(), "frame": frame })).await
    }
}

struct Converting {
    stay: Stay,
    stage: Rc<Stage>,
    sight: Rc<Sight>,
    outcome: Outcome,
    target: Cell<Target>,
    /// The unit of the files that don't say theirs.
    unit: Cell<f64>,
    ups: RefCell<Ups>,
}

/// Converts the files that the person chose.
pub async fn convert(stay: Stay) -> Done<Option<View>> {
    let first = stay.item()?;
    let page = Rc::new(Converting {
        stage: Stage::new(),
        sight: Sight::of(&stay, first.clone()),
        outcome: Outcome::default(),
        target: Cell::new(Target::for_files(&first.kind()).await?),
        unit: Cell::new(1.0),
        ups: RefCell::new(Ups::kept().await?),
        stay: stay.clone(),
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    page.sight.look_at(first).await?;
    // A cloud of points has no room in every format.
    if let Some(shown) = page.sight.shown() {
        let target = page.target.get();
        if target.format.why_not(&shown.model).is_some() {
            let format = if shown.item.kind() == "ply" {
                Format::Obj
            } else {
                Format::Ply
            };
            page.target.set(Target { format, ..target });
        }
    }
    Ok(Some(view))
}

impl Converting {
    fn page(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let shown = self.sight.shown();
        let n = self.stay.items.len();
        let has_no_room = || {
            let format = self.target.get().format;
            shown
                .as_ref()
                .is_some_and(|shown| format.why_not(&shown.model).is_some())
        };
        let is_impossible = self.sight.has_trouble() || has_no_room();
        ui::page(
            say!("Convert {n} models", n = n),
            vec![
                self.outcome.shown(),
                ui::columns(vec![
                    vec![
                        self.sight.field(),
                        shown.as_ref().map(|shown| self.picture_of(shown)).into(),
                    ],
                    vec![
                        self.target_fields(),
                        shown.as_ref().map(|shown| self.source_fields(shown)).into(),
                        shown.as_ref().map(|shown| self.about_new(shown)).into(),
                    ],
                ]),
                ui::button(
                    say!("Convert {n} files", n = n),
                    does!([me] || { me.convert_all().await }),
                )
                .main()
                .off(self.sight.is_busy() || (n == 1 && is_impossible))
                .into(),
            ],
        )
    }

    /// The model as it will be in the new file: without its colors, when there is no room for them.
    fn picture_of(&self, shown: &Opened) -> Block {
        let up = frame_of(&shown.model.about, &shown.item.kind(), &self.ups.borrow(), 1.0).up;
        let look = if self.target.get().format.room().has_colors {
            Look::Own
        } else {
            Look::Shape
        };
        let scene = Scene::of(&shown.drawing, up, shown.dressed(look));
        self.stage.show(scene, &shown.item.name)
    }

    async fn aim(&self, target: Target) -> Done {
        self.target.set(target);
        target.keep().await
    }

    fn target_fields(self: &Rc<Self>) -> Block {
        let (me, target) = (Rc::clone(self), self.target.get());
        let formats = FORMATS.map(|format| (format, format.kind().to_uppercase()));
        let format = ui::choices(say!("New format"), &target.format, formats).on_change(does!(
            [me] | format: Format | {
                me.aim(Target { format, ..me.target.get() }).await
            }
        ));
        let mut fields: Vec<Block> = vec![format.into()];
        if target.format.room().frame.is_none() {
            let Frame { unit, up } = target.frame;
            let unit = unit_field(
                say!("New unit"),
                unit,
                does!([me] | unit: f64 | {
                    let target = me.target.get();
                    let frame = Frame { unit, ..target.frame };
                    me.aim(Target { frame, ..target }).await
                }),
            );
            let up = up_field(
                say!("New up axis"),
                up,
                does!([me] | up: Up | {
                    let target = me.target.get();
                    let frame = Frame { up, ..target.frame };
                    me.aim(Target { frame, ..target }).await
                }),
            );
            fields.extend([unit.into(), up.into()]);
        }
        fields.into()
    }

    /// What a file doesn't say, for the person to say it.
    fn source_fields(self: &Rc<Self>, shown: &Rc<Opened>) -> Block {
        let (me, model, kind) = (Rc::clone(self), &shown.model, shown.item.kind());
        if !is_silent(&model.about) {
            return Block::Nothing;
        }
        let unit = model.about.unit.is_none().then(|| {
            unit_field(
                say!("Old unit"),
                self.unit.get(),
                does!([me] | unit: f64 | {
                    me.unit.set(unit);
                    Ok(())
                }),
            )
        });
        let up = frame_of(&model.about, &kind, &self.ups.borrow(), 1.0).up;
        let stands = up_field(
            say!("Old up axis"),
            up,
            does!([me, kind] | up: Up | {
                let ups = me.ups.borrow().with(&kind, up);
                *me.ups.borrow_mut() = ups.clone();
                ups.keep().await
            }),
        );
        vec![unit.into(), stands.into()].into()
    }

    /// What the new file has, and what there is no room for in it.
    fn about_new(&self, shown: &Opened) -> Block {
        let (model, item) = (&shown.model, &shown.item);
        let Target { format, frame } = self.target.get();
        if let Some(trouble) = format.why_not(model) {
            return ui::note_in(trouble, "bad");
        }
        let (room, name) = (format.room(), format.kind().to_uppercase());
        let from = frame_of(&model.about, &item.kind(), &self.ups.borrow(), self.unit.get());
        let has_pictures = model.materials.iter().any(|material| material.picture.is_some());
        let loses_pictures = room.has_colors && !room.has_pictures && model.materials.len() > 1 && has_pictures;
        let count = if model.is_cloud() {
            (say!("Points"), (model.points.len() / 3).into())
        } else {
            (say!("Triangles"), model.count().into())
        };
        let mut blocks = vec![ui::facts(vec![
            (say!("New file"), format!("{}.{}", item.stem(), format.kind()).into()),
            (
                say!("Dimensions"),
                sides_text(sides_of(&shown.drawing.bounds, from)).into(),
            ),
            count,
        ])];
        if !room.has_colors && !is_plain(model) {
            blocks.push(ui::note(say!(
                "{format} has no room for colors, so they stay behind",
                format = &name
            )));
        }
        if loses_pictures {
            blocks.push(ui::note(say!(
                "{format} has no room for the pictures on it, so they stay behind",
                format = &name
            )));
        }
        if room.has_colors && !room.has_tints && !loses_pictures && is_tinted(model) {
            blocks.push(ui::note(say!(
                "{format} has no room for colors that lie over a picture, so they stay behind",
                format = &name
            )));
        }
        if model.parts.len() > room.most_parts {
            blocks.push(ui::note(say!(
                "{format} has no room for {n} parts, so they become one",
                format = &name,
                n = model.parts.len()
            )));
        }
        if format == Format::Stl && !can_stay(model, from.unit / frame.unit) {
            blocks.push(ui::note(say!(
                "{format} has no room for places this far from zero, so the model moves closer to it",
                format = &name
            )));
        }
        blocks.push(shown.notes());
        blocks.extend(model.about.unread.iter().map(ui::note));
        blocks.into()
    }

    async fn convert_all(&self) -> Done {
        // Each file is read by itself, and the one that is looked at would take its room in memory meanwhile.
        self.sight.clear();
        let Target { format, frame } = self.target.get();
        let (unit, ups) = (self.unit.get(), self.ups.borrow().clone());
        let work = |item: glint_plugin::files::Item, says| {
            let ups = ups.clone();
            async move {
                let written = apart(&says, move |home| {
                    let pause = |done, of| home.says(done, of);
                    let model = read_model(&Source {
                        item: &item,
                        home,
                        pause: &within(&pause, 0.0, 0.5),
                        is_alone: false,
                    })?;
                    let wanted = Wanted {
                        format,
                        from: frame_of(&model.about, &item.kind(), &ups, unit),
                        to: format.room().frame.unwrap_or(frame),
                    };
                    write_model(&model, &wanted, &item, item.stem(), home, &within(&pause, 0.5, 1.0))
                });
                written.await.map(|_| ())
            }
        };
        self.outcome.for_each(&self.stay, self.stay.items.clone(), work).await?;
        self.outcome.close_when_all_are_written(&self.stay);
        if self.outcome.failed() > 0 {
            self.sight.look_at(self.sight.looked()).await?;
        }
        Ok(())
    }
}
