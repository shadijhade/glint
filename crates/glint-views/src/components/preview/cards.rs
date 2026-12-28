//! The small previews that are a card in the middle of the pane: a folder's counts, with what is in it where there is
//! room, an archive's summary, a file that can't be read, a file that is only online, a folder Windows keeps closed.

use super::inside::Inside;
use super::previewer::Previewer;
use super::sources::{ArchiveFacts, Counts, sources};
use super::states::{Middle, Waiting, icon_and_text, middle};
use super::trouble::{Told, Trouble, no_preview};
use crate::components::file_grid::FolderPicture;
use crate::components::file_grid::thumbnail::picture_of;
use crate::dialogs::password::PasswordForm;
use crate::explorer::{self, Explorer, ExplorerEvent, NavOptions, NoAccess};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::{FileEntry, attr, is_on_device};
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::store::ViewMode;
use gpui_kit::{Subscription, Task, canvas};
use std::cell::Cell;
use std::rc::Rc;

/// A state that is a line or two and an icon, with nothing to load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plain {
    /// A OneDrive-style placeholder: "This file is online-only. Opening it downloads it."
    OnlineOnly,
    /// In a folder Windows keeps closed to this account.
    Closed,
    /// In an archive or on a phone, and of a type only Windows' own previewers show.
    OutOfReach,
}

/// A [`Plain`] card for one file.
pub struct PlainCard {
    entry: FileEntry,
    plain: Plain,
    /// The folder on screen, which access is asked for.
    _folder: Option<Subscription>,
}

impl PlainCard {
    pub fn new(entry: FileEntry, plain: Plain, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::try_explorer(cx).filter(|_| plain == Plain::Closed);
        let folder = explorer.map(|explorer| {
            cx.subscribe(&explorer, |_, _, event: &ExplorerEvent, cx| {
                if matches!(
                    event,
                    ExplorerEvent::TabChanged(_) | ExplorerEvent::ListingChanged { .. }
                ) {
                    cx.notify();
                }
            })
        });
        PlainCard {
            entry,
            plain,
            _folder: folder,
        }
    }
}

impl Previewer for PlainCard {}

impl Render for PlainCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.plain {
            Plain::OnlineOnly => icon_and_text(
                "preview-online-only",
                IconName::Cloud,
                theme::Tailwind::Sky500.hsla(),
                t!("This file is online-only. Opening it downloads it."),
                cx,
            ),
            Plain::Closed => icon_and_text(
                "preview-closed",
                IconName::FolderLock,
                amber(cx),
                t!("Windows keeps the folder this file is in closed to your account, so it can't be previewed or opened. Get access to the folder first."),
                cx,
            )
            .children(get_access(&self.entry, cx)),
            Plain::OutOfReach => {
                let why = if is_on_device(&self.entry) {
                    // For translators: the device is a phone, a camera or a player that is plugged in.
                    t!("Windows' previewers can't read a file on the device. Open the file to see it.")
                } else {
                    t!("Windows' previewers can't look inside an archive. Open the file to see it.")
                };
                no_preview(&self.entry, why, cx)
            }
        }
    }
}

/// The button that gets access to the folder `entry` is in, where that is the one on screen and Glint can ask for it.
fn get_access(entry: &FileEntry, cx: &App) -> Option<Button> {
    let explorer = explorer::try_explorer(cx)?.read(cx);
    let here = Location::from_path(entry.path.clone())
        .parent()
        .same(explorer.current_location());
    let closed = explorer.active_tab().and_then(explorer::Tab::no_access);
    (here && closed.is_some_and(NoAccess::can_get)).then(|| {
        Button::new("preview-get-access")
            .outline()
            .small()
            .icon(IconName::ShieldCheck)
            .label(t!("Get access"))
            .on_click(|_, _, cx| {
                explorer::explorer(cx).update(cx, |explorer, cx| explorer.get_access(None, cx).detach());
            })
    })
}

