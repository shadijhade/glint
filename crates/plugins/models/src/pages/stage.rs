//! Where a model stands on a page: the person turns it, moves it aside and sees it larger.

use crate::draw::camera::View;
use crate::draw::coats::Coat;
use crate::draw::marks::Mark;
use crate::draw::{Drawing, Wish};
use crate::model::Up;
use glint_num::nearest_f64;
use glint_plugin::page::{Block, ui};
use glint_plugin::picture::{Picture, Pixels, Seen};
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Weak};

/// What is to be seen: a drawing, and all that can be wished of it but from where one looks.
#[derive(Clone)]
pub struct Scene {
    /// What draws it.
    pub drawing: Arc<Drawing>,
    /// Which way is up in the model.
    pub up: Up,
    /// How wide the picture is, in pixels, and how high.
    pub size: (usize, usize),
    /// What the model wears.
    pub coat: Arc<Coat>,
    /// Whether the edges of its triangles are drawn too.
    pub has_edges: bool,
    /// What is marked on it.
    pub marks: Arc<Vec<Mark>>,
    /// Whether the model fills the picture, whatever its shape is.
    pub is_fitted: bool,
    /// The color of the ground behind it, if there is one.
    pub ground: Option<String>,
}

/// How large a picture on a page is. A pane is up to 450 wide, and its display can have twice as many pixels.
pub const SHOWN: (usize, usize) = (800, 600);

const fn whole(turn: f64, tilt: f64) -> View {
    View {
        turn,
        tilt,
        zoom: 1.0,
        across: 0.0,
        up: 0.0,
    }
}

/// From where one looks at first: a corner, and a little from above.
pub const CORNER: View = whole(-35.0, 28.0);

/// How far it can be seen from, and from how near.
const LEAST_ZOOM: f64 = 0.5;
const MOST_ZOOM: f64 = 40.0;

/// From this on, there is something to move to.
const LARGE: f64 = 1.3;

/// How many radiuses of the model fit into the shorter side of the picture when all of it is seen.
const WIDE: f64 = 2.04;

impl Scene {
    /// A model on a page that wears this, with nothing else to be seen.
    #[must_use]
    pub fn of(drawing: &Arc<Drawing>, up: Up, (coat, has_edges): (Arc<Coat>, bool)) -> Self {
        Self {
            drawing: Arc::clone(drawing),
            up,
            size: SHOWN,
            coat,
            has_edges,
            marks: Arc::default(),
            is_fitted: false,
            ground: None,
        }
    }

    fn wish(&self, view: View) -> Wish {
        Wish {
            view,
            up: self.up,
            width: self.size.0,
            height: self.size.1,
            coat: Arc::clone(&self.coat),
            is_fitted: self.is_fitted,
            has_edges: self.has_edges,
            marks: Arc::clone(&self.marks),
        }
    }

    /// The `picture` as it is shown, on its ground.
    fn finished(&self, picture: Picture) -> Picture {
        on_ground(picture, self.ground.as_deref(), self.size)
    }
}

/// A picture of a drawing that stood still, as a page is drawn again whenever something on it changes.
struct Last {
    /// The drawing can be large, and isn't kept for this.
    drawing: Weak<Drawing>,
    wish: Wish,
    picture: Pixels,
}

impl Last {
    /// Whether what is wished now of a `drawing` looks the same.
    fn is_for(&self, drawing: &Arc<Drawing>, wish: &Wish) -> bool {
        let own = &self.wish;
        std::ptr::eq(self.drawing.as_ptr(), Arc::as_ptr(drawing))
            && own.view == wish.view
            && own.up == wish.up
            && (own.width, own.height) == (wish.width, wish.height)
            && Arc::ptr_eq(&own.coat, &wish.coat)
            && Arc::ptr_eq(&own.marks, &wish.marks)
            && (own.has_edges, own.is_fitted) == (wish.has_edges, wish.is_fitted)
    }
}

/// How the person looks at a model.
pub struct Stage {
    view: Cell<View>,
    /// Whether dragging moves the model, and doesn't turn it.
    is_moved: Cell<bool>,
    last: RefCell<Option<Last>>,
}

