//! The shapes that a shield can have, and where on each of them charges lie.

use super::fields::Room;
use crate::making::drawn::svg::Point;

/// A place for a charge: where its middle is, half of its size, and how far it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// Where its middle is.
    pub at: Point,
    /// Half of its size.
    pub size: f64,
    /// How far it is turned, in degrees.
    pub turn: Option<f64>,
}

/// A shape of a shield. All are 200 wide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shield {
    /// Its outline, as a path.
    pub outline: &'static str,
    /// How high it is.
    pub high: f64,
    /// How much there is around it in its drawing, so that all shapes look as large as each other.
    pub around: f64,
    /// How far its side is from its middle line, at some heights from its top to its foot: each is how far down, and
    /// half of the width there.
    pub sides: &'static [[f64; 2]],
    /// How far down the lines of a field cross.
    pub middle: f64,
    /// Where one large charge lies.
    pub one: Place,
    /// Where one lies below a chief.
    pub below: Place,
    /// Where three lie, two above and one below.
    pub three: [Place; 3],
    /// Where there is most room in each quarter: upper left, upper right, lower left, lower right.
    pub quarters: [Place; 4],
}

impl Shield {
    /// What the lines of a field have to know of it.
    #[must_use]
    pub const fn room(&self) -> Room {
        Room {
            high: self.high,
            middle: self.middle,
        }
    }
}

/// Places at the left and at the right, as far from the middle line as each other.
#[must_use]
pub const fn pair(out: f64, down: f64, size: f64) -> [Place; 2] {
    [
        Place {
            at: [100.0 - out, down],
            size,
            turn: None,
        },
        Place {
            at: [100.0 + out, down],
            size,
            turn: None,
        },
    ]
}

const fn below(down: f64, size: f64) -> Place {
    Place {
        at: [100.0, down],
        size,
        turn: None,
    }
}

/// Two beside each other, and a third.
const fn with([left, right]: [Place; 2], third: Place) -> [Place; 3] {
    [left, right, third]
}

/// Two beside each other, and two more.
const fn twice([left, right]: [Place; 2], [third, fourth]: [Place; 2]) -> [Place; 4] {
    [left, right, third, fourth]
}

/// The name of a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shape {
    /// The straight one that knights had.
    Heater,
    /// Round at its foot, as in Spain and Portugal.
    Spanish,
    /// Nearly square, with a point at its foot, as in France.
    French,
    /// With a top like a roof, as in Switzerland.
    Swiss,
    /// With ears at its corners, as in England.
    English,
    /// A circle.
    Round,
    /// Long, and round at its top, as the Normans had them.
    Kite,
}

