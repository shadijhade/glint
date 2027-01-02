//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("„{name}“ führt nur zu einem anderen Ordner. Wählen Sie stattdessen diesen aus"),
    ),
    ("Looking for pictures", Said("Bilder werden gesucht")),
    (
        "{n} pictures so far",
        Counted(&[(One, "Bisher {n} Bild"), (Other, "Bisher {n} Bilder")]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("Ähnliche Bilder in „{name}“"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("Ähnliche Bilder in {n} Ordnern"),
    ),
    (
        "No two pictures look alike",
        Said("Keine zwei Bilder sind sich ähnlich"),
    ),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Nur die ersten {n} Bilder wurden verglichen. Wählen Sie einen Ordner mit weniger Bildern"),
    ),
    ("Pictures", Said("Bilder")),
    ("Less good ones", Said("Weniger gute")),
    ("Space they take", Said("Belegter Speicherplatz")),
    ("How alike", Said("Wie ähnlich")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said(
            "Ab 95 % ist es meist dasselbe Foto in anderer Größe oder Qualität. Darunter kommen andere aus einer Serie hinzu",
        ),
    ),
    ("Look again", Said("Erneut suchen")),
    ("Best, {width} × {height}", Said("Bestes, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("{like} % ähnlich, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. {n} Bilder")),
    ("Keep only this one", Said("Nur diese Datei behalten")),
    ("Page {page} of {n}", Said("Seite {page} von {n}")),
    ("Back", Said("Zurück")),
    ("Next", Said("Weiter")),
    ("Name", Said("Name")),
    ("Folder", Said("Ordner")),
    ("Pixels", Said("Pixel")),
    ("Size", Said("Größe")),
    ("Changed", Said("Geändert")),
    ("Recycle it", Said("In den Papierkorb")),
    ("“{one}” and “{other}”", Said("„{one}“ und „{other}“")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("„{one}“ und „{other}“, übereinander"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("Der Ordner, der mit „{name}“ verglichen wird"),
    ),
    ("Compare “{name}”", Said("„{name}“ vergleichen")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("Mit welchem Ordner? Er kann auf einem anderen Laufwerk liegen, etwa eine Sicherung."),
    ),
    ("Pick the other folder…", Said("Den anderen Ordner auswählen…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Einer dieser Ordner liegt im anderen. Wählen Sie zwei getrennte"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("Beide sind derselbe Ordner, auf zwei Wegen erreicht"),
    ),
    (
        "{n} files so far",
        Counted(&[(One, "Bisher {n} Datei"), (Other, "Bisher {n} Dateien")]),
    ),
    ("Only in “{name}”: {n}", Said("Nur in „{name}“: {n}")),
    ("Different: {n}", Said("Unterschiedlich: {n}")),
    ("Elsewhere: {n}", Said("Woanders: {n}")),
    ("Both have the same files", Said("Beide haben dieselben Dateien")),
    ("Files that are the same", Said("Gleiche Dateien")),
    ("Show", Said("Anzeigen")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Dateien mit gleichem Namen, gleicher Größe und gleichem Datum gelten als gleich."),
    ),
    ("Compare every byte", Said("Jedes Byte vergleichen")),
    ("Of these elsewhere", Said("Davon woanders")),
    ("Files", Said("Dateien")),
    ("In", Said("In")),
    ("Age", Said("Alter")),
    ("Newer", Said("Neuer")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "{n} Datei ({size}) nach „{name}“ kopieren"),
            (Other, "{n} Dateien ({size}) nach „{name}“ kopieren"),
        ]),
    ),
    ("All files", Said("Alle Dateien")),
    ("Videos", Said("Videos")),
    ("Sound", Said("Ton")),
    ("Documents", Said("Dokumente")),
    ("Other types", Said("Andere Typen")),
    ("Look for", Said("Suchen nach")),
    ("Types", Said("Typen")),
    ("Any size", Said("Jede Größe")),
    ("At least", Said("Mindestens")),
    ("Folders to skip", Said("Ordner auslassen")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (
                One,
                "Alle Kopien von „{name}“ sind markiert, es bliebe also nichts davon übrig",
            ),
            (
                Other,
                "In {n} Gruppen sind alle Dateien markiert, es bliebe also nichts von „{name}“ und anderen übrig",
            ),
        ]),
    ),
    ("Recycle the last ones, too", Said("Auch die letzten in den Papierkorb")),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "{n} Datei in den Papierkorb, {size} freigeben"),
            (Other, "{n} Dateien in den Papierkorb, {size} freigeben"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "{n} Datei in den Papierkorb"),
            (Other, "{n} Dateien in den Papierkorb"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("{size} sind im Papierkorb und werden frei, sobald er geleert wird"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "„{name}“ hat sich seit dem Vergleich geändert und bleibt"),
            (
                Other,
                "{n} Dateien haben sich seit dem Vergleich geändert, etwa „{name}“. Sie bleiben",
            ),
        ]),
    ),
    ("The oldest", Said("Die älteste")),
    ("The newest", Said("Die neueste")),
    ("The one with the shortest path", Said("Die mit dem kürzesten Pfad")),
    ("The one in a folder", Said("Die in einem bestimmten Ordner")),
    ("Keep", Said("Behalten")),
    (
        "Where none is in it, the oldest is kept",
        Said("Liegt keine darin, bleibt die älteste"),
    ),
    ("Stop looking", Said("Suche beenden")),
    (
        "It was stopped before it had seen everything",
        Said("Es wurde beendet, bevor alles durchsucht war"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "„{name}“ ist nur online. Behalten Sie die Datei auf diesem PC, damit sie verglichen wird",
            ),
            (
                Other,
                "{n} Dateien sind nur online, etwa „{name}“. Behalten Sie sie auf diesem PC, damit sie verglichen werden",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "„{name}“ kann nicht gelesen werden"),
            (Other, "{n} Elemente können nicht gelesen werden, etwa „{name}“"),
        ]),
    ),
    ("Looking for files", Said("Dateien werden gesucht")),
    ("Twins in “{name}”", Said("Doppelte Dateien in „{name}“")),
    ("Twins in {n} folders", Said("Doppelte Dateien in {n} Ordnern")),
    ("No two files are the same", Said("Keine zwei Dateien sind gleich")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Nur die ersten {n} Dateien wurden verglichen. Suchen Sie nach einer Art oder nach größeren"),
    ),
    ("Copies", Said("Kopien")),
    (
        "{number}. {n} files of {size}",
        Said("{number}. {n} Dateien zu je {size}"),
    ),
];
