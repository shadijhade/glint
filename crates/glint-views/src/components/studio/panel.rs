//! The Studio: a panel beside the window it changes. Its tabs have everything there is to choose, a part of the window can be
//! pointed at to have what there is to choose about that, and every change can be gone back from.

use super::dropped::{self, Dropped};
use super::history::{History, Look, With};
use super::keep;
use super::knobs::{self, Group, Section};
use super::point::{Pointed, Pointing};
use super::rows::Knobs;
use super::saving::Saving;
use super::start::Start;
use super::stick::Stick;
use crate::components::settings::text::TextPanel;
use crate::components::settings::{app_backend, widgets};
use crate::kit::parts::Part;
use crate::kit::prelude::*;
use crate::platform::dragdrop::Answer;
use crate::{drops, persistence, state, t, theme};
use glint_model::store::Theme;
use glint_model::style::ThemeFile;
use glint_model::style::make::{self, Facet};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

actions!(
    glint_studio,
    [
        /// Ctrl+Z: the look before the last change.
        UndoLook,
        /// Ctrl+Y: the look that was gone back from.
        RedoLook,
        /// Escape: stops pointing, lets go of what is chosen, or closes the Studio.
        Back,
    ]
);

/// The panel's key context.
const CONTEXT: &str = "ThemeStudio";
/// How wide the panel is, in rems of spacing (`space`).
const WIDE: f32 = 88.;
/// In a window narrower than this, in rems, the panel lies over what is in it.
const LIES_OVER_UNDER: f32 = 58.;

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

fn ensure_bound(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("ctrl-z", UndoLook, Some(CONTEXT)),
        KeyBinding::new("ctrl-y", RedoLook, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-z", RedoLook, Some(CONTEXT)),
        KeyBinding::new("escape", Back, Some(CONTEXT)),
    ]);
}

/// What the Studio tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioEvent {
    /// It is to go, and the keyboard to go back to where it was.
    Closed,
}

/// The Studio's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Start,
    Colors,
    Background,
    Shape,
    Files,
    Bars,
    Text,
    Stickers,
}

impl Tab {
    const ALL: [Self; 8] = [
        Self::Start,
        Self::Colors,
        Self::Background,
        Self::Shape,
        Self::Files,
        Self::Bars,
        Self::Text,
        Self::Stickers,
    ];

    const fn slot(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Colors => "colors",
            Self::Background => "background",
            Self::Shape => "shape",
            Self::Files => "files",
            Self::Bars => "bars",
            Self::Text => "text",
            Self::Stickers => "stickers",
        }
    }

    const fn sign(self) -> IconName {
        match self {
            Self::Start => IconName::Sparkles,
            Self::Colors => IconName::Palette,
            Self::Background => IconName::MountainSnow,
            Self::Shape => IconName::Shapes,
            Self::Files => IconName::FolderOpen,
            Self::Bars => IconName::PanelTop,
            Self::Text => IconName::CaseSensitive,
            Self::Stickers => IconName::Sticker,
        }
    }

    fn title(self) -> SharedString {
        match self {
            Self::Start => t!("New theme"),
            Self::Colors => t!("Colors"),
            Self::Background => t!("Background"),
            Self::Shape => t!("Shapes"),
            Self::Files => t!("Files"),
            Self::Bars => t!("Header and bars"),
            Self::Text => t!("Text"),
            Self::Stickers => t!("Stickers"),
        }
    }

    /// The knobs it has.
    fn sections(self) -> Vec<&'static Section> {
        match self {
            Self::Start | Self::Text | Self::Stickers => Vec::new(),
            Self::Colors => vec![&knobs::PARTS_COLORS, &knobs::TEXT_COLORS, &knobs::SIGN_COLORS],
            Self::Background => vec![&knobs::SCENE, &knobs::PATTERN, &knobs::WEATHER, &knobs::LIGHT],
            Self::Shape => vec![&knobs::CORNERS, &knobs::SURFACES],
            Self::Files => vec![&knobs::FILES, &knobs::ICONS],
            Self::Bars => vec![&knobs::HEADER, &knobs::TOOLBAR, &knobs::LAYOUT],
        }
    }

    /// What its die throws.
    const fn facets(self) -> &'static [Facet] {
        match self {
            Self::Start | Self::Text | Self::Stickers => &[],
            Self::Colors => &[Facet::Colors],
            Self::Background => &[Facet::Background],
            Self::Shape => &[Facet::Shapes],
            Self::Files => &[Facet::Files],
            Self::Bars => &[Facet::Header, Facet::Bar],
        }
    }
}

