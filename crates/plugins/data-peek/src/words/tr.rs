//! Turkish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("Dosya hasarlı ya da bir bölümü eksik"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Dosyanın bir bölümü burada okunamayacak kadar büyük"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[
            (One, "{time} sn içinde {n} satır"),
            (Other, "{time} sn içinde {n} satır"),
        ]),
    ),
    (
        "More than {n} rows",
        Counted(&[(One, "{n} satırdan fazla"), (Other, "{n} satırdan fazla")]),
    ),
    (
        "Line {line}, character {place}:",
        Said("Satır {line}, karakter {place}:"),
    ),
    (
        "{n} rows read",
        Counted(&[(One, "{n} satır okundu"), (Other, "{n} satır okundu")]),
    ),
    ("Question in SQL", Said("SQL sorgusu")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter sorguyu çalıştırır")),
    ("Save as", Said("Kayıt biçimi")),
    ("Save", Said("Kaydet")),
    ("“{name}” is saved", Said("“{name}” kaydedildi")),
    ("Ask", Said("Sorgula")),
    ("{name} answer", Said("{name} yanıtı")),
    ("Earlier questions", Said("Önceki sorgular")),
    ("Tables", Said("Tablolar")),
    ("And {n} more.", Said("Ve {n} tane daha.")),
    ("Table", Said("Tablo")),
    (
        "{name} ({n} rows)",
        Counted(&[(One, "{name} ({n} satır)"), (Other, "{name} ({n} satır)")]),
    ),
    ("{name} (view)", Said("{name} (görünüm)")),
    ("Counting the rows of “{name}”", Said("“{name}” satırları sayılıyor")),
    ("Reading the rows", Said("Satırlar okunuyor")),
    ("Count all rows", Said("Tüm satırları say")),
    ("There are no rows in it.", Said("İçinde satır yok.")),
    (
        "All {n} rows are counted.",
        Counted(&[(One, "Tek satır sayıldı."), (Other, "{n} satırın tümü sayıldı.")]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[(One, "İlk satır sayıldı."), (Other, "İlk {n} satır sayıldı.")]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("Bunlar {all} sütunun ilk {n} tanesi"),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "Dosya oluşturuldu"), (Other, "{n} dosya oluşturuldu")]),
    ),
    ("Convert to", Said("Yeni biçim")),
    ("Convert", Said("Dönüştür")),
    ("File", Said("Dosya")),
    ("Rows", Said("Satırlar")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("Bir dosyanın tabloları yanındaki yeni bir klasöre, her biri ayrı bir dosya olarak konur."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "Yeni dosya eskisinin yanına konur."),
            (Other, "{n} yeni dosya eskilerin yanına konur."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[(One, "{name}: {n} satır"), (Other, "{name}: {n} satır")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "Dosya oluşturulmadı"),
            (Other, "{n} dosyadan {made} tanesi oluşturuldu"),
        ]),
    ),
    ("What is wrong", Said("Sorun ne")),
    ("What to know", Said("Notlar")),
    ("CSV for Excel", Said("Excel için CSV")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, sekmeli")),
    ("{agent} looks at the tables", Said("{agent} tablolara bakıyor")),
    ("In your own words", Said("Kendi sözlerinizle")),
    ("What do you want to know?", Said("Ne öğrenmek istiyorsunuz?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Ajanınız tabloları ve satırlarını görür, kendi hesabınızı kullanır"),
    ),
    ("Ask {agent}", Said("{agent} uygulamasına sor")),
    (
        "Double-click a row to see all of it.",
        Said("Tamamını görmek için bir satıra çift tıklayın."),
    ),
    ("Without a value: {names}", Said("Değeri olmayanlar: {names}")),
    ("Columns", Said("Sütunlar")),
    ("Name", Said("Ad")),
    ("Type", Said("Tür")),
    ("About the file", Said("Dosya hakkında")),
    ("Kind", Said("Tür")),
    ("Column", Said("Sütun")),
    ("Empty", Said("Boş")),
    ("Different", Said("Farklı")),
    ("Least", Said("En küçük")),
    ("Greatest", Said("En büyük")),
    ("Mean", Said("Ortalama")),
    ("over {n}", Said("{n} üzeri")),
    (
        "It has too many different values to count each of them",
        Said("Her birini saymak için fazla sayıda farklı değeri var"),
    ),
    (
        "No value is in it more than once",
        Said("Hiçbir değer birden fazla kez geçmiyor"),
    ),
    ("Most frequent values of", Said("En sık değerleri gösterilecek sütun")),
    ("{agent} tries {question}", Said("{agent} şunu deniyor: {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("Bu, ilk sürümden bir Feather dosyası ve burada okunamaz"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("İçindeki sayılar başka tür bir işlemci için yazılmış ve burada okunamaz"),
    ),
    ("Arrow stream", Said("Arrow akışı")),
    (
        "One of its columns has a type that isn't known here",
        Said("Sütunlarından birinin türü burada bilinmiyor"),
    ),
    ("There is nothing in this file", Said("Bu dosyada hiçbir şey yok")),
    ("There are no tables in it", Said("İçinde tablo yok")),
    ("This is no {kind} file", Said("Bu bir {kind} dosyası değil")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Bu SQLite veritabanı şifrelenmiş ya da başka bir şey"),
    ),
    ("This is no SQLite database", Said("Bu bir SQLite veritabanı değil")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Şifrelenmiş, bu yüzden anahtarı olmadan içindeki hiçbir şey okunamaz"),
    ),
    ("Groups of rows", Said("Satır grupları")),
    ("Written by", Said("Yazan")),
    (
        "Its values are written in a way that can't be read here",
        Said("Değerleri burada okunamayan bir biçimde yazılmış"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("“{name}” gösterilmiyor. SQLite bunun için {extension} uzantısına ihtiyaç duyar"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("“{name}” okunamıyor. {reason}"),
    ),
    ("Separator", Said("Ayırıcı")),
    ("Encoding", Said("Kodlama")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Tablonun üstündeki bir satır atlandı"),
            (Other, "Tablonun üstündeki {n} satır atlandı"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("İlk satırda ad yok, bu yüzden sütunlar numaralarıyla anılıyor"),
    ),
    ("Tab", Said("Sekme")),
    ("Semicolon", Said("Noktalı virgül")),
    ("Vertical bar", Said("Dikey çizgi")),
    ("Comma", Said("Virgül")),
    (
        "This is no text, so there is no table in it",
        Said("Bu bir metin değil, bu yüzden içinde tablo yok"),
    ),
    ("It isn't JSON", Said("Bu JSON değil")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "{line}. satır JSON değil ve atlandı"),
            (Other, "{n} satır JSON değil ve atlandı. İlki {line}. satır"),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Dosyanın başındaki hiçbir satırda bulunmayan sütunlar burada eksik"),
    ),
    ("Line {line} isn't JSON", Said("{line}. satır JSON değil")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("Birden fazla dosyada “{name}” var. Hangisi olduğunu {example} örneğindeki gibi belirtin"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Counted(&[
            (One, "“{name}” adlı tablo yok. Yalnızca şu var: {names}"),
            (Other, "“{name}” adlı tablo yok. Olanlar: {names}"),
        ]),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("“{name}” adlı tablo yok, çünkü dosyada hiç tablo yok"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Counted(&[
            (One, "Burada “{file}” adlı dosya yok. Yalnızca şu var: {names}"),
            (Other, "Burada “{file}” adlı dosya yok. Olanlar: {names}"),
        ]),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("“{name}” görünümü okunamıyor. {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("“{name}” adlı işlev yok. “{like}” mi demek istediniz?"),
    ),
    ("There is no function “{name}”", Said("“{name}” adlı işlev yok")),
    (
        "{name} takes {n} values",
        Counted(&[(One, "{name} {n} değer alır"), (Other, "{name} {n} değer alır")]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} en az {n} değer alır"),
            (Other, "{name} en az {n} değer alır"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} {least} ile {most} arasında değer alır"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} burada bulunamaz. Yalnızca SELECT, HAVING ve ORDER BY içinde bilinir"),
    ),
    ("Only {name} takes a *", Said("Yalnızca {name} * alır")),
    (
        "More than {n} parts stand in a row here",
        Said("Burada art arda {n} parçadan fazlası var"),
    ),
    ("“{sign}” is missing at the end", Said("Sonda “{sign}” eksik")),
    (
        "“{sign}” is missing before “{found}”",
        Said("“{found}” öncesinde “{sign}” eksik"),
    ),
    ("A name is missing at the end", Said("Sonda bir ad eksik")),
    (
        "A name is missing before “{found}”",
        Said("“{found}” öncesinde bir ad eksik"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Burada {n} parçadan fazlası iç içe"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("Sonda IN, LIKE ya da BETWEEN eksik"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("“{found}” öncesinde IN, LIKE ya da BETWEEN eksik"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} yok. LIKE ve GLOB var"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("COLLATE ardından BINARY, NOCASE ve RTRIM gelebilir, “{name}” gelemez"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Parantez içinde birden fazla değer yalnızca IN ardından gelebilir"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("OVER içeren işlevler yok. GROUP BY ve FROM içinde sorgular var"),
    ),
    ("A value is missing at the end", Said("Sonda bir değer eksik")),
    (
        "A value is missing before “{found}”",
        Said("“{found}” öncesinde bir değer eksik"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Burada {n} değer var, ilk parantezde ise {first}"),
            (Other, "Burada {n} değer var, ilk parantezde ise {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON yalnızca birleştirdiği tabloları kullanabilir"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING iki tarafta da “{name}” sütunu ister"),
    ),
    ("“{text}” is no JSON", Said("“{text}” JSON değil")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("“{path}” bir JSON yolu değil. Bir yol şöyle görünür: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("Birden fazla tabloda “{name}” var. Hangisi olduğunu {example} örneğindeki gibi belirtin"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("“{name}” sütunu yok, çünkü FROM hiçbir tablo belirtmiyor"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM “{table}” değil, {names} belirtiyor"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("“{name}” sütunu yok. Bir metin tek tırnak içinde yazılır: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Counted(&[
            (One, "“{name}” sütunu yok. Yalnızca şu var: {names}"),
            (Other, "“{name}” sütunu yok. Olanlar: {names}"),
        ]),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT ve OFFSET tam sayı alır"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* bir tablonun sütunlarını belirtir, FROM ise hiç tablo belirtmiyor"),
    ),
    ("FROM names no “{table}”", Said("FROM “{table}” belirtmiyor")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number}, bu numaralı sütun demektir, ama yalnızca {n} sütun var"),
            (
                Other,
                "{number}, bu numaralı sütun demektir, ama yalnızca {n} sütun var",
            ),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE tek bir karakter alır")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} dosyayı değiştirir, oysa dosyalar burada yalnızca okunur"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Bir sorgu SELECT ile başlar, örneğin SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Her seferinde tek sorgu: burada bir başkası başlıyor"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("Sıra şöyledir: SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("“{found}” burada bulunamaz")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("“{found}” öncesinde bir virgül ya da FROM eksik"),
    ),
    (
        "The name of a table is missing at the end",
        Said("Sonda bir tablo adı eksik"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("“{found}” öncesinde bir tablo adı eksik"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("“{name}”, kendi SELECT'indekinden farklı sayıda sütun belirtiyor. Orada {n} sütun var"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "Bu SELECT'te {n} sütun var, ilkinde ise {first}"),
            (Other, "Bu SELECT'te {n} sütun var, ilkinde ise {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Counted(&[
            (
                One,
                "UNION ardından ORDER BY, yanıtın bir sütununu alır. Yalnızca şu var: {names}",
            ),
            (
                Other,
                "UNION ardından ORDER BY, yanıtın bir sütununu alır. Olanlar: {names}",
            ),
        ]),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("Kendini okuyan bir sorguda ORDER BY olmaz. Onu tüm sorgunun sonuna koyun"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("Bu SELECT tek bir değerin yerini tutar, ama {n} sütunu var"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("“{text}” ne bir sayı ne de bir ad"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Bir metin düz tırnak içinde yazılır, örneğin 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("“{text}” sonradan verilen bir değerin yerini tutar. Değerin kendisini yazın"),
    ),
    (
        "“{text}” means nothing here",
        Said("“{text}” burada bir anlam taşımıyor"),
    ),
    (
        "What begins with {quote} here has no end",
        Said("Burada {quote} ile başlayan bölümün sonu yok"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Değerleri {name} ile sıkıştırılmış ve bu burada okunamaz"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("Bu kadarı için yeterli bellek yok. SQL ile daha az satır ya da sütun sorgulayın"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said(
            "Bir programda açık olduğu sürece bu dosyanın en yeni değişiklikleri “{name}” içinde olabilir ve burada görünmeyebilir",
        ),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("“{word}” bir SQL sözcüğü. Böyle bir ad \"…\" içinde yazılır"),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("“{name}” kendini okuyor. Başlatan bir SELECT, UNION ALL ve devam ettiren bir SELECT'ten oluşmalı"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY ve FILTER yalnızca {example} gibi işlevlerde bulunur"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING için bir GROUP BY ya da {example} gibi bir işlev gerekir"),
    ),
];
