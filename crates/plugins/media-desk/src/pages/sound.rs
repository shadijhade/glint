//! "Sound…": takes the sound out of a video or away from it, puts another one in, makes it as loud as others, or moves it.

use super::batch::{Failures, Job, Outcome, open_clips, write};
use crate::clip::{Clip, Sound, tag};
use crate::containers::{container_of, type_anew};
use crate::ffmpeg::Command;
use crate::making::loudness::leveled;
use crate::making::sound::{Dubbing, dubbed, shifted, silenced, taken_out, type_for};
use crate::names::{codec_name, language_name, layout_name};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::{is_control, is_space};
use glint_plugin::page::{Block, Cell as Value, Leaf, Pick, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::talk::Going;
use glint_plugin::{does, js, say, store};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

/// What can be done with a sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deed {
    Take,
    Remove,
    Add,
    Level,
    Shift,
}

impl Deed {
    const ALL: [Self; 5] = [Self::Take, Self::Remove, Self::Add, Self::Level, Self::Shift];

    const fn name(self) -> &'static str {
        match self {
            Self::Take => "take",
            Self::Remove => "remove",
            Self::Add => "add",
            Self::Level => "level",
            Self::Shift => "shift",
        }
    }

    /// What it is called.
    fn label(self) -> String {
        match self {
            Self::Take => say!("Take it out, into a file of its own"),
            Self::Remove => say!("Take it away from the video"),
            Self::Add => say!("Put another one in"),
            Self::Level => say!("Make it as loud as others"),
            Self::Shift => say!("Let it begin later or earlier"),
        }
    }

    /// What the main button says then.
    fn button(self) -> String {
        match self {
            Self::Take => say!("Take out"),
            Self::Remove => say!("Take away"),
            Self::Add => say!("Put in"),
            Self::Level => say!("Make as loud"),
            Self::Shift => say!("Move"),
        }
    }
}

impl fmt::Display for Deed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What is kept for the next time.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Settings {
    /// Whether a sound that is taken out becomes an MP3.
    is_mp3: bool,
    /// Whether a video's own sound can still be heard when another one is put in.
    is_mixed: bool,
    /// How loud the other one is, in percent.
    volume: f64,
    /// Whether it begins again when it ends before the video does.
    is_repeated: bool,
    /// How loud all is to be, in LUFS.
    loudness: f64,
}

const KEY: &str = "sound";

impl Settings {
    async fn kept() -> Done<Self> {
        let kept = store::get(KEY).await?;
        let flag = |key: &str, usual| kept.get(key).and_then(Json::as_bool).unwrap_or(usual);
        let number = |key: &str, usual| kept.get(key).and_then(Json::as_f64).unwrap_or(usual);
        Ok(Self {
            is_mp3: flag("isMp3", false),
            is_mixed: flag("isMixed", false),
            volume: number("volume", 100.0),
            is_repeated: flag("isRepeated", true),
            loudness: number("loudness", -14.0),
        })
    }

    fn written(&self) -> Json {
        json!({
            "isMp3": self.is_mp3,
            "isMixed": self.is_mixed,
            "volume": js::num(self.volume),
            "isRepeated": self.is_repeated,
            "loudness": js::num(self.loudness),
        })
    }
}

/// One of the sounds that are in a video.
#[derive(Clone)]
struct Track {
    /// Its number among those of all videos.
    number: usize,
    clip: Rc<Clip>,
    /// Its number among those of this one.
    at: usize,
    sound: Sound,
}

/// What the page has.
struct Sounding {
    stay: Stay,
    videos: Vec<Rc<Clip>>,
    /// The files with nothing but a sound.
    songs: Vec<Rc<Clip>>,
    failures: Failures,
    deed: Cell<Deed>,
    settings: Cell<Settings>,
    /// All sounds of the videos, and the numbers of those that are to be taken out.
    tracks: Vec<Track>,
    ticked: RefCell<Vec<usize>>,
    /// The number of the song that is put into the videos.
    song: Cell<usize>,
    /// By how many seconds the sound is to begin later.
    later: Cell<f64>,
    outcome: Outcome,
}

