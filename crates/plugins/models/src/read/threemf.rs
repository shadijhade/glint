//! 3MF: a ZIP with models in it, whose objects are made of others and stand on a plate.

use super::Source;
use super::text::decoded;
use super::threemf_looks::{Group, Id, PackedPicture, color_from, whole};
use super::threemf_part::{self, ModelObject, ModelPart, Use};
use super::threemf_slicers::{self, Slicer, SlicerPart};
use super::xml::Xml;
use super::zip::{Zip, key_of};
use crate::memory::{MOST_OBJECTS, filled, too_large};
use crate::model::builder::{Builder, nothing};
use crate::model::matrix::{AS_IT_IS, Matrix, both, is_mirrored, moved};
use crate::model::points::NOWHERE;
use crate::model::{About, Beyond, Material, Model, Shade, Texture, Up, place_of, plain, small};
use crate::pause::EVERY;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// Reads a 3MF with all models that the one on the plate is made of.
pub fn read(source: &Source<'_>) -> Done<Model> {
    let zip = Zip::open(source)?;
    let slicer = threemf_slicers::read(&zip)?;
    Reader::of(source, &zip, &slicer).read()
}

/// The picture that the program which wrote a 3MF has put into it, if any.
pub fn picture_in(source: &Source<'_>) -> Done<Option<Vec<u8>>> {
    let zip = Zip::open(source)?;
    let path = path_of("thumbnail", &zip)?.unwrap_or_default();
    zip.entry(&key_of(&path))
        .map(|picture| zip.unpacked(picture))
        .transpose()
}

/// The path of what the package names first as its "3dmodel", or as its "thumbnail".
fn path_of(kind: &str, zip: &Zip<'_>) -> Done<Option<String>> {
    let Some(links) = zip.entry("_rels/.rels") else {
        return Ok(None);
    };
    let (mut xml, mut found) = (Xml::default(), None);
    let is_one = |path: &str| path.strip_suffix(kind).is_some_and(|rest| rest.ends_with('/'));
    zip.each_part(links, None, |part| {
        xml.go_on(part, |tags| {
            if found.is_none() && tags.text("Type").is_some_and(|kind| is_one(&kind)) {
                found = Some(tags.text("Target"));
            }
            Ok(())
        })
    })?;
    Ok(found.flatten())
}

/// Triangles of an object, and how they are to be added.
struct Piece<'a> {
    object: &'a ModelObject,
    part: &'a ModelPart,
    matrix: Matrix,
    name: &'a str,
    filament: f64,
    /// Which of the triangles that the object has.
    triangles: Range<usize>,
}

/// An object whose parts are added, and which of them comes next.
struct Above {
    part: Rc<ModelPart>,
    id: Id,
    next: usize,
    matrix: Matrix,
}

impl Above {
    fn object(&self) -> Option<&ModelObject> {
        self.part.objects.get(&self.id)
    }

    /// The object that is used next, and where that is from.
    fn next(&mut self) -> Option<Use> {
        let used = self.object()?.parts.get(self.next)?.clone();
        self.next += 1;
        Some(used)
    }
}

struct Reader<'a> {
    source: &'a Source<'a>,
    zip: &'a Zip<'a>,
    slicer: &'a Slicer,
    parts: HashMap<String, Rc<ModelPart>>,
    /// The materials with a picture on them, by its file and how it goes on beyond its edges.
    covered: HashMap<(u64, [Beyond; 2]), Arc<Material>>,
    builder: Builder,
    filaments: Vec<Arc<Material>>,
    /// How many objects are added, each as often as it is used. With few lines, a file can ask for billions.
    uses: usize,
    triangles: usize,
}

impl<'a> Reader<'a> {
    fn of(source: &'a Source<'a>, zip: &'a Zip<'a>, slicer: &'a Slicer) -> Self {
        let filaments = slicer.filaments.iter().enumerate().map(|(number, text)| {
            Arc::new(Material {
                name: say!("Filament {n}", n = number + 1),
                ..Material::of(Shade::Of(color_from(text).0))
            })
        });
        Self {
            source,
            zip,
            slicer,
            parts: HashMap::new(),
            covered: HashMap::new(),
            builder: Builder::default(),
            filaments: filaments.collect(),
            uses: 0,
            triangles: 0,
        }
    }

    fn read(mut self) -> Done<Model> {
        let path = path_of("3dmodel", self.zip)?;
        let main = self.part(path.as_deref().unwrap_or("3D/3dmodel.model"))?;
        let plate = if main.plate.is_empty() {
            unused_in(&main)
        } else {
            main.plate.clone()
        };
        for used in &plate {
            let sliced = self.slicer.objects.get(&Id::of(used.id));
            self.add(used, &main, sliced.map_or(&[], Vec::as_slice))?;
        }
        let said = |name: &str| main.about.get(name).cloned();
        self.builder.finish(About {
            unit: Some(main.unit),
            up: Some(Up::Z),
            made_with: said("Application"),
            title: said("Title"),
            author: said("Designer"),
            ..About::default()
        })
    }

