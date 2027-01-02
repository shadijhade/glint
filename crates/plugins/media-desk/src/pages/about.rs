//! "What is in it…": all that is in videos and sounds, in plain names, and copies without what tells about their maker.

use super::batch::{Failures, Job, Outcome, open_clips, write};
use super::times::time_text;
use crate::clip::{Basics, Clip, Sound, Stream, Video, tag};
use crate::making::untagged::untagged;
use crate::names::{codec_name, kind_name, language_name, layout_name, tale_name};
use crate::tags::{Tale, is_of_camera, tags_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// What the page has.
struct About {
    stay: Stay,
    clips: Vec<Rc<Clip>>,
    failures: Failures,
    /// The one that all is shown of. There is none as long as the person sees all files.
    clip: RefCell<Option<Rc<Clip>>>,
    outcome: Outcome,
}

/// Shows what is in the files that the person chose.
pub async fn about(stay: Stay) -> Done<Option<View>> {
    let (clips, failures) = open_clips(&stay).await?;
    let alone = clips.first().filter(|_| clips.len() == 1 && failures.is_empty());
    let page = Rc::new(About {
        clip: RefCell::new(alone.cloned()),
        stay,
        clips,
        failures,
        outcome: Outcome::default(),
    });
    Ok(ui::view(move || {
        let clip = page.clip.borrow().clone();
        match clip {
            Some(clip) => page.of_clip(&clip),
            None => page.of_all(),
        }
    }))
}

fn size_of(video: &Video) -> String {
    format!("{} × {}", js::text(video.width), js::text(video.height))
}

/// How many bits something has in a second.
fn rate_text(bits_per_second: f64) -> String {
    let number = format::number(js::round(bits_per_second / 1_000.0), 0);
    say!("{number} kbit/s", number = number)
}

impl About {
    fn of_all(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let table = ui::table(self.clips.clone())
            .column_if_any(say!("File"), |clip| Value::from(&clip.file))
            .column_if_any(say!("Length"), |clip| Value::duration(clip.seconds))
            .column_if_any(say!("Size"), |clip| Value::size(clip.file.size))
            .column_if_any(say!("Picture"), |clip| clip.video().map(size_of))
            .column_if_any(say!("Kind of picture"), |clip| {
                clip.video().map(|video| codec_name(&video.of.codec))
            })
            .column_if_any(say!("Sound"), |clip| {
                clip.sounds().next().map(|sound| codec_name(&sound.of.codec))
            })
            .column_if_any(say!("Tells about"), |clip| tales_chip(clip))
            .on_open(does!(
                [me] | clip: Rc<Clip> | {
                    *me.clip.borrow_mut() = Some(clip);
                    Ok(())
                }
            ));
        ui::page(
            say!("What is in {n} files", n = self.clips.len()),
            vec![
                table.into(),
                ui::text(say!("Open a file to see all that is in it")),
                self.failures.shown(),
                self.outcome.shown(),
                self.save_button(self.clips.clone()),
            ],
        )
    }

    fn of_clip(self: &Rc<Self>, clip: &Rc<Clip>) -> Leaf {
        let (me, file) = (Rc::clone(self), &clip.file);
        let rate = (clip.seconds > 0.0).then(|| rate_text(file.size * 8.0 / clip.seconds));
        let chapters = (!clip.chapters.is_empty()).then(|| {
            ui::table(clip.chapters.clone())
                .column_if_any(say!("Chapter"), |chapter| chapter.title.clone())
                .column_if_any(say!("Begins"), |chapter| time_text(chapter.start))
                .column_if_any(say!("Ends"), |chapter| time_text(chapter.end))
        });
        let back = does!(
            [me] || {
                me.clip.take();
                Ok(())
            }
        );
        let all = (self.clips.len() > 1).then(|| ui::button(say!("All files"), back).icon("arrow-left"));
        ui::page(
            &file.name,
            vec![
                ui::facts(vec![
                    (say!("Length"), time_text(clip.seconds).into()),
                    (say!("Size"), Value::size(file.size)),
                    (say!("Rate"), rate.into()),
                ]),
                streams_table(clip),
                chapters.into(),
                tags_part(clip),
                self.outcome.shown(),
                all.into(),
                self.save_button(vec![Rc::clone(clip)]),
            ],
        )
    }

    /// Saves copies of `clips`. Nothing can be taken out of those that have no tags.
    fn save_button(self: &Rc<Self>, clips: Vec<Rc<Clip>>) -> Block {
        let me = Rc::clone(self);
        let mut told = clips;
        told.retain(|clip| !tags_of(clip).is_empty() || clip.streams.iter().any(is_of_camera));
        let made = self.outcome.made();
        let is_made = |file: &Item| made.iter().any(|made| made.of.path == file.path);
        let left = told.iter().filter(|clip| !is_made(&clip.file)).count();
        let is_off = told.is_empty();
        let save = does!(
            [me, told] || {
                let jobs = told.iter().map(untagged_copy).collect();
                me.outcome.does(jobs, &me.stay, Json::Null).await?;
                me.outcome.close_when_done(&me.stay);
                Ok(())
            }
        );
        ui::button(say!("Save {n} copies without tags", n = left.max(1)), save)
            .main()
            .off(is_off)
            .into()
    }
}

fn untagged_copy(clip: &Rc<Clip>) -> Job {
    let own = Rc::clone(clip);
    Job {
        of: clip.file.clone(),
        seconds: clip.seconds,
        work: Box::new(move |tell| {
            Box::pin(async move {
                let name = say!("{name} without tags", name = own.file.stem());
                write(&own.file, &name, &own.file.kind(), untagged(&own), tell).await
            })
        }),
    }
}

/// What the tags of a clip tell about, in a few words. Where somebody was is more than the others.
fn tales_chip(clip: &Clip) -> Value {
    let mut told: BTreeSet<Tale> = tags_of(clip).into_iter().filter_map(|tag| tag.tells).collect();
    if clip.streams.iter().any(is_of_camera) {
        told.insert(Tale::Place);
    }
    if told.is_empty() {
        return Value::default();
    }
    let tone = if told.contains(&Tale::Place) { "warn" } else { "info" };
    Value::chip(format::facts(told.into_iter().map(tale_name))).tone(tone)
}

fn streams_table(clip: &Clip) -> Block {
    let name = |of: &Basics| {
        let name = tag(&of.tags, "title").or_else(|| tag(&of.tags, "filename"));
        name.map(str::to_owned)
    };
    ui::table(clip.streams.clone())
        .column_if_any(say!("What"), |stream| kind_name(stream.kind()))
        .column_if_any(say!("Kind"), |stream| codec_name(&stream.of().codec))
        .column_if_any(say!("Details"), details_of)
        .column_if_any(say!("Language"), |stream| {
            language_name(tag(&stream.of().tags, "language"))
        })
        .column_if_any(say!("Name"), |stream| name(stream.of()))
        .column_if_any(say!("Rate"), |stream| stream.of().bits_per_second.map(rate_text))
        .into()
}

fn details_of(stream: &Stream) -> Option<String> {
    let bits_text = |bits: f64| say!("{bits} bits", bits = bits);
    match stream {
        Stream::Video(video) => {
            let rate = video.frames_per_second;
            let facts = [
                Some(size_of(video)),
                (rate > 0.0).then(|| say!("{rate} pictures a second", rate = format::number(rate, 2))),
                (video.bits > 8).then(|| bits_text(video.bits.into())),
                video.hdr.map(|hdr| hdr.name().to_owned()),
                video.is_interlaced.then(|| say!("Interlaced")),
            ];
            Some(format::facts(facts.into_iter().flatten()))
        }
        Stream::Sound(sound) => {
            let Sound {
                bits,
                samples_per_second,
                ..
            } = sound;
            let rate = format::number(samples_per_second / 1_000.0, 1);
            let facts = [
                Some(layout_name(sound)),
                Some(say!("{rate} kHz", rate = rate)),
                (*bits > 16.0).then(|| bits_text(*bits)),
            ];
            Some(format::facts(facts.into_iter().flatten()))
        }
        Stream::Other(..) => None,
    }
}

/// The tags of a clip, and what the person should know of them before they give the file to others.
fn tags_part(clip: &Clip) -> Block {
    let tags = tags_of(clip);
    let warning = if tags.iter().any(|tag| tag.tells == Some(Tale::Place)) {
        Some(say!("It says where it was recorded"))
    } else if clip.streams.iter().any(is_of_camera) {
        Some(say!(
            "Its camera wrote more into it. That can say where it was recorded"
        ))
    } else {
        None
    };
    let table = (!tags.is_empty()).then(|| {
        ui::table(tags)
            .column(say!("Tag"), |tag| tag.name.clone())
            .column(say!("Value"), |tag| Value::from(&tag.value))
            .column(say!("Tells about"), |tag| tag.tells.map(tale_name))
    });
    let note = warning.map(|warning| ui::note_in(warning, "warn"));
    vec![table.into(), note.into()].into()
}
