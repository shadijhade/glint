//! How the posters of themes hang on a wall. They fill it: the fewer there are, the larger each is, and no row ends
//! early. One of them can be open, which is a picture of a whole window with words under it, and the others hang round
//! it.

/// The narrowest that a poster is still told from the next at a glance.
const NARROWEST: f32 = 124.;
/// The lowest one.
const LOWEST: f32 = 132.;
/// How wide a poster is for its height where nothing else is asked of it.
const SHAPE: f32 = 0.78;
/// How wide one is on a wall that has too many to be seen at once.
const USUAL: f32 = 168.;
/// The most rows that are tried for all of them to be seen at once.
const MOST_ROWS: usize = 8;
/// How much of the wall's width the open one has where it can.
const OPEN_PART: f32 = 0.47;
/// On a wall narrower than this the open one has all of its width.
const NARROW: f32 = 680.;
/// How much of that width its picture has where its words are beside it.
const BESIDE_WORDS: f32 = 0.6;

/// A place on the wall, in pixels from its corner where reading starts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Place {
    /// How far from that side.
    pub x: f32,
    /// How far from the top.
    pub y: f32,
    /// How wide it is.
    pub wide: f32,
    /// How high it is.
    pub high: f32,
}

/// A side that an arrow key points to. What is read first is at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    /// To what is read before it.
    Start,
    /// To what is read after it.
    End,
    /// Up.
    Up,
    /// Down.
    Down,
}

impl Place {
    /// Which of `places` is next to it on that side. To the sides one goes on as one reads, line after line, and the
    /// open one is in the line that it begins in. Up and down it is the nearest that it looks at. There is nothing
    /// before the first or after the last.
    #[must_use]
    pub fn next(self, toward: Toward, places: &[Self]) -> Option<usize> {
        /// How much a step to the side counts beside one up or down.
        const ASIDE: f32 = 3.;
        /// How much a line counts beside a step along it.
        const LINE: f32 = 1000.;
        // How far on it is as one reads.
        let on = |other: &Self| {
            let lines = other.y - self.y;
            let lines = if lines.abs() > 1. { lines } else { 0. };
            lines.mul_add(LINE, other.x - self.x)
        };
        // How far it is there, `ahead` as far up or down, where it looks at it.
        let there = |other: &Self, ahead: f32| {
            let faces = self.x < other.x + other.wide - 1. && other.x < self.x + self.wide - 1.;
            let aside = (other.x + other.wide / 2.) - (self.x + self.wide / 2.);
            (ahead > 1. && faces).then(|| aside.abs().mul_add(ASIDE, ahead))
        };
        let far = |other: &Self| match toward {
            Toward::Start => Some(-on(other)).filter(|far| *far > 1.),
            Toward::End => Some(on(other)).filter(|far| *far > 1.),
            Toward::Up => there(other, self.y - other.y),
            Toward::Down => there(other, other.y - self.y),
        };
        let all = places.iter().enumerate();
        let all = all.filter_map(|(nth, other)| Some((far(other)?, nth)));
        all.min_by(|one, other| one.0.total_cmp(&other.0)).map(|(_, nth)| nth)
    }
}

/// The poster that is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opened {
    /// How high the picture in it is for its width.
    pub shape: f32,
    /// How high the words under that are.
    pub words: f32,
}

/// A wall, and how far from each other what hangs on it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wall {
    /// How wide it is.
    pub wide: f32,
    /// How much of it is seen at once.
    pub high: f32,
    /// The room between two posters.
    pub gap: f32,
}

/// Where all of them hang.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hung {
    /// The place of the one that is open.
    pub open: Option<Place>,
    /// Those of the others, in their order.
    pub posters: Vec<Place>,
    /// How high all of it is. More than the wall is, where there are too many to be seen at once.
    pub high: f32,
}

/// Rows of posters: so many beside the open one, in as many rows as that is high, and so many in each row under it.
struct Rows {
    beside: usize,
    under: Vec<usize>,
}

