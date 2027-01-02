//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("Von woanders")),
    ("installed", Said("installiert")),
    ("Install", Said("Installieren")),
    (
        "Install {n} programs",
        Counted(&[
            (One, "{n} Programm installieren"),
            (Other, "{n} Programme installieren"),
        ]),
    ),
    ("Where to save the list", Said("Wo die Liste gespeichert wird")),
    ("Writing the list", Said("Die Liste wird geschrieben")),
    ("“{file}” is in “{folder}”", Said("„{file}“ liegt in „{folder}“")),
    ("The folder with the list", Said("Der Ordner mit der Liste")),
    (
        "There is no list of programs in “{folder}”",
        Said("In „{folder}“ gibt es keine Programmliste"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said(
            "Speichern Sie die Liste Ihrer Programme, nehmen Sie sie auf einen anderen PC mit und installieren Sie sie dort über diese Seite.",
        ),
    ),
    ("Save the list…", Said("Liste speichern…")),
    ("Open a list…", Said("Liste öffnen…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Einige davon sind aus Scoop, das nicht auf diesem PC ist. Holen Sie es zuerst von scoop.sh"),
    ),
    ("Program", Said("Programm")),
    ("From", Said("Von")),
    (
        "Asking what is installed",
        Said("Es wird abgefragt, was installiert ist"),
    ),
    ("Find", Said("Suchen")),
    ("A part of the name", Said("Ein Teil des Namens")),
    ("Version", Said("Version")),
    ("{n} of {all} programs", Said("{n} von {all} Programmen")),
    ("Show more", Said("Mehr anzeigen")),
    ("Remove…", Said("Entfernen…")),
    ("Programs of winget.json", Said("Programme von winget.json")),
    ("Programs of Scoop.json", Said("Programme von Scoop.json")),
    (
        "Asking {manager} about “{name}”",
        Said("{manager} wird nach „{name}“ gefragt"),
    ),
    ("On this PC", Said("Auf diesem PC")),
    ("Folder", Said("Ordner")),
    ("What is new", Said("Neuerungen")),
    ("Back", Said("Zurück")),
    ("Update", Said("Aktualisieren")),
    ("Don't skip it any more", Said("Nicht mehr überspringen")),
    ("Skip this one", Said("Diese überspringen")),
    ("Remove “{name}”", Said("„{name}“ entfernen")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("Scoop löscht den Ordner des Programms. Seine Einstellungen bleiben, falls Sie es wieder installieren."),
    ),
    ("Remove its settings, too", Said("Auch die Einstellungen entfernen")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("Windows entfernt es mit allem, was es für sich gespeichert hat."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said(
            "Das übernimmt sein eigenes Deinstallationsprogramm, das Sie etwas fragen kann. Was es gespeichert hat, bleibt oft.",
        ),
    ),
    ("Remove", Said("Entfernen")),
    ("Looking for “{words}”", Said("„{words}“ wird gesucht")),
    ("Scoop is still looking", Said("Scoop sucht noch")),
    (
        "Nothing was found for “{words}”",
        Said("Für „{words}“ wurde nichts gefunden"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Es gibt mehr als diese. Mit einem weiteren Wort werden es weniger."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Programme, die sich lohnen. Sie sind frei, und ihr Code auch."),
    ),
    ("What it is for", Said("Wofür es ist")),
    ("Look for", Said("Suchen nach")),
    ("A name, or what it is for", Said("Ein Name oder ein Zweck")),
    ("Search", Said("Suchen")),
    ("Clear", Said("Leeren")),
    ("Updates", Said("Updates")),
    ("Installed", Said("Installiert")),
    ("Get more", Said("Mehr holen")),
    ("Take along", Said("Mitnehmen")),
    ("Programs", Said("Programme")),
    ("Show", Said("Anzeigen")),
    ("winget isn't on this PC", Said("winget ist nicht auf diesem PC")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said("Es kommt mit „App Installer“ aus dem [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)."),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Dieses winget ist alt und kürzt lange Namen, daher fehlen Programme. Aktualisieren Sie „App Installer“ im Microsoft Store",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("Die Quellen von winget haben Bedingungen. Bevor Sie ihnen zustimmen, sagt es nichts"),
    ),
    ("I agree", Said("Ich stimme zu")),
    (
        "Its own installer failed, with the code {code}",
        Said("Sein eigenes Installationsprogramm ist mit dem Code {code} gescheitert"),
    ),
    ("It didn't say why", Said("Es hat keinen Grund genannt")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("Die Programmlisten von Scoop sind alt, daher können neuere Versionen fehlen"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("Scoop konnte nicht nach neuen Programmlisten suchen, daher können neuere Versionen fehlen"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("Scoop sagt nicht, was es hat: {reason}"),
    ),
    ("Looking for newer versions", Said("Neuere Versionen werden gesucht")),
    ("Get new lists", Said("Neue Listen holen")),
    ("Newest", Said("Neueste")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Öffnen Sie eines, um zu sehen, was darin neu ist, oder um es zu überspringen."),
    ),
    ("Everything is up to date", Said("Alles ist auf dem neuesten Stand")),
    ("Look again", Said("Erneut suchen")),
    (
        "Update {n} programs",
        Counted(&[
            (One, "{n} Programm aktualisieren"),
            (Other, "{n} Programme aktualisieren"),
        ]),
    ),
    ("Update to {version}", Said("Auf {version} aktualisieren")),
    ("Add this bucket to Scoop", Said("Diesen Bucket zu Scoop hinzufügen")),
    ("All is done", Said("Alles ist erledigt")),
    ("{done} of {all} are done", Said("{done} von {all} sind erledigt")),
    ("What", Said("Was")),
    ("State", Said("Stand")),
    ("What came of it", Said("Ergebnis")),
    ("What was written for {name}", Said("Ausgabe zu {name}")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said(
            "Lassen Sie diese Seite geöffnet, bis alles erledigt ist. Windows kann Sie zwischendurch um Erlaubnis bitten.",
        ),
    ),
    ("waits", Said("wartet")),
    ("under way", Said("läuft")),
    ("done", Said("erledigt")),
    ("failed", Said("gescheitert")),
    ("not begun", Said("nicht begonnen")),
    ("Stop after this one", Said("Nach diesem aufhören")),
    (
        "Agree to the terms and try again",
        Said("Den Bedingungen zustimmen und erneut versuchen"),
    ),
    ("Try the rest again", Said("Den Rest erneut versuchen")),
    ("Newest version", Said("Neueste Version")),
    ("Publisher", Said("Herausgeber")),
    ("License", Said("Lizenz")),
    ("Released", Said("Veröffentlicht")),
    ("Home page", Said("Startseite")),
    ("Help", Said("Hilfe")),
    ("Privacy", Said("Datenschutz")),
    ("Newer versions", Said("Neuere Versionen")),
    (
        "The version on this PC isn't known",
        Said("Die Version auf diesem PC ist nicht bekannt"),
    ),
    ("These update themselves", Said("Diese aktualisieren sich selbst")),
    ("Skipped", Said("Übersprungen")),
    (
        "Windows asked for permission, and the answer was no",
        Said("Windows hat um Erlaubnis gebeten, und die Antwort war Nein"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Dieses winget ist zu alt. Aktualisieren Sie „App Installer“ im Microsoft Store"),
    ),
    ("It was stopped", Said("Es wurde angehalten")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("Es konnte nicht heruntergeladen werden. Prüfen Sie Ihre Verbindung und versuchen Sie es erneut"),
    ),
    ("It has nothing for this PC", Said("Es hat nichts für diesen PC")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said(
            "Das Heruntergeladene ist nicht das, was der Herausgeber angekündigt hat, und wurde daher nicht geöffnet. Versuchen Sie es in ein paar Tagen erneut",
        ),
    ),
    ("winget doesn't know it any more", Said("winget kennt es nicht mehr")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "winget kennt mehrere Programme mit diesem Namen. Tun Sie es in den Windows-Einstellungen unter „Installierte Apps“",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("Dafür braucht es einen Administrator. Tun Sie es in einem Terminal, das als Administrator läuft"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("Dieser PC lässt keine Programme aus dem Microsoft Store zu"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("Der Microsoft Store konnte es nicht installieren"),
    ),
    (
        "Nothing newer fits this PC",
        Said("Es gibt nichts Neueres, das zu diesem PC passt"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("Die Windows-Prüfung auf schädliche Dateien hat es abgelehnt"),
    ),
    (
        "The download was cut off. Try again",
        Said("Der Download wurde unterbrochen. Versuchen Sie es erneut"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said("Es sagt nicht, wie es entfernt wird. Tun Sie es in den Windows-Einstellungen unter „Installierte Apps“"),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Dieser PC lässt es nicht zu. Fragen Sie, wer ihn betreut"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("Es hat Bedingungen, denen Sie zuerst zustimmen müssen"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("winget erreicht seine Quellen nicht. Prüfen Sie Ihre Verbindung und versuchen Sie es erneut"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("Was es gibt, ist nicht neuer als das, was hier ist"),
    ),
    (
        "Nobody knows which version is here",
        Said("Es ist nicht bekannt, welche Version hier ist"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("Seine Dateien konnten nicht an ihren Platz gelegt werden"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Ein Administrator kann es nicht installieren. Starten Sie Glint ganz normal und versuchen Sie es erneut"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said(
            "Seine Dateien konnten nicht entfernt werden. Schließen Sie, was sie verwendet, und versuchen Sie es erneut",
        ),
    ),
    ("It is installed already", Said("Es ist schon installiert")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("winget soll diese Version behalten. In einem Terminal beendet „winget pin remove“ das"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("Der Microsoft Store ist beschäftigt. Versuchen Sie es später erneut"),
    ),
    (
        "The download was empty. Try again later",
        Said("Der Download war leer. Versuchen Sie es später erneut"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said(
            "Die neue Version wird auf andere Weise installiert. Entfernen Sie zuerst die alte und installieren Sie dann die neue",
        ),
    ),
    (
        "It is running. Close it, then try again",
        Said("Es läuft gerade. Schließen Sie es und versuchen Sie es erneut"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Eine andere Installation läuft. Versuchen Sie es erneut, wenn sie fertig ist"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Eine seiner Dateien wird verwendet. Schließen Sie, was sie verwendet, und versuchen Sie es erneut"),
    ),
    (
        "It needs another program that isn't here",
        Said("Es braucht ein anderes Programm, das hier fehlt"),
    ),
    ("The disk is full", Said("Der Datenträger ist voll")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("Es ist nicht genug Arbeitsspeicher frei. Schließen Sie einige Programme und versuchen Sie es erneut"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("Sein Installationsprogramm braucht das Internet. Prüfen Sie Ihre Verbindung und versuchen Sie es erneut"),
    ),
    (
        "Restart Windows to finish it",
        Said("Starten Sie Windows neu, um es abzuschließen"),
    ),
    (
        "Restart Windows first, then try again",
        Said("Starten Sie zuerst Windows neu und versuchen Sie es dann erneut"),
    ),
    (
        "Windows restarts to finish it",
        Said("Windows wird neu gestartet, um es abzuschließen"),
    ),
    ("It was cancelled", Said("Es wurde abgebrochen")),
    (
        "Another version of it is here already",
        Said("Eine andere Version davon ist schon hier"),
    ),
    (
        "A newer version of it is here already",
        Said("Eine neuere Version davon ist schon hier"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("Etwas, das es braucht, konnte nicht installiert werden"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Ein anderes Programm verwendet es. Schließen Sie dieses und versuchen Sie es erneut"),
    ),
    (
        "It doesn't run on this Windows",
        Said("Es läuft nicht auf diesem Windows"),
    ),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("Es kann nicht aktualisiert werden. Entfernen Sie es zuerst und installieren Sie es dann neu"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Es wurde für alle Benutzer installiert, daher braucht es einen Administrator. Tun Sie es in einem Terminal, das als Administrator läuft",
        ),
    ),
    ("Scoop doesn't know it any more", Said("Scoop kennt es nicht mehr")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("Scoop braucht dafür Git. Installieren Sie zuerst Git damit"),
    ),
    ("It isn't installed any more", Said("Es ist nicht mehr installiert")),
    ("Web and mail", Said("Web und E-Mail")),
    ("Reading and writing", Said("Lesen und schreiben")),
    ("Pictures", Said("Bilder")),
    ("Music and video", Said("Musik und Video")),
    ("Files and disks", Said("Dateien und Datenträger")),
    ("Passwords and privacy", Said("Kennwörter und Datenschutz")),
    ("Windows itself", Said("Windows selbst")),
    ("Learning and code", Said("Lernen und Code")),
    ("Browser", Said("Browser")),
    ("Mail, calendar and contacts", Said("E-Mail, Kalender und Kontakte")),
    (
        "Private messages, with your phone",
        Said("Private Nachrichten, zusammen mit Ihrem Telefon"),
    ),
    (
        "Documents, tables and slides",
        Said("Dokumente, Tabellen und Präsentationen"),
    ),
    (
        "Small and fast reader for PDF and e-books",
        Said("Kleiner, schneller Reader für PDF und E-Books"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("Bibliothek für E-Books, die es auch konvertiert"),
    ),
    ("Notes, on the phone too", Said("Notizen, auch auf dem Telefon")),
    (
        "Text editor for code and very long files",
        Said("Texteditor für Code und sehr lange Dateien"),
    ),
    (
        "Edits photos and other pictures",
        Said("Bearbeitet Fotos und andere Bilder"),
    ),
    ("Develops raw photos", Said("Entwickelt RAW-Fotos")),
    ("Painting", Said("Malen")),
    (
        "Drawings and logos that can have any size",
        Said("Zeichnungen und Logos in jeder Größe"),
    ),
    ("Models and films in 3D", Said("Modelle und Filme in 3D")),
    (
        "Takes pictures and films of the screen",
        Said("Macht Bilder und Filme vom Bildschirm"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Spielt fast jedes Video und jeden Ton ab"),
    ),
    ("Makes videos smaller", Said("Macht Videos kleiner")),
    ("Cuts videos", Said("Schneidet Videos")),
    (
        "Records and streams the screen and cameras",
        Said("Nimmt Bildschirm und Kameras auf und überträgt sie"),
    ),
    ("Records and cuts sound", Said("Nimmt Ton auf und schneidet ihn")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Packt und entpackt Archive aller Art"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Sendet Dateien an Telefone und PCs in der Nähe"),
    ),
    ("Downloads torrents", Said("Lädt Torrents herunter")),
    ("Shows what fills a disk", Said("Zeigt, was einen Datenträger füllt")),
    (
        "Tells how healthy a disk is",
        Said("Sagt, wie gesund ein Datenträger ist"),
    ),
    (
        "Makes USB sticks that a PC can start from",
        Said("Macht USB-Sticks, von denen ein PC starten kann"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Bewahrt Kennwörter in einer eigenen Datei auf"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Bewahrt Kennwörter für alle Ihre Geräte auf"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Sperrt Datenträger und Ordner mit einem Kennwort"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Kleine Helfer: Fensteranordnungen, Farbauswahl, andere Tasten"),
    ),
    ("Keys and scripts of your own", Said("Eigene Tasten und Skripte")),
    (
        "Remembers all that you copied",
        Said("Merkt sich alles, was Sie kopiert haben"),
    ),
    (
        "Learns with cards, a few each day",
        Said("Lernen mit Karteikarten, jeden Tag ein paar"),
    ),
    (
        "Keeps every version of your code",
        Said("Bewahrt jede Version Ihres Codes auf"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Code-Editor, wie VS Code ohne das, was an Microsoft berichtet"),
    ),
];
