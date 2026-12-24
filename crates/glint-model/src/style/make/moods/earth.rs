//! Land and water, and what grows and lives there.

use super::super::super::{Pattern, Scene, Weather};
use super::super::families::Kin;
use super::super::story::{Day, Night, tint, tints};
use super::{Mood, mood};

/// The moods of the earth.
pub(super) const MOODS: &[Mood] = &[
    Mood {
        dark: 1,
        kin: &[Kin::Fog, Kin::Botanical, Kin::Autumn],
        scene: Some(Scene::Forest),
        signs: &["tree-pine", "trees", "tent-tree", "leaf"],
        ..mood([
            "forest* woods woodland* pine pines deer mushroom* toadstool* swamp* marsh marshes marshland* wetland* \
             treehouse* goblincore tree trees beaver* raccoon* moose badger* 🌲 🌳 🍄 🦌",
            "غابة* غابات صنوبر* غزال* مستنقع* شجرة أشجار",
            "wald* wälder* tanne tannen* *wald hirsch* reh pilz pilze sumpf sümpfe moor moore baum bäume",
            "bosque* pinar* pino pinos ciervo* venado* seta setas hongo* pantano* árbol árboles",
            "las lasy lasu lasem leśn* puszcz* sosna sosny lesie lasów lasach jeleń jeleni* grzyb* bagno bagna \
             mokradł* drzewo drzewa",
            "floresta* mata bosque* pinheiro* pinhal cervo* veado* cogumelo* pântano* árvore árvores",
            "лес леса лесу лесом лесн* сосна сосны сосновы* олень олени гриб* грибы болото болота деревья деревьев",
            "orman* çam çamlar geyik* mantar* bataklık* ağaç ağaçlar",
            "森林 树林 樹林 林 鹿 蘑菇 沼泽 沼澤 树木 大树 樹木",
            "יער יערות חורש חורשה חורשות עצים אורן אורנים פטריה פטרייה פטריות אייל איילים צבי צבאים ביצה ביצות",
        ])
    },
    Mood {
        kin: &[Kin::Botanical, Kin::Riviera, Kin::Deep],
        tints: Some(
            tints(
                tint(166, 42),
                tint(128, 26),
                tint(150, 150),
                tint(20, 175),
                tint(88, 140),
            )
            .vivid(115),
        ),
        pattern: Some(Pattern::Leaves),
        signs: &["tree-palm", "leaf", "bird"],
        ..mood([
            "jungle* tropical tropic* rainforest* palm palms parrot* dinosaur* snake snakes lizard* gecko* crocodile* \
             frog frogs monkey* gorilla* toucan* koala* 🌴 🦜 🦕 🦖",
            "أدغال استوائي* نخيل نخلة ديناصور* أفعى ثعبان* ضفدع قرد قرود",
            "dschungel* tropen* tropisch* urwald* regenwald* palme palmen* dinosaurier* schlange schlangen eidechse* \
             krokodil* frosch frösche affe affen",
            "selva* tropical* trópico* jungla* palmera* dinosaurio* serpiente* lagarto* cocodrilo* rana ranas gorila*",
            "dżungl* tropik* palma palmy palmow* dinozaur* wąż węże jaszczurk* krokodyl* żaba żaby małpa małpy małpk*",
            "selva* tropical* trópico* palmeira* dinossauro* cobra cobras lagarto* crocodilo* sapo sapos macaco*",
            "джунгл* тропик* тропич* пальм* динозавр* змея змеи ящериц* крокодил* лягушк* обезьян*",
            "tropik* palmiye* cangıl* dinozor* yılan* timsah* kurbağa* maymun*",
            "丛林 热带 雨林 棕榈 叢林 熱帶 恐龙 蛇 蜥蜴 鳄鱼 青蛙 鱷魚 猴子",
            "ג'ונגל* גונגל טרופי* יער_גשם יערות_גשם דקל דקלים עץ_דקל עצי_דקל תוכי תוכים דינוזאור* נחש נחשים לטאה \
             תנין תנינים צפרדע* קוף קופים",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Botanical, Kin::Sakura, Kin::Porcelain],
        scene: Some(Scene::Meadow),
        signs: &["flower-2", "sprout", "birdhouse", "flower"],
        ..mood([
            "garden* greenhouse* park parks ladybug* dragonfly* snail* beetle* 🐞",
            "حديقة* حدائق بستان*",
            "garten* gewächshaus* park parks *garten marienkäfer* libelle*",
            "jardín* huerto* invernadero* parque* mariquita* libélula*",
            "ogród* szklarni* park parki biedronk* ważk*",
            "jardim jardins quintal* horta* parque* joaninha* libélula*",
            "сад сада саду сады садов* парк парка парке оранжере* стрекоз*",
            "bahçe* park parkı sera uğur_böceği yusufçuk",
            "花园 花園 庭院 公园 公園 园林 瓢虫 蜻蜓",
            "גינה גינות גינת גן גנים בוסתנ* חממה חממות פארק* חיפושית חיפושיות שפירית",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Sakura, Kin::Botanical, Kin::Porcelain],
        tints: Some(tints(
            tint(338, 32),
            tint(8, 20),
            tint(356, 160),
            tint(150, 95),
            tint(146, 85),
        )),
        scene: Some(Scene::Blossom),
        weather: Some(Weather::Petals),
        signs: &["flower-2", "flower", "rose"],
        ..mood([
            "flower* floral bloom* blossom* bouquet* tulip* daisy daisies peon* petal* wildflower* orchid* lotus* \
             lily lilies iris hydrangea* poppy poppies magnolia* dandelion* 🌷 🌼 🌺 💐 🪷",
            "زهرة* زهور أزهار أوركيد* زنبق* لوتس ياسمين* نرجس",
            "blume* blumig* blüte* blüten* tulpe* *blume *blumen *blüte *blüten orchidee* lotus* lilie* mohnblume* \
             magnolie*",
            "flor flores floral* tulip* orquídea* loto lirio* amapola* margarita* magnolia*",
            "kwiat* tulipan* orchide* lotos lilia lilie mak maki stokrotk* magnolia*",
            "flor flores floral florid* tulipa* orquídea* lótus lírio* margarida*",
            "цветок цветы цветов цветоч* букет* тюльпан* орхиде* лотос* лилия лилии мак маки ромашк*",
            "çiçek* lale laleler orkide* nilüfer* papatya* zambak*",
            "花 花朵 花卉 兰花 荷花 莲花 百合 菊花 牡丹",
            "פרח פרחים פרחי פרחוני* פרחי_בר פריחה כלנית כלניות רקפת רקפות סחלב* נרקיס* צבעונים טוליפ* פרג פרגים \
             שקדיה שקדייה",
        ])
    },
    Mood {
        weight: 12,
        dark: -3,
        kin: &[Kin::Riviera, Kin::Autumn, Kin::Botanical, Kin::Desk],
        tints: Some(
            tints(
                tint(252, 46),
                tint(94, 38),
                tint(88, 165),
                tint(244, 115),
                tint(84, 155),
            )
            .noon(tint(54, 130))
            .window(tint(92, 165))
            .on(&[], &[Day::Bold, Day::Tinted, Day::Blend]),
        ),
        scene: Some(Scene::Meadow),
        signs: &["flower", "sun", "bird"],
        ..mood([
            "sunflower* 🌻",
            "دوار_الشمس عباد_الشمس",
            "sonnenblume*",
            "girasol*",
            "słonecznik*",
            "girassol*",
            "подсолнух* подсолнечник*",
            "ayçiçeği* ayçiçek* günebakan*",
            "向日葵",
            "חמנית חמניות",
        ])
    },
    Mood {
        kin: &[Kin::Sakura, Kin::Porcelain, Kin::Paper],
        tints: Some(tints(
            tint(8, 38),
            tint(10, 22),
            tint(14, 180),
            tint(150, 80),
            tint(12, 130),
        )),
        signs: &["rose", "heart", "flower-2"],
        ..mood([
            "roses rose 🌹",
            "وردة* ورود ورد جوري",
            "rosen* rose",
            "rosas rosal*",
            "róża róże róży różan* różami",
            "rosas roseira* roseiral",
            "роза розы роз розам",
            "gül güller gülü gülleri",
            "玫瑰 玫瑰花",
            "ורד ורדים שושנה שושנים",
        ])
    },
    Mood {
        weight: 12,
        kin: &[Kin::Sakura],
        scene: Some(Scene::Blossom),
        weather: Some(Weather::Petals),
        signs: &["flower-2", "cherry", "flower"],
        ..mood([
            "sakura cherry_blossom* hanami 🌸",
            "ساكورا أزهار_الكرز",
            "kirschblüte* sakura",
            "sakura* cerezo* flor_de_cerezo flores_de_cerezo",
            "sakura kwiat_wiśni kwiaty_wiśni kwitnąca_wiśnia",
            "sakura cerejeira* flor_de_cerejeira",
            "сакур* цветение_вишни",
            "sakura* kiraz_çiçeği kiraz_çiçekleri",
            "樱花 櫻花 樱花树",
            "סאקורה סקורה פריחת_דובדבן פריחת_דובדבנים עץ_דובדבן עצי_דובדבן",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Botanical, Kin::Fog, Kin::Desk],
        pattern: Some(Pattern::Leaves),
        signs: &["leaf", "sprout", "clover", "vegan"],
        ..mood([
            "plants plant leaf leaves botanic* fern ferns moss* herb* vine vines succulent* bamboo ivy monstera* 🌿 🍀 🌱",
            "نباتات نبات* أوراق ورق_الشجر خيزران",
            "pflanze* blatt blätter* moos* farn farne bambus* kräuter*",
            "planta plantas hojas hoja helecho* musgo* bambú*",
            "rośliny roślin* liść liści* mech mchu paproc* bambus* zioła",
            "planta plantas folha* samambaia* musgo* bambu ervas",
            "растени* лист листья листва мох папоротник* бамбук*",
            "yaprak* bitki* yosun* bambu* eğrelti",
            "植物 叶子 绿叶 竹 苔 葉",
            "צמח צמחים צמחי צמחייה צמחיה עלה עלים עציץ עציצים בוטני בוטנית שרך שרכים טחב במבוק סוקולנט*",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Botanical, Kin::Fog, Kin::Riviera],
        tints: Some(tints(
            tint(140, 28),
            tint(108, 26),
            tint(132, 110),
            tint(66, 115),
            tint(88, 95),
        )),
        scene: Some(Scene::Meadow),
        signs: &["clover", "wheat", "flower", "tractor"],
        ..mood([
            "meadow* field fields prairie* grass* countryside farm farms farmhouse pasture* horse horses pony ponies \
             cow cows sheep scotland scottish ireland irish celtic barn barns corn cornfield* tractor* scarecrow* \
             farmer* pig pigs piglet* chicken* hen hens rooster* goat* lamb lambs 🌾 🐴 🐄 🐑 ☘",
            "مرج مروج حقل حقول ريف* مزرعة* مزارع حصان خيول خيل اسكتلندا ايرلندا حظيرة جرار دجاج* خروف ماعز",
            "wiese* feld felder* bauernhof* weide weiden landleben pferd* kühe schafe schottland irland scheune* \
             traktor* schwein* huhn hühner ziege* bauer bauern",
            "prado* campo campos campestre* pradera* granja* caballo* escocia irlanda granero* tractor* cerdo* \
             gallina* cabra* granjero*",
            "łąka łąki łąk pole pola wieś wiejsk* farma konie konik* szkocja irlandia stodoła stodoł* traktor* świnia \
             świnie kura kury koza kozy rolnik*",
            "prado* campo campos fazenda* cavalo* escócia irlanda celeiro* trator* porco porcos galinha* cabra* \
             fazendeiro*",
            "луг луга лугов* поле поля полев* ферма деревенск* лошад* кони шотланд* ирланд* амбар* трактор* свинья \
             свиньи курица куры коза козы фермер*",
            "çayır* tarla* çiftlik* kırsal atlar iskoçya irlanda ahır traktör* domuz* tavuk* keçi* çiftçi*",
            "草原 田野 草地 田园 乡村 田園 鄉村 马 骏马 苏格兰 爱尔兰 馬 谷仓 穀倉 拖拉机 玉米 小猪 母鸡 公鸡 山羊 农民 農民",
            "שדה שדות אחו דשא מדשאה חווה חוות חקלא* סוס סוסים פרה פרות כבשה כבשים תרנגול* עיזים טרקטור* דחליל* קיבוץ \
             סקוטלנד אירלנד",
        ])
    },
    Mood {
        kin: &[Kin::Fog, Kin::Aurora, Kin::Dusk, Kin::Mono],
        scene: Some(Scene::Peaks),
        signs: &["mountain", "mountain-snow", "tent"],
        ..mood([
            "mountain* peak peaks alpine alps hiking summit* hill hills himalaya* canada canadian patagonia yosemite \
             valley* peru inca incas machu_picchu ⛰ 🏔",
            "جبل* جبال* وادي بيرو",
            "berg berge bergen alpen* gebirge* gipfel* kanada tal täler peru",
            "montaña* cumbre* cordillera* sierra* andes canadá patagonia valle valles perú",
            "góra góry gór górach górsk* szczyt* tatry kanada dolina doliny peru",
            "montanha* serra serras cume* canadá vale vales peru",
            "гора горы горах горн* вершин* альпы канад* долина долины перу",
            "dağ dağlar dağları dağda zirve* kanada vadi vadiler peru",
            "山 山脉 高山 山脈 山谷 秘鲁",
            "הר הרים הררי* פסגה פסגות גבעה גבעות עמק עמקים אלפים הימלאיה חרמון קנדה פרו",
        ])
    },
    Mood {
        kin: &[Kin::Desert, Kin::Riviera],
        scene: Some(Scene::Dunes),
        signs: &["sun", "tent", "tree-palm", "compass"],
        ..mood([
            "desert* sahara dune dunes sand sands sandy camel* oasis cactus* australia* outback canyon* scorpion* \
             kangaroo* 🌵 🏜 🐪",
            "صحراء* صحراوي* كثبان رمل* رمال واحة* أستراليا أخدود",
            "wüste* düne* sand sandig* oase* kaktus* australien* canyon*",
            "desierto* duna dunas arena arenas oasis cactus australia* cañón cañones",
            "pustynia pustyni pustynn* wydma wydmy piasek piaski piaszczyst* oaza australia* kanion*",
            "deserto* duna dunas areia* oásis cacto* austrália* cânion*",
            "пустын* дюна дюны песок песка пески песчан* оазис* австрали* каньон*",
            "çöl çölde çölün çöller kum kumlar kumlu vaha avustralya* kanyon*",
            "沙漠 沙丘 绿洲 仙人掌 綠洲 澳大利亚 峡谷 峽谷",
            "מדבר מדברי* חול חולות דיונה דיונות סהרה גמל גמלים קקטוס* קניון אוסטרלי* נגב ערבה",
        ])
    },
    Mood {
        kin: &[Kin::Desert, Kin::Autumn, Kin::Botanical],
        tints: Some(tints(
            tint(48, 32),
            tint(82, 38),
            tint(58, 150),
            tint(135, 80),
            tint(70, 130),
        )),
        scene: Some(Scene::Sunset),
        signs: &["paw-print", "sun", "tent-tree", "binoculars"],
        ..mood([
            "safari* savanna* savannah* africa african lion lions tiger* zebra* elephant* giraffe* cheetah* leopard* \
             hippo* rhino* gazelle* 🦁 🐯 🐘 🦒 🦓",
            "سفاري سافانا أفريقيا أسد* نمر* فيل زرافة*",
            "safari* savanne* afrika* löwe* tiger* zebra* elefant* giraffe*",
            "safari* sabana* áfrica* león leones tigre* cebra* elefante* jirafa*",
            "safari sawann* afryk* lew lwy tygrys* zebra zebry słoń słonie żyraf*",
            "safári* savana* áfrica* leão leões tigre* zebra* elefante* girafa*",
            "сафари саванн* африк* лев львы тигр* зебра* слон слоны жираф*",
            "safari* savan savana* afrika* aslan* kaplan* zebra* fil filler zürafa*",
            "草原动物 非洲 狮子 老虎 斑马 大象 长颈鹿 獅子",
            "ספארי סוואנה אפריק* אריה אריות נמר נמרים טיגריס* זברה זברות פיל פילים ג'ירפ* גירפה גן_חיות",
        ])
    },
    Mood {
        kin: &[Kin::Deep, Kin::Riviera, Kin::Porcelain],
        scene: Some(Scene::Sea),
        signs: &["waves-horizontal", "anchor", "sailboat", "lighthouse"],
        ..mood([
            "sea seas ocean* marine maritime nautical sail* harbor* harbour* lighthouse* ship ships boat boats yacht* \
             wave waves tsunami* whirlpool* seagull* crab crabs lobster* 🌊 ⚓ ⛵",
            "بحر* محيط* أمواج موج ميناء* منارة* نورس",
            "meer* ozean* welle* hafen* leuchtturm* maritim* *meer nordsee* ostsee* möwe* krabbe*",
            "mar mares océano* marin* ola olas puerto* faro faros gaviota* cangrejo*",
            "morze morza morski* morska morskie ocean* fala fale latarnia_morska morzem bałtyk* mewa mewy krab kraby",
            "mar mares oceano* onda ondas porto_seguro farol faróis marinh* gaivota* caranguejo*",
            "море моря морем морск* океан* волна волны маяк* гавань чайка чайки краб крабы",
            "deniz* okyanus* dalga* liman* fener martı martılar yengeç*",
            "海 大海 海洋 海浪 灯塔 燈塔 海鸥 螃蟹 海鷗",
            "ים אוקיינוס* אוקיאנוס* אוקינוס גל גלים נמל מגדלור* אונייה אוניה אוניות ספינה ספינות סירה סירות מפרש* \
             יאכטה יאכטות עוגן שחף שחפים צונאמי",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Deep],
        scene: Some(Scene::Reef),
        weather: Some(Weather::Bubbles),
        signs: &["fish", "anchor", "shell"],
        ..mood([
            "deep_sea deep_ocean abyss* submarine* whale* shark* octopus* kraken* 🐋 🐙 🦈",
            "أعماق* حوت* أخطبوط* غواصة*",
            "tiefsee* wal wale hai haie haifisch* u_boot*",
            "profundidad* submarino* abismo* ballena* tiburón tiburones pulpo*",
            "głębin* wieloryb* rekin* otchłań",
            "profundeza* fundo_do_mar submarino* baleia* tubarão tubarões polvo*",
            "глубин* кит киты акула акулы осьминог*",
            "derin_deniz derinlik* denizaltı* balina* köpekbalı* köpek_balığı ahtapot*",
            "深海 鲸鱼 鲨鱼 章鱼 潜水艇 鯨魚 鯊魚",
            "מעמקים מעמקי_ים ים_עמוק מצולות תהום צוללת צוללות לווייתנ* לוויתנ* לויתנ* כריש כרישים תמנונ*",
        ])
    },
    Mood {
        dark: 1,
        kin: &[Kin::Deep],
        scene: Some(Scene::Reef),
        weather: Some(Weather::Bubbles),
        signs: &["fish", "shell", "turtle"],
        ..mood([
            "reef* underwater aquarium* jellyfish* dolphin* mermaid* turtle* snorkel* diving lagoon* clownfish 🐠 🐬 🧜 🐢",
            "شعاب* مرجان تحت_الماء سلحفاة دلفين*",
            "korallenriff* riff riffe unterwasser* aquari* qualle* schildkröte* delfin* lagune*",
            "arrecife* submarina* acuario* medusa* tortuga* delfín delfines laguna*",
            "rafa rafy podwodn* akwarium* meduza meduzy żółw* delfin* laguna laguny",
            "recife* subaquátic* aquário* água_viva tartaruga* golfinho* lagoa*",
            "риф рифы подводн* аквариум* медуз* черепах* дельфин* лагуна лагуны",
            "resif* su_altı sualtı* akvaryum* denizanası kaplumbağa* yunuslar lagün*",
            "珊瑚礁 海底 水下 水母 水族馆 海龟 乌龟 海豚 泻湖",
            "שונית שוניות אלמוגים מתחת_למים תת_ימי* אקווריומ* אקוריומ* מדוזה מדוזות דולפינ* צבים צב_ים בת_ים \
             בתולת_ים צלילה שנורקל* לגונה",
        ])
    },
    Mood {
        dark: -3,
        kin: &[Kin::Riviera, Kin::Desert, Kin::Deep],
        tints: Some(tints(
            tint(238, 46),
            tint(84, 30),
            tint(208, 115),
            tint(35, 150),
            tint(80, 130),
        )),
        scene: Some(Scene::Sea),
        signs: &["umbrella", "sun", "shell", "tree-palm"],
        ..mood([
            "beach* coast* shore* seaside surf surfing sandcastle* california* los_angeles malibu seashell* starfish* \
             🏖 🐚",
            "شاطئ* شواطئ ساحل* صدفة أصداف",
            "strand* strände* küste* ufer *strand muschel* seestern*",
            "playa* costa costas costero* california concha conchas estrella_de_mar",
            "plaża plaży plażow* wybrzeż* plażę muszla muszle muszelk* rozgwiazd*",
            "praia* costa litoral* concha conchas estrela_do_mar",
            "пляж* берег* побереж* ракушк* морская_звезда",
            "plaj* sahil* kumsal* kıyı* deniz_kabuğu denizyıldızı",
            "海滩 沙滩 海边 海岸 海灘 沙灘 海邊 贝壳 海星 貝殼",
            "חוף חופים חוף_ים שפת_ים צדף צדפים קונכי* כוכב_ים ארמון_חול גלישה גלשנ* גולשים קליפורני* שמשיה שמשייה \
             אילת",
        ])
    },
    Mood {
        kin: &[Kin::Fog, Kin::Deep, Kin::Porcelain],
        tints: Some(tints(
            tint(215, 38),
            tint(205, 18),
            tint(214, 105),
            tint(160, 70),
            tint(200, 65),
        )),
        pattern: Some(Pattern::Waves),
        signs: &["droplets", "waves-horizontal", "fish", "kayak"],
        ..mood([
            "water* lake* river* pond* stream* creek* waterfall* fishing 💧",
            "ماء مياه بحيرة* نهر* أنهار شلال*",
            "wasser* fluss* flüsse* teich* bach wasserfall* seen angeln",
            "agua* lago lagos río ríos cascada* arroyo* pesca",
            "woda wody wodn* jezior* rzeka rzeki wodospad* staw wędkarstwo",
            "água* lago lagos rio rios cachoeira* riacho* pesca",
            "вода воды водн* озер* река реки речн* водопад* пруд рыбалка",
            "su sular göl gölü göller nehir* ırmak* şelale*",
            "水 湖 河 溪 瀑布 湖水 钓鱼",
            "מים אגם אגמים נהר נהרות נחל נחלים מפל מפלים בריכה בריכות מעיינ* טיפות דיג כינרת כנרת",
        ])
    },
    Mood {
        dark: -2,
        kin: &[Kin::Riviera, Kin::Deep],
        scene: Some(Scene::Sea),
        signs: &["tree-palm", "sailboat", "shell"],
        ..mood([
            "island* hawaii* maldives bali caribbean* archipelago* reggae* cuba* havana jamaica* ukulele* coconut* 🏝",
            "جزيرة* جزر كوبا جوز_الهند",
            "insel* karibik* kuba* havanna ukulele*",
            "isla islas isleñ* caribe* archipiélago* cuba* habana reggae ukelele* coco cocos",
            "wyspa wyspy wysp karaib* kuba hawana ukulele kokos*",
            "ilha* caribe* arquipélago* cuba* havana reggae ukulele* coco cocos",
            "остров* карибск* куба гавана укулеле кокос*",
            "ada adası adalar* karayip* küba havana ukulele hindistan_cevizi",
            "岛 岛屿 海岛 島 古巴 哈瓦那 尤克里里 椰子",
            "אי איים איי הוואי באלי מלדיביים קריבי* קאריבי* קובה הוואנה ג'מייקה רגאיי קוקוס",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Autumn, Kin::Desert, Kin::Concrete],
        tints: Some(
            tints(tint(28, 34), tint(60, 26), tint(44, 180), tint(26, 195), tint(64, 150))
                .on(&[Night::Black, Night::Deep], &[]),
        ),
        weather: Some(Weather::Embers),
        signs: &["flame", "flame-kindling", "tent"],
        ..mood([
            "fire fires fiery flame* campfire* ember* bonfire* burning blaze* phoenix* firefighter* 🔥",
            "نار نيران لهب* جمر عنقاء",
            "feuer* flamme* glut* lagerfeuer* *feuer phönix*",
            "fuego* llama llamas hoguera* fogata* brasas fénix",
            "ogień ognia ognist* płomie* ognisk* żar ogniem feniks*",
            "fogo* chama chamas fogueira* brasa* fênix",
            "огонь огня огнен* пламя пламен* костёр костр* феникс*",
            "ateş* alev* şömine* kor anka_kuşu",
            "火 火焰 篝火 火堆 凤凰 鳳凰",
            "אש להבה להבות מדורה מדורות גחלים בוער* עוף_חול כבאי* שריפה",
        ])
    },
    Mood {
        dark: 4,
        kin: &[Kin::Concrete, Kin::Autumn, Kin::Space],
        tints: Some(
            tints(tint(22, 22), tint(35, 16), tint(38, 205), tint(24, 210), tint(52, 150))
                .on(&[Night::Black, Night::Inset], &[]),
        ),
        scene: Some(Scene::Peaks),
        weather: Some(Weather::Embers),
        signs: &["mountain", "flame", "flame-kindling"],
        ..mood([
            "volcano volcan* lava magma inferno 🌋",
            "بركان* حمم جحيم",
            "vulkan* lava hölle*",
            "volcán volcanes volcánic* lava infierno*",
            "wulkan* lawa lawy piekło piekieln*",
            "vulcão vulcões vulcânic* lava infern*",
            "вулкан* лава лавы адский адское",
            "volkan* yanardağ* lav cehennem*",
            "火山 熔岩 岩浆 地狱 地獄",
            "הר_געש הרי_געש געשי* וולקני* לבה לאבה מאגמה התפרצות גיהנום",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Concrete, Kin::Mono, Kin::Porcelain, Kin::Fog],
        tints: Some(tints(tint(80, 7), tint(85, 7), tint(64, 60), tint(245, 45), tint(78, 40)).vivid(75)),
        pattern: Some(Pattern::Hills),
        signs: &["mountain", "gem", "pickaxe"],
        ..mood([
            "stone stones rocks rocky marble* granite* cave caves cliff* ruins",
            "حجر* صخور صخر* رخام* كهف*",
            "stein steine steinig* fels* marmor* granit* höhle*",
            "piedra* roca rocas mármol* granito* cueva*",
            "kamień kamieni* skała skały marmur* granit* jaskini*",
            "pedra pedras rocha* mármore* granito* caverna*",
            "камень камни каменн* скала скалы мрамор* гранит* пещер*",
            "taş taşlar kaya kayalar mermer* granit* mağara*",
            "石头 石 岩石 大理石 洞穴",
            "אבן אבנים סלע סלעי* שיש גרניט* מערה מערות צוק צוקים חורבות",
        ])
    },
    Mood {
        weight: 9,
        kin: &[Kin::Desert, Kin::Paper, Kin::Autumn],
        tints: Some(tints(tint(45, 30), tint(68, 28), tint(40, 120), tint(118, 70), tint(60, 100)).vivid(80)),
        signs: &["amphora", "sprout", "shovel"],
        ..mood([
            "earth earthy soil clay mud pottery boho bohemian* 🏺",
            "أرض تراب* طين* فخار*",
            "erde erdig* lehm* ton töpfer* boho",
            "tierra* barro* arcilla* alfarer* boho",
            "ziemia ziemi glina gliny glinian* gleb*",
            "terra terras barro* argila* olaria* boho",
            "земля земли глина глины глинян* почва",
            "toprak* kil killi çömlek*",
            "泥土 大地 土地 陶土 黏土",
            "אדמה אדמות אדמתי* קרקע חימר חרס בוץ בוהו בוהמי*",
        ])
    },
    Mood {
        kin: &[Kin::Glass, Kin::Paper, Kin::Desk],
        scene: Some(Scene::Rooftops),
        signs: &["cat", "paw-print", "fish"],
        ..mood([
            "cat cats kitten* kitty feline meow 🐈 🐱 😺 🐾",
            "قطة* قطط قط",
            "katze* kater kätzchen* kätz*",
            "gato* gata gatas gatit*",
            "kot koty kota kotek kotk* kici* kotem kotami",
            "gato* gata gatas gatinh*",
            "кот коты кота кошк* котён* котик*",
            "kedi*",
            "猫 猫咪 貓 貓咪",
            "חתול* חתלתול* מיאו",
        ])
    },
    Mood {
        kin: &[Kin::Desk, Kin::Riviera, Kin::Paper],
        tints: Some(tints(
            tint(55, 26),
            tint(78, 28),
            tint(28, 150),
            tint(230, 105),
            tint(62, 115),
        )),
        signs: &["dog", "paw-print", "bone"],
        ..mood([
            "dog dogs puppy puppies doggo golden_retriever* corgi* husky huskies 🐶 🐕",
            "كلب* كلاب جرو",
            "hund hunde hündchen* welpe*",
            "perro* perrit* cachorrito*",
            "pies psy piesek pieski* szczeniak* szczenię* psa psem",
            "cachorro* cão cães cachorrinh*",
            "собак* пёс псы щенок щенки щенят*",
            "köpek*",
            "狗 小狗 狗狗 犬",
            "כלב כלבים כלבה כלבלב* גור גורים האסקי קורגי לברדור",
        ])
    },
    Mood {
        kin: &[Kin::Paper, Kin::Sakura, Kin::Botanical, Kin::Fog],
        signs: &["bird", "feather", "birdhouse"],
        ..mood([
            "bird birds owl owls sparrow* crow crows raven* feather* swan* peacock* eagle* hawk* falcon* pigeon* dove \
             doves duck ducks duckling* goose geese hummingbird* 🐦 🦉 🦢 🦚",
            "طائر* طيور عصفور* عصافير بومة* نسر صقر حمامة بطة",
            "vögel* eule* rabe raben feder federn schwan* pfau* adler falke falken taube tauben ente enten",
            "pájaro* ave aves búho* lechuza* pluma plumas cisne* águila* halcón paloma* pato patos",
            "ptak ptaki ptasi* sowa sowy pióra łabęd* paw orzeł orły sokół gołąb gołębie kaczka kaczki",
            "pássaro* ave aves coruja* pena penas cisne* pavão águia* falcão pombo pombos pato patos",
            "птиц* птич* сова совы перья лебед* павлин* орёл орлы сокол голубь голуби утка утки",
            "kuş kuşlar* baykuş* tüy tüyler kuğu* kartal* şahin* güvercin* ördek*",
            "鸟 小鸟 猫头鹰 羽毛 天鹅 鳥 老鹰 鸽子 鸭子 老鷹",
            "ציפור ציפורים ציפורי ינשוף ינשופים עורב עורבים נוצה נוצות ברבור* טווס* נשר נשרים יונה יונים ברווז* \
             אווז* דוכיפת",
        ])
    },
    Mood {
        kin: &[Kin::Deep, Kin::Porcelain, Kin::Riviera],
        scene: Some(Scene::Reef),
        signs: &["fish", "fish-symbol", "shell"],
        ..mood([
            "fish goldfish koi 🐟 🎏",
            "سمكة* سمك أسماك",
            "fisch fische* goldfisch*",
            "pez peces pececit*",
            "ryba ryby rybki rybka",
            "peixe*",
            "рыба рыбы рыбк* рыбн*",
            "balık*",
            "鱼 金鱼 锦鲤 魚",
            "דג דגים דגיג* דג_זהב דגי_זהב",
        ])
    },
    Mood {
        kin: &[Kin::Autumn, Kin::Fog],
        tints: Some(tints(
            tint(38, 32),
            tint(70, 24),
            tint(48, 165),
            tint(155, 80),
            tint(54, 145),
        )),
        scene: Some(Scene::Forest),
        signs: &["paw-print", "leaf", "squirrel"],
        ..mood([
            "fox foxes 🦊",
            "ثعلب*",
            "fuchs* füchse*",
            "zorro*",
            "lis lisy lisek lisiczk*",
            "raposa*",
            "лиса лисы лисица лисич*",
            "tilki*",
            "狐狸",
            "שועל*",
        ])
    },
    Mood {
        kin: &[Kin::Autumn, Kin::Fog, Kin::Vinyl],
        tints: Some(tints(
            tint(48, 32),
            tint(72, 26),
            tint(58, 110),
            tint(150, 85),
            tint(60, 95),
        )),
        scene: Some(Scene::Peaks),
        signs: &["paw-print", "tree-pine", "mountain"],
        ..mood([
            "bear bears 🐻",
            "دب دببة",
            "bären* braunbär*",
            "oso osos",
            "niedźwied* miś misie",
            "urso*",
            "медвед* мишка",
            "ayı ayılar",
            "熊",
            "דוב דב דובים דובה גריזלי",
        ])
    },
    Mood {
        dark: 3,
        kin: &[Kin::Fog, Kin::Aurora, Kin::Space],
        tints: Some(tints(
            tint(252, 24),
            tint(240, 12),
            tint(236, 80),
            tint(72, 115),
            tint(244, 45),
        )),
        scene: Some(Scene::Forest),
        signs: &["paw-print", "moon", "trees"],
        ..mood([
            "wolf wolves coyote* 🐺",
            "ذئب ذئاب",
            "wolf wölfe* wolfs",
            "lobo lobos",
            "wilk wilki wilcz*",
            "lobo lobos",
            "волк волки волч*",
            "kurt kurtlar",
            "狼",
            "זאב זאבים זאבה קויוט*",
        ])
    },
    Mood {
        weight: 12,
        dark: -2,
        kin: &[Kin::Mono, Kin::Desk, Kin::Botanical],
        tints: Some(tints(tint(150, 8), tint(120, 10), tint(150, 95), tint(8, 110), tint(130, 60)).vivid(80)),
        pattern: Some(Pattern::Leaves),
        signs: &["panda", "leaf", "paw-print"],
        ..mood([
            "panda* 🐼",
            "باندا",
            "panda*",
            "panda pandas",
            "panda pandy",
            "panda pandas",
            "панда панды",
            "panda*",
            "熊猫 大熊猫 熊貓",
            "פנדה פנדות דוב_פנדה דובי_פנדה",
        ])
    },
    Mood {
        dark: -1,
        kin: &[Kin::Botanical, Kin::Candy, Kin::Sakura],
        tints: Some(
            tints(
                tint(272, 40),
                tint(60, 22),
                tint(48, 165),
                tint(265, 130),
                tint(230, 100),
            )
            .vivid(115),
        ),
        scene: Some(Scene::Meadow),
        signs: &["flower-2", "flower", "sparkles"],
        ..mood([
            "butterfly butterflies 🦋",
            "فراشة* فراشات",
            "schmetterling* falter",
            "mariposa*",
            "motyl motyle motyli*",
            "borboleta*",
            "бабочк* мотыл*",
            "kelebek*",
            "蝴蝶",
            "פרפר*",
        ])
    },
    Mood {
        kin: &[Kin::Candy, Kin::Vinyl, Kin::Autumn],
        tints: Some(tints(tint(72, 28), tint(88, 36), tint(82, 160), tint(52, 145), tint(85, 150)).noon(tint(62, 145))),
        pattern: Some(Pattern::Honeycomb),
        signs: &["hexagon", "flower", "sprout"],
        ..mood([
            "honey bee bees honeycomb* beehive* honeybee* 🐝 🍯",
            "عسل* نحلة* نحل",
            "honig* biene bienen* wabe waben",
            "miel abeja* panal colmena*",
            "miód miodu miodow* pszczoł*",
            "mel abelha* colmeia* favo",
            "мёд меда медов* пчела пчёлы пчелин* соты",
            "bal ballı arı arılar petek",
            "蜂蜜 蜜蜂 蜂巢",
            "דבש דבורה דבורים כוורת כוורות חלת_דבש",
        ])
    },
];
