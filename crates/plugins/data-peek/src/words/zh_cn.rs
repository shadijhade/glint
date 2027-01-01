//! Simplified Chinese.

use glint_plugin::words::Text::{self, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "The file is broken, or a part of it is missing",
        Said("文件已损坏，或缺少一部分"),
    ),
    (
        "A part of the file is too large to be read here",
        Said("文件的一部分太大，无法在此读取"),
    ),
    ("{n} rows in {time} s", Said("{n} 行，用时 {time} 秒")),
    ("More than {n} rows", Said("超过 {n} 行")),
    (
        "Line {line}, character {place}:",
        Said("第 {line} 行，第 {place} 个字符："),
    ),
    ("{n} rows read", Said("已读取 {n} 行")),
    ("Question in SQL", Said("SQL 语句")),
    ("Ctrl+Enter asks it", Said("按 Ctrl+Enter 执行")),
    ("Save as", Said("保存为")),
    ("Save", Said("保存")),
    ("“{name}” is saved", Said("已保存“{name}”")),
    ("Ask", Said("查询")),
    ("{name} answer", Said("{name} 查询结果")),
    ("Earlier questions", Said("之前的查询")),
    ("Tables", Said("数据表")),
    ("And {n} more.", Said("另外还有 {n} 个。")),
    ("Table", Said("表")),
    ("{name} ({n} rows)", Said("{name}（{n} 行）")),
    ("{name} (view)", Said("{name}（视图）")),
    ("Counting the rows of “{name}”", Said("正在统计“{name}”的行数")),
    ("Reading the rows", Said("正在读取各行")),
    ("Count all rows", Said("统计所有行")),
    ("There are no rows in it.", Said("其中没有任何行。")),
    ("All {n} rows are counted.", Said("已统计全部 {n} 行。")),
    ("The first {n} rows are counted.", Said("已统计前 {n} 行。")),
    (
        "These are the first {n} of {all} columns",
        Said("这是 {all} 列中的前 {n} 列"),
    ),
    ("{n} files are made", Said("已生成 {n} 个文件")),
    ("Convert to", Said("转换为")),
    ("Convert", Said("转换")),
    ("File", Said("文件")),
    ("Rows", Said("行")),
    (
        "The tables of a file go into a new folder beside it, each as a file of its own.",
        Said("文件中的表会放入其旁边的新文件夹，每个表各为一个文件。"),
    ),
    (
        "The {n} new files go beside the old ones.",
        Said("{n} 个新文件会放在原文件旁边。"),
    ),
    ("{name}: {n} rows", Said("{name}：{n} 行")),
    ("{made} of {n} files are made", Said("已生成 {made}/{n} 个文件")),
    ("What is wrong", Said("问题")),
    ("What to know", Said("说明")),
    ("CSV for Excel", Said("适用于 Excel 的 CSV")),
    ("JSON lines", Said("JSON Lines")),
    ("TSV, with tabs", Said("TSV，以制表符分隔")),
    ("{agent} looks at the tables", Said("{agent} 正在查看表")),
    ("In your own words", Said("用你自己的话")),
    ("What do you want to know?", Said("你想知道什么？")),
    (
        "Your agent sees the tables and their rows, and uses your own account",
        Said("你的智能体能看到表及其中的行，并使用你自己的账号"),
    ),
    ("Ask {agent}", Said("询问 {agent}")),
    (
        "Double-click a row to see all of it.",
        Said("双击某一行即可查看其全部内容。"),
    ),
    ("Without a value: {names}", Said("没有值：{names}")),
    ("Columns", Said("列")),
    ("Name", Said("名称")),
    ("Type", Said("类型")),
    ("About the file", Said("关于此文件")),
    ("Kind", Said("类型")),
    ("Column", Said("列")),
    ("Empty", Said("空值")),
    ("Different", Said("不同值")),
    ("Least", Said("最小值")),
    ("Greatest", Said("最大值")),
    ("Mean", Said("平均值")),
    ("over {n}", Said("超过 {n}")),
    (
        "It has too many different values to count each of them",
        Said("不同的值太多，无法逐个统计"),
    ),
    ("No value is in it more than once", Said("没有任何值出现超过一次")),
    ("Most frequent values of", Said("以下列中最常见的值")),
    ("{agent} tries {question}", Said("{agent} 正在尝试 {question}")),
    (
        "It is a Feather file of the first version, which can't be read here",
        Said("这是第一版的 Feather 文件，无法在此读取"),
    ),
    (
        "Its numbers are written for another kind of processor, and can't be read here",
        Said("其中的数字是为另一种处理器写入的，无法在此读取"),
    ),
    ("Arrow stream", Said("Arrow 流")),
    (
        "One of its columns has a type that isn't known here",
        Said("其中一列的类型在此无法识别"),
    ),
    ("There is nothing in this file", Said("此文件中没有任何内容")),
    ("There are no tables in it", Said("其中没有表")),
    ("This is no {kind} file", Said("这不是 {kind} 文件")),
    (
        "This SQLite database is encrypted, or it is something else",
        Said("此 SQLite 数据库已加密，或者它是别的东西"),
    ),
    ("This is no SQLite database", Said("这不是 SQLite 数据库")),
    (
        "It is encrypted, so nothing in it can be read without its key",
        Said("它已加密，没有密钥就无法读取其中的任何内容"),
    ),
    ("Groups of rows", Said("行组")),
    ("Written by", Said("写入程序")),
    (
        "Its values are written in a way that can't be read here",
        Said("其中的值以无法在此读取的方式写入"),
    ),
    (
        "“{name}” isn't shown. SQLite needs its extension {extension} for it",
        Said("未显示“{name}”。SQLite 需要扩展 {extension} 才能读取它"),
    ),
    ("“{name}” can't be read. {reason}", Said("无法读取“{name}”。{reason}")),
    ("Separator", Said("分隔符")),
    ("Encoding", Said("编码")),
    ("{n} lines above the table are left out", Said("已略去表上方的 {n} 行")),
    (
        "The first line has no names, so the columns are called by their numbers",
        Said("第一行没有名称，因此各列以编号命名"),
    ),
    ("Tab", Said("制表符")),
    ("Semicolon", Said("分号")),
    ("Vertical bar", Said("竖线")),
    ("Comma", Said("逗号")),
    (
        "This is no text, so there is no table in it",
        Said("这不是文本，因此其中没有表"),
    ),
    ("It isn't JSON", Said("这不是 JSON")),
    (
        "{n} lines aren't JSON and are left out. The first one is line {line}",
        Said("有 {n} 行不是 JSON，已略去。第一处是第 {line} 行"),
    ),
    (
        "Columns that no row at the beginning of the file has are missing here",
        Said("文件开头各行都没有的列在此缺失"),
    ),
    ("Line {line} isn't JSON", Said("第 {line} 行不是 JSON")),
    (
        "More than one file has “{name}”. Say which one is meant, as in {example}",
        Said("多个文件都有“{name}”。请指明是哪一个，例如 {example}"),
    ),
    (
        "There is no table “{name}”. There are {names}",
        Said("没有表“{name}”。现有：{names}"),
    ),
    (
        "There is no table “{name}”, as the file has none",
        Said("没有表“{name}”，因为此文件没有任何表"),
    ),
    (
        "There is no file “{file}” here. There are {names}",
        Said("这里没有文件“{file}”。现有：{names}"),
    ),
    (
        "The view “{name}” can't be read. {reason}",
        Said("无法读取视图“{name}”。{reason}"),
    ),
    (
        "There is no function “{name}”. Is “{like}” meant?",
        Said("没有函数“{name}”。是指“{like}”吗？"),
    ),
    ("There is no function “{name}”", Said("没有函数“{name}”")),
    ("{name} takes {n} values", Said("{name} 接受 {n} 个值")),
    ("{name} takes {n} values or more", Said("{name} 至少接受 {n} 个值")),
    (
        "{name} takes {least} to {most} values",
        Said("{name} 接受 {least} 到 {most} 个值"),
    ),
    (
        "{name} can't stand here. It is known only in SELECT, HAVING and ORDER BY",
        Said("{name} 不能用在这里。它只在 SELECT、HAVING 和 ORDER BY 中可用"),
    ),
    ("Only {name} takes a *", Said("只有 {name} 接受 *")),
    (
        "More than {n} parts stand in a row here",
        Said("这里连续出现了超过 {n} 个部分"),
    ),
    ("“{sign}” is missing at the end", Said("末尾缺少“{sign}”")),
    (
        "“{sign}” is missing before “{found}”",
        Said("“{found}”之前缺少“{sign}”"),
    ),
    ("A name is missing at the end", Said("末尾缺少名称")),
    ("A name is missing before “{found}”", Said("“{found}”之前缺少名称")),
    (
        "More than {n} parts stand in one another here",
        Said("这里嵌套了超过 {n} 层"),
    ),
    (
        "IN, LIKE or BETWEEN is missing at the end",
        Said("末尾缺少 IN、LIKE 或 BETWEEN"),
    ),
    (
        "IN, LIKE or BETWEEN is missing before “{found}”",
        Said("“{found}”之前缺少 IN、LIKE 或 BETWEEN"),
    ),
    (
        "{word} isn't there. LIKE and GLOB are",
        Said("没有 {word}。可用的是 LIKE 和 GLOB"),
    ),
    (
        "There are BINARY, NOCASE and RTRIM behind COLLATE, and no “{name}”",
        Said("COLLATE 后可以是 BINARY、NOCASE 和 RTRIM，没有“{name}”"),
    ),
    (
        "Several values in brackets can stand only behind IN",
        Said("括号中的多个值只能用在 IN 之后"),
    ),
    (
        "Functions with OVER aren't there. GROUP BY and queries in FROM are",
        Said("没有带 OVER 的函数。可用的是 GROUP BY 和 FROM 中的查询"),
    ),
    ("A value is missing at the end", Said("末尾缺少值")),
    ("A value is missing before “{found}”", Said("“{found}”之前缺少值")),
    (
        "There are {n} values here, and {first} in the first brackets",
        Said("这里有 {n} 个值，而第一个括号中有 {first} 个"),
    ),
    (
        "ON can use only the tables that it joins",
        Said("ON 只能使用它所连接的表"),
    ),
    (
        "USING wants a column “{name}” on both sides",
        Said("USING 要求两侧都有列“{name}”"),
    ),
    ("“{text}” is no JSON", Said("“{text}”不是 JSON")),
    (
        "“{path}” is no path in JSON. One looks like {example}",
        Said("“{path}”不是 JSON 路径。路径的写法类似 {example}"),
    ),
    (
        "More than one table has “{name}”. Say which one is meant, as in {example}",
        Said("多个表都有“{name}”。请指明是哪一个，例如 {example}"),
    ),
    (
        "There is no column “{name}”, as FROM names no table",
        Said("没有列“{name}”，因为 FROM 没有指定任何表"),
    ),
    (
        "FROM names no “{table}”, but {names}",
        Said("FROM 没有指定“{table}”，而是 {names}"),
    ),
    (
        "There is no column “{name}”. A text stands between single quotes: '{name}'",
        Said("没有列“{name}”。文本要写在单引号中：'{name}'"),
    ),
    (
        "There is no column “{name}”. There are {names}",
        Said("没有列“{name}”。现有：{names}"),
    ),
    (
        "LIMIT and OFFSET take whole numbers",
        Said("LIMIT 和 OFFSET 只接受整数"),
    ),
    (
        "* stands for the columns of a table, and FROM names none",
        Said("* 代表某个表的各列，而 FROM 没有指定任何表"),
    ),
    ("FROM names no “{table}”", Said("FROM 没有指定“{table}”")),
    (
        "{number} means the column with this number, and there are {n}",
        Said("{number} 表示具有该编号的列，而这里只有 {n} 列"),
    ),
    ("ESCAPE takes one character", Said("ESCAPE 只接受一个字符")),
    (
        "{word} would change the file, and files are only read here",
        Said("{word} 会更改文件，而这里只读取文件"),
    ),
    (
        "A question begins with SELECT, as in SELECT * FROM orders",
        Said("查询以 SELECT 开头，例如 SELECT * FROM orders"),
    ),
    (
        "One question at a time: another one begins here",
        Said("一次只能执行一个查询：这里又开始了另一个"),
    ),
    (
        "The order is SELECT, FROM, WHERE, GROUP BY, HAVING, ORDER BY, LIMIT",
        Said("顺序为 SELECT、FROM、WHERE、GROUP BY、HAVING、ORDER BY、LIMIT"),
    ),
    ("“{found}” can't stand here", Said("“{found}”不能用在这里")),
    (
        "A comma or FROM is missing before “{found}”",
        Said("“{found}”之前缺少逗号或 FROM"),
    ),
    ("The name of a table is missing at the end", Said("末尾缺少表名")),
    (
        "The name of a table is missing before “{found}”",
        Said("“{found}”之前缺少表名"),
    ),
    (
        "“{name}” names another number of columns than its SELECT has, which is {n}",
        Said("“{name}”指定的列数与其 SELECT 的列数不同，后者为 {n}"),
    ),
    (
        "This SELECT has {n} columns, and the first one has {first}",
        Said("此 SELECT 有 {n} 列，而第一个有 {first} 列"),
    ),
    (
        "Behind UNION, ORDER BY takes a column of the answer. There are {names}",
        Said("在 UNION 之后，ORDER BY 只能使用结果中的列。现有：{names}"),
    ),
    (
        "A query that reads itself has no ORDER BY. Put it at the end of the question",
        Said("读取自身的查询不能有 ORDER BY。请把它放在整个查询的末尾"),
    ),
    (
        "This SELECT stands for one value, and it has {n} columns",
        Said("此 SELECT 代表一个值，但它有 {n} 列"),
    ),
    (
        "“{text}” is neither a number nor a name",
        Said("“{text}”既不是数字也不是名称"),
    ),
    (
        "A text stands between straight quotes, as in 'Berlin'",
        Said("文本要写在直引号中，例如 'Berlin'"),
    ),
    (
        "“{text}” stands for a value that is given later. Write the value itself",
        Said("“{text}”代表稍后给出的值。请直接写出该值"),
    ),
    ("“{text}” means nothing here", Said("“{text}”在这里没有意义")),
    (
        "What begins with {quote} here has no end",
        Said("这里以 {quote} 开头的内容没有结尾"),
    ),
    (
        "Its values are packed with {name}, which can't be read here",
        Said("其中的值用 {name} 压缩，无法在此读取"),
    ),
    (
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns",
        Said("内存不足，无法一次处理这么多。请用 SQL 查询更少的行或列"),
    ),
    (
        "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
        Said("当有程序打开此文件时，最新的更改可能在“{name}”中，而不会显示在这里"),
    ),
    (
        "“{word}” is a word of SQL. A name like that stands between \"…\"",
        Said("“{word}”是 SQL 的关键字。这样的名称要写在 \"…\" 中"),
    ),
    (
        "“{name}” reads itself. It has to be a SELECT that begins, UNION ALL, and one that goes on",
        Said("“{name}”读取自身。它必须由一个起始的 SELECT、UNION ALL 和一个继续的 SELECT 组成"),
    ),
    (
        "*, DISTINCT, ORDER BY and FILTER stand only in functions such as {example}",
        Said("*、DISTINCT、ORDER BY 和 FILTER 只能用在 {example} 这样的函数中"),
    ),
    (
        "HAVING needs a GROUP BY or a function such as {example}",
        Said("HAVING 需要 GROUP BY 或 {example} 这样的函数"),
    ),
];
