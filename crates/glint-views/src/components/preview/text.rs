//! Text and code, highlighted with the kit's Editor. It is only shown, until somebody asks to change it (`edit.rs`).
//!
//! The view is given the start of the file, read already ([`Start`]), and shows its first lines. The line under them
//! (`status.rs`) says how many they are, shows more, and has what the text is taken for: the language it is highlighted
//! as (`languages.rs`) and the encoding it was read in, either of which can be changed. The view reads the file again
//! itself for that (`reading.rs`), and once it was written since.

mod convert;
mod edit;
mod go_to;
mod languages;
mod reading;
mod start;
mod status;
pub mod unsaved;
mod wrong;

pub use convert::convert_to_utf8;
pub use start::{Extent, Start};

use super::Place;
use super::find::{FindCommand, FindStatus, Searched, TextSearch};
use super::previewer::{Copyable, Previewer};
use super::probe::NoText;
use super::room::Room;
use super::toolbar::{corner_tools, in_corner};
use crate::clipboard::CopyButton;
use crate::components::menus::OpenMenu;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::kit::{Editor, EditorState, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt as _};
use crate::{state, t, theme};
use edit::Editing;
use glint_model::entries::FileEntry;
use glint_model::paths::into_text;
use go_to::LineBox;
use gpui_kit::Task;
use gpui_kit::component::input::Escape;
use languages::Language;
use reading::Reading;
use status::Menu;
use std::ops::Range;
use wrong::Wrong;

/// What the editor calls the grammar of `language`: one that it doesn't have, for plain text.
fn grammar(language: Option<&Language>) -> &'static str {
    language.map_or("text", |language| language.grammar)
}

/// Whether long lines wrapped in the last text that was asked: the next one is shown the same way.
#[derive(Clone, Copy, Default)]
struct Wraps(bool);

impl Global for Wraps {}

/// Text and code, highlighted with the kit's Editor.
pub struct TextPreview {
    /// The file as its listing has it, whose attributes say whether it can be rewritten where it is.
    entry: FileEntry,
    start: Start,
    /// The encoding chosen to read it in. None: as detected.
    encoding: Option<&'static str>,
    /// The language it is highlighted as. None: plain text.
    language: Option<&'static Language>,
    editor: Entity<EditorState>,
    /// Where the text is, and so where its tools go.
    room: Room,
    wrap: bool,
    search: Option<TextSearch>,
    /// What the matches are marked with in the editor, and over that the one gone to.
    marks: RangeDecorationCollection,
    mark: RangeDecorationCollection,
    wrong: Wrong,
    /// What was just selected for a person to see it, until the text is laid out ([`TextPreview::show_selected`]).
    unseen: Option<Range<usize>>,
    /// The menu that is open.
    menu: Option<(Menu, OpenMenu)>,
    line_box: Option<LineBox>,
    /// On the button that shows more of the file.
    more_button: FocusHandle,
    reading: Option<Reading>,
    convert: Keep<Task<()>>,
    /// While it is changed here.
    editing: Option<Editing>,
    /// The file is read to be changed.
    opening: Keep<Task<()>>,
    /// On the button that ends that.
    stop_button: FocusHandle,
    window: AnyWindowHandle,
    /// What wasn't saved is asked about when the view goes.
    _left: Subscription,
    _settings: Subscription,
    /// A search's line pressed in the list is shown here when it is this file's (`preview::Spot`), and this is the
    /// file's own preview ([`TextPreview::showing_lines`]).
    spot: Keep<Subscription>,
}

impl EventEmitter<NoText> for TextPreview {}

