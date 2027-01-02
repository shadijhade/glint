//! Settings.
//!
//! A dialog of the window's dialog layer: a side list with a search box over its pages in groups, and one page at a
//! time on the right. It opens on the Overview; [`open_at`] shows it, or opens the page with a section
//! (`"settings-about"`, where an update installs). Wire it to `actions::OpenSettings`.
//!
//! Every control reads `state::settings(cx)` and writes through `state::update`, so the app reacts and saves by
//! itself. Settings keeps only what is being typed and what core said last. The pieces are in [`widgets`],
//! [`pattern`], [`instant`], [`tools`], [`integration`], [`transfer`], `general.rs` and `backend`, the calls to
//! core and Windows' dialogs (a fake in the tests). The app makes About, through [`AboutSlot`].

mod appearance;
mod backend;
mod cleanup;
pub(crate) mod custom_menu;
pub mod everything;
mod file_dialogs;
mod files;
mod frame;
mod general;
pub mod instant;
pub mod integration;
mod keyboard;
pub(crate) mod labels;
mod language;
pub(crate) mod level;
pub(crate) mod menu_rows;
pub(crate) mod mixer;
mod overview;
pub mod pages;
pub mod pattern;
pub(crate) mod picture;
mod plugins;
mod row_heights;
mod shortcut;
pub(crate) mod text;
mod themes;
/// The shortcuts Settings offers for Quick search, for the test that keeps the window's own keys off them.
#[cfg(test)]
pub(crate) use shortcut::PRESETS as QUICK_SHORTCUT_PRESETS;
pub mod tools;
pub mod transfer;
mod wallpaper;
pub mod widgets;

#[cfg(any(test, feature = "test-support"))]
pub mod tests;
#[cfg(test)]
mod tests_cleanup;
#[cfg(test)]
mod tests_custom_menu;
#[cfg(test)]
mod tests_general;
#[cfg(test)]
mod tests_keyboard;
#[cfg(test)]
mod tests_labels;
#[cfg(test)]
mod tests_language;
#[cfg(test)]
mod tests_look;
#[cfg(test)]
mod tests_menu_rows;
#[cfg(test)]
mod tests_moved;
#[cfg(test)]
mod tests_plugins;
#[cfg(test)]
mod tests_services;

pub use backend::{Backend, CoreBackend, Fetch, Fut, IndexInfo};
pub use pages::Page;
pub(crate) use widgets::side_names;

use crate::components::miniature::SHAPE;
use crate::components::moved::{Moved, Moves, moving};
use crate::components::style::rows::Knobs;
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::theme::{Region, region};
use crate::{core_bridge, dialogs, persistence, state, t, theme};
use glint_core::openers::Opener;
use glint_model::store::{AppState, Settings};
use language::LanguageList;
use pattern::{PatternEditor, Which};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The section Settings opens at to show About, where an update installs.
pub const ABOUT: &str = "settings-about";

/// Makes Settings' About panel from the backend and whether this is the Microsoft Store's copy (no slot, no About).
pub struct AboutSlot(pub fn(Arc<dyn Backend>, bool, &mut App) -> AnyView);

impl Global for AboutSlot {}

/// How long a row search opened stays marked.
const MARKED_FOR: Duration = Duration::from_millis(2600);
/// How long the mark takes to go out, at the end of that.
const MARK_FADES: Duration = theme::motion::SLOW;
/// How long a section that was asked for is kept at the top of its page while the page settles.
const SECTION_HELD: Duration = Duration::from_millis(600);

/// The open Settings, so a second request doesn't stack another on it.
struct Open(WeakEntity<SettingsView>);

impl Global for Open {}

/// The shortcut another app was last said to hold ([`tell_quick_taken`]), for a Settings opened afterwards.
#[derive(Default)]
struct QuickTaken(Option<String>);

impl Global for QuickTaken {}

/// Says that another app holds the quick search shortcut `shortcut` (`None`: it is free now, or none is asked
/// for): the open Settings view's Shortcut row and Overview warn about it, and so do those of one opened later. Call it
/// where `platform::tray::set_hotkey` fails or succeeds.
pub fn tell_quick_taken(shortcut: Option<String>, cx: &mut App) {
    cx.set_global(QuickTaken(shortcut.clone()));
    if let Some(open) = cx.try_global::<Open>().and_then(|open| open.0.upgrade()) {
        open.update(cx, |view, cx| view.set_quick_taken(shortcut, cx));
    }
}

