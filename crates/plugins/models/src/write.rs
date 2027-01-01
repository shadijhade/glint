//! The formats that models are written in, and what each has room for.

pub mod colors;
pub mod files;
pub mod glb;
pub mod glb_looks;
pub mod glb_rows;
pub mod obj;
pub mod pictures;
pub mod ply;
pub mod stl;
pub mod text;
pub mod threemf;
pub mod threemf_looks;
pub mod zip;

use crate::model::placed::{Frame, placed};
use crate::model::{Model, Part, Up};
use crate::pause::Pause;
use colors::{is_plain, multiplied, tidied};
use files::{Names, free_name};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes, WritingAhead};
use glint_plugin::say;
use glint_plugin::threads::Home;
use pictures::Pictures;

/// A format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// STL.
    Stl,
    /// OBJ, with an MTL beside it.
    Obj,
    /// 3MF.
    ThreeMf,
    /// GLB.
    Glb,
    /// PLY.
    Ply,
}

/// All of them.
pub const FORMATS: [Format; 5] = [Format::Stl, Format::Obj, Format::ThreeMf, Format::Glb, Format::Ply];

/// What a format has room for.
#[derive(Debug, Clone, Copy)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one thing that a format has or not"
)]
pub struct Room {
    /// What its coordinates always mean. The other formats don't say it.
    pub frame: Option<Frame>,
    /// Whether it has colors.
    pub has_colors: bool,
    /// Whether it can have several pictures. PLY has room for one, if that is on all of the model.
    pub has_pictures: bool,
    /// Whether a color can lie over a picture.
    pub has_tints: bool,
    /// How many parts it can have.
    pub most_parts: usize,
    /// Whether points can be in it without triangles.
    pub has_clouds: bool,
}

/// Room for everything.
const ALL: Room = Room {
    frame: None,
    has_colors: true,
    has_pictures: true,
    has_tints: true,
    most_parts: usize::MAX,
    has_clouds: true,
};

impl Format {
    /// What the names of its files end in.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::Obj => "obj",
            Self::ThreeMf => "3mf",
            Self::Glb => "glb",
            Self::Ply => "ply",
        }
    }

    /// The one whose files end in `kind`.
    #[must_use]
    pub fn by(kind: &str) -> Option<Self> {
        FORMATS.into_iter().find(|format| format.kind() == kind)
    }

    /// What it has room for.
    #[must_use]
    pub const fn room(self) -> Room {
        match self {
            Self::Stl => Room {
                has_colors: false,
                has_pictures: false,
                has_tints: false,
                most_parts: 1,
                has_clouds: false,
                ..ALL
            },
            Self::Obj => ALL,
            Self::ThreeMf => Room {
                frame: Some(Frame { unit: 1.0, up: Up::Z }),
                has_tints: false,
                has_clouds: false,
                ..ALL
            },
            Self::Glb => Room {
                frame: Some(Frame {
                    unit: 1_000.0,
                    up: Up::Y,
                }),
                // Each takes a kilobyte of memory, here and in the programs that open it.
                most_parts: 50_000,
                ..ALL
            },
            Self::Ply => Room {
                has_pictures: false,
                has_tints: false,
                most_parts: 1,
                ..ALL
            },
        }
    }

    /// Why a model can't be written in it, or nothing when it can.
    #[must_use]
    pub fn why_not(self, model: &Model) -> Option<String> {
        (model.is_cloud() && !self.room().has_clouds).then(|| {
            say!(
                "It has only points, and {format} has only room for surfaces",
                format = self.kind().to_uppercase()
            )
        })
    }
}

/// Where the bytes of a new file go.
pub trait Sink {
    /// Adds some of them.
    fn add(&mut self, bytes: &[u8]) -> Done;
}

impl Sink for WritingAhead {
    fn add(&mut self, bytes: &[u8]) -> Done {
        Self::add(self, bytes)
    }
}

impl Sink for Vec<u8> {
    fn add(&mut self, bytes: &[u8]) -> Done {
        crate::memory::extend(self, bytes)
    }
}

/// How a model is written.
#[derive(Debug, Clone, Copy)]
pub struct Wanted {
    /// In which format.
    pub format: Format,
    /// What its coordinates mean now.
    pub from: Frame,
    /// What they mean then.
    pub to: Frame,
}

/// Writes a model beside `item`, as `stem` with the format's type.
pub fn write_model(
    model: &Model,
    wanted: &Wanted,
    item: &Item,
    stem: &str,
    home: &Home,
    pause: Pause<'_>,
) -> Done<Item> {
    let format = wanted.format;
    if let Some(trouble) = format.why_not(model) {
        return Err(Fault::said(trouble));
    }
    let mut whole = model.clone();
    if model.parts.len() > format.room().most_parts {
        whole.parts = vec![Part {
            name: String::new(),
            from: 0,
            to: model.count(),
        }];
    }
    let model = tidied(&placed(&whole, wanted.from, wanted.to)?)?;
    drop(whole);
    let begin = |name: &str| Done::Ok(home.write(&item.beside(name)?, Writes::default()));
    let in_one = |make: &dyn Fn(&mut WritingAhead) -> Done| {
        let mut file = begin(&format!("{stem}.{}", format.kind()))?;
        make(&mut file)?;
        file.finish()
    };
    match format {
        Format::Stl => in_one(&|file| stl::write(&model, file, pause)),
        Format::ThreeMf => {
            let pictures = Pictures::of(&model.materials, home)?;
            in_one(&|file| threemf::write(&model, &pictures, file, pause))
        }
        Format::Glb => {
            let pictures = Pictures::of(&model.materials, home)?;
            in_one(&|file| glb::write(&model, &pictures, file, pause))
        }
        Format::Obj => write_obj(&model, item, stem, home, pause),
        Format::Ply => write_ply(&model, item, stem, home, pause),
    }
}

fn write_ply(model: &Model, item: &Item, stem: &str, home: &Home, pause: Pause<'_>) -> Done<Item> {
    // There is room for one picture, if that is on all of the model.
    let pictures = if model.materials.len() == 1 {
        Pictures::of(&model.materials, home)?
    } else {
        Pictures::default()
    };
    let stem = free_name(item, stem, &["ply"], home)?;
    let names = Names::of(&pictures, item, &stem, home)?;
    let mut file = home.write(&item.beside(&format!("{stem}.ply"))?, Writes::default());
    ply::write(model, names.first(), &mut file, pause)?;
    let file = file.finish()?;
    names.write(&pictures, item, home)?;
    Ok(file)
}

fn write_obj(model: &Model, item: &Item, stem: &str, home: &Home, pause: Pause<'_>) -> Done<Item> {
    let pictures = Pictures::of(&model.materials, home)?;
    let has_library = !is_plain(model);
    let types: &[&str] = if has_library { &["obj", "mtl"] } else { &["obj"] };
    let name = free_name(item, stem, types, home)?;
    let names = Names::of(&pictures, item, &name, home)?;
    let colored = multiplied(model, true)?;
    let materials = obj::named_materials(&colored.materials, &names);
    let library = has_library.then(|| format!("{name}.mtl"));
    let begin = |name: &str| Done::Ok(home.write(&item.beside(name)?, Writes::default()));
    let mut file = begin(&format!("{name}.obj"))?;
    obj::write(&colored, &materials, library.as_deref(), &mut file, pause)?;
    let file = file.finish()?;
    if let Some(library) = library {
        let mut beside = begin(&library)?;
        beside.add(obj::mtl_of(&colored, &materials).as_bytes())?;
        beside.finish()?;
    }
    names.write(&pictures, item, home)?;
    Ok(file)
}
