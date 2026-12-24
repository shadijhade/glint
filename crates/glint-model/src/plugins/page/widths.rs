//! How the columns of a table share the room that it has.

/// A column, or the boxes before the first one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    /// How wide it has to be for all that is in it.
    pub all: f32,
    /// How much of that it has before the others have theirs.
    pub first: f32,
    /// How much of that is left to it where the others have room only then.
    pub least: f32,
    /// Whether it has words in it.
    pub has_words: bool,
    /// How wide the person has made it, which nothing else changes.
    pub own: Option<f32>,
}

impl Need {
    /// This one, where it needs no less than it did `before`.
    #[must_use]
    pub fn grown(self, before: &Self) -> Self {
        Self {
            all: self.all.max(before.all),
            first: self.first.max(before.first),
            least: self.least.max(before.least),
            ..self
        }
    }
}

/// How wide each of the columns is that have these `needs`, in a table that is so wide itself: `room`.
///
/// What is left goes to the columns with words that need more, each by what it lacks, and then to the first of them.
/// Where there is too little for all, those with words give what is missing, each by what it has over its least. If that
/// isn't enough, none has more than half of the room, so that others are in sight beside it. That half is at least
/// `least_half`.
#[must_use]
pub fn shared(needs: &[Need], room: f32, least_half: f32) -> Vec<f32> {
    let mut widths: Vec<f32> = needs.iter().map(|need| need.own.unwrap_or(need.first)).collect();
    let takes = |need: &Need| need.has_words && need.own.is_none();
    let missing = widths.iter().sum::<f32>() - room;
    let gives = |need: &Need| if takes(need) { need.first - need.least } else { 0. };
    let in_all: f32 = needs.iter().map(gives).sum();
    if missing > 0. && missing <= in_all {
        for (width, need) in widths.iter_mut().zip(needs) {
            *width -= gives(need) * missing / in_all;
        }
        return widths;
    }
    let most = if missing > 0. {
        (room * 0.5).max(least_half)
    } else {
        f32::INFINITY
    };
    let mut lacks = Vec::with_capacity(needs.len());
    for (width, need) in widths.iter_mut().zip(needs) {
        if need.own.is_none() {
            *width = width.min(most);
        }
        lacks.push(if takes(need) { (need.all - *width).max(0.) } else { 0. });
    }
    let left = (room - widths.iter().sum::<f32>()).max(0.);
    let lacking: f32 = lacks.iter().sum();
    if lacking > 0. {
        let part = (left / lacking).min(1.);
        for (width, lack) in widths.iter_mut().zip(lacks) {
            *width += lack * part;
        }
    }
    let rest = (left - lacking).max(0.);
    if let Some(first) = needs.iter().position(takes) {
        widths[first] += rest;
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column with words that needs `all`, that has no more than 20 at first, and no more than 12 at least.
    fn words(all: f32) -> Need {
        Need {
            all,
            first: all.min(20.),
            least: all.min(12.),
            has_words: true,
            own: None,
        }
    }

    fn numbers(all: f32) -> Need {
        Need {
            has_words: false,
            ..words(all)
        }
    }

    fn own(wide: f32, need: Need) -> Need {
        Need {
            own: Some(wide),
            ..need
        }
    }

    fn check(needs: &[Need], room: f32, widths: &[f32]) {
        let shared = shared(needs, room, 8.);
        let is_near = |(a, b): (&f32, &f32)| (a - b).abs() < 0.01;
        let is_so = shared.len() == widths.len() && shared.iter().zip(widths).all(is_near);
        assert!(is_so, "{shared:?} isn't {widths:?}");
    }

    #[test]
    fn what_is_left_goes_to_the_first_column_with_words() {
        check(&[words(10.), numbers(5.)], 40., &[35., 5.]);
        check(&[numbers(5.), words(10.), words(10.)], 40., &[5., 25., 10.]);
        // None has words.
        check(&[numbers(5.), numbers(6.)], 40., &[5., 6.]);
    }

    #[test]
    fn long_texts_have_what_is_left_before_that() {
        check(&[words(10.), words(35.), numbers(5.)], 60., &[20., 35., 5.]);
        // There isn't enough: each has as large a part of what it lacks.
        check(&[words(30.), words(40.)], 55., &[25., 30.]);
        check(&[words(10.), numbers(30.)], 40., &[20., 20.]);
    }

    #[test]
    fn long_texts_give_some_so_that_all_are_in_sight() {
        check(&[words(30.), words(9.), numbers(10.)], 35., &[16., 9., 10.]);
        // Each gives by what it can.
        check(&[words(30.), words(16.), numbers(10.)], 40., &[16., 14., 10.]);
        check(&[words(30.), words(16.), numbers(10.)], 34., &[12., 12., 10.]);
        // What the person made isn't touched.
        check(&[own(18., words(30.)), words(30.)], 34., &[18., 16.]);
    }

    #[test]
    fn where_there_is_too_little_none_has_more_than_half() {
        check(&[words(30.), words(5.), numbers(20.)], 30., &[15., 5., 15.]);
        check(&[words(30.), words(30.)], 10., &[8., 8.]);
    }

    /// What that leaves is shared as anywhere.
    #[test]
    fn half_of_the_room_can_leave_some() {
        check(&[words(30.), words(3.)], 22., &[19., 3.]);
    }

    #[test]
    fn what_the_person_made_stays() {
        check(&[own(8., words(10.)), words(10.), numbers(5.)], 40., &[8., 27., 5.]);
        check(&[own(50., words(10.)), words(30.)], 30., &[50., 15.]);
        check(&[own(50., words(60.))], 30., &[50.]);
    }

    #[test]
    fn there_can_be_none() {
        check(&[], 40., &[]);
    }
}
