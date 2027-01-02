//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Usuń z listy")),
    ("Folders with projects", Said("Foldery z projektami")),
    ("Folder", Said("Folder")),
    ("Projects", Said("Projekty")),
    ("Back", Said("Wstecz")),
    ("Add a folder…", Said("Dodaj folder…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "W których folderach są twoje projekty? Znajdowane jest wszystko poniżej: każde repozytorium Git i każdy folder z plikiem takim jak package.json, Cargo.toml lub App.csproj.",
        ),
    ),
    ("Pick a folder with projects in it", Said("Wybierz folder z projektami")),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: na razie {n} plik"),
            (Few, "{folder}: na razie {n} pliki"),
            (Many, "{folder}: na razie {n} plików"),
            (Other, "{folder}: na razie {n} plików"),
        ]),
    ),
    ("All", Said("Wszystkie")),
    ("Not committed", Said("Bez commitu")),
    ("Not pushed", Said("Niewypchnięte")),
    ("No server", Said("Bez serwera")),
    ("Name", Said("Nazwa")),
    ("Show", Said("Pokaż")),
    (
        "None of your projects is like this.",
        Said("Żaden z twoich projektów taki nie jest."),
    ),
    (
        "There are no projects in these folders.",
        Said("W tych folderach nie ma projektów."),
    ),
    ("Folders…", Said("Foldery…")),
    ("Look again", Said("Szukaj ponownie")),
    ("Free up space…", Said("Zwolnij miejsce…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (
                One,
                "{n} z {all} projektów ma zmiany, których nie ma jeszcze na serwerze.",
            ),
            (
                Few,
                "{n} z {all} projektów mają zmiany, których nie ma jeszcze na serwerze.",
            ),
            (
                Many,
                "{n} z {all} projektów ma zmiany, których nie ma jeszcze na serwerze.",
            ),
            (
                Other,
                "{n} z {all} projektów ma zmiany, których nie ma jeszcze na serwerze.",
            ),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("Na tym komputerze nie ma Gita, więc nic nie wiadomo o commitach. Pobierz go z git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said(
            "Git nie może odczytać niektórych z tych projektów. Polecenie „git status” w ich folderach powie dlaczego",
        ),
    ),
    ("Project", Said("Projekt")),
    ("Kind", Said("Rodzaj")),
    ("Branch", Said("Gałąź")),
    ("Changes", Said("Zmiany")),
    ("Stashes", Said("Stash")),
    ("To push", Said("Do wypchnięcia")),
    ("To pull", Said("Do pobrania")),
    ("Last worked on", Said("Ostatnia aktywność")),
    ("Can be freed", Said("Do zwolnienia")),
    ("not in Git", Said("nie w Gicie")),
    ("Git can't read it", Said("Git nie może go odczytać")),
    ("no branch", Said("bez gałęzi")),
    ("no server", Said("bez serwera")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} jest w Koszu. Miejsce się zwolni, gdy go opróżnisz"),
    ),
    ("Free up space", Said("Zwolnij miejsce")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("Kompilacje, pakiety i pamięci podręczne, które narzędzia projektu tworzą ponownie, gdy ich potrzebują."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("Na początku zaznaczone są te, których nikt nie ruszał od miesiąca."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Nie ma tu niczego, co narzędzia projektu mogłyby utworzyć ponownie."),
    ),
    ("Move {size} to the Recycle Bin", Said("Przenieś {size} do Kosza")),
    ("Folders", Said("Foldery")),
    ("Made by", Said("Utworzone przez")),
    ("Last changed", Said("Ostatnia zmiana")),
    ("Size", Said("Rozmiar")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "Na tym komputerze nie ma Gita. Tylko Git wie, co trzeba zachować z repozytorium, więc repozytoria pominięto",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said(
            "Git nie może odczytać tych projektów, więc je pominięto. Polecenie „git status” powie tam dlaczego: {paths}",
        ),
    ),
];
