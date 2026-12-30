//! The characters beyond ASCII in the natural order: what each of them adds to a name's key.
//!
//! They go by the weights that Windows gives them in the user's region, so names are in the order File Explorer has them
//! in: é with e, the Polish ą after a, and Chinese by pinyin where the region is China. Windows is asked about 256
//! characters at once, the first time that a name has one of them.

use super::{natural_key, number_into};
use glint_win::locale::{Locale, Setting};
use std::sync::{LazyLock, OnceLock};

/// How many rows of 256 characters Unicode has.
const ROWS: usize = 0x1100;

/// The start of what comes after all of ASCII, such as Greek, Arabic and Chinese.
const AFTER_ASCII: u8 = 0xEF;

/// Between an ASCII character and the weight of one that comes right after it. Whatever else can follow that character in
/// a key is lower.
const RIGHT_AFTER: u8 = 0xFF;

/// The letters of the user's region, as it was when a name first asked: a list that is sorted now and one from before
/// have the same order, also when the region is changed in between.
pub(super) fn of_the_region() -> &'static Letters {
    static LETTERS: LazyLock<Letters> = LazyLock::new(|| {
        let own = Locale::default();
        let name = own.setting(Setting::Name);
        Letters::new(name.map_or(own, |name| Locale::new(Some(&name))))
    });
    &LETTERS
}

/// What a character adds to a key.
#[derive(Clone, Copy)]
enum Part {
    /// The first so many of the bytes.
    Bytes([u8; 10], u8),
    /// A digit of a number.
    Digit {
        /// The ASCII digit for it.
        ascii: u8,
        /// The zero of its kind. Only digits of one kind that stand together are one number, as Windows reads them.
        zero: char,
    },
}

impl Part {
    const NOTHING: Self = Self::Bytes([0; 10], 0);

    /// `before` and then `bytes`, of which no weight has more than 8.
    fn of(before: &[u8], bytes: &[u8]) -> Self {
        let mut all = [0; 10];
        let mut length = 0;
        for (to, &from) in all.iter_mut().zip(before.iter().chain(bytes)) {
            *to = from;
            length += 1;
        }
        Self::Bytes(all, length)
    }
}

/// What the characters add to a key in one region.
pub(super) struct Letters {
    /// The region.
    locale: Locale,
    /// The weights of ASCII's characters and the characters, from the lightest. Capitals are left out.
    ascii: Vec<(Vec<u8>, u8)>,
    /// What all of Unicode's characters add, in rows of 256 by their codes.
    rows: Box<[OnceLock<Box<[Part]>>]>,
}

impl Letters {
    /// The letters of `locale`, none of them looked up yet.
    fn new(locale: Locale) -> Self {
        let mut ascii: Vec<(Vec<u8>, u8)> = (b' '..=b'~')
            .filter(|character| !character.is_ascii_uppercase())
            .filter_map(|character| Some((locale.weight(char::from(character)).ok()?, character)))
            .filter(|(weight, _)| !weight.is_empty())
            .collect();
        ascii.sort();
        Self {
            locale,
            ascii,
            rows: std::iter::repeat_with(OnceLock::new).take(ROWS).collect(),
        }
    }

    /// The key of `lower`, added to the end of `key`.
    pub(super) fn key_into(&self, lower: &str, key: &mut Vec<u8>) {
        // The number that is being read, and the zero of its digits.
        let (mut number, mut kind) = (Vec::new(), None);
        for character in lower.chars() {
            let part = self.part(character);
            let goes_on = matches!(part, Part::Digit { zero, .. } if kind == Some(zero));
            if !goes_on && kind.take().is_some() {
                number_into(&number, key);
                number.clear();
            }
            match part {
                Part::Bytes(bytes, length) => key.extend(bytes.iter().take(usize::from(length))),
                Part::Digit { ascii, zero } => {
                    number.push(ascii);
                    kind = Some(zero);
                }
            }
        }
        if kind.is_some() {
            number_into(&number, key);
        }
    }

    /// What `character` adds.
    fn part(&self, character: char) -> Part {
        let [_, plane, row, cell] = u32::from(character).to_be_bytes();
        let parts = self.rows[usize::from(u16::from_be_bytes([plane, row]))].get_or_init(|| {
            (0..=u8::MAX)
                .map(|cell| char::from_u32(u32::from_be_bytes([0, plane, row, cell])))
                .map(|character| character.map_or(Part::NOTHING, |character| self.asked(character)))
                .collect()
        });
        parts[usize::from(cell)]
    }

    /// What `character` adds, asked of Windows.
    fn asked(&self, character: char) -> Part {
        if let Ok(ascii) = u8::try_from(character)
            && ascii.is_ascii()
        {
            return if ascii.is_ascii_digit() {
                Part::Digit { ascii, zero: '0' }
            } else {
                Part::of(&[ascii.to_ascii_lowercase()], &[])
            };
        }
        let Ok(weight) = self.locale.weight(character) else {
            return Part::of(&[AFTER_ASCII], character.encode_utf8(&mut [0; 4]).as_bytes());
        };
        if let Some(text) = self.in_ascii(&weight) {
            return match text.as_bytes() {
                &[ascii @ b'0'..=b'9'] if let Some(zero) = self.zero_of(character, ascii) => {
                    Part::Digit { ascii, zero }
                }
                _ => Part::of(&[], &natural_key(&text)),
            };
        }
        let of = |ascii: u8| self.ascii.iter().find(|(_, character)| *character == ascii);
        let is_before = |ascii: u8| of(ascii).is_some_and(|(other, _)| weight < *other);
        if is_before(b'0') {
            // A sign: after ASCII's, and before the digits.
            Part::of(&[b'/', RIGHT_AFTER], &weight)
        } else if is_before(b'a') {
            // Such as ½ and ⑩: after the digits.
            Part::of(b"9", &weight)
        } else if of(b'a').is_some_and(|(a, _)| a.first() == weight.first()) {
            // A letter of the Latin alphabet: after the last of ASCII's that is before it.
            let mut letters = self
                .ascii
                .iter()
                .rev()
                .filter(|(_, letter)| letter.is_ascii_lowercase());
            let before = letters.find(|(other, _)| *other < weight);
            Part::of(&[before.map_or(b'z', |(_, letter)| *letter), RIGHT_AFTER], &weight)
        } else {
            Part::of(&[AFTER_ASCII], &weight)
        }
    }

