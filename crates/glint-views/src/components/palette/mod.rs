//! Ctrl+K: commands, and folders by frecency.
//!
//! Type a few letters of a folder you have been to or of a command and Enter takes you there or does it. A setting is
//! found as in Settings' own search, and opens there. Text that looks like a path gets a "Go to" line first. A folder
//! that is open in another tab has a line for that tab too. When nothing matches, the text is read as the person's other
//! keyboards type its keys (`read_as`). Its second list has folders alone: the one that is chosen gets what is selected
//! ([`send_selection`]). [`Palette`] is opened with [`open`] / [`toggle`]; `commands` holds the commands, their ranking
//! and highlights; [`Sources`] finds the editors. It is a dialog of the kit's dialog layer; its keys are bound here, not
//! in `actions::BINDINGS`. A command that does things to files tells the window a
//! [`MenuEvent`](crate::components::menus::MenuEvent) through the menus' host ([`crate::components::menus::run`]); one
//! that only changes the explorer or a setting is a [`commands::Change`].

pub mod commands;
mod keys;
mod searches;
mod select;

#[cfg(test)]
mod tests;

use self::commands::{
    Around, Closed, Command, History, Inputs, Kind, Listing, Look, OtherTab, OtherTabIs, Panes, Preview, Run,
    Selection, Sending, Sidebar, Tiles, View,
};
use self::keys::{PaletteAccept, PaletteAcceptAside, PaletteCancel, PaletteDown, PaletteKeep, PaletteUp};
use self::searches::Searches;
use self::select::Shown;
use crate::aware::{self, Aware};
use crate::components::command_bar::Facts;
use crate::components::menus::{self, can_reselect, custom, tooltip_if_cut};
use crate::components::shortened::width_at;
use crate::components::shown::{choose_tiles, cover};
use crate::components::tab_strip::{glyph_at, glyph_of, name_of};
use crate::components::{disk_usage, preview, read_as};
use crate::explorer::{Destination, Explorer, JobKind, NavOptions, explorer};
use crate::keep::Keep;
use crate::kit::DialogView;
use crate::kit::prelude::*;
use crate::notices::report;
use crate::{actions, dialogs, persistence, state, t, theme};
use glint_model::format::plural_sentence;
use glint_model::keyboard::readings;
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::{HighlightStyle, ScrollStrategy, StyledText, Task, UniformListScrollHandle};
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;

/// How wide the palette is, in rems, and the most that its longest command makes of it: where words are long, one takes half
/// as much room again as in English.
const WIDTH: f32 = 40.;
const WIDEST: f32 = 58.;
/// A command with no more bytes than this has room, in whatever letters it is written.
const SHORT: usize = 60;
/// How far from the top it sits, of the window's height.
const TOP: f32 = 0.12;
/// Rows seen at once before the list scrolls.
const MOST_ROWS: f32 = 11.5;

/// The sizes below are in [`space`]s. What is around the list, and at both ends of a line.
const LIST_PAD: f32 = 1.5;
const LINE_PAD: f32 = 2.;
/// Between a line's picture, its words and its keys.
const LINE_GAP: f32 = 2.;
/// A line's picture, across.
const PICTURE: f32 = 4.5;
/// What the keys keep from the words besides the gap.
const KEYS_APART: f32 = 4.;

/// What the tools of the folder are, read in the background: the editors.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    /// The editors and terminals found on this PC.
    pub openers: Vec<glint_core::openers::Opener>,
}

/// Reads the [`Tools`] for a folder.
pub type ToolsSource = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Tools> + Send>> + Send + Sync>;

/// Where the palette gets what takes work: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// The editors, asked for when the palette opens.
    pub tools: ToolsSource,
    /// What the keys type on each of the person's keyboards, asked for when nothing matches.
    pub keyboards: fn() -> Vec<Vec<String>>,
}

impl Sources {
    /// glint-core's openers, and Windows' keyboards.
    #[must_use]
    pub fn core() -> Self {
        Sources {
            tools: Arc::new(|_| {
                Box::pin(async move {
                    let openers = glint_core::host::async_runtime::spawn(glint_core::openers::openers());
                    Tools {
                        openers: openers.await.ok().and_then(Result::ok).unwrap_or_default(),
                    }
                })
            }),
            keyboards: glint_win::input::keyboards,
        }
    }

    /// Sources that find no editors and no other keyboard, so a test asks nothing of this PC.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn none() -> Self {
        Sources {
            tools: Arc::new(|_| Box::pin(async { Tools::default() })),
            keyboards: Vec::new,
        }
    }
}

/// One line of the list as drawn: a heading, or a result (by its place in the results).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Header(SharedString),
    Item(usize),
}