/// Does something with the sound of the files that the person chose.
pub async fn sound(stay: Stay) -> Done<Option<View>> {
    let (clips, failures) = open_clips(&stay).await?;
    let (videos, songs): (Vec<_>, Vec<_>) = clips.into_iter().partition(|clip| clip.video().is_some());
    let sounds = videos
        .iter()
        .flat_map(|clip| clip.sounds().enumerate().map(move |sound| (clip, sound)));
    let tracks = sounds.enumerate().map(|(number, (clip, (at, sound)))| Track {
        number,
        clip: Rc::clone(clip),
        at,
        sound: sound.clone(),
    });
    let tracks: Vec<Track> = tracks.collect();
    let page = Rc::new(Sounding {
        stay,
        deed: Cell::new(if videos.is_empty() {
            Deed::Level
        } else if songs.is_empty() {
            Deed::Take
        } else {
            Deed::Add
        }),
        settings: Cell::new(Settings::kept().await?),
        ticked: RefCell::new((0..tracks.len()).collect()),
        tracks,
        videos,
        songs,
        failures,
        song: Cell::new(0),
        later: Cell::new(0.0),
        outcome: Outcome::default(),
    });
    Ok(ui::view(move || page.view()))
}

impl Sounding {
    /// Changes the settings.
    #[expect(clippy::unnecessary_wraps, reason = "it is all that the change of a field comes to")]
    fn set(&self, change: impl FnOnce(&mut Settings)) -> Done {
        let mut settings = self.settings.get();
        change(&mut settings);
        self.settings.set(settings);
        Ok(())
    }

    fn view(self: &Rc<Self>) -> Leaf {
        let me = Rc::clone(self);
        let clips: Vec<&Rc<Clip>> = self.videos.iter().chain(&self.songs).collect();
        let title = match &*clips {
            [clip] => say!("The sound of “{name}”", name = &clip.file.name),
            clips => say!("The sound of {n} files", n = clips.len()),
        };
        if self.tracks.is_empty() && self.songs.is_empty() {
            let none = say!(
                "There is no sound in them. To put one in, choose them together with a file of sound, and then this command",
                n = self.videos.len()
            );
            return ui::page(title, vec![ui::note(none), self.failures.shown()]);
        }
        let deed = self.deed.get();
        let choice = (!self.videos.is_empty()).then(|| {
            ui::choices(say!("Do this"), &deed, Deed::ALL.map(|deed| (deed, deed.label())))
                .id("deed")
                .on_change(does!(
                    [me] | deed: Deed | {
                        me.deed.set(deed);
                        Ok(())
                    }
                ))
        });
        ui::page(
            title,
            vec![
                choice.into(),
                self.fields(),
                self.failures.shown(),
                self.outcome.shown(),
                ui::button(deed.button(), does!([me] || { me.work().await }))
                    .main()
                    .off(self.jobs().is_empty())
                    .into(),
            ],
        )
    }

    fn fields(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        match self.deed.get() {
            Deed::Take => self.take_fields(),
            Deed::Remove => ui::note(say!("All else is copied as it is")),
            Deed::Add => self.add_fields(),
            Deed::Level => self.loudness_field(),
            Deed::Shift => ui::number(say!("Later by"), Some(self.later.get()))
                .id("later")
                .min(-60.0)
                .max(60.0)
                .more("unit", say!("s"))
                .more("hint", say!("With a number below 0, it begins earlier"))
                .on_amount(does!(
                    [me] | later: Option<f64> | {
                        me.later.set(later.unwrap_or(0.0));
                        Ok(())
                    }
                ))
                .into(),
        }
    }

    fn take_fields(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let is_mp3 = self.settings.get().is_mp3;
        let of = vec![
            ("copy".to_owned(), say!("As it is, without loss")),
            ("mp3".to_owned(), say!("MP3")),
        ];
        let kind = ui::choice(say!("Kind of file"), if is_mp3 { "mp3" } else { "copy" }, of)
            .id("kind")
            .on_text(does!([me] | kind: String | { me.set(|settings| settings.is_mp3 = kind == "mp3") }));
        let ticked = self.ticked.borrow().clone();
        let table = ui::table(self.tracks.clone())
            .column_if_any(say!("File"), |track| Value::from(&track.clip.file))
            .column_if_any(say!("Kind"), |track| codec_name(&track.sound.of.codec))
            .column_if_any(say!("Speakers"), |track| layout_name(&track.sound))
            .column_if_any(say!("Language"), |track| {
                language_name(tag(&track.sound.of.tags, "language"))
            })
            .column_if_any(say!("Name"), |track| {
                tag(&track.sound.of.tags, "title").map(str::to_owned)
            })
            .pick(Pick::Many)
            .picked(|track| ticked.contains(&track.number))
            .on_change(does!(
                [me] | picked: Vec<Track> | {
                    *me.ticked.borrow_mut() = picked.iter().map(|track| track.number).collect();
                    Ok(())
                }
            ));
        vec![kind.into(), table.into()].into()
    }

