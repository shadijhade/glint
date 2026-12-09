//! The layering rule, checked on the source until each layer is a crate of its own and the compiler checks it.
//! glint-ui's top-level modules sit in four layers, lowest first: the kit, the explorer, the views and the top.
//! The kit's modules are glint-kit's and the explorer's are glint-explorer's, re-exported at the crate's root, so
//! only the two layers above them have files here. Shipped code may name a module of its own layer or one below it,
//! never one above. Test code may name any.
//!
//! The check reads `crate::` paths, `crate::{…}` groups included. It doesn't follow `super::` chains up to the
//! crate's root, and a `use` of a lower module's re-export of a higher one passes.

use std::collections::HashSet;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The top-level modules of each layer, lowest first. The kit's are the modules and the `t!` macro that the crate's
/// root re-exports from glint-kit, the explorer's are the modules it re-exports from glint-explorer, and `run` is the
/// crate's entry point.
const LAYERS: [(&str, &[&str]); 4] = [
    (
        "the kit",
        &["kit", "theme", "art", "i18n", "stage", "perf", "keep", "actions", "t"],
    ),
    (
        "the explorer",
        &["explorer", "aware", "core_bridge", "state", "persistence", "platform"],
    ),
    ("the views", &["components", "dialogs", "notices", "marking", "drops"]),
    (
        "the top",
        &[
            "workspace",
            "startup",
            "updater",
            "selftest",
            "marks_follow",
            "about",
            "run",
        ],
    ),
];

#[test]
fn shipped_code_names_no_layer_above_its_own() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let files = rust_files(&src);
    let tests = test_only(&files);
    let mut upward = Vec::new();
    for file in files.iter().filter(|file| !tests.contains(*file)) {
        let shown = file.strip_prefix(&src).unwrap_or(file).display().to_string();
        // The crate's root declares every module, so it names every layer.
        let Some(own) = top_module(&src, file) else {
            continue;
        };
        let own_layer = layer_of(&own).unwrap_or_else(|| panic!("{shown}: the module `{own}` has no layer in LAYERS"));
        let code = shipped(code_only(fs::read_to_string(file).unwrap().as_bytes()));
        for (line, name) in crate_paths(&code) {
            let layer =
                layer_of(&name).unwrap_or_else(|| panic!("{shown}:{line}: `crate::{name}` has no layer in LAYERS"));
            if layer > own_layer {
                let (from, to) = (LAYERS[own_layer].0, LAYERS[layer].0);
                upward.push(format!("{shown}:{line}: `crate::{name}`, from {from} up to {to}"));
            }
        }
    }
    assert!(
        upward.is_empty(),
        "shipped code names a layer above its own:\n{}",
        upward.join("\n")
    );
}

/// The check finds a path in code and in a group, and none in a comment, a string, a test item or a macro's `$crate`.
#[test]
fn only_shipped_code_is_read() {
    let source = r##"
use crate::{explorer::{self, Tab}, kit};
// crate::workspace, in a comment
/* crate::workspace /* nested */ crate::workspace */
fn f<'a>(x: &'a str) {
    let _ = ("crate::startup", r#"crate::updater"#, '"', '\'', b'"');
    crate::theme::apply();
}
#[cfg(test)]
fn g() {
    crate::workspace::open();
}
struct S {
    #[cfg(test)]
    built: HashMap<A, crate::startup::B>,
    kept: crate::state::Kept,
}
macro_rules! m {
    () => {
        $crate::workspace::open()
    };
}
"##;
    let found: Vec<_> = crate_paths(&shipped(code_only(source.as_bytes())))
        .into_iter()
        .map(|(line, name)| format!("{line}:{name}"))
        .collect();
    assert_eq!(found, ["2:explorer", "2:kit", "7:theme", "16:state"]);
}

/// A module under `#[cfg(test)]` is test code with everything below it, whether declared with or without `pub`, or
/// with a `#[path]`, and an inline one isn't a file of its own.
#[test]
fn modules_under_cfg_test_are_found() {
    let source = r#"
#[cfg(test)]
mod a;
#[cfg(test)]
pub(crate) mod b;
#[cfg(test)]
#[path = "c_tests.rs"]
mod c;
#[cfg(test)]
mod d {}
mod e;
"#;
    let found = test_modules(&code_only(source.as_bytes()), source.as_bytes());
    let names: Vec<_> = found
        .iter()
        .map(|(name, path)| (name.as_str(), path.as_deref()))
        .collect();
    assert_eq!(names, [("a", None), ("b", None), ("c", Some("c_tests.rs"))]);
}

