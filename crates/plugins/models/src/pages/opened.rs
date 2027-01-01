//! A model that is on a page: read, ready to be drawn, and in one of several looks.

use super::says;
use crate::draw::Drawing;
use crate::draw::coats::Coat;
use crate::draw::textures::Textures;
use crate::model::Model;
use crate::pause::Pause;
use crate::read::{Source, read_model};
use crate::write::colors::is_plain;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::{does, say};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fmt;
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, LazyLock, OnceLock};

/// A model that can be looked at.
#[derive(Debug)]
pub struct Opened {
    /// Its file.
    pub item: Item,
    /// The model.
    pub model: Arc<Model>,
    /// What draws it.
    pub drawing: Arc<Drawing>,
    /// Its own colors, materials and pictures.
    pub own: Arc<Coat>,
    /// The colors for its parts, once somebody has looked at those.
    parts: OnceLock<Arc<Coat>>,
}

/// How a model is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// As it is.
    Own,
    /// With the edges of its triangles.
    Edges,
    /// Without colors.
    Shape,
    /// With a color for each part.
    Parts,
}

impl fmt::Display for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Own => "own",
            Self::Edges => "edges",
            Self::Shape => "shape",
            Self::Parts => "parts",
        })
    }
}

impl Look {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Own, Self::Edges, Self::Shape, Self::Parts];

    /// The one that is called so.
    #[must_use]
    pub fn called(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|look| look.to_string() == name)
    }

    fn label(self) -> String {
        match self {
            Self::Own => say!("As it is"),
            Self::Edges => say!("Edges"),
            Self::Shape => say!("Shape"),
            Self::Parts => say!("Parts"),
        }
    }

    /// Whether a model looks different in it than as it is. A cloud of points has only one.
    fn is_for(self, model: &Model) -> bool {
        match self {
            Self::Own => true,
            _ if model.is_cloud() => false,
            Self::Parts => model.parts.len() > 1,
            Self::Edges => true,
            Self::Shape => !is_plain(model),
        }
    }
}

impl Opened {
    /// Reads a file, with the pictures on it.
    pub fn of(item: &Item, home: &Home, pause: Pause<'_>) -> Done<Self> {
        let mut model = read_model(&Source {
            item,
            home,
            pause,
            is_alone: false,
        })?;
        let textures = Textures::of(&model.materials, home)?;
        let pictures = model.materials.iter().filter_map(|material| material.picture.as_ref());
        let all: HashSet<usize> = pictures.map(|picture| Arc::as_ptr(picture).addr()).collect();
        let lost = all.len() - textures.count();
        if lost > 0 {
            model
                .about
                .notes
                .push(say!("{n} pictures on it can't be read", n = lost));
        }
        let own = Coat::own(&model, &textures);
        let model = Arc::new(model);
        Ok(Self {
            item: item.clone(),
            drawing: Arc::new(Drawing::of(Arc::clone(&model))?),
            model,
            own: Arc::new(own),
            parts: OnceLock::new(),
        })
    }

    /// What it wears in a `look`, and whether its edges are drawn too.
    #[must_use]
    pub fn dressed(&self, look: Look) -> (Arc<Coat>, bool) {
        static SHAPE: LazyLock<Arc<Coat>> = LazyLock::new(|| Arc::new(Coat::shape()));
        let own = || Arc::clone(&self.own);
        match look {
            look if !look.is_for(&self.model) => (own(), false),
            Look::Own => (own(), false),
            Look::Edges => (own(), true),
            Look::Shape => (Arc::clone(&SHAPE), false),
            Look::Parts => {
                let parts = self
                    .parts
                    .get_or_init(|| Coat::parts(&self.model).map_or_else(|_| own(), Arc::new));
                (Arc::clone(parts), false)
            }
        }
    }

