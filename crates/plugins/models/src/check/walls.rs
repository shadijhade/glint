//! Takes out pieces of a surface that are too much: walls inside of a model, and flaps that hang on it.

use super::area::surfaces_of;
use super::edges::Rings;
use super::mesh::Mesh;
use super::shells::{Groups, Linked, pieces_of, shells_of};
use crate::memory::{filled, push};
use crate::model::small;
use crate::model::sorted::{begins_of, sorted_by};
use glint_plugin::fault::Done;

/// A flap that is more than so much of what it hangs on may be there on purpose.
const FLAP: f64 = 0.1;

/// A piece is too much when it is no closed surface by itself, and an even number of others is left at each of its edges
/// without it. Where several are, as when a side is there twice, the smallest goes: a wall is smaller than the rest.
pub fn without_walls(mesh: &Mesh, rings: &Rings) -> Done<Option<Mesh>> {
    if !(0..rings.len()).any(|edge| rings.is_crowded(edge)) {
        return Ok(None);
    }
    let pieces = pieces_of(&mesh.triangles, rings, &Linked::default())?.groups;
    let shells = shells_of(rings)?;
    let (surfaces, all) = (surfaces_of(mesh, &pieces)?, surfaces_of(mesh, &shells)?);
    let mut shell_at = filled(pieces.count, 0_u32)?;
    for (piece, shell) in pieces.of.iter().zip(&shells.of) {
        shell_at[*piece as usize] = *shell;
    }
    let rims = Rims::of(rings, &pieces)?;
    let mut is_out = filled(pieces.count, false)?;
    let mut by_surface: Vec<usize> = (0..pieces.count).collect();
    by_surface.sort_by(|one, other| surfaces[*one].total_cmp(&surfaces[*other]));
    for piece in by_surface {
        let stand = Stand::of(rings, &pieces, &is_out, piece, rims.of_piece(piece));
        let most = all[shell_at[piece] as usize] * FLAP;
        is_out[piece] = stand.is_too_much && (!stand.is_flap || surfaces[piece] < most);
    }
    let out: Vec<bool> = pieces.of.iter().map(|piece| is_out[*piece as usize]).collect();
    mesh.without(&out)
}

/// The edges of pieces that aren't shared by two triangles.
struct Rims {
    /// Those of one piece after another, and where each begins.
    edges: Vec<u32>,
    begins: Vec<u32>,
}

impl Rims {
    fn of(rings: &Rings, pieces: &Groups) -> Done<Self> {
        let (mut edges, mut owners) = (Vec::new(), Vec::new());
        for edge in (0..rings.len()).filter(|edge| !rings.is_shared(*edge)) {
            push(&mut edges, small(edge))?;
            push(&mut owners, pieces.of[edge / 3])?;
        }
        let mut sorted = sorted_by(&owners, None, pieces.count)?;
        for edge in &mut sorted {
            *edge = edges[*edge as usize];
        }
        Ok(Self {
            edges: sorted,
            begins: begins_of(&owners, pieces.count)?,
        })
    }

    fn of_piece(&self, piece: usize) -> &[u32] {
        &self.edges[self.begins[piece] as usize..self.begins[piece + 1] as usize]
    }
}

/// How a piece stands to those that are still there.
struct Stand {
    is_too_much: bool,
    is_flap: bool,
}

impl Stand {
    /// By the edges in the `rim` of the piece.
    fn of(rings: &Rings, pieces: &Groups, is_out: &[bool], piece: usize, rim: &[u32]) -> Self {
        let (mut is_closed, mut is_flap, mut hangs, mut is_even) = (true, false, false, true);
        for edge in rim {
            let (mut own, mut others) = (1, 0);
            for other in rings.others(*edge as usize) {
                let owner = pieces.of[other / 3] as usize;
                if owner == piece {
                    own += 1;
                } else if !is_out[owner] {
                    others += 1;
                }
            }
            is_closed &= own % 2 == 0;
            is_even &= others % 2 == 0;
            is_flap |= others == 0 && own % 2 == 1;
            hangs |= others > 0;
        }
        Self {
            is_too_much: !is_closed && is_even && hangs,
            is_flap,
        }
    }
}