/// An item's tint: Tailwind's amber, in the shade for the theme.
fn amber(cx: &App) -> Hsla {
    let shade = if theme::tokens(cx).dark {
        theme::Tailwind::Amber500
    } else {
        theme::Tailwind::Amber600
    };
    shade.hsla()
}

/// `1 item`, `3 items`, in the interface's language.
#[must_use]
pub fn items(n: usize) -> String {
    glint_model::format::plural(n, "item")
}

/// How wide the picture of a folder is on its card, and how wide where the card would be cut otherwise.
const FOLDER: Rems = rems(9.);
const SMALL_FOLDER: Rems = rems(5.);
/// From how high a room on a folder's card has a list of what is in it, and from how high a room where the card's words
/// are under its picture.
const WITH_LIST: Rems = rems(18.);
const WITH_LIST_UNDER: Rems = rems(24.);
/// From how wide a room on a folder's card has its words beside its picture over the list.
const BESIDE: Rems = rems(15.);
/// How wide the page of an archive is, whose sign is to be about as big as the folder.
const PAGE: Rems = rems(6.);

/// How high the room of a folder's card is, and in how high a room the last one was cut with its large picture, or nothing.
/// Both are kept for the cards after it: where their picture is to be small, it is from the first.
#[derive(Clone, Default)]
struct Fit {
    room: Rc<Cell<f32>>,
    last: Rc<Cell<f32>>,
    too_low: Rc<Cell<f32>>,
}

impl Global for Fit {}

impl Fit {
    /// For a new card, in the room the last one had.
    fn new(cx: &mut App) -> Self {
        let kept = cx.default_global::<Self>().clone();
        Self {
            room: Rc::new(Cell::new(kept.last.get())),
            ..kept
        }
    }

    /// Whether the room is too low for the large picture.
    fn is_low(&self) -> bool {
        self.too_low.get() > 0. && self.room.get() <= self.too_low.get()
    }

    /// A layer over the card's room, which notes how high it is for the view `id`.
    fn room(&self, id: EntityId) -> impl IntoElement + use<> {
        let fit = self.clone();
        let note = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            let was_low = fit.is_low();
            fit.room.set(bounds.size.height.into());
            fit.last.set(fit.room.get());
            if fit.is_low() != was_low {
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        };
        canvas(note, |_, (), _, _| {}).absolute().inset_0()
    }

    /// A layer over all the card says, which notes when that is higher than the room.
    fn card(&self, id: EntityId) -> impl IntoElement + use<> {
        let fit = self.clone();
        let note = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
            let room = fit.room.get();
            if !fit.is_low() && f32::from(bounds.size.height) > room + 0.5 {
                fit.too_low.set(room);
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        };
        canvas(note, |_, (), _, _| {}).absolute().inset_0()
    }
}

/// A folder: its picture, what is directly inside it, and how big it is once measured.
pub struct FolderCard {
    entry: FileEntry,
    picture: Entity<FolderPicture>,
    fit: Fit,
    counts: Option<Result<Counts, Trouble>>,
    counting: Keep<Task<()>>,
    is_counting: bool,
    /// The measured size that was known when it was last counted.
    counted_at: Option<u64>,
    /// The list of what is in it, from the same read ahead that opens the folder. None for a folder that can't be opened
    /// from here, and in the Columns view, which lists it beside the card.
    inside: Option<Entity<Inside>>,
    /// Folder sizes arriving (the explorer measures them) redraw the card, and what was read ahead is listed.
    _sizes: Option<Subscription>,
}

