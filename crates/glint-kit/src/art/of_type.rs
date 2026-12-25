//! The icons that Windows has for types of files, as the programs that open them brought them. Each is read once at a size,
//! off the UI thread.

use super::{Held, MadeCache, Named, SCALE, keep};
use glint_core::thumbs;
use glint_model::grid::{icon_size, thumb_step};
use glint_model::num::nearest_f32;
use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, RenderImage, Size, px, size};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// The bytes of icons to keep.
const KEPT: usize = 16 << 20;

/// What reads the icon of the files with an extension at a size: [`thumbs::icon_of_type`].
type Reader = fn(&str, u32) -> Option<thumbs::Pixels>;

thread_local! {
    static ICONS: RefCell<MadeCache<Asked>> = RefCell::new(MadeCache::within(KEPT));
    /// The ones that are being read.
    static READING: RefCell<HashSet<Asked>> = RefCell::new(HashSet::new());
    static READER: Cell<Reader> = const { Cell::new(thumbs::icon_of_type) };
}

/// Starts a frame for the icons, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    ICONS.with(|icons| icons.borrow_mut().begin_frame(back, evicted));
}

/// Reads icons with `reader` from now on, for a test.
#[cfg(any(test, feature = "test-support"))]
pub fn read_types_with(reader: Reader) {
    READER.set(reader);
}

/// An icon as it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Asked {
    /// Whose it is: the hash of the extension.
    of: u64,
    /// How many device pixels its long side has at the most.
    size: u32,
}

impl Named for Asked {
    fn bytes(self) -> usize {
        let side = usize::try_from(self.size).unwrap_or(usize::MAX);
        side.saturating_mul(side).saturating_mul(4)
    }
}

/// Windows' icon of a type of files.
#[derive(Clone, Debug)]
pub struct TypeIcon {
    /// It, as its maker drew it.
    pub picture: Arc<RenderImage>,
    /// How large it is shown.
    pub size: Size<Pixels>,
}

impl TypeIcon {
    /// `picture`, which was read for `asked` device pixels, in the place of one for `now`: one device pixel of it to one, or
    /// about as large as that one will be.
    fn of(picture: Arc<RenderImage>, asked: Asked, now: Asked) -> Self {
        let device = picture.size(0);
        let share = nearest_f32(now.size) / nearest_f32(asked.size) / SCALE.with(Cell::get);
        let side = |pixels: i32| px(nearest_f32(pixels) * share);
        Self {
            picture,
            size: size(side(device.width.0), side(device.height.0)),
        }
    }
}

/// The icon that Windows has for the files with this `extension`, in lower case and without its dot, as large as a program's
/// own is in the place of a thumbnail `square` wide. `None` where it has only a plain page for them, and until it was read:
/// the windows are drawn again then.
#[must_use]
pub fn of_type(extension: &str, square: Pixels, cx: &App) -> Option<TypeIcon> {
    let mut hasher = DefaultHasher::new();
    extension.hash(&mut hasher);
    let now = Asked {
        of: hasher.finish(),
        size: icon_size(thumb_step(f32::from(square), SCALE.with(Cell::get))),
    };
    match ICONS.with(|icons| icons.borrow_mut().get(now)) {
        Held::Picture(picture) => return Some(TypeIcon::of(picture, now, now)),
        Held::Undrawable => return None,
        Held::Nothing => read(extension, now, cx),
    }
    // Until then the one of another size.
    let last = ICONS.with(|icons| icons.borrow_mut().last(|other| other.of == now.of));
    last.map(|(asked, picture)| TypeIcon::of(picture, asked, now))
}

/// Has the icon that is `asked` for read, unless it is being read.
fn read(extension: &str, asked: Asked, cx: &App) {
    if !READING.with_borrow_mut(|reading| reading.insert(asked)) {
        return;
    }
    let (extension, reader) = (extension.to_owned(), READER.get());
    let icon = cx.background_spawn(async move { reader(&extension, asked.size).and_then(picture) });
    cx.spawn(async move |cx| {
        let icon = icon.await;
        READING.with_borrow_mut(|reading| reading.remove(&asked));
        keep(&ICONS, asked, icon);
        cx.update(App::refresh_windows);
    })
    .detach();
}

/// `pixels` as GPUI draws them. `None` when they don't fill the size they say.
fn picture(pixels: thumbs::Pixels) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    /// A square of one color, as large as is asked for, for one type.
    fn square_for_documents(extension: &str, size: u32) -> Option<thumbs::Pixels> {
        let pixels = usize::try_from(size * size).ok()?;
        (extension == "docx").then(|| thumbs::Pixels {
            width: size,
            height: size,
            bgra: [0, 0, 255, 255].repeat(pixels),
        })
    }

    #[gpui_kit::test]
    fn a_types_icon_is_read_once_for_each_size_and_the_last_one_stands_in_for_it(cx: &mut TestAppContext) {
        read_types_with(square_for_documents);
        // How many pixels the icon has across, and how wide it is shown.
        let icon = |extension: &str, square: f32, cx: &TestAppContext| {
            let icon = cx.read(|cx| of_type(extension, px(square), cx));
            icon.map(|icon| (icon.picture.size(0).width.0, icon.size.width))
        };
        assert_eq!(icon("docx", 64., cx), None, "it is being read");
        assert_eq!(icon("docx", 64., cx), None);
        cx.run_until_parked();
        assert_eq!(icon("docx", 64., cx), Some((48, px(48.))));
        assert_eq!(
            icon("docx", 96., cx),
            Some((48, px(64.))),
            "as large as the one that is read now"
        );
        cx.run_until_parked();
        assert_eq!(icon("docx", 96., cx), Some((64, px(64.))));

        // A type that Windows has none for is asked about once too.
        assert_eq!(icon("xyz", 64., cx), None);
        cx.run_until_parked();
        read_types_with(|_, _| panic!("all of them were read"));
        assert_eq!(icon("xyz", 64., cx), None);
        assert_eq!(icon("docx", 64., cx), Some((48, px(48.))));
        cx.run_until_parked();
    }
}
