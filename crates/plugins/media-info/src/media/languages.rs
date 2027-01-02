//! What a language is called: by the short tag that the web has for it, whatever a container writes, and by its name in the
//! language that Glint speaks.

use glint_plugin::letters::trimmed;
use glint_plugin::now;
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use std::collections::HashMap;
use std::sync::LazyLock;

/// The names of languages, regions and scripts in each of Glint's languages, out of Unicode's common locale data, packed.
/// `[de]` begins those in German. Then each line has a tag and a name, and two say how they are put together: `*` a name with what
/// stands in brackets, and `+` two things in them.
const NAMES: &[u8] = include_bytes!("names/languages.z");

/// The tags of two letters for those of three, which have two kinds for some languages.
const SHORTER: [(&str, &str); 91] = [
    ("afr", "af"),
    ("alb", "sq"),
    ("sqi", "sq"),
    ("amh", "am"),
    ("ara", "ar"),
    ("arm", "hy"),
    ("hye", "hy"),
    ("aze", "az"),
    ("baq", "eu"),
    ("eus", "eu"),
    ("bel", "be"),
    ("ben", "bn"),
    ("bos", "bs"),
    ("bul", "bg"),
    ("bur", "my"),
    ("mya", "my"),
    ("cat", "ca"),
    ("chi", "zh"),
    ("zho", "zh"),
    ("hrv", "hr"),
    ("scr", "hr"),
    ("cze", "cs"),
    ("ces", "cs"),
    ("dan", "da"),
    ("dut", "nl"),
    ("nld", "nl"),
    ("eng", "en"),
    ("est", "et"),
    ("fin", "fi"),
    ("fre", "fr"),
    ("fra", "fr"),
    ("geo", "ka"),
    ("kat", "ka"),
    ("ger", "de"),
    ("deu", "de"),
    ("gre", "el"),
    ("ell", "el"),
    ("guj", "gu"),
    ("heb", "he"),
    ("hin", "hi"),
    ("hun", "hu"),
    ("ice", "is"),
    ("isl", "is"),
    ("ind", "id"),
    ("gle", "ga"),
    ("ita", "it"),
    ("jpn", "ja"),
    ("kan", "kn"),
    ("kaz", "kk"),
    ("khm", "km"),
    ("kor", "ko"),
    ("kur", "ku"),
    ("lav", "lv"),
    ("lit", "lt"),
    ("mac", "mk"),
    ("mkd", "mk"),
    ("may", "ms"),
    ("msa", "ms"),
    ("mal", "ml"),
    ("mar", "mr"),
    ("mon", "mn"),
    ("nep", "ne"),
    ("nor", "no"),
    ("nob", "nb"),
    ("nno", "nn"),
    ("per", "fa"),
    ("fas", "fa"),
    ("pol", "pl"),
    ("por", "pt"),
    ("pan", "pa"),
    ("rum", "ro"),
    ("ron", "ro"),
    ("rus", "ru"),
    ("srp", "sr"),
    ("scc", "sr"),
    ("sin", "si"),
    ("slo", "sk"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("spa", "es"),
    ("swa", "sw"),
    ("swe", "sv"),
    ("tgl", "tl"),
    ("tam", "ta"),
    ("tel", "te"),
    ("tha", "th"),
    ("tur", "tr"),
    ("ukr", "uk"),
    ("urd", "ur"),
    ("uzb", "uz"),
    ("vie", "vi"),
];

/// The tag of a language that a container writes as "eng", "ger", "zh-Hans" or "`pt_BR`". There is nothing for one that says that
/// nobody knows it.
#[must_use]
pub fn normalized(written: &str) -> Option<String> {
    let lower = trimmed(written).replace('_', "-").to_lowercase();
    if matches!(lower.as_str(), "und" | "zxx" | "mis" | "mul" | "none" | "unknown" | "") {
        return None;
    }
    let mut parts = lower.split('-');
    let first = parts.next().unwrap_or_default();
    let shorter = SHORTER
        .iter()
        .chain(&[("wel", "cy"), ("cym", "cy")])
        .find(|(long, _)| *long == first);
    let first = shorter.map_or(first, |(_, short)| *short);
    if !matches!(first.len(), 2 | 3) || !first.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return None;
    }
    let mut tag = first.to_owned();
    for part in parts {
        tag.push('-');
        match part.encode_utf16().count() {
            2 => tag.push_str(&part.to_uppercase()),
            4 => tag.push_str(&title(part)),
            _ => tag.push_str(part),
        }
    }
    Some(tag)
}

