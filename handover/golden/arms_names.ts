// The names that the golden files of the coats of arms are made for: as people write them in many scripts, written
// oddly, and thrown with dice.

const AT = "studio/making";
const { dice } = await import(`${AT}/chance.ts`);

/** Names as people have them, in the scripts of the world. */
export const REAL: readonly string[] = [
    // English and what is near it.
    "Ada Lovelace", "Alan Turing", "Grace Hopper", "John Smith", "Mary O'Neill", "Jean-Luc Picard", "McDonald",
    "van der Berg", "de la Cruz", "Zoë Müller", "zoe muller", "Anne-Marie St. John", "Dr. Strangelove", "O’Connor",
    "Smith", "smith", "SMITH", "Jones", "Taylor", "Brown", "Williams", "Wilson", "Johnson", "Davies", "Robinson",
    "Wright", "Thompson", "Evans", "Walker", "White", "Roberts", "Green", "Hall", "Wood", "Jackson", "Clarke",
    // German, French, Spanish, Portuguese, Italian.
    "Jürgen Müller", "Björn Straße", "Günther Weiß", "Käthe Schröder", "Österreicher", "Übermut Ärger",
    "François Lefèvre", "Élodie Brûlé", "Noël Çelik", "Anaïs Œuvrard", "Hélène D'Aubigné", "L'Hôpital",
    "José Núñez", "María Peña", "João Conceição", "Íñigo Montoya", "Añasco", "Antônio Gonçalves", "Niccolò Paganini",
    "Caterina de' Medici", "Giuseppe Garibaldi", "Lucía Fernández", "Benoît Mandelbrot", "Schrödinger",
    // The north and the east of Europe.
    "Åsa Öberg", "Søren Kierkegaard", "Þórður Æsir", "Guðrún Ósvífursdóttir", "Ægir Ørsted", "Väinö Linna",
    "Łukasz Żółć", "Wisława Szymborska", "Václav Dvořák", "Ľubomír Šťastný", "Erdős Pál", "Ștefan Țăran",
    "Jānis Bērziņš", "Žydrūnas Šarūnas", "Đorđe Đoković", "Kaarlo Ståhlberg", "Ülo Tõnisson", "Ödön von Horváth",
    "Gábor Dénes", "Mihály Csíkszentmihályi", "Zbigniew Brzeziński", "Jiří Trnka", "Božena Němcová",
    // Turkish and its neighbours.
    "İbrahim Işık", "Şule Çağrı", "Gülşah Öztürk", "IŞIK", "ığdır", "İstanbul", "ISTANBUL", "istanbul", "ıstanbul",
    "Əli Həsənov", "Oʻzbek Gʻafur",
    // Vietnamese and others that have many marks.
    "Nguyễn Thị Minh Khai", "Trần Hưng Đạo", "Phạm Văn Đồng", "Hồ Chí Minh", "Lê Lợi", "Hawaiʻi Kalākaua",
    "Te Rauparaha Māori", "Ngũgĩ wa Thiong'o", "Sinéad Ó Briain", "Llŷr ap Gwilym", "Ḥasan ibn ʿAlī", "Ṣalāḥ ad-Dīn",
    "Yorùbá Ọlọ́run", "Ɓaɗa Ƙofa", "Ŋmani Ɛwe",
    // Cyrillic.
    "Анна Каренина", "Фёдор Достоевский", "Ёжик Йод", "Тарас Шевченко", "Їжак Ґудзик", "Ђорђе Петровић",
    "Љубица Њњ", "Қазақ Әлем", "Александр Пушкин", "АЛЕКСАНДР ПУШКИН", "Лев Толстой", "Марина Цветаева",
    "Юрій Гагарін", "Иван Иванович Иванов", "Ѳеодоръ Ѵ", "Чыңгыз Айтматов",
    // Greek.
    "Οδυσσέας Ελύτης", "ΟΔΥΣΣΕΑΣ ΕΛΥΤΗΣ", "Σωκράτης", "ΣΩΚΡΑΤΗΣ", "Άγιος Νικόλαος", "ἀρχὴ λόγος", "Σ", "ΑΣ ΣΑ ΑΣΑ",
    "ς", "Όμηρος", "ΌΜΗΡΟΣ", "Ἀριστοτέλης", "ΦΙΛΟΣΟΦΟΣ.", "ΟΔΟΣ ΟΔΟΣ", "ᾼδης ᾳ ῼ", "Μαρία Κάλλας",
    // Arabic, Persian, Urdu, Hebrew.
    "محمد علي", "مُحَمَّد", "فاطمة الزهراء", "عبد الله", "کیان پارسا", "أحمد شوقي", "إبراهيم", "آمنة", "ٱلرَّحْمَٰن",
    "نجيب محفوظ", "علامہ اقبال", "دوست محمد", "דוד בן גוריון", "שָׁלוֹם עֲלֵיכֶם", "יְהוּדָה", "רחל המשוררת",
    "עִבְרִית", "חיים נחמן ביאליק", "ירושלים", "ײַדיש",
    // The scripts of India.
    "राम कृष्ण", "हिन्दी", "क़िला ज़मीन", "सत्यजित राय", "महात्मा गांधी", "বাংলা নাম", "রবীন্দ্রনাথ ঠাকুর",
    "தமிழ் பெயர்", "తెలుగు పేరు", "ಕನ್ನಡ ಹೆಸರು", "മലയാളം പേര്", "ગુજરાતી નામ", "ਪੰਜਾਬੀ ਨਾਮ", "සිංහල නම", "ଓଡ଼ିଆ",
    // The south-east of Asia.
    "สมชาย ใจดี", "น้ำ ทำ", "ພາສາລາວ", "မြန်မာ အမည်", "ខ្មែរ ឈ្មោះ", "བོད་ཡིག",
    // Chinese, Japanese, Korean.
    "王小明", "李白", "杜甫", "孫中山", "山田太郎", "やまだ たろう", "ヤマダ タロウ", "がぎぐげご ぱぴぷぺぽ",
    "ガギグゲゴ パピプペポ ヴ", "髙橋 﨑", "東京 太郎", "김철수", "박 지성", "한글 이름", "이순신", "세종대왕", "〇一二三",
    // Other scripts.
    "ქართული სახელი", "Հայերեն Անուն", "ՀԱՅԵՐԵՆ", "አማርኛ ስም", "ᏣᎳᎩ ᎦᏬᏂᎯᏍᏗ", "ᐃᓄᒃᑎᑐᑦ", "ⵜⴰⵎⴰⵣⵉⵖⵜ", "ދިވެހި",
    "ܣܘܪܝܝܐ", "ᠮᠣᠩᠭᠣᠯ", "ꦗꦮ", "ߒߞߏ",
];

