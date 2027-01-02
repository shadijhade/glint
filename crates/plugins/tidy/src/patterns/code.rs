//! Looks for what a pattern means, one step after another. Where there are several ways, it remembers the others and goes back
//! to them.

use super::begins::Begins;
use super::parse::{Node, Parsed};
use super::sets::{ASCII, Case, Letter, Set, is_line_end, is_word, plain};
use std::ops::Range;

/// Where something begins and ends, if it is there.
pub(super) type Ends = Option<(usize, usize)>;

/// One step.
#[derive(Debug)]
enum Step {
    /// This letter has to be here, as it is compared.
    Letter(u32, Case),
    Any(bool),
    /// One of a set, by its number.
    Set(usize),
    Begin(bool),
    End(bool),
    Edge {
        is_not: bool,
        has_more: bool,
    },
    /// Writes down where we are.
    Mark(usize),
    /// Forgets what is written down in these places.
    Forget(Range<usize>),
    GoTo(usize),
    /// Goes on, and to the other step if that leads to nothing. What is next can only begin as the list of that says it with
    /// this number.
    Or(usize, usize),
    /// What one of these groups has found has to be here once more.
    Again(Vec<usize>, Case),
    /// What follows has to lead to [`Step::Done`], or must not. Then it goes on behind that, where we are now.
    Look {
        is_not: bool,
        behind: usize,
    },
    /// Nothing is counted yet.
    Zero(usize),
    /// Goes on into what is repeated, or behind it.
    Repeat {
        count: usize,
        least: u32,
        most: u32,
        is_lazy: bool,
        behind: usize,
    },
    /// Once more is done. It can't be for nothing when it need not be.
    Once {
        count: usize,
        begun: usize,
        least: u32,
        repeat: usize,
    },
    Done,
}

/// A step, and whether it goes back from where we are, as in `(?<=…)`.
type Way = (Step, bool);

/// The steps of a pattern.
#[derive(Debug)]
pub(super) struct Code {
    steps: Vec<Way>,
    /// Each set, with a bit for each letter of ASCII that it has.
    sets: Vec<(u128, Set)>,
    /// What each of several ways can begin with, but the last, and what all of it can.
    begins: Vec<Begins>,
    begin: Begins,
    /// How many groups it has, and how many places to write something down.
    groups: usize,
    places: usize,
}

/// Nothing is written down in a place.
const NOTHING: usize = usize::MAX;

/// So many steps are made for one text. Some patterns need more than anybody can wait for: `(a+)+$`.
const MOST_STEPS: usize = 500_000;

struct Makes {
    code: Code,
}

impl Makes {
    fn push(&mut self, step: Step, is_back: bool) -> usize {
        self.code.steps.push((step, is_back));
        self.code.steps.len() - 1
    }

    fn here(&self) -> usize {
        self.code.steps.len()
    }

    const fn place(&mut self) -> usize {
        self.code.places += 1;
        self.code.places - 1
    }

    fn add(&mut self, node: Node, is_back: bool) {
        let step = match node {
            Node::Letter(letter, case) => Step::Letter(plain(letter, case), case),
            Node::Any(has_lines) => Step::Any(has_lines),
            Node::Set(set) => {
                self.code.sets.push((set.ascii(), set));
                Step::Set(self.code.sets.len() - 1)
            }
            Node::Begin(of_lines) => Step::Begin(of_lines),
            Node::End(of_lines) => Step::End(of_lines),
            Node::Edge { is_not, has_more } => Step::Edge { is_not, has_more },
            Node::Again(groups, case) => Step::Again(groups, case),
            Node::Group(number, node) => {
                let (begin, end) = (number * 2, number * 2 + 1);
                let (first, last) = if is_back { (end, begin) } else { (begin, end) };
                self.push(Step::Mark(first), is_back);
                self.add(*node, is_back);
                Step::Mark(last)
            }
            Node::All(mut nodes) => {
                if is_back {
                    nodes.reverse();
                }
                for node in nodes {
                    self.add(node, is_back);
                }
                return;
            }
            Node::One(nodes) => return self.add_one(nodes, is_back),
            Node::Look {
                node,
                is_back: looks_back,
                is_not,
            } => {
                let look = self.push(Step::Done, is_back);
                self.add(*node, looks_back);
                self.push(Step::Done, is_back);
                let behind = self.here();
                self.code.steps[look].0 = Step::Look { is_not, behind };
                return;
            }
            Node::Repeat {
                node,
                least,
                most,
                is_lazy,
                groups,
            } => return self.add_repeated(*node, (least, most, is_lazy), groups, is_back),
        };
        self.push(step, is_back);
    }

    fn add_one(&mut self, nodes: Vec<Node>, is_back: bool) {
        let (count, mut ends) = (nodes.len(), Vec::new());
        for (number, node) in nodes.into_iter().enumerate() {
            let is_last = number + 1 == count;
            let or = (!is_last).then(|| {
                self.code.begins.push(Begins::of(&node));
                (self.push(Step::Done, is_back), self.code.begins.len() - 1)
            });
            self.add(node, is_back);
            if !is_last {
                ends.push(self.push(Step::Done, is_back));
            }
            if let Some((or, begins)) = or {
                self.code.steps[or].0 = Step::Or(self.code.steps.len(), begins);
            }
        }
        let behind = self.here();
        for end in ends {
            self.code.steps[end].0 = Step::GoTo(behind);
        }
    }

