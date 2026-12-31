//! The tools of the pad, and all that is chosen about them: as many rows as the tool has something for.

use super::{AMOUNTS, CORNERS, MUCH, Of, Pad, ROUND, THICK, TIMES};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::components::style::own;
use crate::kit::prelude::*;
use crate::plugins::page::surface::{Takes, dots, pills, signs, under};
use crate::{art, i18n, t, theme};
use glint_model::format::format_count;
use glint_model::style::craft::pad::{Board, Dye, Ends, Grid, Symmetry, Tool};
use glint_model::style::{Color, Drawings, Ink, Role as Tint};

/// How many of a drawing's colors can be given to the theme.
const MOST_COLORS: usize = 8;
/// How large a tile is shown beside others like it, in the unit of [`space`].
const TILE: f32 = 9.;

/// The sign of a tool.
const fn sign(tool: Tool) -> IconName {
    match tool {
        Tool::Select => IconName::MousePointer2,
        Tool::Brush => IconName::Brush,
        Tool::Pen => IconName::PenTool,
        Tool::Line => IconName::Slash,
        Tool::Box => IconName::Square,
        Tool::Oval => IconName::Circle,
        Tool::Corners => IconName::Hexagon,
        Tool::Star => IconName::Star,
        Tool::Pixels => IconName::Grid3x3,
        Tool::Fill => IconName::PaintBucket,
        Tool::Rubber => IconName::Eraser,
    }
}

