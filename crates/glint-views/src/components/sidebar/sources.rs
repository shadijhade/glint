//! Where the sidebar reads what is not in the explorer or the saved state: glint-core in the app, fakes in tests.

use super::rows::tag_search;
use super::tree::{SubfolderSource, core_subfolders};
use crate::dialogs::action_run::CoreError;
use crate::{core_bridge, t};
use glint_core::fsx::CloudDrive;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

/// How many items a saved search finds now, as text ("1,000+"), from instant search: the query and the folders
/// searched. `None` where the index cannot say.
pub(super) type SavedCountSource = Arc<
    dyn Fn(String, Vec<String>) -> Pin<Box<dyn Future<Output = Result<Option<String>, CoreError>> + Send>>
        + Send
        + Sync,
>;

/// Every tag on the drives instant search covers, with how many items have it, most used first (`tags_all`); an
/// error where instant search is off or from before tags.
pub(super) type TagsSource =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<(String, u64)>, CoreError>> + Send>> + Send + Sync>;

/// Every label and every tag in use, each with how many items have it (glint-core's `marks_all`: the index's counts
/// with the ledger's), most used first: `(labels, tags)`. Both count what a search of every fixed and removable drive
/// finds that shows hidden items or not (the `bool`) and skips these exclusions, as the settings have them for a
/// search. An error where marks can't be counted; the tags are asked of [`TagsSource`] then.
pub(super) type MarksSource = Arc<
    dyn Fn(
            bool,
            Vec<String>,
        ) -> Pin<Box<dyn Future<Output = Result<(Vec<(String, u64)>, Vec<(String, u64)>), CoreError>> + Send>>
        + Send
        + Sync,
>;

/// The paths that have a tag, on every drive that can be searched (at most [`MOST_TAGGED`]).
pub(super) type TaggedSource =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Vec<String>, CoreError>> + Send>> + Send + Sync>;

/// The cloud drives with a folder on this PC.
pub(super) type CloudsSource =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<CloudDrive>, CoreError>> + Send>> + Send + Sync>;

/// Opens files in a program, or in the one that a shortcut leads to, as a drop of them on it does.
pub(super) type OpenInSource =
    Arc<dyn Fn(PathBuf, Vec<PathBuf>) -> Pin<Box<dyn Future<Output = Result<(), CoreError>> + Send>> + Send + Sync>;

/// Brings the open window of a program, or of the one that a shortcut leads to, to the front: false when there is none.
pub(super) type ShowRunningSource = Arc<dyn Fn(PathBuf) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// The folders pinned in File Explorer, in its order.
pub(super) type ExplorersPinsSource =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<PathBuf>, CoreError>> + Send>> + Send + Sync>;

/// The most paths a tag's menu works on.
pub(super) const MOST_TAGGED: usize = 100_000;

/// Where the sidebar reads what is not in the explorer or the saved state: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// The folders in a folder, for the tree.
    pub subfolders: SubfolderSource,
    /// What a saved search finds.
    pub saved_count: SavedCountSource,
    /// The tags on the drives instant search covers.
    pub tags: TagsSource,
    /// The labels and tags in use, with their counts: asked first, `tags` only when this fails.
    pub marks: MarksSource,
    /// What has a tag (its menu's *Rename everywhere…* and *Take off every file…*).
    pub tagged: TaggedSource,
    /// The cloud drives, asked for only while they are wanted in the sidebar.
    pub clouds: CloudsSource,
    /// Opens the files that are dropped on a pinned program in it.
    pub open_in: OpenInSource,
    /// Shows the window that a pinned program has already.
    pub show_running: ShowRunningSource,
    /// What File Explorer has pinned, asked for only when somebody wants it here.
    pub explorers_pins: ExplorersPinsSource,
}

