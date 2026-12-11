//! Headless tests of the preview pane and Quick Look: the right previewer per kind, the states, what the host of
//! Windows' previewers is asked, Quick Look opening, moving and closing, and the same with the Arabic interface.
//! A fake disk stands behind the explorer and fakes behind the sources; the pictures are real files in a temp
//! folder.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::choose::{Body, View};
use super::frame::{EntryView, chosen};
use super::pane::{Many, PreviewPane, Shown, many_totals, resolve};
use super::picture::{Backdrop, PictureView};
use super::probe::{Probed, TextProbe};
use super::quick_look;
use super::sheet::SheetPreview;
use super::shell::{self, PANE, QUICK_LOOK, ShellHost, State};
use super::sources::{
    self, ArchiveError, ArchiveFacts, Ask, CountError, Counts, Media, Native, OcrError, Probe, Sources, ThumbnailError,
    UnblockFn, Unread,
};
use crate::components::file_grid::thumbnail::{self, NoThumbs};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, CompressFormat, Explorer, Measured, NavOptions};
use crate::kit::prelude::*;
use crate::platform::preview_host::{Event, PreviewError};
use crate::testing;
use glint_model::entries::{FileEntry, attr};
use glint_model::location::{Location, Place};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{BackgroundExecutor, Entity, TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// A 24-bit BMP of one color: the simplest picture to make by hand, and one GPUI decodes.
pub(crate) fn bmp(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row = (width * 3).div_ceil(4) * 4;
    let mut out = Vec::new();
    out.extend(b"BM");
    out.extend((54 + row * height).to_le_bytes());
    out.extend([0; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0; 4]);
    out.extend((row * height).to_le_bytes());
    out.extend([0; 16]);
    for _ in 0..height {
        for _ in 0..width {
            out.extend([rgb[2], rgb[1], rgb[0]]);
        }
        out.extend(std::iter::repeat_n(0u8, (row - width * 3) as usize));
    }
    out
}

/// Core's thumbnail answer: a picture of one colour.
pub(crate) fn thumbnail_answer(width: u32, height: u32, rgb: [u8; 3]) -> glint_core::thumbs::Thumbnail {
    let [r, g, b] = rgb;
    glint_core::thumbs::Thumbnail {
        pixels: Some(std::sync::Arc::new(glint_core::thumbs::Pixels {
            width,
            height,
            bgra: [b, g, r, 255].repeat((width * height) as usize),
        })),
        lasting: false,
        from: glint_core::thumbs::ThumbFrom::Cache,
        ms: 1.5,
    }
}

/// A fake's answer. A failure is made afresh for each ask, since errors aren't `Clone`.
type Answer<T, E> = Result<T, fn() -> E>;

/// A fake's answer, when one is set.
type Set<T, E> = Option<Answer<T, E>>;

/// What the fake sources answer, and what they were asked.
#[derive(Default)]
pub(crate) struct Fake {
    pub probes: RefCell<HashMap<String, Answer<Probe, Unread>>>,
    pub counts: RefCell<Set<Counts, CountError>>,
    pub archive: RefCell<Set<ArchiveFacts, ArchiveError>>,
    pub media: RefCell<Option<Media>>,
    /// The next read of a photo's details waits for a message on this (None: answers at once).
    pub media_gate: RefCell<Option<async_channel::Receiver<()>>>,
    pub thumbnail: RefCell<Option<glint_core::thumbs::Thumbnail>>,
    pub lines: RefCell<Vec<String>>,
    /// The next read of a picture's text waits for a message on this (None: answers at once).
    pub ocr_gate: RefCell<Option<async_channel::Receiver<()>>>,
    pub extracted: RefCell<HashMap<String, String>>,
    /// Everything the pane asked of the sources, in order: "rotate <path>", "show 1 <path>"…
    pub log: RefCell<Vec<String>>,
    /// The channels of the previews shown, to send the host's events on.
    pub senders: RefCell<Vec<async_channel::Sender<Event>>>,
    /// The host has no window to preview in.
    pub no_window: Cell<bool>,
    /// The last rectangle given to the host.
    pub rect: Cell<Option<Bounds<Pixels>>>,
}

/// What the fake says of an archive nobody set an answer for.
fn zip_facts() -> ArchiveFacts {
    ArchiveFacts {
        format: "ZIP".into(),
        packed: 2048,
        entries: Some(3),
        unpacked: Some(5000),
    }
}

impl Fake {
    pub(super) fn logged(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    pub(super) fn count(&self, what: &str) -> usize {
        self.log.borrow().iter().filter(|line| line.starts_with(what)).count()
    }

    pub(super) fn sources(self: &Rc<Self>) -> Sources {
        let fake = self.clone();
        Sources {
            probe: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    let answer = fake
                        .probes
                        .borrow()
                        .get(path.to_str().unwrap())
                        .cloned()
                        .unwrap_or_else(|| Ok(Probe::default()))
                        .map_err(|failure| failure());
                    Box::pin(async move { answer })
                })
            },
            counts: {
                let fake = fake.clone();
                Rc::new(move |_| {
                    let answer = fake.counts.borrow().clone().unwrap_or(Ok(Counts {
                        folders: 1,
                        files: 2,
                        bytes: 3000,
                    }));
                    let answer = answer.map_err(|failure| failure());
                    Box::pin(async move { answer })
                })
            },
            extract: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    let answer = fake
                        .extracted
                        .borrow()
                        .get(path.to_str().unwrap())
                        .map(PathBuf::from)
                        .ok_or(ArchiveError::Archive(glint_core::archive::Error::NotInArchive));
                    Box::pin(async move { answer })
                })
            },
            archive: {
                let fake = fake.clone();
                Rc::new(move |_| {
                    let answer = fake.archive.borrow().clone().unwrap_or_else(|| Ok(zip_facts()));
                    let answer = answer.map_err(|failure| failure());
                    Box::pin(async move { answer })
                })
            },
            media: {
                let fake = fake.clone();
                Rc::new(move |_| {
                    let answer = fake.media.borrow().clone();
                    let gate = fake.media_gate.borrow_mut().take();
                    Box::pin(async move {
                        if let Some(gate) = gate {
                            gate.recv().await.ok();
                        }
                        answer
                    })
                })
            },
            thumbnail: {
                let fake = fake.clone();
                Rc::new(move |path, _, _| {
                    fake.note(format!("thumbnail {}", path.display()));
                    let answer = fake.thumbnail.borrow().clone().ok_or(ThumbnailError::NoEngine);
                    Box::pin(async move { answer })
                })
            },
            why_locked: Rc::new(|_| {
                let missing = std::io::Error::other("This archive needs its other volume.");
                Box::pin(async { Some(missing.into()) })
            }),
            rotate: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    fake.note(format!("rotate {}", path.display()));
                    Box::pin(async { Ok(()) })
                })
            },
            wallpaper: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    fake.note(format!("wallpaper {}", path.display()));
                    Box::pin(async { Ok(()) })
                })
            },
            ocr: self.ocr(),
            reveal: Rc::new(move |path| fake.note(format!("reveal {}", path.display()))),
            unblock: self.unblock(),
            native: self.native(),
        }
    }

    /// Windows' OCR: the lines set, once the gate (when one is set) opens.
    fn ocr(self: &Rc<Self>) -> Ask<Result<Vec<String>, OcrError>> {
        let fake = self.clone();
        Rc::new(move |_| {
            let lines = fake.lines.borrow().clone();
            let gate = fake.ocr_gate.borrow_mut().take();
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.recv().await.ok();
                }
                Ok(lines)
            })
        })
    }

    /// Logs the unblock and tells the previews, as the workspace does after taking the mark off.
    fn unblock(self: &Rc<Self>) -> UnblockFn {
        let fake = self.clone();
        Rc::new(move |path, cx| {
            fake.note(format!("unblock {}", path.display()));
            shell::unblocked(&[path.display().to_string()], cx);
        })
    }

    /// The preview host: it logs what it is asked and hands out channels for the host's events.
    fn native(self: &Rc<Self>) -> Native {
        let fake = self.clone();
        Native {
            show: {
                let fake = fake.clone();
                Rc::new(move |_window, claimant, bounds, path, _dark| {
                    fake.note(format!("show {claimant} {}", path.display()));
                    fake.rect.set(bounds);
                    if fake.no_window.get() {
                        return Err(PreviewError::NoWindow);
                    }
                    let (tx, rx) = async_channel::unbounded();
                    fake.senders.borrow_mut().push(tx);
                    Ok(rx)
                })
            },
            set_rect: {
                let fake = fake.clone();
                Rc::new(move |claimant, bounds| {
                    fake.note(format!("set_rect {claimant}"));
                    fake.rect.set(Some(bounds));
                })
            },
            hide: {
                let fake = fake.clone();
                Rc::new(move |claimant| fake.note(format!("hide {claimant}")))
            },
            reveal: {
                let fake = fake.clone();
                Rc::new(move |claimant| fake.note(format!("reveal_host {claimant}")))
            },
            unload: Rc::new(move |claimant| fake.note(format!("unload {claimant}"))),
        }
    }

    /// Adds a line to the log of what the sources were asked.
    fn note(&self, line: String) {
        self.log.borrow_mut().push(line);
    }
}

