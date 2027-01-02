//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("„{name}” prowadzi tylko do innego folderu. Wybierz tamten"),
    ),
    ("Looking for pictures", Said("Szukanie obrazów")),
    (
        "{n} pictures so far",
        Counted(&[
            (One, "Na razie {n} obraz"),
            (Few, "Na razie {n} obrazy"),
            (Many, "Na razie {n} obrazów"),
            (Other, "Na razie {n} obrazów"),
        ]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("Podobne obrazy w „{name}”"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("Podobne obrazy w folderach ({n})"),
    ),
    ("No two pictures look alike", Said("Żadne dwa obrazy nie są podobne")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Porównano tylko pierwsze {n} obrazów. Wybierz folder, w którym jest ich mniej"),
    ),
    ("Pictures", Said("Obrazy")),
    ("Less good ones", Said("Mniej udane")),
    ("Space they take", Said("Zajmowane miejsce")),
    ("How alike", Said("Stopień podobieństwa")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said(
            "Od 95% to zwykle to samo zdjęcie w innym rozmiarze lub jakości. Poniżej trafiają się inne zdjęcia z serii",
        ),
    ),
    ("Look again", Said("Szukaj ponownie")),
    ("Best, {width} × {height}", Said("Najlepszy, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("Podobne w {like}%, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. Obrazy: {n}")),
    ("Keep only this one", Said("Zachowaj tylko ten plik")),
    ("Page {page} of {n}", Said("Strona {page} z {n}")),
    ("Back", Said("Wstecz")),
    ("Next", Said("Dalej")),
    ("Name", Said("Nazwa")),
    ("Folder", Said("Folder")),
    ("Pixels", Said("Piksele")),
    ("Size", Said("Rozmiar")),
    ("Changed", Said("Zmieniono")),
    ("Recycle it", Said("Przenieś do Kosza")),
    ("“{one}” and “{other}”", Said("„{one}” i „{other}”")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("„{one}” i „{other}”, jeden na drugim"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("Folder do porównania z „{name}”"),
    ),
    ("Compare “{name}”", Said("Porównaj „{name}”")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("Z którym folderem? Może być na innym dysku, na przykład w kopii zapasowej."),
    ),
    ("Pick the other folder…", Said("Wybierz drugi folder…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Jeden z tych folderów jest w drugim. Wybierz dwa rozłączne"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("To ten sam folder, dostępny dwiema drogami"),
    ),
    (
        "{n} files so far",
        Counted(&[
            (One, "Na razie {n} plik"),
            (Few, "Na razie {n} pliki"),
            (Many, "Na razie {n} plików"),
            (Other, "Na razie {n} plików"),
        ]),
    ),
    ("Only in “{name}”: {n}", Said("Tylko w „{name}”: {n}")),
    ("Different: {n}", Said("Różne: {n}")),
    ("Elsewhere: {n}", Said("Gdzie indziej: {n}")),
    ("Both have the same files", Said("W obu są te same pliki")),
    ("Files that are the same", Said("Takie same pliki")),
    ("Show", Said("Pokaż")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Pliki o tej samej nazwie, rozmiarze i dacie uznaje się za takie same."),
    ),
    ("Compare every byte", Said("Porównaj każdy bajt")),
    ("Of these elsewhere", Said("Z tego gdzie indziej")),
    ("Files", Said("Pliki")),
    ("In", Said("W")),
    ("Age", Said("Wiek")),
    ("Newer", Said("Nowszy")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "Kopiuj {n} plik ({size}) do „{name}”"),
            (Few, "Kopiuj {n} pliki ({size}) do „{name}”"),
            (Many, "Kopiuj {n} plików ({size}) do „{name}”"),
            (Other, "Kopiuj {n} plików ({size}) do „{name}”"),
        ]),
    ),
    ("All files", Said("Wszystkie pliki")),
    ("Videos", Said("Wideo")),
    ("Sound", Said("Dźwięk")),
    ("Documents", Said("Dokumenty")),
    ("Other types", Said("Inne typy")),
    ("Look for", Said("Szukaj")),
    ("Types", Said("Typy")),
    ("Any size", Said("Dowolny rozmiar")),
    ("At least", Said("Co najmniej")),
    ("Folders to skip", Said("Pomijane foldery")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (
                One,
                "Wszystkie kopie „{name}” są zaznaczone, więc nic by z niego nie zostało",
            ),
            (
                Few,
                "W {n} grupach zaznaczono wszystkie pliki, więc nic by nie zostało z „{name}” i innych",
            ),
            (
                Many,
                "W {n} grupach zaznaczono wszystkie pliki, więc nic by nie zostało z „{name}” i innych",
            ),
            (
                Other,
                "W {n} grupach zaznaczono wszystkie pliki, więc nic by nie zostało z „{name}” i innych",
            ),
        ]),
    ),
    ("Recycle the last ones, too", Said("Przenieś do Kosza także ostatnie")),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "Przenieś {n} plik do Kosza i zwolnij {size}"),
            (Few, "Przenieś {n} pliki do Kosza i zwolnij {size}"),
            (Many, "Przenieś {n} plików do Kosza i zwolnij {size}"),
            (Other, "Przenieś {n} plików do Kosza i zwolnij {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "Przenieś {n} plik do Kosza"),
            (Few, "Przenieś {n} pliki do Kosza"),
            (Many, "Przenieś {n} plików do Kosza"),
            (Other, "Przenieś {n} plików do Kosza"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("W Koszu jest {size}. Miejsce zwolni się po jego opróżnieniu"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "„{name}” zmienił się od czasu porównania, więc zostaje"),
            (
                Few,
                "{n} pliki zmieniły się od czasu porównania, na przykład „{name}”. Zostają",
            ),
            (
                Many,
                "{n} plików zmieniło się od czasu porównania, na przykład „{name}”. Zostają",
            ),
            (
                Other,
                "{n} plików zmieniło się od czasu porównania, na przykład „{name}”. Zostają",
            ),
        ]),
    ),
    ("The oldest", Said("Najstarszy")),
    ("The newest", Said("Najnowszy")),
    ("The one with the shortest path", Said("Ten o najkrótszej ścieżce")),
    ("The one in a folder", Said("Ten z wybranego folderu")),
    ("Keep", Said("Zachowaj")),
    (
        "Where none is in it, the oldest is kept",
        Said("Jeśli żadnego w nim nie ma, zostaje najstarszy"),
    ),
    ("Stop looking", Said("Przerwij szukanie")),
    (
        "It was stopped before it had seen everything",
        Said("Przerwano, zanim wszystko zostało przejrzane"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "„{name}” jest tylko online. Zachowaj go na tym komputerze, aby został porównany",
            ),
            (
                Few,
                "{n} pliki są tylko online, na przykład „{name}”. Zachowaj je na tym komputerze, aby zostały porównane",
            ),
            (
                Many,
                "{n} plików jest tylko online, na przykład „{name}”. Zachowaj je na tym komputerze, aby zostały porównane",
            ),
            (
                Other,
                "{n} plików jest tylko online, na przykład „{name}”. Zachowaj je na tym komputerze, aby zostały porównane",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "Nie można odczytać „{name}”"),
            (Few, "Nie można odczytać {n} elementów, na przykład „{name}”"),
            (Many, "Nie można odczytać {n} elementów, na przykład „{name}”"),
            (Other, "Nie można odczytać {n} elementów, na przykład „{name}”"),
        ]),
    ),
    ("Looking for files", Said("Szukanie plików")),
    ("Twins in “{name}”", Said("Powtarzające się pliki w „{name}”")),
    ("Twins in {n} folders", Said("Powtarzające się pliki w folderach ({n})")),
    ("No two files are the same", Said("Żadne dwa pliki nie są takie same")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Porównano tylko pierwsze {n} plików. Szukaj jednego rodzaju albo większych"),
    ),
    ("Copies", Said("Kopie")),
    ("{number}. {n} files of {size}", Said("{number}. Pliki po {size}: {n}")),
];
