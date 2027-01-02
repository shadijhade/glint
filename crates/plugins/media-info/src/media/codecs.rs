//! Reads how a picture or a sound is encoded, out of what its container keeps for the decoder: H.264, HEVC, AV1, VP9, Dolby Vision,
//! AAC, AC-3 and E-AC-3 with Atmos, ALAC, Opus and Vorbis.

use super::reader::{Bits, Slice, without_guards};
use super::types::{DolbyVision, Range, Scan};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::js;

/// What is known of a picture's encoding.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VideoConfig {
    /// "High 10".
    pub profile: Option<String>,
    /// "4.1".
    pub level: Option<String>,
    /// "Main" or "High".
    pub tier: Option<&'static str>,
    /// How many bits each color of a pixel has.
    pub bit_depth: Option<f64>,
    /// "4:2:0".
    pub chroma: Option<&'static str>,
    /// Whether whole pictures are drawn, or every second line of each.
    pub scan: Option<Scan>,
    /// How many pictures the next one can look back at.
    pub ref_frames: Option<f64>,
    /// How many pixels it is wide.
    pub width: Option<f64>,
    /// How many pixels it is high.
    pub height: Option<f64>,
    /// The shape of a pixel: "4:3".
    pub sar: Option<String>,
    /// "BT.2020".
    pub primaries: Option<&'static str>,
    /// "PQ (SMPTE ST 2084)".
    pub transfer: Option<&'static str>,
    /// "BT.2020 NCL".
    pub matrix: Option<&'static str>,
    /// Which part of the values is used.
    pub range: Option<Range>,
    /// "HDR10" or "HLG".
    pub hdr: Option<&'static str>,
}

/// What is known of a sound's encoding.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioConfig {
    /// "AAC".
    pub codec: Option<&'static str>,
    /// "LC".
    pub profile: Option<String>,
    /// How many channels it has.
    pub channels: Option<f64>,
    /// "5.1".
    pub layout: Option<String>,
    /// How many samples each channel has in a second.
    pub sample_rate: Option<f64>,
    /// How many bits each of them has.
    pub bit_depth: Option<f64>,
    /// How many bits it has in a second.
    pub bitrate: Option<f64>,
    /// "Dolby Atmos (JOC)".
    pub spatial: Option<&'static str>,
}

impl AudioConfig {
    fn of(codec: &'static str) -> Self {
        Self {
            codec: Some(codec),
            ..Self::default()
        }
    }

    /// With so many channels, and what they are called together.
    fn channels(mut self, channels: Option<f64>) -> Self {
        self.channels = channels;
        self.layout = layout_of(channels);
        self
    }
}

/// Some number, and nothing for 0.
fn unless_none(number: impl Into<f64>) -> Option<f64> {
    Some(number.into()).filter(|number| *number != 0.0)
}

fn named(names: &[(u32, &'static str)], code: u32) -> Option<&'static str> {
    names.iter().find(|(own, _)| *own == code).map(|(_, name)| *name)
}

/// The colors that a picture is made of, by their number in H.273.
#[must_use]
pub fn primaries_of(code: u32) -> Option<&'static str> {
    const NAMES: [(u32, &str); 11] = [
        (1, "BT.709"),
        (4, "BT.470M"),
        (5, "BT.601 PAL"),
        (6, "BT.601 NTSC"),
        (7, "SMPTE 240M"),
        (8, "Film"),
        (9, "BT.2020"),
        (10, "XYZ"),
        (11, "DCI-P3"),
        (12, "Display P3"),
        (22, "EBU 3213"),
    ];
    named(&NAMES, code)
}

/// How its values become light, by the number in H.273.
#[must_use]
pub fn transfer_of(code: u32) -> Option<&'static str> {
    const NAMES: [(u32, &str); 11] = [
        (1, "BT.709"),
        (4, "BT.470M"),
        (5, "BT.470BG"),
        (6, "BT.601"),
        (7, "SMPTE 240M"),
        (8, "Linear"),
        (13, "sRGB"),
        (14, "BT.2020 10-bit"),
        (15, "BT.2020 12-bit"),
        (16, "PQ (SMPTE ST 2084)"),
        (18, "HLG (ARIB STD-B67)"),
    ];
    named(&NAMES, code)
}

/// How its colors are put together, by the number in H.273.
#[must_use]
pub fn matrix_of(code: u32) -> Option<&'static str> {
    const NAMES: [(u32, &str); 11] = [
        (0, "Identity (RGB)"),
        (1, "BT.709"),
        (4, "FCC"),
        (5, "BT.601 PAL"),
        (6, "BT.601 NTSC"),
        (7, "SMPTE 240M"),
        (8, "YCgCo"),
        (9, "BT.2020 NCL"),
        (10, "BT.2020 CL"),
        (12, "Chroma-derived NCL"),
        (14, "ICtCp"),
    ];
    named(&NAMES, code)
}

