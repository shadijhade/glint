//! "Cut…": parts of a video or of a sound, in one file or each in its own, without loss or exactly where they are set.

use super::batch::{Job, Outcome, open_clips, write};
use super::fields::{chapters_note, sound_note};
use super::times::{second_in, time_text};
use crate::clip::{Clip, Kind};
use crate::containers::{codec_for, container_of, type_anew};
use crate::encoders::with_encoder;
use crate::ffmpeg::{BROKEN, Tell, in_plain_words};
use crate::keys::{Key, finds_keys, key_from, key_until};
use crate::making::anew::{has_index, piece_anew, pieces_anew, shape_of};
use crate::making::parts::{End, Part, length_of, rest_of};
use crate::making::pieces::{Piece, copied};
use crate::waves::{shown_part, waves_of};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Leaf, Pick, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, run, say};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

/// How many pictures there are along a video: one row of them.
const PICTURES: u32 = 5;

/// What the person keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keeps {
    /// The parts in one file.
    One,
    /// Each in its own.
    Each,
    /// All but them.
    Rest,
}

impl fmt::Display for Keeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::One => "one",
            Self::Each => "each",
            Self::Rest => "rest",
        })
    }
}

/// What the person has chosen of a clip.
#[derive(Clone)]
struct Chosen {
    /// There is always one.
    parts: Vec<Part>,
    /// The number of the part that the fields are for.
    current: usize,
    keeps: Keeps,
}

/// What the page has.
struct Cutting {
    stay: Stay,
    clip: Rc<Clip>,
    /// How loud a sound is along its time.
    waves: Option<Picture>,
    chosen: RefCell<Chosen>,
    /// What each part that is kept begins with when nothing is encoded anew.
    begins: RefCell<Vec<Key>>,
    /// The moment of the picture that is ticked among those along the video.
    moment: Cell<Option<f64>>,
    /// Whether it is encoded anew, and begins and ends exactly where the person says.
    is_anew: Cell<bool>,
    outcome: Outcome,
}

/// Where a part begins that has no picture with which it could.
const NEVER: Key = Key {
    at: f64::INFINITY,
    from: f64::INFINITY,
};

/// Cuts the file that the person chose.
pub async fn cut(stay: Stay) -> Done<Option<View>> {
    if stay.items.len() > 1 {
        return Err(Fault::said(say!("Choose only one file to cut")));
    }
    let (clips, _) = open_clips(&stay).await?;
    let clip = clips
        .into_iter()
        .next()
        .ok_or_else(|| Fault::broken("There is nothing to cut"))?;
    if clip.seconds <= 0.0 {
        return Err(Fault::said(say!(BROKEN)));
    }
    let waves = if clip.video().is_some() {
        None
    } else {
        stay.progress(None, Some(&say!("Listens to it"))).await?;
        waves_of(&clip).await?
    };
    let whole = Part {
        from: 0.0,
        to: clip.seconds,
    };
    let page = Rc::new(Cutting {
        stay,
        waves,
        chosen: RefCell::new(Chosen {
            parts: vec![whole],
            current: 0,
            keeps: Keeps::One,
        }),
        begins: RefCell::new(vec![Key { at: 0.0, from: 0.0 }]),
        moment: Cell::new(None),
        is_anew: Cell::new(!finds_keys(&clip)),
        clip,
        outcome: Outcome::default(),
    });
    Ok(ui::view(move || page.view()))
}

impl Chosen {
    /// The part that the fields are for.
    fn part(&self) -> Part {
        let nothing = Part { from: 0.0, to: 0.0 };
        self.parts.get(self.current).copied().unwrap_or(nothing)
    }

    /// What of something with so many `seconds` is to be in the new files.
    fn kept(&self, seconds: f64) -> Vec<Part> {
        if self.keeps == Keeps::Rest {
            rest_of(&self.parts, seconds)
        } else {
            self.parts.clone()
        }
    }

