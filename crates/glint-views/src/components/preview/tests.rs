//! Headless tests of the preview pane and Quick Look: the right previewer per kind, the states, what the host of
//! Windows' previewers is asked, Quick Look opening, moving and closing, and the same with the Arabic interface.
//! A fake disk stands behind the explorer and fakes behind the sources; the pictures are real files in a temp
//! folder.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

mod archive;
mod cards;
mod cover;
mod find;
mod frame;
mod host;
mod inside;
mod menu;
mod pane;
mod picture;
mod plugin;
mod quick_look;
mod renew;

use super::choose::{Body, View};
use super::frame::{EntryView, chosen};
use super::pane::{Many, PreviewPane, Shown, many_totals, resolve};
use super::picture::{Backdrop, PictureView};
use super::probe::{Probed, TextProbe};
use super::quick_look::{QuickLook, current as open_quick_look, toggle as toggle_quick_look};
use super::sheet::SheetPreview;
use super::shell::{self, ShellHost, State};
use super::sources::{
    self, ArchiveError, ArchiveFacts, Ask, Codecs, CountError, Counts, Media, Native, OcrError, PictureError, Sources,
    TextFn, ThumbnailError, UnblockFn, Unread,
};
use crate::components::file_grid::thumbnail::{self, NoThumbs};
use crate::components::row_facts;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, CompressFormat, Explorer, Measured, NavOptions};
use crate::kit::prelude::*;
use crate::platform::preview_host::{Event, Options, PreviewError, Token};
use crate::testing::pictures::Stet;
use crate::testing::written::on_letter;
use crate::testing::{self, Scratch, read_of};
use glint_core::archive::{Failure, Unreadable};
use glint_core::doctext::Reading;
use glint_core::fsx::TextPreview as TextRead;
use glint_core::shell::Error as ShellError;
use glint_model::entries::{FileEntry, attr};
use glint_model::location::{Location, Place};
use glint_model::page_text::PageText;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt};
use gpui_kit::{BackgroundExecutor, Entity, TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
        pixels: Some(Arc::new(glint_core::thumbs::Pixels {
            width,
            height,
            bgra: [b, g, r, 255].repeat((width * height) as usize),
        })),
        lasting: false,
        from: glint_core::thumbs::ThumbFrom::Cache,
        ms: 1.5,
        shows: glint_core::thumbs::Shows::Contents,
    }
}

/// A fake's answer. A failure is made afresh for each ask, since errors aren't `Clone`.
type Answer<T, E> = Result<T, fn() -> E>;

/// A fake's answer, when one is set.
type Set<T, E> = Option<Answer<T, E>>;

/// What the fake sources answer, and what they were asked.
#[derive(Default)]
pub(crate) struct Fake {
    /// What a file reads as, by its path: "text" for one not in here.
    pub texts: RefCell<HashMap<String, Answer<TextRead, Unread>>>,
    /// What a document reads as, by its path: one line for one not in here.
    pub documents: RefCell<HashMap<String, Answer<Reading, Unread>>>,
    pub counts: RefCell<Set<Counts, CountError>>,
    pub archive: RefCell<Set<ArchiveFacts, ArchiveError>>,
    pub media: RefCell<Option<Media>>,
    /// The next read of a photo's details waits for a message on this (None: answers at once).
    pub media_gate: RefCell<Option<async_channel::Receiver<()>>>,
    pub thumbnail: RefCell<Option<glint_core::thumbs::Thumbnail>>,
    pub codecs: Arc<FakeCodecs>,
    /// What draws EPS files: not installed, to begin with.
    pub stet: Arc<Stet>,
    /// What draws metafiles, as large as stet's drawings. A file is none until it is installed.
    pub metafiles: Arc<Stet>,
    pub lines: RefCell<Vec<String>>,
    /// The next read of a picture's text waits for a message on this (None: answers at once).
    pub ocr_gate: RefCell<Option<async_channel::Receiver<()>>>,
    pub extracted: RefCell<HashMap<String, String>>,
    /// Another program holds the clipboard, so no picture gets there.
    pub clipboard_busy: Cell<bool>,
    /// The next copy of a picture waits for a message on this (None: it is there at once).
    pub copy_gate: RefCell<Option<async_channel::Receiver<()>>>,
    /// Everything the pane asked of the sources, in order: "text <path>", "media <path>", "show 1 <path>"…
    pub log: RefCell<Vec<String>>,
    /// The previews the host was asked for. The log has their numbers, from 1.
    asked: RefCell<Vec<(Token, Options)>>,
    /// Where the view of the newest hears of it, until it is over: the host has one preview at a time.
    view: RefCell<Option<async_channel::Sender<Event>>>,
    /// The host has no window to preview in.
    pub no_window: Cell<bool>,
    /// The last rectangle given to the host.
    pub rect: Cell<Option<Bounds<Pixels>>>,
}

