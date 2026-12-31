//! The picture behind the window, made of blocks ([`look::Surface::Blocks`]): a few to begin with, and then a line of
//! blocks from the first to the last, each with a small picture of what it does. One of them is changed at a time.
//!
//! [`look::Surface::Blocks`]: glint_model::plugins::look::Surface::Blocks

use super::{Bench, Dial, Takes, dots, slider, under};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::{art, i18n, state, t, theme};
use glint_model::format::format_count;
use glint_model::style::craft::blocks::{Block, BlockKind, Chain, Group, NAMED, Start};
use glint_model::style::{BackdropFx, BackdropSource, Color, ShaderProgram, Source};

/// How large the picture of all of it is, and that of a block, and how large one to begin with.
const HIGH: Rems = rems(9.);
const OF_BLOCK: (f32, f32) = (18., 11.);
const OF_START: (f32, f32) = (24., 14.);

/// A block on its way to another place in the line.
struct Carried {
    of: EntityId,
    nth: usize,
    name: SharedString,
}

/// What hangs at the pointer meanwhile.
struct Chip(SharedString);

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        row_start()
            .h(space(7.))
            .px(space(2.5))
            .rounded(theme::size::RADIUS_LG)
            .text_size(theme::size::SM)
            .floats(cx)
            .child(self.0.clone())
    }
}

/// The block.
pub(in crate::plugins::page) struct Composer {
    bench: Bench,
    /// The one of the picture's blocks that is changed, by its number.
    chosen: Option<usize>,
    /// What it is changed with, and what the dials were made for.
    dials: Vec<Dial>,
    made_for: Option<BlockKind>,
    /// The mixer of a color of its own, with the number of that among the block's.
    mixing: Option<(usize, Entity<Mixer>, Subscription)>,
    /// Whether the blocks are shown that one can be added of.
    is_adding: bool,
    _heard: [Subscription; 2],
}

/// The picture that the look has behind the window.
fn worn(cx: &App) -> Option<&BackdropFx> {
    state::settings(cx).style.backdrop.as_ref()
}

/// The blocks of that. `None` where there is none, or one that is made another way.
fn chain(cx: &App) -> Option<Chain> {
    match &worn(cx)?.what {
        BackdropSource::Custom(program) => Chain::of(program),
        BackdropSource::Preset(_) => None,
    }
}