/// Which layer `module`, a top-level module or an item at the crate's root, is in.
fn layer_of(module: &str) -> Option<usize> {
    LAYERS.iter().position(|(_, modules)| modules.contains(&module))
}

/// Every `.rs` file under `dir`.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files
}

/// The top-level module `file` is part of, or None for the crate's root.
fn top_module(src: &Path, file: &Path) -> Option<String> {
    let first = file.strip_prefix(src).ok()?.components().next()?;
    let first = first.as_os_str().to_str()?;
    (first != "lib.rs").then(|| first.trim_end_matches(".rs").to_owned())
}

/// The files of the modules declared under `#[cfg(test)]`, and every file below them.
fn test_only(files: &[PathBuf]) -> HashSet<PathBuf> {
    let mut roots = Vec::new();
    for file in files {
        let source = fs::read_to_string(file).unwrap();
        for (name, path) in test_modules(&code_only(source.as_bytes()), source.as_bytes()) {
            // `#[path]` is read from the declaring file's folder.
            roots.push(path.map_or_else(|| module_file(file, &name), |path| file.with_file_name(path)));
        }
    }
    // A module's own modules live in its folder: `x/` for `x.rs` and for `x/mod.rs`.
    let folders: Vec<PathBuf> = roots
        .iter()
        .map(|root| match root.file_name().and_then(|name| name.to_str()) {
            Some("mod.rs") => root.parent().unwrap().to_owned(),
            _ => root.with_extension(""),
        })
        .collect();
    files
        .iter()
        .filter(|file| roots.contains(file) || folders.iter().any(|folder| file.starts_with(folder)))
        .cloned()
        .collect()
}

/// The file of the module `name` that `file` declares. It sits in the declaring file's folder when that is `mod.rs`
/// or `lib.rs`, and in a folder named after the declaring file otherwise.
fn module_file(file: &Path, name: &str) -> PathBuf {
    let home = match file.file_name().and_then(|name| name.to_str()) {
        Some("mod.rs" | "lib.rs") => file.with_file_name(""),
        _ => file.with_extension(""),
    };
    let flat = home.join(format!("{name}.rs"));
    if flat.exists() {
        flat
    } else {
        home.join(name).join("mod.rs")
    }
}

/// The modules `code` declares in files of their own under `#[cfg(test)]`: each name, and its `#[path]` if it has
/// one. `source` is the same text before `code_only`, which blanked the path's string.
fn test_modules(code: &[u8], source: &[u8]) -> Vec<(String, Option<String>)> {
    let mut found = Vec::new();
    for start in find_all(code, b"#[cfg(test)]") {
        let (mut at, others) = attributes(code, start + b"#[cfg(test)]".len());
        let path = others
            .into_iter()
            .find(|attribute| code[attribute.clone()].starts_with(b"#[path"))
            .and_then(|attribute| {
                String::from_utf8_lossy(&source[attribute])
                    .split('"')
                    .nth(1)
                    .map(str::to_owned)
            });
        if word_at(code, at, b"pub") {
            at = skip_space(code, at + b"pub".len());
            if code.get(at) == Some(&b'(') {
                at = skip_space(code, at + bracket_len(&code[at..]));
            }
        }
        if !word_at(code, at, b"mod") {
            continue;
        }
        let name_at = skip_space(code, at + b"mod".len());
        let Some(name) = ident_at(code, name_at) else {
            continue;
        };
        // `mod name;` has a file of its own; `mod name { … }` is inline.
        if code.get(skip_space(code, name_at + name.len())) == Some(&b';') {
            found.push((name, path));
        }
    }
    found
}

/// The attributes from `at` on: where the code after them starts, and where each of them is.
fn attributes(code: &[u8], mut at: usize) -> (usize, Vec<Range<usize>>) {
    let mut found = Vec::new();
    loop {
        at = skip_space(code, at);
        if !code.get(at..).is_some_and(|rest| rest.starts_with(b"#[")) {
            return (at, found);
        }
        let end = at + 1 + bracket_len(&code[at + 1..]);
        found.push(at..end);
        at = end;
    }
}