/// Windows' codecs, which read no picture until its size is set.
#[derive(Default)]
pub(crate) struct FakeCodecs {
    pub size: Mutex<Option<(u32, u32)>>,
    /// They know a picture's size and can't read the rest of it.
    pub is_broken: AtomicBool,
    /// How many times they were asked for a whole picture.
    pub read: AtomicUsize,
}

impl FakeCodecs {
    fn sources(self: &Arc<Self>) -> Codecs {
        let (sizes, reads) = (self.clone(), self.clone());
        Codecs {
            size: Arc::new(move |_| sizes.size.lock().unwrap().ok_or(ShellError::Panicked)),
            read: Arc::new(move |_| {
                reads.read.fetch_add(1, Ordering::Relaxed);
                let size = *reads.size.lock().unwrap();
                let own = size.filter(|_| !reads.is_broken.load(Ordering::Relaxed));
                let (width, height) = own.ok_or(ShellError::Panicked)?;
                Ok(glint_core::shell::Decoded {
                    own: (width, height),
                    pixels: glint_core::thumbs::Pixels {
                        width,
                        height,
                        bgra: [3, 2, 1, 255].repeat((width * height) as usize),
                    },
                })
            }),
        }
    }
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
            text: self.text(),
            document: self.document(),
            counts: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    fake.log
                        .borrow_mut()
                        .push(format!("count {}", glint_model::paths::into_text(path)));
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
                Rc::new(move |path| {
                    fake.note(format!("media {}", path.display()));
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
            codecs: self.codecs.sources(),
            drawing: {
                let stet = self.stet.clone();
                Arc::new(move |_| Ok(stet.open()))
            },
            metafile: {
                let metafiles = self.metafiles.clone();
                Arc::new(move |_, _| Ok(metafiles.open()))
            },
            tools: None,
            why_locked: {
                let fake = fake.clone();
                Rc::new(move |path| {
                    fake.note(format!("why_locked {}", path.display()));
                    let missing = Unreadable::NextVolumeMissing("pack.r00".to_string());
                    Box::pin(async { Some(Failure::Unreadable(missing).into()) })
                })
            },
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
            copy: self.copy(),
            ocr: self.ocr(),
            unblock: self.unblock(),
            native: self.native(),
        }
    }

    /// The start of a file: what is set for it, or "text".
    fn text(self: &Rc<Self>) -> TextFn {
        let fake = self.clone();
        Rc::new(move |path, _, _| {
            fake.note(format!("text {}", path.display()));
            let set = fake.texts.borrow().get(path.to_str().unwrap()).cloned();
            let answer = set.unwrap_or_else(|| Ok(read_of("text"))).map_err(|failure| failure());
            Box::pin(async move { answer })
        })
    }

    /// A document as Markdown: what is set for it, or "document".
    fn document(self: &Rc<Self>) -> Ask<Result<Reading, Unread>> {
        let fake = self.clone();
        Rc::new(move |path| {
            fake.note(format!("document {}", path.display()));
            let set = fake.documents.borrow().get(path.to_str().unwrap()).cloned();
            let plain = || {
                Ok(Reading {
                    text: "document".to_string(),
                    more: false,
                    ..Reading::default()
                })
            };
            let answer = set.unwrap_or_else(plain).map_err(|failure| failure());
            Box::pin(async move { answer })
        })
    }