/// The pane in a window over a fake disk, with real pictures in a temp folder.
pub(crate) struct Env {
    pub visual: VisualTestContext,
    pub executor: BackgroundExecutor,
    pub fake: Rc<Fake>,
    pub disk: FakeDisk,
    pub explorer: Entity<Explorer>,
    pub pane: Entity<PreviewPane>,
    pub dir: PathBuf,
    pub folder: String,
}

static FOLDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Env {
    /// The path of a file in the folder.
    pub(super) fn path(&self, name: &str) -> String {
        format!("{}\\{name}", self.folder)
    }

    /// Selects one item, as a click would, and lets the pane settle on it.
    pub(super) fn select(&mut self, name: &str) {
        let path = self.path(name);
        self.explorer
            .update(&mut self.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        self.settle();
    }

    /// Lets 100 ms pass (the pane's 70 ms rest) and everything that was asked of the background finish.
    /// Lets the pane settle: the clock moves on (the selection rests, the old preview holds for the next) until
    /// the preview shown is all there, its picture decoded or its text read on core's threads.
    pub(super) fn settle(&mut self) {
        self.until("the preview is all there", |env| {
            let pane = env.pane.clone();
            env.visual.update(|_, cx| pane.read(cx).at_rest(cx))
        });
    }

    /// Runs `check` after letting things settle, again and again, until it holds.
    pub(super) fn until(&mut self, what: &str, check: impl FnMut(&mut Env) -> bool) {
        // Each round, the app's clock moves on too, for what waits on a timer.
        let round = |env: &mut Env| {
            env.executor.advance_clock(Duration::from_millis(100));
            env.visual.run_until_parked();
            env.visual.update(TestWindowExt::render_frame);
        };
        testing::until(self, what, round, check);
    }

    pub(super) fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    pub(super) fn has_id(&mut self, id: &'static str) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    pub(super) fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
    }

    /// The rows of the header's "…" menu for the item shown (opened, read, and closed again).
    pub(super) fn more_rows(&mut self) -> Vec<String> {
        let Some(view) = self.entry_view() else {
            return Vec::new();
        };
        if !self.has_id("preview-more") {
            return Vec::new();
        }
        self.click("preview-more");
        let rows = view.read_with(&self.visual, EntryView::more_labels);
        self.visual.update(|window, cx| window.press("escape", cx));
        self.visual.run_until_parked();
        rows
    }

    pub(super) fn press(&mut self, key: &str) {
        testing::press(&mut self.visual, key);
    }

    pub(super) fn entry_view(&mut self) -> Option<Entity<EntryView>> {
        self.pane.read_with(&self.visual, |pane, _| pane.entry_view().cloned())
    }

    pub(super) fn body(&mut self) -> Option<Body> {
        self.entry_view()
            .and_then(|view| view.read_with(&self.visual, |v, _| v.body()))
    }

    pub(super) fn shown(&mut self) -> Shown {
        self.pane.read_with(&self.visual, |pane, _| pane.shown().clone())
    }

    /// The previewer's view, as a view of type `T`.
    pub(super) fn body_as<T: 'static + Render>(&mut self) -> Option<Entity<T>> {
        let view = self.entry_view()?;
        let body = view.read_with(&self.visual, |v, _| v.body_view().cloned())?;
        body.downcast::<T>().ok()
    }

    pub(super) fn picture(&mut self) -> Entity<PictureView> {
        self.body_as::<PictureView>().expect("a picture is shown")
    }

    pub(super) fn dialog_open(&mut self) -> bool {
        self.visual.update(WindowExt::has_active_dialog)
    }
}

fn entries(dir: &str) -> Vec<FileEntry> {
    let mut docx = file(dir, "report.doc", 4096, 3);
    docx.attrs = 0;
    let mut offline = file(dir, "cloud.txt", 10, 5);
    offline.attrs |= attr::OFFLINE;
    let mut secret = file(dir, "locked.txt", 10, 6);
    secret.attrs |= attr::IN_ARCHIVE | attr::ENCRYPTED;
    let mut stuck = file(dir, "stuck.txt", 10, 7);
    stuck.attrs |= attr::IN_ARCHIVE | attr::UNREADABLE;
    let mut binned = file(dir, "gone.txt", 40, 13);
    binned.attrs |= attr::RECYCLED;
    binned.origin = Some(r"C:\Users\a\Documents".into());
    let mut binned_folder = folder(dir, "old");
    binned_folder.attrs |= attr::RECYCLED;
    binned_folder.size = 123_456;
    let mut inside = file(dir, "inside.txt", 10, 14);
    inside.attrs |= attr::IN_ARCHIVE;
    vec![
        binned,
        binned_folder,
        inside,
        folder(dir, "sub"),
        file(dir, "notes.txt", 200, 1_700_000_000_000),
        file(dir, "readme.md", 300, 1_700_000_100_000),
        file(dir, "data.json", 400, 4),
        file(dir, "photo.bmp", 500, 2),
        file(dir, "blob.zzqq", 600, 9),
        file(dir, "pack.zip", 700, 8),
        file(dir, "movie.mp4", 800, 10),
        file(dir, "book.mobi", 160, 21),
        file(dir, "تقرير الربع.txt", 900, 11),
        file(dir, "صورة.bmp", 1000, 12),
        file(dir, "table.csv", 100, 15),
        file(dir, "sheet.xlsx", 110, 16),
        file(dir, "lab.ipynb", 120, 17),
        file(dir, "tool.exe", 130, 18),
        file(dir, "base.sqlite", 140, 19),
        file(dir, "card.vcf", 150, 20),
        file(dir, "rows.parquet", 160, 21),
        docx,
        offline,
        secret,
        stuck,
    ]
}

