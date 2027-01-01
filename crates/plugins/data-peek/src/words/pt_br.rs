//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("O arquivo está danificado ou falta uma parte dele"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("Uma parte do arquivo é grande demais para ser lida aqui"),
    ),
    (
        "{n} rows in {time} s",
        Counted(&[(One, "{n} linha em {time} s"), (Other, "{n} linhas em {time} s")]),
    ),
    (
        "More than {n} rows",
        Counted(&[(One, "Mais de {n} linha"), (Other, "Mais de {n} linhas")]),
    ),
    (
        "Line {line}, character {place}:",
        Said("Linha {line}, caractere {place}:"),
    ),
    (
        "{n} rows read",
        Counted(&[(One, "{n} linha lida"), (Other, "{n} linhas lidas")]),
    ),
    ("Question in SQL", Said("Consulta SQL")),
    ("Ctrl+Enter asks it", Said("Ctrl+Enter executa a consulta")),
    ("Save as", Said("Salvar como")),
    ("Save", Said("Salvar")),
    ("“{name}” is saved", Said("“{name}” foi salvo")),
    ("Ask", Said("Consultar")),
    ("{name} answer", Said("{name} resposta")),
    ("Earlier questions", Said("Consultas anteriores")),
    ("Tables", Said("Tabelas")),
    ("And {n} more.", Said("E mais {n}.")),
    ("Table", Said("Tabela")),
    (
        "{name} ({n} rows)",
        Counted(&[(One, "{name} ({n} linha)"), (Other, "{name} ({n} linhas)")]),
    ),
    ("{name} (view)", Said("{name} (view)")),
    ("Counting the rows of “{name}”", Said("Contando as linhas de “{name}”")),
    ("Reading the rows", Said("Lendo as linhas")),
    ("Count all rows", Said("Contar todas as linhas")),
    ("There are no rows in it.", Said("Não há linhas nela.")),
    (
        "All {n} rows are counted.",
        Counted(&[
            (One, "A única linha foi contada."),
            (Other, "Todas as {n} linhas foram contadas."),
        ]),
    ),
    (
        "The first {n} rows are counted.",
        Counted(&[
            (One, "A primeira linha foi contada."),
            (Other, "As primeiras {n} linhas foram contadas."),
        ]),
    ),
    (
        "These are the first {n} of {all} columns",
        Said("Estas são as primeiras {n} de {all} colunas"),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "O arquivo foi criado"), (Other, "{n} arquivos criados")]),
    ),
    ("Convert to", Said("Converter para")),
    ("Convert", Said("Converter")),
    ("File", Said("Arquivo")),
    ("Rows", Said("Linhas")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("As tabelas de um arquivo vão para uma nova pasta ao lado dele, cada uma em seu próprio arquivo."),
    ),
    (
        "The {n} new files go beside the old ones.",
        Counted(&[
            (One, "O arquivo novo fica ao lado do antigo."),
            (Other, "Os {n} arquivos novos ficam ao lado dos antigos."),
        ]),
    ),
    (
        "{name}: {n} rows",
        Counted(&[(One, "{name}: {n} linha"), (Other, "{name}: {n} linhas")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[
            (One, "O arquivo não foi criado"),
            (Other, "{made} de {n} arquivos criados"),
        ]),
    ),
    ("What is wrong", Said("O que deu errado")),
    ("What to know", Said("Observações")),
    ("CSV for Excel", Said("CSV para o Excel")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV, com tabulações")),
    ("{agent} looks at the tables", Said("{agent} está vendo as tabelas")),
    ("In your own words", Said("Com suas palavras")),
    ("What do you want to know?", Said("O que você quer saber?")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("Seu agente vê as tabelas e as linhas delas, e usa a sua própria conta"),
    ),
    ("Ask {agent}", Said("Perguntar a {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("Clique duas vezes em uma linha para vê-la por inteiro."),
    ),
    ("Without a value: {names}", Said("Sem valor: {names}")),
    ("Columns", Said("Colunas")),
    ("Name", Said("Nome")),
    ("Type", Said("Tipo")),
    ("About the file", Said("Sobre o arquivo")),
    ("Kind", Said("Tipo")),
    ("Column", Said("Coluna")),
    ("Empty", Said("Vazios")),
    ("Different", Said("Distintos")),
    ("Least", Said("Mínimo")),
    ("Greatest", Said("Máximo")),
    ("Mean", Said("Média")),
    ("over {n}", Said("mais de {n}")),
    (
        "It has too many different values to count each of them",
        Said("Ela tem valores distintos demais para contar cada um"),
    ),
    (
        "No value is in it more than once",
        Said("Nenhum valor aparece nela mais de uma vez"),
    ),
    ("Most frequent values of", Said("Valores mais frequentes de")),
    ("{agent} tries {question}", Said("{agent} tenta {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("É um arquivo Feather da primeira versão, que não pode ser lido aqui"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("Os números dele estão gravados para outro tipo de processador e não podem ser lidos aqui"),
    ),
    ("Arrow stream", Said("Fluxo Arrow")),
    (
        "One of its columns has a type that isn't known here",
        Said("Uma das colunas tem um tipo que não é conhecido aqui"),
    ),
    ("There is nothing in this file", Said("Não há nada neste arquivo")),
    ("There are no tables in it", Said("Não há tabelas nele")),
    ("This is no {kind} file", Said("Este não é um arquivo {kind}")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("Este banco de dados SQLite está criptografado, ou é outra coisa"),
    ),
    (
        "This is no SQLite database",
        Said("Este não é um banco de dados SQLite"),
    ),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("Ele está criptografado, então nada nele pode ser lido sem a chave"),
    ),
    ("Groups of rows", Said("Grupos de linhas")),
    ("Written by", Said("Gravado por")),
    (
        "Its values are written in a way that can't be read here",
        Said("Os valores dele estão gravados de uma forma que não pode ser lida aqui"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("“{name}” não é mostrada. O SQLite precisa da extensão {extension} para ela"),
    ),
    (
        "“{name}” can't be read. {reason}",
        Said("“{name}” não pode ser lida. {reason}"),
    ),
    ("Separator", Said("Separador")),
    ("Encoding", Said("Codificação")),
    (
        "{n} lines above the table are left out",
        Counted(&[
            (One, "Uma linha acima da tabela ficou de fora"),
            (Other, "{n} linhas acima da tabela ficaram de fora"),
        ]),
    ),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("A primeira linha não tem nomes, então as colunas são chamadas pelo número"),
    ),
    ("Tab", Said("Tabulação")),
    ("Semicolon", Said("Ponto e vírgula")),
    ("Vertical bar", Said("Barra vertical")),
    ("Comma", Said("Vírgula")),
    (
        "This is no text, so there is no table in it",
        Said("Isto não é um texto, então não há tabela nele"),
    ),
    ("It isn't JSON", Said("Não é JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Counted(&[
            (One, "A linha {line} não é JSON e ficou de fora"),
            (
                Other,
                "{n} linhas não são JSON e ficaram de fora. A primeira é a linha {line}",
            ),
        ]),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("Faltam aqui as colunas que nenhuma linha do começo do arquivo tem"),
    ),
    ("Line {line} isn't JSON", Said("A linha {line} não é JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("Mais de um arquivo tem “{name}”. Diga qual deles, como em {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("Não há tabela “{name}”. Há: {names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("Não há tabela “{name}”, pois o arquivo não tem nenhuma"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("Não há arquivo “{file}” aqui. Há: {names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("A view “{name}” não pode ser lida. {reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("Não há função “{name}”. Você quis dizer “{like}”?"),
    ),
    ("There is no function “{name}”", Said("Não há função “{name}”")),
    (
        "{name} takes {n} values",
        Counted(&[(One, "{name} recebe {n} valor"), (Other, "{name} recebe {n} valores")]),
    ),
    (
        "{name} takes {n} values or more",
        Counted(&[
            (One, "{name} recebe {n} valor ou mais"),
            (Other, "{name} recebe {n} valores ou mais"),
        ]),
    ),
    (
        "{name} takes {least} to {most} values",
        Said("{name} recebe de {least} a {most} valores"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} não pode ficar aqui. Ela só é conhecida em SELECT, HAVING e ORDER BY"),
    ),
    ("Only {name} takes a *", Said("Só {name} aceita um *")),
    (
        "More than {n} parts stand in a row here",
        Said("Há aqui mais de {n} partes seguidas"),
    ),
    ("“{sign}” is missing at the end", Said("Falta “{sign}” no final")),
    (
        "“{sign}” is missing before “{found}”",
        Said("Falta “{sign}” antes de “{found}”"),
    ),
    ("A name is missing at the end", Said("Falta um nome no final")),
    (
        "A name is missing before “{found}”",
        Said("Falta um nome antes de “{found}”"),
    ),
    (
        "More than {n} parts stand in one another here",
        Said("Há aqui mais de {n} partes umas dentro das outras"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("Falta IN, LIKE ou BETWEEN no final"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("Falta IN, LIKE ou BETWEEN antes de “{found}”"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("{word} não existe aqui. Existem LIKE e GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("Depois de COLLATE vêm BINARY, NOCASE e RTRIM, e não “{name}”"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("Vários valores entre parênteses só podem vir depois de IN"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("Não há funções com OVER. Há GROUP BY e consultas em FROM"),
    ),
    ("A value is missing at the end", Said("Falta um valor no final")),
    (
        "A value is missing before “{found}”",
        Said("Falta um valor antes de “{found}”"),
    ),
    (
        "There are {n} values here, and {first} in the first brackets",
        Counted(&[
            (One, "Há {n} valor aqui, e {first} nos primeiros parênteses"),
            (Other, "Há {n} valores aqui, e {first} nos primeiros parênteses"),
        ]),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON só pode usar as tabelas que ele une"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING precisa de uma coluna “{name}” dos dois lados"),
    ),
    ("“{text}” is no JSON", Said("“{text}” não é JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("“{path}” não é um caminho em JSON. Um caminho é assim: {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("Mais de uma tabela tem “{name}”. Diga qual delas, como em {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("Não há coluna “{name}”, pois FROM não cita nenhuma tabela"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM não cita “{table}”, e sim {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("Não há coluna “{name}”. Um texto fica entre aspas simples: '{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("Não há coluna “{name}”. Há: {names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT e OFFSET recebem números inteiros"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* representa as colunas de uma tabela, e FROM não cita nenhuma"),
    ),
    ("FROM names no “{table}”", Said("FROM não cita “{table}”")),
    (
        "{number} means the column with this number, and there are {n}",
        Counted(&[
            (One, "{number} significa a coluna com esse número, e só há uma"),
            (Other, "{number} significa a coluna com esse número, e só há {n}"),
        ]),
    ),
    ("ESCAPE takes one character", Said("ESCAPE recebe um só caractere")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} alteraria o arquivo, e aqui os arquivos são apenas lidos"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("Uma consulta começa com SELECT, como em SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("Uma consulta por vez: aqui começa outra"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("A ordem é SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT"),
    ),
    ("“{found}” can't stand here", Said("“{found}” não pode ficar aqui")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("Falta uma vírgula ou FROM antes de “{found}”"),
    ),
    (
        "The name of a table is missing at the end",
        Said("Falta o nome de uma tabela no final"),
    ),
    (
        "The name of a table is missing before “{found}”",
        Said("Falta o nome de uma tabela antes de “{found}”"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("“{name}” cita um número de colunas diferente do de seu SELECT, que é {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Counted(&[
            (One, "Este SELECT tem {n} coluna, e o primeiro tem {first}"),
            (Other, "Este SELECT tem {n} colunas, e o primeiro tem {first}"),
        ]),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("Depois de UNION, ORDER BY recebe uma coluna da resposta. Há: {names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("Uma consulta que lê a si mesma não tem ORDER BY. Coloque-o no final da consulta inteira"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("Este SELECT representa um só valor, e tem {n} colunas"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("“{text}” não é nem um número nem um nome"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("Um texto fica entre aspas retas, como em 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("“{text}” representa um valor informado depois. Escreva o próprio valor"),
    ),
    ("“{text}” means nothing here", Said("“{text}” não significa nada aqui")),
    (
        "What begins with {quote} here has no end",
        Said("O que começa aqui com {quote} não tem fim"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("Os valores dele estão compactados com {name}, que não pode ser lido aqui"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("Não há memória suficiente para tanto de uma vez. Consulte com SQL menos linhas ou colunas"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said(
            "Enquanto um programa estiver com este arquivo aberto, as alterações mais recentes podem estar em “{name}” e faltar aqui",
        ),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("“{word}” é uma palavra de SQL. Um nome assim fica entre \"…\""),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("“{name}” lê a si mesmo. Precisa ser um SELECT que começa, UNION ALL e um que continua"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*, DISTINCT, ORDER BY e FILTER só ficam em funções como {example}"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING precisa de um GROUP BY ou de uma função como {example}"),
    ),
];
