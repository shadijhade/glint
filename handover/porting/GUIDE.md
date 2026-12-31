# Porting the Theme Studio from TypeScript to Rust

How every part so far was ported, and what the parts that are left (`making/agent*` and `pages/`) go by. The script is
`plugins/theme-studio` of the plugins' repository, 1.7.0 (`f5747cb`); it is only read, never changed. The Rust is
`crates/glint-studio`.

A part that is ported beside other work can be done in a copy of the crate that builds alone: `mkcopy.py` beside this
file makes one. Its files are copied back when its tests, clippy and `fmt` are clean, after comparing the shared files
of the copy with the checkout's (line endings aside), and the whole crate is tested again here.

## What a port is

A faithful, complete translation: every exported function, constant and type has the same behaviour in Rust, with the
edge cases, the order of things in lists and objects, and the exact texts and numbers that come out. No redesign, no
part left for later. What can't be ported as it is gets the closest thing, and is written down.

- **Files:** `making/x.ts` → `src/making/x.rs`, `making/fam/y.ts` → `src/making/fam/y.rs`. A folder's `index.ts` and
  a top-level `making/fam.ts` that only gathers its folder both go into `src/making/fam.rs`. The pages go to
  `src/pages/` the same way.
- **Names:** camelCase → snake_case, with the same words (`paletteOf` → `palette_of`). A name that is a keyword or hides
  a type of std gets a near one (`Option` → `Setting`, `type` → `kind`).
- **Comments:** the script's doc comments are carried over as they are. Every `pub` item needs one. No comments about the
  port or about TypeScript.
- **Tests:** every test of `test/<name>.test.ts` about the files, with the same assertions, in `#[cfg(test)] mod tests`
  (or `fam/tests.rs`). Names are sentences in snake_case. Beside them golden tests (below) for all whose exact output
  matters. An expected value comes from the script, never from one's head.

## What is there already

- `making/js.rs`, numbers and texts as JavaScript has them: `round` (`Math.round`), `fixed` (`toFixed`), `text`
  (`String(number)`, `${number}`), `number` (`Number(text)`), `parse_hex`, `to_int32`/`to_uint32`, `length`
  (`text.length`), `order` (`<` on strings, `sort()`), `num` (a number as JSON), `tidy`, `same` (deep equality of
  JSON), `stringify`/`stringify_pretty`, `object` (an object without its `undefined` keys).
