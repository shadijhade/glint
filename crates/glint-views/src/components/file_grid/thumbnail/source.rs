//! Where the thumbnails come from: the source trait, the one that asks glint-core, and one that has none.

use super::{CallError, Future, Pin, Result};
use glint_core::host::ipc::Channel;

/// A boxed future, as the explorer's `Fut`.
pub(crate) type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// One thumbnail asked of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub path: String,
    /// Device pixels, the most on either side.
    pub size: u32,
    /// The file's date and size from its listing: a file that changed gets a new thumbnail.
    pub modified: i64,
    pub bytes: u64,
    /// Only from Windows' cache (an online-only file, which making a thumbnail would download).
    pub cached_only: bool,
    /// The tab asking, and the request's number in it.
    pub lane: String,
    pub seq: u32,
    /// A prefetch for what the view will show once it scrolls on: served after every real ask, and promoted
    /// when the same thumbnail is asked for for real.
    pub ahead: bool,
}

/// Where thumbnails come from: glint-core in the app, a fake in tests.
pub trait ThumbSource {
    /// One item's thumbnail as core answers it, or the reason it failed. `Err(CallError::Cancelled)` once
    /// [`ThumbSource::cancel`] dropped it.
    fn thumbnail(&self, ask: Ask) -> Fut<Result<Thumbnail, CallError>>;

    /// The same for a photo, whose small picture goes to `early` before that, if it has one and the thumbnail has to be made.
    fn thumbnail_after(&self, ask: Ask, early: Channel<Thumbnail>) -> Fut<Result<Thumbnail, CallError>> {
        drop(early);
        self.thumbnail(ask)
    }

    /// Drops `lane`'s requests up to number `up_to`, for `paths` or (None) all of them. Never
    /// waits.
    fn cancel(&self, lane: &str, paths: Option<Vec<String>>, up_to: u32);

    /// Drops `lane`'s prefetches (the view scrolled the other way) and only those. Never waits.
    fn cancel_ahead(&self, _lane: &str) {}

    /// Lets go of what the source keeps of the thumbnails nobody asked it for since the call before this one. Never
    /// waits.
    fn let_go_unused(&self) {}
}

/// glint-core's thumbnail service (`glint_core::thumbs`), through the app handle that registered its `Thumbs`.
pub struct CoreThumbs {
    app: glint_core::host::AppHandle,
}

impl CoreThumbs {
    #[must_use]
    pub fn new(app: glint_core::host::AppHandle) -> Self {
        CoreThumbs { app }
    }

    fn answer(&self, ask: Ask, early: Option<Channel<Thumbnail>>) -> Fut<Result<Thumbnail, CallError>> {
        use glint_core::host::Manager as _;
        let app = self.app.clone();
        let running = glint_core::host::async_runtime::spawn(async move {
            let state = app.state::<glint_core::thumbs::Thumbs>();
            let ahead = ask.ahead;
            let ask = glint_core::thumbs::Ask {
                path: ask.path,
                size: ask.size,
                modified: ask.modified,
                bytes: ask.bytes,
                cached_only: ask.cached_only,
                lane: ask.lane,
                seq: ask.seq,
                early,
            };
            if ahead {
                glint_core::thumbs::thumbnail_ahead(state, ask).await
            } else {
                glint_core::thumbs::thumbnail(state, ask).await
            }
        });
        // Two layers: the core task may panic (outer Err), the thumbnail may not come (inner Err).
        Box::pin(async move {
            running
                .await
                .map_err(CallError::from)
                .and_then(|answer| answer.map_err(CallError::new))
        })
    }
}

impl ThumbSource for CoreThumbs {
    fn thumbnail(&self, ask: Ask) -> Fut<Result<Thumbnail, CallError>> {
        self.answer(ask, None)
    }

    fn thumbnail_after(&self, ask: Ask, early: Channel<Thumbnail>) -> Fut<Result<Thumbnail, CallError>> {
        self.answer(ask, Some(early))
    }

    fn cancel(&self, lane: &str, paths: Option<Vec<String>>, up_to: u32) {
        use glint_core::host::Manager as _;
        let app = self.app.clone();
        let lane = lane.to_string();
        // It only drops the waits (a lock and a few moves), but it is core's, so it runs on core's runtime.
        drop(glint_core::host::async_runtime::spawn(async move {
            let state = app.state::<glint_core::thumbs::Thumbs>();
            glint_core::thumbs::cancel_thumbnails(&state, &lane, paths, up_to);
        }));
    }

    fn cancel_ahead(&self, lane: &str) {
        use glint_core::host::Manager as _;
        let app = self.app.clone();
        let lane = lane.to_string();
        drop(glint_core::host::async_runtime::spawn(async move {
            let state = app.state::<glint_core::thumbs::Thumbs>();
            glint_core::thumbs::cancel_prefetches(&state, &lane);
        }));
    }

    fn let_go_unused(&self) {
        use glint_core::host::Manager as _;
        let app = self.app.clone();
        drop(glint_core::host::async_runtime::spawn(async move {
            let state = app.state::<glint_core::thumbs::Thumbs>();
            glint_core::thumbs::let_go_unused(&state);
        }));
    }
}

/// A source that never has a thumbnail, for an app whose core isn't up (and for tests that don't care).
pub struct NoThumbs;

impl ThumbSource for NoThumbs {
    fn thumbnail(&self, _ask: Ask) -> Fut<Result<Thumbnail, CallError>> {
        Box::pin(async { Err(CallError::Failed("no thumbnails here".to_string())) })
    }

    fn cancel(&self, _lane: &str, _paths: Option<Vec<String>>, _up_to: u32) {}
}

pub use glint_core::thumbs::{Shows, ThumbFrom as Origin, Thumbnail};
