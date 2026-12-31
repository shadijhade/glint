# Theme Engine 2.0 and the Theme Studio in Rust: where it stands

Written on 2026-12-31 at `aa34740ba` of `master`, for going on with it on another PC. Nothing builds or ships this
folder. Delete it with the last commit of the work.

| Here | What it is |
| :--- | :--- |
| [plan.md](plan.md) | The plan with its six waves, the three invariants (its first page) and its rules (its section 6) |
| [stickers/stickers.patch](stickers/stickers.patch) | An unfinished change to the panel for stickers. It was never compiled |
| [porting/GUIDE.md](porting/GUIDE.md) | How a file of the studio's script becomes Rust. `mkcopy.py` makes a copy of the crate that builds alone |
| [golden/](golden/check.mjs) | Scripts that ask the TypeScript studio what it makes, and `check.mjs`, which compares that with the crate's `gold/` files (all 64 are the same) |
| [words/](words/fill.py) | Puts the studio's own translations into the nine catalogs |
| [look/look.ps1](look/look.ps1) | Pictures of the real window on a profile of its own, with the studio in it |

## State

| Wave | State | Commits |
| :--- | :--- | :--- |
| 1 model | done | `82e92b306` |
| 2 renderer | done | `04da99186` |
| 3 kit | done | `fec9eff0b` |
| 4 window | done | `cf790eff5` |
| 5, step 1: signed native plugins | done | `089e871c3` |
| 5, step 2: surfaces on a plugin's page | 7 of 9: wheel, fill, contrast, blocks, specks, day, places. `handles` and `pad` are missing | `3f6186b7d` `f1e20e6b7` |
| 5, step 3: `crates/glint-studio` | The SDK and all of `making/` but the agent. No pages: the studio's page only names the theme that is worn | `11f0be47f` `a97078765` `299b5562f` `8317fc628` `93fc5e61a` `205a2e126` `aa34740ba` |
| 6 `glint-themes` and `glint-plugins` | not begun, both repositories are untouched | |

The TypeScript studio 1.7.0 goes on working in Glint as it did. **Before a release from `master`, `glint-themes` has to
know the new keys** (wave 6, step 1): Glint's editor writes them already, and the gallery's check refuses a theme with
an option that it doesn't know (`scripts/rules.mjs`, "There is no option …").

CI was green on `8317fc628` and `205a2e126`. The runs between were canceled by later pushes, and the one of `aa34740ba`
was still going.

## What is left of wave 5, in the order that I would do it

### 1. Exact arithmetic everywhere in `making/`

`making/math.rs` has the script engine's functions to the last bit, but nothing calls it yet.

- Replace std's functions with `math::*`: about 150 calls. This finds them, `f64::sin` as a value included:
  `grep -rnE "\.(sin|cos|tan|asin|acos|atan|exp|ln|cbrt|tanh)\(\)|\.(atan2|hypot|powf|powi)\(|f64::(sin|cos)" crates/glint-studio/src/making --include=*.rs`.
  A test that reads the sources should keep them out. The goldens say whether it is right. In `garden`, 1 of 5,871
  broods differs from the script only because of `cbrt` and the root in `color::distance`.
- `kept.rs` and `wheel.rs` (`far_of`), `photo.rs` (`far_of`, `reach`) and `arms/room.rs` have sums of their own for
  `Math.hypot`: use `math::hypot`/`hypot2`.
- `js::round` is wrong for 0.49999999999999994 and for odd whole numbers from 2^52: take the floor, and add 1 where
  `number - floor >= 0.5`.
- `drawn/svg.rs:274` has `10_f64.powi(decimals)`: a table is exact.
- `color::hex_of` writes "00" for a `NaN`, the script "NaN". After that the three `hex_written` (`pasted.rs`, `photo.rs`,
  `schemes.rs`) and the guard in `pasted.rs` can go.
- `js::fixed` loses the sign of a negative number that rounds to nothing. `js::parse_hex` lacks a sign, `0x` and more than
  13 digits. `js::number`, `parse_hex` and `color::fill_of` trim by `str::trim`, where the script goes by `\s`
  (`letters::trimmed`). Look out for `NaN` in `min`/`max`.
- `theme::palette_of` should take values that are texts only.
- The fourth test of `arms`, and those of `photo` and `hour`, can get the assertions with `pairs`, `ready` and `faultsOf`
  now that `check.rs` is there. Of `pixels`, the cases of `pad.test.ts` come with the pages.

