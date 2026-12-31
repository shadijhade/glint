//! The pad: that all that is done with a drawing comes out as the script has it, lines and how they are taken back, and
//! a drawing that is kept until the next time.

use super::arranged::{Signs, WAYS, arranged, cleared, signs_by_chance};
use super::board::{Board, Hand};
use super::inks::{ACROSS, OWN, colors_in, drawn_box, inks_by_chance, inks_for, number_at, number_from, place_of};
use super::pictures::drawn_alone;
use super::uses::{
    Drawing, Sign, drawings_for_pad, has_icon, having, icon_in, icons, is_pattern, is_sign, stuck, stuck_on, swept,
    with_drawing, with_icon, with_icon_of, with_pattern, with_sign,
};
use crate::making::chance::{Dice, dice};
use crate::making::js;
use crate::making::modes::plainly;
use crate::making::options::before;
use crate::making::pixels::begins::BEGINS;
use crate::making::pixels::drawing::svg_of;
use crate::making::pixels::pad::{Pad, SIZES, empty_pad, is_alike, resized};
use crate::making::pixels::read::pad_in;
use crate::making::pixels::sign::chance_sign;
use crate::making::pixels::tools::{MIRRORS, TOOLS};
use crate::making::poster::tests::{THEMES, compare, print_of, theme_in};
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, drawings_of, palette_of, plain, style_of};
use crate::pages::begun::begun;
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Window};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::fmt::Write as _;

const GOLD: &str = include_str!("../../making/gold/pad_desk.txt");

/// What the drawings by chance are drawn in.
const INKS: [&str; 5] = ["#1e1a2b", "@accent", "@red", "@teal", "#fff"];

/// The lines of the script's list with this tag.
fn lines(tag: &str) -> String {
    let is_its = |line: &&str| line.split('\t').next() == Some(tag);
    GOLD.lines().filter(is_its).collect::<Vec<_>>().join("\n")
}

/// The signs to begin with, each under a name of its own.
fn signs() -> Vec<Drawing> {
    let digits = |mut number: usize| {
        let mut digits = Vec::new();
        for _ in 0..4 {
            digits.push(char::from_digit(u32::try_from(number % 36).unwrap(), 36).unwrap());
            number /= 36;
        }
        digits.into_iter().rev().collect::<String>()
    };
    let each = BEGINS.iter().enumerate().map(|(at, begin)| Drawing {
        name: format!("drawn-{}-{}", begin.id, digits(at * 7919)),
        pad: begin.pad.clone(),
    });
    each.collect()
}

fn told(theme: &Theme) -> Json {
    print_of(&plainly(&js::stringify(&js::tidy(json!(theme)))))
}

fn number(asked: &Json) -> usize {
    usize::try_from(asked.as_u64().expect("a number")).unwrap()
}

/// Does what chance says with a drawing in `theme`: the number of the deed, the name of the drawing and that of an icon.
fn does(chance: &mut Dice, theme: &mut Theme, signs: &[Drawing], step: usize) -> (f64, String, &'static str) {
    let mut drawing = chance.one_of(signs).unwrap().clone();
    if chance.does(0.4) {
        drawing.pad = chance_sign(chance.whole(0.0, 9999.0), &INKS);
    }
    let (deed, is_on) = (chance.whole(0.0, 9.0), chance.does(0.7));
    let all: Vec<_> = icons().collect();
    let icon = chance.one_of(&all).unwrap().name;
    let Drawing { name, pad } = &drawing;
    let next = match saturating_usize(deed) {
        0 => with_drawing(theme, &drawing),
        1 => stuck(theme, &drawing).ok(),
        2 => stuck_on(theme, name, &svg_of(pad)).ok(),
        3 => Some(with_sign(theme, Sign::Folders, &drawing, is_on)),
        4 => Some(with_sign(theme, Sign::Emblem, &drawing, is_on)),
        5 => Some(with_pattern(theme, &drawing, is_on)),
        6 => Some(with_icon(theme, &drawing, is_on.then_some(icon))),
        7 => Some(with_icon_of(theme, icon, is_on.then(|| svg_of(pad)).as_deref())),
        8 => Some(swept(&having(theme, &drawing))),
        _ => {
            let (way, seed) = (chance.one_of(&WAYS).unwrap(), nearest_f64(step));
            let made = if is_on {
                arranged(theme, way, &signs_by_chance(seed), seed)
            } else {
                cleared(theme, way)
            };
            Some(swept(&made))
        }
    };
    if let Some(next) = next {
        *theme = next;
    }
    (deed, drawing.name, icon)
}

