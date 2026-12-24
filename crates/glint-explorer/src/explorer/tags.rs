//! The tags hub ([`hub`]), shared by everything that shows or changes marks. It holds the calls into glint-core's
//! tags and marks ([`Backend`]) and the tags used lately, and says [`TagsChanged`].

use glint_core::host::async_runtime::JoinError;
use glint_model::marks::{Change, Home, Marks, NotMarked, Outcome};
use gpui_kit::{App, AppContext as _, Entity, EventEmitter, Global};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Whether `tags` has `tag`, in any case.
#[must_use]
pub fn has_tag(tags: &[String], tag: &str) -> bool {
    let lower = tag.to_lowercase();
    tags.iter().any(|t| t.to_lowercase() == lower)
}

/// A boxed core call. Core's tags and marks calls fail only when their task panicked or was stopped.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, JoinError>> + Send>>;

/// The calls into glint-core's tags.rs and marks. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// Each path's tags, in order (`tags_read`).
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>>;
    /// Adds `add` and takes `remove` off every path; the paths that couldn't be tagged, each with why (`tags_set`).
    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>>;
    /// Each path's marks, in order (`marks_read`). A backend that supports only tags answers each path's tags as
    /// marks.
    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        let call = self.read(paths);
        Box::pin(async move {
            let lists = call.await?;
            Ok(lists
                .into_iter()
                .map(|tags| Marks {
                    tags,
                    ..Marks::default()
                })
                .collect())
        })
    }
    /// For each of `paths`, in order, whether it can be read without waking its disk (`fsx::are_awake`). A backend that
    /// reads no disk answers that all of them can.
    fn are_awake(&self, paths: Vec<String>) -> Fut<Vec<bool>> {
        Box::pin(async move { Ok(vec![true; paths.len()]) })
    }
    /// Changes every path's marks: each one's before and after (`marks_set`). A backend that supports only tags
    /// does a tags change through `set` and answers outcomes with nothing before and nothing after, so there is
    /// nothing to undo; any other change it does not do.
    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        let Change::Tags { add, remove } = change else {
            return Box::pin(async { Ok(Vec::new()) });
        };
        let call = self.set(paths.clone(), add, remove);
        Box::pin(async move {
            let failed = call.await?;
            Ok(paths
                .into_iter()
                .map(|path| {
                    let after = match failed.iter().find(|(bad, _)| *bad == path) {
                        Some((_, why)) => Err(why.clone()),
                        None => Ok((Marks::default(), Home::Stream)),
                    };
                    Outcome {
                        path,
                        before: Marks::default(),
                        after,
                    }
                })
                .collect())
        })
    }
    /// The marked items right inside `folder`, from the index's memory (`marks::marks_in`): None where it can't
    /// say (not covered, no service, a service older than marks), and so for a backend that has no index.
    fn marks_in(&self, folder: String) -> Fut<Option<Vec<glint_core::marks::MarkedIn>>> {
        let _ = folder;
        Box::pin(async { Ok(None) })
    }
    /// Every tag in use on this PC, each with how many items have it (`marks_all`): none for a backend that keeps no
    /// count.
    fn tags_in_use(&self) -> Fut<Vec<(String, u64)>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// glint-core's tags.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
        Box::pin(glint_core::tags::tags_read(paths))
    }

    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
        Box::pin(glint_core::tags::tags_set(paths, add, remove))
    }

    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        Box::pin(glint_core::marks::marks_read(paths))
    }

    fn are_awake(&self, paths: Vec<String>) -> Fut<Vec<bool>> {
        Box::pin(glint_core::fsx::are_awake(paths))
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        Box::pin(glint_core::marks::marks_set(paths, change))
    }

    fn marks_in(&self, folder: String) -> Fut<Option<Vec<glint_core::marks::MarkedIn>>> {
        Box::pin(glint_core::marks::marks_in(folder))
    }

    fn tags_in_use(&self) -> Fut<Vec<(String, u64)>> {
        // The tags to offer: every one in use, hidden or excluded from searches or not.
        Box::pin(async { Ok(glint_core::marks::marks_all(None).await?.tags) })
    }
}

/// Said by [`hub`] after marks (tags, a label, a comment) were changed on `paths` (or tried): whoever shows marks
/// reads them again. Said every time, whatever got written still shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagsChanged {
    /// The paths `set_tags` or `set_marks` was asked to change.
    pub paths: Vec<String>,
}

/// The tags shared by the dialog, the menus and the file list: the call into core, the tags used lately and the
/// event that says tags changed.
///
/// The recent tags are kept in the saved state (`AppState.recent_tags`), so they outlive the session.
pub struct Tags {
    backend: Arc<dyn Backend>,
    recent: Vec<String>,
}

impl EventEmitter<TagsChanged> for Tags {}

impl Tags {
    /// A model calling `backend`, with no recent tags.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self::with_recent(backend, Vec::new())
    }

    /// A model calling `backend`, starting from the recent tags kept last time (at most `KEPT_RECENT_TAGS`).
    pub fn with_recent(backend: Arc<dyn Backend>, mut recent: Vec<String>) -> Self {
        recent.truncate(crate::persistence::KEPT_RECENT_TAGS);
        Self { backend, recent }
    }

    /// The calls into core's tags, for whoever reads tags for the rows.
    #[must_use]
    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// The tags used lately, most recent first.
    #[must_use]
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// Puts `added` at the front of the recent tags (each once, any case), keeping `KEPT_RECENT_TAGS`.
    pub fn remember(&mut self, added: &[String]) {
        let mut recent: Vec<String> = Vec::new();
        for tag in added.iter().chain(self.recent.iter()) {
            if !has_tag(&recent, tag) {
                recent.push(tag.clone());
            }
        }
        recent.truncate(crate::persistence::KEPT_RECENT_TAGS);
        self.recent = recent;
    }
}

struct SharedTags(Entity<Tags>);

impl Global for SharedTags {}

/// Makes the shared model with `backend` (the app passes [`CoreBackend`]; tests a fake). [`hub`] makes one on
/// core's tags if this was never called.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    let recent = crate::persistence::recent_tags(cx);
    let tags = cx.new(|_| Tags::with_recent(backend, recent));
    cx.set_global(SharedTags(tags));
}

/// The shared model, if [`init_with`] or [`hub`] made it.
pub(crate) fn try_hub(cx: &App) -> Option<Entity<Tags>> {
    cx.try_global::<SharedTags>().map(|shared| shared.0.clone())
}

/// The shared model.
pub fn hub(cx: &mut App) -> Entity<Tags> {
    if let Some(shared) = cx.try_global::<SharedTags>() {
        return shared.0.clone();
    }
    init_with(cx, Arc::new(CoreBackend));
    cx.global::<SharedTags>().0.clone()
}
