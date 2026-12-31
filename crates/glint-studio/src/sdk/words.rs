//! The studio's sentences in the interface's language. They are in Glint's own catalogs (`locales/<code>.po`), which
//! `glint_model::i18n` reads: the English sentence is the key, as everywhere in Glint.

use glint_model::i18n;

/// `text` in the interface's language, with its `{name}` parts filled from `vars`. [`crate::t`] writes that shorter.
#[must_use]
pub fn said(text: &str, vars: &[(&str, String)]) -> String {
    let vars: Vec<(&str, &str)> = vars.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::t(i18n::current(), text, &vars).into_owned()
}

/// A sentence in the interface's language: `t!("Text")`, or `t!("{n} of {all}", n = 2, all = 5)`. The values need
/// only `ToString`. English is the key: `node scripts/i18n.mjs update` finds every one of them.
#[macro_export]
macro_rules! t {
    ($text:expr) => {
        $crate::sdk::words::said($text, &[])
    };
    ($text:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::sdk::words::said($text, &[$((stringify!($name), ($value).to_string())),+])
    };
}

#[cfg(test)]
mod tests {
    use glint_model::i18n::{Language, speaking};

    #[test]
    fn a_sentence_is_said_with_what_it_is_about() {
        speaking(Language::En, || {
            assert_eq!(t!("Theme Studio"), "Theme Studio");
            assert_eq!(t!("{n} of {all}", n = 2, all = 5), "2 of 5");
        });
    }
}