/// What kind of HDR it is, by the number or the name of how its values become light.
#[must_use]
pub fn hdr_of(code: Option<u32>, name: Option<&str>) -> Option<&'static str> {
    let begins = |with: &str| name.is_some_and(|name| name.starts_with(with));
    if code == Some(16) || begins("PQ") {
        Some("HDR10")
    } else if code == Some(18) || begins("HLG") {
        Some("HLG")
    } else {
        None
    }
}

/// What so many channels are called together.
#[must_use]
pub fn layout_of(channels: Option<f64>) -> Option<String> {
    let channels = channels.filter(|channels| *channels > 0.0)?;
    let usual = ["Mono (1.0)", "Stereo (2.0)", "2.1", "4.0", "5.0", "5.1", "6.1", "7.1"];
    let known = saturating_usize(channels).checked_sub(1).and_then(|at| usual.get(at));
    Some(known.map_or_else(|| format!("{} ch", js::text(channels)), |layout| (*layout).to_owned()))
}

/// The shape of a picture: "16:9", "2.39:1".
#[must_use]
pub fn aspect_of(width: f64, height: f64) -> Option<String> {
    const USUAL: [(f64, &str); 15] = [
        (16.0 / 9.0, "16:9"),
        (9.0 / 16.0, "9:16"),
        (4.0 / 3.0, "4:3"),
        (3.0 / 4.0, "3:4"),
        (3.0 / 2.0, "3:2"),
        (1.0, "1:1"),
        (21.0 / 9.0, "21:9"),
        (16.0 / 10.0, "16:10"),
        (5.0 / 4.0, "5:4"),
        (1.85, "1.85:1"),
        (2.35, "2.35:1"),
        (2.39, "2.39:1"),
        (2.4, "2.40:1"),
        (2.0, "2:1"),
        (17.0 / 9.0, "1.89:1 (DCI)"),
    ];
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let ratio = width / height;
    let usual = USUAL.iter().find(|(target, _)| (ratio - target).abs() / target < 0.012);
    Some(usual.map_or_else(|| format!("{}:1", js::fixed(ratio, 2)), |(_, name)| (*name).to_owned()))
}

/// How finely the colors are kept beside the light.
fn chroma_of(code: u32) -> Option<&'static str> {
    named(&[(0, "Monochrome"), (1, "4:2:0"), (2, "4:2:2"), (3, "4:4:4")], code)
}

/// A level that is written as ten times itself.
fn level_of(code: u8) -> Option<String> {
    (code > 0).then(|| format!("{}.{}", code / 10, code % 10))
}

fn avc_profile(code: u8) -> String {
    const NAMES: [(u32, &str); 9] = [
        (44, "CAVLC 4:4:4"),
        (66, "Baseline"),
        (77, "Main"),
        (88, "Extended"),
        (100, "High"),
        (110, "High 10"),
        (122, "High 4:2:2"),
        (144, "High 4:4:4"),
        (244, "High 4:4:4 Predictive"),
    ];
    named(&NAMES, code.into()).map_or_else(|| format!("Profile {code}"), str::to_owned)
}

