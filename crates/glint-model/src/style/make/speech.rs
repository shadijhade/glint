//! What a person typed, taken apart into words that a table can be searched with, in any of the app's languages.
//!
//! Nothing here knows grammar. Capitals, accents and the marks over Arabic letters are taken off ([`folded`]), and a
//! table says which words it means by how they begin: `rain*` is also rainy and raining. Chinese puts no spaces between
//! its words, so each of its characters counts as one and a word of a table is a few of them in a row. German joins its
//! words, so one of them can say two things: a `Herbstwald` is an autumn and a forest.

/// The languages the words of a mood are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tongue {
    /// English.
    English,
    /// Arabic.
    Arabic,
    /// German.
    German,
    /// Spanish.
    Spanish,
    /// Polish.
    Polish,
    /// Portuguese.
    Portuguese,
    /// Russian.
    Russian,
    /// Turkish.
    Turkish,
    /// Chinese.
    Chinese,
    /// Hebrew.
    Hebrew,
}

impl Tongue {
    /// All of them, in the order the tables have their words in.
    pub(super) const ALL: [Self; 10] = [
        Self::English,
        Self::Arabic,
        Self::German,
        Self::Spanish,
        Self::Polish,
        Self::Portuguese,
        Self::Russian,
        Self::Turkish,
        Self::Chinese,
        Self::Hebrew,
    ];

    /// The small words of it: they join others, carry no mood, and stay small in a name.
    const fn small(self) -> &'static str {
        match self {
            Self::English => {
                "a an the of in on at and or for with to my your our his her its i me we is are by from as like it \
                 this that some but no not over under after before into through between & +"
            }
            Self::Arabic => "في من على و مع إلى عن يا أو ما هذا هذه تحت فوق بعد قبل بين &",
            Self::German => {
                "der die das den dem des ein eine einer einem einen eines und oder in im am an auf mit von vom zu zum \
                 zur für über unter mein meine meiner meines nach vor bei wie aus zwischen & +"
            }
            Self::Spanish => {
                "el la los las un una unos unas de del y e o en con para por mi mis tu tus su sus al a sobre bajo como \
                 sin entre & +"
            }
            Self::Polish => "w we na i a z ze do od o u po za dla nad pod mój moja moje mojej mojego jak przy & +",
            Self::Portuguese => {
                "o a os as um uma de do da dos das e em no na nos nas com para pelo pela meu minha ao à sobre sob \
                 como sem entre & +"
            }
            Self::Russian => {
                "в во на и с со к ко у о об по за из от до для над под мой моя моё мои моей моего как без & +"
            }
            Self::Turkish => "bir ve ile için de da ki bu benim gibi o & +",
            Self::Chinese => "的 和 在 与 與 我的 &",
            Self::Hebrew => {
                "של על עם את אל או אבל גם כמו בין מתחת מעל אחרי לפני ליד בתוך מתוך אני אתה אנחנו הוא היא שלי שלך \
                 שלנו שלו שלה לי לך לנו זה זאת זו הזה הזאת כל עד מן בלי ללא רק לא יש אין קצת מאוד ה ו ב ל מ כ ש \
                 & +"
            }
        }
    }

    /// The words of it that ask for a theme and don't say which.
    const fn asking(self) -> &'static str {
        match self {
            Self::English => {
                "theme themes look looks style styled vibe vibes aesthetic mode please make give want need something \
                 colors colours feel feeling inspired based would create i'd i'm"
            }
            Self::Arabic => "ثيم سمة مظهر نمط أريد ألوان",
            Self::German => "thema design stil bitte farben look mache mach möchte ich",
            Self::Spanish => "tema estilo colores quiero favor aspecto",
            Self::Polish => "motyw styl kolory proszę chcę",
            Self::Portuguese => "tema estilo cores quero favor visual",
            Self::Russian => "тема тему стиль стиле цвета хочу пожалуйста",
            Self::Turkish => "tema teması stil renkler lütfen istiyorum",
            Self::Chinese => "主题 主題 风格 風格 我想要",
            Self::Hebrew => {
                "ערכת ערכה ערכות נושא נושאים עיצוב עיצובים סגנון בסגנון צבע צבעים בצבע בצבעים בצבעי גוון גוונים \
                 בגוון בגווני מראה לוק מצב אווירה אווירת באווירת וייב תחושה תחושת אסתטיקה רוצה בא בבקשה תן תני \
                 תעשה תעשי תכין תכיני תעצב תעצבי צור משהו צריך צריכה בהשראת"
            }
        }
    }

    /// What it writes at the front of a word though it is one by itself: the, and, with, for, as.
    const fn before(self) -> &'static [&'static str] {
        match self {
            Self::Arabic => &["ال", "وال", "بال", "كال", "فال", "لل", "و", "ب", "ل"],
            Self::Hebrew => &[
                "וכשה", "כשה", "ושה", "ומה", "וכש", "וה", "וב", "ול", "ומ", "וכ", "וש", "שה", "שב", "מה", "כש", "ה",
                "ו", "ב", "ל", "מ", "כ", "ש",
            ],
            _ => &[],
        }
    }

    /// Whether `word`, which is [`folded`], only joins others in it or asks for a theme.
    pub(super) fn has_no_use_for(self, word: &str) -> bool {
        let listed = self.small().split(' ').chain(self.asking().split(' '));
        listed.map(folded).any(|one| one == word)
    }

    /// Whether more than one of something ends in an s.
    const fn adds_an_s(self) -> bool {
        matches!(self, Self::English | Self::German | Self::Spanish | Self::Portuguese)
    }

    /// Whether every word of a name but the small ones begins with a capital.
    const fn has_many_capitals(self) -> bool {
        matches!(self, Self::English | Self::German | Self::Turkish)
    }
}

