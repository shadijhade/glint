//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("Es kann nicht auf Löcher geprüft werden, da es mehr als {n} Dreiecke hat"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("Keines seiner Dreiecke hat eine Fläche, also gibt es keine Oberfläche, die gedruckt werden könnte"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("Es ist zu groß für den Speicher, den ein Plugin hat"),
    ),
    ("There is no 3D model in it", Said("Es ist kein 3D-Modell darin")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Said("Es hat {n} Punkte, und einer von {step} davon wird gezeigt"),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "Die Datei ist nicht geschrieben"),
            (Other, "{done} von {n} Dateien sind geschrieben"),
        ]),
    ),
    ("File", Said("Datei")),
    ("What is wrong", Said("Was nicht stimmt")),
    (
        "{n} files are written",
        Counted(&[
            (One, "Die Datei ist geschrieben"),
            (Other, "{n} Dateien sind geschrieben"),
        ]),
    ),
    (
        "Convert {n} models",
        Counted(&[(One, "Ein Modell konvertieren"), (Other, "{n} Modelle konvertieren")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "Konvertieren"), (Other, "{n} Dateien konvertieren")]),
    ),
    ("New format", Said("Neues Format")),
    ("New unit", Said("Neue Einheit")),
    ("New up axis", Said("Neue Hochachse")),
    ("Old unit", Said("Alte Einheit")),
    ("Old up axis", Said("Alte Hochachse")),
    ("New file", Said("Neue Datei")),
    ("Dimensions", Said("Abmessungen")),
    ("Triangles", Said("Dreiecke")),
    ("Points", Said("Punkte")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("{format} hat keinen Platz für Farben, deshalb bleiben sie zurück"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("{format} hat keinen Platz für die Bilder darauf, deshalb bleiben sie zurück"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("{format} hat keinen Platz für Farben, die über einem Bild liegen, deshalb bleiben sie zurück"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("{format} hat keinen Platz für {n} Teile, deshalb werden sie eins"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said(
            "{format} hat keinen Platz für Orte, die so weit von null entfernt sind, deshalb rückt das Modell näher heran",
        ),
    ),
    ("mm", Said("mm")),
    ("cm", Said("cm")),
    ("m", Said("m")),
    ("in", Said("Zoll")),
    ("Up axis", Said("Hochachse")),
    ("Looking for holes", Said("Löcher werden gesucht")),
    ("Parts", Said("Teile")),
    ("Materials", Said("Materialien")),
    ("Made with", Said("Erstellt mit")),
    ("Title", Said("Titel")),
    ("Author", Said("Autor")),
    ("Surface", Said("Oberfläche")),
    ("Volume", Said("Volumen")),
    ("Closed", Said("Geschlossen")),
    ("Yes", Said("Ja")),
    ("{n} holes", Counted(&[(One, "{n} Loch"), (Other, "{n} Löcher")])),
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
            (One, "Ein Bild darauf kann nicht gelesen werden"),
            (Other, "{n} Bilder darauf können nicht gelesen werden"),
        ]),
    ),
    ("Model", Said("Modell")),
    ("Show it", Said("Zeigen")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "{n} beschädigtes Dreieck ist weggelassen"),
            (Other, "{n} beschädigte Dreiecke sind weggelassen"),
        ]),
    ),
    ("As it is", Said("Wie es ist")),
    ("Edges", Said("Kanten")),
    ("Shape", Said("Form")),
    ("Show", Said("Anzeigen")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Ein Bild eines Modells speichern"),
            (Other, "Bilder von {n} Modellen speichern"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[(One, "Bild speichern"), (Other, "{n} Bilder speichern")]),
    ),
    ("The picture is too large", Said("Das Bild ist zu groß")),
    ("Transparent", Said("Transparent")),
    ("White", Said("Weiß")),
    ("Dark", Said("Dunkel")),
    ("Another color", Said("Andere Farbe")),
    ("Width", Said("Breite")),
    ("Height", Said("Höhe")),
    ("Background", Said("Hintergrund")),
    ("Color", Said("Farbe")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("Das Bild ist zu groß für ein Modell mit {n} Dreiecken"),
    ),
    ("Nylon", Said("Nylon")),
    ("Printer width", Said("Breite des Druckers")),
    ("Printer depth", Said("Tiefe des Druckers")),
    ("Printer height", Said("Höhe des Druckers")),
    ("Plastic", Said("Kunststoff")),
    ("Infill", Said("Füllung")),
    ("On another side", Said("Auf einer anderen Seite")),
    ("Only at {n}%", Said("Nur mit {n} %")),
    ("About {grams} g, {meters} m", Said("Etwa {grams} g, {meters} m")),
    (
        "It has only points, and no surface that could be printed",
        Said("Es hat nur Punkte und keine Oberfläche, die gedruckt werden könnte"),
    ),
    ("Looking for faults", Said("Fehler werden gesucht")),
    ("{name} repaired", Said("{name} repariert")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Ein Modell für den Druck prüfen"),
            (Other, "{n} Modelle für den Druck prüfen"),
        ]),
    ),
    ("Go on checking", Said("Weiter prüfen")),
    (
        "Repair {n} models",
        Counted(&[(One, "Reparieren"), (Other, "{n} Modelle reparieren")]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said(
            "Rot: Löcher und Dreiecke, die nach innen zeigen. Orange: Kanten, die sich mehr als zwei Dreiecke teilen.",
        ),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said(
            "Es ist winzig. Wenn seine Zahlen keine Millimeter sind, konvertieren Sie es und wählen dort seine Einheit",
        ),
    ),
    ("Loose parts", Said("Lose Teile")),
    ("Fits the printer", Said("Passt in den Drucker")),
    (
        "“{name}” is written, and a printer can make it",
        Said("„{name}“ ist geschrieben, und ein Drucker kann es herstellen"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("„{name}“ ist geschrieben, aber nicht alles ließ sich reparieren"),
    ),
    ("Result", Said("Ergebnis")),
    ("Plastic for all of them", Said("Kunststoff für alle")),
    ("Front", Said("Vorn")),
    ("Side", Said("Seite")),
    ("Above", Said("Oben")),
    ("Corner", Said("Ecke")),
    ("Turns it", Said("Dreht es")),
    ("Moves it", Said("Verschiebt es")),
    ("Dragging", Said("Ziehen")),
    (
        "A printer can make it as it is",
        Said("Ein Drucker kann es so herstellen, wie es ist"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("Ein Drucker kann es herstellen. Reparieren nimmt die Dreiecke heraus, die nicht gebraucht werden"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("Ein Drucker wird damit Schwierigkeiten haben. Reparieren schreibt eine reparierte Kopie daneben"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said(
            "Einige Flächen treffen sich an einer Kante, deshalb muss ein Slicer raten, was innen ist. Die meisten liegen richtig",
        ),
    ),
    ("Ready", Said("Bereit")),
    ("Nearly ready", Said("Fast bereit")),
    ("Needs repair", Said("Braucht Reparatur")),
    ("Shared edges", Said("Geteilte Kanten")),
    ("Holes", Said("Löcher")),
    ("Triangles facing inwards", Said("Nach innen zeigende Dreiecke")),
    ("Triangles there twice", Said("Doppelte Dreiecke")),
    ("Triangles without an area", Said("Dreiecke ohne Fläche")),
    ("Fault", Said("Fehler")),
    ("Before", Said("Vorher")),
    ("After", Said("Nachher")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("Seine Bilder für Unebenheiten, Glanz und Leuchten bleiben zurück"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "Das Bild „{name}“ fehlt"),
            (Other, "{n} Bilder fehlen, etwa „{name}“"),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("Es ist beschädigt, denn es fehlt ein Teil, den ein anderer braucht"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("Es ist in einer alten Version von glTF, die hier nicht gelesen werden kann"),
    ),
    ("It isn't a 3D model", Said("Es ist kein 3D-Modell")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("Es fehlt „{name}“ mit seiner Form"),
    ),
    ("It is cut off", Said("Es ist abgeschnitten")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("Es hat Zahlen einer Art, die es in glTF nicht gibt"),
    ),
    ("Its animations stay behind", Said("Seine Animationen bleiben zurück")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("Seine Bilder sind als KTX2 gepackt, was hier nicht gezeigt werden kann"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("Es ist mit {packed} gepackt, was hier nicht gelesen werden kann"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("Die Punkte und Linien darin werden nicht gezeigt"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("Es kommt von einem Compiler und enthält einen Teil eines Programms, kein 3D-Modell"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("Seine Farben sind nicht da, weil „{name}“ fehlt"),
    ),
    ("It is empty", Said("Es ist leer")),
    (
        "It is broken and can't be read",
        Said("Es ist beschädigt und kann nicht gelesen werden"),
    ),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("Seine Zahlen sind auf eine unbekannte Weise geschrieben: „{word}“"),
    ),
    (
        "The file ends too early, so something is missing",
        Said("Die Datei endet zu früh, deshalb fehlt etwas"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("Es ist eine signierte Liste von Windows, kein 3D-Modell"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("Es enthält Untertitel, kein 3D-Modell"),
    ),
    ("Filament {n}", Said("Filament {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("Es ist kein 3MF, oder das Ende fehlt"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("Es ist auf eine Weise gepackt, die hier nicht gelesen werden kann"),
    ),
    ("“{name}” in it is broken", Said("„{name}“ darin ist beschädigt")),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("Es hat nur Punkte, und {format} hat nur Platz für Flächen"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("Keines seiner Dreiecke hat eine Fläche, und 3MF hat keinen Platz für solche"),
    ),
];
