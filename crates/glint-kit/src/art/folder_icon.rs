//! The icon that Glint draws for one folder, in a color and with a sign that were chosen for it. File Explorer shows it too
//! (`glint_core::thumbs::folder_icon`), so it is the same in every theme.

use super::{Shape, closed_folder, glyph, placed, rasterized, shown};
use crate::kit::IconName;
use glint_core::thumbs;
use gpui_kit::{App, Div, Hsla, Pixels, SvgRenderer};

/// How many pixels the pictures in an icon's file have across: those that File Explorer asks for on screens of any scale.
const SIDES: [u16; 9] = [16, 20, 24, 32, 40, 48, 64, 96, 256];

/// The icon as it will look, in a square `across` wide.
pub fn folder_icon(across: Pixels, color: Hsla, sign: Option<IconName>, cx: &App) -> Div {
    shown(Shape::FolderIcon, across, color, sign, IconName::Folder, cx)
}

/// What makes the pictures for the icon's file. It takes a while: run it off the UI thread. It gives `None` when one can't be
/// drawn.
pub fn folder_icon_pictures(
    color: Hsla,
    sign: Option<IconName>,
    cx: &App,
) -> impl FnOnce() -> Option<Vec<thumbs::Pixels>> + Send + use<> {
    let (sign, renderer) = (sign.and_then(|sign| glyph(sign, cx)), cx.svg_renderer());
    move || pictures(color, sign.as_deref(), &renderer)
}

/// The pictures of every size, with the lines of a `sign` on them.
fn pictures(color: Hsla, sign: Option<&str>, renderer: &SvgRenderer) -> Option<Vec<thumbs::Pixels>> {
    let picture = |side: u16| {
        let drawn = rasterized(&svg(side, color, sign), (side, side), renderer)?;
        Some(thumbs::Pixels {
            width: side.into(),
            height: side.into(),
            bgra: drawn.as_bytes(0)?.to_vec(),
        })
    };
    SIDES.into_iter().map(picture).collect()
}

/// It, `px` pixels wide. The folder fills it, as Windows' own does.
pub(super) fn svg(px: u16, color: Hsla, sign: Option<&str>) -> String {
    /// The part of the picture's 48 units that is seen: the folder with half a unit round it.
    const SEEN: &str = "3.5 4 41 41";
    /// The middle of the folder's front.
    const MIDDLE: (f32, f32) = (24., 28.7);
    // The smaller the icon is, the larger and heavier is the sign on it: it is read from 16 pixels on.
    let (across, width) = match px {
        ..=24 => (22., 3.1),
        25..=40 => (20., 2.7),
        _ => (18.5, 2.3),
    };
    let (x, y) = (MIDDLE.0 - across / 2., MIDDLE.1 - across / 2.);
    let sign = sign.map(|inside| placed(inside, x, y, across, width, 0.96));
    closed_folder(px, SEEN, color, &sign.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{TestAppContext, rgb};

    #[gpui_kit::test]
    fn an_icon_has_a_picture_for_every_size_in_the_color_and_with_the_sign_asked_for(cx: &mut TestAppContext) {
        cx.update(crate::testing::init);
        let renderer = cx.read(App::svg_renderer);
        let red = |sign| pictures(rgb(0x00ef_4444).into(), sign, &renderer).expect("they are drawn");
        let plain = red(None);
        let starred = red(Some(r#"<path d="M4 12 h16 M12 4 v16"/>"#));
        for ((side, plain), starred) in SIDES.into_iter().zip(&plain).zip(&starred) {
            assert_eq!((plain.width, plain.height), (side.into(), side.into()));
            // Near the foot of the folder, beside the sign.
            let at = |picture: &thumbs::Pixels, x: usize, y: usize| {
                let first = (y * usize::from(side) + x) * 4;
                picture.bgra.get(first..first + 4).map(<[u8]>::to_vec)
            };
            let side = usize::from(side);
            let foot = at(plain, side / 2, side * 4 / 5).expect("it is in the picture");
            let [blue, green, red, opaque] = foot[..] else {
                panic!("four bytes to a pixel")
            };
            assert!(
                red > 200 && green < 120 && blue < 120 && opaque == 255,
                "{side}: {foot:?}"
            );
            assert_eq!(at(plain, 0, 0), Some(vec![0; 4]), "{side}: there is nothing round it");
            assert!(plain.bgra != starred.bgra, "{side}: there is a sign on it");
        }
    }
}