/// What H.264 keeps for its decoder: `avcC`, with the first unit that says all about the pictures. There is nothing when it is too
/// short.
#[must_use]
pub fn avc(bytes: &[u8]) -> Option<VideoConfig> {
    let &[_, profile, compatible, level, _, count, ..] = bytes else {
        return None;
    };
    let is_constrained = profile == 66 && compatible & 0x40 != 0;
    let mut config = VideoConfig {
        profile: Some(if is_constrained {
            "Constrained Baseline".into()
        } else {
            avc_profile(profile)
        }),
        level: level_of(level),
        bit_depth: Some(if profile == 110 { 10.0 } else { 8.0 }),
        chroma: Some(match profile {
            122 => "4:2:2",
            244 | 44 => "4:4:4",
            _ => "4:2:0",
        }),
        ..VideoConfig::default()
    };
    if count & 0x1f > 0 {
        let mut slice = Slice::new(bytes, 6);
        let length = usize::from(slice.u16be());
        if length > 1
            && slice.has(length)
            && let [kind, unit @ ..] = slice.slice(length)
            && kind & 0x1f == 7
        {
            avc_unit(unit, &mut config);
        }
    }
    Some(config)
}

fn skip_scaling(bits: &mut Bits<'_>, size: usize) {
    let (mut last, mut next) = (8, 8);
    for _ in 0..size {
        if bits.remaining() == 0 {
            break;
        }
        if next != 0 {
            // As JavaScript has the rest of a number below zero: it is below zero, too.
            next = (last + bits.se() + 256) % 256;
        }
        last = if next == 0 { last } else { next };
    }
}

fn avc_unit(unit: &[u8], config: &mut VideoConfig) {
    const HIGH: [u32; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];
    let plain = without_guards(unit);
    let bits = &mut Bits::new(&plain, 0);
    if bits.remaining() < 24 {
        return;
    }
    let profile = bits.read(8);
    bits.skip(16);
    bits.ue();
    let (mut chroma, mut is_apart) = (1, false);
    if HIGH.contains(&profile) {
        chroma = bits.ue();
        config.chroma = chroma_of(chroma).or(config.chroma);
        if chroma == 3 {
            is_apart = bits.flag();
        }
        let deeper = bits.ue();
        bits.ue();
        if deeper <= 6 {
            config.bit_depth = Some(f64::from(8 + deeper));
        }
        bits.skip(1);
        if bits.flag() {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.flag() {
                    skip_scaling(bits, if list < 6 { 16 } else { 64 });
                }
            }
        }
    }
    bits.ue();
    match bits.ue() {
        0 => drop(bits.ue()),
        1 => {
            bits.skip(1);
            bits.se();
            bits.se();
            for _ in 0..bits.ue().min(256) {
                bits.se();
            }
        }
        _ => {}
    }
    let refs = bits.ue();
    bits.skip(1);
    let (wide, high) = (f64::from(bits.ue()) + 1.0, f64::from(bits.ue()) + 1.0);
    let is_whole = bits.flag();
    if !is_whole {
        bits.skip(1);
    }
    bits.skip(1);
    let mut crops = [0.0; 4];
    if bits.flag() {
        for crop in &mut crops {
            *crop = f64::from(bits.ue());
        }
    }
    let [left, right, top, bottom] = crops;
    let is_plain = is_apart || chroma == 0;
    let across = if !is_plain && matches!(chroma, 1 | 2) { 2.0 } else { 1.0 };
    let down = if !is_plain && chroma == 1 { 2.0 } else { 1.0 };
    let fields = if is_whole { 1.0 } else { 2.0 };
    let width = wide * 16.0 - (left + right) * across;
    let height = fields * high * 16.0 - (top + bottom) * (down * fields);
    config.scan = Some(if is_whole { Scan::Progressive } else { Scan::Interlaced });
    config.ref_frames = (1..=16).contains(&refs).then(|| refs.into());
    config.width = Some(width).filter(|width| *width > 0.0);
    config.height = Some(height).filter(|height| *height > 0.0);
    if bits.flag() {
        avc_looks(bits, config);
    }
}

