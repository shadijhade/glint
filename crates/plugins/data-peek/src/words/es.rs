//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("El archivo está dañado o le falta una parte"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Una parte del archivo es demasiado grande para leerla aquí"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[(One, "{n} fila en {time} s"), (Other, "{n} filas en {time} s")]),
    ),
    (
        "More than {n} rows",
        Counted(&[(One, "Más de {n} fila"), (Other, "Más de {n} filas")]),
    ),
    (
        "Line {line}, character {place}:",
        Said("Línea {line}, carácter {place}:"),
    ),
    (
        "{n} rows read",
        Counted(&[(One, "{n} fila leída"), (Other, "{n} filas leídas")]),
    ),
    ("Question in SQL", Said("Consulta SQL")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter la ejecuta")),
    ("Save as", Said("Guardar como")),
    ("Save", Said("Guardar")),
    ("“{name}” is saved", Said("“{name}” está guardado")),
    ("Ask", Said("Consultar")),
    ("{name} answer", Said("{name} respuesta")),
    ("Earlier questions", Said("Consultas anteriores")),
    ("Tables", Said("Tablas")),
    ("And {n} more.", Said("Y {n} más.")),
    ("Table", Said("Tabla")),
    (
        "{name} ({n} rows)",
        Counted(&[(One, "{name} ({n} fila)"), (Other, "{name} ({n} filas)")]),
    ),
    ("{name} (view)", Said("{name} (vista)")),
    ("Counting the rows of “{name}”", Said("Contando las filas de “{name}”")),
    ("Reading the rows", Said("Leyendo las filas")),
    ("Count all rows", Said("Contar todas las filas")),
    ("There are no rows in it.", Said("No tiene filas.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "Se ha contado la única fila."),
            (Other, "Se han contado las {n} filas."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "Se ha contado la primera fila."),
            (Other, "Se han contado las primeras {n} filas."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("Estas son las primeras {n} de {all} columnas"),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "El archivo está creado"), (Other, "{n} archivos creados")]),
    ),
    ("Convert to", Said("Convertir a")),
    ("Convert", Said("Convertir")),
    ("File", Said("Archivo")),
    ("Rows", Said("Filas")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("Las tablas de un archivo van a una carpeta nueva junto a él, cada una en su propio archivo."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "El archivo nuevo va junto al antiguo."),
            (Other, "Los {n} archivos nuevos van junto a los antiguos."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[(One, "{name}: {n} fila"), (Other, "{name}: {n} filas")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "No se creó el archivo"),
            (Other, "Se crearon {made} de {n} archivos"),
        ]),
    ),
    ("What is wrong", Said("Qué falla")),
    ("What to know", Said("Notas")),
    ("CSV for Excel", Said("CSV para Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, con tabulaciones")),
    ("{agent} looks at the tables", Said("{agent} está mirando las tablas")),
    ("In your own words", Said("Con tus palabras")),
    ("What do you want to know?", Said("¿Qué quieres saber?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Tu agente ve las tablas y sus filas, y usa tu propia cuenta"),
    ),
    ("Ask {agent}", Said("Preguntar a {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("Haz doble clic en una fila para verla entera."),
    ),
    ("Without a value: {names}", Said("Sin valor: {names}")),
    ("Columns", Said("Columnas")),
    ("Name", Said("Nombre")),
    ("Type", Said("Tipo")),
    ("About the file", Said("Sobre el archivo")),
    ("Kind", Said("Tipo")),
    ("Column", Said("Columna")),
    ("Empty", Said("Vacíos")),
    ("Different", Said("Distintos")),
    ("Least", Said("Mínimo")),
    ("Greatest", Said("Máximo")),
    ("Mean", Said("Media")),
    ("over {n}", Said("más de {n}")),
    (
        "It has too many different values to count each of them",
        Said("Tiene demasiados valores distintos para contar cada uno"),
    ),
    (
        "No value is in it more than once",
        Said("Ningún valor aparece más de una vez"),
    ),
    ("Most frequent values of", Said("Valores más frecuentes de")),
    ("{agent} tries {question}", Said("{agent} prueba {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("Es un archivo Feather de la primera versión, que aquí no se puede leer"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("Sus números están escritos para otro tipo de procesador y aquí no se pueden leer"),
    ),
    ("Arrow stream", Said("Flujo de Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("Una de sus columnas tiene un tipo que aquí no se conoce"),
    ),
    ("There is nothing in this file", Said("En este archivo no hay nada")),
    ("There are no tables in it", Said("No contiene tablas")),
    ("This is no {kind} file", Said("Esto no es un archivo {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Esta base de datos SQLite está cifrada, o es otra cosa"),
    ),
    (
        "This is no SQLite database",
        Said("Esto no es una base de datos SQLite"),
    ),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Está cifrado, así que sin su clave no se puede leer nada"),
    ),
    ("Groups of rows", Said("Grupos de filas")),
    ("Written by", Said("Escrito por")),
    (
        "Its values are written in a way that can't be read here",
        Said("Sus valores están escritos de una forma que aquí no se puede leer"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("“{name}” no se muestra. SQLite necesita para ella su extensión {extension}"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("“{name}” no se puede leer. {reason}"),
    ),
    ("Separator", Said("Separador")),
    ("Encoding", Said("Codificación")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Se omite una línea que está encima de la tabla"),
            (Other, "Se omiten {n} líneas que están encima de la tabla"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("La primera línea no tiene nombres, así que las columnas se llaman por su número"),
    ),
    ("Tab", Said("Tabulación")),
    ("Semicolon", Said("Punto y coma")),
    ("Vertical bar", Said("Barra vertical")),
    ("Comma", Said("Coma")),
    (
        "This is no text, so there is no table in it",
        Said("Esto no es un texto, así que no contiene ninguna tabla"),
    ),
    ("It isn't JSON", Said("No es JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "La línea {line} no es JSON y se omite"),
            (
                Other,
                "{n} líneas no son JSON y se omiten. La primera es la línea {line}",
            ),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Aquí faltan las columnas que no aparecen en ninguna fila del principio del archivo"),
    ),
    ("Line {line} isn't JSON", Said("La línea {line} no es JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("Más de un archivo tiene “{name}”. Indica cuál quieres decir, como en {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("No hay ninguna tabla “{name}”. Hay: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("No hay ninguna tabla “{name}”, porque el archivo no tiene ninguna"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("Aquí no hay ningún archivo “{file}”. Hay: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("La vista “{name}” no se puede leer. {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("No hay ninguna función “{name}”. ¿Quieres decir “{like}”?"),
    ),
    ("There is no function “{name}”", Said("No hay ninguna función “{name}”")),
    (
        "{name} takes {n} values",
        Counted(&[(One, "{name} toma {n} valor"), (Other, "{name} toma {n} valores")]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} toma {n} valor o más"),
            (Other, "{name} toma {n} valores o más"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} toma de {least} a {most} valores"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} no puede ir aquí. Solo se conoce en SELECT, HAVING y ORDER BY"),
    ),
    ("Only {name} takes a *", Said("Solo {name} admite un *")),
    (
        "More than {n} parts stand in a row here",
        Said("Aquí hay más de {n} partes seguidas"),
    ),
    ("“{sign}” is missing at the end", Said("Falta “{sign}” al final")),
    (
        "“{sign}” is missing before “{found}”",
        Said("Falta “{sign}” antes de “{found}”"),
    ),
    ("A name is missing at the end", Said("Falta un nombre al final")),
    (
        "A name is missing before “{found}”",
        Said("Falta un nombre antes de “{found}”"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Aquí hay más de {n} partes unas dentro de otras"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("Falta IN, LIKE o BETWEEN al final"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("Falta IN, LIKE o BETWEEN antes de “{found}”"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} no existe aquí. Existen LIKE y GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("Detrás de COLLATE van BINARY, NOCASE y RTRIM, y no “{name}”"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Varios valores entre paréntesis solo pueden ir detrás de IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("No hay funciones con OVER. Hay GROUP BY y consultas en FROM"),
    ),
    ("A value is missing at the end", Said("Falta un valor al final")),
    (
        "A value is missing before “{found}”",
        Said("Falta un valor antes de “{found}”"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Aquí hay {n} valor, y en los primeros paréntesis {first}"),
            (Other, "Aquí hay {n} valores, y en los primeros paréntesis {first}"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON solo puede usar las tablas que une"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING necesita una columna “{name}” en ambos lados"),
    ),
    ("“{text}” is no JSON", Said("“{text}” no es JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("“{path}” no es una ruta de JSON. Una ruta es así: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("Más de una tabla tiene “{name}”. Indica cuál quieres decir, como en {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("No hay ninguna columna “{name}”, porque FROM no nombra ninguna tabla"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM no nombra “{table}”, sino {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("No hay ninguna columna “{name}”. Un texto va entre comillas simples: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("No hay ninguna columna “{name}”. Hay: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT y OFFSET toman números enteros"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* representa las columnas de una tabla, y FROM no nombra ninguna"),
    ),
    ("FROM names no “{table}”", Said("FROM no nombra “{table}”")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} significa la columna con ese número, y solo hay una"),
            (Other, "{number} significa la columna con ese número, y solo hay {n}"),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE toma un solo carácter")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} cambiaría el archivo, y aquí los archivos solo se leen"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Una consulta empieza con SELECT, como en SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Una consulta cada vez: aquí empieza otra"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("El orden es SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("“{found}” no puede ir aquí")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("Falta una coma o FROM antes de “{found}”"),
    ),
    (
        "The name of a table is missing at the end",
        Said("Falta el nombre de una tabla al final"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("Falta el nombre de una tabla antes de “{found}”"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("“{name}” nombra un número de columnas distinto del de su SELECT, que es {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "Este SELECT tiene {n} columna, y el primero tiene {first}"),
            (Other, "Este SELECT tiene {n} columnas, y el primero tiene {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("Detrás de UNION, ORDER BY toma una columna de la respuesta. Hay: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("Una consulta que se lee a sí misma no lleva ORDER BY. Ponlo al final de toda la consulta"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("Este SELECT representa un solo valor, y tiene {n} columnas"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("“{text}” no es ni un número ni un nombre"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Un texto va entre comillas rectas, como en 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("“{text}” representa un valor que se da después. Escribe el valor mismo"),
    ),
    ("“{text}” means nothing here", Said("“{text}” no significa nada aquí")),
    (
        "What begins with {quote} here has no end",
        Said("Lo que empieza aquí con {quote} no tiene final"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Sus valores están comprimidos con {name}, que aquí no se puede leer"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("No hay memoria suficiente para tanto a la vez. Consulta con SQL menos filas o columnas"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said(
            "Mientras un programa tenga abierto este archivo, sus cambios más recientes pueden estar en “{name}” y faltar aquí",
        ),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("“{word}” es una palabra de SQL. Un nombre así va entre \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("“{name}” se lee a sí mismo. Tiene que ser un SELECT que empieza, UNION ALL y otro que continúa"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY y FILTER solo van en funciones como {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING necesita un GROUP BY o una función como {example}"),
    ),
];
