//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Git didn't switch", Said("Git no ha cambiado de rama")),
    (
        "The folder has the files of “{name}” now",
        Said("La carpeta tiene ahora los archivos de “{name}”"),
    ),
    ("There is no new branch", Said("No se ha creado ninguna rama")),
    (
        "“{name}” is there, and what you commit goes into it",
        Said("“{name}” ya existe, y tus commits van ahí"),
    ),
    ("The branch is still there", Said("La rama sigue ahí")),
    (
        "“{name}” is deleted. Its last commit was {commit}",
        Said("“{name}” se ha eliminado. Su último commit era {commit}"),
    ),
    ("The fetch didn't go through", Said("El fetch no ha salido bien")),
    (
        "This is how it is on the server now",
        Said("Así está ahora en el servidor"),
    ),
    ("There is nothing to pull", Said("No hay nada para pull")),
    (
        "Here and on the server there are commits that the other side hasn't. Join them in a terminal: “git pull --no-rebase” makes a merge, and “git pull --rebase” puts yours after theirs",
        Said(
            "Aquí y en el servidor hay commits que el otro lado no tiene. Únelos en un terminal: “git pull --no-rebase” hace un merge, y “git pull --rebase” pone los tuyos después de los otros",
        ),
    ),
    ("The pull didn't go through", Said("El pull no ha salido bien")),
    (
        "{n} commits are pulled",
        Counted(&[(One, "Pull de {n} commit hecho"), (Other, "Pull de {n} commits hecho")]),
    ),
    ("“{branch}” is pushed", Said("Push de “{branch}” hecho")),
    (
        "The server has commits that aren't here. Pull them first, in “Branches…”, and then push again",
        Said("El servidor tiene commits que no están aquí. Haz primero pull en “Ramas…” y luego vuelve a hacer push"),
    ),
    ("The push didn't go through", Said("El push no ha salido bien")),
    (
        "Only the ends of lines are different: spaces, or line breaks",
        Said("Solo cambian los finales de línea: espacios o saltos de línea"),
    ),
    (
        "It isn't a text that Git can read line by line",
        Said("No es un texto que Git pueda leer línea a línea"),
    ),
    (
        "All that is in it comes from one side or the other",
        Said("Todo lo que contiene viene de un lado o del otro"),
    ),
    ("No line in it is different", Said("No hay ninguna línea distinta")),
    ("It is empty", Said("Está vacío")),
    ("“{path}” before and after", Said("“{path}” antes y después")),
    ("It gave no reason", Said("No ha dado ningún motivo")),
    (
        "Git isn't on this PC. Get it from git-scm.com",
        Said("Git no está en este equipo. Consíguelo en git-scm.com"),
    ),
    (
        "Git doesn't trust this folder, as it belongs to another account. If you do, run: {command}",
        Said("Git no confía en esta carpeta porque pertenece a otra cuenta. Si tú confías en ella, ejecuta: {command}"),
    ),
    (
        "This is in no Git repository",
        Said("Esto no está en ningún repositorio de Git"),
    ),
    (
        "Another Git is at work in this repository. Try again when it is done. If there is none, delete “{path}”",
        Said(
            "Hay otro Git trabajando en este repositorio. Vuelve a intentarlo cuando termine. Si no hay ninguno, elimina “{path}”",
        ),
    ),
    (
        "Git doesn't know your name and address yet. Tell it in a terminal: {name}, and then {address}",
        Said("Git aún no sabe tu nombre ni tu dirección. Díselos en un terminal: {name}, y luego {address}"),
    ),
    (
        "This Git is too old. Get a new one from git-scm.com",
        Said("Este Git es demasiado antiguo. Consigue uno nuevo en git-scm.com"),
    ),
    (
        "Git ended with the code {code}",
        Said("Git ha terminado con el código {code}"),
    ),
    ("conflict", Said("conflicto")),
    ("In conflict: {kind}", Said("En conflicto: {kind}")),
    ("new", Said("nuevo")),
    ("No commit has it yet", Said("Aún no está en ningún commit")),
    (
        "Staged in part. The rest has changed since",
        Said("Preparado en parte. El resto ha cambiado después"),
    ),
    ("Changed since the last commit", Said("Cambiado desde el último commit")),
    ("changed", Said("cambiado")),
    ("renamed", Said("renombrado")),
    ("Staged. It was called “{name}”", Said("Preparado. Se llamaba “{name}”")),
    ("staged", Said("preparado")),
    ("Goes into the next commit", Said("Irá en el próximo commit")),
    ("No branch is checked out", Said("No hay ninguna rama activa")),
    ("There is no commit yet", Said("Todavía no hay ningún commit")),
    (
        "This folder is new: no commit has it yet",
        Said("Esta carpeta es nueva: aún no está en ningún commit"),
    ),
    (
        "{n} commits to push",
        Counted(&[(One, "{n} commit para push"), (Other, "{n} commits para push")]),
    ),
    (
        "{n} commits to pull",
        Counted(&[(One, "{n} commit para pull"), (Other, "{n} commits para pull")]),
    ),
    (
        "As “{branch}” was at the last fetch",
        Said("Igual que “{branch}” en el último fetch"),
    ),
    (
        "This branch follows none on a server",
        Said("Esta rama no sigue a ninguna de un servidor"),
    ),
    (
        "This line isn't in a commit yet",
        Said("Esta línea aún no está en ningún commit"),
    ),
    ("It was empty before that", Said("Antes de eso estaba vacío")),
    (
        "Who wrote “{name}” before {commit}",
        Said("Quién escribió “{name}” antes de {commit}"),
    ),
    ("Who wrote “{name}”", Said("Quién escribió “{name}”")),
    ("Line", Said("Línea")),
    ("Text", Said("Texto")),
    ("Show the commit", Said("Mostrar el commit")),
    (
        "Show the file before this commit",
        Said("Mostrar el archivo antes de este commit"),
    ),
    ("Copy the commit's ID", Said("Copiar el ID del commit")),
    ("Show the lines before", Said("Mostrar las líneas anteriores")),
    ("Show the lines after", Said("Mostrar las líneas siguientes")),
    ("Back", Said("Atrás")),
    ("Not in a commit yet", Said("Aún sin commit")),
    ("{title}, by {who} on {date}", Said("{title}, de {who}, {date}")),
    ("History of “{name}”", Said("Historial de “{name}”")),
    ("Switch to it", Said("Cambiar a ella")),
    ("Delete", Said("Eliminar")),
    ("Branches", Said("Ramas")),
    ("Fetch", Said("Fetch")),
    ("Pull", Said("Pull")),
    ("Push", Said("Push")),
    ("New branch…", Said("Nueva rama…")),
    ("the commit that is checked out", Said("el commit actual")),
    ("New branch", Said("Nueva rama")),
    ("Name", Said("Nombre")),
    ("Begins at", Said("Empieza en")),
    ("Make it and switch to it", Said("Crearla y cambiar a ella")),
    (
        "There is no commit yet. The first one begins the branch “{branch}”",
        Said("Todavía no hay ningún commit. Con el primero empieza la rama “{branch}”"),
    ),
    (
        "No branch is checked out: the folder has the files of commit {commit}. Switch to a branch, or make one that begins there",
        Said(
            "No hay ninguna rama activa: la carpeta tiene los archivos del commit {commit}. Cambia a una rama o crea una que empiece ahí",
        ),
    ),
    ("Branch", Said("Rama")),
    ("State", Said("Estado")),
    ("On the server", Said("En el servidor")),
    ("Last commit", Said("Último commit")),
    ("By", Said("Autor")),
    ("When", Said("Cuándo")),
    ("On this PC", Said("En este equipo")),
    ("Only on the server", Said("Solo en el servidor")),
    ("current", Said("actual")),
    ("merged", Said("fusionada")),
    ("not there", Said("no está")),
    ("not there any more", Said("ya no está")),
    (
        "{ahead} to push, {behind} to pull",
        Said("{ahead} para push, {behind} para pull"),
    ),
    ("{n} to push", Said("{n} para push")),
    ("{n} to pull", Said("{n} para pull")),
    ("the same", Said("igual")),
    (
        "It is as it was in the last commit",
        Said("Está como en el último commit"),
    ),
    (
        "Git ignores it, so no commit has it",
        Said("Git lo ignora, así que no está en ningún commit"),
    ),
    ("All since the last commit", Said("Todo desde el último commit")),
    ("What is staged", Said("Lo preparado")),
    ("What isn't staged", Said("Lo no preparado")),
    ("Changes in {n} files", Said("Cambios en {n} archivos")),
    ("Changes in “{name}”", Said("Cambios en “{name}”")),
    ("File", Said("Archivo")),
    ("Change", Said("Cambio")),
    ("Show its history", Said("Mostrar su historial")),
    ("It was called “{path}” before", Said("Antes se llamaba “{path}”")),
    ("Show", Said("Mostrar")),
    ("staged in part", Said("preparado en parte")),
    ("unchanged", Said("sin cambios")),
    ("ignored", Said("ignorado")),
    (
        "Nothing has changed here since the last commit",
        Said("Aquí no ha cambiado nada desde el último commit"),
    ),
    (
        "Open a file to see what is different in it",
        Said("Abre un archivo para ver qué ha cambiado en él"),
    ),
    (
        "{path} ({n} files)",
        Counted(&[(One, "{path} ({n} archivo)"), (Other, "{path} ({n} archivos)")]),
    ),
    ("Put it away", Said("Guardarlo aparte")),
    ("Change the last commit", Said("Cambiar el último commit")),
    (
        "Commit {n} files",
        Counted(&[
            (One, "Hacer commit de {n} archivo"),
            (Other, "Hacer commit de {n} archivos"),
        ]),
    ),
    ("Commit to “{branch}”", Said("Hacer commit en “{branch}”")),
    ("Commit", Said("Commit")),
    ("Ask {agent} what to write", Said("Preguntar a {agent} qué escribir")),
    ("Back to what was there", Said("Volver a lo que había")),
    ("Go on with the {work}", Said("Seguir con el {work}")),
    ("Commit and push", Said("Hacer commit y push")),
    (
        "No branch is checked out, so none will have this commit. Make one in “Branches…” first",
        Said("No hay ninguna rama activa, así que ninguna tendrá este commit. Crea antes una en “Ramas…”"),
    ),
    (
        "Tick a file in conflict once you have resolved it",
        Said("Marca un archivo en conflicto cuando lo hayas resuelto"),
    ),
    (
        "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
        Counted(&[
            (
                One,
                "{n} archivo está preparado en parte. En “Preparados” está lo que preparaste de él, y en “Cambiados” todo lo que contiene ahora",
            ),
            (
                Other,
                "{n} archivos están preparados en parte. En “Preparados” está lo que preparaste de ellos, y en “Cambiados” todo lo que contienen ahora",
            ),
        ]),
    ),
    (
        "Left out, as they are repositories of their own: {names}",
        Said("Se omiten porque son repositorios propios: {names}"),
    ),
    ("What it does, in a line", Said("Qué hace, en una línea")),
    ("More about it", Said("Más detalles")),
    ("All of the repository", Said("Todo el repositorio")),
    (
        "{n} more changes are elsewhere in it",
        Counted(&[
            (One, "Hay {n} cambio más en otra parte"),
            (Other, "Hay {n} cambios más en otras partes"),
        ]),
    ),
    (
        "A server has it already, and others may have built on it",
        Said("Ya está en un servidor, y otros pueden haber seguido a partir de él"),
    ),
    (
        "{agent} reads what goes into the commit",
        Said("{agent} está leyendo lo que va en el commit"),
    ),
    ("{agent} has suggested nothing", Said("{agent} no ha propuesto nada")),
    (
        "Write in a line what the commit does",
        Said("Escribe en una línea qué hace el commit"),
    ),
    (
        "The repository has changed since, so there is no commit yet. Look at it again",
        Said("El repositorio ha cambiado entretanto, así que aún no hay commit. Vuelve a mirarlo"),
    ),
    ("Git makes the commit", Said("Creando el commit")),
    (
        "Git or one of its hooks refused the commit",
        Said("Git o uno de sus hooks ha rechazado el commit"),
    ),
    ("The last commit is changed", Said("El último commit está cambiado")),
    ("“{title}” is committed", Said("Commit “{title}” hecho")),
    (
        "Resolve what is in conflict, and tick it. What is staged has to stay ticked, too",
        Said("Resuelve lo que está en conflicto y márcalo. Lo preparado también tiene que seguir marcado"),
    ),
    ("Git didn't go on", Said("Git no ha seguido")),
    ("The {work} is done", Said("El {work} ha terminado")),
    (
        "It went on, and has stopped again",
        Said("Ha seguido y se ha vuelto a detener"),
    ),
    (
        "“{name}” still has the marks of a conflict in it. Resolve that first",
        Said("“{name}” todavía tiene las marcas de un conflicto. Resuélvelo primero"),
    ),
    ("New lines", Said("Líneas nuevas")),
    ("Old lines", Said("Líneas antiguas")),
    ("History of {n} items", Said("Historial de {n} elementos")),
    (
        "These are the newest {n} commits. There are more",
        Said("Estos son los {n} commits más recientes. Hay más"),
    ),
    ("Filter", Said("Filtrar")),
    (
        "Words, a name or the beginning of an ID",
        Said("Palabras, un nombre o el principio de un ID"),
    ),
    (
        "{n} commits so far",
        Counted(&[(One, "{n} commit hasta ahora"), (Other, "{n} commits hasta ahora")]),
    ),
    ("Save it as it was then", Said("Guardarlo como era entonces")),
    ("What has changed since", Said("Qué ha cambiado desde entonces")),
    ("Copy its ID", Said("Copiar su ID")),
    ("ID", Said("ID")),
    ("Its name then", Said("Su nombre entonces")),
    ("Bring the file back", Said("Recuperar el archivo")),
    ("Commit {name}", Said("Commit {name}")),
    ("Committed by", Said("Commit hecho por")),
    ("Committed", Said("Fecha del commit")),
    ("Joins", Said("Une")),
    ("Branches and tags", Said("Ramas y etiquetas")),
    ("“{name}” since {commit}", Said("“{name}” desde {commit}")),
    ("“{name}” is saved", Said("“{name}” está guardado")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint no deja que un complemento escriba archivos de este tipo, porque pueden ser programas"),
    ),
    (
        "There is a “{name}” again, so nothing was changed",
        Said("Vuelve a haber un “{name}”, así que no se ha cambiado nada"),
    ),
    (
        "“{name}” is back in its folder",
        Said("“{name}” vuelve a estar en su carpeta"),
    ),
    (
        "Nothing can be put away before there is a commit",
        Said("No se puede guardar nada aparte antes de que haya un commit"),
    ),
    ("Put changes away", Said("Guardar los cambios aparte")),
    ("What was put away before", Said("Lo que se guardó antes")),
    (
        "Put {n} files away",
        Counted(&[
            (One, "Guardar aparte {n} archivo"),
            (Other, "Guardar aparte {n} archivos"),
        ]),
    ),
    (
        "“{name}” is as in the last commit now. “Put changes away…” can bring back what had changed",
        Said(
            "“{name}” está ahora como en el último commit. Con “Guardar los cambios aparte…” puedes recuperar lo que había cambiado",
        ),
    ),
    (
        "“{name}” is in conflict. Resolve that first",
        Said("“{name}” está en conflicto. Resuélvelo primero"),
    ),
    ("What is put away", Said("Lo guardado aparte")),
    ("Put away", Said("Guardado")),
    ("Take it back", Said("Recuperarlo")),
    ("Drop", Said("Descartar")),
    ("Nothing is put away", Said("No hay nada guardado aparte")),
    ("Bring “{name}” back", Said("Recuperar “{name}”")),
    ("After the commit", Said("Después del commit")),
    (
        "Choose files of one repository",
        Said("Elige archivos de un solo repositorio"),
    ),
    (
        "Here is only what Git itself keeps, and no files to work on",
        Said("Aquí solo está lo que guarda el propio Git, y no hay archivos con los que trabajar"),
    ),
    (
        "“{name}” is a repository of its own now, so nothing was put away",
        Said("“{name}” es ahora un repositorio propio, así que no se ha guardado nada aparte"),
    ),
    (
        "“{name}” is put away, but Git couldn't change some of the files. A program may have them open",
        Said(
            "“{name}” está guardado aparte, pero Git no ha podido cambiar algunos de los archivos. Quizás los tenga abiertos un programa",
        ),
    ),
    (
        "“{name}” is put away, and the files are as in the last commit",
        Said("“{name}” está guardado aparte, y los archivos están como en el último commit"),
    ),
    (
        "“{name}” has changes now that no commit has. Commit them or put them away first",
        Said(
            "“{name}” tiene ahora cambios que no están en ningún commit. Haz antes un commit con ellos o guárdalos aparte",
        ),
    ),
    (
        "It doesn't fit in all places any more. “Commit…” shows what is in conflict now. The stash is still there",
        Said(
            "Ya no encaja en todas partes. “Hacer commit…” muestra lo que ahora está en conflicto. El stash sigue ahí",
        ),
    ),
    (
        "“{name}” is back in the folder. The stash is there until you drop it",
        Said("“{name}” vuelve a estar en la carpeta. El stash seguirá ahí hasta que lo descartes"),
    ),
    ("The stash is still there", Said("El stash sigue ahí")),
    ("“{name}” is dropped", Said("“{name}” se ha descartado")),
    ("“{name}” is there again", Said("“{name}” vuelve a estar ahí")),
    ("{path} (was {before})", Said("{path} (antes {before})")),
    ("{n} in conflict", Said("{n} en conflicto")),
    (
        "{n} changed",
        Counted(&[(One, "{n} cambiado"), (Other, "{n} cambiados")]),
    ),
    (
        "{n} staged",
        Counted(&[(One, "{n} preparado"), (Other, "{n} preparados")]),
    ),
    ("{n} new", Counted(&[(One, "{n} nuevo"), (Other, "{n} nuevos")])),
    ("{branch}, rebasing", Said("{branch}, rebase en curso")),
    ("{branch}, merging", Said("{branch}, merge en curso")),
    ("{branch}, cherry-picking", Said("{branch}, cherry-pick en curso")),
    ("{branch}, reverting", Said("{branch}, revert en curso")),
    ("{branch}, bisecting", Said("{branch}, bisect en curso")),
    ("deleted", Said("eliminado")),
    ("copied", Said("copiado")),
    ("of another type", Said("de otro tipo")),
    ("changed on both sides", Said("cambiado en ambos lados")),
    ("new on both sides", Said("nuevo en ambos lados")),
    ("deleted on both sides", Said("eliminado en ambos lados")),
    ("deleted here, changed there", Said("eliminado aquí, cambiado allí")),
    ("changed here, deleted there", Said("cambiado aquí, eliminado allí")),
    ("new here", Said("nuevo aquí")),
    ("new there", Said("nuevo allí")),
    ("In conflict", Said("En conflicto")),
    ("Staged", Said("Preparados")),
    ("Changed", Said("Cambiados")),
    ("New", Said("Nuevos")),
    (
        "A rebase has stopped here. “Commit…” goes on with it once nothing is in conflict. To undo all of it, run “git rebase --abort” in a terminal",
        Said(
            "Un rebase se ha detenido aquí. “Hacer commit…” lo continúa cuando ya no haya conflictos. Para deshacerlo todo, ejecuta “git rebase --abort” en un terminal",
        ),
    ),
    (
        "A merge is under way. “Commit…” ends it once nothing is in conflict. To undo it, run “git merge --abort” in a terminal",
        Said(
            "Hay un merge en curso. “Hacer commit…” lo termina cuando ya no haya conflictos. Para deshacerlo, ejecuta “git merge --abort” en un terminal",
        ),
    ),
    (
        "A cherry-pick is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git cherry-pick --abort” in a terminal",
        Said(
            "Hay un cherry-pick en curso. “Hacer commit…” lo continúa cuando ya no haya conflictos. Para deshacerlo, ejecuta “git cherry-pick --abort” en un terminal",
        ),
    ),
    (
        "A revert is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git revert --abort” in a terminal",
        Said(
            "Hay un revert en curso. “Hacer commit…” lo continúa cuando ya no haya conflictos. Para deshacerlo, ejecuta “git revert --abort” en un terminal",
        ),
    ),
    (
        "Git looks for the commit that broke something (bisect). To end that, run “git bisect reset” in a terminal",
        Said(
            "Git está buscando el commit que estropeó algo (bisect). Para terminar, ejecuta “git bisect reset” en un terminal",
        ),
    ),
];