/// What is in the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Tab(Tab),
    /// What there is to choose about a part of the window that was pointed at.
    Part(Part),
    /// Saving the look.
    Saving,
}

/// The handles of the stickers, drawn over the window.
struct Handles {
    stick: Entity<Stick>,
    _heard: Vec<Subscription>,
}

impl Render for Handles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.stick.update(cx, |stick, cx| stick.handles(&t, cx))
    }
}

/// The panel.
pub struct Studio {
    focus: FocusHandle,
    page: Page,
    /// The tab to go back to.
    tab: Tab,
    pointing: Option<(Entity<Pointing>, Subscription)>,
    start: Entity<Start>,
    stick: Entity<Stick>,
    handles: Entity<Handles>,
    text: Option<Entity<TextPanel>>,
    saving: Option<Entity<Saving>>,
    /// The knobs that were shown, by the name of their group.
    knobs: HashMap<&'static str, Entity<Knobs>>,
    history: History,
    /// What the look is being changed with, and how often the pointer was pressed in the window since the panel is there.
    hand: Rc<Cell<(With, usize)>>,
    scroll: ScrollHandle,
    _heard: [Subscription; 2],
}

impl EventEmitter<StudioEvent> for Studio {}

impl Focusable for Studio {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The look there is.
fn look(cx: &App) -> Look {
    Look {
        theme: ThemeFile::of(state::settings(cx), ""),
        began_as: cx.try_global::<keep::Kept>().and_then(|kept| kept.worn.clone()),
        brought: persistence::theme_memory(cx).mode,
    }
}

/// Goes to the look `there`, which there was before or after.
fn go_to(there: Look, cx: &mut App) {
    cx.default_global::<keep::Kept>().worn = there.began_as;
    persistence::change_theme_memory(cx, |memory| memory.mode = there.brought);
    state::update(cx, |s| there.theme.put_on(s));
}

impl Studio {
    /// The Studio, with the keyboard.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        keep::settle(cx);
        ensure_bound(cx);
        let focus = cx.focus_handle();
        let stick = cx.new(|cx| Stick::new(focus.clone(), window, cx));
        let handles = cx.new(|cx| Handles {
            _heard: vec![
                cx.observe(&stick, |_, _, cx| cx.notify()),
                cx.observe_global_in::<state::UiState>(window, |_, _, cx| cx.notify()),
            ],
            stick: stick.clone(),
        });
        focus.focus(window, cx);
        let look_changes = cx.observe_global_in::<state::UiState>(window, |this, _, cx| {
            this.history.note(look(cx), this.hand.get().0);
            cx.notify();
        });
        // What had the keyboard in it is gone (a page was left, something was chosen): the panel has it again. The files would,
        // and there Ctrl+Z takes back what was done to files.
        let focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            let left = window.focus_lost_restore_target(cx);
            if left.is_some_and(|left| this.focus.contains(&left, window)) {
                window.focus(&this.focus, cx);
            }
        });
        Self {
            focus,
            page: Page::Tab(Tab::default()),
            tab: Tab::default(),
            pointing: None,
            start: cx.new(|cx| Start::new(window, cx)),
            stick,
            handles,
            text: None,
            saving: None,
            knobs: HashMap::new(),
            history: History::new(look(cx)),
            hand: Rc::new(Cell::new((With::Press, 0))),
            scroll: ScrollHandle::new(),
            _heard: [look_changes, focus_lost],
        }
    }

    /// Shows how a theme begins with the colors of the picture at `path`.
    pub fn from_picture(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Tab(Tab::Start), cx);
        self.start.update(cx, |start, cx| start.count(path, window, cx));
    }

    /// Files are held over the window: over the panel, what a drop does there is said beside the pointer.
    fn files_over(event: &DragMoveEvent<ExternalPaths>, window: &Window, cx: &mut App) {
        if !event.bounds.contains(&event.event.position) {
            return;
        }
        if Self::lies_over(window) {
            drops::cover(Some(event.bounds), cx);
        }
        let dropped = Dropped::of(drops::dragged(event));
        drops::answer(cx, dropped.map_or(Answer::Refuse, |dropped| dropped.answer()));
    }

    /// Files were dropped on the panel.
    fn files_dropped(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        match Dropped::of(files.paths()) {
            Some(Dropped::Drawings(files)) => {
                self.show(Page::Tab(Tab::Stickers), cx);
                self.stick.update(cx, |_, cx| Stick::take_files(files, window, cx));
            }
            Some(Dropped::Theme(file)) => keep::take_file(file, window, cx),
            Some(Dropped::Picture(file)) => self.from_picture(file, window, cx),
            None => {}
        }
    }

    /// How wide the panel is.
    #[must_use]
    pub fn width() -> Rems {
        space(WIDE)
    }

    /// Whether the panel lies over what is in the window, which is too narrow for both.
    #[must_use]
    pub fn lies_over(window: &Window) -> bool {
        window.viewport_size().width < rems(LIES_OVER_UNDER).to_pixels(window.rem_size())
    }

    /// What it lays over the rest of the window: what outlines the part under the pointer, or the stickers' handles.
    #[must_use]
    pub fn overlay(&self) -> Option<AnyElement> {
        if let Some((pointing, _)) = &self.pointing {
            return Some(pointing.clone().into_any_element());
        }
        (self.page == Page::Tab(Tab::Stickers)).then(|| self.handles.clone().into_any_element())
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        if let Page::Tab(tab) = page {
            self.tab = tab;
        }
        self.page = page;
        self.pointing = None;
        self.scroll.set_offset(Point::default());
        cx.notify();
    }

    /// Has the next press choose a part of the window, or stops that.
    fn point(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pointing.take().is_none() {
            let pointing = cx.new(|_| Pointing::default());
            let heard = cx.subscribe(&pointing, |this, _, Pointed(part): &Pointed, cx| {
                this.show(Page::Part(*part), cx);
            });
            self.pointing = Some((pointing, heard));
        }
        // Escape is to reach it.
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(look) = self.history.back() {
            go_to(look, cx);
        }
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(look) = self.history.forward() {
            go_to(look, cx);
        }
        cx.notify();
    }

    /// One step out: of pointing, of the chosen sticker, of a page that is over the tab, and then of the Studio.
    fn back(&mut self, cx: &mut Context<Self>) {
        if self.pointing.take().is_some() {
            cx.notify();
        } else if self.page != Page::Tab(self.tab) {
            self.show(Page::Tab(self.tab), cx);
        } else if self.tab != Tab::Stickers || !self.stick.update(cx, Stick::let_go) {
            cx.emit(StudioEvent::Closed);
        }
    }

    /// Notes whether a key goes a step at a time, before whatever has the keyboard takes it.
    fn note_key(&self, event: &KeyDownEvent) {
        const STEPS: [&str; 8] = ["left", "right", "up", "down", "pageup", "pagedown", "home", "end"];
        let steps = STEPS.contains(&&*event.keystroke.key);
        let with = if steps { With::Step(Instant::now()) } else { With::Press };
        self.hand.set((with, self.hand.get().1));
    }

    /// Notes when the pointer is pressed and let go, wherever in the window that is.
    fn notes_pointer(&self) -> impl IntoElement + use<> {
        let up = self.hand.clone();
        let watch = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            let down = up.clone();
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
                if phase == DispatchPhase::Capture {
                    let nth = down.get().1 + 1;
                    down.set((With::Drag(nth), nth));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, _| {
                if phase == DispatchPhase::Capture {
                    up.set((With::Press, up.get().1));
                }
            });
        };
        canvas(|_, _, _| (), watch).absolute().size_0()
    }

    /// A key that nothing in the panel took: the arrows and others are the chosen sticker's.
    fn key(&self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let stickers = self.page == Page::Tab(Tab::Stickers);
        if stickers && self.stick.update(cx, |stick, cx| stick.key(event, cx)) {
            cx.stop_propagation();
        }
    }

    /// What the look is saved in.
    fn saving(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Saving> {
        let saving = self.saving.get_or_insert_with(|| cx.new(|cx| Saving::new(window, cx)));
        saving.clone()
    }

    /// Shows what the look is saved in, with the keyboard in the box for its name.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Page::Saving, cx);
        self.saving(window, cx)
            .update(cx, |saving, cx| saving.begin(window, cx));
    }

    /// Throws what the open tab is about again.
    fn throw(facets: &[Facet], cx: &mut Context<Self>) {
        let mut theme = look(cx).theme;
        let seed = keep::seed();
        for facet in facets {
            make::shuffle(&mut theme, *facet, seed);
        }
        state::update(cx, |s| theme.put_on(s));
    }

    /// The knobs of `group`, made when they are first shown.
    fn knobs(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let slot = group.slot;
        let knobs = self
            .knobs
            .entry(slot)
            .or_insert_with(|| cx.new(|cx| Knobs::new(group, true, window, cx)));
        knobs.clone().into_any_element()
    }
}

