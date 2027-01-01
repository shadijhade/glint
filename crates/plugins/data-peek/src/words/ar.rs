//! Arabic.

use glint_plugin::words::Form::{Few, Many, One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("الملف تالف أو ينقصه جزء"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("جزء من الملف أكبر من أن يُقرأ هنا"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[
            (One, "صف واحد خلال {time} ث"),
            (Two, "صفان خلال {time} ث"),
            (Few, "{n} صفوف خلال {time} ث"),
            (Many, "{n} صفًا خلال {time} ث"),
            (Other, "{n} صف خلال {time} ث"),
        ]),
    ),
    (
        "More than {n} rows",
        Counted(&[
            (One, "أكثر من صف واحد"),
            (Two, "أكثر من صفين"),
            (Few, "أكثر من {n} صفوف"),
            (Many, "أكثر من {n} صفًا"),
            (Other, "أكثر من {n} صف"),
        ]),
    ),
    ("Line {line}, character {place}:", Said("السطر {line}، الحرف {place}:")),
    (
        "{n} rows read",
        Counted(&[
            (One, "قُرئ صف واحد"),
            (Two, "قُرئ صفان"),
            (Few, "قُرئت {n} صفوف"),
            (Many, "قُرئ {n} صفًا"),
            (Other, "قُرئ {n} صف"),
        ]),
    ),
    ("Question in SQL", Said("استعلام SQL")),
    ("Ctrl+Enter asks it", Said("يُنفَّذ بالضغط على Ctrl+Enter")),
    ("Save as", Said("الحفظ بتنسيق")),
    ("Save", Said("حفظ")),
    ("“{name}” is saved", Said("حُفظ «{name}»")),
    ("Ask", Said("استعلام")),
    ("{name} answer", Said("إجابة {name}")),
    ("Earlier questions", Said("استعلامات سابقة")),
    ("Tables", Said("الجداول")),
    ("And {n} more.", Said("و{n} أخرى.")),
    ("Table", Said("الجدول")),
    (
        "{name} ({n} rows)",
        Counted(&[
            (One, "{name} (صف واحد)"),
            (Two, "{name} (صفان)"),
            (Few, "{name} ({n} صفوف)"),
            (Many, "{name} ({n} صفًا)"),
            (Other, "{name} ({n} صف)"),
        ]),
    ),
    ("{name} (view)", Said("{name} (عرض)")),
    ("Counting the rows of “{name}”", Said("جارٍ عدّ صفوف «{name}»")),
    ("Reading the rows", Said("جارٍ قراءة الصفوف")),
    ("Count all rows", Said("عدّ كل الصفوف")),
    ("There are no rows in it.", Said("لا توجد فيه صفوف.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "حُسب الصف الوحيد."),
            (Two, "حُسب الصفان كلاهما."),
            (Few, "حُسبت كل الصفوف، وعددها {n}."),
            (Many, "حُسبت كل الصفوف، وعددها {n}."),
            (Other, "حُسبت كل الصفوف، وعددها {n}."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "حُسب الصف الأول."),
            (Two, "حُسب أول صفين."),
            (Few, "حُسبت أول {n} صفوف."),
            (Many, "حُسب أول {n} صفًا."),
            (Other, "حُسب أول {n} صف."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("هذه أول {n} عمود من أصل {all}"),
    ),
    (
        "{n} files are made",
        Counted(&[
            (One, "أُنشئ الملف"),
            (Two, "أُنشئ ملفان"),
            (Few, "أُنشئت {n} ملفات"),
            (Many, "أُنشئ {n} ملفًا"),
            (Other, "أُنشئ {n} ملف"),
        ]),
    ),
    ("Convert to", Said("التحويل إلى")),
    ("Convert", Said("تحويل")),
    ("File", Said("الملف")),
    ("Rows", Said("الصفوف")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("تذهب جداول الملف إلى مجلد جديد بجانبه، كل جدول في ملف مستقل."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "يوضع الملف الجديد بجانب القديم."),
            (Two, "يوضع الملفان الجديدان بجانب القديمين."),
            (Few, "توضع الملفات الجديدة بجانب القديمة، وعددها {n}."),
            (Many, "توضع الملفات الجديدة بجانب القديمة، وعددها {n}."),
            (Other, "توضع الملفات الجديدة بجانب القديمة، وعددها {n}."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[
            (One, "{name}: صف واحد"),
            (Two, "{name}: صفان"),
            (Few, "{name}: {n} صفوف"),
            (Many, "{name}: {n} صفًا"),
            (Other, "{name}: {n} صف"),
        ]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "لم يُنشأ الملف"),
            (Two, "أُنشئ {made} من ملفين"),
            (Few, "أُنشئ {made} من {n} ملفات"),
            (Many, "أُنشئ {made} من {n} ملفًا"),
            (Other, "أُنشئ {made} من {n} ملف"),
        ]),
    ),
    ("What is wrong", Said("المشكلة")),
    ("What to know", Said("ملاحظات")),
    ("CSV for Excel", Said("CSV لبرنامج Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV، بعلامات جدولة")),
    ("{agent} looks at the tables", Said("يطّلع {agent} على الجداول")),
    ("In your own words", Said("بكلماتك أنت")),
    ("What do you want to know?", Said("ما الذي تريد معرفته؟")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("يرى وكيلك الجداول وصفوفها، ويستخدم حسابك الخاص"),
    ),
    ("Ask {agent}", Said("سؤال {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("انقر صفًا نقرًا مزدوجًا لرؤيته كاملًا."),
    ),
    ("Without a value: {names}", Said("بلا قيمة: {names}")),
    ("Columns", Said("الأعمدة")),
    ("Name", Said("الاسم")),
    ("Type", Said("النوع")),
    ("About the file", Said("عن الملف")),
    ("Kind", Said("النوع")),
    ("Column", Said("العمود")),
    ("Empty", Said("فارغة")),
    ("Different", Said("مختلفة")),
    ("Least", Said("الأصغر")),
    ("Greatest", Said("الأكبر")),
    ("Mean", Said("المتوسط")),
    ("over {n}", Said("أكثر من {n}")),
    (
        "It has too many different values to count each of them",
        Said("فيه قيم مختلفة أكثر من أن تُعدّ كل واحدة منها"),
    ),
    ("No value is in it more than once", Said("لا توجد فيه قيمة مكررة")),
    ("Most frequent values of", Said("القيم الأكثر تكرارًا في")),
    ("{agent} tries {question}", Said("يجرّب {agent} ما يلي: {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("إنه ملف Feather من الإصدار الأول، ولا يمكن قراءته هنا"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("أرقامه مكتوبة لنوع آخر من المعالجات، ولا يمكن قراءتها هنا"),
    ),
    ("Arrow stream", Said("دفق Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("أحد أعمدته من نوع غير معروف هنا"),
    ),
    ("There is nothing in this file", Said("لا يوجد شيء في هذا الملف")),
    ("There are no tables in it", Said("لا توجد فيه جداول")),
    ("This is no {kind} file", Said("هذا ليس ملف {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("قاعدة بيانات SQLite هذه مشفّرة، أو أنها شيء آخر"),
    ),
    ("This is no SQLite database", Said("هذه ليست قاعدة بيانات SQLite")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("إنه مشفّر، لذا لا يمكن قراءة شيء فيه بلا مفتاحه"),
    ),
    ("Groups of rows", Said("مجموعات الصفوف")),
    ("Written by", Said("كتبه")),
    (
        "Its values are written in a way that can't be read here",
        Said("قيمه مكتوبة بطريقة لا يمكن قراءتها هنا"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("لا يظهر «{name}». يحتاج SQLite إلى الإضافة {extension} لأجله"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("لا يمكن قراءة «{name}». {reason}"),
    ),
    ("Separator", Said("الفاصل")),
    ("Encoding", Said("الترميز")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "استُبعد سطر واحد فوق الجدول"),
            (Two, "استُبعد سطران فوق الجدول"),
            (Few, "استُبعدت {n} أسطر فوق الجدول"),
            (Many, "استُبعد {n} سطرًا فوق الجدول"),
            (Other, "استُبعد {n} سطر فوق الجدول"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("لا توجد أسماء في السطر الأول، لذا تُسمّى الأعمدة بأرقامها"),
    ),
    ("Tab", Said("علامة جدولة")),
    ("Semicolon", Said("فاصلة منقوطة")),
    ("Vertical bar", Said("شرطة عمودية")),
    ("Comma", Said("فاصلة")),
    (
        "This is no text, so there is no table in it",
        Said("هذا ليس نصًا، لذا لا يوجد فيه جدول"),
    ),
    ("It isn't JSON", Said("إنه ليس JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "السطر {line} ليس JSON، لذا استُبعد"),
            (Two, "سطران ليسا JSON، لذا استُبعدا. أولهما السطر {line}"),
            (Few, "{n} أسطر ليست JSON، لذا استُبعدت. أولها السطر {line}"),
            (Many, "{n} سطرًا ليست JSON، لذا استُبعدت. أولها السطر {line}"),
            (Other, "{n} سطر ليست JSON، لذا استُبعدت. أولها السطر {line}"),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("لا تظهر هنا الأعمدة التي لا ترد في أي صف من بداية الملف"),
    ),
    ("Line {line} isn't JSON", Said("السطر {line} ليس JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("يوجد «{name}» في أكثر من ملف. حدّد المقصود، كما في {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("لا يوجد جدول «{name}». الموجود: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("لا يوجد جدول «{name}»، فالملف لا يحتوي على جداول"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("لا يوجد ملف «{file}» هنا. الموجود: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("لا يمكن قراءة العرض «{name}». {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("لا توجد دالة «{name}». هل تقصد «{like}»؟"),
    ),
    ("There is no function “{name}”", Said("لا توجد دالة «{name}»")),
    (
        "{name} takes {n} values",
        Counted(&[
            (One, "تأخذ {name} قيمة واحدة"),
            (Two, "تأخذ {name} قيمتين"),
            (Few, "تأخذ {name} {n} قيم"),
            (Many, "تأخذ {name} {n} قيمةً"),
            (Other, "تأخذ {name} {n} قيمة"),
        ]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "تأخذ {name} قيمة واحدة أو أكثر"),
            (Two, "تأخذ {name} قيمتين أو أكثر"),
            (Few, "تأخذ {name} {n} قيم أو أكثر"),
            (Many, "تأخذ {name} {n} قيمةً أو أكثر"),
            (Other, "تأخذ {name} {n} قيمة أو أكثر"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("تأخذ {name} من {least} إلى {most} قيم"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("لا يمكن أن تأتي {name} هنا. فهي معروفة فقط في SELECT و HAVING و ORDER BY"),
    ),
    ("Only {name} takes a *", Said("لا تأخذ * إلا {name}")),
    (
        "More than {n} parts stand in a row here",
        Said("يوجد هنا أكثر من {n} جزء على التوالي"),
    ),
    ("“{sign}” is missing at the end", Said("ينقص «{sign}» في النهاية")),
    (
        "“{sign}” is missing before “{found}”",
        Said("ينقص «{sign}» قبل «{found}»"),
    ),
    ("A name is missing at the end", Said("ينقص اسم في النهاية")),
    ("A name is missing before “{found}”", Said("ينقص اسم قبل «{found}»")),
    (
        "More than {n} parts stand in one another here",
        Said("يتداخل هنا أكثر من {n} جزء"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("ينقص IN أو LIKE أو BETWEEN في النهاية"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("ينقص IN أو LIKE أو BETWEEN قبل «{found}»"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} غير متاح. المتاح LIKE و GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("بعد COLLATE يأتي BINARY أو NOCASE أو RTRIM، وليس «{name}»"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("لا يمكن أن تأتي عدة قيم بين قوسين إلا بعد IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("الدوال مع OVER غير متاحة. المتاح GROUP BY والاستعلامات داخل FROM"),
    ),
    ("A value is missing at the end", Said("تنقص قيمة في النهاية")),
    ("A value is missing before “{found}”", Said("تنقص قيمة قبل «{found}»")),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "توجد هنا قيمة واحدة، وفي أول قوسين {first}"),
            (Two, "توجد هنا قيمتان، وفي أول قوسين {first}"),
            (Few, "توجد هنا {n} قيم، وفي أول قوسين {first}"),
            (Many, "توجد هنا {n} قيمةً، وفي أول قوسين {first}"),
            (Other, "توجد هنا {n} قيمة، وفي أول قوسين {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("لا يستخدم ON إلا الجداول التي يربطها"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("يتطلب USING عمودًا باسم «{name}» في كلا الطرفين"),
    ),
    ("“{text}” is no JSON", Said("«{text}» ليس JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("«{path}» ليس مسارًا في JSON. مثال على مسار: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("يوجد «{name}» في أكثر من جدول. حدّد المقصود، كما في {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("لا يوجد عمود «{name}»، لأن FROM لا يذكر أي جدول"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("لا يذكر FROM جدولًا باسم «{table}»، بل {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("لا يوجد عمود «{name}». يُكتب النص بين علامتي اقتباس مفردتين: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("لا يوجد عمود «{name}». الموجود: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("يأخذ LIMIT و OFFSET أعدادًا صحيحة"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("ترمز * إلى أعمدة جدول، ولا يذكر FROM أي جدول"),
    ),
    ("FROM names no “{table}”", Said("لا يذكر FROM جدولًا باسم «{table}»")),
    (
        "{number} means the column with this number, and there are {n}",
        Said("يعني {number} العمود الذي يحمل هذا الرقم، وعدد الأعمدة {n}"),
    ),
    ("ESCAPE takes one character", Said("يأخذ ESCAPE حرفًا واحدًا")),
    (
        "{word} would change the file, and files are only read here",
        Said("يغيّر {word} الملف، والملفات هنا تُقرأ فقط"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("يبدأ الاستعلام بكلمة SELECT، كما في SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("استعلام واحد في كل مرة: يبدأ هنا استعلام آخر"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("الترتيب هو SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("لا يمكن أن يأتي «{found}» هنا")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("تنقص فاصلة أو FROM قبل «{found}»"),
    ),
    (
        "The name of a table is missing at the end",
        Said("ينقص اسم جدول في النهاية"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("ينقص اسم جدول قبل «{found}»"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("عدد الأعمدة التي يذكرها «{name}» يختلف عن عددها في SELECT الخاص به، وهو {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "في SELECT هذا عمود واحد، وفي الأول {first}"),
            (Two, "في SELECT هذا عمودان، وفي الأول {first}"),
            (Few, "في SELECT هذا {n} أعمدة، وفي الأول {first}"),
            (Many, "في SELECT هذا {n} عمودًا، وفي الأول {first}"),
            (Other, "في SELECT هذا {n} عمود، وفي الأول {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("بعد UNION لا يأخذ ORDER BY إلا عمودًا من الإجابة. الموجود: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("الاستعلام الذي يقرأ نفسه لا يأخذ ORDER BY. ضعه في نهاية الاستعلام كله"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Counted(&[
            (One, "يرمز SELECT هذا إلى قيمة واحدة، وفيه عمود واحد"),
            (Two, "يرمز SELECT هذا إلى قيمة واحدة، وفيه عمودان"),
            (Few, "يرمز SELECT هذا إلى قيمة واحدة، وفيه {n} أعمدة"),
            (Many, "يرمز SELECT هذا إلى قيمة واحدة، وفيه {n} عمودًا"),
            (Other, "يرمز SELECT هذا إلى قيمة واحدة، وفيه {n} عمود"),
        ]),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("«{text}» ليس رقمًا ولا اسمًا"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("يُكتب النص بين علامتي اقتباس مستقيمتين، كما في 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("يرمز «{text}» إلى قيمة تُعطى لاحقًا. اكتب القيمة نفسها"),
    ),
    ("“{text}” means nothing here", Said("لا معنى لوجود «{text}» هنا")),
    (
        "What begins with {quote} here has no end",
        Said("ما يبدأ هنا بالعلامة {quote} لا نهاية له"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("قيمه مضغوطة بطريقة {name}، ولا يمكن قراءتها هنا"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("لا توجد ذاكرة كافية لكل هذا دفعة واحدة. استعلم بلغة SQL عن صفوف أو أعمدة أقل"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said("ما دام هذا الملف مفتوحًا في برنامج، فقد تكون أحدث تغييراته في «{name}» وغائبة هنا"),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("«{word}» كلمة من كلمات SQL. يُكتب اسم كهذا بين \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("«{name}» يقرأ نفسه. يجب أن يتكون من SELECT يبدأ به، ثم UNION ALL، ثم SELECT يتابعه"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("لا تأتي * و DISTINCT و ORDER BY و FILTER إلا في دوال مثل {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("يحتاج HAVING إلى GROUP BY أو إلى دالة مثل {example}"),
    ),
];