    /// Begins another part behind the one that the fields are for.
    fn add(&mut self, seconds: f64) {
        let Part { to, .. } = self.part();
        self.parts.push(Part {
            from: if to < seconds { to } else { 0.0 },
            to: seconds,
        });
        self.current = self.parts.len() - 1;
    }

    /// Removes the part of that `number`. The fields stay with theirs, or go to the one before it.
    fn remove(&mut self, number: usize) {
        // The last one stays. Two presses can be on their way for it.
        if self.parts.len() < 2 || number >= self.parts.len() {
            return;
        }
        self.parts.remove(number);
        if number <= self.current {
            self.current = self.current.saturating_sub(1);
        }
        if self.parts.len() == 1 && self.keeps == Keeps::Each {
            self.keeps = Keeps::One;
        }
    }
}

impl Cutting {
    fn view(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let clip = &*self.clip;
        let (part, count) = {
            let chosen = self.chosen.borrow();
            (chosen.part(), chosen.parts.len())
        };
        let (has_video, pieces) = (clip.video().is_some(), self.pieces());
        let is_whole = pieces.len() == 1 && length_of(pieces.iter().map(Piece::part)) >= clip.seconds;
        let is_off = pieces.is_empty() || is_whole;
        let waves = self.waves.as_ref().map(|waves| {
            let shown = shown_part(waves, part.from / clip.seconds, part.to / clip.seconds);
            ui::picture(shown, say!("How loud it is"))
        });
        let another = does!(
            [me] || {
                let seconds = me.clip.seconds;
                me.change(|chosen| chosen.add(seconds)).await
            }
        );
        let remove = does!([me] || { me.change(|chosen| chosen.remove(chosen.current)).await });
        let of_video = |block: &dyn Fn() -> Block| if has_video { block() } else { Block::Nothing };
        ui::page(
            say!("Cut “{name}”", name = &clip.file.name),
            vec![
                of_video(&|| self.overview()),
                waves.into(),
                ui::columns(vec![self.end_fields(End::From), self.end_fields(End::To)]),
                if count > 1 { self.parts_table() } else { Block::Nothing },
                self.keeps_field(),
                of_video(&|| self.how_field()),
                of_video(&|| self.truth()),
                chapters_note(&self.files()),
                ui::button(say!("Another part"), another).into(),
                (count > 1).then(|| ui::button(say!("Remove this part"), remove)).into(),
                self.outcome.shown(),
                ui::button(say!("Cut"), does!([me] || { me.cut_all().await }))
                    .main()
                    .off(is_off)
                    .into(),
            ],
        )
    }

    /// Pictures along a video. The part can begin and end at each of them.
    fn overview(self: &Rc<Self>) -> Block {
        let (me, clip, moment) = (Rc::clone(self), Rc::clone(&self.clip), self.moment.get());
        // Not the first picture of all: it mostly is a black one.
        let moments = (0..PICTURES).map(|number| (f64::from(number) + 0.5) * clip.seconds / f64::from(PICTURES));
        let tiles = ui::tiles(moments.collect())
            .picture(|at| clip.file.picture().moment(*at).fit(320.0, 320.0))
            .title(|at| time_text(*at))
            .pick(Pick::One)
            .picked(|at| Some(*at) == moment)
            .on_change(does!(
                [me] | picked: Vec<f64> | {
                    me.moment.set(picked.first().copied());
                    Ok(())
                }
            ))
            .entry(
                say!("Begin here"),
                Some("arrow-right-from-line"),
                |_| true,
                does!([me] | at: f64 | { me.move_to(End::From, at).await }),
            )
            .entry(
                say!("End here"),
                Some("arrow-right-to-line"),
                |_| true,
                does!([me] | at: f64 | { me.move_to(End::To, at).await }),
            );
        let tiles = match clip.ratio() {
            Some(ratio) => tiles.more("ratio", js::num(ratio)),
            None => tiles,
        };
        let here = |label: String, end| {
            let press = does!([me] || { me.move_to(end, me.moment.get().unwrap_or(0.0)).await });
            ui::button(label, press).off(moment.is_none())
        };
        vec![
            tiles.into(),
            here(say!("Begin here"), End::From).into(),
            here(say!("End here"), End::To).into(),
        ]
        .into()
    }

