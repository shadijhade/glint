//! Polish.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("Nie można sprawdzić, czy ma dziury, bo ma ponad {n} trójkątów"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("Żaden z jego trójkątów nie ma pola, więc nie ma powierzchni, którą można by wydrukować"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("Jest zbyt duży dla pamięci, którą ma wtyczka"),
    ),
    ("There is no 3D model in it", Said("Nie ma w nim modelu 3D")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Counted(&[
            (One, "Ma {n} punkt, a pokazywany jest 1 na {step}"),
            (Few, "Ma {n} punkty, a pokazywany jest 1 na {step}"),
            (Many, "Ma {n} punktów, a pokazywany jest 1 na {step}"),
            (Other, "Ma {n} punktów, a pokazywany jest 1 na {step}"),
        ]),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "Plik nie został zapisany"),
            (Few, "Zapisano {done} z {n} plików"),
            (Many, "Zapisano {done} z {n} plików"),
            (Other, "Zapisano {done} z {n} plików"),
        ]),
    ),
    ("File", Said("Plik")),
    ("What is wrong", Said("Co jest nie tak")),
    (
        "{n} files are written",
        Counted(&[
            (One, "Plik został zapisany"),
            (Few, "Zapisano {n} pliki"),
            (Many, "Zapisano {n} plików"),
            (Other, "Zapisano {n} plików"),
        ]),
    ),
    (
        "Convert {n} models",
        Counted(&[
            (One, "Konwertuj model"),
            (Few, "Konwertuj {n} modele"),
            (Many, "Konwertuj {n} modeli"),
            (Other, "Konwertuj {n} modeli"),
        ]),
    ),
    (
        "Convert {n} files",
        Counted(&[
            (One, "Konwertuj"),
            (Few, "Konwertuj {n} pliki"),
            (Many, "Konwertuj {n} plików"),
            (Other, "Konwertuj {n} plików"),
        ]),
    ),
    ("New format", Said("Nowy format")),
    ("New unit", Said("Nowa jednostka")),
    ("New up axis", Said("Nowa oś pionowa")),
    ("Old unit", Said("Stara jednostka")),
    ("Old up axis", Said("Stara oś pionowa")),
    ("New file", Said("Nowy plik")),
    ("Dimensions", Said("Wymiary")),
    ("Triangles", Said("Trójkąty")),
    ("Points", Said("Punkty")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("{format} nie ma miejsca na kolory, więc zostaną pominięte"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("{format} nie ma miejsca na obrazy na modelu, więc zostaną pominięte"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("{format} nie ma miejsca na kolory leżące na obrazie, więc zostaną pominięte"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("{format} nie ma miejsca na {n} części, więc staną się jedną"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said("{format} nie ma miejsca na położenia tak odległe od zera, więc model przesunie się bliżej"),
    ),
    ("mm", Said("mm")),
    ("cm", Said("cm")),
    ("m", Said("m")),
    ("in", Said("cale")),
    ("Up axis", Said("Oś pionowa")),
    ("Looking for holes", Said("Szukanie dziur")),
    ("Parts", Said("Części")),
    ("Materials", Said("Materiały")),
    ("Made with", Said("Utworzono w")),
    ("Title", Said("Tytuł")),
    ("Author", Said("Autor")),
    ("Surface", Said("Powierzchnia")),
    ("Volume", Said("Objętość")),
    ("Closed", Said("Zamknięty")),
    ("Yes", Said("Tak")),
    (
        "{n} holes",
        Counted(&[
            (One, "{n} dziura"),
            (Few, "{n} dziury"),
            (Many, "{n} dziur"),
            (Other, "{n} dziur"),
        ]),
    ),
    ("{width} × {depth} × {height} m", Said("{width} × {depth} × {height} m")),
    (
        "{width} × {depth} × {height} mm",
        Said("{width} × {depth} × {height} mm"),
    ),
    ("{number} m²", Said("{number} m²")),
    ("{number} mm²", Said("{number} mm²")),
    ("{number} cm²", Said("{number} cm²")),
    ("{number} m³", Said("{number} m³")),
    ("{number} mm³", Said("{number} mm³")),
    ("{number} cm³", Said("{number} cm³")),
    (
        "{n} pictures on it can't be read",
        Counted(&[
            (One, "Nie można odczytać {n} obrazu na modelu"),
            (Few, "Nie można odczytać {n} obrazów na modelu"),
            (Many, "Nie można odczytać {n} obrazów na modelu"),
            (Other, "Nie można odczytać {n} obrazów na modelu"),
        ]),
    ),
    ("Model", Said("Model")),
    ("Show it", Said("Pokaż go")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "Pominięto {n} uszkodzony trójkąt"),
            (Few, "Pominięto {n} uszkodzone trójkąty"),
            (Many, "Pominięto {n} uszkodzonych trójkątów"),
            (Other, "Pominięto {n} uszkodzonych trójkątów"),
        ]),
    ),
    ("As it is", Said("Bez zmian")),
    ("Edges", Said("Krawędzie")),
    ("Shape", Said("Kształt")),
    ("Show", Said("Pokaż")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Zapisz obraz modelu"),
            (Few, "Zapisz obrazy {n} modeli"),
            (Many, "Zapisz obrazy {n} modeli"),
            (Other, "Zapisz obrazy {n} modeli"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[
            (One, "Zapisz obraz"),
            (Few, "Zapisz {n} obrazy"),
            (Many, "Zapisz {n} obrazów"),
            (Other, "Zapisz {n} obrazów"),
        ]),
    ),
    ("The picture is too large", Said("Obraz jest zbyt duży")),
    ("Transparent", Said("Przezroczyste")),
    ("White", Said("Białe")),
    ("Dark", Said("Ciemne")),
    ("Another color", Said("Inny kolor")),
    ("Width", Said("Szerokość")),
    ("Height", Said("Wysokość")),
    ("Background", Said("Tło")),
    ("Color", Said("Kolor")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("Obraz jest zbyt duży dla modelu o liczbie trójkątów {n}"),
    ),
    ("Nylon", Said("Nylon")),
    ("Printer width", Said("Szerokość drukarki")),
    ("Printer depth", Said("Głębokość drukarki")),
    ("Printer height", Said("Wysokość drukarki")),
    ("Plastic", Said("Tworzywo")),
    ("Infill", Said("Wypełnienie")),
    ("On another side", Said("Na innym boku")),
    ("Only at {n}%", Said("Tylko w skali {n}%")),
    ("About {grams} g, {meters} m", Said("Około {grams} g, {meters} m")),
    (
        "It has only points, and no surface that could be printed",
        Said("Ma tylko punkty, bez powierzchni, którą można by wydrukować"),
    ),
    ("Looking for faults", Said("Szukanie wad")),
    ("{name} repaired", Said("{name} naprawiony")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Sprawdź model przed drukiem"),
            (Few, "Sprawdź {n} modele przed drukiem"),
            (Many, "Sprawdź {n} modeli przed drukiem"),
            (Other, "Sprawdź {n} modeli przed drukiem"),
        ]),
    ),
    ("Go on checking", Said("Sprawdzaj dalej")),
    (
        "Repair {n} models",
        Counted(&[
            (One, "Napraw"),
            (Few, "Napraw {n} modele"),
            (Many, "Napraw {n} modeli"),
            (Other, "Napraw {n} modeli"),
        ]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said(
            "Czerwony: dziury i trójkąty zwrócone do środka. Pomarańczowy: krawędzie wspólne dla więcej niż dwóch trójkątów.",
        ),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said("Jest maleńki. Jeśli jego liczby to nie milimetry, przekonwertuj go i wybierz tam jego jednostkę"),
    ),
    ("Loose parts", Said("Luźne części")),
    ("Fits the printer", Said("Mieści się w drukarce")),
    (
        "“{name}” is written, and a printer can make it",
        Said("Zapisano „{name}” i drukarka może go wykonać"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("Zapisano „{name}”, ale nie wszystko dało się naprawić"),
    ),
    ("Result", Said("Wynik")),
    ("Plastic for all of them", Said("Tworzywo na wszystkie")),
    ("Front", Said("Przód")),
    ("Side", Said("Bok")),
    ("Above", Said("Góra")),
    ("Corner", Said("Narożnik")),
    ("Turns it", Said("Obraca go")),
    ("Moves it", Said("Przesuwa go")),
    ("Dragging", Said("Przeciąganie")),
    (
        "A printer can make it as it is",
        Said("Drukarka może go wykonać bez zmian"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("Drukarka może go wykonać. Naprawa usuwa niepotrzebne trójkąty"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("Drukarka będzie miała z nim kłopot. Naprawa zapisuje obok niego poprawioną kopię"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said(
            "Niektóre powierzchnie stykają się na jednej krawędzi, więc slicer musi zgadywać, co jest w środku. Większość robi to dobrze",
        ),
    ),
    ("Ready", Said("Gotowy")),
    ("Nearly ready", Said("Prawie gotowy")),
    ("Needs repair", Said("Wymaga naprawy")),
    ("Shared edges", Said("Wspólne krawędzie")),
    ("Holes", Said("Dziury")),
    ("Triangles facing inwards", Said("Trójkąty zwrócone do środka")),
    ("Triangles there twice", Said("Podwójne trójkąty")),
    ("Triangles without an area", Said("Trójkąty bez pola")),
    ("Fault", Said("Wada")),
    ("Before", Said("Przed")),
    ("After", Said("Po")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("Jego obrazy wypukłości, połysku i świecenia zostaną pominięte"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "Brakuje obrazu „{name}”"),
            (Few, "Brakuje {n} obrazów, na przykład „{name}”"),
            (Many, "Brakuje {n} obrazów, na przykład „{name}”"),
            (Other, "Brakuje {n} obrazów, na przykład „{name}”"),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("Jest uszkodzony, bo brakuje części, której potrzebuje inna"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("Jest w starej wersji glTF, której nie można tu odczytać"),
    ),
    ("It isn't a 3D model", Said("To nie jest model 3D")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("Brakuje „{name}”, w którym jest jego kształt"),
    ),
    ("It is cut off", Said("Jest ucięty")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("Ma liczby takiego rodzaju, jakiego nie ma w glTF"),
    ),
    ("Its animations stay behind", Said("Jego animacje zostaną pominięte")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("Jego obrazy są spakowane jako KTX2, czego nie można tu pokazać"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("Jest spakowany metodą {packed}, której nie można tu odczytać"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("Zawarte w nim punkty i linie nie są pokazane"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("Pochodzi z kompilatora i zawiera część programu, a nie model 3D"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("Nie ma jego kolorów, bo brakuje „{name}”"),
    ),
    ("It is empty", Said("Jest pusty")),
    (
        "It is broken and can't be read",
        Said("Jest uszkodzony i nie można go odczytać"),
    ),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("Jego liczby są zapisane w nieznany sposób: „{word}”"),
    ),
    (
        "The file ends too early, so something is missing",
        Said("Plik kończy się zbyt wcześnie, więc czegoś brakuje"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("To podpisana lista systemu Windows, a nie model 3D"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("Zawiera napisy, a nie model 3D"),
    ),
    ("Filament {n}", Said("Filament {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("To nie jest 3MF albo brakuje jego końca"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("Jest spakowany w sposób, którego nie można tu odczytać"),
    ),
    (
        "“{name}” in it is broken",
        Said("Zawarty w nim plik „{name}” jest uszkodzony"),
    ),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("Ma tylko punkty, a {format} ma miejsce tylko na powierzchnie"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("Żaden z jego trójkątów nie ma pola, a 3MF nie ma na takie miejsca"),
    ),
];
