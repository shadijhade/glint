//! What takes the room in a document.

use super::draft::Draft;
use super::value::{Dict, RefMap, Value, is_named, list_in};
use super::walk::each_of;
use glint_plugin::fault::Done;

/// How many bytes there are for what.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    /// For pictures.
    pub pictures: u64,
    /// For fonts.
    pub fonts: u64,
    /// For what is written and drawn on the pages.
    pub content: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Font,
    Content,
}

/// What the streams are for that a dictionary has by these keys.
const HOLDS: [(&str, Kind); 4] = [
    ("FontFile", Kind::Font),
    ("FontFile2", Kind::Font),
    ("FontFile3", Kind::Font),
    ("Contents", Kind::Content),
];

/// What takes the room in `draft`.
pub fn room_in(draft: &Draft) -> Done<Room> {
    let (mut room, mut kinds) = (Room::default(), RefMap::new());
    each_of(draft, |reference, value| {
        if let Value::Stream(stream) = value {
            let size = || stream.size();
            if is_named(Some(&stream.dict), "Subtype", "Image")? {
                room.pictures += size()?;
            } else {
                match kinds.get(&reference.key()) {
                    Some(Kind::Font) => room.fonts += size()?,
                    Some(Kind::Content) => room.content += size()?,
                    None => {}
                }
            }
        }
        if let Some(dict) = value.dict()? {
            tell_kinds(&dict, &mut kinds)?;
        }
        Ok(())
    })?;
    Ok(room)
}

fn tell_kinds(dict: &Dict, kinds: &mut RefMap<Kind>) -> Done {
    for (key, kind) in HOLDS {
        // What is on a page can be cut into several streams.
        let (own, all) = (dict.value(key), list_in(Some(dict), key)?);
        for reference in std::iter::once(&own).chain(all.iter()).filter_map(Value::as_ref) {
            kinds.insert(reference.key(), kind);
        }
    }
    Ok(())
}
