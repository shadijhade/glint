//! Makes sounds as loud as others are, in the two steps of EBU R 128: all of a sound is measured first, and then changed.

use crate::clip::{Clip, Sound};
use crate::containers::{Container, Making, stream_args};
use crate::encoders::Quality;
use crate::ffmpeg::{Command, Options, owned};
use crate::sounds::sound_options;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::programs::program;
use glint_plugin::{js, say};
use serde_json::Value as Json;

/// What ffmpeg says of a sound, in its own words.
struct Measured {
    /// How loud it is, in LUFS.
    loudness: String,
    /// Its highest peak, in dB.
    peak: String,
    /// How far quiet and loud parts are apart, in LU.
    range: String,
    /// Below how much it counts as quiet.
    threshold: String,
}

/// The highest peak, in dB. A codec can make it a little higher.
const PEAK: f64 = -1.5;

/// How far quiet and loud parts may be apart, in LU, and the most that ffmpeg takes.
const USUAL_RANGE: f64 = 11.0;
const MOST_RANGE: f64 = 20.0;

/// Makes all sounds of a clip as loud as `loudness` says, in LUFS.
///
/// # Errors
///
/// When there is only silence in it, or ffmpeg can't read it.
pub async fn leveled(clip: &Clip, to: &Container, loudness: f64) -> Done<Command> {
    let mut filters: Vec<(u64, String)> = Vec::new();
    for sound in clip.sounds() {
        let measured = measure(clip, sound, loudness).await?;
        // Silence can't be made louder.
        if measured.loudness != "-inf" {
            filters.push((sound.of.index, filter_for(&measured, loudness, sound)));
        }
    }
    if filters.is_empty() {
        return Err(Fault::said(say!("There is only silence in it")));
    }
    let making = Making {
        sound: &|sound| {
            let filter = filters.iter().find(|(index, _)| *index == sound.of.index);
            Options::default()
                .with("filter", filter.map_or("anull", |(_, filter)| filter))
                .and(sound_options(to.sound.becomes, sound, Quality::High))
        },
        ..Making::default()
    };
    let mut args = owned(&["-i", &clip.file.path]);
    args.extend(stream_args(clip, to, &making));
    Ok(Command::of(args))
}

async fn measure(clip: &Clip, sound: &Sound, loudness: f64) -> Done<Measured> {
    let filter = format!("loudnorm=I={loudness}:TP={PEAK}:LRA={USUAL_RANGE}:print_format=json");
    let from = format!("0:{}", sound.of.index);
    let args = [
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-i",
        &clip.file.path,
        "-map",
        &from,
        "-af",
        &filter,
        "-f",
        "null",
        "-",
    ];
    let errors = program("ffmpeg", args).run().await?.errors;
    // It says so at the end of all else.
    let said = errors.rfind('{').and_then(|at| errors.get(at..));
    let said = said.and_then(|said| said.get(..=said.rfind('}')?));
    let said: Json = said
        .and_then(|said| serde_json::from_str(said).ok())
        .ok_or_else(|| Fault::broken(format!("ffmpeg doesn't say how loud {} is", clip.file.name)))?;
    let text = |key: &str| said.get(key).and_then(Json::as_str).unwrap_or_default().to_owned();
    Ok(Measured {
        loudness: text("input_i"),
        peak: text("input_tp"),
        range: text("input_lra"),
        threshold: text("input_thresh"),
    })
}

/// The filter that changes a sound by one amount from its beginning to its end, unless its peaks are too high for that.
fn filter_for(measured: &Measured, loudness: f64, sound: &Sound) -> String {
    let Measured {
        loudness: was,
        peak,
        range,
        threshold,
    } = measured;
    let most = js::text(js::smaller(MOST_RANGE, js::larger(USUAL_RANGE, js::number(range))));
    let before = format!("measured_I={was}:measured_TP={peak}:measured_LRA={range}:measured_thresh={threshold}");
    // The first filter gives four times as many samples as there were.
    let rate = js::text(sound.samples_per_second);
    format!("loudnorm=I={loudness}:TP={PEAK}:LRA={most}:{before}:linear=true,aresample={rate}")
}
