//! What a search means when it was typed on a keyboard that isn't an English one, or with the wrong one on.
//!
//! A Chinese input method types its punctuation full width (`：` for the colon, `！` for not, `》` for `>`), so
//! `label：重要` would need the English layout. [`ascii_syntax`] reads those as the ASCII that the search syntax uses,
//! and only where the syntax is: before a filter's key, at its colon and in its value. The words to look for stay as
//! typed.
//!
//! [`label_names`] is the other half: `label:红色` finds the label named Red, and `label:red` the one an import from
//! a Chinese XYplorer named 红色.
//!
//! [`readings`] is for the wrong keyboard: with the Arabic one on, the keys of "settings" type "سثففهىلس".

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::slice;

/// Every filter key of the search box, in lower case: after one of these and a colon comes syntax, not a name.
pub const KEYS: [&str; 22] = [
    "ext", "size", "dm", "file", "files", "folder", "folders", "path", "width", "height", "duration", "taken",
    "camera", "artist", "album", "label", "lbl", "tag", "tags", "comment", "cmt", "has",
];

/// The keys whose values are numbers, units and signs: full-width digits and letters in them are folded too.
const COUNTED: [&str; 6] = ["size", "dm", "width", "height", "duration", "taken"];

/// A full-width form of an ASCII character (U+FF01 to U+FF5E) as that character.
fn narrow(ch: char) -> Option<char> {
    let code = u32::from(ch);
    (0xFF01..=0xFF5E)
        .contains(&code)
        .then(|| char::from_u32(code - 0xFEE0))
        .flatten()
}

/// Whether `text` contains any character these rules convert. One pass, no allocation.
fn may_need(text: &str) -> bool {
    text.chars()
        .any(|ch| matches!(ch, '\u{3000}' | '“' | '”' | '》' | '《') || narrow(ch).is_some())
}

/// `key` (as typed before the colon, a leading not already taken off) as a filter key, if it is one.
fn key_of(key: &str) -> Option<&'static str> {
    let folded: String = key
        .chars()
        .map(|ch| narrow(ch).unwrap_or(ch).to_ascii_lowercase())
        .collect();
    KEYS.iter().copied().find(|known| *known == folded)
}

/// A filter's value with the syntax's signs converted to ASCII. For a numeric key, digits and letters are
/// converted too.
fn value_of(key: &str, value: &str) -> String {
    let counted = COUNTED.contains(&key);
    value
        .chars()
        .map(|ch| match ch {
            '；' => ';',
            '，' => ',',
            '》' | '＞' => '>',
            '《' | '＜' => '<',
            '＝' => '=',
            _ if counted => narrow(ch).unwrap_or(ch),
            _ => ch,
        })
        .collect()
}

/// One term, with no spaces outside quotes. A filter gets its key, colon and value converted to ASCII, and any
/// other term is returned as typed.
fn term_of(term: &str) -> Cow<'_, str> {
    let (not, rest) = match term.strip_prefix(['!', '！']) {
        Some(rest) => (true, rest),
        None => (false, term),
    };
    let Some((key, value)) = rest.split_once([':', '：']) else {
        return Cow::Borrowed(term);
    };
    let Some(key) = key_of(key) else {
        return Cow::Borrowed(term);
    };
    let value = value_of(key, value);
    Cow::Owned(format!("{}{key}:{value}", if not { "!" } else { "" }))
}

/// `query` with its filters' syntax as ASCII (see the module's notes). The words between the filters, and the
/// spaces, are as typed, but for the quotes (`“ ”` become `"`) and the ideographic space (a space).
#[must_use]
pub fn ascii_syntax(query: &str) -> Cow<'_, str> {
    if !may_need(query) {
        return Cow::Borrowed(query);
    }
    let mut out = String::with_capacity(query.len());
    let mut term = String::new();
    let mut quoted = false;
    let flush = |term: &mut String, out: &mut String| {
        if !term.is_empty() {
            out.push_str(&term_of(term));
            term.clear();
        }
    };
    for ch in query.chars() {
        let ch = match ch {
            '“' | '”' => '"',
            '\u{3000}' => ' ',
            other => other,
        };
        if ch == '"' {
            quoted = !quoted;
            term.push(ch);
        } else if !quoted && ch.is_whitespace() {
            flush(&mut term, &mut out);
            out.push(ch);
        } else {
            term.push(ch);
        }
    }
    flush(&mut term, &mut out);
    if out == query {
        Cow::Borrowed(query)
    } else {
        Cow::Owned(out)
    }
}

