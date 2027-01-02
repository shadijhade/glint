//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("Sie haben dem Plugin nicht erlaubt, {host} zu erreichen"),
    ),
    (
        "The server doesn't take this user and password",
        Said("Der Server akzeptiert diesen Benutzer und dieses Kennwort nicht"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("Diese Adresse spricht kein WebDAV"),
    ),
    (
        "The folder that it goes into isn't there",
        Said("Der Zielordner ist nicht da"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("Es ist auf dem Server gesperrt, weil jemand es geöffnet hat"),
    ),
    (
        "The server wants a user and a password",
        Said("Der Server verlangt Benutzer und Kennwort"),
    ),
    ("This server can't do that", Said("Dieser Server kann das nicht")),
    (
        "The server didn't rename all that is in it",
        Said("Der Server hat nicht alles darin umbenannt"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("Der Server hat nicht alles darin gelöscht"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("Der Server verlangt eine Anmeldung, die dieses Plugin nicht beherrscht"),
    ),
    ("Servers", Said("Server")),
    ("Download…", Said("Herunterladen…")),
    ("Rename…", Said("Umbenennen…")),
    ("Copy a link…", Said("Link kopieren…")),
    ("Delete…", Said("Löschen…")),
    ("New folder…", Said("Neuer Ordner…")),
    ("All servers", Said("Alle Server")),
    ("Delete from “{name}”?", Said("Von „{name}“ löschen?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("Die meisten Server haben keinen Papierkorb. Was dort gelöscht wird, ist weg"),
    ),
    ("Files", Said("Dateien")),
    ("Folders", Said("Ordner")),
    ("Size", Said("Größe")),
    ("Name", Said("Name")),
    ("Delete for good", Said("Endgültig löschen")),
    ("Cancel", Said("Abbrechen")),
    ("“{name}”: {reason}", Said("„{name}“: {reason}")),
    ("Download to", Said("Herunterladen nach")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} Datei ist in „{folder}“"),
            (Other, "{n} Dateien sind in „{folder}“"),
        ]),
    ),
    ("Open the folder", Said("Ordner öffnen")),
    (
        "Fill in the server's name or address",
        Said("Geben Sie den Namen oder die Adresse des Servers ein"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("„{address}“ ist kein Servername"),
    ),
    (
        "Fill in the address of the server",
        Said("Geben Sie die Adresse des Servers ein"),
    ),
    (
        "“{address}” isn't the address of a server",
        Said("„{address}“ ist keine Serveradresse"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Geben Sie Benutzer und Kennwort unten ein, nicht in der Adresse"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "Bisher {n} Datei oder Ordner"),
            (Other, "Bisher {n} Dateien und Ordner"),
        ]),
    ),
    ("There is nothing in it.", Said("Es ist leer.")),
    ("Find", Said("Suchen")),
    ("A part of the name", Said("Ein Teil des Namens")),
    ("Changed", Said("Geändert")),
    ("Open", Said("Öffnen")),
    ("Shown: {n} of {all}", Said("Angezeigt: {n} von {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Geben Sie das Kennwort neu ein. Das bisherige war für einen anderen Server"),
    ),
    ("Change “{name}”", Said("„{name}“ ändern")),
    ("Add a server", Said("Server hinzufügen")),
    ("Kind", Said("Art")),
    ("Name in the list", Said("Name in der Liste")),
    ("Empty: the one that it has itself", Said("Leer: der eigene Name")),
    ("Save", Said("Speichern")),
    ("Add", Said("Hinzufügen")),
    ("Keep it anyway", Said("Trotzdem behalten")),
    (
        "Stays as it is while this is empty",
        Said("Bleibt, wie es ist, solange das leer ist"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Für Linux-Server, Webspace und NAS. Das ssh von Windows meldet sich mit Ihrem Schlüssel an."),
    ),
    ("Server", Said("Server")),
    ("User", Said("Benutzer")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Leer: wie in Ihren SSH-Einstellungen oder wie Sie hier heißen"),
    ),
    ("Port", Said("Port")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Leer: 22 oder wie in Ihren SSH-Einstellungen"),
    ),
    ("Key file", Said("Schlüsseldatei")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Leer: die Schlüssel in Ihrem Ordner .ssh und die von ssh-agent"),
    ),
    ("Folder to begin in", Said("Startordner")),
    ("Empty: your home folder", Said("Leer: Ihr persönlicher Ordner")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "Nötig ist ein Schlüssel, kein Kennwort. Wenn Sie noch keinen haben, führen Sie `ssh-keygen` in einem Terminal aus. Fügen Sie dann die Zeile aus `.ssh\\id_ed25519.pub` auf dem Server zu `~/.ssh/authorized_keys` hinzu. Ein Schlüssel mit Passphrase muss in ssh-agent sein: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Für Nextcloud, ownCloud, NAS und andere Webserver."),
    ),
    ("Address", Said("Adresse")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud zeigt sie in „Dateien“ unter den Einstellungen unten links"),
    ),
    ("Password", Said("Kennwort")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("Bei Zwei-Faktor-Anmeldung erstellen Sie dort in den Einstellungen Ihres Kontos ein App-Passwort"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Für Amazon S3, Cloudflare R2, Backblaze B2, MinIO und alle, die dieselbe Sprache sprechen."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("Oft Endpoint genannt. Bei Amazon steht Ihre Region darin, bei Cloudflare Ihr Konto"),
    ),
    ("Key ID", Said("Schlüssel-ID")),
    (
        "Empty: only what everybody may see",
        Said("Leer: nur, was jeder sehen darf"),
    ),
    ("Secret key", Said("Geheimer Schlüssel")),
    ("Bucket", Said("Bucket")),
    (
        "Empty: all that the key can list",
        Said("Leer: alle, die der Schlüssel auflisten kann"),
    ),
    (
        "The address is that of this bucket alone",
        Said("Die Adresse gehört nur zu diesem Bucket"),
    ),
    ("Region", Said("Region")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Leer: die in der Adresse oder die, die der Dienst nennt"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("Mit http können andere im selben Netzwerk mitlesen. Nehmen Sie https, wo der Server es bietet"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Der Link ist kopiert. Wer ihn öffnet, muss sich anmelden"),
    ),
    ("1 hour", Said("1 Stunde")),
    ("1 day", Said("1 Tag")),
    ("7 days", Said("7 Tage")),
    ("A link to “{name}”", Said("Ein Link zu „{name}“")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("Wer ihn hat, kann die Datei ohne Schlüssel herunterladen, bis die Zeit abgelaufen ist."),
    ),
    ("It holds for", Said("Er gilt")),
    ("Copy", Said("Kopieren")),
    ("The link is copied", Said("Der Link ist kopiert")),
    ("Your servers", Said("Ihre Server")),
    ("In your SSH settings", Said("In Ihren SSH-Einstellungen")),
    ("Change…", Said("Ändern…")),
    ("Remove…", Said("Entfernen…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said(
            "Es gibt noch keinen Server. Fügen Sie einen mit SFTP, WebDAV oder S3 hinzu, um seine Dateien hier zu sehen.",
        ),
    ),
    ("Add a server…", Said("Server hinzufügen…")),
    ("Remove “{name}”?", Said("„{name}“ entfernen?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said(
            "Er verschwindet aus dieser Liste, samt Kennwort oder Schlüssel. Auf dem Server selbst ändert sich nichts.",
        ),
    ),
    ("Remove", Said("Entfernen")),
    ("Back", Said("Zurück")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("Von so einer Datei gibt es hier nichts zu sehen. Laden Sie sie herunter, um sie zu öffnen"),
    ),
    ("This is its beginning.", Said("Das ist der Anfang.")),
    ("New folder in “{folder}”", Said("Neuer Ordner in „{folder}“")),
    ("Make it", Said("Erstellen")),
    ("Rename “{name}”", Said("„{name}“ umbenennen")),
    ("Rename", Said("Umbenennen")),
    (
        "{n} files so far",
        Counted(&[(One, "Bisher {n} Datei"), (Other, "Bisher {n} Dateien")]),
    ),
    ("Fill in a name", Said("Geben Sie einen Namen ein")),
    (
        "A name can't have a “/” in it",
        Said("Ein Name kann kein „/“ enthalten"),
    ),
    (
        "A name can't be only dots",
        Said("Ein Name kann nicht nur aus Punkten bestehen"),
    ),
    ("Send to a server", Said("An einen Server senden")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "{n} Datei an „{server}“ gesendet"),
            (Other, "{n} Dateien an „{server}“ gesendet"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[(One, "{n} Datei war schon da"), (Other, "{n} Dateien waren schon da")]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("„{name}“ kommt in den Ordner, der hier geöffnet ist."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} Element kommt in den Ordner, der hier geöffnet ist."),
            (Other, "{n} Elemente kommen in den Ordner, der hier geöffnet ist."),
        ]),
    ),
    ("Keep both", Said("Beide behalten")),
    ("Replace", Said("Ersetzen")),
    ("Skip", Said("Überspringen")),
    ("Send to “{name}”", Said("An „{name}“ senden")),
    ("When a name is taken", Said("Wenn ein Name vergeben ist")),
    ("Send here", Said("Hierher senden")),
    ("Not all is there yet", Said("Noch ist nicht alles da")),
    (
        "Files that are done: {n} of {all}.",
        Said("Fertige Dateien: {n} von {all}."),
    ),
    ("What is wrong", Said("Was nicht stimmt")),
    ("Try the rest again", Said("Den Rest erneut versuchen")),
    (
        "Is it still the right server?",
        Said("Ist es noch der richtige Server?"),
    ),
    ("Is it the right server?", Said("Ist es der richtige Server?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "„{name}“ zeigt einen anderen Schlüssel als bisher. Entweder wurde er neu eingerichtet, oder jemand anderes antwortet an seiner Stelle. Fragen Sie den Betreiber, bevor Sie weitermachen",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Dieser PC sieht „{name}“ zum ersten Mal. Der Schlüssel, mit dem er sich ausweist:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Vergleichen Sie ihn mit dem, was Ihnen der Betreiber des Servers nennt. Auf dem Server selbst zeigt das hier seine Schlüssel: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Neuen Schlüssel übernehmen")),
    ("It is the right one", Said("Es ist der richtige")),
    (
        "There is no such file or folder on the server",
        Said("Auf dem Server gibt es keine solche Datei und keinen solchen Ordner"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("Der Server erlaubt Ihnen das nicht"),
    ),
    (
        "There is something with this name already",
        Said("Es gibt schon etwas mit diesem Namen"),
    ),
    (
        "There is no room left on the server",
        Said("Auf dem Server ist kein Platz mehr"),
    ),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint lässt Plugins keine Dateien dieses Typs schreiben, da es Programme sein können"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Niemand kann es anfordern, da ein Teil seines Pfads nur aus Punkten besteht"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("Dateien über {size} können nicht an S3 gesendet werden"),
    ),
    (
        "This key isn't allowed to do that",
        Said("Dieser Schlüssel darf das nicht"),
    ),
    (
        "There is no bucket with this name",
        Said("Es gibt keinen Bucket mit diesem Namen"),
    ),
    (
        "The service doesn't know this key ID",
        Said("Der Dienst kennt diese Schlüssel-ID nicht"),
    ),
    ("The secret key is wrong", Said("Der geheime Schlüssel ist falsch")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said(
            "Die Uhr dieses PCs geht falsch. Stellen Sie sie richtig, denn der Dienst vergleicht sie mit seiner eigenen",
        ),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Es liegt in einem Archiv. Lassen Sie es zuerst vom Dienst zurückholen"),
    ),
    (
        "The service didn't do it: {words}",
        Said("Der Dienst hat es nicht getan: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Dieser Bucket liegt in der Region {region}. Nehmen Sie die Adresse dieser Region"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Dieser Schlüssel kann die Buckets nicht auflisten. Geben Sie den Namen Ihres Buckets ein"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("Das ist die Adresse eines einzelnen Buckets. Geben Sie auch seinen Namen ein"),
    ),
    ("This address doesn't speak S3", Said("Diese Adresse spricht kein S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3 gibt einer Datei von über 5 GB keinen anderen Namen"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("Die neue Datei kann dort nicht abgelegt werden. Die alte heißt jetzt „{name}“"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("Die neue Datei ist da. Die alte kann nicht entfernt werden und heißt jetzt „{name}“"),
    ),
    (
        "The server's answer is broken",
        Said("Die Antwort des Servers ist beschädigt"),
    ),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said(
            "Der Server schreibt „{text}“, wo er SFTP sprechen sollte. Oft liegt das an einem Befehl in seiner .bashrc",
        ),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("Der Server hat es nicht getan und sagt nicht, warum"),
    ),
    (
        "The server didn't do it: {words}",
        Said("Der Server hat es nicht getan: {words}"),
    ),
    ("The server doesn't speak SFTP", Said("Der Server spricht kein SFTP")),
    ("The server has hung up", Said("Der Server hat die Verbindung getrennt")),
    (
        "The server shows another key than before",
        Said("Der Server zeigt einen anderen Schlüssel als bisher"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Dieser PC kennt den Server noch nicht"),
    ),
    (
        "There is no key at {path}",
        Said("Unter {path} gibt es keinen Schlüssel"),
    ),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said(
            "Andere können Ihre Schlüsseldatei lesen, daher verwendet ssh sie nicht. Lassen Sie nur sich selbst darauf zugreifen",
        ),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "Der Server akzeptiert keinen Ihrer Schlüssel. Der öffentliche muss dort in ~/.ssh/authorized_keys stehen. Hat Ihrer eine Passphrase, fügen Sie ihn zuerst zu ssh-agent hinzu",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("Es gibt keinen Server namens „{host}“"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("Der Server nimmt dort kein SSH an. Stimmt der Port?"),
    ),
    ("The server doesn't answer", Said("Der Server antwortet nicht")),
    ("The server has no SFTP", Said("Der Server hat kein SFTP")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "Diesem ssh lässt sich der Schlüssel eines Servers nicht mitteilen. Führen Sie einmal „{command}“ in einem Terminal aus, bestätigen Sie den Schlüssel, und versuchen Sie es hier noch einmal",
        ),
    ),
    (
        "ssh can't connect: {words}",
        Said("ssh kann keine Verbindung herstellen: {words}"),
    ),
    (
        "The server doesn't show its key",
        Said("Der Server zeigt seinen Schlüssel nicht"),
    ),
    (
        "It is a link to another folder. Choose that one itself",
        Said("Es ist ein Link zu einem anderen Ordner. Wählen Sie diesen selbst"),
    ),
    ("{done} of {all}: {name}", Said("{done} von {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("Der Server nimmt so große Dateien nicht an"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("Der Server verweist auf {address}. Versuchen Sie diese Adresse"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("Der Server versteht das nicht. Vielleicht nimmt er dort nur https an"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("Der Server hat es nicht getan. Seine Antwort war {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("Die Antwort des Servers kann nicht gelesen werden"),
    ),
];
