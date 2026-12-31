//! The pad of the tab "Stickers": a small sign that the person draws cell by cell, with all that they draw it with.

pub mod arranged;
pub mod beside;
pub mod board;
pub mod brought;
pub mod desk;
pub mod inks;
pub mod pictures;
pub mod several;
#[cfg(test)]
mod tests;
pub mod uses;

use self::beside::{WIDE, free_beside, on_drawn};
use self::board::{Board, Hand};
use self::desk::Desk;
use self::inks::{OWN, Paint, Spot, box_of, ink_colors, inks_for, number_from, place_of};
use self::uses::new_drawing;
use super::work::Work;
use crate::making::pixels::pad::{Pad, SIZES, empty_pad, flipped, outlined, resized, turned};
use crate::making::pixels::picture::{Look, picture_of};
use crate::making::pixels::tools::{MIRRORS, Mirror, TOOLS};
use crate::sdk::page::{Block, Button, Drawn, Handle, ui};
use crate::sdk::picture::Picture;
use crate::sdk::words::say;
use crate::{does, english, t};
use glint_model::num::saturating_usize;
use std::rc::Rc;

/// What a drag over the pad can do, what that is called in English, and its sign.
fn hands() -> impl Iterator<Item = (Hand, &'static str, &'static str)> {
    let tools = TOOLS.iter().map(|tool| (Hand::Tool(tool.id), tool.label, tool.icon));
    tools.chain([(Hand::Move, english!("Move"), "move")])
}

/// The sign of a mirror.
const fn icon_of(mirror: Mirror) -> &'static str {
    match mirror {
        Mirror::None => "ban",
        Mirror::Sideways => "flip-horizontal-2",
        Mirror::Both => "grid-2x2",
        Mirror::Four => "fan",
        Mirror::Eight => "snowflake",
    }
}

/// The pad itself, and what is needed with each stroke.
#[must_use]
pub fn pad_to_draw(work: &Work, desk: &Rc<Desk>) -> Vec<Block> {
    let colors = ink_colors(work);
    let look = Look {
        is_dark: work.is_dark(),
        mirror: desk.board().mirror,
        free: Some(saturating_usize(free_beside(WIDE))),
    };
    let pixels = picture_of(desk.board().pad(), saturating_usize(WIDE), &colors, look);
    let side = |pixels: usize| u32::try_from(pixels).unwrap_or(u32::MAX);
    let picture = Picture::of_pixels(&*pixels.data, side(pixels.width), side(pixels.height)).ok();
    let draws = does!([desk] |drawn: Drawn| {
        let places = drawn.line.iter().map(|(across, down)| [on_drawn(*across), *down]);
        let places: Vec<[f64; 2]> = places.collect();
        desk.board_mut().draws(&places, drawn.begins, drawn.ends);
        if drawn.ends {
            return desk.changed().await;
        }
        desk.goes_on();
        Ok(())
    });
    let all: Vec<_> = hands().collect();
    let open = all.iter().position(|(hand, ..)| *hand == desk.board().hand);
    let labels = all
        .iter()
        .map(|(_, label, icon)| (say(label), Some((*icon).to_owned())));
    let tabs = ui::tabs(
        open.unwrap_or(0),
        labels.collect(),
        does!([desk] |to: usize| {
            if let Some((hand, ..)) = hands().nth(to) {
                desk.board_mut().hand = hand;
            }
            Ok(())
        }),
    );
    vec![
        picture
            .map(|picture| ui::picture(picture, t!("The pad")).id("pad").on_draw(draws))
            .into(),
        tabs,
        paint_box(desk, &colors).into(),
        with_all_of_it(desk).into(),
    ]
}

