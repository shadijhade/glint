//! A folder's README above its list.
//!
//! - [`ReadmeCard`] is the card; [`readme_of`] says which file is a folder's README.
//! - The README's Markdown is `components::preview::markdown::MarkdownPreview`.
//! - `state::settings(cx).readme_open` and `show_readme`: whether the card is open, and whether it shows at all.

#[cfg(test)]
mod tests;

use crate::components::preview::markdown::{Document, MarkdownPreview};
use crate::components::preview::sources::{TEXT_BYTES, read_text};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::{FileEntry, is_locked, is_online_only};
use glint_model::markdown::markdown_title;
use gpui_kit::Task;
use gpui_kit::base::{SignedDuration, Transition, transition};

/// The names a folder's README goes by, in the order one is picked.
const README_NAMES: [&str; 5] = [
    "readme.md",
    "readme.markdown",
    "readme.mdown",
    "readme.mkd",
    "readme.mkdn",
];

/// A folder's README, if it has one that can be read without downloading it (an online-only file would be).
#[must_use]
pub fn readme_of(entries: &[FileEntry]) -> Option<&FileEntry> {
    let mut best: Option<&FileEntry> = None;
    let mut rank = README_NAMES.len();
    for entry in entries {
        let at = if entry.dir {
            None
        } else {
            README_NAMES.iter().position(|name| *name == entry.lower)
        };
        if let Some(at) = at
            && at < rank
            && !is_online_only(entry)
            && !is_locked(entry)
        {
            best = Some(entry);
            rank = at;
        }
    }
    best
}

/// A README that was read, ready to show.
struct Readme {
    title: SharedString,
    document: Document,
}

impl Readme {
    /// Readies what was read, which isn't work for the UI thread. `None` for bytes, and for nothing but blanks.
    fn of(read: TextRead) -> Option<Self> {
        (!read.binary && !read.text.trim().is_empty()).then(|| Self {
            title: markdown_title(&read.text).into(),
            document: Document::of(read),
        })
    }
}

enum Load {
    /// Waiting for the file: the header shows, with no title yet.
    Reading,
    /// Binary, empty, or unreadable: no card.
    Hidden,
    Shown {
        readme: Readme,
        /// Made when the card is first opened: a folded README needs only its title.
        view: Option<Entity<MarkdownPreview>>,
    },
}

/// A folder's README above its list, folded to one line (its title) until it's opened, then as it reads; opened
/// or folded stays from folder to folder (`settings.readme_open`).
pub struct ReadmeCard {
    entry: FileEntry,
    load: Load,
    reading: Keep<Task<()>>,
}