    /// The picture at one end of the part, and the fields that move this end.
    fn end_fields(self: &Rc<Self>, end: End) -> Vec<Block> {
        let (me, clip, at) = (Rc::clone(self), &self.clip, self.chosen.borrow().part().at(end));
        let video = clip.video();
        let step = video.map_or(0.1, |video| {
            1.0 / Some(video.frames_per_second).filter(|rate| *rate > 0.0).unwrap_or(25.0)
        });
        let (id, label, alt, earlier, later) = match end {
            End::From => (
                "from",
                say!("Begins"),
                say!("The first picture"),
                say!("Begin earlier"),
                say!("Begin later"),
            ),
            End::To => (
                "to",
                say!("Ends"),
                say!("The last picture"),
                say!("End earlier"),
                say!("End later"),
            ),
        };
        let picture = video.map(|_| {
            // The last picture of a part is the one before its end.
            let seen = if end == End::From { at } else { (at - step).max(0.0) };
            ui::picture(clip.file.picture().moment(seen).fit(640.0, 640.0), alt)
        });
        let by = |label, step: f64| ui::button(label, does!([me] || { me.move_to(end, at + step).await }));
        vec![
            picture.into(),
            ui::slider(label, at)
                .id(id)
                .max(clip.seconds)
                .step(0.1)
                .more("unit", say!("s"))
                .on_number(does!([me] | second: f64 | { me.move_to(end, second).await }))
                .into(),
            ui::input(say!("Time"), time_text(at))
                .id(format!("{id} time"))
                .on_text(does!([me] | text: String | { me.move_to(end, second_in(&text)?).await }))
                .into(),
            by(earlier, -step).into(),
            by(later, step).into(),
        ]
    }

    fn parts_table(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let Chosen { parts, current, keeps } = self.chosen.borrow().clone();
        // Rows that change lose their tick, unless it is another table.
        let ids = parts
            .iter()
            .map(|Part { from, to }| format!("{{\"from\":{},\"to\":{}}}", js::text(*from), js::text(*to)));
        let id = format!("[{}]", ids.collect::<Vec<_>>().join(","));
        let begins = self.begins.borrow().clone();
        let rows: Vec<(usize, Part)> = parts.into_iter().enumerate().collect();
        let mut table = ui::table(rows)
            .id(id)
            .column(say!("Part"), |(number, _)| number + 1)
            .column(say!("Begins"), |(_, part)| time_text(part.from))
            .column(say!("Ends"), |(_, part)| time_text(part.to))
            .column(say!("Length"), |(_, part)| time_text(part.length()));
        let is_copied = self.clip.video().is_some() && !self.is_anew.get();
        if is_copied && keeps != Keeps::Rest {
            table = table.column(say!("Really begins"), |(number, _)| {
                begins.get(*number).map(|key| time_text(key.at))
            });
        }
        table
            .pick(Pick::One)
            .picked(|(number, _)| *number == current)
            .on_change(does!(
                [me] | picked: Vec<(usize, Part)> | {
                    if let Some((number, _)) = picked.first() {
                        me.chosen.borrow_mut().current = *number;
                    }
                    Ok(())
                }
            ))
            .entry(
                say!("Remove this part"),
                Some("trash"),
                |_| true,
                does!(
                    [me] | row: (usize, Part) | { me.change(|chosen| chosen.remove(row.0)).await }
                ),
            )
            .into()
    }

    fn keeps_field(self: &Rc<Self>) -> Block {
        let (me, keeps) = (Rc::clone(self), self.chosen.borrow().keeps);
        let of = if self.chosen.borrow().parts.len() == 1 {
            vec![
                (Keeps::One, say!("This part")),
                (Keeps::Rest, say!("All but this part")),
            ]
        } else {
            vec![
                (Keeps::One, say!("These parts, in one file")),
                (Keeps::Each, say!("These parts, each in its own file")),
                (Keeps::Rest, say!("All but these parts")),
            ]
        };
        ui::choices(say!("Keep"), &keeps, of)
            .id("keeps")
            .on_change(does!(
                [me] | keeps: Keeps | { me.change(|chosen| chosen.keeps = keeps).await }
            ))
            .into()
    }