/// A word that was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word {
    /// As it was typed, without what stands around it.
    typed: String,
    /// In small letters and without accents, as tables are searched for it.
    plain: String,
    /// What stands between it and the word before it. Nothing in Chinese.
    before: Option<char>,
    /// Whether a comma, a full stop or the like comes after it.
    ends: bool,
}

impl Word {
    /// The word that was `typed` with `before` in front of it.
    fn new(typed: &str, before: Option<char>) -> Self {
        Self {
            typed: typed.to_owned(),
            plain: folded(typed),
            before,
            ends: false,
        }
    }

    /// Whether it is an emoji.
    fn is_emoji(&self) -> bool {
        self.typed.starts_with(
            |letter: char| matches!(letter, '\u{2600}'..='\u{27bf}' | '\u{2b50}' | '\u{1f1e6}'..='\u{1faff}'),
        )
    }
}

/// Which end of a word a table names, where it doesn't name all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// It begins so.
    First,
    /// It ends so.
    Last,
}

/// Where a word of a table was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hit {
    /// The word it begins at.
    pub at: usize,
    /// How many words it is.
    pub many: usize,
    /// How many letters of them the table names: the more there are, the surer it is what was meant.
    pub letters: usize,
    /// Which end of a word it is.
    end: Option<End>,
    /// How many letters of that word it leaves to the other end.
    left: usize,
}

impl Hit {
    /// Whether the table names all of what was typed there, and not only an end of it.
    pub(super) const fn is_whole(&self) -> bool {
        self.end.is_none() || self.left == 0
    }

    /// Whether the word at `at` is a part of it.
    pub(super) const fn covers(&self, at: usize) -> bool {
        self.at <= at && at < self.at + self.many
    }

    /// Whether it and `other` can both be meant: they are different words, or the two ends of one.
    pub(super) fn goes_with(&self, other: &Self) -> bool {
        let is_beside = self.at + self.many <= other.at || other.at + other.many <= self.at;
        let has_both_ends = self.end.is_some() && other.end.is_some() && self.end != other.end;
        is_beside || has_both_ends && other.letters <= self.left
    }
}

/// What was typed, word by word.
#[derive(Debug, Clone, Default)]
pub(super) struct Speech {
    /// Its words, in their order.
    words: Vec<Word>,
}

