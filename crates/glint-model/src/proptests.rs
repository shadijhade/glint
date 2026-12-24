//! Property tests for functions that split paths, names and typed text. Issue #12 was a path sliced inside a
//! character.

use crate::chardiff;
use crate::custom::{CustomCommand, line, read_command_line};
use crate::delimited::{Delimited, Delimiter, push_record};
use crate::entries::{natural_compare, terms};
use crate::find::{Bytes, Scan, Words};
use crate::flashfill::{Example, synthesize_with_doubt};
use crate::front_matter::{Property, Value, front_matter};
use crate::json_tree::{parse_json, preview, tree_rows};
use crate::keyboard::ascii_syntax;
use crate::lines::FirstLines;
use crate::page_text::{Glyph, PageText, Vector};
use crate::paths::*;
use crate::plain::plain_query;
use crate::po::{parse, placeholders, usable};
use crate::rank::{fuzzy_indices, fuzzy_score, typo_distance};
use crate::store::{MatchOptions, SearchOptions};
use crate::text::replace_text;
use proptest::prelude::*;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt::Write as _;

/// Text as paths, names and searches are: Windows' separators and starts of paths, the filters' signs, and letters of
/// one to four bytes, among them some whose lower case has another length, marks that join the letter before them, and
/// a Chinese keyboard's punctuation.
fn any_text() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        r"\",
        "/",
        ":",
        ".",
        "%",
        "~",
        "\"",
        "*",
        "?",
        " ",
        "!",
        "$",
        "{",
        "}",
        "-",
        "_",
        ",",
        ";",
        "<",
        ">",
        "\n",
        "\r\n",
        "%41",
        "{name}",
        "$1",
        "$&",
        "公司",
        "ملف",
        "é",
        "İ",
        "ẞ",
        "\u{212A}",
        "ΑΣ",
        "😀",
        "e\u{301}",
        "\u{200D}",
        "：",
        "！",
        "“",
        "\u{3000}",
        r"C:\",
        r"\\",
        r"\\?\",
        r"\\192.168.1.6\share\",
        r"\\nas\",
        r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\",
        "shell:",
        "http://",
        "path:",
        "size:>1",
        "label:",
        "ext:",
        ".tar.gz",
        "2026-11-30",
        "photos from 2024",
        "bigger than 10 mb",
    ];
    let piece = prop_oneof![
        3 => "[a-zA-Z0-9]{1,3}",
        5 => prop::sample::select(PIECES).prop_map(str::to_string),
    ];
    prop::collection::vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

/// A file's name: any text without a separator, and not empty.
fn any_name() -> impl Strategy<Value = String> {
    any_text()
        .prop_map(|text| text.replace(['\\', '/'], ""))
        .prop_filter("a name isn't empty", |name| !name.is_empty())
}

/// What can stand before a document's text: YAML's signs, names and values, with their line ends.
fn any_yaml() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        "---", "\n", "\r\n", "a: ", "b:", ":", "- ", "-", "  ", "\t", "[", "]", "{", "}", ", ", "\"", "'", "''", "\\",
        "\\u00e9", "\\x4", " # ", "#", "|", "|2-", ">", "é", "公司", "x", "1",
    ];
    prop::collection::vec(prop::sample::select(PIECES), 0..24).prop_map(|pieces| pieces.concat())
}

/// Text a catalog is made of: its directives, quoted strings and escapes, flags, notes, obsolete entries and
/// line ends, with what a translation holds.
fn any_catalog_text() -> impl Strategy<Value = String> {
    const PIECES: &[&str] = &[
        "msgid ",
        "msgstr ",
        "msgid_plural ",
        "msgstr[0] ",
        "msgstr[1] ",
        "msgctxt ",
        "msgstr[",
        "]",
        "\"",
        "\\",
        "\\n",
        "\\t",
        "\\r",
        "\\\"",
        "\\\\",
        "\\q",
        "\n",
        "\r\n",
        "#",
        "#,",
        "#, fuzzy",
        "#.",
        "a count of one: {n} is 1",
        "#~",
        "#|",
        " ",
        "zero",
        "few",
        "two",
        "many",
        "{n}",
        "{name}",
        "%1",
        "%",
        "¶",
        "é",
        "😀",
        "\u{0}",
        "a",
        "0",
        "fuzzy",
    ];
    prop::collection::vec(prop::sample::select(PIECES), 0..40).prop_map(|pieces| pieces.concat())
}

