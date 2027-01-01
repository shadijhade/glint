//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("Файл повреждён, или не хватает его части"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Часть файла слишком велика, чтобы прочесть её здесь"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[
            (One, "{n} строка за {time} с"),
            (Few, "{n} строки за {time} с"),
            (Many, "{n} строк за {time} с"),
            (Other, "{n} строк за {time} с"),
        ]),
    ),
    (
        "More than {n} rows",
        Counted(&[
            (One, "Больше {n} строки"),
            (Few, "Больше {n} строк"),
            (Many, "Больше {n} строк"),
            (Other, "Больше {n} строк"),
        ]),
    ),
    (
        "Line {line}, character {place}:",
        Said("Строка {line}, символ {place}:"),
    ),
    (
        "{n} rows read",
        Counted(&[
            (One, "Прочитана {n} строка"),
            (Few, "Прочитано {n} строки"),
            (Many, "Прочитано {n} строк"),
            (Other, "Прочитано {n} строк"),
        ]),
    ),
    ("Question in SQL", Said("Запрос SQL")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter выполняет его")),
    ("Save as", Said("Сохранить как")),
    ("Save", Said("Сохранить")),
    ("“{name}” is saved", Said("Сохранено: «{name}»")),
    ("Ask", Said("Выполнить")),
    ("{name} answer", Said("{name} ответ")),
    ("Earlier questions", Said("Прежние запросы")),
    ("Tables", Said("Таблицы")),
    ("And {n} more.", Said("И ещё {n}.")),
    ("Table", Said("Таблица")),
    (
        "{name} ({n} rows)",
        Counted(&[
            (One, "{name} ({n} строка)"),
            (Few, "{name} ({n} строки)"),
            (Many, "{name} ({n} строк)"),
            (Other, "{name} ({n} строк)"),
        ]),
    ),
    ("{name} (view)", Said("{name} (представление)")),
    ("Counting the rows of “{name}”", Said("Подсчёт строк в «{name}»")),
    ("Reading the rows", Said("Чтение строк")),
    ("Count all rows", Said("Подсчитать все строки")),
    ("There are no rows in it.", Said("В ней нет строк.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "Подсчитаны все строки: {n}."),
            (Few, "Подсчитаны все строки: {n}."),
            (Many, "Подсчитаны все строки: {n}."),
            (Other, "Подсчитаны все строки: {n}."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "Подсчитано строк с начала: {n}."),
            (Few, "Подсчитано строк с начала: {n}."),
            (Many, "Подсчитано строк с начала: {n}."),
            (Other, "Подсчитано строк с начала: {n}."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("Это первые {n} столбцов из {all}"),
    ),
    (
        "{n} files are made",
        Counted(&[
            (One, "Создан {n} файл"),
            (Few, "Создано {n} файла"),
            (Many, "Создано {n} файлов"),
            (Other, "Создано {n} файлов"),
        ]),
    ),
    ("Convert to", Said("Преобразовать в")),
    ("Convert", Said("Преобразовать")),
    ("File", Said("Файл")),
    ("Rows", Said("Строки")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("Таблицы файла попадают в новую папку рядом с ним, каждая отдельным файлом."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "{n} новый файл будет рядом со старым."),
            (Few, "{n} новых файла будут рядом со старыми."),
            (Many, "{n} новых файлов будут рядом со старыми."),
            (Other, "{n} новых файлов будут рядом со старыми."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[
            (One, "{name}: {n} строка"),
            (Few, "{name}: {n} строки"),
            (Many, "{name}: {n} строк"),
            (Other, "{name}: {n} строк"),
        ]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "Создано файлов: {made} из {n}"),
            (Few, "Создано файлов: {made} из {n}"),
            (Many, "Создано файлов: {made} из {n}"),
            (Other, "Создано файлов: {made} из {n}"),
        ]),
    ),
    ("What is wrong", Said("Что не так")),
    ("What to know", Said("Примечания")),
    ("CSV for Excel", Said("CSV для Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, с табуляцией")),
    ("{agent} looks at the tables", Said("{agent} просматривает таблицы")),
    ("In your own words", Said("Своими словами")),
    ("What do you want to know?", Said("Что вы хотите узнать?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Ваш агент видит таблицы и их строки и использует вашу собственную учётную запись"),
    ),
    ("Ask {agent}", Said("Спросить {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("Дважды щёлкните строку, чтобы увидеть её целиком."),
    ),
    ("Without a value: {names}", Said("Без значения: {names}")),
    ("Columns", Said("Столбцы")),
    ("Name", Said("Имя")),
    ("Type", Said("Тип")),
    ("About the file", Said("О файле")),
    ("Kind", Said("Вид")),
    ("Column", Said("Столбец")),
    ("Empty", Said("Пустые")),
    ("Different", Said("Разные")),
    ("Least", Said("Наименьшее")),
    ("Greatest", Said("Наибольшее")),
    ("Mean", Said("Среднее")),
    ("over {n}", Said("больше {n}")),
    (
        "It has too many different values to count each of them",
        Said("В нём слишком много разных значений, чтобы считать каждое"),
    ),
    (
        "No value is in it more than once",
        Said("Ни одно значение не встречается в нём больше одного раза"),
    ),
    ("Most frequent values of", Said("Самые частые значения столбца")),
    ("{agent} tries {question}", Said("{agent} пробует {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("Это файл Feather первой версии, который здесь прочесть нельзя"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("Числа в нём записаны для процессоров другого типа, и прочесть их здесь нельзя"),
    ),
    ("Arrow stream", Said("Поток Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("Тип одного из столбцов здесь неизвестен"),
    ),
    ("There is nothing in this file", Said("В этом файле ничего нет")),
    ("There are no tables in it", Said("В нём нет таблиц")),
    ("This is no {kind} file", Said("Это не файл {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Эта база данных SQLite зашифрована, или это что-то другое"),
    ),
    ("This is no SQLite database", Said("Это не база данных SQLite")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Он зашифрован, поэтому без ключа в нём ничего не прочесть"),
    ),
    ("Groups of rows", Said("Группы строк")),
    ("Written by", Said("Чем записан")),
    (
        "Its values are written in a way that can't be read here",
        Said("Значения записаны способом, который здесь прочесть нельзя"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("«{name}» не показана. SQLite нужно для неё расширение {extension}"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("Не удаётся прочесть «{name}». {reason}"),
    ),
    ("Separator", Said("Разделитель")),
    ("Encoding", Said("Кодировка")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Пропущена {n} строка над таблицей"),
            (Few, "Пропущено {n} строки над таблицей"),
            (Many, "Пропущено {n} строк над таблицей"),
            (Other, "Пропущено {n} строк над таблицей"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("В первой строке нет имён, поэтому столбцы названы по номерам"),
    ),
    ("Tab", Said("Табуляция")),
    ("Semicolon", Said("Точка с запятой")),
    ("Vertical bar", Said("Вертикальная черта")),
    ("Comma", Said("Запятая")),
    (
        "This is no text, so there is no table in it",
        Said("Это не текст, поэтому таблицы в нём нет"),
    ),
    ("It isn't JSON", Said("Это не JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (
                One,
                "{n} строка пропущена, так как это не JSON. Первая из них — строка {line}",
            ),
            (
                Few,
                "{n} строки пропущены, так как это не JSON. Первая из них — строка {line}",
            ),
            (
                Many,
                "{n} строк пропущено, так как это не JSON. Первая из них — строка {line}",
            ),
            (
                Other,
                "{n} строк пропущено, так как это не JSON. Первая из них — строка {line}",
            ),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Здесь не показаны столбцы, которых нет ни в одной строке в начале файла"),
    ),
    ("Line {line} isn't JSON", Said("Строка {line} — не JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("«{name}» есть в нескольких файлах. Укажите, в каком именно, например {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("Нет таблицы «{name}». Есть: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("Таблицы «{name}» нет: в файле вообще нет таблиц"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("Здесь нет файла «{file}». Есть: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("Не удаётся прочесть представление «{name}». {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("Нет функции «{name}». Может быть, «{like}»?"),
    ),
    ("There is no function “{name}”", Said("Нет функции «{name}»")),
    (
        "{name} takes {n} values",
        Counted(&[
            (One, "{name} принимает {n} значение"),
            (Few, "{name} принимает {n} значения"),
            (Many, "{name} принимает {n} значений"),
            (Other, "{name} принимает {n} значений"),
        ]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} принимает не менее {n} значения"),
            (Few, "{name} принимает не менее {n} значений"),
            (Many, "{name} принимает не менее {n} значений"),
            (Other, "{name} принимает не менее {n} значений"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} принимает от {least} до {most} значений"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} здесь стоять не может. Она известна только в SELECT, HAVING и ORDER BY"),
    ),
    ("Only {name} takes a *", Said("Только {name} принимает *")),
    (
        "More than {n} parts stand in a row here",
        Said("Здесь подряд стоит больше {n} частей"),
    ),
    ("“{sign}” is missing at the end", Said("В конце не хватает «{sign}»")),
    (
        "“{sign}” is missing before “{found}”",
        Said("Перед «{found}» не хватает «{sign}»"),
    ),
    ("A name is missing at the end", Said("В конце не хватает имени")),
    (
        "A name is missing before “{found}”",
        Said("Перед «{found}» не хватает имени"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Здесь вложено друг в друга больше {n} частей"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("В конце не хватает IN, LIKE или BETWEEN"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("Перед «{found}» не хватает IN, LIKE или BETWEEN"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} здесь нет. Есть LIKE и GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("После COLLATE бывают BINARY, NOCASE и RTRIM, но не «{name}»"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Несколько значений в скобках могут стоять только после IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("Функций с OVER нет. Есть GROUP BY и запросы в FROM"),
    ),
    ("A value is missing at the end", Said("В конце не хватает значения")),
    (
        "A value is missing before “{found}”",
        Said("Перед «{found}» не хватает значения"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Здесь {n} значение, а в первых скобках {first}"),
            (Few, "Здесь {n} значения, а в первых скобках {first}"),
            (Many, "Здесь {n} значений, а в первых скобках {first}"),
            (Other, "Здесь {n} значений, а в первых скобках {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON может использовать только те таблицы, которые он соединяет"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("Для USING нужен столбец «{name}» с обеих сторон"),
    ),
    ("“{text}” is no JSON", Said("«{text}» — не JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("«{path}» — не путь в JSON. Путь выглядит так: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("«{name}» есть в нескольких таблицах. Укажите, в какой именно, например {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("Столбца «{name}» нет, так как FROM не называет ни одной таблицы"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM называет не «{table}», а {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("Нет столбца «{name}». Текст пишется в одинарных кавычках: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("Нет столбца «{name}». Есть: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT и OFFSET принимают целые числа"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* означает столбцы таблицы, а FROM не называет ни одной"),
    ),
    ("FROM names no “{table}”", Said("FROM не называет «{table}»")),
    (
        "{number} means the column with this number, and there are {n}",
        Said("{number} означает столбец с этим номером, а столбцов всего {n}"),
    ),
    ("ESCAPE takes one character", Said("ESCAPE принимает один символ")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} изменит файл, а здесь файлы только читаются"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Запрос начинается с SELECT, например SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Только один запрос за раз: здесь начинается следующий"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("Порядок такой: SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("«{found}» здесь стоять не может")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("Перед «{found}» не хватает запятой или FROM"),
    ),
    (
        "The name of a table is missing at the end",
        Said("В конце не хватает имени таблицы"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("Перед «{found}» не хватает имени таблицы"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("«{name}» называет не столько столбцов, сколько есть в его SELECT: там их {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "В этом SELECT {n} столбец, а в первом {first}"),
            (Few, "В этом SELECT {n} столбца, а в первом {first}"),
            (Many, "В этом SELECT {n} столбцов, а в первом {first}"),
            (Other, "В этом SELECT {n} столбцов, а в первом {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("После UNION в ORDER BY может быть только столбец ответа. Есть: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("У запроса, который читает сам себя, нет ORDER BY. Поставьте его в конец всего запроса"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Counted(&[
            (One, "Этот SELECT означает одно значение, а в нём {n} столбец"),
            (Few, "Этот SELECT означает одно значение, а в нём {n} столбца"),
            (Many, "Этот SELECT означает одно значение, а в нём {n} столбцов"),
            (Other, "Этот SELECT означает одно значение, а в нём {n} столбцов"),
        ]),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("«{text}» — не число и не имя"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Текст пишется в прямых кавычках, например 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("«{text}» означает значение, которое задаётся позже. Напишите само значение"),
    ),
    ("“{text}” means nothing here", Said("«{text}» здесь ничего не значит")),
    (
        "What begins with {quote} here has no end",
        Said("То, что начинается здесь с {quote}, не имеет конца"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Значения сжаты методом {name}, который здесь прочесть нельзя"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("Не хватает памяти, чтобы взять столько сразу. Запросите на SQL меньше строк или столбцов"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said(
            "Пока этот файл открыт в какой-то программе, последние изменения могут быть в «{name}», а здесь их не будет",
        ),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("«{word}» — слово языка SQL. Такое имя пишется в \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said(
            "«{name}» читает сам себя. Нужны SELECT, с которого он начинается, UNION ALL и ещё один, который его продолжает",
        ),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY и FILTER бывают только в функциях вроде {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("Для HAVING нужен GROUP BY или функция вроде {example}"),
    ),
];