Known and left: `letters::apart_by_meaning` goes by Windows' tables, so a name with one of some 400 rare or very new
letters gets another coat of arms than in the script.

### 2. The panel for stickers (the patch)

`git apply --3way handover/stickers/stickers.patch` works on `aa34740ba`; do it early, before `stick.rs` changes. It is
six files:

- `glint-model/src/style/craft/snap.rs` (`Frame`, `Snap`, `to_lines`, `Align`) and `craft/light.rs` (`place`, `nearest`,
  `toward`, `long`, `strong`), both with tests; the lines for them in `craft.rs`.
- `glint-kit/src/art/stickers.rs`: `sticker_room(layer)`. `art.rs` doesn't pass it on yet.
- `glint-views/src/components/style/stick.rs` and `stick/window.rs`: several stickers held at once (`choose_too`, Ctrl+A),
  dragged, sized and turned together, lines that they snap to, a dot for the pivot, duplicating.

Missing: the file `stick/more.rs`, with `MoreLevels::of(nth, cx)`, `MoreLevels::moves(nth, &sticker, t, cx)` (rows),
`add_frame(sticker, motif)`, and the methods `Stick::several(t, cx)` and `Stick::more(nth, &sticker, &more, t, cx)`. What
belongs there:

- speed and reach as `Level`s when it moves, "Hangs from" with nine spots when it swings;
- its frames as a strip with "Add a drawing" (up to 8), drawings a second as a choice (1, 2, 4, 8, 12, 24: a `Level`
  sticks at steps of 1 %), and there and back again;
- parallax as four `Level`s (`(p - 50) * 2`), and whether it is there in the light, in the dark or in both;
- for several stickers: buttons from `snap::Align`, duplicate, remove.

Then tests in `style/tests.rs`, the catalogs, and an entry in `docs/features.md`, since today's studio shows this panel
too (`looks.section("stickers")`).

### 3. The two surfaces that are missing

What a new surface touches: `glint-model/src/plugins/look.rs` (`Surface`) and `plugins/page/tests.rs`;
`glint-views/src/plugins/page/surface.rs` (`Made`), `surface/<name>.rs`, `looks.rs`, tests in
`components/plugin_beside/tests/`; the JS SDK in `glint-core/plugin-sdk` (`looks.js`, `glint.d.ts`,
`test/{looks,page}.test.js`, `test/all-types.ts`, then `node test/page.test.js --write`); the studio's `sdk/looks.rs` and
`sdk/serve/tests.rs`; `docs/themes.md`; the catalogs.

- **`handles`** (`looks.handles()`): handles on the window itself. Pills for stickers, light and wind above the panel of
  step 2. An overlay entity goes through `Made::overlay()`, which `Options::{overlay, lets_go, key}` in `looks.rs` pass
  on. Light: a dot where it stands and an arrow as long as it is strong (`craft/light.rs`; it writes `glow.shape` and
  `glow.strength`). Wind: an arrow for each emitter at `(nth + 1) / (count + 1)` of the width and 0.62 of the height,
  whose tip is `specks::tip(velocity) * 90 px`. The chip of "Point at a part" gets the part's ground and text colors and
  their contrast (`craft::read::ratio`).
- **`pad`** (`looks.pad(name)`): plan 4.3 (2). The shapes, the symmetry and the writer of SVG go into the model
  (`craft/pad.rs`). Colors sorted by area; `Drawing::with(from, ink)` binds one to a role. Find out first whether a
  `<g id="pad">` survives `Drawing::read`.

### 4. The rest of the studio

By [the guide](porting/GUIDE.md): `making/agent.ts` and `making/agent/` (60 files, 7,500 lines: the guide for
agents, the tools, and the window that it draws for them), then `pages/` (72 files, 8,000 lines) with `test/begun.ts` and
the tests of the pages. Their sentences are in the studio's word maps.

### 5. What the studio gains with the engine

Plan 4.4. Many controls exist: a page can show any section of Settings with `looks.section(slot)` (`backdrop`,
`effects`, `surfaces`, `corners`, `weather`, `scene`, `stickers`, …), and has the surfaces. New are the garden's genes for
materials, emitters, corners and backdrops, dropping a folder of drawings, a history that is still there after a start,
the agent's tools for all of it, and the check of what is read over what is drawn (under 5 ms; `making/check.rs` and
`making/kept.rs` have the parts).