/** Names that are written oddly: capitals, blanks, letters that are made of others, signs and pictures. */
export const ODD: readonly string[] = [
    // Blanks of all kinds, around a name and in it.
    "  Ada\tLovelace  ", "Ada\u00a0Lovelace", "Ada\u2003\u2009Lovelace", "\ufeffAda Lovelace", "Ada\u200bLovelace",
    "Ada\u2028Lovelace\u2029", "Ada\nLovelace\r\n", "Ada\u000bLovelace\u000c", "Ada\u1680Lovelace",
    "Ada\u205fLovelace\u202f", "\u180eAda Lovelace", "Ada\u0085Lovelace", "\u2000\u2001\u2002\u2003\u2004\u2005\u2006",
    "a\u2007b\u2008c\u2009d\u200ae", "Ada\u3000Lovelace", "  ZOË   MÜLLER ", "Zoe\u0308 Mu\u0308ller", "ADA   LOVELACE",
    "aDa lOvElAcE", " a ", "a  b", "\ta\t\tb\t", "Ada\u200c\u200dLovelace", "Ada\u2060Lovelace", "Ada\u00adLovelace",
    "", " ", "\t\n", "   \u00a0  ", "\u3000", "\ufeff",
    // What becomes a blank and a mark when it is taken apart.
    "\u00a8", "a\u00a8b", "\u00b4x\u00b8", "\u00af\u02d8\u02d9\u02da\u02db\u02dc\u02dd", "a\u2017b", "\u203ea",
    "\u309b\u309c", "\u0384\u0385", "\u1fbd\u1fbf\u1fc0\u1fc1", "\u2002a\u2003", "x\u037ay",
    // Letters that are made of others.
    "\ufb01\ufb02 \ufb00 \ufb03 \ufb04 \ufb05 \ufb06", "\ufb01ona \ufb02ynn", "\u01c4 \u01c5 \u01c6 \u0133 \u0132 \u0149 \u017f",
    "\u1e9e \u00df Stra\u00dfe STRASSE", "\u0390 \u03b0 \u01f0 \u1e96", "\u2126 \u212a \u212b \u00b5 \u03bc",
    "\u2122 \u2120 \u2121 \u213b", "\u2474 \u2488 \u2460 \u24b6 \u24d0", "\u2026 \u2025 \u203c \u2047", "\u00aa \u00ba \u00b2 \u00b3 \u00b9",
    "\u00bd \u2153 \u215b x\u00b2 H\u2082O", "\u2116 5 \u2103 \u2109", "\u337f \u3314 \u3300 \u33a1", "\u32d0 \u3200 \u3260 \u327f",
    "\ufdfa", "\ufefb \ufef7 \ufe8e", "\ufb20 \ufb2a \ufb4f", "\ufb13 \ufb17", "\u0958 \u095e \u09dc \u0b5c", "\u0e33 \u0eb3",
    "\uff94\uff8f\uff80\uff9e \uff80\uff9b\uff73", "\uffa1 \uffbe \u3131\u3134\u3137", "\u1100\u1161\u11a8 \u1112\u1161\u11ab",
    "\uac01 \ud7a3 \uac00", "\ufa19 \ufa1b \uf900 \ufa0e", "\u2f00 \u2fd5 \u2e9f", "\u{1d4d0}\u{1d4ed}\u{1d4ea} \u{1d543}\u{1d560}\u{1d567}\u{1d556}",
    "\u{1d7ce}\u{1d7cf} \u{1d6a8}\u{1d6c2}", "\u{1f130}\u{1f131} \u{1f150}", "\u{1f200} \u{1f240} \u{1f201}",
    // Letters as wide as two.
    "\uff21\uff44\uff41\u3000\uff2c\uff4f\uff56\uff45\uff4c\uff41\uff43\uff45", "\uff11\uff12\uff13 \uff21\uff22\uff23",
    "\uff5e\uff01\uff1f \uffe5\uffe6", "\uff76\uff9e \uff8a\uff9f",
    // Capitals that are more than one small letter, or another one where they stand.
    "\u0130", "I\u0307", "\u0131", "\u03a3\u03a3\u03a3", "\u039f\u03a3 \u039f\u03a3\u0391", "\u1c90\u1c91\u1c92 \u10d0",
    "\u{10400}\u{10401} \u{10428}", "\u13a0\u13a1 \uab70", "\u{1e900}\u{1e901}", "\u2c6f \u2c7e \ua7ae", "\u01c5\u01c8\u01cb",
    "\u1f88 \u1fbc \u1ffc", "\u0587 \ufb13", "\u24b6\u24cf", "\u2160 \u2161 \u216f \u2170", "\u{118a0} \u{16e40}",
    // Marks alone, and many on one letter.
    "\u0301\u0308", "a\u0301\u0308\u0323", "\u0e31\u0e49", "\u0489", "Z\u0351\u036b\u0343a\u0306\u0310l\u034cg\u0308o\u0338",
    "e\u20dd \u20e3", "\u05b0\u05b1\u05b2", "\u064b\u064c\u064d", "\u093c\u094d", "\u3099\u309a", "a\ufe00b\ufe0f",
    "\u{1d165}\u{1d16d}", "\u{e0100}\u{e01ef}", "\u1ab0\u1dc0", "n\u0303 \u00f1 N\u0303 \u00d1",
    // Pictures.
    "\u{1f642}", "Ada \u{1f642} Lovelace", "\u{1f469}\u200d\u{1f680} Sally", "\u{1f44d}\u{1f3fd}", "\u{1f1e9}\u{1f1ea} Deutschland",
    "1\ufe0f\u20e32\ufe0f\u20e3", "\u2603\ufe0f", "\u{1f9d1}\u{1f3ff}\u200d\u{1f91d}\u200d\u{1f9d1}\u{1f3fb}",
    "\u{1f3f3}\ufe0f\u200d\u{1f308}", "\u00a9\ufe0f\u00ae\ufe0f", "\u{1f600}\u{1f601}\u{1f602}", "\u2764\ufe0f Love",
    "\u{1f468}\u200d\u{1f469}\u200d\u{1f467}\u200d\u{1f466}", "\u{1f3f4}\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    "\u{1f98a} Fox", "\u2648 \u265e \u2660", "\u{1f004}\u{1f0cf}",
    // Digits, signs, and what machines write.
    "007", "R2-D2", "x_y.z", "user@example.com", "C:\\Users\\Ada", "\"quoted\"", "tab\\tliteral", "<svg>&amp;'</svg>",
    "100%", "#1", "a/b/c", "(parenthesized)", "semi;colon", "{brace}", "[bracket]", "1+1=2", "$100", "~tilde~", "`tick`",
    "!!!", "???", "...", "---", "___", "a.b", "a,b", "a:b", "a|b", "a^b", "a*b",
    "Ada\u0000Lovelace", "\u0007bell", "\u001fx\u001c", "\u007f", "a\u0080b\u009f",
    "\u0661\u0662\u0663", "\u0967\u0968\u0969", "\u{1d7d8}\u{1d7d9}", "\u2167 \u3007", "\u{1f100} \u{1f101}",
    // Long ones.
    "a".repeat(200), "Ada Lovelace ".repeat(20), "\u00e9".repeat(64), "\u{1f642}".repeat(40), "\u05e9\u05c1\u05b8".repeat(30),
    "Wolfeschlegelsteinhausenbergerdorff", "Llanfairpwllgwyngyllgogerychwyrndrobwllllantysiliogogogoch",
    "Pablo Diego José Francisco de Paula Juan Nepomuceno María de los Remedios Cipriano de la Santísima Trinidad Ruiz y Picasso",
];