/// The pane over a fake disk. The folder is a real temp folder holding `photo.bmp` (4 x 2, 0x336699) and
/// `صورة.bmp`.
pub(crate) fn setup(cx: &mut TestAppContext) -> Env {
    cx.update(testing::init);
    let dir = std::env::temp_dir().join(format!(
        "glint-preview-{}-{}",
        std::process::id(),
        FOLDERS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("the temp folder is made");
    std::fs::write(dir.join("photo.bmp"), bmp(4, 2, [0x33, 0x66, 0x99])).expect("the picture is written");
    std::fs::write(dir.join("صورة.bmp"), bmp(8, 4, [0x10, 0x20, 0x30])).expect("the Arabic picture is written");
    let folder_path = dir.to_string_lossy().into_owned();
    let disk = FakeDisk::new();
    disk.folder(&folder_path, entries(&folder_path));
    disk.folder(&format!("{folder_path}\\sub"), vec![]);
    let fake = Rc::new(Fake::default());
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        sources::init_with(cx, fake.sources());
        thumbnail::init_with(cx, Rc::new(NoThumbs));
    });
    let executor = cx.executor();
    let (mut visual, pane) = testing::open_window(cx, |window, cx| cx.new(|cx| PreviewPane::new(window, cx)));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let target = Location::from_path(dir.clone());
    explorer.update(&mut visual, |e, cx| {
        e.navigate(target, NavOptions::default(), cx);
    });
    visual.run_until_parked();
    let mut env = Env {
        visual,
        executor,
        fake,
        disk,
        explorer,
        pane,
        dir,
        folder: folder_path,
    };
    env.settle();
    env
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[gpui_kit::test]
fn nothing_selected_shows_the_folders_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert_eq!(env.shown(), Shown::Nothing);
    assert!(env.has("Select a file to preview it"));
    assert!(env.has("25 items"), "the folder's item count is said");
    assert!(env.entry_view().is_none());
    // The pane is a named region.
    assert!(env.has("Preview pane"));
}

#[gpui_kit::test]
fn one_file_is_shown_once_the_selection_has_rested(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
    env.visual.run_until_parked();
    assert_eq!(env.shown(), Shown::Nothing, "arrowing past a file doesn't load it");
    env.settle();
    assert!(matches!(env.shown(), Shown::One(ref entry) if entry.name == "notes.txt"));
    assert_eq!(env.body(), Some(Body::Text));
    assert!(env.has("notes.txt"), "the header names the file");
    // The details under it: type, size, date, place.
    assert!(env.has(&format!("Location: {}", env.folder)));
    assert!(env.has("Size: 200 B (200 bytes)"));
    // The start of the file is text, so the text previewer is up behind the probe.
    let probe = env.body_as::<TextProbe>().expect("text goes through the probe");
    probe.read_with(&env.visual, |probe, _| {
        assert!(matches!(probe.state(), Probed::Text(_)));
    });
}

#[gpui_kit::test]
fn clearing_the_selection_brings_the_folders_card_back_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(env.entry_view().is_some());
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert_eq!(env.shown(), Shown::Nothing);
    assert!(env.entry_view().is_none());
    assert!(env.has("Select a file to preview it"));
}

#[gpui_kit::test]
fn several_items_show_a_deck_and_their_totals(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("sub"), env.path("notes.txt"), env.path("readme.md")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    let Shown::Many(many) = env.shown() else {
        panic!("several items are selected");
    };
    assert_eq!((many.count, many.folders, many.files, many.bytes), (3, 1, 2, 500));
    assert!(many.writable);
    assert_eq!(many.deck.len(), 3);
    assert!(env.has("3 selected items"));
    assert!(env.has("1 folder and 2 files · 500 B"));
    // The count takes the language's forms, so the pseudo-language words the whole of it.
    pseudo_has(&mut env, || glint_model::format::plural(3, "selected item"));
    // Rename is offered for items on disk.
    assert!(env.has_id("preview-rename"));
}

#[gpui_kit::test]
fn a_folder_shows_what_is_directly_inside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder));
    assert!(env.has("1 folder and 2 files"));
    assert!(env.has("2.9 KB in files directly inside"));
    // A folder that can't be listed says why.
    *env.fake.counts.borrow_mut() = Some(Err(|| {
        CountError::List(glint_core::fsx::ListError::other("C:\\sub", "Access is denied."))
    }));
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("sub");
    // (The same folder shown again keeps its card.)
    assert_eq!(env.body(), Some(Body::Folder));
}

/// Draws the window in the pseudo-language and says whether it has `label`, made in that language too.
fn pseudo_has(env: &mut Env, label: impl FnOnce() -> String) {
    use glint_model::i18n::{Language, speaking};
    speaking(Language::Pseudo, || {
        env.visual.update(|window, _| window.refresh());
        let label = label();
        assert!(env.has(&label), "{label}");
    });
}

/// The no-access card's line sets its count apart from "No access" by the separator the language words, and says only
/// "No access" when nothing is listed.
#[test]
fn the_no_access_line_is_set_apart_by_the_languages_separator() {
    use glint_model::i18n::{Language, speaking};
    assert_eq!(speaking(Language::En, || super::pane::no_access_line(0)), "No access");
    let (said, items, no_access) = speaking(Language::Pseudo, || {
        (
            super::pane::no_access_line(3),
            super::cards::items(3),
            crate::t!("No access"),
        )
    });
    assert_eq!(said, format!("[{items} · {no_access} ·]"));
}

/// The Gallery's and Recent's cards count their items in the interface's language, with nothing in English glued to
/// the count.
#[gpui_kit::test]
fn the_gallery_and_recent_cards_count_their_items_in_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    for (place, folder) in [
        (Place::Gallery, glint_model::paths::GALLERY),
        (Place::Recent, glint_model::paths::RECENT),
    ] {
        env.disk
            .folder(folder, vec![file(folder, "a.jpg", 10, 0), file(folder, "b.jpg", 10, 0)]);
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::Place(place), NavOptions::default(), cx);
        });
        env.settle();
        if place == Place::Gallery {
            pseudo_has(&mut env, || super::cards::items(2));
        } else {
            pseudo_has(&mut env, || {
                crate::t!("{items} opened lately", items = super::cards::items(2)).to_string()
            });
        }
    }
}

/// A folder's and an archive's cards are named by the item's name as it is. The isolate that keeps an Arabic name in
/// its order on screen belongs to drawn text, and what a screen reader hears needs none.
#[gpui_kit::test]
fn the_folder_and_archive_cards_are_named_without_direction_controls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let place = format!("{}\\عربي", env.folder);
    env.disk
        .folder(&place, vec![folder(&place, "تقارير"), file(&place, "صور.zip", 700, 8)]);
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::parse(&place), NavOptions::default(), cx);
    });
    env.settle();
    for (name, id) in [("تقارير", "preview-folder"), ("صور.zip", "preview-archive")] {
        let path = format!("{place}\\{name}");
        env.explorer
            .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        env.settle();
        let label = env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).and_then(|card| card.label().map(str::to_string))
        });
        assert_eq!(label.as_deref(), Some(name), "{id}");
    }
}

#[gpui_kit::test]
fn an_archive_says_what_it_holds_and_opens_like_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("pack.zip");
    assert_eq!(env.body(), Some(Body::Archive));
    assert!(env.has("3 items"));
    pseudo_has(&mut env, || super::cards::items(3));
    assert!(env.has("4.9 KB when extracted"));
    assert!(env.has("2.0 KB as a ZIP file"));
    assert!(env.has("Open like a folder"));
    // A big compressed tar keeps no list.
    *env.fake.archive.borrow_mut() = Some(Ok(ArchiveFacts {
        format: "TAR".into(),
        packed: 10_000_000,
        entries: None,
        unpacked: None,
    }));
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("pack.zip");
    assert!(env.has("9.5 MB as a TAR file"));
    assert!(env.has("Opening it reads it from start to end once, to list what's in it."));
}

#[gpui_kit::test]
fn files_that_cannot_be_read_say_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // Online-only: opening it downloads it.
    env.select("cloud.txt");
    assert_eq!(env.body(), Some(Body::OnlineOnly));
    assert!(env.has("This file is online-only. Opening it downloads it."));
    // Password-protected in an archive: the password box is there.
    env.select("locked.txt");
    assert_eq!(env.body(), Some(Body::Locked));
    assert!(env.has("This file is password-protected."));
    assert!(env.has("Password"), "the password box is labelled");
    // Unreadable for another reason: the archive's own words.
    env.select("stuck.txt");
    env.until("the reason arrives", |env| {
        env.has("This archive needs its other volume.")
    });
}