impl Speech {
    /// `text` in words, as far as anybody describes a theme: somebody may paste a book.
    pub(super) fn of(text: &str) -> Self {
        /// How many letters are read.
        const READ: usize = 300;
        let mut words: Vec<Word> = Vec::new();
        let (mut typed, mut before) = (String::new(), Some(' '));
        // The space at the end ends the last word.
        let letters = text.chars().filter(|letter| !is_unseen(*letter)).take(READ);
        for letter in letters.chain([' ']) {
            let is_alone = stands_alone(letter);
            let is_between = letter.is_whitespace() || is_mark(letter) || "_-–—־\"“”„«»()[]{}#*".contains(letter);
            if !is_alone && !is_between {
                typed.push(letter);
                continue;
            }
            let last = typed.trim_matches(['\'', '’', '`']);
            if !last.is_empty() {
                words.push(Word::new(last, before));
                before = None;
            }
            typed.clear();
            if is_alone {
                words.push(Word::new(letter.encode_utf8(&mut [0; 4]), before));
                before = None;
            } else {
                before = Some(if letter == '-' { '-' } else { ' ' });
                if let Some(last) = words.last_mut().filter(|_| is_mark(letter)) {
                    last.ends = true;
                }
            }
        }
        Self { words }
    }

    /// The first emoji in it, as a picture is asked for.
    pub(super) fn emoji(&self) -> Option<String> {
        let word = self.words.iter().find(|word| word.is_emoji())?;
        let is_a_sign_too = word
            .typed
            .chars()
            .any(|letter| matches!(letter, '\u{2600}'..='\u{27bf}'));
        Some(if is_a_sign_too {
            format!("{}\u{fe0f}", word.typed)
        } else {
            word.typed.clone()
        })
    }

    /// How many words it is.
    pub(super) const fn len(&self) -> usize {
        self.words.len()
    }

    /// Where the words are that `listed` names, a list of `tongue` with spaces between them that was [`folded`].
    ///
    /// A star stands for whatever comes before or after, and an underscore joins what are two words or more.
    pub(super) fn find(&self, listed: &str, tongue: Tongue) -> Vec<Hit> {
        let mut hits = Vec::new();
        for named in listed.split(' ').filter(|named| !named.is_empty()) {
            for at in 0..self.words.len() {
                let Some(many) = self.runs(named, at, tongue) else {
                    continue;
                };
                let end = match (named.starts_with('*'), named.ends_with('*')) {
                    (true, false) => Some(End::Last),
                    (false, true) => Some(End::First),
                    _ => None,
                };
                let letters = named.chars().filter(|letter| !matches!(letter, '*' | '_')).count();
                let said = self.words.iter().skip(at).take(many);
                let all: usize = said.map(|word| word.plain.chars().count()).sum();
                hits.push(Hit {
                    at,
                    many,
                    letters,
                    end: end.filter(|_| many == 1),
                    left: all.saturating_sub(letters),
                });
            }
        }
        hits
    }

    /// How many of its words from the one at `at` on are what `named` means in `tongue`. None where they aren't.
    fn runs(&self, named: &str, at: usize, tongue: Tongue) -> Option<usize> {
        let words = self.words.get(at..)?;
        if tongue != Tongue::Chinese {
            let many = named.split('_').count();
            let mut pairs = words.get(..many)?.iter().zip(named.split('_'));
            return pairs
                .all(|(word, part)| is_said(part, &word.plain, tongue))
                .then_some(many);
        }
        let mut left = named;
        for (many, word) in (1..).zip(words) {
            left = left.strip_prefix(&*word.plain)?;
            if left.is_empty() {
                return Some(many);
            }
        }
        None
    }

    /// What was typed where `hit` is, in small letters: `mom` out of `Mom's kitchen`. None where that is no word but an
    /// emoji.
    pub(super) fn typed(&self, hit: &Hit) -> Option<String> {
        let words = self.words.iter().skip(hit.at).take(hit.many);
        let typed: Vec<String> = words
            .filter(|word| !word.is_emoji())
            .map(|word| owner(&word.typed.to_lowercase()).to_owned())
            .collect();
        (typed.len() == hit.many).then(|| typed.join(" "))
    }

    /// Which of its words are one of `listed`, letter by letter.
    fn marked(&self, listed: &str) -> Vec<bool> {
        let listed: Vec<String> = listed.split_whitespace().map(folded).collect();
        self.words.iter().map(|word| listed.contains(&word.plain)).collect()
    }

    /// Which of its words are the small ones of `tongue`.
    pub(super) fn small(&self, tongue: Tongue) -> Vec<bool> {
        self.marked(tongue.small())
    }

    /// Which of its words are neither small ones of `tongue` nor only ask for a theme.
    fn telling(&self, tongue: Tongue) -> Vec<bool> {
        let asking = self.marked(tongue.asking());
        self.small(tongue)
            .iter()
            .zip(asking)
            .map(|(is_small, is_asking)| !is_small && !is_asking)
            .collect()
    }

