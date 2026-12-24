//! The names of colors in all of the app's languages, and what each asks of a theme: red is what stands out, and black
//! what it stands out from.

use super::families::Kin;
use super::moods::named;
use super::speech::Tongue;
use super::story::{Day, Night, Tint, tint};

/// A color that has a name.
#[derive(Debug)]
pub(super) struct Shade {
    /// Its names in each language, in the order of [`Tongue::ALL`].
    pub says: [&'static str; Tongue::ALL.len()],
    /// It, as strong as it is meant.
    pub tint: Tint,
    /// How dark it is, as a mood says it.
    pub dark: i8,
    /// The families it leads to, the nearest first.
    pub kin: &'static [Kin],
    /// What it is as a ground, where it is more than a breath of itself.
    pub ground: Option<Ground>,
    /// Whether it is only ever a ground: black, white and what is between them.
    pub is_neutral: bool,
}

/// A color as the ground of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ground {
    /// In the dark.
    pub night: Tint,
    /// In the light.
    pub day: Tint,
    /// The nights it goes with. Those of the family, where it names none.
    pub nights: &'static [Night],
    /// The days it goes with. Those of the family, where it names none.
    pub days: &'static [Day],
}

/// The color `tint` of these names, which leads to `kin`.
const fn shade(says: [&'static str; Tongue::ALL.len()], tint: Tint, kin: &'static [Kin]) -> Shade {
    Shade {
        says,
        tint,
        dark: 0,
        kin,
        ground: None,
        is_neutral: false,
    }
}

impl Shade {
    /// What it is called in English, as a theme is tagged with it.
    pub(super) fn name(&self) -> String {
        named(self.says)
    }

    /// This, as dark as `dark` says.
    const fn dark(self, dark: i8) -> Self {
        Self { dark, ..self }
    }

    /// This with a ground of its own in the dark and in the light.
    const fn on(self, night: Tint, day: Tint) -> Self {
        Self {
            ground: Some(Ground {
                night,
                day,
                nights: &[],
                days: &[],
            }),
            ..self
        }
    }

    /// This, which is a ground and nothing else, of these nights and days.
    const fn neutral(self, nights: &'static [Night], days: &'static [Day]) -> Self {
        Self {
            ground: Some(Ground {
                night: self.tint,
                day: self.tint,
                nights,
                days,
            }),
            is_neutral: true,
            ..self
        }
    }
}

/// Every color there is a name for.
pub(super) const SHADES: &[Shade] = &[
    shade(
        [
            "red reddish crimson scarlet ruby 🔴 🟥",
            "أحمر حمراء قرمزي* ياقوتي*",
            "rot rote roter rotes rötlich* rotbraun hellrot* feuerrot* kirschrot* scharlach* rubin*",
            "rojo roja rojos rojas carmesí escarlata* rubí*",
            "czerwony czerwona czerwone czerwień szkarłat* rubinow*",
            "vermelho vermelha vermelhos vermelhas carmesim escarlate* rubi",
            "красный красная красное красные красно* алый алая рубин*",
            "kırmızı* kızıl* al yakut*",
            "红色 红 大红 朱红 紅色 紅 赤",
            "אדומ* אדמדמ* ארגמנ* אודם רובי",
        ],
        tint(27, 205),
        &[Kin::Brutal, Kin::Concrete, Kin::Newsroom, Kin::Vinyl, Kin::Mono],
    ),
    shade(
        [
            "orange orangey 🟠 🟧",
            "برتقالي*",
            "orange orangen* orangefarben",
            "naranja* anaranjad*",
            "pomarańczow* pomarańcza",
            "laranja* alaranjad*",
            "оранжев*",
            "turuncu* portakal*",
            "橙色 橙 橘色 橘红",
            "כתומ* כתמתמ*",
        ],
        tint(50, 180),
        &[Kin::Concrete, Kin::Vinyl, Kin::Brutal, Kin::Autumn],
    ),
    shade(
        [
            "yellow* banana* 🟡 🟨 💛 🍌",
            "أصفر صفراء",
            "gelb* *gelb",
            "amarillo* amarilla*",
            "żółty żółta żółte żółć",
            "amarelo* amarela*",
            "жёлт*",
            "sarı sarısı",
            "黄色 黄 黃色 黃",
            "צהוב* צהבהב* בננה בננות",
        ],
        tint(97, 165),
        &[Kin::Brutal, Kin::Riviera, Kin::Concrete, Kin::Desk],
    )
    .dark(-1),
    shade(
        [
            "green* 🟢 🟩 💚",
            "أخضر خضراء",
            "grün* *grün",
            "verde* verdos*",
            "zielon* zieleń",
            "verde* esverdead*",
            "зелён*",
            "yeşil*",
            "绿色 绿 綠色 綠",
            "ירוק* ירקרק*",
        ],
        tint(150, 140),
        &[Kin::Botanical, Kin::Fog, Kin::Mono],
    ),
    shade(
        [
            "teal turquoise* cyan aqua aquamarine* petrol",
            "تركواز* فيروزي*",
            "türkis* petrol cyan aquamarin*",
            "turquesa* cian aguamarina",
            "turkus* cyjan* morski_kolor",
            "turquesa* ciano água_marinha",
            "бирюз* циан аквамарин*",
            "turkuaz* camgöbeği akuamarin*",
            "青色 青绿 绿松石 蓝绿 湖蓝 青綠",
            "טורקיז* ציאן אקווה פטרול",
        ],
        tint(192, 115),
        &[Kin::Deep, Kin::Riviera, Kin::Porcelain],
    ),
    shade(
        [
            "blue* bluish cobalt sapphire* azure royal_blue 🔵 🟦 💙",
            "أزرق زرقاء سماوي*",
            "blau* bläulich* kobalt* himmelblau* saphir* *blau",
            "azul* celeste* zafiro* cobalto",
            "niebiesk* błękit* modr* szafir* kobalt*",
            "azul* safira cobalto celeste*",
            "синий синяя синее синие сине* голуб* лазур* сапфир*",
            "mavi* safir* kobalt*",
            "蓝色 蓝 天蓝 宝蓝 藍色 藍",
            "כחול* כחלחל* תכלת תכול* ספיר קובלט",
        ],
        tint(258, 175),
        &[Kin::Porcelain, Kin::Deep, Kin::Mono, Kin::Blueprint, Kin::Glass],
    ),
    shade(
        [
            "purple* violet* amethyst* plum plums aubergine* 🟣 🟪 💜",
            "بنفسجي* أرجواني* بنفسج",
            "lila violett* purpur* pflaume* aubergine* amethyst*",
            "morado* morada* violeta* púrpura* ciruela* berenjena* lila",
            "fioletow* fiolet purpur* śliwka śliwkow* ametyst*",
            "roxo* roxa* violeta* púrpura* ameixa* berinjela*",
            "фиолетов* пурпур* сливов* баклажан* аметист*",
            "mor morlar eflatun* mürdüm* patlıcan* ametist* lila",
            "紫色 紫 紫罗兰 紫羅蘭",
            "סגול* סגלגל* חציל* שזיפ* אמטיסט",
        ],
        tint(302, 170),
        &[Kin::Dusk, Kin::Mono, Kin::Glass, Kin::Arcade],
    ),
    shade(
        [
            "pink* blush bubblegum* bubble_gum dusty_rose dusty_pink 🩷",
            "وردي* زهري* زهرية",
            "rosa rosafarben* pink pinke* kaugummi* rosarot*",
            "rosa rosado* rosada* rosita chicle*",
            "różowy różowa różowe różowo* róż guma_balonowa",
            "rosa rosado* rosada* cor_de_rosa chiclete*",
            "розов* жвачк*",
            "pembe* toz_pembe balonlu_sakız",
            "粉色 粉红 粉 粉嫩 泡泡糖 粉紅",
            "ורוד* וורוד* ורדרד* פינק מסטיק* ורוד_עתיק",
        ],
        tint(358, 165),
        &[Kin::Candy, Kin::Sakura, Kin::Desk, Kin::Mono],
    )
    .dark(-1),
    shade(
        [
            "brown* sepia* tan 🟤 🟫 🤎",
            "بني* بنية سيبيا",
            "braun* sepia* *braun",
            "marrón marrones castaño* sepia pardo",
            "brąz brązow* sepia*",
            "marrom marrons castanho* sépia",
            "коричнев* сепия*",
            "kahverengi* sepya*",
            "棕色 棕 褐色 咖啡色",
            "חום חומה חומים חומות שחומ* ספיה",
        ],
        tint(54, 85),
        &[Kin::Vinyl, Kin::Autumn, Kin::Paper],
    )
    .on(tint(52, 34), tint(70, 32)),
    shade(
        [
            "black* ebony onyx obsidian* jet_black amoled oled ⚫ ⬛",
            "أسود سوداء",
            "schwarz* ebenholz* *schwarz",
            "negro* negra* ébano",
            "czarny czarna czarne czarno* czerń heban*",
            "preto* preta* negro* negra* ébano",
            "чёрный чёрная чёрное чёрно*",
            "siyah* kara simsiyah",
            "黑色 黑 纯黑 純黑",
            "שחור* שחרחר* אוניקס",
        ],
        tint(260, 5),
        &[Kin::Mono, Kin::Concrete, Kin::Glass],
    )
    .dark(4)
    .neutral(&[Night::Black], &[Day::Turned, Day::White]),
    shade(
        [
            "white* snowy_white milk milky ⚪ ⬜ 🥛",
            "أبيض بيضاء",
            "weiß* *weiß",
            "blanco* blanca*",
            "biały biała białe biało* biel",
            "branco* branca*",
            "белый белая белое белые бело*",
            "beyaz* bembeyaz",
            "白色 白 纯白 純白",
            "לבן לבנה לבנים לבנות לבנבנ* צחור* חלב",
        ],
        tint(250, 5),
        &[Kin::Mono, Kin::Porcelain, Kin::Riviera],
    )
    .dark(-4)
    .neutral(&[Night::Deep, Night::Inset], &[Day::White, Day::Inset]),
    shade(
        [
            "gray* grey* ash ashen 🩶",
            "رمادي*",
            "grau* gräulich* *grau",
            "gris grises grisáce* ceniza",
            "szary szara szare szaro* popielat*",
            "cinza* cinzent* acinzentad*",
            "серый серая серое серые серо* пепельн*",
            "gri griler grimsi",
            "灰色 灰",
            "אפור* אפרפר* אפר",
        ],
        tint(250, 7),
        &[Kin::Concrete, Kin::Mono, Kin::Fog],
    )
    .neutral(&[Night::Deep, Night::Inset], &[Day::Inset, Day::Paper]),
    shade(
        [
            "charcoal* graphite* slate* anthracite*",
            "فحمي* جرافيت أردوازي*",
            "anthrazit* graphit* schiefer*",
            "carbón grafito* pizarra antracita*",
            "grafit* antracyt* łupkow*",
            "carvão grafite* ardósia antracite*",
            "графит* антрацит* угольн*",
            "antrasit* grafit* kömür_grisi füme",
            "炭灰 石墨 石板灰",
            "פחם פחמים גרפיט אנתרציט צפחה",
        ],
        tint(252, 10),
        &[Kin::Concrete, Kin::Mono, Kin::Fog],
    )
    .dark(3)
    .neutral(&[Night::Deep, Night::Inset], &[Day::Turned, Day::Inset]),
    shade(
        [
            "beige* cream* creamy ivory* vanilla* ecru sand_color eggshell off_white",
            "بيج* كريمي* عاجي* فانيلا",
            "beige* creme* cremefarben* elfenbein* vanille*",
            "beige* crema* cremoso marfil* vainilla*",
            "beż beżow* krem kremow* kość_słoniowa wanili*",
            "bege* creme* marfim baunilha*",
            "беж беже* кремов* слоновая_кость ваниль*",
            "bej krem krem_rengi fildişi* vanilya*",
            "米色 米白 奶油 奶油色 象牙白 香草",
            "בז קרם שמנת שנהב וניל* לבן_שבור",
        ],
        tint(80, 28),
        &[Kin::Paper, Kin::Riviera, Kin::Mono],
    )
    .dark(-3)
    .neutral(&[Night::Deep, Night::Inset], &[Day::Paper, Day::Tinted]),
    shade(
        [
            "gold golden* gilded",
            "ذهبي* ذهب",
            "gold golden* goldig* vergoldet*",
            "dorado* dorada* oro",
            "złoty złota złote złoto* pozłacan*",
            "dourado* dourada* ouro",
            "золот*",
            "altın* yaldızlı*",
            "金色 黄金 鎏金 黃金",
            "זהב זהוב* מוזהב*",
        ],
        tint(86, 130),
        &[Kin::Mono, Kin::Vinyl, Kin::Porcelain, Kin::Glass],
    )
    .dark(1)
    .on(tint(65, 12), tint(86, 16)),
    shade(
        [
            "silver* chrome* platinum* pewter",
            "فضي* فضة بلاتيني*",
            "silber* chrom platin*",
            "plateado* plateada* plata cromo platino",
            "srebro srebrn* chrom platyn*",
            "prateado* prateada* prata cromo platina",
            "серебр* хром платин*",
            "gümüş* krom platin*",
            "银色 银 铂金 銀色 銀",
            "כסף כסוף כסופה כסופים כסופות מוכספ* כרום פלטינה",
        ],
        tint(250, 34),
        &[Kin::Space, Kin::Mono, Kin::Concrete],
    )
    .on(tint(252, 12), tint(250, 7)),
    shade(
        [
            "navy navy_blue dark_blue midnight_blue",
            "كحلي* أزرق_داكن",
            "marineblau* dunkelblau* nachtblau*",
            "azul_marino azul_oscuro",
            "granat granatow*",
            "azul_marinho azul_escuro",
            "тёмно_син*",
            "lacivert*",
            "深蓝 藏青 海军蓝 深藍",
            "כחול_כהה נייבי כחול_לילה כחול_חצות כחול_נייבי",
        ],
        tint(262, 125),
        &[Kin::Glass, Kin::Blueprint, Kin::Porcelain, Kin::Deep],
    )
    .dark(3)
    .on(tint(263, 58), tint(256, 18)),
    shade(
        [
            "lavender* lilac* mauve wisteria* periwinkle* 🪻",
            "لافندر خزامى ليلكي* موف",
            "lavendel* flieder* mauve",
            "lavanda* malva glicinia* lilas",
            "lawend* lilio* bzow* bzu",
            "lavanda* lilás lilases malva",
            "лаванд* сирен* лилов*",
            "lavanta* leylak*",
            "薰衣草 淡紫 丁香 紫藤 浅紫",
            "לבנדר אזוביון לילך לילכי* סגול_בהיר",
        ],
        tint(302, 115),
        &[Kin::Dusk, Kin::Desk, Kin::Sakura, Kin::Candy],
    )
    .dark(-1),
    shade(
        [
            "mint minty pistachio* seafoam",
            "نعناع* فستقي*",
            "minze* mint mintgrün* pistazie*",
            "menta* pistacho*",
            "mięta mięty miętow* pistacj*",
            "menta* hortelã pistache*",
            "мята мятн* фисташ*",
            "nane mint fıstık fıstık_yeşili",
            "薄荷 薄荷绿 开心果 抹茶绿",
            "מנטה נענע פיסטוק*",
        ],
        tint(166, 100),
        &[Kin::Desk, Kin::Candy, Kin::Botanical],
    )
    .dark(-2),
    shade(
        [
            "emerald* jade malachite*",
            "زمرد* يشم",
            "smaragd* jade jadegrün*",
            "esmeralda* jade",
            "szmaragd* jadeit*",
            "esmeralda* jade",
            "изумруд* нефрит* малахит*",
            "zümrüt* yeşim*",
            "翡翠 祖母绿 玉 碧玉 祖母綠",
            "אמרלד אזמרגד ברקת ג'ייד",
        ],
        tint(162, 135),
        &[Kin::Botanical, Kin::Mono, Kin::Glass, Kin::Porcelain],
    )
    .on(tint(165, 42), tint(160, 20)),
    shade(
        [
            "coral salmon* flamingo* 🦩 🪸",
            "مرجاني* سلموني*",
            "koralle* korallenrot* lachs* flamingo*",
            "coral salmón flamenco*",
            "koral koralow* łososiow* flaming*",
            "coral salmão flamingo*",
            "коралл* лососев* фламинго",
            "mercan* somon* flamingo*",
            "珊瑚色 珊瑚 三文鱼色 火烈鸟",
            "אלמוג אלמוגי אלמוגית קורל סלמון פלמינגו*",
        ],
        tint(26, 160),
        &[Kin::Riviera, Kin::Desk, Kin::Candy],
    )
    .dark(-1),
    shade(
        [
            "peach* apricot* 🍑",
            "خوخي* مشمشي* خوخ مشمش",
            "pfirsich* aprikose* aprikot",
            "melocotón* durazno* albaricoque*",
            "brzoskwini* morel*",
            "pêssego* damasco*",
            "персик* абрикос*",
            "şeftali* kayısı*",
            "桃色 蜜桃 杏色 桃子",
            "אפרסק* משמש משמשים",
        ],
        tint(48, 125),
        &[Kin::Desk, Kin::Candy, Kin::Riviera, Kin::Dusk],
    )
    .dark(-2),
    shade(
        [
            "rose_gold rosegold",
            "ذهبي_وردي وردي_ذهبي",
            "roségold*",
            "oro_rosa oro_rosado",
            "różowe_złoto",
            "ouro_rosa ouro_rosé",
            "розовое_золото",
            "rose_gold pembe_altın gül_altını",
            "玫瑰金",
            "זהב_ורוד ורוד_זהב רוז_גולד",
        ],
        tint(34, 88),
        &[Kin::Porcelain, Kin::Mono, Kin::Candy, Kin::Glass],
    )
    .on(tint(18, 22), tint(24, 18)),
    shade(
        [
            "burgundy* maroon* bordeaux oxblood cranberry wine_red dark_red blood_red",
            "خمري* عنابي* نبيتي*",
            "weinrot* bordeaux* burgunder* dunkelrot*",
            "burdeos granate* vinotinto* rojo_vino rojo_oscuro",
            "bordow* burgund*",
            "bordô* vinho_tinto grená",
            "бордов* бургунд* тёмно_красн*",
            "bordo* vişne* vişneçürüğü",
            "酒红 酒紅 暗红 勃艮第",
            "בורדו בורגונדי* אדום_כהה אדום_יין אדום_דם חמוציות",
        ],
        tint(13, 135),
        &[Kin::Vinyl, Kin::Paper, Kin::Autumn, Kin::Mono],
    )
    .dark(1)
    .on(tint(12, 46), tint(20, 20)),
    shade(
        [
            "olive* khaki* sage avocado* army military* camouflage* camo soldier* 🫒 🥑",
            "زيتوني* زيتون كاكي أفوكادو عسكري* تمويه",
            "oliv* khaki* salbei* avocado* militär* camouflage* soldat*",
            "oliva olivas aceituna* caqui salvia aguacate* militar* camuflaje*",
            "oliwkow* oliwka khaki szałwi* awokado* wojsk* żołnierz*",
            "oliva azeitona* cáqui sálvia abacate* militar* camuflad*",
            "оливк* хаки шалфе* авокадо военн* камуфляж* солдат*",
            "zeytin* haki* adaçayı avokado* askeri asker* kamuflaj*",
            "橄榄 橄榄绿 卡其 牛油果 橄欖 军事 迷彩 士兵 軍事",
            "זית זיתים ירוק_זית חאקי אבוקדו מרווה צבא צבאי צבאית חייל* הסוואה",
        ],
        tint(116, 95),
        &[Kin::Fog, Kin::Botanical, Kin::Vinyl],
    ),
    shade(
        [
            "copper* bronze* rust terracotta* brick bricks",
            "نحاسي* نحاس برونزي* برونز طوبي",
            "kupfer* bronze* rostrot* rost terrakotta* ziegel*",
            "cobre* bronce* terracota* ladrillo* óxido",
            "miedzian* miedź terakot* ceglan* cegła rdza",
            "cobre* bronze* terracota* tijolo* ferrugem",
            "медн* медь бронз* терракот* кирпич* ржавчин*",
            "bakır* bronz* terakota* kiremit* tuğla*",
            "铜色 铜 青铜 赤陶 砖红 銅",
            "נחושת* ברונזה ארד טרקוטה חלוד* קיר_לבנים",
        ],
        tint(44, 135),
        &[Kin::Desert, Kin::Concrete, Kin::Vinyl, Kin::Autumn],
    ),
    shade(
        [
            "magenta* fuchsia* hot_pink",
            "فوشيا* ماجنتا",
            "magenta* fuchsia* pinkrot",
            "magenta* fucsia*",
            "magenta magentow* fuksj*",
            "magenta* fúcsia*",
            "маджент* фукси*",
            "macenta* fuşya*",
            "洋红 品红 洋紅",
            "מג'נטה מגנטה פוקסיה",
        ],
        tint(342, 215),
        &[Kin::Arcade, Kin::Brutal, Kin::Dusk],
    ),
    shade(
        [
            "indigo* ultramarine*",
            "نيلي*",
            "indigo* ultramarin*",
            "índigo* añil ultramar*",
            "indygo* ultramaryn*",
            "índigo* anil ultramar*",
            "индиго* ультрамарин*",
            "çivit* indigo* lacivert_mor",
            "靛蓝 靛青 靛",
            "אינדיגו אולטרמרין",
        ],
        tint(278, 160),
        &[Kin::Dusk, Kin::Glass, Kin::Space, Kin::Porcelain],
    )
    .dark(1),
    shade(
        [
            "lime limes chartreuse",
            "ليموني* فوسفوري*",
            "limette* limettengrün* limone",
            "lima verde_lima",
            "limonka limonkow*",
            "lima verde_limão",
            "лайм* салатов*",
            "misket_limonu lime",
            "青柠 黄绿 荧光绿 青檸",
            "ליים ירוק_ליים ירוק_לימון ירוק_זרחני",
        ],
        tint(126, 190),
        &[Kin::Concrete, Kin::Brutal, Kin::Arcade],
    ),
    shade(
        [
            "amber* mustard* ochre* ocher* saffron*",
            "كهرمان* خردلي* زعفران*",
            "bernstein* senf* ocker* safran*",
            "ámbar* mostaza* ocre* azafrán*",
            "bursztyn* musztard* ochr* szafran*",
            "âmbar* mostarda* ocre* açafrão*",
            "янтар* горчи* охр* шафран*",
            "kehribar* hardal* safran* okr",
            "琥珀 芥末黄 赭石 藏红花",
            "ענבר* חרדל* אוכרה זעפרן כורכום",
        ],
        tint(76, 145),
        &[Kin::Autumn, Kin::Vinyl, Kin::Terminal, Kin::Desert],
    ),
];