impl Opened {
    /// Whether its words are beside the picture at `place`, which is too low to have them under it.
    #[must_use]
    pub fn is_wide(self, place: Place) -> bool {
        place.high + 1. < place.wide.mul_add(self.shape, self.words)
    }
}

impl Wall {
    /// Hangs `many` posters round the one that is `open`.
    #[must_use]
    pub fn hang(self, many: usize, open: Option<Opened>) -> Hung {
        let alone = many == 0 || self.wide < NARROW;
        self.at_once(many, open, alone)
            // Few posters in a low row would leave most of the wall bare.
            .or_else(|| self.beyond(many, open, alone).filter(|hung| hung.high >= self.high))
            // They may have no room beside the open one: then that has its row alone.
            .or_else(|| self.at_once(many, open, true))
            .or_else(|| self.beyond(many, open, true))
            .unwrap_or_default()
    }

    /// How high the open one is where it has a row alone.
    fn alone(self, Opened { shape, words }: Opened) -> f32 {
        let high = self.wide.mul_add(shape, words);
        if high <= self.high {
            high
        } else {
            (self.wide * BESIDE_WORDS * shape).min(self.high)
        }
    }

    /// All of them where they are seen at once. `alone`: nothing hangs beside the open one.
    fn at_once(self, many: usize, open: Option<Opened>, alone: bool) -> Option<Hung> {
        if let Some(open) = open.filter(|_| alone) {
            let left = self.high - self.alone(open);
            return best((1..=MOST_ROWS).filter_map(|rows| {
                let high = left / count(rows) - self.gap;
                self.round(many, Some((open, true)), high, 1, Some(rows))
            }));
        }
        let ways = (1..=MOST_ROWS).flat_map(|rows| {
            let high = (self.high - self.gap * count(rows - 1)) / count(rows);
            let deep = if open.is_some() { 1..=rows } else { 0..=0 };
            deep.filter_map(move |deep| self.round(many, open.map(|open| (open, false)), high, deep, Some(rows - deep)))
        });
        best(ways)
    }

    /// As many of them as there is room for, and the others below.
    fn beyond(self, many: usize, open: Option<Opened>, alone: bool) -> Option<Hung> {
        let across = ((self.wide + self.gap) / (USUAL + self.gap)).floor().max(2.);
        let high = (self.wide - self.gap * (across - 1.)) / across / SHAPE;
        let deep = if open.is_some() { 1..=MOST_ROWS } else { 0..=0 };
        best(deep.filter_map(|deep| self.round(many, open.map(|open| (open, alone)), high, deep, None)))
    }

    /// Hangs them in rows so `high`, `deep` of which are beside the open one, with so many rows `under` those, or as
    /// many as it takes. Gives how far that is from what one would like to see, too. `None` where it can't be.
    fn round(
        self,
        many: usize,
        open: Option<(Opened, bool)>,
        high: f32,
        deep: usize,
        under: Option<usize>,
    ) -> Option<(f32, Hung)> {
        let Self { wide, gap, .. } = self;
        if high < LOWEST && under.is_some() {
            return None;
        }
        let over = |rows: usize| count(rows) * (high + gap);
        // The open one, and what is left beside it.
        let (opened, left) = match open {
            None => (None, 0.),
            Some((_, true)) => (Some(wide), 0.),
            Some((Opened { shape, words }, false)) => {
                let across = (over(deep) - gap - words) / shape;
                let left = wide - across - gap;
                if across < NARROWEST * 2. || left < NARROWEST {
                    return None;
                }
                (Some(across), left)
            }
        };
        let head = match open {
            Some((_, true)) if deep > 1 => return None,
            Some((open, true)) => self.alone(open) + gap,
            Some(_) => over(deep),
            None => 0.,
        };
        let rows = self.rows(many, left, high, deep, under)?;
        let mut hung = Hung::default();
        let across = |row: f32, posters: usize| (row - gap * count(posters.saturating_sub(1))) / count(posters.max(1));
        let mut off = 0.;
        let mut place = |x: f32, y: f32, wide: f32| {
            off += (wide / high / SHAPE).ln().abs();
            if wide < NARROWEST {
                off += 4.;
            }
            Place { x, y, wide, high }
        };
        // Half of those beside it are before it.
        let (beside, before) = (across(left, rows.beside), rows.beside / 2);
        let at = |nth: usize| {
            let past = if nth < before { 0. } else { opened.unwrap_or(0.) + gap };
            count(nth) * (beside + gap) + past
        };
        for row in 0..if rows.beside > 0 { deep } else { 0 } {
            hung.posters
                .extend((0..rows.beside).map(|nth| place(at(nth), over(row), beside)));
        }
        for (row, posters) in rows.under.iter().enumerate() {
            let each = across(wide, *posters);
            let y = head + over(row);
            hung.posters
                .extend((0..*posters).map(|nth| place(count(nth) * (each + gap), y, each)));
        }
        hung.high = (head + over(rows.under.len()) - gap).max(0.);
        hung.open = opened.map(|across| Place {
            x: count(before) * (beside + gap),
            y: 0.,
            wide: across,
            high: head - gap,
        });
        let mut far = off / count(hung.posters.len().max(1));
        if let Some(open) = hung.open.filter(|_| left > 0.) {
            far += (open.wide / wide / OPEN_PART).ln().abs() * 1.5;
        }
        Some((far, hung))
    }