/** The letters, blanks and marks that names are thrown from. */
const POOLS: readonly (readonly [from: number, to: number])[] = [
    [0x41, 0x5a], [0x61, 0x7a], [0x61, 0x7a], [0x20, 0x20], [0x20, 0x20], [0xc0, 0xff], [0x100, 0x17f], [0x391, 0x3a9],
    [0x3b1, 0x3c9], [0x410, 0x44f], [0x5d0, 0x5ea], [0x5b0, 0x5bc], [0x627, 0x64a], [0x64b, 0x652], [0x905, 0x939],
    [0x93e, 0x94d], [0x3041, 0x3096], [0x30a1, 0x30fa], [0x4e00, 0x4eff], [0xac00, 0xacff], [0x300, 0x36f], [0x9, 0xd],
    [0x2000, 0x200a], [0x30, 0x39], [0x21, 0x2f], [0xff21, 0xff3a], [0x1f600, 0x1f64f], [0x1e00, 0x1eff], [0xfb00, 0xfb06],
    [0x2160, 0x217f], [0x1d400, 0x1d433], [0xa0, 0xbf],
];

/** Names thrown with dice: each has letters of a few kinds. */
export function thrown(count: number): string[] {
    const throws = dice(1066);
    return Array.from({ length: count }, () => {
        const kinds = Array.from({ length: throws.whole(1, 4) }, () => throws.one(POOLS));
        const letters = Array.from({ length: throws.whole(1, 28) }, () => {
            const [from, to] = throws.one(kinds);
            return String.fromCodePoint(throws.whole(from, to));
        });
        return letters.join("");
    });
}

