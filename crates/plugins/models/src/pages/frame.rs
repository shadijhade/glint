//! What the numbers in a file mean, as far as the file says it, and else what the person says or what is usual.

use crate::model::placed::Frame;
use crate::model::{About, Up};
use glint_plugin::fault::Done;
use glint_plugin::page::{Field, ui};
use glint_plugin::{say, store};
use serde_json::{Map, Value as Json};
use std::fmt;
use std::future::Future;

/// Which way is up in files that don't say it, by their type, as the person has said it last.
#[derive(Debug, Clone, Default)]
pub struct Ups(Map<String, Json>);

const KEY: &str = "up";

/// Programs that write an OBJ with its y up, unless somebody has set them otherwise. Their STL has its z up.
const Y_UP: [&str; 10] = [
    "blender",
    "3ds max",
    "maya",
    "cinema 4d",
    "zbrush",
    "sketchup",
    "rhino",
    "houdini",
    "poser",
    "daz",
];

impl fmt::Display for Up {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Y => "y",
            Self::Z => "z",
        })
    }
}

impl Up {
    /// The one that is called so.
    #[must_use]
    pub fn called(name: &str) -> Option<Self> {
        match name {
            "y" => Some(Self::Y),
            "z" => Some(Self::Z),
            _ => None,
        }
    }
}

impl Ups {
    /// What the person has said so far.
    pub async fn kept() -> Done<Self> {
        Ok(Self(match store::get(KEY).await? {
            Json::Object(ups) => ups,
            _ => Map::new(),
        }))
    }

    /// Keeps that this is `up` in files of this `kind`. The thumbnails go by it too.
    pub async fn keep(&self) -> Done {
        store::set(KEY, &Json::Object(self.0.clone())).await?;
        store::renew_thumbnails().await
    }

    /// The same, but this is `up` in files of this `kind`.
    #[must_use]
    pub fn with(&self, kind: &str, up: Up) -> Self {
        let mut ups = self.0.clone();
        ups.insert(kind.to_owned(), up.to_string().into());
        Self(ups)
    }
}

/// Whether a file leaves it to the person how a model stands and how large it is.
#[must_use]
pub const fn is_silent(about: &About) -> bool {
    about.up.is_none()
}

/// The frame of a model from a file of this `kind`, which says this `about` itself. One that doesn't say its unit has the
/// `unit` given here.
#[must_use]
pub fn frame_of(about: &About, kind: &str, ups: &Ups, unit: f64) -> Frame {
    let program = about.made_with.as_deref().unwrap_or_default().to_lowercase();
    let is_y_up = kind == "obj" && Y_UP.iter().any(|name| program.contains(name));
    let said = || ups.0.get(kind).and_then(Json::as_str).and_then(Up::called);
    Frame {
        unit: about.unit.unwrap_or(unit),
        up: about.up.or_else(said).unwrap_or(if is_y_up { Up::Y } else { Up::Z }),
    }
}

/// The field for what is `up`.
pub fn up_field<F>(label: String, up: Up, change: impl Fn(Up) -> F + 'static) -> Field
where
    F: Future<Output = Done> + 'static,
{
    let ways = [(Up::Z, "Z".to_owned()), (Up::Y, "Y".to_owned())];
    ui::choices(label, &up, ways).on_change(change)
}

/// The field for a unit, which is how many millimeters that has.
pub fn unit_field<F>(label: String, unit: f64, change: impl Fn(f64) -> F + 'static) -> Field
where
    F: Future<Output = Done> + 'static,
{
    let units = [
        (1.0, say!("mm")),
        (10.0, say!("cm")),
        (1_000.0, say!("m")),
        (25.4, say!("in")),
    ];
    ui::choices(label, &unit, units).on_change(change)
}
