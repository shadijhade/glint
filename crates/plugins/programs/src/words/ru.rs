//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("Из других мест")),
    ("installed", Said("установлено")),
    ("Install", Said("Установить")),
    (
        "Install {n} programs",
        Counted(&[
            (One, "Установить {n} программу"),
            (Few, "Установить {n} программы"),
            (Many, "Установить {n} программ"),
            (Other, "Установить {n} программ"),
        ]),
    ),
    ("Where to save the list", Said("Куда сохранить список")),
    ("Writing the list", Said("Запись списка")),
    ("“{file}” is in “{folder}”", Said("«{file}» лежит в «{folder}»")),
    ("The folder with the list", Said("Папка со списком")),
    (
        "There is no list of programs in “{folder}”",
        Said("В «{folder}» нет списка программ"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said(
            "Сохраните список своих программ, перенесите его на другой компьютер и установите их там с этой страницы.",
        ),
    ),
    ("Save the list…", Said("Сохранить список…")),
    ("Open a list…", Said("Открыть список…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Некоторые из них из Scoop, а его на этом компьютере нет. Сначала установите его с scoop.sh"),
    ),
    ("Program", Said("Программа")),
    ("From", Said("Откуда")),
    ("Asking what is installed", Said("Выясняем, что установлено")),
    ("Find", Said("Найти")),
    ("A part of the name", Said("Часть имени")),
    ("Version", Said("Версия")),
    ("{n} of {all} programs", Said("Программы: {n} из {all}")),
    ("Show more", Said("Показать ещё")),
    ("Remove…", Said("Удалить…")),
    ("Programs of winget.json", Said("Программы winget.json")),
    ("Programs of Scoop.json", Said("Программы Scoop.json")),
    (
        "Asking {manager} about “{name}”",
        Said("Спрашиваем {manager} о «{name}»"),
    ),
    ("On this PC", Said("На этом компьютере")),
    ("Folder", Said("Папка")),
    ("What is new", Said("Что нового")),
    ("Back", Said("Назад")),
    ("Update", Said("Обновить")),
    ("Don't skip it any more", Said("Больше не пропускать")),
    ("Skip this one", Said("Пропустить эту версию")),
    ("Remove “{name}”", Said("Удалить «{name}»")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("Scoop удаляет папку программы. Её настройки остаются до следующей установки."),
    ),
    ("Remove its settings, too", Said("Удалить и настройки")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("Windows удалит её вместе со всем, что она сохранила для себя."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said(
            "Это делает её собственный деинсталлятор, он может о чём-то спросить. То, что она сохранила, часто остаётся.",
        ),
    ),
    ("Remove", Said("Удалить")),
    ("Looking for “{words}”", Said("Поиск «{words}»")),
    ("Scoop is still looking", Said("Scoop ещё ищет")),
    (
        "Nothing was found for “{words}”",
        Said("По запросу «{words}» ничего не найдено"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Есть и другие. С ещё одним словом их будет меньше."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Программы, которые стоит иметь. Они бесплатны, а их код открыт."),
    ),
    ("What it is for", Said("Для чего")),
    ("Look for", Said("Искать")),
    ("A name, or what it is for", Said("Имя или назначение")),
    ("Search", Said("Искать")),
    ("Clear", Said("Очистить")),
    ("Updates", Said("Обновления")),
    ("Installed", Said("Установленные")),
    ("Get more", Said("Найти ещё")),
    ("Take along", Said("Взять с собой")),
    ("Programs", Said("Программы")),
    ("Show", Said("Показать")),
    ("winget isn't on this PC", Said("На этом компьютере нет winget")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said("Он входит в «App Installer» из [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)."),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Этот winget устарел и обрезает длинные имена, поэтому части программ нет. Обновите «App Installer» в Microsoft Store",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("У источников winget есть условия. Пока вы их не примете, он ничего не сообщит"),
    ),
    ("I agree", Said("Принимаю")),
    (
        "Its own installer failed, with the code {code}",
        Said("Её собственный установщик завершился с ошибкой {code}"),
    ),
    ("It didn't say why", Said("Причина не названа")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("Списки программ Scoop устарели, поэтому новых версий в них может не быть"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("Scoop не удалось проверить наличие новых списков программ, поэтому новых версий здесь может не быть"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("Scoop не сообщает, что у него есть: {reason}"),
    ),
    ("Looking for newer versions", Said("Поиск новых версий")),
    ("Get new lists", Said("Получить новые списки")),
    ("Newest", Said("Новейшая")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Откройте программу, чтобы узнать, что в ней нового, или пропустить её."),
    ),
    ("Everything is up to date", Said("Всё обновлено")),
    ("Look again", Said("Искать снова")),
    (
        "Update {n} programs",
        Counted(&[
            (One, "Обновить {n} программу"),
            (Few, "Обновить {n} программы"),
            (Many, "Обновить {n} программ"),
            (Other, "Обновить {n} программ"),
        ]),
    ),
    ("Update to {version}", Said("Обновить до {version}")),
    ("Add this bucket to Scoop", Said("Добавить этот bucket в Scoop")),
    ("All is done", Said("Всё готово")),
    ("{done} of {all} are done", Said("Готово: {done} из {all}")),
    ("What", Said("Что")),
    ("State", Said("Состояние")),
    ("What came of it", Said("Результат")),
    ("What was written for {name}", Said("Что было выведено для {name}")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said("Не закрывайте эту страницу, пока всё не будет готово. Windows может попросить вашего разрешения."),
    ),
    ("waits", Said("ожидает")),
    ("under way", Said("выполняется")),
    ("done", Said("готово")),
    ("failed", Said("не удалось")),
    ("not begun", Said("не начато")),
    ("Stop after this one", Said("Остановиться после этой")),
    ("Agree to the terms and try again", Said("Принять условия и повторить")),
    ("Try the rest again", Said("Повторить остальное")),
    ("Newest version", Said("Новейшая версия")),
    ("Publisher", Said("Издатель")),
    ("License", Said("Лицензия")),
    ("Released", Said("Дата выпуска")),
    ("Home page", Said("Домашняя страница")),
    ("Help", Said("Справка")),
    ("Privacy", Said("Конфиденциальность")),
    ("Newer versions", Said("Новые версии")),
    (
        "The version on this PC isn't known",
        Said("Версия на этом компьютере неизвестна"),
    ),
    ("These update themselves", Said("Эти обновляются сами")),
    ("Skipped", Said("Пропущенные")),
    (
        "Windows asked for permission, and the answer was no",
        Said("Windows запросила разрешение, и в нём было отказано"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Этот winget слишком старый. Обновите «App Installer» в Microsoft Store"),
    ),
    ("It was stopped", Said("Остановлено")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("Не удалось скачать. Проверьте подключение и повторите попытку"),
    ),
    ("It has nothing for this PC", Said("Для этого компьютера ничего нет")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said("Скачано не то, что объявил издатель, поэтому файл не был открыт. Повторите попытку через несколько дней"),
    ),
    ("winget doesn't know it any more", Said("winget её больше не знает")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "winget знает несколько программ с таким именем. Сделайте это в параметрах Windows, в разделе «Установленные приложения»",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("Нужны права администратора. Сделайте это в терминале, запущенном от имени администратора"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("На этом компьютере запрещены программы из Microsoft Store"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("Microsoft Store не удалось её установить"),
    ),
    (
        "Nothing newer fits this PC",
        Said("Для этого компьютера нет ничего новее"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("Проверка Windows на вредоносные файлы её отклонила"),
    ),
    (
        "The download was cut off. Try again",
        Said("Скачивание прервалось. Повторите попытку"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said(
            "Она не сообщает, как её удалить. Сделайте это в параметрах Windows, в разделе «Установленные приложения»",
        ),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Этот компьютер это запрещает. Обратитесь к тому, кто им управляет"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("У неё есть условия, которые нужно сначала принять"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("winget не может связаться со своими источниками. Проверьте подключение и повторите попытку"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("Доступное не новее того, что уже есть"),
    ),
    (
        "Nobody knows which version is here",
        Said("Неизвестно, какая версия здесь установлена"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("Не удалось разместить её файлы"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Её нельзя установить от имени администратора. Запустите Glint как обычно и повторите попытку"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said("Не удалось удалить её файлы. Закройте то, что их использует, и повторите попытку"),
    ),
    ("It is installed already", Said("Уже установлена")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("winget велено сохранять эту версию. Отменить это можно в терминале командой «winget pin remove»"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("Microsoft Store занят. Повторите попытку позже"),
    ),
    (
        "The download was empty. Try again later",
        Said("Скачанный файл пуст. Повторите попытку позже"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said("Новая версия устанавливается иначе. Сначала удалите старую, затем установите новую"),
    ),
    (
        "It is running. Close it, then try again",
        Said("Она запущена. Закройте её и повторите попытку"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Идёт другая установка. Повторите попытку, когда она закончится"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Один из её файлов используется. Закройте то, что его использует, и повторите попытку"),
    ),
    (
        "It needs another program that isn't here",
        Said("Ей нужна другая программа, которой здесь нет"),
    ),
    ("The disk is full", Said("Диск заполнен")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("Недостаточно памяти. Закройте несколько программ и повторите попытку"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("Её установщику нужен интернет. Проверьте подключение и повторите попытку"),
    ),
    (
        "Restart Windows to finish it",
        Said("Перезагрузите Windows, чтобы завершить"),
    ),
    (
        "Restart Windows first, then try again",
        Said("Сначала перезагрузите Windows, затем повторите попытку"),
    ),
    (
        "Windows restarts to finish it",
        Said("Windows перезагрузится, чтобы завершить"),
    ),
    ("It was cancelled", Said("Отменено")),
    (
        "Another version of it is here already",
        Said("Здесь уже есть другая её версия"),
    ),
    (
        "A newer version of it is here already",
        Said("Здесь уже есть более новая её версия"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("Не удалось установить то, что ей нужно"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Её использует другая программа. Закройте ту программу и повторите попытку"),
    ),
    (
        "It doesn't run on this Windows",
        Said("Она не работает в этой версии Windows"),
    ),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("Её нельзя обновить. Сначала удалите её, затем установите заново"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Она установлена для всех пользователей, поэтому нужны права администратора. Сделайте это в терминале, запущенном от имени администратора",
        ),
    ),
    ("Scoop doesn't know it any more", Said("Scoop её больше не знает")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("Для этого Scoop нужен Git. Сначала установите с его помощью Git"),
    ),
    ("It isn't installed any more", Said("Она больше не установлена")),
    ("Web and mail", Said("Интернет и почта")),
    ("Reading and writing", Said("Чтение и тексты")),
    ("Pictures", Said("Изображения")),
    ("Music and video", Said("Музыка и видео")),
    ("Files and disks", Said("Файлы и диски")),
    ("Passwords and privacy", Said("Пароли и конфиденциальность")),
    ("Windows itself", Said("Сама Windows")),
    ("Learning and code", Said("Учёба и код")),
    ("Browser", Said("Браузер")),
    ("Mail, calendar and contacts", Said("Почта, календарь и контакты")),
    (
        "Private messages, with your phone",
        Said("Личные сообщения вместе с телефоном"),
    ),
    ("Documents, tables and slides", Said("Документы, таблицы и презентации")),
    (
        "Small and fast reader for PDF and e-books",
        Said("Небольшая быстрая читалка PDF и электронных книг"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("Библиотека электронных книг, умеет их преобразовывать"),
    ),
    ("Notes, on the phone too", Said("Заметки, в том числе на телефоне")),
    (
        "Text editor for code and very long files",
        Said("Текстовый редактор для кода и очень длинных файлов"),
    ),
    (
        "Edits photos and other pictures",
        Said("Правит фотографии и другие изображения"),
    ),
    ("Develops raw photos", Said("Проявляет RAW-снимки")),
    ("Painting", Said("Живопись")),
    (
        "Drawings and logos that can have any size",
        Said("Рисунки и логотипы любого размера"),
    ),
    ("Models and films in 3D", Said("Модели и фильмы в 3D")),
    (
        "Takes pictures and films of the screen",
        Said("Снимает экран: снимки и видео"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Воспроизводит почти любые видео и звук"),
    ),
    ("Makes videos smaller", Said("Уменьшает размер видео")),
    ("Cuts videos", Said("Монтирует видео")),
    (
        "Records and streams the screen and cameras",
        Said("Записывает и транслирует экран и камеры"),
    ),
    ("Records and cuts sound", Said("Записывает и обрезает звук")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Упаковывает и распаковывает архивы любых видов"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Отправляет файлы на телефоны и компьютеры поблизости"),
    ),
    ("Downloads torrents", Said("Скачивает торренты")),
    ("Shows what fills a disk", Said("Показывает, чем занят диск")),
    ("Tells how healthy a disk is", Said("Сообщает о состоянии диска")),
    (
        "Makes USB sticks that a PC can start from",
        Said("Делает загрузочные USB-накопители"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Хранит пароли в вашем собственном файле"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Хранит пароли для всех ваших устройств"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Защищает диски и папки паролем"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Небольшие помощники: раскладки окон, пипетка, другие клавиши"),
    ),
    ("Keys and scripts of your own", Said("Собственные клавиши и скрипты")),
    ("Remembers all that you copied", Said("Помнит всё, что вы копировали")),
    (
        "Learns with cards, a few each day",
        Said("Учёба по карточкам, понемногу каждый день"),
    ),
    (
        "Keeps every version of your code",
        Said("Хранит каждую версию вашего кода"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Редактор кода, как VS Code, но без отправки данных в Microsoft"),
    ),
];
