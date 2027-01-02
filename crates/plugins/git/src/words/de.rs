//! German.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Git didn't switch", Said("Git hat nicht gewechselt")),
    (
        "The folder has the files of “{name}” now",
        Said("Im Ordner sind jetzt die Dateien von „{name}“"),
    ),
    ("There is no new branch", Said("Es gibt keinen neuen Branch")),
    (
        "“{name}” is there, and what you commit goes into it",
        Said("„{name}“ ist da, und was Sie committen, kommt hinein"),
    ),
    ("The branch is still there", Said("Der Branch ist noch da")),
    (
        "“{name}” is deleted. Its last commit was {commit}",
        Said("„{name}“ ist gelöscht. Der letzte Commit darin war {commit}"),
    ),
    ("The fetch didn't go through", Said("Der Fetch ist nicht durchgegangen")),
    (
        "This is how it is on the server now",
        Said("So sieht es jetzt auf dem Server aus"),
    ),
    ("There is nothing to pull", Said("Es gibt nichts zu pullen")),
    (
        "Here and on the server there are commits that the other side hasn't. Join them in a terminal: “git pull --no-rebase” makes a merge, and “git pull --rebase” puts yours after theirs",
        Said(
            "Hier und auf dem Server gibt es Commits, die die andere Seite nicht hat. Führen Sie sie in einem Terminal zusammen: „git pull --no-rebase“ macht einen Merge, und „git pull --rebase“ setzt Ihre hinter die anderen",
        ),
    ),
    ("The pull didn't go through", Said("Der Pull ist nicht durchgegangen")),
    (
        "{n} commits are pulled",
        Counted(&[(One, "{n} Commit ist gepullt"), (Other, "{n} Commits sind gepullt")]),
    ),
    ("“{branch}” is pushed", Said("„{branch}“ ist gepusht")),
    (
        "The server has commits that aren't here. Pull them first, in “Branches…”, and then push again",
        Said(
            "Auf dem Server sind Commits, die hier fehlen. Pullen Sie sie zuerst unter „Branches…“, und pushen Sie dann noch einmal",
        ),
    ),
    ("The push didn't go through", Said("Der Push ist nicht durchgegangen")),
    (
        "Only the ends of lines are different: spaces, or line breaks",
        Said("Nur die Zeilenenden sind anders: Leerzeichen oder Zeilenumbrüche"),
    ),
    (
        "It isn't a text that Git can read line by line",
        Said("Es ist kein Text, den Git Zeile für Zeile lesen kann"),
    ),
    (
        "All that is in it comes from one side or the other",
        Said("Alles darin stammt von der einen oder der anderen Seite"),
    ),
    ("No line in it is different", Said("Keine Zeile darin ist anders")),
    ("It is empty", Said("Es ist leer")),
    ("“{path}” before and after", Said("„{path}“ vorher und nachher")),
    ("It gave no reason", Said("Es wurde kein Grund genannt")),
    (
        "Git isn't on this PC. Get it from git-scm.com",
        Said("Git ist nicht auf diesem PC. Sie bekommen es auf git-scm.com"),
    ),
    (
        "Git doesn't trust this folder, as it belongs to another account. If you do, run: {command}",
        Said(
            "Git vertraut diesem Ordner nicht, weil er einem anderen Konto gehört. Wenn Sie ihm vertrauen, führen Sie aus: {command}",
        ),
    ),
    (
        "This is in no Git repository",
        Said("Das liegt in keinem Git-Repository"),
    ),
    (
        "Another Git is at work in this repository. Try again when it is done. If there is none, delete “{path}”",
        Said(
            "In diesem Repository arbeitet gerade ein anderes Git. Versuchen Sie es noch einmal, wenn es fertig ist. Wenn es keines gibt, löschen Sie „{path}“",
        ),
    ),
    (
        "Git doesn't know your name and address yet. Tell it in a terminal: {name}, and then {address}",
        Said(
            "Git kennt Ihren Namen und Ihre Adresse noch nicht. Sagen Sie sie ihm in einem Terminal: {name}, und dann {address}",
        ),
    ),
    (
        "This Git is too old. Get a new one from git-scm.com",
        Said("Dieses Git ist zu alt. Ein neues bekommen Sie auf git-scm.com"),
    ),
    ("Git ended with the code {code}", Said("Git endete mit dem Code {code}")),
    ("conflict", Said("Konflikt")),
    ("In conflict: {kind}", Said("Im Konflikt: {kind}")),
    ("new", Said("neu")),
    ("No commit has it yet", Said("Noch in keinem Commit")),
    (
        "Staged in part. The rest has changed since",
        Said("Zum Teil vorgemerkt. Der Rest hat sich seitdem geändert"),
    ),
    (
        "Changed since the last commit",
        Said("Seit dem letzten Commit geändert"),
    ),
    ("changed", Said("geändert")),
    ("renamed", Said("umbenannt")),
    (
        "Staged. It was called “{name}”",
        Said("Vorgemerkt. Der alte Name war „{name}“"),
    ),
    ("staged", Said("vorgemerkt")),
    ("Goes into the next commit", Said("Kommt in den nächsten Commit")),
    ("No branch is checked out", Said("Kein Branch ist ausgecheckt")),
    ("There is no commit yet", Said("Es gibt noch keinen Commit")),
    (
        "This folder is new: no commit has it yet",
        Said("Dieser Ordner ist neu: Er ist noch in keinem Commit"),
    ),
    (
        "{n} commits to push",
        Counted(&[(One, "{n} Commit zu pushen"), (Other, "{n} Commits zu pushen")]),
    ),
    (
        "{n} commits to pull",
        Counted(&[(One, "{n} Commit zu pullen"), (Other, "{n} Commits zu pullen")]),
    ),
    (
        "As “{branch}” was at the last fetch",
        Said("So wie „{branch}“ beim letzten Fetch"),
    ),
    (
        "This branch follows none on a server",
        Said("Dieser Branch folgt keinem auf einem Server"),
    ),
    (
        "This line isn't in a commit yet",
        Said("Diese Zeile ist noch in keinem Commit"),
    ),
    ("It was empty before that", Said("Davor war die Datei leer")),
    (
        "Who wrote “{name}” before {commit}",
        Said("Wer „{name}“ vor {commit} geschrieben hat"),
    ),
    ("Who wrote “{name}”", Said("Wer „{name}“ geschrieben hat")),
    ("Line", Said("Zeile")),
    ("Text", Said("Text")),
    ("Show the commit", Said("Den Commit zeigen")),
    (
        "Show the file before this commit",
        Said("Die Datei vor diesem Commit zeigen"),
    ),
    ("Copy the commit's ID", Said("Die ID des Commits kopieren")),
    ("Show the lines before", Said("Die Zeilen davor zeigen")),
    ("Show the lines after", Said("Die Zeilen danach zeigen")),
    ("Back", Said("Zurück")),
    ("Not in a commit yet", Said("Noch in keinem Commit")),
    ("{title}, by {who} on {date}", Said("{title}, von {who} am {date}")),
    ("History of “{name}”", Said("Verlauf von „{name}“")),
    ("Switch to it", Said("Dorthin wechseln")),
    ("Delete", Said("Löschen")),
    ("Branches", Said("Branches")),
    ("Fetch", Said("Fetch")),
    ("Pull", Said("Pull")),
    ("Push", Said("Push")),
    ("New branch…", Said("Neuer Branch…")),
    ("the commit that is checked out", Said("der ausgecheckte Commit")),
    ("New branch", Said("Neuer Branch")),
    ("Name", Said("Name")),
    ("Begins at", Said("Beginnt bei")),
    ("Make it and switch to it", Said("Erstellen und dorthin wechseln")),
    (
        "There is no commit yet. The first one begins the branch “{branch}”",
        Said("Es gibt noch keinen Commit. Mit dem ersten beginnt der Branch „{branch}“"),
    ),
    (
        "No branch is checked out: the folder has the files of commit {commit}. Switch to a branch, or make one that begins there",
        Said(
            "Kein Branch ist ausgecheckt: Im Ordner sind die Dateien von Commit {commit}. Wechseln Sie zu einem Branch, oder erstellen Sie einen, der dort beginnt",
        ),
    ),
    ("Branch", Said("Branch")),
    ("State", Said("Stand")),
    ("On the server", Said("Auf dem Server")),
    ("Last commit", Said("Letzter Commit")),
    ("By", Said("Von")),
    ("When", Said("Wann")),
    ("On this PC", Said("Auf diesem PC")),
    ("Only on the server", Said("Nur auf dem Server")),
    ("current", Said("aktuell")),
    ("merged", Said("gemergt")),
    ("not there", Said("nicht dort")),
    ("not there any more", Said("nicht mehr dort")),
    (
        "{ahead} to push, {behind} to pull",
        Said("{ahead} zu pushen, {behind} zu pullen"),
    ),
    ("{n} to push", Said("{n} zu pushen")),
    ("{n} to pull", Said("{n} zu pullen")),
    ("the same", Said("gleich")),
    (
        "It is as it was in the last commit",
        Said("Es ist noch wie im letzten Commit"),
    ),
    (
        "Git ignores it, so no commit has it",
        Said("Git ignoriert es, deshalb ist es in keinem Commit"),
    ),
    ("All since the last commit", Said("Alles seit dem letzten Commit")),
    ("What is staged", Said("Was vorgemerkt ist")),
    ("What isn't staged", Said("Was nicht vorgemerkt ist")),
    ("Changes in {n} files", Said("Änderungen in {n} Dateien")),
    ("Changes in “{name}”", Said("Änderungen in „{name}“")),
    ("File", Said("Datei")),
    ("Change", Said("Änderung")),
    ("Show its history", Said("Verlauf zeigen")),
    ("It was called “{path}” before", Said("Vorher hieß es „{path}“")),
    ("Show", Said("Anzeigen")),
    ("staged in part", Said("zum Teil vorgemerkt")),
    ("unchanged", Said("unverändert")),
    ("ignored", Said("ignoriert")),
    (
        "Nothing has changed here since the last commit",
        Said("Hier hat sich seit dem letzten Commit nichts geändert"),
    ),
    (
        "Open a file to see what is different in it",
        Said("Öffnen Sie eine Datei, um zu sehen, was darin anders ist"),
    ),
    (
        "{path} ({n} files)",
        Counted(&[(One, "{path} ({n} Datei)"), (Other, "{path} ({n} Dateien)")]),
    ),
    ("Put it away", Said("Beiseitelegen")),
    ("Change the last commit", Said("Letzten Commit ändern")),
    (
        "Commit {n} files",
        Counted(&[(One, "{n} Datei committen"), (Other, "{n} Dateien committen")]),
    ),
    ("Commit to “{branch}”", Said("In „{branch}“ committen")),
    ("Commit", Said("Commit")),
    (
        "Ask {agent} what to write",
        Said("{agent} fragen, was hier stehen soll"),
    ),
    ("Back to what was there", Said("Zurück zu dem, was da stand")),
    ("Go on with the {work}", Said("Mit „{work}“ weitermachen")),
    ("Commit and push", Said("Committen und pushen")),
    (
        "No branch is checked out, so none will have this commit. Make one in “Branches…” first",
        Said(
            "Kein Branch ist ausgecheckt, deshalb wird keiner diesen Commit haben. Erstellen Sie zuerst einen unter „Branches…“",
        ),
    ),
    (
        "Tick a file in conflict once you have resolved it",
        Said("Haken Sie eine Datei im Konflikt an, sobald Sie ihn gelöst haben"),
    ),
    (
        "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
        Counted(&[
            (
                One,
                "{n} Datei ist zum Teil vorgemerkt. Unter „Vorgemerkt“ steht, was Sie davon vorgemerkt haben, und unter „Geändert“ alles, was jetzt darin ist",
            ),
            (
                Other,
                "{n} Dateien sind zum Teil vorgemerkt. Unter „Vorgemerkt“ steht, was Sie davon vorgemerkt haben, und unter „Geändert“ alles, was jetzt darin ist",
            ),
        ]),
    ),
    (
        "Left out, as they are repositories of their own: {names}",
        Said("Weggelassen, weil es eigene Repositorys sind: {names}"),
    ),
    ("What it does, in a line", Said("Was er tut, in einer Zeile")),
    ("More about it", Said("Mehr dazu")),
    ("All of the repository", Said("Das ganze Repository")),
    (
        "{n} more changes are elsewhere in it",
        Counted(&[
            (One, "{n} weitere Änderung ist anderswo darin"),
            (Other, "{n} weitere Änderungen sind anderswo darin"),
        ]),
    ),
    (
        "A server has it already, and others may have built on it",
        Said("Er ist schon auf einem Server, und andere haben vielleicht darauf aufgebaut"),
    ),
    (
        "{agent} reads what goes into the commit",
        Said("{agent} liest, was in den Commit kommt"),
    ),
    (
        "{agent} has suggested nothing",
        Said("{agent} hat nichts vorgeschlagen"),
    ),
    (
        "Write in a line what the commit does",
        Said("Schreiben Sie in einer Zeile, was der Commit tut"),
    ),
    (
        "The repository has changed since, so there is no commit yet. Look at it again",
        Said(
            "Das Repository hat sich inzwischen geändert, deshalb gibt es noch keinen Commit. Sehen Sie es sich noch einmal an",
        ),
    ),
    ("Git makes the commit", Said("Der Commit wird erstellt")),
    (
        "Git or one of its hooks refused the commit",
        Said("Git oder einer seiner Hooks hat den Commit abgelehnt"),
    ),
    ("The last commit is changed", Said("Der letzte Commit ist geändert")),
    ("“{title}” is committed", Said("„{title}“ ist committet")),
    (
        "Resolve what is in conflict, and tick it. What is staged has to stay ticked, too",
        Said("Lösen Sie, was im Konflikt ist, und haken Sie es an. Auch was vorgemerkt ist, muss angehakt bleiben"),
    ),
    ("Git didn't go on", Said("Git hat nicht weitergemacht")),
    ("The {work} is done", Said("„{work}“ ist abgeschlossen")),
    (
        "It went on, and has stopped again",
        Said("Es ging weiter und hat wieder angehalten"),
    ),
    (
        "“{name}” still has the marks of a conflict in it. Resolve that first",
        Said("In „{name}“ stehen noch die Zeichen eines Konflikts. Lösen Sie ihn zuerst"),
    ),
    ("New lines", Said("Neue Zeilen")),
    ("Old lines", Said("Alte Zeilen")),
    ("History of {n} items", Said("Verlauf von {n} Elementen")),
    (
        "These are the newest {n} commits. There are more",
        Said("Das sind die neuesten {n} Commits. Es gibt noch mehr"),
    ),
    ("Filter", Said("Filtern")),
    (
        "Words, a name or the beginning of an ID",
        Said("Wörter, ein Name oder der Anfang einer ID"),
    ),
    (
        "{n} commits so far",
        Counted(&[(One, "Bisher {n} Commit"), (Other, "Bisher {n} Commits")]),
    ),
    ("Save it as it was then", Said("Den damaligen Stand speichern")),
    ("What has changed since", Said("Was sich seitdem geändert hat")),
    ("Copy its ID", Said("Seine ID kopieren")),
    ("ID", Said("ID")),
    ("Its name then", Said("Damaliger Name")),
    ("Bring the file back", Said("Die Datei zurückholen")),
    ("Commit {name}", Said("Commit {name}")),
    ("Committed by", Said("Committet von")),
    ("Committed", Said("Committet")),
    ("Joins", Said("Führt zusammen")),
    ("Branches and tags", Said("Branches und Tags")),
    ("“{name}” since {commit}", Said("„{name}“ seit {commit}")),
    ("“{name}” is saved", Said("„{name}“ ist gespeichert")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint lässt Plugins keine Dateien dieses Typs schreiben, da es Programme sein können"),
    ),
    (
        "There is a “{name}” again, so nothing was changed",
        Said("Es gibt wieder ein „{name}“, deshalb wurde nichts geändert"),
    ),
    (
        "“{name}” is back in its folder",
        Said("„{name}“ ist wieder in seinem Ordner"),
    ),
    (
        "Nothing can be put away before there is a commit",
        Said("Solange es keinen Commit gibt, lässt sich nichts beiseitelegen"),
    ),
    ("Put changes away", Said("Änderungen beiseitelegen")),
    ("What was put away before", Said("Was früher beiseitegelegt wurde")),
    (
        "Put {n} files away",
        Counted(&[(One, "{n} Datei beiseitelegen"), (Other, "{n} Dateien beiseitelegen")]),
    ),
    (
        "“{name}” is as in the last commit now. “Put changes away…” can bring back what had changed",
        Said(
            "„{name}“ ist jetzt wie im letzten Commit. Was geändert war, lässt sich über „Änderungen beiseitelegen…“ zurückholen",
        ),
    ),
    (
        "“{name}” is in conflict. Resolve that first",
        Said("„{name}“ ist im Konflikt. Lösen Sie ihn zuerst"),
    ),
    ("What is put away", Said("Was beiseitegelegt ist")),
    ("Put away", Said("Beiseitegelegt")),
    ("Take it back", Said("Zurückholen")),
    ("Drop", Said("Verwerfen")),
    ("Nothing is put away", Said("Es ist nichts beiseitegelegt")),
    ("Bring “{name}” back", Said("„{name}“ zurückholen")),
    ("After the commit", Said("Nach dem Commit")),
    (
        "Choose files of one repository",
        Said("Wählen Sie Dateien aus einem einzigen Repository"),
    ),
    (
        "Here is only what Git itself keeps, and no files to work on",
        Said("Hier ist nur, was Git selbst aufbewahrt, und keine Dateien zum Bearbeiten"),
    ),
    (
        "“{name}” is a repository of its own now, so nothing was put away",
        Said("„{name}“ ist jetzt ein eigenes Repository, deshalb wurde nichts beiseitegelegt"),
    ),
    (
        "“{name}” is put away, but Git couldn't change some of the files. A program may have them open",
        Said(
            "„{name}“ ist beiseitegelegt, aber Git konnte einige der Dateien nicht ändern. Vielleicht hat ein Programm sie geöffnet",
        ),
    ),
    (
        "“{name}” is put away, and the files are as in the last commit",
        Said("„{name}“ ist beiseitegelegt, und die Dateien sind wie im letzten Commit"),
    ),
    (
        "“{name}” has changes now that no commit has. Commit them or put them away first",
        Said(
            "„{name}“ hat jetzt Änderungen, die in keinem Commit sind. Committen Sie sie zuerst, oder legen Sie sie beiseite",
        ),
    ),
    (
        "It doesn't fit in all places any more. “Commit…” shows what is in conflict now. The stash is still there",
        Said(
            "Es passt nicht mehr an allen Stellen. „Committen…“ zeigt, was jetzt im Konflikt ist. Der Stash ist noch da",
        ),
    ),
    (
        "“{name}” is back in the folder. The stash is there until you drop it",
        Said("„{name}“ ist wieder im Ordner. Der Stash bleibt, bis Sie ihn verwerfen"),
    ),
    ("The stash is still there", Said("Der Stash ist noch da")),
    ("“{name}” is dropped", Said("„{name}“ ist verworfen")),
    ("“{name}” is there again", Said("„{name}“ ist wieder da")),
    ("{path} (was {before})", Said("{path} (vorher {before})")),
    ("{n} in conflict", Said("{n} im Konflikt")),
    ("{n} changed", Said("{n} geändert")),
    ("{n} staged", Said("{n} vorgemerkt")),
    ("{n} new", Said("{n} neu")),
    ("{branch}, rebasing", Said("{branch}, Rebase läuft")),
    ("{branch}, merging", Said("{branch}, Merge läuft")),
    ("{branch}, cherry-picking", Said("{branch}, Cherry-Pick läuft")),
    ("{branch}, reverting", Said("{branch}, Revert läuft")),
    ("{branch}, bisecting", Said("{branch}, Bisect läuft")),
    ("deleted", Said("gelöscht")),
    ("copied", Said("kopiert")),
    ("of another type", Said("anderer Typ")),
    ("changed on both sides", Said("auf beiden Seiten geändert")),
    ("new on both sides", Said("auf beiden Seiten neu")),
    ("deleted on both sides", Said("auf beiden Seiten gelöscht")),
    ("deleted here, changed there", Said("hier gelöscht, dort geändert")),
    ("changed here, deleted there", Said("hier geändert, dort gelöscht")),
    ("new here", Said("hier neu")),
    ("new there", Said("dort neu")),
    ("In conflict", Said("Im Konflikt")),
    ("Staged", Said("Vorgemerkt")),
    ("Changed", Said("Geändert")),
    ("New", Said("Neu")),
    (
        "A rebase has stopped here. “Commit…” goes on with it once nothing is in conflict. To undo all of it, run “git rebase --abort” in a terminal",
        Said(
            "Ein Rebase hat hier angehalten. „Committen…“ macht damit weiter, sobald nichts mehr im Konflikt ist. Um alles rückgängig zu machen, führen Sie „git rebase --abort“ in einem Terminal aus",
        ),
    ),
    (
        "A merge is under way. “Commit…” ends it once nothing is in conflict. To undo it, run “git merge --abort” in a terminal",
        Said(
            "Ein Merge ist im Gang. „Committen…“ schließt ihn ab, sobald nichts mehr im Konflikt ist. Um ihn rückgängig zu machen, führen Sie „git merge --abort“ in einem Terminal aus",
        ),
    ),
    (
        "A cherry-pick is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git cherry-pick --abort” in a terminal",
        Said(
            "Ein Cherry-Pick ist im Gang. „Committen…“ macht damit weiter, sobald nichts mehr im Konflikt ist. Um ihn rückgängig zu machen, führen Sie „git cherry-pick --abort“ in einem Terminal aus",
        ),
    ),
    (
        "A revert is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git revert --abort” in a terminal",
        Said(
            "Ein Revert ist im Gang. „Committen…“ macht damit weiter, sobald nichts mehr im Konflikt ist. Um ihn rückgängig zu machen, führen Sie „git revert --abort“ in einem Terminal aus",
        ),
    ),
    (
        "Git looks for the commit that broke something (bisect). To end that, run “git bisect reset” in a terminal",
        Said(
            "Git sucht den Commit, der etwas kaputt gemacht hat (bisect). Um das zu beenden, führen Sie „git bisect reset“ in einem Terminal aus",
        ),
    ),
];
