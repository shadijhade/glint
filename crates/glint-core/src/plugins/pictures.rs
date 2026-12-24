//! Pictures for plugins. What a plugin's code has of a picture is a recipe: what it comes from, and the steps that are
//! done with that. Glint makes it where it is needed, small for a page and whole for a file, so that no pixels go back and
//! forth between the two. What a recipe comes from are files that the code may read, and nothing else.

mod kept;
mod plan;
mod source;
mod steps;
mod written;

use super::begun::Begun;
use super::files::Files;
use crate::host::async_runtime::block_on;
use crate::thumbs::Pixels;
use crate::{said, threads};
use glint_model::english;
use glint_model::num::usize_from_u64;
use glint_model::plugins::ask::Format;
use glint_model::plugins::picture::{MOST_PIXELS, Picture, Size, Source, Step};
use glint_model::plugins::wire::Failure;
use kept::{Kept, Key};
use plan::{Own, Plan, Use};
use source::Opened;
use std::fmt::{Debug, Display};
use std::num::NonZero;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};
use std::thread::available_parallelism;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit, oneshot};

/// How many MB the pictures that are made at once take. One that needs more has all of it for itself.
const ROOM: u32 = 1024;

/// How many bytes of a new file go to the code at once.
const PIECE: usize = 4 << 20;

/// The most files that Glint writes for a plugin, or has for it, at once.
const MOST_FILES: usize = 4;

/// The most pixels that go to the code itself.
const MOST_GIVEN: u64 = 16 << 20;

/// Whether somebody still waits for a picture. This is asked again and again while it is made.
pub(super) type Wanted<'a> = &'a dyn Fn() -> bool;

/// Reads what an SVG consists of.
type ReadsSvgs = dyn Fn(&[u8]) -> Option<Box<dyn Drawing>> + Send + Sync;

/// Who draws SVGs, which takes what a window draws with.
static SVGS: OnceLock<Box<ReadsSvgs>> = OnceLock::new();

/// How many pictures are made at once, for all plugins together: each step of one is done on all of the PC's cores.
static TURNS: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(available_parallelism().map_or(2, NonZero::get).clamp(2, 8)));

/// What is left of the [`ROOM`].
static FREE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(usize_from_u64(ROOM.into())));

/// What a picture is looked at in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// How many pixels of the screen it has.
    pub size: Size,
    /// How many of them a pixel of the picture has across and down: a picture is no larger on a screen with more of them,
    /// but sharper, where there is more of it than that takes.
    pub density: f64,
}

/// An SVG that can be drawn.
pub trait Drawing: Debug {
    /// How wide and high it is by itself, in pixels.
    fn size(&self) -> (f32, f32);

    /// It with as many pixels as `size` says, or a few less where it can't have those.
    fn at(&self, size: Size) -> Option<Pixels>;
}

/// A picture for a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// As many pixels of it as its frame has for it, or all there are.
    pub pixels: Arc<Pixels>,
    /// How large it is by itself.
    pub size: Size,
}

/// What a plugin has of pictures.
#[derive(Debug)]
pub(super) struct Pictures {
    /// The files that its code has begun to fetch.
    pub(super) rests: Begun<Rest>,
    /// How many more can be written for it.
    files: Arc<Semaphore>,
    kept: Kept,
}

/// A file with a picture that the code fetches piece by piece, as one can be larger than a message.
#[derive(Debug)]
pub(super) struct Rest {
    bytes: Vec<u8>,
    /// How many of them it has.
    at: Mutex<usize>,
    /// The next file is only written when this one is gone.
    _file: Option<OwnedSemaphorePermit>,
}

/// A picture under way, with those that are put over it.
struct Making<'a> {
    /// What the code may read.
    files: Option<&'a Files>,
    /// What was read before, for a picture that is only looked at.
    kept: Option<&'a Kept>,
    wanted: Wanted<'a>,
    /// Its part of the [`ROOM`].
    room: Option<SemaphorePermit<'static>>,
    /// How many pixels the pictures have that wait for the one that is put over them.
    waiting: u64,
}

