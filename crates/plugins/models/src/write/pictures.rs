//! The pictures of a model as others can read them: a PNG or a JPEG. All else is made a PNG.

use crate::model::{Material, Texture};
use glint_plugin::fault::Done;
use glint_plugin::picture::Picture;
use glint_plugin::threads::Home;
use std::sync::Arc;

/// A picture that goes into a file.
#[derive(Debug, Clone)]
pub struct Packed {
    /// What it is on a model.
    pub texture: Arc<Texture>,
    /// Its file.
    pub bytes: Arc<[u8]>,
    /// Whether that is a JPEG, and no PNG.
    pub is_jpeg: bool,
}

/// The pictures of a model, each once.
#[derive(Debug, Clone, Default)]
pub struct Pictures(pub Vec<Packed>);

const PNG: &[u8] = &[0x89, 0x50, 0x4e, 0x47];
const JPEG: &[u8] = &[0xff, 0xd8, 0xff];

impl Packed {
    /// What the name of its file ends in.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        if self.is_jpeg { "jpg" } else { "png" }
    }

    /// What it is called where files have media types.
    #[must_use]
    pub const fn media_type(&self) -> &'static str {
        if self.is_jpeg { "image/jpeg" } else { "image/png" }
    }
}

impl Pictures {
    /// Those of all `materials`. One that nobody can read is left out.
    pub fn of(materials: &[Arc<Material>], home: &Home) -> Done<Self> {
        let mut pictures = Self::default();
        let mut known: Vec<&Arc<Texture>> = Vec::new();
        for texture in materials.iter().filter_map(|material| material.picture.as_ref()) {
            if known.iter().any(|one| Arc::ptr_eq(one, texture)) {
                continue;
            }
            known.push(texture);
            let is_jpeg = texture.bytes.starts_with(JPEG);
            let bytes = if is_jpeg || texture.bytes.starts_with(PNG) {
                Ok(Arc::clone(&texture.bytes))
            } else {
                let bytes = Arc::clone(&texture.bytes);
                let read = move || async move { Picture::of_bytes(&*bytes).encode("png", 85.0).await };
                home.does(read).map(Arc::from)
            };
            match bytes {
                Ok(bytes) => pictures.0.push(Packed {
                    texture: Arc::clone(texture),
                    bytes,
                    is_jpeg,
                }),
                Err(fault) if fault.is_for_person() => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(pictures)
    }

    /// Where the picture of a `material` stands among these.
    #[must_use]
    pub fn place_of(&self, material: &Material) -> Option<usize> {
        let texture = material.picture.as_ref()?;
        self.0.iter().position(|one| Arc::ptr_eq(&one.texture, texture))
    }
}
