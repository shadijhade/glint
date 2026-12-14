//! What the frame asks of any previewer: whether it is ready, whether Windows draws it, and to scroll a page.
//!
//! [`choose`](super::choose::choose) names the previewer an item gets, and [`AnyPreviewer::new`] builds it.

use super::cards::{ArchiveCard, FolderCard, LockedCard, Plain, PlainCard};
use super::choose::Body;
use super::data::{DataTree, TableViewer};
use super::frame::Place;
use super::hex::HexPreview;
use super::pdf::PdfView;
use super::picture::PictureView;
use super::player::PlayerView;
use super::probe::{As, TextProbe};
use super::sheet::SheetPreview;
use super::shell::ShellHost;
use crate::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_model::paths::into_text;
use std::rc::Rc;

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

    /// Scrolls it a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    fn page(&mut self, _page: Page, _cx: &mut Context<Self>) -> bool {
        false
    }
}

/// What [`AnyPreviewer`] holds: an entity, its type forgotten.
trait Erased {
    fn view(&self) -> AnyView;
    fn is_ready(&self, cx: &App) -> bool;
    fn is_native(&self, cx: &App) -> bool;
    fn page(&self, page: Page, cx: &mut App) -> bool;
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

    fn page(&self, page: Page, cx: &mut App) -> bool {
        self.update(cx, |view, cx| view.page(page, cx))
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
        let plain = |plain, cx: &mut App| cx.new(|_| PlainCard::new(entry.clone(), plain));
        // glint-core reads the file by its path as text.
        let path = || into_text(entry.path.clone());
        match body {
            Body::Folder => cx.new(|cx| FolderCard::new(entry.clone(), window, cx)).into(),
            Body::OnlineOnly => plain(Plain::OnlineOnly, cx).into(),
            Body::Closed => plain(Plain::Closed, cx).into(),
            Body::Icon => plain(Plain::Icon, cx).into(),
            Body::Locked => cx.new(|cx| LockedCard::new(entry, window, cx)).into(),
            Body::Archive => cx.new(|cx| ArchiveCard::new(entry.clone(), cx)).into(),
            Body::Picture => cx.new(|cx| PictureView::new(entry.clone(), window, cx)).into(),
            Body::Text => cx
                .new(|cx| TextProbe::new(entry, As::Text, place.claimant(), window, cx))
                .into(),
            Body::Markdown => cx
                .new(|cx| TextProbe::new(entry, As::Markdown, place.claimant(), window, cx))
                .into(),
            Body::Tree(format) => cx.new(|cx| DataTree::new(path(), format, window, cx)).into(),
            Body::Table => cx.new(|cx| TableViewer::new(entry, window, cx)).into(),
            Body::Hex => cx.new(|cx| HexPreview::new(path(), window, cx)).into(),
            Body::Sheet => cx.new(|cx| SheetPreview::new(path(), window, cx)).into(),
            Body::Player(kind) => cx.new(|cx| PlayerView::new(entry.clone(), kind, window, cx)).into(),
            Body::Pdf => cx.new(|cx| PdfView::new(entry.clone(), window, cx)).into(),
            Body::Shell => {
                let under = plain(Plain::Icon, cx).into();
                cx.new(|cx| ShellHost::new(entry, place.claimant(), false, under, cx))
                    .into()
            }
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

    /// [`Previewer::page`].
    pub fn page(&self, page: Page, cx: &mut App) -> bool {
        self.0.page(page, cx)
    }

    /// Notifies `cx`'s entity whenever the previewer changes, for as long as the subscription is held: its reading is
    /// in, say.
    pub fn notifies<V: 'static>(&self, cx: &mut Context<V>) -> Subscription {
        let holder = cx.weak_entity();
        let changed = move |cx: &mut App| {
            holder.update(cx, |_, cx| cx.notify()).ok();
        };
        self.0.observe(Box::new(changed), cx)
    }
}
