//! Cities and lands, and the rooms people spend their days in.

use super::super::super::{Film, Icons, Pattern, Scene, Weather};
use super::super::families::Kin;
use super::super::story::{Day, Night, tint, tints};
use super::{Mood, mood};

/// The moods of places.
pub(super) const MOODS: &[Mood] = &[
    Mood {
        dark: 2,
        kin: &[Kin::Glass, Kin::Concrete, Kin::Arcade],
        scene: Some(Scene::City),
        signs: &["building-2", "train-front", "tram-front", "traffic-cone"],
        ..mood([
            "city cities urban downtown skyline* metropolis street streets traffic skyscraper* subway* metro seoul \
             hong_kong hongkong singapore bangkok chicago berlin bridge bridges tower towers suburb* 🏙",
            "مدينة* مدن شارع* شوارع سيول هونغ_كونغ مترو جسر جسور برج",
            "stadt* großstadt* straßen hochhaus* *stadt seoul hongkong singapur u_bahn* brücke* turm türme vorort*",
            "ciudad* urbano urbana calle calles rascacielos seúl metro puente* torre torres",
            "miasto miasta mieście miejsk* ulica ulice wieżow* seul metro metra most mosty wieża wieże",
            "cidade* urbano urbana rua ruas seul metrô arranha_céu arranha_céus ponte pontes torre torres",
            "город* улица улицы уличн* небоскрёб* сеул гонконг метро мост мосты башня башни",
            "şehir* şehr* kent kentsel sokak* gökdelen* seul metro köprü* kule kuleler",
            "城市 都市 街道 街头 街頭 首尔 香港 地铁 首爾 大桥 塔楼 高塔",
            "עיר ערים עירוני* רחוב רחובות מגדל מגדלים גורד_שחקים גורדי_שחקים קו_רקיע גשר גשרים מטרו רכבת_תחתית \
             תל_אביב ברלין בנגקוק סינגפור סיאול",
        ])
    },
    Mood {
        weight: 12,
        dark: 3,
        kin: &[Kin::Arcade, Kin::Glass],
        tints: Some(
            tints(
                tint(286, 52),
                tint(305, 20),
                tint(350, 205),
                tint(205, 145),
                tint(330, 150),
            )
            .vivid(125),
        ),
        scene: Some(Scene::City),
        signs: &["train-front", "cat", "soup", "umbrella"],
        ..mood([
            "tokyo osaka shibuya shinjuku akihabara 🗼",
            "طوكيو",
            "tokio",
            "tokio",
            "tokio",
            "tóquio",
            "токио",
            "tokyo",
            "东京 东京塔 大阪 東京",
            "טוקיו אוסקה שיבויה",
        ])
    },
    Mood {
        kin: &[Kin::Sakura, Kin::Porcelain, Kin::Paper],
        tints: Some(tints(
            tint(252, 18),
            tint(82, 14),
            tint(27, 185),
            tint(252, 70),
            tint(38, 85),
        )),
        scene: Some(Scene::Blossom),
        pattern: Some(Pattern::Waves),
        signs: &["origami", "flower-2", "fish", "soup"],
        ..mood([
            "japan* kyoto nippon samurai geisha ninja sushi ramen haiku zen_garden wasabi ukiyo ukiyo_e kanagawa 🗾 ⛩ 🍣",
            "يابان* كيوتو ساموراي",
            "japan* kyoto samurai",
            "japón* japones* kioto samurái",
            "japonia japonii japońsk* kioto samuraj*",
            "japão japon* japonês* quioto samurai",
            "япони* японск* киото самурай",
            "japon* kyoto samuray*",
            "日本 日式 京都 和风 和風 浮世绘",
            "יפן יפני* קיוטו סמוראי* גיישה נינג* סושי ראמן",
        ])
    },
    Mood {
        kin: &[Kin::Porcelain, Kin::Paper, Kin::Sakura],
        tints: Some(tints(
            tint(15, 34),
            tint(82, 22),
            tint(25, 190),
            tint(82, 130),
            tint(76, 120),
        )),
        scene: Some(Scene::Peaks),
        signs: &["scroll", "flower-2", "bird", "amphora"],
        ..mood([
            "china chinese beijing shanghai silk_road noodle* dumpling* 🏮 🐉",
            "صين* بكين شنغهاي طريق_الحرير",
            "china chinesisch* peking shanghai",
            "china chino* pekín shanghái",
            "chiny chińsk* pekin* szanghaj*",
            "china chinês* pequim xangai",
            "китай* пекин* шанхай*",
            "çin çinli pekin şanghay ipek_yolu",
            "中国 中华 中国风 国风 北京 上海 水墨 中國 中華 國風 春节 灯笼 春節 燈籠",
            "סין סיני* בייג'ינג בייגינג שנחאי דרך_משי נודלס כיסונים",
        ])
    },
    // The green of old celadon, white paper, and the red and blue of a painted gate.
    Mood {
        kin: &[Kin::Porcelain, Kin::Paper, Kin::Sakura],
        tints: Some(
            tints(
                tint(192, 30),
                tint(128, 14),
                tint(24, 170),
                tint(256, 110),
                tint(162, 62),
            )
            .noon(tint(258, 135)),
        ),
        signs: &["flower-2", "scroll", "soup"],
        ..mood([
            "korea korean* hanbok hanok kimchi 🇰🇷",
            "كوريا* كوري*",
            "korea koreanisch* kimchi",
            "corea corean* kimchi",
            "korea korei koreańsk* kimchi",
            "coreia corean* kimchi",
            "корея корейск* кимчи",
            "kore koreli* kimchi",
            "韩国 韩式 韓國 韓式 泡菜",
            "קוריאה קוריאני* קימצ'י האנבוק",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Porcelain, Kin::Paper, Kin::Newsroom],
        tints: Some(tints(
            tint(262, 30),
            tint(20, 16),
            tint(8, 115),
            tint(262, 95),
            tint(24, 85),
        )),
        scene: Some(Scene::Rooftops),
        font: Some("Palatino Linotype"),
        signs: &["croissant", "wine", "landmark", "coffee"],
        ..mood([
            "french paris parisian* france provence eiffel* 🥐",
            "باريس فرنسا فرنسي*",
            "paris* frankreich* französisch*",
            "parís parisin* francia frances*",
            "paryż* francja francji francusk*",
            "paris parisiens* frança frances*",
            "париж* франци* французск*",
            "paris fransa fransız*",
            "巴黎 法国 法式 法國",
            "פריז פריזאי* צרפת צרפתי* אייפל מגדל_אייפל פרובאנס קרואסונ*",
        ])
    },
    Mood {
        weight: 12,
        kin: &[Kin::Concrete, Kin::Newsroom, Kin::Glass],
        tints: Some(tints(
            tint(258, 18),
            tint(240, 8),
            tint(92, 165),
            tint(255, 95),
            tint(88, 140),
        )),
        scene: Some(Scene::City),
        signs: &["building-2", "car-taxi-front", "coffee"],
        ..mood([
            "new_york nyc manhattan brooklyn broadway taxi* 🗽 🚕",
            "نيويورك منهاتن",
            "new_york manhattan",
            "nueva_york manhattan",
            "nowy_jork nowym_jorku manhattan",
            "nova_york nova_iorque manhattan",
            "нью_йорк* манхэттен",
            "new_york manhattan",
            "纽约 曼哈顿 紐約 曼哈頓",
            "ניו_יורק ניו_יורקי* מנהטן ברוקלין ברודוויי מונית מוניות",
        ])
    },
    Mood {
        kin: &[Kin::Newsroom, Kin::Glass, Kin::Paper],
        tints: Some(tints(
            tint(254, 18),
            tint(85, 12),
            tint(26, 190),
            tint(262, 125),
            tint(62, 60),
        )),
        scene: Some(Scene::Rooftops),
        weather: Some(Weather::Rain),
        signs: &["umbrella", "bus", "crown", "coffee"],
        ..mood([
            "british london england english britain 💂",
            "لندن بريطاني* انجلترا",
            "london* britisch* englisch*",
            "londres británic* inglaterra",
            "londyn* brytyjsk* angielsk*",
            "londres britânic* inglaterra",
            "лондон* британ* английск*",
            "londra ingiltere ingiliz*",
            "伦敦 英国 英伦 倫敦 英國",
            "לונדון לונדוני* אנגליה אנגלי* בריטניה בריטי* ביג_בן",
        ])
    },
    Mood {
        weight: 11,
        kin: &[Kin::Desert, Kin::Paper],
        tints: Some(
            tints(
                tint(252, 46),
                tint(84, 30),
                tint(82, 140),
                tint(222, 115),
                tint(78, 130),
            )
            .noon(tint(250, 145)),
        ),
        scene: Some(Scene::Dunes),
        signs: &["pyramid", "sun", "scroll", "cat"],
        ..mood([
            "egypt* cairo pyramid* pharaoh* nile sphinx luxor anubis cleopatra mummy mummies 🐫",
            "مصر* قاهرة أهرام* هرم نيل فرعون* فراعنة",
            "ägypt* kairo pyramide* pharao*",
            "egipto egipci* cairo pirámide* faraón*",
            "egipt* kair piramid* faraon*",
            "egito egípci* cairo pirâmide* faraó*",
            "египт* египет* каир пирамид* фараон*",
            "mısır* kahire piramit* firavun*",
            "埃及 开罗 金字塔 法老 開羅",
            "מצרים מצרי* קהיר פירמיד* פרעה נילוס ספינקס קלאופטרה מומיה מומיות",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Desert, Kin::Porcelain, Kin::Dusk],
        tints: Some(tints(
            tint(256, 48),
            tint(80, 24),
            tint(188, 105),
            tint(42, 145),
            tint(76, 130),
        )),
        pattern: Some(Pattern::Checks),
        font: Some("Gabriola"),
        signs: &["moon-star", "lamp", "tree-palm", "amphora"],
        ..mood([
            "arabia* arab arabic* baghdad damascus marrakech marrakesh morocc* bazaar* souk dubai aladdin palestin* \
             jordan jerusalem saudi* riyadh lebanon beirut petra qatar kuwait oman yemen syria* iraq* 🧞 🕌 🇵🇸 🇯🇴 🇸🇦 \
             🇦🇪",
            "عربي* عرب بغداد دمشق مراكش مغرب مغربي* سوق دبي أندلس* ألف_ليلة فلسطين* قدس أردن* سعودي* رياض نجد \
             إمارات* قطر كويت* لبنان* بيروت سوريا عراق* يمن عمان",
            "arabien arabisch* orient* marokk* basar* bagdad",
            "árabe* marrueco* marroqu* bazar* zoco andaluz*",
            "arabski* arabsk* maroko maroka marokańsk* orient* bazar*",
            "árabe* marroco* marroqu* bazar* oriental*",
            "араб* марокк* базар* восточн* багдад",
            "arap* fas bağdat endülüs pazaryeri kapalıçarşı",
            "阿拉伯 摩洛哥 集市 迪拜",
            "ערבי ערבית ערבים ערביים ערב_סעודית סעודי* מרוקו מרוקאי* מרקש שוק שווקים בזאר* דובאי אלאדין \
             אלף_לילה_ולילה ירושלים פלסטינ* ירדן לבנון ביירות סוריה עיראק* תימנ* כווית קטאר",
        ])
    },
    Mood {
        kin: &[Kin::Porcelain, Kin::Dusk, Kin::Desert],
        tints: Some(tints(
            tint(252, 48),
            tint(82, 20),
            tint(196, 115),
            tint(20, 145),
            tint(82, 115),
        )),
        signs: &["flower-2", "gem", "flower"],
        ..mood([
            "persian persia iran iranian isfahan",
            "فارسي* إيران* أصفهان",
            "persisch* persien* iran*",
            "persa persia iraní* irán",
            "persk* persja iran*",
            "persa* pérsia irã iranian*",
            "персид* иран*",
            "iran* pers",
            "波斯 伊朗",
            "פרסי* פרס איראנ* אספהאן",
        ])
    },
    Mood {
        kin: &[Kin::Porcelain, Kin::Riviera, Kin::Desert],
        tints: Some(tints(
            tint(252, 52),
            tint(88, 14),
            tint(248, 160),
            tint(28, 165),
            tint(200, 105),
        )),
        scene: Some(Scene::Sea),
        signs: &["moon-star", "coffee", "ship", "cat"],
        ..mood([
            "turkish istanbul turkey ottoman* bosphorus cappadocia 🧿",
            "اسطنبول تركيا تركي* عثماني*",
            "istanbul türkei türkisch* osmanisch* bosporus",
            "estambul turquía turco turca* otoman* bósforo",
            "stambuł* turcja turcji tureck* osmańsk* bosfor",
            "istambul turquia turco turca* otoman* bósforo",
            "стамбул* турци* турецк* осман* босфор*",
            "istanbul* türkiye türk türkler osmanlı* boğaz boğaziçi kapadokya",
            "伊斯坦布尔 土耳其 伊斯坦堡",
            "טורקי טורקית טורקיה טורקים תורכי תורכית תורכיה איסטנבול* עות'מאני* עותמאני* בוספורוס קפדוקיה",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Riviera, Kin::Porcelain],
        scene: Some(Scene::Sea),
        signs: &["sailboat", "citrus", "wine", "sun"],
        ..mood([
            "mediterranean riviera greece greek santorini italy italian amalfi sicily ibiza lisbon barcelona spain \
             rome roman venice venetian tuscany florence naples capri athens malta portugal portuguese zeus medusa \
             olympus gladiator* spartan* mythology mythical myth myths goddess* 🇬🇷 🇮🇹",
            "متوسط يونان* إيطاليا إيطالي* سانتوريني اسبانيا روما بندقية أثينا",
            "mittelmeer* mediterran* griechenland griechisch* italien* spanien rom venedig* toskana sizilien portugal",
            "mediterráne* grecia griego* griega* italia italian* riviera roma venecia* toscana atenas",
            "śródziemnomorsk* grecja grecji greck* włochy włosk* riwiera hiszpania rzym* wenecj* toskani*",
            "mediterrâne* grécia grego* grega* itália italian* riviera roma veneza* toscana atenas",
            "средиземн* греция греческ* итали* итальян* ривьера испания рим римск* венеци* тоскан*",
            "akdeniz* yunanistan yunan italya italyan* ege riviera roma venedik* toskana atina",
            "地中海 希腊 圣托里尼 意大利 西班牙 希臘 罗马 威尼斯",
            "ים_תיכוני* ים_תיכון יוון יווני* סנטוריני איטליה איטלקי* רומא רומאי* ונציה טוסקנה סיציליה ספרד ספרדי* \
             ברצלונה פורטוגל* ליסבון ריביירה מיתולוגי* גלדיאטור*",
        ])
    },
    Mood {
        kin: &[Kin::Mono, Kin::Fog, Kin::Aurora],
        tints: Some(tints(tint(240, 20), tint(85, 10), tint(236, 80), tint(46, 105), tint(68, 80)).vivid(80)),
        scene: Some(Scene::Peaks),
        signs: &["tree-pine", "mountain-snow", "lamp-floor", "sailboat"],
        ..mood([
            "nordic* scandinav* norway norwegian sweden swedish iceland* finland finnish denmark danish viking* fjord* \
             stockholm copenhagen oslo helsinki nord thor odin valhalla 🇳🇴 🇸🇪",
            "اسكندنافي* نرويج* سويد* أيسلندا فنلندا فايكنج",
            "nordisch* skandinav* norweg* schwed* finnland dänemark wikinger* fjord*",
            "nórdico* nórdica* escandinav* noruega sueci* islandia finlandia vikingo* fiordo*",
            "nordyck* skandynaw* norwegi* szwecj* szwedzk* islandi* finlandi* wiking* fiord*",
            "nórdico* nórdica* escandinav* noruega suécia islândia finlândia viking* fiorde*",
            "скандинав* норвег* норвеж* швеци* шведск* исландия финлянди* викинг* фьорд*",
            "iskandinav* norveç* isveç* izlanda finlandiya viking* fiyort*",
            "北欧 挪威 瑞典 冰岛 芬兰 维京 峡湾 北歐 冰島",
            "נורדי* סקנדינבי* נורווגי* נורבגי* שוודי* שבדי* דנמרק איסלנד* פינלנד* ויקינג* פיורד*",
        ])
    },
    Mood {
        kin: &[Kin::Desert, Kin::Candy, Kin::Brutal],
        tints: Some(
            tints(
                tint(340, 40),
                tint(84, 30),
                tint(350, 190),
                tint(192, 120),
                tint(68, 150),
            )
            .vivid(130),
        ),
        pattern: Some(Pattern::Confetti),
        signs: &["sun", "guitar", "skull", "flower"],
        ..mood([
            "mexico mexican* latin* salsa day_of_the_dead taco tacos burrito* tequila* chili aztec* mayan* 🌮 🇲🇽",
            "المكسيك مكسيكي*",
            "mexiko mexikan*",
            "méxico mexican* día_de_muertos día_de_los_muertos",
            "meksyk* meksykańsk*",
            "méxico mexican*",
            "мексик*",
            "meksika*",
            "墨西哥",
            "מקסיקו מקסיקני* לטיני* סלסה טאקו בוריטו טקילה יום_המתים",
        ])
    },
    Mood {
        kin: &[Kin::Riviera, Kin::Botanical, Kin::Brutal],
        tints: Some(
            tints(
                tint(162, 42),
                tint(108, 24),
                tint(148, 160),
                tint(95, 165),
                tint(255, 140),
            )
            .vivid(125),
        ),
        scene: Some(Scene::Rays),
        signs: &["tree-palm", "sun", "volleyball", "drum"],
        ..mood([
            "brazil* rio_de_janeiro samba bossa_nova copacabana amazon* 🇧🇷",
            "برازيل* ريو سامبا الأمازون",
            "brasilien brasilian* samba amazonas",
            "brasil* samba amazonas",
            "brazyli* samba amazoni*",
            "brasil* rio_de_janeiro samba* copacabana amazônia",
            "бразили* бразильск* самба амазон*",
            "brezilya* samba amazon*",
            "巴西 里约 桑巴 亚马逊",
            "ברזיל ברזילאי* ריו_דה_ז'ניירו ריו סמבה בוסה_נובה קופקבנה אמזונס",
        ])
    },
    Mood {
        kin: &[Kin::Vinyl, Kin::Brutal, Kin::Dusk],
        tints: Some(
            tints(
                tint(345, 48),
                tint(80, 28),
                tint(355, 185),
                tint(72, 160),
                tint(60, 150),
            )
            .vivid(130),
        ),
        pattern: Some(Pattern::Leaves),
        signs: &["flower", "sun", "sparkles", "gem"],
        ..mood([
            "india* bollywood mumbai delhi henna taj_mahal curry diwali holi 🇮🇳",
            "الهند هندي* بوليوود حناء",
            "indien indisch* bollywood henna",
            "india indio* bollywood henna",
            "indyjsk* bollywood henna indii",
            "índia indian* bollywood henna",
            "индия индии индийск* болливуд хна",
            "hindistan hint bollywood",
            "印度 宝莱坞",
            "הודו הודי הודית הודים בוליווד* מומבאי טאג_מהאל חינה קארי",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Paper, Kin::Riviera, Kin::Autumn],
        scene: Some(Scene::Rooftops),
        signs: &["house", "church", "cat", "barrel"],
        ..mood([
            "village* town towns rooftop* roofs cottage* alley* balcony balconies 🏘",
            "قرية* قرى بلدة* سطوح أزقة",
            "dorf* altstadt* dächer* gasse*",
            "pueblo* aldea* tejado* callejón*",
            "wioska wioski miasteczk* dachy dachów chatk* starówk*",
            "aldeia* vilarejo* telhado* beco becos",
            "деревня деревни деревушк* посёлок село крыша крыши переул*",
            "köy köyler* kasaba* çatı çatılar",
            "村庄 小镇 古镇 屋顶 胡同 村莊 小鎮 屋頂",
            "כפר כפרים עיירה עיירות קוטג קוטג'ים גג גגות סמטה סמטאות מרפסת מרפסות מושבה מושבות עיר_עתיקה",
        ])
    },
    Mood {
        dark: 4,
        kin: &[Kin::Autumn, Kin::Vinyl, Kin::Paper],
        tints: Some(tints(
            tint(46, 28),
            tint(78, 30),
            tint(70, 135),
            tint(24, 105),
            tint(62, 110),
        )),
        signs: &["flame", "lamp", "moon"],
        ..mood([
            "candle* candlelight* candlelit lamplight hanukkah* chanukah* menorah* lamp lamps lantern* 🕯",
            "شمعة* شموع مصباح مصابيح",
            "kerze* lampe lampen laterne*",
            "vela velas lámpara* farol*",
            "świeca świece świeczk* lampa lampy latarni*",
            "vela velas lâmpada* lanterna*",
            "свеча свечи лампа лампы фонар*",
            "mum mumlar lamba* kandil*",
            "蜡烛 烛光 蠟燭 台灯 油灯",
            "נר נרות אור_נרות חנוכה חנוכיה חנוכייה מנורה מנורות פנס פנסים עששית עששיות",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Autumn, Kin::Vinyl, Kin::Paper],
        tints: Some(tints(
            tint(50, 30),
            tint(72, 28),
            tint(54, 130),
            tint(28, 120),
            tint(66, 115),
        )),
        weather: Some(Weather::Embers),
        signs: &["house", "sofa", "lamp", "coffee"],
        ..mood([
            "cozy cosy home hygge snug blanket* fireplace* cabin* comfy comfort* cinnamon* spice spices spicy bedroom* \
             living_room* attic* house houses 🏠 🏡 🛋",
            "بيت* منزل* مريح* دفء كوخ* قرفة غرفة_نوم غرفة_معيشة",
            "gemütlich* zuhause daheim heimelig* kuschel* kuschlig* kamin* hütte* zimt* schlafzimmer* wohnzimmer* \
             dachboden haus häuser",
            "acogedor* hogar* casa casita* cabaña* chimenea* canela dormitorio* sala_de_estar ático",
            "przytuln* dom domek domow* chata kominek kominka cynamon* sypialni* strych",
            "aconchegante* aconchego lar casa casinha* cabana* lareira* canela sala_de_estar sótão",
            "уют* дом дома домашн* домик изба избушк* камин* корица спальн* гостиная чердак*",
            "ev evim evimiz rahat kulübe* sıcacık tarçın* yatak_odası oturma_odası",
            "家 温馨 舒适 小屋 壁炉 溫馨 舒適 肉桂 卧室 客厅 阁楼 臥室 客廳 閣樓 房子 屋子",
            "נעימ* ביתי* בית בתים נוח נוחה שמיכה שמיכות קמין קמינים בקתה בקתות צימר צימרים קינמון תבלינים ספה סלון \
             חדר_שינה עליית_גג",
        ])
    },
    Mood {
        kin: &[Kin::Paper, Kin::Vinyl, Kin::Autumn, Kin::Newsroom],
        // A brass lamp by night, and oxblood leather by day.
        tints: Some(tints(tint(50, 28), tint(78, 28), tint(76, 110), tint(156, 70), tint(68, 100)).noon(tint(26, 125))),
        font: Some("Palatino Linotype"),
        signs: &["library", "book-open", "lamp-desk", "glasses"],
        ..mood([
            "library libraries books book reading reader novel novels literature* poem* poet* story stories 📚 📖",
            "مكتبة* كتاب* كتب قراءة رواية* روايات شعر قصيدة*",
            "bibliothek* bücher* buch* lesen romane* gedicht* literatur*",
            "biblioteca* libro* lectura* leer novela* poesía* poema* literatura",
            "bibliotek* książ* czytani* powieś* wiersz* poezj* literatur*",
            "biblioteca* livro* livraria* leitura* romance* poesia* poema* literatura",
            "библиотек* книга книги книжн* чтени* роман романы стихи поэзи* литератур*",
            "kütüphane* kitap* kitab* okuma* roman romanlar şiir* edebiyat",
            "图书馆 书 书房 书店 阅读 小说 诗 诗歌 圖書館 書房 閱讀",
            "ספרייה ספריה ספריות ספר ספרים קריאה סיפור סיפורים רומן רומנים ספרות שירה משורר*",
        ])
    },
    Mood {
        weight: 9,
        dark: -3,
        kin: &[Kin::Desk, Kin::Blueprint, Kin::Paper],
        pattern: Some(Pattern::Grid),
        font: Some("Segoe Print"),
        signs: &["pencil", "backpack", "ruler", "school", "graduation-cap"],
        ..mood([
            "school* student* study studying homework* classroom* university* college* notebook* math* teacher* \
             stationery planner* sticky_note* graduation* calendar* 🏫 🎒 ✏ 🎓",
            "مدرسة* مدارس دراسة* طالب* طلاب جامعة* دفتر*",
            "schule* schüler* student* studium lernen universität* schulheft*",
            "escuela* colegio* estudiante* estudio estudiar universidad* cuaderno*",
            "szkoł* szkoln* student* studia nauka uniwersytet* zeszyt*",
            "escola* estudante* estudo estudar universidade* faculdade caderno*",
            "школ* студент* учёба учёбы учебн* университет* тетрад*",
            "okul* öğrenci* üniversite* defter* ders",
            "学校 学习 学生 大学 课堂 笔记本 學校 學習 學生 大學",
            "בית_ספר בתי_ספר לימוד* תלמיד* סטודנט* אוניברסיט* כיתה כתה כיתות מורה מורים מחברת מחברות שיעורים \
             שיעורי_בית מתמטיק* לוח_שנה",
        ])
    },
    // White and colored chalk on green slate.
    Mood {
        weight: 12,
        dark: 3,
        kin: &[Kin::Blueprint, Kin::Paper, Kin::Desk],
        tints: Some(
            tints(tint(163, 36), tint(150, 12), tint(97, 105), tint(12, 85), tint(92, 60))
                .on(&[Night::Rich, Night::Inset], &[]),
        ),
        icons: Some(Icons::Sketch),
        font: Some("Segoe Print"),
        signs: &["pencil", "school", "ruler"],
        ..mood([
            "chalkboard* chalk chalky blackboard* slate_board",
            "سبورة طباشير",
            "kreidetafel* kreide tafel schultafel*",
            "pizarra* pizarrón tiza",
            "tablica tablicy kreda",
            "lousa quadro_negro giz",
            "мел мелом мелки школьная_доска",
            "kara_tahta tebeşir",
            "黑板 粉笔 粉筆",
            "לוח_גיר לוח_גירים לוח_שחור לוח_כיתה גיר גירים",
        ])
    },
    Mood {
        weight: 9,
        dark: -2,
        kin: &[Kin::Mono, Kin::Desk, Kin::Newsroom, Kin::Concrete],
        tints: Some(
            tints(
                tint(255, 18),
                tint(245, 8),
                tint(256, 125),
                tint(200, 75),
                tint(245, 55),
            )
            .vivid(85),
        ),
        signs: &["briefcase", "building-2", "chart-line", "pen-tool"],
        ..mood([
            "office* work business* professional* corporate finance* bank banking serious startup* law lawyer* legal \
             attorney* real_estate accounting consulting focus* productiv* money cash 💼",
            "مكتب عمل أعمال مهني* احترافي* بنك جاد مالي* نقود",
            "büro* arbeit* geschäft* professionell* bank seriös* finanz* geld",
            "oficina* trabajo* negocio* profesional* banco serio seria finanzas dinero",
            "biuro biura biurow* praca pracy biznes* profesjonaln* bank poważn* finans* pieniądze",
            "escritório* trabalho* negócio* profissional* banco sério séria finanças dinheiro",
            "офис* работа работы бизнес* профессионал* делов* банк финанс* деньги",
            "ofis* iş işyeri profesyonel* banka ciddi kurumsal finans nakit",
            "办公 办公室 工作 商务 专业 金融 辦公 商務 專業 金钱 金錢",
            "משרד משרדים משרדי* עבודה עסק עסקי* מקצועי* בנק בנקים פיננס* כספים מזומנים סטארטאפ* סטארט_אפ* עורך_דין \
             משפטי* רציני* פוקוס",
        ])
    },
    Mood {
        weight: 11,
        dark: 1,
        kin: &[Kin::Paper, Kin::Concrete, Kin::Vinyl],
        tints: Some(tints(
            tint(20, 30),
            tint(78, 28),
            tint(27, 155),
            tint(84, 125),
            tint(80, 120),
        )),
        font: Some("Palatino Linotype"),
        signs: &["castle", "swords", "shield", "crown", "scroll"],
        ..mood([
            "castle* medieval knight* dragon* kingdom* king kings queen queens royal palace* throne* prague vienna \
             budapest krakow moscow kremlin edinburgh fortress* sword* shield* crown crowns hero heroes heroic epic \
             legend* legendary 🏰 ⚔ 🐲",
            "قلعة* قلاع قصر قصور فارس فرسان تنين مملكة* ملكي* ملوك سيف سيوف تاج بطل",
            "burg burgen schloss schlösser ritter* drache* mittelalter* königreich könig* palast* prag wien budapest \
             moskau schwert* krone kronen held helden",
            "castillo* medieval* caballero* dragón dragones reino* rey reyes reina* palacio* espada* corona coronas \
             héroe*",
            "zamek zamki zamku rycerz* rycersk* smok smoki średniowiecz* król* pałac* wawel praga miecz* korona korony",
            "castelo* medieval* cavaleiro* dragão dragões reino* rei reis rainha* palácio* espada* coroa coroas herói*",
            "замок замка замки рыцар* дракон* средневеков* король королев* дворец дворц* кремль прага меч мечи корона \
             герой",
            "kale kaleler şato* şövalye* ejderha* ortaçağ* orta_çağ krallık kraliyet kral kraliçe* saray* kılıç* taç \
             kahraman*",
            "城堡 骑士 龙 中世纪 王国 宫殿 皇家 騎士 龍 中世紀 宮殿 古堡 剑 皇冠 英雄 劍",
            "טירה טירות טירת ארמון ארמונות אביר אבירים דרקונ* ממלכה ממלכת מלך מלכים מלכה מלכותי* כתר כתרים \
             ימי_ביניים חרב חרבות מגן מבצר* מצודה גיבור* פראג",
        ])
    },
    // Stone in the light, and stained glass in the dark.
    Mood {
        kin: &[Kin::Paper, Kin::Concrete, Kin::Vinyl],
        tints: Some(
            tints(tint(272, 46), tint(82, 20), tint(80, 140), tint(20, 165), tint(74, 105)).noon(tint(268, 150)),
        ),
        font: Some("Constantia"),
        signs: &["church", "bell", "book-open"],
        ..mood([
            "cathedral* church churches angel angels angelic chapel* monastery monasteries monastic abbey* convent* \
             temple* shrine* stained_glass bible",
            "كنيسة كنائس كاتدرائية* معبد معابد ملاك ملائكة",
            "kathedrale* kirche kirchen kapelle* kloster klöster* abtei* tempel* engel* bibel",
            "catedral* iglesia* capilla* monasterio* abadía* convento* templo* ángel ángeles biblia",
            "katedra katedry kościół kościoły kaplic* klasztor* opactwo świątyni* anioł* biblia",
            "catedral catedrais igreja* capela* mosteiro* abadia* convento* templo* anjo anjos bíblia",
            "собор соборы церковь церкви храм* часовн* монастыр* аббатств* ангел ангелы ангельск* библия",
            "katedral* kilise* şapel* manastır* tapınak tapınağ* melek melekler",
            "教堂 修道院 寺庙 寺廟 神庙 神廟 寺院 天使 圣经",
            "קתדרל* כנסייה כנסיה כנסיות מנזר* מקדש* בית_מקדש בית_כנסת בתי_כנסת מלאך מלאכים ויטראז* תנך",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Paper, Kin::Riviera, Kin::Desert],
        tints: Some(tints(
            tint(228, 34),
            tint(80, 24),
            tint(30, 145),
            tint(208, 90),
            tint(70, 105),
        )),
        pattern: Some(Pattern::Hills),
        signs: &["compass", "map", "plane", "luggage", "train-front", "globe"],
        ..mood([
            "travel* trip trips journey* road roads roadtrip highway* adventure* train trains railway* passport* map \
             maps explor* airplane* airport* flight* flying pilot* aviat* motel* route_66 compass* globe globes atlas \
             plane planes bus buses truck trucks camper* 🗺 ✈ 🚂 🧳",
            "سفر* رحلة* رحلات طريق قطار* مغامرة* مغامرات خريطة* طائرة* مطار* بوصلة حافلة شاحنة",
            "reise* reisen autobahn* abenteuer* zug züge bahnhof* landkarte* weltreise flugzeug* flughafen* fliegen \
             kompass* globus bus busse lkw wohnmobil*",
            "viaje* viajar viajero* carretera* camino caminos aventura* tren trenes mapa mapas avión aviones \
             aeropuerto* vuelo* brújula* globo_terráqueo autobús autobuses camión camiones",
            "podróż* podróżn* droga drogi przygod* pociąg* mapa mapy wyprawa samolot* lotnisk* kompas* globus autobus* \
             ciężarówk*",
            "viagem viagens viajar viajante* estrada* aventura* trem trens mapa mapas avião aviões aeroporto* voo \
             bússola* globo_terrestre ônibus caminhão",
            "путешеств* дорога дороги дорожн* приключен* поезд* карта карты самолёт* аэропорт* компас* глобус* \
             автобус* грузовик*",
            "seyahat* yolculuk* yol yollar macera* tren trenler harita* uçak* havaalanı pusula* otobüs* kamyon*",
            "旅行 旅途 公路 冒险 火车 地图 冒險 火車 地圖 飞机 机场 飛機 指南针 地球仪 巴士 卡车 卡車",
            "מסע מסעות טיול* דרך דרכים כביש כבישים הרפתק* מפה מפות רכבת רכבות מטוס* טיסה טיסות תעופה שדה_תעופה \
             נמל_תעופה מצפנ* גלובוס* אוטובוס* משאית מלון בית_מלון תייר*",
        ])
    },
    Mood {
        weight: 9,
        dark: -1,
        kin: &[Kin::Brutal, Kin::Mono, Kin::Paper],
        tints: Some(
            tints(
                tint(250, 12),
                tint(85, 12),
                tint(27, 190),
                tint(258, 180),
                tint(92, 160),
            )
            .vivid(125),
        ),
        scene: Some(Scene::Shapes),
        signs: &["palette", "brush", "shapes", "frame"],
        ..mood([
            "art artist* artsy painting* painter* paint museum* gallery galleries sculpture* canvas watercolor* \
             bauhaus abstract* creativ* art_nouveau impressionis* cubis* surrealis* expressionis* constructivis* \
             suprematis* de_stijl 🎨 🖼",
            "فن فني* فنان* رسم رسام* متحف* لوحة* لوحات إبداع* تكعيبي* سريالي*",
            "kunst* künstler* malerei* gemälde* museum* galerie* bauhaus abstrakt* kreativ* jugendstil kubis* \
             surrealis* konstruktivis*",
            "arte artes artist* artístic* pintura* pintor* museo* galería* lienzo* abstract* creativ* cubis* \
             surrealis*",
            "sztuka sztuki artyst* malarstw* malarsk* obraz obrazy muzeum galeri* abstrak* kreatywn* kubiz* surrealiz* \
             konstruktywiz*",
            "arte artes artist* artístic* pintura* pintor* museu* galeria* abstrat* criativ* cubis* surrealis* \
             construtivis*",
            "искусств* художник* художествен* живопис* картина картины музей музея галере* абстракт* творчеств* \
             творческ* кубизм* сюрреал* конструктивизм* супрематизм*",
            "sanat* resim resimler ressam* müze* galeri* tuval* soyut yaratıcı* kübizm sürreal*",
            "艺术 绘画 画家 油画 博物馆 美术 抽象 藝術 繪畫 美術 创意 立体主义 超现实",
            "אמנות אמנותי* אומנות אומנותי* אמן אמנים ציור* צייר* מוזיאונ* גלרי* פסל פסלים צבעי_מים באוהאוס מופשט* \
             אבסטרקט* יצירתי* אימפרסיוני* סוריאליסט*",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Vinyl, Kin::Glass, Kin::Newsroom],
        tints: Some(
            tints(tint(16, 38), tint(42, 22), tint(24, 185), tint(82, 130), tint(78, 125))
                .on(&[Night::Black, Night::Deep], &[Day::Turned, Day::Paper]),
        ),
        scene: Some(Scene::Rays),
        film: Some(Film::Vignette),
        signs: &["clapperboard", "ticket", "film", "popcorn", "drama"],
        ..mood([
            "cinema* movie movies film films hollywood theater* theatre* opera* drama popcorn* 🎬 🎥 🍿 🎭",
            "سينما* فيلم أفلام مسرح* أوبرا هوليوود",
            "kino* film* theater* oper opern* hollywood",
            "cine cines película* teatro* ópera* hollywood",
            "kino kina film filmy filmow* teatr* opera opery hollywood",
            "cinema* filme* teatro* ópera* hollywood",
            "кино кинотеатр* фильм* театр* опера оперы голливуд",
            "sinema* film filmler* tiyatro* opera* hollywood",
            "电影 影院 戏剧 剧院 歌剧 好莱坞 電影 戲劇 劇院",
            "קולנוע* סרט סרטים סינמה הוליווד* תיאטר* תאטר* אופרה דרמה דרמטי* פופקורן",
        ])
    },
    Mood {
        weight: 9,
        dark: -2,
        kin: &[Kin::Riviera, Kin::Paper, Kin::Candy],
        tints: Some(tints(
            tint(25, 30),
            tint(74, 28),
            tint(27, 170),
            tint(142, 100),
            tint(75, 130),
        )),
        pattern: Some(Pattern::Checks),
        signs: &["utensils", "chef-hat", "croissant", "pizza", "wheat"],
        ..mood([
            "food foods kitchen* cooking chef restaurant* bakery bakeries bread* pizza* burger* breakfast* picnic* \
             cheese* egg eggs butter buttery fast_food waffle* pancake* rice pasta* salad* vegetable* tomato* carrot* \
             onion* garlic baker bakers cucumber* 🍕 🍔 🥖 🍞 🍝",
            "طعام مطبخ* طبخ مطعم* خبز مخبز فطور بيتزا جبن",
            "essen küche* kochen restaurant* bäckerei* brot* frühstück* picknick* pizza* käse*",
            "comida* cocina* restaurante* panadería* pan desayuno* pícnic pizza* queso*",
            "jedzenie kuchnia kuchni gotowanie restauracj* piekarni* chleb* śniadani* piknik* pizza serowy serowa",
            "comida* cozinha* restaurante* padaria* pão pães café_da_manhã piquenique* pizza* queijo*",
            "еда кухня кухни ресторан* пекарн* хлеб* завтрак* пикник* пицца сыр сырн*",
            "yemek* mutfak* restoran* fırın ekmek* kahvaltı* piknik* pizza* peynir*",
            "食物 美食 厨房 餐厅 面包 早餐 野餐 披萨 廚房 餐廳 麵包 奶酪 芝士 起司",
            "אוכל מאכלים מזון מטבח* בישול* מסעד* מאפייה מאפיה לחם לחמים לחמניה לחמנייה לחמניות פיצה פיצות המבורגר* \
             פיקניק* גבינה גבינות ביצים חמאה פסטה סלט סלטים ירקות חומוס פלאפל ארוחת_בוקר ארוחת_צהריים ארוחת_ערב",
        ])
    },
];
