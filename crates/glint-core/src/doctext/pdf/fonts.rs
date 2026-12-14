//! A PDF's fonts as pdf-extract reads them rightly.

use super::numbers;
use glint_model::num::nearest_f32;
use pdf_extract::{Dictionary, Document, Object, ObjectId};

/// The most widths of one font that are spelled out: a font has no more signs.
const MAX_WIDTHS: usize = 65_536;
/// How many signs the fonts have whose strings are a byte a sign.
const SIMPLE: usize = 256;

/// Puts right what pdf-extract reads wrongly in the fonts of `document`.
pub(super) fn mend(document: &mut Document) {
    let mended: Vec<(ObjectId, Dictionary)> = document
        .objects
        .iter()
        .filter_map(|(id, object)| Some((*id, mended(document, object.as_dict().ok()?)?)))
        .collect();
    for (id, font) in mended {
        document.set_object(id, font);
    }
}

/// The font `font` put right. None for one that needs nothing, and for any other dictionary.
fn mended(document: &Document, font: &Dictionary) -> Option<Dictionary> {
    let entry = |key| font.get_deref(key, document).ok();
    let mut mended = font.clone();
    match entry(b"Subtype")?.as_name().ok()? {
        b"CIDFontType0" | b"CIDFontType2" => {
            mended.set("W", spelled_out(document, entry(b"W")?.as_array().ok()?));
        }
        kind @ (b"Type1" | b"MMType1" | b"TrueType" | b"Type3") => {
            let listed = numbers(document, entry(b"Widths")?)?;
            // Widths are thousandths of the font's size. Those of a Type 3 font are in a unit of its own.
            let unit = if kind == b"Type3" {
                numbers(document, entry(b"FontMatrix")?)?.first()? * 1000.
            } else {
                1.
            };
            // It panics when there are more or fewer than the font says, and for a sign of a Type 3 font without one.
            let mut widths = vec![Object::Integer(0); SIMPLE];
            let first = usize::try_from(entry(b"FirstChar")?.as_i64().ok()?).ok()?;
            for (slot, width) in widths.iter_mut().skip(first).zip(listed) {
                *slot = Object::Real(nearest_f32(width * unit));
            }
            mended.set("FirstChar", 0);
            mended.set("LastChar", 255);
            mended.set("Widths", widths);

            // It panics for a sign that the font's own list of characters leaves out, unless the font has an encoding
            // to look in. What it takes from a font's file counts as one.
            let descriptor = entry(b"FontDescriptor").and_then(|descriptor| descriptor.as_dict().ok());
            let is_bare = matches!(kind, b"Type1" | b"MMType1") && !descriptor.is_some_and(|d| d.has(b"FontFile"));
            if is_bare && !font.has(b"Encoding") {
                mended.set("Encoding", Dictionary::new());
            }
        }
        _ => return None,
    }
    Some(mended)
}

/// The widths of a font with more signs than a byte tells apart, with a width for each sign. They come as the first
/// sign and a list of widths, or as the first sign, the last one and a width for all of them, which pdf-extract takes
/// for none.
fn spelled_out(document: &Document, widths: &[Object]) -> Vec<Object> {
    let resolved = |object| document.dereference(object).map_or(&Object::Null, |(_, object)| object);
    let mut spelled_out = Vec::new();
    let mut room = MAX_WIDTHS;
    let mut widths = widths.iter().map(resolved);
    while let (Some(first), Some(next)) = (widths.next(), widths.next()) {
        let Ok(start) = first.as_i64() else { break };
        let listed = if let Object::Array(listed) = next {
            listed.iter().map(resolved).take(room).cloned().collect()
        } else {
            let (Ok(last), Some(width)) = (next.as_i64(), widths.next()) else {
                break;
            };
            let count = usize::try_from(last.saturating_sub(start).saturating_add(1)).unwrap_or(0);
            vec![width.clone(); count.min(room)]
        };
        // It panics on what is no number.
        if listed.iter().any(|width| width.as_float().is_err()) {
            break;
        }
        room -= listed.len();
        spelled_out.extend([first.clone(), Object::Array(listed)]);
    }
    spelled_out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many widths each list in `widths` has.
    fn counts(widths: &[Object]) -> Vec<usize> {
        let widths = spelled_out(&Document::new(), widths);
        widths
            .iter()
            .filter_map(|part| Some(part.as_array().ok()?.len()))
            .collect()
    }

    #[test]
    fn a_run_of_widths_without_an_end_is_cut() {
        let listed = Object::Array(vec![100.into()]);
        let endless = [1.into(), Object::Integer(i64::MAX), 250.into(), 5.into(), listed];
        assert_eq!(counts(&endless), [MAX_WIDTHS, 0]);
    }

    #[test]
    fn widths_that_make_no_sense_end_the_list() {
        let backwards = [9.into(), 1.into(), 250.into(), 5.into(), 6.into(), 300.into()];
        assert_eq!(counts(&backwards), [0, 2]);
        for odd in [
            vec![5.into()],
            vec![5.into(), 6.into()],
            vec![Object::Null, 6.into(), 300.into()],
        ] {
            assert_eq!(counts(&odd), [0; 0]);
        }
        let no_width = [1.into(), 2.into(), 300.into(), 5.into(), 6.into(), Object::Null];
        assert_eq!(counts(&no_width), [2]);
    }
}
