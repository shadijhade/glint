//! Glint's own Properties: a window that says what a file, a folder or several of them are, and has boxes for what can be
//! changed about them. Windows' own window is a button away, for what only that has: permissions to change, a program's
//! compatibility, and what other programs add to it.
//!
//! The window opens with what is quick to ask for ([`Basics`]). Each thing that takes longer (what a folder holds, what
//! Windows tells of the kind of file, who signed a program) is asked for on its own and shown once it is there.

mod rows;
#[cfg(test)]
mod tests;
mod window;

pub use window::{is_one, show};

use crate::clipboard::CopyButton;
use crate::components::disk_usage::colors::MapColors;
use crate::components::file_grid::thumbnail::Face;
use crate::components::menus::kinds::takes_marks;
use crate::components::menus::{self, MenuEvent};
use crate::components::operations::{first_row, frame_button, program_icon};
use crate::components::preview::details::{DetailsCard, Reading, has_details};
use crate::components::preview::marks::{MARKS_FOR, MarksBlock};
use crate::components::preview::shell::{Unblocked, unblocks};
use crate::components::preview::sources::{Media, sources};
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, one_line, page_scroll, rtl_line};
use crate::platform::launch::bring_to_front;
use crate::platform::pickers;
use crate::theme::{self, Region};
use crate::{core_bridge, dialogs, i18n, t};
use glint_core::aware::file;
use glint_core::host::async_runtime::spawn_blocking;
use glint_core::properties::{self, Contents, Item};
use glint_core::shell::Error;
use glint_core::thumbs::folder_icon::{self, Place};
use glint_model::aware::{Kind, Origin, Signer, want_for};
use glint_model::entries::{attr, is_online_only};
use glint_model::file_types::type_label;
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::paths::{into_text, parent_path};
use glint_win::security::{Rights, rights};
use glint_win::shell::DetailGroup;
use gpui_kit::{Div, FocusHandle, KeyDownEvent, Subscription, Task, WindowControlArea};
use rows::Section;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How wide the labels' column is, in [`space`]'s units. Windows' own labels are as long as "Contributing artists".
const LABELS: f32 = 32.;
/// How wide the item's picture is.
const PICTURE: f32 = 10.;

/// What is quick to ask for, and there when the window opens. Of several items it is only what they are.
#[derive(Clone, Debug, Default)]
pub struct Basics {
    items: Arc<[Item]>,
    /// Whether all of them are of one type, and in one folder. The window is drawn often, and they can be very many.
    is_one_type: bool,
    is_one_folder: bool,
    /// What they hold, when they are files alone. What is in a folder takes longer to add up.
    held: Option<Contents>,
    /// The name of the app that opens it.
    opens_with: Option<String>,
    /// Where a symbolic link leads.
    target: Option<String>,
    /// Where it was downloaded from.
    origin: Option<Origin>,
    /// What is kept beside its contents, each with its size.
    streams: Vec<(String, u64)>,
}

impl Basics {
    /// Those of `items` that need no disk.
    fn new(items: Vec<Item>) -> Self {
        let are_files = items.iter().all(|item| !item.entry.dir);
        let held = are_files.then(|| properties::contents(&items, &AtomicBool::new(false), |_| {}));
        Self {
            is_one_type: is_same(&items, |item| type_label(&item.entry)),
            is_one_folder: is_same(&items, |item| parent_path(&into_text(&item.entry.path))),
            held: held.flatten(),
            items: items.into(),
            ..Self::default()
        }
    }

    /// Those of what is at `paths`. Waits for the disk, and for a server that doesn't answer for most of a minute.
    ///
    /// # Errors
    ///
    /// Those of [`properties::look`].
    pub fn of(paths: Vec<PathBuf>) -> Result<Self, Error> {
        let mut basics = Self::new(properties::look(paths)?);
        if let Some(Item { entry, .. }) = basics.only().cloned()
            && !is_online_only(&entry)
        {
            let path = &entry.path;
            basics.opens_with = (!entry.dir).then(|| file::opens_with(path)).flatten();
            basics.target = want_for(&entry).has(Kind::Target).then(|| file::target(path)).flatten();
            basics.origin = file::origin(path);
            basics.streams = properties::streams(path);
        }
        Ok(basics)
    }

    fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|item| item.entry.path.clone()).collect()
    }

    /// The only item.
    fn only(&self) -> Option<&Item> {
        match &*self.items {
            [only] => Some(only),
            _ => None,
        }
    }

    fn has_folder(&self) -> bool {
        self.items.iter().any(|item| item.entry.dir)
    }
}

/// Whether `of` says the same of all the items.
fn is_same<T: PartialEq>(items: &[Item], of: impl Fn(&Item) -> T) -> bool {
    let mut all = items.iter().map(of);
    let first = all.next();
    all.all(|other| first.as_ref() == Some(&other))
}

/// The paths by which the marks of `items` are kept, when the window has a block for them, as the preview does.
fn marked(items: &[Item]) -> Option<Vec<String>> {
    let has_block = items.len() <= MARKS_FOR && items.iter().all(|item| takes_marks(&item.entry));
    has_block.then(|| items.iter().map(|item| into_text(&item.entry.path)).collect())
}

/// What is known of the items by now.
#[derive(Default)]
struct Known {
    basics: Basics,
    /// What they hold, and whether that is all of it or only what was counted so far.
    contents: Option<(Contents, bool)>,
    /// What Windows tells of its kind of file.
    details: Vec<DetailGroup>,
    /// What Glint reads of a photo, a video or a song by itself.
    media: Option<Media>,
    signer: Option<Signer>,
    rights: Option<Rights>,
    /// A folder that can be given an icon.
    folder: Option<folder_icon::Folder>,
}

/// What is in the window.
pub struct Properties {
    known: Known,
    /// The label, the tags and the comment. None where there can't be any.
    marks: Option<Entity<MarksBlock>>,
    /// What is still being asked for. All of it is dropped when everything is asked for again.
    asked: Vec<Task<()>>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _unblocked: Subscription,
}

impl Properties {
    fn new(known: Known, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let marks = marked(&known.basics.items);
        let marks = marks.map(|paths| cx.new(|cx| MarksBlock::new(paths, "properties", window, cx)));
        dialogs::refresh_on_f5(window, cx, |this, window, cx| {
            if let Some(marks) = &this.marks {
                marks.update(cx, |marks, cx| marks.renew(window, cx));
            }
            this.look_again(true, window, cx);
        });
        let unblocks = unblocks(cx);
        let unblocked = cx.subscribe_in(&unblocks, window, |this, _, _: &Unblocked, window, cx| {
            this.look_again(false, window, cx);
        });
        let mut properties = Self {
            known,
            marks,
            asked: Vec::new(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _unblocked: unblocked,
        };
        properties.ask(cx);
        properties
    }

    /// Looks at the items once more, and with `all` asks for what takes longer as well.
    fn look_again(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.known.basics.paths();
        let looked = core_bridge::call(async move { spawn_blocking(|| Basics::of(paths)).await? });
        self.asked.push(cx.spawn_in(window, async move |this, cx| {
            let looked = looked.await;
            this.update_in(cx, |this, window, cx| match looked {
                Ok(basics) => this.take(basics, all, cx),
                Err(reason) => {
                    let failed = Notification::error(reason.to_string()).title(t!("Couldn't show the properties"));
                    window.push_notification(failed, cx);
                }
            })
            .ok();
        }));
    }

    /// Has `basics` in the place of the last ones, and with `all` asks for what takes longer as well.
    fn take(&mut self, basics: Basics, all: bool, cx: &mut Context<Self>) {
        self.known.basics = basics;
        if all {
            self.ask(cx);
        }
        cx.notify();
    }

    /// Asks for what takes longer. What was known of it stays until the answer is there.
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.asked.clear();
        self.count(cx);
        let Some(Item { entry, .. }) = self.known.basics.only().cloned() else {
            return;
        };
        let path = entry.path.clone();
        self.ask_for(move || rights(&path).ok(), |known, rights| known.rights = rights, cx);
        if entry.dir {
            let path = entry.path.clone();
            self.ask_for(
                move || folder_icon::of(&path),
                |known, folder| known.folder = folder,
                cx,
            );
        }
        // To read a file that is only online would download it.
        if entry.dir || is_online_only(&entry) {
            return;
        }
        let path = entry.path.clone();
        self.ask_for(
            move || properties::details(path),
            |known, details| known.details = details,
            cx,
        );
        if want_for(&entry).has(Kind::Signer) {
            let path = entry.path.clone();
            self.ask_for(move || file::signer(&path), |known, signer| known.signer = signer, cx);
        }
        if has_details(&entry) {
            let media = (sources(cx).media)(&entry.path);
            self.asked.push(cx.spawn(async move |this, cx| {
                let media = media.await;
                this.update(cx, |this, cx| {
                    this.known.media = media;
                    cx.notify();
                })
                .ok();
            }));
        }
    }

