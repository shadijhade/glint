//! Reads the source of a pattern. What is wrong there is wrong for JavaScript, too, which also takes some things without the
//! flag "u" that stand for themselves then, such as a lone `{`.

use super::sets::{Case, Class, Part, Set};
use glint_win::unicode::Property;
use std::ops::Range;

/// A part of a pattern.
#[derive(Debug)]
pub(super) enum Node {
    Letter(u32, Case),
    /// `.`, and whether it takes the ends of lines too.
    Any(bool),
    Set(Set),
    /// `^`, and whether each line has a beginning.
    Begin(bool),
    /// `$`, and whether each line has an end.
    End(bool),
    /// `\b` or `\B`, and whether two more letters are of words.
    Edge {
        is_not: bool,
        has_more: bool,
    },
    /// `(…)`, with its number.
    Group(usize, Box<Self>),
    /// `\1` or `\k<name>`: what one of these groups has found.
    Again(Vec<usize>, Case),
    /// `(?=…)`, `(?!…)`, `(?<=…)` and `(?<!…)`.
    Look {
        node: Box<Self>,
        is_back: bool,
        is_not: bool,
    },
    /// One after another.
    All(Vec<Self>),
    /// One of them.
    One(Vec<Self>),
    Repeat {
        node: Box<Self>,
        least: u32,
        most: u32,
        is_lazy: bool,
        /// The groups in it, which have nothing when it begins anew.
        groups: Range<usize>,
    },
}

/// A pattern that was read.
pub(super) struct Parsed {
    pub(super) node: Node,
    /// How many groups it has.
    pub(super) groups: usize,
    pub(super) is_by_letters: bool,
    /// What letters are compared as where their case doesn't matter, if that is so anywhere.
    pub(super) case: Case,
}

/// What `?`, `*`, `+` and `{…}` can count up to. More is no limit.
pub(super) const NO_LIMIT: u32 = u32::MAX;

/// How deep groups can be in one another.
const DEEPEST: usize = 100;

/// What the flags say where a part of the pattern stands. A group can have its own.
#[derive(Clone, Copy, Default)]
struct Flags {
    /// "i"
    any_case: bool,
    /// "m"
    lines: bool,
    /// "s"
    dots: bool,
}

/// A group with a name, and which of several ways it is in: of two that can't both have found something, each can have it.
struct Named {
    name: Vec<u32>,
    number: usize,
    ways: Vec<(usize, usize)>,
}

struct Parser {
    source: Vec<u32>,
    at: usize,
    is_by_letters: bool,
    flags: Flags,
    /// How the case of letters doesn't count, where it was met that it doesn't.
    met: Case,
    /// How many groups there are in all of it, and whether one of them has a name.
    groups: usize,
    has_names: bool,
    begun: usize,
    named: Vec<Named>,
    /// Where names are meant, by the place in the pattern of each: they can stand before their group.
    meant: Vec<Vec<u32>>,
    /// The ways that lead here: the number of each choice, and which of its ways.
    ways: Vec<(usize, usize)>,
    choices: usize,
    deep: usize,
}

const fn of(letter: char) -> u32 {
    letter as u32
}

/// Letters that mean something in a pattern.
fn is_sign(letter: u32) -> bool {
    char::from_u32(letter).is_some_and(|letter| "^$\\.*+?()[]{}|/".contains(letter))
}

fn digit(letter: Option<u32>, base: u32) -> Option<u32> {
    char::from_u32(letter?)?.to_digit(base)
}

/// What is wrong for JavaScript, too.
struct Wrong;

/// A group that a name means, before all groups are known.
const MEANT: usize = usize::MAX / 2;