#[gpui_kit::test]
fn a_file_that_is_empty_or_unreadable_is_told_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("notes.txt");
    env.fake.probes.borrow_mut().insert(
        path,
        Ok(Probe {
            binary: false,
            empty: true,
        }),
    );
    env.select("notes.txt");
    assert!(env.has("This file is empty."));
    let path = env.path("readme.md");
    env.fake.probes.borrow_mut().insert(
        path,
        Err(|| Unread::Read(std::io::Error::other("Access is denied. (os error 5)").into())),
    );
    env.select("readme.md");
    assert!(env.has("Access is denied. (os error 5)"));
}

#[gpui_kit::test]
fn markdown_is_rendered_and_can_be_shown_as_written_or_as_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("readme.md");
    assert_eq!(env.body(), Some(Body::Markdown));
    // The "Show" group, with Rendered chosen.
    assert!(env.has("Show"));
    assert!(env.has("Rendered") && env.has("Source") && env.has("Hex"));
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Text));
    env.click(("preview-view", 2usize));
    assert_eq!(env.body(), Some(Body::Hex));
    // The choice is kept from file to file; a file without that view is shown as it is.
    env.select("notes.txt");
    assert_eq!(env.body(), Some(Body::Hex), "a text file has bytes too");
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.select("sub");
    assert_eq!(env.body(), Some(Body::Folder), "a folder has no bytes");
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn json_is_a_tree_with_a_text_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("data.json");
    assert_eq!(env.body(), Some(Body::Data));
    assert!(env.has("Tree") && env.has("Text"));
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Text));
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn a_workbook_is_built_as_a_table(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sheet.xlsx");
    assert_eq!(env.body(), Some(Body::Sheet));
    assert!(env.body_as::<SheetPreview>().is_some());
}

#[gpui_kit::test]
fn a_workbook_shows_a_table_or_windows_previewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("sheet.xlsx");
    assert!(env.has("Table") && env.has("Previewer") && env.has("Hex"));
    // Previewer is the second button: Windows' own, over the icon.
    env.click(("preview-view", 1usize));
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(
        env.fake
            .logged()
            .contains(&format!("show {PANE} {}", env.path("sheet.xlsx")))
    );
    let view = env.visual.update(|_, cx| chosen(cx));
    view.update(&mut env.visual, |c, _| c.view = View::File);
}

#[gpui_kit::test]
fn x_ray_is_offered_for_files_on_disk_and_opens_its_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert!(
        !env.has_id("preview-compare"),
        "one file alone has nothing to compare with"
    );
    // File X-Ray is rare: it is under the header's "…", after Show in File Explorer.
    assert_eq!(env.more_rows(), ["Show in File Explorer", "File X-Ray"]);
    env.click("preview-more");
    env.click(("menu-row", 1usize));
    assert!(env.dialog_open());
    // Not for a folder, a file in an archive or the Recycle Bin.
    env.visual.update(WindowExt::close_dialog);
    for name in ["sub", "inside.txt", "gone.txt"] {
        env.select(name);
        assert!(!env.more_rows().iter().any(|row| row.contains("X-Ray")), "{name}");
    }
}

#[gpui_kit::test]
fn two_files_selected_can_be_compared_from_the_pane_and_from_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (a, b) = (env.path("notes.txt"), env.path("readme.md"));
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection([a.as_str(), b.as_str()], Some(Path::new(&a)), Some(Path::new(&a)), cx);
    });
    env.settle();
    assert!(matches!(env.shown(), Shown::Many(_)));
    assert!(env.has_id("preview-compare") && env.has_id("preview-zip") && env.has_id("preview-rename"));
    // Quick Look shows the focused one, with the pair to compare in its header.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let frame = ql.read_with(&env.visual, |q, _| q.view().clone());
    let pair = frame
        .read_with(&env.visual, |v, _| v.compare_pair().cloned())
        .expect("a pair");
    assert_eq!((pair.left.as_str(), pair.right.as_str()), (a.as_str(), b.as_str()));
    assert!(env.has("Compare “notes.txt” and “readme.md”"));
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    // The pane's Compare opens the two files side by side.
    env.click("preview-compare");
    assert!(env.dialog_open(), "the comparison opened");
}

#[gpui_kit::test]
fn a_folder_in_the_selection_leaves_compare_out_and_zip_packs_the_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("sub"), env.path("notes.txt")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    assert!(env.has_id("preview-zip"));
    assert!(!env.has_id("preview-compare"), "a folder can't be compared");
    env.click("preview-zip");
    env.until("the zip was asked for", |env| !env.disk.compressions().is_empty());
    let (request, _) = env.disk.compressions().remove(0);
    assert_eq!(request.format, CompressFormat::Zip);
    assert_eq!(request.paths.len(), 2);
}

#[gpui_kit::test]
fn items_that_cannot_be_changed_are_not_offered_zip_or_compare(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let paths = [env.path("gone.txt"), env.path("notes.txt")];
    env.explorer.update(&mut env.visual, |e, cx| {
        e.set_selection(paths.iter().map(String::as_str), None, None, cx);
    });
    env.settle();
    assert!(matches!(env.shown(), Shown::Many(_)));
    assert!(!env.has_id("preview-zip") && !env.has_id("preview-compare") && !env.has_id("preview-rename"));
}

#[gpui_kit::test]
fn a_folder_offers_to_calculate_folder_sizes_and_shows_its_size_once_measured(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.disk.set_measured(
        &env.folder.clone(),
        Measured {
            total: 8192,
            sizes: vec![("sub".to_string(), 4096)],
            elapsed: 3.0,
            engine: "pdu".to_string(),
        },
    );
    env.select("sub");
    assert!(env.has("Calculate folder sizes"));
    assert!(!env.has("4.0 KB in total"));
    env.click("preview-folder-sizes");
    env.until("the size arrives", |env| env.has("4.0 KB in total"));
    assert!(
        !env.has("Calculate folder sizes"),
        "a measured folder has its size instead"
    );
    // Nothing selected: the folder's card says what the whole folder came to.
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.until("the folder's total", |env| env.has("25 items · 8.0 KB in total"));
    // Set apart by the separator the language words, which the pseudo-language marks.
    pseudo_has(&mut env, || {
        crate::i18n::join(
            &[
                super::cards::items(25),
                crate::t!("{size} in total", size = glint_model::format::format_size(8192)).to_string(),
            ],
            crate::i18n::Separator::Dot,
        )
    });
}

#[gpui_kit::test]
fn a_folder_in_the_recycle_bin_has_its_own_size_and_no_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("old");
    let size = glint_model::format::format_size(123_456);
    assert!(env.has(&format!("{size} in total")));
    assert!(!env.has("Calculate folder sizes"));
}

#[gpui_kit::test]
fn a_folder_that_is_not_where_the_tab_is_has_no_calculate_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let env = setup(cx);
    // A search result's folder is somewhere else than the folder on screen: sizing here would not reach it.
    let (mut visual, _card) = testing::open_window(cx, |window, cx| {
        cx.new(|cx| super::cards::FolderCard::new(folder(r"C:\elsewhere", "far"), window, cx))
    });
    visual.run_until_parked();
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label("Calculate folder sizes").is_some()
    });
    assert!(!found);
    drop(env);
}

#[gpui_kit::test]
fn a_binary_file_goes_to_windows_previewer_over_its_bytes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("blob.zzqq");
    env.fake.probes.borrow_mut().insert(
        path.clone(),
        Ok(Probe {
            binary: true,
            empty: false,
        }),
    );
    env.select("blob.zzqq");
    let probe = env.body_as::<TextProbe>().expect("an unknown extension is probed");
    let host = probe.read_with(&env.visual, |p, _| match p.state() {
        Probed::Binary(view) => view.clone().downcast::<ShellHost>().ok(),
        _ => None,
    });
    let host = host.expect("windows' previewer is asked for");
    assert!(
        env.fake.logged().contains(&format!("show {PANE} {path}")),
        "{:?}",
        env.fake.logged()
    );
    let bounds = host
        .read_with(&env.visual, |h, _| h.bounds())
        .expect("the box was measured");
    assert!(bounds.size.width > px(100.) && bounds.size.height > px(100.));
    assert_eq!(
        env.fake.rect.get().map(|r| r.size),
        Some(bounds.size),
        "the host was told the box's rectangle"
    );
}

