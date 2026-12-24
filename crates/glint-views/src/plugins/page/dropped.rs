//! Files that are dropped on a plugin's page, which has functions for them ([`Drops`]).

use super::{PluginPage, Pressed};
use crate::drops;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under, are_promised};
use crate::theme;
use glint_model::plugins::page::{Drops, Page, What};
use std::path::PathBuf;
use std::rc::Rc;

impl PluginPage {
    /// The `page`, on which files can be dropped now if it has a function for any.
    pub(super) fn takes_files(&self, page: Stateful<Div>, t: &theme::Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        if !self.answers() || self.running.is_some() {
            return page;
        }
        let blocks = self.page.iter().flat_map(Page::each_block);
        let drops: Rc<[Drops]> = blocks
            .filter_map(|block| match &block.what {
                What::Dropped(drops) => Some(drops.clone()),
                _ => None,
            })
            .collect();
        if drops.is_empty() {
            return page;
        }
        let (tinted, radius) = (t.primary.opacity(0.1), theme::size::RADIUS);
        let (held, over) = (drops.clone(), drops.clone());
        page.drag_over::<ExternalPaths>(move |style, files, _, _| match taken(&held, files.paths()) {
            Some(_) => style.bg(tinted).rounded(radius),
            None => style,
        })
        .on_drag_move(cx.listener(move |_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
            if event.bounds.contains(&event.event.position) {
                // What lies under the page doesn't take them.
                drops::cover(Some(event.bounds), cx);
                let taken = taken(&over, drops::dragged(event));
                drops::answer(cx, taken.map_or(Answer::Refuse, |(drops, _)| says(&drops.label)));
            }
        }))
        .on_drop(cx.listener(move |page, files: &ExternalPaths, window, cx| {
            if let Some((Drops { press, .. }, dropped)) = taken(&drops, files.paths()) {
                let pressed = Pressed {
                    function: press.clone(),
                    dropped,
                    ..Pressed::default()
                };
                page.press(pressed, window, cx);
            }
        }))
    }
}

/// The first of `drops` that takes any of `files`, and those that it takes. Files that another program has yet to make can't
/// be read, and nothing takes those.
fn taken<'a>(drops: &'a [Drops], files: &[PathBuf]) -> Option<(&'a Drops, Vec<PathBuf>)> {
    if are_promised(files) {
        return None;
    }
    let mut each = drops.iter().map(|drops| (drops, drops.of(files)));
    each.find(|(_, files)| !files.is_empty())
}

/// Has the pointer say `words` about a drop.
fn says(words: &str) -> Answer {
    Answer::Accept(Under {
        copy: words.to_owned(),
        moves: words.to_owned(),
        ..Under::default()
    })
}