    /// How many posters are in each row. Those under the open one have as many as each other, or one more. `None` where
    /// a row would have none, or more than it has room for.
    fn rows(self, many: usize, left: f32, high: f32, deep: usize, under: Option<usize>) -> Option<Rows> {
        let Self { wide, gap, .. } = self;
        let fits = |row: f32| whole((row + gap) / (NARROWEST + gap));
        let usual = |row: f32| whole((row + gap) / (high * SHAPE + gap) + 0.5).clamp(1, fits(row).max(1));
        let (beside, rows) = if let Some(rows) = under {
            // They share the room they have.
            let all = left * count(deep) + wide * count(rows);
            let share = if left > 0. {
                count(many) * left / all.max(1.)
            } else {
                0.
            };
            let beside = whole(share + 0.5).max(usize::from(left > 0.));
            if beside > fits(left) {
                return None;
            }
            (beside, rows)
        } else {
            let beside = if left > 0. { usual(left) } else { 0 };
            let rest = many.saturating_sub(beside * deep);
            (beside, rest.div_ceil(usual(wide).max(1)))
        };
        let beside = if beside * deep > many {
            many / deep.max(1)
        } else {
            beside
        };
        if left > 0. && beside == 0 && many > 0 {
            return None;
        }
        let rest = many - beside * deep;
        if rest < rows || (rest > 0 && rows == 0) || (rows > 0 && rest.div_ceil(rows) > fits(wide)) {
            return None;
        }
        let under = (0..rows)
            .map(|row| rest / rows + usize::from(row < rest % rows))
            .collect();
        Some(Rows { beside, under })
    }
}

/// The way that is the least far from what one would like to see.
fn best(ways: impl Iterator<Item = (f32, Hung)>) -> Option<Hung> {
    ways.min_by(|one, other| one.0.total_cmp(&other.0))
        .map(|(_, hung)| hung)
}

/// So many, to reckon with.
fn count(many: usize) -> f32 {
    crate::num::nearest_f32(many)
}

