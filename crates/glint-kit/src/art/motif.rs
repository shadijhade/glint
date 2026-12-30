//! A [`Motif`] as it is drawn: a sign, an emoji, a few words, or a drawing of Glint's or of the theme's own.

use super::own::Pose;
use super::{looks, own};
use crate::kit::IconName;
use crate::theme;
use glint_model::style::{Drawing, Motif};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Hsla, ObjectFit, Pixels, SharedString, Size, Transformation, div, font, img, px, radians, size,
};
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

/// The sign called `name` in Lucide's set. `None` where there is none.
#[must_use]
pub fn sign_named(name: &str) -> Option<IconName> {
    static SIGNS: LazyLock<HashMap<SharedString, IconName>> = LazyLock::new(|| signs().collect());
    SIGNS.get(name).copied()
}

/// What `sign` is called in Lucide's set.
#[must_use]
pub fn name_of_sign(sign: IconName) -> SharedString {
    let path = sign.path();
    let name = path.strip_prefix("icons/").unwrap_or(&path);
    name.strip_suffix(".svg").unwrap_or(name).to_owned().into()
}

/// The names of all signs, in the order of the alphabet.
pub fn signs() -> impl Iterator<Item = (SharedString, IconName)> {
    IconName::ALL.iter().map(|icon| (name_of_sign(*icon), *icon))
}

/// The signs whose names have what somebody `typed`, at most `most` of them. Those that begin with it come first.
#[must_use]
pub fn signs_like(typed: &str, most: usize) -> Vec<(SharedString, IconName)> {
    let typed = typed.trim().to_lowercase().replace(' ', "-");
    let mut found: Vec<_> = signs().filter(|(name, _)| name.contains(&typed)).collect();
    found.sort_by_key(|(name, _)| (!name.starts_with(&typed), name.len()));
    found.truncate(most);
    found
}

/// The drawing called `name` of those that come with Glint to be stuck on a window. Each is read when it is first asked for.
pub(super) fn sticker(name: &str) -> Option<&'static Drawing> {
    static READ: [OnceLock<Option<Drawing>>; FILES.len()] = [const { OnceLock::new() }; FILES.len()];
    let at = FILES.binary_search_by(|(known, _)| (*known).cmp(name)).ok()?;
    let (_, svg) = FILES.get(at)?;
    READ.get(at)?.get_or_init(|| Drawing::read(svg).ok()).as_ref()
}

/// The names of the drawings that come with Glint, in the order of the alphabet.
pub fn sticker_names() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(name, _)| *name)
}

include!("stickers/files.rs");

/// The drawing `motif` is, where it is one.
pub(super) fn drawing(motif: &Motif, cx: &App) -> Option<Drawing> {
    match motif {
        Motif::Art(name) => sticker(name).cloned(),
        Motif::Own(name) => looks::own(&[name], cx),
        Motif::Sign(_) | Motif::Emoji(_) | Motif::Words(_) => None,
    }
}

/// How large words are written in a box that is `high`.
fn written(high: Pixels) -> Pixels {
    high * 0.8
}

/// How wide `words` are, written in a box that is `high`.
fn wide_words(words: &str, high: Pixels, cx: &App) -> Pixels {
    let text = cx.text_system();
    let font = text.resolve_font(&font(theme::head_font(cx)));
    let letters = words
        .chars()
        .map(|letter| text.advance(font, written(high), letter).map(|step| step.width));
    // A letter the font has no width for is as wide as most.
    letters
        .map(|wide| wide.unwrap_or(high * 0.45))
        .fold(px(0.), |sum, wide| sum + wide)
}

/// How wide `motif` is where it is `high`, before it is turned.
#[must_use]
pub fn wide(motif: &Motif, high: Pixels, cx: &App) -> Pixels {
    match motif {
        Motif::Sign(_) | Motif::Emoji(_) => high,
        Motif::Words(words) => wide_words(words, high, cx),
        Motif::Art(_) | Motif::Own(_) => drawing(motif, cx).map_or(high, |drawing| {
            let (wide, high_by) = drawing.sides();
            high * (f32::from(wide) / f32::from(high_by.max(1)))
        }),
    }
}

/// Whether `motif` can be turned and set over: text can't.
#[must_use]
pub const fn turns(motif: &Motif) -> bool {
    !matches!(motif, Motif::Emoji(_) | Motif::Words(_))
}

/// [`motif`] as folders have it on their front: a sign is a part of the folder's picture there, and has the lines it is drawn
/// with, whichever were chosen for buttons.
pub fn motif_on_folders(motif: &Motif, high: Pixels, color: Hsla, cx: &App) -> Option<(AnyElement, Size<Pixels>)> {
    let Motif::Sign(name) = motif else {
        return self::motif(motif, high, Pose::UPRIGHT, color, cx);
    };
    let sign = gpui_kit::svg()
        .path(sign_named(name)?.path())
        .size(high)
        .text_color(color);
    Some((sign.flex_none().into_any_element(), size(high, high)))
}