#[gpui_kit::test]
fn the_host_follows_the_box_hides_for_dialogs_and_menus_and_lets_go_when_the_item_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    assert_eq!(env.body(), Some(Body::Shell));
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    let first = env.fake.rect.get().expect("shown over a rectangle");

    // A frame at the same size doesn't move it again.
    let moved = env.fake.count("set_rect");
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count("set_rect"),
        moved + 1,
        "set_rect is told each frame; the host ignores the same one"
    );

    // The window grows: the rectangle follows.
    env.visual.simulate_resize(size(px(1200.), px(800.)));
    env.visual.update(TestWindowExt::render_frame);
    let second = env.fake.rect.get().expect("moved");
    assert!(second.size.width > first.size.width, "{first:?} -> {second:?}");

    // A dialog covers the window: hidden, then shown again.
    env.visual.update(|window, cx| {
        crate::dialogs::confirm(
            window,
            cx,
            "Delete?".into(),
            "Sure?".into(),
            "Delete".into(),
            crate::dialogs::Question::Danger,
            |_, _| {},
        );
    });
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("hide {PANE}")), 1, "{:?}", env.fake.logged());
    env.visual.update(WindowExt::close_dialog);
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count(&format!("reveal_host {PANE}")),
        1,
        "{:?}",
        env.fake.logged()
    );

    // A menu covers it too: the workspace says so.
    env.visual.update(|_, cx| shell::cover(cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("hide {PANE}")), 2);
    env.visual.update(|_, cx| shell::uncover(cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("reveal_host {PANE}")), 2);

    // Another item: the handler is unloaded.
    let unloads = env.fake.count(&format!("unload {PANE}"));
    env.select("notes.txt");
    assert_eq!(env.fake.count(&format!("unload {PANE}")), unloads + 1);
}

#[gpui_kit::test]
fn a_type_with_no_previewer_keeps_its_icon_and_the_hosts_reason(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let sender = env
        .fake
        .senders
        .borrow()
        .last()
        .cloned()
        .expect("a preview was asked for");
    sender
        .try_send(Event::Unavailable {
            reason: "Windows has no previewer for this type.".into(),
        })
        .expect("sent");
    env.until("the reason shows", |env| {
        env.has("Windows has no previewer for this type.")
    });
    // Ready is quiet.
    sender.try_send(Event::Ready).expect("sent");
    env.visual.run_until_parked();
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    env.until("the host is ready", |env| {
        host.read_with(&env.visual, |h, _| *h.state() == State::Ready)
    });
}

#[gpui_kit::test]
fn a_window_without_a_handle_has_no_previewer_and_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.fake.no_window.set(true);
    env.select("report.doc");
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    host.read_with(&env.visual, |h, _| {
        assert_eq!(*h.state(), State::Unavailable(String::new()));
    });
    assert!(!host.read_with(&env.visual, |h, _| h.is_shown()));
    assert!(!env.has_id("preview-shell-note"));
}

/// The text shown for a file that Windows' previewers refuse because it was downloaded from the internet.
const DOWNLOADED: &str =
    "Downloaded from the internet: like File Explorer, Glint doesn't preview these. Open it to see it.";

#[gpui_kit::test]
fn a_download_windows_wont_preview_can_be_unblocked_and_is_previewed_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    let shows = format!("show {PANE} {path}");
    assert_eq!(env.fake.count(&shows), 1);
    let sender = env
        .fake
        .senders
        .borrow()
        .last()
        .cloned()
        .expect("a preview was asked for");
    // Another reason has no button.
    sender
        .try_send(Event::Unavailable {
            reason: "Windows has no previewer for this type.".into(),
        })
        .expect("sent");
    env.until("the reason shows", |env| {
        env.has("Windows has no previewer for this type.")
    });
    assert!(!env.has_id("preview-unblock"));
    sender.try_send(Event::Downloaded).expect("sent");
    env.until("the refusal shows", |env| env.has(DOWNLOADED));
    assert!(env.has("Unblock"), "the refusal offers to unblock the file");
    // Another file unblocked changes nothing here.
    env.visual
        .update(|_, cx| shell::unblocked(&[format!("{}\\notes.txt", env.folder)], cx));
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&shows), 1);
    assert!(env.has(DOWNLOADED));

    env.click("preview-unblock");
    assert_eq!(env.fake.count("unblock"), 1);
    assert!(env.fake.logged().contains(&format!("unblock {path}")));
    // Unblocked, the file's preview is asked for again, and the refusal goes with its button.
    env.until("the preview is asked for again", |env| env.fake.count(&shows) == 2);
    assert!(!env.has(DOWNLOADED) && !env.has_id("preview-unblock"));
    let sender = env.fake.senders.borrow().last().cloned().expect("asked for again");
    sender.try_send(Event::Ready).expect("sent");
    let host = env.body_as::<ShellHost>().expect("the host is the body");
    env.until("the host is ready", |env| {
        host.read_with(&env.visual, |h, _| *h.state() == State::Ready)
    });
}

/// A host in a box this wide, as a preview pane has it.
struct Boxed {
    host: Entity<ShellHost>,
    width: f32,
}

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().w(px(self.width)).h(px(480.)).child(self.host.clone())
    }
}

#[gpui_kit::test]
fn the_refusal_and_its_unblock_button_fit_a_preview_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let fake = Rc::new(Fake::default());
    cx.update(|cx| sources::init_with(cx, fake.sources()));
    let entry = file("C:\\x", "report.doc", 4096, 3);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for width in [super::MIN_WIDTH, 290., 448.] {
            let (mut visual, _) = testing::open_window(cx, |_, cx| {
                cx.new(|cx| {
                    let under = cx.new(|_| testing::Host).into();
                    let host = cx.new(|cx| ShellHost::new(&entry, PANE, false, under, cx));
                    Boxed { host, width }
                })
            });
            visual.update(TestWindowExt::render_frame);
            let sender = fake.senders.borrow().last().cloned().expect("a preview was asked for");
            sender.try_send(Event::Downloaded).expect("sent");
            visual.run_until_parked();
            let [words, button] = visual.update(|window, cx| {
                window.render_frame(cx);
                [DOWNLOADED, "Unblock"].map(|label| window.find_by_label(label).bounds())
            });
            for (what, bounds) in [("the words", words), ("the button", button)] {
                let (left, right) = (f32::from(bounds.left()), f32::from(bounds.right()));
                assert!(
                    left >= 0. && right <= width,
                    "{what} at {width} px, right to left: {rtl}: {left} to {right}"
                );
            }
            if width == super::MIN_WIDTH {
                assert!(
                    button.top() >= words.bottom(),
                    "under the words in the narrowest pane, right to left: {rtl}: {words:?} {button:?}"
                );
            }
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn an_e_book_is_left_to_windows_previewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // Glint has no book reader: Windows' previewer is asked, over the file's icon.
    env.select("book.mobi");
    assert_eq!(env.body(), Some(Body::Shell));
    assert!(
        env.fake
            .logged()
            .contains(&format!("show {PANE} {}", env.path("book.mobi")))
    );
}

#[gpui_kit::test]
fn a_picture_is_drawn_here_and_says_its_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    assert_eq!(env.body(), Some(Body::Picture));
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.dimensions()), Some((4, 2)));
    assert!(env.has("4 × 2 px"));
    assert!(env.has("Picture: photo.bmp"));
    // Windows' tools for a picture on disk, most used first, one row: BMPs rotate (and are wallpaper); the row
    // holds two, the rest are under "…". An opaque picture has no backdrop to choose.
    assert!(env.has_id("preview-rotate") && env.has_id("preview-colors"));
    assert!(!env.has_id("preview-copy-text") && !env.has_id("preview-wallpaper"));
    assert!(!env.has_id("preview-backdrop"), "nothing shows through it");
    env.click("preview-picture-more");
    let rows = picture.read_with(&env.visual, PictureView::menu_labels);
    assert_eq!(rows, ["Copy text", "Wallpaper"]);
}

