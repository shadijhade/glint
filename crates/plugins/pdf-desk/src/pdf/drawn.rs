//! How large the pictures of a document are on its pages. A picture needs no more pixels than one can see there.

use super::content::content_of;
use super::draft::Draft;
use super::filters::unpacked;
use super::parse::{Cursor, Token, is_space};
use super::stream::Stream;
use super::value::{Dict, Name, Ref, RefMap, Value, dict_in, is_named, list, list_in, number_in, numbers_in};
use super::walk::each_object;
use crate::bytes::find_byte;
use glint_plugin::fault::Done;
use glint_plugin::math::hypot2;
use std::collections::HashSet;

/// How wide and high something is, in points, of which 72 are an inch.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    /// How wide.
    pub width: f64,
    /// How high.
    pub height: f64,
}

/// What turns and scales all that is drawn: where a step to the right leads, and one up. How it is moved is no matter here.
type Scale = [f64; 4];

/// What a page or a part of one draws, and with what.
struct Drawing {
    content: Vec<u8>,
    resources: Option<Dict>,
    scale: Scale,
}

/// What draws in ways that aren't followed here: patterns, masks, and letters that are pictures.
const ELSEWHERE: [&str; 3] = ["Pattern", "ExtGState", "Font"];

/// With how many scales a part is followed. In a few parts that draw each other there can be any number of them.
const MOST_SCALES: usize = 10_000;

/// How many parts can be drawn in one another. Those that are deeper count as used in a way that isn't followed.
const MOST_DEPTH: usize = 200;

/// Is called again and again in a work that takes long.
pub type Pause<'a> = dyn Fn() -> Done + 'a;

/// How large each picture is where it is largest. One that is used in a way that isn't followed here is as large as can be. There is
/// nothing for a picture that isn't on any of the `pages`.
pub fn drawn_sizes(draft: &Draft, pages: &[Ref], pause: &Pause<'_>) -> Done<RefMap<Drawn>> {
    let mut follows = Follows {
        draft,
        pause,
        sizes: RefMap::new(),
        elsewhere: Vec::new(),
        seen: RefMap::new(),
        open: HashSet::new(),
    };
    for page in pages {
        let page = draft.value_of(page)?.dict()?.unwrap_or_default();
        let unit = number_in(Some(&page), "UserUnit")?.unwrap_or(1.0);
        let drawing = Drawing {
            content: content_of(&page)?,
            resources: dict_in(Some(&page), "Resources")?,
            scale: [unit, 0.0, 0.0, unit],
        };
        follows.follow(&drawing, 0)?;
        // The looks of notes, stamps and fields.
        for annotation in list_in(Some(&page), "Annots")?.iter() {
            let look = annotation.dict()?.map(|annotation| annotation.value("AP"));
            follows.elsewhere.push(look.unwrap_or_default());
        }
    }
    let Follows {
        mut sizes, elsewhere, ..
    } = follows;
    each_object(draft, &list(elsewhere), |reference, _| {
        let all = Drawn {
            width: f64::INFINITY,
            height: f64::INFINITY,
        };
        sizes.insert(reference.key(), all);
        Ok(())
    })?;
    Ok(sizes)
}

struct Follows<'a> {
    draft: &'a Draft,
    pause: &'a Pause<'a>,
    sizes: RefMap<Drawn>,
    elsewhere: Vec<Value>,
    /// The same part is often on many pages. What it draws there is as large as before when its scale is.
    seen: RefMap<HashSet<[String; 4]>>,
    /// The parts that are followed right now. In a broken file one of them can draw itself, each time a little larger.
    open: HashSet<super::value::Key>,
}