impl Composer {
    pub(super) fn new(bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let heard = [
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, Self::shows),
        ];
        Self {
            bench,
            chosen: None,
            dials: Vec::new(),
            made_for: None,
            mixing: None,
            is_adding: false,
            _heard: heard,
        }
    }

    /// The look has the picture that `chain` makes, as plain, as fast and as large as the one before.
    fn put(&mut self, chain: &Chain, window: &mut Window, cx: &mut Context<Self>) {
        let what = BackdropSource::Custom(chain.program());
        self.bench.changes(
            |style| match &mut style.backdrop {
                Some(fx) => fx.what = what,
                None => style.backdrop = Some(BackdropFx::new(what)),
            },
            cx,
        );
        self.shows(window, cx);
    }

    /// The look can be another: what is changed is what it has now.
    fn shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let block = self.block(cx);
        if block.is_none() {
            self.chosen = None;
        }
        let kind = block.map(|block| block.kind());
        if self.made_for != kind {
            self.made_for = kind;
            self.mixing = None;
            self.dials = kind.map_or_else(Vec::new, |kind| Self::dials_of(kind, cx));
        }
        if let Some(block) = block {
            for (nth, dial) in self.dials.iter().enumerate() {
                dial.stands(block.dial(nth), cx);
            }
            if let Some((nth, mixer, _)) = &self.mixing
                && let Some(color) = block.ink(*nth).and_then(|ink| art::backdrop_color(ink, cx))
            {
                mixer.update(cx, |mixer, cx| mixer.show(color, window, cx));
            }
        }
        cx.notify();
    }

    /// The block that is changed.
    fn block(&self, cx: &App) -> Option<Block> {
        chain(cx)?.blocks().get(self.chosen?).copied()
    }

    /// The dials of a block of this `kind`.
    fn dials_of(kind: BlockKind, cx: &mut Context<Self>) -> Vec<Dial> {
        let dials = kind.dials().iter().enumerate().map(|(nth, dial)| {
            let ends = (dial.least, dial.usual, dial.most);
            let name = i18n::translate(dial.name);
            let turns = move |this: &mut Self, at: i32, cx: &mut Context<Self>| {
                this.change(|block| block.with_dial(nth, at), cx);
            };
            slider(("block-dial", nth), name, ends, dial.unit, turns, cx)
        });
        dials.collect()
    }

    /// Makes `change` to the block that is changed.
    fn change(&mut self, change: impl FnOnce(Block) -> Block, cx: &mut Context<Self>) {
        let (Some(nth), Some(chain)) = (self.chosen, chain(cx)) else {
            return;
        };
        let changed = chain
            .blocks()
            .get(nth)
            .and_then(|block| chain.with(nth, change(*block)));
        if let Some(chain) = changed.filter(|changed| *changed != chain) {
            let what = BackdropSource::Custom(chain.program());
            self.bench.changes(
                |style| {
                    if let Some(fx) = &mut style.backdrop {
                        fx.what = what;
                    }
                },
                cx,
            );
            cx.notify();
        }
    }

    /// The block `nth` is the one that is changed, or none is where it was.
    fn choose(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = (self.chosen != Some(nth)).then_some(nth);
        // Another of the same kind has the same dials, and stands elsewhere on them.
        self.mixing = None;
        self.shows(window, cx);
    }

    /// One more block of this `kind`, after the one that is changed, or at the end.
    fn add(&mut self, kind: BlockKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chain) = chain(cx) else {
            return;
        };
        let at = self.chosen.map_or_else(|| chain.blocks().len(), |nth| nth + 1);
        if let Some(more) = chain.added(at, kind) {
            self.chosen = Some(at);
            self.is_adding = false;
            self.put(&more, window, cx);
        }
    }

    /// The block `nth` goes to the place `to`.
    fn carry(&mut self, nth: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chain) = chain(cx).filter(|chain| nth != to && to < chain.blocks().len()) else {
            return;
        };
        self.chosen = Some(to);
        self.put(&chain.moved(nth, to), window, cx);
    }

    fn remove(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chain) = chain(cx) {
            self.chosen = None;
            self.put(&chain.removed(nth), window, cx);
        }
    }

    /// A key with the keyboard on the block `nth`: Delete takes it away, and an arrow with Alt moves it.
    fn key(&mut self, nth: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "delete" if !modifiers.modified() => self.remove(nth, window, cx),
            "up" if modifiers.alt => {
                if let Some(to) = nth.checked_sub(1) {
                    self.carry(nth, to, window, cx);
                }
            }
            "down" if modifiers.alt => self.carry(nth, nth + 1, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The color `nth` of the block is one of its own, which is mixed from the one that it has.
    fn mix(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.mixing.take_if(|(other, ..)| *other == nth).is_some() {
            cx.notify();
            return;
        }
        let now = self.block(cx).and_then(|block| block.ink(nth));
        let color = now.and_then(|ink| art::backdrop_color(ink, cx)).unwrap_or(Color::BLACK);
        let mixer = cx.new(|cx| Mixer::new(t!("Another color"), color, window, cx));
        let heard = cx.subscribe(&mixer, move |this, _, Mixed(color): &Mixed, cx| {
            let own = Source::Color(*color);
            this.change(|block| block.with_ink(nth, own), cx);
        });
        self.mixing = Some((nth, mixer, heard));
        cx.notify();
    }

    /// A small picture of `program`.
    fn sample(program: &ShaderProgram, (wide, high): (f32, f32), cx: &App) -> Div {
        let round = theme::size::RADIUS;
        div()
            .flex_none()
            .w(space(wide))
            .h(space(high))
            .rounded(round)
            .overflow_hidden()
            .bg(theme::tokens(cx).chrome)
            .child(art::backdrop_sample(program, Corners::all(round.now()), cx))
    }

    /// The pictures to begin with.
    fn starts(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let (over, ring, line) = (t.accent, t.ring, t.stroke);
        let each: Vec<_> = Start::ALL
            .iter()
            .enumerate()
            .map(|(nth, start)| {
                let chain = start.chain();
                let picture = Self::sample(&chain.program(), OF_START, cx);
                let name = i18n::translate(start.name());
                col()
                    .id(("block-start", nth))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .test_support()
                    .tab_index(0)
                    .w(space(OF_START.0 + 2.))
                    .p(space(1.))
                    .gap(space(1.))
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(line)
                    .cursor_pointer()
                    .hover(move |style| style.bg(over))
                    .focus_visible(move |style| style.border_color(ring))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.chosen = None;
                        this.put(&chain, window, cx);
                    }))
                    .child(picture)
                    .child(div().w_full().text_size(theme::size::XS).text_center().child(name))
            })
            .collect();
        row_start().flex_wrap().gap(space(1.5)).children(each)
    }

    /// The block `nth`, with what there is to change about it where it is the one that is changed.
    fn row(&self, chain: &Chain, nth: usize, block: Block, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (over, ring, on, line) = (t.accent, t.ring, t.primary, t.stroke);
        let is_on = self.chosen == Some(nth);
        let name = i18n::translate(block.kind().name());
        let hint = Some(block.kind().hint()).filter(|hint| !hint.is_empty());
        let picture = chain.shown(nth).unwrap_or_else(|| chain.program());
        let words = col()
            .flex_1()
            .min_w_0()
            .align_start()
            .child(div().text_size(theme::size::SM).child(name.clone()))
            .children(hint.map(|hint| {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(i18n::translate(hint))
            }));
        let carried = Carried {
            of: cx.entity_id(),
            nth,
            name: name.clone(),
        };
        let head = align_row(2.5)
            .id(("block", nth))
            .role(Role::Button)
            .aria_label(name)
            .aria_expanded(is_on)
            .aria_description(t!("An arrow with Alt moves this block, and Delete takes it away."))
            .test_support()
            .tab_index(0)
            .w_full()
            .p(space(1.5))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| this.choose(nth, window, cx)))
            .on_key_down(cx.listener(move |this, event, window, cx| this.key(nth, event, window, cx)))
            .on_drag(carried, |carried, _, _, cx| {
                let name = carried.name.clone();
                cx.new(|_| Chip(name))
            })
            .drag_over::<Carried>(move |style, _, _, _| style.border_color(on))
            .on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                if carried.of == cx.entity_id() {
                    this.carry(carried.nth, nth, window, cx);
                }
            }))
            .child(Self::sample(&picture, OF_BLOCK, cx))
            .child(words);
        let controls = is_on.then(|| self.controls(chain, nth, block, cx));
        col()
            .w_full()
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(if is_on { on } else { line })
            .child(head)
            .children(controls)
            .into_any_element()
    }

    /// What there is to change about the block that is changed.
    fn controls(&self, chain: &Chain, nth: usize, block: Block, cx: &mut Context<Self>) -> AnyElement {
        let last = chain.blocks().len().saturating_sub(1);
        let mut parts: Vec<AnyElement> = self.dials.iter().map(|dial| dial.draw(cx)).collect();
        for ink in 0..block.kind().inks() {
            parts.push(self.inks(block, ink, cx));
        }
        let button = |slot: &str, sign: IconName, name: SharedString| widgets::icon_button(slot, sign, name);
        let up = button("block-up", IconName::ArrowUp, t!("Move up"))
            .disabled(nth == 0)
            .on_click(cx.listener(move |this, _, window, cx| this.carry(nth, nth.saturating_sub(1), window, cx)));
        let down = button("block-down", IconName::ArrowDown, t!("Move down"))
            .disabled(nth == last)
            .on_click(cx.listener(move |this, _, window, cx| this.carry(nth, nth + 1, window, cx)));
        let remove = widgets::quiet_button("block-remove", t!("Remove this block"))
            .icon(IconName::X)
            .on_click(cx.listener(move |this, _, window, cx| this.remove(nth, window, cx)));
        let actions = row_start().w_full().gap(space(1.)).children([up, down]).child(remove);
        col()
            .w_full()
            .px(space(3.))
            .pb(space(3.))
            .gap(space(2.5))
            .children(parts)
            .child(actions)
            .into_any_element()
    }

    /// The colors that the color `nth` of the block can be.
    fn inks(&self, block: Block, nth: usize, cx: &mut Context<Self>) -> AnyElement {
        let now = block.ink(nth);
        let this = cx.weak_entity();
        let named = NAMED.iter().filter_map(|(ink, name)| {
            let color = art::backdrop_color(*ink, cx)?;
            Some((*ink, i18n::translate(name), theme::of_color(color)))
        });
        let choose = move |ink: Source, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.mixing = None;
                this.change(|block| block.with_ink(nth, ink), cx);
                this.shows(window, cx);
            })
            .ok();
        };
        // For translators: the titles of two colors: a drawing goes from the first of them to the second.
        let titles = [t!("From this color"), t!("To this color")];
        let title = match titles.into_iter().nth(nth) {
            Some(title) if block.kind().inks() > 1 => title,
            _ => t!("Color"),
        };
        let slot = if nth == 0 { "block-ink" } else { "block-second-ink" };
        let is_on = move |ink: Source| now == Some(ink);
        let choice = dots(slot, title.clone(), Takes::One, is_on, named, choose, cx);
        let is_mixed = self.mixing.as_ref().filter(|(other, ..)| *other == nth);
        let own = widgets::button(
            if nth == 0 { "block-mix" } else { "block-second-mix" },
            t!("Another color"),
            Some(IconName::Palette),
        )
        .selected(is_mixed.is_some() || matches!(now, Some(Source::Color(_))))
        .on_click(cx.listener(move |this, _, window, cx| this.mix(nth, window, cx)));
        let choice = col()
            .align_start()
            .gap(space(2.))
            .child(row_start().flex_wrap().gap(space(2.)).child(choice).child(own))
            .children(is_mixed.map(|(_, mixer, _)| mixer.clone()));
        under(title, choice, cx).into_any_element()
    }

    /// The blocks that can be added, by what they are about.
    fn offers(chain: &Chain, cx: &mut Context<Self>) -> AnyElement {
        let groups: Vec<AnyElement> = Group::ALL
            .iter()
            .map(|group| {
                let kinds = BlockKind::ALL.iter().filter(|kind| kind.group() == *group);
                let kinds: Vec<_> = kinds
                    .map(|kind| {
                        let kind = *kind;
                        let button = widgets::button(
                            &format!("block-add-{}", kind.slot()),
                            i18n::translate(kind.name()),
                            None,
                        )
                        .disabled(!chain.has_room(kind))
                        .on_click(cx.listener(move |this, _, window, cx| this.add(kind, window, cx)));
                        if kind.hint().is_empty() {
                            button
                        } else {
                            button.tooltip(i18n::translate(kind.hint()))
                        }
                    })
                    .collect();
                let kinds = row_start().flex_wrap().gap(space(1.)).children(kinds);
                under(i18n::translate(group.name()), kinds, cx).into_any_element()
            })
            .collect();
        col().w_full().gap(space(2.5)).children(groups).into_any_element()
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let note = |text: SharedString| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(text)
                .into_any_element()
        };
        let mut parts = Vec::new();
        let chain = chain(cx);
        match (&chain, worn(cx)) {
            (Some(chain), _) => {
                let round = theme::size::RADIUS_LG;
                let picture = div()
                    .w_full()
                    .h(HIGH)
                    .rounded(round)
                    .border_1()
                    .border_color(t.stroke)
                    .overflow_hidden()
                    .child(art::backdrop_sample(&chain.program(), Corners::all(round.now()), cx));
                parts.push(picture.into_any_element());
            }
            (None, None) => parts.push(note(t!(
                "There is no picture behind the window yet. Begin with one of these:"
            ))),
            (None, Some(_)) => parts.push(note(t!(
                "The picture behind the window isn't made of blocks. One of these takes its place:"
            ))),
        }
        if let Some(chain) = &chain {
            let rows: Vec<AnyElement> = chain
                .blocks()
                .iter()
                .enumerate()
                .map(|(nth, block)| self.row(chain, nth, *block, cx))
                .collect();
            parts.push(col().w_full().gap(space(1.)).children(rows).into_any_element());
            let is_adding = self.is_adding;
            let add = widgets::button("block-add", t!("Add a block"), Some(IconName::Plus))
                .selected(is_adding)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.is_adding = !is_adding;
                    cx.notify();
                }));
            // For translators: how much of the room for blocks is used: each block needs a few steps of the 32 there are.
            let used = t!(
                "{n} of {all} steps are used",
                n = format_count(chain.steps()),
                all = format_count(ShaderProgram::MOST)
            );
            let used = note(used);
            parts.push(align_row(3.).w_full().child(add).child(used).into_any_element());
            if is_adding {
                parts.push(Self::offers(chain, cx));
            }
            parts.push(under(t!("Begin with another"), Self::starts(cx), cx).into_any_element());
        } else {
            parts.push(Self::starts(cx).into_any_element());
        }
        col().w_full().gap(space(3.)).children(parts)
    }
}
