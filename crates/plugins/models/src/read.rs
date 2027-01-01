//! Reads a model, whatever format it has.

pub mod beside;
pub mod glance;
pub mod gltf;
pub mod gltf_cloud;
pub mod gltf_file;
pub mod gltf_looks;
pub mod gltf_nodes;
pub mod kinds;
pub mod made_with;
pub mod mtl;
pub mod obj;
pub mod ply;
pub mod ply_head;
pub mod ply_rows;
pub mod sliced;
pub mod stl;
pub mod text;
pub mod threemf;
pub mod threemf_looks;
pub mod threemf_part;
pub mod threemf_slicers;
pub mod xml;
pub mod zip;

use crate::model::Model;
use crate::pause::Pause;
use glint_num::saturating_u64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::say;
use glint_plugin::threads::Home;

/// A file that is read on a thread of its own, and what that needs for it.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// The file.
    pub item: &'a Item,
    /// Where Glint is asked for what is in it, and for what lies beside it.
    pub home: &'a Home,
    /// Hears how far it is.
    pub pause: Pause<'a>,
    /// Whether nothing is looked for beside it. For all models in a folder that would take too long.
    pub is_alone: bool,
}

impl Source<'_> {
    /// How many bytes the file has.
    #[must_use]
    pub fn size(&self) -> u64 {
        saturating_u64(self.item.size)
    }

    /// So many bytes of the file from `at` on, or as many as there are.
    pub fn bytes(&self, at: u64, length: u64) -> Done<Vec<u8>> {
        self.home.bytes(self.item, at, Some(length))
    }
}

/// What is said of a file that leads beyond its own end, or to something that it doesn't have.
#[must_use]
pub fn broken() -> Fault {
    Fault::said(say!("It is broken and can't be read"))
}

/// The model in a file, by what its name ends in.
pub fn read_model(source: &Source<'_>) -> Done<Model> {
    if source.item.size <= 0.0 {
        return Err(Fault::said(say!("It is empty")));
    }
    match source.item.kind().as_str() {
        "stl" => stl::read(source),
        "obj" => obj::read(source),
        "ply" => ply::read(source),
        "3mf" => threemf::read(source),
        "glb" | "gltf" => gltf::read(source),
        kind => Err(Fault::broken(format!("Nothing reads a {kind}"))),
    }
}
