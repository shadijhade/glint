//! What the parts of a drawing have to do with each other: what refers to what, which of them are ever seen, and what
//! each has from the one it is in. A reference that comes back to where it is from is cut here: what draws a file can
//! go round in that circle forever.

use super::DrawingError;
use super::kinds::Kind;
use super::measure::{boxes, can_be_drawn, settle_regions, settle_turns};
use super::numbers::rounded;
use super::paint::Flat;
use super::parts::{Coat, Part};
use super::place::View;
use crate::style::Color;
use std::collections::HashMap;

/// The most colors in a gradient. Each is looked at for each point that is painted in it.
const MOST_STOPS: usize = 100;

/// Whether a part stays in the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stay {
    /// It goes, and all that is in it.
    Gone,
    /// It is never drawn, but something in it is drawn elsewhere.
    Shell,
    /// It stays.
    Whole,
}

/// What there is to see of a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shows {
    /// Nothing.
    Nothing,
    /// The place for a sign.
    Mark,
    /// A shape.
    Shape,
}

/// How a part looks for the paint it has and that of what it is in.
#[derive(Debug, Clone, Copy)]
struct Worn {
    /// Whether it has a paint. `None` where that can't be known: it is drawn elsewhere too, in the paint of there.
    painted: Option<bool>,
    /// How much there is of the color itself.
    color: f64,
    /// How much of it is let through.
    share: f64,
}

/// Settles what the parts of a drawing that shows `view` have to do with each other, and says which of them stay.
///
/// # Errors
///
/// [`DrawingError::Empty`] when nothing of it can be seen, [`DrawingError::NotShapes`] when a shape is painted in
/// something that isn't one, and [`DrawingError::TooBig`] when it takes too much to draw.
pub(super) fn settle(parts: &mut [Part], view: View) -> Result<Vec<Stay>, DrawingError> {
    find(parts);
    settle_sizes(parts);
    settle_outlines(parts);
    let inside = inside(parts);
    let order = order(parts, &inside);
    settle_turns(parts, &inside, &order, view);
    settle_paints(parts, &inside, &order)?;
    let shows = shows(parts, &inside, &order);
    if shows.first() != Some(&Shows::Shape) {
        return Err(DrawingError::Empty);
    }
    let mut stay = stay(parts, &inside, &shows);
    // A sign goes to one place: the first that is drawn. A frame has one middle in the same way.
    for kind in [Kind::Mark, Kind::Slice] {
        let marks = parts.iter().zip(&mut stay).filter(|(part, _)| part.kind == kind);
        for (_, stay) in marks.filter(|(_, stay)| **stay == Stay::Whole).skip(1) {
            *stay = Stay::Gone;
        }
    }
    let patterned = |part: &Part| {
        let paints = [&part.fill, &part.stroke];
        paints
            .iter()
            .any(|coat| coat.gradient.to.is_some_and(|to| parts[to].kind == Kind::Pattern))
    };
    if parts
        .iter()
        .zip(&stay)
        .any(|(part, stay)| *stay == Stay::Whole && patterned(part))
    {
        return Err(DrawingError::NotShapes);
    }
    // Where a sign goes there is nothing when the drawing has none.
    let all = parts.iter().zip(&stay);
    let there: Vec<bool> = all
        .map(|(part, stay)| *stay == Stay::Whole && !matches!(part.kind, Kind::Mark | Kind::Slice))
        .collect();
    let boxes = boxes(parts, &inside, &order, &there, view);
    settle_regions(parts, &there, &boxes);
    if !can_be_drawn(parts, &inside, &order, &stay, &boxes, view) {
        return Err(DrawingError::TooBig);
    }
    settle_black(parts, &inside, &order, &stay);
    settle_shares(parts, &stay);
    Ok(stay)
}

/// Finds the parts that the others refer to. One that isn't there, or isn't of the kind it would have to be, is
/// nothing.
fn find(parts: &mut [Part]) {
    let mut named: HashMap<String, usize> = HashMap::new();
    for (index, part) in parts.iter_mut().enumerate() {
        named.extend(part.id.take().map(|id| (id, index)));
    }
    let kinds: Vec<Kind> = parts.iter().map(|part| part.kind).collect();
    for part in parts {
        let gradient = part.kind.is_gradient();
        let again = move |kind: Kind| {
            if gradient {
                kind.is_gradient()
            } else {
                kind.is_shape() || matches!(kind, Kind::Group | Kind::Symbol | Kind::Use)
            }
        };
        let paints = |kind: Kind| kind.is_gradient() || kind == Kind::Pattern;
        let fits: [&dyn Fn(Kind) -> bool; 5] = [
            &again,
            &|kind| kind == Kind::Clip,
            &|kind| kind == Kind::Mask,
            &paints,
            &paints,
        ];
        for (link, fits) in part.links_mut().into_iter().zip(fits) {
            let to = link.id.take().and_then(|id| named.get(&id).copied());
            link.to = to.filter(|to| fits(kinds[*to]));
        }
    }
}