impl Pad {
    /// Something that `does` this to the pad.
    fn has<A>(
        does: impl Fn(&mut Self, A, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(A, &mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |what, window, cx| {
            this.update(cx, |this, cx| does(this, what, window, cx)).ok();
        }
    }

    /// A small button that `does` this to the pad.
    fn does_it(
        (slot, sign, name): (&str, IconName, SharedString),
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Button {
        let does = Self::has(move |this, (), window, cx| does(this, window, cx), cx);
        widgets::icon_button(slot, sign, name).on_click(move |_, window, cx| does((), window, cx))
    }

    fn tools(&self, cx: &Context<Self>) -> AnyElement {
        let all = Tool::ALL
            .iter()
            .map(|tool| (*tool, i18n::translate(tool.name()), sign(*tool)));
        let takes = Self::has(|this, tool, _, cx| this.takes(tool, cx), cx);
        signs("pad-tool", t!("Tools"), self.tool, all, takes, cx).into_any_element()
    }

    /// What is done with the drawing as a whole.
    fn whole(&self, cx: &Context<Self>) -> Div {
        let back = Self::does_it(
            ("pad-undo", IconName::Undo2, t!("Undo")),
            |this, _, cx| this.goes_back(true, cx),
            cx,
        );
        let forth = Self::does_it(
            ("pad-redo", IconName::Redo2, t!("Redo")),
            |this, _, cx| this.goes_back(false, cx),
            cx,
        );
        let large = Self::does_it(
            // For translators: a button of a drawing pad in a narrow panel: the drawing is shown as large as the window.
            ("pad-enlarge", IconName::Maximize2, t!("Draw over the whole window")),
            |this, window, cx| this.enlarges(!this.is_large, window, cx),
            cx,
        );
        let file = Self::does_it(
            ("pad-file", IconName::Upload, t!("Choose a file")),
            |_, window, cx| {
                let this = cx.weak_entity();
                own::pick(window, cx, move |drawing, _, cx| {
                    this.update(cx, |this, cx| this.takes_in(drawing, cx)).ok();
                });
            },
            cx,
        );
        let clear = Self::does_it(
            // For translators: a button of a drawing pad: all that is drawn is taken away.
            ("pad-clear", IconName::Trash, t!("Take everything away")),
            |this, _, cx| {
                this.begins_anew(cx);
                this.goes(Board::named(&this.name), None, cx);
            },
            cx,
        );
        let can_back = self.steps.can_go(true) || !self.corners.is_empty();
        row_start()
            .gap(space(0.5))
            .child(back.disabled(!can_back))
            .child(forth.disabled(!self.steps.can_go(false)))
            .child(large.selected(self.is_large))
            .child(file)
            .child(clear.disabled(self.now().is_empty()))
    }

    /// What there is to do with the shape that is chosen.
    fn shape(&self, cx: &Context<Self>) -> Option<Div> {
        let nth = self.chosen?;
        let last = self.now().shapes.len().saturating_sub(1);
        let forward = Self::does_it(
            // For translators: a button of a drawing pad: the shape is drawn over the one that was in front of it.
            ("pad-forward", IconName::BringToFront, t!("One forward")),
            |this, _, cx| this.brings(true, cx),
            cx,
        );
        let behind = Self::does_it(
            // For translators: a button of a drawing pad: the shape is drawn under the one that was behind it.
            ("pad-backward", IconName::SendToBack, t!("One backward")),
            |this, _, cx| this.brings(false, cx),
            cx,
        );
        let double = Self::does_it(
            ("pad-double", IconName::Copy, t!("Duplicate")),
            |this, _, cx| {
                this.doubles(cx);
            },
            cx,
        );
        let flip = Self::does_it(
            // For translators: a button of a drawing pad: left and right of the shape change places, as in a mirror.
            ("pad-flip", IconName::FlipHorizontal2, t!("Mirror")),
            |this, _, cx| this.change(None, |shape| *shape = shape.mirrored(), cx),
            cx,
        );
        let turn = Self::does_it(
            // For translators: a button of a drawing pad: the shape is turned by 90 degrees.
            ("pad-quarter", IconName::RotateCw, t!("Turn by a quarter")),
            |this, _, cx| this.change(None, |shape| *shape = shape.turned(90.), cx),
            cx,
        );
        let remove = Self::does_it(
            ("pad-remove", IconName::Trash, t!("Remove")),
            |this, _, cx| {
                this.removes(cx);
            },
            cx,
        );
        let row = row_start().gap(space(0.5));
        Some(
            row.child(forward.disabled(nth >= last))
                .child(behind.disabled(nth == 0))
                .child(double)
                .child(flip)
                .child(turn)
                .child(remove),
        )
    }

    /// The slider of the number that is called so.
    fn amount(&self, slot: &str, cx: &App) -> Option<AnyElement> {
        let mut all = self.amounts.iter().zip(&AMOUNTS);
        all.find(|(_, amount)| amount.slot == slot)
            .map(|(dial, _)| dial.draw(cx))
    }

    /// What there is to choose about the tool itself.
    fn of_tool(&self, cx: &Context<Self>) -> Option<AnyElement> {
        match self.tool {
            Tool::Box => self.amount(ROUND, cx),
            Tool::Corners | Tool::Star => self.amount(CORNERS, cx),
            Tool::Pixels => {
                let all = Grid::COUNTS.map(|count| (count, format_count(usize::from(count)).into()));
                let counts = Self::has(
                    |this, count, _, cx| {
                        this.hand.count = count;
                        this.cell = (0, 0);
                        cx.notify();
                    },
                    cx,
                );
                // For translators: how many small squares there are along the longer side of a drawing that is made of
                // them.
                let name = t!("Pixels along the longer side");
                let pills = pills("pad-count", name.clone(), self.hand.count, all, counts, cx);
                Some(under(name, pills, cx).into_any_element())
            }
            _ => None,
        }
    }

    /// How often what is drawn is there.
    fn symmetry(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.tool.makes() {
            return None;
        }
        let all = Symmetry::ALL.iter().map(|one| (*one, i18n::translate(one.name())));
        let chooses = Self::has(
            |this, symmetry, _, cx| {
                this.hand.symmetry = symmetry;
                cx.notify();
            },
            cx,
        );
        // For translators: what a drawing pad does while something is drawn: it draws it again on the other side, round the
        // middle and so on.
        let name = t!("Symmetry");
        let which = pills("pad-symmetry", name.clone(), self.hand.symmetry, all, chooses, cx);
        let often = self
            .hand
            .symmetry
            .is_counted()
            .then(|| self.amount(TIMES, cx))
            .flatten();
        let beside = (self.hand.symmetry == Symmetry::Tile).then(|| self.tiles(cx)).flatten();
        let rows = col().w_full().align_start().gap(space(2.));
        Some(
            rows.child(under(name, which, cx))
                .children(often)
                .children(beside)
                .into_any_element(),
        )
    }

    /// The drawing nine times side by side, to see whether it has a seam.
    fn tiles(&self, cx: &App) -> Option<AnyElement> {
        let drawing = self.steps.now().drawing.as_ref()?;
        let side = space(TILE).to_pixels(theme::rem_size(cx));
        let color = theme::tokens(cx).primary;
        let row = || row().children((0..3).filter_map(|_| art::fitted(drawing, side, color, None, cx)));
        Some(col().children((0..3).map(|_| row())).into_any_element())
    }

    /// The colors that can be chosen, each with its name. The first is none.
    fn inks(&self, cx: &App) -> Vec<(Option<Dye>, SharedString, Hsla)> {
        let none = (None, t!("None"), transparent_black());
        let roles = Tint::ALL.iter().map(|role| {
            let color = theme::ink(Ink::Of(*role), cx);
            (Some(Dye::of(*role)), i18n::translate(role.name()), color)
        });
        let own = Drawings::takes_sign(&self.name).then(|| {
            [
                // For translators: a color for a drawing of a folder: the one that each kind of folder has.
                (Dye::OWN, t!("The folder's own color")),
                // For translators: a color for a drawing of a folder: the one that each kind of folder has, but lighter.
                (Dye::LIGHT, t!("The folder's own color, lighter")),
                // For translators: a color for a drawing of a folder: the one that each kind of folder has, but darker.
                (Dye::DARK, t!("The folder's own color, darker")),
            ]
        });
        let own = own.into_iter().flatten();
        let own = own.map(|(dye, name)| (Some(dye), name, Self::color_of(dye, cx)));
        std::iter::once(none).chain(own).chain(roles).collect()
    }

    /// Opens what a color of its own is mixed in, or closes it.
    fn mix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mixing.take().is_none() {
            let color = self
                .paint()
                .map_or_else(|| theme::tokens(cx).primary, |paint| Self::color_of(paint.dye, cx));
            let mixer = cx.new(|cx| Mixer::new(t!("Another color"), theme::as_color(color), window, cx));
            let heard = cx.subscribe(&mixer, |this, _, Mixed(color): &Mixed, cx| {
                this.dyes(Some(Dye::Is(*color)), Some("pad-mixed"), cx);
            });
            self.mixing = Some((mixer, heard));
        }
        cx.notify();
    }

    /// What shapes are filled with and what lines are drawn in, one of the two at a time.
    fn colors(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.tool == Tool::Rubber || self.tool == Tool::Select && self.chosen.is_none() {
            return None;
        }
        let ofs = [
            // For translators: what a color is for on a drawing pad: what shapes are filled with.
            (Of::Fill, t!("Inside")),
            // For translators: what a color is for on a drawing pad: the lines round shapes, and lines by themselves.
            (Of::Line, t!("Lines")),
        ];
        let chooses = Self::has(
            |this, of, _, cx| {
                this.of = of;
                this.mixing = None;
                this.stands(cx);
                cx.notify();
            },
            cx,
        );
        let ofs = pills("pad-of", t!("Color"), self.of, ofs, chooses, cx);
        let paint = self.paint();
        let now = paint.map(|paint| paint.dye);
        let is_mixed = matches!(now, Some(Dye::Is(_)));
        let dyes = Self::has(
            |this, dye, _, cx| {
                this.mixing = None;
                this.dyes(dye, None, cx);
            },
            cx,
        );
        let inks = dots(
            "pad-ink",
            t!("Color"),
            Takes::One,
            |dye| dye == now,
            self.inks(cx),
            dyes,
            cx,
        );
        let mix = Self::does_it(("pad-mix", IconName::Pipette, t!("Another color")), Self::mix, cx);
        let mix = mix.selected(self.mixing.is_some() || is_mixed);
        let mixer = self.mixing.as_ref().map(|(mixer, _)| mixer.clone());
        let much = paint.and_then(|_| self.amount(MUCH, cx));
        let is_line = self.of == Of::Line && paint.is_some();
        let is_lone_line = matches!(self.tool, Tool::Brush | Tool::Line | Tool::Pen);
        let thick = (is_line || is_lone_line).then(|| self.amount(THICK, cx)).flatten();
        let ends = is_line.then(|| {
            let ends = Self::has(
                |this, ends, _, cx| {
                    this.hand.ends = ends;
                    this.dresses(None, cx);
                },
                cx,
            );
            let all = [(Ends::Round, t!("Round")), (Ends::Flat, t!("Sharp"))];
            // For translators: the name of a choice: whether the ends and the corners of a line are round or sharp.
            pills("pad-ends", t!("Ends of lines"), self.hand.ends, all, ends, cx)
        });
        let rows = col().w_full().align_start().gap(space(2.));
        Some(
            rows.child(row_start().w_full().justify_between().child(ofs).child(mix))
                .child(inks)
                .children(mixer)
                .children(much)
                .children(thick)
                .children(ends)
                .into_any_element(),
        )
    }

    /// What there is to say about the drawing as a whole: whether it has a place for a sign, and how the edges of a frame
    /// are.
    fn switches(&self, t: &theme::Tokens, cx: &Context<Self>) -> Option<AnyElement> {
        let board = self.now();
        if board.is_empty() {
            return None;
        }
        if Drawings::takes_sign(&self.name) {
            let on = Self::has(
                |this, is_on: bool, _, cx| {
                    let mut board = Board::clone(&this.now());
                    board.mark = is_on.then(|| board.usual_mark());
                    this.goes(board, None, cx);
                    this.takes(Tool::Select, cx);
                },
                cx,
            );
            return Some(widgets::switch_row(
                "pad-sign",
                // For translators: a switch of a drawing pad for the picture of a folder: Glint puts a small sign on the
                // drawing that says which folder it is, such as a note for Music.
                t!("A place for the sign"),
                Some(t!("What says which kind it is goes there")),
                board.mark.is_some(),
                false,
                on,
                t,
            ));
        }
        if !Drawings::is_frame(&self.name) {
            return None;
        }
        let on = Self::has(
            |this, is_on: bool, _, cx| {
                let mut board = Board::clone(&this.now());
                let middle = board.middle.unwrap_or_else(|| board.usual_middle());
                board.middle = Some(glint_model::style::craft::pad::Middle { tiles: is_on, ..middle });
                this.goes(board, None, cx);
            },
            cx,
        );
        Some(widgets::switch_row(
            "pad-tiles",
            // For translators: a switch of a drawing pad for a frame round a part of the window: its sides are repeated
            // where they are longer than the drawing, in place of being drawn out.
            t!("Repeat the sides"),
            Some(t!("What is outside of the dashed box is the frame")),
            board.middle.is_some_and(|middle| middle.tiles),
            false,
            on,
            t,
        ))
    }

    /// The colors that the drawing takes from nowhere, the largest first, each with the theme's to give it to.
    fn given(&self, t: &theme::Tokens, cx: &Context<Self>) -> Option<AnyElement> {
        let drawing = self.steps.now().drawing.as_ref()?;
        let shares = drawing.shares().into_iter().take(MOST_COLORS);
        let colors: Vec<Color> = shares.map(|(color, _)| color).collect();
        let this = cx.weak_entity();
        let give = move |color: Color, role: Tint, cx: &mut App| {
            this.update(cx, |this, cx| {
                let board = this.now().dyed(color, Dye::of(role));
                this.goes(board, None, cx);
            })
            .ok();
        };
        own::given(colors, give, t, cx)
    }

    /// What there is to say about the tool, where it isn't seen by itself what it does.
    fn says(&self) -> Option<SharedString> {
        match self.tool {
            Tool::Pen => Some(t!(
                "Press for each corner, and drag for a curve. A press on the first one closes the path, Enter ends it."
            )),
            Tool::Select if self.chosen.is_none() && self.boxed().is_none() && !self.now().is_empty() => {
                Some(t!("Press a shape to move it, to size it or to give it another color."))
            }
            _ => None,
        }
    }
}

/// `row` as wide as the page is.
fn whole(row: AnyElement) -> Div {
    div().w_full().child(row)
}

impl Render for Pad {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // While it is over the window, only its controls are here.
        let board = (!self.is_large).then(|| self.small(window, cx));
        let refusal = self
            .refusal
            .clone()
            .map(|words| widgets::refusal(&["pad", "refusal"], words, &t));
        let says = self.says().map(|words| widgets::note(words, &t).px_0().py_0());
        let mixing = self.colors(cx);
        col()
            .w_full()
            .align_start()
            .gap(space(3.))
            .child(self.tools(cx))
            .child(self.whole(cx))
            .children(board)
            .children(refusal)
            .children(says)
            .children(self.shape(cx))
            .children(self.of_tool(cx))
            .children(self.symmetry(cx))
            .children(mixing)
            .children(self.switches(&t, cx).map(whole))
            .children(self.given(&t, cx).map(whole))
    }
}