/// Changes the saved state, and hands what changed to the models that keep a copy of their part of it
/// ([`persistence::hand_to_keepers`]): the explorer (the folders Ctrl+K ranks and each folder's own view) and the
/// tags (the ones used lately). Settings changes those parts through this alone.
pub(crate) fn update_kept(cx: &mut App, change: impl FnOnce(&mut AppState)) {
    let tags_before = persistence::recent_tags(cx);
    persistence::update_app(cx, change);
    persistence::hand_to_keepers(cx, &tags_before);
}

/// Puts `after` in the place of a part of the settings, the one that `part` finds, and says `said` with an Undo, the
/// button `id`. What that gives back is what `back` makes of the part as it was put, as it was before and as it is then.
pub fn change_with_undo<T: Clone + Default + 'static>(
    id: &'static str,
    said: SharedString,
    part: fn(&mut Settings) -> &mut T,
    after: T,
    back: fn(&T, &T, &T) -> T,
    window: &mut Window,
    cx: &mut App,
) {
    let (put, mut before) = (after.clone(), T::default());
    state::update(cx, |settings| before = std::mem::replace(part(settings), after));
    window.push_notification(
        Notification::success(said)
            .action(move |_, _, cx| {
                let (put, before) = (put.clone(), before.clone());
                Button::new(id)
                    .label(t!("Undo"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        state::update(cx, |settings| {
                            let part = part(settings);
                            *part = back(&put, &before, part);
                        });
                        this.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
}

/// Settings: the side list, and the page shown.
pub struct SettingsView {
    pub(crate) backend: Arc<dyn Backend>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// The list of pages: Tab stops at it once, and the arrows go from page to page.
    pages: FocusHandle,
    /// The page shown.
    page: Page,
    /// The list of pages.
    side_scroll: ScrollHandle,
    /// The page's name is to be brought into view there.
    reveal_page: bool,
    /// The sections the page drew last, in order (their positions in the scrolling column).
    order: Vec<&'static str>,
    /// A section asked for, scrolled to once its page has drawn it.
    pending_section: Option<String>,
    /// The section just scrolled to, and until when it is kept at the top: what is above it is still finding its
    /// height in those first moments (rows that come once the PC has answered), and would push it away.
    held_section: Option<(String, Instant)>,
    /// The search box; while it holds words, what they find shows instead of the page.
    pub(crate) search: Entity<InputState>,
    /// Until when the row search opened stays marked; it's scrolled into view once drawn.
    marked_until: Option<Instant>,
    reveal_mark: bool,
    /// A shortcut another app holds, when the tray could not take it.
    // Told by whoever registers the hotkey, through [`tell_quick_taken`] (the open view hears it at once; a Settings
    // opened later starts with what was last said).
    quick_taken: Option<String>,
    // What is typed.
    pub(crate) editor_path: Entity<InputState>,
    pub(crate) shortcut_box: Entity<InputState>,
    pub(crate) shortcut_error: Option<SharedString>,
    // The parts that talk to the PC.
    language: LanguageList,
    pub(crate) find_exclusions: Entity<PatternEditor>,
    pub(crate) exclusions: Entity<PatternEditor>,
    pub(crate) quick_renames: Entity<PatternEditor>,
    pub(crate) quick_folders: Entity<PatternEditor>,
    pub(crate) icon_types: Entity<PatternEditor>,
    pub(crate) custom_menu: Entity<custom_menu::CommandRows>,
    pub(crate) menu_rows: Entity<menu_rows::MenuRowList>,
    pub(crate) keyboard: Entity<keyboard::ShortcutRows>,
    pub(crate) text: Entity<text::TextPanel>,
    /// The sections about Glint's look that were on screen, by their names.
    knobs: HashMap<&'static str, Entity<Knobs>>,
    /// The levels of how high rows are, once they were on screen.
    row_heights: Option<row_heights::Levels>,
    /// What "Remove all" took out of the lists, by the names of their buttons.
    emptied: HashMap<&'static str, Vec<String>>,
    /// How many files Glint's own list of recent files has. `None` until it was read, for the page that says so.
    recent_files: Option<usize>,
    pub(crate) themes: Entity<themes::ThemesPanel>,
    pub(crate) wallpaper: Entity<wallpaper::WallpaperPanel>,
    pub(crate) instant: Entity<instant::InstantSearch>,
    pub(crate) everything: Entity<everything::EverythingCard>,
    pub(crate) tools: Entity<tools::Tools>,
    pub(crate) integration: Entity<integration::FileExplorerRows>,
    pub about: Option<AnyView>,
    pub(crate) editors: Vec<Opener>,
    /// Where they were dragged to, and how large they were pulled.
    moved: Moved,
    _subscriptions: Vec<Subscription>,
}

impl Moves for SettingsView {
    fn moved(&self) -> &Moved {
        &self.moved
    }

    fn moved_mut(&mut self) -> &mut Moved {
        &mut self.moved
    }

    /// As large as the window leaves room for, and 58 rem wide and 48 high at the most.
    fn usual_size(window: &Window, cx: &App) -> Size<Pixels> {
        let (room, rem) = (window.viewport_size(), theme::rem_size(cx));
        size((room.width * 0.92).min(rem * 58.), (room.height * 0.88).min(rem * 48.))
    }
}

impl SettingsView {
    /// The button that empties the list of the settings that `list` finds, which has nothing in it when `is_empty`. The one
    /// that puts back what was taken out then stands in its place, under the same name, so the keyboard stays on it.
    fn remove_all(
        &self,
        name: &'static str,
        is_empty: bool,
        list: fn(&mut Settings) -> &mut Vec<String>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The second click of a double-click was for the button that was there before.
        let button = if !is_empty {
            widgets::quiet_button(name, t!("Remove all")).on_click(cx.listener(
                move |this, event: &ClickEvent, _, cx| {
                    if event.click_count() == 1 {
                        state::update(cx, |settings| {
                            this.emptied.insert(name, std::mem::take(list(settings)));
                        });
                    }
                },
            ))
        } else if self.emptied.contains_key(name) {
            widgets::quiet_button(name, t!("Undo")).on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() == 1
                    && let Some(taken) = this.emptied.remove(name)
                {
                    state::update(cx, |settings| *list(settings) = taken);
                }
            }))
        } else {
            return None;
        };
        Some(button.into_any_element())
    }

    /// The editor of the list that `which` names.
    fn editor(which: Which, window: &mut Window, cx: &mut Context<Self>) -> Entity<PatternEditor> {
        cx.new(|cx| PatternEditor::new(which, window, cx))
    }

    /// The settings' parts that are views of their own: instant search, the tools, File Explorer's rows and About.
    fn panels(
        backend: &Arc<dyn Backend>,
        store: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (
        Entity<instant::InstantSearch>,
        Entity<tools::Tools>,
        Entity<integration::FileExplorerRows>,
        Option<AnyView>,
    ) {
        let instant = {
            let backend = backend.clone();
            cx.new(|cx| instant::InstantSearch::new(backend, store, window, cx))
        };
        let tools = {
            let backend = backend.clone();
            cx.new(|cx| tools::Tools::new(backend, cx))
        };
        let integration = {
            let backend = backend.clone();
            cx.new(|cx| integration::FileExplorerRows::new(backend, window, cx))
        };
        let about = cx
            .try_global::<AboutSlot>()
            .map(|slot| slot.0)
            .map(|make| make(backend.clone(), store, cx));
        (instant, tools, integration, about)
    }

    /// Settings over `backend`, on the page with `section` ("settings-about") or the Overview. `store` is whether this
    /// is the Microsoft Store's copy.
    pub fn new(
        backend: Arc<dyn Backend>,
        store: bool,
        section: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = state::settings(cx).clone();
        #[expect(clippy::disallowed_methods, reason = "the box shows the editor's path as text")]
        let editor = settings.editor_path.to_string_lossy().into_owned();
        let editor_path = cx.new(|cx| text_box(|| t!("A program's name or path"), window, cx).default_value(editor));
        let shortcut_box = cx.new(|cx| text_box(|| t!("Another shortcut, e.g. Ctrl+Alt+K"), window, cx));
        let search = cx.new(|cx| text_box(|| t!("Search settings"), window, cx));

        let (instant, tools, integration, about) = Self::panels(&backend, store, window, cx);
        let everything = cx.new(|cx| everything::EverythingCard::new(backend.clone(), window, cx));
        let text = cx.new(|cx| text::TextPanel::new(&backend, window, cx));
        let scroll = ScrollHandle::new();
        let themes = cx.new(|cx| themes::ThemesPanel::new(&backend, cx));

        let subscriptions = vec![
            // What is typed goes to the settings as it is typed; a change from elsewhere (Reset, an import)
            // comes back into the boxes.
            Self::bind(&editor_path, |s| &s.editor_path, |s, v| s.editor_path = v, window, cx),
            cx.subscribe_in(
                &shortcut_box,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.set_custom_shortcut(window, cx),
                    InputEvent::Change => {
                        this.shortcut_error = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| match event {
                // Enter opens what comes first.
                InputEvent::PressEnter { .. } => {
                    let query = this.search.read(cx).value().to_string();
                    if let Some(first) = pages::find(&query).first() {
                        this.open_found(first, window, cx);
                    }
                }
                InputEvent::Change => {
                    this.scroll.set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }
                _ => {}
            }),
            escape_clears(&search, cx),
            cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
                this.sync_inputs(window, cx);
                cx.notify();
            }),
            cx.observe_global::<persistence::Persistence>(|_, cx| cx.notify()),
            cx.observe(&tools, |_, _, cx| cx.notify()),
            cx.observe(&instant, |_, _, cx| cx.notify()),
            cx.observe(&everything, |_, _, cx| cx.notify()),
            cx.observe(&integration, |_, _, cx| cx.notify()),
        ];
        widgets::mark(None);

        let mut this = Self {
            backend,
            scroll: scroll.clone(),
            focus: cx.focus_handle(),
            pages: cx.focus_handle().tab_stop(true),
            page: section.and_then(Page::of_section).unwrap_or(Page::Overview),
            side_scroll: ScrollHandle::new(),
            reveal_page: true,
            order: Vec::new(),
            pending_section: section.map(str::to_string),
            held_section: None,
            search,
            marked_until: None,
            reveal_mark: false,
            quick_taken: cx.try_global::<QuickTaken>().and_then(|taken| taken.0.clone()),
            editor_path,
            shortcut_box,
            shortcut_error: None,
            language: LanguageList::new(window, cx),
            find_exclusions: Self::editor(Which::FindExclusions, window, cx),
            exclusions: Self::editor(Which::TextExclusions, window, cx),
            quick_renames: Self::editor(Which::QuickRenames, window, cx),
            quick_folders: Self::editor(Which::QuickFolders, window, cx),
            icon_types: Self::editor(Which::IconTypes, window, cx),
            custom_menu: cx.new(|cx| custom_menu::CommandRows::new(scroll.clone(), window, cx)),
            menu_rows: cx.new(|cx| {
                let is_asked_for = section.is_some_and(menu_rows::is_section);
                menu_rows::MenuRowList::new(scroll.clone(), is_asked_for, cx)
            }),
            keyboard: cx.new(|cx| keyboard::ShortcutRows::new(scroll, window, cx)),
            text,
            knobs: HashMap::new(),
            row_heights: None,
            emptied: HashMap::new(),
            recent_files: None,
            themes,
            wallpaper: cx.new(wallpaper::WallpaperPanel::new),
            instant,
            everything,
            tools,
            integration,
            about,
            editors: Vec::new(),
            moved: Moved::default(),
            _subscriptions: subscriptions,
        };
        this.load_editors(window, cx);
        this.count_recent(cx);
        this
    }

    /// Ties an input to a path setting: typing writes it. Returns the subscription.
    fn bind(
        input: &Entity<InputState>,
        get: fn(&Settings) -> &Path,
        set: fn(&mut Settings, PathBuf),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe_in(input, window, move |_, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = input.read(cx).value().to_string();
                if get(state::settings(cx)).as_os_str() != typed.as_str() {
                    state::update(cx, |settings| set(settings, typed.into()));
                }
            }
        })
    }

    /// Puts the settings' text back in the boxes when the settings changed from elsewhere. What "Remove all" took out of a
    /// list isn't for one that has had something in it since.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = state::settings(cx);
        let is_filled = [
            (general::REMOVE_ALL, !settings.exclusions.is_empty()),
            (cleanup::REMOVE_ALL, !settings.cleanup.keep.is_empty()),
        ];
        self.emptied.retain(|name, _| !is_filled.contains(&(*name, true)));
        #[expect(clippy::disallowed_methods, reason = "the box shows the editor's path as text")]
        let now = state::settings(cx).editor_path.to_string_lossy().into_owned();
        if self.editor_path.read(cx).value().as_ref() != now.as_str() {
            self.editor_path
                .update(cx, |input, cx| input.set_value(now, window, cx));
        }
    }

    /// Looks for the editors to open files with.
    fn load_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editors = self.backend.openers();
        cx.spawn_in(window, async move |this, cx| {
            let editors = editors.await;
            this.update(cx, |this, cx| {
                this.editors = editors
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|o| !o.terminal)
                    .collect();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Says which shortcut another app holds, so the Shortcut row and the Overview warn about it.
    pub fn set_quick_taken(&mut self, shortcut: Option<String>, cx: &mut Context<Self>) {
        self.quick_taken = shortcut;
        cx.notify();
    }

    /// The shortcut another app holds, when told.
    #[cfg(test)]
    #[must_use]
    pub fn quick_taken(&self) -> Option<&str> {
        self.quick_taken.as_deref()
    }

    /// The shortcut typed in the custom box, if it is one the tray can register; otherwise why not.
    pub(crate) fn set_custom_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.shortcut_box.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        match shortcut::check(&typed) {
            Ok(shortcut) => {
                self.shortcut_error = None;
                state::update(cx, |settings| settings.quick_shortcut = Some(shortcut));
                self.shortcut_box
                    .update(cx, |input, cx| input.set_value("", window, cx));
            }
            Err(error) => self.shortcut_error = Some(error),
        }
        cx.notify();
    }

    /// The page shown.
    #[cfg(test)]
    #[must_use]
    pub fn page(&self) -> Page {
        self.page
    }

    /// The sections the page shows now, in order.
    #[cfg(test)]
    #[must_use]
    pub fn sections(&self) -> &[&'static str] {
        &self.order
    }

    /// Every section of every page, in the side list's order.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn all_sections() -> Vec<&'static str> {
        Page::ALL
            .iter()
            .flat_map(|page| page.sections().iter().copied())
            .collect()
    }

    /// Shows `page` from its top; a search under way is put away.
    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.end_search(window, cx);
        self.go(page, cx);
    }

    /// Empties the search box: what it found stands in the page's place.
    fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.search.read(cx).value().is_empty() {
            self.search.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    /// Keys in the list of pages: the arrows open the next page or the one before, Home and End the first and the last.
    /// Enter opens the page that the ring is on, for when what a search found stands in its place.
    fn page_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = Page::ALL.iter().position(|page| *page == self.page).unwrap_or_default();
        let to = match event.keystroke.key.as_str() {
            "down" => (at + 1).min(Page::ALL.len() - 1),
            "up" => at.saturating_sub(1),
            "home" => 0,
            "end" => Page::ALL.len() - 1,
            "enter" | "space" => at,
            _ => return,
        };
        if let Some(page) = Page::ALL.get(to) {
            self.show_page(*page, window, cx);
        }
        cx.stop_propagation();
    }

    fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.held_section = None;
        if self.page != page {
            self.page = page;
            self.reveal_page = true;
            self.order.clear();
            widgets::mark(None);
            self.marked_until = None;
            self.count_recent(cx);
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    /// Opens the page with `section` ("settings-about" or "about") and scrolls it to the top.
    pub fn scroll_to(&mut self, section: &str, cx: &mut Context<Self>) {
        let Some(page) = Page::of_section(section) else {
            return;
        };
        if menu_rows::is_section(section) {
            self.menu_rows.update(cx, menu_rows::MenuRowList::unfold);
        }
        if page != self.page {
            self.go(page, cx);
            self.pending_section = Some(section.to_string());
            return;
        }
        self.put_at_top(section);
        // Kept there while the page settles: asked again at each draw until then, and at two draws of its own.
        self.held_section = Some((section.to_string(), Instant::now() + SECTION_HELD));
        for after in [SECTION_HELD / 3, SECTION_HELD] {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// Scrolls the page so `section` starts at its top.
    fn put_at_top(&self, section: &str) {
        let slot = section.strip_prefix("settings-").unwrap_or(section);
        match self.order.iter().position(|s| *s == slot) {
            Some(0) | None => self.scroll.set_offset(point(px(0.), px(0.))),
            Some(at) => self.scroll.scroll_to_top_of_item(at),
        }
    }

    /// Opens what search found: its page, the search put away, its row marked and scrolled into view.
    pub(crate) fn open_found(&mut self, found: &pages::Entry, window: &mut Window, cx: &mut Context<Self>) {
        self.show_page(found.page, window, cx);
        // A row is drawn with its name in the interface's language. In the place of one that is about a hidden part of the
        // window there is the switch that hides it.
        let name = crate::i18n::translate(found.label);
        let switch = appearance::hiding(&name, state::settings(cx).hides);
        widgets::mark(Some(switch.unwrap_or(name)));
        self.marked_until = Some(Instant::now() + MARKED_FOR);
        self.reveal_mark = true;
        // A frame when the mark starts to go out (the page draws the rest of them), and one when it has gone.
        for (after, gone) in [(MARKED_FOR.saturating_sub(MARK_FADES), false), (MARKED_FOR, true)] {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |this, cx| {
                    if gone && this.marked_until.is_some_and(|until| until <= Instant::now()) {
                        this.marked_until = None;
                        widgets::mark(None);
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    /// How much of the mark is left at `now`, of one: all of it until its last moment, over which it goes out.
    /// `still` (motion reduced): all of it until it is gone.
    fn mark_left(until: Option<Instant>, now: Instant, still: bool) -> f32 {
        match until {
            Some(until) if !still => {
                (until.saturating_duration_since(now).as_secs_f32() / MARK_FADES.as_secs_f32()).min(1.)
            }
            _ => 1.,
        }
    }

    /// Tells the rows how much of the mark is left, and asks for the next frame while it goes out.
    fn dim_mark(&self, window: &Window, cx: &App) {
        let left = Self::mark_left(self.marked_until, Instant::now(), cx.reduce_motion());
        widgets::mark_left(left);
        if left < 1. {
            window.request_animation_frame();
        }
    }

    /// Moves the page by `dy` pixels (negative: up), as far as it goes.
    pub fn scroll_by(&self, dy: Pixels) {
        let max = self.scroll.max_offset().y;
        let mut offset = self.scroll.offset();
        offset.y = (offset.y - dy).max(-max).min(px(0.));
        self.scroll.set_offset(offset);
    }

    /// How far the page is scrolled (zero or negative).
    #[cfg(test)]
    #[must_use]
    pub fn scroll_offset(&self) -> Point<Pixels> {
        self.scroll.offset()
    }

    /// The page marked on the left, by its id.
    #[cfg(test)]
    #[must_use]
    pub fn current_section_name(&self) -> &'static str {
        self.page.slot()
    }

    /// Scrolls the row search marked into view once it has been drawn: a third of the way down the page.
    fn reveal_marked(&mut self, cx: &mut Context<Self>) {
        if !self.reveal_mark {
            return;
        }
        let Some(row) = widgets::marked_at() else {
            // Not drawn yet: next frame, while the mark lasts. A page found by its own name may have no such row.
            self.reveal_mark = self.marked_until.is_some();
            if self.reveal_mark {
                cx.notify();
            }
            return;
        };
        self.reveal_mark = false;
        let body = self.scroll.bounds();
        if row.top() >= body.top() && row.bottom() <= body.bottom() {
            return;
        }
        let max = self.scroll.max_offset().y;
        let mut offset = self.scroll.offset();
        offset.y = (offset.y - (row.top() - body.top() - body.size.height / 3.))
            .max(-max)
            .min(px(0.));
        self.scroll.set_offset(offset);
        cx.notify();
    }
}

/// Less wide than so many rem, Settings have only the signs of their pages in the list.
const NARROW: f32 = 44.;

impl SettingsView {
    /// How wide the picture of the window is that stays over the page *Layout* while that scrolls, so that each change is
    /// seen in it ([#206](https://github.com/shadijhade/glint/issues/206)). None where Settings are too low for both: it is
    /// a part of the page there.
    fn kept_picture(&self, window: &Window, cx: &App) -> Option<Pixels> {
        /// How low Settings can be for it, in rem.
        const LOWEST: f32 = 30.;
        /// How much of their height it has.
        const HIGH: f32 = 0.3;
        let height = self.size(window, cx).height;
        (height >= theme::rem_size(cx) * LOWEST).then(|| height * (HIGH / SHAPE))
    }

    /// The sections of the page on screen, each arriving with it, and the order they are in.
    fn page_body(&mut self, window: &mut Window, t: &theme::Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body: Vec<AnyElement> = Vec::new();
        self.order.clear();
        for slot in self.page.sections() {
            let section = if *slot == Page::Overview.slot() {
                Some(self.overview(t, cx))
            } else {
                self.section_of(slot, window, t, cx)
            };
            if let Some(section) = section {
                self.order.push(slot);
                let section = div().w_full().flex_none().child(section);
                // By its own name, not its place in the page: the sections of the page opened next are others,
                // and arrive, where the ones in the same places would be taken for these.
                body.push(arrives(
                    widgets::id(&["settings-section-in", slot]),
                    section,
                    Arrival::from(0., 6.),
                ));
            }
        }
        body
    }

    /// The part of the page that scrolls, and moves by the keyboard.
    fn page_scroll(&self, body: Vec<AnyElement>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // The scrollbar is this one's, not the page's own: it would scroll away with the page.
        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(follows_keyboard(
                &self.scroll,
                cx.entity_id(),
                col()
                    .id("settings-body")
                    .role(Role::Group)
                    .aria_label(t!("Settings page"))
                    .test_support()
                    .track_focus(&self.focus)
                    .key_context("SettingsBody")
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        let page = this.scroll.bounds().size.height - px(40.);
                        let step = match event.keystroke.key.as_str() {
                            "pagedown" => page,
                            "pageup" => -page,
                            "down" => px(48.),
                            "up" => px(-48.),
                            "home" => px(-1.0e6),
                            "end" => px(1.0e6),
                            _ => return,
                        };
                        this.scroll_by(step);
                        cx.notify();
                    }))
                    .size_full()
                    .px(space(frame::PAGE_PAD))
                    .pt(space(1.))
                    .pb(space(8.))
                    .gap(space(7.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(body),
            ))
            .vertical_scrollbar(&self.scroll)
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let size = self.size(window, cx);
        let narrow = size.width < theme::rem_size(cx) * NARROW;
        let room = frame::room_of_page(size.width, narrow, cx);
        self.themes.update(cx, |themes, _| themes.room = room);
        let query = self.search.read(cx).value().trim().to_string();
        let found = (!query.is_empty()).then(|| pages::find(&query));

        self.dim_mark(window, cx);
        widgets::on_page(found.is_none().then(|| self.page.name()));
        let picture = self.kept_picture(window, cx);
        let picture = picture.filter(|_| found.is_none() && self.page == Page::Layout);
        let picture = picture.map(|wide| self.in_small(wide.into(), cx));
        let body = match &found {
            None => self.page_body(window, &t, cx),
            Some(found) => {
                self.order.clear();
                vec![Self::results(found, &query, &t, cx)]
            }
        };
        // A section asked for: now the page knows where its sections are.
        if let Some(section) = self.pending_section.take() {
            self.scroll_to(&section, cx);
        } else if let Some((section, until)) = self.held_section.clone() {
            if Instant::now() <= until {
                self.put_at_top(&section);
            } else {
                self.held_section = None;
            }
        }
        self.reveal_marked(cx);

        row_start()
            .id("settings")
            .role(Role::Group)
            .aria_label(t!("Settings"))
            .test_support()
            .relative()
            .h(size.height)
            .w_full()
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .key_context("Settings")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Ctrl+F goes to the search box.
                if event.keystroke.key == "f" && event.keystroke.modifiers.control {
                    let focus = this.search.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    cx.stop_propagation();
                }
            }))
            // It is the window, on which the page is a sheet.
            .child(region::on(Region::Window, || {
                let t = theme::tokens(cx).clone();
                self.side(narrow, &t, window, cx)
            }))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.page_header(found.map(|found| found.len()), narrow, picture, &t, cx))
                    .child(self.page_scroll(body, cx)),
            )
            .child(moving(self, cx))
    }
}