impl FolderCard {
    pub fn new(entry: FileEntry, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::try_explorer(cx);
        let sizes = explorer.as_ref().map(|explorer| {
            cx.subscribe(explorer, |this: &mut Self, _, event: &ExplorerEvent, cx| {
                if matches!(
                    event,
                    ExplorerEvent::PrefetchReady
                        | ExplorerEvent::SizesChanged { .. }
                        | ExplorerEvent::TabChanged(_)
                        | ExplorerEvent::ListingChanged { .. }
                ) {
                    this.look_inside(cx);
                    this.count_if_other(cx);
                    cx.notify();
                }
            })
        });
        let on_disk =
            matches!(Location::from_path(&entry.path), Location::Disk(_)) && entry.attrs & attr::RECYCLED == 0;
        let inside = explorer.filter(|explorer| {
            let tab = explorer.read(cx).active_tab();
            on_disk && tab.is_none_or(|tab| tab.view != ViewMode::Columns)
        });
        let inside = inside.map(|explorer| {
            explorer.update(cx, |explorer, cx| explorer.prefetch_folder(&entry.path, cx));
            cx.new(|cx| Inside::new(entry.path.clone(), cx))
        });
        let mut card = FolderCard {
            picture: cx.new(|cx| FolderPicture::new(entry.clone(), FOLDER, cx)),
            fit: Fit::new(cx),
            entry,
            counts: None,
            counting: Keep::default(),
            is_counting: false,
            counted_at: None,
            inside,
            _sizes: sizes,
        };
        card.count(cx);
        card.look_inside(cx);
        card
    }

    /// Lists what the folder held when it was last read ahead. One that couldn't be read has no list.
    fn look_inside(&mut self, cx: &mut Context<Self>) {
        let (Some(inside), Some(explorer)) = (self.inside.clone(), explorer::try_explorer(cx)) else {
            return;
        };
        let (place, explorer) = (Location::from_path(&self.entry.path), explorer.read(cx));
        let peeks = explorer.peeks();
        let read = peeks.into_iter().find(|(folder, _)| folder.same(&place));
        if let Some(items) = read.map(|(_, listed)| listed.entries.clone()) {
            inside.update(cx, |inside, cx| inside.list(&items, cx));
        } else if !explorer.is_peeking(&place) && !inside.read(cx).is_read() {
            self.inside = None;
        }
    }

    /// The list of what is in the folder.
    #[cfg(test)]
    pub(super) fn list(&self) -> Option<Entity<Inside>> {
        self.inside.clone()
    }

    /// Whether the list has nothing more to wait for: it is there, or there won't be one.
    fn is_listed(&self, cx: &App) -> bool {
        self.inside.as_ref().is_none_or(|inside| inside.read(cx).is_read())
    }

    /// What was counted, when there is no folder in the folder: what its files take is all of its size then.
    fn files_alone(&self) -> Option<&Counts> {
        let counts = self.counts.as_ref()?.as_ref().ok()?;
        (counts.folders == 0).then_some(counts)
    }

