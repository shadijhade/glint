//! How something feels, how it looks, and what time it is from.

use super::super::super::{Film, Icons, Pattern, Scene, Weather};
use super::super::families::Kin;
use super::super::story::{Day, Night, tint, tints};
use super::{Mood, mood};

/// The moods that say how a thing is.
pub(super) const MOODS: &[Mood] = &[
    Mood {
        weight: 5,
        kin: &[Kin::Fog, Kin::Mono, Kin::Paper, Kin::Sakura],
        signs: &["leaf", "feather", "flower-2"],
        ..mood([
            "calm calming peace peaceful zen quiet tranquil* serene serenity relax* meditat* yoga silence silent still \
             spa lazy sunday* wabi_sabi 🧘 ☮",
            "هادئ* هدوء سلام سكينة صمت استرخاء تأمل",
            "ruhe ruhig* frieden friedlich* still stille* entspann* meditat* zen",
            "calma tranquil* paz pacífico silencio* relaj* sereno serena serenidad zen",
            "spokój spokojn* cisza cichy cicha ciche relaks* medytac* zen",
            "calma calmo tranquil* paz silêncio silencios* relax* sereno serena serenidade zen",
            "спокой* тишина тихий тихая тихое покой умиротвор* медитац* дзен",
            "sakin* huzur* sessiz* dingin* rahatla* zen",
            "平静 宁静 安静 禅 禅意 放松 静谧 平靜 寧靜 安靜",
            "רגוע* רוגע שלווה שלוה שליו* שלום שקט שקטה זן יוגה מדיטצי* נינוח* מרגיע* דממה שבת",
        ])
    },
    Mood {
        weight: 8,
        dark: -3,
        kin: &[Kin::Candy, Kin::Riviera, Kin::Brutal],
        tints: Some(tints(tint(60, 36), tint(92, 36), tint(48, 180), tint(350, 170), tint(90, 150)).vivid(125)),
        pattern: Some(Pattern::Confetti),
        signs: &["face-grinning", "sun", "party-popper", "balloon"],
        ..mood([
            "happy happiness joy joyful cheerful fun funny smile* laugh* playful hello friend friends friendship 😀 😊 😄 \
             🙂",
            "سعيد* سعادة فرح* مرح* بهجة صديق أصدقاء صداقة",
            "glücklich* glück fröhlich* freude spaß lustig* freund* freundschaft*",
            "feliz felices felicidad alegr* divertid* sonrisa* amigo* amiga* amistad",
            "szczęście szczęśliw* radość radosn* wesoł* zabawn* przyjaci* przyjaźń",
            "feliz felizes felicidade alegr* divertid* sorriso* amigo* amiga* amizade",
            "счастье счастлив* радость радостн* весёл* веселье улыбка друг друзья дружба",
            "mutlu* neşe neşeli sevinç* eğlence* eğlenceli gülümse* arkadaş* dostluk",
            "快乐 开心 幸福 欢乐 快樂 開心 歡樂 朋友 友谊",
            "שמח שמחה שמחים אושר מאושר* כיף כיפי* חיוכ* צחוק מצחיק* עליז* חבר חברים חברות",
        ])
    },
    Mood {
        weight: 9,
        dark: 3,
        kin: &[Kin::Glass, Kin::Fog, Kin::Mono],
        tints: Some(
            tints(
                tint(250, 28),
                tint(240, 14),
                tint(250, 80),
                tint(290, 60),
                tint(245, 50),
            )
            .vivid(70),
        ),
        weather: Some(Weather::Rain),
        signs: &["cloud-rain", "droplet", "umbrella"],
        ..mood([
            "sad sadness melanchol* lonely loneliness tears gloom gloomy somber sorrow* heartbreak* funeral* mourning \
             😢 😭 💔",
            "حزين* حزن وحيد* وحدة دموع كئيب* كآبة",
            "traurig* trauer melanchol* einsam* tränen",
            "triste tristes tristeza melancol* solitari* soledad lágrima*",
            "smutn* smutek melanchol* samotn* łzy",
            "triste tristes tristeza melancol* solitári* solidão lágrima* saudade*",
            "грусть грустн* печаль печальн* меланхол* одинок* одиночеств* слёзы тоска",
            "üzgün* hüzün* hüzünlü melankol* yalnız* gözyaşı*",
            "悲伤 忧郁 孤独 难过 眼泪 伤心 悲傷 憂鬱 孤獨",
            "עצוב* עצב עצבות בודד* בדידות לבד דמעה דמעות לב_שבור שברון_לב מלנכולי* קודר*",
        ])
    },
    Mood {
        weight: 5,
        dark: -1,
        kin: &[Kin::Aurora, Kin::Porcelain, Kin::Fog],
        tints: Some(tints(
            tint(236, 34),
            tint(214, 18),
            tint(226, 110),
            tint(186, 85),
            tint(220, 65),
        )),
        signs: &["snowflake", "wind", "droplets"],
        ..mood([
            "cold cool chill chilly fresh refreshing 🥶",
            "بارد* برد منعش*",
            "kalt kalte* kühl* frisch*",
            "frío fría fríos fresco fresca refrescante",
            "zimny zimna zimne chłód chłodn* śwież*",
            "frio fria fresco fresca refrescante",
            "холод холодн* свеж* прохлад*",
            "soğuk* serin* taze ferah*",
            "冷 清凉 清爽 凉爽 冰冷 清涼 涼爽",
            "קר קרה קרים קור קריר* רענן* מרענן* צונן",
        ])
    },
    Mood {
        weight: 5,
        kin: &[Kin::Autumn, Kin::Desert, Kin::Vinyl],
        tints: Some(tints(
            tint(40, 32),
            tint(65, 30),
            tint(46, 145),
            tint(24, 140),
            tint(66, 125),
        )),
        signs: &["sun", "flame", "thermometer-sun"],
        ..mood([
            "warm warmth hot toasty 🥵",
            "دافئ* حار* حرارة",
            "warm warme* heiß*",
            "cálido cálida cálidos cálidas caliente* calor",
            "ciepły ciepła ciepłe ciepło gorąc*",
            "quente* calor caloroso calorosa",
            "тёплый тёплая тёплое тёплые тепло горяч* жарк*",
            "sıcak* ılık*",
            "温暖 暖色 暖 炎热 溫暖 炎熱",
            "חם חמה חמימ* לוהט* חמסינ*",
        ])
    },
    Mood {
        weight: 3,
        dark: 9,
        kin: &[Kin::Mono, Kin::Glass, Kin::Concrete],
        signs: &["moon", "eclipse"],
        ..mood([
            "dark darkness shadow* moody 🌑 🖤",
            "داكن* ظلام مظلم* غامق* ظل",
            "dunkel* dunkl* finster* schatten",
            "oscuro oscura oscuros oscuridad sombra* tiniebla*",
            "ciemny ciemna ciemne ciemno* mrok mroczn* cień cienie",
            "escuro escura escuros escuridão sombra* trevas",
            "тёмный тёмная тёмное темнот* мрак мрачн* тень тени",
            "karanlık* koyu gölge*",
            "黑暗 暗 深色 暗色 阴影 陰影",
            "כהה כהים כהות חשוכ* חושך חשכה חשיכה אפל אפלה אפלולי* צל צללים צללית*",
        ])
    },
    Mood {
        weight: 3,
        dark: -9,
        kin: &[Kin::Riviera, Kin::Mono, Kin::Porcelain],
        signs: &["sun", "lightbulb"],
        ..mood([
            "light bright* day daylight airy 🤍",
            "فاتح* مشرق* مضيء* ضوء نهار نور",
            "helle* hell tag tageslicht licht lichter",
            "claro clara claros claridad luz luces luminos* brillante* día",
            "jasny jasna jasne światło światła dzień",
            "claro clara claros claridade luz luzes luminos* brilhante* dia",
            "светл* свет день дневн* ярк*",
            "aydınlık* ışık* açık gündüz parlak*",
            "明亮 亮 浅色 白天 光 亮色 淺色",
            "בהיר* אור מואר* יום אור_יום אוורירי*",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Mono],
        signs: &["circle", "asterisk"],
        ..mood([
            "minimal* simple* simplicity clean* plain basic empty tidy less sleek modern modernist* contemporary \
             monochrom* neumorphism flat_design material_design swiss_design mono",
            "بسيط* بساطة نظيف* فارغ* حديث* عصري*",
            "minimal* schlicht* einfach* sauber* aufgeräumt* modern* monochrom*",
            "minimal* simple simples sencill* limpio limpia vacío moderno moderna monocromátic*",
            "minimal* prosty prosta proste prostota czyst* pusty nowoczesn* monochromatyczn*",
            "minimal* simples simplicidade limpo limpa vazio moderno moderna monocromátic*",
            "минимал* простой простая простое простота чист* пусто* современн* монохром*",
            "minimal* sade sadelik basit* temiz* modern monokrom",
            "极简 简约 简单 干净 简洁 極簡 簡約 簡單 乾淨 现代 单色 現代 單色",
            "מינימל* פשוט* פשטות נקי נקייה נקיה נקיים מודרני* עכשווי* מסודר* שטוח* מונוכרומ* בסיסי*",
        ])
    },
    // As plain to read as it gets: black, white, and one color that nobody overlooks.
    Mood {
        weight: 12,
        kin: &[Kin::Mono, Kin::Brutal],
        tints: Some(
            tints(tint(0, 0), tint(0, 0), tint(100, 160), tint(200, 120), tint(96, 140))
                .noon(tint(262, 190))
                .on(&[Night::Black], &[Day::White])
                .vivid(130),
        ),
        signs: &["circle", "zap"],
        ..mood([
            "high_contrast contrast* accessible accessibility",
            "تباين_عالي تباين*",
            "hoher_kontrast kontrast* hochkontrast*",
            "alto_contraste contraste*",
            "wysoki_kontrast kontrast*",
            "alto_contraste contraste*",
            "высокий_контраст контраст*",
            "yüksek_kontrast kontrast*",
            "高对比度 高对比 对比度 高對比",
            "ניגודיות_גבוהה ניגודיות ניגוד ניגודים קונטרסט* נגיש*",
        ])
    },
    // One color that goes to another.
    Mood {
        weight: 7,
        kin: &[Kin::Dusk, Kin::Aurora, Kin::Riviera],
        signs: &["palette", "droplet"],
        ..mood([
            "gradient* ombre duotone",
            "تدرج* متدرج*",
            "farbverlauf* verlauf",
            "degradado* gradiente*",
            "gradient*",
            "degradê gradiente*",
            "градиент*",
            "gradyan* renk_geçişi",
            "渐变 漸變",
            "גרדיאנט* מדורג* הדרגתי* מעבר_צבע* מעברי_צבע* אומברה",
        ])
    },
    Mood {
        weight: 6,
        kin: &[Kin::Vinyl, Kin::Paper, Kin::Old],
        film: Some(Film::Grain),
        signs: &["radio", "camera", "hourglass"],
        ..mood([
            "retro* vintage* old oldschool nostalg* antique* classic* ancient radio radios tv television* telephone* \
             gramophone* gruvbox 📻 🕰",
            "ريترو قديم* عتيق* كلاسيك* حنين راديو تلفاز هاتف",
            "retro* vintage* alt alte altes alter altmodisch* nostalg* antik* klassisch* radio radios fernseher* \
             telefon* grammophon*",
            "retro* vintage antiguo antigua antiguos viejo vieja nostalg* clásico* clásica* radio radios televisor* \
             teléfono* gramófono*",
            "retro* vintage stary stara stare staroświeck* nostalg* antyczn* klasyczn* radio telewizor* telefon*",
            "retrô* vintage antigo antiga antigos velho velha nostalg* clássico* clássica* rádio rádios televisão \
             telefone* gramofone*",
            "ретро* винтаж* старый старая старое старые старинн* ностальг* классическ* классика радио телевизор* \
             телефон* граммофон*",
            "retro* vintage eski eskiler nostalj* antika* klasik* radyo* televizyon* telefon* gramofon*",
            "复古 怀旧 古典 老式 古老 旧时光 復古 懷舊 收音机 电视 电话 留声机 電視 電話",
            "רטרו וינטג* ישן ישנה ישנים ישנות עתיק* אנטיק* נוסטלגי* קלאסי* של_פעם רדיו טלוויזי* טלפונ* גרמופונ*",
        ])
    },
    Mood {
        weight: 9,
        dark: -2,
        kin: &[Kin::Paper, Kin::Botanical, Kin::Porcelain],
        tints: Some(tints(tint(15, 26), tint(60, 24), tint(10, 110), tint(150, 60), tint(18, 90)).vivid(80)),
        pattern: Some(Pattern::Leaves),
        font: Some("Segoe Script"),
        signs: &["flower", "coffee", "spool", "cake-slice"],
        ..mood([
            "grandma* grandmother* granny grannies grandpa* grandfather* nana 👵 👴",
            "جدة* جدتي جدي",
            "oma omas großmutter* opa opas großvater*",
            "abuela* abuelo* abuelit*",
            "babcia babci* dziadek dziadk*",
            "avó avós vovó",
            "бабушк* дедушк*",
            "babaanne* anneanne* büyükanne* nine dede dedem",
            "奶奶 外婆 祖母 爷爷 外公 爺爺",
            "סבתא* סבתות סבא סבים",
        ])
    },
    Mood {
        weight: 9,
        dark: -2,
        kin: &[Kin::Autumn, Kin::Desk, Kin::Riviera],
        tints: Some(tints(tint(40, 30), tint(78, 26), tint(28, 135), tint(158, 62), tint(72, 115)).vivid(95)),
        signs: &["house", "heart", "sofa"],
        ..mood([
            "family families mother mom mommy father dad daddy parent sister brother",
            "عائلة عائلي* أمي ماما أبي بابا أخت أخي",
            "familie* mutter* mama vater* papa eltern schwester* bruder*",
            "familia* familiar* madre* mamá padre* papá hermana* hermano*",
            "rodzin* mama mamy tata taty siostr* brat bracia",
            "família* mãe mães papai irmã* irmão*",
            "семья семейн* мама мамы папа папы сестра брат",
            "aile* anne annem baba babam kardeş*",
            "家庭 家人 妈妈 爸爸 媽媽 姐妹 兄弟",
            "משפחה משפחות משפחתי* אמא אימא אבא הורים אחות אחיות אחים",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Arcade, Kin::Space, Kin::Terminal, Kin::Glass],
        tints: Some(
            tints(
                tint(262, 40),
                tint(240, 12),
                tint(196, 145),
                tint(340, 210),
                tint(102, 150),
            )
            .vivid(120),
        ),
        scene: Some(Scene::City),
        signs: &["cpu", "bot", "orbit", "zap"],
        ..mood([
            "future futur* cyberpunk* cyber sci_fi scifi science_fiction technolog* tech digital hologram* \
             artificial_intelligence ai 🛸",
            "مستقبل* سايبربانك تقنية تقني خيال_علمي رقمي* ذكاء_اصطناعي الذكاء_الاصطناعي",
            "zukunft* futurist* cyberpunk* technik* technologie* digital* künstliche_intelligenz",
            "futuro futurist* cyberpunk* ciberpunk* tecnolog* digital* ciencia_ficción inteligencia_artificial",
            "przyszłość przyszłości futuryst* cyberpunk* technologi* cyfrow* sztuczna_inteligencja",
            "futuro futurist* cyberpunk* tecnolog* digital* ficção_científica inteligência_artificial",
            "будущ* футурист* киберпанк* технолог* цифров* фантастика искусственный_интеллект нейросет*",
            "gelecek* fütürist* cyberpunk* siberpunk* teknoloj* dijital* bilim_kurgu yapay_zeka",
            "未来 赛博朋克 科技 数字 科幻 未來 賽博朋克 數位 人工智能",
            "עתיד* סייברפאנק* סייבר מדע_בדיוני טכנולוגי* דיגיטל* הולוגרמ* הייטק בינה_מלאכותית",
        ])
    },
    Mood {
        weight: 12,
        dark: 3,
        kin: &[Kin::Arcade],
        scene: Some(Scene::Sunset),
        signs: &["cassette-tape", "boom-box", "joystick", "car"],
        ..mood([
            "80s 80's eighties 1980s synthwave* vaporwave* retrowave* outrun miami synth synths synthesizer* cassette* \
             boombox* vhs walkman* 📼",
            "الثمانينات ثمانينات ثمانيني* كاسيت",
            "80er achtziger* kassette* synthesizer*",
            "80s ochentas ochentero* años_80 años_ochenta casete* sintetizador*",
            "lata_80 lat_80 osiemdziesiąt* kaseta kasety syntezator*",
            "anos_80 anos_oitenta oitentista* fita_cassete sintetizador*",
            "80_е 80_х 80х восьмидесят* кассет* синтезатор*",
            "80ler 80'ler seksenler kaset*",
            "80年代 八十年代 蒸汽波 磁带 合成器",
            "שנות_שמונים שנות_80 שנות_ה_80 אייטיז קלטת קלטות סינתיסייזר* ווקמן",
        ])
    },
    Mood {
        weight: 11,
        dark: -2,
        kin: &[Kin::Old, Kin::Brutal, Kin::Desk],
        signs: &["save", "mouse-pointer", "cassette-tape", "monitor"],
        ..mood([
            "90s 90's nineties 1990s y2k windows_95 windows_98 webcore 💾",
            "التسعينات تسعينات تسعيني*",
            "90er neunziger*",
            "90s noventas noventero* años_90 años_noventa",
            "lata_90 lat_90 dziewięćdziesiąt*",
            "anos_90 anos_noventa",
            "90_е 90_х 90х девяност*",
            "90lar 90'lar doksanlar",
            "90年代 九十年代 千禧年",
            "שנות_תשעים שנות_90 שנות_ה_90 ניינטיז",
        ])
    },
    // Cherry red and mint, chrome and a checkered floor.
    Mood {
        weight: 11,
        dark: -1,
        kin: &[Kin::Candy, Kin::Brutal, Kin::Vinyl],
        tints: Some(
            tints(
                tint(195, 42),
                tint(172, 34),
                tint(21, 185),
                tint(190, 100),
                tint(84, 130),
            )
            .vivid(115),
        ),
        pattern: Some(Pattern::Checks),
        font: Some("Segoe Script"),
        signs: &["cherry", "ice-cream-cone", "disc-3", "car"],
        ..mood([
            "50s 50's fifties 1950s diner* jukebox* rockabilly milkshake* pin_up",
            "الخمسينات خمسينات",
            "50er fünfziger* jukebox* milchshake*",
            "años_50 años_cincuenta cincuentas batido_de_leche",
            "lata_50 lat_50 szafa_grająca",
            "anos_50 anos_cinquenta",
            "50_е 50_х 50х пятидесят* молочный_коктейль",
            "50ler 50'ler ellili",
            "50年代 五十年代 奶昔",
            "שנות_חמישים שנות_50 שנות_ה_50 פיפטיז דיינר* ג'וקבוקס* מילקשייק* רוקבילי",
        ])
    },
    // A walnut sideboard, burnt orange and teal.
    Mood {
        weight: 11,
        kin: &[Kin::Vinyl, Kin::Riviera, Kin::Mono],
        tints: Some(tints(
            tint(52, 28),
            tint(84, 26),
            tint(45, 160),
            tint(196, 90),
            tint(82, 125),
        )),
        scene: Some(Scene::Shapes),
        signs: &["shapes", "lamp-floor", "sofa", "sun"],
        ..mood([
            "60s 60's sixties 1960s mid_century* midcentury*",
            "الستينات ستينات",
            "60er sechziger*",
            "años_60 años_sesenta sesentas",
            "lata_60 lat_60",
            "anos_60 anos_sessenta",
            "60_е 60_х 60х шестидесят*",
            "60lar 60'lar altmışlı",
            "60年代 六十年代",
            "שנות_שישים שנות_ששים שנות_60 שנות_ה_60 סיקסטיז",
        ])
    },
    // Gloss, clear water and a green hill under a blue sky.
    Mood {
        weight: 12,
        dark: -2,
        kin: &[Kin::Riviera, Kin::Porcelain, Kin::Glass],
        tints: Some(
            tints(
                tint(236, 62),
                tint(222, 44),
                tint(232, 160),
                tint(142, 165),
                tint(136, 145),
            )
            .noon(tint(246, 165))
            .on(&[Night::Rich, Night::Blend], &[Day::Blend, Day::Tinted])
            .vivid(120),
        ),
        scene: Some(Scene::Meadow),
        weather: Some(Weather::Bubbles),
        icons: Some(Icons::Glass),
        signs: &["droplets", "leaf", "globe", "sun"],
        ..mood([
            "frutiger_aero aero glossy skeuomorph* liquid_glass windows_xp windows_vista windows_7 bubble bubbles",
            "فروتيجر_آيرو لامع* فقاعات",
            "frutiger_aero glänzend* skeuomorph* seifenblase*",
            "frutiger_aero esqueuomorf* burbuja*",
            "frutiger_aero błyszcząc* skeuomorf* bąbelk*",
            "frutiger_aero esqueuomorf* bolha*",
            "фрутигер_аэро глянцев* пузыр*",
            "frutiger_aero kabarcık* köpük*",
            "拟物 光泽 气泡 泡泡 擬物 光澤 氣泡",
            "פרוטיגר_אירו זכוכית_נוזלית בועה בועות",
        ])
    },
    Mood {
        weight: 11,
        kin: &[Kin::Vinyl],
        signs: &["disc-3", "flower", "turntable", "rainbow"],
        ..mood([
            "70s 70's seventies 1970s hippie* groovy psychedelic* ✌",
            "السبعينات سبعينات",
            "70er siebziger* hippie*",
            "70s setentas setentero* años_70 hippie*",
            "lata_70 lat_70 siedemdziesiąt* hipis*",
            "anos_70 anos_setenta hippie*",
            "70_е 70_х 70х семидесят* хиппи",
            "70ler 70'ler yetmişler hippi*",
            "70年代 七十年代 嬉皮",
            "שנות_שבעים שנות_70 שנות_ה_70 סבנטיז היפי ילדי_פרחים פסיכדלי*",
        ])
    },
    Mood {
        weight: 8,
        dark: -3,
        kin: &[Kin::Candy, Kin::Desk, Kin::Sakura],
        font: Some("Segoe Print"),
        signs: &["heart", "rabbit", "paw-print", "star"],
        ..mood([
            "cute cutie kawaii adorable* girly bunny bunnies rabbit* anime* manga* chibi hamster* hedgehog* kpop k_pop \
             mouse mice coquette barbiecore 🐰 🥰 🎀 🐹",
            "لطيف* كيوت ظريف* أرنب* فأر",
            "süß süße* niedlich* putzig* hase hasen häschen* maus mäuse",
            "lindo linda lindos lindas bonito bonita adorable* tierno tierna conejo* conejit* ratón ratones",
            "uroczy urocza urocze słodki słodka słodkie milutk* króli* mysz myszy myszk*",
            "fofo fofa fofos fofinh* lindo linda adoráve* coelho* coelhinh* ratinho*",
            "милый милая милое милые милашк* кавай* зайчик* зайка кролик* мышь мышка мыши",
            "sevimli* şirin* tavşan* minnoş* fare fareler",
            "可爱 萌 兔子 小兔 可愛 老鼠 小鼠",
            "חמוד* קוואי ארנב* עכבר* אוגר* קיפוד* אנימה מנגה",
        ])
    },
    Mood {
        weight: 8,
        dark: -2,
        kin: &[Kin::Brutal],
        signs: &["zap", "megaphone", "bomb", "asterisk"],
        ..mood([
            "bold loud poster* pop pop_art brutal* graffiti* comic comics cartoon* crazy wild street_art hip_hop \
             hiphop rap rapper* skate* skateboard* memphis memphis_design supermarket* superhero* energy energetic 💥 💣 \
             🛹",
            "جريء* صارخ* بوب_آرت جرافيتي كرتون* ملصق* طاقة",
            "laut laute* knallig* plakat* brutal* graffiti* comic comics pop energie* superheld*",
            "atrevido atrevida llamativ* cartel carteles brutal* grafiti* cómic* pop energía superhéroe*",
            "odważn* głośn* plakat* brutal* graffiti* komiks* pop energia energii superbohater*",
            "ousado ousada chamativ* cartaz* brutal* quadrinho* pop energia super_herói*",
            "смел* дерзк* громк* плакат* брутал* граффити комикс* поп_арт энергия супергеро*",
            "cesur* iddialı* afiş* brütal* grafiti* çizgi_roman* pop enerji* süper_kahraman*",
            "大胆 波普 海报 漫画 涂鸦 张扬 大膽 海報 漫畫 塗鴉 能量 超级英雄 超級英雄",
            "נועז* בולט* צעקני* פוסטר* פופ פופ_ארט גרפיטי קומיקס* קריקטור* סרט_מצויר סרטים_מצוירים משוגע* פרוע* \
             היפ_הופ ראפ ראפר* סקייטבורד* גיבור_על גיבורי_על אנרגיה אנרגט*",
        ])
    },
    Mood {
        weight: 7,
        dark: -4,
        kin: &[Kin::Desk, Kin::Candy, Kin::Sakura],
        signs: &["feather", "cloud", "flower-2"],
        ..mood([
            "pastel* soft softly gentle delicate fluffy powdery feminine catppuccin",
            "باستيل ناعم* رقيق* هادئ_الألوان",
            "pastell* sanft* zart* weich* flauschig*",
            "pastel suave suaves suavidad delicad* tonos_pastel",
            "pastel* delikatn* miękk* łagodn* puszyst*",
            "pastel suave suaves delicad* maci* tons_pastel",
            "пастел* нежн* мягк* воздушн*",
            "pastel* yumuşak* narin* naif",
            "粉彩 柔和 柔软 温柔 马卡龙 柔軟 溫柔",
            "פסטל* רך רכה רכים רכות עדינ* נשי נשית",
        ])
    },
    Mood {
        weight: 7,
        kin: &[Kin::Botanical, Kin::Fog, Kin::Desert],
        signs: &["leaf", "trees", "tent-tree", "bird"],
        ..mood([
            "nature natural* organic* ecolog* wilderness outdoor* camping campsite* wildlife solarpunk 🏕 🌍",
            "طبيعة* طبيعي* برية تخييم عضوي*",
            "natur* ökolog* wildnis camping* outdoor*",
            "naturaleza natural naturales ecológic* orgánic* salvaj* campamento acampada",
            "natura natury natural* przyrod* ekolog* dzik* kemping* biwak*",
            "natureza natural naturais ecológic* orgânic* selvagem acampamento*",
            "природ* натуральн* эколог* дикая_природа поход* кемпинг*",
            "doğa doğada doğal* organik* vahşi* kamp kampı",
            "自然 大自然 野外 露营 生态 露營 生態",
            "טבע טבעי* אקולוגי* אורגני* מחנאות קמפינג חיות_בר",
        ])
    },
    Mood {
        weight: 9,
        dark: 4,
        kin: &[Kin::Glass, Kin::Newsroom, Kin::Mono],
        tints: Some(
            tints(tint(258, 14), tint(80, 10), tint(82, 100), tint(250, 50), tint(76, 60))
                .vivid(65)
                .on(&[Night::Black, Night::Deep], &[Day::Paper, Day::Turned]),
        ),
        weather: Some(Weather::Rain),
        film: Some(Film::Grain),
        signs: &["hat-glasses", "key-round", "lamp-desk", "footprints"],
        ..mood([
            "noir mystery mysterious* secret secrets detective* spy spies crime police* thief thieves heist* 🕵 🗝",
            "غامض* غموض أسرار سري* محقق* جاسوس* شرطة لص",
            "geheim* mysteri* mystisch* rätsel* detektiv* krimi krimis polizei* dieb diebe",
            "misterio* misteriosa* secreto* secreta* detective* espía* policía* ladrón ladrones",
            "tajemnic* zagadk* zagadkow* detektyw* kryminał* sekret* policj* złodziej*",
            "mistério* misteriosa* misterioso* segredo* detetive* espião* polícia* ladrão ladrões",
            "тайна тайны таинствен* загадк* загадочн* детектив* нуар шпион* полици* вор воры",
            "gizem* gizli* dedektif* polisiye casus* polis* hırsız*",
            "神秘 秘密 侦探 悬疑 黑色电影 間諜 偵探 懸疑 警察 小偷",
            "נואר מסתורי* תעלומה תעלומות סוד סודות סודי* בלש בלשים בלשי* מרגל מרגלים פשע משטרה גנב גנבים",
        ])
    },
    // What has a name of its own mostly in English.
    Mood {
        weight: 12,
        dark: 2,
        kin: &[Kin::Glass, Kin::Vinyl],
        tints: Some(
            tints(
                tint(290, 44),
                tint(48, 24),
                tint(48, 130),
                tint(312, 115),
                tint(330, 105),
            )
            .vivid(85),
        ),
        scene: Some(Scene::Rooftops),
        weather: Some(Weather::Rain),
        signs: &["headphones", "cat", "cassette-tape", "coffee"],
        ..mood([
            "lofi lo_fi chillhop study_beats ambient indie chillout",
            "لوفاي",
            "lofi",
            "lofi",
            "lofi",
            "lofi",
            "лоуфай лофай",
            "lofi",
            "低保真",
            "לו_פיי לופיי לו_פי",
        ])
    },
    Mood {
        weight: 12,
        dark: -2,
        kin: &[Kin::Botanical, Kin::Paper],
        tints: Some(tints(tint(140, 26), tint(80, 28), tint(145, 85), tint(18, 110), tint(76, 105)).vivid(85)),
        scene: Some(Scene::Meadow),
        font: Some("Segoe Script"),
        signs: &["flower", "wheat", "croissant", "birdhouse"],
        ..mood([
            "cottagecore country_life picnic_blanket homemade rustic folk folklore folk_art shabby_chic",
            "ريفي",
            "landhaus* landhausstil",
            "rústic*",
            "rustykaln* sielsk*",
            "rústic*",
            "рустик* прованс",
            "rustik*",
            "田园风 田園風",
            "כפרי כפרית כפריים קוטג_קור קוטג'קור פולקלור* עבודת_יד",
        ])
    },
    Mood {
        weight: 14,
        dark: 1,
        kin: &[Kin::Paper, Kin::Vinyl, Kin::Newsroom],
        tints: Some(tints(tint(48, 26), tint(76, 32), tint(70, 105), tint(160, 60), tint(58, 90)).vivid(70)),
        font: Some("Palatino Linotype"),
        signs: &["book-open", "feather", "library", "glasses"],
        ..mood([
            "academia oxford cambridge scholar*",
            "أكاديمي*",
            "akadem* gelehrt*",
            "academia académic*",
            "akademia akademick*",
            "acadêmic*",
            "академи* учён*",
            "akademi*",
            "学院 学院风 學院",
            "אקדמי* אוקספורד קיימברידג מלומד*",
        ])
    },
    Mood {
        weight: 12,
        dark: 2,
        kin: &[Kin::Blueprint, Kin::Vinyl, Kin::Concrete],
        tints: Some(tints(tint(52, 34), tint(74, 28), tint(56, 125), tint(178, 75), tint(74, 120)).vivid(80)),
        scene: Some(Scene::Circuit),
        icons: Some(Icons::Line),
        signs: &["cog", "wrench", "compass", "key-round"],
        ..mood([
            "steampunk* clockwork brass victorian* dieselpunk* clock clocks hourglass* pocket_watch*",
            "ستيمبانك ساعة_رملية",
            "steampunk* uhrwerk* messing viktorianisch* taschenuhr* sanduhr*",
            "steampunk* victorian* relojer* reloj relojes",
            "steampunk* wiktoriańsk* zegar zegary klepsydr*",
            "steampunk* vitorian* relógio* ampulheta*",
            "стимпанк* викториан* часы часовой_механизм",
            "steampunk* viktorya* saat_kulesi kum_saati",
            "蒸汽朋克 钟表 怀表 沙漏",
            "סטימפאנק* ויקטוריאני* שעון שעונים שעון_חול שעון_כיס",
        ])
    },
    Mood {
        weight: 11,
        kin: &[Kin::Desert, Kin::Paper],
        tints: Some(tints(
            tint(36, 38),
            tint(72, 34),
            tint(34, 140),
            tint(200, 75),
            tint(62, 115),
        )),
        scene: Some(Scene::Dunes),
        signs: &["sun", "star", "sunset", "skull"],
        ..mood([
            "western wild_west cowboy* cowgirl* rodeo* ranch* texas arizona country_music 🤠",
            "غرب_أمريكي راعي_البقر",
            "wilder_westen cowboy* western",
            "vaquero* lejano_oeste salvaje_oeste western",
            "kowboj* dziki_zachód western*",
            "faroeste cowboy* vaqueiro* velho_oeste",
            "вестерн* ковбо* дикий_запад",
            "kovboy* vahşi_batı",
            "西部 牛仔 西部片",
            "מערבונ* מערב_פרוע מערב קאובוי* בוקרים רודאו טקסס",
        ])
    },
    Mood {
        weight: 11,
        dark: 2,
        kin: &[Kin::Deep, Kin::Paper],
        tints: Some(tints(
            tint(215, 40),
            tint(78, 32),
            tint(80, 130),
            tint(24, 150),
            tint(72, 125),
        )),
        scene: Some(Scene::Sea),
        signs: &["skull", "anchor", "ship", "map", "compass"],
        ..mood([
            "pirate* treasure* shipwreck* buccaneer* 🏴",
            "قرصان قراصنة كنز",
            "pirat* schatz schatzinsel*",
            "pirata* tesoro*",
            "pirat* skarb skarby",
            "pirata* tesouro*",
            "пират* сокровищ*",
            "korsan* hazine*",
            "海盗 宝藏 海盜 寶藏",
            "פיראט* שודד_ים שודדי_ים אוצר אוצרות מטמון",
        ])
    },
    Mood {
        weight: 12,
        dark: 3,
        kin: &[Kin::Mono, Kin::Vinyl, Kin::Porcelain],
        tints: Some(
            tints(tint(230, 18), tint(88, 16), tint(86, 125), tint(175, 85), tint(84, 100))
                .noon(tint(172, 85))
                .on(&[Night::Black, Night::Deep], &[Day::Paper, Day::White]),
        ),
        scene: Some(Scene::Rays),
        signs: &["gem", "martini", "building-2"],
        ..mood([
            "art_deco gatsby* roaring_twenties twenties 20s 1920s casino* poker roulette cards playing_cards joker \
             dice billiard* snooker",
            "آرت_ديكو العشرينات بلياردو",
            "art_déco goldene_zwanziger 20er billard* spielkarten würfel",
            "art_déco años_20 años_veinte naipes billar* dados",
            "art_déco lata_20 bilard* karty kości_do_gry",
            "art_déco anos_20 anos_vinte baralho sinuca bilhar",
            "ар_деко 20_е двадцатые бильярд* игральные_карты",
            "art_deko 20ler bilardo* iskambil",
            "装饰艺术 20年代 裝飾藝術 台球 扑克牌 骰子",
            "ארט_דקו אר_דקו גטסבי שנות_עשרים שנות_20 שנות_ה_20 קזינו פוקר קלפים רולטה ביליארד",
        ])
    },
];