/// The colors labels come in, each as people write it: in English, then in Chinese (Simplified and Traditional,
/// with and without 色).
const COLORS: [&[&str]; 7] = [
    &["red", "红", "红色", "紅", "紅色"],
    &["orange", "橙", "橙色", "橘", "橘色"],
    &["yellow", "黄", "黄色", "黃", "黃色"],
    &["green", "绿", "绿色", "綠", "綠色"],
    &["blue", "蓝", "蓝色", "藍", "藍色"],
    &["purple", "紫", "紫色"],
    &["gray", "grey", "灰", "灰色"],
];

/// The label of `labels` that `word` means by its color, when no label is named `word` itself: the one whose
/// name is the same color in another language.
fn by_color<'a>(word: &str, labels: &[&'a str]) -> Option<&'a str> {
    let lower = word.trim().trim_matches('"').trim().to_lowercase();
    if lower.is_empty() || labels.iter().any(|name| name.trim().to_lowercase() == lower) {
        return None;
    }
    let color = COLORS.iter().find(|names| names.contains(&lower.as_str()))?;
    labels
        .iter()
        .copied()
        .find(|name| color.contains(&name.trim().to_lowercase().as_str()))
}

/// `query` with each `label:` name that is a color word of another language than the label's own replaced by the
/// label's name (`labels`: Settings' labels' names). Expects ASCII syntax ([`ascii_syntax`]).
#[must_use]
pub fn label_names<'a>(query: &'a str, labels: &[&str]) -> Cow<'a, str> {
    let lower = query.to_lowercase();
    if !(lower.contains("label:") || lower.contains("lbl:")) || labels.is_empty() {
        return Cow::Borrowed(query);
    }
    let mut out = String::with_capacity(query.len());
    let mut changed = false;
    let mut term = String::new();
    let mut quoted = false;
    let mut flush = |term: &mut String, out: &mut String| {
        if term.is_empty() {
            return;
        }
        let (not, rest) = match term.strip_prefix('!') {
            Some(rest) => ("!", rest),
            None => ("", term.as_str()),
        };
        match rest.split_once(':') {
            Some((key, value)) if key.eq_ignore_ascii_case("label") || key.eq_ignore_ascii_case("lbl") => {
                let names: Vec<String> = value
                    .split(';')
                    .map(|name| match by_color(name, labels) {
                        // A color is a single word, so the name needs no quotes.
                        Some(label) => {
                            changed = true;
                            label.to_string()
                        }
                        None => name.to_string(),
                    })
                    .collect();
                out.push_str(not);
                out.push_str(key);
                out.push(':');
                out.push_str(&names.join(";"));
            }
            _ => out.push_str(term),
        }
        term.clear();
    };
    for ch in query.chars() {
        if ch == '"' {
            quoted = !quoted;
            term.push(ch);
        } else if !quoted && ch.is_whitespace() {
            flush(&mut term, &mut out);
            out.push(ch);
        } else {
            term.push(ch);
        }
    }
    flush(&mut term, &mut out);
    if changed { Cow::Owned(out) } else { Cow::Borrowed(query) }
}

/// What `query` means as typed on any keyboard: [`ascii_syntax`], then [`label_names`].
#[must_use]
pub fn as_meant<'a>(query: &'a str, labels: &[&str]) -> Cow<'a, str> {
    match ascii_syntax(query) {
        Cow::Borrowed(same) => label_names(same, labels),
        Cow::Owned(read) => Cow::Owned(label_names(&read, labels).into_owned()),
    }
}

/// The longest text that is read as another keyboard's, in characters: a longer one was hardly typed.
const LONGEST: usize = 64;
/// The most ways to read a text.
const MOST: usize = 4;

/// What `typed` would have been with another of the person's `keyboards` on: the same keys, as that one types them. For
/// when nothing is found for the text itself, which is never among them.
///
/// A keyboard is what each of its keys types, the keys in the same order for all of them. The one that is on comes
/// first, and the text was typed with the first that has all of it: `/` has a key of its own on the English keyboard,
/// and is Shift and L on the Arabic one. A text with a character that is on none of them reads as nothing else.
#[must_use]
pub fn readings(typed: &str, keyboards: &[Vec<String>]) -> Vec<String> {
    let mut readings = Vec::new();
    if typed.chars().nth(LONGEST).is_some() {
        return readings;
    }
    let mut ways = keyboards.iter().map(|keyboard| ways_to_type(typed, keyboard));
    let ways = ways.find(|ways| !ways.is_empty()).unwrap_or_default();
    for reading in ways.iter().flat_map(|keys| readings_of_keys(keys, keyboards)) {
        if !readings.contains(&reading) {
            readings.push(reading);
        }
    }
    readings.truncate(MOST);
    readings
}