impl TextPreview {
    /// The text of `entry`'s file, whose start has been read.
    pub fn new(entry: &FileEntry, start: Start, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.observe_global_in::<state::UiState>(window, Self::apply_settings);
        let numbers = state::settings(cx).text_search.show_line_numbers;
        let language = Language::of(entry);
        let Wraps(wrap) = cx.try_global().copied().unwrap_or_default();
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(numbers)
                .soft_wrap(wrap)
                .searchable(false)
                .folding(false)
                // Room under the last line is for typing the next one.
                .scroll_beyond_last_line(Some(0))
                // Its own menu is one for writing code. A right-click opens the item's, which copies from it.
                .context_menu(false)
                .language(grammar(language))
                .default_value(start.lines.clone())
        });
        let [wrong, marks, mark] = editor.update(cx, |editor, cx| {
            editor.set_readonly(true, cx);
            [(); 3].map(|()| editor.create_range_decorations_collection(Vec::new(), cx))
        });
        let id = cx.entity_id();
        let left = unsaved::begin(entry, cx.weak_entity(), cx);
        // What was typed is told of once the preview can be read again.
        cx.observe_self(|_, cx| cx.defer(unsaved::hold_shutdown)).detach();
        let mut preview = Self {
            entry: entry.clone(),
            start,
            encoding: None,
            language,
            editor,
            room: Room::new(cx),
            wrap,
            search: None,
            marks,
            mark,
            wrong: Wrong::marked_with(wrong),
            unseen: None,
            menu: None,
            line_box: None,
            more_button: cx.focus_handle().tab_stop(true),
            reading: None,
            convert: Keep::default(),
            editing: None,
            opening: Keep::default(),
            stop_button: cx.focus_handle().tab_stop(true),
            window: window.window_handle(),
            _left: cx.on_release(move |this, cx| this.leave(id, cx)),
            _settings: settings,
            spot: Keep::default(),
        };
        if let Some(left) = left {
            preview.take_up(left, window, cx);
        }
        preview
    }

    /// The text drawn at `place`, which says how much room there is for its tools.
    #[must_use]
    pub(super) fn at(mut self, place: Place) -> Self {
        self.room.is_at(place);
        self
    }

    /// It shows a search's line pressed in the list, also one that was pressed while the file was being read. Not for the
    /// text in the place of a tree or a table: the frame turns to the text itself for a line, which is that one's to show.
    #[must_use]
    pub(super) fn showing_lines(mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        self.spot
            .hold(cx.observe_global_in::<super::Spot>(window, move |this, window, cx| {
                this.show_spot(place, window, cx);
            }));
        self.show_spot(place, window, cx);
        self
    }

    /// Whether long lines wrap.
    #[cfg(test)]
    #[must_use]
    pub fn wrapping(&self) -> bool {
        self.wrap
    }

    /// Wraps long lines or scrolls them sideways, here and in the next text.
    pub fn set_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.wrap = wrap;
        cx.set_global(Wraps(wrap));
        self.editor
            .update(cx, |editor, cx| editor.set_soft_wrap(wrap, window, cx));
        cx.notify();
    }

    /// What the file was read as, when it isn't plain UTF-8, and whether that was a guess.
    #[cfg(test)]
    #[must_use]
    pub fn encoding_read(&self) -> Option<(&str, bool)> {
        let read_as = self.start.read_as.as_ref()?;
        Some((&read_as.label, read_as.guessed))
    }

    /// The editor the text is shown in.
    #[cfg(test)]
    #[must_use]
    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// The lines on screen.
    #[cfg(test)]
    pub fn shown_text(&self, cx: &App) -> SharedString {
        self.editor.read(cx).value()
    }

    /// The file's path as glint-core takes it, which is text.
    fn path(&self) -> String {
        into_text(self.entry.path.clone())
    }

    /// Highlights the text as `language`.
    fn highlight(&mut self, language: Option<&'static Language>, cx: &mut Context<Self>) {
        self.language = language;
        self.editor
            .update(cx, |editor, cx| editor.set_highlighter(grammar(language), cx));
    }

    /// Looks for what is typed from the selection on, which is where the match gone to last is, or else from the first
    /// line in view. An empty text ends the search, and leaves the match gone to selected.
    fn look_for(&mut self, typed: SharedString, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let selected = editor.selected_range();
        let from = if selected.is_empty() {
            let line = editor.visible_row_range().map_or(0, |lines| lines.start);
            editor.text().line_start_offset(line)
        } else {
            selected.start
        };
        let text = self.text_shown(cx);
        self.search = TextSearch::new(typed, &text, from);
        if let Some(editing) = &mut self.editing {
            editing.search_is_old = false;
        }
        let tone = theme::match_tone(theme::tokens(cx));
        let matches = self.search.iter().flat_map(|search| search.matches.places());
        self.marks.set(matches.map(|place| marked(place, tone)).collect(), cx);
        self.show_match(cx);
    }

    /// Marks the match gone to, selects it and scrolls to it. The editor shows what is selected only while it has the
    /// keyboard.
    fn show_match(&mut self, cx: &mut Context<Self>) {
        let current = self.search.as_ref().and_then(|search| search.matches.current());
        let tone = theme::found_tone(theme::tokens(cx));
        self.mark
            .set(current.iter().map(|place| marked(place, tone)).collect(), cx);
        if let Some(place) = current {
            self.editor
                .update(cx, |editor, cx| editor.set_selected_range(place, cx));
            self.show_selected(cx);
        }
        cx.notify();
    }

    /// A setting changed: the line numbers follow `showLineNumbers`.
    fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let numbers = state::settings(cx).text_search.show_line_numbers;
        self.editor
            .update(cx, |editor, cx| editor.set_line_number(numbers, window, cx));
        cx.notify();
    }

    /// The buttons over the text: wrap, copy.
    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wrap = self.wrap;
        let name = t!("Wrap long lines");
        let wrap_button = Button::new("text-wrap")
            .ghost()
            .compact()
            .icon(IconName::TextWrap)
            .selected(wrap)
            .toggled(wrap)
            .tooltip(if wrap {
                t!("Unwrap lines (scroll horizontally)")
            } else {
                name.clone()
            })
            .accessibility_label(name)
            .on_click(cx.listener(|this, _, window, cx| {
                let wrap = !this.wrap;
                this.set_wrap(wrap, window, cx);
            }));
        // All that was read of the text, not only the lines shown.
        let copy = if self.start.whole {
            t!("Copy text to clipboard")
        } else {
            t!("Copy the beginning of the text to clipboard")
        };
        let this = cx.entity();
        let copy_button = CopyButton::new("text-copy", copy, t!("Couldn't copy the text"), move |cx| {
            let this = this.read(cx);
            match this.editing {
                Some(_) => this.text_shown(cx).to_string(),
                None => this.start.text.to_string(),
            }
        });
        corner_tools("text-toolbar", cx)
            .child(wrap_button)
            .child(copy_button)
            .children(self.edit_buttons(cx))
    }
}

