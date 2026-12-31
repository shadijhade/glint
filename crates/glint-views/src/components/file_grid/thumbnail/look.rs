//! What a tile draws in its square: a picture, a stand-in from another size, or what a file of its type is shown by
//! ([`Face`]), and how big it is drawn.

use super::{
    App, Arc, Div, FileEntry, FluentBuilder, IconName, InteractiveElement, IntoElement, Kind, ParentElement, Pixels,
    RenderImage, Size, Styled, TestSupportExt, div, img, pixels_of, px, size, theme,
};
use crate::art::WindowsIcon;
use crate::explorer::try_explorer;
use glint_core::thumbs::FolderIcon;
use glint_model::file_types::{Icon as KindIcon, folder_kind, kind_of, kind_of_name};
use glint_model::location::Location;
use glint_model::paths::{server_alone, split_device};
use glint_model::style::Tiles;
use std::f32::consts::FRAC_1_SQRT_2;
use std::ops::Range;

/// A picture, sized for the square it goes in, in logical pixels.
#[derive(Clone)]
pub struct Drawn {
    pub image: Arc<RenderImage>,
    /// It is the file's own icon (a program's, a shortcut's) or its type's, not a picture of what is in the file.
    pub icon: bool,
    /// It has an edge, as a photo or a page has. Of a logo or a 3D model one sees the thing alone, and what is around it is
    /// see-through.
    pub is_sheet: bool,
    pub width: f32,
    pub height: f32,
    /// How much of the picture shows, 0 to 1: under 1 for the moment after a file's first picture came in, while it
    /// fades in over its icon ([`super::Thumbnails::look_arriving`]); always 1 from [`super::Thumbnails::look`].
    pub shown: f32,
}

/// Whether a picture is a sheet ([`Drawn::is_sheet`]): most of what is along its edge can be seen. The corners of a sheet can
/// be round.
pub(super) fn is_sheet(image: &RenderImage) -> bool {
    let (width, height) = pixels_of(image);
    let (wide, high) = (width as usize, height as usize);
    let pixels = image.as_bytes(0).unwrap_or_default().as_chunks::<4>().0;
    let rows = (0..wide).flat_map(|x| [x, (high - 1) * wide + x]);
    let columns = (0..high).flat_map(|y| [y * wide, (y + 1) * wide - 1]);
    let edge = rows.chain(columns).filter_map(|at| pixels.get(at));
    let seen = edge.filter(|pixel| pixel[3] >= 128).count();
    seen * 4 >= (wide + high) * 2 * 3
}

/// How long a file's first picture takes to fade in over its icon.
pub(super) const ARRIVE: std::time::Duration = std::time::Duration::from_millis(150);