    /// Logs the copy, which fails while another program holds the clipboard. It waits for the gate, when one is set.
    fn copy(self: &Rc<Self>) -> Ask<Result<(), PictureError>> {
        let fake = self.clone();
        Rc::new(move |path| {
            fake.note(format!("copy {}", path.display()));
            let busy = fake.clipboard_busy.get();
            let gate = fake.copy_gate.borrow_mut().take();
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.recv().await.ok();
                }
                if busy {
                    Err(ShellError::ClipboardBusy.into())
                } else {
                    Ok(())
                }
            })
        })
    }

    /// Windows' OCR: the lines set, once the gate (when one is set) opens.
    fn ocr(self: &Rc<Self>) -> Ask<Result<PageText, OcrError>> {
        let fake = self.clone();
        Rc::new(move |path| {
            fake.note(format!("ocr {}", path.display()));
            let text = on_letter(&fake.lines.borrow().join("\n"));
            let gate = fake.ocr_gate.borrow_mut().take();
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.recv().await.ok();
                }
                Ok(text)
            })
        })
    }

    /// Logs the unblock and tells the previews, as the workspace does after taking the mark off.
    fn unblock(self: &Rc<Self>) -> UnblockFn {
        let fake = self.clone();
        Rc::new(move |path, cx| {
            fake.note(format!("unblock {}", path.display()));
            shell::unblocked(&[path.to_path_buf()], cx);
        })
    }

    /// The preview host: it logs what it is asked, and [`Fake::say`] says what becomes of the preview.
    fn native(self: &Rc<Self>) -> Native {
        let logs = |call: &'static str| {
            let fake = self.clone();
            Rc::new(move |token| fake.note(format!("{call} {}", fake.number(token))))
        };
        let (asked, placed, unloaded) = (self.clone(), self.clone(), self.clone());
        Native {
            show: Rc::new(move |_window, bounds, path, options| {
                if asked.no_window.get() {
                    return Err(PreviewError::NoWindow);
                }
                let token = Token::next();
                asked.asked.borrow_mut().push((token, options));
                asked.note(format!("show {} {}", asked.number(token), path.display()));
                asked.rect.set(bounds);
                let (view, events) = async_channel::unbounded();
                // The view that had the preview hears no more.
                asked.view.replace(Some(view));
                Ok((token, events))
            }),
            set_rect: Rc::new(move |token, bounds| {
                placed.note(format!("set_rect {}", placed.number(token)));
                placed.rect.set(Some(bounds));
            }),
            hide: logs("hide"),
            reveal: logs("reveal_host"),
            unload: Rc::new(move |token| {
                unloaded.note(format!("unload {}", unloaded.number(token)));
                if unloaded.asked.borrow().last().is_some_and(|&(last, _)| last == token) {
                    unloaded.lose();
                }
            }),
        }
    }

    /// The number of a preview the host was asked for, from 1.
    fn number(&self, token: Token) -> usize {
        let asked = self.asked.borrow();
        1 + asked
            .iter()
            .position(|&(other, _)| other == token)
            .expect("it was asked for")
    }

    /// The host says `event` of its preview. It says no more of one that it doesn't have.
    pub(super) fn say(&self, event: Event) {
        let over = matches!(event, Event::Unavailable(_) | Event::Downloaded);
        let view = self.view.borrow().clone().expect("the host has a preview");
        view.try_send(event).expect("its view listens");
        if over {
            self.lose();
        }
    }

    /// The host is done with its preview, without a word.
    pub(super) fn lose(&self) {
        self.view.take();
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
    pub dir: Scratch,
    pub folder: String,
}

impl Env {
    /// The path of a file in the folder.
    pub(super) fn path(&self, name: &str) -> String {
        format!("{}\\{name}", self.folder)
    }

    /// Goes to a folder in the temp one that holds `entries`, made for its path.
    pub(super) fn open_folder(&mut self, name: &str, entries: impl FnOnce(&str) -> Vec<FileEntry>) {
        self.folder = self.path(name);
        self.disk.folder(&self.folder, entries(&self.folder));
        let target = Location::from_path(PathBuf::from(&self.folder));
        self.explorer.update(&mut self.visual, |e, cx| {
            e.navigate(target, NavOptions::default(), cx);
        });
        self.settle();
    }

    /// [`Env::open_folder`] with files that are on the disk too, for the previewers that read it themselves.
    pub(super) fn open_files(&mut self, name: &str, files: &[(&str, &[u8])]) {
        self.open_folder(name, |dir| {
            std::fs::create_dir_all(dir).expect("the folder is made");
            let write = |&(name, bytes): &(&str, &[u8])| {
                std::fs::write(Path::new(dir).join(name), bytes).expect("the file is written");
                file(dir, name, bytes.len() as u64, 1)
            };
            files.iter().map(write).collect()
        });
    }