/// Reads a pattern. `None` when it is wrong.
pub(super) fn parsed(source: &str, flags: &str) -> Option<Parsed> {
    let has = |flag: char| flags.contains(flag);
    let is_right = flags.chars().enumerate().all(|(at, flag)| {
        let is_first = flags.chars().take(at).all(|own| own != flag);
        is_first && "imsu".contains(flag)
    });
    if !is_right {
        return None;
    }
    let is_by_letters = has('u');
    let source: Vec<u32> = if is_by_letters {
        source.chars().map(u32::from).collect()
    } else {
        source.encode_utf16().map(u32::from).collect()
    };
    let (groups, has_names) = groups_in(&source);
    let mut parser = Parser {
        source,
        at: 0,
        is_by_letters,
        flags: Flags {
            any_case: has('i'),
            lines: has('m'),
            dots: has('s'),
        },
        met: Case::Counts,
        groups,
        has_names,
        begun: 0,
        named: Vec::new(),
        meant: Vec::new(),
        ways: Vec::new(),
        choices: 0,
        deep: 0,
    };
    let mut node = parser.one()?;
    if parser.at < parser.source.len() {
        // A `)` that closes nothing.
        return None;
    }
    let meant: Option<Vec<Vec<usize>>> = parser
        .meant
        .iter()
        .map(|name| {
            let numbers: Vec<usize> = parser
                .named
                .iter()
                .filter(|own| own.name == *name)
                .map(|own| own.number)
                .collect();
            (!numbers.is_empty()).then_some(numbers)
        })
        .collect();
    name_groups(&mut node, &meant?);
    Some(Parsed {
        node,
        groups,
        is_by_letters,
        case: parser.met,
    })
}

/// Puts the numbers of groups in the place of their names.
fn name_groups(node: &mut Node, meant: &[Vec<usize>]) {
    match node {
        Node::Again(groups, _) => {
            if let [number] = groups[..]
                && let Some(named) = number.checked_sub(MEANT).and_then(|at| meant.get(at))
            {
                groups.clone_from(named);
            }
        }
        Node::Group(_, node) | Node::Look { node, .. } | Node::Repeat { node, .. } => name_groups(node, meant),
        Node::All(nodes) | Node::One(nodes) => {
            for node in nodes {
                name_groups(node, meant);
            }
        }
        _ => {}
    }
}

/// How many groups a pattern has, and whether one of them has a name.
fn groups_in(source: &[u32]) -> (usize, bool) {
    let (mut at, mut count, mut has_names, mut is_in_set) = (0, 0, false, false);
    while let Some(letter) = source.get(at) {
        let next = |more: usize| source.get(at + more).copied();
        match *letter {
            letter if letter == of('\\') => at += 1,
            letter if letter == of('[') => is_in_set = true,
            letter if letter == of(']') => is_in_set = false,
            letter if letter == of('(') && !is_in_set => {
                let is_named = next(1) == Some(of('?'))
                    && next(2) == Some(of('<'))
                    && next(3) != Some(of('='))
                    && next(3) != Some(of('!'));
                has_names |= is_named;
                count += usize::from(is_named || next(1) != Some(of('?')));
            }
            _ => {}
        }
        at += 1;
    }
    (count, has_names)
}

impl Parser {
    fn peek(&self, ahead: usize) -> Option<u32> {
        self.source.get(self.at + ahead).copied()
    }

    fn is_at(&self, text: &str) -> bool {
        let mut ahead = 0;
        text.chars().all(|letter| {
            ahead += 1;
            self.peek(ahead - 1) == Some(of(letter))
        })
    }

    /// Goes on behind this text if it is here.
    fn takes(&mut self, text: &str) -> bool {
        let is_here = self.is_at(text);
        if is_here {
            self.at += text.len();
        }
        is_here
    }

    const fn case(&mut self) -> Case {
        if !self.flags.any_case {
            return Case::Counts;
        }
        self.met = if self.is_by_letters {
            Case::ByFolding
        } else {
            Case::ByCapitals
        };
        self.met
    }

    const fn words(&self) -> Class {
        Class::Words(self.flags.any_case && self.is_by_letters)
    }

    /// `a|b|c`
    fn one(&mut self) -> Option<Node> {
        self.deep += 1;
        if self.deep > DEEPEST {
            return None;
        }
        let choice = self.choices;
        self.choices += 1;
        let mut each = Vec::new();
        loop {
            self.ways.push((choice, each.len()));
            each.push(self.all()?);
            self.ways.pop();
            if !self.takes("|") {
                break;
            }
        }
        self.deep -= 1;
        Some(if each.len() == 1 { each.pop()? } else { Node::One(each) })
    }