    /// The .model at a `path` of the package.
    fn part(&mut self, path: &str) -> Done<Rc<ModelPart>> {
        let key = key_of(path);
        if let Some(part) = self.parts.get(&key) {
            return Ok(Rc::clone(part));
        }
        let entry = self.zip.entry(&key).ok_or_else(nothing)?;
        let mut part = threemf_part::read(self.zip, entry, self.source.pause)?;
        let (pictures, groups) = (&part.looks.pictures, &mut part.looks.groups);
        for group in groups.values_mut() {
            let Some(packed) = group.picture.and_then(|picture| pictures.get(&picture)) else {
                continue;
            };
            group.materials.extend(self.covered_with(packed)?);
        }
        let part = Rc::new(part);
        self.parts.insert(key, Rc::clone(&part));
        Ok(part)
    }

    /// The material with a picture on it, or nothing when that isn't there. Many groups can have the same one.
    fn covered_with(&mut self, packed: &PackedPicture) -> Done<Option<Arc<Material>>> {
        let Some(file) = self.zip.entry(&key_of(&packed.path)) else {
            return Ok(None);
        };
        let used = (file.at, packed.beyond);
        if let Some(known) = self.covered.get(&used) {
            return Ok(Some(Arc::clone(known)));
        }
        let name = decoded(&file.name);
        let material = Arc::new(Material {
            picture: Some(Arc::new(Texture {
                name: name.rsplit('/').next().unwrap_or(&name).to_owned(),
                beside: None,
                bytes: self.zip.unpacked(file)?.into(),
                beyond: packed.beyond,
            })),
            ..Material::of(Shade::White)
        });
        self.covered.insert(used, Arc::clone(&material));
        Ok(Some(material))
    }

    /// Adds an object of the plate with all that is in it. `sliced` is what a slicer says of the parts that it has.
    fn add(&mut self, used: &Use, from: &Rc<ModelPart>, sliced: &[SlicerPart]) -> Done {
        // The objects that the one which is added now is in. One that is in itself would have no end.
        let mut above: Vec<Above> = Vec::new();
        let mut names: HashSet<usize> = HashSet::new();
        let mut next = self.add_one(used, from, AS_IT_IS, sliced, &names)?;
        loop {
            if let Some(one) = next.take() {
                names.extend(one.object().map(address_of));
                above.push(one);
            }
            let is_inner = above
                .last_mut()
                .map(|last| (last.next(), Rc::clone(&last.part), last.matrix));
            match is_inner {
                Some((Some(used), part, around)) => next = self.add_one(&used, &part, around, sliced, &names)?,
                Some((None, ..)) => {
                    let last = above.pop();
                    if let Some(object) = last.as_ref().and_then(Above::object) {
                        names.remove(&address_of(object));
                    }
                }
                None => return Ok(()),
            }
        }
    }

    /// Adds the triangles of an object, if it has any. What is in it comes next.
    fn add_one(
        &mut self,
        used: &Use,
        from: &Rc<ModelPart>,
        around: Matrix,
        sliced: &[SlicerPart],
        above: &HashSet<usize>,
    ) -> Done<Option<Above>> {
        let part = match &used.path {
            Some(path) => self.part(path)?,
            None => Rc::clone(from),
        };
        let id = Id::of(used.id);
        let Some(object) = part
            .objects
            .get(&id)
            .filter(|object| !above.contains(&address_of(object)))
        else {
            return Ok(None);
        };
        self.uses += 1;
        if self.uses > MOST_OBJECTS {
            return Err(too_large());
        }
        let matrix = both(&used.matrix, &around);
        let is_inner = !above.is_empty();
        let own = sliced
            .iter()
            .find(|part| is_inner && Id::of(part.id) == id && !part.id.is_nan());
        if own.is_some_and(|own| !own.is_printed) {
            return Ok(None);
        }
        let count = object.triangles.len();
        let ranges = || sliced.iter().filter(|part| !is_inner && part.to <= nearest_f64(count));
        let piece = |name, filament, triangles| Piece {
            object,
            part: &part,
            matrix,
            name,
            filament,
            triangles,
        };
        if ranges().next().is_none() {
            let name = own
                .map(|own| &*own.name)
                .filter(|name| !name.is_empty())
                .unwrap_or(&object.name);
            self.add_piece(&piece(name, own.map_or(0.0, |own| own.filament), 0..count))?;
        }
        for range in ranges().filter(|part| part.is_printed) {
            // Broken files have numbers here that are none.
            let triangles = match (whole(range.from), whole(range.to)) {
                (u32::MAX, _) | (_, u32::MAX) => 0..0,
                (from, to) => from as usize..to as usize,
            };
            self.add_piece(&piece(&range.name, range.filament, triangles))?;
        }
        Ok(Some(Above {
            id,
            next: 0,
            matrix,
            part: Rc::clone(&part),
        }))
    }