/// The shapes, by name.
pub static SHIELDS: [(Shape, Shield); 7] = [
    (
        Shape::Heater,
        Shield {
            outline: "M0 0H200V88C200 156 158 210 100 240C42 210 0 156 0 88Z",
            high: 240.0,
            around: 5.0,
            sides: &[
                [0.0, 100.0],
                [88.0, 100.0],
                [110.0, 97.0],
                [130.0, 91.0],
                [150.0, 81.0],
                [170.0, 67.0],
                [190.0, 50.0],
                [210.0, 32.0],
                [225.0, 17.0],
                [240.0, 0.0],
            ],
            middle: 98.0,
            one: below(97.0, 72.0),
            below: below(142.0, 52.0),
            three: with(pair(47.0, 60.0, 35.0), below(152.0, 35.0)),
            quarters: twice(pair(46.0, 52.0, 34.0), pair(38.0, 136.0, 32.0)),
        },
    ),
    (
        Shape::Spanish,
        Shield {
            outline: "M0 0H200V130C200 187 157 232 100 232C43 232 0 187 0 130Z",
            high: 232.0,
            around: 7.0,
            sides: &[
                [0.0, 100.0],
                [130.0, 100.0],
                [150.0, 98.0],
                [170.0, 91.0],
                [190.0, 79.0],
                [205.0, 65.0],
                [218.0, 46.0],
                [227.0, 26.0],
                [232.0, 0.0],
            ],
            middle: 110.0,
            one: below(112.0, 77.0),
            below: below(149.0, 56.0),
            three: with(pair(48.0, 62.0, 37.0), below(162.0, 37.0)),
            quarters: twice(pair(47.0, 55.0, 36.0), pair(43.0, 153.0, 35.0)),
        },
    ),
    (
        Shape::French,
        Shield {
            outline: concat!(
                "M0 0H200V186C200 209 187 220 166 220H134C117 220 106 226 100 238C94 226 83 220 66 220H34",
                "C13 220 0 209 0 186Z",
            ),
            high: 238.0,
            around: 7.0,
            sides: &[
                [0.0, 100.0],
                [186.0, 100.0],
                [200.0, 97.0],
                [210.0, 90.0],
                [217.0, 78.0],
                [220.0, 60.0],
                [226.0, 14.0],
                [238.0, 0.0],
            ],
            middle: 110.0,
            one: below(112.0, 78.0),
            below: below(147.0, 57.0),
            three: with(pair(48.0, 62.0, 37.0), below(161.0, 37.0)),
            quarters: twice(pair(47.0, 55.0, 37.0), pair(47.0, 157.0, 37.0)),
        },
    ),
    (
        Shape::Swiss,
        Shield {
            outline: concat!(
                "M0 14C38 22 74 16 100 0C126 16 162 22 200 14C194 46 200 78 200 112C200 176 154 216 100 244",
                "C46 216 0 176 0 112C0 78 6 46 0 14Z",
            ),
            high: 244.0,
            around: 5.0,
            sides: &[
                [0.0, 8.0],
                [14.0, 92.0],
                [40.0, 95.0],
                [70.0, 98.0],
                [112.0, 100.0],
                [135.0, 97.0],
                [155.0, 90.0],
                [175.0, 78.0],
                [195.0, 62.0],
                [215.0, 42.0],
                [230.0, 23.0],
                [244.0, 0.0],
            ],
            middle: 112.0,
            one: below(112.0, 73.0),
            below: below(152.0, 54.0),
            three: with(pair(46.0, 75.0, 34.0), below(164.0, 35.0)),
            quarters: twice(pair(46.0, 67.0, 33.0), pair(39.0, 151.0, 33.0)),
        },
    ),
    (
        Shape::English,
        Shield {
            outline: concat!(
                "M0 6C14 14 28 12 38 0H162C172 12 186 14 200 6C190 26 194 44 196 62C200 142 170 208 100 240",
                "C30 208 0 142 4 62C6 44 10 26 0 6Z",
            ),
            high: 240.0,
            around: 5.0,
            sides: &[
                [0.0, 62.0],
                [8.0, 98.0],
                [26.0, 93.0],
                [62.0, 96.0],
                [90.0, 96.0],
                [115.0, 92.0],
                [140.0, 84.0],
                [165.0, 72.0],
                [190.0, 56.0],
                [210.0, 40.0],
                [226.0, 22.0],
                [240.0, 0.0],
            ],
            middle: 104.0,
            one: below(104.0, 72.0),
            below: below(148.0, 53.0),
            three: with(pair(45.0, 63.0, 34.0), below(156.0, 36.0)),
            quarters: twice(pair(45.0, 59.0, 33.0), pair(37.0, 141.0, 33.0)),
        },
    ),
    (
        Shape::Round,
        Shield {
            outline: "M100 0A100 100 0 0 1 100 200A100 100 0 0 1 100 0Z",
            high: 200.0,
            around: 14.0,
            sides: &[
                [0.0, 0.0],
                [5.0, 31.0],
                [15.0, 53.0],
                [30.0, 71.0],
                [50.0, 87.0],
                [75.0, 97.0],
                [100.0, 100.0],
                [125.0, 97.0],
                [150.0, 87.0],
                [170.0, 71.0],
                [185.0, 53.0],
                [195.0, 31.0],
                [200.0, 0.0],
            ],
            middle: 100.0,
            one: below(100.0, 71.0),
            below: below(131.0, 48.0),
            three: with(pair(41.0, 72.0, 32.0), below(146.0, 32.0)),
            quarters: twice(pair(39.0, 61.0, 31.0), pair(39.0, 139.0, 31.0)),
        },
    ),
    (
        Shape::Kite,
        Shield {
            outline: "M100 0C156 0 192 34 192 84C192 152 146 214 100 262C54 214 8 152 8 84C8 34 44 0 100 0Z",
            high: 262.0,
            around: 5.0,
            sides: &[
                [0.0, 0.0],
                [4.0, 36.0],
                [14.0, 60.0],
                [30.0, 78.0],
                [55.0, 89.0],
                [84.0, 92.0],
                [110.0, 89.0],
                [135.0, 81.0],
                [160.0, 69.0],
                [185.0, 53.0],
                [210.0, 37.0],
                [235.0, 20.0],
                [262.0, 0.0],
            ],
            middle: 96.0,
            one: below(94.0, 67.0),
            below: below(142.0, 46.0),
            three: with(pair(41.0, 76.0, 32.0), below(157.0, 32.0)),
            quarters: twice(pair(39.0, 57.0, 30.0), pair(36.0, 132.0, 30.0)),
        },
    ),
];

impl Shape {
    /// As it is called here.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Heater => "heater",
            Self::Spanish => "spanish",
            Self::French => "french",
            Self::Swiss => "swiss",
            Self::English => "english",
            Self::Round => "round",
            Self::Kite => "kite",
        }
    }

    /// The shield of this shape.
    #[must_use]
    pub fn shield(self) -> &'static Shield {
        let named = SHIELDS.iter().find(|(shape, _)| *shape == self);
        named.map_or(&SHIELDS[0].1, |(_, shield)| shield)
    }
}

/// The names of all shapes.
pub const SHAPES: [Shape; 7] = {
    let mut all = [Shape::Heater; 7];
    let mut at = 0;
    while at < all.len() {
        all[at] = SHIELDS[at].0;
        at += 1;
    }
    all
};

/// The shapes that are straight at their top, where a chief has the most room.
pub const STRAIGHT: [Shape; 3] = [Shape::Heater, Shape::Spanish, Shape::French];