    fn add_fields(self: &Rc<Self>) -> Block {
        if self.songs.is_empty() {
            return ui::note(say!(
                "Choose the video and the other sound together, and then this command"
            ));
        }
        let me = Rc::clone(self);
        let Settings {
            is_mixed,
            volume,
            is_repeated,
            ..
        } = self.settings.get();
        let songs = self.songs.iter().enumerate();
        let which = (self.songs.len() > 1).then(|| {
            let of = songs.map(|(number, clip)| (number, clip.file.name.clone()));
            ui::choices(say!("Sound"), &self.song.get(), of)
                .id("song")
                .on_change(does!(
                    [me] | number: usize | {
                        me.song.set(number);
                        Ok(())
                    }
                ))
        });
        let of = vec![
            ("gone".to_owned(), say!("Is replaced")),
            ("mixed".to_owned(), say!("Can still be heard")),
        ];
        vec![
            which.into(),
            ui::choice(say!("Its own sound"), if is_mixed { "mixed" } else { "gone" }, of)
                .id("own")
                .on_text(does!(
                    [me] | own: String | { me.set(|settings| settings.is_mixed = own == "mixed") }
                ))
                .into(),
            ui::slider(say!("How loud the other one is"), volume)
                .id("volume")
                .max(200.0)
                .step(5.0)
                .more("unit", "%")
                .on_number(does!([me] | volume: f64 | { me.set(|settings| settings.volume = volume) }))
                .into(),
            ui::switch(say!("Again from its beginning until the video ends"), is_repeated)
                .id("isRepeated")
                .on_switch(does!(
                    [me] | is_repeated: bool | { me.set(|settings| settings.is_repeated = is_repeated) }
                ))
                .into(),
        ]
        .into()
    }

    fn loudness_field(self: &Rc<Self>) -> Block {
        let me = Rc::clone(self);
        let of = [
            (-14.0, say!("Music on the internet, {number} LUFS", number = -14)),
            (-16.0, say!("Podcasts, {number} LUFS", number = -16)),
            (-23.0, say!("Television, {number} LUFS", number = -23)),
        ];
        ui::choices(say!("As loud as"), &self.settings.get().loudness, of)
            .id("loudness")
            .on_change(does!(
                [me] | loudness: f64 | { me.set(|settings| settings.loudness = loudness) }
            ))
            .more(
                "hint",
                say!("All of it is made louder or quieter by the same. It is encoded anew, and the picture isn't"),
            )
            .into()
    }

    async fn work(self: &Rc<Self>) -> Done {
        let settings = self.settings.get();
        store::set(KEY, &settings.written()).await?;
        let song = self.songs.get(self.song.get()).map(|song| song.file.path.clone());
        let which = self.ticked.borrow().clone();
        let about = json!([
            self.deed.get().name(),
            settings.written(),
            which,
            song,
            self.later.get()
        ]);
        self.outcome.does(self.jobs(), &self.stay, about).await?;
        self.outcome.close_when_done(&self.stay);
        Ok(())
    }