/// The backend the app uses: glint-core through the app's handle.
pub(crate) fn app_backend(cx: &App) -> Arc<dyn Backend> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(stands_in) = tests::stands_in(cx) {
        return stands_in;
    }
    Arc::new(CoreBackend::new(cx.global::<core_bridge::Core>().app.clone()))
}

/// Settings are the main window's to keep (`open_main_settings`). In a secondary window (`platform::secondary`)
/// this asks the main window to open them, at `section` when given, and answers true: the caller opens nothing.
/// In the main window it answers false and does nothing.
pub fn handed_to_main(window: &mut Window, cx: &mut App, section: Option<&str>) -> bool {
    if !crate::platform::secondary::is_secondary() {
        return false;
    }
    crate::platform::secondary::open_main_settings(window, cx, section);
    true
}

/// Opens Settings at the top, or scrolled to `section` ("settings-about"; [`ABOUT`]). The returned view takes
/// [`SettingsView::set_quick_taken`].
pub fn open_at(window: &mut Window, cx: &mut App, section: Option<&str>) -> Entity<SettingsView> {
    let backend = app_backend(cx);
    open_with(window, cx, backend, glint_core::store_copy(), section)
}

/// [`open_at`] over a given backend (tests pass a fake).
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    backend: Arc<dyn Backend>,
    store: bool,
    section: Option<&str>,
) -> Entity<SettingsView> {
    if let Some(open) = cx.try_global::<Open>().and_then(|open| open.0.upgrade())
        && window.has_active_dialog(cx)
    {
        if let Some(section) = section {
            open.update(cx, |view, cx| {
                view.end_search(window, cx);
                view.scroll_to(section, cx);
            });
        }
        return open;
    }
    let view = cx.new(|cx| SettingsView::new(backend, store, section, window, cx));
    cx.set_global(Open(view.downgrade()));
    dialogs::show_moving(window, cx, view.clone());
    let focus = view.read(cx).focus.clone();
    window.defer(cx, move |window, cx| window.focus(&focus, cx));
    view
}

#[cfg(test)]
mod quick_taken_tests {
    use super::tests::{Fake, open_settings};
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_open_view_hears_a_shortcut_another_app_holds_and_a_later_one_starts_with_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let fake = Arc::new(Fake::new());
        let (mut visual, view) = open_settings(cx, &fake, None);
        assert_eq!(
            view.read_with(&visual, |v, _| v.quick_taken().map(str::to_string)),
            None
        );
        visual.update(|_, cx| tell_quick_taken(Some("Ctrl+Alt+Space".to_string()), cx));
        assert_eq!(
            view.read_with(&visual, |v, _| v.quick_taken().map(str::to_string))
                .as_deref(),
            Some("Ctrl+Alt+Space")
        );
        // Settings opened afterwards starts with what was last said.
        let (visual, later) = open_settings(cx, &fake, None);
        assert_eq!(
            later
                .read_with(&visual, |v, _| v.quick_taken().map(str::to_string))
                .as_deref(),
            Some("Ctrl+Alt+Space")
        );
        // Free again.
        let mut visual = visual;
        visual.update(|_, cx| tell_quick_taken(None, cx));
        assert_eq!(
            later.read_with(&visual, |v, _| v.quick_taken().map(str::to_string)),
            None
        );
    }
}
