//! Ways to encode a picture: with the graphics card when it can do that, and else without it.

use crate::ffmpeg::{Options, version_of_ffmpeg};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::programs::program;
use glint_plugin::{js, run, say, store};
use serde_json::{Map, Value as Json, json};
use std::fmt;

/// What a picture can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    /// Plays everywhere.
    H264,
    /// H.265, which is smaller.
    Hevc,
    /// The smallest.
    Av1,
    /// As in a `WebM`.
    Vp9,
}

impl Codec {
    /// All that there are.
    pub const ALL: [Self; 4] = [Self::H264, Self::Hevc, Self::Av1, Self::Vp9];

    /// The name by which ffmpeg, the settings and the page know it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Av1 => "av1",
            Self::Vp9 => "vp9",
        }
    }

    /// The one with this `name`.
    #[must_use]
    pub fn by(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|codec| codec.name() == name)
    }

    /// Its encoders, those of graphics cards first. The last one does without.
    const fn encoders(self) -> &'static [&'static str] {
        match self {
            Self::H264 => &["h264_nvenc", "h264_qsv", "h264_amf", "libx264"],
            Self::Hevc => &["hevc_nvenc", "hevc_qsv", "hevc_amf", "libx265"],
            Self::Av1 => &["av1_nvenc", "av1_qsv", "av1_amf", "libsvtav1"],
            Self::Vp9 => &["libvpx-vp9"],
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How good something looks and sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// Nobody tells it from what it was made of.
    High,
    /// As good as most need it.
    Good,
    /// As small as one can bear.
    Small,
}

impl Quality {
    /// The one of three that is for this quality.
    pub fn of<T>(self, high: T, good: T, small: T) -> T {
        match self {
            Self::High => high,
            Self::Good => good,
            Self::Small => small,
        }
    }

    /// The name by which the settings and the page know it.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.of("high", "good", "small")
    }

    /// The one with this `name`.
    #[must_use]
    pub fn by(name: &str) -> Option<Self> {
        [Self::High, Self::Good, Self::Small]
            .into_iter()
            .find(|quality| quality.name() == name)
    }
}

impl fmt::Display for Quality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What a picture becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Aim {
    /// One of a quality.
    Quality(Quality),
    /// One with so many bits for each second.
    Bits(f64),
}

/// What encoders have in common that are libraries, or that are of one maker's cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Library,
    /// The library for AV1.
    Svt,
    Nvidia,
    Intel,
    Amd,
}

impl Family {
    fn of(encoder: &str) -> Self {
        match encoder.rsplit_once('_') {
            Some((_, "nvenc")) => Self::Nvidia,
            Some((_, "qsv")) => Self::Intel,
            Some((_, "amf")) => Self::Amd,
            _ if encoder == "libsvtav1" => Self::Svt,
            _ => Self::Library,
        }
    }

    const fn is_card(self) -> bool {
        matches!(self, Self::Nvidia | Self::Intel | Self::Amd)
    }

    /// As good as this `level` says.
    fn level(self, level: u32) -> Options {
        let options = Options::default();
        match self {
            Self::Library | Self::Svt => options.with("crf", level),
            Self::Nvidia => options
                .with("rc", "vbr")
                .with("cq", level)
                .with("b", 0)
                .with("preset", "p5"),
            Self::Intel => options.with("global_quality", level),
            Self::Amd => options.with("rc", "cqp").with("qp_i", level).with("qp_p", level),
        }
    }

    /// On average so many bits for each second, and nowhere many more.
    fn rate(self, bits: f64) -> Options {
        let options = Options::default();
        let average = |options: Options| options.with("b", js::text(bits));
        let with_most = |options: Options| {
            average(options)
                .with("maxrate", js::text(2.0 * bits))
                .with("bufsize", js::text(4.0 * bits))
        };
        match self {
            // It refuses to be told both of an average and of the most.
            Self::Svt => average(options),
            Self::Library | Self::Intel => with_most(options),
            Self::Nvidia => with_most(options.with("rc", "vbr")).with("preset", "p5"),
            Self::Amd => with_most(options.with("rc", "vbr_peak")),
        }
    }

    /// The name for pixels with 8 bits for each color, or with 10 if it `is_deep`.
    const fn pixels(self, is_deep: bool) -> &'static str {
        match (self, is_deep) {
            (Self::Library | Self::Svt, true) => "yuv420p10le",
            (_, true) => "p010le",
            (Self::Intel | Self::Amd, false) => "nv12",
            (_, false) => "yuv420p",
        }
    }
}

/// The number with which an encoder gives a `quality`, as VMAF measures it.
fn level_of(encoder: &str, quality: Quality) -> u32 {
    match encoder {
        "libsvtav1" => quality.of(21, 28, 42),
        "libvpx-vp9" => quality.of(22, 28, 40),
        "h264_nvenc" => quality.of(23, 28, 33),
        "hevc_nvenc" => quality.of(23, 29, 34),
        "av1_nvenc" => quality.of(28, 35, 43),
        "h264_qsv" | "hevc_qsv" | "av1_qsv" => quality.of(19, 22, 27),
        "h264_amf" | "hevc_amf" => quality.of(20, 24, 29),
        // These go to 255.
        "av1_amf" => quality.of(85, 112, 165),
        // libx264 and libx265.
        _ => quality.of(19, 23, 28),
    }
}