/// The whole ones in `many`.
fn whole(many: f32) -> usize {
    crate::num::saturating_usize(many.floor())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: Opened = Opened {
        shape: 0.625,
        words: 84.,
    };

    fn wall(wide: f32, high: f32) -> Wall {
        Wall { wide, high, gap: 8. }
    }

    /// That no two are over each other and none hangs over the edge.
    fn is_tidy(hung: &Hung, wall: Wall) {
        let all: Vec<Place> = hung.open.into_iter().chain(hung.posters.iter().copied()).collect();
        for (nth, one) in all.iter().enumerate() {
            assert!(
                one.x >= -0.5 && one.x + one.wide <= wall.wide + 0.5,
                "{one:?} in {wall:?}"
            );
            assert!(
                one.y >= -0.5 && one.y + one.high <= hung.high + 0.5,
                "{one:?} in {wall:?}"
            );
            assert!(one.wide > 40. && one.high > 40., "{one:?} in {wall:?}");
            for other in &all[nth + 1..] {
                let beside = one.x + one.wide <= other.x + 0.5 || other.x + other.wide <= one.x + 0.5;
                let over = one.y + one.high <= other.y + 0.5 || other.y + other.high <= one.y + 0.5;
                assert!(beside || over, "{one:?} and {other:?} in {wall:?}");
            }
        }
    }

    #[test]
    fn any_number_hangs_on_any_wall() {
        for (wide, high) in [(488., 230.), (700., 400.), (1208., 640.), (1528., 890.), (2528., 1330.)] {
            let wall = wall(wide, high);
            for open in [None, Some(OPEN)] {
                for many in [1, 2, 3, 5, 8, 9, 14, 18, 19, 40, 200, 2000] {
                    let hung = wall.hang(many, open);
                    assert_eq!(hung.posters.len(), many, "{many} in {wall:?}, {open:?}");
                    assert_eq!(hung.open.is_some(), open.is_some());
                    if many <= 200 {
                        is_tidy(&hung, wall);
                    }
                }
            }
        }
    }

    #[test]
    fn those_of_today_are_seen_at_once_and_fill_the_wall() {
        let wall = wall(1208., 640.);
        for (many, open) in [(18, Some(OPEN)), (18, None), (9, None), (3, None)] {
            let hung = wall.hang(many, open);
            assert!((hung.high - 640.).abs() < 1., "{many}: {}", hung.high);
            let area: f32 = hung
                .open
                .iter()
                .chain(&hung.posters)
                .map(|place| (place.wide + 8.) * (place.high + 8.))
                .sum();
            assert!((area / (1216. * 648.) - 1.).abs() < 0.01, "{many} leave a hole: {area}");
        }
        let open = wall.hang(18, Some(OPEN)).open.expect("one is open");
        assert!((480. ..700.).contains(&open.wide), "{open:?}");
        assert!(open.x > 0., "it hangs among the others");
    }

    #[test]
    fn the_fewer_there_are_the_larger_each_is() {
        let wall = wall(1208., 640.);
        let area = |many| {
            let first = wall.hang(many, None).posters[0];
            first.wide * first.high
        };
        assert!(area(3) > area(9) && area(9) > area(18));
    }

    #[test]
    fn more_than_can_be_seen_at_once_go_on_below() {
        let wall = wall(1208., 640.);
        let hung = wall.hang(300, Some(OPEN));
        assert!(hung.high > 4000.);
        let widths = hung.posters.iter().map(|place| place.wide);
        let (least, most) = widths.fold((f32::MAX, 0_f32), |(least, most), wide| {
            (least.min(wide), most.max(wide))
        });
        assert!(least > NARROWEST && most < USUAL * 1.4, "{least} to {most}");
    }

    #[test]
    fn the_arrows_walk_over_all_of_the_wall() {
        let wall = wall(1208., 640.);
        for open in [None, Some(OPEN)] {
            let hung = wall.hang(18, open);
            let places: Vec<Place> = hung.posters.iter().copied().chain(hung.open).collect();
            let ways = [Toward::Start, Toward::End, Toward::Up, Toward::Down];
            // Each can be come to from the first.
            let mut seen = vec![0];
            let mut at = 0;
            while let Some(from) = seen.get(at).copied() {
                for next in ways.iter().filter_map(|way| places[from].next(*way, &places)) {
                    if !seen.contains(&next) {
                        seen.push(next);
                    }
                }
                at += 1;
            }
            assert_eq!(seen.len(), places.len(), "{seen:?}");
            for (nth, place) in places.iter().enumerate() {
                assert!(ways.iter().all(|way| place.next(*way, &places) != Some(nth)));
                if let Some(below) = place.next(Toward::Down, &places) {
                    assert!(places[below].y > place.y);
                    assert!(places[below].next(Toward::Up, &places).is_some());
                }
            }
            // Up from the first line there is nothing, and down from the last.
            assert_eq!(places[0].next(Toward::Up, &places), None);
            assert_eq!(places[17].next(Toward::Down, &places), None);
            assert_eq!(places[0].next(Toward::Start, &places), None);
        }
    }

    /// They went round the open one, over what is beside it, and never came to the rest.
    #[test]
    fn the_arrows_to_the_sides_go_as_one_reads() {
        for (wide, high) in [(1208., 640.), (1888., 900.), (488., 900.)] {
            for (many, open) in [(18, None), (18, Some(OPEN)), (1, Some(OPEN)), (90, Some(OPEN))] {
                let hung = wall(wide, high).hang(many, open);
                let places: Vec<Place> = hung.posters.iter().copied().chain(hung.open).collect();
                let mut lines: Vec<usize> = (0..places.len()).collect();
                let read = |nth: usize| (places[nth].y.round(), places[nth].x);
                lines.sort_by(|one, other| read(*one).partial_cmp(&read(*other)).expect("they are numbers"));
                for pair in lines.windows(2) {
                    let (one, other) = (pair[0], pair[1]);
                    assert_eq!(places[one].next(Toward::End, &places), Some(other), "{many} in {wide}");
                    assert_eq!(
                        places[other].next(Toward::Start, &places),
                        Some(one),
                        "{many} in {wide}"
                    );
                }
                let last = lines[lines.len() - 1];
                assert_eq!(places[last].next(Toward::End, &places), None);
                // The others hang in their order.
                let others = lines.iter().copied().filter(|nth| *nth < many);
                assert_eq!(others.collect::<Vec<_>>(), (0..many).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn on_a_narrow_wall_the_open_one_has_the_first_row_alone() {
        // Its words are under it where that is seen at once, and beside it where it isn't.
        for (high, is_wide) in [(300., true), (900., false)] {
            for many in [1, 18] {
                let hung = wall(488., high).hang(many, Some(OPEN));
                let open = hung.open.expect("one is open");
                assert!((open.wide - 488.).abs() < f32::EPSILON && open.high <= high, "{open:?}");
                assert_eq!(OPEN.is_wide(open), is_wide, "{open:?}");
                assert!(hung.posters.iter().all(|place| place.y >= open.high), "{open:?}");
            }
        }
        // One other has all that is left.
        let hung = wall(488., 900.).hang(1, Some(OPEN));
        assert!((hung.high - 900.).abs() < 1., "{hung:?}");
    }

    #[test]
    fn a_few_never_leave_most_of_the_wall_bare() {
        // Windows of which the open one leaves too little beside it for one or two others.
        for (many, wide, high) in [
            (1, 821., 804.),
            (1, 821., 696.),
            (1, 868., 792.),
            (1, 1030., 700.),
            (2, 821., 1284.),
        ] {
            let wall = wall(wide, high);
            let hung = wall.hang(many, Some(OPEN));
            is_tidy(&hung, wall);
            let open = hung.open.expect("one is open");
            assert!(hung.high > high * 0.8, "{many} in {wall:?}: {}", hung.high);
            assert!(open.wide > wide * 0.5, "{many} in {wall:?}: {open:?}");
        }
    }

    #[test]
    fn the_open_one_hangs_alone_where_there_is_no_other() {
        for (wide, high) in [(488., 230.), (1208., 640.), (2528., 1330.)] {
            let hung = wall(wide, high).hang(0, Some(OPEN));
            let open = hung.open.expect("one is open");
            assert!((open.wide - wide).abs() < f32::EPSILON && open.high <= high, "{open:?}");
            assert!(OPEN.is_wide(open), "{open:?}");
        }
        // Among others its words are always under it.
        let open = wall(1208., 640.).hang(18, Some(OPEN)).open.expect("one is open");
        assert!(!OPEN.is_wide(open), "{open:?}");
    }
}
