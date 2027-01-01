//! What the frame asks of any previewer: whether it is ready, whether Windows draws it, to scroll a page and to zoom,
//! what there is to copy in it and to save of it, and to look for words.
//!
//! [`choose`](super::choose::choose) names the previewer an item gets, and [`AnyPreviewer::new`] builds it.

use super::archive::ArchiveCard;
use super::cards::{FolderCard, LockedCard, Plain, PlainCard};
use super::choose::Body;
use super::data::DataTree;
use super::delimited::DelimitedPreview;
use super::find::{FindCommand, FindStatus, Searched};
use super::frame::Place;
use super::hex::HexPreview;
use super::pdf::PdfView;
use super::picture::PictureView;
use super::player::PlayerView;
use super::plugin::PluginPreview;
use super::probe::{As, TextProbe};
use super::sheet::SheetPreview;
use super::shell::ShellHost;
use super::toolbar::ZoomCommand;
use crate::clipboard::{self, NotCopied};
use crate::kit::prelude::*;
use crate::t;
use glint_model::entries::FileEntry;
use gpui_kit::Size;
use std::rc::Rc;

/// What can be copied out of a previewer, as the item's menu offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copyable {
    /// The text selected in it: none, when it is text with nothing selected yet.
    Text(SharedString),
    /// Text selected in it that is made first: it is on several pages, in many cells, or the words in a picture.
    Unread,
    /// The value chosen in a tree, which is made text first too. Only one can be chosen.
    Value,
    /// The color under the pointer, as it is written in code.
    Color(SharedString),
}

/// Puts `text`, which was selected, on the clipboard. The selection shows what that is, so only a failure is said.
pub(super) fn copy_text(text: &SharedString, window: &mut Window, cx: &mut App) {
    if clipboard::copy_text(cx, text.to_string()).is_err() {
        window.push_notification(clipboard::not_copied(t!("Couldn't copy the text")), cx);
    }
}

/// Sends the keyboard to `input`, with what is in it selected to be typed over.
pub(super) fn type_over(input: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    input.update(cx, |input, cx| {
        input.focus(window, cx);
        input.select_all(window, cx);
    });
}

/// Puts the color `hex` on the clipboard, and says in a notice whether it got there.
pub(super) fn copy_color(hex: &SharedString, window: &mut Window, cx: &mut App) {
    let notice = match clipboard::copy_text(cx, hex.to_string()) {
        Ok(()) => Notification::success(t!("Copied {hex}", hex = hex.clone())),
        Err(NotCopied) => clipboard::not_copied(t!("Couldn't copy {hex}", hex = hex.clone())),
    };
    window.push_notification(notice, cx);
}

/// A picture or a video in the space that a previewer has for it: Quick Look's box has its shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framed {
    /// How large it is by itself. None until its file was read.
    pub own: Option<Size<Pixels>>,
    /// The same of what is there in its place until then: the cover of a video that wasn't opened yet.
    pub stand_in: Option<Size<Pixels>>,
    /// How large its space was when it was drawn last: nothing until it was.
    pub space: Size<Pixels>,
}

/// A view that shows one item. The answers given here are those of a card that is all there at once.
pub trait Previewer: Render {
    /// Whether it shows the item, or why it can't: nothing it waits for is still being read. The pane and Quick Look
    /// keep the preview before it on screen until then.
    fn is_ready(&self, _cx: &App) -> bool {
        true
    }

    /// Whether Windows draws it, in a window of its own over this one: it can't wait unseen behind another preview.
    fn is_native(&self, _cx: &App) -> bool {
        false
    }

    /// The picture or the video it shows, if it shows one.
    fn framed(&self, _window: &Window, _cx: &App) -> Option<Framed> {
        None
    }

    /// Whether a press at `at` in the window does nothing in it: it holds the box that the preview is in then, to move it.
    fn holds_box(&self, _at: Point<Pixels>, _cx: &App) -> bool {
        false
    }

