# Glint Theme Engine 2.0 & Pure-Rust Theme Studio — Architecture & Implementation Plan

This document is an execution-ready blueprint for transforming Glint's theme engine from a fixed-choice styling layer into an open-ended creative visual engine (**Theme Engine 2.0**), paired with a **100% pure-Rust Theme Studio** distributed as an optional download in Glint's Plugin Marketplace (eliminating the 44 MB Deno dependency for theme creators while unlocking 144 Hz interactive GPUI canvases).

> [!IMPORTANT]
> **Three Non-Negotiable Glint Invariants Must Hold Across Every Phase:**
> 1. **Themes Hold Looks Only (Zero-Trust One-Click Safety):** A theme JSON file ([file.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/file.rs)) must never contain filesystem paths, URLs, shell commands, keybindings, raw raster blobs, or Turing-complete scripts/raw HLSL strings. Every creative feature (custom shaders, particle emitters, 9-slice vector frames, chamfered corners, sprite animations, parallax scenes, place moods) is represented as **bounded, deterministic data** in `glint-model`.
> 2. **Zero Overhead at Default:** When `Style == Style::default()`, Glint must draw the exact pixels it draws today, allocate zero extra D3D11 textures, run zero extra shader passes, and allow `VsyncRest` ([vsync.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/vsync.rs)) to sleep at 0 wake-ups/second when idle.
> 3. **100% Backward Compatibility & Readability:** All 112+ existing community themes in [glint-themes](file:///C:/Repos/VisualStudioRepos/glint-themes) and saved themes in `Settings::themes` must load, mix, preview, and render pixel-identically. Contrast enforcement (WCAG 4.5:1 primary text / 3.0:1 quiet text & icons), Windows High Contrast, `reduce_motion()`, "Transparency effects: Off", and full Arabic/Hebrew RTL mirroring (`i18n::is_rtl()`) remain mandatory.

---

## 1. Wire Format & Backward-Compatibility Strategy

### 1.1 Why the Envelope Stays `"version": 1` (Lenient Additive Superset)
In [file.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/file.rs#L397-L407), `file_of` rejects any theme where `version > 1` with `ThemeFileError::Newer`, whereas `lenient_deserialize!` in [style.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style.rs#L1639-L1651) and `ThemeFile::from_fields` silently skip unknown keys and unrecognized enum variants.

Therefore, **do not bump `"version"` to `2` in serialized theme files**:
- **Keep `"glint": "theme", "version": 1`** as the file envelope.
- **Additive keys only:** Never rename or remove an existing key in `ThemeFile`, `Style`, `Palette`, or `Sticker`, and never change any `choice!` variant's saved string.
- **Automatic v1 Fallback Synthesis:** Whenever a theme uses 2.0 features (e.g., multi-stop OKLCH/mesh `Fill`, procedural `backdropFx`, `emitters`, or `frame-*` 9-slice drawings), `ThemeFile` serialization also writes coherent v1 base colors (`window`, `sheet`, `accent`, `text`) so that **even an older Glint 1.0–1.2 client can open a 2.0 theme** with graceful visual degradation rather than an error dialog.
- **Size Budgets:**
  - Raise `MOST_BYTES` in [file.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/file.rs#L10) from `512 * 1024` to `1024 * 1024` (1 MiB) to accommodate rich 9-slice frames, multi-frame sprite art, and per-extension icons.
  - Keep `MUCH = 64 * 1024` in [format.mjs](file:///C:/Repos/VisualStudioRepos/glint-themes/scripts/format.mjs#L30): community `index.json` continues stripping `drawings` (`"partial": true`) for heavy themes and fetching `whole/<name>.json` on demand, keeping gallery startup instant.

---

## 2. System Architecture Overview

```mermaid
flowchart TD
    TF["ThemeFile JSON (v1 Envelope + 2.0 Additive Schema)"] --> GM["glint-model::style (Pure Data, Validation, Sanitizer, Procedural Seed Engine)"]
    GM --> GK["glint-kit::theme & art (Tokens, Regions, 9-Slice, Sprite & LUT Caches, Stateless Physics)"]
    GK --> DX["gpui-pre & gpui-pre-windows (D3D11 Material, Mip-Blur, Backdrop Bytecode Shader & Post-FX)"]
    GK --> GV["glint-views & glint-ui (Chrome Sculpture, Gizmo Overlays, Miniature, Theme Gallery)"]
    STUDIO["crates/glint-studio -> glint-theme-studio.exe (Optional Signed Native Plugin, 0 MB Deno)"] <-->|"Fast IPC (talk.rs) + Shared glint-model"| GC["glint-core::plugins (Job Object Sandbox + Minisign Verification)"]
    GC <-->|"144 Hz Native GPUI Studio Surfaces"| GV
    AGENT["User AI Agent (Claude Code / Gemini CLI / OpenCode)"] <-->|"Glint.exe agent theme-studio (Named Pipe MCP)"| GC
```

### Crate Responsibility Map (Preserving Fast Incremental Builds)
- [crates/glint-model](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model): All pure data types (`Apart`, extended `Fill`, `CornerCut`, `FrameSlice`, `MaterialSpec`, `BackdropFx`, `ShaderProgram` 32-op bytecode, `PostFx`, `Emitter`, `Sticker` v2, `DayCycle`, `PlaceMood`), lenient serde, OKLab/OKLCH math, contrast solvers, SVG sanitizer extensions (`<rect id="slice"/>`), and procedural theme/art generators. **Zero GPUI or Win32 dependencies — unit tests compile in ~1–2 s.**
- [vendor/gpui-pre-0.3.12](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-0.3.12) & [vendor/gpui-pre-windows-0.3.12](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12): Extended `GlassMaterial` (surface materials: frost noise, brushed anisotropy, paper fiber, iridescence, chamfer/notch/squircle SDF outlines), precompiled `backdrop.hlsl` (built-in procedural effects + bounded 32-instruction register-machine shader evaluator), and `postfx.hlsl` (CRT, halftone/risograph, retro Bayer/Atkinson dither, bloom).
- [crates/glint-kit](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit): Token resolution (`Dress`, `Region`, `Tokens`), 9-slice SVG renderer & cache (`art/frame.rs`), multi-stop/mesh `Fill` LUT generator, stateless `Emitter` renderer (`art/particles.rs`), sprite-frame & parallax sticker evaluator (`art/stickers.rs`), custom border/corner helpers, and reusable 144 Hz interactive canvas primitives (OKLCH wheel, gradient bar, vector pad).
- [crates/glint-views](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-views) & [crates/glint-ui](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-ui): Chrome geometry (`tabs`, `sidebar`, `bar`, `sheet`, `pane_head`), `Miniature` & `ThemeGallery` parity, `PluginBeside` native studio surfaces, and `docked_overlay` on-window gizmos.
- `crates/glint-studio` *(new workspace binary crate — requires user OK before adding to root `Cargo.toml`)*: Compiles to standalone `glint-theme-studio.exe` (~2.5 MB, zeroGPUI linked into the sidecar itself!), packaged as the optional `theme-studio` plugin in [glint-plugins](file:///D:/glint-plugins/plugins/theme-studio).

---

## 3. Pillar-by-Pillar Theme Engine 2.0 Specification

### 3.1 Pillar A — Per-Mode Split (`Apart`), Live Solar Cycle & Contextual Place Moods

#### A1. Full Day/Night Independence (`Palette::apart`)
Artists currently cannot vary strengths, glass, glow, film, icons, or marks between Light and Dark modes ([style.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style.rs#L228-L320)).
- Add `pub apart: Option<Box<Apart>>` to `Palette` (`#[serde(flatten)]` on serialize, keys routed in `Palette`'s `lenient_deserialize!`). Boxing keeps `Option<Box<Apart>>` at 8 bytes when `None`.
- `Apart` mirrors every non-layout visual field of `Style` as `Option<T>`:
  - `scene_strength`, `pattern_strength`, `weather_strength`
  - `glow_from`, `glow_shape`, `glow_strength`, `see_through`, `desktop`
  - `film`, `post_fx`, `backdrop_fx`
  - `glass`, `glass_kind`, `glass_tint`, `material`
  - `lines`, `line_style`, `line_width`, `depth`, `corners`, `corner_shape`
  - `marks`, `tab_marks`, `rows`, `tiles`, `icons`, `tones`, `names`, `strokes`
  - `head_cover`, `head_weight`, `emblem`, `folder_sign`
- **Resolution Point:** Resolve once via `Style::resolved_for(dark: bool) -> Cow<'_, Style>` inside `theme::apply` and `Outfit::new` ([outfit.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/theme/outfit.rs)). Downstream `glint-kit` and `glint-views` code automatically obeys mode-specific overrides without `if dark` branches scattered across views.
- **Layout Stability Rule:** Structural fields that move hitboxes across the window (`tabs`, `sidebar`, `bar.edge`, `bar.align`, `bar.shape`, `density`, `head.size`) are intentionally excluded from `Apart` so toggling the title-bar Light/Dark switch never shifts controls under the pointer.

#### A2. Live Solar / Time-of-Day Cycle (`style.cycle`)
- Add `pub cycle: Option<Box<DayCycle>>` to `Style` (`"cycle"` in JSON):
  - `stops: SmallVec<[CycleStop; 6]>` (2 to 6 stops keyed by `hour: f32` in `0.0..24.0`, each holding a `Palette` delta + ambient sky/glow parameters).
  - Evaluated on a 60-second low-priority timer while a window is visible (zero per-frame tick!), smoothly cross-blending colors in OKLab via `theme/turn.rs`. Automatically disabled when `cycle` is `None`.

#### A3. Contextual Place Moods (`style.moods` — Zero Paths, 100% Portable)
- Add `pub moods: Option<Box<BTreeMap<PlaceKind, MoodOverride>>>` (`"moods"` in JSON):
  - `PlaceKind`: `home`, `desktop`, `documents`, `downloads`, `pictures`, `music`, `videos`, `gallery`, `recent`, `code` *(matched purely from listing traits already known by `Explorer`, e.g. `.git` / manifest presence)*, `archive`, `recycle`, `search`.
  - `MoodOverride`: optional overrides for `accent`, `glow`, `head`, `head_drawing` (references a key in `drawings`, e.g. `"own:head-music"`), `scene`, `weather` / `emitters`, and `backdrop_fx`.
  - Because `PlaceKind` is an enum of semantic roles rather than user directory paths, themes remain 100% shareable and privacy-safe.

---

### 3.2 Pillar B — OKLCH Color Engine, Multi-Stop / Radial / Conic / Mesh Fills & Rich Tokens

#### B1. Backward-Compatible `Fill` Upgrade ([fill.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/fill.rs))
Change `Fill` from a 2-color struct to a compact value/Arc enum while keeping identical string serialization for 1-color and 2-color sRGB linear fills:
```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Fill {
    Plain(Color),
    Linear {
        stops: Arc<[ColorStop]>, // 2..=8 stops; 2-stop default positions serialize as "#a to #b [at deg]"
        angle: u16,
        space: ColorSpace,       // Srgb (v1 default) | Oklab | Oklch
    },
    Radial {
        stops: Arc<[ColorStop]>,
        center: (Percent, Percent),
        shape: RadialShape,      // Circle | Ellipse
        space: ColorSpace,
    },
    Conic {
        stops: Arc<[ColorStop]>,
        center: (Percent, Percent),
        angle: u16,
        space: ColorSpace,
    },
    Mesh(Arc<MeshGradient>),     // 2x2 or 3x3 control grid of colors + optional warp points
}
```
- **String Grammar Compatibility:**
  - `"#1b1030"` -> `Fill::Plain`
  - `"#1b1030 to #ff4d8d at 90"` -> `Fill::Linear` (sRGB, 2 stops)
  - `"oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135"` -> multi-stop perceptual linear gradient
  - `"radial(#ff4d8d at 25% 20%, #1b1030)"` -> radial wash
  - `"conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 50% from 45)"` -> conic iridescence
  - `"mesh(3x3: #..., ...)"` or structured JSON object `{ "kind": "mesh", "rows": 3, "cols": 3, "colors": [...] }` -> organic mesh fill.
- **Upgrade Surface Grounds to `Fill`:** Promote `Palette::{sheet, card, panel, line}` from `Option<Color>` to `Option<Fill>` (plain hex strings still parse into `Fill::Plain` and serialize back as `"#rrggbb"`!).
- **Rendering:**
  - 1-color and 2-stop linear fills use GPUI's native `Background` (`solid` / `linear_gradient`) at zero texture cost.
  - Multi-stop OKLCH, radial, conic, and mesh fills rasterize once on first use into a tiny `160x100` (64 KB) cached `RenderImage` in `glint-kit::theme::ground` (the exact technique proven in [light.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/art/light.rs)), stretched smoothly by the GPU with zero per-frame CPU work.
- **Contrast Verification Across Complex Fills:** `Fill::extremes(&self) -> SmallVec<[Color; 9]>` returns all stop/mesh colors (plus perceptual midpoints), feeding `Color::readable_on_each` so text over any mesh or multi-stop gradient is guaranteed readable.

#### B2. Full Syntax, Diff & Visualization Palette (`Palette::syntax` & `Palette::treemap`)
- Add optional `syntax: Option<Box<SyntaxColors>>` (`keyword`, `string`, `number`, `function`, `type_name`, `comment`, `operator`, `tag`, `attr`, `macro_name`, `diff_add`, `diff_mod`, `diff_del`) mapping into `Tokens` and vendored `gpui-component` `HighlightTheme` ([VENDOR.md](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/docs/gpui/VENDOR.md)).
- Add optional `treemap: Option<TreemapTone>` (`harmonic`, `monochrome`, `neon`, `pastel`, `thermal`) for `components/disk_usage/colors.rs`.

---

### 3.3 Pillar C — Direct3D 11 Surface Materials, Safe Bytecode Shaders & Screen Post-FX

Glint's vendored Direct3D 11 renderer already captures the backbuffer and generates a 6-level mip pyramid whenever glass is drawn ([directx_renderer/glass.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/directx_renderer/glass.rs), [glass.hlsl](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/glass.hlsl)). Extending this pipeline unlocks extraordinary visual materials without adding a single external crate or risking untrusted HLSL compilation.

#### C1. Parametric Physical Materials (`style.material` & per-pane `materials`)
Extend `GlassMaterial` in [vendor/gpui-pre-0.3.12/src/glass.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-0.3.12/src/glass.rs) and `struct Glass` in [glass.hlsl](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/glass.hlsl):
- **Tunable Optics:** `blur` (`0..48`), `refraction` (`-40..40`), `bevel_depth` (`0..48`), `bevel_profile` (`QuarterCircle`, `Squircle`, `ChamferFlat`, `DoubleRidge`, `ConcaveLens`), `dispersion` (`0..0.45`), `saturation` (`0..3.0`), `rim_intensity` (`0..2.0`), `rim_width` (`0.5..6.0`), `caustic_shadow` (`0..1.0`).
- **Procedural Micro-Surface Finish (`finish` enum in `Glass` buffer):**
  1. `Smooth` (current liquid/optical glass)
  2. `FrostedCrystal` (high-frequency procedural blue-noise / Worley micro-normal perturbation before mip sampling — true frosted crystal glass, zero repeating tile!)
  3. `BrushedMetal` (directional anisotropic streak perturbation + metallic specular lobe)
  4. `PaperFiber` / `Linen` (multi-scale procedural fiber albedo/normal grain — works even with `blur = 0` on opaque cards for authentic tactile stationery/parchment/canvas!)
  5. `Iridescent` (view-angle / edge-normal thin-film spectral tint along rims and bevels)
- **Optional Pointer-Reactive Specular (`lightMode: "fixed" | "pointer"`):** When `"pointer"` is chosen and the window is focused, `glass.light` gently tilts toward the damped cursor position over hovered surfaces (throttled to mouse-move frames only, 0 wakeups when mouse is still!).
- **Per-Pane Assignment:** `materials: { sheet?, sidebar?, toolbar?, floating?, cards?, fields?, head? }` so e.g. floating menus can be frosted glass while file cards are tactile linen paper and the toolbar is brushed anodized metal.

#### C2. GPU Backdrop Effects & Safe 32-Op Shader Sandbox (`backdrop.hlsl`)
Add a dedicated `Primitive::BackdropShader` (or fullscreen/region quad pipeline in `directx_renderer/backdrop.rs`) precompiled at `cargo build` time via `fxc` in `vendor/gpui-pre-windows-0.3.12/build.rs`:
1. **Curated High-Craft GPU Presets (`backdropFx`):**
   - `aurora` (multi-band northern lights curtains)
   - `fluidMesh` (animated domain-warped organic color field)
   - `caustics` (voronoi water-light refraction webs)
   - `nebula` (layered FBM starlight dust)
   - `synthGrid` (perspective retro horizon + sun glow)
   - `isolines` (morphing topographic elevation contours)
   - `silkWaves` (harmonic interference ribbons)
2. **The "Sky Is the Limit" Custom Shader Sandbox (`backdropFx: { kind: "custom", ops: [...] }`):**
   - Instead of compiling raw HLSL at runtime (which risks GPU driver hangs/TDR, slow startup, and security exploits), `glint-model::style::shader` defines a **compact, loop-free, 32-instruction SIMD register machine (`ShaderProgram`, max 32 ops, 8 `float4` registers `r0..r7`)**.
   - **Available Inputs (Read-Only Registers):** normalized UV (`uv`), aspect-corrected centered coords (`p`), `time` (paused when unfocused or `reduce_motion()`), damped `scroll` offset, damped `pointer` UV, and theme colors (`@window`, `@accent`, `@second`, `@glow`, `@folder`) so custom shaders automatically adapt to Light/Dark mode and user palette changes!
   - **Available Opcodes (~24 pure math/art ops):** `SinCos`, `SimplexNoise2D`, `Worley2D`, `Fbm2D`, `DomainWarp`, `SdfCircle`, `SdfBox`, `SdfRing`, `SdfLine`, `PolarCoords`, `KaleidoscopeFold`, `Smoothstep`, `Mix`, `PaletteCosine` (Inigo Quilez cosine palette!), `Add`, `Mul`, `Pow`, `Abs`, `Fract`, `Rotate2D`, `Length`, `Dot`.
   - **Why This Is Extraordinary:** Precompiled once into `backdrop.hlsl` as a bounded loop (`[loop] for (uint i = 0; i < op_count && i < 32u; i++)`), it executes in **< 0.2 ms at 4K**, **cannot infinite-loop or crash a display driver**, **needs zero runtime compiler**, **automatically enforces contrast damping against text tokens**, and **lets users or AI agents invent literally infinite procedural visuals** (plasma, kaleidoscopes, stained glass, radar sweeps, ripples, lava lamps, circuit pulses, Mandelbrot/Julia orbit traps)!

#### C3. Composable Screen Post-FX (`postFx` — Superset of `film`)
Keep `film: "none" | "scan" | "grain" | "vignette"` 100% intact, and add `postFx: Option<PostFx>` (`postfx.hlsl` pass reading the same backbuffer copy):
- `crt`: scanline density, phosphor triad mask, optional subtle corner curvature (`0..100`, hitboxes remain flat or curvature limited to visual bezel vignette so clicks stay pixel-accurate!), phosphor bloom.
- `print`: `halftone` / `risograph` dot-screen angle & frequency + subtle 1px ink-channel offset option.
- `dither`: retro `bayer4`, `bayer8`, or `bluenoise` quantization to the theme's palette colors (instant 1-bit Macintosh / retro workstation aesthetic!).
- `bloom`: soft thresholded glow around `@accent` / neon strokes.
- `grain` & `vignette`: continuous strength and tint controls (replacing fixed constants when `postFx` is set).

---

### 3.4 Pillar D — Chrome Sculpture, Corner Cuts, 9-Slice Frames & Micro-Controls

#### D1. Corner Cuts (`cornerShape` + Per-Part Overrides)
Extend `Rounds` and `Glass` / `Quad` / `Frame` rendering to support `CornerShape`:
- `round` *(default — exact current behavior)*
- `squircle` *(continuous curvature $n \approx 3.2$)*
- `chamfer` *(45° straight bevel cut — essential for Cyberpunk, Mecha, Brutalist, Blueprint, Sci-Fi themes)*
- `notch` *(concave quarter-circle scoop — vintage ticket, stamp, apothecary label)*
- `step` *(2-step pixel-art corner — retro 8-bit/16-bit themes)*

Implementation: For `round` and `squircle`, GPUI quads and `glass_outline` ([glass.hlsl](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/glass.hlsl#L97-L120)) handle them natively (simply pass `corner_exponent` / `shape_kind` in quad/glass primitive data in `gpui-pre/src/scene.rs` and `shaders.hlsl` — adding 1 field to `Quad` and `Glass` gives **every card, button, tab, row highlight, menu, and sheet in the entire app** true GPU-antialiased chamfered, notched, squircled, or pixel-stepped corners with zero layout overhead!).

#### D2. Border Styles & 9-Slice Ornamental Vector Frames (`art/frame.rs`)
1. **Procedural Border Styles (`lineStyle` & `lineWidth`):**
   - `lineWidth`: `hairline` (1px default), `medium` (1.5px), `thick` (2px), `bold` (3px).
   - `lineStyle`: `solid` (default), `double`, `dashed`, `dotted`, `bevelRaised`, `bevelSunken` (classic 3D OS chrome bevels using top/start highlight + bottom/end shadow!), `ridge`, `glow`.
2. **9-Slice SVG Frames in `drawings`:**
   - Extend `Drawing` ([style/drawing.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/drawing.rs)) to recognize `<rect id="slice" x="..." y="..." width="..." height="..."/>` (and optional `data-repeat="tile"` vs `"stretch"`), stripping the guide rect from visible output just like `<rect id="mark"/>`.
   - Reserved drawing slots: `frame-sheet`, `frame-card`, `frame-panel` (menus/dialogs), `frame-head`, `frame-bar`, `frame-selected` (selected row/tile), `frame-field` (address/search input), `frame-button`.
   - `glint-kit::art::frame` rasterizes the 9 patches at device scale into `MadeCache` and paints the 4 corners + 4 edges + center as 9 batched sprite quads.

#### D3. Layout & Micro-Component Expressiveness
- **Chrome Proportions:**
  - `cardGap`: `compact` (4px), `regular` (8px, `CARD_GAP`), `wide` (14px), `airy` (20px) — spacing around `Card` and `Islands` sheets.
  - `railStyle`: `flush` (default), `floating` (detached floating pill rail), `ruled` (editorial column with classic ruled section headers).
  - `treeGuides`: `none` (default), `hairline`, `dotted`, `curved` (indent guide lines in sidebar folder tree).
- **Tab Styles (`TabsAt` & `TabShape`):**
  - Add `TabShape`: `plain` (default), `pills`, `angled` (trapezoid tabs), `ribbons` (hanging bookmark tabs), `editorial` (typographic tabs with serif/mono numbers `01`, `02`).
- **Selection & Focus Marks (`Marks` extensions):**
  - Keep `fill`, `solid`, `outline`, `line` and add `brackets` (corner HUD ticks or `[ ... ]` bookends), `glow` (soft inner/under-glow), and `frame` (uses `frame-selected` 9-slice).
- **Meters, Breadcrumbs & Window Controls:**
  - `meterStyle` (drive capacity & copy bars): `smooth` (default), `segmented` (LED blocks), `striped`, `thin`.
  - `crumbStyle` (address bar path segments): `chevrons` (default), `slashes` (`/`), `pills`, `ribbons` (angled powerline tags).
  - `buttons` (window min/max/close): `windows` (default), `dots`, `geometric` (line / square / diamond), `own` (`btn-min`, `btn-max`, `btn-close` in `drawings`).
- **Typography Flair (`Head` & `Style`):**
  - `numberFont`: optional font family for sizes, dates, and counts (e.g. pairing a serif prose UI font with a crisp tabular mono number font).
  - `headTracking`: `tight` (-2%), `normal` (0%), `wide` (+6%), `editorial` (+14%).
  - `headEffect`: `none` (default), `gradient` (fills folder title with `accent` or `head` gradient), `shadow`, `glow`, `outline`.

#### D4. Expanded Vector Art & Icons (`Drawings`)
- Raise `Drawings::MOST` in [drawings.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/drawings.rs#L78) from `64` to `192`.
- Raise HiDPI scene/drawing max raster width in [scene.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/art/scene.rs#L38-L42) and `own.rs` to `3840` (`5120` for `head`) on >125% DPI / 4K monitors while keeping the 64 MiB `MadeCache` budget intact.
- **Per-Extension Icons:** Lookup order in `art::page` becomes `ext-<lowercase_ext>` (e.g. `ext-rs`, `ext-toml`, `ext-psd`, `ext-blend`, `ext-md`) -> `file-<kind>` -> `file` -> built-in `Icons` style.
- **Custom Open-Folder Pocket Art:** Support `folder-back` and `folder-front` (plus place variants) in [art.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/art.rs#L604-L640) so custom themed folders animate open with photo prints standing inside their custom pocket in Grid view!

---

### 3.5 Pillar E — Living Worlds: Declarative Particle Physics, Sprite Frames & Parallax

#### E1. Composable Stateless Particle Emitters (`style.emitters`)
Keep `weather` (`Snow`, `Rain`, `Petals`, etc.) untouched, and add `pub emitters: Emitters` (up to **8 emitters**, shared global cap of **900 particles** across all active emitters so frame time stays < 0.4 ms):
- Each `Emitter` specifies:
  - `draw`: `Motif` (any built-in sign, `art:*`, `own:*` custom SVG, `words:*` character set for custom falling glyphs/runes, or fast primitive `disk` / `ring` / `streak` / `spark`).
  - `on`: `StickOn` (`window`, `files`, `head`, `sidebar`, `top`).
  - `from`: `SpawnEdge` (`top`, `bottom`, `start`, `end`, `anywhere`, `header`, `corners`).
  - `amount`: `Percent` (particle density), `size`: `(u16, u16)` min/max px, `depth_planes`: `1..=4` (parallax depth layers).
  - `velocity`: `(i16, i16)` px/sec `(vx, vy)` + `spread: Percent`.
  - `sway`: `(u16, Percent)` (oscillation amplitude px & frequency), `tumble`: `bool` (3D petal/leaf cosine width squash), `spin`: `i16` deg/sec.
  - `life`: `FadeCurve` (`endless`, `fadeOut`, `twinkle`, `pulse`, `emberRise`), `halo`: `bool` (soft radial light rings).
  - `inks`: `SmallVec<[Ink; 4]>` (theme-role-aware palette weights!) and `mode`: `ModeFilter` (`both`, `dark`, `light`).
- **Stateless Evaluation (`f(emitter_idx, particle_idx, time)`):** Just like [weather.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/art/weather.rs#L179-L315), every particle's position, rotation, scale, and opacity is a closed-form deterministic function of `(i, time)` using `art::weather::goes_on`. Zero heap state per particle, exact clipping synchronization across window/sheet layers, 0% CPU when unfocused or minimized, and deterministic thumbnails via `art::Clock`!

#### E2. Stickers 2.0: Sprite Animation, Rich Motion & Scroll/Pointer Parallax ([sticker.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/sticker.rs))
- Raise `Stickers::MOST` from `24` to `64`, and `Sticker::SIZES` from `12..=1000` to `8..=2400` (fixing tall/4K window clipping).
- **Additive `Sticker` fields (all omitted in JSON when default):**
  - `frames: SmallVec<[Motif; 8]>` + `fps: u8` (`1..=24`, default `0`) + `ping_pong: bool`: cycles drawings on the unified window animation clock (e.g. blinking mascot, flickering candle, turning gears, passing train with chugging smoke!).
  - `moves` extended with: `swings` (pendulum rotation around `pivot: Spot`), `breathes` (gentle scale pulse), `orbits` (circular/elliptical path), `bobs` (water buoyancy tilt + bob), plus `speed: Percent` and `reach: Percent` multipliers (default `50` = current exact motion!).
  - `parallax: Parallax` (`scroll_x: i8`, `scroll_y: i8`, `pointer_x: i8`, `pointer_y: i8`, percentages `-100..=100`, default `0`): shifts the sticker via GPU sub-pixel transform (`paint_image_between_pixels` / `paint_offset`) as the user scrolls the file list or moves the pointer. Costs **zero layout passes** and turns `0` automatically when `cx.reduce_motion()` is active.
  - `mode: ModeFilter` (`both` default, `dark`, `light`): lets day-only and night-only stickers coexist in one theme.

---

## 4. Recreating `theme-studio` in Pure Rust (Optional Download in Plugin Marketplace)

### 4.1 Architectural Decision: Signed First-Party Native Sidecar + In-App 144 Hz GPUI Studio Surfaces

| Approach | Download Size | ABI / Crash Safety | 144 Hz Interactive Canvas | Verdict |
| :--- | :--- | :--- | :--- | :--- |
| Current Deno TS Plugin | **44.2 MB** (`deno.exe`) + 1.5 MB TS | Process-isolated | No (declarative form blocks + IPC latency) | Bottlenecks creative tools |
| Dynamic `.dll` (`cdylib`) | ~2 MB | **Unsafe** (no stable Rust ABI across `Glint.exe` updates; thread-local split; Store/WACK hazard) | Yes | **Rejected** |
| Separate GPUI Child `HWND` | ~12 MB | Process-isolated, ~100 MB extra D3D11/atlas RAM | Tears on resize, breaks GPUI dialog/notice/overlay Z-order | **Rejected** |
| **Recommended Hybrid: `crates/glint-studio` (`glint-theme-studio.exe`) + `StudioSurface` GPUI Views** | **~2.5 MB** (`0 MB` Deno!) | **100% isolated** in Windows Job Object + **Minisign-verified** | **Yes — 144 Hz single-window GPUI canvases + on-window gizmos!** | **Selected** |

### 4.2 How Optional Plugin Marketplace Delivery Works End-to-End

```mermaid
sequenceDiagram
    participant U as User
    participant UI as Glint UI (Market / OpenStudio)
    participant Core as glint-core::plugins
    participant Studio as glint-theme-studio.exe (Job Object)

    U->>UI: Clicks "Get the Studio" / "Install" in Plugin Marketplace
    UI->>Core: market::install("theme-studio") (~2.5 MB zip, SHA-256 verified)
    Note over Core: No 44 MB Deno download prompted!
    Core->>Core: Verify plugin.json "native" exe against embedded Glint Minisign pubkey
    U->>UI: Opens Theme Studio (Alt/Ctrl+K, Menu, Gallery, or Right-click Picture)
    Core->>Studio: Spawn via plugins::real() + ordinary::start in 1 GB Job Object (0 child procs, 0 network)
    Studio-->>UI: Mounts docked panel + 144 Hz GPUI StudioSurface canvases & WindowGizmos
    UI->>UI: Dragging color wheel / vector pad / shader slider mutates live Outfit/Style at 144 Hz
    UI-->>Studio: Debounced state sync for history tree, generator engines, contrast audit & AI agent MCP
```

1. **First-Party Signed Native Engine Hook (`glint-model::plugins` & `glint-core::plugins`):**
   - Add an optional `native: Option<NativeBinary>` field in `plugin.json` ([plugins.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/plugins.rs)):
     ```json
     "native": {
       "exe": "glint-theme-studio.exe",
       "sig": "untrusted comment: ...\nRW..."
     }
     ```
   - **Strict Security Gate:** `glint-core` verifies `glint-theme-studio.exe` bytes against **Glint's own embedded Ed25519/Minisign public key** before execution (read-only verification utility in `glint-core` — **do not touch protected `crates/glint-ui/src/updater*`**). Any third-party plugin attempting to declare `"native"` without a valid Glint maintainer signature is rejected at manifest check & launch time.
   - **Zero Deno Requirement:** In `glint_core::plugins::running`, if a plugin has a verified `native` binary, `running.rs` spawns it directly inside the existing restricted Windows Job Object (1 GB RAM limit, `ACTIVE_PROCESS = 1` unless `Grant::Agents` spawns via Glint host, `KILL_ON_JOB_CLOSE`, `plugins::real(&exe)` for Microsoft Store MSIX VFS compatibility, and `ordinary::start` when UAC is disabled) — **never asking the user to download `deno.exe`**!
   - **Right-Click & Entry Points Unchanged:** [docked.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-ui/src/workspace/chrome/docked.rs#L82-L106) (`STUDIO = ("theme-studio", "Theme Studio")`, `actions::OpenStudio`, `"Make a theme of its colors…"` on images, `"Submit to the gallery"`) works with zero UX discontinuity.

### 4.3 Native 144 Hz GPUI `StudioSurface` Widgets in `glint-views`
Extend `glint_model::plugins::look::Options` and `crates/glint-views/src/plugins/page/looks.rs` (gated strictly behind `Grant::Looks`) with interactive native GPUI studio widgets that mutate `Settings::style` directly on mouse drag at display refresh rate and emit compact change events back to `glint-theme-studio.exe`:

1. **`ColorHarmonyWheel` & `FillComposer`:**
   - Interactive 2D OKLCH perceptual color wheel with coupled harmony handles (Complementary, Split, Analogous, Triadic, Tetradic, Custom Lock), multi-stop gradient bar, 2D 3x3 mesh gradient control grid, live WCAG contrast matrix, and 1-click **Color Vision Deficiency (CVD) Simulation** (Protanopia, Deuteranopia, Tritanopia, Achromatopsia).
2. **`VectorArtPad` (Stickers, Icons, Patterns & 9-Slice Frames):**
   - Native GPUI drawing & vector inspection canvas supporting:
     - Freehand smoothed Bezier brush, Pen tool, Rect/Circle/Polygon/Line primitives, Pixel-art grid mode (`shape-rendering="crispEdges"`),
     - Live Kaleidoscope / Bilateral Coat-of-Arms / 3x3 Seamless Pattern Tile symmetry preview,
     - Interactive `<rect id="mark">` (folder/file icon glyph box) and `<rect id="slice">` (9-slice frame margins) handles,
     - Drag-and-drop SVG importer that runs `Drawing::read`, lists extracted colors sorted by area, and lets the user bind any fixed hex color to a live `@role` (`@accent`, `@folder`, `@second`, `@text`, etc.) with one click.
3. **`MaterialAndShaderLab`:**
   - Live interactive controls + visual node cards for `SurfaceMaterial` (refraction, bevel profile, dispersion, crystal frost, brushed metal, paper fiber, iridescence), `BackdropFx` (presets + visual **Shader Formula Block Composer** that compiles node chains into the safe 32-op `ShaderProgram` bytecode in real time!), and `PostFx` (CRT, Halftone/Risograph, Retro Dither, Bloom).
4. **`LivingWorldComposer` & Unified `WindowGizmoOverlay` (`docked_overlay`):**
   - Visual designer for `Emitters` (live particle physics sliders, motif picker, spawn zone, wind/sway/tumble) + `Stickers` v2 (sprite frame strip editor, parallax depth preview, motion curves) + `DayCycle` 24-hour timeline scrubber + `PlaceMood` switcher.
   - Unified on-window overlay in `docked_overlay`: direct manipulation handles on the live Glint window for stickers (multi-select, snap guidelines, rotate, scale, pivot), light/glow vector handles, emitter wind arrows, and hover-to-inspect **Point at a Part** xray!

### 4.4 Pure-Rust `crates/glint-studio` Feature Parity & Expansion Checklist
Every single capability of `theme-studio` 1.7.0 ([D:\glint-plugins\plugins\theme-studio](file:///D:/glint-plugins/plugins/theme-studio)) must be preserved in `crates/glint-studio` and upgraded for Engine 2.0:
- **Beginnings:** Mood/text prompt -> 6 worlds; Photo/Desktop Wallpaper color extraction & draggable sample loupe; 24-hour Solar Sky scrubber (static snapshot or live `DayCycle`); **"This or That?"** taste learner; **Coat of Arms** deterministic heraldry engine *(preserve exact charge/layout/color seed math from `making/arms.ts` so existing names keep identical shields!)*; **12 Famous Palettes** (Nord, Dracula, Catppuccin, Rosé Pine, Gruvbox, Tokyo Night, Solarized, Everforest, One Dark, Kanagawa, Night Owl, Ayu); VS Code / Base16 / Terminal scheme importer; **Surprise Me**.
- **The Garden:** Genetic theme breeder (single-parent mutation + two-parent crossover with per-`Part` locks, expanded to breed 2.0 materials, emitters, corner cuts, and shaders).
- **Icon Pack & Frame Pack Dropper:** Drop a folder of `.svg` files (`folder.svg`, `folder-music.svg`, `file-code.svg`, `ext-rs.svg`, `frame-card.svg`) for batch sanitization and role-color binding.
- **Persistent Branching History ("All Steps"):** Undo/redo DAG persisted in the plugin's storage across restarts.
- **Export Elsewhere & Poster Maker:** Export matching color schemes for VS Code, Windows Terminal, Ghostty, WezTerm, Kitty, Alacritty, and Obsidian; render high-DPI showcase posters; 1-click **Submit to the Gallery** (`dialogs/submit_theme.rs`).
- **Upgraded AI Co-Creator Agent Tools (`Grant::Agents`):** Expose all Engine 2.0 powers as typed MCP tools to Claude Code / Gemini CLI / OpenCode via `Glint.exe agent theme-studio`, including a fast Rust-side **Spatial Readability & Occlusion Checker** (computes text-vs-art overlap, contrast ratios across Light & Dark modes, and sidebar `keepsClear` fit in < 5 ms so the user's AI agent can self-verify its artwork!).
- **10-Language Localization & RTL:** Reuse Glint's gettext `.po` catalog pipeline (`t!` / `glint-model::i18n`) directly instead of maintaining 9 separate TypeScript translation maps.

---

## 5. Phased Implementation Roadmap (Hand-Off Waves)

Execute in strict bottom-up crate order so every wave compiles cleanly, passes crate-local tests in seconds, and keeps `master` shippable at every commit.

### Wave 1 — Data Model Foundation, OKLCH Fills & `Apart` (`glint-model`)
1. Implement OKLab/OKLCH conversion & interpolation in `crates/glint-model/src/style/` (pure Rust, zero new crates).
2. Upgrade `Fill` ([fill.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/fill.rs)) to support multi-stop linear, radial, conic, and 3x3 mesh gradients while keeping 100% identical v1 string round-tripping for 1-color and 2-color sRGB fills. Promote `Palette::{sheet, card, panel, line}` to `Option<Fill>`.
3. Implement `Apart` per-mode overrides in `Palette`, `DayCycle`, `PlaceMood`, `SyntaxColors`, `TreemapTone`, `CornerShape`, `LineStyle`, `TabShape`, `MeterStyle`, `CrumbStyle`, `MaterialSpec`, `BackdropFx` + 32-op `ShaderProgram` bytecode validator, `PostFx`, `Emitters`, and `Sticker` v2 (`frames`, `fps`, `parallax`, `mode`, `swings`/`breathes`/`orbits`, ` MOST = 64`, `SIZES = 8..=2400`).
4. Extend `Drawing` ([drawing.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/drawing.rs)) for `<rect id="slice"/>` 9-slice metadata, `ext-*` and `folder-back`/`folder-front` slots in `Drawings` (`MOST = 192`), and raise `MOST_BYTES` to `1 MiB` in [file.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/file.rs).
5. Update `Part` / `Parts` mixing ([parts.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-model/src/style/parts.rs)) and `style::make` procedural generator.
6. **Verify Wave 1:** Parse and round-trip all 112 JSON files in `C:\Repos\VisualStudioRepos\glint-themes\themes\` in a unit test and assert byte-for-byte semantic equality.

### Wave 2 — Vendored GPUI & Direct3D 11 Shaders (`vendor/gpui-pre*`)
1. Extend `Quad` and `Glass` GPU structs (`gpui-pre/src/scene.rs`, `gpui-pre/src/glass.rs`, `gpui-pre-windows/src/shaders.hlsl`, [glass.hlsl](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/vendor/gpui-pre-windows-0.3.12/src/glass.hlsl)) with `CornerShape` SDF (`round`, `squircle`, `chamfer`, `notch`, `step`) and `SurfaceFinish` (`Smooth`, `FrostedCrystal`, `BrushedMetal`, `PaperFiber`, `Iridescent`) + bevel profile.
2. Add precompiled `backdrop.hlsl` (curated procedural shaders + 32-op register-machine bytecode interpreter) and `postfx.hlsl` (CRT, halftone/risograph, dither, bloom) to `gpui-pre-windows/build.rs` and `directx_renderer/`.
3. Guard all new D3D11 passes behind non-default flags (0 cost when off, WARP fallback via `is_drawn_by_the_processor`, `// SAFETY:` comments on every D3D11 FFI call), and document every change in [docs/gpui/VENDOR.md](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/docs/gpui/VENDOR.md).

### Wave 3 — `glint-kit` Rendering Engine (Tokens, LUTs, 9-Slice, Particles, Parallax)
1. Wire `Style::resolved_for(dark)` and `PlaceMood` / `DayCycle` into `theme::apply`, `Dress::new` ([palette.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/theme/palette.rs)), and `Outfit` ([outfit.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/theme/outfit.rs)).
2. Add cached LUT `RenderImage` generation for multi-stop/radial/conic/mesh `Fill`s.
3. Build `crates/glint-kit/src/art/frame.rs` (9-slice SVG rasterizer & 9-patch element wrapper), `crates/glint-kit/src/art/particles.rs` (stateless multi-emitter renderer), per-extension `ext-*` & open-folder `folder-back`/`folder-front` lookup in [art.rs](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/crates/glint-kit/src/art.rs), HiDPI 4K raster scaling, and sticker sprite-frames + GPU sub-pixel scroll/pointer parallax in `art/stickers.rs`.

### Wave 4 — Chrome Sculpture, `Miniature` & `ThemeGallery` (`glint-views` & `glint-ui`)
1. Apply new chrome geometry (`CornerShape`, `LineStyle`/bevels, 9-slice frames, `cardGap`, `railStyle`, `treeGuides`, `TabShape`, `Marks::Brackets`/`Glow`/`Frame`, `meterStyle`, `crumbStyle`, `headTracking`/`headEffect`, `numberFont`, custom window buttons) across `glint-views/src/components/` and `glint-ui/src/workspace/chrome/`.
2. Update `components/miniature/` so posters and gallery room previews accurately depict 2.0 themes, and update `components/style/knobs.rs` + `theme_gallery/changes.rs` so Settings, "Point at a part", and Gallery diffs describe every new facet cleanly.
3. Test every new layout/frame/corner option in both Dark and Light modes and in RTL (`GLINT_LANGUAGE=ar` and `he`).

### Wave 5 — Signed Native Plugin Support & Pure-Rust `Theme Studio` (`glint-core`, `glint-views`, `glint-studio`)
1. Add Minisign-verified first-party `"native"` plugin execution in `glint-model/src/plugins.rs` and `glint-core/src/plugins/running.rs` (running inside the existing Job Object sandbox, `plugins::real()` MSIX path resolution, `ordinary::start` UAC-off support, zero Deno prompt).
2. Add 144 Hz native GPUI `StudioSurface` views (`ColorHarmonyWheel`, `FillComposer`, `VectorArtPad`, `MaterialAndShaderLab`, `LivingWorldComposer`, `WindowGizmoOverlay`) in `crates/glint-views/src/plugins/page/`.
3. Implement `crates/glint-studio` (`glint-theme-studio.exe`) with full 1.7.0 feature parity (Beginnings, Photo Loupe, Solar Hour, This or That, Coat of Arms with preserved seeds, 12 Famous Palettes, Garden breeder, SVG Icon/Frame Pack dropper, branching history, Export Elsewhere, Poster maker, AI Agent MCP tools + spatial contrast verifier) plus full Engine 2.0 controls and 10-language gettext localization.

### Wave 6 — Cross-Repo Sync (`glint-themes` & `glint-plugins`)
1. Update `C:\Repos\VisualStudioRepos\glint-themes\scripts\format.mjs` and run `node scripts/describe.mjs` to regenerate `schema/theme.schema.json` and `OPTIONS.md`; verify `GLINT_SOURCE` parity tests (`npm test` in `glint-themes`).
2. Update `glint-themes/server` validation rules when ready to deploy alongside the Glint release (waiting 150s for Cloudflare Durable Object rollover before running `live.mjs`, per `submit-to-the-gallery.md`).
3. Package `glint-theme-studio.exe` + `plugin.json` into `D:\glint-plugins\plugins\theme-studio` (`version: "2.0.0"`, `"glint": "1.3"`), verify Win32 imports (`npm run check-imports -- target/ui/release/glint-theme-studio.exe`), sign, and test marketplace install in a clean scratch profile without `deno.exe`.

---

## 6. Execution Rules & Verification Protocol for the Implementing Agent

> [!WARNING]
> **Critical Workspace & Safety Rules for the Implementing Agent ([AGENTS.md](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/AGENTS.md), [CONTRIBUTING.md](file:///c:/Repos/VisualStudioRepos/shadui-ripgrep/CONTRIBUTING.md)):**
> - **Git & Concurrency:** Work directly on `master` (no branches/PRs). Check `git status` first — never overwrite, stash, or commit uncommitted work belonging to the user or another session. Run `git fetch origin` first. Commit and push **only** when explicitly instructed by the user.
> - **Protected Files:** Never modify `crates/glint-ui/src/updater.rs`, `crates/glint-ui/src/updater/`, `crates/glint-index/src/update.rs`, or installer/release signing scripts without asking the user first.
> - **No Unapproved Crates:** Ask the user before adding any third-party dependency to `Cargo.toml` AND before adding the new `crates/glint-studio` workspace member crate.
> - **Strict Lints:** `clippy::pedantic` with `-D warnings`, zero `unwrap()`, zero byte string-slicing (`&s[a..b]` is denied — use `cut`, `split_once`, `strip_prefix`), `#[expect(clippy::..., reason = "...")]` instead of `#[allow]`, `// SAFETY:` on every `unsafe` block and `# Safety` doc on every `unsafe fn`, `t!("...")` / `english!("...")` on every user-visible string, and Windows 10 1809 minimum API compatibility.

### Fast Iteration Commands (While Writing Each Wave)
Reuse the warm `target/ui` directory. Never run `--workspace` while iterating on a single crate, and never run two `cargo` commands in parallel:

```powershell
cargo clippy -p glint-model --all-targets --locked -- -D warnings
cargo test -p glint-model --lib --locked style
```

```powershell
cargo clippy -p glint-kit --all-targets --locked -- -D warnings
cargo test -p glint-kit --lib --locked theme
```

```powershell
cargo clippy -p glint-views --all-targets --locked -- -D warnings
cargo test -p glint-views --lib --locked miniature
```

### Final Verification Pass (Once All Waves Are Ready)
Run once, in exact fastest-first order:

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
```

Because `gpui-pre-windows` D3D11 FFI/shaders, `locales/` (if new strings are added), and the new `glint-theme-studio.exe` binary are touched, also run their triggered checks:

```powershell
cargo build --release --locked -p glint -p glint-index -p glint-studio
node scripts/check-imports.mjs
node scripts/i18n.mjs status
```