impl Follows<'_> {
    fn follow(&mut self, drawing: &Drawing, depth: usize) -> Done {
        (self.pause)()?;
        let resources = drawing.resources.as_ref();
        for key in ELSEWHERE {
            self.elsewhere
                .push(resources.map(|own| own.value(key)).unwrap_or_default());
        }
        let Some(things) = dict_in(resources, "XObject")?.filter(|things| !things.is_empty()) else {
            return Ok(());
        };
        for (name, scale) in draws_in(&drawing.content, self.draft, drawing.scale) {
            let own = things.get_by(&name).and_then(Value::as_ref);
            let Some(place) = own.and_then(|own| self.draft.place_of(own)) else {
                continue;
            };
            let Value::Stream(thing) = self.draft.value_of(&place)? else {
                continue;
            };
            if is_named(Some(&thing.dict), "Subtype", "Image")? {
                self.grow(&place, scale);
                continue;
            }
            let seen = self.seen.entry(place.key()).or_default();
            if !seen.insert(scale.map(|number| format!("{number:.3e}"))) {
                continue;
            }
            let is_too_much = seen.len() > MOST_SCALES || depth >= MOST_DEPTH;
            if is_too_much || !self.open.insert(place.key()) {
                self.elsewhere.push(Value::Ref(place));
                continue;
            }
            let part = part_of(&thing, scale, resources)?;
            self.follow(&part, depth + 1)?;
            self.open.remove(&place.key());
        }
        Ok(())
    }

    /// A picture fills a square whose sides are 1 long.
    fn grow(&mut self, picture: &Ref, [right_x, right_y, up_x, up_y]: Scale) {
        let size = self.sizes.entry(picture.key()).or_default();
        size.width = size.width.max(hypot2(right_x, right_y));
        size.height = size.height.max(hypot2(up_x, up_y));
    }
}

/// What a content draws by a name, each with its scale.
fn draws_in(content: &[u8], draft: &Draft, scale: Scale) -> Vec<(Name, Scale)> {
    let home = draft.home();
    let mut cursor = Cursor::new(content, &home);
    let (mut draws, mut kept, mut now, mut values) = (Vec::new(), Vec::new(), scale, Vec::new());
    while let Some(token) = cursor.read() {
        let word = match token {
            Token::Value(value) => {
                values.push(value);
                continue;
            }
            Token::Word(word) => word,
        };
        match (word, values.last()) {
            (b"q", _) => kept.push(now),
            (b"Q", _) => now = kept.pop().unwrap_or(now),
            (b"cm", _) => {
                let numbers: Vec<f64> = values.iter().filter_map(Value::as_number).collect();
                now = scaled(&numbers, now);
            }
            (b"Do", Some(Value::Name(name))) => draws.push((name.clone(), now)),
            (b"ID", _) => skip_picture(&mut cursor),
            _ => {}
        }
        values.clear();
    }
    draws
}

/// Goes past the bytes of a picture that stands in the content itself, up to the `EI` behind it.
fn skip_picture(cursor: &mut Cursor<'_>) {
    let bytes = cursor.bytes;
    let mut next = find_byte(bytes, b'E', cursor.at);
    while let Some(at) = next {
        let is_space_at = |at: Option<usize>| at.and_then(|at| bytes.get(at)).is_some_and(|byte| is_space(*byte));
        let is_alone = is_space_at(at.checked_sub(1)) && (at + 2 >= bytes.len() || is_space_at(Some(at + 2)));
        if is_alone && bytes.get(at + 1) == Some(&b'I') {
            cursor.at = at + 2;
            return;
        }
        next = find_byte(bytes, b'E', at + 1);
    }
    cursor.at = bytes.len();
}

/// A form: a part of a page that stands by itself, with resources of its own or those of what draws it.
fn part_of(form: &Stream, scale: Scale, resources: Option<&Dict>) -> Done<Drawing> {
    Ok(Drawing {
        content: unpacked(form)?.unwrap_or_default(),
        resources: dict_in(Some(&form.dict), "Resources")?.or_else(|| resources.cloned()),
        scale: scaled(&numbers_in(Some(&form.dict), "Matrix")?, scale),
    })
}

/// `scale` after the one that `matrix` has.
fn scaled(matrix: &[f64], [right_x, right_y, up_x, up_y]: Scale) -> Scale {
    let own = |at: usize, usual: f64| matrix.get(at).copied().unwrap_or(usual);
    let right = (own(0, 1.0), own(1, 0.0));
    let up = (own(2, 0.0), own(3, 1.0));
    // Each product is rounded by itself, as it was in the script.
    let goes = |(along, across): (f64, f64), by: (f64, f64)| {
        let parts = [along * by.0, across * by.1];
        parts[0] + parts[1]
    };
    [
        goes(right, (right_x, up_x)),
        goes(right, (right_y, up_y)),
        goes(up, (right_x, up_x)),
        goes(up, (right_y, up_y)),
    ]
}
