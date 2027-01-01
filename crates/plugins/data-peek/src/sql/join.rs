//! Joins two sides of FROM. The one that ends first is held in memory, and the other goes by.

use super::conditions::{Condition, Side, ready};
use super::held::{Chains, Heap};
use super::plan::{Answers, Place, Question, later};
use super::syntax::Joins;
use crate::data::piece::{PIECE, Piece, Rows};
use crate::data::values::{Cell, Row};
use glint_plugin::fault::Done;
use std::collections::VecDeque;
use std::rc::Rc;

/// One side of a join: its tables, and what gives its rows. The values of the other side are missing in them.
pub struct JoinSide {
    /// The tables.
    pub places: Vec<Rc<Place>>,
    /// What gives its rows.
    pub rows: Answers,
}

/// After how many pairs of rows the person can stop a join.
const PAIRS: usize = 1 << 14;

/// A side with what finds its rows, if there is an equality, and whether those stay that have none on the other side.
#[derive(Clone)]
struct Joining {
    rows: Answers,
    /// Where its values stand in a row.
    slots: Rc<[usize]>,
    keys: Rc<[Side]>,
    is_kept: bool,
}

/// What gives the rows of two joined sides, of which each has so many values.
#[must_use]
pub fn join(
    how: Joins,
    left: JoinSide,
    right: JoinSide,
    on: &[Condition],
    width: usize,
    question: &Rc<Question>,
) -> Answers {
    let (mut left_keys, mut right_keys, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for condition in on {
        // The two sides of an equality, if one of them is on each side of the join.
        match &condition.sides {
            Some([one, other]) if one.is_within(&left.places) && other.is_within(&right.places) => {
                left_keys.push(one.clone());
                right_keys.push(other.clone());
            }
            Some([one, other]) if other.is_within(&left.places) && one.is_within(&right.places) => {
                left_keys.push(other.clone());
                right_keys.push(one.clone());
            }
            _ => rest.push(condition.clone()),
        }
    }
    // Those with queries that are answered for each row come last.
    rest.sort_by_key(|condition| !condition.is_quick());
    let side = |side: JoinSide, keys: Vec<Side>, is_kept: bool| Joining {
        rows: side.rows,
        slots: side.places.iter().flat_map(|place| place.slots()).collect(),
        keys: keys.into(),
        is_kept,
    };
    let left = side(left, left_keys, matches!(how, Joins::Left | Joins::Full));
    let right = side(right, right_keys, matches!(how, Joins::Right | Joins::Full));
    let question = Rc::clone(question);
    Rc::new(move || {
        let (left, right, rest, question) = (left.clone(), right.clone(), rest.clone(), Rc::clone(&question));
        Ok(later(move || {
            let sides = [Read::new(right)?, Read::new(left)?];
            ready(&rest)?;
            Ok(Box::new(Joined::new(sides, rest, width, question)?))
        }))
    })
}

/// A side while it is read, with the pieces that have come so far. They have only the values of this side.
struct Read {
    side: Joining,
    rows: Rows,
    pieces: VecDeque<Piece>,
    heap: Heap,
}

impl Read {
    fn new(side: Joining) -> Done<Self> {
        Ok(Self {
            rows: (side.rows)()?,
            side,
            pieces: VecDeque::new(),
            heap: Heap::default(),
        })
    }
}

/// Goes through the rows of one side, and finds those of the other.
struct Joined {
    moving: Read,
    still: Read,
    /// What finds the rows of the still side. Without equalities, each of them is found.
    chains: Option<Chains>,
    is_matched: Vec<bool>,
    rest: Vec<Condition>,
    width: usize,
    question: Rc<Question>,
    pairs: usize,
    /// The piece that goes by, and how far it is through.
    piece: Option<(Piece, usize)>,
    /// How many of the still side's rows have been given that have no other, once all else is through.
    spare: Option<usize>,
}

impl super::super::data::piece::Gives for Joined {
    fn next(&mut self) -> Done<Option<Piece>> {
        let mut found = Piece::new(self.width);
        while self.spare.is_none() && found.len() < PIECE {
            let Some((piece, at)) = &mut self.piece else {
                match self.next_piece()? {
                    Some(piece) => self.piece = Some((piece, 0)),
                    None => self.spare = Some(0),
                }
                continue;
            };
            if *at == piece.len() {
                self.piece = None;
                continue;
            }
            let row: Vec<Cell> = piece.row(*at).to_vec();
            *at += 1;
            self.find(row, &mut found)?;
        }
        if let Some(from) = self.spare.filter(|_| found.len() < PIECE) {
            self.add_spare(from, &mut found);
        }
        Ok((!found.is_empty()).then_some(found))
    }
}

impl Joined {
    /// Reads the sides by turns until one has ended, which is held then.
    fn new(sides: [Read; 2], rest: Vec<Condition>, width: usize, question: Rc<Question>) -> Done<Self> {
        let [mut still, mut moving] = sides;
        while let Some(piece) = still.rows.next()? {
            let piece = piece.with_only(&still.side.slots);
            still.pieces.push_back(piece.clone());
            still.heap.add(piece)?;
            std::mem::swap(&mut still, &mut moving);
        }
        still.pieces.clear();
        let has_keys = !still.side.keys.is_empty();
        let chains = if has_keys {
            let Read { side, heap, .. } = &still;
            let mut row = vec![Cell::Nothing; width];
            let keys = Chains::new(heap.len(), side.keys.len(), |number, key| {
                spread(heap.row(number), &side.slots, &mut row);
                for side in side.keys.iter() {
                    key.push(side.value(&row)?);
                }
                Ok(())
            });
            Some(keys?)
        } else {
            None
        };
        moving.heap = Heap::default();
        Ok(Self {
            is_matched: vec![false; still.heap.len()],
            moving,
            still,
            chains,
            rest,
            width,
            question,
            pairs: 0,
            piece: None,
            spare: None,
        })
    }

    /// What has come of the moving side already, and then all that still comes.
    fn next_piece(&mut self) -> Done<Option<Piece>> {
        match self.moving.pieces.pop_front() {
            Some(piece) => Ok(Some(piece.spread(&self.moving.side.slots, self.width))),
            None => self.moving.rows.next(),
        }
    }

    /// Puts a row together with those that it belongs to.
    fn find(&mut self, mut both: Vec<Cell>, found: &mut Piece) -> Done {
        let before = found.len();
        let mut next = if let Some(chains) = &self.chains {
            let key = self
                .moving
                .side
                .keys
                .iter()
                .map(|side| side.value(&both))
                .collect::<Done<Vec<_>>>()?;
            chains.first(&key)
        } else {
            (!self.still.heap.is_empty()).then_some(0)
        };
        while let Some(number) = next {
            self.pairs += 1;
            if self.pairs.is_multiple_of(PAIRS) {
                self.question.pause()?;
            }
            spread(self.still.heap.row(number), &self.still.side.slots, &mut both);
            let mut holds = true;
            for condition in &self.rest {
                holds = holds && condition.is_true(&both)?;
            }
            if holds {
                if let Some(is_matched) = self.is_matched.get_mut(number) {
                    *is_matched = true;
                }
                found.push(both.iter().cloned());
            }
            next = match &self.chains {
                Some(chains) => chains.next(number),
                None => Some(number + 1).filter(|next| *next < self.still.heap.len()),
            };
        }
        if found.len() == before && self.moving.side.is_kept {
            for slot in self.still.side.slots.iter() {
                if let Some(cell) = both.get_mut(*slot) {
                    *cell = Cell::Nothing;
                }
            }
            found.push(both);
        }
        Ok(())
    }

    /// Adds the rows of the still side that have none on the other.
    fn add_spare(&mut self, from: usize, found: &mut Piece) {
        let mut at = from;
        while self.still.side.is_kept && at < self.is_matched.len() && found.len() < PIECE {
            if self.is_matched.get(at) == Some(&false) {
                let mut row = vec![Cell::Nothing; self.width];
                spread(self.still.heap.row(at), &self.still.side.slots, &mut row);
                found.push(row);
            }
            at += 1;
        }
        self.spare = Some(at);
    }
}

/// Puts the values of one side into their places in a row.
fn spread(values: &Row, slots: &[usize], row: &mut [Cell]) {
    for (value, slot) in values.iter().zip(slots) {
        if let Some(to) = row.get_mut(*slot) {
            to.clone_from(value);
        }
    }
}
