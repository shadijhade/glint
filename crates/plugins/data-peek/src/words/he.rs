//! Hebrew.

use glint_plugin::words::Form::{One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("הקובץ פגום, או שחסר בו חלק"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("חלק מהקובץ גדול מדי לקריאה כאן"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[
            (One, "שורה אחת תוך {time} שניות"),
            (Two, "{n} שורות תוך {time} שניות"),
            (Other, "{n} שורות תוך {time} שניות"),
        ]),
    ),
    (
        "More than {n} rows",
        Counted(&[
            (One, "יותר משורה אחת"),
            (Two, "יותר מ-{n} שורות"),
            (Other, "יותר מ-{n} שורות"),
        ]),
    ),
    ("Line {line}, character {place}:", Said("שורה {line}, תו {place}:")),
    (
        "{n} rows read",
        Counted(&[
            (One, "נקראה שורה אחת"),
            (Two, "נקראו {n} שורות"),
            (Other, "נקראו {n} שורות"),
        ]),
    ),
    ("Question in SQL", Said("שאילתת SQL")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter מריץ אותה")),
    ("Save as", Said("שמור בתור")),
    ("Save", Said("שמור")),
    ("“{name}” is saved", Said("\"{name}\" נשמר")),
    ("Ask", Said("שאל")),
    ("{name} answer", Said("{name} תשובה")),
    ("Earlier questions", Said("שאילתות קודמות")),
    ("Tables", Said("טבלאות")),
    ("And {n} more.", Said("ועוד {n}.")),
    ("Table", Said("טבלה")),
    (
        "{name} ({n} rows)",
        Counted(&[
            (One, "{name} (שורה אחת)"),
            (Two, "{name} ({n} שורות)"),
            (Other, "{name} ({n} שורות)"),
        ]),
    ),
    ("{name} (view)", Said("{name} (תצוגה)")),
    ("Counting the rows of “{name}”", Said("ספירת השורות של \"{name}\"")),
    ("Reading the rows", Said("קריאת השורות")),
    ("Count all rows", Said("ספור את כל השורות")),
    ("There are no rows in it.", Said("אין בה שורות.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "השורה היחידה נספרה."),
            (Two, "שתי השורות נספרו."),
            (Other, "כל {n} השורות נספרו."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "השורה הראשונה נספרה."),
            (Two, "{n} השורות הראשונות נספרו."),
            (Other, "{n} השורות הראשונות נספרו."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("אלה {n} העמודות הראשונות מתוך {all}"),
    ),
    (
        "{n} files are made",
        Counted(&[
            (One, "הקובץ נוצר"),
            (Two, "{n} קבצים נוצרו"),
            (Other, "{n} קבצים נוצרו"),
        ]),
    ),
    ("Convert to", Said("המר לפורמט")),
    ("Convert", Said("המר")),
    ("File", Said("קובץ")),
    ("Rows", Said("שורות")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("הטבלאות של קובץ נכנסות לתיקייה חדשה לידו, כל אחת כקובץ נפרד."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "הקובץ החדש נשמר ליד הישן."),
            (Two, "{n} הקבצים החדשים נשמרים ליד הישנים."),
            (Other, "{n} הקבצים החדשים נשמרים ליד הישנים."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[
            (One, "{name}: שורה אחת"),
            (Two, "{name}: {n} שורות"),
            (Other, "{name}: {n} שורות"),
        ]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "הקובץ לא נוצר"),
            (Two, "נוצרו {made} מתוך {n} קבצים"),
            (Other, "נוצרו {made} מתוך {n} קבצים"),
        ]),
    ),
    ("What is wrong", Said("מה לא בסדר")),
    ("What to know", Said("הערות")),
    ("CSV for Excel", Said("CSV ל-Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, עם טאבים")),
    ("{agent} looks at the tables", Said("{agent} מסתכל בטבלאות")),
    ("In your own words", Said("במילים שלך")),
    ("What do you want to know?", Said("מה אתה רוצה לדעת?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("הסוכן שלך רואה את הטבלאות ואת השורות שלהן, ומשתמש בחשבון שלך"),
    ),
    ("Ask {agent}", Said("שאל את {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("לחץ לחיצה כפולה על שורה כדי לראות את כולה."),
    ),
    ("Without a value: {names}", Said("ללא ערך: {names}")),
    ("Columns", Said("עמודות")),
    ("Name", Said("שם")),
    ("Type", Said("סוג")),
    ("About the file", Said("על הקובץ")),
    ("Kind", Said("סוג")),
    ("Column", Said("עמודה")),
    ("Empty", Said("ריקים")),
    ("Different", Said("שונים")),
    ("Least", Said("הקטן ביותר")),
    ("Greatest", Said("הגדול ביותר")),
    ("Mean", Said("ממוצע")),
    ("over {n}", Said("יותר מ-{n}")),
    (
        "It has too many different values to count each of them",
        Said("יש בה יותר מדי ערכים שונים כדי לספור כל אחד"),
    ),
    (
        "No value is in it more than once",
        Said("אף ערך לא מופיע בה יותר מפעם אחת"),
    ),
    ("Most frequent values of", Said("הערכים השכיחים ביותר של")),
    ("{agent} tries {question}", Said("{agent} מנסה {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("זה קובץ Feather מהגרסה הראשונה, שאי אפשר לקרוא כאן"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("המספרים שבו נכתבו לסוג אחר של מעבד, ואי אפשר לקרוא אותם כאן"),
    ),
    ("Arrow stream", Said("זרם Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("לאחת העמודות שלו יש סוג שלא מוכר כאן"),
    ),
    ("There is nothing in this file", Said("אין כלום בקובץ הזה")),
    ("There are no tables in it", Said("אין בו טבלאות")),
    ("This is no {kind} file", Said("זה לא קובץ {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("מסד הנתונים הזה של SQLite מוצפן, או שזה משהו אחר"),
    ),
    ("This is no SQLite database", Said("זה לא מסד נתונים של SQLite")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("הוא מוצפן, ולכן אי אפשר לקרוא בו דבר בלי המפתח שלו"),
    ),
    ("Groups of rows", Said("קבוצות שורות")),
    ("Written by", Said("נכתב על ידי")),
    (
        "Its values are written in a way that can't be read here",
        Said("הערכים שלו כתובים בצורה שאי אפשר לקרוא כאן"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("\"{name}\" לא מוצגת. SQLite צריך בשבילה את ההרחבה {extension}"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("אי אפשר לקרוא את \"{name}\". {reason}"),
    ),
    ("Separator", Said("מפריד")),
    ("Encoding", Said("קידוד")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "שורה אחת מעל הטבלה הושמטה"),
            (Two, "{n} שורות מעל הטבלה הושמטו"),
            (Other, "{n} שורות מעל הטבלה הושמטו"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("בשורה הראשונה אין שמות, ולכן העמודות נקראות לפי המספרים שלהן"),
    ),
    ("Tab", Said("טאב")),
    ("Semicolon", Said("נקודה-פסיק")),
    ("Vertical bar", Said("קו אנכי")),
    ("Comma", Said("פסיק")),
    (
        "This is no text, so there is no table in it",
        Said("זה לא טקסט, ולכן אין בו טבלה"),
    ),
    ("It isn't JSON", Said("זה לא JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "שורה {line} היא לא JSON ולכן הושמטה"),
            (Two, "{n} שורות הן לא JSON ולכן הושמטו. הראשונה היא שורה {line}"),
            (Other, "{n} שורות הן לא JSON ולכן הושמטו. הראשונה היא שורה {line}"),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("עמודות שלא מופיעות באף שורה בתחילת הקובץ חסרות כאן"),
    ),
    ("Line {line} isn't JSON", Said("שורה {line} היא לא JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("ביותר מקובץ אחד יש \"{name}\". ציין לאיזה מהם הכוונה, כמו ב-{example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("אין טבלה \"{name}\". יש: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("אין טבלה \"{name}\", כי בקובץ אין טבלאות"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("אין כאן קובץ \"{file}\". יש: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("אי אפשר לקרוא את התצוגה \"{name}\". {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("אין פונקציה \"{name}\". האם הכוונה ל-\"{like}\"?"),
    ),
    ("There is no function “{name}”", Said("אין פונקציה \"{name}\"")),
    (
        "{name} takes {n} values",
        Counted(&[
            (One, "{name} מקבלת ערך אחד"),
            (Two, "{name} מקבלת {n} ערכים"),
            (Other, "{name} מקבלת {n} ערכים"),
        ]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} מקבלת ערך אחד או יותר"),
            (Two, "{name} מקבלת {n} ערכים או יותר"),
            (Other, "{name} מקבלת {n} ערכים או יותר"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} מקבלת בין {least} ל-{most} ערכים"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} לא יכולה לעמוד כאן. היא מוכרת רק ב-SELECT, ב-HAVING וב-ORDER BY"),
    ),
    ("Only {name} takes a *", Said("רק {name} מקבלת *")),
    (
        "More than {n} parts stand in a row here",
        Said("יש כאן יותר מ-{n} חלקים ברצף"),
    ),
    ("“{sign}” is missing at the end", Said("חסר \"{sign}\" בסוף")),
    (
        "“{sign}” is missing before “{found}”",
        Said("חסר \"{sign}\" לפני \"{found}\""),
    ),
    ("A name is missing at the end", Said("חסר שם בסוף")),
    ("A name is missing before “{found}”", Said("חסר שם לפני \"{found}\"")),
    (
        "More than {n} parts stand in one another here",
        Said("יש כאן יותר מ-{n} חלקים זה בתוך זה"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("חסר IN, LIKE או BETWEEN בסוף"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("חסר IN, LIKE או BETWEEN לפני \"{found}\""),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("אין {word}. יש LIKE ו-GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("אחרי COLLATE יש BINARY, NOCASE ו-RTRIM, ואין \"{name}\""),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("כמה ערכים בסוגריים יכולים לעמוד רק אחרי IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("אין פונקציות עם OVER. יש GROUP BY ושאילתות ב-FROM"),
    ),
    ("A value is missing at the end", Said("חסר ערך בסוף")),
    ("A value is missing before “{found}”", Said("חסר ערך לפני \"{found}\"")),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "יש כאן ערך אחד, ובסוגריים הראשונים {first}"),
            (Two, "יש כאן {n} ערכים, ובסוגריים הראשונים {first}"),
            (Other, "יש כאן {n} ערכים, ובסוגריים הראשונים {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON יכול להשתמש רק בטבלאות שהוא מחבר"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING דורש עמודה \"{name}\" בשני הצדדים"),
    ),
    ("“{text}” is no JSON", Said("\"{text}\" הוא לא JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("\"{path}\" הוא לא נתיב ב-JSON. כך נראה נתיב: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("ביותר מטבלה אחת יש \"{name}\". ציין לאיזו מהן הכוונה, כמו ב-{example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("אין עמודה \"{name}\", כי FROM לא מציין אף טבלה"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM לא מציין \"{table}\", אלא {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("אין עמודה \"{name}\". טקסט נכתב בין גרשים בודדים: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("אין עמודה \"{name}\". יש: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT ו-OFFSET מקבלים מספרים שלמים"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* מייצג את העמודות של טבלה, ו-FROM לא מציין אף טבלה"),
    ),
    ("FROM names no “{table}”", Said("FROM לא מציין \"{table}\"")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} פירושו העמודה עם המספר הזה, ויש רק אחת"),
            (Two, "{number} פירושו העמודה עם המספר הזה, ויש רק {n}"),
            (Other, "{number} פירושו העמודה עם המספר הזה, ויש רק {n}"),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE מקבל תו אחד")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} ישנה את הקובץ, וכאן קבצים רק נקראים"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("שאילתה מתחילה ב-SELECT, כמו ב-SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("שאילתה אחת בכל פעם: כאן מתחילה עוד אחת"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("הסדר הוא SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("\"{found}\" לא יכול לעמוד כאן")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("חסר פסיק או FROM לפני \"{found}\""),
    ),
    ("The name of a table is missing at the end", Said("חסר שם של טבלה בסוף")),
    (
        "The name of a table is missing before “{found}”",
        Said("חסר שם של טבלה לפני \"{found}\""),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("מספר העמודות ש-\"{name}\" מציין שונה ממספרן ב-SELECT שלו, שהוא {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "ב-SELECT הזה יש עמודה אחת, ובראשון {first}"),
            (Two, "ב-SELECT הזה יש {n} עמודות, ובראשון {first}"),
            (Other, "ב-SELECT הזה יש {n} עמודות, ובראשון {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("אחרי UNION, רק עמודה של התשובה יכולה לעמוד ב-ORDER BY. יש: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("לשאילתה שקוראת את עצמה אין ORDER BY. שים אותו בסוף השאילתה כולה"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("ה-SELECT הזה מייצג ערך אחד, ויש בו {n} עמודות"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("\"{text}\" הוא לא מספר ולא שם"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("טקסט נכתב בין גרשים ישרים, כמו ב-'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("\"{text}\" מייצג ערך שניתן מאוחר יותר. כתוב את הערך עצמו"),
    ),
    ("“{text}” means nothing here", Said("ל-\"{text}\" אין משמעות כאן")),
    (
        "What begins with {quote} here has no end",
        Said("מה שמתחיל כאן ב-{quote} לא נגמר"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("הערכים שלו דחוסים ב-{name}, שאי אפשר לקרוא כאן"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("אין מספיק זיכרון לכל כך הרבה בבת אחת. שאל ב-SQL על פחות שורות או עמודות"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said("כל עוד הקובץ הזה פתוח בתוכנה כלשהי, השינויים החדשים ביותר שלו יכולים להיות ב-\"{name}\" ולחסור כאן"),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("\"{word}\" היא מילה של SQL. שם כזה נכתב בין \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("\"{name}\" קורא את עצמו. הוא צריך להיות SELECT שמתחיל, UNION ALL, ואחד שממשיך"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY ו-FILTER יכולים לעמוד רק בפונקציות כמו {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING דורש GROUP BY או פונקציה כמו {example}"),
    ),
];