/// `source` with every comment, string and character literal turned to spaces, byte for byte and with its line
/// ends kept, so what is left is the code at the same offsets and lines.
fn code_only(source: &[u8]) -> Vec<u8> {
    let mut code = source.to_vec();
    let mut at = 0;
    while at < source.len() {
        let len = literal_len(source, at);
        blank(&mut code[at..at + len]);
        at += len.max(1);
    }
    code
}

/// How long the comment, string or character literal that starts at `at` is, or 0 when none does.
fn literal_len(source: &[u8], at: usize) -> usize {
    let rest = &source[at..];
    let after_ident = at > 0 && is_ident(source[at - 1]);
    match rest {
        [b'/', b'/', ..] => rest.iter().position(|&byte| byte == b'\n').unwrap_or(rest.len()),
        [b'/', b'*', ..] => block_comment_len(rest),
        [b'"', ..] => quoted_len(rest),
        // `r"…"` and `r#"…"#`, and the same after `b` or `c`.
        [b'r', b'"' | b'#', ..] if !after_ident || matches!(source[at - 1], b'b' | b'c') => raw_len(rest),
        [b'\'', ..] => char_len(rest),
        _ => 0,
    }
}

/// The length of the block comment at the start of `rest`, which may hold others.
fn block_comment_len(rest: &[u8]) -> usize {
    let mut depth = 0;
    let mut at = 0;
    while at + 1 < rest.len() {
        match &rest[at..at + 2] {
            b"/*" => {
                depth += 1;
                at += 2;
            }
            b"*/" => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return at;
                }
            }
            _ => at += 1,
        }
    }
    rest.len()
}

/// The length of the string at the start of `rest`, quotes included.
fn quoted_len(rest: &[u8]) -> usize {
    let mut at = 1;
    while at < rest.len() {
        match rest[at] {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    rest.len()
}

/// The length of the raw string (`r"…"`, `r#"…"#`) at the start of `rest`, or 0 when `r` starts a name instead.
fn raw_len(rest: &[u8]) -> usize {
    let hashes = rest[1..].iter().take_while(|&&byte| byte == b'#').count();
    if rest.get(1 + hashes) != Some(&b'"') {
        return 0;
    }
    let close: Vec<u8> = std::iter::once(b'"').chain(std::iter::repeat_n(b'#', hashes)).collect();
    let body = 2 + hashes;
    rest[body..]
        .windows(close.len())
        .position(|window| window == close)
        .map_or(rest.len(), |end| body + end + close.len())
}

/// The length of the character literal at the start of `rest`, or 0 for a lifetime or a label.
fn char_len(rest: &[u8]) -> usize {
    if rest.get(1) == Some(&b'\\') {
        // The character after the backslash may itself be a quote, as in `'\''`.
        return rest
            .get(3..)
            .and_then(|tail| tail.iter().position(|&byte| byte == b'\''))
            .map_or(0, |end| end + 4);
    }
    // One character, in as many bytes as its first one says.
    let width = match rest.get(1) {
        Some(&byte) if byte >= 0xF0 => 4,
        Some(&byte) if byte >= 0xE0 => 3,
        Some(&byte) if byte >= 0xC0 => 2,
        Some(_) => 1,
        None => return 0,
    };
    if rest.get(1 + width) == Some(&b'\'') {
        width + 2
    } else {
        0
    }
}

/// `code` with every item, field, arm or statement under `#[cfg(test)]` turned to spaces.
fn shipped(mut code: Vec<u8>) -> Vec<u8> {
    let mut blanked = 0;
    for start in find_all(&code, b"#[cfg(test)]") {
        // One inside a test item went with it.
        if start < blanked {
            continue;
        }
        blanked = item_end(&code, start + b"#[cfg(test)]".len());
        blank(&mut code[start..blanked]);
    }
    code
}

/// Where the item, field, arm or statement that starts at `from` ends. An item that starts with a keyword ends past
/// a `;` or the brace that closes its body; a field or an arm also ends past a `,`. Either ends before the brace
/// that closes what holds it.
fn item_end(code: &[u8], from: usize) -> usize {
    const KEYWORDS: [&[u8]; 17] = [
        b"fn",
        b"pub",
        b"use",
        b"mod",
        b"impl",
        b"struct",
        b"enum",
        b"const",
        b"static",
        b"type",
        b"trait",
        b"let",
        b"macro_rules",
        b"thread_local",
        b"async",
        b"unsafe",
        b"extern",
    ];
    let first = code[attributes(code, from).0..]
        .split(|&byte| !is_ident(byte))
        .next()
        .unwrap_or_default();
    let keyword = KEYWORDS.contains(&first);
    // `<` and `>` count only as generics: rustfmt puts comparisons and arrows between spaces or after `-` and `=`.
    let (mut depth, mut angles) = (0_i32, 0_i32);
    for (at, &byte) in code.iter().enumerate().skip(from) {
        let before = code.get(at.wrapping_sub(1)).copied().unwrap_or(b' ');
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth < 0 {
                    return at;
                }
                if depth == 0 && byte == b'}' {
                    // `use a::{b};` and a struct literal's field go on to their `;` or `,`.
                    let next = skip_space(code, at + 1);
                    return if matches!(code.get(next), Some(b';' | b',')) {
                        next + 1
                    } else {
                        at + 1
                    };
                }
            }
            b'<' if is_ident(before) || before == b':' => angles += 1,
            b'>' if is_ident(before) || matches!(before, b'>' | b')' | b']') => angles -= 1,
            b';' if depth == 0 => return at + 1,
            b',' if depth == 0 && angles <= 0 && !keyword => return at + 1,
            _ => {}
        }
    }
    code.len()
}

