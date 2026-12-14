//! Finding bytes in the file. It is read from its start in the background, a piece at a time, and the matches come in
//! as they are found.

use super::{BytesError, BytesSource, Ground, HexPreview, LINE, Readable};
use crate::components::preview::find::{FindStatus, Matches};
use crate::components::preview::on_core;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::theme;
use async_channel::Sender;
use glint_model::find::{Bytes, Scan};
use glint_model::num::{saturating_usize, usize_from_u64};
use std::ops::Range;

/// How much is read at a time: the most glint-core gives.
const PIECE: u32 = 1024 * 1024;
/// The most matches that are gone through.
const MOST_MATCHES: usize = 100_000;

/// What is looked for, and where it was found so far.
pub(super) struct Search {
    /// What was typed, until the reading begins. None when that is more than can be looked for.
    sought: Option<Bytes>,
    matches: Matches<u64>,
    /// Why the file couldn't be read to its end.
    failed: Option<BytesError>,
    reading: Keep<Task<()>>,
}

impl Search {
    pub(super) fn status(&self) -> FindStatus {
        let status = self.matches.status(false);
        match &self.failed {
            Some(error) => FindStatus {
                text: error.to_string().into(),
                searching: false,
                ..status
            },
            None => status,
        }
    }
}

/// The matches in a piece of the file, and whether it was the last piece.
type Found = (Vec<Range<u64>>, bool);

/// Reads the file at `path` for `sought`, to its end or until nobody listens any more.
///
/// # Errors
///
/// When a piece of it can't be read. What was found before has been sent.
async fn scan(bytes: BytesSource, path: String, sought: Bytes, found: Sender<Found>) -> Result<(), BytesError> {
    let mut scan = Scan::new(sought);
    let (mut read, mut last) = (0, false);
    while !last {
        let (size, piece) = on_core::try_run::<_, _, BytesError>(bytes(path.clone(), read, PIECE)).await?;
        read += piece.len() as u64;
        // A file that has got shorter since gives nothing past its end.
        last = read >= size || piece.is_empty();
        let places = scan.read(&piece, last);
        if (last || !places.is_empty()) && found.send((places, last)).await.is_err() {
            break;
        }
    }
    Ok(())
}

impl HexPreview {
    /// Looks for what is typed from the selected byte on, which is where the match gone to last begins, or else from the
    /// first row in view. An empty text ends the search.
    pub(super) fn look_for(&mut self, typed: &str, cx: &mut Context<Self>) {
        let from = self.at.unwrap_or_else(|| self.first_in_view(cx));
        self.search = (!typed.is_empty()).then(|| Search {
            sought: Bytes::new(typed),
            matches: Matches::new(from, MOST_MATCHES),
            failed: None,
            reading: Keep::default(),
        });
        self.run_search(cx);
        cx.notify();
    }

    /// Goes to the match after the one gone to, or to the one before.
    pub(super) fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.matches.step(forward);
            self.go_to_match(cx);
        }
    }

    /// Reads the file for what is looked for. Before its first bytes are in, there is nowhere to go to a match.
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let (Some(search), Readable::Ready(path), Some(_)) = (&mut self.search, &self.readable, self.size) else {
            return;
        };
        let Some(sought) = search.sought.take() else {
            search.matches.add([], true);
            return;
        };
        let (sender, found) = async_channel::bounded(1);
        let reading = cx.background_spawn(scan(self.source.bytes.clone(), path.clone(), sought, sender));
        search.reading.hold(cx.spawn(async move |this, cx| {
            while let Ok((places, last)) = found.recv().await {
                let more = this.update(cx, |this, cx| this.found(places, last, cx));
                if !more.unwrap_or(false) {
                    return;
                }
            }
            if let Err(error) = reading.await {
                this.update(cx, |this, cx| {
                    if let Some(search) = &mut this.search {
                        search.failed = Some(error);
                        cx.notify();
                    }
                })
                .ok();
            }
        }));
    }

    /// Takes the next matches, and goes to the first from where the search began once it is among them. Returns whether
    /// there may be more.
    fn found(&mut self, places: Vec<Range<u64>>, last: bool, cx: &mut Context<Self>) -> bool {
        let Some(search) = &mut self.search else {
            return false;
        };
        let waiting = search.matches.current().is_none();
        search.matches.add(places, last);
        let more = !search.matches.is_over();
        if waiting {
            self.go_to_match(cx);
        }
        cx.notify();
        more
    }

    fn go_to_match(&mut self, cx: &mut Context<Self>) {
        let current = self.search.as_ref().and_then(|search| search.matches.current());
        if let Some(place) = current {
            self.select_at(i128::from(place.start), cx);
        }
    }

    /// Where the first row in view begins.
    fn first_in_view(&self, cx: &App) -> u64 {
        let above = -self.scroll.0.borrow().base_handle.offset().y;
        let rows = saturating_usize(above / LINE.to_pixels(theme::rem_size(cx)));
        self.base() + rows as u64 * self.cols()
    }

    /// The grounds that bytes of the row at `offset`, `len` bytes long, are drawn on: the matches', the selected byte's,
    /// and the one of the match gone to. Each covers the ones before it.
    pub(super) fn grounds(&self, offset: u64, len: usize, t: &theme::Tokens) -> Vec<Ground> {
        let row = offset..offset + len as u64;
        let matches = self.search.as_ref().map(|search| &search.matches);
        let all = matches.map_or(&[][..], Matches::places);
        let first = all.partition_point(|place| place.end <= row.start);
        let here = all.iter().skip(first).take_while(|place| place.start < row.end);
        let here = here.map(|place| (place.clone(), theme::match_tone(t)));
        let selected = self.at.map(|at| (at..at + 1, t.primary.opacity(0.22)));
        let current = matches.and_then(Matches::current);
        let current = current.map(|place| (place, theme::found_tone(t)));
        here.chain(selected)
            .chain(current)
            .filter_map(|(place, tone)| {
                let (start, end) = (place.start.max(row.start), place.end.min(row.end));
                let within = usize_from_u64(start.checked_sub(offset)?)..usize_from_u64(end.checked_sub(offset)?);
                (!within.is_empty()).then_some((within, tone))
            })
            .collect()
    }
}
