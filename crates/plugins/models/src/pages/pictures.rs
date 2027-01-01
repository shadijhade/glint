//! "Save pictures…": a PNG of each model as the person turns it, in a size and on a background of their choice.

use super::batch::Outcome;
use super::frame::{Ups, frame_of, is_silent, up_field};
use super::opened::{Look, Opened, Sight};
use super::stage::{SHOWN, Scene, Stage, picture_from, wish_of};
use crate::model::Up;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::page::{Block, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::apart;
use glint_plugin::{does, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// What is behind a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ground {
    None,
    White,
    Dark,
    Other,
}

impl fmt::Display for Ground {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "none",
            Self::White => "white",
            Self::Dark => "dark",
            Self::Other => "other",
        })
    }
}

/// How the pictures are to be.
#[derive(Debug, Clone)]
struct Settings {
    width: f64,
    height: f64,
    ground: Ground,
    /// The color behind the model, for [`Ground::Other`].
    color: String,
    look: Look,
}

const KEY: &str = "pictures";

/// The most pixels a picture can have.
const MOST_PIXELS: f64 = 9_000_000.0;

/// How many bytes it takes to draw a pixel, and to draw a triangle, and how many there can be in all.
const PIXEL: f64 = 48.0;
const TRIANGLE: f64 = 40.0;
const MOST_BYTES: f64 = 700e6;

impl Settings {
    /// As the person has left them.
    async fn kept() -> Done<Self> {
        let kept = store::get(KEY).await?;
        let number = |key: &str, first: f64| kept.get(key).and_then(Json::as_f64).unwrap_or(first);
        let text = |key: &str| kept.get(key).and_then(Json::as_str).unwrap_or_default();
        let grounds = [Ground::None, Ground::White, Ground::Dark, Ground::Other];
        let color = text("color");
        Ok(Self {
            width: number("width", 1_600.0),
            height: number("height", 1_200.0),
            ground: grounds
                .into_iter()
                .find(|ground| ground.to_string() == text("ground"))
                .unwrap_or(Ground::White),
            color: if color.is_empty() {
                "#1d4ed8".to_owned()
            } else {
                color.to_owned()
            },
            look: Look::called(text("look")).unwrap_or(Look::Own),
        })
    }

    async fn keep(&self) -> Done {
        let settings = json!({
            "width": js::num(self.width),
            "height": js::num(self.height),
            "ground": self.ground.to_string(),
            "color": self.color,
            "look": self.look.to_string(),
        });
        store::set(KEY, &settings).await
    }

    fn is_too_large(&self) -> bool {
        self.width * self.height > MOST_PIXELS
    }

    /// How large a picture is that is saved.
    fn size(&self) -> (usize, usize) {
        (saturating_usize(self.width), saturating_usize(self.height))
    }

    /// The size of a picture on the page, in the shape of the one that is saved.
    fn small(&self) -> (usize, usize) {
        let scale = (nearest_f64(SHOWN.0) / self.width.max(self.height)).min(1.0);
        (
            saturating_usize((self.width * scale).ceil()),
            saturating_usize((self.height * scale).ceil()),
        )
    }

    fn scene(&self, shown: &Opened, ups: &Ups, size: (usize, usize)) -> Scene {
        let up = frame_of(&shown.model.about, &shown.item.kind(), ups, 1.0).up;
        let ground = match self.ground {
            Ground::None => None,
            Ground::White => Some("#ffffff".to_owned()),
            Ground::Dark => Some("#1c1c1e".to_owned()),
            Ground::Other => Some(self.color.clone()),
        };
        Scene {
            size,
            is_fitted: true,
            ground,
            ..Scene::of(&shown.drawing, up, shown.dressed(self.look))
        }
    }
}

struct Saving {
    stay: Stay,
    stage: Rc<Stage>,
    sight: Rc<Sight>,
    outcome: Outcome,
    settings: RefCell<Settings>,
    ups: RefCell<Ups>,
}