    /// Selects one item, as a click would, and lets the pane settle on it.
    pub(super) fn select(&mut self, name: &str) {
        let path = self.path(name);
        self.explorer
            .update(&mut self.visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
        self.settle();
    }

    /// Lets the pane settle, and Quick Look when it is open: the clock moves on (the selection rests, the old preview
    /// holds for the next) until the preview shown is all there, its picture decoded or its text read on core's
    /// threads, as are the marks of a folder.
    pub(super) fn settle(&mut self) {
        self.until("the preview is all there", |env| {
            let pane = env.pane.clone();
            env.visual.update(|_, cx| {
                pane.read(cx).at_rest(cx)
                    && open_quick_look(cx).is_none_or(|look| look.read(cx).at_rest(cx))
                    && !row_facts::shared(cx).read(cx).reading()
            })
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

    /// Opens the rows of the details under every preview, as a press on their line does.
    pub(super) fn open_details(&mut self) {
        self.visual.update(|_, cx| {
            crate::state::update(cx, |settings| settings.strip.details_open = true);
        });
        self.visual.run_until_parked();
    }

    /// Whether the rows of the details are open, as the settings keep it.
    pub(super) fn details_open(&mut self) -> bool {
        self.visual
            .update(|_, cx| crate::state::settings(cx).strip.details_open)
    }

    pub(super) fn has_id(&mut self, id: &'static str) -> bool {
        testing::has_id(&mut self.visual, id)
    }

    /// The element with this accessible name, which must be there.
    pub(super) fn element(&mut self, label: &str) -> ElementSnapshot {
        testing::element(&mut self.visual, label).unwrap_or_else(|| panic!("“{label}” is there"))
    }

    /// What the header calls the item shown.
    pub(super) fn header(&mut self) -> Option<SharedString> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let name = window.try_find("preview-name")?;
            name.label().map(|label| SharedString::from(label.to_string()))
        })
    }

    pub(super) fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
    }

    /// Clicks `id` in Quick Look. The pane under it may show the same preview.
    pub(super) fn click_in_look(&mut self, id: &'static str) {
        let at = self.visual.update(|window, cx| {
            window.render_frame(cx);
            let found = window.find_all(id).into_iter();
            let mut looked = found.filter(|element| element.path().contains(&"quick-look-entry".into()));
            looked.next().map(|element| element.bounds().center())
        });
        self.visual
            .simulate_click(at.expect("it is in Quick Look"), Modifiers::none());
        self.visual.run_until_parked();
    }

    /// The rows of the menu of the item shown, which is opened from its button and closed again.
    pub(super) fn more_rows(&mut self) -> Vec<String> {
        let view = self.entry_view().expect("an item is shown");
        self.click("preview-more");
        let rows = view.read_with(&self.visual, EntryView::menu_labels);
        self.visual.update(|window, cx| window.press("escape", cx));
        self.visual.run_until_parked();
        rows
    }

    pub(super) fn press(&mut self, key: &str) {
        testing::press(&mut self.visual, key);
    }

    pub(super) fn entry_view(&mut self) -> Option<Entity<EntryView>> {
        self.pane
            .read_with(&self.visual, |pane, cx| pane.entry_view(cx).cloned())
    }

    pub(super) fn body(&mut self) -> Option<Body> {
        self.entry_view()
            .map(|view| view.read_with(&self.visual, |v, _| v.body()))
    }

    pub(super) fn shown(&mut self) -> Shown {
        self.pane.read_with(&self.visual, |pane, _| pane.shown().clone())
    }

    /// The previewer's view, as a view of type `T`.
    pub(super) fn body_as<T: 'static + Render>(&mut self) -> Option<Entity<T>> {
        let view = self.entry_view()?;
        let body = view.read_with(&self.visual, |v, _| v.body_view());
        body.downcast::<T>().ok()
    }

    /// Chooses how files that have more than one view are shown, as the header's switch does.
    pub(super) fn show_as(&mut self, view: View) {
        self.visual.update(|_, cx| {
            chosen(cx).update(cx, |chosen, cx| {
                chosen.view = Some(view).filter(|view| *view != View::File);
                cx.notify();
            });
        });
        self.settle();
    }

    /// Opens Quick Look on the item selected, and waits until its preview is all there.
    pub(super) fn look(&mut self) {
        self.visual.update(toggle_quick_look);
        self.visual.run_until_parked();
        self.until("the preview in Quick Look is all there", |env| {
            let view = env.looked();
            view.read_with(&env.visual, EntryView::ready)
        });
    }

    /// The preview in the open Quick Look.
    pub(super) fn looked(&mut self) -> Entity<EntryView> {
        let ql = self.visual.update(|_, cx| open_quick_look(cx));
        ql.expect("Quick Look is open").read_with(&self.visual, QuickLook::view)
    }

    /// The name of the item in Quick Look; none once it is closed.
    pub(super) fn looked_at(&mut self) -> Option<String> {
        self.dialog_open().then(|| {
            self.looked()
                .read_with(&self.visual, |view, _| view.entry().name.clone())
        })
    }

    /// The previewer's view in Quick Look, as a view of type `T`.
    pub(super) fn looked_as<T: 'static + Render>(&mut self) -> Entity<T> {
        let body = self.looked().read_with(&self.visual, |view, _| view.body_view());
        body.downcast::<T>().expect("that previewer is in Quick Look")
    }

    /// Gives `view` the keyboard, as a click in it does.
    pub(super) fn focus(&mut self, view: &impl Focusable) {
        self.visual.update(|window, cx| {
            let focus = view.focus_handle(cx);
            window.focus(&focus, cx);
            window.render_frame(cx);
        });
        self.visual.run_until_parked();
    }

    /// Gives `view` the keyboard as a person without a mouse does, and checks that it shows.
    pub(super) fn tab_to(&mut self, view: &impl Focusable) {
        let focus = self.visual.update(|_, cx| view.focus_handle(cx));
        assert!(testing::tab_reaches(&mut self.visual, &focus), "Tab gets to it");
        assert!(self.has_id("focus-ring"));
    }

    /// Types `text` a letter at a time into what has the keyboard, a space with the space bar.
    pub(super) fn type_in(&mut self, text: &str) {
        for letter in text.chars() {
            if letter == ' ' {
                self.press("space");
            } else {
                self.visual
                    .update(|window, cx| window.input(letter.encode_utf8(&mut [0; 4]), cx));
            }
        }
        self.visual.run_until_parked();
    }

    pub(super) fn picture(&mut self) -> Entity<PictureView> {
        self.body_as::<PictureView>().expect("a picture is shown")
    }

    pub(super) fn dialog_open(&mut self) -> bool {
        self.visual.update(WindowExt::has_active_dialog)
    }
}

