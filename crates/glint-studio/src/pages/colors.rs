//! The tab "Colors": five colors on a wheel that the whole window follows while they are dragged, the characters that a
//! look can have in them, and how its light side and its dark one go together.

pub mod handles;
pub mod own;
#[cfg(test)]
mod tests;

use self::handles::{Handles, handles_of};
use super::added::added;
use super::background::calm::after;
use super::blends::{self, of_blends};
use super::code::{self, of_code};
use super::famous::of_famous;
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::chance::new_seed;
use crate::making::check::{faults, mended, read_on};
use crate::making::harmony::{HARMONIES, Harmony};
use crate::making::modes::{other_side, swapped, under_files};
use crate::making::palette::{KINDS, Kind, ROLES, Use, Wish};
use crate::making::theme::{Theme, palette_of, with_style};
use crate::making::wheel::place_of;
use crate::sdk::fault::{Done, Stop};
use crate::sdk::looks::{self, Shows};
use crate::sdk::now;
use crate::sdk::page::{Block, Field, Pick, WheelHandle, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How long the hand rests before the small windows are made for where it is, in milliseconds.
const RESTS: f64 = 300.0;

/// The colors of a look that its window has, by which the handles are known: of which side they are, and each with its
/// name.
type Named = (bool, Vec<(String, String)>);

/// The look in the manner of a kind.
#[derive(Clone)]
struct InKind {
    kind: &'static Kind,
    picture: Picture,
}

/// What there is to see in small.
#[derive(Default)]
struct Small {
    kinds: Vec<InKind>,
    /// The look in the light, and in the dark.
    sides: Option<[Picture; 2]>,
}

/// The page.
struct Colors {
    studio: Studio,
    /// The handles by the colors that the window had here. So "Undo" brings them back too, and other shapes keep them.
    known: RefCell<HashMap<Named, Handles>>,
    handles: RefCell<Handles>,
    /// The small windows. They stay as they are while the hand moves.
    small: RefCell<Small>,
    /// What waits for the hand to rest.
    rests: RefCell<Option<Stop>>,
}

/// The tab.
#[must_use]
pub fn colors(studio: &Studio) -> Rc<dyn Side> {
    let work = studio.work();
    Rc::new(Colors {
        studio: studio.clone(),
        known: RefCell::default(),
        handles: RefCell::new(handles_of(&work.theme(), work.is_dark(), &work.seen())),
        small: RefCell::default(),
        rests: RefCell::default(),
    })
}

impl Colors {
    fn handles(&self) -> Handles {
        self.handles.borrow().clone()
    }

    /// The colors that the window has now.
    fn named(&self) -> Named {
        let (theme, is_dark) = (self.studio.work().theme(), self.studio.work().is_dark());
        let palette = palette_of(&theme, is_dark);
        let mut all: Vec<_> = palette
            .iter()
            .map(|(key, fill)| (key.to_owned(), fill.clone()))
            .collect();
        all.sort();
        (is_dark, all)
    }

    /// The handles for the look that the window has now.
    fn read(&self) -> Handles {
        let known = self.known.borrow().get(&self.named()).cloned();
        known.unwrap_or_else(|| {
            let work = self.studio.work();
            handles_of(&work.theme(), work.is_dark(), &work.seen())
        })
    }

    fn remembers(&self) {
        self.known.borrow_mut().insert(self.named(), self.handles());
    }

    fn waits_no_longer(&self) {
        if let Some(before) = self.rests.take() {
            before.stop();
        }
    }

    /// The hand is at rest: the small windows are made for where it is.
    ///
    /// The kinds are without the look's own drawings: so their colors can be told apart, and a drag, which has all that
    /// is on the page sent to Glint at each step, isn't slowed down by them.
    fn rest(&self) {
        self.waits_no_longer();
        self.remembers();
        let (theme, handles) = (self.studio.work().theme(), self.handles());
        let bare = with_style(&theme, [("drawings", None), ("stickers", None)]);
        let in_each = KINDS.iter().map(|kind| {
            let within = handles.in_kind(kind);
            InKind {
                kind,
                picture: looks::picture(&within.painted(&bare), within.wish.is_dark, Shows::default()),
            }
        });
        let sides = [false, true].map(|is_dark| looks::picture(&theme, is_dark, Shows::default()));
        *self.small.borrow_mut() = Small {
            kinds: in_each.collect(),
            sides: Some(sides),
        };
    }

    /// Has the window look as the handles say that are `next`. What `joins` is a part of what goes on under the hand.
    async fn puts(self: Rc<Self>, next: Handles, label: String, joins: Option<&str>) -> Done {
        self.waits_no_longer();
        self.remembers();
        *self.handles.borrow_mut() = next.clone();
        let how = How {
            is_dark: Some(next.wish.is_dark),
            joins: joins.map(str::to_owned),
        };
        let work = self.studio.work();
        work.change(label, |theme| next.painted(theme), how).await?;
        if joins.is_none() {
            self.rest();
            return Ok(());
        }
        self.waits_no_longer();
        let dropped = Stop::new();
        *self.rests.borrow_mut() = Some(dropped.clone());
        let me = Rc::clone(&self);
        now::goes_on(async move {
            let given = me.studio.given();
            if !after(RESTS, &dropped).await || given.signal.is_stopped() {
                return Ok(());
            }
            me.rest();
            given.renew()
        });
        Ok(())
    }

    /// Has the look be another one that isn't made by the handles, and has those find their places in it.
    async fn becomes(&self, label: String, make: impl FnOnce(&Theme) -> Theme, is_dark: bool) -> Done {
        self.studio.work().change(label, make, How::on(is_dark)).await?;
        let handles = self.read();
        *self.handles.borrow_mut() = handles;
        self.rest();
        Ok(())
    }

    async fn mends(&self) -> Done {
        let work = self.studio.work();
        let make = |theme: &Theme| mended(theme, work.is_dark(), &work.seen());
        work.change(t!("Readable"), make, How::default()).await?;
        let handles = self.handles().with_own(&work.theme());
        *self.handles.borrow_mut() = handles;
        self.rest();
        Ok(())
    }

    /// The light side is made from the dark one that is seen, or the other way round.
    async fn makes_other(&self) -> Done {
        let work = self.studio.work();
        let (is_dark, seen) = (work.is_dark(), work.seen());
        let make = |theme: &Theme| read_on(&other_side(theme, is_dark, &seen), !is_dark);
        self.becomes(t!("Light and dark"), make, !is_dark).await
    }

    async fn swaps(&self) -> Done {
        let make = |theme: &Theme| read_on(&read_on(&swapped(theme), false), true);
        let is_dark = self.studio.work().is_dark();
        self.becomes(t!("Light and dark"), make, is_dark).await
    }

    /// The others go with the handle that was moved last by another rule. Without one to go by, nothing moves yet.
    async fn is_ruled(self: Rc<Self>, harmony: &'static Harmony) -> Done {
        let handles = self.handles();
        if !harmony.turns.is_empty() {
            return self.puts(handles.ruled(harmony), t!("Harmony"), None).await;
        }
        *self.handles.borrow_mut() = Handles {
            harmony,
            from: handles.five,
            ..handles
        };
        self.rest();
        Ok(())
    }

    fn slider(self: &Rc<Self>, label: String, id: &'static str, of: f64, make: fn(Wish, f64) -> Wish) -> Field {
        let me = self;
        let said = label.clone();
        ui::slider(label, of)
            .id(id)
            .more("unit", "%")
            .on_number(does!([me, said] |value: f64| {
                let handles = me.handles();
                let next = Handles { wish: make(handles.wish, value), ..handles };
                me.puts(next, said, Some(id)).await
            }))
    }

    fn on_wheel(self: &Rc<Self>) -> Vec<Block> {
        let (
            me,
            Handles {
                five, held, harmony, ..
            },
        ) = (self, self.handles());
        let handles = five.iter().zip(&ROLES).map(|(color, role)| {
            let place = place_of(*color);
            WheelHandle {
                across: place.across,
                down: place.down,
                light: color.l,
                label: say(role.label),
                // The page says all colors that the look has then: each as it can be read.
                sets: Vec::new(),
            }
        });
        let rules = HARMONIES.iter().map(|rule| (rule.id.to_owned(), say(rule.label)));
        vec![
            looks::wheel(handles.collect())
                .turns(harmony.turns.to_vec(), harmony.id == "together")
                .held(held)
                .on_move(does!([me] |which: usize, across: f64, down: f64| {
                    let next = me.handles().dragged(which, across, down);
                    me.puts(next, t!("Colors"), Some("wheel")).await
                }))
                .on_relight(does!([me] |light: f64| {
                    let handles = me.handles();
                    me.puts(handles.relit(light), light_of(handles.held), Some("light")).await
                }))
                .into(),
            ui::button(
                t!("Other colors"),
                does!(
                    [me] || {
                        let next = me.handles().thrown(new_seed());
                        me.puts(next, t!("Other colors"), None).await
                    }
                ),
            )
            .icon("dices")
            .into(),
            ui::button(
                t!("Known colors"),
                does!([me] || { me.studio.over(t!("Known colors"), of_famous(&me.studio)).await }),
            )
            .icon("swatch-book")
            .into(),
            added(|| {
                let press = does!([me] || { me.studio.over(code::title(), of_code(&me.studio)).await });
                let blends = does!([me] || { me.studio.over(blends::title(), of_blends(&me.studio)).await });
                vec![
                    ui::button(blends::title(), blends).icon("blend").into(),
                    ui::button(code::title(), press).icon("code").into(),
                ]
            }),
            ui::choice(t!("Harmony"), harmony.id, rules.collect())
                .more("hint", say(harmony.detail))
                .on_text(does!([me] |id: String| {
                    let rule = HARMONIES.iter().find(|rule| rule.id == id).unwrap_or(harmony);
                    me.is_ruled(rule).await
                }))
                .into(),
        ]
    }

    fn kinds(self: &Rc<Self>) -> Vec<Block> {
        let (me, handles) = (self, self.handles());
        let Wish { tint, depth, blend, .. } = handles.wish;
        vec![
            ui::text(format!("### {}", t!("In these colors"))),
            ui::tiles(self.small.borrow().kinds.clone())
                .id("kinds")
                .size("small")
                .pick(Pick::One)
                .picked(|one| is_of(&handles, one.kind))
                .title(|one| say(one.kind.label))
                .picture(|one| one.picture.clone())
                .on_change(does!([me] |picked: Vec<InKind>| {
                    match picked.first() {
                        Some(InKind { kind, .. }) => {
                            let next = me.handles().in_kind(kind);
                            me.puts(next, say(kind.label), None).await
                        }
                        None => Ok(()),
                    }
                }))
                .into(),
            self.slider(t!("How much color"), "tint", tint, |wish, tint| Wish { tint, ..wish })
                .into(),
            self.slider(t!("How much depth"), "depth", depth, |wish, depth| Wish {
                depth,
                ..wish
            })
            .into(),
            self.slider(t!("Blend of two colors"), "blend", blend, |wish, blend| Wish {
                blend,
                ..wish
            })
            .into(),
        ]
    }

    /// Whether all of it can be read.
    fn reads(self: &Rc<Self>) -> Vec<Block> {
        let (me, work) = (self, self.studio.work());
        let under = under_files(&work.theme()).first().copied().unwrap_or("sheet");
        let faults = faults(&work.seen(), under);
        let Some(first) = faults.first() else {
            return vec![ui::note_in(t!("Everything is easy to read"), "good")];
        };
        vec![
            ui::note_in(t!("Hard to read: {what}", what = say(first.label)), "warn"),
            ui::button(t!("Make it readable"), does!([me] || { me.mends().await }))
                .icon("wand-sparkles")
                .into(),
        ]
    }

    fn both_sides(self: &Rc<Self>) -> Vec<Block> {
        let me = self;
        let other = if self.studio.work().is_dark() {
            t!("Make the light side from this")
        } else {
            t!("Make the dark side from this")
        };
        let sides = self.small.borrow().sides.clone();
        let compared =
            sides.map(|[light, dark]| ui::compare(light, dark, t!("The look in the light, and in the dark")));
        vec![
            ui::text(format!("### {}", t!("Light and dark"))),
            compared.into(),
            ui::button(other, does!([me] || { me.makes_other().await })).into(),
            ui::button(t!("Swap their colors"), does!([me] || { me.swaps().await })).into(),
        ]
    }
}

impl Side for Colors {
    fn opens(self: Rc<Self>) -> Going<Done> {
        let handles = self.read();
        *self.handles.borrow_mut() = handles;
        self.rest();
        Box::pin(async { Ok(()) })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        vec![
            self.on_wheel().into(),
            self.kinds().into(),
            self.reads().into(),
            added(|| vec![looks::readings()]),
            self.both_sides().into(),
            looks::section("colors"),
            looks::section("text-colors"),
            looks::section("sign-colors"),
        ]
    }
}

/// Whether all of the window is made in the manner of `kind`.
fn is_of(handles: &Handles, kind: &Kind) -> bool {
    handles.own.is_none() && handles.wish.with(kind.wish) == handles.wish
}

/// What it is called when the handle of this number is made lighter or darker.
fn light_of(which: usize) -> String {
    match ROLES[which].id {
        Use::Ground => t!("Light of the background"),
        Use::Accent => t!("Light of the accent"),
        Use::Folders => t!("Light of the folders"),
        Use::Second => t!("Light of the second color"),
        Use::Third => t!("Light of the third color"),
    }
}