#[gpui_kit::test]
fn a_see_through_picture_has_a_backdrop_and_a_jpeg_never_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    picture.update(&mut env.visual, |p, cx| p.set_alpha(true, cx));
    env.visual.update(TestWindowExt::render_frame);
    env.click("preview-picture-more");
    let rows = picture.read_with(&env.visual, PictureView::menu_labels);
    assert_eq!(rows, ["Copy text", "Wallpaper", "Backdrop: Checks"]);
    // Choosing it from the menu cycles it.
    env.click(("menu-row", 2usize));
    assert_eq!(picture.read_with(&env.visual, |p, _| p.backdrop()), Backdrop::Dark);
}

#[gpui_kit::test]
fn zoom_backdrop_and_windows_tools_work_on_a_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    // The wheel zooms by steps of 1.2; up zooms in.
    env.visual.update(|window, cx| {
        window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(40.))), cx);
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    assert!(env.has("Zoom: 1.2×"));
    // Clicking the zoom chip resets it; a double-click toggles 2×.
    env.click("preview-zoom");
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.);
    env.visual
        .update(|window, cx| window.double_click("preview-picture", cx));
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 2.);
    // The wheel down to 1 and no further.
    for _ in 0..8 {
        env.visual.update(|window, cx| {
            window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(-40.))), cx);
        });
    }
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.);
    // Rotate (in the row) and Wallpaper (under "…") ask Windows.
    env.click("preview-rotate");
    env.click("preview-picture-more");
    env.click(("menu-row", 1usize));
    assert_eq!(env.fake.count("rotate"), 1);
    assert_eq!(env.fake.count("wallpaper"), 1);
}

/// A scroll with no vertical part (a tilt wheel, a touchpad moved sideways) zooms neither in nor out.
#[gpui_kit::test]
fn a_sideways_scroll_leaves_a_pictures_zoom_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(|window, cx| {
        window.scroll("preview-picture", ScrollDelta::Pixels(point(px(0.), px(40.))), cx);
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    for sideways in [px(40.), px(-40.)] {
        env.visual.update(|window, cx| {
            window.scroll("preview-picture", ScrollDelta::Pixels(point(sideways, px(0.))), cx);
        });
        assert_eq!(picture.read_with(&env.visual, |p, _| p.zoom()), 1.2);
    }
}

#[gpui_kit::test]
fn copy_text_puts_the_text_on_the_clipboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    *env.fake.lines.borrow_mut() = vec!["Invoice".into(), "2026-10-24".into()];
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.until("the text is copied", |env| {
        env.visual.read_from_clipboard().and_then(|item| item.text()).as_deref() == Some("Invoice\n2026-10-24")
    });
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut env.visual, "before");
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.until("a notice", |env| testing::notices(&mut env.visual) > 0);
    assert!(testing::take_down_not_copied(&mut env.visual));
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("before"));
}

/// What Windows read in a picture reaches the clipboard even when the window closed while Windows was reading.
#[gpui_kit::test]
fn the_text_in_a_picture_reaches_the_clipboard_after_its_window_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    super::picture::force_inline(Some(2));
    let mut env = setup(cx);
    *env.fake.lines.borrow_mut() = vec!["Invoice".into()];
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual
        .write_to_clipboard(ClipboardItem::new_string("before".into()));
    let (release, gate) = async_channel::bounded(1);
    *env.fake.ocr_gate.borrow_mut() = Some(gate);
    env.click("preview-picture-more");
    env.click(("menu-row", 0usize));
    env.visual.update(|window, _| window.remove_window());
    release.try_send(()).expect("the gate opens");
    env.visual.run_until_parked();
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("Invoice"));
}

#[gpui_kit::test]
fn the_color_picker_reads_the_pixel_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    env.visual.update(TestWindowExt::render_frame);
    env.click("preview-colors");
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover("preview-picture", cx);
    });
    env.visual.update(TestWindowExt::render_frame);
    assert!(env.has("#336699"), "the BMP is one color");
    // Clicking the picture copies it.
    env.click("preview-picture");
    assert_eq!(
        env.visual.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("#336699")
    );
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut env.visual, "before");
    env.click("preview-picture");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut env.visual));
}

#[gpui_kit::test]
fn a_picture_gpui_cannot_decode_is_shown_from_windows_thumbnail(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // A "picture" of a kind GPUI can't read (HEIC); Windows has a thumbnail of it.
    std::fs::write(env.dir.join("shot.heic"), b"\0\0\0\x18ftypheic").expect("written");
    *env.fake.thumbnail.borrow_mut() = Some(thumbnail_answer(6, 3, [1, 2, 3]));
    let entry = file(&env.folder, "shot.heic", 14, 20);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("the thumbnail stands in", |env| {
        view.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(view.read_with(&env.visual, |p, _| p.dimensions()), Some((6, 3)));
    assert_eq!(env.fake.count("thumbnail"), 1);
}

#[gpui_kit::test]
fn a_picture_nobody_can_draw_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("broken.heic"), b"nothing a picture").expect("written");
    let entry = file(&env.folder, "broken.heic", 17, 21);
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it fails", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(str::to_string))
            .as_deref(),
        Some("This image can't be shown here")
    );
}

#[gpui_kit::test]
fn a_picture_too_big_to_decode_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    std::fs::write(env.dir.join("huge.bmp"), bmp(2, 2, [0, 0, 0])).expect("written");
    let mut entry = file(&env.folder, "huge.bmp", 65 << 20, 22);
    entry.size = 65 << 20;
    let view = env
        .visual
        .update(|window, cx| cx.new(|cx| PictureView::new(entry, window, cx)));
    env.until("it is refused", |env| {
        view.read_with(&env.visual, |p, _| p.failure().is_some())
    });
    assert_eq!(
        view.read_with(&env.visual, |p, _| p.failure().map(str::to_string))
            .as_deref(),
        Some("Too big to preview here: open it to read it.")
    );
}

#[gpui_kit::test]
fn space_opens_quick_look_on_the_focused_item_and_space_or_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    assert!(env.explorer.read_with(&env.visual, |e, _| e.quick_look));
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    assert!(env.has("Quick Look: notes.txt"));
    // The same previewer, large, with a Close button and Maximize.
    assert!(env.has_id("quick-look-close") || env.has("Close"));
    assert!(env.has("Maximize preview"));

    // Space closes it.
    env.press("space");
    assert!(!env.dialog_open(), "Space closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
    // Escape too.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    env.press("escape");
    assert!(!env.dialog_open(), "Escape closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
}

#[gpui_kit::test]
fn the_arrows_in_quick_look_move_through_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let rows: Vec<String> = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
            .unwrap_or_default()
    });
    let at = rows.iter().position(|n| n == "notes.txt").expect("listed");
    // The first step shows at once.
    env.press("down");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    // The list underneath moved with it.
    let selected = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .and_then(|t| t.selection.iter().next().map(|p| p.to_str().unwrap().to_owned()))
    });
    assert_eq!(selected, Some(env.path(&rows[at + 1])));
    // A step right after it waits for the 70 ms to pass (a held key shows an item each 70 ms, not every row).
    env.press("right");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 2]);
    // Steps while it waits: the row the keyboard is on when the wait is over is the one shown.
    env.press("up");
    env.press("left");
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    // At the first row there is no previous: it stays.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.select_only(Some(Path::new(&format!("{}\\{}", env.folder, rows[0]))), cx);
    });
    env.settle();
    env.press("up");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[0]);
    // The pane beside it settles on the same item.
    env.settle();
    assert!(matches!(env.shown(), Shown::One(ref entry) if entry.name == rows[0]));
}