    /// Scrolls it a page (Page Down and Page Up). Returns whether it moved.
    fn page(&mut self, _page: Page, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Goes on by so many seconds in what it plays, or back by them below zero (Ctrl and the arrows in Quick Look).
    /// Returns whether it plays something.
    fn seek_by(&mut self, _seconds: f64, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Zooms it (the zoom keys in Quick Look). Returns whether it is something that zooms.
    fn zoom_with(&mut self, _command: ZoomCommand, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Whether it has the keyboard but no use for the keys that Quick Look goes through its list with and closes with:
    /// they do that then.
    fn leaves_keys(&self, _window: &Window, _cx: &App) -> bool {
        false
    }

    /// Whether it has the keyboard and passes `key` on, one of those that Quick Look goes through its list with, once
    /// nothing in it took that. Most keep it: in a tree, Up on the first row leads to no other file.
    fn passes_on(&self, _key: &Keystroke, _window: &Window, _cx: &App) -> bool {
        false
    }

    /// What there is to copy in it now, if it is something to copy from.
    fn copyable(&self, _window: &Window, _cx: &App) -> Option<Copyable> {
        None
    }

    /// Makes the text selected in it and copies it, for one where that can be [`Copyable::Unread`] or
    /// [`Copyable::Value`].
    fn copy_unread(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Selects all its text, for one whose [`Previewer::copyable`] is text.
    fn select_all(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// Whether what it shows can be saved as a CSV file.
    fn saves_csv(&self, _cx: &App) -> bool {
        false
    }

    /// Asks where to save that, and does.
    fn save_csv(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// How words are looked for in it, if they can be.
    fn searched(&self, _cx: &App) -> Option<Searched> {
        None
    }

    /// Looks for words, for one that is searched with the find bar ([`Searched::ByBar`]).
    fn find_with(&mut self, _command: FindCommand, _window: &mut Window, _cx: &mut Context<Self>) {}

    /// What there is to say of the words looked for: None when none are.
    fn find_status(&self, _cx: &App) -> Option<FindStatus> {
        None
    }

    /// Has a place in it typed, to go there: the number of a text's line or a PDF's page, or an offset among a file's
    /// bytes. Returns whether it has such places.
    fn go_to_line(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// The file was written since, and is now as `entry` has it: shows that in place, where it is scrolled to. Returns
    /// false for one that has to be made anew for it.
    fn renew(&mut self, _entry: &FileEntry, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        false
    }

    /// Pauses what plays: Quick Look opened over it, or the window goes to the tray.
    fn suspend(&mut self, _cx: &mut Context<Self>) {}

    /// Whether the cover it began with ([`Body::Cover`]) was pressed, and the video is there in its place.
    fn is_past_cover(&self) -> bool {
        false
    }
}

/// What [`AnyPreviewer`] holds: an entity, its type forgotten.
trait Erased {
    fn view(&self) -> AnyView;
    fn is_ready(&self, cx: &App) -> bool;
    fn is_native(&self, cx: &App) -> bool;
    fn framed(&self, window: &Window, cx: &App) -> Option<Framed>;
    fn holds_box(&self, at: Point<Pixels>, cx: &App) -> bool;
    fn page(&self, page: Page, cx: &mut App) -> bool;
    fn seek_by(&self, seconds: f64, cx: &mut App) -> bool;
    fn zoom_with(&self, command: ZoomCommand, cx: &mut App) -> bool;
    fn leaves_keys(&self, window: &Window, cx: &App) -> bool;
    fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool;
    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable>;
    fn copy_unread(&self, window: &mut Window, cx: &mut App);
    fn select_all(&self, window: &mut Window, cx: &mut App);
    fn saves_csv(&self, cx: &App) -> bool;
    fn save_csv(&self, window: &mut Window, cx: &mut App);
    fn searched(&self, cx: &App) -> Option<Searched>;
    fn find_with(&self, command: FindCommand, window: &mut Window, cx: &mut App);
    fn find_status(&self, cx: &App) -> Option<FindStatus>;
    fn go_to_line(&self, window: &mut Window, cx: &mut App) -> bool;
    fn renew(&self, entry: &FileEntry, window: &mut Window, cx: &mut App) -> bool;
    fn suspend(&self, cx: &mut App);
    fn is_past_cover(&self, cx: &App) -> bool;
    fn observe(&self, changed: Box<dyn Fn(&mut App)>, cx: &mut App) -> Subscription;
}

impl<V: Previewer> Erased for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn is_ready(&self, cx: &App) -> bool {
        self.read(cx).is_ready(cx)
    }

    fn is_native(&self, cx: &App) -> bool {
        self.read(cx).is_native(cx)
    }

    fn framed(&self, window: &Window, cx: &App) -> Option<Framed> {
        self.read(cx).framed(window, cx)
    }

    fn holds_box(&self, at: Point<Pixels>, cx: &App) -> bool {
        self.read(cx).holds_box(at, cx)
    }

    fn page(&self, page: Page, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.page(page, cx))
    }

    fn seek_by(&self, seconds: f64, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.seek_by(seconds, cx))
    }

    fn zoom_with(&self, command: ZoomCommand, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.zoom_with(command, cx))
    }

    fn leaves_keys(&self, window: &Window, cx: &App) -> bool {
        self.read(cx).leaves_keys(window, cx)
    }

    fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        self.read(cx).passes_on(key, window, cx)
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        self.read(cx).copyable(window, cx)
    }

    fn copy_unread(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.copy_unread(window, cx));
    }

    fn select_all(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.select_all(window, cx));
    }