/// The palette: a search box over a list of results.
pub struct Palette {
    inputs: Inputs,
    sources: Sources,
    /// The labels' names, for the `Label: …` commands, as they were when it opened.
    labels: Vec<String>,
    /// Every folder and command on offer.
    all: Vec<Command>,
    /// What the folder that is chosen gets. While there is something, the list has nothing but folders for it.
    sending: Option<Sending>,
    input: Entity<InputState>,
    /// What the box held when the results were last made.
    query: SharedString,
    searches: Searches,
    /// The lines that select what the text asks for.
    selects: Vec<Command>,
    /// What counts the rows for them, while it does.
    looks_for_rows: Option<Task<()>>,
    /// What they were made for instead, when nothing matched that: how it reads on another of the person's keyboards.
    read_as: Option<SharedString>,
    results: Vec<Command>,
    rows: Vec<Row>,
    /// The highlighted result.
    active: usize,
    scroll: UniformListScrollHandle,
    tools_task: Keep<Task<()>>,
    looks_around: Keep<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Palette {
    /// A palette over `inputs`, its box focused.
    pub fn new(mut inputs: Inputs, sources: Sources, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Type a folder, a path or a command…")));
        let mut subscriptions = vec![cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        })];
        if let Some(aware) = aware::try_shared(cx) {
            subscriptions.push(cx.observe(&aware, |this, _, cx| this.copied_changed(cx)));
            aware.update(cx, Aware::look_at_clipboard);
        }
        // Those that are known, and what has changed about them once that is read.
        let plugins = crate::plugins::known(cx);
        inputs.plugins = plugins.read(cx).plugins().clone();
        subscriptions.push(cx.observe(&plugins, |this, plugins, cx| {
            this.inputs.plugins = plugins.read(cx).plugins().clone();
            this.remake_commands(cx);
            this.look_around(cx);
        }));
        let labels: Vec<String> = state::try_settings(cx)
            .map(|settings| settings.labels.iter().map(|label| label.name.clone()).collect())
            .unwrap_or_default();
        let all = commands::all_with(&inputs, &labels);
        let mut palette = Palette {
            inputs,
            sources,
            labels,
            all,
            sending: None,
            input: input.clone(),
            query: SharedString::default(),
            searches: Searches::default(),
            selects: Vec::new(),
            looks_for_rows: None,
            read_as: None,
            results: Vec::new(),
            rows: Vec::new(),
            active: 0,
            scroll: UniformListScrollHandle::new(),
            tools_task: Keep::default(),
            looks_around: Keep::default(),
            _subscriptions: subscriptions,
        };
        palette.remake_results();
        let tools = palette.ask_tools(cx);
        palette.tools_task.hold(tools);
        palette.look_around(cx);
        crate::plugins::look_again(cx);
        // The dialog layer takes the focus when it opens; the box takes it from there.
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| input.focus(window, cx));
        });
        palette
    }

    /// Reads the editors (each time the palette opens) and adds their commands to the list.
    fn ask_tools(&self, cx: &mut Context<Self>) -> Task<()> {
        // The editors are looked for with the folder's text.
        let asking = (self.sources.tools)(self.inputs.path.text().into_owned());
        cx.spawn(async move |this, cx| {
            let Ok(tools) = glint_core::host::async_runtime::spawn(asking).await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.inputs.openers = tools.openers;
                this.remake_commands(cx);
            })
            .ok();
        })
    }

    /// Looks at what lies around the selected items and the folder shown, when a plugin's command asks for that, and adds
    /// the commands that are for such items to the list.
    fn look_around(&mut self, cx: &mut Context<Self>) {
        let Inputs {
            plugins,
            path,
            chosen_entries: chosen,
            ..
        } = &self.inputs;
        let chosen = crate::plugins::look_around(plugins, || custom::items(chosen), cx);
        let folder = crate::plugins::look_around(plugins, || custom::folder(path.to_path_buf()), cx);
        let looks = chosen.zip(folder).map(|(chosen, folder)| {
            cx.spawn(async move |this, cx| {
                let around = Around {
                    chosen: chosen.await,
                    folder: folder.await,
                };
                this.update(cx, |this, cx| {
                    if this.inputs.around != around {
                        this.inputs.around = around;
                        this.remake_commands(cx);
                    }
                })
                .ok();
            })
        });
        self.looks_around.hold(looks);
    }

    /// The clipboard may have been read: the copied path's command comes or goes.
    fn copied_changed(&mut self, cx: &mut Context<Self>) {
        let copied = copied_path(&self.inputs.path, cx);
        if self.inputs.copied_path != copied {
            self.inputs.copied_path = copied;
            self.remake_commands(cx);
        }
    }

    /// The inputs changed: the commands on offer, made again.
    fn remake_commands(&mut self, cx: &mut Context<Self>) {
        self.all = match &self.sending {
            Some(sending) => sending.folders(&self.inputs),
            None => commands::all_with(&self.inputs, &self.labels),
        };
        self.remake_in_place(cx);
    }

    /// The list becomes the one of the folders that what is selected can go to, with an empty box.
    fn ask_where_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sending = Sending::of(&self.inputs);
        let Some(says) = self.sending_says() else { return };
        self.input.update(cx, |input, cx| {
            input.set_placeholder(says, window, cx);
            input.set_value("", window, cx);
        });
        self.query = SharedString::default();
        self.searches = Searches::default();
        self.look_for_rows(cx);
        self.results.clear();
        self.active = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.remake_commands(cx);
    }

    /// What the box asks for while something goes to the folder that is chosen.
    fn sending_says(&self) -> Option<SharedString> {
        let Sending { paths, kind, .. } = self.sending.as_ref()?;
        let n = paths.len();
        // For translators: in the empty box of a list of folders. The name of the folder is typed there.
        let says = match kind {
            JobKind::Move => plural_sentence(n, "Move {n} item to…", "Move {n} items to…", &[]),
            JobKind::Copy => plural_sentence(n, "Copy {n} item to…", "Copy {n} items to…", &[]),
        };
        Some(says.into())
    }

    /// Makes the results again. The highlight stays on its command, so that one which comes late never gets the Enter meant
    /// for another.
    fn remake_in_place(&mut self, cx: &mut Context<Self>) {
        let highlighted = self.results.get(self.active).map(|command| command.id.clone());
        self.remake_results();
        if let Some(at) = self
            .results
            .iter()
            .position(|command| Some(&command.id) == highlighted.as_ref())
        {
            self.active = at;
        }
        cx.notify();
    }

    /// The text in the box.
    fn text(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    /// The box changed: new results from the top.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text == self.query {
            return;
        }
        self.query = text;
        self.active = 0;
        self.ask_searches(cx);
        self.look_for_rows(cx);
        self.remake_results();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Ranks again for the box's text, keeping the highlight on the same row when it still exists.
    fn remake_results(&mut self) {
        let mut results = match &self.sending {
            Some(sending) => sending.results(&self.all, &self.query),
            None => self.with_selects(commands::results(&self.all, &self.query)),
        };
        // A program's dialog has no Settings, and what is sent goes to a folder.
        if self.sending.is_none() && !self.inputs.in_dialog && !commands::looks_like_path(&self.query) {
            results = commands::with_settings(results, &self.query);
        }
        self.read_as = None;
        if results.is_empty() && !self.searches.have_keyword() {
            let readings = readings(self.query.trim(), &(self.sources.keyboards)());
            if let Some(read) = commands::best_reading(&self.all, &readings) {
                // Without "Go to": that is for a path somebody typed.
                results = commands::rank(&self.all, &read);
                self.read_as = Some(read.into());
            }
        }
        let rows = rows_for(&results, self.query.trim().is_empty() && self.sending.is_none());
        (self.results, self.rows) = self.searches.beside(results, rows);
        self.active = self.active.min(self.results.len().saturating_sub(1));
    }

    /// How wide the palette is: as wide as the longest of its commands needs, so that none is cut in a language with long
    /// words. What is typed changes nothing about it.
    fn width(&self, window: &mut Window, cx: &App) -> Pixels {
        // A little more than the words take, as the letters that were typed are drawn heavier.
        const MORE: f32 = 2.;
        let rem = window.rem_size();
        let spaces = |n: f32| space(n).to_pixels(rem);
        // A dialog is asked for its width before anything says what it is written in.
        let letters = TextStyleRefinement {
            font_family: Some(theme::ui_font(cx)),
            ..TextStyleRefinement::default()
        };
        let longest = window.with_text_style(Some(letters), |window| {
            let line = |command: &Command| {
                let keys = command.shortcut.as_ref();
                let keys = keys.map(|keys| spaces(LINE_GAP + KEYS_APART) + width_at(theme::size::XS, keys, window));
                width_at(theme::size::SM, &command.label, window) + keys.unwrap_or_default()
            };
            let long = |command: &&Command| command.kind == Kind::Action && command.label.len() > SHORT;
            self.all.iter().filter(long).map(line).max()
        });
        let around = spaces(2. * (LIST_PAD + LINE_PAD) + PICTURE + LINE_GAP + MORE);
        (longest.unwrap_or_default() + around).clamp(rems(WIDTH).to_pixels(rem), rems(WIDEST).to_pixels(rem))
    }

    /// The row an item is drawn on.
    fn row_of(&self, item: usize) -> usize {
        self.rows.iter().position(|row| *row == Row::Item(item)).unwrap_or(0)
    }

    /// Moves the highlight `step` results, round the ends.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let n = self.results.len().cast_signed();
        if n == 0 {
            return;
        }
        self.active = (self.active.cast_signed() + step).rem_euclid(n).cast_unsigned();
        self.scroll
            .scroll_to_item(self.row_of(self.active), ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Closes the palette, then does what result `ix` says, or opens its folder in a new tab for `aside`. The keyword of a
    /// search that runs only goes into the box, and the command that asks for a folder shows those. In that list the
    /// folder gets what is selected, copies of it for `aside`.
    fn choose(&mut self, ix: usize, aside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = self.results.get(ix).cloned() else {
            return;
        };
        if let Run::Keyword { plugin, keyword, .. } = &command.run
            && crate::plugins::known(cx).read(cx).runs(plugin)
        {
            let typed = format!("{keyword} ");
            self.input.update(cx, |input, cx| input.set_value(typed, window, cx));
            return self.typed(cx);
        }
        if command.id == commands::SEND_TO_FOLDER {
            return self.ask_where_to(window, cx);
        }
        window.close_dialog(cx);
        // It stays what the palette says while it goes.
        if let Some(Sending { paths, kind, .. }) = &self.sending {
            let to = match command.run {
                Run::Navigate(place) => Destination::Folder(place.to_path_buf()),
                Run::GoTo(text) => Destination::Typed(text),
                _ => return,
            };
            let (paths, kind) = (paths.clone(), if aside { JobKind::Copy } else { *kind });
            return explorer(cx).update(cx, |e, cx| e.send_to(paths, to, kind, cx).detach());
        }
        match command.run {
            Run::Navigate(place) if aside => explorer(cx).update(cx, |e, cx| e.open_in_new_tab(place, cx)),
            run => carry_out(run, window, cx),
        }
    }

    /// One row of the list.
    fn row(&self, row: &Row, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        match row {
            Row::Header(text) => div()
                .h(ROW)
                .flex()
                .items_end()
                .px(space(LINE_PAD))
                .pb(space(1.))
                .text_size(theme::size::XS)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.muted_foreground)
                .child(isolate(text.clone()))
                .into_any_element(),
            Row::Item(item) => self.item(*item, t, cx),
        }
    }

    /// A result's line: its icon and name, the English name that found it or a folder's path, and its keys.
    fn item(&self, item: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(command) = self.results.get(item) else {
            return div().h(ROW).into_any_element();
        };
        let active = item == self.active;
        // A match in the label is highlighted; a folder's path, where the letters must be close together. So must they be
        // in a setting, which is found by words that needn't be in its name.
        let is_setting = matches!(command.run, Run::Setting(_));
        let typed = command
            .found_for
            .as_ref()
            .or(self.read_as.as_ref())
            .unwrap_or(&self.query)
            .clone();
        let highlight = |text: &SharedString, tight: bool| {
            // These say something about the text, and weren't found by it.
            let is_about_it = command.id == "go" || matches!(command.run, Run::Select { .. });
            let ranges: Vec<(Range<usize>, HighlightStyle)> = if is_about_it {
                Vec::new()
            } else {
                commands::highlight_ranges(text, &typed, tight)
                    .into_iter()
                    .map(|range| {
                        (
                            range,
                            HighlightStyle {
                                color: Some(t.primary),
                                font_weight: Some(FontWeight::SEMIBOLD),
                                ..Default::default()
                            },
                        )
                    })
                    .collect()
            };
            StyledText::new(isolated(text)).with_highlights(shift(ranges, text, &isolated(text)))
        };
        // The label and what is said after it share the room between the picture and the keys. A long label is cut short
        // too (not scrolled sideways), once its detail is gone: then its tooltip has all of it.
        let label = highlight(&command.label, is_setting);
        let mut words = row_start().flex_1().min_w_0().gap(space(2.)).child(
            div()
                .id(("palette-label", item))
                .test_support()
                .min_w_0()
                .flex_none()
                .max_w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .tooltip(tooltip_if_cut(isolated(&command.label), &label))
                .child(label),
        );
        let mut line = row_start()
            .id(("palette-item", item))
            .role(Role::ListBoxOption)
            .aria_label(command.label.clone())
            .aria_selected(active)
            // The keyboard stays in the box, so a screen reader has to be told.
            .read_out(active)
            .test_support()
            .h(ROW)
            .w_full()
            .px(space(LINE_PAD))
            .gap(space(LINE_GAP))
            .rounded(theme::size::RADIUS)
            .text_size(theme::size::SM)
            .cursor_pointer()
            .when(active, |this| this.bg(t.accent))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.active != item {
                    this.active = item;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.choose(item, false, window, cx)))
            // As wide for both, so that the names stand under each other.
            .child(
                row()
                    .flex_none()
                    .justify_center()
                    .w(space(PICTURE))
                    .child(picture(command, t, cx)),
            );
        // Found by its English name ("dual" for 双窗格): that name, dimmed after the label, says why.
        let english = commands::found_by_english(command, &typed);
        if let Some(english) = english {
            let english = dimmed(highlight(english, is_setting), t);
            words = words.child(english.id(("palette-english", item)).test_support());
        }
        if let Some(detail) = &command.detail {
            words = words.child(dimmed(highlight(detail, true), t));
        }
        let tab = tab_mark(&command.run);
        if let Some(description) = described(&[english, command.detail.as_ref(), tab.as_ref()]) {
            line = line.aria_description(description);
        }
        line.child(words)
            .children(tab.or_else(|| command.shortcut.clone()).map(|at_the_end| {
                div()
                    .id(("palette-keys", item))
                    .test_support()
                    .flex_none()
                    .ps(KEYS_APART)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(at_the_end)
            }))
            .into_any_element()
    }
}

