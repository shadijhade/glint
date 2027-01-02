//! "Join…": videos or sounds one after another in one file, without loss when they are made in the same way.

use super::batch::{Failures, Job, Outcome, open_clips, write};
use super::fields::{chapters_note, sound_note};
use crate::clip::{Chapter, Clip, Kind};
use crate::containers::{codec_for, container_of, type_anew};
use crate::encoders::with_encoder;
use crate::ffmpeg::Tell;
use crate::making::anew::{pieces_anew, shape_of};
use crate::making::parts::{Part, length_of};
use crate::making::pieces::{Piece, are_alike, copied};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Leaf, Stands, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many can be encoded anew. All of them are open at once then, and each takes up to 200 MB of memory.
const MOST_ANEW: usize = 30;

/// What the page has.
struct Joining {
    stay: Stay,
    /// In the order in which they come in the new file.
    clips: RefCell<Vec<Rc<Clip>>>,
    failures: Failures,
    /// Whether each file becomes a chapter.
    has_chapters: Cell<bool>,
    outcome: Outcome,
}

/// Joins the files that the person chose.
pub async fn join(stay: Stay) -> Done<Option<View>> {
    let (clips, failures) = open_clips(&stay).await?;
    let videos = clips.iter().filter(|clip| clip.video().is_some()).count();
    if videos > 0 && videos < clips.len() {
        return Err(Fault::said(say!("Choose only videos or only sounds")));
    }
    let page = Rc::new(Joining {
        stay,
        has_chapters: Cell::new(clips.iter().all(|clip| clip.chapters.is_empty())),
        clips: RefCell::new(clips),
        failures,
        outcome: Outcome::default(),
    });
    Ok(ui::view(move || page.view()))
}

impl Joining {
    fn view(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let (clips, pieces) = (self.clips.borrow().clone(), self.pieces());
        let is_too_many = !are_alike(&clips) && clips.len() > MOST_ANEW;
        let too_many = is_too_many.then(|| {
            ui::note_in(
                say!("At most {n} files that differ can be joined at once", n = MOST_ANEW),
                "bad",
            )
        });
        let length = format::duration(length_of(pieces.iter().map(Piece::part)), 0);
        ui::page(
            say!("Join {n} files", n = clips.len()),
            vec![
                self.tiles(&clips),
                ui::text(say!("Together they are {time} long", time = length)),
                how_joined(&clips),
                too_many.into(),
                ui::switch(say!("A chapter for each file"), self.has_chapters.get())
                    .id("hasChapters")
                    .on_switch(does!(
                        [me] | has_chapters: bool | {
                            me.has_chapters.set(has_chapters);
                            Ok(())
                        }
                    ))
                    .into(),
                chapters_note(&[pieces]),
                self.failures.shown(),
                self.outcome.shown(),
                ui::button(say!("Join"), does!([me] || { me.join_all().await }))
                    .main()
                    .off(is_too_many || clips.len() < 2)
                    .into(),
            ],
        )
    }

    /// A picture of each file. The person can put them in another order, and leave them out.
    fn tiles(self: &Rc<Self>, clips: &[Rc<Clip>]) -> Block {
        let (me, count) = (Rc::clone(self), clips.len());
        let order = does!(
            [me] | clips: Vec<Rc<Clip>> | {
                *me.clips.borrow_mut() = clips;
                Ok(())
            }
        );
        let leave_out = does!(
            [me] | clip: Rc<Clip> | {
                me.clips.borrow_mut().retain(|other| !Rc::ptr_eq(other, &clip));
                Ok(())
            }
        );
        let tiles = ui::tiles(clips.to_vec())
            .picture(|clip| {
                let picture = clip.file.picture();
                let picture = match clip.video() {
                    Some(_) => picture.moment((clip.seconds / 2.0).min(1.0)),
                    None => picture,
                };
                picture.fit(320.0, 320.0)
            })
            .title(|clip| clip.file.name.clone())
            .detail(|clip| format::duration(clip.seconds, 0))
            .on_order(order)
            .stands(|clip| Some(Stands::of(&clip.file)))
            .entry(say!("Leave it out"), Some("list-x"), move |_| count > 1, leave_out);
        match clips.first().and_then(|clip| clip.ratio()) {
            Some(ratio) => tiles.more("ratio", js::num(ratio)).into(),
            None => tiles.into(),
        }
    }