/// How the pictures are to be shown.
fn avc_looks(bits: &mut Bits<'_>, config: &mut VideoConfig) {
    const SHAPES: [&str; 16] = [
        "1:1", "12:11", "10:11", "16:11", "40:33", "24:11", "20:11", "32:11", "80:33", "18:11", "15:11", "64:33",
        "160:99", "4:3", "3:2", "2:1",
    ];
    if bits.flag() {
        let code = bits.read(8);
        if code == 255 {
            let (wide, high) = (bits.read(16), bits.read(16));
            if wide > 0 && high > 0 {
                config.sar = Some(format!("{wide}:{high}"));
            }
        } else if let Some((shape, _)) = SHAPES.iter().zip(1..).find(|(_, own)| *own == code) {
            config.sar = Some((*shape).to_owned());
        }
    }
    if bits.flag() {
        bits.skip(1);
    }
    if bits.flag() {
        bits.skip(3);
        config.range = Some(if bits.flag() { Range::Full } else { Range::Limited });
        if bits.flag() {
            config.primaries = primaries_of(bits.read(8));
            let transfer = bits.read(8);
            config.transfer = transfer_of(transfer);
            config.matrix = matrix_of(bits.read(8));
            config.hdr = hdr_of(Some(transfer), config.transfer);
        }
    }
}

/// What HEVC keeps for its decoder: `hvcC`. There is nothing when it is too short.
#[must_use]
pub fn hevc(bytes: &[u8]) -> Option<VideoConfig> {
    const NAMES: [(u32, &str); 6] = [
        (1, "Main"),
        (2, "Main 10"),
        (3, "Main Still Picture"),
        (4, "Format Range Extensions"),
        (5, "High Throughput"),
        (9, "Screen Content"),
    ];
    if bytes.len() < 23 {
        return None;
    }
    let (code, level) = (bytes[1] & 0x1f, bytes[12]);
    let chroma = chroma_of(u32::from(bytes[16] & 3)).unwrap_or("4:2:0");
    let depth = 8 + (bytes[17] & 7);
    let profile = match (code, chroma, depth) {
        (4, "4:2:2", 10) => "Main 4:2:2 10".to_owned(),
        (4, "4:4:4", 10) => "Main 4:4:4 10".to_owned(),
        (4, "4:2:0", 12) => "Main 12".to_owned(),
        (4, chroma, 12) => format!("Main {chroma} 12"),
        _ => named(&NAMES, code.into()).map_or_else(|| format!("Profile {code}"), str::to_owned),
    };
    Some(VideoConfig {
        profile: Some(profile),
        tier: Some(if bytes[1] & 0x20 != 0 { "High" } else { "Main" }),
        // Thirty times itself, and a third of ten behind the point.
        level: (level > 0).then(|| format!("{}.{}", level / 30, (level % 30 + 1) / 3)),
        bit_depth: Some(depth.into()),
        chroma: Some(chroma),
        ..VideoConfig::default()
    })
}

/// What AV1 keeps for its decoder: `av1C`. There is nothing when it is too short.
#[must_use]
pub fn av1(bytes: &[u8]) -> Option<VideoConfig> {
    let &[_, first, second, _, ..] = bytes else {
        return None;
    };
    let (profile, level) = (first >> 5, first & 0x1f);
    let is = |bit: u8| second & bit != 0;
    let (is_high, is_mono, across, down) = (is(0x40), is(0x10), is(0x08), is(0x04));
    let depth = match (is_high, profile == 2 && is(0x20)) {
        (true, true) => 12.0,
        (true, false) => 10.0,
        _ => 8.0,
    };
    let name = ["Main", "High", "Professional"].get(usize::from(profile));
    Some(VideoConfig {
        profile: Some(name.map_or_else(|| format!("Profile {profile}"), |name| (*name).to_owned())),
        tier: Some(if is(0x80) { "High" } else { "Main" }),
        level: (level < 31).then(|| format!("{}.{}", 2 + (level >> 2), level & 3)),
        bit_depth: Some(depth),
        chroma: Some(match (is_mono, across, down) {
            (true, ..) => "Monochrome",
            (_, true, true) => "4:2:0",
            (_, true, false) => "4:2:2",
            _ => "4:4:4",
        }),
        ..VideoConfig::default()
    })
}

fn vp9_chroma(code: u32) -> &'static str {
    named(&[(2, "4:2:2"), (3, "4:4:4")], code).unwrap_or("4:2:0")
}