    /// `abc`
    fn all(&mut self) -> Option<Node> {
        let mut each = Vec::new();
        while self.at < self.source.len() && !self.is_at("|") && !self.is_at(")") {
            let begun = self.begun;
            let (node, can_repeat) = self.part()?;
            each.push(if can_repeat { self.repeated(node, begun)? } else { node });
        }
        Some(Node::All(each))
    }

    /// One part, and whether it can be repeated.
    fn part(&mut self) -> Option<(Node, bool)> {
        let letter = self.peek(0)?;
        let node = match char::from_u32(letter) {
            Some('^') => {
                self.at += 1;
                return Some((Node::Begin(self.flags.lines), false));
            }
            Some('$') => {
                self.at += 1;
                return Some((Node::End(self.flags.lines), false));
            }
            Some('\\') if self.is_at("\\b") || self.is_at("\\B") => {
                let is_not = self.is_at("\\B");
                self.at += 2;
                let has_more = self.words() == Class::Words(true);
                return Some((Node::Edge { is_not, has_more }, false));
            }
            Some('(') => return self.group(),
            // Nothing is there to be repeated.
            Some('*' | '+' | '?') => return None,
            Some('{') if self.is_by_letters || self.count().ok()?.is_some() => return None,
            Some('}' | ']') if self.is_by_letters => return None,
            Some('.') => {
                self.at += 1;
                Node::Any(self.flags.dots)
            }
            Some('[') => self.set()?,
            Some('\\') => self.escaped()?,
            _ => {
                self.at += 1;
                Node::Letter(letter, self.case())
            }
        };
        Some((node, true))
    }

    /// The number in front of here, if there is one.
    fn digits(&mut self) -> Option<u32> {
        digit(self.peek(0), 10)?;
        let mut number = 0_u32;
        while let Some(digit) = digit(self.peek(0), 10) {
            number = number.saturating_mul(10).saturating_add(digit);
            self.at += 1;
        }
        Some(number)
    }

    /// `{2}`, `{2,}` or `{2,5}`, if that is here.
    fn count(&mut self) -> Result<Option<(u32, u32)>, Wrong> {
        let begin = self.at;
        let counted = self.takes("{").then(|| {
            let least = self.digits()?;
            let most = if self.takes(",") {
                if self.is_at("}") { NO_LIMIT } else { self.digits()? }
            } else {
                least
            };
            self.takes("}").then_some((least, most))
        });
        let counted = counted.flatten();
        if counted.is_none() {
            self.at = begin;
        }
        match counted {
            Some((least, most)) if most < least => Err(Wrong),
            counted => Ok(counted),
        }
    }

    /// The same part with how often it can be there, if that is said behind it.
    fn repeated(&mut self, node: Node, begun: usize) -> Option<Node> {
        let (least, most) = match self.peek(0).and_then(char::from_u32) {
            Some('*') => (0, NO_LIMIT),
            Some('+') => (1, NO_LIMIT),
            Some('?') => (0, 1),
            Some('{') => match self.count().ok()? {
                Some(count) => {
                    // The count itself is behind us, and the other signs aren't yet.
                    self.at -= 1;
                    count
                }
                None if self.is_by_letters => return None,
                None => return Some(node),
            },
            _ => return Some(node),
        };
        self.at += 1;
        let is_lazy = self.takes("?");
        Some(Node::Repeat {
            node: Box::new(node),
            least,
            most,
            is_lazy,
            groups: begun + 1..self.begun + 1,
        })
    }