/// How it is drawn.
impl Studio {
    fn head(&self, cx: &mut Context<Self>) -> Div {
        let dark = theme::is_dark(cx);
        let (sign, name, other) = if dark {
            (IconName::Sun, t!("See it in the light"), Theme::Light)
        } else {
            (IconName::Moon, t!("See it in the dark"), Theme::Dark)
        };
        let button = |slot: &'static str, sign: IconName, name: SharedString| widgets::icon_button(slot, sign, name);
        row_start()
            .flex_none()
            .w_full()
            .h(space(11.))
            .ps(4.)
            .pe(2.)
            .gap(space(0.5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .text_size(theme::size::SM)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("Theme Studio")),
            )
            .child(
                button("studio-undo", IconName::Undo2, t!("Undo the last change"))
                    .disabled(!self.history.can_go_back())
                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
            )
            .child(
                button("studio-redo", IconName::Redo2, t!("Redo"))
                    .disabled(!self.history.can_go_forward())
                    .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
            )
            .child(button("studio-mode", sign, name).on_click(move |_, _, cx| state::update(cx, |s| s.theme = other)))
            .child(
                button("studio-close", IconName::X, t!("Close the Studio"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(StudioEvent::Closed))),
            )
    }

    /// The tabs, each a sign with its name in a tooltip.
    fn tabs(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mark = theme::here_mark(cx);
        let tabs = Tab::ALL.map(|tab| {
            let on = self.page == Page::Tab(tab);
            let (name, tip) = (tab.title(), tab.title());
            let (ring, over) = (t.ring, t.accent);
            let color = if on {
                mark.text.unwrap_or(t.primary)
            } else {
                t.muted_foreground
            };
            div()
                .id(widgets::id(&["studio-tab", tab.slot()]))
                .role(Role::Tab)
                .aria_label(name)
                .aria_selected(on)
                .test_support()
                .tab_index(0)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .h(space(8.5))
                .rounded(theme::size::RADIUS_TAB)
                .border_1()
                .border_color(if on { mark.edge } else { transparent_black() })
                .cursor_pointer()
                .map(|this| {
                    if on {
                        this.bg(mark.fill.paint())
                    } else {
                        this.hover(move |style| style.bg(over))
                    }
                })
                .focus_visible(move |style| style.border_color(ring))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.show(Page::Tab(tab), cx)))
                .child(icon(tab.sign()).size_4().text_color(color))
        });
        row_start()
            .id("studio-tabs")
            .role(Role::TabList)
            .aria_label(t!("What to change"))
            .test_support()
            .flex_none()
            .w_full()
            .gap(px(2.))
            .px(space(3.))
            .pb(space(2.))
            .border_b_1()
            .border_color(t.border)
            .children(tabs)
    }

    /// The name of what is shown, with the way back from a page that is over the tab, or the tab's die.
    fn title(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let back = (self.page != Page::Tab(self.tab)).then(|| {
            widgets::icon_button("studio-back", back_icon(), t!("Back to {tab}", tab = self.tab.title()))
                .on_click(cx.listener(|this, _, _, cx| this.show(Page::Tab(this.tab), cx)))
        });
        let facets = match self.page {
            Page::Tab(tab) => tab.facets(),
            Page::Part(_) | Page::Saving => &[],
        };
        let die = (!facets.is_empty()).then(|| {
            widgets::quiet_button("studio-throw", t!("Mix it up"))
                .icon(IconName::Dices)
                .tooltip(t!("Other choices for all that is here, and nothing else"))
                .on_click(cx.listener(move |_, _, _, cx| Self::throw(facets, cx)))
        });
        row_start()
            .w_full()
            .min_h(space(8.))
            .gap(space(1.))
            .children(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .text_size(rems(1.125))
                    .font_family(theme::head_font(cx))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .child(self.heading()),
            )
            .children(die)
    }

    /// The name of what is shown.
    fn heading(&self) -> SharedString {
        match self.page {
            Page::Tab(tab) => tab.title(),
            Page::Part(part) => Group::of_part(part).title(),
            Page::Saving => t!("Save this look"),
        }
    }

    /// What is shown.
    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match self.page {
            Page::Tab(Tab::Start) => vec![self.start.clone().into_any_element()],
            Page::Tab(Tab::Stickers) => vec![self.stick.clone().into_any_element()],
            Page::Tab(Tab::Text) => {
                let text = self.text.get_or_insert_with(|| {
                    let backend = app_backend(cx);
                    cx.new(|cx| TextPanel::new(&backend, window, cx))
                });
                vec![text.clone().into_any_element()]
            }
            Page::Tab(tab) => tab
                .sections()
                .into_iter()
                .map(|section| self.knobs(Group::from(section), window, cx))
                .collect(),
            Page::Part(part) => vec![self.knobs(Group::of_part(part), window, cx)],
            Page::Saving => vec![self.saving(window, cx).into_any_element()],
        }
    }

    fn foot(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let point = widgets::button("studio-point", t!("Point at a part"), Some(IconName::MousePointerClick))
            .selected(self.pointing.is_some())
            .tooltip(t!("Press any part of the window to change it"))
            .on_click(cx.listener(|this, _, window, cx| this.point(window, cx)));
        let save = widgets::primary_button("studio-save", t!("Save or share"), None)
            .disabled(self.page == Page::Saving)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        row_start()
            .flex_none()
            .w_full()
            .flex_wrap()
            .justify_between()
            .gap(space(2.))
            .px(space(4.))
            .py(space(3.))
            .border_t_1()
            .border_color(t.border)
            .child(point)
            .child(save)
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A section that is called what the page is has no title of its own.
        widgets::on_page(Some(self.heading()));
        let t = theme::tokens(cx).clone();
        let content = self.content(window, cx);
        let scrolled = col()
            .id("studio-content")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                col()
                    .w_full()
                    .gap(space(4.))
                    .px(space(4.))
                    .pt(space(3.))
                    .pb(space(6.))
                    .child(self.title(&t, cx))
                    .children(content),
            );
        col()
            .id("theme-studio")
            .role(Role::Complementary)
            .aria_label(t!("Theme Studio"))
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .occlude()
            .on_action(cx.listener(|this, _: &UndoLook, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &RedoLook, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &Back, _, cx| this.back(cx)))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, _| this.note_key(event)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.key(event, cx)))
            .on_drag_move(cx.listener(|_, event, window, cx| Self::files_over(event, window, cx)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| this.files_dropped(files, window, cx)))
            .size_full()
            .bg(t.popover)
            .map(|panel| dropped::lit(panel, &t))
            .text_color(t.popover_foreground)
            .child(self.notes_pointer())
            .child(self.head(cx))
            .child(self.tabs(&t, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(follows_keyboard(&self.scroll, cx.entity_id(), scrolled))
                    .vertical_scrollbar(&self.scroll),
            )
            .child(self.foot(&t, cx))
    }
}