    fn add_repeated(
        &mut self,
        node: Node,
        (least, most, is_lazy): (u32, u32, bool),
        groups: Range<usize>,
        is_back: bool,
    ) {
        if most == 0 {
            return;
        }
        let (count, begun) = (self.place(), self.place());
        self.push(Step::Zero(count), is_back);
        let repeat = self.push(Step::Done, is_back);
        self.push(Step::Mark(begun), is_back);
        if !groups.is_empty() {
            self.push(Step::Forget(groups.start * 2..groups.end * 2), is_back);
        }
        self.add(node, is_back);
        self.push(
            Step::Once {
                count,
                begun,
                least,
                repeat,
            },
            is_back,
        );
        let behind = self.here();
        self.code.steps[repeat].0 = Step::Repeat {
            count,
            least,
            most,
            is_lazy,
            behind,
        };
    }
}

/// Goes through a text once.
struct Run<'a> {
    code: &'a Code,
    text: &'a [Letter],
    places: Vec<usize>,
    /// What was written down before in each place that has changed, in the order of that.
    changed: Vec<(usize, usize)>,
    /// The other ways: the step, where in the text, and how much had changed.
    ways: Vec<(usize, usize, usize)>,
    /// How many steps are left.
    left: usize,
}

impl Run<'_> {
    fn write(&mut self, place: usize, value: usize) {
        self.changed.push((place, self.places[place]));
        self.places[place] = value;
    }

    /// Takes back what has changed since so much had.
    fn undo(&mut self, changed: usize) {
        while self.changed.len() > changed {
            if let Some((place, value)) = self.changed.pop() {
                self.places[place] = value;
            }
        }
    }

    /// The letter in the way, and where we are behind it.
    fn next(&self, at: usize, is_back: bool) -> Option<(Letter, usize)> {
        let (own, behind) = if is_back {
            (at.checked_sub(1)?, at - 1)
        } else {
            (at, at + 1)
        };
        self.text.get(own).map(|letter| (*letter, behind))
    }

    /// Goes on from a step until it is done, and says where that is.
    fn goes(&mut self, mut step: usize, mut at: usize) -> Option<usize> {
        let (code, first) = (self.code, self.ways.len());
        loop {
            self.left = self.left.checked_sub(1)?;
            let (own, is_back) = &code.steps[step];
            if matches!(own, Step::Done) {
                // Nobody goes back into what is done.
                self.ways.truncate(first);
                return Some(at);
            }
            if let Some(next) = self.step(own, *is_back, step, at) {
                (step, at) = next;
                continue;
            }
            if self.ways.len() <= first {
                return None;
            }
            let (other, place, changed) = self.ways.pop()?;
            self.undo(changed);
            (step, at) = (other, place);
        }
    }

    /// Makes one step, and says which comes next and where we are then. `None` when it leads to nothing.
    fn step(&mut self, own: &Step, is_back: bool, step: usize, at: usize) -> Option<(usize, usize)> {
        let on = (step + 1, at);
        let is = |is_right: bool| is_right.then_some(on);
        match own {
            Step::Done => None,
            Step::Letter(wanted, case) => {
                let (letter, behind) = self.next(at, is_back)?;
                (letter.by(*case) == *wanted).then_some((step + 1, behind))
            }
            Step::Any(has_lines) => {
                let (letter, behind) = self.next(at, is_back)?;
                (*has_lines || !is_line_end(letter.own)).then_some((step + 1, behind))
            }
            Step::Set(number) => {
                let (letter, behind) = self.next(at, is_back)?;
                let (ascii, set) = &self.code.sets[*number];
                let has = if letter.own < ASCII {
                    (ascii >> letter.own) & 1 == 1
                } else {
                    set.has(letter)
                };
                has.then_some((step + 1, behind))
            }
            Step::Begin(of_lines) => is(at == 0 || (*of_lines && is_line_end(self.text[at - 1].own))),
            Step::End(of_lines) => is(self
                .text
                .get(at)
                .is_none_or(|letter| *of_lines && is_line_end(letter.own))),
            Step::Edge { is_not, has_more } => {
                let is_of_word = |at: Option<usize>| {
                    let letter = at.and_then(|at| self.text.get(at));
                    letter.is_some_and(|letter| is_word(letter.own, *has_more))
                };
                let is_edge = is_of_word(at.checked_sub(1)) != is_of_word(Some(at));
                is(is_edge != *is_not)
            }
            Step::Mark(place) => {
                self.write(*place, at);
                Some(on)
            }
            Step::Forget(places) => {
                for place in places.clone() {
                    if self.places[place] != NOTHING {
                        self.write(place, NOTHING);
                    }
                }
                Some(on)
            }
            Step::GoTo(other) => Some((*other, at)),
            Step::Or(..) if !is_back => Some((self.way_from(step, at), at)),
            Step::Or(other, _) => {
                self.ways.push((*other, at, self.changed.len()));
                Some(on)
            }
            Step::Again(groups, case) => self.again(groups, *case, is_back, at).map(|at| (step + 1, at)),
            Step::Look { is_not, behind } => {
                let changed = self.changed.len();
                let found = self.goes(step + 1, at);
                if self.left == 0 {
                    return None;
                }
                if *is_not || found.is_none() {
                    self.undo(changed);
                }
                (found.is_some() != *is_not).then_some((*behind, at))
            }
            Step::Zero(count) => {
                self.write(*count, 0);
                Some(on)
            }
            Step::Repeat { .. } | Step::Once { .. } => self.repeats(own, step, at),
        }
    }

    /// The first of several ways from a [`Step::Or`] on that can begin with the letter here, or the last of them. Those behind
    /// it are remembered.
    fn way_from(&mut self, mut step: usize, at: usize) -> usize {
        let (code, here) = (self.code, Begins::here(self.text, at));
        while let Some((Step::Or(other, begins), _)) = code.steps.get(step) {
            if code.begins[*begins].can_be(here) {
                self.ways.push((*other, at, self.changed.len()));
                return step + 1;
            }
            step = *other;
        }
        step
    }

    fn repeats(&mut self, own: &Step, step: usize, at: usize) -> Option<(usize, usize)> {
        let reaches = |count: usize, limit: u32| u32::try_from(count).is_ok_and(|count| count >= limit);
        match *own {
            Step::Repeat {
                count,
                least,
                most,
                is_lazy,
                behind,
            } => {
                let count = self.places[count];
                if !reaches(count, least) {
                    return Some((step + 1, at));
                }
                if reaches(count, most) {
                    return Some((behind, at));
                }
                let (first, other) = if is_lazy {
                    (behind, step + 1)
                } else {
                    (step + 1, behind)
                };
                self.ways.push((other, at, self.changed.len()));
                Some((first, at))
            }
            Step::Once {
                count,
                begun,
                least,
                repeat,
            } => {
                let done = self.places[count];
                if reaches(done, least) && self.places[begun] == at {
                    return None;
                }
                // More than can be counted is as good as that.
                self.write(count, (done + 1).min(u32::MAX as usize - 1));
                Some((repeat, at))
            }
            _ => None,
        }
    }

    /// What one of the groups has found, once more. A group that has found nothing takes nothing.
    fn again(&self, groups: &[usize], case: Case, is_back: bool, at: usize) -> Option<usize> {
        let ends = |group: &usize| ends_in(&self.places, *group);
        let Some((from, to)) = groups.iter().find_map(ends) else {
            return Some(at);
        };
        let length = to - from;
        let (begin, behind) = if is_back {
            (at.checked_sub(length)?, at - length)
        } else {
            (at, at + length)
        };
        let (own, here) = (self.text.get(from..to)?, self.text.get(begin..begin + length)?);
        let is_same = |(one, other): (&Letter, &Letter)| one.by(case) == other.by(case);
        own.iter().zip(here).all(is_same).then_some(behind)
    }
}