    fn add_piece(&mut self, piece: &Piece<'_>) -> Done {
        let Piece {
            object, part, matrix, ..
        } = piece;
        self.builder.begin_part(piece.name);
        self.builder.points.begin_part();
        let mut numbers = filled(object.points.len(), NOWHERE)?;
        // Two corners change their places where the matrix swaps left and right.
        let order = if is_mirrored(matrix) { [0, 2, 1] } else { [0, 1, 2] };
        let filament = |number: f64| self.filaments.get(saturating_usize(number)).filter(|_| number >= 0.0);
        let colored = filament(piece.filament - 1.0).filter(|_| piece.filament.fract() <= 0.0);
        let colored = colored.cloned().unwrap_or_else(plain);
        for triangle in piece.triangles.clone() {
            let triangle = object.triangles.start + triangle;
            self.triangles += 1;
            // All of it is read by now, and put together in a moment.
            if self.triangles.is_multiple_of(EVERY) {
                (self.source.pause)(1.0, 1.0)?;
            }
            let (group, looks) = look_of(part, triangle);
            let painted = part.filaments.get(triangle).copied().unwrap_or(0);
            let painted = painted
                .checked_sub(1)
                .and_then(|number| self.filaments.get(number as usize));
            let own = group.filter(|group| group.colors.is_empty()).and_then(|group| {
                let number = if group.uvs.is_empty() { looks[0] as usize } else { 0 };
                group.materials.get(number)
            });
            self.builder.use_material(painted.or(own).unwrap_or(&colored));
            let mut corners = [NOWHERE; 3];
            for (corner, at) in corners.iter_mut().zip(order) {
                let point = part.triangles.get(triangle * 3 + at).copied().unwrap_or(NOWHERE);
                let Some(number) = numbers.get_mut(point as usize) else {
                    continue;
                };
                if *number == NOWHERE {
                    let place = place_of(&part.points, small(object.points.start) + point);
                    *number = self.builder.point(moved(place, matrix))?;
                }
                *corner = *number;
            }
            let is_added = self.builder.add(corners)?;
            if let Some(group) = group.filter(|_| is_added && painted.is_none()) {
                self.dress(group, order.map(|at| looks[at] as usize))?;
            }
        }
        Ok(())
    }

    /// Gives the corners of the last triangle their colors or their places on the picture.
    fn dress(&mut self, group: &Group, looks: [usize; 3]) -> Done {
        if !group.colors.is_empty() {
            let color = |look: usize| group.colors.get(look).copied().unwrap_or(0);
            self.builder.color(looks.map(color))?;
        }
        if group.uvs.is_empty() {
            return Ok(());
        }
        for (corner, look) in looks.into_iter().enumerate() {
            let [across, up] = group.uvs.get(look).copied().unwrap_or([f64::NAN; 2]);
            self.builder.uv(corner, [across, 1.0 - up])?;
        }
        Ok(())
    }
}

/// Where an object is in the memory. No two are at the same place.
fn address_of(object: &ModelObject) -> usize {
    std::ptr::from_ref(object).addr()
}

/// The group of looks that a triangle has, and which of them its corners have.
fn look_of(part: &ModelPart, triangle: usize) -> (Option<&Group>, [u32; 3]) {
    let [number, corners @ ..] = part.looks_of.get(triangle).copied().unwrap_or_default();
    let group_of = |id: &Id| part.looks.groups.get(id);
    let group = group_of(&Id::of(f64::from(number)));
    match group.and_then(|group| group.upper.as_ref()) {
        None => (group, corners),
        Some((upper, numbers)) => {
            let own = |corner: u32| numbers.get(corner as usize).copied().unwrap_or(0);
            (group_of(upper), corners.map(own))
        }
    }
}

/// The objects that no other one has in it, for a model that puts nothing on the plate.
fn unused_in(part: &ModelPart) -> Vec<Use> {
    let inner = part.objects.iter().flat_map(|(_, object)| &object.parts);
    let used: HashSet<Id> = inner.map(|used| Id::of(used.id)).collect();
    let own = part.objects.iter().filter(|(id, _)| !used.contains(id));
    own.map(|(id, _)| Use {
        id: id.number(),
        path: None,
        matrix: AS_IT_IS,
    })
    .collect()
}