    /// The language most of it is in, by its letters, by the small words of each language, and by what was `found` in
    /// the words of a table: where two know as many of its words, the one that names more of their letters.
    pub(super) fn tongue(&self, found: &[(Tongue, Hit)]) -> Tongue {
        let has = |is_its: fn(char) -> bool| self.words.iter().any(|word| word.plain.chars().any(is_its));
        if has(|letter| ('\u{400}'..='\u{52f}').contains(&letter)) {
            return Tongue::Russian;
        }
        if has(|letter| ('\u{600}'..='\u{6ff}').contains(&letter)) {
            return Tongue::Arabic;
        }
        if has(|letter| ('\u{5d0}'..='\u{5ea}').contains(&letter)) {
            return Tongue::Hebrew;
        }
        if has(is_chinese) {
            return Tongue::Chinese;
        }
        let known = |tongue: Tongue| {
            let named = |at: usize| {
                let hits = found.iter().filter(|(own, hit)| *own == tongue && hit.covers(at));
                hits.map(|(_, hit)| hit.letters).max()
            };
            let words = self.telling(tongue).into_iter().enumerate();
            words.fold((0, 0), |(words, letters), (at, is_telling)| match named(at) {
                Some(named) => (words + 1, letters + named),
                None => (words + usize::from(!is_telling), letters),
            })
        };
        let mut best = (Tongue::English, (0, 0));
        for tongue in Tongue::ALL {
            let own = known(tongue);
            if own > best.1 {
                best = (tongue, own);
            }
        }
        best.0
    }

    /// What it says without the words that carry nothing, the same however it is written: what a seed is made of.
    pub(super) fn gist(&self, tongue: Tongue) -> String {
        let words = self.words.iter().zip(self.telling(tongue));
        let telling: Vec<&str> = words
            .filter(|(_, is_telling)| *is_telling)
            .map(|(word, _)| &*word.plain)
            .collect();
        telling.join(" ")
    }

    /// What was typed, as the name of a theme is written in `tongue`: `Coffee` out of `make me a coffee theme`. None
    /// where it is a list or a whole sentence, or longer than `longest` letters.
    pub(super) fn title(&self, tongue: Tongue, longest: usize) -> Option<String> {
        /// The most spaces in a name.
        const SPACES: usize = 5;
        /// The most words in it that say something.
        const TELLING: usize = 4;
        /// What a name can begin with though it is small: my grandmother's garden, the last train.
        const FIRST: &str = "the my our over under after before no los las el la mein meine mój moja moje meu minha \
                             мой моя моё benim bir אחרי לפני מעל מתחת בלי";
        let telling: Vec<bool> = self
            .words
            .iter()
            .zip(self.telling(tongue))
            .map(|(word, is_telling)| is_telling && !word.is_emoji())
            .collect();
        let first = telling.iter().position(|is_telling| *is_telling)?;
        let last = telling.iter().rposition(|is_telling| *is_telling)?;
        let asks = self.marked(tongue.asking());
        let begins_small = !asks.contains(&true) && self.marked(FIRST).first() == Some(&true);
        let first = if begins_small { 0 } else { first };
        let words = self.words.get(first..=last)?;
        let spaces = words.iter().skip(1).filter(|word| word.before.is_some()).count();
        let is_cut = words.iter().rev().skip(1).any(|word| word.ends);
        let is_long = spaces > SPACES || telling.iter().filter(|is_telling| **is_telling).count() > TELLING;
        if is_cut || is_long || asks.get(first..=last)?.contains(&true) {
            return None;
        }
        let mut name = String::new();
        for (word, is_telling) in words.iter().zip(telling.get(first..)?) {
            let is_first = name.is_empty();
            if !is_first {
                name.extend(word.before);
            }
            if is_first || (*is_telling && tongue.has_many_capitals()) {
                name.push_str(&capital(&word.typed, tongue));
            } else {
                name.push_str(&word.typed);
            }
        }
        (name.chars().count() <= longest && name.chars().any(char::is_alphanumeric)).then_some(name)
    }
}

/// Whether nothing of `letter` is seen: what tells an emoji how to be drawn, and what sets the way letters run.
const fn is_unseen(letter: char) -> bool {
    matches!(
        letter,
        '\u{fe00}'..='\u{fe0f}' | '\u{200b}'..='\u{200f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{2060}' | '\u{feff}'
    )
}