impl Stage {
    /// One that shows a corner.
    #[must_use]
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            view: Cell::new(CORNER),
            is_moved: Cell::new(false),
            last: RefCell::default(),
        })
    }

    /// The picture of a `scene`, called `name`, and what one looks at it with.
    #[must_use]
    pub fn show(self: &Rc<Self>, scene: Scene, name: &str) -> Block {
        let me = Rc::clone(self);
        let look = |label: String, view: View| -> Block {
            ui::button(
                label,
                does!(
                    [me] || {
                        me.view.set(view);
                        Ok(())
                    }
                ),
            )
            .into()
        };
        let (width, height) = (nearest_f64(scene.size.0), nearest_f64(scene.size.1));
        let shorter = width.min(height);
        let (wide, high) = (width / shorter, height / shorter);
        let is_fitted = scene.is_fitted;
        let drawn = Rc::clone(self);
        let mut picture = ui::picture_as(move |is_moving| drawn.drawn(&scene, is_moving), name)
            .id("model")
            .on_drag(does!([me] | across: f64, down: f64 | {
                me.drag(across * wide, down * high);
                Ok(())
            }));
        // One that fills the picture has no way to go.
        if !is_fitted {
            picture = picture
                .on_pan(does!([me] | across: f64, down: f64 | {
                    me.shift(across * wide, down * high);
                    Ok(())
                }))
                .on_zoom(does!([me] | times: f64, across: f64, down: f64 | {
                    me.zoom(times, (across - 0.5) * wide, (down - 0.5) * high);
                    Ok(())
                }));
        }
        let drag = (self.view.get().zoom >= LARGE).then(|| self.drag_field());
        vec![
            picture.into(),
            look(say!("Front"), whole(0.0, 0.0)),
            look(say!("Side"), whole(-90.0, 0.0)),
            look(say!("Above"), whole(0.0, 90.0)),
            look(say!("Corner"), CORNER),
            drag.into(),
        ]
        .into()
    }

    /// The field for what dragging does.
    fn drag_field(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let ways = vec![
            ("turns".to_owned(), say!("Turns it")),
            ("moves".to_owned(), say!("Moves it")),
        ];
        let now = if self.is_moved.get() { "moves" } else { "turns" };
        ui::choice(say!("Dragging"), now, ways)
            .on_text(does!([me] | way: String | {
                me.is_moved.set(way == "moves");
                Ok(())
            }))
            .into()
    }

    /// From where the person looks now.
    #[must_use]
    pub fn view(&self) -> View {
        self.view.get()
    }

    fn drawn(&self, scene: &Scene, is_moving: bool) -> Seen {
        let wish = scene.wish(self.view.get());
        if is_moving {
            let sketch = scene
                .drawing
                .sketch(&wish)
                .map_or_else(|_| empty(), |pixels| picture_of(&pixels));
            let sketch = sketch.resize(nearest_f64(wish.width), nearest_f64(wish.height));
            return scene.finished(sketch).into();
        }
        let mut last = self.last.borrow_mut();
        if let Some(last) = last.as_ref().filter(|last| last.is_for(&scene.drawing, &wish)) {
            return scene.finished(picture_of(&last.picture)).into();
        }
        let Ok(pixels) = scene.drawing.draw(&wish) else {
            return scene.finished(empty()).into();
        };
        let picture = picture_of(&pixels);
        *last = Some(Last {
            drawing: Arc::downgrade(&scene.drawing),
            wish,
            picture: pixels,
        });
        scene.finished(picture).into()
    }

    /// Drags it to the right and down, by so many times the shorter side of the picture.
    fn drag(&self, across: f64, down: f64) {
        let view = self.view.get();
        if self.is_moved.get() && view.zoom >= LARGE {
            self.shift(across, down);
            return;
        }
        // The larger it is seen, the less of it goes by.
        let less = view.zoom.max(1.0);
        self.view.set(View {
            turn: view.turn + (across * 180.0) / less,
            tilt: (view.tilt + (down * 180.0) / less).clamp(-90.0, 90.0),
            ..view
        });
    }

    /// Moves it to the right and down, by so many times the shorter side of the picture.
    fn shift(&self, across: f64, down: f64) {
        let view = self.view.get();
        let wide = WIDE / view.zoom;
        self.view.set(View {
            across: near(view.across - across * wide),
            up: near(view.up + down * wide),
            ..view
        });
    }

    /// Shows it so many `times` as large. What the person points at stays where it is: that is so many times the shorter side
    /// of the picture to the right of its middle and below it.
    fn zoom(&self, times: f64, right: f64, below: f64) {
        let view = self.view.get();
        let zoom = (view.zoom * times).clamp(LEAST_ZOOM, MOST_ZOOM);
        let (across, up) = if zoom <= 1.0 {
            (0.0, 0.0)
        } else {
            let closer = WIDE / view.zoom - WIDE / zoom;
            (near(view.across + right * closer), near(view.up - below * closer))
        };
        self.view.set(View {
            zoom,
            across,
            up,
            ..view
        });
    }
}

/// The `pixels` of a picture of this size, on their ground.
#[must_use]
pub fn picture_from(ground: Option<&str>, size: (usize, usize), pixels: &Pixels) -> Picture {
    on_ground(picture_of(pixels), ground, size)
}

fn on_ground(picture: Picture, ground: Option<&str>, size: (usize, usize)) -> Picture {
    match ground {
        Some(color) => picture.on(nearest_f64(size.0), nearest_f64(size.1), color),
        None => picture,
    }
}

/// What a `scene` is to show from this `view`.
#[must_use]
pub fn wish_of(scene: &Scene, view: View) -> Wish {
    scene.wish(view)
}

/// The pixels as a picture.
#[must_use]
pub fn picture_of(pixels: &Pixels) -> Picture {
    let side = |side: usize| u32::try_from(side).unwrap_or(u32::MAX);
    let picture = Picture::of_pixels(Arc::clone(&pixels.data), side(pixels.width), side(pixels.height));
    picture.unwrap_or_else(|_| empty())
}

/// One pixel that lets everything through, when there is no memory for more.
fn empty() -> Picture {
    Picture::of_bytes(Vec::new())
}

/// A place in the model, in radiuses from its middle: beyond 1 there is nothing of it to be seen.
fn near(place: f64) -> f64 {
    place.clamp(-1.0, 1.0)
}
