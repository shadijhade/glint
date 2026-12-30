//! The pictures Glint has the steps for, each written as a theme writes its own.

use super::{BackdropPreset, Op, OpCode, ShaderProgram, Source};
use serde_json::Value;

/// Curtains of light that hang from the top and wave.
const AURORA: &str = r#"[
    ["mul", "r7", "time", 0.05],
    ["vec", "r6", "r7", 0, 0],
    ["mul", "r1", "p", [0.9, 0.25]],
    ["add", "r1", "r1", "r6"],
    ["warp", "r1", "r1", 0.6],
    ["fbm", "r2", "r1", 2.2, 4],
    ["pick", "r3", "uv", 1],
    ["smoothstep", "r4", 0.95, 0.1, "r3"],
    ["smoothstep", "r2", 0.35, 0.8, "r2"],
    ["mul", "r2", "r2", "r4"],
    ["mix", "r5", "@accent", "@second", "r3"],
    ["mix", "r0", "@window", "r5", "r2"]
]"#;

/// Two fields of color that are pulled through each other.
const FLUID_MESH: &str = r#"[
    ["mul", "r7", "time", 0.04],
    ["vec", "r6", "r7", "r7", 0],
    ["mul", "r1", "p", 0.8],
    ["add", "r1", "r1", "r6"],
    ["warp", "r1", "r1", 0.9],
    ["warp", "r1", "r1", 0.5],
    ["fbm", "r2", "r1", 1.3, 3],
    ["sub", "r3", "r1", "r6"],
    ["noise", "r3", "r3", 0.9],
    ["mix", "r4", "@window", "@accent", "r2"],
    ["mix", "r5", "@glow", "@second", "r3"],
    ["smoothstep", "r2", 0.3, 0.75, "r2"],
    ["mix", "r0", "r4", "r5", "r2"]
]"#;

/// Two webs of light that go across each other, as on the floor of a pool.
const CAUSTICS: &str = r#"[
    ["mul", "r7", "time", 0.08],
    ["vec", "r6", "r7", 0, 0],
    ["add", "r1", "p", "r6"],
    ["warp", "r1", "r1", 0.25],
    ["worley", "r2", "r1", 3],
    ["sub", "r3", "p", "r6"],
    ["warp", "r3", "r3", 0.25],
    ["worley", "r3", "r3", 4.3],
    ["smoothstep", "r2", 0.28, 0.6, "r2"],
    ["smoothstep", "r3", 0.28, 0.6, "r3"],
    ["add", "r2", "r2", "r3"],
    ["mul", "r2", "r2", 0.5],
    ["pow", "r2", "r2", 1.6],
    ["mix", "r4", "@window", "@accent", 0.25],
    ["mix", "r0", "r4", "@glow", "r2"]
]"#;

/// Dust of two colors, and stars where it is thin.
const NEBULA: &str = r#"[
    ["mul", "r7", "time", 0.015],
    ["vec", "r6", "r7", "r7", 0],
    ["add", "r1", "p", "r6"],
    ["fbm", "r2", "r1", 1.4, 5],
    ["warp", "r3", "r1", 0.7],
    ["fbm", "r3", "r3", 2.3, 4],
    ["smoothstep", "r2", 0.35, 0.85, "r2"],
    ["smoothstep", "r3", 0.45, 0.9, "r3"],
    ["mix", "r4", "@window", "@accent", "r2"],
    ["mix", "r4", "r4", "@second", "r3"],
    ["worley", "r5", "p", 26],
    ["smoothstep", "r5", 0.06, 0, "r5"],
    ["noise", "r6", "p", 9],
    ["mul", "r5", "r5", "r6"],
    ["mix", "r0", "r4", [1, 1, 1], "r5"]
]"#;

