//! Lines that something keeps to while it is moved by hand: the edges and the middle of what it is on, and those of the
//! others there. It goes to one that it comes near to, and whoever shows it draws that line meanwhile.

/// How near something comes to a line before it goes there, in pixels.
pub const NEAR: f32 = 6.;

/// Something with four sides, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Frame {
    /// Its left side.
    pub left: f32,
    /// Its top.
    pub top: f32,
    /// How wide it is.
    pub wide: f32,
    /// How high it is.
    pub high: f32,
}

impl Frame {
    /// The smallest one that has all of these in it. `None` of none.
    #[must_use]
    pub fn round(all: impl IntoIterator<Item = Self>) -> Option<Self> {
        all.into_iter().reduce(|one, other| {
            let (left, top) = (one.left.min(other.left), one.top.min(other.top));
            let right = (one.left + one.wide).max(other.left + other.wide);
            let foot = (one.top + one.high).max(other.top + other.high);
            Self {
                left,
                top,
                wide: right - left,
                high: foot - top,
            }
        })
    }

    /// Its left side, its middle and its right side.
    const fn across(self) -> [f32; 3] {
        [self.left, self.left + self.wide / 2., self.left + self.wide]
    }

    /// Its top, its middle and its foot.
    const fn down(self) -> [f32; 3] {
        [self.top, self.top + self.high / 2., self.top + self.high]
    }
}

/// Where something goes by itself, and the lines it is on then.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Snap {
    /// How far to the right and down it goes.
    pub by: (f32, f32),
    /// The line from the top to the foot that it is on, by how far it is from the left.
    pub across: Option<f32>,
    /// The line from side to side that it is on, by how far down it is.
    pub down: Option<f32>,
}

/// Has `held` go to the nearest line of `others` that it is near to, each way. Its sides and its middle all go to lines,
/// and where two are as near, the first one of `others` has it.
#[must_use]
pub fn to_lines(held: Frame, others: &[Frame]) -> Snap {
    let nearest = |own: [f32; 3], lines: fn(Frame) -> [f32; 3]| {
        let lines = others.iter().flat_map(|other| lines(*other));
        let ways = lines.flat_map(|line| own.map(|own| (line - own, line)));
        let near = ways.filter(|(way, _)| way.abs() <= NEAR);
        near.min_by(|(one, _), (other, _)| one.abs().total_cmp(&other.abs()))
    };
    let (across, down) = (nearest(held.across(), Frame::across), nearest(held.down(), Frame::down));
    let way = |found: Option<(f32, f32)>| found.map_or(0., |(way, _)| way);
    let line = |found: Option<(f32, f32)>| found.map(|(_, line)| line);
    Snap {
        by: (way(across), way(down)),
        across: line(across),
        down: line(down),
    }
}

/// Where a few things are put next to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Their left sides are on one line.
    Left,
    /// Their middles are, from the top to the foot.
    Center,
    /// Their right sides are.
    Right,
    /// Their tops are.
    Top,
    /// Their middles are, from side to side.
    Middle,
    /// Their feet are.
    Foot,
    /// There is as much between any two that are next to each other, from the left to the right.
    Spread,
    /// There is, from the top to the foot.
    SpreadDown,
}

impl Align {
    /// Every one.
    pub const ALL: [Self; 8] = [
        Self::Left,
        Self::Center,
        Self::Right,
        Self::Top,
        Self::Middle,
        Self::Foot,
        Self::Spread,
        Self::SpreadDown,
    ];

    /// How many there have to be for it to do anything.
    #[must_use]
    pub const fn least(self) -> usize {
        match self {
            Self::Spread | Self::SpreadDown => 3,
            _ => 2,
        }
    }