#[test]
fn a_look_has_a_drawing_after_each_deed_as_the_script_has_it() {
    let _before = before::go_back();
    let (signs, state) = (signs(), RefCell::new((dice(0.0), plain(""))));
    compare(&lines("deed"), |_, asked| {
        let (run, step) = (number(&asked[0]), number(&asked[1]));
        let mut state = state.borrow_mut();
        if step == 0 {
            let theme = if run < 12 { plain("") } else { THEMES[run * 5].clone() };
            *state = (dice(nearest_f64(run)), theme);
        }
        let (chance, theme) = &mut *state;
        let (deed, name, icon) = does(chance, theme, &signs, step);
        let names: Vec<String> = drawings_for_pad(theme).into_iter().map(|one| one.name).collect();
        json!([
            deed,
            told(theme),
            icon_in(theme, &name),
            is_pattern(theme, &name),
            is_sign(theme, Sign::Emblem, &name),
            has_icon(theme, icon),
            names
        ])
    });
}

#[test]
fn signs_that_go_together_are_those_of_the_script() {
    compare(&lines("signs"), |_, asked| {
        let Signs { large, small, .. } = signs_by_chance(asked.as_f64().unwrap());
        json!({ "large": large, "small": small })
    });
}

#[test]
fn stickers_are_put_on_in_each_way_as_the_script_puts_them_on() {
    compare(&lines("way"), |_, asked| {
        let at = number(&asked[0]);
        let own = "own:drawn-sign-0001".to_owned();
        let own = Signs {
            large: vec![(own.clone(), 1.0)],
            small: vec![own],
            cells: nearest_f64(SIZES[at % 5]),
        };
        let way = WAYS.iter().find(|way| way.id == asked[1]).unwrap();
        let (theme, seed) = (&THEMES[(at * 3) % THEMES.len()], nearest_f64(at));
        let [first, second] = [signs_by_chance(seed), own].map(|all| arranged(theme, way, &all, seed * 1.5));
        let all = style_of(&first)["stickers"].as_array().unwrap();
        let last = &all[all.len().saturating_sub(3)..];
        let before = style_of(theme).get("stickers").and_then(Json::as_array);
        let before = before.map_or(0, Vec::len);
        json!([last, [told(&first), told(&second), told(&cleared(&first, way))], before])
    });
}

#[test]
fn lines_and_steps_on_the_board_come_out_as_in_the_script() {
    let signs = signs();
    let state = RefCell::new((dice(0.0), Board::new(signs[0].clone())));
    let hands: Vec<Hand> = TOOLS
        .iter()
        .map(|tool| Hand::Tool(tool.id))
        .chain([Hand::Move])
        .collect();
    compare(&lines("board"), |_, asked| {
        let mut state = state.borrow_mut();
        if asked[1] == 0 {
            let mut chance = dice(asked[0].as_f64().unwrap() + 0.5);
            let first = chance.one_of(&signs).unwrap().clone();
            *state = (chance, Board::new(first));
        }
        let (chance, board) = &mut *state;
        let deed = chance.whole(0.0, 9.0);
        match saturating_usize(deed) {
            0 => board.go_back(),
            1 => board.go_on(),
            2 => board.puts(chance.one_of(&signs).unwrap().pad.clone()),
            3 => board.begins(chance.one_of(&signs).unwrap().clone()),
            _ => {
                board.hand = *chance.one_of(&hands).unwrap();
                chance.one(&INKS).clone_into(&mut board.ink);
                board.mirror = chance.one_of(&MIRRORS).unwrap().id;
                let parts = saturating_usize(chance.whole(1.0, 3.0));
                for part in 0..parts {
                    let count = saturating_usize(chance.whole(0.0, 3.0));
                    let places: Vec<[f64; 2]> = (0..count).map(|_| [chance.next(), chance.next()]).collect();
                    let begins = part == 0 && chance.does(0.9);
                    board.draws(&places, begins, part + 1 == parts);
                }
            }
        }
        let Drawing { name, pad } = board.drawing();
        json!([
            deed,
            name,
            print_of(&svg_of(pad)),
            board.can_go_back(),
            board.can_go_on()
        ])
    });
}

#[test]
fn the_paint_box_has_the_colors_that_it_has_in_the_script() {
    let signs = signs();
    compare(&lines("inks"), |_, asked| {
        let (theme, is_dark) = theme_in(asked);
        let at = number(&asked[0]);
        let colors = colors_in(&palette_of(theme, is_dark), seen_of(theme, is_dark));
        let pad = &signs[at % signs.len()].pad;
        let all = inks_for(pad, "#ff8fb1", if at % 2 == 1 { "@accent-40" } else { "#abcdef" });
        let others = ["@", "@accent-40", "@nobody", "@text-7.5-9", "@window-0", "@line"].map(&colors);
        json!([
            all.iter().map(|paint| colors(&paint.ink)).collect::<String>(),
            others,
            inks_by_chance(&colors),
            print_of(&drawn_box(&all, &colors)),
            print_of(&drawn_alone(pad, &colors)),
        ])
    });
}