/// Settles how large each part is that is drawn again. A symbol that says so itself is as large as that where nothing
/// else is said, and what makes a picture only looks for it there. Nothing but a symbol goes by a size, and one without
/// any room isn't drawn.
fn settle_sizes(parts: &mut [Part]) {
    const SIDES: [&str; 2] = ["width", "height"];
    for index in 0..parts.len() {
        let Some(to) = parts[index].again() else {
            continue;
        };
        for side in SIDES {
            let symbol = parts[to].kind == Kind::Symbol;
            if !symbol || parts[index].said(side).is_empty() {
                let size = parts[to].said(side).to_owned();
                parts[index].say(side, if symbol { size } else { String::new() });
            }
        }
        if parts[index].is_flat(SIDES) {
            parts[index].href.to = None;
        }
    }
    for symbol in parts.iter_mut().filter(|part| part.kind == Kind::Symbol) {
        for side in SIDES {
            symbol.say(side, String::new());
        }
    }
}

/// Leaves only the outline of each part that others are cut to, unless it is drawn as it is elsewhere.
fn settle_outlines(parts: &mut [Part]) {
    let again = again(parts);
    let clips: Vec<bool> = parts.iter().map(|part| clips(parts, part)).collect();
    for ((part, clips), again) in parts.iter_mut().zip(clips).zip(again) {
        if clips && !again {
            part.keep_outline();
        }
    }
}

/// Whether others are cut to `part`, one of `parts`.
fn clips(parts: &[Part], part: &Part) -> bool {
    part.kind.is_drawn() && part.within.is_some_and(|within| parts[within].kind == Kind::Clip)
}

/// Which parts another draws again, or goes on from.
fn again(parts: &[Part]) -> Vec<bool> {
    let mut again = vec![false; parts.len()];
    for to in parts.iter().filter_map(|part| part.href.to) {
        again[to] = true;
    }
    again
}

/// The parts in each part.
pub(super) fn inside(parts: &[Part]) -> Vec<Vec<usize>> {
    let mut inside = vec![Vec::new(); parts.len()];
    for (index, part) in parts.iter().enumerate() {
        if let Some(within) = part.within {
            inside[within].push(index);
        }
    }
    inside
}

/// All the parts, each after those in it and those it refers to. A reference that leads back to where it comes from is
/// cut on the way, so that there is no circle left.
fn order(parts: &mut [Part], inside: &[Vec<usize>]) -> Vec<usize> {
    /// How far the walk is with a part.
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        /// It wasn't come to yet.
        Not,
        /// It leads to where the walk is.
        OnTheWay,
        /// All it leads to was walked through.
        Done,
    }
    let mut order = Vec::with_capacity(parts.len());
    let mut seen = vec![Seen::Not; parts.len()];
    // The parts on the way from the outermost, each with how many of those it leads to were looked at.
    let mut way = vec![(0, 0)];
    while let Some((part, step)) = way.last_mut() {
        let (part, now) = (*part, *step);
        *step += 1;
        seen[part] = Seen::OnTheWay;
        let links = parts[part].links_mut();
        let count = links.len();
        let next = if now < count {
            let link = links.into_iter().nth(now).filter(|link| link.to.is_some());
            let Some(link) = link else {
                continue;
            };
            if link.to.is_some_and(|to| seen[to] == Seen::OnTheWay) {
                link.to = None;
            }
            link.to
        } else if let Some(child) = inside[part].get(now - count) {
            Some(*child)
        } else {
            seen[part] = Seen::Done;
            order.push(part);
            way.pop();
            None
        };
        way.extend(next.filter(|next| seen[*next] == Seen::Not).map(|next| (next, 0)));
    }
    order
}

/// Settles the paints: a gradient that has no color in it paints nothing, whatever is said to go in the place of one
/// that isn't there.
///
/// # Errors
///
/// [`DrawingError::TooBig`] for a gradient of too many colors.
fn settle_paints(parts: &mut [Part], inside: &[Vec<usize>], order: &[usize]) -> Result<(), DrawingError> {
    // How many colors each gradient has, or the one it goes on from.
    let mut stops = vec![0; parts.len()];
    for &index in order {
        let part = &parts[index];
        stops[index] = match (part.kind, inside[index].len()) {
            // What it is painted in is no drawing, which is told where it is seen.
            (Kind::Pattern, _) => 1,
            (Kind::Linear | Kind::Radial, 0) => part.href.to.map_or(0, |from| stops[from]),
            (Kind::Linear | Kind::Radial, own) => own,
            _ => 0,
        };
        if stops[index] > MOST_STOPS {
            return Err(DrawingError::TooBig);
        }
    }
    for part in parts {
        for coat in [&mut part.fill, &mut part.stroke] {
            if let Some(to) = coat.gradient.to {
                let has_color = stops[to] > 0;
                coat.gradient.to = has_color.then_some(to);
                coat.flat = (!has_color).then_some(Flat::Nothing);
            }
        }
    }
    Ok(())
}

