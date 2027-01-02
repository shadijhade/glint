//! The window in which Windows shows how far a program's copies, moves and deletes are, read and used from outside.
//!
//! Windows' copy engine makes it in the program that asked for them, and shows it about a second after the first one
//! began. It has a tile for each operation. How far one is says a bar, which is a window of its own ([`bars`]). The rest is
//! drawn, and read and pressed as assistive technology does that ([`Tiles`]), which works while the window is hidden too.
//! A question, such as what to do with a file whose name is taken, is asked in the operation's tile, in the place of its
//! bar. Those about taken names and about something in use are read and answered here ([`Question`]).

use crate::automation::{ANSWER, Part, Reader};
use crate::error::CallError;
use crate::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Controls::{PBM_GETPOS, PBM_GETRANGE, PBM_GETSTATE, PBST_PAUSED};

mod question;

pub use question::{Answer, Question, Titled, titled};

/// The class of the window.
const CLASS: &str = "OperationStatusWindow";
/// The class of the window in it that everything is drawn in.
const PAGE: &str = "DirectUIHWND";
/// The class of a bar.
const BAR: &str = "msctls_progress32";
/// The class of what is drawn in the place of a bar once someone has asked for more details. Each operation has two, which
/// are made before its bar.
const CHART: &str = "CvChartWindow";

/// What the parts of a tile that has an operation in it are called. One that asks something has none of the buttons.
const TITLE: [&str; 5] = [
    "eltStartText",
    "eltFirstLocation",
    "eltMiddleText",
    "eltSecondLocation",
    "eltEndText",
];
const ITEM: &str = "eltItemName";
const TIME: [&str; 2] = ["eltTimeRemainingLabel", "eltTimeRemaining"];
const ITEMS: [&str; 2] = ["eltItemsRemainingLabel", "eltItemsRemaining"];
const PAUSE: &str = "eltPauseButton";
const CANCEL: &str = "eltCancelButton";

/// Whether `window` is one that the copy engine shows operations in.
#[must_use]
pub fn is_operation_window(window: Hwnd) -> bool {
    window.class_name() == CLASS
}

/// How far one of the operations in a window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    /// The bar itself. It is there as long as the operation goes on, and tells it from the others.
    pub window: Hwnd,
    /// How much is done, and all there is to do.
    pub done: (u32, u32),
    /// Whether the operation is paused.
    pub paused: bool,
    /// Whether the window has the bar in it, or what stands for it. It hasn't yet about as long as the operation has
    /// taken no second, and not while Windows asks something about it.
    pub drawn: bool,
}

/// How far each operation in `window` is, in the order of their tiles. None for a window that has gone, and for one that
/// has no operation in it, as File Explorer keeps for the next one.
#[must_use]
pub fn bars(window: Hwnd) -> Vec<Bar> {
    let mut found = Vec::new();
    let mut drawn = false;
    window.each_child(|child| {
        let class = child.class_name();
        if class != BAR && class != CHART {
            return ControlFlow::Continue(());
        }
        // Each is in a window of its own, which is hidden in its place.
        drawn |= child.parent().is_some_and(Hwnd::is_shown_in_parent);
        if class == BAR {
            found.push((child, std::mem::take(&mut drawn)));
        }
        ControlFlow::Continue(())
    });
    let bars = found.into_iter().filter_map(|(bar, drawn)| {
        let done = ask(bar, PBM_GETPOS, 0).ok()?;
        Some(Bar {
            window: bar,
            // Without the first argument it gives the end of the range, and with it the start, which is always 0.
            done: (done, ask(bar, PBM_GETRANGE, 0).ok()?),
            paused: ask(bar, PBM_GETSTATE, 0).ok()? == PBST_PAUSED,
            drawn,
        })
    });
    bars.collect()
}

/// Sends `bar` a message that carries only a number, and gives its answer.
///
/// # Errors
///
/// When the bar has gone, or its program doesn't answer.
fn ask(bar: Hwnd, message: u32, wparam: usize) -> Result<u32, CallError> {
    // SAFETY: the messages of this module carry a number and no pointer.
    let answer = unsafe { bar.send_within(message, WPARAM(wparam), LPARAM(0), ANSWER) }?;
    Ok(u32::try_from(answer).unwrap_or(0))
}

/// What the tile of an operation says of it, all of it in Windows' words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    /// What is done, such as "Copying 60 items from Pictures to Backup".
    pub title: OsString,
    /// The item that it is at. Empty until someone has asked the window for more details, once for good, as are the next
    /// two.
    pub item: OsString,
    /// How long the rest takes, such as "Time remaining: About 5 seconds". Empty until that is known.
    pub time: OsString,
    /// How much is left, such as "Items remaining: 51 (9.72 MB)". Empty until that is known.
    pub items: OsString,
}

/// What a tile has in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// How far the operation is.
    Goes(Tile),
    /// A question that is known here.
    Asks(Question),
    /// Anything else, such as another question.
    Other,
}

/// A button in the tile of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Pauses the operation, or lets it go on.
    Pause,
    /// Stops it. What is done stays done.
    Cancel,
}

/// Reads the tiles of operation windows and presses the buttons in them. For one thread.
pub struct Tiles(Reader);

impl std::fmt::Debug for Tiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tiles").finish_non_exhaustive()
    }
}

impl Tiles {
    /// # Errors
    ///
    /// When Windows can't start reading.
    pub fn new() -> Result<Self, CallError> {
        Reader::new().map(Self)
    }