    fn how_field(self: &Rc<Self>) -> Block {
        let (me, is_anew) = (Rc::clone(self), self.is_anew.get());
        let mut of = vec![("anew".to_owned(), say!("Exactly"))];
        if finds_keys(&self.clip) {
            of.insert(0, ("copied".to_owned(), say!("Without loss")));
        }
        let hint = if is_anew {
            say!("It is encoded anew")
        } else {
            say!("The picture is copied as it is, which takes a moment")
        };
        let how = ui::choice(say!("How"), if is_anew { "anew" } else { "copied" }, of)
            .id("how")
            .more("hint", hint)
            .on_text(does!(
                [me] | how: String | {
                    me.is_anew.set(how == "anew");
                    Ok(())
                }
            ));
        let note = (!is_anew).then(|| sound_note(&self.clip));
        vec![how.into(), note.into()].into()
    }

    /// What the person has to know of what comes out of a video.
    fn truth(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let (parts, keeps) = (self.kept(), self.chosen.borrow().keeps);
        if self.is_anew.get() {
            let is_lost = parts.len() > 1 && keeps != Keeps::Each && self.clip.has(Kind::Subtitle);
            let note = is_lost.then(|| {
                ui::note_in(
                    say!("The subtitles can't come along when several parts become one file"),
                    "warn",
                )
            });
            return note.into();
        }
        let begins = self.begins.borrow();
        let offs = parts
            .iter()
            .zip(&*begins)
            .map(|(part, key)| (key.at.min(part.to) - part.from).abs());
        let off: f64 = offs.sum();
        if off < 0.05 {
            return Block::Nothing;
        }
        let seconds = format::number(off, 1);
        if keeps == Keeps::Rest {
            return ui::note(say!(
                "Without loss, a video can only begin with certain pictures. {seconds} s more are left out",
                seconds = seconds
            ));
        }
        let note = if parts.len() > 1 {
            say!(
                "Without loss, a video can only begin with certain pictures. {seconds} s more are in it",
                seconds = seconds
            )
        } else {
            say!(
                "Without loss, a video can only begin with certain pictures. This one begins at {time}, {seconds} s earlier",
                seconds = seconds,
                time = time_text(begins.first().map_or(0.0, |key| key.at)),
            )
        };
        let next = does!([me] || { me.move_to_next_key().await });
        vec![
            ui::note(note),
            ui::button(say!("Begin at the next lossless point"), next).into(),
        ]
        .into()
    }

    /// What of the clip is to be in the new files.
    fn kept(&self) -> Vec<Part> {
        self.chosen.borrow().kept(self.clip.seconds)
    }

    /// What is kept, as ffmpeg has to cut it.
    fn pieces(&self) -> Vec<Piece> {
        let begins = self.begins.borrow();
        let pieces = self.kept().into_iter().enumerate().map(|(number, part)| {
            let piece = Piece::of(Rc::clone(&self.clip), part);
            match begins.get(number).filter(|_| !self.is_anew.get()) {
                Some(Key { at, from }) => Piece {
                    at: *at,
                    from: *from,
                    ..piece
                },
                None => piece,
            }
        });
        pieces.filter(|piece| piece.from < piece.to).collect()
    }

    /// The pieces that each new file is made of.
    fn files(&self) -> Vec<Vec<Piece>> {
        let pieces = self.pieces();
        if self.chosen.borrow().keeps == Keeps::Each {
            pieces.into_iter().map(|piece| vec![piece]).collect()
        } else {
            vec![pieces]
        }
    }