/// A line's picture: a place has the one it has in the sidebar, and a command its sign.
fn picture(command: &Command, t: &theme::Tokens, cx: &App) -> AnyElement {
    let e = explorer(cx).read(cx);
    let (glyph, place) = match &command.run {
        Run::Navigate(place) | Run::Reopen { place, .. } => (glyph_at(e, place), Some(place)),
        Run::Tab(id) => (glyph_of(e, e.tab(*id)), e.tab(*id).map(|tab| &tab.location)),
        _ => {
            return icon(command.icon)
                .size_4()
                .text_color(t.muted_foreground)
                .into_any_element();
        }
    };
    let across = theme::rem_size(cx) * 1.125;
    glyph.picture(place, across, true, cx).into_any_element()
}

/// A line's second text, dimmed after the name and the first to be cut short: the English name that found a
/// command, a folder's path.
fn dimmed(text: StyledText, t: &theme::Tokens) -> Div {
    div()
        .min_w_0()
        .flex_shrink(1.)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(text)
}

/// What stands at the end of a tab's line.
fn tab_mark(run: &Run) -> Option<SharedString> {
    match run {
        // For translators: beside a folder's name in Ctrl+K. Enter goes to the tab that shows this folder already.
        Run::Tab(_) => Some(t!("Open in a tab")),
        // For translators: beside a folder's name in Ctrl+K. Enter brings back the tab that showed this folder.
        Run::Reopen { .. } => Some(t!("Closed tab")),
        _ => None,
    }
}