/// What there is to see of each part.
fn shows(parts: &[Part], inside: &[Vec<usize>], order: &[usize]) -> Vec<Shows> {
    let again = again(parts);
    let painted = painted(parts, &again);
    let mut shows = vec![Shows::Nothing; parts.len()];
    for &index in order {
        let part = &parts[index];
        // What cuts another to its shape does so without a paint, and where nothing of it is seen too.
        let clips = clips(parts, part);
        let is_nothing = |to: Option<usize>| to.is_some_and(|to| shows[to] == Shows::Nothing);
        let is_faded = |part: &Part| is_nothing(part.mask.to) || part.said("opacity") == "0";
        let of_all = |all: &[usize]| {
            let drawn = all.iter().filter(|child| parts[**child].kind.is_drawn());
            drawn.map(|child| shows[*child]).max().unwrap_or(Shows::Nothing)
        };
        shows[index] = match part.kind {
            _ if is_nothing(part.clip.to) || (!clips && is_faded(part)) => Shows::Nothing,
            Kind::Mask if part.is_flat(["width", "height"]) => Shows::Nothing,
            Kind::Mark | Kind::Slice => Shows::Mark,
            Kind::Stop | Kind::Linear | Kind::Radial => Shows::Shape,
            Kind::Defs | Kind::Hidden => Shows::Nothing,
            Kind::Use => {
                let drawn = part.href.to.filter(|to| !is_faded(&parts[*to]));
                drawn.map_or(Shows::Nothing, |to| shows[to])
            }
            kind if kind.is_shape() => {
                // What is drawn elsewhere can have a paint there.
                if clips || again[index] || painted[index] {
                    Shows::Shape
                } else {
                    Shows::Nothing
                }
            }
            _ => of_all(&inside[index]),
        };
    }
    shows
}

/// Whether each part has a paint that shows, or could have one where it is drawn again.
fn painted(parts: &[Part], again: &[bool]) -> Vec<bool> {
    let mut worn: Vec<[Worn; 2]> = Vec::with_capacity(parts.len());
    for (part, again) in parts.iter().zip(again) {
        // Without a word shapes are filled in black, and their lines aren't drawn.
        let mut above = part.within.map_or_else(
            || {
                [true, false].map(|painted| Worn {
                    painted: Some(painted),
                    color: 1.,
                    share: 1.,
                })
            },
            |within| worn[within],
        );
        if *again || part.kind == Kind::Symbol {
            for worn in &mut above {
                worn.painted = None;
            }
        }
        let [fill, stroke] = above;
        worn.push([part.fill.worn(fill), part.stroke.worn(stroke)]);
    }
    let shows = |worn: Worn| worn.painted != Some(false) && worn.whole() > 0.;
    let both = parts.iter().zip(worn);
    both.map(|(part, [fill, stroke])| (part.kind != Kind::Line && shows(fill)) || shows(stroke))
        .collect()
}

impl Worn {
    /// How much of the paint there is in the end.
    fn whole(self) -> f64 {
        rounded(self.color * self.share)
    }
}

impl Coat {
    /// How this looks on a part that is in one with `above`.
    fn worn(&self, above: Worn) -> Worn {
        let own = match (self.gradient.to, self.flat) {
            (Some(_), _) => Some((true, 1.)),
            (None, Some(flat)) => Some((flat != Flat::Nothing, flat.share())),
            (None, None) => None,
        };
        let share = self.share.unwrap_or(above.share);
        match own {
            Some((painted, color)) => Worn {
                painted: Some(painted),
                color,
                share,
            },
            None => Worn { share, ..above },
        }
    }
}

/// Which parts stay: those that are drawn from the outermost on, those that these refer to, and of what those are in as
/// much as holds them.
fn stay(parts: &[Part], inside: &[Vec<usize>], shows: &[Shows]) -> Vec<Stay> {
    let mut stay = vec![Stay::Gone; parts.len()];
    let mut next = vec![0];
    while let Some(index) = next.pop() {
        if std::mem::replace(&mut stay[index], Stay::Whole) == Stay::Whole {
            continue;
        }
        let part = &parts[index];
        next.extend(part.links().iter().filter_map(|link| link.to));
        let drawn = |child: &usize| {
            let kind = parts[*child].kind;
            shows[*child] != Shows::Nothing && (kind.is_drawn() || kind == Kind::Stop)
        };
        next.extend(inside[index].iter().copied().filter(drawn));
    }
    for index in (0..parts.len()).rev() {
        if stay[index] != Stay::Gone
            && let Some(within) = parts[index].within
            && stay[within] == Stay::Gone
        {
            stay[within] = Stay::Shell;
        }
    }
    stay
}