    fn group(&mut self) -> Option<(Node, bool)> {
        let looks = [
            ("(?=", false, false),
            ("(?!", false, true),
            ("(?<=", true, false),
            ("(?<!", true, true),
        ];
        for (begin, is_back, is_not) in looks {
            if self.takes(begin) {
                let node = Box::new(self.one()?);
                let can_repeat = !is_back && !self.is_by_letters;
                return self
                    .takes(")")
                    .then_some((Node::Look { node, is_back, is_not }, can_repeat));
            }
        }
        if self.takes("(?<") {
            let name = self.name()?;
            return self.numbered(Some(name));
        }
        if !self.takes("(?") {
            self.at += 1;
            return self.numbered(None);
        }
        let flags = self.flags;
        self.flags = self.own_flags()?;
        let node = self.one()?;
        self.flags = flags;
        self.takes(")").then_some((node, true))
    }

    /// What is in a group that has a number, and maybe a name.
    fn numbered(&mut self, name: Option<Vec<u32>>) -> Option<(Node, bool)> {
        self.begun += 1;
        let number = self.begun;
        if let Some(name) = name {
            // Two of them can only have one name when they are in two ways of one choice.
            let can_both_be = |own: &Named| {
                let is_apart =
                    |(choice, way): &(usize, usize)| self.ways.iter().any(|(other, its)| other == choice && its != way);
                !own.ways.iter().any(is_apart)
            };
            if self.named.iter().any(|own| own.name == name && can_both_be(own)) {
                return None;
            }
            let ways = self.ways.clone();
            self.named.push(Named { name, number, ways });
        }
        let node = Box::new(self.one()?);
        self.takes(")").then_some((Node::Group(number, node), true))
    }

    /// The flags of a group: `(?i-s:`, of which `(?` is behind us.
    fn own_flags(&mut self) -> Option<Flags> {
        let (mut flags, mut is_off, mut seen) = (self.flags, false, String::new());
        loop {
            let letter = char::from_u32(self.peek(0)?)?;
            self.at += 1;
            match letter {
                // `(?-:` says nothing, and isn't allowed for that.
                ':' => return (!is_off || !seen.is_empty()).then_some(flags),
                '-' if !is_off => is_off = true,
                'i' | 'm' | 's' if !seen.contains(letter) => {
                    seen.push(letter);
                    let flag = match letter {
                        'i' => &mut flags.any_case,
                        'm' => &mut flags.lines,
                        _ => &mut flags.dots,
                    };
                    *flag = !is_off;
                }
                _ => return None,
            }
        }
    }

    /// A name of a group and the `>` behind it.
    fn name(&mut self) -> Option<Vec<u32>> {
        let mut name = Vec::new();
        loop {
            let mut letter = self.peek(0)?;
            self.at += 1;
            if letter == of('>') {
                return (!name.is_empty()).then_some(name);
            }
            if letter == of('\\') {
                if !self.takes("u") {
                    return None;
                }
                letter = self.number_of_letter(true)?;
            } else if let Some(whole) = self.whole(letter) {
                letter = whole;
            }
            let own = char::from_u32(letter)?;
            let is_first =
                own == '$' || own == '_' || Property::of("ID_Start", None).is_some_and(|all| all.is_of(letter));
            let is_later = matches!(own, '\u{200c}' | '\u{200d}')
                || Property::of("ID_Continue", None).is_some_and(|all| all.is_of(letter));
            if !(is_first || (is_later && !name.is_empty())) {
                return None;
            }
            name.push(letter);
        }
    }

    /// The letter of which this is the first half, if the other one is here. Goes on behind it.
    fn whole(&mut self, half: u32) -> Option<u32> {
        let other = self.peek(0).filter(|other| (0xdc00..=0xdfff).contains(other))?;
        if !(0xd800..=0xdbff).contains(&half) {
            return None;
        }
        self.at += 1;
        Some(0x1_0000 + ((half - 0xd800) << 10) + (other - 0xdc00))
    }