/// What VP9 keeps for its decoder in MP4: `vpcC`. Everything else is read as Matroska has it: [`vp9_in_matroska`].
#[must_use]
pub fn vp9(bytes: &[u8]) -> VideoConfig {
    let &[1, _, _, _, profile, level, depths, primaries, transfer, matrix, ..] = bytes else {
        return vp9_in_matroska(bytes);
    };
    let depth = depths >> 4;
    let name = transfer_of(transfer.into());
    VideoConfig {
        profile: Some(format!("Profile {profile}")),
        level: level_of(level),
        bit_depth: Some(if (8..=12).contains(&depth) { depth.into() } else { 8.0 }),
        chroma: Some(vp9_chroma(u32::from((depths >> 1) & 7))),
        range: Some(if depths & 1 == 1 { Range::Full } else { Range::Limited }),
        primaries: primaries_of(primaries.into()),
        transfer: name,
        matrix: matrix_of(matrix.into()),
        hdr: hdr_of(Some(transfer.into()), name),
        ..VideoConfig::default()
    }
}

/// The same as Matroska has it: a number, a length and a value, one after another.
#[must_use]
pub fn vp9_in_matroska(bytes: &[u8]) -> VideoConfig {
    let (mut config, mut left) = (VideoConfig::default(), bytes);
    while let [id, length, rest @ ..] = left {
        let Some((value, rest)) = rest.split_at_checked(usize::from(*length)) else {
            break;
        };
        left = rest;
        let &[value] = value else { continue };
        match id {
            1 => config.profile = Some(format!("Profile {value}")),
            2 if value > 0 => config.level = level_of(value),
            3 if value >= 8 => config.bit_depth = Some(value.into()),
            4 => config.chroma = Some(vp9_chroma(value.into())),
            _ => {}
        }
    }
    config
}

/// What Dolby Vision keeps for its decoder: `dvcC`, `dvvC` or `dvwC`. There is nothing when it is too short.
#[must_use]
pub fn dolby_vision(bytes: &[u8]) -> Option<DolbyVision> {
    let &[_, _, large, small, compatible, ..] = bytes else {
        return None;
    };
    let word = u16::from_be_bytes([large, small]);
    let (profile, compatible) = ((word >> 9) & 0x7f, compatible >> 4);
    let suffix = if profile == 8 && compatible > 0 {
        format!(".{compatible}")
    } else {
        String::new()
    };
    let note = match compatible {
        1 => " (HDR10)",
        2 => " (SDR)",
        4 => " (HLG)",
        _ => "",
    };
    Some(DolbyVision {
        profile: profile.into(),
        level: f64::from((word >> 3) & 0x3f),
        rpu: word & 4 != 0,
        el: word & 2 != 0,
        bl: word & 1 != 0,
        compatible: unless_none(compatible),
        label: format!("Dolby Vision {profile}{suffix}{note}"),
    })
}

/// The rate that AAC writes as so many bits in a number or, for 15, as itself behind it.
fn aac_rate(bits: &mut Bits<'_>) -> Option<f64> {
    const RATES: [u32; 13] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350,
    ];
    match bits.read(4) {
        15 => Some(bits.read(24).into()),
        code => RATES.get(code as usize).map(|rate| f64::from(*rate)),
    }
}

/// What AAC keeps for its decoder. There is nothing when it is too short.
#[must_use]
pub fn aac(bytes: &[u8]) -> Option<AudioConfig> {
    const CHANNELS: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 8];
    const KINDS: [(u32, &str); 6] = [
        (1, "Main"),
        (2, "LC"),
        (3, "SSR"),
        (4, "LTP"),
        (5, "HE-AAC (SBR)"),
        (29, "HE-AAC v2 (PS)"),
    ];
    if bytes.len() < 2 {
        return None;
    }
    let mut bits = Bits::new(bytes, 0);
    let mut kind = bits.read(5);
    if kind == 31 && bits.remaining() >= 6 {
        kind = 32 + bits.read(6);
    }
    let mut rate = aac_rate(&mut bits);
    let count = CHANNELS.get(bits.read(4) as usize).copied().unwrap_or(0);
    let mut channels = unless_none(count);
    let mut profile = named(&KINDS, kind);
    if kind == 5 || kind == 29 {
        rate = aac_rate(&mut bits).filter(|rate| *rate > 0.0).or(rate);
        if kind == 29 && channels == Some(1.0) {
            channels = Some(2.0);
        }
    } else if bytes.len() >= 5 && bits.remaining() >= 16 {
        // What is more than the plain AAC stands behind it, after a mark at any bit.
        let marked = (16..=bytes.len() * 8 - 16).find_map(|at| {
            let mut probe = Bits::new(bytes, 0);
            probe.skip(at);
            (probe.read(11) == 0x2b7).then_some(probe)
        });
        if let Some(mut probe) = marked
            && probe.read(5) == 5
            && probe.flag()
        {
            profile = Some("HE-AAC (SBR)");
            rate = aac_rate(&mut probe).filter(|rate| *rate > 0.0).or(rate);
            if probe.remaining() >= 12 && probe.read(11) == 0x548 && probe.flag() {
                profile = Some("HE-AAC v2 (PS)");
                if channels == Some(1.0) {
                    channels = Some(2.0);
                }
            }
        }
    }
    let config = AudioConfig {
        profile: profile.map(str::to_owned),
        sample_rate: rate,
        ..AudioConfig::of("AAC")
    };
    Some(config.channels(channels))
}