#[gpui_kit::test]
fn quick_look_can_be_maximized_and_closed_with_its_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("open");
    assert!(!ql.read_with(&env.visual, |q, _| q.is_maximized()));
    env.click("quick-look-maximize");
    assert!(ql.read_with(&env.visual, |q, _| q.is_maximized()));
    assert!(env.has("Restore size"));
    env.click("quick-look-close");
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_from_the_pane_and_gives_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count(&format!("show {QUICK_LOOK} {path}")),
        1,
        "{:?}",
        env.fake.logged()
    );
    // The pane's own is covered by the dialog and doesn't fight for the host.
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    env.press("space");
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("unload {QUICK_LOOK}")), 1);
    assert_eq!(
        env.fake.count(&format!("show {PANE} {path}")),
        2,
        "the pane's previewer is shown again: {:?}",
        env.fake.logged()
    );
}

#[gpui_kit::test]
fn the_models_flag_opens_and_closes_quick_look_through_sync(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.explorer.update(&mut env.visual, |e, _| e.quick_look = true);
    env.visual.update(quick_look::sync);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    // Another tab coming forward clears the flag: Quick Look goes.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.quick_look = false;
        cx.notify();
    });
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn quick_look_does_nothing_without_an_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
}

#[gpui_kit::test]
fn the_arabic_interface_previews_arabic_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    testing::set_rtl(true);
    env.select("تقرير الربع.txt");
    assert_eq!(env.body(), Some(Body::Text));
    assert!(env.has("تقرير الربع.txt"), "the header names the file");
    assert!(env.has(&format!("Location: {}", env.folder)));
    // An Arabic picture is decoded and drawn.
    env.select("صورة.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    assert_eq!(picture.read_with(&env.visual, |p, _| p.dimensions()), Some((8, 4)));
    assert!(env.has("Picture: صورة.bmp"));
    // Quick Look names it too.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.has("Quick Look: صورة.bmp"));
    env.press("escape");
    // Nothing selected: the folder's card in Arabic mirrors.
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert!(env.has("Select a file to preview it"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_photos_details_and_place_show_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![("Camera", "Canon EOS".into()), ("Place", "London".into())],
        place: Some([51.5, -0.12]),
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    assert!(env.has("Place: London"));
}

#[gpui_kit::test]
fn a_photos_details_are_translated_and_its_place_still_opens_the_map(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking, translate};
    let _guard = testing::lock();
    let mut env = setup(cx);
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![
            ("Camera", "Canon EOS".into()),
            (glint_core::media::PLACE, "London".into()),
        ],
        place: Some([51.5, -0.12]),
    });
    env.select("photo.bmp");
    env.until("the details arrive", |env| env.has("Camera: Canon EOS"));
    for language in [Language::ZhHans, Language::De, Language::Ar] {
        speaking(language, || {
            env.visual.update(|window, _| window.refresh());
            let camera = crate::kit::label_and_value(translate(language, "Camera"), "Canon EOS");
            assert!(env.has(&camera), "{language:?}: {camera}");
            let place = crate::kit::label_and_value(translate(language, "Place"), "London");
            let role = env.visual.update(|window, cx| {
                window.render_frame(cx);
                window.try_find_by_label(&place).and_then(|element| element.role())
            });
            assert_eq!(role, Some(Role::Link), "{language:?}: {place}");
            env.click(("preview-place", 1usize));
            assert_eq!(
                env.visual.opened_url(),
                Some(super::details::map_link([51.5, -0.12])),
                "{language:?}"
            );
        });
    }
}

#[gpui_kit::test]
fn the_actions_open_reveal_and_restore(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.click("preview-more");
    env.click(("menu-row", 0usize));
    assert!(
        env.fake.logged().contains(&format!("reveal {}", env.path("notes.txt"))),
        "{:?}",
        env.fake.logged()
    );
}

#[gpui_kit::test]
fn the_pane_shows_for_folders_and_searches_but_not_a_bare_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    assert!(env.visual.update(|_, cx| super::should_show(cx)));
    // The setting off.
    env.visual.update(|_, cx| super::toggle_pane(cx));
    assert!(!env.visual.update(|_, cx| super::should_show(cx)));
    env.visual.update(|_, cx| super::toggle_pane(cx));
    assert!(env.visual.update(|_, cx| super::should_show(cx)));
    // This PC has nothing to preview.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.navigate(Location::Place(Place::ThisPc), NavOptions::default(), cx);
    });
    env.visual.run_until_parked();
    assert!(!env.visual.update(|_, cx| super::should_show(cx)));
}

#[test]
fn the_panes_width_follows_the_saved_width_inside_its_limits() {
    let rem = 16.;
    let near = |got: f32, want: f32| assert!((got - want).abs() < 0.01, "{got} is not {want}");
    // Unsaved: 28% of the container, at most 28 rem.
    near(super::pane_width(None, 1000., rem, false), 280.);
    near(super::pane_width(None, 3000., rem, false), 448.);
    // Saved: kept, unless it leaves the list less than its share (19 rem here) or goes past 60%.
    near(super::pane_width(Some(400.), 1200., rem, false), 400.);
    near(super::pane_width(Some(2000.), 1200., rem, false), 720.);
    near(super::pane_width(Some(2000.), 800., rem, false), 480.);
    near(super::pane_width(Some(2000.), 600., rem, false), 296.);
    // A narrow container: the minimum, 16 rem, or what is left, wins.
    near(super::pane_width(Some(100.), 1200., rem, false), 256.);
    near(super::pane_width(Some(100.), 400., rem, false), 96.);
    // From md the list keeps 30 rem.
    near(super::pane_width(Some(2000.), 1000., rem, true), 520.);
}

#[test]
fn resolve_tells_one_item_from_several_and_ignores_what_is_gone() {
    use crate::explorer::{Rows, Selection};
    use std::sync::Arc;
    let rows = Rows::identity(Arc::from(vec![
        folder(r"C:\x", "a"),
        file(r"C:\x", "b.txt", 100, 20),
        file(r"C:\x", "c.txt", 50, 10),
        file(r"C:\x", "d.txt", 1, 0),
    ]));
    assert_eq!(resolve(&rows, &Selection::default()), Shown::Nothing);
    let one = resolve(&rows, &Selection::of([r"C:\x\b.txt"].map(Path::new)));
    assert!(matches!(one, Shown::One(ref e) if e.name == "b.txt"));
    // A path the rows don't have (a filter hides it) is nothing.
    assert_eq!(
        resolve(&rows, &Selection::of([r"C:\x\gone.txt"].map(Path::new))),
        Shown::Nothing
    );
    let Shown::Many(many) = resolve(
        &rows,
        &Selection::of([r"C:\x\a", r"C:\x\b.txt", r"C:\x\c.txt", r"C:\x\d.txt"].map(Path::new)),
    ) else {
        panic!("four items");
    };
    assert_eq!((many.count, many.folders, many.files, many.bytes), (4, 1, 3, 151));
    // Dates: those with one only.
    assert_eq!((many.oldest, many.newest), (10, 20));
    assert_eq!(many.deck.len(), 3);
    assert_eq!(many.paths.len(), 4);
    // Two selected but one of them hidden: the one left.
    let left = resolve(&rows, &Selection::of([r"C:\x\b.txt", r"C:\x\gone.txt"].map(Path::new)));
    assert!(matches!(left, Shown::One(ref e) if e.name == "b.txt"));
}

#[gpui_kit::test]
fn an_item_in_the_recycle_bin_is_restored_not_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("gone.txt");
    assert!(env.has("Restore"));
    assert!(!env.has_id("preview-open") && !env.has_id("preview-more"));
    // It was deleted from somewhere: said under it.
    assert!(
        env.has(r"Deleted from: C:\Users\a\Documents"),
        "the place it goes back to"
    );
    // A folder there comes with its size, as Windows noted it.
    env.select("old");
    assert!(env.has("121 KB in total"));
}