    /// The left side and the top that each of `all` has then, in their order.
    #[must_use]
    pub fn of(self, all: &[Frame]) -> Vec<(f32, f32)> {
        let Some(whole) = Frame::round(all.iter().copied()) else {
            return Vec::new();
        };
        let spread = |start: fn(&Frame) -> f32, long: fn(&Frame) -> f32| {
            let mut order: Vec<usize> = (0..all.len()).collect();
            let middle = |nth: &usize| all.get(*nth).map_or(0., |one| start(one) + long(one) / 2.);
            order.sort_by(|one, other| middle(one).total_cmp(&middle(other)));
            // What isn't one of them is shared out between them.
            let filled: f32 = all.iter().map(long).sum();
            let gaps = crate::num::nearest_f32(all.len().saturating_sub(1).max(1));
            let gap = (long(&whole) - filled) / gaps;
            let mut from = start(&whole);
            let mut starts = vec![0.; all.len()];
            for nth in order {
                if let (Some(one), Some(at)) = (all.get(nth), starts.get_mut(nth)) {
                    *at = from;
                    from += long(one) + gap;
                }
            }
            starts
        };
        let each = |place: fn(Frame, Frame) -> (f32, f32)| all.iter().map(|one| place(*one, whole)).collect();
        match self {
            Self::Left => each(|one, whole| (whole.left, one.top)),
            Self::Center => each(|one, whole| (whole.left + (whole.wide - one.wide) / 2., one.top)),
            Self::Right => each(|one, whole| (whole.left + whole.wide - one.wide, one.top)),
            Self::Top => each(|one, whole| (one.left, whole.top)),
            Self::Middle => each(|one, whole| (one.left, whole.top + (whole.high - one.high) / 2.)),
            Self::Foot => each(|one, whole| (one.left, whole.top + whole.high - one.high)),
            Self::Spread => {
                let starts = spread(|one| one.left, |one| one.wide);
                starts.into_iter().zip(all).map(|(left, one)| (left, one.top)).collect()
            }
            Self::SpreadDown => {
                let starts = spread(|one| one.top, |one| one.high);
                starts.into_iter().zip(all).map(|(top, one)| (one.left, top)).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn frame(left: f32, top: f32, wide: f32, high: f32) -> Frame {
        Frame { left, top, wide, high }
    }

    #[test]
    fn what_comes_near_a_line_goes_there_and_what_is_far_stays() {
        let room = frame(0., 0., 1000., 600.);
        let other = frame(200., 100., 50., 50.);
        // Its middle is four pixels beside the room's, and nothing is near it down.
        let snap = to_lines(frame(454., 220., 100., 40.), &[room, other]);
        assert_eq!((snap.by, snap.across, snap.down), ((-4., 0.), Some(500.), None));
        // Its right side is near the left one of another, and its top near that one's.
        let snap = to_lines(frame(147., 97., 50., 20.), &[room, other]);
        assert_eq!((snap.by, snap.across, snap.down), ((3., 3.), Some(200.), Some(100.)));
        let far = to_lines(frame(300., 200., 50., 50.), &[room, other]);
        assert_eq!(far, Snap::default());
        assert_eq!(to_lines(room, &[]), Snap::default());
    }

    #[test]
    fn a_few_things_are_put_on_one_line_or_as_far_from_each_other() {
        let all = [
            frame(0., 0., 10., 10.),
            frame(100., 40., 20., 20.),
            frame(30., 5., 30., 30.),
        ];
        assert_eq!(Align::Left.of(&all), [(0., 0.), (0., 40.), (0., 5.)]);
        assert_eq!(Align::Center.of(&all), [(55., 0.), (50., 40.), (45., 5.)]);
        assert_eq!(Align::Right.of(&all), [(110., 0.), (100., 40.), (90., 5.)]);
        assert_eq!(Align::Top.of(&all), [(0., 0.), (100., 0.), (30., 0.)]);
        assert_eq!(Align::Middle.of(&all), [(0., 25.), (100., 20.), (30., 15.)]);
        assert_eq!(Align::Foot.of(&all), [(0., 50.), (100., 40.), (30., 30.)]);
        // The first and the last stay where they are, and what is between them is in the middle of the rest.
        assert_eq!(Align::Spread.of(&all), [(0., 0.), (100., 40.), (40., 5.)]);
        assert_eq!(Align::SpreadDown.of(&all), [(0., 0.), (100., 40.), (30., 10.)]);
        assert!(Align::ALL.iter().all(|align| align.of(&[]).is_empty()));
    }
}