    /// Has `find` run on another thread, and `take` put what it found among what is known.
    fn ask_for<T: Send + 'static>(
        &mut self,
        find: impl FnOnce() -> T + Send + 'static,
        take: fn(&mut Known, T),
        cx: &mut Context<Self>,
    ) {
        let found = spawn_blocking(find);
        self.asked.push(cx.spawn(async move |this, cx| {
            let Ok(found) = found.await else { return };
            this.update(cx, |this, cx| {
                take(&mut this.known, found);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Adds up what the items hold. Of files alone that is known already, and of folders it takes a while.
    fn count(&mut self, cx: &mut Context<Self>) {
        if let Some(held) = &self.known.basics.held {
            self.known.contents = Some((held.clone(), true));
            return;
        }
        let items = Arc::clone(&self.known.basics.items);
        let (tell, told) = async_channel::unbounded();
        spawn_blocking(move || {
            let stop = AtomicBool::new(false);
            let all = properties::contents(&items, &stop, |so_far| {
                // Nobody listens any more once the window was closed.
                stop.store(tell.try_send((so_far, false)).is_err(), Ordering::Relaxed);
            });
            all.map(|all| tell.try_send((all, true)));
        });
        self.asked.push(cx.spawn(async move |this, cx| {
            while let Ok(found) = told.recv().await {
                this.update(cx, |this, cx| {
                    this.known.contents = Some(found);
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    /// Gives the items that a box for the attribute `bit` is about that attribute, or takes it from them.
    fn set(&mut self, bit: u32, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let paths = Vec::from_iter(self.changeable(bit).map(|item| item.entry.path.clone()));
        let set = spawn_blocking(move || properties::set_attribute(&paths, bit, on));
        cx.spawn_in(window, async move |this, cx| {
            let set = set.await;
            this.update_in(cx, |this, window, cx| {
                if let Ok(Err(reason)) = set {
                    // For translators: the title of a notice, when a file couldn't be made read-only or hidden.
                    let failed = Notification::error(reason).title(t!("Couldn't change the attributes"));
                    window.push_notification(failed, cx);
                }
                this.look_again(false, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Has the person choose an icon for the folder, in Windows' own window for it.
    fn choose_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.known.folder.as_ref().and_then(|folder| folder.icon.clone());
        let now = now
            .zip(self.known.basics.only())
            .map(|(icon, Item { entry, .. })| Place {
                // One in the folder is named from there.
                file: entry.path.join(icon.file),
                index: icon.index,
            });
        // Where File Explorer's window begins too, with its folder marked.
        let first = || Place {
            file: r"%SystemRoot%\System32\shell32.dll".into(),
            index: 3,
        };
        let chosen = pickers::icon(core_bridge::hwnd_of(window), now.unwrap_or_else(first));
        cx.spawn_in(window, async move |this, cx| {
            if let Some(icon) = pickers::chosen(chosen, cx).await {
                this.update_in(cx, |this, window, cx| this.give_icon(Some(icon), window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Gives the folder this icon, or with `None` the plain look. Ctrl+Z in the main window takes it back.
    fn give_icon(&mut self, icon: Option<Place>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.known.basics.only().map(|item| item.entry.path.clone()) else {
            return;
        };
        let given = spawn_blocking(move || (folder_icon::give(&folder, icon.as_ref()), folder_icon::of(&folder)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok((given, now)) = given.await else { return };
            this.update_in(cx, |this, window, cx| {
                match given {
                    Ok(change) => {
                        if let Some((change, explorer)) = change.zip(try_explorer(cx)) {
                            explorer.update(cx, |explorer, cx| explorer.remember_icon(change, cx));
                        }
                    }
                    Err(reason) => {
                        // For translators: the title of a notice, when a folder couldn't be given another icon.
                        let failed = Notification::error(reason.to_string()).title(t!("Couldn't change the icon"));
                        window.push_notification(failed, cx);
                    }
                }
                this.known.folder = now;
                this.look_again(false, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The items that a box for the attribute `bit` is about. Of a folder, being read-only says something else.
    fn changeable(&self, bit: u32) -> impl Iterator<Item = &Item> {
        let items = self.known.basics.items.iter();
        items.filter(move |item| bit != attr::READONLY || !item.entry.dir)
    }

    /// A box for the attribute `bit`, which is `called` so.
    fn attribute(&self, id: &'static str, called: SharedString, bit: u32, cx: &mut Context<Self>) -> Option<Checkbox> {
        let (all, with) = self.changeable(bit).fold((0, 0), |(all, with), item| {
            (all + 1, with + usize::from(item.entry.attrs & bit != 0))
        });
        let label = if with == 0 || with == all {
            called
        } else {
            // For translators: a box that some of the selected files have checked, as "Hidden (2 of 5)".
            t!("{box} ({n} of {all})", box = called, n = with, all = all)
        };
        (all > 0).then(|| {
            Checkbox::new(id)
                .small()
                .text_size(theme::size::XS)
                // The box is before its words.
                .when(i18n::is_rtl(), Styled::flex_row_reverse)
                .label(label)
                .checked(with == all)
                .on_click(cx.listener(move |this, on: &bool, window, cx| this.set(bit, *on, window, cx)))
        })
    }

    /// The row that the window is moved by.
    fn title_row(cx: &App) -> impl IntoElement + use<> {
        Region::Window.within(|| {
            let t = theme::tokens(cx);
            first_row("properties-title", t)
                .test_support()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    row_start()
                        .flex_1()
                        .min_w_0()
                        .ps(3.)
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::MEDIUM)
                        .child(t!("Properties")),
                )
                .child(frame_button(
                    "properties-minimize",
                    IconName::Minus,
                    WindowControlArea::Min,
                    (t.accent, t.foreground),
                ))
                .child(frame_button(
                    "properties-close",
                    IconName::X,
                    WindowControlArea::Close,
                    (t.destructive, t.destructive_foreground),
                ))
        })
    }

    /// What the items are: their picture, their name and a line about them.
    fn head(&self, rem: Pixels, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let across = space(PICTURE).to_pixels(rem);
        let picture = match self.known.basics.only() {
            Some(Item { entry, .. }) => {
                let is_program = entry.ext() == "exe" && !is_online_only(entry);
                let own = is_program
                    .then(|| program_icon(Some(&entry.path), across, cx))
                    .flatten();
                own.unwrap_or_else(|| Face::of(entry, across, cx).drawn(across, false, cx))
            }
            None => div().child(icon(IconName::Files).size(across).text_color(t.primary)),
        };
        let name = SharedString::from(rows::name(&self.known));
        let line = SharedString::from(rows::line(&self.known));
        let view = cx.entity();
        let copy = CopyButton::new(
            "properties-copy-path",
            t!("Copy path"),
            t!("Couldn't copy the path"),
            move |cx| {
                let paths = view.read(cx).known.basics.paths();
                Vec::from_iter(paths.iter().map(into_text)).join("\r\n")
            },
        );
        align_row(3.)
            .id("properties-head")
            .role(Role::Group)
            .aria_label(SharedString::from(i18n::join(&[&name, &line], i18n::Separator::Comma)))
            .test_support()
            .flex_none()
            .px(space(4.))
            .py(space(3.))
            .child(div().flex_none().size(across).child(picture))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .gap(space(0.5))
                    .child(
                        div()
                            .id("properties-name")
                            .max_w_full()
                            .text_ellipsis()
                            .line_clamp(3)
                            .font_weight(FontWeight::MEDIUM)
                            .child(isolate(name.clone()))
                            // The longest names take more.
                            .tooltip(move |window, cx| tooltip(name.clone(), window, cx)),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(one_line("properties-line", rtl_line(line))),
                    ),
            )
            .child(copy.small())
    }

    /// Where a downloaded file came from, with the button that has Windows trust it.
    fn downloaded(&self) -> Option<impl IntoElement + use<>> {
        let origin = self.known.basics.origin.as_ref().filter(|origin| origin.blocked)?;
        let path = self.known.basics.only()?.entry.path.clone();
        let from = if origin.host.is_empty() {
            t!("From the internet")
        } else {
            t!("From {host}", host = origin.host)
        };
        let unblock = Button::new("properties-unblock")
            .outline()
            .xsmall()
            .label(t!("Unblock"))
            // For translators: the tooltip of "Unblock", on a file that was downloaded.
            .tooltip(t!("Windows no longer warns before it opens"))
            .on_click(move |_, _, cx| {
                let paths = Arc::from([path.clone()]);
                menus::run(MenuEvent::Unblock { paths }, cx);
            });
        Some(
            align_row(2.)
                .id("properties-downloaded")
                .role(Role::Group)
                .aria_label(from.clone())
                .test_support()
                .px(space(1.5))
                .text_size(theme::size::XS)
                .child(icon(IconName::Globe).size_4().flex_none())
                .child(div().min_w_0().truncate().child(isolate(from)))
                .child(unblock),
        )
    }

    /// The boxes that change something at once.
    fn boxes(&self, cx: &mut Context<Self>) -> Div {
        let read_only = self.attribute("properties-read-only", t!("Read-only"), attr::READONLY, cx);
        let hidden = self.attribute("properties-hidden", t!("Hidden"), attr::HIDDEN, cx);
        align_row(6.).px(space(1.5)).children(read_only).children(hidden)
    }

    /// The buttons for a folder's icon.
    fn icon_buttons(&self, cx: &mut Context<Self>) -> Option<Div> {
        let has_one = self.known.folder.as_ref()?.icon.is_some();
        let choose = Button::new("properties-change-icon")
            .outline()
            .xsmall()
            // For translators: a button that opens Windows' own window to choose a folder's icon, where File Explorer has
            // "Change Icon...".
            .label(t!("Change icon…"))
            .on_click(cx.listener(|this, _, window, cx| this.choose_icon(window, cx)));
        let remove = Button::new("properties-remove-icon")
            .outline()
            .xsmall()
            // For translators: a button that has a folder look like every other one again.
            .label(t!("Remove icon"))
            .disabled(!has_one)
            .on_click(cx.listener(|this, _, window, cx| this.give_icon(None, window, cx)));
        let sign = icon(IconName::Folder).size_4().flex_none();
        let buttons = align_row(2.).flex_wrap().px(space(1.5)).child(sign);
        Some(buttons.child(choose).child(remove))
    }

    /// Which kinds of files fill the folders: a bar, and what its colors stand for.
    fn kinds(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let (contents, _) = self
            .known
            .contents
            .as_ref()
            .filter(|_| self.known.basics.has_folder())?;
        let t = theme::tokens(cx);
        let colors = MapColors::new(t);
        let all = contents.size.max(1);
        let parts = contents.kinds.iter().map(|(kind, size)| {
            let share = glint_model::num::nearest_f32(*size) / glint_model::num::nearest_f32(all);
            div().h_full().w(relative(share)).bg(colors.band(kind))
        });
        let legend = contents.kinds.iter().map(|(kind, size)| {
            align_row(1.5)
                .child(div().flex_none().size_2().rounded_full().bg(colors.band(kind)))
                .child(i18n::translate(kind.name))
                .child(div().text_color(t.muted_foreground).child(format_size(*size)))
        });
        let said = contents.kinds.iter().map(|(kind, size)| {
            // For translators: how much of a folder one kind of file is, as "Images 2.9 KB".
            t!(
                "{kind} {size}",
                kind = i18n::translate(kind.name),
                size = format_size(*size)
            )
        });
        let said = i18n::join(&Vec::from_iter(said), i18n::Separator::Comma);
        // For translators: a heading over the kinds of files in a folder, with how much each of them is.
        let title = t!("What fills it");
        (!contents.kinds.is_empty()).then(|| {
            col()
                .id("properties-kinds")
                .role(Role::Group)
                .aria_label(label_and_value(&title, &said))
                .test_support()
                .px(space(1.5))
                .gap(space(2.))
                .child(heading(title, t))
                .child(
                    row_start()
                        .w_full()
                        .h(space(2.))
                        .rounded_full()
                        .overflow_hidden()
                        .children(parts),
                )
                .child(
                    row_start()
                        .flex_wrap()
                        .gap_x(space(4.))
                        .gap_y(space(1.))
                        .text_size(theme::size::XS)
                        .children(legend),
                )
        })
    }

    /// `section`, the `n`th of the window.
    fn section(&self, n: usize, section: Section, cx: &App) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let path = self.known.basics.items.first().map(|item| item.entry.path.clone());
        let prefix = SharedString::from(format!("properties-{n}"));
        let card = DetailsCard::new(prefix, section.rows, Reading::Nothing, move |_, _, cx| {
            // The files are in the main window.
            if let Some(path) = path.clone() {
                menus::run(MenuEvent::OpenFileLocation { path }, cx);
                core_bridge::post_to_ui(bring_to_front);
            }
        });
        let title = section.title.clone();
        col()
            // The window's name is over the first.
            .children((n > 0).then(|| heading(section.title, t).px(space(1.5))))
            .child(card.called(title, LABELS))
    }

    /// The buttons under it all.
    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let windows = Button::new("properties-windows")
            .outline()
            .small()
            // For translators: a button that opens Windows' own window with a file's properties.
            .label(t!("Windows' Properties"))
            .on_click(cx.listener(|this, _, window, cx| {
                menus::show_windows_properties(this.known.basics.paths(), window, cx);
            }));
        let only = self.known.basics.only().filter(|item| !is_online_only(&item.entry));
        let more = only.map(|Item { entry, .. }| {
            let path = into_text(&entry.path);
            if entry.dir {
                let folder = Location::from_path(&entry.path);
                Button::new("properties-disk-usage")
                    .label(t!("Disk usage"))
                    .on_click(move |_, _, cx| {
                        let folder = folder.clone();
                        menus::run(MenuEvent::DiskUsage { folder }, cx);
                        core_bridge::post_to_ui(bring_to_front);
                    })
            } else {
                Button::new("properties-checksums")
                    .label(t!("Checksums"))
                    .on_click(move |_, window, cx| dialogs::xray::open(window, cx, path.clone()))
            }
        });
        align_row(2.)
            .flex_none()
            .px(space(4.))
            .py(space(3.))
            .border_t_1()
            .border_color(t.border)
            .child(windows)
            .children(more.map(|button| button.outline().small()))
            .child(div().flex_1())
            .child(
                Button::new("properties-done")
                    .primary()
                    .small()
                    .label(t!("Close"))
                    .on_click(|_, window, _| window.remove_window()),
            )
    }
}

/// What stands over a part of the window.
fn heading(title: SharedString, t: &theme::Tokens) -> Div {
    div()
        .text_size(theme::size::XS)
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_foreground)
        .child(title)
}

impl Render for Properties {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let known = &self.known;
        let general = Section {
            title: t!("Details"),
            rows: rows::general(known),
        };
        let more = rows::details(known)
            .into_iter()
            .chain(rows::permissions(known))
            .chain(rows::streams(known));
        let more = more
            .enumerate()
            .map(|(n, section)| self.section(n + 1, section, cx).into_any_element())
            .collect::<Vec<_>>();
        let body = col()
            .id("properties-body")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap(space(4.))
            .px(space(4.))
            .pb(space(4.))
            .child(self.section(0, general, cx))
            .children(self.kinds(cx))
            .child(self.boxes(cx))
            .children(self.icon_buttons(cx))
            .children(self.downloaded())
            .children(self.marks.clone())
            .children(more);
        col()
            .id("properties")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .text_start()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && !key.modifiers.modified() {
                    window.remove_window();
                } else if Page::of(key).is_some_and(|page| page_scroll(&this.scroll, page)) {
                    cx.notify();
                }
            }))
            .child(Self::title_row(cx))
            .child(self.head(window.rem_size(), cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(follows_keyboard(&self.scroll, cx.entity_id(), body))
                    .vertical_scrollbar(&self.scroll),
            )
            .child(self.buttons(cx))
    }
}
