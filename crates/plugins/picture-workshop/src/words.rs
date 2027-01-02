//! What Picture Workshop says in other languages. An English sentence stands where it is said, and here only where it is another for one
//! than for many.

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