#[gpui_kit::test]
fn a_file_in_an_archive_that_asks_for_a_password_shows_the_password_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let path = env.path("inside.txt");
    env.fake.probes.borrow_mut().insert(
        path,
        Err(|| Unread::Read(glint_core::archive::Failure::Encrypted.into())),
    );
    env.select("inside.txt");
    assert!(env.has("It's password-protected: its preview takes the password."));
    assert!(env.has("Password"), "the box that asks for it");
    // Inside an archive Windows' previewer is never asked for, and it is shown from the archive: there is no
    // "Show in File Explorer" for the item itself (it shows the archive).
    assert_eq!(env.fake.count("show"), 0);
}

#[test]
fn every_icon_the_preview_draws_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing, so each one this module uses is checked here.
    for name in [
        IconName::Cloud,
        IconName::Clock,
        IconName::ExternalLink,
        IconName::FileArchive,
        IconName::FileLock,
        IconName::FolderLock,
        IconName::FolderOpen,
        IconName::FileArchive,
        IconName::FingerprintPattern,
        IconName::FolderSearch,
        IconName::GitCompareArrows,
        IconName::HardDrive,
        IconName::Images,
        IconName::LoaderCircle,
        IconName::Maximize2,
        IconName::Minimize2,
        IconName::PenLine,
        IconName::Pipette,
        IconName::RotateCcw,
        IconName::RotateCwSquare,
        IconName::ScanText,
        IconName::Trash,
        IconName::Wallpaper,
        IconName::X,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

impl Env {
    /// Selects one item and lets only the pane's rest pass: the new preview is made and may still be waiting.
    fn select_without_settling(&mut self, name: &str) {
        let path = self.path(name);
        self.explorer
            .update(&mut self.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        self.executor.advance_clock(Duration::from_millis(80));
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    fn shown_name(&mut self) -> Option<String> {
        let view = self.entry_view()?;
        Some(view.read_with(&self.visual, |v, _| v.entry().name.clone()))
    }

    fn incoming_name(&mut self) -> Option<String> {
        let view = self.pane.read_with(&self.visual, |pane, _| pane.incoming().cloned())?;
        Some(view.read_with(&self.visual, |v, _| v.entry().name.clone()))
    }
}

#[gpui_kit::test]
fn the_old_preview_stays_until_the_next_one_has_its_details(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    *env.fake.media.borrow_mut() = Some(Media {
        rows: vec![("Camera", "Canon EOS".into())],
        place: None,
    });
    let (release, gate) = async_channel::bounded(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    // The picture is decoded, but its details are not in: the text is still what the pane shows, whole.
    assert_eq!(
        env.shown_name().as_deref(),
        Some("notes.txt"),
        "no empty frame between two files"
    );
    assert_eq!(env.incoming_name().as_deref(), Some("photo.bmp"));
    assert!(env.has("Preview of notes.txt"));
    // The details arrive: the picture takes its place at once, with them.
    release.try_send(()).expect("the gate opens");
    env.visual.run_until_parked();
    assert_eq!(env.shown_name().as_deref(), Some("photo.bmp"));
    assert_eq!(env.incoming_name(), None, "nothing is held any more");
    env.visual.update(TestWindowExt::render_frame);
    assert!(env.has("Camera: Canon EOS"), "the rows are there on the first frame");
}

#[gpui_kit::test]
fn the_old_preview_is_held_for_a_moment_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let (_release, gate) = async_channel::bounded::<()>(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    // Never ready: after the hold the new preview shows as it is.
    env.executor.advance_clock(Duration::from_millis(160));
    env.visual.run_until_parked();
    assert_eq!(env.shown_name().as_deref(), Some("photo.bmp"));
    assert_eq!(env.incoming_name(), None);
}

#[gpui_kit::test]
fn going_back_to_the_item_on_screen_drops_the_one_that_was_coming(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let (_release, gate) = async_channel::bounded::<()>(1);
    *env.fake.media_gate.borrow_mut() = Some(gate);
    env.select_without_settling("photo.bmp");
    assert_eq!(env.incoming_name().as_deref(), Some("photo.bmp"));
    env.select_without_settling("notes.txt");
    assert_eq!(env.incoming_name(), None);
    assert_eq!(env.shown_name().as_deref(), Some("notes.txt"));
    // Clearing the selection brings the folder's card at once, nothing held.
    env.select_without_settling("photo.bmp");
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.run_until_parked();
    assert_eq!(env.incoming_name(), None);
    assert!(env.entry_view().is_none());
}

#[test]
fn a_picture_is_see_through_when_any_pixel_is_not_opaque() {
    assert!(!super::picture::has_alpha(&[1, 2, 3, 255, 4, 5, 6, 255]));
    assert!(super::picture::has_alpha(&[1, 2, 3, 255, 4, 5, 6, 254]));
    assert!(!super::picture::has_alpha(&[]));
}

#[gpui_kit::test]
fn the_chips_that_fit_the_pane_stay_in_the_row_and_the_rest_go_under_the_dots(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.until("the picture decodes", |env| {
        picture.read_with(&env.visual, |p, _| p.dimensions().is_some())
    });
    let fits = |env: &mut Env, width: f32| picture.update(&mut env.visual, |p, _| p.chips_fitting(width));
    // A 280 px pane (248 inside its padding): the size, one chip and the dots; never a second line.
    assert_eq!(fits(&mut env, 248.), 1);
    // Wider: three of the four; very narrow: none, everything under the dots.
    assert_eq!(fits(&mut env, 400.), 3);
    assert_eq!(fits(&mut env, 120.), 0);
}

/// The line under several items joins how many there are and their size as the language joins facts on one line:
/// the pseudo-language marks the joint, which a hard-coded " · " left out. A size isn't translated, so the line
/// ends with it unless the joint is the language's.
#[test]
fn several_items_join_their_count_and_size_as_the_language_does() {
    use glint_model::i18n::{Language, speaking};
    let many = Many {
        count: 3,
        folders: 1,
        files: 2,
        bytes: 2048,
        oldest: 0,
        newest: 0,
        deck: Vec::new(),
        paths: Vec::new(),
        writable: true,
    };
    let (english, span) = speaking(Language::En, || many_totals(&many));
    assert!(english.starts_with("1 folder and 2 files · "), "{english}");
    assert_eq!(span, None);
    let (pseudo, _) = speaking(Language::Pseudo, || many_totals(&many));
    assert!(pseudo.ends_with(']'), "{pseudo}");
}

/// The span of several items' dates is worded by the language: the pseudo-language marks it, which a hard-coded
/// "{oldest} – {newest}" left out.
#[test]
fn several_items_span_their_dates_as_the_language_words_it() {
    use glint_model::format::format_date;
    use glint_model::i18n::{Language, speaking};
    let many = Many {
        count: 2,
        folders: 0,
        files: 2,
        bytes: 2048,
        // September 2020 and November 2023: far enough back to be dates, not "Today".
        oldest: 1_600_000_000_000,
        newest: 1_700_000_000_000,
        deck: Vec::new(),
        paths: Vec::new(),
        writable: true,
    };
    let dates = |language| {
        let (_, span) = speaking(language, || many_totals(&many));
        let ends = [many.oldest, many.newest].map(|ms| format_date(ms, None, language));
        (span.expect("two dates"), ends)
    };
    let (english, [oldest, newest]) = dates(Language::En);
    assert_eq!(english, format!("{oldest} – {newest}"));
    let (pseudo, ends) = dates(Language::Pseudo);
    let brackets = |text: &str| text.matches('[').count();
    assert_eq!(
        brackets(&pseudo),
        ends.iter().map(|end| brackets(end)).sum::<usize>() + 1,
        "{pseudo}"
    );
}