/// A floor of lines that comes toward the reader, under a sun that stands on the horizon.
const SYNTH_GRID: &str = r#"[
    ["pick", "r1", "uv", 1],
    ["sub", "r2", "r1", 0.55],
    ["max", "r3", "r2", 0.02],
    ["div", "r3", 0.35, "r3"],
    ["pick", "r4", "p", 0],
    ["mul", "r4", "r4", "r3"],
    ["mul", "r7", "time", 0.35],
    ["add", "r5", "r3", "r7"],
    ["vec", "r4", "r4", "r5", 0],
    ["fract", "r4", "r4"],
    ["sub", "r4", "r4", 0.5],
    ["abs", "r4", "r4"],
    ["smoothstep", "r4", 0.44, 0.5, "r4"],
    ["pick", "r5", "r4", 1],
    ["max", "r4", "r4", "r5"],
    ["pick", "r4", "r4", 0],
    ["smoothstep", "r5", 0, 0.25, "r2"],
    ["mul", "r4", "r4", "r5"],
    ["circle", "r6", "p", [0, -0.05], 0.42],
    ["smoothstep", "r6", 0.01, -0.01, "r6"],
    ["smoothstep", "r7", 0.01, -0.01, "r2"],
    ["mul", "r6", "r6", "r7"],
    ["mix", "r0", "@window", "@second", "r6"],
    ["mix", "r0", "r0", "@accent", "r4"]
]"#;

/// The lines of a map of hills that move slowly.
const ISOLINES: &str = r#"[
    ["mul", "r7", "time", 0.02],
    ["vec", "r6", "r7", 0, 0],
    ["add", "r1", "p", "r6"],
    ["fbm", "r2", "r1", 1.1, 4],
    ["mul", "r2", "r2", 9],
    ["fract", "r2", "r2"],
    ["sub", "r2", "r2", 0.5],
    ["abs", "r2", "r2"],
    ["smoothstep", "r2", 0.07, 0, "r2"],
    ["mul", "r2", "r2", 0.6],
    ["mix", "r0", "@window", "@accent", "r2"]
]"#;

/// Ribbons across the window, on a wave made of two.
const SILK_WAVES: &str = r#"[
    ["mul", "r7", "time", 0.25],
    ["pick", "r1", "p", 0],
    ["pick", "r2", "p", 1],
    ["mul", "r3", "r1", 2.4],
    ["add", "r3", "r3", "r7"],
    ["sin", "r3", "r3"],
    ["mul", "r3", "r3", 0.22],
    ["mul", "r4", "r1", 5.1],
    ["sub", "r4", "r4", "r7"],
    ["sin", "r4", "r4"],
    ["mul", "r4", "r4", 0.08],
    ["add", "r3", "r3", "r4"],
    ["add", "r5", "r2", "r3"],
    ["mul", "r5", "r5", 7],
    ["sin", "r5", "r5"],
    ["mul", "r5", "r5", 0.5],
    ["add", "r5", "r5", 0.5],
    ["pow", "r5", "r5", 3],
    ["mul", "r1", "r1", 0.5],
    ["add", "r1", "r1", 0.5],
    ["clamp", "r1", "r1", 0, 1],
    ["mix", "r6", "@accent", "@second", "r1"],
    ["mul", "r5", "r5", 0.7],
    ["mix", "r0", "@window", "r6", "r5"]
]"#;

/// The steps of `preset`, as a theme would write them.
pub(super) const fn text(preset: BackdropPreset) -> &'static str {
    match preset {
        BackdropPreset::Aurora => AURORA,
        BackdropPreset::FluidMesh => FLUID_MESH,
        BackdropPreset::Caustics => CAUSTICS,
        BackdropPreset::Nebula => NEBULA,
        BackdropPreset::SynthGrid => SYNTH_GRID,
        BackdropPreset::Isolines => ISOLINES,
        BackdropPreset::SilkWaves => SILK_WAVES,
    }
}

/// The program of each, in the order of [`BackdropPreset::ALL`].
pub(super) fn all() -> Vec<ShaderProgram> {
    let read = |preset: &BackdropPreset| {
        let said: Value = serde_json::from_str(text(*preset)).unwrap_or_default();
        ShaderProgram::read(&said).unwrap_or_else(|_| plain())
    };
    BackdropPreset::ALL.iter().map(read).collect()
}

/// The window's color and nothing else.
pub(super) fn plain() -> ShaderProgram {
    let step = Op {
        code: OpCode::Set,
        out: 0,
        takes: [Source::Window, Source::NONE, Source::NONE],
    };
    ShaderProgram([step].into())
}
