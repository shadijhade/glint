//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Убрать из списка")),
    ("Folders with projects", Said("Папки с проектами")),
    ("Folder", Said("Папка")),
    ("Projects", Said("Проекты")),
    ("Back", Said("Назад")),
    ("Add a folder…", Said("Добавить папку…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "В каких папках лежат ваши проекты? Находится всё, что в них есть: каждый репозиторий Git и каждая папка с файлом вроде package.json, Cargo.toml или App.csproj.",
        ),
    ),
    ("Pick a folder with projects in it", Said("Выбрать папку с проектами")),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: пока {n} файл"),
            (Few, "{folder}: пока {n} файла"),
            (Many, "{folder}: пока {n} файлов"),
            (Other, "{folder}: пока {n} файлов"),
        ]),
    ),
    ("All", Said("Все")),
    ("Not committed", Said("Без коммита")),
    ("Not pushed", Said("Без push")),
    ("No server", Said("Без сервера")),
    ("Name", Said("Имя")),
    ("Show", Said("Показать")),
    (
        "None of your projects is like this.",
        Said("Среди ваших проектов таких нет."),
    ),
    (
        "There are no projects in these folders.",
        Said("В этих папках нет проектов."),
    ),
    ("Folders…", Said("Папки…")),
    ("Look again", Said("Искать снова")),
    ("Free up space…", Said("Освободить место…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (One, "Проектов с работой, которой ещё нет на сервере: {n} из {all}."),
            (Few, "Проектов с работой, которой ещё нет на сервере: {n} из {all}."),
            (Many, "Проектов с работой, которой ещё нет на сервере: {n} из {all}."),
            (Other, "Проектов с работой, которой ещё нет на сервере: {n} из {all}."),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("На этом компьютере нет Git, поэтому о коммитах ничего не известно. Скачайте его с git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git не может прочесть некоторые из этих проектов. Команда «git status» в их папках покажет почему"),
    ),
    ("Project", Said("Проект")),
    ("Kind", Said("Вид")),
    ("Branch", Said("Ветка")),
    ("Changes", Said("Изменения")),
    ("Stashes", Said("Stash")),
    ("To push", Said("К отправке")),
    ("To pull", Said("К получению")),
    ("Last worked on", Said("Последняя работа")),
    ("Can be freed", Said("Можно освободить")),
    ("not in Git", Said("не в Git")),
    ("Git can't read it", Said("Git не может прочесть")),
    ("no branch", Said("без ветки")),
    ("no server", Said("нет сервера")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} в Корзине. Место освободится, когда вы её очистите"),
    ),
    ("Free up space", Said("Освободить место")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("Сборки, пакеты и кэши, которые инструменты проекта при необходимости создают заново."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("Сначала отмечены те, которых никто не трогал месяц."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Здесь нет ничего, что инструменты проекта могли бы создать заново."),
    ),
    ("Move {size} to the Recycle Bin", Said("Переместить {size} в Корзину")),
    ("Folders", Said("Папки")),
    ("Made by", Said("Чем создано")),
    ("Last changed", Said("Последнее изменение")),
    ("Size", Said("Размер")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "На этом компьютере нет Git. Только он знает, что нужно оставить в репозитории, поэтому репозитории пропущены",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said(
            "Git не может прочесть эти проекты, поэтому они пропущены. Команда «git status» там покажет почему: {paths}",
        ),
    ),
];