    /// Does `act`, and finds what the parts begin with then. Where that can't be found, all is as it was before.
    async fn change(&self, act: impl FnOnce(&mut Chosen)) -> Done {
        let before = self.chosen.borrow().clone();
        act(&mut self.chosen.borrow_mut());
        match self.find_begins().await {
            Ok(begins) => {
                *self.begins.borrow_mut() = begins;
                Ok(())
            }
            Err(fault) => {
                *self.chosen.borrow_mut() = before;
                Err(in_plain_words(fault))
            }
        }
    }

    /// What each part that is kept begins with.
    async fn find_begins(&self) -> Done<Vec<Key>> {
        let (kept, is_rest) = (self.kept(), self.chosen.borrow().keeps == Keeps::Rest);
        let count = kept.len().max(1);
        let begins = run::each(kept, count, |_, Part { from, .. }| async move {
            if self.clip.video().is_none() || from <= 0.0 {
                return Ok(Key { at: from, from });
            }
            // What the person leaves out has to be out as a whole.
            if is_rest {
                Ok(key_from(&self.clip, from).await?.unwrap_or(NEVER))
            } else {
                key_until(&self.clip, from).await
            }
        });
        begins.await.into_iter().collect()
    }

    /// Moves one end of the part that the fields are for.
    async fn move_to(&self, end: End, second: f64) -> Done {
        let seconds = self.clip.seconds;
        let moves = |chosen: &mut Chosen| {
            if let Some(part) = chosen.parts.get_mut(chosen.current) {
                *part = part.moved(end, second, seconds);
            }
        };
        self.change(moves).await
    }

    async fn move_to_next_key(&self) -> Done {
        let from = self.chosen.borrow().part().from;
        match key_from(&self.clip, from).await.map_err(in_plain_words)? {
            Some(key) => self.move_to(End::From, key.at).await,
            None => Err(Fault::said(say!("There is none after that"))),
        }
    }

    async fn cut_all(&self) -> Done {
        // What was filled in last comes with the press itself, and can leave nothing that could be cut.
        if self.pieces().is_empty() {
            return Ok(());
        }
        let (Chosen { parts, keeps, .. }, is_anew) = (self.chosen.borrow().clone(), self.is_anew.get());
        let writes_anew = is_anew && self.clip.video().is_some();
        let jobs = self.files().into_iter().enumerate().map(|(number, pieces)| {
            let (clip, stem) = (Rc::clone(&self.clip), self.clip.file.stem());
            let name = if keeps == Keeps::Each {
                say!("{name} part {number}", name = stem, number = (number + 1).to_string())
            } else {
                say!("{name} cut", name = stem)
            };
            Job {
                of: clip.file.clone(),
                seconds: length_of(pieces.iter().map(Piece::part)),
                work: Box::new(move |tell| {
                    Box::pin(async move {
                        if writes_anew {
                            write_anew(&clip, &pieces, &name, tell).await
                        } else {
                            write_copied(&clip, &pieces, &name, tell).await
                        }
                    })
                }),
            }
        });
        let parts: Vec<Json> = parts.iter().map(|part| json!([part.from, part.to])).collect();
        let about = json!([parts, keeps.to_string(), is_anew]);
        self.outcome.does(jobs.collect(), &self.stay, about).await?;
        self.outcome.close_when_done(&self.stay);
        Ok(())
    }
}

async fn write_copied(clip: &Clip, pieces: &[Piece], name: &str, tell: Tell) -> Done<Item> {
    let kind = clip.file.kind();
    write(&clip.file, name, &kind, copied(pieces, container_of(&kind)), tell).await
}

async fn write_anew(clip: &Rc<Clip>, pieces: &[Piece], name: &str, tell: Tell) -> Done<Item> {
    let kind = type_anew(clip);
    let (to, shape) = (container_of(&kind), shape_of(std::slice::from_ref(clip)));
    let work = |encoder: &str| {
        let command = match pieces {
            [piece] if has_index(clip) => piece_anew(piece, to, encoder),
            _ => pieces_anew(pieces, &shape, to, encoder),
        };
        write(&clip.file, name, &kind, command, Rc::clone(&tell))
    };
    with_encoder(codec_for(shape.video.as_ref(), to), true, work).await
}