/// The views on offer, with a star at the one shown.
fn views(env: &mut Env) -> String {
    let view = |env: &mut Env, n: usize| {
        let id = SharedString::from(format!("preview-views-{n}"));
        testing::has_id(&mut env.visual, id.clone()).then(|| {
            let view = testing::by_id(&mut env.visual, id);
            let star = if view.checked() == Some(true) { "*" } else { "" };
            format!("{}{star}", view.label().unwrap_or_default())
        })
    };
    let views: Vec<String> = (0..).map_while(|n| view(env, n)).collect();
    views.join(", ")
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
    let dir = Scratch::new("preview");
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
    let target = Location::from_path(dir.to_path_buf());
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

/// A read of a file that isn't text.
fn bytes() -> TextRead {
    TextRead {
        binary: true,
        ..read_of("")
    }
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

#[test]
fn every_icon_the_preview_draws_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing, so each one this module uses is checked here.
    for name in [
        IconName::AppWindow,
        IconName::Braces,
        IconName::Check,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::ChevronUp,
        IconName::Circle,
        IconName::ClipboardCopy,
        IconName::ClipboardType,
        IconName::Clock,
        IconName::Cloud,
        IconName::Copy,
        IconName::Download,
        IconName::Ellipsis,
        IconName::Expand,
        IconName::ExternalLink,
        IconName::Eye,
        IconName::FileArchive,
        IconName::FileCheck,
        IconName::FileCode,
        IconName::FileDown,
        IconName::FileLock,
        IconName::FingerprintPattern,
        IconName::Folder,
        IconName::FolderLock,
        IconName::FolderOpen,
        IconName::FolderSearch,
        IconName::Fullscreen,
        IconName::Funnel,
        IconName::GitCompareArrows,
        IconName::HardDrive,
        IconName::Hash,
        IconName::Image,
        IconName::Images,
        IconName::Info,
        IconName::KeyRound,
        IconName::Languages,
        IconName::Layers,
        IconName::Lightbulb,
        IconName::ListChecks,
        IconName::ListTree,
        IconName::LoaderCircle,
        IconName::LockOpen,
        IconName::Maximize2,
        IconName::MessageSquare,
        IconName::MessageSquareWarning,
        IconName::Minimize2,
        IconName::MoveHorizontal,
        IconName::OctagonAlert,
        IconName::Pause,
        IconName::PenLine,
        IconName::Pipette,
        IconName::Play,
        IconName::Plus,
        IconName::RotateCcw,
        IconName::RotateCw,
        IconName::RotateCwSquare,
        IconName::ScanText,
        IconName::Search,
        IconName::ShieldCheck,
        IconName::Square,
        IconName::Table2,
        IconName::TextWrap,
        IconName::ToggleLeft,
        IconName::Trash,
        IconName::TriangleAlert,
        IconName::Type,
        IconName::Volume1,
        IconName::Volume2,
        IconName::VolumeX,
        IconName::Wallpaper,
        IconName::X,
        IconName::ZoomIn,
        IconName::ZoomOut,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}
