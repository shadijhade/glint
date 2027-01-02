//! Makes a document smaller: what nobody sees goes, and what is left is packed as tightly as it can be.

use crate::pdf::draft::Draft;
use crate::pdf::drawn::{Drawn, Pause, drawn_sizes};
use crate::pdf::filters::repacked;
use crate::pdf::same::merge_same;
use crate::pdf::stream::Stream;
use crate::pdf::value::{Dict, Keys, Ref, RefMap, Value, is_named};
use crate::pdf::walk::each_of;
use crate::picture::smaller::{Wishes, smaller_picture};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;

/// What the person can't see or use: small pictures of the pages, and what the program that made it has kept for itself.
const UNSEEN: [&str; 2] = ["Thumb", "PieceInfo"];

/// How many bytes of new streams are kept in memory. Those above that are made once more when the file is written.
const MOST_KEPT: u64 = 128 << 20;

/// A picture that doesn't look quite as before: how it was, and how it is.
pub struct Change {
    /// How it was.
    pub before: Stream,
    /// How it is.
    pub after: Stream,
}

/// Says how far the work is: so much of so much.
pub type Far<'a> = dyn Fn(f64, f64) -> Done + 'a;

/// Makes `draft` smaller, whose pages are these. Without `wishes`, nothing is done that one could see, and the pictures stay as they
/// are. It gives the picture that has lost the most bytes, if one has been changed.
pub fn shrink(draft: &Draft, pages: &[Ref], wishes: Option<Wishes>, far: &Far<'_>) -> Done<Option<Change>> {
    each_of(draft, |reference, value| {
        let dict = match value {
            Value::Stream(stream) => &stream.dict,
            Value::Dict(dict) => dict,
            _ => return Ok(()),
        };
        if UNSEEN.iter().any(|key| dict.has(key)) {
            draft.edit(reference, &Dict::with(UNSEEN.map(|key| (key, Value::Null))))?;
        }
        Ok(())
    })?;
    merge_same(draft)?;
    let pause = || far(0.0, 1.0);
    let drawn = match wishes {
        Some(_) => drawn_sizes(draft, pages, &pause as &Pause<'_>)?,
        None => RefMap::new(),
    };
    let (streams, masks) = streams_in(draft)?;
    let (mut most, mut change, mut kept) = (0, None, 0);
    let count = nearest_f64(streams.len());
    for (done, (reference, before)) in streams.into_iter().enumerate() {
        far(nearest_f64(done), count)?;
        let is_picture = is_named(Some(&before.dict), "Subtype", "Image")? && !masks.contains(&reference.key());
        let (own, size_there) = (wishes.filter(|_| is_picture), drawn.get(&reference.key()).copied());
        let changed = match own {
            Some(wishes) => smaller_picture(&before, size_there.as_ref(), wishes)?,
            None => None,
        };
        let is_changed = changed.is_some();
        let Some(after) = changed.map_or_else(|| repacked(&before), |after| Ok(Some(after)))? else {
            continue;
        };
        let size = after.size()?;
        kept += size;
        let lasts = if kept < MOST_KEPT {
            after.clone()
        } else {
            let own = own.filter(|_| is_changed);
            made_again(after.dict.clone(), size, before.clone(), own, size_there)
        };
        draft.set(&reference, Value::Stream(lasts));
        let saved = before.size()?.saturating_sub(size);
        if is_changed && saved > most {
            most = saved;
            change = Some(Change { before, after });
        }
    }
    Ok(change)
}

/// A stream, and what stands for it.
type Own = (Ref, Stream);

/// All streams of a document, and which of them say of pictures where one can see through them.
fn streams_in(draft: &Draft) -> Done<(Vec<Own>, Keys)> {
    let (mut streams, mut masks) = (Vec::new(), Keys::new());
    each_of(draft, |reference, value| {
        if let Value::Stream(stream) = value {
            streams.push((reference.clone(), stream.clone()));
            let mask = stream.dict.get("SMask").and_then(Value::as_ref);
            if let Some(place) = mask.and_then(|mask| draft.place_of(mask)) {
                masks.insert(place.key());
            }
        }
        Ok(())
    })?;
    Ok((streams, masks))
}

/// A stream that isn't kept: it is made again of what was there `before` whenever its bytes are needed.
fn made_again(dict: Dict, size: u64, before: Stream, wishes: Option<Wishes>, drawn: Option<Drawn>) -> Stream {
    let make = move || {
        let after = match wishes {
            Some(wishes) => smaller_picture(&before, drawn.as_ref(), wishes)?,
            None => repacked(&before)?,
        };
        after.map_or(Ok(Vec::new()), |after| after.bytes())
    };
    Stream::made(dict, size, Box::new(make))
}