    /// The field for the look, with those that make a difference.
    pub fn look_field<F>(&self, look: Look, change: impl Fn(Look) -> F + 'static) -> Block
    where
        F: Future<Output = Done> + 'static,
    {
        let looks: Vec<(Look, String)> = Look::ALL
            .into_iter()
            .filter(|look| look.is_for(&self.model))
            .map(|look| (look, look.label()))
            .collect();
        let now = if look.is_for(&self.model) { look } else { Look::Own };
        let field = (looks.len() > 1).then(|| ui::choices(say!("Show"), &now, looks).on_change(change));
        field.into()
    }

    /// What isn't there of it, or can't be shown.
    #[must_use]
    pub fn notes(&self) -> Block {
        let about = &self.model.about;
        let mut notes = Vec::new();
        if about.broken > 0 {
            notes.push(ui::note_in(
                say!("{n} broken triangles are left out", n = about.broken),
                "warn",
            ));
        }
        notes.extend(about.notes.iter().map(ui::note));
        notes.into()
    }
}

/// Opens a file on a thread of its own.
pub async fn opened(item: &Item, says: &Says) -> Done<Opened> {
    let item = item.clone();
    apart(says, move |home| {
        Opened::of(&item, home, &|done, of| home.says(done, of))
    })
    .await
}

/// Which of several files is looked at, and what is seen of it.
pub struct Sight {
    stay: Stay,
    looked: RefCell<Item>,
    shown: RefCell<Option<Rc<Opened>>>,
    /// Why nothing can be seen of it.
    trouble: RefCell<Option<String>>,
    /// Whether it is still read.
    is_busy: Cell<bool>,
}

/// So many choices a field can have.
const MOST_CHOICES: usize = 1_000;

impl Sight {
    /// One that begins with the `first` file of a page, which is still to be read.
    #[must_use]
    pub fn of(stay: &Stay, first: Item) -> Rc<Self> {
        Rc::new(Self {
            stay: stay.clone(),
            looked: RefCell::new(first),
            shown: RefCell::default(),
            trouble: RefCell::default(),
            is_busy: Cell::new(true),
        })
    }

    /// The model that is seen.
    #[must_use]
    pub fn shown(&self) -> Option<Rc<Opened>> {
        self.shown.borrow().clone()
    }

    /// Whether nothing can be seen of the file.
    #[must_use]
    pub fn has_trouble(&self) -> bool {
        self.trouble.borrow().is_some()
    }

    /// Whether it is still read.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.is_busy.get()
    }

    /// The file that is looked at.
    #[must_use]
    pub fn looked(&self) -> Item {
        self.looked.borrow().clone()
    }

    /// Lets the model go, which would take its room in memory while others are read.
    pub fn clear(&self) {
        self.shown.take();
    }

    /// Looks at another `item`. The last model goes before the next one comes, as both may be large.
    pub async fn look_at(&self, item: Item) -> Done {
        *self.looked.borrow_mut() = item.clone();
        self.shown.take();
        self.trouble.take();
        self.is_busy.set(true);
        let read = async {
            self.stay.renew()?;
            opened(&item, &says(&self.stay, &item.name)).await
        };
        let read = read.await;
        self.is_busy.set(false);
        match read {
            Ok(shown) => *self.shown.borrow_mut() = Some(Rc::new(shown)),
            Err(fault) if fault.is_for_person() => *self.trouble.borrow_mut() = Some(fault.to_string()),
            Err(fault) => return Err(fault),
        }
        Ok(())
    }

    /// The field for the file that is looked at, and what stands there when nothing can be seen of it.
    #[must_use]
    pub fn field(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let files: Vec<(String, String)> = self
            .stay
            .items
            .iter()
            .take(MOST_CHOICES)
            .map(|item| (item.path.clone(), item.name.clone()))
            .collect();
        let looked = self.looked();
        let choice = (files.len() > 1).then(|| {
            ui::choice(say!("Model"), &looked.path, files).on_text(does!(
                [me] | path | {
                    let item = me.stay.items.iter().find(|item| item.path == path).cloned();
                    me.look_at(item.unwrap_or_else(|| me.looked())).await
                }
            ))
        });
        let trouble = self.trouble.borrow().clone();
        // The person has stopped it while it was read.
        let is_stopped = self.shown.borrow().is_none() && trouble.is_none() && !self.is_busy();
        let again = is_stopped.then(|| ui::button(say!("Show it"), does!([me] || { me.look_at(me.looked()).await })));
        vec![
            choice.into(),
            trouble.map(|trouble| ui::note_in(trouble, "bad")).into(),
            again.into(),
        ]
        .into()
    }
}