    /// All clips as a whole, each with its chapters or as one.
    fn pieces(&self) -> Vec<Piece> {
        let clips = self.clips.borrow();
        let pieces = clips.iter().map(|clip| {
            let whole = Part {
                from: 0.0,
                to: clip.seconds,
            };
            if !self.has_chapters.get() {
                return Piece::of(Rc::clone(clip), whole);
            }
            let chapter = Chapter {
                start: 0.0,
                end: clip.seconds,
                title: Some(clip.file.stem().to_owned()),
            };
            let one = Clip {
                chapters: vec![chapter],
                ..(**clip).clone()
            };
            Piece::of(Rc::new(one), whole)
        });
        pieces.collect()
    }

    async fn join_all(self: &Rc<Self>) -> Done {
        let (pieces, clips) = (self.pieces(), self.clips.borrow().clone());
        let Some(first) = clips.first() else { return Ok(()) };
        let is_copied = are_alike(&clips);
        let job = Job {
            of: first.file.clone(),
            seconds: length_of(pieces.iter().map(Piece::part)),
            work: Box::new(move |tell| {
                Box::pin(async move {
                    if is_copied {
                        join_copied(&clips, &pieces, tell).await
                    } else {
                        join_anew(&clips, &pieces, tell).await
                    }
                })
            }),
        };
        self.outcome.does(vec![job], &self.stay, Json::Null).await?;
        self.outcome.close_when_done(&self.stay);
        Ok(())
    }
}

/// Says what is done with the clips, so that they fit together, and what is lost by that.
fn how_joined(clips: &[Rc<Clip>]) -> Block {
    if are_alike(clips) {
        let note = ui::note(say!("They fit together, so they are copied without loss"));
        let sound = clips.first().map(|clip| sound_note(clip));
        return vec![note, sound.into()].into();
    }
    let Some(video) = shape_of(clips).video else {
        return ui::note(say!("They differ, so they are encoded anew"));
    };
    let size = format!("{} × {}", js::text(video.width), js::text(video.height));
    let note = ui::note(say!(
        "They differ, so they are encoded anew. All become like the first: {size}, {rate} pictures a second",
        size = size,
        rate = format::number(video.frames_per_second, 2),
    ));
    let has_subtitles = clips.iter().any(|clip| clip.has(Kind::Subtitle));
    let lost = has_subtitles.then(|| ui::note_in(say!("The subtitles can't come along then"), "warn"));
    vec![note, lost.into()].into()
}

fn name_of(file: &Item) -> String {
    say!("{name} joined", name = file.stem())
}

async fn join_copied(clips: &[Rc<Clip>], pieces: &[Piece], tell: Tell) -> Done<Item> {
    let Some(first) = clips.first() else {
        return Err(Fault::broken("There is nothing to join"));
    };
    let (file, kind) = (&first.file, first.file.kind());
    write(file, &name_of(file), &kind, copied(pieces, container_of(&kind)), tell).await
}

async fn join_anew(clips: &[Rc<Clip>], pieces: &[Piece], tell: Tell) -> Done<Item> {
    let Some(first) = clips.first() else {
        return Err(Fault::broken("There is nothing to join"));
    };
    let (file, kind) = (&first.file, type_anew(first));
    let (to, shape, name) = (container_of(&kind), shape_of(clips), name_of(file));
    let work = |encoder: &str| {
        let command = pieces_anew(pieces, &shape, to, encoder);
        write(file, &name, &kind, command, Rc::clone(&tell))
    };
    // Sounds need no encoder for a picture, and not every ffmpeg has one.
    match &shape.video {
        Some(video) => with_encoder(codec_for(Some(video), to), true, work).await,
        None => work("").await,
    }
}
