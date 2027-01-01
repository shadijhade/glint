//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("Die Datei ist beschädigt, oder ein Teil davon fehlt"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Ein Teil der Datei ist zu groß, um hier gelesen zu werden"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[(One, "{n} Zeile in {time} s"), (Other, "{n} Zeilen in {time} s")]),
    ),
    (
        "More than {n} rows",
        Counted(&[(One, "Mehr als {n} Zeile"), (Other, "Mehr als {n} Zeilen")]),
    ),
    (
        "Line {line}, character {place}:",
        Said("Zeile {line}, Zeichen {place}:"),
    ),
    (
        "{n} rows read",
        Counted(&[(One, "{n} Zeile gelesen"), (Other, "{n} Zeilen gelesen")]),
    ),
    ("Question in SQL", Said("SQL-Abfrage")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter führt sie aus")),
    ("Save as", Said("Speichern als")),
    ("Save", Said("Speichern")),
    ("“{name}” is saved", Said("„{name}“ ist gespeichert")),
    ("Ask", Said("Abfragen")),
    ("{name} answer", Said("{name} Antwort")),
    ("Earlier questions", Said("Frühere Abfragen")),
    ("Tables", Said("Tabellen")),
    ("And {n} more.", Said("Und {n} weitere.")),
    ("Table", Said("Tabelle")),
    (
        "{name} ({n} rows)",
        Counted(&[(One, "{name} ({n} Zeile)"), (Other, "{name} ({n} Zeilen)")]),
    ),
    ("{name} (view)", Said("{name} (View)")),
    (
        "Counting the rows of “{name}”",
        Said("Die Zeilen von „{name}“ werden gezählt"),
    ),
    ("Reading the rows", Said("Die Zeilen werden gelesen")),
    ("Count all rows", Said("Alle Zeilen zählen")),
    ("There are no rows in it.", Said("Sie hat keine Zeilen.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "Die einzige Zeile ist gezählt."),
            (Other, "Alle {n} Zeilen sind gezählt."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "Die erste Zeile ist gezählt."),
            (Other, "Die ersten {n} Zeilen sind gezählt."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("Das sind die ersten {n} von {all} Spalten"),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "Die Datei ist erstellt"), (Other, "{n} Dateien sind erstellt")]),
    ),
    ("Convert to", Said("Konvertieren in")),
    ("Convert", Said("Konvertieren")),
    ("File", Said("Datei")),
    ("Rows", Said("Zeilen")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("Die Tabellen einer Datei kommen in einen neuen Ordner daneben, jede als eigene Datei."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "Die neue Datei kommt neben die alte."),
            (Other, "Die {n} neuen Dateien kommen neben die alten."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[(One, "{name}: {n} Zeile"), (Other, "{name}: {n} Zeilen")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "Die Datei ist nicht erstellt"),
            (Other, "{made} von {n} Dateien sind erstellt"),
        ]),
    ),
    ("What is wrong", Said("Was nicht stimmt")),
    ("What to know", Said("Hinweise")),
    ("CSV for Excel", Said("CSV für Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, mit Tabulatoren")),
    (
        "{agent} looks at the tables",
        Said("{agent} sieht sich die Tabellen an"),
    ),
    ("In your own words", Said("In eigenen Worten")),
    ("What do you want to know?", Said("Was möchten Sie wissen?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Ihr Agent sieht die Tabellen und ihre Zeilen und nutzt Ihr eigenes Konto"),
    ),
    ("Ask {agent}", Said("{agent} fragen")),
    (
        "Double-click a row to see all of it.",
        Said("Doppelklicken Sie auf eine Zeile, um sie ganz zu sehen."),
    ),
    ("Without a value: {names}", Said("Ohne Wert: {names}")),
    ("Columns", Said("Spalten")),
    ("Name", Said("Name")),
    ("Type", Said("Typ")),
    ("About the file", Said("Über die Datei")),
    ("Kind", Said("Art")),
    ("Column", Said("Spalte")),
    ("Empty", Said("Leer")),
    ("Different", Said("Verschiedene")),
    ("Least", Said("Kleinster")),
    ("Greatest", Said("Größter")),
    ("Mean", Said("Mittelwert")),
    ("over {n}", Said("über {n}")),
    (
        "It has too many different values to count each of them",
        Said("Sie hat zu viele verschiedene Werte, um jeden zu zählen"),
    ),
    (
        "No value is in it more than once",
        Said("Kein Wert kommt darin mehr als einmal vor"),
    ),
    ("Most frequent values of", Said("Häufigste Werte von")),
    ("{agent} tries {question}", Said("{agent} versucht {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("Es ist eine Feather-Datei der ersten Version, die hier nicht gelesen werden kann"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said(
            "Die Zahlen darin sind für eine andere Art von Prozessor geschrieben und können hier nicht gelesen werden",
        ),
    ),
    ("Arrow stream", Said("Arrow-Stream")),
    (
        "One of its columns has a type that isn't known here",
        Said("Eine der Spalten hat einen Typ, der hier nicht bekannt ist"),
    ),
    ("There is nothing in this file", Said("In dieser Datei ist nichts")),
    ("There are no tables in it", Said("Es sind keine Tabellen darin")),
    ("This is no {kind} file", Said("Das ist keine {kind}-Datei")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Diese SQLite-Datenbank ist verschlüsselt, oder es ist etwas anderes"),
    ),
    ("This is no SQLite database", Said("Das ist keine SQLite-Datenbank")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Sie ist verschlüsselt, daher lässt sich ohne ihren Schlüssel nichts darin lesen"),
    ),
    ("Groups of rows", Said("Zeilengruppen")),
    ("Written by", Said("Geschrieben von")),
    (
        "Its values are written in a way that can't be read here",
        Said("Die Werte sind auf eine Weise geschrieben, die hier nicht gelesen werden kann"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("„{name}“ wird nicht gezeigt. SQLite braucht dafür seine Erweiterung {extension}"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("„{name}“ kann nicht gelesen werden. {reason}"),
    ),
    ("Separator", Said("Trennzeichen")),
    ("Encoding", Said("Kodierung")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Eine Zeile über der Tabelle ist weggelassen"),
            (Other, "{n} Zeilen über der Tabelle sind weggelassen"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("In der ersten Zeile stehen keine Namen, deshalb heißen die Spalten nach ihren Nummern"),
    ),
    ("Tab", Said("Tabulator")),
    ("Semicolon", Said("Semikolon")),
    ("Vertical bar", Said("Senkrechter Strich")),
    ("Comma", Said("Komma")),
    (
        "This is no text, so there is no table in it",
        Said("Das ist kein Text, also ist keine Tabelle darin"),
    ),
    ("It isn't JSON", Said("Es ist kein JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "Zeile {line} ist kein JSON und ist weggelassen"),
            (
                Other,
                "{n} Zeilen sind kein JSON und sind weggelassen. Die erste ist Zeile {line}",
            ),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Spalten, die in keiner Zeile am Anfang der Datei vorkommen, fehlen hier"),
    ),
    ("Line {line} isn't JSON", Said("Zeile {line} ist kein JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("Mehr als eine Datei hat „{name}“. Geben Sie an, welche gemeint ist, wie in {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("Es gibt keine Tabelle „{name}“. Vorhanden: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("Es gibt keine Tabelle „{name}“, denn die Datei hat keine"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("Hier gibt es keine Datei „{file}“. Vorhanden: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("Die View „{name}“ kann nicht gelesen werden. {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("Es gibt keine Funktion „{name}“. Ist „{like}“ gemeint?"),
    ),
    ("There is no function “{name}”", Said("Es gibt keine Funktion „{name}“")),
    (
        "{name} takes {n} values",
        Counted(&[(One, "{name} nimmt {n} Wert"), (Other, "{name} nimmt {n} Werte")]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} nimmt {n} Wert oder mehr"),
            (Other, "{name} nimmt {n} Werte oder mehr"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} nimmt {least} bis {most} Werte"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} kann hier nicht stehen. Bekannt ist es nur in SELECT, HAVING und ORDER BY"),
    ),
    ("Only {name} takes a *", Said("Nur {name} nimmt ein *")),
    (
        "More than {n} parts stand in a row here",
        Said("Hier stehen mehr als {n} Teile hintereinander"),
    ),
    ("“{sign}” is missing at the end", Said("Am Ende fehlt „{sign}“")),
    (
        "“{sign}” is missing before “{found}”",
        Said("Vor „{found}“ fehlt „{sign}“"),
    ),
    ("A name is missing at the end", Said("Am Ende fehlt ein Name")),
    (
        "A name is missing before “{found}”",
        Said("Vor „{found}“ fehlt ein Name"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Hier stehen mehr als {n} Teile ineinander"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("Am Ende fehlt IN, LIKE oder BETWEEN"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("Vor „{found}“ fehlt IN, LIKE oder BETWEEN"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} gibt es nicht. Es gibt LIKE und GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("Hinter COLLATE gibt es BINARY, NOCASE und RTRIM, aber kein „{name}“"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Mehrere Werte in Klammern können nur hinter IN stehen"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("Funktionen mit OVER gibt es nicht. Es gibt GROUP BY und Abfragen in FROM"),
    ),
    ("A value is missing at the end", Said("Am Ende fehlt ein Wert")),
    (
        "A value is missing before “{found}”",
        Said("Vor „{found}“ fehlt ein Wert"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Hier steht {n} Wert, und in den ersten Klammern {first}"),
            (Other, "Hier stehen {n} Werte, und in den ersten Klammern {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON kann nur die Tabellen verwenden, die es verbindet"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING braucht auf beiden Seiten eine Spalte „{name}“"),
    ),
    ("“{text}” is no JSON", Said("„{text}“ ist kein JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("„{path}“ ist kein Pfad in JSON. So sieht einer aus: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("Mehr als eine Tabelle hat „{name}“. Geben Sie an, welche gemeint ist, wie in {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("Es gibt keine Spalte „{name}“, da FROM keine Tabelle nennt"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM nennt kein „{table}“, sondern {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("Es gibt keine Spalte „{name}“. Ein Text steht in einfachen Anführungszeichen: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("Es gibt keine Spalte „{name}“. Vorhanden: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT und OFFSET nehmen ganze Zahlen"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* steht für die Spalten einer Tabelle, und FROM nennt keine"),
    ),
    ("FROM names no “{table}”", Said("FROM nennt kein „{table}“")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} meint die Spalte mit dieser Nummer, und es gibt nur eine"),
            (
                Other,
                "{number} meint die Spalte mit dieser Nummer, und es gibt nur {n}",
            ),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE nimmt genau ein Zeichen")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} würde die Datei ändern, und Dateien werden hier nur gelesen"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Eine Abfrage beginnt mit SELECT, wie in SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Nur eine Abfrage auf einmal: Hier beginnt eine weitere"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("Die Reihenfolge ist SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("„{found}“ kann hier nicht stehen")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("Vor „{found}“ fehlt ein Komma oder FROM"),
    ),
    (
        "The name of a table is missing at the end",
        Said("Am Ende fehlt der Name einer Tabelle"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("Vor „{found}“ fehlt der Name einer Tabelle"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("„{name}“ nennt eine andere Anzahl von Spalten als sein SELECT. Dort sind es {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "Dieses SELECT hat {n} Spalte, und das erste hat {first}"),
            (Other, "Dieses SELECT hat {n} Spalten, und das erste hat {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("Hinter UNION nimmt ORDER BY eine Spalte der Antwort. Vorhanden: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("Eine Abfrage, die sich selbst liest, hat kein ORDER BY. Setzen Sie es ans Ende der ganzen Abfrage"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("Dieses SELECT steht für einen einzigen Wert, und es hat {n} Spalten"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("„{text}“ ist weder eine Zahl noch ein Name"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Ein Text steht zwischen geraden Anführungszeichen, wie in 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("„{text}“ steht für einen Wert, der erst später kommt. Schreiben Sie den Wert selbst"),
    ),
    ("“{text}” means nothing here", Said("„{text}“ bedeutet hier nichts")),
    (
        "What begins with {quote} here has no end",
        Said("Was hier mit {quote} beginnt, hat kein Ende"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Die Werte sind mit {name} gepackt, was hier nicht gelesen werden kann"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("Für so viel auf einmal reicht der Speicher nicht. Fragen Sie mit SQL weniger Zeilen oder Spalten ab"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said(
            "Solange ein Programm diese Datei geöffnet hat, können ihre neuesten Änderungen in „{name}“ stehen und hier fehlen",
        ),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("„{word}“ ist ein Wort von SQL. Ein solcher Name steht zwischen \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said(
            "„{name}“ liest sich selbst. Es muss aus einem SELECT bestehen, das beginnt, aus UNION ALL und aus einem, das weitermacht",
        ),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY und FILTER stehen nur in Funktionen wie {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING braucht ein GROUP BY oder eine Funktion wie {example}"),
    ),
];