impl Sources {
    /// glint-core.
    #[must_use]
    pub fn core() -> Sources {
        Sources {
            subfolders: core_subfolders(),
            saved_count: Arc::new(|query, roots| {
                Box::pin(async move {
                    let found = glint_core::index::index_count(query, roots, 1000)
                        .await
                        .map_err(|e| CoreError::Lost(e.to_string()))?;
                    Ok(found.map(|(n, more)| {
                        let n = glint_model::format::format_count(usize::try_from(n).unwrap_or(usize::MAX));
                        // For translators: a count that stopped at the limit, so there are more than it says: "500+".
                        if more { t!("{n}+", n = n).to_string() } else { n }
                    }))
                })
            }),
            tags: Arc::new(|| Box::pin(async { glint_core::tags::tags_all().await.map_err(CoreError::failed) })),
            marks: Arc::new(|hidden, exclude| {
                Box::pin(async move {
                    let searched = glint_core::marks::Searched {
                        roots: searched_drives().await?,
                        hidden,
                        exclude,
                    };
                    glint_core::marks::marks_all(Some(searched))
                        .await
                        .map(|counts| (counts.labels, counts.tags))
                        .map_err(|e| CoreError::Lost(e.to_string()))
                })
            }),
            // Needs the app handle, which `Sidebar::new` gives it ([`Sources::core_tagged`]).
            tagged: Arc::new(|_| Box::pin(async { Err(CoreError::SearchNotReady) })),
            clouds: Arc::new(|| Box::pin(async { glint_core::fsx::cloud_drives().await.map_err(CoreError::failed) })),
            open_in: Arc::new(|program, files| {
                Box::pin(async move {
                    let opened = glint_core::shell::drop_on(program, files).await;
                    opened.map_err(CoreError::failed)
                })
            }),
            show_running: Arc::new(|program| Box::pin(glint_core::shell::show_running(program))),
            explorers_pins: Arc::new(|| {
                Box::pin(async {
                    glint_core::quick_access::pinned_folders()
                        .await
                        .map_err(CoreError::failed)
                })
            }),
        }
    }

    /// What has a tag, from glint-core's search (`find_files`, as the address bar's): `tag:"name"` on every fixed and
    /// removable drive, at most `MOST_TAGGED` paths. An error where the search fails.
    #[must_use]
    pub fn core_tagged(app: glint_core::host::AppHandle) -> TaggedSource {
        use glint_core::find::{FindEvent, FindOptions, IndexOptions, find_files};
        Arc::new(move |tag| {
            let app = app.clone();
            let (sender, receiver) = async_channel::unbounded::<FindEvent>();
            // Runs on core's search thread; the paths are collected below, off the UI thread.
            let channel = glint_core::host::ipc::Channel::new(move |event| {
                sender.try_send(event).map_err(|_| glint_core::host::Error::Gone)
            });
            let running = core_bridge::call(async move {
                use glint_core::host::Manager as _;
                let state = app
                    .try_state::<glint_core::AppState>()
                    .ok_or(CoreError::SearchNotReady)?;
                let roots = searched_drives().await?;
                let options = FindOptions {
                    hidden: true,
                    respect_ignore: false,
                    exclude: Vec::new(),
                    max_results: Some(MOST_TAGGED),
                    index: IndexOptions::default(),
                };
                let query = tag_search(&tag).query;
                find_files(&state, roots, query, options, channel, "sidebar-tag".to_string()).map_err(CoreError::failed)
            });
            Box::pin(async move {
                running.await?;
                let mut paths = Vec::new();
                while let Ok(event) = receiver.recv().await {
                    match event {
                        FindEvent::Found(entries) => paths.extend(
                            entries
                                .into_iter()
                                .filter_map(|e| e.path.map(glint_model::paths::into_text)),
                        ),
                        FindEvent::Error(error) => return Err(CoreError::failed(error)),
                        FindEvent::Finished { .. } => break,
                        FindEvent::Started { .. } | FindEvent::Marked(_) => {}
                    }
                }
                paths.truncate(MOST_TAGGED);
                Ok(paths)
            })
        })
    }
}

/// The drives a search of This PC covers, as the explorer's: every fixed and removable one.
///
/// # Errors
///
/// When the drives can't be listed.
async fn searched_drives() -> Result<Vec<String>, CoreError> {
    use glint_core::fsx::DriveKind;
    Ok(glint_core::fsx::list_drives(|_| {})
        .await
        .map_err(CoreError::failed)?
        .into_iter()
        .filter(|d| matches!(d.kind, DriveKind::Fixed | DriveKind::Removable))
        .map(|d| d.path)
        .collect())
}