/// From now on `reads` reads SVGs. Without that, or when somebody has said so before, this changes nothing.
pub fn read_svgs_by(reads: impl Fn(&[u8]) -> Option<Box<dyn Drawing>> + Send + Sync + 'static) {
    let _ = SVGS.set(Box::new(reads));
}

/// The SVG that consists of `bytes`, if it is one and somebody reads them.
fn read_svg(bytes: &[u8]) -> Option<Box<dyn Drawing>> {
    SVGS.get().and_then(|reads| reads(bytes))
}

/// What `work` makes of pictures, on a thread of its own as soon as it has a turn.
///
/// # Errors
///
/// Its own, or when there is no such thread.
pub(super) async fn in_turn<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    let turn = TURNS.acquire().await;
    let (answer, made) = oneshot::channel();
    let started = threads::spawn_named("plugin-picture", move || {
        glint_win::com::mta();
        let _ = answer.send(work());
        drop(turn);
    });
    started.map_err(|error| Failure::Broken(error.to_string()))?;
    let made = made.await;
    made.map_err(|_| Failure::Broken("a picture couldn't be made".into()))?
}

/// A `picture` of no plugin's as it is seen in its `frame`, such as one that the marketplace has. Files that it has to be
/// read from don't belong in it. `None` when it can't be made. Whoever doesn't need it any more drops this.
pub async fn draw(picture: Picture, frame: Frame) -> Option<Drawn> {
    // This is there as long as somebody waits.
    let waits = Arc::new(());
    let waiting = Arc::downgrade(&waits);
    let made = in_turn(move || {
        let is_wanted = || waiting.strong_count() > 0;
        Making::new(None, &is_wanted).make(&picture, Use::Seen(frame))
    });
    made.await.ok()
}

impl Pictures {
    pub(super) fn new() -> Self {
        Self {
            rests: Begun::new("file with a picture", MOST_FILES),
            files: Arc::new(Semaphore::new(MOST_FILES)),
            kept: Kept::default(),
        }
    }

    /// Waits until another file can be written for the plugin. It has fetched one, or that was for a call that is over.
    pub(super) async fn file(&self) -> Option<OwnedSemaphorePermit> {
        self.files.clone().acquire_owned().await.ok()
    }

    /// `picture` as it is seen in its `frame`. What it comes from is kept, as somebody may move a slider.
    ///
    /// # Errors
    ///
    /// When it can't be made, or nobody has `wanted` it any more.
    pub(super) fn drawn(
        &self,
        files: &Files,
        picture: &Picture,
        frame: Frame,
        wanted: Wanted,
    ) -> Result<Drawn, Failure> {
        let mut making = Making::new(Some(files), wanted);
        making.kept = Some(&self.kept);
        making.make(picture, Use::Seen(frame))
    }
}

/// `picture` as it is seen in its `frame`, for once.
///
/// # Errors
///
/// When it can't be made, or nobody has `wanted` it any more.
pub(super) fn drawn_once(files: &Files, picture: &Picture, frame: Frame, wanted: Wanted) -> Result<Drawn, Failure> {
    Making::new(Some(files), wanted).make(picture, Use::Seen(frame))
}

/// `picture` with `side` pixels each way at most.
pub(super) fn within(picture: Arc<Pixels>, side: u32) -> Arc<Pixels> {
    let whole = Size {
        width: picture.width,
        height: picture.height,
    };
    let most = Size {
        width: side,
        height: side,
    };
    steps::fitted(picture, whole.within(most))
}

/// `picture` as the bytes of a PNG.
///
/// # Errors
///
/// When Windows can't write one.
pub(super) fn png(picture: Pixels) -> Result<Vec<u8>, Failure> {
    written::written(picture, Format::Png, 100.0)
}

/// What only a window draws has no pixels here.
fn for_the_window() -> Failure {
    Failure::Broken("what `looks` draws can only be shown on a page".into())
}