/// `motif`, `high` pixels high, set as `pose` says, in `color`, and the room it takes up. `None` where the theme or Glint has no
/// such drawing.
pub fn motif(motif: &Motif, high: Pixels, pose: Pose, color: Hsla, cx: &App) -> Option<(AnyElement, Size<Pixels>)> {
    moved(motif, high, pose, (0., 1.), color, cx)
}

/// [`motif`] as it is while it moves: turned by so many degrees more, round the clock, and so many times as large, in the room
/// it has at rest. A sign is turned and words are not: nobody reads those aslant.
pub(super) fn moved(
    motif: &Motif,
    high: Pixels,
    pose: Pose,
    (turned, times): (f32, f32),
    color: Hsla,
    cx: &App,
) -> Option<(AnyElement, Size<Pixels>)> {
    let across = wide(motif, high, cx);
    let pose = if turns(motif) { pose } else { Pose::UPRIGHT };
    let (w, h) = own::box_of((f32::from(across), f32::from(high)), pose.turn);
    let room = size(px(w), px(h));
    let drawn = match motif {
        Motif::Sign(name) => {
            let sign = sign_named(name)?;
            let path = super::path_for(&sign.path(), cx).unwrap_or_else(|| sign.path());
            let sign = gpui_kit::svg().path(path).size(high).text_color(color);
            let over = if pose.flip { -1. } else { 1. };
            let turn = radians((f32::from(pose.turn) + turned).to_radians());
            let set = Transformation::scale(size(over * times, times)).with_rotation(turn);
            let sign = sign.with_transformation(set);
            div().flex().items_center().justify_center().size_full().child(sign)
        }
        Motif::Emoji(text) => div()
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .text_size(high * 0.78 * times)
            .line_height(high)
            .child(SharedString::from(text.to_string())),
        Motif::Words(words) => div()
            .whitespace_nowrap()
            .text_size(written(high) * times)
            .line_height(high)
            .text_color(color)
            .font_family(theme::head_font(cx))
            .child(SharedString::from(words.to_string())),
        Motif::Art(_) | Motif::Own(_) => {
            let drawing = drawing(motif, cx)?;
            if super::small::clock().is_some() {
                let asked = own::Asked::of(&drawing, (room.width, room.height), color, None, pose, cx);
                match own::picture_soon(&drawing, asked, cx) {
                    Some((picture, _)) => div()
                        .size_full()
                        .child(img(picture).size_full().object_fit(ObjectFit::Fill)),
                    None => div().size_full(),
                }
            } else {
                let picture = own::picture(&drawing, (room.width, room.height), color, None, pose, cx)?;
                div()
                    .size_full()
                    .child(img(picture).size_full().object_fit(ObjectFit::Fill))
            }
        }
    };
    // Words are as wide as they are.
    let drawn = match motif {
        Motif::Words(_) => drawn.h(room.height),
        _ => drawn.w(room.width).h(room.height),
    };
    Some((drawn.flex_none().into_any_element(), room))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[test]
    fn every_sticker_of_glints_own_reads() {
        for (name, svg) in FILES {
            let drawing = Drawing::read(svg).unwrap_or_else(|why| panic!("{name}: {why}"));
            let (wide, high) = drawing.sides();
            assert!((100..=400).contains(&wide) && high == 200, "{name} is {wide} by {high}");
        }
        let names: Vec<_> = sticker_names().collect();
        assert!(
            names.windows(2).all(|two| two[0] < two[1]),
            "each is found by its name: {names:?}"
        );
        assert!(names.iter().all(|name| sticker(name).is_some()));
        assert!(sticker("unicorn").is_none());
    }

    #[gpui_kit::test]
    fn every_sticker_of_glints_own_is_drawn_in_the_windows_colors(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            let own = theme::tokens(cx).primary;
            for (name, drawing) in sticker_names().filter_map(|name| Some((name, sticker(name)?))) {
                let (wide, high) = drawing.sides();
                let sides = (px(f32::from(wide)), px(f32::from(high)));
                let picture =
                    own::picture(drawing, sides, own, None, Pose::UPRIGHT, cx).unwrap_or_else(|| panic!("{name}"));
                let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
                let seen = pixels.iter().filter(|[.., a]| *a > 200).count();
                assert!(seen * 8 > pixels.len(), "{name} shows next to nothing");
                let colorful = |[b, g, r, a]: &&[u8; 4]| *a > 200 && b.max(g).max(r).abs_diff(*b.min(g).min(r)) > 40;
                assert!(
                    pixels.iter().any(|pixel| colorful(&pixel)),
                    "{name} has none of the window's colors"
                );
            }
        });
    }
}