#[test]
fn a_handle_in_the_paint_box_is_at_the_ink_that_it_is_at_in_the_script() {
    compare(&lines("place"), |_, asked| {
        let (from, count) = (number(&asked[0]), number(&asked[1]));
        let spot = place_of(from, count);
        let (down, step) = (spot.down, spot.step);
        let to = [
            down + step,
            down - step,
            down + 5.0 * step,
            down - 5.0 * step,
            0.0,
            1.0,
            0.33,
            down,
        ];
        let to = to.map(|down| number_from(from, spot.across, down.clamp(0.0, 1.0), count));
        let at = [0.0, 0.2, 0.5, 0.97, 1.0].map(|part| number_at(part, 1.0 - part, count));
        json!([[spot.across, down, step], to, at])
    });
}

/// What the pad had on it when it was kept last.
fn kept(window: &Window) -> Pad {
    let kept = window.kept("pad");
    pad_in(kept["svg"].as_str().unwrap()).expect("a drawing of the pad")
}

fn is_empty(pad: &Pad) -> bool {
    pad.cells.iter().all(Option::is_none)
}

/// From one corner of the pad to the other. The strip on the right belongs to the scroll bar.
const DIAGONAL: [(f64, f64); 2] = [(0.01, 0.01), (0.94, 0.99)];

#[test]
fn a_line_has_no_gaps_and_is_taken_back_as_one_stroke() {
    let (window, page) = begun(Look::default(), Some(Tab::Stickers));
    page.press("Begin another one");
    page.draw_part(&DIAGONAL[..1], true, false);
    page.draw_part(&DIAGONAL[1..], false, true);
    let drawn = kept(&window);
    let mut across = drawn.cells.iter().step_by(drawn.size + 1);
    assert!(across.all(Option::is_some), "each cell between the corners has the ink");
    page.press("Undo a stroke");
    assert!(is_empty(&kept(&window)));
    page.press("Redo a stroke");
    assert!(is_alike(&kept(&window), &drawn));
}

#[test]
fn a_line_is_there_though_its_beginning_did_not_come() {
    let (window, page) = begun(Look::default(), Some(Tab::Stickers));
    page.press("Begin another one");
    page.draw_part(&DIAGONAL, false, true);
    assert!(!is_empty(&kept(&window)));
    page.press("Undo a stroke");
    assert!(is_empty(&kept(&window)));
}

#[test]
fn each_key_goes_from_one_color_of_the_paint_box_to_the_next() {
    let count = 20;
    for number in 0..count {
        let spot = place_of(number, count);
        let goes = |down: f64| number_from(number, spot.across, down.clamp(0.0, 1.0), count);
        let below = if number + ACROSS < count {
            number + ACROSS
        } else {
            number
        };
        assert_eq!(goes(spot.down + spot.step), below);
        assert_eq!(
            goes(spot.down - spot.step),
            number.checked_sub(ACROSS).unwrap_or(number)
        );
    }
}

#[test]
fn a_color_of_ones_own_is_there_again_the_next_time() {
    let (window, page) = begun(Look::default(), Some(Tab::Stickers));
    let spot = place_of(OWN, OWN + 1);
    page.move_to(0, spot.across, spot.down);
    page.fill("Your own color", "#123456");
    page.close();
    assert_eq!(window.kept("pad")["own"], "#123456");
}

#[test]
fn what_is_on_the_pad_is_there_again_the_next_time() {
    let (window, page) = begun(Look::default(), Some(Tab::Stickers));
    page.draw(&DIAGONAL);
    let drawn = kept(&window);
    window.place("studio").press("Stick it on");
    let theme = window.theme();
    let svg = drawings_of(&theme).values().next().and_then(Json::as_str).unwrap();
    assert!(is_alike(&pad_in(svg).unwrap(), &drawn));
}

#[test]
fn a_drawing_can_be_read_again_from_what_a_look_has_of_it_and_from_what_glint_makes_of_that() {
    /// The value of the attribute `name` of a path.
    fn said<'path>(path: &'path str, name: &str) -> &'path str {
        let (_, rest) = path.split_once(&format!("{name}='")).unwrap();
        rest.split_once('\'').unwrap().0
    }
    let small = &BEGINS[0].pad;
    for pad in [small.clone(), resized(small, 32), empty_pad(8)] {
        let svg = svg_of(&pad);
        let mut parts = svg.split("<path ");
        let mut rewritten = parts
            .next()
            .unwrap()
            .replacen("<svg ", "<svg xmlns=\"http://www.w3.org/2000/svg\" ", 1);
        for path in parts {
            let (path, rest) = path.split_once("/>").unwrap();
            let (fill, line) = (said(path, "fill"), said(path, " d"));
            let others = path.strip_prefix(&format!("fill='{fill}' ")).unwrap();
            let (between, _) = others.split_once("d='").unwrap();
            let _ = write!(rewritten, "<path d=\"{line}\" {between} fill=\"{fill}\"/>{rest}");
        }
        for text in [svg, rewritten] {
            assert!(is_alike(&pad_in(&text).expect(&text), &pad));
        }
    }
    assert!(pad_in("<svg viewBox='0 0 16 16'><circle r='4'/></svg>").is_none());
}
