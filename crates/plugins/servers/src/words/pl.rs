//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("Wtyczka nie dostała od ciebie zgody na łączenie się z {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("Serwer nie przyjmuje tego użytkownika i hasła"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("Ten adres nie obsługuje WebDAV"),
    ),
    (
        "The folder that it goes into isn't there",
        Said("Folderu docelowego nie ma"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("Jest zablokowany na serwerze, bo ktoś ma go otwarty"),
    ),
    (
        "The server wants a user and a password",
        Said("Serwer wymaga użytkownika i hasła"),
    ),
    ("This server can't do that", Said("Ten serwer tego nie potrafi")),
    (
        "The server didn't rename all that is in it",
        Said("Serwer nie zmienił nazwy wszystkiego, co jest w środku"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("Serwer nie usunął wszystkiego, co jest w środku"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("Serwer wymaga sposobu logowania, którego ta wtyczka nie zna"),
    ),
    ("Servers", Said("Serwery")),
    ("Download…", Said("Pobierz…")),
    ("Rename…", Said("Zmień nazwę…")),
    ("Copy a link…", Said("Kopiuj link…")),
    ("Delete…", Said("Usuń…")),
    ("New folder…", Said("Nowy folder…")),
    ("All servers", Said("Wszystkie serwery")),
    ("Delete from “{name}”?", Said("Usunąć z „{name}”?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("Większość serwerów nie ma Kosza. To, co tam usuniesz, znika na zawsze"),
    ),
    ("Files", Said("Pliki")),
    ("Folders", Said("Foldery")),
    ("Size", Said("Rozmiar")),
    ("Name", Said("Nazwa")),
    ("Delete for good", Said("Usuń trwale")),
    ("Cancel", Said("Anuluj")),
    ("“{name}”: {reason}", Said("„{name}”: {reason}")),
    ("Download to", Said("Pobierz do")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} plik jest w „{folder}”"),
            (Few, "{n} pliki są w „{folder}”"),
            (Many, "{n} plików jest w „{folder}”"),
            (Other, "{n} plików jest w „{folder}”"),
        ]),
    ),
    ("Open the folder", Said("Otwórz folder")),
    (
        "Fill in the server's name or address",
        Said("Podaj nazwę lub adres serwera"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("„{address}” nie jest nazwą serwera"),
    ),
    ("Fill in the address of the server", Said("Podaj adres serwera")),
    (
        "“{address}” isn't the address of a server",
        Said("„{address}” nie jest adresem serwera"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Podaj użytkownika i hasło poniżej, a nie w adresie"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "Na razie {n} plik lub folder"),
            (Few, "Na razie {n} pliki i foldery"),
            (Many, "Na razie {n} plików i folderów"),
            (Other, "Na razie {n} plików i folderów"),
        ]),
    ),
    ("There is nothing in it.", Said("Nic tu nie ma.")),
    ("Find", Said("Znajdź")),
    ("A part of the name", Said("Część nazwy")),
    ("Changed", Said("Zmieniono")),
    ("Open", Said("Otwórz")),
    ("Shown: {n} of {all}", Said("Pokazano: {n} z {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Podaj hasło jeszcze raz. Poprzednie było do innego serwera"),
    ),
    ("Change “{name}”", Said("Zmień „{name}”")),
    ("Add a server", Said("Dodaj serwer")),
    ("Kind", Said("Rodzaj")),
    ("Name in the list", Said("Nazwa na liście")),
    ("Empty: the one that it has itself", Said("Puste: jego własna nazwa")),
    ("Save", Said("Zapisz")),
    ("Add", Said("Dodaj")),
    ("Keep it anyway", Said("Zachowaj mimo to")),
    (
        "Stays as it is while this is empty",
        Said("Bez zmian, dopóki to pole jest puste"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Dla serwerów Linux, hostingu i NAS. Wbudowane w Windows ssh loguje się twoim kluczem."),
    ),
    ("Server", Said("Serwer")),
    ("User", Said("Użytkownik")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Puste: jak w ustawieniach SSH albo jak nazywasz się tutaj"),
    ),
    ("Port", Said("Port")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Puste: 22 albo jak w ustawieniach SSH"),
    ),
    ("Key file", Said("Plik klucza")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Puste: klucze z twojego folderu .ssh i te z ssh-agent"),
    ),
    ("Folder to begin in", Said("Folder początkowy")),
    ("Empty: your home folder", Said("Puste: twój folder domowy")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "Potrzebny jest klucz, a nie hasło. Jeśli jeszcze go nie masz, uruchom `ssh-keygen` w terminalu. Potem dodaj wiersz z `.ssh\\id_ed25519.pub` do `~/.ssh/authorized_keys` na serwerze. Klucz z hasłem musi być w ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Dla Nextcloud, ownCloud, NAS i innych serwerów WWW."),
    ),
    ("Address", Said("Adres")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud pokazuje go w „Plikach”, w ustawieniach w lewym dolnym rogu"),
    ),
    ("Password", Said("Hasło")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("Przy drugim składniku utwórz hasło aplikacji w ustawieniach swojego konta"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Dla Amazon S3, Cloudflare R2, Backblaze B2, MinIO i wszystkich, które działają tak samo."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("Często nazywany endpointem. W adresie Amazona jest twój region, a w adresie Cloudflare twoje konto"),
    ),
    ("Key ID", Said("Identyfikator klucza")),
    (
        "Empty: only what everybody may see",
        Said("Puste: tylko to, co każdy może zobaczyć"),
    ),
    ("Secret key", Said("Klucz tajny")),
    ("Bucket", Said("Zasobnik")),
    (
        "Empty: all that the key can list",
        Said("Puste: wszystkie, które klucz może wyświetlić"),
    ),
    (
        "The address is that of this bucket alone",
        Said("Adres dotyczy tylko tego zasobnika"),
    ),
    ("Region", Said("Region")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Puste: ten z adresu albo ten, który poda usługa"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("Przy http inni w tej samej sieci mogą czytać to, co jest wysyłane. Użyj https, jeśli serwer je ma"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Link skopiowany. Kto go otworzy, musi się zalogować"),
    ),
    ("1 hour", Said("1 godzina")),
    ("1 day", Said("1 dzień")),
    ("7 days", Said("7 dni")),
    ("A link to “{name}”", Said("Link do „{name}”")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("Kto go ma, może pobrać plik bez klucza, dopóki nie minie czas."),
    ),
    ("It holds for", Said("Ważny przez")),
    ("Copy", Said("Kopiuj")),
    ("The link is copied", Said("Link skopiowany")),
    ("Your servers", Said("Twoje serwery")),
    ("In your SSH settings", Said("W twoich ustawieniach SSH")),
    ("Change…", Said("Zmień…")),
    ("Remove…", Said("Usuń…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("Nie ma jeszcze żadnego serwera. Dodaj serwer z SFTP, WebDAV lub S3, aby zobaczyć tu jego pliki."),
    ),
    ("Add a server…", Said("Dodaj serwer…")),
    ("Remove “{name}”?", Said("Usunąć „{name}”?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("Zniknie z tej listy razem z hasłem lub kluczem. Na samym serwerze nic się nie zmieni."),
    ),
    ("Remove", Said("Usuń")),
    ("Back", Said("Wstecz")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("Takiego pliku nie da się tu obejrzeć. Pobierz go, aby go otworzyć"),
    ),
    ("This is its beginning.", Said("To jest jego początek.")),
    ("New folder in “{folder}”", Said("Nowy folder w „{folder}”")),
    ("Make it", Said("Utwórz")),
    ("Rename “{name}”", Said("Zmień nazwę „{name}”")),
    ("Rename", Said("Zmień nazwę")),
    (
        "{n} files so far",
        Counted(&[
            (One, "Na razie {n} plik"),
            (Few, "Na razie {n} pliki"),
            (Many, "Na razie {n} plików"),
            (Other, "Na razie {n} plików"),
        ]),
    ),
    ("Fill in a name", Said("Podaj nazwę")),
    ("A name can't have a “/” in it", Said("Nazwa nie może zawierać „/”")),
    (
        "A name can't be only dots",
        Said("Nazwa nie może składać się z samych kropek"),
    ),
    ("Send to a server", Said("Wyślij na serwer")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "Wysłano {n} plik na „{server}”"),
            (Few, "Wysłano {n} pliki na „{server}”"),
            (Many, "Wysłano {n} plików na „{server}”"),
            (Other, "Wysłano {n} plików na „{server}”"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "{n} plik już tam był"),
            (Few, "{n} pliki już tam były"),
            (Many, "{n} plików już tam było"),
            (Other, "{n} plików już tam było"),
        ]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("„{name}” trafi do folderu, który jest tu otwarty."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} element trafi do folderu, który jest tu otwarty."),
            (Few, "{n} elementy trafią do folderu, który jest tu otwarty."),
            (Many, "{n} elementów trafi do folderu, który jest tu otwarty."),
            (Other, "{n} elementów trafi do folderu, który jest tu otwarty."),
        ]),
    ),
    ("Keep both", Said("Zachowaj oba")),
    ("Replace", Said("Zastąp")),
    ("Skip", Said("Pomiń")),
    ("Send to “{name}”", Said("Wyślij na „{name}”")),
    ("When a name is taken", Said("Gdy nazwa jest zajęta")),
    ("Send here", Said("Wyślij tutaj")),
    ("Not all is there yet", Said("Jeszcze nie wszystko tam jest")),
    ("Files that are done: {n} of {all}.", Said("Gotowe pliki: {n} z {all}.")),
    ("What is wrong", Said("Co jest nie tak")),
    ("Try the rest again", Said("Ponów pozostałe")),
    ("Is it still the right server?", Said("Czy to nadal właściwy serwer?")),
    ("Is it the right server?", Said("Czy to właściwy serwer?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "„{name}” pokazuje inny klucz niż wcześniej. Albo skonfigurowano go od nowa, albo ktoś inny odpowiada w jego imieniu. Zanim pójdziesz dalej, zapytaj osobę, która nim zarządza",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Ten komputer widzi „{name}” po raz pierwszy. Klucz, którym potwierdza swoją tożsamość:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Porównaj go z tym, co poda ci osoba zarządzająca serwerem. Na samym serwerze jego klucze pokaże to polecenie: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Przyjmij nowy klucz")),
    ("It is the right one", Said("To właściwy serwer")),
    (
        "There is no such file or folder on the server",
        Said("Na serwerze nie ma takiego pliku ani folderu"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("Serwer ci na to nie pozwala"),
    ),
    (
        "There is something with this name already",
        Said("Coś o tej nazwie już istnieje"),
    ),
    (
        "There is no room left on the server",
        Said("Na serwerze zabrakło miejsca"),
    ),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint nie pozwala wtyczce zapisywać plików tego typu, bo mogą być programami"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Nikt nie może o to poprosić, bo część ścieżki to same kropki"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("Do S3 nie można wysłać plików większych niż {size}"),
    ),
    (
        "This key isn't allowed to do that",
        Said("Ten klucz nie ma do tego uprawnień"),
    ),
    (
        "There is no bucket with this name",
        Said("Nie ma zasobnika o tej nazwie"),
    ),
    (
        "The service doesn't know this key ID",
        Said("Usługa nie zna tego identyfikatora klucza"),
    ),
    ("The secret key is wrong", Said("Klucz tajny jest nieprawidłowy")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("Zegar tego komputera źle chodzi. Ustaw go, bo usługa porównuje go ze swoim"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Jest w archiwum. Najpierw każ usłudze go przywrócić"),
    ),
    (
        "The service didn't do it: {words}",
        Said("Usługa tego nie zrobiła: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Ten zasobnik jest w regionie {region}. Użyj adresu tego regionu"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Ten klucz nie może wyświetlić zasobników. Podaj nazwę swojego"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("To adres jednego zasobnika. Podaj także jego nazwę"),
    ),
    ("This address doesn't speak S3", Said("Ten adres nie obsługuje S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3 nie zmienia nazwy pliku większego niż 5 GB"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("Nie można umieścić tam nowego pliku. Stary nazywa się teraz „{name}”"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("Nowy plik jest na miejscu. Starego nie można usunąć i nazywa się teraz „{name}”"),
    ),
    (
        "The server's answer is broken",
        Said("Odpowiedź serwera jest uszkodzona"),
    ),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("Serwer pisze „{text}” zamiast używać SFTP. Często robi to polecenie w jego .bashrc"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("Serwer tego nie zrobił i nie mówi dlaczego"),
    ),
    (
        "The server didn't do it: {words}",
        Said("Serwer tego nie zrobił: {words}"),
    ),
    ("The server doesn't speak SFTP", Said("Serwer nie obsługuje SFTP")),
    ("The server has hung up", Said("Serwer się rozłączył")),
    (
        "The server shows another key than before",
        Said("Serwer pokazuje inny klucz niż wcześniej"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Ten komputer nie zna jeszcze tego serwera"),
    ),
    ("There is no key at {path}", Said("Nie ma klucza w {path}")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("Inni mogą odczytać twój plik klucza, więc ssh go nie używa. Zezwól na odczyt tylko sobie"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "Serwer nie przyjmuje żadnego z twoich kluczy. Klucz publiczny musi tam być w ~/.ssh/authorized_keys. Jeśli twój ma hasło, najpierw dodaj go do ssh-agent",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("Nie ma serwera o nazwie „{host}”"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("Serwer nie przyjmuje tam SSH. Czy port jest właściwy?"),
    ),
    ("The server doesn't answer", Said("Serwer nie odpowiada")),
    ("The server has no SFTP", Said("Serwer nie ma SFTP")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "Temu ssh nie można podać klucza serwera. Uruchom raz „{command}” w terminalu, zaakceptuj klucz i spróbuj tu jeszcze raz",
        ),
    ),
    ("ssh can't connect: {words}", Said("ssh nie może się połączyć: {words}")),
    (
        "The server doesn't show its key",
        Said("Serwer nie pokazuje swojego klucza"),
    ),
    (
        "It is a link to another folder. Choose that one itself",
        Said("To łącze do innego folderu. Wybierz sam ten folder"),
    ),
    ("{done} of {all}: {name}", Said("{done} z {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("Serwer nie przyjmuje tak dużych plików"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("Serwer odsyła do {address}. Wypróbuj ten adres"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("Serwer tego nie rozumie. Może przyjmuje tam tylko https"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("Serwer tego nie zrobił. Odpowiedział {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("Nie można odczytać odpowiedzi serwera"),
    ),
];