/// How large `picture` is, and how many pages there are where it comes from.
///
/// # Errors
///
/// When it can't be read, or nobody has `wanted` it any more.
pub(super) fn size(files: &Files, picture: &Picture, wanted: Wanted) -> Result<(Size, u32), Failure> {
    let opened = match &picture.from {
        Source::Item(seen) => {
            let (path, file, _) = files.contents(&seen.path)?;
            Opened::of_file(seen, &path, file, wanted)?
        }
        Source::File(bytes) => Opened::of_bytes(bytes.get())?,
        Source::Pixels { size, .. } => return Ok((picture.size(*size), 1)),
        Source::Look(_) | Source::Sign(_) => return Err(for_the_window()),
    };
    Ok((picture.size(opened.own.size), opened.pages))
}

/// All pixels of `picture`: row after row, each its red, green, blue and alpha.
///
/// # Errors
///
/// When it can't be made or there are too many for the code, or nobody has `wanted` it any more.
pub(super) fn pixels(files: &Files, picture: &Picture, wanted: Wanted) -> Result<(Size, Vec<u8>), Failure> {
    let (size, _) = size(files, picture, wanted)?;
    if size.pixels() > MOST_GIVEN {
        let why = format!("the pixels of a picture of {MOST_GIVEN} at most can be had");
        return Err(Failure::Broken(why));
    }
    let made = Making::new(Some(files), wanted).make(picture, Use::Kept)?;
    let mut rgba = Arc::unwrap_or_clone(made.pixels).bgra;
    swap(&mut rgba);
    Ok((made.size, rgba))
}

/// A file of this `format` that has all of `picture`, as good as `quality` says, from 1 to 100.
///
/// # Errors
///
/// When it can't be made or written, or nobody has `wanted` it any more.
pub(super) fn encoded(
    files: &Files,
    picture: &Picture,
    (format, quality): (Format, f64),
    wanted: Wanted,
) -> Result<Vec<u8>, Failure> {
    let mut making = Making::new(Some(files), wanted);
    let made = making.make(picture, Use::Kept)?;
    making.goes_on()?;
    written::written(Arc::unwrap_or_clone(made.pixels), format, quality)
}

impl Rest {
    /// The first of the `bytes` of a `file`, and what is left then, if anything is.
    pub(super) fn of(bytes: Vec<u8>, file: Option<OwnedSemaphorePermit>) -> (Vec<u8>, Option<Self>) {
        if bytes.len() <= PIECE {
            return (bytes, None);
        }
        let first = bytes[..PIECE].to_vec();
        let rest = Self {
            bytes,
            at: Mutex::new(PIECE),
            _file: file,
        };
        (first, Some(rest))
    }

    /// The next of them, and whether they are the last.
    pub(super) fn next(&self) -> (Vec<u8>, bool) {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let end = (*at + PIECE).min(self.bytes.len());
        let next = self.bytes[*at..end].to_vec();
        *at = end;
        (next, end == self.bytes.len())
    }
}

impl<'a> Making<'a> {
    fn new(files: Option<&'a Files>, wanted: Wanted<'a>) -> Self {
        Self {
            files,
            kept: None,
            wanted,
            room: None,
            waiting: 0,
        }
    }

    /// `picture`, made for this `use_`.
    ///
    /// # Errors
    ///
    /// When it can't be, or nobody wants it any more.
    fn make(&mut self, picture: &Picture, use_: Use) -> Result<Drawn, Failure> {
        self.goes_on()?;
        let (own, plan, mut made) = self.read(picture, use_)?;
        for planned in &plan.steps {
            self.goes_on()?;
            let step = &picture.steps[planned.at];
            let over = if let Step::Put { picture: over, .. } = step {
                let waiting = pixels_of(&made);
                self.waiting += waiting;
                let over = self.make(
                    over,
                    if use_ == Use::Kept {
                        use_
                    } else {
                        Use::Put(planned.scale)
                    },
                );
                self.waiting -= waiting;
                Some(over?.pixels)
            } else {
                None
            };
            made = steps::done(made, step, *planned, over.as_deref());
        }
        let size = picture.size(own.size);
        if let Use::Put(scale) = use_ {
            // One of pixels is as large as it is and no larger until here.
            made = steps::fitted(made, size.scaled(scale));
        }
        Ok(Drawn { pixels: made, size })
    }

