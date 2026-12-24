//! What people eat, make, play and keep.

use super::super::super::{Film, GlassKind, Icons, Pattern, Scene, Weather};
use super::super::families::Kin;
use super::super::story::{Day, Night, tint, tints};
use super::{Mood, mood};

/// The moods of things.
pub(super) const MOODS: &[Mood] = &[
    Mood {
        dark: 1,
        kin: &[Kin::Vinyl, Kin::Autumn, Kin::Paper],
        tints: Some(tints(tint(50, 32), tint(72, 30), tint(58, 110), tint(32, 105), tint(66, 95)).vivid(80)),
        signs: &["coffee", "bean", "croissant"],
        ..mood([
            "coffee* espresso* latte* cappuccino* mocha café caffeine* barista* brew ☕",
            "قهوة* إسبريسو كافيه مقهى",
            "kaffee* espresso* milchkaffee *kaffee",
            "café cafés cafetería* cafecito* espresso",
            "kawa kawy kawę kawow* kawiar*",
            "café cafés cafezinho cafeteria* expresso",
            "кофе кофейн* эспрессо капучино латте",
            "kahve kahvesi kahveci* kahveler espresso",
            "咖啡 咖啡馆 咖啡館",
            "קפה בית_קפה אספרסו קפוצ'ינו לאטה קפאין בריסטה",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Porcelain, Kin::Botanical, Kin::Sakura],
        tints: Some(
            tints(
                tint(126, 28),
                tint(108, 28),
                tint(130, 100),
                tint(46, 100),
                tint(110, 85),
            )
            .vivid(85),
        ),
        signs: &["leaf", "coffee", "sprout"],
        ..mood([
            "tea teas matcha chai teapot* teacup* 🍵 🫖",
            "شاي ماتشا",
            "tee teekanne* grüntee matcha",
            "té matcha tetera*",
            "herbat* matcha",
            "chá chás matcha",
            "чай чая чайн* матча",
            "çay çayı çaydanlık* matcha",
            "茶 抹茶 绿茶 綠茶",
            "תה מאצ'ה צ'אי קומקומ* תיון",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Vinyl, Kin::Candy, Kin::Autumn],
        tints: Some(tints(tint(38, 34), tint(62, 30), tint(42, 105), tint(12, 125), tint(55, 95)).vivid(85)),
        signs: &["candy", "cookie", "cake-slice"],
        ..mood([
            "chocolate* cocoa cacao brownie* truffle* hazelnut* almond* peanut* 🍫",
            "شوكولا* كاكاو بندق لوز",
            "schokolade* schoko* kakao* haselnuss* haselnüsse mandel mandeln",
            "chocolate* cacao trufa trufas avellana* almendra*",
            "czekolad* kakao* trufle orzech* migdał*",
            "chocolate* cacau trufa trufas avelã* amêndoa*",
            "шоколад* какао трюфел* фундук миндал*",
            "çikolata* kakao* fındık* badem*",
            "巧克力 可可 榛子 杏仁",
            "שוקולד* קקאו שוקו בראוני* אגוז* שקדים בוטנים",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Candy, Kin::Desk],
        signs: &["candy", "lollipop", "ice-cream-cone", "cake-slice", "donut", "cookie"],
        ..mood([
            "candy candies sweet sweets sugar* lollipop* gummy cake cakes cupcake* dessert* ice_cream cookie* donut* \
             doughnut* marshmallow* macaron* caramel soda sodas boba 🍬 🍭 🍦 🍩 🍰 🧁 🍪",
            "حلوى حلويات سكر سكاكر كعك* آيس_كريم مثلجات بوظة",
            "süßigkeit* bonbon* zucker* kuchen* torte* eiscreme* keks kekse",
            "dulce dulces caramelo* azúcar* tarta* helado* galleta* golosina*",
            "słodycz* cukier* cukr* ciastk* ciasto lody lizak*",
            "doce doces açúcar* bolo bolos sorvete* balas biscoito*",
            "сладост* конфет* сахар* торт* мороженое мороженого печенье пирожн*",
            "şeker* tatlı tatlılar pasta kek dondurma* kurabiye*",
            "糖果 甜点 甜 蛋糕 冰淇淋 饼干 甜點 冰激凌 奶茶 珍珠奶茶",
            "ממתק* סוכר סוכרי* מתוק* עוגה עוגות עוגי* קינוח* גליד* סופגני* קרמל מרשמלו",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Candy, Kin::Riviera, Kin::Botanical],
        tints: Some(tints(tint(8, 40), tint(20, 26), tint(15, 190), tint(145, 120), tint(20, 140)).vivid(120)),
        signs: &["cherry", "apple", "grape", "banana"],
        ..mood([
            "fruit* strawberr* raspberr* berry berries cherry cherries watermelon* apple apples grape grapes mango* \
             pineapple* juice* juicy smoothie* pear pears pomegranate* blueberr* blackberr* fig figs 🍓 🍒 🍉 🍎 🍇 🥭 🍍",
            "فاكهة فواكه فراولة كرز بطيخ تفاح عنب مانجو موز أناناس عصير رمان",
            "obst* früchte* erdbeer* himbeer* kirsche* wassermelone* apfel traube* ananas saft säfte birne birnen \
             granatapfel* blaubeer* heidelbeer* brombeer*",
            "fruta* fresa fresas frambuesa* cereza* sandía* manzana* uva uvas piña zumo* jugo* peras arándano*",
            "owoc* truskawk* malina maliny malinow* wiśnia wiśnie arbuz* jabłk* winogron* ananas* sok soki gruszk* \
             borówk* jagod*",
            "fruta* morango* framboesa* cereja* melancia* maçã maçãs uva uvas abacaxi suco* peras mirtilo*",
            "фрукт* клубник* малина малинов* вишня вишни арбуз* яблок* виноград ананас* сок соки груша груши черник* \
             голубик*",
            "meyve* çilek* ahududu kiraz* karpuz* elma elmalar üzüm* ananas meyve_suyu armut nar",
            "水果 草莓 樱桃 西瓜 苹果 葡萄 芒果 菠萝 蘋果 櫻桃 果汁 石榴 蓝莓 梨子 藍莓",
            "פרי פירות* תות תותים תות_שדה תותי_שדה פטל דובדבנ* אבטיח* תפוח* ענבים מנגו אננס מיץ רימונ* אוכמני*",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Riviera, Kin::Candy, Kin::Botanical],
        tints: Some(
            tints(
                tint(112, 34),
                tint(98, 38),
                tint(100, 165),
                tint(138, 120),
                tint(92, 150),
            )
            .noon(tint(142, 125))
            .window(tint(101, 170))
            .on(&[], &[Day::Bold, Day::Tinted, Day::Paper]),
        ),
        signs: &["citrus", "sun", "leaf"],
        ..mood([
            "lemon* citrus* lemonade* tangerine* clementine* grapefruit* 🍋 🍊",
            "ليمون* حمضيات برتقال",
            "zitrone* zitrus* limonade* mandarine* grapefruit*",
            "limón limones limonada* cítric* mandarina* pomelo*",
            "cytryn* cytrus* lemoniad* mandaryn* grejpfrut*",
            "limão limões limonada* cítric* tangerina* toranja*",
            "лимон* цитрус* мандарин* грейпфрут*",
            "limon* narenciye* mandalina* greyfurt*",
            "柠檬 柑橘 橘子 橙子 檸檬",
            "לימונ* הדרים פרי_הדר תפוז* קלמנטינ* אשכולי* פרדס*",
        ])
    },
    Mood {
        dark: 2,
        kin: &[Kin::Vinyl, Kin::Autumn, Kin::Porcelain],
        tints: Some(tints(
            tint(5, 44),
            tint(20, 22),
            tint(8, 140),
            tint(82, 110),
            tint(15, 110),
        )),
        signs: &["wine", "grape", "bottle-wine"],
        ..mood([
            "wine wines vineyard* merlot whiskey* whisky* cocktail* bar bars winery wineries 🍷 🍸 🥃",
            "نبيذ كروم",
            "wein weine weinberg* weingut* cocktail*",
            "vino vinos viñedo* bodega* cóctel*",
            "wino wina winnic* koktajl*",
            "vinho* vinhedo* adega* coquetel*",
            "вино вина винн* виноградник* коктейл*",
            "şarap* bağbozumu kokteyl*",
            "葡萄酒 红酒 酒庄 鸡尾酒 紅酒",
            "יין יינות כרם כרמים יקב יקבים ויסקי קוקטייל*",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Vinyl, Kin::Autumn, Kin::Paper, Kin::Newsroom],
        tints: Some(tints(
            tint(56, 30),
            tint(80, 32),
            tint(76, 145),
            tint(32, 110),
            tint(70, 125),
        )),
        signs: &["beer", "hop", "wheat"],
        ..mood([
            "beer* brewery breweries ale lager pub pubs tavern* oktoberfest 🍺 🍻",
            "بيرة",
            "bier* brauerei* kneipe* wirtshaus* oktoberfest* biergarten*",
            "cerveza* cervecería* taberna*",
            "piwo piwa piwn* browar*",
            "cerveja* cervejaria* boteco* taberna*",
            "пиво пива пивн* таверн*",
            "bira biralar birahane* meyhane*",
            "啤酒 酒馆 酒館",
            "בירה בירות מבשלה פאב פאבים מסבאה אוקטוברפסט",
        ])
    },
    Mood {
        weight: 9,
        dark: -3,
        kin: &[Kin::Paper, Kin::Desk, Kin::Porcelain],
        signs: &["feather", "pen-tool", "scroll-text", "bookmark"],
        ..mood([
            "paper papers ink letter letters writing writer* calligraph* journal* diary diaries manuscript* poetry \
             quill* typewriter* handwrit* origami postcard* stamp stamps envelope* cardboard* kraft_paper ✉ ✒ 🖋",
            "ورق حبر رسالة* رسائل كتابة* خط_عربي خط قلم يوميات بطاقة_بريدية طابع",
            "papier* tinte* brief briefe schreiben handschrift* kalligraf* kalligraph* tagebuch* postkarte* \
             briefmarke*",
            "papel papeles tinta carta cartas escritura escribir escritor* caligraf* diario diarios postal postales \
             sello sellos",
            "papier* atrament* list listy pisanie pisarz* kaligraf* dziennik* pamiętnik* pocztówk* znaczek znaczki",
            "papel papéis tinta carta cartas escrita escrever escritor* caligraf* diário diários cartão_postal selo \
             selos",
            "бумага бумаги бумажн* чернил* письмо письма каллиграф* дневник* рукопис* открытк* марка марки",
            "kağıt* mürekkep* mektup* yazı yazar* kaligrafi* hat_sanatı günlük kartpostal* zarf",
            "纸 纸张 墨水 信 书法 日记 手写 紙 書法 日記 明信片 邮票 信封 郵票",
            "נייר* דיו מכתב* כתיבה כתב_יד קליגרפי* יומנ* אוריגמי גלויה גלויות בולים מעטפ* קרטונ*",
        ])
    },
    Mood {
        weight: 9,
        dark: -2,
        kin: &[Kin::Paper, Kin::Desk, Kin::Sakura],
        tints: Some(tints(tint(80, 12), tint(88, 12), tint(256, 95), tint(36, 125), tint(78, 45)).vivid(85)),
        icons: Some(Icons::Sketch),
        font: Some("Segoe Print"),
        signs: &["pencil", "brush", "pen-tool"],
        ..mood([
            "sketch* doodle* drawing drawings draw drawn hand_drawn pencil* scribble* ✍ 🖍",
            "رسمة رسومات قلم_رصاص خربشة",
            "skizze* zeichnung* gezeichnet kritzel* bleistift*",
            "dibujo* boceto* garabato* lápiz",
            "szkic* rysunek rysunk* ołówek* ołówk*",
            "desenho* esboço* rabisco* lápis",
            "эскиз* рисунок рисунк* набросок наброск* карандаш*",
            "çizim* eskiz* karalama* kurşun_kalem",
            "素描 手绘 草图 铅笔 手繪",
            "סקיצה סקיצות רישומ* שרבוט* עיפרון עפרונות איור* מאויר* מצויר*",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Mono, Kin::Concrete, Kin::Paper],
        // The red lamp of a darkroom.
        tints: Some(
            tints(tint(30, 9), tint(80, 7), tint(27, 175), tint(250, 45), tint(60, 30))
                .vivid(80)
                .on(&[Night::Black, Night::Inset], &[]),
        ),
        film: Some(Film::Grain),
        signs: &["camera", "aperture", "image", "film"],
        ..mood([
            "photography photo photos photograph* camera* polaroid* darkroom 📷 📸 🎞",
            "تصوير صورة* صور كاميرا*",
            "foto fotos fotograf* kamera* dunkelkammer",
            "foto fotos fotogra* cámara*",
            "zdjęcie zdjęcia fotogra* aparat*",
            "foto fotos fotogra* câmera*",
            "фото фотограф* камера* снимок снимки",
            "fotoğraf* kamera*",
            "摄影 照片 相机 胶片 攝影 相機",
            "צילומ* תמונה תמונות מצלמ* צלם פולארויד חדר_חושך",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Vinyl, Kin::Mono, Kin::Newsroom, Kin::Riviera],
        pattern: Some(Pattern::Checks),
        signs: &["chess-knight", "chess-queen", "crown"],
        ..mood([
            "chess* checkers checkerboard* checkered chequered gingham plaid tartan* ♟ ♞",
            "شطرنج مربعات",
            "schach* kariert* karos",
            "ajedrez cuadros",
            "szachy szachow* krata kratk*",
            "xadrez quadriculad*",
            "шахмат* клетка клетчат*",
            "satranç* damalı ekose*",
            "国际象棋 象棋 棋盘 格子 國際象棋 棋盤",
            "שחמט* דמקה משובצ* משבצות טרטן",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Newsroom],
        signs: &["newspaper", "quote", "radio", "megaphone"],
        ..mood([
            "news newspaper* magazine* press headline* editorial* typograph* gazette* journalis* 📰 🗞",
            "جريدة* صحيفة* صحف صحافة أخبار مجلة*",
            "zeitung* nachricht* magazin* presse* typograf* typograph* schlagzeile*",
            "periódico* noticia* prensa revista* titular* tipograf* editorial*",
            "gazet* wiadomości prasa prasow* magazyn* typograf* nagłówek nagłówki",
            "jornal* notícia* imprensa revista* manchete* tipograf* editorial*",
            "газет* новости новостн* пресса журнал* заголов* типограф*",
            "gazete* haber haberler basın dergi dergiler manşet* tipograf*",
            "报纸 新闻 杂志 头条 報紙 新聞 雜誌",
            "עיתונ* חדשות מגזינ* כותרת כותרות ירחונ* טיפוגרפי*",
        ])
    },
    Mood {
        dark: 2,
        kin: &[Kin::Vinyl, Kin::Glass, Kin::Arcade],
        scene: Some(Scene::Ribbons),
        signs: &["music", "headphones", "piano", "guitar", "keyboard-music"],
        ..mood([
            "music* song songs melod* piano* guitar* orchestra* concert* symphon* violin* cello* headphones drum drums \
             drummer* choir* harp harps flute* accordion* 🎵 🎶 🎹 🎧 🎻",
            "موسيق* أغنية* أغاني لحن ألحان بيانو غيتار جيتار عود كمان طبل طبول ناي مزمار",
            "musik* lied lieder* melodi* klavier* gitarre* konzert* orchester* geige* schlagzeug* trommel* chor flöte* \
             akkordeon*",
            "música* musical canción canciones melod* piano* guitarra* concierto* orquesta* violín* tambor* batería \
             coro flauta* acordeón*",
            "muzyk* piosenk* melodi* pianin* fortepian* gitar* koncert* orkiestr* skrzypce perkusj* bęben bębny chór \
             flet flety akordeon*",
            "música* musical canção canções melod* piano* guitarra* violão concerto* orquestra* violino* tambor* \
             bateria coro flauta* acordeão",
            "музык* песня песни мелоди* пианино гитар* концерт* оркестр* скрипк* барабан* хор флейт* аккордеон*",
            "müzik* müziğ* şarkı* melodi* piyano* gitar* konser* orkestra* keman* davul* koro flüt*",
            "音乐 歌曲 旋律 钢琴 吉他 音乐会 小提琴 音樂 鋼琴 架子鼓 打击乐 长笛 合唱",
            "מוזיק* מוסיק* שיר שירים מנגינ* פסנתר* גיטר* כינור* כנר תזמורת קונצרט* צ'לו אוזניות תוף תופים חליל",
        ])
    },
    Mood {
        weight: 11,
        dark: 2,
        kin: &[Kin::Vinyl],
        tints: Some(
            tints(tint(14, 40), tint(66, 28), tint(78, 130), tint(262, 110), tint(62, 120)).noon(tint(18, 140)),
        ),
        signs: &["disc-3", "turntable", "mic-vocal", "martini", "disc-album"],
        ..mood([
            "jazz* blues vinyl* record records lounge* funk* soul turntable* swing trumpet* saxophone* 🎷 🎺",
            "جاز بلوز فينيل أسطوانة* أسطوانات بوق ساكسفون",
            "jazz* schallplatte* vinyl* blues trompete* saxophon* saxofon*",
            "jazz* vinilo* blues tocadiscos trompeta* saxofón*",
            "jazz* winyl* blues gramofon* trąbk* saksofon*",
            "jazz* vinil* blues toca_discos trompete* saxofone*",
            "джаз* винил* блюз* пластинк* труба саксофон*",
            "caz cazın blues plak plaklar* trompet* saksafon*",
            "爵士 爵士乐 黑胶 蓝调 黑膠 唱片 小号 萨克斯",
            "ג'אז ג'ז בלוז תקליט* פטיפונ* ויניל חצוצר* סקסופונ*",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Concrete, Kin::Brutal, Kin::Arcade],
        tints: Some(
            tints(tint(20, 8), tint(40, 7), tint(26, 215), tint(92, 60), tint(30, 60))
                .on(&[Night::Black, Night::Inset], &[]),
        ),
        font: Some("Impact"),
        signs: &["guitar", "hand-metal", "zap", "skull"],
        ..mood([
            "rock metal punk* grunge heavy_metal rock'n'roll rock_n_roll rock_and_roll metalhead* hardcore motorcycle* \
             biker* edgy tattoo* angry anger rage 🎸 🤘 🏍",
            "روك ميتال بانك وشم غضب",
            "rock rockmusik metal punk* tattoo* wut wütend*",
            "rock rockero* metal punk* tatuaje* furia",
            "rock rockow* metal metalow* punk* tatuaż* gniew",
            "rock roqueiro* metal punk* tatuagem tatuagens fúria",
            "рок рокер* метал панк* тату татуировк* ярость",
            "rock rockçı* metal punk* dövme* öfke*",
            "摇滚 重金属 朋克 金属乐 搖滾 重金屬 纹身 愤怒",
            "רוק רוקנרול מטאל פאנק גראנג אופנוע* קעקוע* כועס* כעס זעם",
        ])
    },
    Mood {
        dark: 2,
        kin: &[Kin::Arcade, Kin::Old],
        icons: Some(Icons::Pixel),
        signs: &["gamepad-2", "joystick", "ghost", "trophy", "dices"],
        ..mood([
            "games game gaming gamer* arcade* pixel* joystick* videogame* video_game* 8bit 8_bit 16bit console* \
             gameboy pinball* 🎮 🕹 👾 🎲",
            "ألعاب لعبة* أركيد بكسل قيمر",
            "spiele spiel videospiel* zocken gamer* arcade* pixel* flipper",
            "juego juegos videojuego* gamer* arcade* píxel* pinball",
            "gra gry gier gracz* gamer* arcade piksel* pikseli pinball",
            "jogo jogos videogame* gamer* fliperama* arcade* píxel* pinball",
            "игра игры игров* геймер* аркад* пиксел* пинбол*",
            "oyun oyunlar oyuncu* atari* arcade piksel* pinball",
            "游戏 街机 像素 电玩 遊戲 街機 弹珠台",
            "משחק* משחק_מחשב משחקי_מחשב גיימינג גיימר* ארקייד פיקסל* קונסול* ג'ויסטיק פינבול",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Terminal, Kin::Old, Kin::Blueprint],
        weather: Some(Weather::Code),
        signs: &["terminal", "binary", "bug", "cpu", "braces"],
        ..mood([
            "hacker* hack hacking code coding coder* programm* developer* terminal* matrix computer* linux software* ⌨ \
             hello_world unix dos monokai solarized 💻 🖥",
            "هاكر برمجة مبرمج* كود حاسوب* كمبيوتر*",
            "hacker* programmier* entwickler* computer* rechner* terminal* quellcode",
            "hacker* código* programa* desarrollador* ordenador* computador* terminal*",
            "haker* hacker* kod kodowanie programist* programowan* komputer* terminal*",
            "hacker* código* programa* desenvolvedor* computador* terminal*",
            "хакер* код кодинг программ* разработчик* компьютер* терминал*",
            "hacker* kod kodlama* yazılım* bilgisayar* terminal*",
            "黑客 代码 编程 程序员 电脑 终端 駭客 程式 電腦",
            "האקר* קוד תכנות מתכנת* מחשב מחשבים טרמינל מטריקס לינוקס תוכנה",
        ])
    },
    // Beige boxes, and what was on their screens.
    Mood {
        weight: 14,
        dark: -1,
        kin: &[Kin::Old, Kin::Terminal],
        icons: Some(Icons::Pixel),
        signs: &["monitor", "save", "keyboard", "mouse"],
        ..mood([
            "old_computer* retro_computer* vintage_computer* old_pc retro_pc floppy floppies diskette* crt dial_up \
             mainframe*",
            "حاسوب_قديم كمبيوتر_قديم قرص_مرن",
            "alter_computer alte_computer alter_rechner diskette* röhrenmonitor* großrechner*",
            "ordenador_antiguo ordenador_viejo computadora_vieja computadora_antigua disquete*",
            "stary_komputer stare_komputery dyskietk*",
            "computador_antigo computador_velho disquete*",
            "старый_компьютер старые_компьютеры дискет*",
            "eski_bilgisayar* disket*",
            "老电脑 旧电脑 复古电脑 软盘 老電腦 舊電腦",
            "מחשב_ישן מחשבים_ישנים מחשב_עתיק מחשב_רטרו מחשב_וינטג דיסקט*",
        ])
    },
    Mood {
        dark: 2,
        kin: &[Kin::Blueprint, Kin::Space, Kin::Concrete],
        tints: Some(tints(
            tint(226, 24),
            tint(220, 10),
            tint(196, 125),
            tint(46, 160),
            tint(212, 50),
        )),
        scene: Some(Scene::Circuit),
        signs: &["bot", "cpu", "cog", "robot-arm", "circuit-board"],
        ..mood([
            "robot* machine* circuit* electron* android* microchip* mechanic* gears engine* drone* motherboard* 🤖 ⚙ 🔌",
            "روبوت* آلة* إلكترون* محرك* دائرة_كهربائية",
            "roboter* maschine* elektron* schaltkreis* motor* mechanik*",
            "robot robots robótic* máquina* electrónic* circuito* motor*",
            "robot robota maszyn* elektron* obwód obwody silnik* mechani*",
            "robô robôs robótic* máquina* eletrônic* circuito* motor*",
            "робот* машина машины электрон* микросхем* мотор* двигател*",
            "robot* makine* elektronik* devre devreler motor*",
            "机器人 机器 电子 电路 芯片 引擎 機器人 電子 電路",
            "רובוט* מכונה מכונות מכני* אלקטרוני* שבב שבבים מנוע* רחפנ* גלגלי_שיניים",
        ])
    },
    Mood {
        kin: &[Kin::Blueprint, Kin::Space, Kin::Mono, Kin::Concrete],
        tints: Some(tints(
            tint(206, 24),
            tint(200, 10),
            tint(192, 110),
            tint(142, 130),
            tint(206, 50),
        )),
        pattern: Some(Pattern::Honeycomb),
        signs: &["flask-conical", "atom", "microscope", "dna"],
        ..mood([
            "science* scientific scientist* laborator* lab labs chemi* physics biolog* atom* astronom* microscope* \
             alchem* 🧪 🔬 ⚗ ⚛ 🧬",
            "علم علوم مختبر* كيمياء فيزياء أحياء مجهر",
            "wissenschaft* labor labore chemie* physik* biologie* mikroskop* alchemi*",
            "ciencia* científic* laboratorio* química* física* biolog* microscopio* alquimi*",
            "nauka_ścisła naukow* laborator* chemia chemiczn* fizyka biologi* mikroskop* alchemi*",
            "ciência* científic* laboratório* química* física* biolog* microscópio* alquimi*",
            "наука науки научн* лаборатор* химия химич* физика биолог* микроскоп* алхими*",
            "bilim* laboratuvar* kimya* fizik* biyoloji* mikroskop* simya*",
            "科学 实验室 化学 物理 生物 科學 實驗室 化學 显微镜 炼金术",
            "מדע מדעי* מדענ* מעבדה מעבדות כימי* פיזיק* ביולוגי* אטומ* אסטרונומי* מיקרוסקופ*",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Porcelain, Kin::Mono, Kin::Concrete],
        // A white coat, scrubs, and the red of the cross.
        tints: Some(
            tints(
                tint(192, 24),
                tint(192, 12),
                tint(180, 105),
                tint(22, 185),
                tint(200, 75),
            )
            .vivid(85)
            .on(&[], &[Day::White, Day::Paper, Day::Tinted]),
        ),
        signs: &["stethoscope", "heart-pulse", "cross", "pill"],
        ..mood([
            "medicine medic medical* doctor* nurse* hospital* clinic* pharmac* dentist* 🩺 💊 🏥",
            "طب طبيب* مستشفى مستشفيات عيادة* صيدلية* تمريض",
            "medizin* arzt ärzt* krankenhaus* krankenhäuser klinik* apotheke* zahnarzt*",
            "medicina* médico* médica* hospital* clínica* enfermer* farmacia*",
            "medycyn* lekarz* lekarsk* szpital* klinik* apteka apteki",
            "medicina* médico* médica* hospital* hospitais clínica* enfermeir* farmácia*",
            "медицин* врач врача врачи больниц* клиник* аптек*",
            "tıbbi* doktor* hastane* klinik* eczane* hemşire*",
            "医学 医院 医生 护士 药房 醫學 醫院 醫生 護士",
            "רפואה רפואי* רופא* מרפאה בית_חולים בתי_חולים בית_מרקחת תרופ*",
        ])
    },
    Mood {
        kin: &[Kin::Blueprint, Kin::Concrete, Kin::Mono],
        pattern: Some(Pattern::Grid),
        signs: &["drafting-compass", "ruler", "pencil-ruler", "building"],
        ..mood([
            "blueprint* architect* engineer* technical construction* drafting geometr* 📐 📏 🏗",
            "هندسة* هندسي* مهندس* معمار* مخطط*",
            "bauplan* architekt* ingenieur* technisch* baustelle* geometri*",
            "plano planos arquitect* ingenier* técnico* construcción* geometr*",
            "plan plany architekt* inżynier* techniczn* budowa budowy geometri*",
            "projeto projetos arquitet* arquitect* engenh* técnico* construç* geometri*",
            "чертёж* архитект* инженер* техническ* стройк* геометри*",
            "mimar* mühendis* teknik inşaat* geometri*",
            "建筑 蓝图 工程 几何 设计图 建築 藍圖 幾何",
            "שרטוט* אדריכל* ארכיטקט* הנדס* מהנדס* טכני* בנייה בניה גאומטרי* גיאומטרי*",
        ])
    },
    Mood {
        weight: 9,
        dark: 1,
        kin: &[Kin::Concrete, Kin::Mono],
        signs: &["hard-hat", "hammer", "factory", "wrench", "traffic-cone"],
        ..mood([
            "industrial industr* factory factories concrete* steel iron garage* workshop* warehouse* rusty 🔧 🔨 🏭",
            "صناعي* صناعة* مصنع* مصانع خرسانة فولاذ حديد",
            "industri* fabrik* beton* stahl* eisen* werkstatt* garage*",
            "industri* fábrica* hormigón cemento acero hierro taller talleres",
            "przemysł* fabryk* beton* stal stalow* żelaz* warsztat*",
            "industri* fábrica* concreto* aço ferro oficinas",
            "промышленн* индустриальн* завод* фабрик* бетон* сталь стальн* железн* гараж*",
            "endüstri* fabrika* beton* çelik* demir atölye*",
            "工业 工厂 混凝土 钢铁 仓库 車間 工業 工廠 鋼鐵",
            "תעשיי* תעשיה מפעל* בית_חרושת בטון פלדה ברזל מתכת מתכתי* מוסך מחסנ*",
        ])
    },
    Mood {
        weight: 9,
        dark: 4,
        kin: &[Kin::Arcade, Kin::Glass],
        icons: Some(Icons::Neon),
        signs: &["zap", "martini", "lightbulb"],
        ..mood([
            "neon* laser* led glow glowing blacklight lights techno* rave raves las_vegas vegas nightclub* nightlife \
             trance dubstep edm 🚥",
            "نيون ليزر",
            "neon* laser* leuchtreklame* leuchtend* las_vegas nachtclub*",
            "neón* neones láser*",
            "neon* laser*",
            "néon* laser*",
            "неон* лазер*",
            "neon* lazer*",
            "霓虹 霓虹灯 激光 霓虹燈",
            "ניאונ* לייזר* זוהר* זרחני* אורות טכנו מועדון_לילה מועדוני_לילה חיי_לילה וגאס",
        ])
    },
    // Folds of color, seen through glass that bends and blurs them.
    Mood {
        weight: 12,
        kin: &[Kin::Glass, Kin::Dusk, Kin::Aurora],
        tints: Some(
            tints(
                tint(268, 70),
                tint(250, 30),
                tint(238, 165),
                tint(335, 170),
                tint(225, 130),
            )
            .on(&[Night::Blend, Night::Rich], &[Day::Blend, Day::Tinted])
            .vivid(115)
            .flowing(),
        ),
        scene: Some(Scene::Ribbons),
        icons: Some(Icons::Glass),
        glass: Some(GlassKind::Soft),
        signs: &["droplet", "gem", "sparkles"],
        ..mood([
            "liquid_glass molten_glass frosted_glass glassmorph* translucent acrylic",
            "زجاج_سائل زجاج_منصهر زجاج_مصنفر أكريليك",
            "flüssiges_glas flüssigglas milchglas glasmorph* acryl acrylglas durchscheinend*",
            "vidrio_líquido cristal_líquido vidrio_esmerilado acrílico translúcid*",
            "płynne_szkło ciekłe_szkło matowe_szkło akryl akrylow* półprzezroczyst*",
            "vidro_líquido vidro_fosco acrílico translúcid*",
            "жидкое_стекло матовое_стекло акрил акрилов* полупрозрачн*",
            "sıvı_cam buzlu_cam akrilik yarı_saydam",
            "液态玻璃 液體玻璃 毛玻璃 磨砂玻璃 亚克力 壓克力 半透明",
            "זכוכית_נוזלית זכוכית_חלבית אקריליק",
        ])
    },
    Mood {
        kin: &[Kin::Glass, Kin::Aurora, Kin::Porcelain],
        tints: Some(
            tints(
                tint(262, 44),
                tint(236, 14),
                tint(286, 120),
                tint(200, 110),
                tint(232, 90),
            )
            .on(&[Night::Blend, Night::Deep], &[Day::Blend, Day::White])
            .flowing(),
        ),
        icons: Some(Icons::Glass),
        glass: Some(GlassKind::Clear),
        signs: &["gem", "diamond", "sparkles"],
        ..mood([
            "crystal* glass glassy prism* diamond* gem gems gemstone* jewel* mirror* shiny glitter* sparkl* \
             transparent* see_through topaz* quartz* 💎 🔮",
            "كريستال بلور* زجاج* ألماس* جوهرة* مجوهرات مرآة مرايا شفاف*",
            "kristall* glas gläsern* diamant* edelstein* juwel* spiegel* glitzer* durchsichtig*",
            "cristal* vidrio* diamante* joya joyas gema gemas espejo* purpurina transparente*",
            "kryształ* szkło szklan* diament* klejnot* lustro lustra brokat* przezroczyst* przejrzyst*",
            "cristal* vidro* diamante* joia joias gema gemas espelho* glitter transparente*",
            "кристалл* стекло стеклянн* хрустал* алмаз* бриллиант* зеркал* блёстк* прозрачн*",
            "kristal* camdan elmas* mücevher* ayna aynalar simli şeffaf* saydam*",
            "水晶 玻璃 钻石 宝石 琉璃 鑽石 寶石 镜子 闪亮 鏡子 透明",
            "קריסטל* גביש* בדולח זכוכית יהלומ* אבן_חן אבני_חן תכשיט* שקופ* מראות ראי נצנצים נוצצ*",
        ])
    },
    // White that is a little pink from one side and a little green from the other.
    Mood {
        dark: -2,
        kin: &[Kin::Porcelain, Kin::Sakura, Kin::Glass],
        tints: Some(
            tints(tint(300, 24), tint(330, 11), tint(318, 64), tint(196, 50), tint(62, 36))
                .noon(tint(318, 84))
                .on(&[], &[Day::Blend, Day::White])
                .vivid(75),
        ),
        signs: &["shell", "gem", "circle"],
        ..mood([
            "pearl* mother_of_pearl nacre opal opals opalescent iridescent* holographic*",
            "لؤلؤ* لآلئ",
            "perle perlen perlmutt* opal opale schillernd* irisierend*",
            "perla perlas nácar ópalo* iridiscente*",
            "perła perły pereł perłow* opalow* opalizując*",
            "pérola* madrepérola opala* iridescente*",
            "жемчуг* жемчуж* перламутр* опал опалов*",
            "inci inciler sedef*",
            "珍珠 贝母 蛋白石 珠光 貝母",
            "פנינ* הולוגרפי*",
        ])
    },
    Mood {
        weight: 9,
        dark: 2,
        kin: &[Kin::Mono, Kin::Vinyl, Kin::Porcelain, Kin::Glass],
        tints: Some(
            tints(tint(60, 9), tint(85, 13), tint(84, 115), tint(60, 65), tint(82, 95))
                .noon(tint(64, 80))
                .vivid(75)
                .on(&[Night::Black, Night::Deep], &[Day::Paper, Day::White]),
        ),
        font: Some("Palatino Linotype"),
        signs: &["gem", "crown", "wine"],
        ..mood([
            "elegant elegan* luxur* classy fancy glamour* glamorous* opulent* posh champagne* sophisticated baroque* \
             rococo* renaissance* glam waltz* tango* ballroom* perfume* lipstick* makeup old_money 🥂 👑",
            "أنيق* أناقة فخم* فخامة راقي* ترف باروك* فالس تانغو عطر عطور مكياج",
            "elegant* eleganz luxus* luxuriös* edel edle edler vornehm* glamour* barock* rokoko* renaissance* walzer* \
             tango* parfum* lippenstift*",
            "elegante* elegancia lujo* lujoso* glamour* refinad* barroc* rococó renacimiento* vals tango* perfume* \
             pintalabios maquillaje",
            "elegancki* eleganck* elegancja luksus* wytworn* glamour barok* rokoko renesans* walc walce tango perfumy \
             szmink* makijaż*",
            "elegante* elegância luxo* luxuos* glamour* requintad* barroc* rococó renascimento* valsa* tango* perfume* \
             batom maquiagem",
            "элегантн* роскош* изысканн* шикарн* гламур* барокко рококо ренессанс* вальс* танго духи помада макияж*",
            "zarif zarafet şık şıklık lüks* gösterişli barok* rokoko* rönesans* vals tango parfüm* ruj makyaj*",
            "优雅 奢华 高贵 豪华 精致 巴洛克 洛可可 文艺复兴 優雅 奢華 高貴 华尔兹 探戈 香水 口红 化妆",
            "אלגנטי* יוקרה יוקרתי* מפואר* מהודר* שיקי* גלמור* שמפניה בארוק* רוקוקו רנסנס ואלס טנגו בושם איפור",
        ])
    },
    Mood {
        weight: 11,
        dark: -3,
        kin: &[Kin::Porcelain],
        signs: &["amphora", "flower-2", "feather"],
        ..mood([
            "porcelain* delft* chinaware ceramic* vase vases tableware amsterdam dutch holland netherlands bathroom* \
             tile tiles",
            "خزف* بورسلين بورسلان سيراميك* مزهرية* بلاط",
            "porzellan* keramik* vase vasen amsterdam niederlande holland badezimmer* fliesen",
            "porcelana* cerámica* jarrón* azulejo* ámsterdam holanda cuarto_de_baño",
            "porcelan* ceramik* wazon* amsterdam holandi* łazienk* kafelk*",
            "porcelana* cerâmica* azulejo* vaso_de_porcelana amsterdã holanda banheiro*",
            "фарфор* керамик* гжель ваза амстердам* голланди* ванная плитка",
            "porselen* seramik* çini çiniler vazo* amsterdam hollanda banyo",
            "青花瓷 陶瓷 瓷器 瓷 花瓶 浴室 瓷砖 瓷磚",
            "חרסינה פורצלן קרמיק* אגרטל* אריח* אמסטרדם הולנד* אמבטיה",
        ])
    },
    Mood {
        weight: 9,
        dark: 1,
        kin: &[Kin::Vinyl, Kin::Autumn, Kin::Paper],
        tints: Some(tints(tint(52, 32), tint(70, 30), tint(56, 110), tint(112, 70), tint(64, 105)).vivid(80)),
        signs: &["tree-deciduous", "axe", "hammer"],
        ..mood([
            "wood wooden timber oak walnut* mahogany leather* cedar 🪵",
            "خشب* جلد جلدي بلوط",
            "holz* hölzern* eiche* leder* nussbaum",
            "madera* cuero* roble nogal",
            "drewno drewna drewnian* skóra skórzan* dąb dębow*",
            "madeira* couro carvalho* nogueira",
            "дерево деревянн* кожа кожан* дуб дубов*",
            "ahşap* tahta deri meşe ceviz",
            "木头 木质 木纹 皮革 橡木 胡桃木 木頭",
            "עץ עור עורות אלון אלונים מהגוני ארז ארזים",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Porcelain, Kin::Dusk, Kin::Paper, Kin::Mono],
        scene: Some(Scene::Ribbons),
        signs: &["scissors", "shirt", "spool", "feather"],
        ..mood([
            "silk* velvet* satin* linen* cotton* wool woolen knit knitted lace fabric* textile* denim ballet* \
             ballerina* jeans carpet* curtain* rug rugs 🧵 🧶",
            "حرير* مخمل* ساتان كتان* قطن* صوف* دانتيل قماش* باليه جينز سجاد* ستارة ستائر",
            "seide* samt samtig* satin* leinen* baumwolle* wolle* stoff stoffe spitze ballett* jeans teppich* vorhang \
             vorhänge",
            "seda terciopelo* satén* lino algodón* lana encaje* tela telas bailarina* pantalón_vaquero alfombra* \
             cortina*",
            "jedwab* aksamit* satyn* len lnian* bawełn* wełn* koronk* balet* dżins* dywan* zasłon*",
            "seda veludo* cetim* linho* algodão lã renda tecido* bailarina* jeans tapete* cortina*",
            "шёлк* бархат* атласн* лён льнян* хлопок шерсть кружев* балет* джинс* ковёр ковры штора шторы",
            "ipek* kadife* saten* keten* pamuk* yün yünlü dantel* bale balerin* halı halılar perde*",
            "丝绸 天鹅绒 亚麻 棉布 羊毛 蕾丝 絲綢 天鵝絨 芭蕾 地毯 窗帘",
            "משי קטיפה קטיפתי* סאטן פשתן כותנה צמר סריג* סרוג* תחרה טקסטיל* ג'ינס בלט בלרינ* שטיח* וילונ*",
        ])
    },
    Mood {
        weight: 9,
        dark: -3,
        kin: &[Kin::Candy, Kin::Desk],
        tints: Some(
            tints(
                tint(262, 40),
                tint(88, 30),
                tint(255, 180),
                tint(28, 180),
                tint(90, 155),
            )
            .vivid(130),
        ),
        pattern: Some(Pattern::Confetti),
        icons: Some(Icons::Sketch),
        font: Some("Segoe Print"),
        signs: &["toy-brick", "puzzle", "star", "baby"],
        ..mood([
            "toys toy kid kids child children* baby babies nursery playroom balloon* teddy* crayon* puzzle* domino* \
             puppet* doll dolls kidcore 🧸 🎈 👶 🪁",
            "ألعاب_أطفال أطفال طفل* لعب دمية* بالون* رضيع دمية دمى",
            "spielzeug* kinder* kindlich* baby* luftballon* teddy* puzzle* puppe puppen",
            "juguete* niño* niña* infantil* bebé* globo globos rompecabezas marioneta* muñeca*",
            "zabawk* dziecko dzieci dziecięc* niemowl* balon baloniki pluszak* puzzle lalka lalki",
            "brinquedo* criança* infantil* bebê* balão balões quebra_cabeça* boneca*",
            "игрушк* дети детск* ребёнок малыш* шарик шарики пазл* кукла куклы",
            "oyuncak* çocuk* bebek* balon balonlar yapboz* kukla*",
            "玩具 儿童 孩子 宝宝 气球 童年 兒童 寶寶 氣球 拼图 木偶 娃娃",
            "צעצוע* ילד ילדה ילדים ילדות* תינוק* בובה בובות דובי בלון בלונים פאזל* לגו גן_ילדים",
        ])
    },
    Mood {
        weight: 9,
        dark: -1,
        kin: &[Kin::Sakura, Kin::Porcelain, Kin::Candy],
        tints: Some(tints(
            tint(355, 40),
            tint(8, 24),
            tint(10, 180),
            tint(338, 110),
            tint(6, 130),
        )),
        font: Some("Segoe Script"),
        signs: &["heart", "rose", "gift"],
        ..mood([
            "love loving heart hearts romance* romantic* valentine* wedding* bride* kiss kisses darling ❤ 💕 💖 💍 💘 😍",
            "حب محبة عشق قلب قلوب رومانسي* زفاف عرس عروس",
            "liebe* herz herzen herzlich* romanti* hochzeit* valentin* kuss küsse",
            "amor amores corazón corazones romántic* boda bodas beso besos enamorad*",
            "miłość miłości serce serca romanty* ślub ślubn* wesele walentynk* pocałun*",
            "amor amores coração corações romântic* casamento* beijo* namorad*",
            "любовь любви сердце сердца романти* свадьб* свадебн* поцелу* влюбл*",
            "sevgi* kalp kalpler romantik* düğün* öpücük* sevgililer aşk aşkım aşklar",
            "爱 爱情 爱心 浪漫 婚礼 情人节 恋爱 愛 愛情 婚禮",
            "אהבה לב לבבות רומנטי* חתונה חתונות כלה נשיק* ולנטיינ* מאוהב* ירח_דבש יום_אהבה",
        ])
    },
    Mood {
        weight: 12,
        dark: 1,
        kin: &[Kin::Autumn, Kin::Fog, Kin::Paper],
        tints: Some(tints(
            tint(160, 38),
            tint(85, 16),
            tint(25, 185),
            tint(84, 120),
            tint(150, 90),
        )),
        scene: Some(Scene::Forest),
        weather: Some(Weather::Snow),
        signs: &["tree-pine", "gift", "bell", "snowflake", "candy-cane"],
        ..mood([
            "christmas* xmas santa* noel reindeer* advent gingerbread* 🎄 🎅 🎁",
            "كريسماس عيد_الميلاد بابا_نويل",
            "weihnacht* advent* nikolaus* heiligabend lebkuchen*",
            "navidad* navideñ* nochebuena papá_noel",
            "boże_narodzenie święta świąteczn* gwiazdka mikołaj* choinka choinki piernik*",
            "natal natalin* papai_noel",
            "рождеств* новогодн* новый_год ёлка ёлки дед_мороз пряник*",
            "noel* yılbaşı* yeni_yıl",
            "圣诞 圣诞节 聖誕 聖誕節 姜饼",
            "חג_מולד כריסמס קריסמס סנטה אשוח עץ_אשוח עץ_חג_מולד נובי_גוד",
        ])
    },
    Mood {
        weight: 11,
        dark: 4,
        kin: &[Kin::Arcade, Kin::Autumn, Kin::Glass],
        tints: Some(
            tints(
                tint(300, 34),
                tint(62, 20),
                tint(50, 185),
                tint(302, 165),
                tint(56, 160),
            )
            .on(&[Night::Black, Night::Deep], &[Day::Turned, Day::Paper]),
        ),
        scene: Some(Scene::Rooftops),
        signs: &["ghost", "skull", "candy", "moon"],
        ..mood([
            "halloween* horror* spooky ghost* witch* zombie* hell devil* demon* haunted creepy skull* pumpkin* spider* \
             werewolf werewolves skeleton* monster monsters hades graveyard* cemetery coffin* bat bats scary \
             frightening 🎃 👻 💀 🕸 🦇 🕷",
            "هالوين رعب مرعب شبح أشباح ساحرة جمجمة عنكبوت* هيكل_عظمي وحش مخيف*",
            "halloween* horror* gespenst* geister* hexe hexen* grusel* totenkopf* kürbis* spinne spinnen werwolf* \
             skelett* monster friedhof* fledermaus* gruselig*",
            "halloween* terror horror fantasma* bruja* calavera* calabaza* araña* esqueleto* monstruo* cementerio* \
             murciélago*",
            "halloween* horror* duchy wiedźm* straszn* czaszk* dynia dynie pająk* szkielet* potwór potwory cmentarz* \
             nietoperz*",
            "halloween* terror horror fantasma* bruxa* caveira* abóbora* aranha* esqueleto* monstro* cemitério* \
             morcego* assustador*",
            "хэллоуин* хеллоуин* ужас* ужасы призрак* ведьм* череп черепа тыква паук* паутин* скелет* монстр* чудовищ* \
             страшн*",
            "cadılar_bayramı korku hayalet* cadı cadılar kafatası balkabağı örümcek* iskelet* canavar* korkunç*",
            "万圣节 恐怖 幽灵 女巫 骷髅 南瓜 萬聖節 蜘蛛 骨架 墓地 蝙蝠 怪物 狼人 可怕 吓人",
            "האלווין הלואין ליל_כל_קדושים אימה מפחיד* מאיימ* רוח_רפאים רוחות_רפאים מכשפ* זומבי* שטן גולגול* שלד \
             שלדים דלעת דלעות עכביש* עטלפ* מפלצ* איש_זאב בית_קברות",
        ])
    },
    Mood {
        weight: 11,
        dark: 4,
        kin: &[Kin::Glass, Kin::Newsroom, Kin::Vinyl, Kin::Mono],
        tints: Some(
            tints(tint(12, 16), tint(25, 9), tint(22, 200), tint(8, 120), tint(20, 90))
                .vivid(75)
                .on(&[Night::Black, Night::Inset], &[Day::Turned, Day::Paper]),
        ),
        scene: Some(Scene::Rooftops),
        font: Some("Palatino Linotype"),
        signs: &["moon", "church", "rose", "castle", "droplet"],
        ..mood([
            "gothic* goth vampire* dracula blood bloody crypt* raven_black emo 🧛 🩸",
            "قوطي* مصاص_دماء دماء",
            "gotisch* gothic vampir* blutrot* gruft*",
            "gótic* vampir* sangre sangrient*",
            "gotyck* gotyk wampir* krew krwi krwaw*",
            "gótic* vampir* sangue sangrent*",
            "готик* готич* вампир* кровь крови кровав*",
            "gotik* vampir* kanlı*",
            "哥特 吸血鬼 鲜血 血红",
            "גותי* ערפד* דם דרקולה",
        ])
    },
    Mood {
        weight: 12,
        dark: 2,
        kin: &[Kin::Dusk, Kin::Porcelain, Kin::Desert],
        tints: Some(
            tints(tint(258, 52), tint(85, 16), tint(84, 130), tint(172, 95), tint(168, 95)).noon(tint(165, 105)),
        ),
        weather: Some(Weather::Stars),
        font: Some("Gabriola"),
        signs: &["moon-star", "lamp-ceiling", "mosque"],
        ..mood([
            "ramadan* eid mosque* crescent* mecca kaaba islamic*",
            "رمضان* عيد مسجد مساجد فانوس فوانيس مكة كعبة إسلامي*",
            "ramadan* moschee* zuckerfest halbmond",
            "ramadán mezquita* medialuna",
            "ramadan* meczet* półksiężyc",
            "ramadã mesquita* lua_crescente",
            "рамадан* мечет* полумесяц",
            "ramazan* bayram cami camii camiler hilal",
            "斋月 清真寺 开斋节 新月 齋月",
            "רמדאנ* מסגד* סהר עיד אסלאמ* איסלאמ* מוסלמי*",
        ])
    },
    Mood {
        dark: 2,
        kin: &[Kin::Dusk, Kin::Aurora, Kin::Sakura, Kin::Candy],
        tints: Some(
            tints(
                tint(292, 56),
                tint(300, 24),
                tint(310, 160),
                tint(188, 120),
                tint(86, 130),
            )
            .on(&[Night::Blend, Night::Deep], &[Day::Blend, Day::Tinted])
            .flowing(),
        ),
        scene: Some(Scene::Forest),
        weather: Some(Weather::Fireflies),
        font: Some("Gabriola"),
        signs: &["wand-sparkles", "sparkles", "star", "crown"],
        ..mood([
            "magic* wizard* fairy fairies fairytale* fantasy unicorn* enchanted spell spells elf elves mystic* potion* \
             whimsical goblin* orc orcs troll trolls dwarf dwarves hobbit* rune runes runic griffin* sorcer* princess* \
             prince princes fairycore 🦄 🧙 🧚 🪄",
            "سحر سحري* ساحر خيال خيالي* جنية* أسطور* أميرة أمير",
            "magie magisch* zauber* fee feen* märchen* einhorn* elfe elfen* fantasie* zwerg zwerge kobold* prinz* \
             prinzessin*",
            "magia mágic* mago magos hada hadas fantasía* unicornio* hechizo* encantad* duende duendes princesa* \
             príncipe*",
            "magia magiczn* magii czarodziej* wróżk* baśń baśnie bajka bajkow* jednoroż* fantasy krasnolud* \
             księżniczk* książę",
            "magia mágic* mago magos fada fadas fantasia* unicórnio* feitiço* encantad* duende duendes princesa* \
             príncipe*",
            "магия магии магическ* волшеб* фея феи сказка сказки сказочн* единорог* фэнтези гном гномы принцесс* \
             принц*",
            "büyü büyülü sihir* peri periler masal* tek_boynuzlu* fantastik* cüce cüceler prenses* prens*",
            "魔法 仙女 童话 独角兽 奇幻 精灵 童話 獨角獸 矮人 公主 王子",
            "קסם קסמים קסומ* קוסם קוסמים כישופ* מיסטי* פיה פייה פיות אגדה אגדות אגדי* אגדתי* פנטזי* חד_קרן חדי_קרן \
             גמד גמדים נסיכ*",
        ])
    },
    Mood {
        weight: 9,
        dark: 1,
        kin: &[Kin::Dusk, Kin::Candy, Kin::Aurora],
        tints: Some(
            tints(
                tint(282, 50),
                tint(290, 26),
                tint(300, 130),
                tint(225, 110),
                tint(332, 105),
            )
            .on(&[Night::Blend, Night::Rich], &[Day::Blend, Day::Tinted]),
        ),
        scene: Some(Scene::Clouds),
        signs: &["cloud-moon", "moon-star", "sparkles"],
        ..mood([
            "dreams dream* sleep* lullab* pillow* nap slumber* ethereal weirdcore 😴 💤",
            "حلم أحلام نوم نعاس",
            "traum* schlaf*",
            "sueño* soñar soñador* dormir",
            "sen sny marzeni* marzyciel* spanie",
            "sonho* sonhar sonhador* dormir sono",
            "мечта мечты мечтат* сон сны сонн*",
            "rüya* düş düşler uyku* hayal hayaller*",
            "梦 梦境 梦幻 睡眠 夢 夢境 夢幻",
            "חלומ* חולמ* שינה לישון ישנוני* כרית כריות שיר_ערש",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Candy, Kin::Brutal, Kin::Arcade],
        tints: Some(
            tints(
                tint(300, 50),
                tint(335, 24),
                tint(352, 200),
                tint(86, 165),
                tint(205, 130),
            )
            .vivid(135),
        ),
        pattern: Some(Pattern::Confetti),
        signs: &["party-popper", "cake", "sparkles", "disc-3"],
        ..mood([
            "party parties festival* carnival* disco* confetti birthday* celebrat* dance dancing circus* fireworks \
             new_year* clown* dancer dancers 🎉 🎊 🥳 🎂 🪩 🎪 🎆 🎇",
            "حفلة* مهرجان* كرنفال رقص عيد_ميلاد ألعاب_نارية رأس_السنة مهرج",
            "party* feier* fest feste festival* karneval* geburtstag* tanz tanzen zirkus* feuerwerk* neujahr* \
             silvester clown clowns",
            "fiesta* festival* carnaval* cumpleaños baile bailar circo confeti fuegos_artificiales año_nuevo \
             nochevieja payaso*",
            "impreza imprezy festiwal* karnawał* urodziny taniec cyrk* konfetti fajerwerki nowy_rok sylwester klaun* \
             klown*",
            "festa festas festival* carnaval* aniversário* dança dançar circo confete fogos_de_artifício ano_novo \
             réveillon palhaço*",
            "вечеринк* праздник* фестивал* карнавал* день_рождения танец танцы цирк* конфетти фейерверк* клоун*",
            "parti* festival* karnaval* doğum_günü dans sirk* konfeti havai_fişek* palyaço*",
            "派对 节日 狂欢 生日 舞会 烟花 马戏团 派對 節日 狂歡 小丑",
            "מסיבה מסיבות חגיג* חג חגים יום_הולדת פסטיבל* קרנבל* קרקס* ליצנ* ריקוד* מחול דיסקו קונפטי זיקוק* פורים \
             שנה_חדשה שנה_טובה ראש_שנה",
        ])
    },
    Mood {
        weight: 9,
        dark: 1,
        kin: &[Kin::Brutal, Kin::Concrete],
        tints: Some(
            tints(
                tint(252, 16),
                tint(240, 8),
                tint(130, 200),
                tint(255, 130),
                tint(130, 130),
            )
            .noon(tint(28, 215)),
        ),
        font: Some("Bahnschrift"),
        signs: &["trophy", "medal", "dumbbell", "volleyball"],
        ..mood([
            "sport sports football* soccer basketball* gym fitness running runner* race racing champion* olympic* \
             tennis volleyball* golf* hockey* baseball* cricket boxing bicycle* cycling bike bikes swimming car cars \
             bowling archery karate judo climbing marathon* martial_arts fast speed speedy turbo ⚽ 🏀 🏆 🏈 🎾 🏁",
            "رياضة* رياضي* كرة_القدم كرة ملعب* سباق* بطولة* تنس دراجة* سيارة* سيارات ماراثون",
            "sport* fußball* fitness* laufen rennen basketball* meister* tennis fahrrad* auto autos klettern",
            "deporte* deportiv* fútbol* baloncesto carrera carreras gimnasio* campeón* tenis bicicleta* coches \
             escalada maratón",
            "sport* piłka_nożna piłka koszykówk* bieganie wyścig* siłownia mistrz* tenis* rower* wspinaczka maraton*",
            "esporte* esportiv* desport* futebol* basquete* corrida* academia campeão* tênis bicicleta* carros \
             escalada maratona*",
            "спорт* футбол* баскетбол* бег гонки гонка фитнес чемпион* теннис* велосипед* скалолаз* марафон*",
            "spor sporcu* futbol* basketbol* koşu yarış* şampiyon* tenis* bisiklet* araba arabalar maraton* tırmanış",
            "运动 足球 体育 篮球 跑步 赛车 健身 冠军 運動 體育 籃球 网球 自行车 汽车 攀岩 马拉松",
            "ספורט* כדורגל* כדורסל* טניס ריצה מרוץ מירוץ אליפות אולימפי* כושר אופניים שחייה שחיה מכונית מכוניות מהיר \
             מהירה מהירות מהר",
        ])
    },
];