/// Each `crate::` path in `code`: its line, and the module or root item it starts with. A `crate::{…}` group gives
/// one for each path in it.
fn crate_paths(code: &[u8]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for start in find_all(code, b"crate::") {
        // `$crate` is a macro's own crate, and `my_crate::` is another name.
        if start > 0 && (is_ident(code[start - 1]) || code[start - 1] == b'$') {
            continue;
        }
        let line = code[..start].split(|&byte| byte == b'\n').count();
        let at = start + b"crate::".len();
        if code.get(at) == Some(&b'{') {
            found.extend(group_heads(&code[at..]).into_iter().map(|name| (line, name)));
        } else {
            found.extend(ident_at(code, at).map(|name| (line, name)));
        }
    }
    found
}

/// The first name of each path in the group `{…}` at the start of `group`, `self` left out.
fn group_heads(group: &[u8]) -> Vec<String> {
    let inner = &group[1..bracket_len(group) - 1];
    let mut heads = Vec::new();
    let (mut depth, mut part) = (0, 0);
    for (at, &byte) in inner.iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b',' if depth == 0 => {
                heads.extend(ident_at(inner, skip_space(inner, part)));
                part = at + 1;
            }
            _ => {}
        }
    }
    heads.extend(ident_at(inner, skip_space(inner, part)));
    heads.retain(|head| head != "self");
    heads
}

/// The length of the bracketed run (`(…)`, `[…]` or `{…}`) at the start of `code`, its brackets included.
fn bracket_len(code: &[u8]) -> usize {
    let mut depth = 0;
    for (at, &byte) in code.iter().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// Turns `bytes` to spaces, line ends kept.
fn blank(bytes: &mut [u8]) {
    for byte in bytes.iter_mut().filter(|byte| **byte != b'\n') {
        *byte = b' ';
    }
}

/// The name at `at` in `code`, if one starts there.
fn ident_at(code: &[u8], at: usize) -> Option<String> {
    let name: Vec<u8> = code
        .get(at..)?
        .iter()
        .copied()
        .take_while(|&byte| is_ident(byte))
        .collect();
    (!name.is_empty()).then(|| String::from_utf8_lossy(&name).into_owned())
}

/// Whether the word `word` starts at `at` in `code`, and not just a longer name that begins with it.
fn word_at(code: &[u8], at: usize, word: &[u8]) -> bool {
    code.get(at..).is_some_and(|rest| rest.starts_with(word))
        && !code.get(at + word.len()).is_some_and(|&byte| is_ident(byte))
}

/// Where each `needle` starts in `code`.
fn find_all(code: &[u8], needle: &[u8]) -> Vec<usize> {
    code.windows(needle.len())
        .enumerate()
        .filter(|(_, window)| *window == needle)
        .map(|(at, _)| at)
        .collect()
}

/// The first offset at or after `at` that isn't white space.
fn skip_space(code: &[u8], at: usize) -> usize {
    at + code
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|byte| byte.is_ascii_whitespace())
        .count()
}

/// Whether `byte` can be part of a name.
fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