/// What a screen reader says after a line's name: those there are of the English name that found it, a folder's path and
/// whether that is a tab's.
fn described(texts: &[Option<&SharedString>]) -> Option<SharedString> {
    let texts: Vec<&SharedString> = texts.iter().copied().flatten().collect();
    match texts.as_slice() {
        [] => None,
        [only] => Some((*only).clone()),
        several => Some(crate::i18n::join(several, crate::i18n::Separator::Dot).into()),
    }
}

/// What the box at the top of the palette and the list's padding take of the cap (a line of text and its border,
/// the list's padding above and below).
const INPUT_BAND: Pixels = px(72.);

/// A row's height: the heading rows are the same, so the list is uniform and scrolls cheaply.
const ROW: Rems = space_const(8.);

/// [`space`] as a constant.
const fn space_const(n: f32) -> Rems {
    rems(n * 0.25)
}

/// `text` for drawing: an Arabic name is its own right-to-left paragraph (see [`isolate`]).
fn isolated(text: &SharedString) -> SharedString {
    isolate(text.clone())
}

/// Highlight ranges of `text` moved to where the same characters are in `drawn` (which [`isolate`] may have
/// wrapped in marks).
fn shift(
    ranges: Vec<(Range<usize>, HighlightStyle)>,
    text: &SharedString,
    drawn: &SharedString,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let by = drawn.len().saturating_sub(text.len()) / 2;
    ranges
        .into_iter()
        .map(|(range, style)| (range.start + by..range.end + by, style))
        .collect()
}