    /// Counts what is directly inside the folder. What it counted before stays on the card until it is done.
    fn count(&mut self, cx: &mut Context<Self>) {
        let running = (sources(cx).counts)(&self.entry.path);
        self.counts.take_if(|counts| counts.is_err());
        (self.is_counting, self.counted_at) = (true, self.size(cx).0);
        self.counting.hold(cx.spawn(async move |this, cx| {
            let counts = running.await;
            this.update(cx, |this, cx| {
                this.counts = Some(counts.map_err(|error| Trouble::from(&error)));
                this.is_counting = false;
                this.count_if_other(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Counts again when the folder was measured to be another size than its files were counted to: it holds something
    /// else by now. Once for each size, as the two may never agree.
    fn count_if_other(&mut self, cx: &mut Context<Self>) {
        let size = self.size(cx).0;
        let counted = self.files_alone().map(|counts| counts.bytes);
        if self.is_counting || counted.is_none() || size.is_none() {
            return;
        }
        if size == counted {
            // They agree: the size it had before is another one again.
            self.counted_at = size;
        } else if size != self.counted_at {
            self.count(cx);
        }
    }

    /// The folder's size when it has been measured here (the explorer's folder sizes), else a Recycle Bin item's own,
    /// as Windows noted it; and whether "Calculate folder sizes" is offered (the folder is in the one on screen, and
    /// neither a share, as a server's list of them isn't measured, nor on a phone) and is running now.
    fn size(&self, cx: &App) -> (Option<u64>, bool, bool) {
        let recycled = self.entry.attrs & attr::RECYCLED != 0;
        let Some(explorer) = explorer::try_explorer(cx) else {
            return (recycled.then_some(self.entry.size), false, false);
        };
        let explorer = explorer.read(cx);
        let parent = Location::from_path(self.entry.path.clone()).parent();
        let measured = explorer.folder_size(&parent, &self.entry.name);
        (
            measured.or_else(|| recycled.then_some(self.entry.size)),
            parent.same(explorer.current_location()) && parent.keeper().is_none() && !parent.is_on_device(),
            explorer.is_sizing(),
        )
    }
}

impl Previewer for FolderCard {
    fn is_ready(&self, cx: &App) -> bool {
        self.counts.is_some() && self.is_listed(cx)
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let inside = self.inside.as_ref();
        inside.is_some_and(|inside| inside.update(cx, |inside, cx| inside.page(page, cx)))
    }
}

impl Render for FolderCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built for the room it gets in this frame.
        let card = cx.entity();
        fitted(move |room, window, cx| {
            let rem = window.rem_size();
            let beside = room.size.width >= BESIDE.to_pixels(rem);
            let least = if beside { WITH_LIST } else { WITH_LIST_UNDER };
            let with_list = room.size.height >= least.to_pixels(rem);
            card.update(cx, |card, cx| card.drawn(with_list, beside, cx))
        })
        .size_full()
    }
}

impl FolderCard {
    /// The card: in the middle, or, where there is room `with_list` and something to list, at the top of that, its words
    /// `beside` the picture or under it.
    fn drawn(&mut self, with_list: bool, beside: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = cx.entity_id();
        // Until it is known that there is nothing to list, the card is where it is with a list: most folders hold
        // something, and there nothing moves when the names are in.
        let empty = match &self.counts {
            None => false,
            Some(Ok(counts)) => counts.folders + counts.files == 0,
            Some(Err(_)) => true,
        };
        let inside = self
            .inside
            .clone()
            .filter(|inside| with_list && !empty && !inside.read(cx).is_empty());
        let small = inside.is_some() || self.fit.is_low();
        let across = if small { SMALL_FOLDER } else { FOLDER };
        self.picture.update(cx, |picture, _| picture.resize(across));
        let Some(inside) = inside else {
            let card = middle("preview-folder", Role::Group, self.entry.name.clone(), cx)
                .child(self.fit.card(id))
                .child(self.picture.clone())
                .children(self.said(cx));
            let card = div().relative().size_full().child(self.fit.room(id)).child(card);
            return card.into_any_element();
        };
        let t = theme::tokens(cx).clone();
        let words = col().min_w_0().gap(space(2.)).children(self.said(cx));
        let head = if beside {
            row_start()
                .child(self.picture.clone())
                .child(words.flex_1().items_start())
        } else {
            col()
                .items_center()
                .text_center()
                .child(self.picture.clone())
                .child(words.max_w_full().items_center())
        };
        let head = head
            .flex_none()
            .gap(space(4.))
            .p(space(4.))
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground);
        col()
            .id("preview-folder")
            .role(Role::Group)
            .aria_label(self.entry.name.clone())
            .test_support()
            .size_full()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(t.border)
                    .child(inside),
            )
            .into_any_element()
    }

    /// What the card says of the folder: its counts, or why there are none, and its size, or the button that measures it.
    fn said(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        // A folder in the Recycle Bin comes with its size, as Windows noted it.
        let (mut size, can_calculate, sizing) = self.size(cx);
        let alone = self.files_alone();
        if let Some(counts) = alone {
            size = (counts.files > 0).then_some(counts.bytes);
        }
        // Not until that is known.
        let can_calculate = can_calculate && alone.is_none() && self.counts.is_some();
        let mut said = Vec::new();
        match &self.counts {
            None => {}
            Some(Err(trouble)) => {
                let again = cx.listener(|this: &mut Self, _: &ClickEvent, _: &mut Window, cx| this.count(cx));
                said.push(Told::new(trouble).or_again(again).into_any_element());
            }
            Some(Ok(counts)) => {
                let what = if counts.folders + counts.files == 0 {
                    t!("Empty").to_string()
                } else {
                    let mut parts = Vec::new();
                    if counts.folders > 0 {
                        parts.push(glint_model::format::plural(counts.folders, "folder"));
                    }
                    if counts.files > 0 {
                        parts.push(glint_model::format::plural(counts.files, "file"));
                    }
                    crate::i18n::list(&parts)
                };
                let counted = col()
                    .gap(space(0.5))
                    .child(
                        div()
                            .text_color(t.foreground)
                            .font_weight(FontWeight::MEDIUM)
                            .child(line("preview-folder-counts", what)),
                    )
                    .when(counts.files > 0 && counts.folders > 0, |c| {
                        c.child(div().text_size(theme::size::XS).child(line(
                            "preview-folder-bytes",
                            t!("{size} in files directly inside", size = format_size(counts.bytes)),
                        )))
                    });
                said.push(counted.into_any_element());
            }
        }
        if let Some(size) = size {
            let total = line("preview-folder-total", t!("{size} in total", size = format_size(size)));
            let total = div()
                .text_color(t.foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .child(total);
            said.push(total.into_any_element());
        } else if can_calculate {
            // Sized by the index or pdu, for every folder here at once; while it runs the button waits.
            said.push(
                Button::new("preview-folder-sizes")
                    .outline()
                    .small()
                    .icon(if sizing {
                        IconName::LoaderCircle
                    } else {
                        IconName::HardDrive
                    })
                    // As the toolbar says it: the whole of it is wider than a narrow preview.
                    .label(t!("Folder sizes"))
                    .accessibility_label(t!("Calculate folder sizes"))
                    .tooltip(t!("Calculate folder sizes"))
                    .disabled(sizing)
                    .on_click(|_, _, cx| {
                        explorer::explorer(cx).update(cx, Explorer::calc_sizes);
                    })
                    .into_any_element(),
            );
        }
        said
    }
}

/// An archive: what's in it, from its list of entries.
pub struct ArchiveCard {
    entry: FileEntry,
    facts: Option<Result<ArchiveFacts, Trouble>>,
    reading: Keep<Task<()>>,
}

impl ArchiveCard {
    pub fn new(entry: FileEntry, cx: &mut Context<Self>) -> Self {
        let mut card = ArchiveCard {
            entry,
            facts: None,
            reading: Keep::default(),
        };
        card.read(cx);
        card
    }

    /// Reads the archive's list of entries.
    fn read(&mut self, cx: &mut Context<Self>) {
        let running = (sources(cx).archive)(&self.entry.path);
        self.facts = None;
        self.reading.hold(cx.spawn(async move |this, cx| {
            let facts = running.await;
            this.update(cx, |this, cx| {
                this.facts = Some(facts.map_err(|error| Trouble::from(&error)));
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Previewer for ArchiveCard {
    fn is_ready(&self, _: &App) -> bool {
        self.facts.is_some()
    }
}

impl Render for ArchiveCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let archive = Location::from_path(self.entry.path.clone());
        let open = Button::new("preview-archive-open")
            .outline()
            .small()
            .icon(IconName::FolderOpen)
            .label(t!("Open like a folder"))
            .accessibility_label(t!("Open like a folder"))
            .on_click(move |_, _, cx| {
                let archive = archive.clone();
                explorer::explorer(cx).update(cx, |explorer, cx| explorer.navigate(archive, NavOptions::default(), cx));
            });
        let across = PAGE.to_pixels(window.rem_size()).round();
        let page = picture_of(&self.entry, across, cx);
        let card = middle("preview-archive", Role::Group, self.entry.name.clone(), cx).child(page);
        match &self.facts {
            None => card.child(open),
            Some(Err(trouble)) => card.child(
                Told::new(trouble)
                    .or_again(cx.listener(|this, _, _, cx| this.read(cx)))
                    .child(open),
            ),
            Some(Ok(facts)) => card.child(held(facts, theme::tokens(cx))).child(open),
        }
    }
}

/// What an archive holds, in a few lines.
fn held(facts: &ArchiveFacts, t: &theme::Tokens) -> Div {
    let packed = line(
        "preview-archive-packed",
        t!(
            "{size} as a {format} file",
            size = format_size(facts.packed),
            format = facts.format.clone()
        ),
    );
    let (Some(entries), Some(unpacked)) = (facts.entries, facts.unpacked) else {
        // A big compressed tar keeps no list of what's in it: it's read when opened, not on selection.
        return col()
            .max_w(rems(24.))
            .child(packed)
            .child(div().text_size(theme::size::XS).child(line(
                "preview-archive-note",
                t!("Opening it reads it from start to end once, to list what's in it."),
            )));
    };
    col()
        .child(line("preview-archive-entries", items(entries)))
        .child(
            div()
                .text_color(t.foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .child(line(
                    "preview-archive-unpacked",
                    t!("{size} when extracted", size = format_size(unpacked)),
                )),
        )
        .child(div().text_size(theme::size::XS).child(packed))
}

/// A line of a card, named for the accessibility tree.
fn line(id: &'static str, text: impl Into<SharedString>) -> impl IntoElement {
    let text: SharedString = text.into();
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .child(text)
}

/// A file in an archive that can't be read: password-protected, or why not as the archive says (a method, a volume or
/// cabinet that isn't there…), asked of the backend, which knows.
pub struct LockedCard {
    entry: FileEntry,
    lock: Lock,
    waiting: Entity<Waiting>,
    asking: Keep<Task<()>>,
}

/// What keeps a file in an archive from being read.
enum Lock {
    /// Being asked.
    Unknown,
    /// The archive's password, which the form takes.
    Password(Entity<PasswordForm>),
    /// Something else.
    Other(Trouble),
}

impl LockedCard {
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut card = LockedCard {
            entry: entry.clone(),
            lock: Lock::Unknown,
            waiting: cx.new(|cx| Waiting::new(entry, None, cx)),
            asking: Keep::default(),
        };
        if entry.attrs & attr::ENCRYPTED != 0 {
            card.lock = Lock::Password(cx.new(|cx| PasswordForm::new(entry.path.clone(), window, cx)));
        } else {
            card.ask(cx);
        }
        card
    }

    /// Asks why the file can't be read.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let running = (sources(cx).why_locked)(&self.entry.path);
        self.lock = Lock::Unknown;
        self.asking.hold(cx.spawn(async move |this, cx| {
            let why = running.await;
            this.update(cx, |this, cx| {
                this.lock = Lock::Other(why.as_ref().map_or_else(
                    || Trouble::new(t!("Glint can't read this file from the archive.")),
                    Trouble::from,
                ));
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Previewer for LockedCard {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.lock, Lock::Unknown)
    }
}

impl Render for LockedCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.lock {
            Lock::Unknown => self.waiting.clone().into_any_element(),
            Lock::Password(form) => {
                password_card(t!("This file is password-protected."), form.clone(), cx).into_any_element()
            }
            Lock::Other(trouble) => middle("preview-locked", Role::Group, self.entry.name.clone(), cx)
                .child(icon(IconName::FileLock).size(px(56.)).flex_none().text_color(amber(cx)))
                .child(Told::new(trouble).or_again(cx.listener(|this, _, _, cx| this.ask(cx))))
                .into_any_element(),
        }
    }
}

/// A file that a password opens: the `line` that says so, over the `form` that takes the password.
pub fn password_card(line: SharedString, form: impl IntoElement, cx: &App) -> Middle {
    icon_and_text("preview-locked", IconName::FileLock, amber(cx), line, cx)
        .child(div().w_full().flex().justify_center().child(form))
}
