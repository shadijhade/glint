//! Which triangles lie next to each other. An edge of a triangle begins at one of its corners and goes to the next one, so it
//! has the number of that corner.

use super::mesh::Mesh;
use crate::memory::filled;
use crate::model::normals::Around;
use crate::model::sorted::sorted_by;
use glint_plugin::fault::Done;
use std::collections::HashSet;
use std::sync::Arc;

/// The corner that comes after this one in its triangle.
#[must_use]
pub const fn next_of(corner: usize) -> usize {
    if corner % 3 == 2 { corner - 2 } else { corner + 1 }
}

/// The corner that comes before this one in its triangle.
#[must_use]
pub const fn before(corner: usize) -> usize {
    next_of(next_of(corner))
}

/// For each edge the next one between the same two points, around in a ring. An edge that no other triangle has leads to
/// itself, and one that two triangles share to the other and back. A closed surface has only such ones.
#[derive(Debug, Clone)]
pub struct Rings(pub Vec<u32>);

impl Rings {
    /// Those of the edges of `triangles` between so many `points`.
    pub fn of(triangles: &[u32], points: usize) -> Done<Self> {
        let count = triangles.len();
        let (mut lows, mut highs) = (filled(count, 0_u32)?, filled(count, 0_u32)?);
        for edge in 0..count {
            let (from, to) = (triangles[edge], triangles[next_of(edge)]);
            lows[edge] = from.min(to);
            highs[edge] = from.max(to);
        }
        let order = sorted_by(&lows, Some(&sorted_by(&highs, None, points)?), points)?;
        let mut rings = filled(count, 0_u32)?;
        let same = |one: u32, other: u32| {
            let (one, other) = (one as usize, other as usize);
            lows[one] == lows[other] && highs[one] == highs[other]
        };
        for ring in order.chunk_by(|one, other| same(*one, *other)) {
            for (at, edge) in ring.iter().enumerate() {
                rings[*edge as usize] = ring[(at + 1) % ring.len()];
            }
        }
        Ok(Self(rings))
    }

    /// The edge that comes after this one in its ring.
    #[must_use]
    pub fn after(&self, edge: usize) -> usize {
        self.0[edge] as usize
    }

    /// The other edges between the same two points.
    pub fn others(&self, edge: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(self.after(edge)), |other| Some(self.after(*other)))
            .take_while(move |other| *other != edge)
    }

    /// Whether only one triangle has this edge.
    #[must_use]
    pub fn is_open(&self, edge: usize) -> bool {
        self.after(edge) == edge
    }

    /// Whether two triangles share this edge, as it has to be.
    #[must_use]
    pub fn is_shared(&self, edge: usize) -> bool {
        !self.is_open(edge) && !self.is_crowded(edge)
    }

    /// Whether more than two triangles share this edge.
    #[must_use]
    pub fn is_crowded(&self, edge: usize) -> bool {
        self.after(self.after(edge)) != edge
    }

    /// How many edges there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The edges of a mesh by their two points, for one who puts new ones into it.
pub struct Edges {
    triangles: Arc<Vec<u32>>,
    around: Around,
    /// The new ones, each with the lower of its points first.
    added: HashSet<[u32; 2]>,
}

impl Edges {
    /// Those of a `mesh`.
    pub fn of(mesh: &Mesh) -> Done<Self> {
        Ok(Self {
            triangles: Arc::clone(&mesh.triangles),
            around: Around::each(mesh.points(), &mesh.triangles)?,
            added: HashSet::new(),
        })
    }

    /// The edges that the mesh has between two points, whichever way they go.
    pub fn between(&self, one: u32, other: u32) -> impl Iterator<Item = usize> {
        let (of_one, of_other) = (self.around.of(one as usize), self.around.of(other as usize));
        // The middle of a disc has thousands of triangles around it, and a point at its rim only a few.
        let (near, far) = if of_one.len() <= of_other.len() {
            (of_one, other)
        } else {
            (of_other, one)
        };
        near.iter().filter_map(move |corner| {
            let corner = *corner as usize;
            [(corner, next_of(corner)), (before(corner), before(corner))]
                .into_iter()
                .find(|(_, end)| self.triangles[*end] == far)
                .map(|(edge, _)| edge)
        })
    }

    /// Whether somebody has put a new edge between two points.
    #[must_use]
    pub fn is_new(&self, one: u32, other: u32) -> bool {
        self.added.contains(&[one.min(other), one.max(other)])
    }

    /// Says that there is a new edge between two points.
    pub fn add(&mut self, one: u32, other: u32) {
        self.added.insert([one.min(other), one.max(other)]);
    }
}
