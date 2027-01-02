//! The parts that somebody chooses of a video or a sound.

use glint_plugin::js;

/// What is between two moments, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Part {
    /// Where it begins.
    pub from: f64,
    /// And where it ends.
    pub to: f64,
}

/// One of the two ends of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Where it begins.
    From,
    /// Where it ends.
    To,
}

/// No part is shorter than this.
const LEAST: f64 = 0.05;

impl Part {
    /// How many seconds it has.
    #[must_use]
    pub fn length(&self) -> f64 {
        self.to - self.from
    }

    /// Where one `end` of it is.
    #[must_use]
    pub const fn at(&self, end: End) -> f64 {
        match end {
            End::From => self.from,
            End::To => self.to,
        }
    }

    /// The same with one `end` moved to `second`, in something that is so long. Where that is behind the other end, the other
    /// goes as far as it can.
    #[must_use]
    pub fn moved(self, end: End, second: f64, length: f64) -> Self {
        let wanted = js::round(second * 1_000.0) / 1_000.0;
        match end {
            End::From => {
                let from = wanted.min(length - LEAST).max(0.0);
                let to = if self.to < from + LEAST { length } else { self.to };
                Self { from, to }
            }
            End::To => {
                let to = wanted.min(length).max(LEAST);
                let from = if self.from > to - LEAST { 0.0 } else { self.from };
                Self { from, to }
            }
        }
    }
}

/// What is left of so many seconds without the `parts`.
#[must_use]
pub fn rest_of(parts: &[Part], length: f64) -> Vec<Part> {
    let mut parts = parts.to_vec();
    parts.sort_by(|one, other| one.from.total_cmp(&other.from));
    let mut rest = Vec::new();
    let mut at = 0.0;
    for Part { from, to } in parts {
        rest.push(Part { from: at, to: from });
        at = to.max(at);
    }
    rest.push(Part { from: at, to: length });
    rest.retain(|part| part.length() >= LEAST);
    rest
}

/// How many seconds the `parts` have together.
#[must_use]
pub fn length_of(parts: impl IntoIterator<Item = Part>) -> f64 {
    parts.into_iter().fold(0.0, |sum, part| sum + part.to - part.from)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn part(from: f64, to: f64) -> Part {
        Part { from, to }
    }

    #[test]
    fn the_ends_of_a_part_never_cross_each_other_nor_leave_the_video() {
        let ten = part(10.0, 20.0);
        for (end, second, comes) in [
            (End::From, 30.0, part(30.0, 60.0)),
            (End::To, 5.0, part(0.0, 5.0)),
            (End::From, -3.0, part(0.0, 20.0)),
            (End::To, 99.0, part(10.0, 60.0)),
            // No part is shorter than 0.05 seconds.
            (End::From, 99.0, part(59.95, 60.0)),
            (End::From, 19.98, part(19.98, 60.0)),
            (End::To, 10.02, part(0.0, 10.02)),
        ] {
            assert_eq!(ten.moved(end, second, 60.0), comes, "{end:?} {second}");
        }
    }

    #[test]
    fn what_is_left_between_parts_is_found_when_they_overlap_or_stand_in_any_order() {
        let parts = [part(40.0, 60.0), part(0.0, 10.0), part(5.0, 20.0)];
        assert_eq!(rest_of(&parts, 60.0), [part(20.0, 40.0)]);
        assert_eq!(rest_of(&[part(0.0, 60.0)], 60.0), []);
    }
}