/** All names. */
export const NAMES: readonly string[] = [...new Set([...REAL, ...ODD, ...thrown(90)])];

/** The names of the houses that the tests of the script have. */
export const HOUSES: readonly string[] = Array.from({ length: 300 }, (_, nth) => `house ${nth}`);

/** Further coats of arms of a few names: after the deck of plans has come round, and far beyond. */
const FAR: readonly (readonly [name: string, nth: number])[] = [
    ...Array.from({ length: 40 }, (_, at): [string, number] => ["Ada Lovelace", 6 + at]),
    ...Array.from({ length: 24 }, (_, at): [string, number] => ["Zoë Müller", 6 + at]),
    ...[60, 99, 100, 101, 104, 105, 209, 210, 419, 420, 1000, 4199, 4200, 12345].map((nth): [string, number] => ["house 7", nth]),
    ...[14, 15, 29, 30, 34, 35, 69, 70, 1023].map((nth): [string, number] => ["山田太郎", nth]),
    ...[6, 7, 8, 9, 10, 11, 77].map((nth): [string, number] => ["", nth]),
];

/** Each name with which of its coats of arms is asked for: the first six of all, one of each house, and a few far ones. */
export const CASES: readonly (readonly [name: string, nth: number])[] = [
    ...NAMES.flatMap((name) => Array.from({ length: 6 }, (_, nth): [string, number] => [name, nth])),
    ...HOUSES.map((name, nth): [string, number] => [name, nth % 6]),
    ...FAR,
];

/** Writes the lines to the file that is named when the script is run, or says them. */
export function write(lines: readonly string[]): void {
    const [to] = Deno.args;
    if (to) Deno.writeTextFileSync(to, `${lines.join("\n")}\n`);
    else console.log(lines.join("\n"));
}
