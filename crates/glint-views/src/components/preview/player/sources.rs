//! Where the player gets what takes work: Media Foundation and glint-core in the app, fakes in tests.
//!
//! The same seam as `preview::sources` (whose `extract` is borrowed from it): each method returns a future the
//! view awaits in a GPUI task, so the UI thread never waits. [`PlayerSources::core`] is the app's;
//! [`init_with`] sets others for a test.

use super::engine::{Kind, Opened};
use super::mf;
use super::scrub::{Frames, frames_of};
use crate::components::preview::on_core::{self, TaskError};
use crate::components::preview::picture::sniff;
use crate::components::preview::sources::{ArchiveError, Ask, Fut, sources};
use crate::unheard::{Unheard, unheard};
use gpui_kit::{App, Global, Image, RenderImage};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Opens a file in an engine.
pub type Open = Rc<dyn Fn(&Path, Kind) -> Opened>;

/// A video's scrub frames, for a path and a width in device pixels.
pub type FramesFn = Rc<dyn Fn(&Path, u32) -> Fut<Option<Arc<Frames>>>>;

/// Everything the player asks of the outside world.
#[derive(Clone)]
pub struct PlayerSources {
    /// Opens a file in an engine (Media Foundation's, or a fake).
    pub open: Open,
    /// A recording's waveform: [`super::wave::BARS`] bars from 0 to 1, or nothing when it can't be decoded.
    pub peaks: Ask<Option<Vec<f32>>>,
    /// A song's cover, decoded.
    pub cover: Ask<Option<Arc<RenderImage>>>,
    /// A file in an archive (or on a remote), copied out to a temp file to be played: its path, or why it wasn't.
    pub extract: Ask<Result<PathBuf, ArchiveError>>,
    /// A video's scrub frames at a width in device pixels (`video_frames`).
    pub frames: FramesFn,
}

/// Runs `work` on a thread of its own and hands back its answer: for work that is neither core's nor GPUI's
/// (decoding a whole recording, a cover).
fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Fut<Option<T>> {
    let (answer, heard) = async_channel::bounded(1);
    let started = std::thread::Builder::new()
        .name("glint-player-work".into())
        .spawn(move || {
            // A view that stopped waiting meanwhile wants none of it.
            unheard(answer.send_blocking(work()), Unheard::Left);
        });
    if let Err(error) = started {
        return Box::pin(std::future::ready(noted("start a thread for the player", &error)));
    }
    Box::pin(async move { heard.recv().await.ok() })
}

/// Logs why the player's `work` gave nothing, and gives nothing.
fn noted<T>(work: &str, error: &dyn std::fmt::Display) -> Option<T> {
    glint_core::crash::note(format_args!("couldn't {work}: {error}"));
    None
}

/// An error and each of its sources, as `error: source: source`, so a note keeps the call that failed and Windows'
/// description of why.
pub(super) struct WithSources<'a>(pub(super) &'a (dyn std::error::Error + 'static));

impl std::fmt::Display for WithSources<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)?;
        let mut source = self.0.source();
        while let Some(error) = source {
            write!(f, ": {error}")?;
            source = error.source();
        }
        Ok(())
    }
}

impl PlayerSources {
    /// Media Foundation, glint-core, and `preview::sources`' extraction.
    pub fn core(cx: &mut App) -> Self {
        let renderer = cx.svg_renderer();
        let extract = sources(cx).extract;
        PlayerSources {
            open: Rc::new(mf::open),
            peaks: Rc::new(|path| {
                let path = path.to_path_buf();
                let running = off_thread(move || match super::wave::peaks_of(&path) {
                    Ok(bars) => Some(bars),
                    Err(error) => noted("read a recording's waveform", &WithSources(&error)),
                });
                Box::pin(async move { running.await.flatten() })
            }),
            cover: Rc::new(move |path| {
                let running = on_core::try_run::<_, _, TaskError>(glint_core::media::media_details(path.to_path_buf()));
                let renderer = renderer.clone();
                Box::pin(async move {
                    let details = match running.await {
                        Ok(details) => details?,
                        Err(error) => return noted("read a song's cover", &error),
                    };
                    let cover = details.cover?;
                    off_thread(move || decode_cover(cover, renderer)).await.flatten()
                })
            }),
            extract,
            frames: Rc::new(|path, width| {
                let running = on_core::run(glint_core::scrub::video_frames(
                    path.to_path_buf(),
                    u32::try_from(super::scrub::COUNT).unwrap_or(u32::MAX),
                    width,
                ));
                Box::pin(async move {
                    let video = match running.await {
                        Ok(Ok(video)) => video,
                        Ok(Err(error)) => return noted("read a video's frames", &error),
                        Err(error) => return noted("read a video's frames", &error),
                    };
                    off_thread(move || frames_of(video)).await.flatten().map(Arc::new)
                })
            }),
        }
    }
}

/// The sources in use, in a GPUI global.
struct Shared(PlayerSources);

impl Global for Shared {}

/// Sets the sources the player uses (tests; the app uses [`PlayerSources::core`] without this).
pub fn init_with(cx: &mut App, sources: PlayerSources) {
    cx.set_global(Shared(sources));
}

/// The sources in use: the app's unless [`init_with`] set others.
pub fn player_sources(cx: &mut App) -> PlayerSources {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let core = PlayerSources::core(cx);
    init_with(cx, core);
    cx.global::<Shared>().0.clone()
}

/// A song's cover (a JPEG, a PNG… as the file holds it) as a picture; `None` for anything else.
fn decode_cover(bytes: Vec<u8>, renderer: gpui_kit::SvgRenderer) -> Option<Arc<RenderImage>> {
    let format = sniff(&bytes, "")?;
    match Image::from_bytes(format, bytes).to_image_data(renderer) {
        Ok(image) => Some(image),
        Err(error) => noted("decode a song's cover", &error),
    }
}
