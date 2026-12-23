//! What a tile draws in its square: a picture, a stand-in from another size, or the kind's icon, and how big it is
//! drawn.

use super::{
    App, Arc, Div, FluentBuilder, IconName, IntoElement, Kind, ParentElement, Pixels, RenderImage, Styled, div, img,
    px, size, theme,
};
use glint_model::file_types::{Icon as KindIcon, folder_kind};
use glint_model::style::Tiles;

/// A picture, sized for the square it goes in, in logical pixels.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    /// It is the file's own icon (a program's, a shortcut's), not a picture of what is in the file.
    pub icon: bool,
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
    /// The icon of the file's kind: no thumbnail yet, or none at all. It stays until the picture is in, so a tile
    /// never blinks out first.
    Icon,
    /// This size's picture, or the file's own icon for it.
    Picture(Drawn),
    /// Another size's picture, until this size's is in (a zoom), filling the square as the new one will.
    StandIn(Drawn),
    /// The folder a shortcut leads to, and how much of it shows, as [`Drawn::shown`] says it.
    Folder(f32),
}

impl Look {
    /// A picture that is still fading in: the view drawing it must draw again next frame.
    #[must_use]
    pub fn arriving(&self) -> bool {
        match self {
            Look::Picture(drawn) => drawn.shown < 1.,
            Look::Folder(shown) => *shown < 1.,
            Look::Icon | Look::StandIn(_) => false,
        }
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

/// How much of a tile's square Glint's own picture of a folder fills: nearly all of it. A file's page fills a little
/// less.
pub const FOLDER_FILLS: f32 = 0.92;
pub const PAGE_FILLS: f32 = 0.84;

/// How far below the middle of its `box_px` square a tile draws Glint's own picture of a folder, or of a file,
/// `icon_px` across: so far that it stands no more than a rem over the name, however big the tile is. On a shelf it stands
/// on the board.
pub fn lowered(folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Pixels {
    let under = (box_px - icon_px) / 2. + icon_px * crate::art::under(folder, cx);
    if theme::tiles(cx) == Tiles::Shelf {
        return px(under);
    }
    (px(under) - theme::rem_size(cx)).max(px(0.))
}

/// Where the lower corners of what a tile draws are, in logical pixels: its marks stand on them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    /// From either side of the tile's square.
    pub side: f32,
    /// From its foot.
    pub foot: f32,
}

/// The corners of what a tile draws for `look` in its `box_px` square, where Glint's own picture is `icon_px` across and of
/// a `folder` or a file. A narrow picture's are taken to be a little apart, as there can be marks on both.
pub fn corners(look: &Look, folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Corners {
    let (folder, across) = match look {
        Look::Picture(drawn) | Look::StandIn(drawn) if !drawn.icon => {
            let side = (box_px - drawn.width) / 2.;
            return Corners {
                side: side.min(box_px / 4.),
                foot: 0.,
            };
        }
        Look::Folder(_) => (true, (box_px * FOLDER_FILLS).round()),
        Look::Picture(_) | Look::StandIn(_) | Look::Icon => (folder, icon_px),
    };
    let around = (box_px - across) / 2.;
    let lowered = f32::from(lowered(folder, box_px, across, cx));
    Corners {
        side: around + across * crate::art::beside(folder, cx),
        foot: around + across * crate::art::under(folder, cx) - lowered,
    }
}

/// A kind's picture, `icon_px` square: Glint's folder, or the kind's page ([`crate::art`]).
pub fn kind_icon_filled(kind: &Kind, icon_px: Pixels, cx: &App) -> Div {
    crate::art::kind(kind, icon_px, cx)
}

/// A file's own icon, in the square its kind's picture would have, `across` wide: in the middle of it or, with
/// `bottom`, on the foot a page has there. One that is too small for the square stands on the kind's page, in the place
/// of its sign: alone it would be lost, and made larger a blur.
fn own_icon(drawn: &Drawn, kind: &Kind, across: Pixels, bottom: bool, cx: &App) -> Div {
    let size = size(px(drawn.width), px(drawn.height));
    if size.width.max(size.height) * 2. <= across {
        return crate::art::page_with(across, theme::kind_tone(kind, cx).color, drawn.image.clone(), size, cx);
    }
    let under = if bottom {
        across * crate::art::under(false, cx)
    } else {
        (across - size.height) / 2.
    };
    let icon = img(drawn.image.clone())
        .absolute()
        .left((across - size.width) / 2.)
        .bottom(under)
        .w(size.width)
        .h(size.height);
    div().relative().flex_none().size(across).child(icon)
}

/// A picture of what is in a file. A tile's is a small print: rounded, lifted off the sheet. A row's stays a plain square
/// with its corners just taken off.
fn print(drawn: &Drawn, bottom: bool, cx: &App) -> impl IntoElement + use<> {
    let picture = img(drawn.image.clone())
        .w(px(drawn.width))
        .h(px(drawn.height))
        .flex_none();
    if bottom {
        picture
            .rounded(theme::size::RADIUS)
            .shadow(theme::elevation::raised(cx))
    } else {
        picture.rounded(px(2.))
    }
}

/// A tile's thumbnail square: the kind's icon, `icon_px` square, until the picture is in; then the picture, centred and
/// (with `bottom`) sitting on the bottom of its square as in File Explorer, so names line up under pictures of any
/// shape ([`lowered`] for the icon). A file's own icon stands where the kind's did (`own_icon`), and so does the
/// folder a shortcut leads to, with the sign of a link on it.
pub fn thumbnail_square(look: &Look, kind: &Kind, box_px: f32, icon_px: f32, bottom: bool, cx: &App) -> Div {
    // Where Glint's own picture of a folder or a file stands, `across` wide.
    let stood = |picture: Div, folder: bool, across: f32| {
        if bottom {
            picture.relative().top(lowered(folder, box_px, across, cx))
        } else {
            picture
        }
    };
    let icon = || {
        let icon = kind_icon_filled(kind, px(icon_px), cx);
        stood(icon, kind.icon == KindIcon::Folder, icon_px)
    };
    let square = div()
        .relative()
        .flex_none()
        .size(px(box_px))
        .flex()
        .items_center()
        .justify_center();
    let layer = div().absolute().inset_0().flex().items_center().justify_center();
    let (shown, layer) = match look {
        Look::Icon => return square.child(icon()),
        Look::Folder(shown) => {
            let across = if bottom {
                (box_px * FOLDER_FILLS).round()
            } else {
                icon_px
            };
            let color = theme::kind_tone(folder_kind(), cx).color;
            let folder = crate::art::folder(px(across), color, Some(IconName::Link), cx);
            (*shown, layer.child(stood(folder, true, across)))
        }
        Look::Picture(drawn) | Look::StandIn(drawn) if drawn.icon => {
            let icon = own_icon(drawn, kind, px(icon_px), bottom, cx);
            (drawn.shown, layer.child(stood(icon, false, icon_px)))
        }
        Look::Picture(drawn) | Look::StandIn(drawn) => {
            let layer = layer.when(bottom, Styled::items_end);
            (drawn.shown, layer.child(print(drawn, bottom, cx)))
        }
    };
    if shown < 1. {
        // A picture that has just come in fades in over the icon it takes the place of.
        square
            .child(div().opacity(1. - shown).child(icon()))
            .child(layer.opacity(shown))
    } else {
        square.child(layer)
    }
}