/// Saves pictures of the files that the person chose.
pub async fn save(stay: Stay) -> Done<Option<View>> {
    let first = stay.item()?;
    let page = Rc::new(Saving {
        stage: Stage::new(),
        sight: Sight::of(&stay, first.clone()),
        outcome: Outcome::default(),
        settings: RefCell::new(Settings::kept().await?),
        ups: RefCell::new(Ups::kept().await?),
        stay: stay.clone(),
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    page.sight.look_at(first).await?;
    Ok(Some(view))
}

impl Saving {
    fn page(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let (settings, shown) = (self.settings.borrow(), self.sight.shown());
        let n = self.stay.items.len();
        let picture = shown.as_ref().map(|shown| {
            let scene = settings.scene(shown, &self.ups.borrow(), settings.small());
            self.stage.show(scene, &shown.item.name)
        });
        let is_off = self.sight.is_busy() || settings.is_too_large() || (n == 1 && self.sight.has_trouble());
        ui::page(
            say!("Save pictures of {n} models", n = n),
            vec![
                self.outcome.shown(),
                ui::columns(vec![
                    vec![self.sight.field(), picture.into()],
                    vec![self.fields(&settings, shown.as_deref())],
                ]),
                ui::button(say!("Save {n} pictures", n = n), does!([me] || { me.save_all().await }))
                    .main()
                    .off(is_off)
                    .into(),
            ],
        )
    }

    async fn set(&self, change: impl FnOnce(&mut Settings)) -> Done {
        let settings = {
            let mut settings = self.settings.borrow_mut();
            change(&mut settings);
            settings.clone()
        };
        settings.keep().await
    }

    fn fields(self: &Rc<Self>, settings: &Settings, shown: Option<&Opened>) -> Block {
        let me = Rc::clone(self);
        let side = |label: String, side: f64, is_width: bool| {
            let wrong = settings.is_too_large().then(|| say!("The picture is too large"));
            ui::number(label, Some(side))
                .min(16.0)
                .max(8_000.0)
                .more("unit", "px")
                .wrong(wrong)
                .on_number(does!([me] | pixels: f64 | {
                    let pixels = js::round(pixels);
                    me.set(|settings| {
                        *(if is_width { &mut settings.width } else { &mut settings.height }) = pixels;
                    })
                    .await
                }))
        };
        let grounds = [
            (Ground::None, say!("Transparent")),
            (Ground::White, say!("White")),
            (Ground::Dark, say!("Dark")),
            (Ground::Other, say!("Another color")),
        ];
        let ground = ui::choices(say!("Background"), &settings.ground, grounds).on_change(does!(
            [me] | ground: Ground | { me.set(|settings| settings.ground = ground).await }
        ));
        let color = (settings.ground == Ground::Other).then(|| {
            ui::color(say!("Color"), &settings.color).on_text(does!([me] | color: String | {
                me.set(|settings| settings.color = color).await
            }))
        });
        let mut fields: Vec<Block> = vec![
            side(say!("Width"), settings.width, true).into(),
            side(say!("Height"), settings.height, false).into(),
            ground.into(),
            color.into(),
        ];
        if let Some(shown) = shown {
            fields.push(shown.look_field(
                settings.look,
                does!([me] | look: Look | {
                    me.set(|settings| settings.look = look).await
                }),
            ));
            let (about, kind) = (&shown.model.about, shown.item.kind());
            if is_silent(about) {
                let up = frame_of(about, &kind, &self.ups.borrow(), 1.0).up;
                fields.push(
                    up_field(
                        say!("Up axis"),
                        up,
                        does!([me, kind] | up: Up | {
                            let ups = me.ups.borrow().with(&kind, up);
                            *me.ups.borrow_mut() = ups.clone();
                            ups.keep().await
                        }),
                    )
                    .into(),
                );
            }
            let name = format!("{}.png", shown.item.stem());
            fields.push(ui::facts(vec![(say!("New file"), name.into())]));
        }
        fields.into()
    }

    async fn save_all(&self) -> Done {
        // Each file is read by itself, and the one that is looked at would take its room in memory meanwhile.
        self.sight.clear();
        let (settings, ups) = (self.settings.borrow().clone(), self.ups.borrow().clone());
        let view = self.stage.view();
        let work = |item: Item, says| {
            let (settings, ups, own) = (settings.clone(), ups.clone(), item.clone());
            async move {
                let drawn = apart(&says, move |home| {
                    let shown = Opened::of(&own, home, &|done, of| home.says(done, of))?;
                    let triangles = shown.model.count();
                    let bytes = settings.width * settings.height * PIXEL + nearest_f64(triangles) * TRIANGLE;
                    if bytes > MOST_BYTES {
                        return Err(Fault::said(say!(
                            "The picture is too large for a model with {n} triangles",
                            n = triangles
                        )));
                    }
                    let scene = settings.scene(&shown, &ups, settings.size());
                    let pixels = shown.drawing.draw(&wish_of(&scene, view))?;
                    Ok((scene.ground, scene.size, pixels))
                });
                let (ground, size, pixels) = drawn.await?;
                let picture = picture_from(ground.as_deref(), size, &pixels);
                let place = item.beside(&format!("{}.png", item.stem()))?;
                let mut file = place.begin(Writes::default()).await?;
                file.add(&picture.encode("png", 85.0).await?).await?;
                file.finish().await.map(|_| ())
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
