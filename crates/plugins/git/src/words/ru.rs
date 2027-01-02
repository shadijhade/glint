//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Git didn't switch", Said("Git не переключил ветку")),
    (
        "The folder has the files of “{name}” now",
        Said("Теперь в папке файлы ветки «{name}»"),
    ),
    ("There is no new branch", Said("Новая ветка не создана")),
    (
        "“{name}” is there, and what you commit goes into it",
        Said("Ветка «{name}» создана, и ваши коммиты попадают в неё"),
    ),
    ("The branch is still there", Said("Ветка всё ещё на месте")),
    (
        "“{name}” is deleted. Its last commit was {commit}",
        Said("Ветка «{name}» удалена. Её последний коммит — {commit}"),
    ),
    ("The fetch didn't go through", Said("Не удалось выполнить fetch")),
    (
        "This is how it is on the server now",
        Said("Вот как сейчас обстоят дела на сервере"),
    ),
    ("There is nothing to pull", Said("Получать нечего")),
    (
        "Here and on the server there are commits that the other side hasn't. Join them in a terminal: “git pull --no-rebase” makes a merge, and “git pull --rebase” puts yours after theirs",
        Said(
            "Здесь и на сервере есть коммиты, которых нет на другой стороне. Соедините их в терминале: «git pull --no-rebase» сделает слияние, а «git pull --rebase» поставит ваши после остальных",
        ),
    ),
    ("The pull didn't go through", Said("Не удалось получить коммиты")),
    (
        "{n} commits are pulled",
        Counted(&[
            (One, "Получен {n} коммит"),
            (Few, "Получено {n} коммита"),
            (Many, "Получено {n} коммитов"),
            (Other, "Получено {n} коммитов"),
        ]),
    ),
    ("“{branch}” is pushed", Said("Ветка «{branch}» отправлена")),
    (
        "The server has commits that aren't here. Pull them first, in “Branches…”, and then push again",
        Said("На сервере есть коммиты, которых здесь нет. Сначала получите их в «Ветки…», а затем отправьте снова"),
    ),
    ("The push didn't go through", Said("Не удалось отправить")),
    (
        "Only the ends of lines are different: spaces, or line breaks",
        Said("Различаются только концы строк: пробелы или переводы строк"),
    ),
    (
        "It isn't a text that Git can read line by line",
        Said("Это не текст, который Git может читать построчно"),
    ),
    (
        "All that is in it comes from one side or the other",
        Said("Всё в нём взято с одной или с другой стороны"),
    ),
    ("No line in it is different", Said("Ни одна строка не отличается")),
    ("It is empty", Said("Он пуст")),
    ("“{path}” before and after", Said("«{path}» до и после")),
    ("It gave no reason", Said("Причина не указана")),
    (
        "Git isn't on this PC. Get it from git-scm.com",
        Said("На этом компьютере нет Git. Скачайте его с git-scm.com"),
    ),
    (
        "Git doesn't trust this folder, as it belongs to another account. If you do, run: {command}",
        Said(
            "Git не доверяет этой папке: она принадлежит другой учётной записи. Если вы ей доверяете, выполните: {command}",
        ),
    ),
    ("This is in no Git repository", Said("Это не в репозитории Git")),
    (
        "Another Git is at work in this repository. Try again when it is done. If there is none, delete “{path}”",
        Said(
            "В этом репозитории сейчас работает другой Git. Повторите, когда он закончит. Если его нет, удалите «{path}»",
        ),
    ),
    (
        "Git doesn't know your name and address yet. Tell it in a terminal: {name}, and then {address}",
        Said("Git ещё не знает вашего имени и адреса. Сообщите их ему в терминале: {name}, а затем {address}"),
    ),
    (
        "This Git is too old. Get a new one from git-scm.com",
        Said("Этот Git слишком старый. Скачайте новый с git-scm.com"),
    ),
    ("Git ended with the code {code}", Said("Git завершился с кодом {code}")),
    ("conflict", Said("конфликт")),
    ("In conflict: {kind}", Said("Конфликт: {kind}")),
    ("new", Said("новый")),
    ("No commit has it yet", Said("Его ещё нет ни в одном коммите")),
    (
        "Staged in part. The rest has changed since",
        Said("Частично в индексе. Остальное изменилось позже"),
    ),
    (
        "Changed since the last commit",
        Said("Изменён после последнего коммита"),
    ),
    ("changed", Said("изменён")),
    ("renamed", Said("переименован")),
    (
        "Staged. It was called “{name}”",
        Said("В индексе. Раньше назывался «{name}»"),
    ),
    ("staged", Said("в индексе")),
    ("Goes into the next commit", Said("Войдёт в следующий коммит")),
    ("No branch is checked out", Said("Текущей ветки нет")),
    ("There is no commit yet", Said("Коммитов ещё нет")),
    (
        "This folder is new: no commit has it yet",
        Said("Эта папка новая: её ещё нет ни в одном коммите"),
    ),
    (
        "{n} commits to push",
        Counted(&[
            (One, "{n} коммит к отправке"),
            (Few, "{n} коммита к отправке"),
            (Many, "{n} коммитов к отправке"),
            (Other, "{n} коммитов к отправке"),
        ]),
    ),
    (
        "{n} commits to pull",
        Counted(&[
            (One, "{n} коммит к получению"),
            (Few, "{n} коммита к получению"),
            (Many, "{n} коммитов к получению"),
            (Other, "{n} коммитов к получению"),
        ]),
    ),
    (
        "As “{branch}” was at the last fetch",
        Said("Как «{branch}» при последнем fetch"),
    ),
    (
        "This branch follows none on a server",
        Said("Эта ветка не следит ни за одной на сервере"),
    ),
    (
        "This line isn't in a commit yet",
        Said("Этой строки ещё нет ни в одном коммите"),
    ),
    ("It was empty before that", Said("До этого он был пуст")),
    (
        "Who wrote “{name}” before {commit}",
        Said("Кто написал «{name}» до {commit}"),
    ),
    ("Who wrote “{name}”", Said("Кто написал «{name}»")),
    ("Line", Said("Строка")),
    ("Text", Said("Текст")),
    ("Show the commit", Said("Показать коммит")),
    (
        "Show the file before this commit",
        Said("Показать файл до этого коммита"),
    ),
    ("Copy the commit's ID", Said("Скопировать ID коммита")),
    ("Show the lines before", Said("Показать предыдущие строки")),
    ("Show the lines after", Said("Показать следующие строки")),
    ("Back", Said("Назад")),
    ("Not in a commit yet", Said("Ещё не в коммите")),
    ("{title}, by {who} on {date}", Said("{title}, {who}, {date}")),
    ("History of “{name}”", Said("История «{name}»")),
    ("Switch to it", Said("Переключиться на неё")),
    ("Delete", Said("Удалить")),
    ("Branches", Said("Ветки")),
    ("Fetch", Said("Fetch")),
    ("Pull", Said("Получить")),
    ("Push", Said("Отправить")),
    ("New branch…", Said("Новая ветка…")),
    ("the commit that is checked out", Said("текущий коммит")),
    ("New branch", Said("Новая ветка")),
    ("Name", Said("Имя")),
    ("Begins at", Said("Начинается с")),
    ("Make it and switch to it", Said("Создать и переключиться")),
    (
        "There is no commit yet. The first one begins the branch “{branch}”",
        Said("Коммитов ещё нет. С первого начнётся ветка «{branch}»"),
    ),
    (
        "No branch is checked out: the folder has the files of commit {commit}. Switch to a branch, or make one that begins there",
        Said(
            "Текущей ветки нет: в папке файлы коммита {commit}. Переключитесь на ветку или создайте такую, которая начинается с него",
        ),
    ),
    ("Branch", Said("Ветка")),
    ("State", Said("Состояние")),
    ("On the server", Said("На сервере")),
    ("Last commit", Said("Последний коммит")),
    ("By", Said("Автор")),
    ("When", Said("Когда")),
    ("On this PC", Said("На этом компьютере")),
    ("Only on the server", Said("Только на сервере")),
    ("current", Said("текущая")),
    ("merged", Said("слита")),
    ("not there", Said("её там нет")),
    ("not there any more", Said("её там больше нет")),
    (
        "{ahead} to push, {behind} to pull",
        Said("{ahead} к отправке, {behind} к получению"),
    ),
    ("{n} to push", Said("{n} к отправке")),
    ("{n} to pull", Said("{n} к получению")),
    ("the same", Said("без различий")),
    (
        "It is as it was in the last commit",
        Said("Он такой же, как в последнем коммите"),
    ),
    (
        "Git ignores it, so no commit has it",
        Said("Git игнорирует его, поэтому его нет ни в одном коммите"),
    ),
    ("All since the last commit", Said("Всё после последнего коммита")),
    ("What is staged", Said("То, что в индексе")),
    ("What isn't staged", Said("То, чего нет в индексе")),
    (
        "Changes in {n} files",
        Counted(&[
            (One, "Изменения в {n} файле"),
            (Few, "Изменения в {n} файлах"),
            (Many, "Изменения в {n} файлах"),
            (Other, "Изменения в {n} файлах"),
        ]),
    ),
    ("Changes in “{name}”", Said("Изменения в «{name}»")),
    ("File", Said("Файл")),
    ("Change", Said("Изменение")),
    ("Show its history", Said("Показать его историю")),
    ("It was called “{path}” before", Said("Раньше он назывался «{path}»")),
    ("Show", Said("Показать")),
    ("staged in part", Said("частично в индексе")),
    ("unchanged", Said("без изменений")),
    ("ignored", Said("игнорируется")),
    (
        "Nothing has changed here since the last commit",
        Said("Здесь ничего не изменилось после последнего коммита"),
    ),
    (
        "Open a file to see what is different in it",
        Said("Откройте файл, чтобы увидеть, что в нём изменилось"),
    ),
    (
        "{path} ({n} files)",
        Counted(&[
            (One, "{path} ({n} файл)"),
            (Few, "{path} ({n} файла)"),
            (Many, "{path} ({n} файлов)"),
            (Other, "{path} ({n} файлов)"),
        ]),
    ),
    ("Put it away", Said("Отложить")),
    ("Change the last commit", Said("Изменить последний коммит")),
    (
        "Commit {n} files",
        Counted(&[
            (One, "Создать коммит: {n} файл"),
            (Few, "Создать коммит: {n} файла"),
            (Many, "Создать коммит: {n} файлов"),
            (Other, "Создать коммит: {n} файлов"),
        ]),
    ),
    ("Commit to “{branch}”", Said("Создать коммит в «{branch}»")),
    ("Commit", Said("Коммит")),
    ("Ask {agent} what to write", Said("Спросить {agent}, что написать")),
    ("Back to what was there", Said("Вернуть прежний текст")),
    ("Go on with the {work}", Said("Продолжить {work}")),
    ("Commit and push", Said("Создать коммит и отправить")),
    (
        "No branch is checked out, so none will have this commit. Make one in “Branches…” first",
        Said("Текущей ветки нет, поэтому этот коммит не попадёт ни в одну. Сначала создайте ветку в «Ветки…»"),
    ),
    (
        "Tick a file in conflict once you have resolved it",
        Said("Отметьте файл с конфликтом, когда разрешите его"),
    ),
    (
        "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
        Counted(&[
            (
                One,
                "{n} файл в индексе частично. В группе «В индексе» — то, что вы туда добавили, а в «Изменённые» — всё нынешнее содержимое",
            ),
            (
                Few,
                "{n} файла в индексе частично. В группе «В индексе» — то, что вы туда добавили, а в «Изменённые» — всё нынешнее содержимое",
            ),
            (
                Many,
                "{n} файлов в индексе частично. В группе «В индексе» — то, что вы туда добавили, а в «Изменённые» — всё нынешнее содержимое",
            ),
            (
                Other,
                "{n} файлов в индексе частично. В группе «В индексе» — то, что вы туда добавили, а в «Изменённые» — всё нынешнее содержимое",
            ),
        ]),
    ),
    (
        "Left out, as they are repositories of their own: {names}",
        Said("Пропущены, так как это отдельные репозитории: {names}"),
    ),
    ("What it does, in a line", Said("Что он делает, одной строкой")),
    ("More about it", Said("Подробнее")),
    ("All of the repository", Said("Весь репозиторий")),
    (
        "{n} more changes are elsewhere in it",
        Counted(&[
            (One, "В других местах есть ещё {n} изменение"),
            (Few, "В других местах есть ещё {n} изменения"),
            (Many, "В других местах есть ещё {n} изменений"),
            (Other, "В других местах есть ещё {n} изменений"),
        ]),
    ),
    (
        "A server has it already, and others may have built on it",
        Said("Он уже на сервере, и другие могли продолжить работу на его основе"),
    ),
    (
        "{agent} reads what goes into the commit",
        Said("{agent} читает, что войдёт в коммит"),
    ),
    ("{agent} has suggested nothing", Said("{agent} ничего не предлагает")),
    (
        "Write in a line what the commit does",
        Said("Напишите одной строкой, что делает коммит"),
    ),
    (
        "The repository has changed since, so there is no commit yet. Look at it again",
        Said("Репозиторий тем временем изменился, поэтому коммита ещё нет. Посмотрите ещё раз"),
    ),
    ("Git makes the commit", Said("Создание коммита")),
    (
        "Git or one of its hooks refused the commit",
        Said("Git или один из его хуков отклонил коммит"),
    ),
    ("The last commit is changed", Said("Последний коммит изменён")),
    ("“{title}” is committed", Said("Коммит «{title}» создан")),
    (
        "Resolve what is in conflict, and tick it. What is staged has to stay ticked, too",
        Said("Разрешите конфликты и отметьте эти файлы. То, что в индексе, тоже должно остаться отмеченным"),
    ),
    ("Git didn't go on", Said("Git не продолжил")),
    ("The {work} is done", Said("Готово: {work}")),
    (
        "It went on, and has stopped again",
        Said("Продолжилось и снова остановилось"),
    ),
    (
        "“{name}” still has the marks of a conflict in it. Resolve that first",
        Said("В «{name}» ещё остались метки конфликта. Сначала разрешите его"),
    ),
    ("New lines", Said("Новые строки")),
    ("Old lines", Said("Старые строки")),
    (
        "History of {n} items",
        Counted(&[
            (One, "История {n} элемента"),
            (Few, "История {n} элементов"),
            (Many, "История {n} элементов"),
            (Other, "История {n} элементов"),
        ]),
    ),
    (
        "These are the newest {n} commits. There are more",
        Said("Это {n} самых новых коммитов. Есть и другие"),
    ),
    ("Filter", Said("Фильтр")),
    (
        "Words, a name or the beginning of an ID",
        Said("Слова, имя или начало ID"),
    ),
    (
        "{n} commits so far",
        Counted(&[
            (One, "Пока {n} коммит"),
            (Few, "Пока {n} коммита"),
            (Many, "Пока {n} коммитов"),
            (Other, "Пока {n} коммитов"),
        ]),
    ),
    ("Save it as it was then", Said("Сохранить тогдашнюю версию")),
    ("What has changed since", Said("Что изменилось с тех пор")),
    ("Copy its ID", Said("Скопировать его ID")),
    ("ID", Said("ID")),
    ("Its name then", Said("Тогдашнее имя")),
    ("Bring the file back", Said("Вернуть файл")),
    ("Commit {name}", Said("Коммит {name}")),
    ("Committed by", Said("Кто создал коммит")),
    ("Committed", Said("Коммит создан")),
    ("Joins", Said("Объединяет")),
    ("Branches and tags", Said("Ветки и теги")),
    ("“{name}” since {commit}", Said("«{name}» после {commit}")),
    ("“{name}” is saved", Said("Сохранено: «{name}»")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint не позволяет плагину записывать файлы этого типа, так как они могут быть программами"),
    ),
    (
        "There is a “{name}” again, so nothing was changed",
        Said("«{name}» снова есть, поэтому ничего не изменено"),
    ),
    ("“{name}” is back in its folder", Said("«{name}» снова в своей папке")),
    (
        "Nothing can be put away before there is a commit",
        Said("Пока нет ни одного коммита, отложить ничего нельзя"),
    ),
    ("Put changes away", Said("Отложить изменения")),
    ("What was put away before", Said("Что отложено раньше")),
    (
        "Put {n} files away",
        Counted(&[
            (One, "Отложить {n} файл"),
            (Few, "Отложить {n} файла"),
            (Many, "Отложить {n} файлов"),
            (Other, "Отложить {n} файлов"),
        ]),
    ),
    (
        "“{name}” is as in the last commit now. “Put changes away…” can bring back what had changed",
        Said(
            "«{name}» теперь такой же, как в последнем коммите. Вернуть то, что изменилось, можно через «Отложить изменения…»",
        ),
    ),
    (
        "“{name}” is in conflict. Resolve that first",
        Said("В «{name}» конфликт. Сначала разрешите его"),
    ),
    ("What is put away", Said("Что отложено")),
    ("Put away", Said("Отложено")),
    ("Take it back", Said("Вернуть")),
    ("Drop", Said("Удалить")),
    ("Nothing is put away", Said("Ничего не отложено")),
    ("Bring “{name}” back", Said("Вернуть «{name}»")),
    ("After the commit", Said("После коммита")),
    (
        "Choose files of one repository",
        Said("Выберите файлы из одного репозитория"),
    ),
    (
        "Here is only what Git itself keeps, and no files to work on",
        Said("Здесь только то, что хранит сам Git, и нет файлов для работы"),
    ),
    (
        "“{name}” is a repository of its own now, so nothing was put away",
        Said("«{name}» теперь отдельный репозиторий, поэтому ничего не отложено"),
    ),
    (
        "“{name}” is put away, but Git couldn't change some of the files. A program may have them open",
        Said("Отложено: «{name}», но некоторые файлы Git изменить не смог. Возможно, они открыты в какой-то программе"),
    ),
    (
        "“{name}” is put away, and the files are as in the last commit",
        Said("Отложено: «{name}», а файлы теперь такие же, как в последнем коммите"),
    ),
    (
        "“{name}” has changes now that no commit has. Commit them or put them away first",
        Said("В «{name}» сейчас есть изменения, которых нет ни в одном коммите. Сначала закоммитьте или отложите их"),
    ),
    (
        "It doesn't fit in all places any more. “Commit…” shows what is in conflict now. The stash is still there",
        Said("Подходит уже не везде. «Создать коммит…» покажет, где теперь конфликты. Stash остался на месте"),
    ),
    (
        "“{name}” is back in the folder. The stash is there until you drop it",
        Said("«{name}» снова в папке. Stash останется, пока вы его не удалите"),
    ),
    ("The stash is still there", Said("Stash остался на месте")),
    ("“{name}” is dropped", Said("Удалено: «{name}»")),
    ("“{name}” is there again", Said("Возвращено: «{name}»")),
    ("{path} (was {before})", Said("{path} (раньше {before})")),
    ("{n} in conflict", Said("{n} с конфликтом")),
    (
        "{n} changed",
        Counted(&[
            (One, "{n} изменён"),
            (Few, "{n} изменены"),
            (Many, "{n} изменено"),
            (Other, "{n} изменено"),
        ]),
    ),
    ("{n} staged", Said("{n} в индексе")),
    (
        "{n} new",
        Counted(&[
            (One, "{n} новый"),
            (Few, "{n} новых"),
            (Many, "{n} новых"),
            (Other, "{n} новых"),
        ]),
    ),
    ("{branch}, rebasing", Said("{branch}, идёт rebase")),
    ("{branch}, merging", Said("{branch}, идёт merge")),
    ("{branch}, cherry-picking", Said("{branch}, идёт cherry-pick")),
    ("{branch}, reverting", Said("{branch}, идёт revert")),
    ("{branch}, bisecting", Said("{branch}, идёт bisect")),
    ("deleted", Said("удалён")),
    ("copied", Said("скопирован")),
    ("of another type", Said("другого типа")),
    ("changed on both sides", Said("изменён с обеих сторон")),
    ("new on both sides", Said("новый с обеих сторон")),
    ("deleted on both sides", Said("удалён с обеих сторон")),
    ("deleted here, changed there", Said("удалён здесь, изменён там")),
    ("changed here, deleted there", Said("изменён здесь, удалён там")),
    ("new here", Said("новый здесь")),
    ("new there", Said("новый там")),
    ("In conflict", Said("С конфликтом")),
    ("Staged", Said("В индексе")),
    ("Changed", Said("Изменённые")),
    ("New", Said("Новые")),
    (
        "A rebase has stopped here. “Commit…” goes on with it once nothing is in conflict. To undo all of it, run “git rebase --abort” in a terminal",
        Said(
            "Здесь остановился rebase. «Создать коммит…» продолжит его, когда конфликтов не останется. Чтобы отменить его целиком, выполните «git rebase --abort» в терминале",
        ),
    ),
    (
        "A merge is under way. “Commit…” ends it once nothing is in conflict. To undo it, run “git merge --abort” in a terminal",
        Said(
            "Идёт merge. «Создать коммит…» завершит его, когда конфликтов не останется. Чтобы отменить его, выполните «git merge --abort» в терминале",
        ),
    ),
    (
        "A cherry-pick is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git cherry-pick --abort” in a terminal",
        Said(
            "Идёт cherry-pick. «Создать коммит…» продолжит его, когда конфликтов не останется. Чтобы отменить его, выполните «git cherry-pick --abort» в терминале",
        ),
    ),
    (
        "A revert is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git revert --abort” in a terminal",
        Said(
            "Идёт revert. «Создать коммит…» продолжит его, когда конфликтов не останется. Чтобы отменить его, выполните «git revert --abort» в терминале",
        ),
    ),
    (
        "Git looks for the commit that broke something (bisect). To end that, run “git bisect reset” in a terminal",
        Said(
            "Git ищет коммит, который что-то сломал (bisect). Чтобы закончить, выполните «git bisect reset» в терминале",
        ),
    ),
];
