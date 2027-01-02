//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Aus der Liste entfernen")),
    ("Folders with projects", Said("Ordner mit Projekten")),
    ("Folder", Said("Ordner")),
    ("Projects", Said("Projekte")),
    ("Back", Said("Zurück")),
    ("Add a folder…", Said("Ordner hinzufügen…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "In welchen Ordnern liegen Ihre Projekte? Alles darunter wird gefunden: jedes Git-Repository und jeder Ordner mit einer Datei wie package.json, Cargo.toml oder App.csproj.",
        ),
    ),
    (
        "Pick a folder with projects in it",
        Said("Ordner mit Projekten auswählen"),
    ),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: bisher {n} Datei"),
            (Other, "{folder}: bisher {n} Dateien"),
        ]),
    ),
    ("All", Said("Alle")),
    ("Not committed", Said("Nicht committet")),
    ("Not pushed", Said("Nicht gepusht")),
    ("No server", Said("Ohne Server")),
    ("Name", Said("Name")),
    ("Show", Said("Anzeigen")),
    (
        "None of your projects is like this.",
        Said("Keines Ihrer Projekte ist so."),
    ),
    (
        "There are no projects in these folders.",
        Said("In diesen Ordnern gibt es keine Projekte."),
    ),
    ("Folders…", Said("Ordner…")),
    ("Look again", Said("Erneut suchen")),
    ("Free up space…", Said("Speicherplatz freigeben…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (
                One,
                "{n} von {all} Projekten enthält Arbeit, die noch auf keinem Server liegt.",
            ),
            (
                Other,
                "{n} von {all} Projekten enthalten Arbeit, die noch auf keinem Server liegt.",
            ),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("Git ist nicht auf diesem PC, daher ist über Commits nichts bekannt. Sie bekommen es auf git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git kann einige dieser Projekte nicht lesen. „git status“ in ihren Ordnern sagt, warum"),
    ),
    ("Project", Said("Projekt")),
    ("Kind", Said("Art")),
    ("Branch", Said("Branch")),
    ("Changes", Said("Änderungen")),
    ("Stashes", Said("Stashes")),
    ("To push", Said("Zu pushen")),
    ("To pull", Said("Zu pullen")),
    ("Last worked on", Said("Zuletzt bearbeitet")),
    ("Can be freed", Said("Freizugeben")),
    ("not in Git", Said("nicht in Git")),
    ("Git can't read it", Said("für Git nicht lesbar")),
    ("no branch", Said("kein Branch")),
    ("no server", Said("kein Server")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} liegen im Papierkorb. Der Platz wird frei, sobald Sie ihn leeren"),
    ),
    ("Free up space", Said("Speicherplatz freigeben")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("Builds, Pakete und Caches, die die Werkzeuge eines Projekts bei Bedarf neu erstellen."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("Anfangs sind die angehakt, die seit einem Monat niemand angerührt hat."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Hier gibt es nichts, was die Werkzeuge eines Projekts neu erstellen könnten."),
    ),
    (
        "Move {size} to the Recycle Bin",
        Said("{size} in den Papierkorb verschieben"),
    ),
    ("Folders", Said("Ordner")),
    ("Made by", Said("Erstellt von")),
    ("Last changed", Said("Zuletzt geändert")),
    ("Size", Said("Größe")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "Git ist nicht auf diesem PC. Nur Git weiß, was von einem Repository bleiben muss, daher sind Repositorys ausgelassen",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("Git kann diese Projekte nicht lesen, daher sind sie ausgelassen. „git status“ sagt dort, warum: {paths}"),
    ),
];