/// What a tile draws in its square.
#[derive(Clone)]
pub enum Look {
    /// What a file of its type is shown by ([`Face`]): no thumbnail yet, or none at all. It stays until the picture is in,
    /// so a tile never blinks out first.
    Icon,
    /// This size's picture, or the icon that the file or its type has for it.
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

/// How much of a tile's square Glint's own picture of a folder fills: nearly all of it, and more in a large tile
/// ([`icon_across`]). A file's page fills a little less.
const FOLDER_FILLS: f32 = 0.92;
const PAGE_FILLS: f32 = 0.84;

/// Between which sizes of a tile's square, in rem, a folder grows from its share of it until it is as wide as a photo.
const FOLDER_GROWS: Range<f32> = 8.0..16.0;

/// How wide the square of Glint's own picture is in a tile's `box_px` square: that of a `folder`, or of a file's page.
///
/// A folder is heavier to the eye than a page, so in a small tile it leaves some room beside it. That room would grow with
/// the tile, and in a large one a folder is as wide as a photo instead: two folders are then as near each other as two
/// photos are. With [`wide_folders`](glint_model::store::GridSettings::wide_folders) it is so in a tile of any size. What is
/// empty in the square of its picture reaches past the tile's.
pub fn icon_across(folder: bool, box_px: f32, cx: &App) -> f32 {
    if !folder {
        return (box_px * PAGE_FILLS).round();
    }
    let grown = if crate::state::settings(cx).grid.wide_folders {
        1.
    } else {
        let rems = box_px / f32::from(theme::rem_size(cx));
        ((rems - FOLDER_GROWS.start) / (FOLDER_GROWS.end - FOLDER_GROWS.start)).clamp(0., 1.)
    };
    // As wide as a photo, but never so large that what is over its foot could reach over the tile's square.
    let as_wide = 1. / (1. - 2. * crate::art::beside(true, cx));
    let most = as_wide.min(1. / (1. - crate::art::under(true, cx)));
    (box_px * (FOLDER_FILLS + (most - FOLDER_FILLS) * grown)).round()
}

/// How far below the middle of its `box_px` square a tile draws Glint's own picture of a folder, or of a file,
/// `icon_px` across: so far that it stands no more than a rem over the name, however big the tile is. On a shelf it stands
/// on the board.
pub fn lowered(folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Pixels {
    let to_the_foot = to_the_foot(folder, box_px, icon_px, cx);
    if theme::tiles(cx) == Tiles::Shelf {
        return to_the_foot;
    }
    (to_the_foot - theme::rem_size(cx)).max(px(0.))
}

/// [`lowered`], so far that it stands on the foot of the square.
fn to_the_foot(folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Pixels {
    px((box_px - icon_px) / 2. + icon_px * crate::art::under(folder, cx))
}

/// Where the lower corners of what a tile draws are, in logical pixels: its marks stand on them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corners {
    /// From either side of the tile's square.
    pub side: f32,
    /// From its foot.
    pub foot: f32,
}

/// How round the lower corners of Glint's folder and of its page are, as a share of the picture's square.
pub(super) const ROUND: f32 = 5. / 48.;

/// The corners of what a tile draws for `look` in its `box_px` square, where Glint's own picture is `icon_px` across and of
/// a `folder` or a file. A narrow picture's are taken to be a little apart, as there can be marks on both, and those of a
/// large folder or page a little further in: they are so round that a mark at the very corner would stand beside them.
pub fn corners(look: &Look, folder: bool, box_px: f32, icon_px: f32, cx: &App) -> Corners {
    let (folder, across) = match look {
        Look::Picture(drawn) | Look::StandIn(drawn) if !drawn.icon => {
            let side = (box_px - drawn.width) / 2.;
            return Corners {
                side: side.min(box_px / 4.),
                foot: 0.,
            };
        }
        Look::Folder(_) => (true, icon_across(true, box_px, cx)),
        Look::Picture(_) | Look::StandIn(_) | Look::Icon => (folder, icon_px),
    };
    let around = (box_px - across) / 2.;
    let lowered = f32::from(lowered(folder, box_px, across, cx));
    // How far in the round part begins on the way to the middle, but for the room that a mark leaves by itself.
    let round = across * ROUND * (1. - FRAC_1_SQRT_2) - f32::from(theme::rem_size(cx)) / 4.;
    let further = round.max(0.);
    Corners {
        side: around + across * crate::art::beside(folder, cx) + further,
        foot: around + across * crate::art::under(folder, cx) - lowered + further,
    }
}

/// The id by which a test finds a folder that is drawn by the icon it was given in Windows.
pub(crate) const GIVEN_ICON: &str = "folder-given-icon";

/// What a file is shown by where there is no picture of what is in it: the icon that Windows has for its type, if the
/// person would rather have that ([`WindowsIcons`](glint_model::store::WindowsIcons)), or Glint's own picture of its kind.
/// A folder has the icon it was given in Windows, else Glint's picture, or Windows' own for folders where the person would
/// rather have that.
pub struct Face {
    kind: &'static Kind,
    pub(super) windows: Option<WindowsIcon>,
    /// What its name ends in, where the theme has a drawing for the files that end so alone.
    ending: Option<gpui_kit::SharedString>,
}

impl Face {
    /// That of `entry`, in the place of a thumbnail `square` wide. A folder's is in the place of Glint's own picture of it.
    pub fn of(entry: &FileEntry, square: Pixels, cx: &App) -> Self {
        Self::within(entry, square, None, cx)
    }

    /// That of `entry` in a tile's `box_px` square, where Glint's own picture is `icon_px` across.
    pub fn in_tile(entry: &FileEntry, box_px: f32, icon_px: f32, cx: &App) -> Self {
        let square = if entry.dir { icon_px } else { box_px };
        Self::within(entry, px(square), Some(px(box_px)), cx)
    }

    /// [`Face::of`], where an icon that a folder was given has only so much `room`.
    fn within(entry: &FileEntry, square: Pixels, room: Option<Pixels>, cx: &App) -> Self {
        if entry.dir {
            let given = try_explorer(cx).and_then(|explorer| explorer.read(cx).icon_of(entry, cx));
            return Self::of_folder(given.as_deref(), true, square, room, cx);
        }
        Self::with(kind_of(entry), entry.ext(), square, cx)
    }

    /// [`Face::of`] for the folder at `place`, where that is only named.
    pub fn at(place: &Location, square: Pixels, cx: &App) -> Self {
        let given = try_explorer(cx).and_then(|explorer| explorer.read(cx).icon_at(place, cx));
        Self::of_folder(given.as_deref(), is_folder(place), square, None, cx)
    }

    /// That of a folder which was `given` an icon, or of a place that `is_folder` or looks like something else.
    fn of_folder(given: Option<&FolderIcon>, is_folder: bool, square: Pixels, room: Option<Pixels>, cx: &App) -> Self {
        let has_windows = has_windows_folders(cx);
        let given = given.filter(|icon| has_windows || !icon.is_of_windows());
        let windows = given.and_then(|icon| crate::art::of_folder(icon, square, room, cx));
        let every = || {
            let wanted = has_windows && is_folder;
            wanted.then(|| crate::art::of_every_folder(square, room, cx)).flatten()
        };
        Self {
            kind: folder_kind(),
            windows: windows.or_else(every),
            ending: None,
        }
    }

    /// [`Face::of`] for a file called `name` that wasn't read.
    pub fn named(name: &str, square: Pixels, cx: &App) -> Self {
        let name = name.to_lowercase();
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        Self::with(kind_of_name(&name), extension, square, cx)
    }

    fn with(kind: &'static Kind, extension: &str, square: Pixels, cx: &App) -> Self {
        let windows = crate::state::settings(cx).windows_icons.has(extension);
        let windows = windows.then(|| crate::art::of_type(extension, square, cx)).flatten();
        // What a theme has drawn for files that end so alone.
        let ending = crate::art::has_own_ending(extension, cx).then(|| extension.to_lowercase().into());
        Self { kind, windows, ending }
    }

    /// Whether it is Windows' icon.
    #[must_use]
    pub fn is_of_windows(&self) -> bool {
        self.windows.is_some()
    }

    /// It, in a square `across` wide: Windows' icon in the middle of it or, with `bottom`, on the foot that Glint's own
    /// picture has there.
    pub fn drawn(&self, across: Pixels, bottom: bool, cx: &App) -> Div {
        let Some(icon) = &self.windows else {
            return match &self.ending {
                Some(ending) => crate::art::kind_ending(self.kind, ending, across, cx),
                None => crate::art::kind(self.kind, across, cx),
            };
        };
        let icon = own_icon((&icon.picture, icon.size), self.kind, across, bottom, cx);
        icon.when(self.kind.icon == KindIcon::Folder, |icon| {
            icon.child(div().id(GIVEN_ICON).test_support().absolute())
        })
    }

    /// How far below the middle of its `box_px` square a tile draws a folder's, `icon_px` across, as [`lowered`] says it. An
    /// icon that it was given can be as high as the square, and goes further down where it would reach over its top.
    pub fn lowered(&self, box_px: f32, icon_px: f32, cx: &App) -> Pixels {
        let lowered = lowered(true, box_px, icon_px, cx);
        match &self.windows {
            Some(icon) if !is_lost(icon.size, px(icon_px)) => {
                let room_under = px(box_px) - icon.size.height;
                lowered.max(to_the_foot(true, box_px, icon_px, cx) - room_under)
            }
            _ => lowered,
        }
    }
}

/// Whether the person has Windows' icons for folders.
pub(in crate::components::file_grid) fn has_windows_folders(cx: &App) -> bool {
    crate::state::try_settings(cx).is_some_and(|settings| settings.windows_icons.folders)
}

/// Whether `place` is a folder in another one: a drive, a share, a phone or an archive looks like what it is.
fn is_folder(place: &Location) -> bool {
    match place {
        Location::Disk(path) => {
            path.parent().is_some() && path.to_str().is_none_or(|path| server_alone(path).is_none())
        }
        Location::Archive { inside, .. } => !inside.is_empty(),
        Location::Device(path) => path
            .to_str()
            .and_then(split_device)
            .is_some_and(|(_, rest)| !rest.is_empty()),
        Location::Place(_) => false,
    }
}

/// The picture of a file or a folder, `across` wide, where none of what is in it is shown ([`Face`]).
pub fn picture_of(entry: &FileEntry, across: Pixels, cx: &App) -> Div {
    Face::of(entry, across, cx).drawn(across, false, cx)
}

/// The `icon` of a file, of its type or of a folder, and how large it is shown, in the square its kind's picture would have,
/// `across` wide: in the middle of it or, with `bottom`, on the foot that picture has there. One that is too small for the
/// square ([`is_lost`]) stands on the kind's picture, in the place of its sign.
fn own_icon(icon: (&Arc<RenderImage>, Size<Pixels>), kind: &Kind, across: Pixels, bottom: bool, cx: &App) -> Div {
    let (icon, size) = icon;
    let is_folder = kind.icon == KindIcon::Folder;
    if is_lost(size, across) {
        let color = theme::kind_tone(kind, cx).color;
        return if is_folder {
            crate::art::folder_with(across, color, icon.clone(), size, cx)
        } else {
            crate::art::page_with(across, color, icon.clone(), size, cx)
        };
    }
    let under = if bottom {
        across * crate::art::under(is_folder, cx)
    } else {
        (across - size.height) / 2.
    };
    let icon = img(icon.clone())
        .absolute()
        .left((across - size.width) / 2.)
        .bottom(under)
        .w(size.width)
        .h(size.height);
    div().relative().flex_none().size(across).child(icon)
}

/// The folder that a shortcut leads to, in a square `across` wide: with the sign of a link on it, or Windows' icon where the
/// person has those for folders.
fn linked_folder(across: Pixels, bottom: bool, cx: &App) -> Div {
    let windows = has_windows_folders(cx).then(|| crate::art::of_every_folder(across, None, cx));
    if let Some(icon) = windows.flatten() {
        own_icon((&icon.picture, icon.size), folder_kind(), across, bottom, cx)
    } else {
        let color = theme::kind_tone(folder_kind(), cx).color;
        crate::art::folder(across, color, Some(IconName::Link), cx)
    }
}

/// Whether an icon of this `size` is too small for a square `across` wide: alone it would be lost there, and made larger a
/// blur.
fn is_lost(size: Size<Pixels>, across: Pixels) -> bool {
    size.width.max(size.height) * 2. <= across
}

/// A picture of what is in a file. A tile's is a small print: rounded, lifted off the sheet. A row's stays a plain square
/// with its corners just taken off. What has no edge stands there as it is: one would see the shadow through it.
fn print(drawn: &Drawn, bottom: bool, cx: &App) -> impl IntoElement + use<> {
    let picture = img(drawn.image.clone())
        .w(px(drawn.width))
        .h(px(drawn.height))
        .flex_none();
    if !drawn.is_sheet {
        picture
    } else if bottom {
        picture
            .rounded(theme::size::RADIUS)
            .shadow(theme::elevation::raised(cx))
    } else {
        picture.rounded(px(2.))
    }
}

/// A tile's thumbnail square: the file's `face`, `icon_px` square, until the picture is in; then the picture, centred and
/// (with `bottom`) sitting on the bottom of its square as in File Explorer, so names line up under pictures of any
/// shape ([`lowered`] for the face). A file's own icon stands where that did (`own_icon`), and so does the folder a
/// shortcut leads to, with the sign of a link on it.
pub fn thumbnail_square(look: &Look, face: &Face, box_px: f32, icon_px: f32, bottom: bool, cx: &App) -> Div {
    // Where Glint's own picture of a folder or a file stands, `across` wide.
    let stood = |picture: Div, folder: bool, across: f32| {
        if bottom {
            picture.relative().top(lowered(folder, box_px, across, cx))
        } else {
            picture
        }
    };
    let icon = || {
        let icon = face.drawn(px(icon_px), bottom, cx);
        stood(icon, face.kind.icon == KindIcon::Folder, icon_px)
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
            let across = if bottom { icon_across(true, box_px, cx) } else { icon_px };
            let folder = linked_folder(px(across), bottom, cx);
            (*shown, layer.child(stood(folder, true, across)))
        }
        Look::Picture(drawn) | Look::StandIn(drawn) if drawn.icon => {
            let size = size(px(drawn.width), px(drawn.height));
            let icon = own_icon((&drawn.image, size), face.kind, px(icon_px), bottom, cx);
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