/// What makes a picture with an `encoder` as the `aim` says. It `is_deep` when its colors have more than 8 bits.
#[must_use]
pub fn encoding_options(encoder: &str, aim: Aim, is_deep: bool) -> Options {
    let family = Family::of(encoder);
    // What some libraries need besides, for a good speed.
    let speed = match encoder {
        "libsvtav1" => Options::default().with("preset", 8),
        "libvpx-vp9" => Options::default()
            .with("deadline", "good")
            .with("cpu-used", 4)
            .with("row-mt", 1),
        _ => Options::default(),
    };
    let how = match aim {
        Aim::Quality(quality) => family.level(level_of(encoder, quality)),
        Aim::Bits(bits) => family.rate(js::round(bits)),
    };
    Options::default()
        .with("c", encoder)
        .and(speed)
        .and(how)
        .with("pix_fmt", family.pixels(is_deep))
}

/// Whether a graphics card does it.
#[must_use]
pub fn is_of_card(encoder: &str) -> bool {
    Family::of(encoder).is_card()
}

/// What is kept of the encoders that were tried: those that work, by their codecs, with the ffmpeg of one version.
const TRIED: &str = "encoders";

/// The encoders of a `codec` that work on this PC. They are tried once, and what came of that is kept.
///
/// # Errors
///
/// When there is no ffmpeg.
pub async fn encoders_for(codec: Codec) -> Done<Vec<&'static str>> {
    let version = version_of_ffmpeg().await?;
    let kept = store::get(TRIED).await?;
    let is_same = kept.get("version").and_then(Json::as_str) == Some(&version);
    let working = kept.get("working").and_then(Json::as_object).filter(|_| is_same);
    let mut working: Map<String, Json> = working.cloned().unwrap_or_default();
    let all = codec.encoders();
    if let Some(known) = working.get(codec.name()).and_then(Json::as_array) {
        let is_known = |encoder: &&str| known.iter().any(|known| known.as_str() == Some(encoder));
        return Ok(all.iter().copied().filter(is_known).collect());
    }
    let works = run::each(all.to_vec(), all.len(), |_, encoder| is_working(encoder)).await;
    let mut found = Vec::new();
    for (encoder, works) in all.iter().zip(works) {
        if works? {
            found.push(*encoder);
        }
    }
    working.insert(codec.name().to_owned(), json!(found));
    store::set(TRIED, &json!({ "version": version, "working": working })).await?;
    Ok(found)
}

/// Tries an encoder with a few black pictures. ffmpeg lists those of all cards, whether there is one or not.
async fn is_working(encoder: &'static str) -> Done<bool> {
    let args = [
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x240:r=30:d=0.3",
        "-pix_fmt",
        Family::of(encoder).pixels(false),
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ];
    match program("ffmpeg", args).run().await {
        Ok(_) => Ok(true),
        Err(Fault::Exited(_)) => Ok(false),
        Err(fault) => Err(fault),
    }
}

/// Has `work` done with an encoder of the `codec`: the card's if that `may_use_card`, and the next one when it fails.
///
/// # Errors
///
/// When this ffmpeg has none for it, or the last one fails too.
pub async fn with_encoder<Made, F>(codec: Codec, may_use_card: bool, work: impl Fn(&'static str) -> F) -> Done<Made>
where
    F: Future<Output = Done<Made>>,
{
    let mut usable = encoders_for(codec).await?;
    usable.retain(|encoder| may_use_card || !is_of_card(encoder));
    let Some(last) = usable.pop() else {
        return Err(Fault::said(say!(
            "This ffmpeg can't write that. The one in Glint's Settings, Tools, can"
        )));
    };
    for encoder in usable {
        match work(encoder).await {
            // A card has its limits, such as how large a picture can be.
            Err(Fault::Exited(_)) => {}
            end => return end,
        }
    }
    work(last).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encoder_is_told_of_a_quality_and_of_a_rate_in_its_own_words() {
        let told = |encoder, aim, is_deep| {
            encoding_options(encoder, aim, is_deep)
                .args("v:0")
                .join(" ")
                .replace(":v:0", "")
        };
        let good = Aim::Quality(Quality::Good);
        for (encoder, quality, rate) in [
            (
                "libx264",
                "-crf 23 -pix_fmt yuv420p",
                "-b 1000 -maxrate 2000 -bufsize 4000 -pix_fmt yuv420p10le",
            ),
            (
                "libsvtav1",
                "-preset 8 -crf 28 -pix_fmt yuv420p",
                "-preset 8 -b 1000 -pix_fmt yuv420p10le",
            ),
            (
                "libvpx-vp9",
                "-deadline good -cpu-used 4 -row-mt 1 -crf 28 -pix_fmt yuv420p",
                "-deadline good -cpu-used 4 -row-mt 1 -b 1000 -maxrate 2000 -bufsize 4000 -pix_fmt yuv420p10le",
            ),
            (
                "hevc_nvenc",
                "-rc vbr -cq 29 -b 0 -preset p5 -pix_fmt yuv420p",
                "-rc vbr -b 1000 -maxrate 2000 -bufsize 4000 -preset p5 -pix_fmt p010le",
            ),
            (
                "h264_qsv",
                "-global_quality 22 -pix_fmt nv12",
                "-b 1000 -maxrate 2000 -bufsize 4000 -pix_fmt p010le",
            ),
            (
                "av1_amf",
                "-rc cqp -qp_i 112 -qp_p 112 -pix_fmt nv12",
                "-rc vbr_peak -b 1000 -maxrate 2000 -bufsize 4000 -pix_fmt p010le",
            ),
        ] {
            assert_eq!(told(encoder, good, false), format!("-c {encoder} {quality}"));
            assert_eq!(told(encoder, Aim::Bits(999.6), true), format!("-c {encoder} {rate}"));
        }
    }
}