/// Signs as a page may have them: anywhere on it or off it, turned any way, as wide as a letter, as nothing, or as no
/// number says.
fn any_glyphs() -> impl Strategy<Value = Vec<Glyph>> {
    let number = || prop_oneof![8 => -50.0..700.0, 1 => Just(f64::NAN), 1 => Just(f64::INFINITY)];
    let way = prop::sample::select(vec![
        (1., 0.),
        (0., 1.),
        (-1., 0.),
        (0.8, 0.6),
        (0., 0.),
        (f64::NAN, 1.),
    ]);
    let glyph = (
        any_text(),
        number(),
        number(),
        way,
        prop_oneof![0.0..20.0, number()],
        any::<bool>(),
    )
        .prop_map(|(text, x, y, (along_x, along_y), advance, begins)| Glyph {
            text,
            at: Vector::new(x, y),
            along: Vector::new(along_x, along_y),
            advance,
            up: Vector::new(along_y, -along_x) * 10.,
            begins,
        });
    prop::collection::vec(glyph, 0..12)
}

proptest! {
    #[test]
    fn any_path_can_be_taken_apart(path in any_text(), other in any_text()) {
        prop_assert_eq!(base_name(&path).is_empty(), path.is_empty());
        prop_assert!(path.ends_with(base_name(&path).trim_end_matches(['\\', '/'])) || path.ends_with(['\\', '/']));
        prop_assert!(path.starts_with(volume_of(&path)));
        prop_assert!(same_path(&path, &path));
        prop_assert_eq!(path_key(&path_key(&path)), path_key(&path));
        // These only mustn't panic.
        parent_path(&path);
        crumbs_with(&path, shadow_name);
        let _ = share_root(&path);
        let _ = shadow_root_of(&path);
        linked_path(&path, r"C:\docs", r"C:\");
        let _ = droppable(&[path, other.clone()], &other);
    }

    /// The letters are those whose lower case isn't ASCII's, or that are ASCII only in lower case (the Kelvin sign).
    #[test]
    fn two_paths_are_the_same_when_they_are_filed_under_the_same(
        path in "[aAkKiI\u{212a}\u{130}\u{131}ßẞÄäÉéعب/\\\\]{0,3}",
        other in "[aAkKiI\u{212a}\u{130}\u{131}ßẞÄäÉéعب/\\\\]{0,3}",
    ) {
        for (a, b) in [(&path, &other), (&path, &path.to_uppercase()), (&path, &format!("{path}\\"))] {
            prop_assert_eq!(same_path(a, b), path_key(a) == path_key(b), "{} and {}", a, b);
        }
    }

    #[test]
    fn a_path_is_its_folder_and_its_name(folders in prop::collection::vec(any_name(), 0..4), name in any_name()) {
        let folder = folders.iter().fold(r"C:\".to_string(), |path, name| join_path(&path, name));
        let path = join_path(&folder, &name);
        prop_assert_eq!(base_name(&path), &name);
        prop_assert_eq!(parent_path(&path), folder);
    }

    #[test]
    fn a_stem_and_an_extension_are_the_name(name in any_name()) {
        match (extension_start(&name, false), split_extension(&name, false)) {
            (Some(dot), (stem, extension)) => {
                prop_assert_eq!(stem.len(), dot);
                prop_assert!(!stem.is_empty());
                prop_assert_eq!(&format!("{stem}.{extension}"), &name);
            }
            (None, parts) => prop_assert_eq!(parts, (name.as_str(), "")),
        }
        prop_assert_eq!(split_extension(&name, true), (name.as_str(), ""));
    }

    #[test]
    fn percent_decoding_undoes_encoding(text in any_text()) {
        let encoded = text.bytes().fold(String::new(), |mut encoded, byte| {
            let _ = write!(encoded, "%{byte:02x}");
            encoded
        });
        prop_assert_eq!(percent_decode(&encoded), text.as_bytes());
        let plain = text.replace('%', "");
        prop_assert_eq!(percent_decode(&plain), plain.as_bytes());
    }

    #[test]
    fn a_command_line_gives_back_the_words_it_is_written_from(words in prop::collection::vec(any_text(), 0..6)) {
        prop_assert_eq!(line::split(&line::join(&words)), Some(words));
    }

    #[test]
    fn a_command_line_is_read_as_settings_shows_it(
        start in prop::sample::select(&["", "a.exe ", "cmd /C ", r#""C:\x y\cmd.exe" /s/k"#]),
        line in any_text(),
    ) {
        if let Ok((program, args)) = read_command_line(&format!("{start}{line}")) {
            let command = CustomCommand { program, args, ..CustomCommand::default() };
            prop_assert_eq!(read_command_line(&command.command_line()), Ok((command.program, command.args)));
        }
    }

    #[test]
    fn names_compare_the_same_both_ways(a in any_name(), b in any_name()) {
        prop_assert_eq!(natural_compare(&a, &b), natural_compare(&b, &a).reverse());
        prop_assert_eq!(natural_compare(&a, &a), Ordering::Equal);
    }

    #[test]
    fn any_search_can_be_read(query in any_text()) {
        let _ = terms(&query);
        let _ = plain_query(&query);
        let syntax = ascii_syntax(&query);
        if query.is_ascii() {
            prop_assert_eq!(&syntax, &query);
        }
    }

    #[test]
    fn typed_words_are_found_where_they_are(before in any_text(), typed in any_text(), after in any_text()) {
        prop_assume!(!typed.is_empty());
        let text = format!("{before}{typed}{after}");
        let words = Words::new(&typed).expect("a short text can be looked for");
        prop_assert!(words.are_in(&text));
        let mut end = 0;
        for place in words.places(&text) {
            prop_assert!(place.start >= end && place.start < place.end);
            end = place.end;
            let found = text.get(place).expect("a match is whole characters");
            prop_assert!(words.are_in(found));
        }
        let bytes = Bytes::new(&typed).expect("a short text can be looked for");
        prop_assert!(bytes.places(text.as_bytes()).next().is_some());
    }

    #[test]
    fn a_file_read_in_any_pieces_gives_the_same_matches(
        typed in "[01aA]{1,4}",
        pieces in prop::collection::vec("[01aA\\x00\\x01\\x0A]{0,6}", 0..8),
    ) {
        let bytes = Bytes::new(&typed).expect("a short text can be looked for");
        let file = pieces.concat();
        let whole: Vec<_> = bytes.places(file.as_bytes()).map(|place| place.start as u64..place.end as u64).collect();
        let mut scan = Scan::new(bytes);
        let mut found: Vec<_> = pieces.iter().flat_map(|piece| scan.read(piece.as_bytes(), false)).collect();
        found.extend(scan.read(&[], true));
        prop_assert_eq!(found, whole);
    }

    #[test]
    fn a_name_diff_holds_both_names(old in any_name(), new in any_name()) {
        let diff = chardiff::diff(&old, &new);
        prop_assert_eq!(diff.old_text(), old.clone());
        prop_assert_eq!(diff.new_text(), new.clone());
        prop_assert_eq!(diff.changed(), old != new);
    }

    #[test]
    fn a_renaming_rule_gives_its_example_back(from in any_name(), to in any_name(), other in any_name()) {
        let example = Example { index: 0, from: from.clone(), to: to.clone() };
        if let Some((rule, doubt)) = synthesize_with_doubt(&[example], &[from.clone(), other.clone()]) {
            prop_assert_eq!(rule.apply(&from, 0), to);
            prop_assert_eq!(doubt.len(), 2);
            let _ = rule.apply(&other, 1);
        }
    }

    #[test]
    fn a_literal_replacement_goes_in_as_it_is(text in any_text(), word in "[a-z]{1,2}", with in any_text()) {
        let options = SearchOptions {
            matching: MatchOptions { case_sensitive: true, ..MatchOptions::default() },
            ..SearchOptions::default()
        };
        prop_assert_eq!(replace_text(&text, &word, &options, &with).unwrap(), text.replace(&word, &with));
    }

    #[test]
    fn any_text_is_read_as_json_or_refused(text in any_text()) {
        if let Ok(value) = parse_json(&text) {
            // A parsed value must render without panicking, in a row and in the tree.
            let _ = preview(&value, 80);
            let _ = tree_rows(&[value], &std::collections::HashMap::new());
        }
    }

    #[test]
    fn any_query_and_text_rank_without_panicking(query in any_text(), text in any_text()) {
        for tight in [false, true] {
            let _ = fuzzy_score(&query, &text, tight);
            let _ = typo_distance(&query, &text);
            if let Some(indices) = fuzzy_indices(&query, &text, tight) {
                // Highlights are byte offsets on character boundaries, each after the one before.
                prop_assert!(indices.iter().all(|&i| text.is_char_boundary(i)), "{indices:?}");
                prop_assert!(indices.windows(2).all(|w| w[0] < w[1]), "{indices:?}");
            }
        }
    }

    #[test]
    fn placeholders_are_parts_of_the_text(text in any_text()) {
        for placeholder in placeholders(&text) {
            prop_assert!(text.contains(&placeholder), "{}", placeholder);
        }
    }

    #[test]
    fn any_catalog_text_reads_or_is_refused(text in any_catalog_text()) {
        if let Ok(catalog) = parse(&text) {
            let lines = text.lines().count();
            prop_assert!(catalog.entries.iter().all(|e| (1..=lines).contains(&e.line)), "{lines} lines");
            // What parse kept is read by usable without panicking.
            let _ = usable(catalog, true);
        }
    }

    #[test]
    fn a_page_keeps_every_sign_and_where_it_is(glyphs in any_glyphs(), point in any::<(f32, f32)>()) {
        // What is written, in no order, as a line of Arabic is put in the one it is read in.
        let written = |text: &str| {
            let mut chars = Vec::from_iter(text.chars().filter(|c| !c.is_whitespace() && !"()[]{}<>«»".contains(*c)));
            chars.sort_unstable();
            chars
        };
        let page = Vector::new(600., 800.);
        let expected = written(&String::from_iter(glyphs.iter().map(|glyph| glyph.text.as_str())));
        let text = PageText::written(glyphs.clone(), page);
        prop_assert_eq!(written(text.as_str()), &*expected);
        prop_assert_eq!(written(PageText::read([glyphs], page).as_str()), &*expected);

        let sent: serde_json::Value = serde_json::to_value(&text).expect("text and numbers");
        prop_assert_eq!(sent["areas"].as_array().map(Vec::len), Some(text.as_str().chars().count()));
        if let Some(at) = text.nearest(point, (600., 800.)) {
            let (word, line) = (text.word(at), text.line(at));
            prop_assert!(text.as_str().is_char_boundary(at));
            prop_assert!(text.as_str().get(word.clone()).is_some(), "{word:?}");
            prop_assert!(text.as_str().get(line.clone()).is_some_and(|line| !line.contains('\n')), "{line:?}");
            prop_assert_eq!(text.areas_of([word, at..at]).count(), 2);
        }
    }

    #[test]
    fn the_first_lines_are_the_texts_own(
        pieces in prop::collection::vec(prop::sample::select(&["a", "é", "公", "…", "\n", "\r\n", "\r", "bcdefgh"][..]), 0..24),
        most in 1_usize..9,
        longest in 8_usize..20,
        truncated in any::<bool>(),
    ) {
        let text = pieces.concat();
        let first = FirstLines::within(&text, most, longest, truncated);
        // The text's lines, told apart another way.
        let whole = if truncated { text.strip_suffix('\r').unwrap_or(&text) } else { &text };
        let end = if whole.contains('\n') { "\r\n" } else { "\r" };
        let written = whole.replace(end, "\n");
        prop_assert!(first.count <= most);
        prop_assert_eq!(first.count == 0, whole.is_empty());
        if first.more || first.cut {
            let rows: Vec<_> = first.text.split('\n').collect();
            let is_ended = !first.more && first.text.ends_with('\n');
            prop_assert_eq!(rows.len() - usize::from(is_ended), first.count.max(1));
            for (row, line) in rows.iter().zip(written.split('\n')) {
                prop_assert!(row.len() <= longest, "{row:?}");
                let start = row.strip_suffix('…').unwrap_or(row);
                prop_assert!(*row == line || line.starts_with(start), "{row:?} of {line:?}");
            }
        } else {
            prop_assert_eq!(first.text.as_ref(), &written);
        }
    }

    #[test]
    fn written_records_are_read_back(
        records in prop::collection::vec(prop::collection::vec(any_text(), 1..5), 0..5),
        delimiter in prop::sample::select(Delimiter::ALL.to_vec()),
        line_end in prop::sample::select(vec!["\n", "\r\n", "\r"]),
    ) {
        let mut text = String::new();
        for record in &records {
            push_record(&mut text, record.iter().map(String::as_str), delimiter);
            text.push_str(line_end);
        }
        let read = Delimited::of(&text, Some(delimiter), false);
        let read: Vec<Vec<String>> = read
            .records()
            .map(|record| record.fields.into_iter().map(Cow::into_owned).collect())
            .collect();
        prop_assert_eq!(read, records, "{}", text);
    }

    #[test]
    fn any_text_is_read_as_records_that_lose_none_of_it(text in any_text(), cut in any::<bool>()) {
        let read = Delimited::of(&text, None, cut);
        let apart = |c: &char| !matches!(c, '"' | ' ' | '\t' | '\r' | '\n') && *c != read.delimiter().as_char();
        let fields: String = read.records().flat_map(|record| record.fields).collect();
        let (kept, whole) = (fields.chars().filter(apart), text.chars().filter(apart));
        prop_assert_eq!(String::from_iter(kept), String::from_iter(whole));
    }

    #[test]
    fn any_start_of_a_document_is_told_from_its_text(yaml in any_yaml(), text in any_text()) {
        let source = format!("---\n{yaml}\n---\n{text}");
        if let Some(front) = front_matter(&source) {
            prop_assert!(source.ends_with(front.text) && front.text.ends_with(&text), "{front:?}");
        }
    }

    #[test]
    fn written_properties_are_read_back(
        texts in prop::collection::vec(any_text(), 0..4),
        items in prop::collection::vec(any_text(), 0..4),
    ) {
        // In single quotes a text is written as it is, with a quote in it as two.
        let one_line = |text: &String| text.replace(['\r', '\n'], "");
        let write = |text: &String| format!("'{}'", text.replace('\'', "''"));
        let (texts, items) = (Vec::from_iter(texts.iter().map(one_line)), Vec::from_iter(items.iter().map(one_line)));
        let mut source = String::from("---\n");
        let mut expected = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            writeln!(source, "text {i}: {} # a comment", write(text))?;
            expected.push(Property { name: format!("text {i}"), value: Value::Text(text.clone()) });
        }
        writeln!(source, "flat: [{}]", Vec::from_iter(items.iter().map(write)).join(", "))?;
        expected.push(Property { name: "flat".to_owned(), value: Value::List(items.clone()) });
        source.push_str("below:\n");
        for item in &items {
            writeln!(source, "- {}", write(item))?;
        }
        let below = if items.is_empty() { Value::Text(String::new()) } else { Value::List(items) };
        expected.push(Property { name: "below".to_owned(), value: below });
        source.push_str("---\n");
        prop_assert_eq!(front_matter(&source).map(|front| front.properties), Some(expected), "{}", source);
    }
}
