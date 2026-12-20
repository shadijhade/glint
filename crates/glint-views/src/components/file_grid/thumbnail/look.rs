//! What a tile draws in its square: a picture, a stand-in from another size, or the kind's icon, and how big it is
//! drawn.

use super::{App, Arc, Div, FluentBuilder, Kind, ParentElement, Pixels, RenderImage, Styled, div, img, px, theme};
use glint_model::file_types::Icon as KindIcon;

/// A picture, sized for the square it goes in, in logical pixels.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    /// How much of the picture shows, 0 to 1: under 1 for the moment after a file's first picture came in, while it
    /// fades in over its icon ([`super::Thumbnails::look_arriving`]); always 1 from [`super::Thumbnails::look`].
    pub shown: f32,
}

/// How long a file's first picture takes to fade in over its icon.
pub(super) const ARRIVE: std::time::Duration = std::time::Duration::from_millis(150);

/// What a tile draws in its square.
#[derive(Clone)]
pub enum Look {
    /// The file's kind icon: no thumbnail yet, or none at all. It stays until the picture is in, so a tile
    /// never blinks out first.
    Icon,
    /// This size's picture.
    Picture(Drawn),
    /// Another size's picture, until this size's is in (a zoom), filling the square as the new one will.
    StandIn(Drawn),
}

impl Look {
    /// A picture that is still fading in: the view drawing it must draw again next frame.
    #[must_use]
    pub fn arriving(&self) -> bool {
        matches!(self, Look::Picture(drawn) if drawn.shown < 1.)
    }
}

/// How big to draw a picture of `w` x `h` logical pixels, asked for a `picture_box` square, in a `box_` square: one
/// device pixel to one, so a small one isn't blown up, except a stand-in from another size that filled its
/// square: it fills this one, as the new one will (`fit`). `w` and `h` are the picture's natural size.
#[must_use]
pub fn fit(w: f32, h: f32, picture_box: f32, box_: f32, stand_in: bool) -> (f32, f32) {
    let long = w.max(h);
    if long.is_nan() || box_.is_nan() || long <= 0.0 || box_ <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = if stand_in && long >= picture_box - 2.0 {
        box_ / long
    } else {
        1f32.min(box_ / w).min(box_ / h)
    };
    (w * scale, h * scale)
}

/// How far below the middle of its `box_px` square a tile draws Glint's own picture of a folder, or of a file,
/// `icon_px` across: so far that it stands no more than a rem over the name, however big the tile is.
pub fn lowered(folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Pixels {
    let under = (box_px - icon_px) / 2. + icon_px * crate::art::under(folder);
    (px(under) - theme::rem_size(cx)).max(px(0.))
}

/// A kind's picture, `icon_px` square: Glint's folder, or the kind's page ([`crate::art`]).
pub fn kind_icon_filled(kind: &Kind, icon_px: Pixels, cx: &App) -> Div {
    crate::art::kind(kind, icon_px, cx)
}

/// A tile's thumbnail square: the kind's icon, `icon_px` square, until the picture is in; then the picture, centred and
/// (with `bottom`) sitting on the bottom of its square as in File Explorer, so names line up under pictures of any
/// shape ([`lowered`] for the icon).
pub fn thumbnail_square(look: &Look, kind: &Kind, box_px: f32, icon_px: f32, bottom: bool, cx: &App) -> Div {
    let icon = || {
        let icon = kind_icon_filled(kind, px(icon_px), cx);
        if bottom {
            let lower = lowered(kind.icon == KindIcon::Folder, box_px, icon_px, cx);
            icon.relative().top(lower)
        } else {
            icon
        }
    };
    let square = div()
        .relative()
        .flex_none()
        .size(px(box_px))
        .flex()
        .items_center()
        .justify_center();
    match look {
        Look::Icon => square.child(icon()),
        Look::Picture(drawn) | Look::StandIn(drawn) => {
            // A picture that has just come in fades in over the icon it takes the place of.
            let arriving = drawn.shown < 1.;
            let square = if arriving {
                square.child(div().opacity(1. - drawn.shown).child(icon()))
            } else {
                square
            };
            let picture = img(drawn.image.clone())
                .w(px(drawn.width))
                .h(px(drawn.height))
                .flex_none();
            // A tile's own picture is a small print: rounded, lifted off the sheet. A row's stays a plain square
            // with its corners just taken off.
            let picture = if bottom {
                picture
                    .rounded(theme::size::RADIUS)
                    .shadow(theme::elevation::raised(cx))
            } else {
                picture.rounded(px(2.))
            };
            square.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .when(bottom, Styled::items_end)
                    .when(!bottom, Styled::items_center)
                    .when(arriving, |layer| layer.opacity(drawn.shown))
                    .child(picture),
            )
        }
    }
}