/// What a group has found.
fn ends_in(places: &[usize], group: usize) -> Ends {
    let (from, to) = (places[group * 2], places[group * 2 + 1]);
    (from != NOTHING && to != NOTHING).then_some((from, to))
}

impl Code {
    /// The steps of a pattern that was read.
    pub(super) fn of(parsed: Parsed) -> Self {
        let mut makes = Makes {
            code: Self {
                steps: Vec::new(),
                sets: Vec::new(),
                begins: Vec::new(),
                begin: Begins::of(&parsed.node),
                groups: parsed.groups,
                places: (parsed.groups + 1) * 2,
            },
        };
        makes.add(Node::Group(0, Box::new(parsed.node)), false);
        makes.push(Step::Done, false);
        makes.code
    }

    /// Whether there can be something in a text that it finds. It is a look at the letters, and a "no" is sure.
    pub(super) fn can_be_in(&self, text: &str) -> bool {
        self.begin.can_be_in(text)
    }

    /// What it finds first in a text from a letter on: the ends of all of it, and of each group.
    pub(super) fn find(&self, text: &[Letter], from: usize) -> Option<Vec<Ends>> {
        let mut run = Run {
            code: self,
            text,
            places: vec![NOTHING; self.places],
            changed: Vec::new(),
            ways: Vec::new(),
            left: MOST_STEPS,
        };
        let last = if self.begin.is_at_begin() { 0 } else { text.len() };
        for begin in from..=last {
            if !self.begin.can_be(Begins::here(text, begin)) {
                continue;
            }
            if run.goes(0, begin).is_some() {
                return Some((0..=self.groups).map(|group| ends_in(&run.places, group)).collect());
            }
            if run.left == 0 {
                return None;
            }
            run.undo(0);
        }
        None
    }
}
