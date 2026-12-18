//! How the items of a list are numbered.

/// The alphabet that Word numbers lists with in Russian.
const RUSSIAN: &str = "абвгдежзиклмнопрстуфхцчшщыэюя";
const LATIN: &str = "abcdefghijklmnopqrstuvwxyz";

/// What an item's number is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Signs {
    #[default]
    Digits,
    /// At least two: 01, 02.
    TwoDigits,
    /// Letters of the alphabet given, in small letters or in capitals.
    Letters {
        alphabet: &'static str,
        are_capitals: bool,
    },
    Roman {
        are_capitals: bool,
    },
    /// 一, 二, 三.
    Chinese,
    /// Nothing at all.
    Nothing,
}

impl Signs {
    pub(super) const SMALL_LETTERS: Self = Self::Letters {
        alphabet: LATIN,
        are_capitals: false,
    };
    pub(super) const LETTERS: Self = Self::Letters {
        alphabet: LATIN,
        are_capitals: true,
    };
    pub(super) const SMALL_RUSSIAN: Self = Self::Letters {
        alphabet: RUSSIAN,
        are_capitals: false,
    };
    pub(super) const RUSSIAN: Self = Self::Letters {
        alphabet: RUSSIAN,
        are_capitals: true,
    };
    pub(super) const SMALL_ROMAN: Self = Self::Roman { are_capitals: false };
    pub(super) const ROMAN: Self = Self::Roman { are_capitals: true };

    /// How `number` is written. In digits, where it is none that these signs can write.
    pub(super) fn write(self, number: usize) -> String {
        let (written, are_capitals) = match self {
            Self::Digits => (None, false),
            Self::TwoDigits => (Some(format!("{number:02}")), false),
            Self::Letters { alphabet, are_capitals } => (letters(number, alphabet), are_capitals),
            Self::Roman { are_capitals } => (roman(number), are_capitals),
            Self::Chinese => (chinese(number), false),
            Self::Nothing => (Some(String::new()), false),
        };
        let written = written.unwrap_or_else(|| number.to_string());
        if are_capitals { written.to_uppercase() } else { written }
    }
}

/// a, b, c, and after z aa, bb, cc.
fn letters(number: usize, alphabet: &str) -> Option<String> {
    /// How often a letter is repeated at most.
    const MOST: usize = 5;
    let count = alphabet.chars().count();
    let before = number.checked_sub(1)?;
    let times = before / count + 1;
    let letter = alphabet.chars().nth(before % count)?;
    (times <= MOST).then(|| letter.to_string().repeat(times))
}

fn roman(number: usize) -> Option<String> {
    const SIGNS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if !(1..4000).contains(&number) {
        return None;
    }
    let mut left = number;
    let mut written = String::new();
    for (value, sign) in SIGNS {
        written.push_str(&sign.repeat(left / value));
        left %= value;
    }
    Some(written)
}

/// Up to 99, which is 九十九.
fn chinese(number: usize) -> Option<String> {
    const DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    let (tens, ones) = (number / 10, number % 10);
    match tens {
        0 if ones == 0 => None,
        0 => Some(DIGITS[ones].to_owned()),
        1 => Some(format!("十{}", DIGITS[ones])),
        2..=9 => Some(format!("{}十{}", DIGITS[tens], DIGITS[ones])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_written_in_the_signs_of_its_list() {
        let written = |signs: Signs, numbers: [usize; 4]| numbers.map(|number| signs.write(number)).join(" ");
        assert_eq!(written(Signs::Digits, [0, 1, 10, 4000]), "0 1 10 4000");
        assert_eq!(written(Signs::TwoDigits, [1, 9, 10, 100]), "01 09 10 100");
        assert_eq!(written(Signs::SMALL_LETTERS, [1, 26, 27, 53]), "a z aa aaa");
        assert_eq!(
            written(Signs::LETTERS, [2, 28, 0, usize::MAX]),
            format!("B BB 0 {}", usize::MAX)
        );
        assert_eq!(written(Signs::SMALL_ROMAN, [4, 9, 14, 1999]), "iv ix xiv mcmxcix");
        assert_eq!(written(Signs::ROMAN, [3, 40, 0, 4000]), "III XL 0 4000");
        // Without ё, й, ъ and ь.
        assert_eq!(written(Signs::SMALL_RUSSIAN, [1, 9, 10, 29]), "а и к я");
        assert_eq!(written(Signs::RUSSIAN, [26, 27, 28, 30]), "Ы Э Ю АА");
        assert_eq!(written(Signs::Chinese, [1, 10, 11, 20]), "一 十 十一 二十");
        assert_eq!(written(Signs::Chinese, [99, 100, 0, 35]), "九十九 100 0 三十五");
        assert_eq!(Signs::Nothing.write(7), "");
    }
}
