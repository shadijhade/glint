//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("Skądinąd")),
    ("installed", Said("zainstalowany")),
    ("Install", Said("Zainstaluj")),
    (
        "Install {n} programs",
        Counted(&[
            (One, "Zainstaluj {n} program"),
            (Few, "Zainstaluj {n} programy"),
            (Many, "Zainstaluj {n} programów"),
            (Other, "Zainstaluj {n} programów"),
        ]),
    ),
    ("Where to save the list", Said("Gdzie zapisać listę")),
    ("Writing the list", Said("Zapisywanie listy")),
    ("“{file}” is in “{folder}”", Said("„{file}” jest w „{folder}”")),
    ("The folder with the list", Said("Folder z listą")),
    (
        "There is no list of programs in “{folder}”",
        Said("W „{folder}” nie ma listy programów"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said("Zapisz listę swoich programów, zabierz ją na inny komputer i zainstaluj je tam z tej strony."),
    ),
    ("Save the list…", Said("Zapisz listę…")),
    ("Open a list…", Said("Otwórz listę…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Niektóre pochodzą ze Scoop, którego nie ma na tym komputerze. Najpierw pobierz go ze scoop.sh"),
    ),
    ("Program", Said("Program")),
    ("From", Said("Skąd")),
    ("Asking what is installed", Said("Sprawdzanie, co jest zainstalowane")),
    ("Find", Said("Znajdź")),
    ("A part of the name", Said("Część nazwy")),
    ("Version", Said("Wersja")),
    ("{n} of {all} programs", Said("Programy: {n} z {all}")),
    ("Show more", Said("Pokaż więcej")),
    ("Remove…", Said("Usuń…")),
    ("Programs of winget.json", Said("Programy z winget.json")),
    ("Programs of Scoop.json", Said("Programy ze Scoop.json")),
    (
        "Asking {manager} about “{name}”",
        Said("Sprawdzanie „{name}” w {manager}"),
    ),
    ("On this PC", Said("Na tym komputerze")),
    ("Folder", Said("Folder")),
    ("What is new", Said("Co nowego")),
    ("Back", Said("Wstecz")),
    ("Update", Said("Aktualizuj")),
    ("Don't skip it any more", Said("Nie pomijaj więcej")),
    ("Skip this one", Said("Pomiń tę wersję")),
    ("Remove “{name}”", Said("Usuń „{name}”")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("Scoop usuwa folder programu. Ustawienia zostają na wypadek ponownej instalacji."),
    ),
    ("Remove its settings, too", Said("Usuń także ustawienia")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("System Windows usunie go wraz ze wszystkim, co program zapisał na własny użytek."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said(
            "Robi to jego własny program odinstalowujący, który może o coś zapytać. To, co program zapisał, często zostaje.",
        ),
    ),
    ("Remove", Said("Usuń")),
    ("Looking for “{words}”", Said("Szukanie „{words}”")),
    ("Scoop is still looking", Said("Scoop jeszcze szuka")),
    (
        "Nothing was found for “{words}”",
        Said("Nic nie znaleziono dla „{words}”"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Jest ich więcej. Jeszcze jedno słowo zawęzi wyniki."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Programy, które warto mieć. Są darmowe, a ich kod jest otwarty."),
    ),
    ("What it is for", Said("Do czego służy")),
    ("Look for", Said("Szukaj")),
    ("A name, or what it is for", Said("Nazwa lub przeznaczenie")),
    ("Search", Said("Szukaj")),
    ("Clear", Said("Wyczyść")),
    ("Updates", Said("Aktualizacje")),
    ("Installed", Said("Zainstalowane")),
    ("Get more", Said("Pobierz więcej")),
    ("Take along", Said("Zabierz ze sobą")),
    ("Programs", Said("Programy")),
    ("Show", Said("Pokaż")),
    ("winget isn't on this PC", Said("Na tym komputerze nie ma winget")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said(
            "Jest częścią „App Installer” ze sklepu [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        ),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Ten winget jest stary i ucina długie nazwy, więc brakuje programów. Zaktualizuj „App Installer” w Microsoft Store",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("Źródła winget mają warunki. Dopóki ich nie zaakceptujesz, nic nie powie"),
    ),
    ("I agree", Said("Zgadzam się")),
    (
        "Its own installer failed, with the code {code}",
        Said("Jego własny instalator zakończył się błędem {code}"),
    ),
    ("It didn't say why", Said("Nie podano przyczyny")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("Listy programów Scoop są stare, więc może brakować nowszych wersji"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("Scoop nie mógł poszukać nowych list programów, więc może brakować nowszych wersji"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("Scoop nie mówi, co ma: {reason}"),
    ),
    ("Looking for newer versions", Said("Szukanie nowszych wersji")),
    ("Get new lists", Said("Pobierz nowe listy")),
    ("Newest", Said("Najnowsza")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Otwórz program, aby zobaczyć, co w nim nowego, albo go pominąć."),
    ),
    ("Everything is up to date", Said("Wszystko jest aktualne")),
    ("Look again", Said("Szukaj ponownie")),
    (
        "Update {n} programs",
        Counted(&[
            (One, "Zaktualizuj {n} program"),
            (Few, "Zaktualizuj {n} programy"),
            (Many, "Zaktualizuj {n} programów"),
            (Other, "Zaktualizuj {n} programów"),
        ]),
    ),
    ("Update to {version}", Said("Zaktualizuj do {version}")),
    ("Add this bucket to Scoop", Said("Dodaj ten bucket do Scoop")),
    ("All is done", Said("Wszystko gotowe")),
    ("{done} of {all} are done", Said("Gotowe: {done} z {all}")),
    ("What", Said("Co")),
    ("State", Said("Stan")),
    ("What came of it", Said("Wynik")),
    ("What was written for {name}", Said("Komunikaty dla {name}")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said(
            "Nie zamykaj tej strony, dopóki wszystko się nie skończy. W międzyczasie system Windows może poprosić o zgodę.",
        ),
    ),
    ("waits", Said("czeka")),
    ("under way", Said("w toku")),
    ("done", Said("gotowe")),
    ("failed", Said("nie udało się")),
    ("not begun", Said("nierozpoczęte")),
    ("Stop after this one", Said("Zatrzymaj po tym")),
    (
        "Agree to the terms and try again",
        Said("Zaakceptuj warunki i spróbuj ponownie"),
    ),
    ("Try the rest again", Said("Ponów pozostałe")),
    ("Newest version", Said("Najnowsza wersja")),
    ("Publisher", Said("Wydawca")),
    ("License", Said("Licencja")),
    ("Released", Said("Data wydania")),
    ("Home page", Said("Strona główna")),
    ("Help", Said("Pomoc")),
    ("Privacy", Said("Prywatność")),
    ("Newer versions", Said("Nowsze wersje")),
    (
        "The version on this PC isn't known",
        Said("Wersja na tym komputerze jest nieznana"),
    ),
    ("These update themselves", Said("Te aktualizują się same")),
    ("Skipped", Said("Pominięte")),
    (
        "Windows asked for permission, and the answer was no",
        Said("System Windows poprosił o zgodę, a odpowiedź brzmiała „nie”"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Ten winget jest zbyt stary. Zaktualizuj „App Installer” w Microsoft Store"),
    ),
    ("It was stopped", Said("Zatrzymano")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("Nie udało się go pobrać. Sprawdź połączenie i spróbuj ponownie"),
    ),
    ("It has nothing for this PC", Said("Nie ma nic dla tego komputera")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said(
            "Pobrany plik nie jest tym, co zapowiedział wydawca, więc nie został otwarty. Spróbuj ponownie za kilka dni",
        ),
    ),
    ("winget doesn't know it any more", Said("winget już go nie zna")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "winget zna więcej niż jeden program o tej nazwie. Zrób to w ustawieniach systemu Windows, w sekcji „Zainstalowane aplikacje”",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("Potrzebny jest administrator. Zrób to w terminalu uruchomionym jako administrator"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("Ten komputer nie zezwala na programy z Microsoft Store"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("Microsoft Store nie mógł go zainstalować"),
    ),
    (
        "Nothing newer fits this PC",
        Said("Nie ma nic nowszego dla tego komputera"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("Odrzuciła go ochrona systemu Windows przed szkodliwymi plikami"),
    ),
    (
        "The download was cut off. Try again",
        Said("Pobieranie zostało przerwane. Spróbuj ponownie"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said("Nie podaje, jak go usunąć. Zrób to w ustawieniach systemu Windows, w sekcji „Zainstalowane aplikacje”"),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Ten komputer na to nie zezwala. Zapytaj osobę, która się nim opiekuje"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("Ma warunki, które trzeba najpierw zaakceptować"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("winget nie może połączyć się ze swoimi źródłami. Sprawdź połączenie i spróbuj ponownie"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("To, co jest dostępne, nie jest nowsze niż to, co już tu jest"),
    ),
    (
        "Nobody knows which version is here",
        Said("Nie wiadomo, która wersja tu jest"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("Nie udało się umieścić jego plików na miejscu"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Administrator nie może go zainstalować. Uruchom Glint normalnie i spróbuj ponownie"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said("Nie udało się usunąć jego plików. Zamknij to, co ich używa, i spróbuj ponownie"),
    ),
    ("It is installed already", Said("Jest już zainstalowany")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("winget ma zachować tę wersję. W terminalu „winget pin remove” to znosi"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("Microsoft Store jest zajęty. Spróbuj ponownie później"),
    ),
    (
        "The download was empty. Try again later",
        Said("Pobrany plik był pusty. Spróbuj ponownie później"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said("Nowa wersja instaluje się w inny sposób. Najpierw usuń starą, a potem zainstaluj nową"),
    ),
    (
        "It is running. Close it, then try again",
        Said("Jest uruchomiony. Zamknij go i spróbuj ponownie"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Trwa inna instalacja. Spróbuj ponownie, gdy się skończy"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Jeden z jego plików jest w użyciu. Zamknij to, co go używa, i spróbuj ponownie"),
    ),
    (
        "It needs another program that isn't here",
        Said("Potrzebuje innego programu, którego tu nie ma"),
    ),
    ("The disk is full", Said("Dysk jest pełny")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("Brakuje pamięci. Zamknij kilka programów i spróbuj ponownie"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("Jego instalator potrzebuje internetu. Sprawdź połączenie i spróbuj ponownie"),
    ),
    (
        "Restart Windows to finish it",
        Said("Uruchom ponownie system Windows, aby dokończyć"),
    ),
    (
        "Restart Windows first, then try again",
        Said("Najpierw uruchom ponownie system Windows, a potem spróbuj jeszcze raz"),
    ),
    (
        "Windows restarts to finish it",
        Said("System Windows uruchomi się ponownie, aby dokończyć"),
    ),
    ("It was cancelled", Said("Anulowano")),
    (
        "Another version of it is here already",
        Said("Jest tu już inna jego wersja"),
    ),
    (
        "A newer version of it is here already",
        Said("Jest tu już jego nowsza wersja"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("Nie udało się zainstalować czegoś, czego potrzebuje"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Używa go inny program. Zamknij go i spróbuj ponownie"),
    ),
    (
        "It doesn't run on this Windows",
        Said("Nie działa w tej wersji systemu Windows"),
    ),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("Nie można go zaktualizować. Najpierw go usuń, a potem zainstaluj od nowa"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Zainstalowano go dla wszystkich użytkowników, więc potrzebny jest administrator. Zrób to w terminalu uruchomionym jako administrator",
        ),
    ),
    ("Scoop doesn't know it any more", Said("Scoop już go nie zna")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("Scoop potrzebuje do tego Gita. Najpierw zainstaluj nim Git"),
    ),
    ("It isn't installed any more", Said("Nie jest już zainstalowany")),
    ("Web and mail", Said("Internet i poczta")),
    ("Reading and writing", Said("Czytanie i pisanie")),
    ("Pictures", Said("Obrazy")),
    ("Music and video", Said("Muzyka i wideo")),
    ("Files and disks", Said("Pliki i dyski")),
    ("Passwords and privacy", Said("Hasła i prywatność")),
    ("Windows itself", Said("Sam Windows")),
    ("Learning and code", Said("Nauka i kod")),
    ("Browser", Said("Przeglądarka")),
    ("Mail, calendar and contacts", Said("Poczta, kalendarz i kontakty")),
    (
        "Private messages, with your phone",
        Said("Prywatne wiadomości, razem z telefonem"),
    ),
    ("Documents, tables and slides", Said("Dokumenty, arkusze i prezentacje")),
    (
        "Small and fast reader for PDF and e-books",
        Said("Mały i szybki czytnik PDF i e-booków"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("Biblioteka e-booków, które także konwertuje"),
    ),
    ("Notes, on the phone too", Said("Notatki, także na telefonie")),
    (
        "Text editor for code and very long files",
        Said("Edytor tekstu do kodu i bardzo długich plików"),
    ),
    ("Edits photos and other pictures", Said("Edytuje zdjęcia i inne obrazy")),
    ("Develops raw photos", Said("Wywołuje zdjęcia RAW")),
    ("Painting", Said("Malowanie")),
    (
        "Drawings and logos that can have any size",
        Said("Rysunki i logo w dowolnym rozmiarze"),
    ),
    ("Models and films in 3D", Said("Modele i filmy 3D")),
    (
        "Takes pictures and films of the screen",
        Said("Robi zrzuty i nagrania ekranu"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Odtwarza niemal każde wideo i dźwięk"),
    ),
    ("Makes videos smaller", Said("Zmniejsza pliki wideo")),
    ("Cuts videos", Said("Montuje wideo")),
    (
        "Records and streams the screen and cameras",
        Said("Nagrywa i transmituje ekran i kamery"),
    ),
    ("Records and cuts sound", Said("Nagrywa i edytuje dźwięk")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Pakuje i rozpakowuje archiwa wszelkiego rodzaju"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Wysyła pliki do pobliskich telefonów i komputerów"),
    ),
    ("Downloads torrents", Said("Pobiera torrenty")),
    ("Shows what fills a disk", Said("Pokazuje, co zajmuje dysk")),
    ("Tells how healthy a disk is", Said("Mówi, w jakim stanie jest dysk")),
    (
        "Makes USB sticks that a PC can start from",
        Said("Tworzy pendrive’y, z których można uruchomić komputer"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Trzyma hasła w twoim własnym pliku"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Trzyma hasła dla wszystkich twoich urządzeń"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Zabezpiecza dyski i foldery hasłem"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Drobne narzędzia: układy okien, próbnik kolorów, inne klawisze"),
    ),
    ("Keys and scripts of your own", Said("Własne klawisze i skrypty")),
    (
        "Remembers all that you copied",
        Said("Pamięta wszystko, co zostało skopiowane"),
    ),
    (
        "Learns with cards, a few each day",
        Said("Nauka z fiszkami, kilka dziennie"),
    ),
    (
        "Keeps every version of your code",
        Said("Przechowuje każdą wersję twojego kodu"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Edytor kodu, jak VS Code bez tego, co wysyła dane do Microsoftu"),
    ),
];
