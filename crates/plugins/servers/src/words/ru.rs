//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("Вы не разрешили плагину обращаться к {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("Сервер не принимает этого пользователя и пароль"),
    ),
    ("This address doesn't speak WebDAV", Said("По этому адресу нет WebDAV")),
    ("The folder that it goes into isn't there", Said("Папки назначения нет")),
    (
        "It is locked on the server, as somebody has it open",
        Said("Заблокировано на сервере, так как у кого-то открыто"),
    ),
    (
        "The server wants a user and a password",
        Said("Сервер требует имя пользователя и пароль"),
    ),
    ("This server can't do that", Said("Этот сервер так не умеет")),
    (
        "The server didn't rename all that is in it",
        Said("Сервер переименовал не всё содержимое"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("Сервер удалил не всё содержимое"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("Сервер требует способ входа, которого в этом плагине нет"),
    ),
    ("Servers", Said("Серверы")),
    ("Download…", Said("Скачать…")),
    ("Rename…", Said("Переименовать…")),
    ("Copy a link…", Said("Скопировать ссылку…")),
    ("Delete…", Said("Удалить…")),
    ("New folder…", Said("Новая папка…")),
    ("All servers", Said("Все серверы")),
    ("Delete from “{name}”?", Said("Удалить с «{name}»?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("На большинстве серверов нет Корзины. Удалённое там не вернуть"),
    ),
    ("Files", Said("Файлы")),
    ("Folders", Said("Папки")),
    ("Size", Said("Размер")),
    ("Name", Said("Имя")),
    ("Delete for good", Said("Удалить навсегда")),
    ("Cancel", Said("Отмена")),
    ("“{name}”: {reason}", Said("«{name}»: {reason}")),
    ("Download to", Said("Скачать в")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} файл лежит в «{folder}»"),
            (Few, "{n} файла лежат в «{folder}»"),
            (Many, "{n} файлов лежат в «{folder}»"),
            (Other, "{n} файлов лежат в «{folder}»"),
        ]),
    ),
    ("Open the folder", Said("Открыть папку")),
    (
        "Fill in the server's name or address",
        Said("Укажите имя или адрес сервера"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("«{address}» не является именем сервера"),
    ),
    ("Fill in the address of the server", Said("Укажите адрес сервера")),
    (
        "“{address}” isn't the address of a server",
        Said("«{address}» не является адресом сервера"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Укажите имя пользователя и пароль ниже, а не в адресе"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "Пока {n} файл или папка"),
            (Few, "Пока {n} файла и папки"),
            (Many, "Пока {n} файлов и папок"),
            (Other, "Пока {n} файлов и папок"),
        ]),
    ),
    ("There is nothing in it.", Said("Здесь пусто.")),
    ("Find", Said("Найти")),
    ("A part of the name", Said("Часть имени")),
    ("Changed", Said("Изменённые")),
    ("Open", Said("Открыть")),
    ("Shown: {n} of {all}", Said("Показано: {n} из {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Введите пароль заново. Прежний был от другого сервера"),
    ),
    ("Change “{name}”", Said("Изменить «{name}»")),
    ("Add a server", Said("Добавить сервер")),
    ("Kind", Said("Вид")),
    ("Name in the list", Said("Имя в списке")),
    ("Empty: the one that it has itself", Said("Пусто: его собственное")),
    ("Save", Said("Сохранить")),
    ("Add", Said("Добавить")),
    ("Keep it anyway", Said("Всё равно сохранить")),
    (
        "Stays as it is while this is empty",
        Said("Не изменится, пока здесь пусто"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Для серверов Linux, веб-хостинга и NAS. Встроенный в Windows ssh входит с вашим ключом."),
    ),
    ("Server", Said("Сервер")),
    ("User", Said("Пользователь")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Пусто: как в ваших настройках SSH или как вас зовут здесь"),
    ),
    ("Port", Said("Порт")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Пусто: 22 или как в ваших настройках SSH"),
    ),
    ("Key file", Said("Файл ключа")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Пусто: ключи из вашей папки .ssh и из ssh-agent"),
    ),
    ("Folder to begin in", Said("Начальная папка")),
    ("Empty: your home folder", Said("Пусто: ваша домашняя папка")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "Нужен ключ, а не пароль. Если его ещё нет, выполните `ssh-keygen` в терминале. Затем добавьте строку из `.ssh\\id_ed25519.pub` в `~/.ssh/authorized_keys` на сервере. Ключ с парольной фразой должен быть в ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Для Nextcloud, ownCloud, NAS и других веб-серверов."),
    ),
    ("Address", Said("Адрес")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud показывает его в «Файлах», в настройках внизу слева"),
    ),
    ("Password", Said("Пароль")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("При двухфакторном входе создайте пароль приложения в настройках своей учётной записи"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Для Amazon S3, Cloudflare R2, Backblaze B2, MinIO и всех, кто работает так же."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("Часто называется endpoint. У Amazon в нём ваш регион, у Cloudflare ваша учётная запись"),
    ),
    ("Key ID", Said("ID ключа")),
    (
        "Empty: only what everybody may see",
        Said("Пусто: только то, что видно всем"),
    ),
    ("Secret key", Said("Секретный ключ")),
    ("Bucket", Said("Бакет")),
    (
        "Empty: all that the key can list",
        Said("Пусто: все, какие видны этому ключу"),
    ),
    (
        "The address is that of this bucket alone",
        Said("Это адрес только этого бакета"),
    ),
    ("Region", Said("Регион")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Пусто: тот, что в адресе, или тот, что назовёт служба"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("По http другие в той же сети могут прочесть отправленное. Используйте https, если он есть на сервере"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Ссылка скопирована. Тому, кто её откроет, нужно войти"),
    ),
    ("1 hour", Said("1 час")),
    ("1 day", Said("1 день")),
    ("7 days", Said("7 дней")),
    ("A link to “{name}”", Said("Ссылка на «{name}»")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("По ней можно скачать файл без ключа, пока не истечёт срок."),
    ),
    ("It holds for", Said("Действует")),
    ("Copy", Said("Копировать")),
    ("The link is copied", Said("Ссылка скопирована")),
    ("Your servers", Said("Ваши серверы")),
    ("In your SSH settings", Said("В ваших настройках SSH")),
    ("Change…", Said("Изменить…")),
    ("Remove…", Said("Удалить…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("Серверов ещё нет. Добавьте сервер с SFTP, WebDAV или S3, чтобы видеть здесь его файлы."),
    ),
    ("Add a server…", Said("Добавить сервер…")),
    ("Remove “{name}”?", Said("Убрать «{name}»?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("Он исчезнет из этого списка вместе с паролем или ключом. На самом сервере ничего не изменится."),
    ),
    ("Remove", Said("Удалить")),
    ("Back", Said("Назад")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("Такой файл здесь не показать. Скачайте его, чтобы открыть"),
    ),
    ("This is its beginning.", Said("Это его начало.")),
    ("New folder in “{folder}”", Said("Новая папка в «{folder}»")),
    ("Make it", Said("Создать")),
    ("Rename “{name}”", Said("Переименовать «{name}»")),
    ("Rename", Said("Переименовать")),
    (
        "{n} files so far",
        Counted(&[
            (One, "Пока {n} файл"),
            (Few, "Пока {n} файла"),
            (Many, "Пока {n} файлов"),
            (Other, "Пока {n} файлов"),
        ]),
    ),
    ("Fill in a name", Said("Введите имя")),
    ("A name can't have a “/” in it", Said("Имя не может содержать «/»")),
    (
        "A name can't be only dots",
        Said("Имя не может состоять из одних точек"),
    ),
    ("Send to a server", Said("Отправить на сервер")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "Отправлен {n} файл на «{server}»"),
            (Few, "Отправлено {n} файла на «{server}»"),
            (Many, "Отправлено {n} файлов на «{server}»"),
            (Other, "Отправлено {n} файлов на «{server}»"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "{n} файл там уже был"),
            (Few, "{n} файла там уже были"),
            (Many, "{n} файлов там уже были"),
            (Other, "{n} файлов там уже были"),
        ]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("«{name}» отправится в папку, которая здесь открыта."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} элемент отправится в папку, которая здесь открыта."),
            (Few, "{n} элемента отправятся в папку, которая здесь открыта."),
            (Many, "{n} элементов отправятся в папку, которая здесь открыта."),
            (Other, "{n} элементов отправятся в папку, которая здесь открыта."),
        ]),
    ),
    ("Keep both", Said("Оставить оба")),
    ("Replace", Said("Заменить")),
    ("Skip", Said("Пропустить")),
    ("Send to “{name}”", Said("Отправить на «{name}»")),
    ("When a name is taken", Said("Если имя занято")),
    ("Send here", Said("Отправить сюда")),
    ("Not all is there yet", Said("Ещё не всё на месте")),
    (
        "Files that are done: {n} of {all}.",
        Said("Готовые файлы: {n} из {all}."),
    ),
    ("What is wrong", Said("Что не так")),
    ("Try the rest again", Said("Повторить остальное")),
    ("Is it still the right server?", Said("Это всё ещё тот сервер?")),
    ("Is it the right server?", Said("Это тот сервер?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "«{name}» показывает другой ключ, чем раньше. Либо его настроили заново, либо вместо него отвечает кто-то другой. Прежде чем продолжить, спросите того, кто им управляет",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Этот компьютер видит «{name}» впервые. Ключ, которым он подтверждает, что это он:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Сравните его с тем, что скажет тот, кто управляет сервером. На самом сервере его ключи покажет эта команда: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Принять новый ключ")),
    ("It is the right one", Said("Это тот самый")),
    (
        "There is no such file or folder on the server",
        Said("На сервере нет такого файла или папки"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("Сервер не разрешает вам это сделать"),
    ),
    (
        "There is something with this name already",
        Said("Что-то с таким именем уже есть"),
    ),
    (
        "There is no room left on the server",
        Said("На сервере не осталось места"),
    ),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint не позволяет плагину записывать файлы этого типа, так как они могут быть программами"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Его нельзя запросить, так как часть его пути состоит из одних точек"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("Файлы больше {size} нельзя отправить в S3"),
    ),
    (
        "This key isn't allowed to do that",
        Said("Этому ключу это не разрешено"),
    ),
    ("There is no bucket with this name", Said("Бакета с таким именем нет")),
    (
        "The service doesn't know this key ID",
        Said("Служба не знает этот ID ключа"),
    ),
    ("The secret key is wrong", Said("Секретный ключ неверен")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("Часы этого компьютера идут неверно. Установите точное время: служба сравнивает его со своим"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Он в архиве. Сначала восстановите его в самой службе"),
    ),
    (
        "The service didn't do it: {words}",
        Said("Служба этого не сделала: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Этот бакет находится в регионе {region}. Используйте адрес этого региона"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Этот ключ не может показать список бакетов. Укажите имя своего"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("Это адрес одного бакета. Укажите и его имя"),
    ),
    ("This address doesn't speak S3", Said("По этому адресу нет S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3 не меняет имя файла больше 5 ГБ"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("Новый файл не удаётся туда поместить. Старый теперь называется «{name}»"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("Новый файл на месте. Старый удалить не удаётся, теперь он называется «{name}»"),
    ),
    ("The server's answer is broken", Said("Ответ сервера повреждён")),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("Сервер пишет «{text}» вместо ответа по SFTP. Часто это делает команда в его .bashrc"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("Сервер этого не сделал и не говорит почему"),
    ),
    (
        "The server didn't do it: {words}",
        Said("Сервер этого не сделал: {words}"),
    ),
    ("The server doesn't speak SFTP", Said("Сервер не поддерживает SFTP")),
    ("The server has hung up", Said("Сервер разорвал соединение")),
    (
        "The server shows another key than before",
        Said("Сервер показывает другой ключ, чем раньше"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Этот компьютер ещё не знает сервер"),
    ),
    ("There is no key at {path}", Said("По пути {path} нет ключа")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("Другие могут прочесть ваш файл ключа, поэтому ssh его не использует. Оставьте доступ только себе"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "Сервер не принимает ни один из ваших ключей. Открытый ключ должен быть там в ~/.ssh/authorized_keys. Если у вашего есть парольная фраза, сначала добавьте его в ssh-agent",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("Сервера с именем «{host}» нет"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("Сервер не принимает там SSH. Верен ли порт?"),
    ),
    ("The server doesn't answer", Said("Сервер не отвечает")),
    ("The server has no SFTP", Said("На сервере нет SFTP")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "Этому ssh нельзя передать ключ сервера. Один раз выполните «{command}» в терминале, подтвердите ключ и попробуйте здесь снова",
        ),
    ),
    ("ssh can't connect: {words}", Said("ssh не может подключиться: {words}")),
    (
        "The server doesn't show its key",
        Said("Сервер не показывает свой ключ"),
    ),
    (
        "It is a link to another folder. Choose that one itself",
        Said("Это ссылка на другую папку. Выберите саму эту папку"),
    ),
    ("{done} of {all}: {name}", Said("{done} из {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("Сервер не принимает такие большие файлы"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("Сервер направляет на {address}. Попробуйте этот адрес"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("Сервер этого не понимает. Возможно, там он принимает только https"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("Сервер этого не сделал. Его ответ: {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("Ответ сервера не удаётся прочесть"),
    ),
];