/// Says that the drawing is black where shapes in it have no paint of their own and are in nothing that has one. They
/// are drawn so anyway, and like this it is a color that can be found in it and changed.
fn settle_black(parts: &mut [Part], inside: &[Vec<usize>], order: &[usize], stay: &[Stay]) {
    const BLACK: Flat = Flat::Fixed(Color::BLACK, 1.);
    let says = |part: &Part| part.fill.flat.is_some() || part.fill.gradient.to.is_some();
    // Whether each part has a shape in it that takes its fill from what the part is in.
    let mut takes = vec![false; parts.len()];
    for &index in order {
        let part = &parts[index];
        let any = || match part.kind {
            Kind::Line | Kind::Mark | Kind::Slice => false,
            Kind::Use => part.href.to.is_some_and(|to| takes[to]),
            Kind::Svg | Kind::Group | Kind::Symbol | Kind::Mask => {
                let mut drawn = inside[index].iter().filter(|child| parts[**child].kind.is_drawn());
                drawn.any(|child| takes[*child])
            }
            kind => kind.is_shape(),
        };
        takes[index] = stay[index] == Stay::Whole && !says(part) && any();
    }
    // A mask says so itself: what is black in one doesn't show, whatever color the drawing gets in the place of its
    // black.
    let is_bare =
        |index: usize| std::iter::successors(parts[index].within, |at| parts[*at].within).all(|at| !says(&parts[at]));
    let masks = (1..parts.len()).filter(|index| takes[*index] && parts[*index].kind == Kind::Mask && is_bare(*index));
    let black: Vec<usize> = masks.chain((takes.first() == Some(&true)).then_some(0)).collect();
    for index in black {
        parts[index].fill.flat = Some(BLACK);
    }
    // A stop without a color is black too.
    for stop in parts.iter_mut().filter(|part| part.kind == Kind::Stop) {
        stop.fill.flat.get_or_insert(BLACK);
    }
}

/// Which parts can be seen, each in the paint it says. What is in a mask can't: its paint says how much shows of what
/// it is the mask of.
pub(super) fn seen(parts: &[Part]) -> Vec<bool> {
    let mut seen = vec![false; parts.len()];
    let mut next = vec![0];
    let inside = inside(parts);
    while let Some(index) = next.pop() {
        if std::mem::replace(&mut seen[index], true) {
            continue;
        }
        let [drawn, _, _, fill, stroke] = parts[index].links().map(|link| link.to);
        next.extend([drawn, fill, stroke].into_iter().flatten());
        let shown = |child: &usize| parts[*child].kind.is_drawn() || parts[*child].kind == Kind::Stop;
        next.extend(inside[index].iter().copied().filter(shown));
    }
    seen
}

/// Settles how much of each paint there is, so that it is said beside the paint alone: a color that is half there on a
/// part that lets half of it through is one that a quarter is there of.
fn settle_shares(parts: &mut [Part], stay: &[Stay]) {
    const FULL: Worn = Worn {
        painted: None,
        color: 1.,
        share: 1.,
    };
    let mut worn: Vec<[Worn; 2]> = Vec::with_capacity(parts.len());
    for (part, stay) in parts.iter_mut().zip(stay) {
        // What a part that goes says is lost with it, and the color of a stop and that of a sign are its own.
        let own = matches!(part.kind, Kind::Stop | Kind::Mark | Kind::Slice);
        let above = part.within.map_or([FULL; 2], |within| worn[within]);
        let above = if own { [FULL; 2] } else { above };
        let mut now = above;
        if *stay == Stay::Whole {
            for ((coat, above), now) in [&mut part.fill, &mut part.stroke].into_iter().zip(above).zip(&mut now) {
                *now = coat.worn(above);
                let whole = now.whole();
                let differs = (whole - above.whole()).abs() > 0.;
                let said = coat.share.is_some() && !(own && whole >= 1.);
                coat.share = (said || differs).then_some(whole);
            }
        } else {
            now = [FULL; 2];
        }
        worn.push(now);
    }
    // Where all of every paint is there, none has to say so.
    let coats: [fn(&mut Part) -> &mut Coat; 2] = [|part| &mut part.fill, |part| &mut part.stroke];
    for coat in coats {
        if parts
            .iter_mut()
            .all(|part| coat(part).share.is_none_or(|share| share >= 1.))
        {
            for part in &mut *parts {
                coat(part).share = None;
            }
        }
    }
}