impl ReadmeCard {
    /// The card of `entry` (a folder's README: see [`readme_of`]), read in the background.
    pub fn new(entry: FileEntry, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            entry,
            load: Load::Reading,
            reading: Keep::default(),
        };
        this.read(cx);
        this
    }

    /// Shows another README, or reads this one again when it changed on disk.
    pub fn set_entry(&mut self, entry: FileEntry, cx: &mut Context<Self>) {
        let changed = entry.path != self.entry.path || entry.modified != self.entry.modified;
        self.entry = entry;
        if changed {
            self.read(cx);
        }
    }

    /// The title the folded card shows, once the file is read.
    #[must_use]
    pub fn title(&self) -> Option<&SharedString> {
        match &self.load {
            Load::Shown { readme, .. } => Some(&readme.title),
            Load::Reading | Load::Hidden => None,
        }
    }

    /// The Markdown view of the README, once the card has been opened.
    #[cfg(test)]
    #[must_use]
    pub fn document(&self) -> Option<&Entity<MarkdownPreview>> {
        match &self.load {
            Load::Shown { view, .. } => view.as_ref(),
            _ => None,
        }
    }

    /// Whether the card draws anything: it doesn't for a README that is binary, empty or unreadable.
    #[cfg(test)]
    #[must_use]
    pub fn is_shown(&self) -> bool {
        !matches!(self.load, Load::Hidden)
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Reading;
        let reading = read_text(&self.entry.path, TEXT_BYTES, None, Readme::of, cx);
        self.reading.hold(cx.spawn(async move |this, cx| {
            // One that couldn't be read shows no card.
            let readme = reading.await.ok().flatten();
            this.update(cx, |this, cx| {
                this.load = readme.map_or(Load::Hidden, |readme| Load::Shown { readme, view: None });
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Folds or opens the README, for every folder.
    fn toggle(cx: &mut Context<Self>) {
        let open = state::settings(cx).folder.readme_open;
        state::update(cx, |settings| settings.folder.readme_open = !open);
        cx.notify();
    }

    /// What a click on the toggle does now.
    fn tip(cx: &App) -> SharedString {
        if state::settings(cx).folder.readme_open {
            t!("Fold the README")
        } else {
            t!("Show the README")
        }
    }

    /// The always-visible line: the toggle with the README's name and title, and the button that hides READMEs.
    fn header(&self, open: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.title().filter(|title| !title.is_empty()).cloned();
        let name = self.entry.name.clone();

        let chevron =
            div()
                .flex_none()
                .text_color(t.muted_foreground)
                .child(fold_arrow("readme-turn", open, rems(0.875)));
        let toggle = row_start()
            .id("readme-toggle")
            .role(Role::Button)
            .aria_label(t!("README: {name}", name = name.clone()))
            .aria_description(Self::tip(cx))
            .aria_expanded(open)
            .test_support()
            .tab_index(0)
            .flex_1()
            .min_w_0()
            .self_stretch()
            .items_center()
            .gap(space(1.5))
            .px(space(1.))
            .rounded(theme::size::RADIUS_SM)
            .cursor_pointer()
            .hover(|style| style.text_color(t.foreground))
            .focus_visible(|style| style.bg(t.accent))
            // Worded when it comes up: one that was on its way when the click came would offer what the click
            // has just done.
            .tooltip(|window, cx| tooltip(Self::tip(cx), window, cx))
            .on_click(cx.listener(|_, _, _, cx| Self::toggle(cx)))
            .child(chevron)
            .child(icon(IconName::BookOpen).size_3p5().flex_none().text_color(t.primary))
            .child(div().flex_none().font_weight(FontWeight::MEDIUM).child(isolate(name)))
            .children(title.map(|title| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(t.muted_foreground)
                    .child(isolate(title))
            }));

        let hide_tip = t!("Don't show READMEs above the list (Settings → Files)");
        let hide = Button::new("readme-hide")
            .ghost()
            .xsmall()
            .icon(IconName::X)
            .tooltip(hide_tip)
            .accessibility_label(t!("Don't show READMEs"))
            .on_click(|_, _, cx| state::update(cx, |settings| settings.folder.show_readme = false));

        row_start()
            .h(space(8.))
            .flex_none()
            .items_center()
            .gap(space(1.))
            .ps(2.)
            .pe(1.5)
            .text_size(theme::size::XS)
            .child(toggle)
            .child(hide)
    }
}

impl Render for ReadmeCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if matches!(self.load, Load::Hidden) {
            return div().into_any_element();
        }
        let t = theme::tokens(cx).clone();
        let open = state::settings(cx).folder.readme_open;
        // The document is made the first time it is opened.
        if let (true, Load::Shown { readme, view }) = (open, &mut self.load) {
            view.get_or_insert_with(|| cx.new(|cx| MarkdownPreview::new(&self.entry, &readme.document, cx)));
        }
        // It opens to a share of the window: the document scrolls inside it.
        let height = (window.viewport_size().height * 0.4).max(space_px(10., cx));
        // How much of that it has. It opens and folds over a moment, and the files under the card are pushed
        // down as it comes and follow it back: they don't jump its height in one frame. A card first drawn
        // open is open.
        let unfolded = transition("readme-unfolded", if open { 1. } else { 0. }, unfolding(), window, cx);
        let header = self.header(open, &t, cx);
        let document = match &self.load {
            Load::Shown { view: Some(view), .. } if unfolded > 0. => Some(
                div()
                    .id("readme-document")
                    .test_support()
                    .h((height * unfolded).round())
                    .min_h_0()
                    .overflow_hidden()
                    .bg(t.card)
                    // As tall as it is once open, all the way: the document is drawn out from under the
                    // card's line, and isn't laid out again for every height its box has on the way.
                    .child(div().h(height).child(view.clone())),
            ),
            _ => None,
        };

        col()
            .id("readme-card")
            .role(Role::Group)
            .aria_label(t!("README"))
            .test_support()
            .flex_none()
            .w_full()
            .border_b_1()
            .border_color(t.border)
            .child(header)
            .children(document)
            .into_any_element()
    }
}

/// How the document's box opens and folds: as things move between two places, and a frame in already, so that
/// the frame after the click shows it.
fn unfolding() -> Transition {
    let slowed = theme::motion::slowed();
    Transition::new(theme::motion::BASE.mul_f32(slowed))
        .delay(SignedDuration::negative(theme::motion::HEAD_START.mul_f32(slowed)))
        .ease(theme::motion::glide)
}

/// `n` rems in pixels at the text-size setting.
fn space_px(n: f32, cx: &App) -> Pixels {
    theme::rem_size(cx) * n
}