    /// What each tile of `window` says, from the top down.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    pub fn read(&self, window: Hwnd) -> Result<Vec<Said>, CallError> {
        let parts = self.parts(window)?;
        Ok(tiles(&parts).into_iter().map(|tile| said(&seen(tile))).collect())
    }

    /// Presses `button` in tile `at` of `window`, counted from zero. False when there is no such button, or it does nothing
    /// at the moment, as that for a pause until the operation has paused.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    pub fn press(&self, window: Hwnd, at: usize, button: Press) -> Result<bool, CallError> {
        let parts = self.parts(window)?;
        let id = match button {
            Press::Pause => PAUSE,
            Press::Cancel => CANCEL,
        };
        let tile = tiles(&parts).into_iter().nth(at).unwrap_or_default();
        let button = tile.iter().find(|part| part.id() == id && part.is_enabled());
        button.map_or(Ok(false), |button| button.press().map(|()| true))
    }

    /// Gives `answer` to `question` in the tile of the operation that has `bar` in `window`, and with `for_all` to
    /// everything that the same will be asked about. False when that isn't what is asked there at the moment, and when the
    /// box for all doesn't do what it is told: nothing is answered then.
    ///
    /// # Errors
    ///
    /// When the window has gone, or its program doesn't answer.
    pub fn answer(
        &self,
        window: Hwnd,
        bar: Hwnd,
        question: &Question,
        (answer, for_all): (Answer, bool),
    ) -> Result<bool, CallError> {
        // The tiles are in the order of the bars, and one above can go meanwhile.
        let place = || {
            let bars = bars(window);
            let at = bars.iter().position(|one| one.window == bar)?;
            Some((at, bars.len()))
        };
        let before = place();
        let parts = self.parts(window)?;
        let Some((at, count)) = before.filter(|_| place() == before) else {
            return Ok(false);
        };
        let all = tiles(&parts);
        let asks = |tile: &&[Part]| said(&seen(tile)) == Said::Asks(question.clone());
        let own = all.get(at).copied().filter(asks).or_else(|| {
            // An operation that waits for an answer in a dialog box has a bar and no tile, and can be above this one.
            let mut same = all.iter().copied().filter(asks);
            same.next().filter(|_| all.len() < count && same.next().is_none())
        });
        let Some(tile) = own else { return Ok(false) };
        if let Some(all) = tile.iter().find(|part| part.id() == question::FOR_ALL)
            && all.is_ticked()? != for_all
        {
            all.press()?;
            if all.is_ticked()? != for_all {
                return Ok(false);
            }
        }
        let button = tile.iter().find(|part| question::answer_of(&part.id()) == Some(answer));
        button.map_or(Ok(false), |button| button.press().map(|()| true))
    }

    /// Everything drawn in `window`. A hidden window has nothing in it for assistive technology. The one inside it does.
    ///
    /// # Errors
    ///
    /// As [`read`](Self::read).
    fn parts(&self, window: Hwnd) -> Result<Vec<Part>, CallError> {
        self.0.whole(window.first_child_of_class(PAGE).unwrap_or(window))
    }
}

/// The parts of each tile among all the `parts` of a window. What comes before the first tile is the window's.
fn tiles(parts: &[Part]) -> Vec<&[Part]> {
    let begins: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter_map(|(at, part)| is_tile(&part.id()).then_some(at))
        .collect();
    let ends = begins.iter().skip(1).copied().chain([parts.len()]);
    begins
        .iter()
        .zip(ends)
        .filter_map(|(&begin, end)| parts.get(begin..end))
        .collect()
}

/// Whether the program calls a tile this: "eltTile1", "eltTile2" and so on.
fn is_tile(id: &str) -> bool {
    id.strip_prefix("eltTile")
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
}

/// A part of a tile: what its program calls it, what it says, and whether it can be used.
struct Seen {
    id: String,
    name: OsString,
    is_enabled: bool,
}

/// The parts in a tile, without the tile itself, whose name says all of it in one.
fn seen(tile: &[Part]) -> Vec<Seen> {
    let parts = tile.iter().skip(1).map(|part| Seen {
        id: part.id(),
        name: part.name(),
        is_enabled: part.is_enabled(),
    });
    parts.collect()
}

/// What the tile that has these `parts` in it says.
fn said(parts: &[Seen]) -> Said {
    let asks = |id: &str| id.contains("Interrupt") || id.starts_with("IdTile");
    if parts.iter().any(|part| asks(&part.id)) {
        question::asked(parts).map_or(Said::Other, Said::Asks)
    } else {
        goes(parts).map_or(Said::Other, Said::Goes)
    }
}

/// How far the operation is whose tile has these `parts` in it. `None` for one without a title and a button that cancels
/// it.
fn goes(parts: &[Seen]) -> Option<Tile> {
    let text = |id: &str| {
        let part = parts.iter().find(|part| part.id == id);
        part.map(|part| part.name.as_os_str())
    };
    text(CANCEL)?;
    let title: OsString = TITLE.iter().filter_map(|id| text(id)).collect();
    if title.is_empty() {
        return None;
    }
    // Until Windows knows, it says that it calculates.
    let known = |[label, value]: [&str; 2]| {
        let value = text(value).filter(|value| value.to_str().is_some_and(|value| value.contains(char::is_numeric)));
        value.map_or_else(OsString::new, |value| {
            [text(label).unwrap_or_default(), OsStr::new(" "), value]
                .into_iter()
                .collect()
        })
    };
    Some(Tile {
        title,
        item: text(ITEM).unwrap_or_default().to_owned(),
        time: known(TIME),
        items: known(ITEMS),
    })
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
