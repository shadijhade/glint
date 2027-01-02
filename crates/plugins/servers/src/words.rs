//! What Servers & Buckets says in other languages. An English sentence stands where it is said, and here only where it is another
//! for one than for many.

mod ar;
mod de;
mod en;
mod es;
mod he;
mod pl;
mod pt_br;
mod ru;
mod tr;
mod zh_cn;

use glint_plugin::words::{Language, Languages};

/// All languages that it has.
pub const LANGUAGES: Languages = &[
    Language {
        code: "en",
        words: en::WORDS,
    },
    Language {
        code: "ar",
        words: ar::WORDS,
    },
    Language {
        code: "de",
        words: de::WORDS,
    },
    Language {
        code: "es",
        words: es::WORDS,
    },
    Language {
        code: "he",
        words: he::WORDS,
    },
    Language {
        code: "pl",
        words: pl::WORDS,
    },
    Language {
        code: "pt-BR",
        words: pt_br::WORDS,
    },
    Language {
        code: "ru",
        words: ru::WORDS,
    },
    Language {
        code: "tr",
        words: tr::WORDS,
    },
    Language {
        code: "zh-CN",
        words: zh_cn::WORDS,
    },
];

#[cfg(test)]
mod tests {
    use super::LANGUAGES;
    use glint_plugin::test::words::wrong;
    use std::path::Path;

    #[test]
    fn every_language_has_every_sentence() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert_eq!(wrong(&source, LANGUAGES), [""; 0]);
    }
}