/// The [`readings`] of keys that were pressed one after another, as what each of them typed. With the Arabic keyboard on,
/// لا is the B key, and ل and then ا are G and H: a text doesn't tell which it was.
#[must_use]
pub fn readings_of_keys(pressed: &[String], keyboards: &[Vec<String>]) -> Vec<String> {
    let has_all = |keyboard: &&Vec<String>| pressed.iter().all(|key| keyboard.contains(key));
    let Some(on) = keyboards.iter().find(has_all) else {
        return Vec::new();
    };
    let read_on = |other: &Vec<String>| -> Option<String> {
        let read = |key| {
            let (_, read) = on.iter().zip(other).find(|(typed, _)| *typed == key)?;
            // A key that types nothing by itself, as an accent does, is no letter of a text.
            (!read.is_empty()).then_some(read.as_str())
        };
        pressed.iter().map(read).collect()
    };
    let typed = pressed.concat();
    let readings = keyboards.iter().filter_map(read_on);
    readings.filter(|reading| *reading != typed).collect()
}

/// The ways to type `text` on `keyboard`, each as what its keys type one after another. A key can type two letters
/// which two other keys type as well (the Arabic لا), so there can be more than one: the longest keys come first.
fn ways_to_type(text: &str, keyboard: &[String]) -> Vec<Vec<String>> {
    let lengths: BTreeSet<usize> = keyboard.iter().map(String::len).filter(|&length| length > 0).collect();
    // The ways to type the rest from each place on, worked out from the end back, so that none is worked out twice.
    let mut from_here = vec![Vec::new(); text.len() + 1];
    from_here[text.len()].push(Vec::new());
    for (at, _) in text.char_indices().rev() {
        let keys = lengths.iter().rev().filter_map(|length| text.get(at..at + length));
        from_here[at] = keys
            .filter_map(|key| keyboard.iter().find(|typed| *typed == key))
            .flat_map(|key| {
                from_here[at + key.len()]
                    .iter()
                    .map(move |rest| [slice::from_ref(key), rest].concat())
            })
            .take(MOST)
            .collect();
    }
    from_here.swap_remove(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(query: &str) -> String {
        ascii_syntax(query).into_owned()
    }

    #[test]
    fn a_query_in_ascii_is_handed_back_as_it_is() {
        for query in [
            "",
            "report 2024",
            "ext:pdf size:>10mb",
            "label:red;orange !tag:old",
            "\"two words\" dm:7d",
        ] {
            assert!(matches!(ascii_syntax(query), Cow::Borrowed(_)), "{query}");
            assert!(
                matches!(as_meant(query, &["Red", "Orange"]), Cow::Borrowed(_)),
                "{query}"
            );
        }
    }

    #[test]
    fn a_chinese_keyboards_punctuation_is_read_as_the_syntax_it_stands_for() {
        // The colon after a key, the separators and the comparison signs of its value.
        assert_eq!(read("label：重要"), "label:重要");
        assert_eq!(read("ext：jpg；png"), "ext:jpg;png");
        assert_eq!(read("tag：工作，报告"), "tag:工作,报告");
        assert_eq!(read("size：》10mb"), "size:>10mb");
        assert_eq!(read("dm：《7d"), "dm:<7d");
        // Not, in front of a key.
        assert_eq!(read("！label：red"), "!label:red");
        assert_eq!(read("!has：comment"), "!has:comment");
        // Quotes keep a phrase; the ideographic space parts terms.
        assert_eq!(read("comment：“周五 之前”　ext：pdf"), "comment:\"周五 之前\" ext:pdf");
        // Full-width letters and digits: in the key, and in a value that is a number.
        assert_eq!(read("ｓｉｚｅ：＞１０ｍｂ"), "size:>10mb");
        assert_eq!(read("taken：２０２４"), "taken:2024");
    }

    #[test]
    fn words_to_look_for_stay_as_they_were_typed() {
        // No key before the colon: a name, which may hold any of these.
        assert_eq!(read("报告：终稿"), "报告：终稿");
        assert_eq!(read("会议纪要，第二版"), "会议纪要，第二版");
        assert_eq!(read("！重要"), "！重要");
        // A name's own full-width letters are not a number's.
        assert_eq!(read("tag：ＡＢＣ"), "tag:ＡＢＣ");
        assert_eq!(read("comment：１２３"), "comment:１２３");
        // Inside quotes a space doesn't end the term, so a filter's phrase stays whole.
        assert_eq!(read("label：“to read” x"), "label:\"to read\" x");
        // Mixed with ASCII filters, only what needs reading changes.
        assert_eq!(read("ext:pdf 发票 size：》1mb"), "ext:pdf 发票 size:>1mb");
    }

    #[test]
    fn a_label_is_found_by_its_color_in_either_language() {
        let english = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];
        assert_eq!(as_meant("label：红色", &english), "label:Red");
        assert_eq!(as_meant("label:红", &english), "label:Red");
        assert_eq!(as_meant("label:紅色;蓝", &english), "label:Red;Blue");
        assert_eq!(as_meant("!lbl:灰色 ext:pdf", &english), "!lbl:Gray ext:pdf");
        // Labels named in Chinese (an import from a Chinese XYplorer): the English word finds them.
        let chinese = ["红色", "橙色", "黄色", "绿色", "蓝色", "紫色", "天蓝色"];
        assert_eq!(as_meant("label:red", &chinese), "label:红色");
        assert_eq!(
            as_meant("label:Grey;green", &chinese),
            "label:Grey;绿色",
            "no gray label there: left alone"
        );
        // A label named that way wins over the color; a word that is no color is a name.
        let own = ["红", "Urgent"];
        assert_eq!(as_meant("label:红", &own), "label:红");
        assert_eq!(as_meant("label:urgent", &own), "label:urgent");
        assert_eq!(as_meant("label:重要", &english), "label:重要");
        // Only a label named by the color's word alone is that color's.
        assert_eq!(as_meant("label:红", &["Very red", "red"]), "label:red");
        assert_eq!(as_meant("label:蓝色", &["Sky blue", "blue"]), "label:blue");
        // Only label: is read this way.
        assert_eq!(as_meant("tag:红色 红色", &english), "tag:红色 红色");
    }

    /// A keyboard whose keys type `texts`, in the order of [`ENGLISH`], and the space bar.
    fn keyboard(texts: &str) -> Vec<String> {
        texts.split(' ').chain([" "]).map(str::to_string).collect()
    }

    // The last are the key beside the left Shift, and R and L with Shift.
    const ENGLISH: &str = "1 q w e r t y u i o p [ a s d f g h j k l ; ' \\ z x c v b n m , . / \\ R L";
    const ARABIC: &str = "1 ض ص ث ق ف غ ع ه خ ح ج ش س ي ب ل ا ت ن م ك ط \\ ئ ء ؤ ر لا ى ة و ز ظ \\ \u{64c} /";
    const RUSSIAN: &str = "1 й ц у к е н г ш щ з х ф ы в а п р о л д ж э \\ я ч с м и т ь б ю . \\ К Д";
    const HEBREW: &str = "1 / ' ק ר א ט ו ן ם פ ] ש ד ג כ ע י ח ל ך ף , \\ ז ס ב ה נ מ צ ת ץ . \\ R L";
    const GERMAN: &str = "1 q w e r t z u i o p ü a s d f g h j k l ö ä # y x c v b n m , . - < R L";

    #[test]
    fn a_text_typed_with_the_wrong_keyboard_on_is_read_as_the_other_types_its_keys() {
        for (other, meant, typed) in [
            (ARABIC, "settings", "سثففهىلس"),
            (ARABIC, "new report 1", "ىثص قثحخقف 1"),
            (RUSSIAN, "settings", "ыуеештпы"),
            (HEBREW, "settings", "דקאאןמעד"),
        ] {
            let keyboards = [keyboard(ENGLISH), keyboard(other)];
            assert_eq!(readings(typed, &keyboards), [meant]);
            assert_eq!(readings(meant, &keyboards), [typed], "the other way round");
        }
        // A capital is the same key, with Shift.
        assert_eq!(readings("Кузщке", &[keyboard(RUSSIAN), keyboard(ENGLISH)]), ["Report"]);
        // Y and Z are the other way round in German, whichever of the two was on.
        assert_eq!(readings("yip", &[keyboard(ENGLISH), keyboard(GERMAN)]), ["zip"]);
    }

    #[test]
    fn a_sign_is_the_key_of_the_keyboard_that_is_on() {
        let [english, arabic] = [ENGLISH, ARABIC].map(keyboard);
        let (on_english, on_arabic) = ([english.clone(), arabic.clone()], [arabic, english]);
        // The Arabic keyboard has `/` too, on L with Shift.
        assert_eq!(readings("/", &on_english), ["ظ"]);
        assert_eq!(readings("/", &on_arabic), ["L"]);
        assert_eq!(readings("[", &on_english), ["ج"]);
        // The one that is on has no such letters: the other one was on when they were typed.
        assert_eq!(readings("قثحخقف", &on_english), ["report"]);
        assert_eq!(readings("report", &on_arabic), ["قثحخقف"]);
    }

    #[test]
    fn a_text_is_read_on_each_of_the_other_keyboards() {
        let keyboards = [ENGLISH, ARABIC, RUSSIAN].map(keyboard);
        assert_eq!(readings("report", &keyboards), ["قثحخقف", "кузщке"]);
        assert_eq!(readings("кузщке", &keyboards), ["report", "قثحخقف"]);
    }

    #[test]
    fn one_key_can_type_what_two_others_type_as_well() {
        let keyboards = [keyboard(ENGLISH), keyboard(ARABIC)];
        // Lam-alef has a key of its own on the Arabic keyboard, B, and is Lam (G) and then Alef (H) too.
        assert_eq!(readings("لاخخن", &keyboards), ["book", "ghook"]);
        assert_eq!(readings("مهلاف", &keyboards), ["libt", "light"]);
        assert_eq!(readings("book", &keyboards), ["لاخخن"]);
        assert_eq!(readings("light", &keyboards), ["مهلاف"]);
        // The keys tell the two apart.
        let of_keys =
            |keys: &str| readings_of_keys(&keys.split(' ').map(str::to_string).collect::<Vec<_>>(), &keyboards);
        assert_eq!(of_keys("لا خ خ ن"), ["book"]);
        assert_eq!(of_keys("م ه ل ا ف"), ["light"]);
        assert_eq!(of_keys("ف 设"), [""; 0]);
        // Two keys that type the same are no two ways to read it.
        assert_eq!(
            readings("ىهلاف\\مهلاف", &keyboards),
            ["nibt\\libt", "nibt\\light", "night\\libt", "night\\light"]
        );
        // The keyboard that is on has no such key here, as the Persian one hasn't.
        let [english, arabic] = keyboards;
        let without = keyboard(&ARABIC.replace("لا", "ذ"));
        assert_eq!(readings("لا", &[without, arabic.clone(), english]), ["gh"]);
        // Both ways read the same on another keyboard that has it.
        let mut moved = arabic.clone();
        moved.swap(1, 2);
        assert_eq!(readings("صلا", &[arabic, moved]), ["ضلا"]);
    }

    #[test]
    fn what_no_other_keyboard_types_differently_reads_as_nothing_else() {
        let keyboards = [keyboard(ENGLISH), keyboard(ARABIC)];
        // What an input method makes of the keys is on none of them, and one such character is enough.
        for typed in ["设置", "report 设", "é", "", " ", "1 1"] {
            assert_eq!(readings(typed, &keyboards), [""; 0], "{typed}");
        }
        assert_eq!(readings("report", &[keyboard(ENGLISH), keyboard(ENGLISH)]), [""; 0]);
        assert_eq!(readings("report", &[]), [""; 0]);
        // A key that types nothing by itself, as an accent does, is no letter of a text.
        assert_eq!(
            readings("an", &[keyboard("a n"), vec!["ä".into(), String::new()]]),
            [""; 0]
        );
    }

    #[test]
    fn a_long_text_takes_no_longer_and_a_longer_one_is_not_read() {
        let keyboards = [ENGLISH, ARABIC, RUSSIAN].map(keyboard);
        // Two ways to read each pair: a try of all of them wouldn't come to an end.
        let pairs = "لا".repeat(LONGEST / 2);
        assert_eq!(readings(&pairs, &keyboards).len(), MOST);
        assert_eq!(readings(&pairs.replacen('ل', "é", 1), &keyboards), [""; 0]);
        assert_eq!(readings(&"r".repeat(LONGEST), &keyboards).len(), 2);
        assert_eq!(readings(&"r".repeat(LONGEST + 1), &keyboards), [""; 0]);
    }
}
