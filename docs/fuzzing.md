# Fuzzing the index's parsers

The instant search service (`crates/glint-index`) runs as LocalSystem and reads bytes it did not write: file records straight from a volume, the change journal, a file's streams, and its own files as a crash or a full disk left them. Every function that parses such bytes has a fuzz target, which feeds it bytes a machine makes up and waits for a panic, a hang or memory without bound. The requests its clients send have a target too, and so has the text of a search.

The targets are in `crates/glint-index/fuzz`, a crate of its own outside the workspace, because libFuzzer needs a nightly compiler. The workspace's build, tests, lock file and CI know nothing of it.

## The targets

Each target is one line that hands its input to an entry in [`crates/glint-index/src/fuzzing.rs`](../crates/glint-index/src/fuzzing.rs). The entries also state what must hold for any input (a page never grows, a name is 255 UTF-16 units at most, a comment keeps to its 4 KB), so a broken promise fails a run the way a panic does.

| Target | Its input | What it runs |
| --- | --- | --- |
| `mft_record` | one file record of the $MFT | `record::parse` with its fixups, header, attribute walk, names and marks (`apply_fixups`, `header`, `attributes`, `file_name`), `record::extension_records`, `record::data_extents` and, on Windows, `volume::byte_extents` and `volume::extends_mft` |
| `mft_scan` | several records in a row | the same parser, then `volume::merge` and `tree::Builder` as a scan uses them, the index's paths, listings, maps and searches, and the records again as changes (`Tree::set_record`, `remove_record`) |
| `ntfs_parts` | any bytes | `record::parse_runs`, `file_name`, `extension_records`, `label_text`, `tags_text`, `comment_text` |
| `usn_page` | a page of the change journal | `usn::parse_page`, `usn::touched`, `history::Paths` and `History::feed`, `history::encode` and `decode` |
| `refs_journal` | a page of a ReFS volume's journal | `refs::translate_page`, then `usn::parse_page` |
| `refs_ids` | a ReFS volume's file of record ids (`GLINTID2`: the snapshot it goes with, the root's id, then each record number's 128-bit file id, sequence number and whether the number is free) | `refs::Ids::decode` |
| `refs_listing` | one buffer of a ReFS folder's entries | `refs::entries` |
| `snapshot` | a saved index | `snapshot::decode` (and `Growth::from_parts`, `Tree::from_parts`), then searches and changes on what loads |
| `history_file` | a saved history | `history::decode` |
| `query` | a search as a client sends it: the query, then exclude patterns | `glint_query::parse`, `NameMatcher::from_terms` and `near`, `Excludes::new`, and `Tree::search` over a small index |
| `pipe_request` | a request as the pipe carries it: its length, then its JSON | `proto::read_request`, which only reads it: an update request is decoded, never applied |
| `marks_file` | the marks kept beside a snapshot | `engine::read_marks`, `engine::read_tags` |
| `far_streams` | a file's stream listing, or its streams as `BackupRead` gives them | `far::walk_listing`, `far::collect` |

A snapshot and a history end in a checksum, which nearly every change breaks. Their targets run each input twice: as it is, and with the checksum put right, so the checks behind it are reached too.

Six targets need Windows, because the code they run is only built there: `mft_scan`, `refs_journal`, `refs_ids`, `refs_listing`, `marks_file` and `far_streams`.

## Running one

Once:

```
rustup toolchain install nightly
cargo install cargo-fuzz
```

Write the seeds, which are records, files, searches and requests the crate's tests build (they go to `fuzz/corpus/<target>`, where a run looks first):

```
cargo test -p glint-index --lib fuzzing::tests::write_the_seeds -- --ignored
```

Then, from `crates/glint-index`:

```
cargo +nightly fuzz run mft_record -- -max_total_time=600
```

`cargo +nightly fuzz list` names the targets. `mft_scan` wants longer inputs than the default 4 KB: add `-max_len=8192`.

On Windows:

- The address sanitizer's runtime has to be on `PATH`. It comes with Visual Studio's C++ tools, next to `cl.exe`: `clang_rt.asan_dynamic-x86_64.dll` in `VC\Tools\MSVC\<version>\bin\Hostx64\x64`. Without it, `cargo +nightly fuzz run --sanitizer none <target>` still finds panics and hangs.
- The build takes a few gigabytes. `--target-dir D:\somewhere` puts it on another drive.
- A Rust panic ends a Windows process in a way libFuzzer isn't told about, so the input would not be saved. `fuzz/src/lib.rs` replaces the panic hook with one that ends the process through the C runtime's `abort`, which libFuzzer does see.

The crate's ordinary tests build the entries too and run each over its seeds (`cargo test -p glint-index fuzzing`), and CI builds the library as the targets do (`--cfg fuzzing`, warnings as errors), so an entry can't stop compiling unnoticed.

## When a target fails

libFuzzer prints the panic and writes the input to `fuzz/artifacts/<target>/crash-…` (or `timeout-…`, `oom-…`).

1. Run it again: `cargo +nightly fuzz run <target> fuzz/artifacts/<target>/crash-…`.
2. Make it small: `cargo +nightly fuzz tmin <target> fuzz/artifacts/<target>/crash-…`. Check that the small input still fails at the same line: the minimizer keeps any failure, not that one.
3. Copy the small input to `crates/glint-index/tests/data/fuzz/` under a name that says what it is, and write a test that reads it next to the parser's other tests.
4. Fix the parser. A damaged record is skipped or refused; it never gets a panic, and nothing is sized from a number it holds without a check against what was read.

`fuzz/corpus`, `fuzz/artifacts` and the fuzz crate's lock file are not kept in git.

## What has no target

- The pipe's answers (`proto.rs`): the service writes them, and the app reads them only from a pipe owned by SYSTEM or Administrators.
- A service update's signature (`update.rs`): `minisign-verify` and `base64` parse it. Glint's own code only splits the trusted comment of a signature that already holds.
- Code that reads the volume itself (`volume.rs`): what it reads goes through the parsers above, and the arithmetic on the extents they give is in `byte_extents`, which `mft_record` runs.