    fn saves_csv(&self, cx: &App) -> bool {
        self.read(cx).saves_csv(cx)
    }

    fn save_csv(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.save_csv(window, cx));
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        self.read(cx).searched(cx)
    }

    fn find_with(&self, command: FindCommand, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.find_with(command, window, cx));
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.read(cx).find_status(cx)
    }

    fn go_to_line(&self, window: &mut Window, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.go_to_line(window, cx))
    }

    fn renew(&self, entry: &FileEntry, window: &mut Window, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.renew(entry, window, cx))
    }

    fn suspend(&self, cx: &mut App) {
        self.update(cx, Previewer::suspend);
    }

    fn is_past_cover(&self, cx: &App) -> bool {
        self.read(cx).is_past_cover()
    }

    fn observe(&self, changed: Box<dyn Fn(&mut App)>, cx: &mut App) -> Subscription {
        cx.observe(self, move |_, cx| changed(cx))
    }
}

/// A previewer of any type.
#[derive(Clone)]
pub struct AnyPreviewer(Rc<dyn Erased>);

impl<V: Previewer> From<Entity<V>> for AnyPreviewer {
    fn from(view: Entity<V>) -> Self {
        AnyPreviewer(Rc::new(view))
    }
}

impl AnyPreviewer {
    /// The previewer `body` names, for `entry`, in the pane or in Quick Look.
    pub fn new(body: Body, entry: &FileEntry, place: Place, window: &mut Window, cx: &mut App) -> Self {
        let plain = |plain, cx: &mut App| cx.new(|cx| PlainCard::new(entry.clone(), plain, cx));
        match body {
            Body::Folder => cx.new(|cx| FolderCard::new(entry.clone(), cx)).into(),
            Body::OnlineOnly => plain(Plain::OnlineOnly, cx).into(),
            Body::Closed => plain(Plain::Closed, cx).into(),
            Body::OutOfReach => plain(Plain::OutOfReach, cx).into(),
            Body::Locked => cx.new(|cx| LockedCard::new(entry, window, cx)).into(),
            Body::Archive => cx.new(|cx| ArchiveCard::new(entry.clone(), place, window, cx)).into(),
            Body::Picture => cx
                .new(|cx| PictureView::new(entry.clone(), window, cx).at(place))
                .into(),
            Body::Text => cx
                .new(|cx| TextProbe::new(entry, As::Text, Some(place), window, cx))
                .into(),
            Body::Markdown => cx
                .new(|cx| TextProbe::new(entry, As::Markdown, None, window, cx).at(place))
                .into(),
            Body::Document => cx
                .new(|cx| TextProbe::new(entry, As::Document, None, window, cx).at(place))
                .into(),
            Body::Tree(format) => cx.new(|cx| DataTree::new(entry, format, window, cx)).into(),
            Body::Table => cx.new(|cx| DelimitedPreview::new(entry, window, cx)).into(),
            Body::Hex => cx.new(|cx| HexPreview::new(entry, window, cx)).into(),
            Body::Sheet => cx
                .new(|cx| SheetPreview::new(entry, window, cx).at(place, window, cx))
                .into(),
            Body::Player(kind) => cx
                .new(|cx| PlayerView::new(entry.clone(), kind, window, cx).at(place, cx))
                .into(),
            Body::Cover => cx.new(|cx| PlayerView::covered(entry.clone(), cx).at(place, cx)).into(),
            Body::Pdf => cx
                .new(|cx| PdfView::new(entry.clone(), window, cx).at(place, cx))
                .into(),
            Body::Shell => cx.new(|cx| ShellHost::new(entry, place, None, cx)).into(),
            Body::Plugin(of) => cx.new(|cx| PluginPreview::new(entry.clone(), of, window, cx)).into(),
        }
    }

