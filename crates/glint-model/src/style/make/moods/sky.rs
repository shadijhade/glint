//! The hours, the seasons, the weather and what is above it.

use super::super::super::{Icons, Pattern, Scene, Weather};
use super::super::families::Kin;
use super::super::story::{Day, Night, tint, tints};
use super::{Mood, mood};

/// The moods of the sky.
pub(super) const MOODS: &[Mood] = &[
    Mood {
        weight: 6,
        dark: 12,
        kin: &[Kin::Glass, Kin::Space, Kin::Dusk],
        signs: &["moon-star", "moon"],
        ..mood([
            "night* midnight nocturn* 🌃 🌙",
            "ليل* ليالي منتصف_الليل",
            "nacht* mitternacht* *nacht",
            "noche* nocturn* medianoche",
            "noc nocy nocn* północ* nocą nocami",
            "noite* noturn*",
            "ночь ночи ночью ночн* полноч* полночь",
            "gece*",
            "夜 晚上 午夜 深夜",
            "לילה לילות ליל לילי* חצות",
        ])
    },
    Mood {
        weight: 8,
        dark: -3,
        kin: &[Kin::Dusk, Kin::Fog, Kin::Botanical, Kin::Sakura],
        tints: Some(
            tints(tint(262, 36), tint(62, 28), tint(38, 140), tint(235, 95), tint(66, 120))
                .on(&[], &[Day::Blend, Day::Paper]),
        ),
        signs: &["sunrise", "sun-dim", "coffee", "bird"],
        ..mood([
            "morning* dawn* sunrise* daybreak 🌅 🌄",
            "صباح* فجر* شروق*",
            "morgen* sonnenaufgang* tagesanbruch *morgen",
            "mañana* amanecer* alba madrugada*",
            "poranek* porank* poran* rano świt* ranek",
            "manhã* amanhecer* alvorada* madrugada*",
            "утро утра утром утренн* рассвет*",
            "sabah* şafak* gündoğumu*",
            "早晨 清晨 黎明 日出 早上 晨",
            "בוקר בקרים זריח* שחר בקר",
        ])
    },
    Mood {
        weight: 9,
        dark: 1,
        kin: &[Kin::Dusk, Kin::Desert, Kin::Riviera],
        tints: Some(
            tints(
                tint(312, 58),
                tint(48, 32),
                tint(44, 165),
                tint(352, 160),
                tint(60, 140),
            )
            .on(&[Night::Blend, Night::Rich], &[Day::Blend, Day::Tinted])
            .flowing(),
        ),
        signs: &["sunset", "haze", "sun"],
        ..mood([
            "sunset* dusk evening* twilight golden_hour afterglow horizon* 🌇 🌆",
            "غروب* مساء* شفق* أفق",
            "sonnenuntergang* abend* abendrot dämmerung* *abend horizont*",
            "atardecer* ocaso* puesta_de_sol crepúsculo* anochecer* atardeceres horizonte*",
            "zachód* zmierzch* wieczór* horyzont*",
            "pôr_do_sol entardecer* crepúsculo* anoitecer* horizonte*",
            "закат* вечер* сумерк* сумереч* горизонт*",
            "gün_batımı günbatımı akşam* alacakaranlık ufuk ufuklar",
            "日落 黄昏 傍晚 夕阳 晚霞 黃昏 夕陽 地平线 地平線",
            "שקיע* ערב דמדומ* בין_ערביים אופק אופקים שעת_זהב",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Glass, Kin::Fog],
        tints: Some(tints(
            tint(238, 34),
            tint(230, 18),
            tint(234, 100),
            tint(74, 125),
            tint(226, 65),
        )),
        weather: Some(Weather::Rain),
        signs: &["umbrella", "cloud-rain", "droplets"],
        ..mood([
            "rain* drizzl* downpour* umbrella* monsoon* 🌧 ☔",
            "مطر* ممطر* ماطر* أمطار رذاذ",
            "regen* regn* verregnet* *regen",
            "lluvi* llover* lloviend* aguacero*",
            "deszcz* ulew* mżawk*",
            "chuv* garoa*",
            "дожд* ливень ливн*",
            "yağmur*",
            "雨",
            "גשם גשמים גשום* מבול ממטרים טפטופ* מטריה מטרייה מטריות מונסון סגריר* גשם_כבד גשמים_כבדים",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Aurora, Kin::Fog, Kin::Porcelain],
        tints: Some(
            tints(
                tint(242, 34),
                tint(226, 14),
                tint(236, 115),
                tint(205, 75),
                tint(226, 60),
            )
            .on(&[], &[Day::White, Day::Paper]),
        ),
        weather: Some(Weather::Snow),
        signs: &["snowflake", "mountain-snow", "cloud-snow"],
        ..mood([
            "snow* blizzard* flurr* ❄ ⛄",
            "ثلج* ثلوج*",
            "schnee* verschneit* schneit *schnee",
            "nieve* nevada* nevad*",
            "śnieg* śnież*",
            "neve nevasca* nevado nevada nevando",
            "снег* снеж* метел*",
            "kar karlı kardan karda",
            "雪",
            "שלג שלגים מושלג* פתיתי_שלג בובת_שלג איש_שלג",
        ])
    },
    Mood {
        weight: 8,
        kin: &[Kin::Aurora, Kin::Fog, Kin::Porcelain, Kin::Mono],
        tints: Some(tints(
            tint(250, 26),
            tint(235, 12),
            tint(245, 100),
            tint(24, 105),
            tint(238, 55),
        )),
        weather: Some(Weather::Snow),
        signs: &["snowflake", "tree-pine", "thermometer-snowflake"],
        ..mood([
            "winter* wintry frost* icy arctic polar alaska* ski skis skiing skier* snowboard* december january \
             february",
            "شتاء* شتوي* صقيع* تزلج ديسمبر يناير فبراير",
            "winter* frost* eisig* ski skifahren skifahrer* snowboard* dezember januar februar",
            "invierno* invernal* escarcha* esquí esquiar snowboard*",
            "zima zimy zimow* mróz* zimie narty narciar* snowboard* grudzień styczeń luty",
            "inverno* geada* esqui esquiar snowboard*",
            "зима зимы зиму зимн* мороз* зимой лыжи лыжн* сноуборд* декабрь январь февраль",
            "kış kışın kışlık ayaz* snowboard*",
            "冬 霜 寒冷 滑雪",
            "חורף חורפי* כפור סקי סנובורד* קוטב קוטבי* ארקטי* דצמבר ינואר פברואר",
        ])
    },
    Mood {
        kin: &[Kin::Aurora, Kin::Glass, Kin::Porcelain],
        tints: Some(
            tints(
                tint(234, 42),
                tint(214, 18),
                tint(214, 100),
                tint(188, 80),
                tint(218, 60),
            )
            .on(&[], &[Day::White, Day::Blend]),
        ),
        icons: Some(Icons::Glass),
        signs: &["snowflake", "mountain-snow", "gem"],
        ..mood([
            "ice iceberg* glacier* icicle* frozen penguin* antarctic* polar_bear* seal seals walrus* 🧊 🐧",
            "جليد* بطريق فقمة",
            "eis eisberg* gletscher* pinguin* antarkti* robbe robben",
            "hielo* glaciar* iceberg* pingüino* antártida foca focas",
            "lód lodow* pingwin* foka foki",
            "gelo* glaciar* geleira* iceberg* pinguim pinguins antártida foca focas",
            "лёд льда льды ледян* ледник* айсберг* пингвин* антарктид* тюлень тюлени",
            "buz buzul* buzlu* penguen* fok foklar",
            "冰 企鹅 南极 海豹",
            "קרח קרחונ* קפוא* פינגו* אנטארקטי* אנטרקטי* דוב_קוטב כלב_ים כלבי_ים",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Glass, Kin::Space, Kin::Concrete],
        tints: Some(
            tints(
                tint(262, 30),
                tint(248, 12),
                tint(96, 150),
                tint(278, 110),
                tint(250, 60),
            )
            .noon(tint(278, 130)),
        ),
        scene: Some(Scene::Clouds),
        weather: Some(Weather::Rain),
        signs: &["cloud-lightning", "zap", "tornado"],
        ..mood([
            "storm* thunder* lightning* tempest* hurricane* tornado* cyclone* typhoon* earthquake* ⛈ 🌩",
            "عاصفة* عواصف رعد* برق* إعصار أعاصير",
            "sturm* gewitter* blitz* donner* *sturm orkan* wirbelsturm*",
            "tormenta* relámpago* trueno* tempestad* huracán* huracanes",
            "burza burzy burzow* piorun* błyskawic* burze huragan* tornado",
            "tempestade* trovão trovões trovoada* relâmpago* furacão furacões",
            "гроза грозы грозов* буря бури шторм* молни* ураган* торнадо",
            "fırtına* şimşek* yıldırım* kasırga* hortum",
            "暴风雨 风暴 雷 闪电 暴風雨 風暴 閃電 台风 飓风 龙卷风 颱風",
            "סערה סערות סערת סוער* סופה סופות סופת ברק ברקים רעם רעמים הוריקנ* טורנדו רעידת_אדמה",
        ])
    },
    Mood {
        kin: &[Kin::Fog, Kin::Mono],
        scene: Some(Scene::Forest),
        signs: &["cloud-fog", "haze", "trees"],
        ..mood([
            "fog foggy mist misty mists haze hazy smoke smoky 🌫",
            "ضباب* دخان",
            "nebel* neblig* dunst dunstig* *nebel rauch rauchig*",
            "niebla* neblina* bruma* humo",
            "mgła mgły mgle mglist* dym dymu",
            "névoa* neblina* nevoeiro* fumaça",
            "туман* дым дымка",
            "sis sisli sisler duman*",
            "雾 霧 烟雾 煙霧",
            "ערפל ערפילים ערפילי מעורפל* אובך עשן",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Porcelain, Kin::Riviera, Kin::Candy, Kin::Dusk],
        tints: Some(
            tints(
                tint(252, 50),
                tint(236, 26),
                tint(246, 135),
                tint(222, 90),
                tint(232, 90),
            )
            .on(&[], &[Day::Blend, Day::Tinted, Day::White]),
        ),
        scene: Some(Scene::Clouds),
        signs: &["cloud", "cloud-sun", "bird"],
        ..mood([
            "clouds cloud* sky skies heaven* ☁",
            "سماء* سحاب* غيوم غيمة*",
            "himmel* wolke* wolkig* *himmel *wolken",
            "cielo* nube* nublad*",
            "niebo nieba niebie chmur* obłok*",
            "nuvem nuvens nublad* céu céus",
            "небо неба небес* облак* облач*",
            "gökyüzü* bulut* gök",
            "天空 云 雲 蓝天 藍天",
            "ענן עננים ענני* מעוננ* שמיים שמים רקיע",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Riviera, Kin::Desert, Kin::Vinyl],
        tints: Some(tints(tint(62, 40), tint(90, 36), tint(74, 160), tint(32, 160), tint(84, 150)).noon(tint(50, 170))),
        scene: Some(Scene::Rays),
        signs: &["sun", "sun-medium", "sunrise"],
        ..mood([
            "sun sunny sunshine* sunlight sunlit solar noon midday ☀ 🌞",
            "شمس* مشمس* ظهيرة",
            "sonne* sonnig* mittag*",
            "sol soles soleado* soleada* solar mediodía",
            "słońce słońca słoneczn* słonko południe",
            "sol ensolarad* solar meio_dia",
            "солнц* солнечн* полдень",
            "güneş* öğle öğlen",
            "太阳 阳光 太陽 陽光 正午 中午",
            "שמש שמשי שמשות שטוף_שמש קרני_שמש אור_שמש צהריים צהרים סולארי*",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Riviera, Kin::Candy, Kin::Botanical],
        signs: &["sun", "citrus", "umbrella", "popsicle"],
        ..mood([
            "summer* summertime vacation* june july august",
            "صيف* عطلة إجازة يونيو يوليو أغسطس",
            "sommer* urlaub* ferien* juni juli",
            "verano* veranieg* vacaciones",
            "lato letni letnia letnie latem wakacj* urlop* czerwiec lipiec sierpień",
            "verão verões férias",
            "лето летом летн* лета отпуск каникулы июнь июль август",
            "yaz yazın yazlık tatil* haziran temmuz ağustos",
            "夏 度假 假期 暑假",
            "קיץ קיצי* חופש חופשה חופשות נופש יוני יולי אוגוסט",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Sakura, Kin::Botanical, Kin::Desk],
        tints: Some(tints(
            tint(152, 30),
            tint(122, 24),
            tint(142, 120),
            tint(355, 130),
            tint(4, 115),
        )),
        weather: Some(Weather::Petals),
        signs: &["sprout", "flower-2", "bird", "umbrella"],
        ..mood([
            "spring* springtime easter* april 🐣",
            "ربيع* أبريل",
            "frühling* frühjahr* ostern* osterei*",
            "primavera* pascua",
            "wiosn* wiosen* wielkanoc* kwiecień",
            "primavera* páscoa",
            "весна весны весной весенн* пасха пасхальн* апрель",
            "bahar* ilkbahar* paskalya nisan",
            "春 复活节",
            "אביב אביבי* פסח פסחא אפריל מאי",
        ])
    },
    Mood {
        kin: &[Kin::Autumn, Kin::Paper],
        weather: Some(Weather::Leaves),
        signs: &["leaf", "wheat", "squirrel", "umbrella"],
        ..mood([
            "autumn* fall october november harvest* falling_leaves fall_leaves autumn_leaves squirrel* pumpkin_spice* \
             maple* thanksgiving* september 🍁 🍂 🐿",
            "خريف* أوراق_الخريف سنجاب* سبتمبر أكتوبر نوفمبر",
            "herbst* eichhörnchen* ahorn* oktober",
            "otoño* otoñal* hojas_de_otoño hojas_secas ardilla* arce arces",
            "jesienne_liście jesien* wiewiórk* klon klony wrzesień październik listopad",
            "outono* outonal folhas_de_outono folhas_secas esquilo* folha_de_bordo",
            "осень осени осенью осенн* листопад* осенние_листья белка белки белочк* клён сентябрь октябрь ноябрь",
            "sonbahar* güz sonbahar_yaprakları sincap* akçaağaç* eylül ekim kasım",
            "秋 落叶 秋叶 红叶 落葉 紅葉 松鼠 枫叶 楓葉",
            "סתיו סתווי* סתו שלכת עלי_שלכת סנאי* אסיף קציר סוכות מייפל ספטמבר אוקטובר נובמבר",
        ])
    },
    Mood {
        weight: 9,
        dark: 3,
        kin: &[Kin::Space, Kin::Glass, Kin::Dusk],
        tints: Some(
            tints(tint(265, 40), tint(252, 12), tint(90, 75), tint(252, 95), tint(248, 55)).noon(tint(265, 110)),
        ),
        pattern: Some(Pattern::Stars),
        signs: &["moon", "moon-star", "cloud-moon"],
        ..mood([
            "moon* lunar eclipse* 🌕 🌚",
            "قمر* هلال*",
            "mond monde mondes mondlicht* mondschein* mondnacht vollmond* neumond*",
            "luna* lunar eclipse*",
            "księżyc*",
            "lua luas luar lunar eclipse*",
            "луна луны луной лунн* затмение",
            "ay ayışığı mehtap* dolunay*",
            "月亮 月光 月夜 明月 满月 滿月",
            "ירח ירחים ירחי אור_ירח סהר ליקוי_ירח ליקוי_חמה",
        ])
    },
    Mood {
        weight: 9,
        dark: 4,
        kin: &[Kin::Space, Kin::Aurora, Kin::Dusk],
        weather: Some(Weather::Stars),
        pattern: Some(Pattern::Stars),
        signs: &["star", "sparkles", "telescope"],
        ..mood([
            "stars star starry starlight stardust constellation* tarot* astrolog* zodiac* horoscope* telescope* \
             scorpio capricorn* gemini virgo libra sagittarius aquarius pisces taurus aries ⭐ 🌟 ✨",
            "نجوم* نجم* أبراج تنجيم تلسكوب",
            "stern sterne sternen* sternbild* astrolog* horoskop* tierkreis* teleskop* sternzeichen",
            "estrella* estelar astrolog* zodiaco horóscopo* telescopio*",
            "gwiazd* gwieźd* astrolog* zodiak* horoskop* teleskop*",
            "estrela* estelar astrolog* zodíaco signos telescópio*",
            "звезда звёзды звёзд звёздн* звездоч* созвезд* астролог* зодиак* гороскоп* телескоп*",
            "yıldız* astroloj* zodyak burçlar teleskop*",
            "星空 星星 繁星 星光 星座 占星 塔罗 望远镜",
            "כוכב כוכבים כוכבי מזלות אסטרולוגי* הורוסקופ* טלסקופ* טארוט",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Space, Kin::Aurora],
        scene: Some(Scene::Planets),
        weather: Some(Weather::Stars),
        signs: &["rocket", "orbit", "satellite", "telescope", "earth"],
        ..mood([
            "space* galax* cosmos cosmic* universe* planet* orbit* nebula* astronaut* rocket* mars saturn milky_way \
             solar_system alien* ufo ufos meteor* comet* asteroid* supernova* black_hole* 🚀 🪐 🌌 👽",
            "فضاء* مجرة* كون كوكب* كواكب المجموعة_الشمسية مذنب نيزك",
            "weltraum* weltall* kosmos* kosmisch* galax* planet* rakete* sonnensystem* außerirdisch* ufo komet* \
             meteor*",
            "espacio* galaxia* cosmos cósmic* universo* planeta* cohete* sistema_solar alienígena* extraterrestre* \
             ovni* cometa* meteoro*",
            "kosmos* kosmicz* galakty* wszechświat* planet* rakiet* układ_słoneczny ufo kometa komety meteor*",
            "espaço* espacial* galáxia* cosmos cósmic* universo* planeta* foguete* sistema_solar alienígena* meteoro* \
             buraco_negro",
            "космос* космич* галактик* вселенн* планет* ракет* солнечная_система нло комета кометы метеор*",
            "uzay* galaksi* evren* gezegen* kozmik* roket* güneş_sistemi uzaylı* göktaşı kuyruklu_yıldız",
            "太空 宇宙 银河 星球 行星 火箭 銀河 太阳系 外星人 彗星 流星 黑洞",
            "חלל חללי* יקום קוסמוס קוסמי קוסמית גלקסי* כוכב_לכת כוכבי_לכת מערכת_שמש כדור_ארץ אסטרונאוט* חייזר* \
             מטאור* שביט ערפילית שביל_חלב מאדים שבתאי חור_שחור",
        ])
    },
    Mood {
        dark: 4,
        kin: &[Kin::Aurora],
        scene: Some(Scene::Ribbons),
        weather: Some(Weather::Stars),
        signs: &["sparkles", "mountain-snow", "moon-star"],
        ..mood([
            "aurora northern_lights polar_lights borealis",
            "شفق_قطبي أضواء_الشمال",
            "polarlicht* nordlicht*",
            "aurora* auroras",
            "zorza zorzy zorze",
            "aurora_boreal auroras aurora",
            "северное_сияние полярное_сияние сияние сияния",
            "kuzey_ışıkları kutup_ışıkları aurora",
            "极光 極光",
            "זוהר_צפוני זוהר_קוטבי אורות_צפון אורורה",
        ])
    },
    Mood {
        weight: 7,
        dark: -1,
        kin: &[Kin::Porcelain, Kin::Fog, Kin::Sakura],
        scene: Some(Scene::Meadow),
        signs: &["wind", "feather", "sailboat"],
        ..mood([
            "wind winds windy breez* 🍃",
            "رياح* ريح نسيم*",
            "wind winde windig* brise*",
            "viento* ventos* brisa*",
            "wiatr* wietrzn* bryza bryzy",
            "vento* ventania brisa*",
            "ветер ветра ветрен* бриз*",
            "rüzgar* esinti*",
            "微风 清风 大风 微風 清風",
            "רוח רוחות משב_רוח בריזה",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Candy, Kin::Desk, Kin::Brutal],
        tints: Some(
            tints(
                tint(286, 40),
                tint(90, 14),
                tint(350, 190),
                tint(252, 175),
                tint(92, 150),
            )
            .vivid(135)
            .flowing(),
        ),
        scene: Some(Scene::Ribbons),
        signs: &["rainbow", "palette", "sparkles"],
        ..mood([
            "rainbow* colorful* colourful* multicolor* 🌈",
            "قوس_قزح ملون* متعدد_الألوان",
            "regenbogen* bunt bunte* farbenfroh*",
            "arcoíris arco_iris colorido* colorida* multicolor*",
            "tęcza tęczy tęczow* kolorow*",
            "arco_íris colorid* multicolor*",
            "радуг* радужн* разноцветн* красочн*",
            "gökkuşağı* rengarenk renkli",
            "彩虹 彩色 多彩 五颜六色 五顏六色",
            "קשת קשתות קשת_בענן צבעוני צבעונית צבעוניים צבעוניות ססגוני* רבגוני*",
        ])
    },
];