impl Previewer for TextPreview {
    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.editor.update(cx, |editor, cx| {
            let offset = editor.scroll_offset();
            let step = editor.input_bounds().size.height * 0.85;
            let y = page.moved(offset.y, step).clamp(end_of(editor), px(0.));
            if y == offset.y {
                return false;
            }
            editor.set_scroll_offset(point(offset.x, y), cx);
            true
        })
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        let editor = self.editor.read(cx);
        let selected = editor.selected_value();
        (!selected.is_empty() || editor.focus_handle(cx).is_focused(window)).then_some(Copyable::Text(selected))
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.select_all(window, cx));
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        Some(Searched::ByBar)
    }

    fn find_with(&mut self, command: FindCommand, _: &mut Window, cx: &mut Context<Self>) {
        let forward = match command {
            FindCommand::Look(typed) => return self.look_for(typed, cx),
            FindCommand::Next => true,
            FindCommand::Previous => false,
        };
        // It was looked for before the text was changed.
        if let Some(search) = &self.search
            && self.editing.as_ref().is_some_and(|editing| editing.search_is_old)
        {
            return self.look_for(search.typed.clone(), cx);
        }
        if let Some(search) = &mut self.search {
            search.matches.step(forward);
            self.show_match(cx);
        }
    }

    fn find_status(&self, _: &App) -> Option<FindStatus> {
        Some(self.search.as_ref()?.matches.status(self.start.is_part()))
    }

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.ask_line(window, cx);
        true
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.read_anew(entry, window, cx);
        true
    }
}

/// How far `editor` scrolls, to the end of its text as it was last laid out: its offset is below zero there.
fn end_of(editor: &EditorState) -> Pixels {
    (editor.input_bounds().size.height - editor.scroll_size().height).min(px(0.))
}

/// The ground `place` of the editor's text is drawn on.
fn marked(place: &Range<usize>, tone: Hsla) -> RangeDecoration {
    RangeDecoration::new(place.clone())
        .with_style(RangeDecorationStyle::Fill)
        .with_color(tone)
}

impl Render for TextPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.unseen.is_some() {
            cx.on_next_frame(window, Self::scroll_to_unseen);
        }
        // What saves a text and ends its changing stays in sight.
        let little = self.room.is_little(cx) && self.editing.is_none();
        // The lines start at the left whatever the window's language is.
        let tools = self.tools(cx);
        // A text that is changed has them above it: the end of its first line would be typed under them.
        let (above, over) = if self.editing.is_some() {
            let row = row().flex_none().justify_end().px(space(3.)).py(space(2.));
            (Some(row.child(tools)), None)
        } else {
            let tools = in_corner(tools, false);
            let over = if little {
                self.room.with_the_pointer(tools, window, cx).into_any_element()
            } else {
                tools.into_any_element()
            };
            (None, Some(over))
        };
        Room::around(col())
            .id("text-preview")
            .test_support()
            .size_full()
            .min_h_0()
            .text_start()
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.on_escape(window, cx)))
            .children(above)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        Editor::new(&self.editor)
                            .readonly(self.editing.is_none())
                            .appearance(false)
                            .bordered(false)
                            .aria_label(self.entry.name.clone())
                            .text_size(rems(0.8125))
                            .size_full(),
                    )
                    .children(over),
            )
            // With little room the line under the text comes with the box for a line, which is in it.
            .children((!little || self.line_box.is_some()).then(|| self.status(cx)))
            .children(self.menu.as_ref().map(|(_, menu)| menu.layer()))
    }
}

#[cfg(test)]
mod tests;