/// The list's lines: before anything's typed, where to go then what to do, each under a heading.
fn rows_for(results: &[Command], empty: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(results.len() + 2);
    for (i, command) in results.iter().enumerate() {
        let new_kind = i == 0 || results[i - 1].kind != command.kind;
        if empty && new_kind {
            rows.push(Row::Header(if command.kind == Kind::Folder {
                t!("Go to")
            } else {
                t!("Commands")
            }));
        }
        rows.push(Row::Item(i));
    }
    rows
}

impl Palette {
    /// The results, as tall as their rows (at most the most rows, and never taller than a menu may be: what doesn't
    /// fit scrolls inside), or the note that nothing matches.
    fn results_list(&self, t: &theme::Tokens, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows.len();
        let list_height = {
            let row = ROW.to_pixels(window.rem_size());
            // The line that says how the text was read is as tall as a row, and so is the one that says what the keys do.
            let lines = usize::from(self.read_as.is_some()) + usize::from(self.may_move());
            let lines = row * glint_model::num::nearest_f32(lines);
            let cap = (menu_max_height(window) - INPUT_BAND - lines).max(row);
            row * rows_in_sight(rows, (cap / row).min(MOST_ROWS))
        };
        if self.results.is_empty() {
            let said = if self.searches.are_asked() || self.looks_for_rows.is_some() {
                t!("Searching…")
            } else {
                t!("Nothing matches “{query}”", query = self.query.trim())
            };
            return div()
                .id("palette-empty")
                .role(Role::Status)
                .aria_label(said.clone())
                .test_support()
                .px(space(3.))
                .py(space(6.))
                .text_center()
                .text_size(theme::size::SM)
                .text_color(t.muted_foreground)
                .child(said)
                .into_any_element();
        }
        uniform_list(
            "palette-results",
            rows,
            cx.processor(|this, range: Range<usize>, _, cx| {
                let t = theme::tokens(cx).clone();
                range
                    .filter_map(|ix| this.rows.get(ix).cloned())
                    .map(|row| this.row(&row, &t, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .h(list_height)
        .into_any_element()
    }

    /// Whether Enter moves what is selected to a folder. Ctrl+Enter does something else then.
    fn may_move(&self) -> bool {
        self.sending
            .as_ref()
            .is_some_and(|sending| sending.kind == JobKind::Move)
    }

    /// The box the person types in, with its icon and the Esc key's cap.
    fn input_band(&self, t: &theme::Tokens) -> impl IntoElement {
        align_row(2.5)
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .child(
                icon(IconName::Search)
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .aria_label(self.sending_says().unwrap_or_else(|| t!("Command or folder"))),
                ),
            )
            .child(
                div()
                    .flex_none()
                    .px(space(1.5))
                    .py(space(0.5))
                    .rounded(theme::size::RADIUS_SM)
                    .border_1()
                    .border_color(t.border)
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child("Esc"),
            )
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let list = self.results_list(&t, window, cx);

        col()
            .id("palette")
            .role(Role::Group)
            .aria_label(t!("Command palette"))
            .test_support()
            .key_context(keys::CONTEXT)
            .size_full()
            .overflow_hidden()
            .text_start()
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteAccept, window, cx| {
                let at = this.active;
                this.choose(at, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PaletteAcceptAside, window, cx| {
                let at = this.active;
                this.choose(at, true, window, cx);
            }))
            .on_action(cx.listener(|_, _: &PaletteCancel, window, cx| window.close_dialog(cx)))
            .on_action(cx.listener(|_, _: &actions::CommandPalette, window, cx| window.close_dialog(cx)))
            // The box keeps the keyboard; the arrows move through the list.
            .on_action(cx.listener(|_, _: &PaletteKeep, _, _| {}))
            .child(self.input_band(&t))
            // Where a heading is while nothing is typed.
            .children(
                self.read_as
                    .as_ref()
                    .map(|read| read_as::line(read, &t).h(ROW).pt(space(2.)).px(space(3.5))),
            )
            .child(
                div()
                    .id("palette-list")
                    .role(Role::ListBox)
                    .aria_label(t!("Results"))
                    .test_support()
                    .p(space(LIST_PAD))
                    .child(list),
            )
            .children(self.may_move().then(|| {
                // For translators: under a list of folders, about the items that are to go to one of them.
                let says = t!("Enter moves them, Ctrl+Enter copies them");
                row_start()
                    .id("palette-foot")
                    .role(Role::Note)
                    .aria_label(says.clone())
                    .test_support()
                    .h(ROW)
                    .px(space(3.5))
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(says)
            }))
    }
}

/// Does what a result says. The palette is already closed, so the keyboard is back where it was.
fn carry_out(run: Run, window: &mut Window, cx: &mut App) {
    match run {
        Run::Navigate(path) => {
            explorer(cx).update(cx, |e, cx| e.navigate(path, NavOptions::default(), cx));
        }
        Run::Tab(id) => explorer(cx).update(cx, |e, cx| e.activate_tab(id, cx)),
        Run::Reopen { id, .. } => explorer(cx).update(cx, |e, cx| e.reopen_closed(id, cx)),
        Run::GoTo(text) => {
            explorer(cx).update(cx, |e, cx| e.go_to(&text, cx).detach());
        }
        // Dispatched once the palette's layer is gone, so the action reaches the view that had the keyboard.
        Run::Action(make) => {
            let action = make();
            window.defer(cx, move |window, cx| dialogs::dispatch(action, window, cx));
        }
        Run::Change(change) => apply(change, window, cx),
        // What a menu item does, told to the window once the palette's layer is gone (a dialog opens over the window).
        Run::Menu(event) => menus::run(event, cx),
        Run::Row(run) => window.defer(cx, |window, cx| match run {
            menus::Run::Command(command) => dialogs::dispatch(command.action(), window, cx),
            run => {
                if let Some(host) = menus::host(cx) {
                    host.update(cx, |host, cx| host.run_hidden(run, window, cx));
                }
            }
        }),
        Run::Select { query, now, add } => {
            explorer(cx).update(cx, |e, cx| e.select_matching(&query, now, add, cx));
        }
        Run::Saved(saved) => {
            explorer(cx).update(cx, |e, cx| e.run_saved_search(saved, cx).detach());
        }
        Run::OpenIn { opener, name, path } => report(
            t!("Couldn't open it in {name}", name = name),
            glint_core::openers::open_in(opener, path),
            window,
            cx,
        ),
        Run::Terminal(folder) => report(
            t!("Couldn't open a terminal"),
            glint_core::shell::open_terminal(folder.to_path_buf()),
            window,
            cx,
        ),
        Run::FileExplorer(folder) => {
            // File Explorer's own "open" verb can take a moment: off the UI thread.
            cx.background_spawn(async move { crate::platform::launch::hand_to_explorer(&[folder.os_text()]) })
                .detach();
        }
        Run::Properties(path) => menus::show_properties(vec![path], window, cx),
        Run::AddRemote => window.defer(cx, dialogs::remote::open_add),
        Run::Undo(step) => explorer(cx).update(cx, |e, cx| e.undo(Some(step), cx).detach()),
        Run::Workspace(what) => window.defer(cx, move |window, cx| {
            use crate::components::sidebar::workspaces as ws;
            match what {
                commands::WorkspaceDo::SaveAs => ws::ask_save_as(window, cx),
                commands::WorkspaceDo::Switch(id) => ws::switch_and_say(window, cx, &id),
                commands::WorkspaceDo::Rename(id) => ws::ask_rename(window, cx, id),
                commands::WorkspaceDo::Delete(id) => ws::ask_delete(window, cx, id),
            }
        }),
        Run::Open(path) => {
            explorer(cx).update(cx, |e, cx| e.open_at(&path, cx).detach());
        }
        Run::Function {
            plugin,
            title,
            function,
        } => window.defer(cx, move |window, cx| {
            dialogs::plugin::lead(*plugin, title, &*function, window, cx);
        }),
        Run::Keyword { plugin, title, .. } => window.defer(cx, move |window, cx| {
            dialogs::plugin::allow(plugin, title, window, cx);
        }),
        // The files are rewritten in their place, and Undo is offered in a notification over the window.
        Run::ToUtf8(paths) => window.defer(cx, move |window, cx| {
            preview::text::convert_to_utf8(paths, None, window, cx).detach();
        }),
        Run::Setting(entry) => window.defer(cx, move |window, cx| {
            use crate::components::settings;
            // A secondary window has no Settings of its own: the main one opens the page.
            if !settings::handed_to_main(window, cx, Some(entry.page.slot())) {
                settings::open_at(window, cx, None).update(cx, |view, cx| view.open_found(entry, window, cx));
            }
        }),
    }
}

/// A [`commands::Change`].
fn apply(change: commands::Change, window: &mut Window, cx: &mut App) {
    use commands::Change as C;
    match change {
        C::CloseOthers(tab) => {
            explorer(cx).update(cx, |e, cx| e.close_other_tabs(tab, cx));
        }
        C::Duplicate(tab) => {
            explorer(cx).update(cx, |e, cx| e.duplicate_tab(tab, cx));
        }
        C::TogglePin(place) => crate::components::sidebar::pins::toggle(&place, window, cx),
        C::Group(by) => {
            explorer(cx).update(cx, |e, cx| e.set_group(by, cx));
        }
        C::Sort(key) => {
            explorer(cx).update(cx, |e, cx| {
                let Some(current) = e.active_tab().map(|tab| tab.sort) else {
                    return;
                };
                if current.key != key {
                    let desc = glint_model::columns::DESCENDING.contains(&key);
                    e.set_sort(glint_model::entries::Sort { key, desc }, cx);
                }
            });
        }
        C::SortOrder(desc) => {
            explorer(cx).update(cx, |e, cx| {
                let Some(current) = e.active_tab().map(|tab| tab.sort) else {
                    return;
                };
                if current.desc != desc {
                    e.set_sort(glint_model::entries::Sort { key: current.key, desc }, cx);
                }
            });
        }
        C::FoldersAt(at) => explorer(cx).update(cx, |e, cx| e.set_folders_at(at, cx)),
        C::Tiles(size) => choose_tiles(size, cx),
        C::Theme(theme) => crate::components::style::keep::choose_mode(theme, cx),
        // Settings opens once the palette's layer is gone.
        C::ChooseWallpaper => window.defer(cx, |window, cx| {
            crate::components::settings::open_at(window, cx, Some("wallpaper"));
        }),
        C::Wallpaper(on) => state::update(cx, |settings| settings.wallpaper.on = on),
        C::NextWallpaper => crate::components::wallpaper::next(cx),
        C::EvenPanes => explorer(cx).update(cx, Explorer::even_out),
        C::PinGroup(group) => crate::components::sidebar::groups::pin(group, cx),
        C::InvertSelection => {
            explorer(cx).update(cx, |e, cx| {
                if let Some(rows) = e.active_tab().map(|tab| tab.rows.clone()) {
                    e.invert_selection(&rows, cx);
                }
            });
        }
        C::SelectGroup => explorer(cx).update(cx, Explorer::select_focused_group),
        C::GetAccess(tab) => {
            explorer(cx).update(cx, |e, cx| e.get_access(Some(tab), cx).detach());
        }
        C::MoveTab(tab) => {
            explorer(cx).update(cx, |e, cx| e.move_tab_to_other_pane(tab, cx));
        }
    }
}

/// Reads what the list is built from: the window's panes and places, what Glint keeps, the settings, and the
/// active tab.
///
/// Takes the app for writing because a list is asked for (File Explorer's New menu kinds start to be read
/// in the background): a kind that has not been read yet shows from the next time the palette opens.
pub fn read_inputs(cx: &mut App) -> Inputs {
    let explorer = explorer(cx);
    let kinds = explorer.update(cx, Explorer::new_kinds);
    let hidden_rows = menus::host(cx).map(|host| host.read(cx).hidden_rows(cx));
    let e = explorer.read(cx);
    let settings = state::settings(cx);
    let kept = persistence::app(cx);
    let inputs = Inputs {
        hidden_rows: hidden_rows.unwrap_or_default(),
        tabs: e.panes().get(e.active_pane()).map_or(0, |pane| pane.tabs.len()),
        other_tabs: other_tabs(e),
        panes: Panes {
            dual: e.is_dual(),
            split: e.is_split(),
            group: Some(e.lead_of(e.active_tab_id()))
                .filter(|&lead| e.set_of(lead).is_some_and(|set| set.pin.is_none())),
            uneven: e.is_uneven(),
        },
        history: History {
            can_reopen: e.can_reopen_tab(),
            ..History::default()
        },
        known: e.known_folders().iter().map(|k| (k.id, k.path.clone())).collect(),
        drives: e.drives().to_vec(),
        other_pane: e.other_pane_folder().map(|(_, folder)| Location::from_path(folder)),
        undo: e.next_undo().map(|(_, what)| what.clone()),
        undo_earlier: e.earlier_steps(),
        redo: e.next_redo().cloned(),
        pair: Facts::read(e, None, settings)
            .pair
            .map(|p| ((p.left, p.left_name), (p.right, p.right_name))),
        new_kinds: kinds.iter().map(|kind| (kind.ext.clone(), kind.name.clone())).collect(),
        custom: settings.custom_commands.clone(),
        pinned: kept.map(|app| app.pinned.clone()).unwrap_or_default(),
        // A program's dialog may not ask for a file, or not for one of this kind.
        pinned_files: kept
            .filter(|_| e.choosing().is_none())
            .map(|app| app.pinned_files.clone())
            .unwrap_or_default(),
        remotes: kept.map(|app| app.remotes.clone()).unwrap_or_default(),
        visits: kept.map(visits).unwrap_or_default(),
        saved_searches: kept.map(|app| app.saved_searches.clone()).unwrap_or_default(),
        workspaces: crate::components::sidebar::workspaces::listed(cx)
            .into_iter()
            .map(|w| (w.id, w.name, w.current))
            .collect(),
        look: Look {
            show_hidden: settings.show_hidden,
            preview: match settings.preview.show_preview_pane {
                false => Preview::Hidden,
                true if preview::can_move(cx) => Preview::At(settings.preview_place),
                true => Preview::Kept,
            },
            sidebar: if settings.rail.opens_on_hover {
                Sidebar::Collapsed
            } else {
                Sidebar::Expanded
            },
            dark: theme::tokens(cx).dark,
            wallpaper: (!settings.wallpaper.pictures.is_empty()).then_some(settings.wallpaper.on),
            wallpapers: crate::components::wallpaper::showing(cx).is_some_and(|showing| showing.of > 1),
        },
        tiles: Tiles {
            size: e.tile_size(None, cx),
            smaller: e.zoomed_size(-1, None, cx),
            bigger: e.zoomed_size(1, None, cx),
        },
        files_on_clipboard: aware::try_shared(cx)
            .is_some_and(|aware| matches!(aware.read(cx).clip(), glint_model::aware::Clip::Files { .. })),
        basket: e.basket().len(),
        copied_path: copied_path(e.current_location(), cx),
        now: glint_model::format::now_ms(),
        openers: Vec::new(),
        in_dialog: e.choosing().is_some(),
        ..Inputs::default()
    };
    match e.active_tab() {
        Some(tab) => with_tab(inputs, e, tab, cx),
        None => inputs,
    }
}

/// The tabs that can be gone to from the one in front, and the closed ones. A window that answers a program's dialog has
/// no other tab.
fn other_tabs(e: &Explorer) -> Vec<OtherTab> {
    if e.choosing().is_some() {
        return Vec::new();
    }
    let came_from = e.came_from();
    let open = e.other_tabs().into_iter().filter_map(|id| e.tab(id));
    let open = open.map(|tab| OtherTab {
        id: tab.id,
        name: name_of(e, Some(tab)),
        place: tab.location.clone(),
        is_folder: tab.find.is_none(),
        is: if came_from == Some(tab.id) {
            OtherTabIs::CameFrom
        } else {
            OtherTabIs::Open
        },
    });
    let closed = e.closed_tabs().filter_map(|(id, folders)| {
        let names: Vec<String> = folders.iter().map(|folder| e.tab_name(folder)).collect();
        Some(OtherTab {
            id,
            name: crate::i18n::list(&names),
            place: (*folders.first()?).clone(),
            is_folder: folders.len() == 1,
            is: OtherTabIs::Closed,
        })
    });
    open.chain(closed).collect()
}

/// The path on the clipboard, when it leads somewhere else than `shown`.
fn copied_path(shown: &Location, cx: &App) -> Option<String> {
    let aware = aware::try_shared(cx)?;
    aware.read(cx).copied_path(shown).map(str::to_string)
}

/// `inputs` with what the list reads from the active tab: its place, how it lists and shows its folder, where it
/// can go, and what is selected in it.
fn with_tab(inputs: Inputs, e: &Explorer, tab: &crate::explorer::Tab, cx: &App) -> Inputs {
    let no_access = tab.no_access();
    let archive = tab.archive();
    let chosen = tab.rows.chosen(&tab.selection);
    Inputs {
        tab: Some(tab.id),
        path: tab.location.clone(),
        listing: Listing {
            finding: tab.find.is_some(),
            in_archive: archive.is_some(),
            flat: e.is_flat(tab.id),
        },
        adds_files: archive.is_some() && e.adds_to_archive(&tab.location.to_path_buf()),
        view: View {
            can_flat: e.can_flatten(tab.id),
            mode: tab.view,
            size_sorts: if tab.says_on_disk(state::settings(cx)) {
                &[
                    glint_model::entries::SortKey::Size,
                    glint_model::entries::SortKey::OnDisk,
                ]
            } else {
                View::default().size_sorts
            },
            media_sorts: tab.rows.media_sorts(),
            folders_at: tab.place_of_folders(),
            mapped: disk_usage::shows(cx, tab.id),
            covered: cover(tab.id, cx).is_some(),
        },
        closed: Closed {
            shut: no_access.is_some(),
            unlisted: no_access.is_some() && tab.shared_entries().is_none(),
            can_get_access: no_access.is_some_and(|n| !n.remote && !n.refused),
        },
        history: History {
            can_back: !tab.back.is_empty(),
            can_forward: !tab.forward.is_empty(),
            ..inputs.history
        },
        selection: Selection {
            chosen: !chosen.is_empty(),
            focused: tab.selection.focus().is_some(),
            groups: tab.rows.is_grouped(),
            can_reselect: can_reselect(tab, cx),
        },
        comes_apart: match chosen[..] {
            [only] if e.can_take_out(only) => Some(only.clone()),
            _ => None,
        },
        chosen_entries: chosen.into_iter().cloned().collect(),
        selected: tab.selected_paths(),
        shown: Shown {
            rows: tab.rows.clone(),
            marks: tab.row_marks().cloned(),
            selection: tab.selection.clone(),
        },
        // The commands' events carry the focused item's path as text.
        focus_path: tab.selection.focus().map(into_text),
        archive_outer: archive.map(|a| a.outer.clone()),
        archive_top: archive.and_then(|archive| {
            // At the top of an archive on disk, not of one inside another.
            (tab.location.same(&archive.path) && archive.path.same(&Location::from_path(&archive.outer))).then(|| {
                commands::ArchiveTop {
                    outer: archive.outer.clone(),
                    single_file: glint_model::archives::SINGLE_FILE.contains(&archive.format),
                }
            })
        }),
        ..inputs
    }
}

/// The folders used, each with its place: a visit is kept under its folder's map key, which holds the units of a
/// name that isn't valid Unicode.
fn visits(app: &glint_model::store::AppState) -> Vec<(Location, glint_model::rank::Visit)> {
    app.visits
        .iter()
        .map(|(key, visit)| (Location::from_map_key(key), *visit))
        .collect()
}

/// Whether the palette is showing in `window`.
pub fn is_open(window: &mut Window, cx: &mut App) -> bool {
    DialogView::<Palette>::is_showing(window, cx)
}

/// Opens the palette over `window` (Ctrl+K), listing what applies to the active tab. Does nothing if it's
/// already open.
pub fn open(window: &mut Window, cx: &mut App) {
    open_with(window, cx, Sources::core());
}

/// Types `text` into the open palette's box, as a person would.
#[cfg(any(test, feature = "test-support"))]
pub fn type_query(text: &str, window: &mut Window, cx: &mut App) {
    let Some(palette) = DialogView::<Palette>::get(cx) else {
        return;
    };
    let input = palette.read(cx).input.clone();
    input.update(cx, |input, cx| input.set_value(text.to_string(), window, cx));
    palette.update(cx, Palette::typed);
}

/// Opens the palette when it's closed, closes it when it's open (the Ctrl+K action).
pub fn toggle(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        window.close_dialog(cx);
    } else {
        open(window, cx);
    }
}

/// Opens the palette on the folders that what is selected can be moved or copied to (Ctrl+Shift+S). With nothing selected
/// that could go anywhere, nothing happens.
pub fn send_selection(window: &mut Window, cx: &mut App) {
    if is_open(window, cx) {
        return;
    }
    let inputs = read_inputs(cx);
    if Sending::of(&inputs).is_some() {
        let palette = show(inputs, Sources::core(), window, cx);
        palette.update(cx, |palette, cx| palette.ask_where_to(window, cx));
    }
}

/// [`open`] with sources of your own (tests).
pub fn open_with(window: &mut Window, cx: &mut App, sources: Sources) {
    if !is_open(window, cx) {
        let inputs = read_inputs(cx);
        show(inputs, sources, window, cx);
    }
}

fn show(inputs: Inputs, sources: Sources, window: &mut Window, cx: &mut App) -> Entity<Palette> {
    keys::ensure_bound(cx);
    let view = cx.new(|cx| Palette::new(inputs, sources, window, cx));
    DialogView::set(&view, cx);
    let top = window.viewport_size().height * TOP;
    let palette = view.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        dialog
            .w(view.read(cx).width(window, cx))
            .margin_top(top)
            .close_button(false)
            .p_0()
            // As tall as what is in it, which can be one row.
            .min_h_0()
            .child(view.clone())
    });
    palette
}