    /// What the main button does. It is nothing as long as something is missing for that.
    fn jobs(&self) -> Vec<Job> {
        let heard = self.videos.iter().filter(|clip| clip.sounds().next().is_some());
        let settings = self.settings.get();
        match self.deed.get() {
            Deed::Take => {
                let ticked = self.ticked.borrow();
                let tracks = ticked.iter().filter_map(|number| self.tracks.get(*number));
                tracks.map(|track| taking_out(track, settings.is_mp3)).collect()
            }
            Deed::Remove => {
                let job = |clip: &Rc<Clip>| {
                    let length = clip.video().and_then(|video| video.of.seconds);
                    Job {
                        seconds: length.unwrap_or(clip.seconds),
                        ..copying(clip, say!("{name} silent", name = clip.file.stem()), |clip| {
                            Some(silenced(clip))
                        })
                    }
                };
                heard.map(job).collect()
            }
            Deed::Add => {
                let Some(song) = self.songs.get(self.song.get()) else {
                    return Vec::new();
                };
                let dubbing = Dubbing {
                    is_mixed: settings.is_mixed,
                    volume: settings.volume / 100.0,
                    is_repeated: settings.is_repeated,
                };
                let job = |clip: &Rc<Clip>| {
                    let song = Rc::clone(song);
                    let name = say!("{name} new sound", name = clip.file.stem());
                    copying(clip, name, move |clip| dubbed(clip, &song, dubbing))
                };
                self.videos.iter().map(job).collect()
            }
            Deed::Level => {
                let all = heard.chain(&self.songs);
                all.map(|clip| leveling(clip, settings.loudness)).collect()
            }
            Deed::Shift => {
                let later = self.later.get();
                let job = |clip: &Rc<Clip>| {
                    let name = say!("{name} moved sound", name = clip.file.stem());
                    copying(clip, name, move |clip| Some(shifted(clip, later)))
                };
                // There is nothing to do when it begins as before.
                let is_moved = later != 0.0;
                heard.filter(|_| is_moved).map(job).collect()
            }
        }
    }
}

/// Makes a file called `name` and of type `kind` of a `clip`, with the command that `command_of` comes to.
fn making<F>(clip: &Rc<Clip>, name: String, kind: String, command_of: F) -> Job
where
    F: FnOnce(Rc<Clip>) -> Going<Done<Command>> + 'static,
{
    let own = Rc::clone(clip);
    Job {
        of: clip.file.clone(),
        seconds: clip.seconds,
        work: Box::new(move |tell| {
            Box::pin(async move {
                let command = command_of(Rc::clone(&own)).await?;
                write(&own.file, &name, &kind, command, tell).await
            })
        }),
    }
}

/// Makes another file of the type that a `clip` has.
fn copying(clip: &Rc<Clip>, name: String, command_of: impl FnOnce(&Clip) -> Option<Command> + 'static) -> Job {
    making(clip, name, clip.file.kind(), |clip| {
        Box::pin(async move { command_of(&clip).ok_or_else(|| Fault::broken("There is no sound to put in")) })
    })
}

fn taking_out(track: &Track, is_mp3: bool) -> Job {
    let sound = track.sound.clone();
    let kind = if is_mp3 { "mp3" } else { type_for(&sound) };
    let length = sound.of.seconds.unwrap_or(track.clip.seconds);
    let take = making(&track.clip, name_of(track), kind.to_owned(), move |clip| {
        Box::pin(async move { Ok(taken_out(&clip, &sound, kind)) })
    });
    Job {
        seconds: length,
        ..take
    }
}

fn leveling(clip: &Rc<Clip>, loudness: f64) -> Job {
    let kind = if clip.video().is_some() {
        clip.file.kind()
    } else {
        type_anew(clip)
    };
    let name = say!("{name} level", name = clip.file.stem());
    let to = container_of(&kind);
    making(clip, name, kind, move |clip| {
        Box::pin(async move { leveled(&clip, to, loudness).await })
    })
}

/// A sound's file is called as the video. If there are several, the language or the number tells them apart. In place of
/// a language, any text can stand in a file.
fn name_of(track: &Track) -> String {
    /// How much of such a text is taken.
    const MOST: usize = 40;
    let stem = track.clip.file.stem();
    if track.clip.sounds().count() == 1 {
        return stem.to_owned();
    }
    let told = language_name(tag(&track.sound.of.tags, "language")).unwrap_or_default();
    // No file can have these in its name. A blank takes the place of each row of them.
    let is_wrong = |letter: char| is_space(letter) || is_control(letter) || "\\/:*?\"<>|".contains(letter);
    let words: Vec<&str> = told.split(is_wrong).filter(|word| !word.is_empty()).collect();
    let language: String = words.join(" ").chars().take(MOST).collect();
    match language.trim_end() {
        "" => format!("{stem} {}", track.at + 1),
        language => format!("{stem} {language}"),
    }
}