- `making/math.rs`: `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `ln`, `cbrt`, `tanh`, `pow`, `hypot`,
  `hypot2`, bit for bit those of the script's engine. **Never std's**: they have other last digits.
- `making/record.rs`: `Record<Of>`, an object used as a map, with its keys in the order in which they came.
- `making/chance.rs`: `dice(seed)`, `dice_of(text)`, `Dice::{next, between, whole, place, one, one_of, does, mixed,
  bell}`, `hash_of`, `new_seed`. **The order and the number of throws stay exactly as in the script**: never reorder,
  skip or add one. JavaScript evaluates from left to right, arguments before the call.
- `making/color.rs`, `making/theme.rs`, `making/options.rs`, `making/kept.rs`: colors, what is in a theme, its options,
  and what stickers keep clear.
- `making/letters.rs`: Unicode's classes and forms as the script's engine has them (`is_letter`, `is_mark`,
  `is_capital`, `is_space`, `is_word`, `trimmed`, `spaced`, `apart`, `apart_by_meaning`, `unmarked`, …). Never
  `char::is_alphabetic`, `is_whitespace` or `str::trim` in their place: they are other sets.
- All else of `making/` but the agent: `drawn`, `effects` (with `alive`), `arms`, `harmony`, `palette`, `wheel`,
  `schemes`, `history`, `photo`, `pasted`, `hour`, `modes`, `check`, `take`, `fits`, `famous`, `taste`, `eyes`,
  `garden`, `mix`, `pixels`, `poster`, `ribbon`, `samples`, `screens`. In tests, `seen::seen_of(&theme, is_dark)` is the
  script's `seenOf` of `test/seen.ts`.
- `sdk/`: what the plugins' SDK is for a script. `run` (tasks on one thread: `spawn`, `until_idle`, `sleep`, `Later`,
  `Turns`, and a clock that stands still in tests), `talk` (the messages to Glint), `now` (the call that code runs
  for), `page` (builders in `ui::*`, `View`, the `does!([held] |args| { .. })` macro for what a button does),
  `serve` (`Plugin`, `Stay`), `agents` + `schema`, `looks`, `store`, `files`, `picture`, `words`, `fault` (`Fault`,
  `Done<T>`), and `test`: a Glint that isn't there, which reads every page that is shown as the real one does.

## From JavaScript to Rust

- **Numbers are `f64`** as in the script, unless something is clearly a count or an index (`usize`). `%` on `f64` keeps
  the sign of the left side, as in JavaScript. Never `as` between numbers: `glint_model::num` has `nearest_f64`,
  `saturating_usize` and the others.
- `x ** 2` is `x * x`, `x ** 0.5` is `x.sqrt()`, any other is `math::pow`.
- `Math.min(...[])` is `Infinity`, `Math.max(...[])` is `-Infinity`. With a `NaN` both give `NaN`, where
  `f64::min/max` pass it over.
- **Strings:** never cut a `&str` by bytes. `length`, `slice`, `charAt` and `padStart` count UTF-16 units.
- **No crate for regular expressions**: what one does is written with `str` methods or a small scanner. `\d` and `\w`
  are ASCII only, `\s` is `letters::is_space`.
- **Objects as JSON** are `serde_json::Map`, which keeps the order of its keys here. To take a key out always
  `shift_remove`: `remove` moves the last key into the gap. `{ ...a, ...b }` is a clone of `a` with each of `b` put in.
- **A number that goes into JSON is `js::num(x)`**, never `json!(x)` with an `f64`: `json!(50.0)` is written "50.0".
  JSON with numbers in it is compared with `js::same`, never `==`.
- `undefined`/`null` → `Option`. Truthiness keeps its meaning: an empty text, `0` and `NaN` are false.
- A `throw` that the person reads (`new Said(..)`) → `Err(Fault::Said(text))`, any other → `Err(Fault::broken(text))`.
  No `unwrap()` outside tests, no indexing that data from outside can take out of bounds.
- `list.sort(compare)` is stable, and so is `sort_by`. A comparator that subtracts → `total_cmp`.
- Only what waits for Glint is `async fn … -> Done<T>`. The program has one thread, so a future needn't be `Send`.
- Caches that only save time may be left out.

## Sentences

`say("English text", { name })` in the script is `t!("English text", name = name)`: the English text is the key of the
translations, so **it stays letter for letter** (`…`, quotes and `{name}` too). A name that is a keyword can't be a
placeholder. A label in a table that is said elsewhere is marked `english!("Mountains in mist")` and said with
`words::say(text)` or `words::said(text, &[("name", value)])`. The three sentences that differ for one and many go
through `words::plural_sentence(n, one, other, &[])`, whose uses there are the pattern. What the person doesn't read
stays plain. How the nine catalogs get their words is in `../HANDOVER.md`.

## Golden tests

`../golden/<name>.ts` asks the script what it makes and prints lines of text, and `<name>.txt` in
`crates/glint-studio/src/making/gold/` keeps them for a test (`include_str!`, with `\r` taken out). A script begins
`import { hashOf } from "studio/making/chance.ts";`, and

    node handover/golden/check.mjs <name> --write

runs it and keeps what it prints (without `--write` it compares). For large outputs a line has the length and
`hashOf(text)`, which is `chance::hash_of` here, and one or two whole ones are kept beside them. Cover every exported
function that makes something, with several seeds. **A golden that differs is a mistake in the port** until the
opposite is proved: find the first place that differs.

What imports `glint` can't always run by itself: there the script's own tests are ported instead.

## Lints

Clippy pedantic with `-D warnings`. Those that come up most: `too_many_lines` (100 to a function), `too_many_arguments`
(7), `similar_names`, `many_single_char_names`, `float_cmp` (`#[expect(clippy::float_cmp, reason = "…")]` where the
script means exact equality), the `cast_*` ones, `doc_markdown`, `items_after_statements`, `unreadable_literal`,
`string_slice`, `unwrap_used`. In a doc comment a tag such as `</g>` needs backticks, or the docs job fails.
