//! The icons that Windows has for types of files, as the programs that open them brought them, those that folders were
//! given there, and those of programs. Each is read once at a size, off the UI thread.

use super::{BESIDE_FOLDER, Held, MadeCache, Named, SCALE, keep};
use glint_core::thumbs::{self, FolderIcon};
use glint_model::grid::{LARGEST_THUMB, icon_size, icon_size_near, thumb_step};
use glint_model::num::{nearest_f32, saturating_u32};
use gpui_kit::prelude::*;
use gpui_kit::{App, Pixels, RenderImage, Size, px, size};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

/// The bytes of icons to keep.
const KEPT: usize = 16 << 20;

/// What reads the icon of the files with an extension at a size: [`thumbs::icon_of_type`].
type TypeReader = fn(&str, u32) -> Option<thumbs::Pixels>;

/// What reads the icon of a folder at a size: [`FolderIcon::read`].
type FolderReader = fn(&FolderIcon, u32) -> Option<thumbs::Pixels>;

/// What reads the icon of all other folders at a size: [`thumbs::icon_of_folders`].
type EveryFolderReader = fn(u32) -> Option<thumbs::Pixels>;

/// What the icon of all other folders is asked for by, which no extension is.
const EVERY_FOLDER: &str = "\\";

thread_local! {
    static ICONS: RefCell<MadeCache<Asked>> = RefCell::new(MadeCache::within(KEPT));
    /// The ones that are being read.
    static READING: RefCell<HashSet<Asked>> = RefCell::new(HashSet::new());
    static OF_TYPE: Cell<TypeReader> = const { Cell::new(thumbs::icon_of_type) };
    static OF_FOLDER: Cell<FolderReader> = const { Cell::new(FolderIcon::read) };
    static OF_EVERY_FOLDER: Cell<EveryFolderReader> = const { Cell::new(thumbs::icon_of_folders) };
}

/// Starts a frame for the icons, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    ICONS.with(|icons| icons.borrow_mut().begin_frame(back, evicted));
}

/// Reads the icons of types with `reader` from now on, for a test.
#[cfg(any(test, feature = "test-support"))]
pub fn read_types_with(reader: TypeReader) {
    OF_TYPE.set(reader);
}

/// Reads the icons of folders with `reader` from now on, for a test.
#[cfg(any(test, feature = "test-support"))]
pub fn read_folders_with(reader: FolderReader) {
    OF_FOLDER.set(reader);
}

/// Reads the icon of the folders without one of their own with `reader` from now on, for a test.
#[cfg(any(test, feature = "test-support"))]
pub fn read_every_folder_with(reader: EveryFolderReader) {
    OF_EVERY_FOLDER.set(reader);
}

/// An icon as it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Asked {
    /// Whose it is: the hash of the extension, of the folder's icon or of the program's path.
    of: u64,
    /// How many device pixels its long side has at the most.
    size: u32,
}

impl Asked {
    fn new(of: impl Hash, size: u32) -> Self {
        let mut hasher = DefaultHasher::new();
        of.hash(&mut hasher);
        Self {
            of: hasher.finish(),
            size,
        }
    }
}

impl Named for Asked {
    fn bytes(self) -> usize {
        let side = usize::try_from(self.size).unwrap_or(usize::MAX);
        side.saturating_mul(side).saturating_mul(4)
    }
}

/// Windows' icon of a type of files, of a folder or of a program.
#[derive(Clone, Debug)]
pub struct WindowsIcon {
    /// It, as its maker drew it.
    pub picture: Arc<RenderImage>,
    /// How large it is shown.
    pub size: Size<Pixels>,
}