    /// The ASCII characters that `weight` is the weight of: e for that of é, ss for that of ß, and nothing for that of a
    /// joiner. None for a character that ASCII has nothing for.
    fn in_ascii(&self, weight: &[u8]) -> Option<String> {
        let (mut rest, mut text) = (weight, String::new());
        while !rest.is_empty() {
            let (after, character) = self
                .ascii
                .iter()
                .find_map(|(weight, character)| Some((rest.strip_prefix(weight.as_slice())?, *character)))?;
            rest = after;
            text.push(char::from(character));
        }
        Some(text)
    }

    /// The zero of the digits that `character` is one of, where those make numbers together: ０ for １, and ٠ for ١. None
    /// for ² and ①, which stand alone. `ascii` is the ASCII digit for it.
    fn zero_of(&self, character: char, ascii: u8) -> Option<char> {
        let zero = char::from_u32(u32::from(character).checked_sub(u32::from(ascii - b'0'))?)?;
        let is_zero = self.in_ascii(&self.locale.weight(zero).ok()?)? == "0";
        is_zero.then_some(zero)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(locale: &str) -> Letters {
        Letters::new(Locale::new(Some(locale)))
    }

    fn key(letters: &Letters, name: &str) -> Vec<u8> {
        let mut key = Vec::new();
        letters.key_into(&name.to_lowercase(), &mut key);
        key
    }

    /// The names in `list` sorted by their keys in `locale`, ties by the name as written.
    fn sorted(locale: &str, list: &str) -> String {
        let letters = letters(locale);
        let mut names: Vec<&str> = list.split(' ').collect();
        names.sort_unstable();
        names.sort_by_key(|name| key(&letters, name));
        names.join(" ")
    }

    #[test]
    fn chinese_goes_by_pinyin_where_the_region_is_china() {
        // The folder of the report, in the order File Explorer has it in.
        let names = "生理期 失败与退步 时间花在哪里 世界不似预期 是谁拿60kg 死肌肉练太多 死肌肉勇闯cf 死腿快蹬啊 她的十月 \
                     谈不上任何坚持 推的练习 推推推 褪黑素起效果了 问就是累 我不觉得 我的肌肉 我觉得 我是真的 无奖竞猜 \
                     夕阳有诗情";
        assert_eq!(sorted("zh-CN", names), names);
        assert_ne!(sorted("en-US", names), names, "the order of the codes elsewhere");
        // By strokes, where that is the order chosen for China.
        assert_eq!(sorted("zh-CN", "一 啊"), "啊 一");
        assert_eq!(sorted("zh-CN_stroke", "啊 一"), "一 啊");
    }

    #[test]
    fn names_are_in_the_order_windows_has_them_in() {
        let names = "a ą ab az b c ć cz d e é ez f h i ı j l ł lz m o ö oz ø s ß ss st ś t z ż ź zz å ä æ 0 9 10 11 \
                     102 10² m2 m² m²a m2b ㎡ ٧ ١٢ ８ １３ 1０ x①② x3 α ω б я א ת ا أحمد احمد محمد あ が サ 一 丁 \
                     失败 生理期 第９话 第１０话 第十话 강 나 😀 📁 📁a a\u{200D}c a\u{301}d";
        for locale in [
            "en-US", "ar-SA", "de-DE", "es-ES", "he-IL", "pl-PL", "pt-BR", "ru-RU", "tr-TR", "zh-CN", "zh-TW", "ja-JP",
        ] {
            let (letters, windows) = (letters(locale), Locale::new(Some(locale)));
            let pairs = names.split(' ').flat_map(|a| names.split(' ').map(move |b| (a, b)));
            let others: Vec<_> = pairs
                .filter(|(a, b)| {
                    let theirs = windows.compare_base_numeric(a, b).expect("a known locale");
                    key(&letters, a).cmp(&key(&letters, b)) != theirs
                })
                .collect();
            assert_eq!(others, [], "in {locale}");
        }
    }

    #[test]
    fn signs_go_before_digits_and_wide_ones_with_asciis_own() {
        let names = "(2) （一） 、 “q” 【二】 0 ½ a ~ 一";
        assert_eq!(sorted("en-US", names), names);
        let letters = letters("en-US");
        assert_eq!(key(&letters, "（１）～"), key(&letters, "(1)~"));
    }

    #[test]
    fn a_name_in_ascii_has_the_same_key_here() {
        let letters = letters("pl-PL");
        for name in [
            "",
            "a",
            "file 010 (2)",
            "Read_Me[1].TXT",
            "99999999999999999999",
            "~$x",
            "a\u{1}b",
        ] {
            assert_eq!(key(&letters, name), natural_key(name), "{name:?}");
        }
    }

    #[test]
    fn where_windows_knows_no_order_the_codes_give_one() {
        let names = "a2 a10 z é ą 一 丁 😀";
        assert_eq!(sorted("xx-NOPE-1", names), names);
    }
}