fn title(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// The same in capitals, for where there is little room: "EN", "ZH-CN".
#[must_use]
pub fn short(language: Option<&str>) -> Option<String> {
    Some(normalized(language?)?.to_uppercase())
}

/// A language that is written as three numbers of five bits, as MP4 has it.
#[must_use]
pub fn unpacked(packed: u16) -> Option<String> {
    let letter = |by: u16| u8::try_from(((packed >> by) & 0x1f) + 0x60).unwrap_or(0);
    let letters = [letter(10), letter(5), letter(0)];
    let is_word = letters.iter().all(u8::is_ascii_lowercase);
    is_word.then(|| normalized(&letters.map(char::from).iter().collect::<String>()))?
}

/// The names in one of Glint's languages, by their tags.
type Names = HashMap<String, String>;

static ALL: LazyLock<HashMap<String, Names>> = LazyLock::new(|| {
    let (mut all, mut own) = (HashMap::new(), None);
    for line in String::from_utf8_lossy(&unpack(NAMES, Wrapped::Zlib, MOST).bytes).lines() {
        if let Some(language) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            all.insert(language.to_owned(), Names::new());
            own = all.get_mut(language);
        } else if let Some((tag, name)) = line.split_once('\t')
            && let Some(own) = &mut own
        {
            own.insert(tag.to_owned(), name.to_owned());
        }
    }
    all
});

/// What a language is called in the one that Glint speaks: "Arabic", "Brazilian Portuguese", "Serbian (Latin, Serbia)". It is the
/// tag in capitals when it has no name.
#[must_use]
pub fn label(language: Option<&str>) -> Option<String> {
    let tag = normalized(language?)?;
    let app = now::app();
    let whole = app.language.split('-').next().unwrap_or_default();
    let names = [app.language.as_str(), whole, "en"]
        .into_iter()
        .find_map(|code| ALL.get(code));
    let name = names.and_then(|names| name_of(names, &tag));
    Some(name.unwrap_or_else(|| tag.to_uppercase()))
}

fn name_of(names: &Names, tag: &str) -> Option<String> {
    let mut parts = tag.split('-');
    let language = parts.next()?;
    let (mut script, mut region) = (None, None);
    for part in parts {
        let is_digits = part.bytes().all(|byte| byte.is_ascii_digit());
        let is_letters = part.bytes().all(|byte| byte.is_ascii_alphabetic());
        match part.len() {
            4 if is_letters && script.is_none() && region.is_none() => script = Some(part),
            2 if is_letters && region.is_none() => region = Some(part),
            3 if is_digits && region.is_none() => region = Some(part),
            _ => return None,
        }
    }
    // Some have a name of their own together with their region or their script: "Canadian French", "Traditional Chinese".
    let own = match (script, region) {
        (Some(one), None) | (None, Some(one)) => names.get(&format!("{language}-{one}")),
        _ => None,
    };
    if let Some(own) = own {
        return Some(own.clone());
    }
    // Where it is spoken says something, too, of one without a name.
    let code = (script.or(region).is_some()).then_some(language);
    let name = names.get(language).map(String::as_str).or(code)?;
    let called = |part: &str| names.get(part).map_or(part, String::as_str).to_owned();
    let both = names.get("+").map_or("{0}, {1}", String::as_str);
    let within = match (script.map(called), region.map(called)) {
        (Some(script), Some(region)) => both.replace("{0}", &script).replace("{1}", &region),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => return Some(name.to_owned()),
    };
    let whole = names.get("*").map_or("{0} ({1})", String::as_str);
    Some(whole.replace("{0}", name).replace("{1}", &within))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_plugin::now::{App, set_app};

    fn speaks(language: &str) {
        set_app(App {
            language: language.into(),
            ..App::default()
        });
    }

    #[test]
    fn a_language_has_one_tag_whatever_a_container_writes() {
        for (written, tag) in [
            ("eng", "en"),
            ("ger", "de"),
            ("DEU", "de"),
            (" zh_hans ", "zh-Hans"),
            ("pt-br", "pt-BR"),
            ("yue", "yue"),
            ("es-419", "es-419"),
        ] {
            assert_eq!(normalized(written).as_deref(), Some(tag), "{written}");
        }
        for written in ["und", "", "x", "english", "e1", "MUL"] {
            assert_eq!(normalized(written), None, "{written}");
        }
        assert_eq!(unpacked(0x15c7).as_deref(), Some("en"));
        assert_eq!(unpacked(0x55c4), None);
        assert_eq!(short(Some("pt-br")).as_deref(), Some("PT-BR"));
    }

    #[test]
    fn a_language_is_called_as_people_call_it() {
        for (app, tag, name) in [
            ("en", "deu", "German"),
            ("en", "pt-BR", "Brazilian Portuguese"),
            ("en", "zh-Hant-HK", "Chinese (Traditional, Hong Kong)"),
            ("en", "zh-Hans-CN", "Chinese (Simplified, China)"),
            ("en", "zh-Hant", "Traditional Chinese"),
            ("en", "fr-CA", "Canadian French"),
            ("uk", "ukr", "українська"),
            ("en", "my-MM", "Burmese (Myanmar [Burma])"),
            ("en", "xx", "XX"),
            ("en", "xx-BR", "xx (Brazil)"),
            ("en", "ewe", "Ewe"),
            ("en", "en-x-y", "EN-X-Y"),
            ("de", "ara", "Arabisch"),
            ("zh-CN", "sr-Latn-RS", "塞尔维亚语（拉丁文，塞尔维亚）"),
            ("ar", "eng", "الإنجليزية"),
            ("sv", "eng", "English"),
        ] {
            speaks(app);
            assert_eq!(label(Some(tag)).as_deref(), Some(name), "{app} {tag}");
        }
        assert_eq!(label(Some("und")), None);
    }
}