    /// What is behind a `\` outside of a set.
    fn escaped(&mut self) -> Option<Node> {
        let letter = self.peek(1)?;
        if let Some(digit) = digit(Some(letter), 10).filter(|digit| *digit > 0) {
            if let Some(number) = self.group_meant() {
                return Some(Node::Again(vec![number], self.case()));
            }
            if self.is_by_letters {
                return None;
            }
            if digit > 7 {
                self.at += 2;
                return Some(Node::Letter(letter, self.case()));
            }
        }
        if letter == of('k') && (self.is_by_letters || self.has_names) {
            self.at += 2;
            if !self.takes("<") {
                return None;
            }
            let name = self.name()?;
            self.meant.push(name);
            return Some(Node::Again(vec![MEANT + self.meant.len() - 1], self.case()));
        }
        if let Some(part) = self.class().ok()? {
            return Some(Node::Set(Set {
                parts: vec![part],
                is_not: false,
                case: self.case(),
            }));
        }
        let letter = self.letter(false)?;
        Some(Node::Letter(letter, self.case()))
    }

    /// The number of a group behind a `\`, if there is one with that.
    fn group_meant(&mut self) -> Option<usize> {
        let begin = self.at;
        self.at += 1;
        let number = self.digits().and_then(|number| usize::try_from(number).ok());
        let number = number.filter(|number| *number <= self.groups);
        if number.is_none() {
            self.at = begin;
        }
        number
    }

    /// The class that is here, if one is: `\d`, `\W`, `\p{…}`.
    fn class(&mut self) -> Result<Option<Part>, Wrong> {
        let letter = self.peek(1).and_then(char::from_u32);
        let class = match letter.map(|letter| letter.to_ascii_lowercase()) {
            Some('d') => Class::Digits,
            Some('s') => Class::Spaces,
            Some('w') => self.words(),
            Some('p') if self.is_by_letters => {
                let is_not = letter == Some('P');
                self.at += 2;
                let (class, is_other) = self.property().ok_or(Wrong)?;
                let is_not = is_not != is_other;
                return Ok(Some(Part::Class { class, is_not }));
            }
            _ => return Ok(None),
        };
        self.at += 2;
        let is_not = letter.is_some_and(|letter| letter.is_ascii_uppercase());
        Ok(Some(Part::Class { class, is_not }))
    }

    /// `{Script=Greek}`: the class, and whether all letters are meant but those.
    fn property(&mut self) -> Option<(Class, bool)> {
        if !self.takes("{") {
            return None;
        }
        let mut text = String::new();
        loop {
            let letter = char::from_u32(self.peek(0)?)?;
            self.at += 1;
            match letter {
                '}' => break,
                'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '=' => text.push(letter),
                _ => return None,
            }
        }
        let (name, value) = match text.split_once('=') {
            Some((_, "")) => return None,
            Some((name, value)) => (name, Some(value)),
            None => (&*text, None),
        };
        match (name, value) {
            ("Any", None) => Some((Class::Any, false)),
            ("ASCII", None) => Some((Class::Ascii, false)),
            ("Assigned", None) => Property::of("Cn", None).map(|unassigned| (Class::Of(unassigned), true)),
            _ => Property::of(name, value).map(|property| (Class::Of(property), false)),
        }
    }

    /// The letter that stands behind a `\`, in a set or outside of one.
    fn letter(&mut self, is_in_set: bool) -> Option<u32> {
        let letter = self.peek(1)?;
        self.at += 2;
        let own = char::from_u32(letter);
        let value = match own {
            Some('f') => 0x0c,
            Some('n') => 0x0a,
            Some('r') => 0x0d,
            Some('t') => 0x09,
            Some('v') => 0x0b,
            Some('c') => return self.control(is_in_set),
            Some('0'..='7') => {
                let is_zero = letter == of('0') && digit(self.peek(0), 10).is_none();
                if self.is_by_letters {
                    return is_zero.then_some(0);
                }
                self.octal(letter - of('0'))
            }
            Some('x') => {
                let value = digit(self.peek(0), 16).zip(digit(self.peek(1), 16));
                match value {
                    Some((first, second)) => {
                        self.at += 2;
                        first * 16 + second
                    }
                    None if self.is_by_letters => return None,
                    None => letter,
                }
            }
            Some('u') => match self.number_of_letter(self.is_by_letters) {
                Some(value) => value,
                None if self.is_by_letters => return None,
                None => letter,
            },
            _ if self.is_by_letters => {
                let is_right = is_sign(letter) || (is_in_set && letter == of('-'));
                return is_right.then_some(letter);
            }
            Some('k') if self.has_names => return None,
            _ => letter,
        };
        Some(value)
    }