/// Whether `letter` ends what comes before it.
pub(super) fn is_mark(letter: char) -> bool {
    ",;:.!?/|،؛؟。，、！？；：…\n".contains(letter)
}

/// Whether `letter` is of Chinese, or of Japanese.
const fn is_chinese(letter: char) -> bool {
    matches!(letter, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}')
}

/// Whether `letter` is a word by itself: those of Chinese, and emoji.
const fn stands_alone(letter: char) -> bool {
    is_chinese(letter) || matches!(letter, '\u{2600}'..='\u{27bf}' | '\u{2b50}' | '\u{1f300}'..='\u{1faff}')
}

/// Whether `said` is what `named` means in `tongue`.
fn is_said(named: &str, said: &str, tongue: Tongue) -> bool {
    // A shorter rest is a part of another word. In Hebrew the sea, a tree and a heart have two letters.
    let least = if tongue == Tongue::Hebrew { 2 } else { 3 };
    let mut rests = tongue.before().iter().filter_map(|before| said.strip_prefix(before));
    is_like(named, said, tongue) || rests.any(|rest| rest.chars().count() >= least && is_like(named, rest, tongue))
}

/// Whether `said` is `named` in `tongue`, which can have a star for more letters at either end.
fn is_like(named: &str, said: &str, tongue: Tongue) -> bool {
    match (named.strip_prefix('*'), named.strip_suffix('*')) {
        (Some(ends), None) => said.ends_with(ends),
        (None, Some(begins)) => said.starts_with(begins),
        (Some(_), Some(_)) => said.contains(named.trim_matches('*')),
        // One of them or more, or what belongs to it.
        (None, None) if tongue.adds_an_s() => {
            [Some(said), said.strip_suffix('s'), said.strip_suffix("'s")].contains(&Some(named))
        }
        (None, None) => said == named,
    }
}

/// `word` without the end that says whose something is. The 80's stay what they are.
fn owner(word: &str) -> &str {
    let owner = word.strip_suffix("'s").or_else(|| word.strip_suffix("’s"));
    owner
        .filter(|owner| owner.chars().all(char::is_alphabetic))
        .unwrap_or(word)
}

/// `word` with a capital in front. As it is, where it has one or its letters know none.
fn capital(word: &str, tongue: Tongue) -> String {
    let mut letters = word.chars();
    let mut large = String::with_capacity(word.len() + 1);
    match letters.next() {
        Some('i') if tongue == Tongue::Turkish => large.push('İ'),
        Some(first) => large.extend(first.to_uppercase()),
        None => {}
    }
    large.push_str(letters.as_str());
    large
}

/// `text` in small letters, without accents and without the marks and the seats of Arabic letters, so that a word is
/// found however it is written. A Hebrew letter that ends a word is as it is elsewhere in one.
pub(in crate::style) fn folded(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for letter in text.chars().flat_map(char::to_lowercase) {
        let own = match letter {
            // Accents that stand by themselves, the marks of vowels, and what only makes a word longer.
            '\u{300}'..='\u{36f}'
            | '\u{64b}'..='\u{65f}'
            | '\u{670}'
            | '\u{640}'
            | '\u{591}'..='\u{5bd}'
            | '\u{5bf}'
            | '\u{5c1}'
            | '\u{5c2}'
            | '\u{5c4}'
            | '\u{5c5}'
            | '\u{5c7}' => continue,
            'à'..='å' | 'ą' | 'ă' | 'ā' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ę' | 'ē' | 'ě' => 'e',
            'ì'..='ï' | 'ı' | 'ī' => 'i',
            'ñ' | 'ń' => 'n',
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ł' => 'l',
            'ś' | 'ş' | 'š' | 'ș' => 's',
            'ź' | 'ż' | 'ž' => 'z',
            'ğ' => 'g',
            'ё' => 'е',
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' | 'ئ' => 'ي',
            'ؤ' => 'و',
            'ة' => 'ه',
            'ך' => 'כ',
            'ם' => 'מ',
            'ן' => 'נ',
            'ף' => 'פ',
            'ץ' => 'צ',
            '’' | '׳' => '\'',
            'ß' => {
                plain.push('s');
                's'
            }
            other => other,
        };
        plain.push(own);
    }
    plain
}
