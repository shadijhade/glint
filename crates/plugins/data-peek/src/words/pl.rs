//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("Plik jest uszkodzony albo brakuje jego części"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Część pliku jest zbyt duża, aby ją tu odczytać"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[
            (One, "{n} wiersz w {time} s"),
            (Few, "{n} wiersze w {time} s"),
            (Many, "{n} wierszy w {time} s"),
            (Other, "{n} wierszy w {time} s"),
        ]),
    ),
    (
        "More than {n} rows",
        Counted(&[
            (One, "Ponad {n} wiersz"),
            (Few, "Ponad {n} wiersze"),
            (Many, "Ponad {n} wierszy"),
            (Other, "Ponad {n} wierszy"),
        ]),
    ),
    ("Line {line}, character {place}:", Said("Wiersz {line}, znak {place}:")),
    (
        "{n} rows read",
        Counted(&[
            (One, "Odczytano {n} wiersz"),
            (Few, "Odczytano {n} wiersze"),
            (Many, "Odczytano {n} wierszy"),
            (Other, "Odczytano {n} wierszy"),
        ]),
    ),
    ("Question in SQL", Said("Zapytanie SQL")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter uruchamia je")),
    ("Save as", Said("Zapisz jako")),
    ("Save", Said("Zapisz")),
    ("“{name}” is saved", Said("Zapisano „{name}”")),
    ("Ask", Said("Zapytaj")),
    ("{name} answer", Said("{name} odpowiedź")),
    ("Earlier questions", Said("Wcześniejsze zapytania")),
    ("Tables", Said("Tabele")),
    ("And {n} more.", Said("I jeszcze {n}.")),
    ("Table", Said("Tabela")),
    (
        "{name} ({n} rows)",
        Counted(&[
            (One, "{name} ({n} wiersz)"),
            (Few, "{name} ({n} wiersze)"),
            (Many, "{name} ({n} wierszy)"),
            (Other, "{name} ({n} wierszy)"),
        ]),
    ),
    ("{name} (view)", Said("{name} (widok)")),
    ("Counting the rows of “{name}”", Said("Liczenie wierszy „{name}”")),
    ("Reading the rows", Said("Odczytywanie wierszy")),
    ("Count all rows", Said("Policz wszystkie wiersze")),
    ("There are no rows in it.", Said("Nie ma w niej wierszy.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "Policzono jedyny wiersz."),
            (Few, "Policzono wszystkie wiersze: {n}."),
            (Many, "Policzono wszystkie wiersze: {n}."),
            (Other, "Policzono wszystkie wiersze: {n}."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "Policzono pierwszy wiersz."),
            (Few, "Policzono pierwsze {n} wiersze."),
            (Many, "Policzono pierwsze {n} wierszy."),
            (Other, "Policzono pierwsze {n} wierszy."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("To pierwsze {n} z {all} kolumn"),
    ),
    (
        "{n} files are made",
        Counted(&[
            (One, "Plik jest gotowy"),
            (Few, "Utworzono {n} pliki"),
            (Many, "Utworzono {n} plików"),
            (Other, "Utworzono {n} plików"),
        ]),
    ),
    ("Convert to", Said("Konwertuj na")),
    ("Convert", Said("Konwertuj")),
    ("File", Said("Plik")),
    ("Rows", Said("Wiersze")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("Tabele z pliku trafiają do nowego folderu obok niego, każda jako osobny plik."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "Nowy plik trafi obok starego."),
            (Few, "{n} nowe pliki trafią obok starych."),
            (Many, "{n} nowych plików trafi obok starych."),
            (Other, "{n} nowych plików trafi obok starych."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[
            (One, "{name}: {n} wiersz"),
            (Few, "{name}: {n} wiersze"),
            (Many, "{name}: {n} wierszy"),
            (Other, "{name}: {n} wierszy"),
        ]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "Plik nie powstał"),
            (Few, "Utworzono {made} z {n} plików"),
            (Many, "Utworzono {made} z {n} plików"),
            (Other, "Utworzono {made} z {n} plików"),
        ]),
    ),
    ("What is wrong", Said("Co jest nie tak")),
    ("What to know", Said("Uwagi")),
    ("CSV for Excel", Said("CSV dla Excela")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, z tabulatorami")),
    ("{agent} looks at the tables", Said("{agent} przegląda tabele")),
    ("In your own words", Said("Własnymi słowami")),
    ("What do you want to know?", Said("Co chcesz wiedzieć?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Twój agent widzi tabele i ich wiersze i korzysta z Twojego własnego konta"),
    ),
    ("Ask {agent}", Said("Zapytaj {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("Kliknij wiersz dwukrotnie, aby zobaczyć go w całości."),
    ),
    ("Without a value: {names}", Said("Bez wartości: {names}")),
    ("Columns", Said("Kolumny")),
    ("Name", Said("Nazwa")),
    ("Type", Said("Typ")),
    ("About the file", Said("O pliku")),
    ("Kind", Said("Rodzaj")),
    ("Column", Said("Kolumna")),
    ("Empty", Said("Puste")),
    ("Different", Said("Różne")),
    ("Least", Said("Najmniejsza")),
    ("Greatest", Said("Największa")),
    ("Mean", Said("Średnia")),
    ("over {n}", Said("ponad {n}")),
    (
        "It has too many different values to count each of them",
        Said("Ma zbyt wiele różnych wartości, aby policzyć każdą z nich"),
    ),
    (
        "No value is in it more than once",
        Said("Żadna wartość nie występuje w niej więcej niż raz"),
    ),
    ("Most frequent values of", Said("Najczęstsze wartości kolumny")),
    ("{agent} tries {question}", Said("{agent} próbuje {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("To plik Feather w pierwszej wersji, którego nie można tu odczytać"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("Liczby są w nim zapisane dla innego rodzaju procesora i nie można ich tu odczytać"),
    ),
    ("Arrow stream", Said("Strumień Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("Jedna z kolumn ma typ, który nie jest tu znany"),
    ),
    ("There is nothing in this file", Said("W tym pliku nic nie ma")),
    ("There are no tables in it", Said("Nie ma w nim tabel")),
    ("This is no {kind} file", Said("To nie jest plik {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Ta baza danych SQLite jest zaszyfrowana albo to coś innego"),
    ),
    ("This is no SQLite database", Said("To nie jest baza danych SQLite")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Jest zaszyfrowany, więc bez klucza nic nie można w nim odczytać"),
    ),
    ("Groups of rows", Said("Grupy wierszy")),
    ("Written by", Said("Zapisany przez")),
    (
        "Its values are written in a way that can't be read here",
        Said("Wartości są zapisane w sposób, którego nie można tu odczytać"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("„{name}” nie jest pokazana. SQLite potrzebuje do niej rozszerzenia {extension}"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("Nie można odczytać „{name}”. {reason}"),
    ),
    ("Separator", Said("Separator")),
    ("Encoding", Said("Kodowanie")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Pominięto {n} wiersz nad tabelą"),
            (Few, "Pominięto {n} wiersze nad tabelą"),
            (Many, "Pominięto {n} wierszy nad tabelą"),
            (Other, "Pominięto {n} wierszy nad tabelą"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("W pierwszym wierszu nie ma nazw, więc kolumny są nazwane według numerów"),
    ),
    ("Tab", Said("Tabulator")),
    ("Semicolon", Said("Średnik")),
    ("Vertical bar", Said("Kreska pionowa")),
    ("Comma", Said("Przecinek")),
    (
        "This is no text, so there is no table in it",
        Said("To nie jest tekst, więc nie ma w nim tabeli"),
    ),
    ("It isn't JSON", Said("To nie jest JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "Wiersz {line} nie jest JSON-em i został pominięty"),
            (
                Few,
                "{n} wiersze nie są JSON-em i zostały pominięte. Pierwszy to wiersz {line}",
            ),
            (
                Many,
                "{n} wierszy nie jest JSON-em i zostało pominiętych. Pierwszy to wiersz {line}",
            ),
            (
                Other,
                "{n} wierszy nie jest JSON-em i zostało pominiętych. Pierwszy to wiersz {line}",
            ),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Brakuje tu kolumn, których nie ma żaden wiersz na początku pliku"),
    ),
    ("Line {line} isn't JSON", Said("Wiersz {line} nie jest JSON-em")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("„{name}” jest w więcej niż jednym pliku. Wskaż, o który chodzi, tak jak w {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Counted(&[
            (One, "Nie ma tabeli „{name}”. Jest tylko: {names}"),
            (Few, "Nie ma tabeli „{name}”. Są: {names}"),
            (Many, "Nie ma tabeli „{name}”. Są: {names}"),
            (Other, "Nie ma tabeli „{name}”. Są: {names}"),
        ]),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("Nie ma tabeli „{name}”, bo w pliku nie ma żadnych tabel"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Counted(&[
            (One, "Nie ma tu pliku „{file}”. Jest tylko: {names}"),
            (Few, "Nie ma tu pliku „{file}”. Są: {names}"),
            (Many, "Nie ma tu pliku „{file}”. Są: {names}"),
            (Other, "Nie ma tu pliku „{file}”. Są: {names}"),
        ]),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("Nie można odczytać widoku „{name}”. {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("Nie ma funkcji „{name}”. Czy chodzi o „{like}”?"),
    ),
    ("There is no function “{name}”", Said("Nie ma funkcji „{name}”")),
    (
        "{name} takes {n} values",
        Counted(&[
            (One, "{name} przyjmuje {n} wartość"),
            (Few, "{name} przyjmuje {n} wartości"),
            (Many, "{name} przyjmuje {n} wartości"),
            (Other, "{name} przyjmuje {n} wartości"),
        ]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} przyjmuje co najmniej {n} wartość"),
            (Few, "{name} przyjmuje co najmniej {n} wartości"),
            (Many, "{name} przyjmuje co najmniej {n} wartości"),
            (Other, "{name} przyjmuje co najmniej {n} wartości"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} przyjmuje od {least} do {most} wartości"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} nie może tu stać. Jest znana tylko w SELECT, HAVING i ORDER BY"),
    ),
    ("Only {name} takes a *", Said("Tylko {name} przyjmuje *")),
    (
        "More than {n} parts stand in a row here",
        Said("Stoi tu pod rząd więcej niż {n} części"),
    ),
    ("“{sign}” is missing at the end", Said("Na końcu brakuje „{sign}”")),
    (
        "“{sign}” is missing before “{found}”",
        Said("Przed „{found}” brakuje „{sign}”"),
    ),
    ("A name is missing at the end", Said("Na końcu brakuje nazwy")),
    (
        "A name is missing before “{found}”",
        Said("Przed „{found}” brakuje nazwy"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Ponad {n} części jest tu zagnieżdżonych jedna w drugiej"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("Na końcu brakuje IN, LIKE lub BETWEEN"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("Przed „{found}” brakuje IN, LIKE lub BETWEEN"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("Nie ma {word}. Są LIKE i GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("Po COLLATE mogą być BINARY, NOCASE i RTRIM, ale nie „{name}”"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Kilka wartości w nawiasie może stać tylko po IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("Nie ma funkcji z OVER. Są GROUP BY i zapytania w FROM"),
    ),
    ("A value is missing at the end", Said("Na końcu brakuje wartości")),
    (
        "A value is missing before “{found}”",
        Said("Przed „{found}” brakuje wartości"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Tu jest {n} wartość, a w pierwszym nawiasie {first}"),
            (Few, "Tu są {n} wartości, a w pierwszym nawiasie {first}"),
            (Many, "Tu jest {n} wartości, a w pierwszym nawiasie {first}"),
            (Other, "Tu jest {n} wartości, a w pierwszym nawiasie {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON może używać tylko tabel, które łączy"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING wymaga kolumny „{name}” po obu stronach"),
    ),
    ("“{text}” is no JSON", Said("„{text}” to nie JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("„{path}” to nie ścieżka w JSON-ie. Ścieżka wygląda tak: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("„{name}” jest w więcej niż jednej tabeli. Wskaż, o którą chodzi, tak jak w {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("Nie ma kolumny „{name}”, bo FROM nie wymienia żadnej tabeli"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM nie wymienia „{table}”, lecz {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("Nie ma kolumny „{name}”. Tekst zapisuje się w pojedynczych cudzysłowach: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Counted(&[
            (One, "Nie ma kolumny „{name}”. Jest tylko: {names}"),
            (Few, "Nie ma kolumny „{name}”. Są: {names}"),
            (Many, "Nie ma kolumny „{name}”. Są: {names}"),
            (Other, "Nie ma kolumny „{name}”. Są: {names}"),
        ]),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT i OFFSET przyjmują liczby całkowite"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* oznacza kolumny tabeli, a FROM nie wymienia żadnej"),
    ),
    ("FROM names no “{table}”", Said("FROM nie wymienia „{table}”")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} oznacza kolumnę o tym numerze, a jest tylko jedna"),
            (Few, "{number} oznacza kolumnę o tym numerze, a są tylko {n}"),
            (Many, "{number} oznacza kolumnę o tym numerze, a jest tylko {n}"),
            (Other, "{number} oznacza kolumnę o tym numerze, a jest tylko {n}"),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE przyjmuje jeden znak")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} zmieniłoby plik, a pliki są tu tylko odczytywane"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Zapytanie zaczyna się od SELECT, na przykład SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Jedno zapytanie naraz: tu zaczyna się następne"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("Kolejność to SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("„{found}” nie może tu stać")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("Przed „{found}” brakuje przecinka lub FROM"),
    ),
    (
        "The name of a table is missing at the end",
        Said("Na końcu brakuje nazwy tabeli"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("Przed „{found}” brakuje nazwy tabeli"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("„{name}” wymienia inną liczbę kolumn niż jego SELECT, który ma ich {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "Ten SELECT ma {n} kolumnę, a pierwszy {first}"),
            (Few, "Ten SELECT ma {n} kolumny, a pierwszy {first}"),
            (Many, "Ten SELECT ma {n} kolumn, a pierwszy {first}"),
            (Other, "Ten SELECT ma {n} kolumn, a pierwszy {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Counted(&[
            (
                One,
                "Po UNION w ORDER BY może być tylko kolumna odpowiedzi. Jest tylko: {names}",
            ),
            (
                Few,
                "Po UNION w ORDER BY może być tylko kolumna odpowiedzi. Są: {names}",
            ),
            (
                Many,
                "Po UNION w ORDER BY może być tylko kolumna odpowiedzi. Są: {names}",
            ),
            (
                Other,
                "Po UNION w ORDER BY może być tylko kolumna odpowiedzi. Są: {names}",
            ),
        ]),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("Zapytanie, które czyta samo siebie, nie ma ORDER BY. Umieść je na końcu całego zapytania"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Counted(&[
            (One, "Ten SELECT oznacza jedną wartość, a ma {n} kolumnę"),
            (Few, "Ten SELECT oznacza jedną wartość, a ma {n} kolumny"),
            (Many, "Ten SELECT oznacza jedną wartość, a ma {n} kolumn"),
            (Other, "Ten SELECT oznacza jedną wartość, a ma {n} kolumn"),
        ]),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("„{text}” to ani liczba, ani nazwa"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Tekst zapisuje się w prostych cudzysłowach, na przykład 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("„{text}” oznacza wartość podawaną później. Wpisz samą wartość"),
    ),
    ("“{text}” means nothing here", Said("„{text}” nic tu nie znaczy")),
    (
        "What begins with {quote} here has no end",
        Said("To, co zaczyna się tu od {quote}, nie ma końca"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Wartości są spakowane metodą {name}, której nie można tu odczytać"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("Nie ma dość pamięci na tak wiele naraz. Zapytaj w SQL o mniej wierszy lub kolumn"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said("Dopóki jakiś program ma otwarty ten plik, najnowsze zmiany mogą być w „{name}”, a nie tutaj"),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("„{word}” to słowo języka SQL. Taką nazwę zapisuje się w \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said(
            "„{name}” czyta samo siebie. Musi się składać z SELECT, który zaczyna, UNION ALL i drugiego, który kontynuuje",
        ),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY i FILTER występują tylko w funkcjach takich jak {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING wymaga GROUP BY albo funkcji takiej jak {example}"),
    ),
];