    /// `\cJ`, of which `\c` is behind us.
    fn control(&mut self, is_in_set: bool) -> Option<u32> {
        let letter = self.peek(0).and_then(char::from_u32);
        let is_right = letter.is_some_and(|letter| {
            let is_more = letter.is_ascii_digit() || letter == '_';
            letter.is_ascii_alphabetic() || (is_in_set && !self.is_by_letters && is_more)
        });
        if let Some(letter) = letter.filter(|_| is_right) {
            self.at += 1;
            return Some(of(letter) & 0x1f);
        }
        if self.is_by_letters {
            return None;
        }
        // It is the `\` itself then, and the "c" comes next.
        self.at -= 1;
        Some(of('\\'))
    }

    /// Up to three digits below 256, of which the first is behind us.
    fn octal(&mut self, first: u32) -> u32 {
        let mut value = first;
        for most in [8, 32] {
            let Some(digit) = digit(self.peek(0), 8).filter(|_| value < most) else {
                break;
            };
            value = value * 8 + digit;
            self.at += 1;
        }
        value
    }

    fn hex(&mut self) -> Option<u32> {
        let mut value = 0;
        for ahead in 0..4 {
            value = value * 16 + digit(self.peek(ahead), 16)?;
        }
        self.at += 4;
        Some(value)
    }

    /// The letter with a number: what is behind `\u`. Nothing is taken when it is wrong.
    fn number_of_letter(&mut self, is_by_letters: bool) -> Option<u32> {
        let begin = self.at;
        if is_by_letters && self.takes("{") {
            let (mut value, mut count) = (0_u32, 0);
            while let Some(digit) = digit(self.peek(0), 16) {
                value = value.saturating_mul(16).saturating_add(digit);
                (self.at, count) = (self.at + 1, count + 1);
            }
            let is_right = count > 0 && value <= 0x0010_ffff && self.takes("}");
            if !is_right {
                self.at = begin;
            }
            return is_right.then_some(value);
        }
        let first = self.hex()?;
        if is_by_letters && (0xd800..=0xdbff).contains(&first) {
            let behind = self.at;
            let second = self.takes("\\u").then(|| self.hex()).flatten();
            if let Some(second) = second.filter(|second| (0xdc00..=0xdfff).contains(second)) {
                return Some(0x1_0000 + ((first - 0xd800) << 10) + (second - 0xdc00));
            }
            self.at = behind;
        }
        Some(first)
    }

    /// `[a-z\d]`
    fn set(&mut self) -> Option<Node> {
        self.at += 1;
        let is_not = self.takes("^");
        let mut parts = Vec::new();
        loop {
            if self.takes("]") {
                break;
            }
            let first = self.in_set()?;
            if !self.takes("-") {
                parts.push(first);
                continue;
            }
            if self.is_at("]") {
                parts.extend([first, Part::Letters(of('-'), of('-'))]);
                continue;
            }
            let last = self.in_set()?;
            match (first, last) {
                (Part::Letters(from, _), Part::Letters(to, _)) if from <= to => parts.push(Part::Letters(from, to)),
                (Part::Letters(..), Part::Letters(..)) => return None,
                _ if self.is_by_letters => return None,
                // A class isn't the end of anything, and the `-` stands for itself.
                _ => parts.extend([first, Part::Letters(of('-'), of('-')), last]),
            }
        }
        Some(Node::Set(Set {
            parts,
            is_not,
            case: self.case(),
        }))
    }

    /// A letter or a class in a set.
    fn in_set(&mut self) -> Option<Part> {
        let mut letter = self.peek(0)?;
        if letter != of('\\') {
            self.at += 1;
        } else if let Some(class) = self.class().ok()? {
            return Some(class);
        } else if self.takes("\\b") {
            letter = 0x08;
        } else {
            letter = self.letter(true)?;
        }
        Some(Part::Letters(letter, letter))
    }
}
