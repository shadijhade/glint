//! What is on the pad, and what the person does with it: strokes, what is done with all of it at once, and the way
//! back.

use super::uses::Drawing;
use crate::making::js;
use crate::making::pixels::pad::{Ink, Pad, is_alike, moved};
use crate::making::pixels::tools::{Mirror, Tool, drawn_on};
use glint_model::num::nearest_f64;

/// What a drag over the pad does: it draws with a tool, or it moves all that is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    /// It draws.
    Tool(Tool),
    /// It moves all that is there.
    Move,
}

/// A place on the pad from 0 to 1, from the left and from the top.
type Place = [f64; 2];

/// A line that is being drawn: what there was before it, and the first and the last place of it.
struct Line {
    from: Drawing,
    first: Place,
    last: Place,
}

/// How many steps can be taken back.
const MOST: usize = 200;

/// A pad with the hand that draws on it.
pub struct Board {
    /// What a drag does.
    pub hand: Hand,
    /// What is drawn in.
    pub ink: Ink,
    /// Where the same is drawn too.
    pub mirror: Mirror,
    here: Drawing,
    past: Vec<Drawing>,
    next: Vec<Drawing>,
    line: Option<Line>,
}

impl Board {
    /// One with this on it.
    #[must_use]
    pub fn new(drawing: Drawing) -> Self {
        Self {
            hand: Hand::Tool(Tool::Pen),
            ink: "@accent".into(),
            mirror: Mirror::None,
            here: drawing,
            past: Vec::new(),
            next: Vec::new(),
            line: None,
        }
    }

    /// What is on it now.
    #[must_use]
    pub const fn drawing(&self) -> &Drawing {
        &self.here
    }

    /// The pad of that.
    #[must_use]
    pub const fn pad(&self) -> &Pad {
        &self.here.pad
    }

    /// Whether there is something to take back.
    #[must_use]
    pub const fn can_go_back(&self) -> bool {
        !self.past.is_empty()
    }

    /// Whether something was taken back.
    #[must_use]
    pub const fn can_go_on(&self) -> bool {
        !self.next.is_empty()
    }

    /// Goes on with a line. It comes in pieces: the first `begins` it, and the last `ends` it, which can be empty.
    pub fn draws(&mut self, places: &[Place], begins: bool, ends: bool) {
        if let (Some(first), Some(last)) = (places.first(), places.last()) {
            // What begins it doesn't come when a button's function still ran then.
            let is_first = begins || self.line.is_none();
            let line = self.line.take().filter(|_| !is_first).unwrap_or_else(|| Line {
                from: self.here.clone(),
                first: *first,
                last: *first,
            });
            self.here.pad = self.drawn(&line, places, is_first);
            self.line = Some(Line { last: *last, ..line });
        }
        if !ends {
            return;
        }
        let Some(Line { from, .. }) = self.line.take() else {
            return;
        };
        if is_alike(&from.pad, &self.here.pad) {
            self.here = from;
        } else {
            self.keeps(from);
        }
    }

    /// The pad with these places of a line on it.
    fn drawn(&self, line: &Line, places: &[Place], begins: bool) -> Pad {
        let (pad, to) = (&self.here.pad, places.last().copied().unwrap_or(line.last));
        let on = |pad: &Pad, tool: Tool, places: &[Place]| drawn_on(pad, tool, places, &self.ink, self.mirror);
        match self.hand {
            Hand::Tool(tool @ (Tool::Pen | Tool::Eraser)) => {
                let places: Vec<Place> = std::iter::once(line.last).chain(places.iter().copied()).collect();
                on(pad, tool, &places)
            }
            Hand::Tool(Tool::Fill) if begins => on(pad, Tool::Fill, places),
            Hand::Tool(Tool::Fill) => pad.clone(),
            Hand::Tool(tool) => on(&line.from.pad, tool, &[line.first, to]),
            Hand::Move => {
                let size = nearest_f64(pad.size);
                let ([across, down], [right, below]) = (line.first, to);
                let far = |from: f64, to: f64| js::round((to - from) * size);
                moved(&line.from.pad, far(across, right), far(down, below))
            }
        }
    }

    /// Has the drawing look like `pad` now.
    pub fn puts(&mut self, pad: Pad) {
        if !is_alike(&pad, &self.here.pad) {
            let name = self.here.name.clone();
            self.begins(Drawing { name, pad });
        }
    }

    /// Has another drawing on the pad.
    pub fn begins(&mut self, drawing: Drawing) {
        let before = std::mem::replace(&mut self.here, drawing);
        self.keeps(before);
    }

    /// Takes the last step back.
    pub fn go_back(&mut self) {
        if let Some(before) = self.past.pop() {
            self.next.push(std::mem::replace(&mut self.here, before));
        }
    }

    /// Does again what was taken back last.
    pub fn go_on(&mut self) {
        if let Some(after) = self.next.pop() {
            self.past.push(std::mem::replace(&mut self.here, after));
        }
    }

    /// Remembers how it was.
    fn keeps(&mut self, before: Drawing) {
        self.past.push(before);
        let over = self.past.len().saturating_sub(MOST);
        self.past.drain(..over);
        self.next.clear();
    }
}
