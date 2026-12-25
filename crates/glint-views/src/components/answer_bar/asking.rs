//! The program that asks, at the start of the bar of the window that answers its dialog: its own icon, and what it
//! calls the dialog. Every other window has Glint's mark there. Nothing in it takes the pointer, so that room still moves
//! the window, as the rest of the bar's start does.

use super::title_of;
use crate::components::file_grid::thumbnail::{self, Face, Look, Thumbnails, Want};
use crate::core_bridge;
use crate::kit::isolate;
use crate::kit::prelude::*;
use crate::theme;
use glint_core::file_dialog::Asked;
use glint_model::entries::FileEntry;
use glint_model::file_types::{has_row_picture, kind_of, kind_of_name};

/// How large the icon is: the size of Glint's mark, which stands there in every other window.
const ICON: f32 = 20.;

/// The program and its dialog's title.
pub struct Asking {
    title: SharedString,
    /// The program as a row, once it is read: its icon is drawn from it.
    program: Option<FileEntry>,
    thumbs: Entity<Thumbnails>,
    _subscriptions: Vec<Subscription>,
}

impl Asking {
    /// What `asked` names. The program is read off the window's thread, as its disk can take a moment.
    pub fn new(asked: &Asked, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let thumbs = thumbnail::thumbnails(cx);
        let id = cx.entity_id();
        let subscriptions = vec![
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            cx.on_release(move |this, cx| this.thumbs.update(cx, |thumbs, cx| thumbs.release(id, cx))),
        ];
        if let Some(program) = asked.program.clone() {
            let reading = cx.background_spawn(async move { core_bridge::entry_at(&program) });
            cx.spawn_in(window, async move |this, cx| {
                let Some(entry) = reading.await else {
                    return;
                };
                this.update_in(cx, |this, window, cx| this.read(entry, window, cx)).ok();
            })
            .detach();
        }
        Self {
            title: title_of(asked),
            program: None,
            thumbs,
            _subscriptions: subscriptions,
        }
    }

    /// The program was read: its own icon is asked for.
    fn read(&mut self, entry: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        if has_row_picture(&entry) {
            let wants = Want::for_entry(&entry, ICON, window.scale_factor())
                .into_iter()
                .collect();
            let id = cx.entity_id();
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(id, "asking", wants, cx));
            release_images(window, self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
        }
        self.program = Some(entry);
        cx.notify();
    }

    /// The program's own icon, and the picture of a program until that is read.
    fn icon(&self, window: &Window, cx: &App) -> AnyElement {
        let Some(entry) = &self.program else {
            return crate::art::kind(kind_of_name("program.exe"), px(ICON), cx).into_any_element();
        };
        let look = self.thumbs.read(cx).look(entry, ICON, window.scale_factor());
        if matches!(look, Look::Icon) {
            crate::art::kind(kind_of(entry), px(ICON), cx).into_any_element()
        } else {
            let face = Face::of(entry, px(ICON), cx);
            thumbnail::thumbnail_square(&look, &face, ICON, ICON, false, cx).into_any_element()
        }
    }
}

impl Render for Asking {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        align_row(2.)
            .id("asking")
            .test_support()
            // The window's title says it too, but this is where it is seen.
            .role(Role::Label)
            .aria_label(self.title.clone())
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex_none()
                    .size(px(ICON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.icon(window, cx)),
            )
            // The window's title is cut short in a narrow bar, as Windows cuts one.
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted_foreground)
                    .child(isolate(self.title.clone())),
            )
    }
}