    /// What `picture` comes from, as large as it is needed for this `use_`, with its own size and what is left to do.
    ///
    /// # Errors
    ///
    /// When it can't be read, or nobody wants it any more.
    fn read(&mut self, picture: &Picture, use_: Use) -> Result<(Own, Plan, Arc<Pixels>), Failure> {
        let (opened, key) = match &picture.from {
            Source::File(bytes) => (Opened::of_bytes(bytes.get())?, None),
            Source::Pixels { bytes, size } => {
                let mut bgra = bytes.get().to_vec();
                swap(&mut bgra);
                let Size { width, height } = *size;
                (Opened::made(Pixels { width, height, bgra }), None)
            }
            Source::Look(_) | Source::Sign(_) => return Err(for_the_window()),
            Source::Item(seen) => {
                let files = self.files.ok_or_else(|| Failure::Refused(seen.path.clone()))?;
                let (path, file, _) = files.contents(&seen.path)?;
                let key = Key::new(&path, &file, seen);
                if let Some(own) = self.kept.and_then(|kept| kept.own(&key)) {
                    let plan = Plan::of(own, &picture.steps, use_);
                    if let Some(pixels) = self.kept.and_then(|kept| kept.find(&key, plan.read)) {
                        self.takes_room(&plan)?;
                        return Ok((own, plan, pixels));
                    }
                }
                (Opened::of_file(seen, &path, file, self.wanted)?, Some(key))
            }
        };
        let own = opened.own;
        let plan = Plan::of(own, &picture.steps, use_);
        self.takes_room(&plan)?;
        self.goes_on()?;
        let pixels = Arc::new(opened.at(plan.read, self.wanted)?);
        if let (Some(kept), Some(key)) = (self.kept, key) {
            kept.add(key, own, pixels.clone());
        }
        Ok((own, plan, pixels))
    }

    /// Waits until there is room for a picture that is made as `plan` says, beside those that wait for it.
    ///
    /// # Errors
    ///
    /// When it is too large.
    fn takes_room(&mut self, plan: &Plan) -> Result<(), Failure> {
        let most = plan.most_pixels();
        if most > MOST_PIXELS || self.waiting + most > 2 * MOST_PIXELS {
            return Err(too_large());
        }
        // Each step has the one before it and the one after it. Nobody waits here with something that others wait for.
        let bytes = (self.waiting + 2 * most) * 4;
        let room = u32::try_from(bytes >> 20).unwrap_or(ROOM).clamp(1, ROOM);
        self.room = None;
        self.room = block_on(FREE.acquire_many(room)).ok();
        Ok(())
    }

    /// Looks whether there is a reason to go on.
    ///
    /// # Errors
    ///
    /// When nobody wants the picture any more.
    fn goes_on(&self) -> Result<(), Failure> {
        if (self.wanted)() {
            Ok(())
        } else {
            Err(Failure::Cancelled)
        }
    }
}

/// How many pixels `picture` has.
fn pixels_of(picture: &Pixels) -> u64 {
    u64::from(picture.width) * u64::from(picture.height)
}

/// Makes blue of red and red of blue: plugins have red first, and Windows blue.
fn swap(pixels: &mut [u8]) {
    pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|pixel| pixel.swap(0, 2));
}

/// That a picture has more pixels than there is room for.
fn too_large() -> Failure {
    Failure::Said(said(english!("The picture is too large."), &[]))
}

/// That a picture can't be read, and why.
fn unread(error: impl Display) -> Failure {
    Failure::Said(said(
        english!("Windows couldn't read this picture: {error}"),
        &[("error", &error.to_string())],
    ))
}

#[cfg(test)]
mod tests;
