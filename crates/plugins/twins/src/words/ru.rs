//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("«{name}» лишь ведёт в другую папку. Выберите её"),
    ),
    ("Looking for pictures", Said("Поиск изображений")),
    (
        "{n} pictures so far",
        Counted(&[
            (One, "Пока {n} изображение"),
            (Few, "Пока {n} изображения"),
            (Many, "Пока {n} изображений"),
            (Other, "Пока {n} изображений"),
        ]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("Похожие изображения в «{name}»"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("Похожие изображения в папках ({n})"),
    ),
    ("No two pictures look alike", Said("Похожих изображений нет")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Сравнены только первые изображения ({n}). Выберите папку, где их меньше"),
    ),
    ("Pictures", Said("Изображения")),
    ("Less good ones", Said("Те, что похуже")),
    ("Space they take", Said("Занимают места")),
    ("How alike", Said("Степень сходства")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said("От 95% это обычно тот же снимок другого размера или качества. Ниже попадаются и другие кадры серии"),
    ),
    ("Look again", Said("Искать снова")),
    ("Best, {width} × {height}", Said("Лучшее, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("Сходство {like}%, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. Изображений: {n}")),
    ("Keep only this one", Said("Оставить только этот файл")),
    ("Page {page} of {n}", Said("Страница {page} из {n}")),
    ("Back", Said("Назад")),
    ("Next", Said("Далее")),
    ("Name", Said("Имя")),
    ("Folder", Said("Папка")),
    ("Pixels", Said("Пиксели")),
    ("Size", Said("Размер")),
    ("Changed", Said("Изменено")),
    ("Recycle it", Said("В Корзину")),
    ("“{one}” and “{other}”", Said("«{one}» и «{other}»")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("«{one}» и «{other}», одно поверх другого"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("Папка для сравнения с «{name}»"),
    ),
    ("Compare “{name}”", Said("Сравнить «{name}»")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("С какой папкой? Она может быть на другом диске, например в резервной копии."),
    ),
    ("Pick the other folder…", Said("Выбрать другую папку…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Одна из этих папок лежит внутри другой. Выберите две отдельные"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("Это одна и та же папка, к которой ведут два пути"),
    ),
    (
        "{n} files so far",
        Counted(&[
            (One, "Пока {n} файл"),
            (Few, "Пока {n} файла"),
            (Many, "Пока {n} файлов"),
            (Other, "Пока {n} файлов"),
        ]),
    ),
    ("Only in “{name}”: {n}", Said("Только в «{name}»: {n}")),
    ("Different: {n}", Said("Отличаются: {n}")),
    ("Elsewhere: {n}", Said("В другом месте: {n}")),
    ("Both have the same files", Said("В обеих одни и те же файлы")),
    ("Files that are the same", Said("Одинаковых файлов")),
    ("Show", Said("Показать")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Файлы с одинаковыми именем, размером и датой считаются одинаковыми."),
    ),
    ("Compare every byte", Said("Сравнить каждый байт")),
    ("Of these elsewhere", Said("Из них в другом месте")),
    ("Files", Said("Файлы")),
    ("In", Said("Где")),
    ("Age", Said("Давность")),
    ("Newer", Said("Новее")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "Копировать {n} файл ({size}) в «{name}»"),
            (Few, "Копировать {n} файла ({size}) в «{name}»"),
            (Many, "Копировать {n} файлов ({size}) в «{name}»"),
            (Other, "Копировать {n} файлов ({size}) в «{name}»"),
        ]),
    ),
    ("All files", Said("Все файлы")),
    ("Videos", Said("Видео")),
    ("Sound", Said("Звук")),
    ("Documents", Said("Документы")),
    ("Other types", Said("Другие типы")),
    ("Look for", Said("Искать")),
    ("Types", Said("Типы")),
    ("Any size", Said("Любой размер")),
    ("At least", Said("Не меньше")),
    ("Folders to skip", Said("Пропускать папки")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (One, "В {n} группе отмечены все файлы, от «{name}» ничего не останется"),
            (
                Few,
                "В {n} группах отмечены все файлы, от «{name}» и других ничего не останется",
            ),
            (
                Many,
                "В {n} группах отмечены все файлы, от «{name}» и других ничего не останется",
            ),
            (
                Other,
                "В {n} группах отмечены все файлы, от «{name}» и других ничего не останется",
            ),
        ]),
    ),
    ("Recycle the last ones, too", Said("Убрать в Корзину и последние")),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "Убрать {n} файл в Корзину и освободить {size}"),
            (Few, "Убрать {n} файла в Корзину и освободить {size}"),
            (Many, "Убрать {n} файлов в Корзину и освободить {size}"),
            (Other, "Убрать {n} файлов в Корзину и освободить {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "Убрать {n} файл в Корзину"),
            (Few, "Убрать {n} файла в Корзину"),
            (Many, "Убрать {n} файлов в Корзину"),
            (Other, "Убрать {n} файлов в Корзину"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("В Корзине {size}. Место освободится, когда вы её очистите"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "{n} файл изменился после сравнения («{name}»), он остаётся"),
            (
                Few,
                "{n} файла изменились после сравнения, например «{name}». Они остаются",
            ),
            (
                Many,
                "{n} файлов изменились после сравнения, например «{name}». Они остаются",
            ),
            (
                Other,
                "{n} файлов изменились после сравнения, например «{name}». Они остаются",
            ),
        ]),
    ),
    ("The oldest", Said("Самый старый")),
    ("The newest", Said("Самый новый")),
    ("The one with the shortest path", Said("С самым коротким путём")),
    ("The one in a folder", Said("Тот, что в определённой папке")),
    ("Keep", Said("Оставить")),
    (
        "Where none is in it, the oldest is kept",
        Said("Если там нет ни одного, остаётся самый старый"),
    ),
    ("Stop looking", Said("Прекратить поиск")),
    (
        "It was stopped before it had seen everything",
        Said("Остановлено до того, как всё было просмотрено"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "Только в облаке {n} файл («{name}»). Сохраните его на этом компьютере, чтобы сравнить",
            ),
            (
                Few,
                "{n} файла есть только в облаке, например «{name}». Сохраните их на этом компьютере, чтобы сравнить",
            ),
            (
                Many,
                "{n} файлов есть только в облаке, например «{name}». Сохраните их на этом компьютере, чтобы сравнить",
            ),
            (
                Other,
                "{n} файлов есть только в облаке, например «{name}». Сохраните их на этом компьютере, чтобы сравнить",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "Не читается {n} элемент («{name}»)"),
            (Few, "Не читаются {n} элемента, например «{name}»"),
            (Many, "Не читаются {n} элементов, например «{name}»"),
            (Other, "Не читаются {n} элементов, например «{name}»"),
        ]),
    ),
    ("Looking for files", Said("Поиск файлов")),
    ("Twins in “{name}”", Said("Повторяющиеся файлы в «{name}»")),
    ("Twins in {n} folders", Said("Повторяющиеся файлы в папках ({n})")),
    ("No two files are the same", Said("Одинаковых файлов нет")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Сравнены только первые файлы ({n}). Ищите файлы одного вида или покрупнее"),
    ),
    ("Copies", Said("Копии")),
    ("{number}. {n} files of {size}", Said("{number}. Файлов по {size}: {n}")),
];