impl WindowsIcon {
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
pub fn of_type(extension: &str, square: Pixels, cx: &App) -> Option<WindowsIcon> {
    let size = icon_size(thumb_step(f32::from(square), SCALE.with(Cell::get)));
    let reading = || {
        let (extension, reader) = (extension.to_owned(), OF_TYPE.get());
        move || reader(&extension, size)
    };
    icon(Asked::new(extension, size), reading, cx)
}

/// The `given` icon of a folder, as wide as Glint's own folder is in a square `across` wide, and never larger than the
/// `room` there is, where that is little. `None` where it can't be read, and until it was: the windows are drawn again then.
#[must_use]
pub fn of_folder(given: &FolderIcon, across: Pixels, room: Option<Pixels>, cx: &App) -> Option<WindowsIcon> {
    let size = folder_size(across, room);
    let reading = || {
        let (given, reader) = (given.clone(), OF_FOLDER.get());
        move || reader(&given, size)
    };
    icon(Asked::new(given, size), reading, cx)
}

/// The icon that Windows has for the folders without one of their own, as large as [`of_folder`] has theirs. `None` where it
/// can't be read, and until it was: the windows are drawn again then.
#[must_use]
pub fn of_every_folder(across: Pixels, room: Option<Pixels>, cx: &App) -> Option<WindowsIcon> {
    let size = folder_size(across, room);
    let reading = || {
        let reader = OF_EVERY_FOLDER.get();
        move || reader(size)
    };
    icon(Asked::new(EVERY_FOLDER, size), reading, cx)
}

/// How many device pixels the icon of a folder has across beside Glint's own in a square `across` wide, where there is so
/// much `room`.
fn folder_size(across: Pixels, room: Option<Pixels>) -> u32 {
    let device = |side: Pixels| saturating_u32((f32::from(side) * SCALE.with(Cell::get)).round());
    let wide = device(across * (1. - 2. * BESIDE_FOLDER)).min(LARGEST_THUMB);
    // The size nearest to it that icons are drawn for can be a little larger.
    let near = icon_size_near(wide);
    let fits = room.is_none_or(|room| near <= device(room));
    if fits { near } else { wide }
}

/// The icon of the program at `program`, about `across` wide. `None` where it has none, and until it was read: the windows are
/// drawn again then.
#[must_use]
pub fn of_program(program: &Path, across: Pixels, cx: &App) -> Option<WindowsIcon> {
    let wide = saturating_u32((f32::from(across) * SCALE.with(Cell::get)).round());
    let size = icon_size_near(wide);
    let reading = || {
        let program = program.to_owned();
        move || thumbs::icon_of_program(&program, size)
    };
    icon(Asked::new(program, size), reading, cx)
}

/// The icon that is asked for by `now`, which what `reading` gives reads. Until it was read, the one of another size.
fn icon<R>(now: Asked, reading: impl FnOnce() -> R, cx: &App) -> Option<WindowsIcon>
where
    R: FnOnce() -> Option<thumbs::Pixels> + Send + 'static,
{
    match ICONS.with(|icons| icons.borrow_mut().get(now)) {
        Held::Picture(picture) => return Some(WindowsIcon::of(picture, now, now)),
        Held::Undrawable => return None,
        Held::Nothing => {
            if READING.with_borrow_mut(|being_read| being_read.insert(now)) {
                have_read(now, reading(), cx);
            }
        }
    }
    let last = ICONS.with(|icons| icons.borrow_mut().last(|other| other.of == now.of));
    last.map(|(asked, picture)| WindowsIcon::of(picture, asked, now))
}

/// Has `read` read the icon that is `asked` for, off the UI thread, and the windows drawn again then.
fn have_read(asked: Asked, read: impl FnOnce() -> Option<thumbs::Pixels> + Send + 'static, cx: &App) {
    let icon = cx.background_spawn(async move { read().and_then(picture) });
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

    /// A square of one color, `size` pixels wide.
    fn square(size: u32) -> Option<thumbs::Pixels> {
        let pixels = usize::try_from(size * size).ok()?;
        Some(thumbs::Pixels {
            width: size,
            height: size,
            bgra: [0, 0, 255, 255].repeat(pixels),
        })
    }

    /// An icon as large as is asked for, for one type.
    fn square_for_documents(extension: &str, size: u32) -> Option<thumbs::Pixels> {
        square(size).filter(|_| extension == "docx")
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

    #[gpui_kit::test]
    fn a_programs_icon_is_read_from_its_file(cx: &mut TestAppContext) {
        let explorer =
            Path::new(&std::env::var_os("SystemRoot").expect("Windows says where it is")).join("explorer.exe");
        let wide = |program: &Path, cx: &TestAppContext| {
            let icon = cx.read(|cx| of_program(program, px(16.), cx));
            icon.map(|icon| icon.size.width)
        };
        assert_eq!(wide(&explorer, cx), None, "it is being read");
        cx.run_until_parked();
        assert_eq!(wide(&explorer, cx), Some(px(16.)));
        let none = Path::new(r"C:\no such folder\program.exe");
        assert_eq!(wide(none, cx), None);
        cx.run_until_parked();
        assert_eq!(wide(none, cx), None);
    }

    #[gpui_kit::test]
    fn a_folders_icon_is_as_wide_as_glints_folder_beside_it(cx: &mut TestAppContext) {
        // One is there at every size, one only small, and one can't be read.
        let [every, small, none] = [1, 2, 3].map(|place| FolderIcon::in_file("C:\\icons.dll", place));
        read_folders_with(|icon, size| match icon {
            icon if *icon == FolderIcon::in_file("C:\\icons.dll", 1) => square(size),
            icon if *icon == FolderIcon::in_file("C:\\icons.dll", 2) => square(size.min(32)),
            _ => None,
        });
        let wide = |icon: &FolderIcon, across: f32, cx: &mut TestAppContext| {
            let read = |cx: &App| of_folder(icon, px(across), None, cx).map(|icon| icon.size.width);
            let wide = |cx: &TestAppContext| cx.read(read);
            wide(cx);
            cx.run_until_parked();
            wide(cx).map(f32::from)
        };
        // In a row, a small tile, a larger one and the largest. Glint's folder takes ten twelfths of these squares.
        let squares = [20., 60., 94., 308.];
        assert_eq!(
            squares.map(|across| wide(&every, across, cx)),
            [16., 48., 78., 256.].map(Some)
        );
        assert_eq!(
            squares.map(|across| wide(&small, across, cx)),
            [16., 32., 32., 32.].map(Some)
        );
        assert_eq!(squares.map(|across| wide(&none, across, cx)), [None; 4]);
        // Icons are drawn for 128 pixels, and there are only 120.
        let mut within = |room: Option<Pixels>| {
            let wide =
                |cx: &TestAppContext| cx.read(|cx| of_folder(&every, px(142.), room, cx).map(|icon| icon.size.width));
            wide(cx);
            cx.run_until_parked();
            wide(cx)
        };
        assert_eq!(
            [None, Some(px(130.)), Some(px(120.))].map(&mut within),
            [128., 128., 118.].map(|wide| Some(px(wide)))
        );
    }
}