    /// The view itself, to draw.
    #[must_use]
    pub fn view(&self) -> AnyView {
        self.0.view()
    }

    /// [`Previewer::is_ready`].
    #[must_use]
    pub fn is_ready(&self, cx: &App) -> bool {
        self.0.is_ready(cx)
    }

    /// [`Previewer::is_native`].
    #[must_use]
    pub fn is_native(&self, cx: &App) -> bool {
        self.0.is_native(cx)
    }

    /// [`Previewer::framed`].
    #[must_use]
    pub fn framed(&self, window: &Window, cx: &App) -> Option<Framed> {
        self.0.framed(window, cx)
    }

    /// [`Previewer::holds_box`].
    #[must_use]
    pub fn holds_box(&self, at: Point<Pixels>, cx: &App) -> bool {
        self.0.holds_box(at, cx)
    }

    /// [`Previewer::page`].
    pub fn page(&self, page: Page, cx: &mut App) -> bool {
        self.0.page(page, cx)
    }

    /// [`Previewer::seek_by`].
    pub fn seek_by(&self, seconds: f64, cx: &mut App) -> bool {
        self.0.seek_by(seconds, cx)
    }

    /// [`Previewer::zoom_with`].
    pub fn zoom_with(&self, command: ZoomCommand, cx: &mut App) -> bool {
        self.0.zoom_with(command, cx)
    }

    /// [`Previewer::leaves_keys`].
    #[must_use]
    pub fn leaves_keys(&self, window: &Window, cx: &App) -> bool {
        self.0.leaves_keys(window, cx)
    }

    /// [`Previewer::passes_on`].
    #[must_use]
    pub fn passes_on(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        self.0.passes_on(key, window, cx)
    }