/// What MP4 keeps of a sound in `esds`: its codec, how many bits it has, and what AAC keeps for its decoder.
#[must_use]
pub fn esds(bytes: &[u8]) -> AudioConfig {
    // Before all stand a version and flags.
    let mut slice = Slice::new(bytes, 4);
    let mut config = AudioConfig::default();
    while slice.has(2) {
        let tag = slice.u8();
        let mut length = 0;
        for _ in 0..4 {
            let byte = slice.u8();
            length = (length << 7) | usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        let end = slice.len().min(slice.offset + length);
        match tag {
            3 => {
                slice.skip(2);
                let flags = slice.u8();
                if flags & 0x80 != 0 {
                    slice.skip(2);
                }
                if flags & 0x40 != 0 {
                    let length = slice.u8();
                    slice.skip(length.into());
                }
                if flags & 0x20 != 0 {
                    slice.skip(2);
                }
            }
            4 if slice.has(13) => {
                let kind = slice.u8();
                slice.skip(4);
                let (most, usual) = (slice.u32be(), slice.u32be());
                config.bitrate = unless_none(usual).or_else(|| unless_none(most)).or(config.bitrate);
                config.codec = match kind {
                    0x6b | 0x69 => Some("MP3"),
                    0xa5 => Some("AC-3"),
                    0xa6 => Some("E-AC-3"),
                    0xa9 => Some("DTS"),
                    0xaa | 0xab => Some("DTS-HD"),
                    0xad => Some("Opus"),
                    0x40 => Some("AAC"),
                    _ => config.codec,
                };
            }
            5 => {
                let own = slice.slice(end.saturating_sub(slice.offset));
                if matches!(config.codec, None | Some("AAC"))
                    && let Some(own) = aac(own)
                {
                    let bitrate = config.bitrate;
                    config = AudioConfig { bitrate, ..own };
                }
                slice.seek(end);
            }
            _ => slice.seek(end),
        }
    }
    config
}

const AC3_RATES: [f64; 3] = [48_000.0, 44_100.0, 32_000.0];

/// How many channels AC-3 has, by its number for them and whether there is one for the bass.
fn ac3_channels(mode: u32, bass: u32) -> f64 {
    const CHANNELS: [u32; 8] = [2, 1, 2, 3, 3, 4, 4, 5];
    f64::from(CHANNELS.get(mode as usize).copied().unwrap_or(2) + bass)
}

/// What MP4 keeps of AC-3 in `dac3`. There is nothing when it is too short.
#[must_use]
pub fn ac3(bytes: &[u8]) -> Option<AudioConfig> {
    const RATES: [u32; 19] = [
        32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
    ];
    if bytes.len() < 3 {
        return None;
    }
    let mut bits = Bits::new(bytes, 0);
    let rate = bits.read(2);
    bits.skip(8);
    let channels = ac3_channels(bits.read(3), bits.read(1));
    let config = AudioConfig {
        sample_rate: AC3_RATES.get(rate as usize).copied(),
        bitrate: RATES.get(bits.read(5) as usize).map(|rate| f64::from(rate * 1_000)),
        ..AudioConfig::of("AC-3")
    };
    Some(config.channels(Some(channels)))
}

/// What MP4 keeps of E-AC-3 in `dec3`, also whether it has Atmos. There is nothing when it is too short.
#[must_use]
pub fn eac3(bytes: &[u8]) -> Option<AudioConfig> {
    if bytes.len() < 5 {
        return None;
    }
    let mut bits = Bits::new(bytes, 0);
    let (bitrate, streams) = (bits.read(13), bits.read(3) + 1);
    let (mut channels, mut sample_rate) = (0.0, None);
    for number in 0..streams {
        if bits.remaining() < 24 {
            break;
        }
        let rate = bits.read(2);
        bits.skip(10);
        let own = ac3_channels(bits.read(3), bits.read(1));
        bits.skip(3);
        // More speakers of the same sound.
        let more = if bits.read(4) > 0 {
            if bits.read(9) == 0 { 0.0 } else { 2.0 }
        } else {
            bits.skip(1);
            0.0
        };
        if number == 0 {
            sample_rate = AC3_RATES.get(rate as usize).copied();
            channels = own + more;
        }
    }
    let has_atmos = bits.remaining() >= 16 && {
        let (flags, objects) = (bits.read(8), bits.read(8));
        flags & 1 == 1 && objects > 0
    };
    let config = AudioConfig {
        profile: Some(if has_atmos {
            "Dolby Digital Plus with Dolby Atmos".into()
        } else {
            "Dolby Digital Plus".into()
        }),
        sample_rate,
        bitrate: unless_none(bitrate * 1_000),
        spatial: has_atmos.then_some("Dolby Atmos (JOC)"),
        ..AudioConfig::of("E-AC-3")
    };
    Some(config.channels(unless_none(channels)))
}

/// What Apple Lossless keeps for its decoder, in MP4 behind a version and flags.
#[must_use]
pub fn alac(bytes: &[u8]) -> AudioConfig {
    let begin = if bytes.len() >= 28 && bytes.starts_with(&[0, 0]) {
        4
    } else {
        0
    };
    if bytes.len() < begin + 24 {
        return AudioConfig::of("ALAC");
    }
    let mut slice = Slice::new(bytes, begin);
    slice.skip(5);
    let depth = slice.u8();
    slice.skip(3);
    let channels = slice.u8();
    slice.skip(6);
    let config = AudioConfig {
        bit_depth: unless_none(depth),
        bitrate: unless_none(slice.u32be()),
        sample_rate: unless_none(slice.u32be()),
        ..AudioConfig::of("ALAC")
    };
    config.channels(unless_none(channels))
}

/// What Opus keeps for its decoder: "`OpusHead`" in Ogg and Matroska, and `dOps` in MP4 when `is_mp4` says so.
#[must_use]
pub fn opus(bytes: &[u8], is_mp4: bool) -> AudioConfig {
    let begin = if is_mp4 { 0 } else { 8 };
    if bytes.len() < begin + 11 {
        return AudioConfig::of("Opus");
    }
    let mut slice = Slice::new(bytes, begin);
    slice.skip(1);
    let channels = slice.u8();
    slice.skip(2);
    let input = if is_mp4 { slice.u32be() } else { slice.u32le() };
    let config = AudioConfig {
        // It is always decoded at this rate, whatever went into it.
        sample_rate: Some(48_000.0),
        profile: (input != 0 && input != 48_000)
            .then(|| format!("Input {} kHz", js::text(js::round(nearest_f64(input) / 1_000.0)))),
        ..AudioConfig::of("Opus")
    };
    config.channels(unless_none(channels))
}

/// What Vorbis says of itself at its beginning: "\x01vorbis".
#[must_use]
pub fn vorbis(bytes: &[u8]) -> AudioConfig {
    if bytes.len() < 30 {
        return AudioConfig::of("Vorbis");
    }
    let mut slice = Slice::new(bytes, 7);
    slice.skip(4);
    let (channels, rate) = (slice.u8(), slice.u32le());
    slice.skip(4);
    let bitrate = slice.u32le();
    let config = AudioConfig {
        sample_rate: unless_none(rate),
        bitrate: (1..0x7fff_ffff).contains(&bitrate).then(|| bitrate.into()),
        ..AudioConfig::of("Vorbis")
    };
    config.channels(unless_none(channels))
}