/// The colors to draw with.
fn paint_box(desk: &Rc<Desk>, colors: impl Fn(&str) -> String) -> Vec<Block> {
    let (inks, chosen) = {
        let board = desk.board();
        (inks_for(board.pad(), &desk.own(), &board.ink), board.ink.clone())
    };
    let at = if desk.has_own() {
        OWN
    } else {
        inks.iter().position(|paint| paint.ink == chosen).unwrap_or(0)
    };
    let count = inks.len();
    let Spot { across, down, step } = place_of(at, count);
    let handle = inks.get(at).map(|Paint { ink, label }| Handle {
        across,
        down,
        label: Some(say(label)),
        color: Some(colors(ink)),
        step: Some(step),
    });
    let picture = box_of(&inks, &colors);
    let moved = does!([desk, inks] |_handle: usize, across: f64, down: f64| {
        let number = number_from(at, across, down, count);
        if let Some(paint) = inks.get(number) {
            desk.takes(paint.ink.clone(), number == OWN);
        }
        Ok(())
    });
    let own = || {
        let mixes = does!([desk] |color: String| { desk.mixes(color).await });
        ui::color(t!("Your own color"), desk.own()).on_text(mixes)
    };
    vec![
        ui::picture(picture, t!("The colors to draw with"))
            .id("inks")
            .handles(handle.into_iter().collect(), moved)
            .into(),
        desk.has_own().then(own).into(),
    ]
}

/// What is done with all of the pad at once.
fn with_all_of_it(desk: &Rc<Desk>) -> Vec<Block> {
    /// A small button that does something with the board.
    fn small(desk: &Rc<Desk>, label: String, icon: &str, does: impl Fn(&mut Board) + Clone + 'static) -> Button {
        let press = does!(
            [desk, does] || {
                does(&mut desk.board_mut());
                desk.changed().await
            }
        );
        ui::button(label, press).icon(icon).small()
    }
    /// One that has all of the pad be what is made of it.
    fn puts(make: impl Fn(&Pad) -> Pad + Clone + 'static) -> impl Fn(&mut Board) + Clone + 'static {
        move |board| board.puts(make(board.pad()))
    }
    let (can_go_back, can_go_on) = (desk.board().can_go_back(), desk.board().can_go_on());
    let mut back = small(desk, t!("Undo a stroke"), "undo-2", Board::go_back).off(!can_go_back);
    let mut on = small(desk, t!("Redo a stroke"), "redo-2", Board::go_on).off(!can_go_on);
    // While the last thing was done here, these keys are for the pad and not for the look.
    if desk.is_last() && can_go_back {
        back = back.keys("Ctrl+Z");
    }
    if desk.is_last() && can_go_on {
        on = on.keys("Ctrl+Y");
    }
    let outlines = |board: &mut Board| board.puts(outlined(board.pad(), &board.ink));
    let begins = |board: &mut Board| board.begins(new_drawing("sign", empty_pad(board.pad().size)));
    vec![
        back.into(),
        on.into(),
        small(desk, t!("Flip"), "flip-horizontal-2", puts(flipped)).into(),
        small(desk, t!("Turn"), "rotate-cw", puts(turned)).into(),
        small(desk, t!("Draw an outline"), "square-dashed", outlines).into(),
        small(desk, t!("Begin another one"), "file-plus", begins).into(),
    ]
}

/// What is set once for a drawing.
#[must_use]
pub fn pad_settings(desk: &Rc<Desk>) -> Vec<Block> {
    let (mirror, size) = (desk.board().mirror, desk.board().pad().size);
    let mirrors = MIRRORS
        .iter()
        .map(|one| (say(one.label), Some(icon_of(one.id).to_owned())));
    let sizes = SIZES.iter().map(|size| (size.to_string(), size.to_string()));
    vec![
        ui::tabs(
            MIRRORS.iter().position(|one| one.id == mirror).unwrap_or(0),
            mirrors.collect(),
            does!([desk] |to: usize| {
                if let Some(mirror) = MIRRORS.get(to) {
                    desk.board_mut().mirror = mirror.id;
                }
                Ok(())
            }),
        ),
        ui::choice(t!("Cells per side"), &size.to_string(), sizes.collect())
            .on_text(does!([desk] |size: String| {
                let Some(size) = SIZES.into_iter().find(|one| one.to_string() == size) else {
                    return Ok(());
                };
                let pad = resized(desk.board().pad(), size);
                desk.board_mut().puts(pad);
                desk.changed().await
            }))
            .into(),
    ]
}