    /// [`Previewer::copyable`].
    #[must_use]
    pub fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        self.0.copyable(window, cx)
    }

    /// [`Previewer::copy_unread`].
    pub fn copy_unread(&self, window: &mut Window, cx: &mut App) {
        self.0.copy_unread(window, cx);
    }

    /// [`Previewer::select_all`].
    pub fn select_all(&self, window: &mut Window, cx: &mut App) {
        self.0.select_all(window, cx);
    }

    /// [`Previewer::saves_csv`].
    #[must_use]
    pub fn saves_csv(&self, cx: &App) -> bool {
        self.0.saves_csv(cx)
    }

    /// [`Previewer::save_csv`].
    pub fn save_csv(&self, window: &mut Window, cx: &mut App) {
        self.0.save_csv(window, cx);
    }

    /// [`Previewer::searched`].
    #[must_use]
    pub fn searched(&self, cx: &App) -> Option<Searched> {
        self.0.searched(cx)
    }

    /// [`Previewer::find_with`].
    pub fn find_with(&self, command: FindCommand, window: &mut Window, cx: &mut App) {
        self.0.find_with(command, window, cx);
    }

    /// [`Previewer::find_status`].
    #[must_use]
    pub fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.0.find_status(cx)
    }

    /// [`Previewer::go_to_line`].
    pub fn go_to_line(&self, window: &mut Window, cx: &mut App) -> bool {
        self.0.go_to_line(window, cx)
    }

    /// [`Previewer::renew`].
    pub fn renew(&self, entry: &FileEntry, window: &mut Window, cx: &mut App) -> bool {
        self.0.renew(entry, window, cx)
    }

    /// [`Previewer::suspend`].
    pub fn suspend(&self, cx: &mut App) {
        self.0.suspend(cx);
    }

    /// [`Previewer::is_past_cover`].
    #[must_use]
    pub fn is_past_cover(&self, cx: &App) -> bool {
        self.0.is_past_cover(cx)
    }

    /// Notifies `cx`'s entity whenever the previewer changes, for as long as the subscription is held: its reading is
    /// in, say.
    pub fn notifies<V: 'static>(&self, cx: &mut Context<V>) -> Subscription {
        self.on_change(|_, cx| cx.notify(), cx)
    }

    /// Has `cx`'s entity run `changed` whenever the previewer changes, as [`AnyPreviewer::notifies`] notifies it.
    pub fn on_change<V: 'static>(
        &self,
        changed: impl Fn(&mut V, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) -> Subscription {
        let holder = cx.weak_entity();
        let changed = move |cx: &mut App| {
            holder.update(cx, &changed).ok();
        };
        self.0.observe(Box::new(changed), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::choose::View;
    use crate::components::preview::player::Kind;
    use crate::components::preview::tests::{Env, setup};
    use crate::testing;
    use glint_model::file_types::DataFormat;
    use gpui_kit::TestAppContext;
    use std::any::TypeId;

    /// A previewer of type `V`.
    fn is<V: Previewer>() -> TypeId {
        TypeId::of::<V>()
    }

    #[gpui_kit::test]
    fn each_body_is_drawn_by_a_previewer_of_its_own(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = setup(cx);
        for (body, name, previewer) in [
            (Body::Folder, "sub", is::<FolderCard>()),
            (Body::OnlineOnly, "cloud.txt", is::<PlainCard>()),
            (Body::Closed, "notes.txt", is::<PlainCard>()),
            (Body::OutOfReach, "notes.txt", is::<PlainCard>()),
            (Body::Locked, "locked.txt", is::<LockedCard>()),
            (Body::Archive, "pack.zip", is::<ArchiveCard>()),
            (Body::Picture, "photo.bmp", is::<PictureView>()),
            (Body::Text, "notes.txt", is::<TextProbe>()),
            (Body::Markdown, "readme.md", is::<TextProbe>()),
            (Body::Document, "letter.docx", is::<TextProbe>()),
            (Body::Tree(DataFormat::Json), "data.json", is::<DataTree>()),
            (Body::Table, "table.csv", is::<DelimitedPreview>()),
            (Body::Hex, "blob.zzqq", is::<HexPreview>()),
            (Body::Sheet, "sheet.xlsx", is::<SheetPreview>()),
            (Body::Player(Kind::Video), "movie.mp4", is::<PlayerView>()),
            (Body::Cover, "movie.mp4", is::<PlayerView>()),
            (Body::Pdf, "paper.pdf", is::<PdfView>()),
            (Body::Shell, "report.doc", is::<ShellHost>()),
        ] {
            let entry = testing::entry_of(&env.path(name));
            let drawn = env.visual.update(|window, cx| {
                AnyPreviewer::new(body, &entry, Place::Pane, window, cx)
                    .view()
                    .entity_type()
            });
            assert_eq!(drawn, previewer, "{body:?}");
        }
    }

    #[gpui_kit::test]
    fn page_down_scrolls_every_previewer_taller_than_its_box(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = setup(cx);
        let rows = "a,b,c\n".repeat(300);
        let lines = "line\n\n".repeat(300);
        env.open_files(
            "long",
            &[
                ("rows.csv", rows.as_bytes()),
                ("lines.txt", lines.as_bytes()),
                ("lines.md", lines.as_bytes()),
            ],
        );
        for name in ["lines.txt", "lines.md"] {
            let path = env.path(name);
            env.fake.texts.borrow_mut().insert(path, Ok(testing::read_of(&lines)));
        }
        for (name, view) in [
            ("rows.csv", View::File),
            ("lines.txt", View::File),
            ("lines.md", View::File),
            ("lines.txt", View::Hex),
        ] {
            env.select(name);
            env.show_as(view);
            env.look();
            let looked = env.looked();
            let paged = looked.update(&mut env.visual, |look, cx| look.page(Page::Down, cx));
            assert!(paged, "{name} as {view:?}");
            env.press("escape");
            env.show_as(View::File);
        }
    }

    /// Text, Markdown and tables don't take the keyboard themselves, so the keys work from wherever it is in the pane.
    #[gpui_kit::test]
    fn the_page_keys_scroll_the_pane_from_its_header(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut env = setup(cx);
        let lines = "line\n\n".repeat(300);
        env.open_files("long", &[("lines.md", lines.as_bytes())]);
        let path = env.path("lines.md");
        env.fake.texts.borrow_mut().insert(path, Ok(testing::read_of(&lines)));
        env.select("lines.md");
        env.focus_first();
        let at_its_start = |env: &mut Env| {
            let view = env.entry_view().expect("an item is shown");
            !view.update(&mut env.visual, |view, cx| view.page(Page::Up, cx))
        };
        assert!(at_its_start(&mut env));
        env.press("pagedown");
        env.press("pagedown");
        env.press("pageup");
        assert!(!at_its_start(&mut env), "two pages down and one up");
        env.press("ctrl-pageup");
        env.press("pageup");
        assert!(at_its_start(&mut env));
    }
}