### 6. Finishing

The real `plugin.json` (from 1.7.0's, with `native`), a look at every page and surface in the real window, the size of
the release program (the plan says about 2.5 MB, it was never measured), `docs/`.

## Wave 6

1. `glint-themes`: `scripts/format.mjs` learns the new keys (`docs/themes.md` here has all of them; the blends are
   written twice, `sheet` and `sheetFill`, so that an older Glint reads the first), `node scripts/describe.mjs`,
   `npm test` with `GLINT_SOURCE`.
2. Its `server/`, when Glint is released.
3. `glint-plugins`: the program and the `plugin.json` in place of the TypeScript, version 2.0.0, imports checked,
   signed, installed from the marketplace into a clean profile without `deno.exe`.

Signing (`node scripts/sign-plugin.mjs <folder>` with the update key), releasing and publishing are the maintainer's.

## Rules

Those of the plan's section 6, and what was agreed for this work: `vendor/` may be changed and `crates/glint-studio` is
allowed, any other new crate is asked for first. The updater, the installer, `release.yml`, `scripts/sign-service.mjs` and
`scripts/update-key.mjs` stay as they are. `master` only, `git merge --ff-only`, no force. A `feat:` commit brings its
entry in `docs/features.md`. README, changelog and release notes are the maintainer's.

## Checks before a push

- `cargo fmt --all -- --check` over the whole workspace, never only the crate.
- `cargo clippy -p <crates> --all-targets --locked -- -D warnings`. When a type of the model grows, over the workspace.
- The tests of the touched crates: `glint-studio` whole (278 tests, 22 s), `glint-model` whole, `glint-kit --lib`, in
  `glint-views` what was touched, and `plugin_beside`, `components::style`, `theme_gallery`, `miniature`.
- `RUSTDOCFLAGS="-D warnings" cargo doc -p <crates> --no-deps --document-private-items --locked`.
- The SDK: `npm run test:plugins`, with Deno in `GLINT_PLUGIN_ENGINE`.
- The nine catalogs stay at 100 %. For new texts: `node scripts/i18n.mjs update`; for the studio's own sentences
  `node handover/words/studio.mjs` and `python handover/words/fill.py handover/words/studio.json`; others from a file of
  the same shape; `update` again; `python handover/words/fill.py --left de` lists what is missing. Read every entry marked
  `#, fuzzy`. A translation with a `%` that the English lacks is left out with a warning while building: write it in words.

`check.mjs` and `studio.mjs` need `GLINT_PLUGINS` (the plugins' repository) and `GLINT_THEMES` (the folder `themes` of
glint-themes).

## Traps

- Files are CRLF in the working tree, but LF in `crates/glint-core/plugin-sdk/`, where a test compares bytes.
- A press that gives a grip the keyboard calls `window.prevent_default()`, or its parent takes it. When a grip moves in
  a list, its focus handle has to go along (`day.rs`, `carry`).
- Tests of surfaces: a button's id is `settings-button-<slot>`; scroll the page to what is pressed (`brings`); a function
  of the code that hasn't ended blocks the next call, so `code.ends(Ok(()), ..)` between steps, and only while
  `code.is_waited_for()`.
- In core's tests bind `Played` to a name: a temporary ends its process at the end of the statement.
- A new switch in Settings needs an entry in `settings/pages.rs`, and none that begins a word with "dark": a test pins
  that search to two rows.
- A new label with the English of an older one gets its translations, whatever it means here.
- Backdrops and the pass over the window draw nothing where Windows draws by the processor (WARP); the kit paints a
  still picture there.
- `operation_window::tests::other_programs_operations_on_a_desktop_that_nobody_sees` (core) fails now and then under load
  and passes alone.
- With `GLINT_THEMES` set, `every_theme_that_people_made_is_the_theme_it_was` (model) reads the community's themes.
  Without it, it passes and checks nothing.

## Not checked

- No surface has been seen in the real window, only in tests: the studio has to show them first.
- The renderer's open ends: a picture in a cut corner is still cut round, the shadow of a cut part is a round one, and
  text can't be turned.
- `pow` and `tanh` of `math.rs` are the C runtime's: checked on one PC, with the static runtime.
- Right-to-left and high contrast weren't looked at for the surfaces.
- The whole workspace's tests ran on CI only.
