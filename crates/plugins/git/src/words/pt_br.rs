//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Git didn't switch", Said("O Git não mudou de ramificação")),
    (
        "The folder has the files of “{name}” now",
        Said("A pasta agora tem os arquivos de “{name}”"),
    ),
    ("There is no new branch", Said("Nenhuma ramificação nova foi criada")),
    (
        "“{name}” is there, and what you commit goes into it",
        Said("“{name}” está pronta, e os seus commits vão para ela"),
    ),
    ("The branch is still there", Said("A ramificação continua lá")),
    (
        "“{name}” is deleted. Its last commit was {commit}",
        Said("“{name}” foi excluída. O último commit dela era {commit}"),
    ),
    ("The fetch didn't go through", Said("O fetch não deu certo")),
    (
        "This is how it is on the server now",
        Said("É assim que está no servidor agora"),
    ),
    ("There is nothing to pull", Said("Não há nada para pull")),
    (
        "Here and on the server there are commits that the other side hasn't. Join them in a terminal: “git pull --no-rebase” makes a merge, and “git pull --rebase” puts yours after theirs",
        Said(
            "Aqui e no servidor há commits que o outro lado não tem. Junte-os em um terminal: “git pull --no-rebase” faz um merge, e “git pull --rebase” põe os seus depois dos outros",
        ),
    ),
    ("The pull didn't go through", Said("O pull não deu certo")),
    (
        "{n} commits are pulled",
        Counted(&[(One, "Pull de {n} commit feito"), (Other, "Pull de {n} commits feito")]),
    ),
    ("“{branch}” is pushed", Said("Push de “{branch}” feito")),
    (
        "The server has commits that aren't here. Pull them first, in “Branches…”, and then push again",
        Said(
            "O servidor tem commits que não estão aqui. Primeiro faça pull em “Ramificações…” e depois faça push de novo",
        ),
    ),
    ("The push didn't go through", Said("O push não deu certo")),
    (
        "Only the ends of lines are different: spaces, or line breaks",
        Said("Só os finais das linhas são diferentes: espaços ou quebras de linha"),
    ),
    (
        "It isn't a text that Git can read line by line",
        Said("Não é um texto que o Git consiga ler linha por linha"),
    ),
    (
        "All that is in it comes from one side or the other",
        Said("Tudo o que há nele vem de um lado ou do outro"),
    ),
    ("No line in it is different", Said("Nenhuma linha é diferente")),
    ("It is empty", Said("Está vazio")),
    ("“{path}” before and after", Said("“{path}” antes e depois")),
    ("It gave no reason", Said("Nenhum motivo foi dado")),
    (
        "Git isn't on this PC. Get it from git-scm.com",
        Said("O Git não está neste computador. Baixe-o em git-scm.com"),
    ),
    (
        "Git doesn't trust this folder, as it belongs to another account. If you do, run: {command}",
        Said("O Git não confia nesta pasta, pois ela pertence a outra conta. Se você confia, execute: {command}"),
    ),
    (
        "This is in no Git repository",
        Said("Isto não está em nenhum repositório Git"),
    ),
    (
        "Another Git is at work in this repository. Try again when it is done. If there is none, delete “{path}”",
        Said(
            "Outro Git está trabalhando neste repositório. Tente de novo quando ele terminar. Se não houver nenhum, exclua “{path}”",
        ),
    ),
    (
        "Git doesn't know your name and address yet. Tell it in a terminal: {name}, and then {address}",
        Said("O Git ainda não sabe o seu nome e endereço. Informe-os em um terminal: {name}, e depois {address}"),
    ),
    (
        "This Git is too old. Get a new one from git-scm.com",
        Said("Este Git é antigo demais. Baixe um novo em git-scm.com"),
    ),
    (
        "Git ended with the code {code}",
        Said("O Git terminou com o código {code}"),
    ),
    ("conflict", Said("conflito")),
    ("In conflict: {kind}", Said("Em conflito: {kind}")),
    ("new", Said("novo")),
    ("No commit has it yet", Said("Ainda não está em nenhum commit")),
    (
        "Staged in part. The rest has changed since",
        Said("Preparado em parte. O resto mudou depois"),
    ),
    ("Changed since the last commit", Said("Alterado desde o último commit")),
    ("changed", Said("alterado")),
    ("renamed", Said("renomeado")),
    (
        "Staged. It was called “{name}”",
        Said("Preparado. Ele se chamava “{name}”"),
    ),
    ("staged", Said("preparado")),
    ("Goes into the next commit", Said("Vai no próximo commit")),
    ("No branch is checked out", Said("Nenhuma ramificação está ativa")),
    ("There is no commit yet", Said("Ainda não há nenhum commit")),
    (
        "This folder is new: no commit has it yet",
        Said("Esta pasta é nova: ainda não está em nenhum commit"),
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
        Said("Igual a “{branch}” no último fetch"),
    ),
    (
        "This branch follows none on a server",
        Said("Esta ramificação não acompanha nenhuma de um servidor"),
    ),
    (
        "This line isn't in a commit yet",
        Said("Esta linha ainda não está em nenhum commit"),
    ),
    ("It was empty before that", Said("Antes disso, estava vazio")),
    (
        "Who wrote “{name}” before {commit}",
        Said("Quem escreveu “{name}” antes de {commit}"),
    ),
    ("Who wrote “{name}”", Said("Quem escreveu “{name}”")),
    ("Line", Said("Linha")),
    ("Text", Said("Texto")),
    ("Show the commit", Said("Mostrar o commit")),
    (
        "Show the file before this commit",
        Said("Mostrar o arquivo antes deste commit"),
    ),
    ("Copy the commit's ID", Said("Copiar o ID do commit")),
    ("Show the lines before", Said("Mostrar as linhas anteriores")),
    ("Show the lines after", Said("Mostrar as linhas seguintes")),
    ("Back", Said("Voltar")),
    ("Not in a commit yet", Said("Ainda sem commit")),
    ("{title}, by {who} on {date}", Said("{title}, de {who} em {date}")),
    ("History of “{name}”", Said("Histórico de “{name}”")),
    ("Switch to it", Said("Mudar para ela")),
    ("Delete", Said("Excluir")),
    ("Branches", Said("Ramificações")),
    ("Fetch", Said("Fetch")),
    ("Pull", Said("Pull")),
    ("Push", Said("Push")),
    ("New branch…", Said("Nova ramificação…")),
    ("the commit that is checked out", Said("o commit atual")),
    ("New branch", Said("Nova ramificação")),
    ("Name", Said("Nome")),
    ("Begins at", Said("Começa em")),
    ("Make it and switch to it", Said("Criar e mudar para ela")),
    (
        "There is no commit yet. The first one begins the branch “{branch}”",
        Said("Ainda não há nenhum commit. O primeiro inicia a ramificação “{branch}”"),
    ),
    (
        "No branch is checked out: the folder has the files of commit {commit}. Switch to a branch, or make one that begins there",
        Said(
            "Nenhuma ramificação está ativa: a pasta tem os arquivos do commit {commit}. Mude para uma ramificação ou crie uma que comece ali",
        ),
    ),
    ("Branch", Said("Ramificação")),
    ("State", Said("Estado")),
    ("On the server", Said("No servidor")),
    ("Last commit", Said("Último commit")),
    ("By", Said("Autor")),
    ("When", Said("Quando")),
    ("On this PC", Said("Neste computador")),
    ("Only on the server", Said("Só no servidor")),
    ("current", Said("atual")),
    ("merged", Said("mesclada")),
    ("not there", Said("não está lá")),
    ("not there any more", Said("não está mais lá")),
    (
        "{ahead} to push, {behind} to pull",
        Said("{ahead} para push, {behind} para pull"),
    ),
    ("{n} to push", Said("{n} para push")),
    ("{n} to pull", Said("{n} para pull")),
    ("the same", Said("igual")),
    ("It is as it was in the last commit", Said("Está como no último commit")),
    (
        "Git ignores it, so no commit has it",
        Said("O Git o ignora, então ele não está em nenhum commit"),
    ),
    ("All since the last commit", Said("Tudo desde o último commit")),
    ("What is staged", Said("O que está preparado")),
    ("What isn't staged", Said("O que não está preparado")),
    ("Changes in {n} files", Said("Alterações em {n} arquivos")),
    ("Changes in “{name}”", Said("Alterações em “{name}”")),
    ("File", Said("Arquivo")),
    ("Change", Said("Alteração")),
    ("Show its history", Said("Mostrar o histórico dele")),
    ("It was called “{path}” before", Said("Antes ele se chamava “{path}”")),
    ("Show", Said("Mostrar")),
    ("staged in part", Said("preparado em parte")),
    ("unchanged", Said("sem alterações")),
    ("ignored", Said("ignorado")),
    (
        "Nothing has changed here since the last commit",
        Said("Nada mudou aqui desde o último commit"),
    ),
    (
        "Open a file to see what is different in it",
        Said("Abra um arquivo para ver o que mudou nele"),
    ),
    (
        "{path} ({n} files)",
        Counted(&[(One, "{path} ({n} arquivo)"), (Other, "{path} ({n} arquivos)")]),
    ),
    ("Put it away", Said("Guardar para depois")),
    ("Change the last commit", Said("Alterar o último commit")),
    (
        "Commit {n} files",
        Counted(&[
            (One, "Fazer commit de {n} arquivo"),
            (Other, "Fazer commit de {n} arquivos"),
        ]),
    ),
    ("Commit to “{branch}”", Said("Fazer commit em “{branch}”")),
    ("Commit", Said("Commit")),
    ("Ask {agent} what to write", Said("Perguntar a {agent} o que escrever")),
    ("Back to what was there", Said("Voltar ao que estava escrito")),
    ("Go on with the {work}", Said("Continuar o {work}")),
    ("Commit and push", Said("Fazer commit e push")),
    (
        "No branch is checked out, so none will have this commit. Make one in “Branches…” first",
        Said("Nenhuma ramificação está ativa, então nenhuma terá este commit. Crie uma antes em “Ramificações…”"),
    ),
    (
        "Tick a file in conflict once you have resolved it",
        Said("Marque um arquivo em conflito depois de resolvê-lo"),
    ),
    (
        "{n} files are staged in part. Under “Staged” is what you staged of them, and under “Changed” all that is in them now",
        Counted(&[
            (
                One,
                "{n} arquivo está preparado em parte. Em “Preparados” está o que você preparou dele, e em “Alterados” tudo o que há nele agora",
            ),
            (
                Other,
                "{n} arquivos estão preparados em parte. Em “Preparados” está o que você preparou deles, e em “Alterados” tudo o que há neles agora",
            ),
        ]),
    ),
    (
        "Left out, as they are repositories of their own: {names}",
        Said("Ficaram de fora por serem repositórios próprios: {names}"),
    ),
    ("What it does, in a line", Said("O que ele faz, em uma linha")),
    ("More about it", Said("Mais sobre ele")),
    ("All of the repository", Said("Todo o repositório")),
    (
        "{n} more changes are elsewhere in it",
        Counted(&[
            (One, "Há mais {n} alteração em outro lugar dele"),
            (Other, "Há mais {n} alterações em outros lugares dele"),
        ]),
    ),
    (
        "A server has it already, and others may have built on it",
        Said("Ele já está em um servidor, e outros podem ter continuado a partir dele"),
    ),
    (
        "{agent} reads what goes into the commit",
        Said("{agent} está lendo o que vai no commit"),
    ),
    ("{agent} has suggested nothing", Said("{agent} não sugeriu nada")),
    (
        "Write in a line what the commit does",
        Said("Escreva em uma linha o que o commit faz"),
    ),
    (
        "The repository has changed since, so there is no commit yet. Look at it again",
        Said("O repositório mudou nesse meio-tempo, então ainda não há commit. Dê mais uma olhada"),
    ),
    ("Git makes the commit", Said("Criando o commit")),
    (
        "Git or one of its hooks refused the commit",
        Said("O Git ou um dos hooks dele recusou o commit"),
    ),
    ("The last commit is changed", Said("O último commit foi alterado")),
    ("“{title}” is committed", Said("Commit “{title}” feito")),
    (
        "Resolve what is in conflict, and tick it. What is staged has to stay ticked, too",
        Said("Resolva o que está em conflito e marque. O que está preparado também precisa continuar marcado"),
    ),
    ("Git didn't go on", Said("O Git não continuou")),
    ("The {work} is done", Said("O {work} terminou")),
    ("It went on, and has stopped again", Said("Continuou e parou de novo")),
    (
        "“{name}” still has the marks of a conflict in it. Resolve that first",
        Said("“{name}” ainda tem as marcas de um conflito. Resolva-o primeiro"),
    ),
    ("New lines", Said("Linhas novas")),
    ("Old lines", Said("Linhas antigas")),
    ("History of {n} items", Said("Histórico de {n} itens")),
    (
        "These are the newest {n} commits. There are more",
        Said("Estes são os {n} commits mais recentes. Há mais"),
    ),
    ("Filter", Said("Filtrar")),
    (
        "Words, a name or the beginning of an ID",
        Said("Palavras, um nome ou o começo de um ID"),
    ),
    (
        "{n} commits so far",
        Counted(&[(One, "{n} commit até agora"), (Other, "{n} commits até agora")]),
    ),
    ("Save it as it was then", Said("Salvar como era na época")),
    ("What has changed since", Said("O que mudou desde então")),
    ("Copy its ID", Said("Copiar o ID dele")),
    ("ID", Said("ID")),
    ("Its name then", Said("Nome na época")),
    ("Bring the file back", Said("Trazer o arquivo de volta")),
    ("Commit {name}", Said("Commit {name}")),
    ("Committed by", Said("Commit feito por")),
    ("Committed", Said("Data do commit")),
    ("Joins", Said("Une")),
    ("Branches and tags", Said("Ramificações e tags")),
    ("“{name}” since {commit}", Said("“{name}” desde {commit}")),
    ("“{name}” is saved", Said("“{name}” foi salvo")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("O Glint não deixa um plugin gravar arquivos deste tipo, pois podem ser programas"),
    ),
    (
        "There is a “{name}” again, so nothing was changed",
        Said("Já existe um “{name}” de novo, então nada foi alterado"),
    ),
    (
        "“{name}” is back in its folder",
        Said("“{name}” está de volta na pasta dele"),
    ),
    (
        "Nothing can be put away before there is a commit",
        Said("Nada pode ser guardado antes de haver um commit"),
    ),
    ("Put changes away", Said("Guardar as alterações para depois")),
    ("What was put away before", Said("O que foi guardado antes")),
    (
        "Put {n} files away",
        Counted(&[
            (One, "Guardar {n} arquivo para depois"),
            (Other, "Guardar {n} arquivos para depois"),
        ]),
    ),
    (
        "“{name}” is as in the last commit now. “Put changes away…” can bring back what had changed",
        Said(
            "“{name}” agora está como no último commit. Em “Guardar as alterações para depois…”, você pode trazer de volta o que havia mudado",
        ),
    ),
    (
        "“{name}” is in conflict. Resolve that first",
        Said("“{name}” está em conflito. Resolva-o primeiro"),
    ),
    ("What is put away", Said("O que está guardado")),
    ("Put away", Said("Guardado em")),
    ("Take it back", Said("Trazer de volta")),
    ("Drop", Said("Descartar")),
    ("Nothing is put away", Said("Não há nada guardado")),
    ("Bring “{name}” back", Said("Trazer “{name}” de volta")),
    ("After the commit", Said("Depois do commit")),
    (
        "Choose files of one repository",
        Said("Escolha arquivos de um só repositório"),
    ),
    (
        "Here is only what Git itself keeps, and no files to work on",
        Said("Aqui há só o que o próprio Git guarda, e nenhum arquivo com que trabalhar"),
    ),
    (
        "“{name}” is a repository of its own now, so nothing was put away",
        Said("“{name}” agora é um repositório próprio, então nada foi guardado"),
    ),
    (
        "“{name}” is put away, but Git couldn't change some of the files. A program may have them open",
        Said(
            "“{name}” está guardado, mas o Git não conseguiu alterar alguns dos arquivos. Talvez um programa esteja com eles abertos",
        ),
    ),
    (
        "“{name}” is put away, and the files are as in the last commit",
        Said("“{name}” está guardado, e os arquivos estão como no último commit"),
    ),
    (
        "“{name}” has changes now that no commit has. Commit them or put them away first",
        Said("“{name}” agora tem alterações que não estão em nenhum commit. Antes, faça commit delas ou guarde-as"),
    ),
    (
        "It doesn't fit in all places any more. “Commit…” shows what is in conflict now. The stash is still there",
        Said(
            "Já não cabe em todos os lugares. “Fazer commit…” mostra o que está em conflito agora. O stash continua lá",
        ),
    ),
    (
        "“{name}” is back in the folder. The stash is there until you drop it",
        Said("“{name}” está de volta na pasta. O stash continua lá até você descartá-lo"),
    ),
    ("The stash is still there", Said("O stash continua lá")),
    ("“{name}” is dropped", Said("“{name}” foi descartado")),
    ("“{name}” is there again", Said("“{name}” está lá de novo")),
    ("{path} (was {before})", Said("{path} (antes {before})")),
    ("{n} in conflict", Said("{n} em conflito")),
    (
        "{n} changed",
        Counted(&[(One, "{n} alterado"), (Other, "{n} alterados")]),
    ),
    (
        "{n} staged",
        Counted(&[(One, "{n} preparado"), (Other, "{n} preparados")]),
    ),
    ("{n} new", Counted(&[(One, "{n} novo"), (Other, "{n} novos")])),
    ("{branch}, rebasing", Said("{branch}, rebase em andamento")),
    ("{branch}, merging", Said("{branch}, merge em andamento")),
    ("{branch}, cherry-picking", Said("{branch}, cherry-pick em andamento")),
    ("{branch}, reverting", Said("{branch}, revert em andamento")),
    ("{branch}, bisecting", Said("{branch}, bisect em andamento")),
    ("deleted", Said("excluído")),
    ("copied", Said("copiado")),
    ("of another type", Said("de outro tipo")),
    ("changed on both sides", Said("alterado dos dois lados")),
    ("new on both sides", Said("novo dos dois lados")),
    ("deleted on both sides", Said("excluído dos dois lados")),
    ("deleted here, changed there", Said("excluído aqui, alterado lá")),
    ("changed here, deleted there", Said("alterado aqui, excluído lá")),
    ("new here", Said("novo aqui")),
    ("new there", Said("novo lá")),
    ("In conflict", Said("Em conflito")),
    ("Staged", Said("Preparados")),
    ("Changed", Said("Alterados")),
    ("New", Said("Novos")),
    (
        "A rebase has stopped here. “Commit…” goes on with it once nothing is in conflict. To undo all of it, run “git rebase --abort” in a terminal",
        Said(
            "Um rebase parou aqui. “Fazer commit…” continua com ele quando não houver mais conflitos. Para desfazer tudo, execute “git rebase --abort” em um terminal",
        ),
    ),
    (
        "A merge is under way. “Commit…” ends it once nothing is in conflict. To undo it, run “git merge --abort” in a terminal",
        Said(
            "Há um merge em andamento. “Fazer commit…” o conclui quando não houver mais conflitos. Para desfazê-lo, execute “git merge --abort” em um terminal",
        ),
    ),
    (
        "A cherry-pick is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git cherry-pick --abort” in a terminal",
        Said(
            "Há um cherry-pick em andamento. “Fazer commit…” continua com ele quando não houver mais conflitos. Para desfazê-lo, execute “git cherry-pick --abort” em um terminal",
        ),
    ),
    (
        "A revert is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git revert --abort” in a terminal",
        Said(
            "Há um revert em andamento. “Fazer commit…” continua com ele quando não houver mais conflitos. Para desfazê-lo, execute “git revert --abort” em um terminal",
        ),
    ),
    (
        "Git looks for the commit that broke something (bisect). To end that, run “git bisect reset” in a terminal",
        Said(
            "O Git está procurando o commit que quebrou algo (bisect). Para encerrar, execute “git bisect reset” em um terminal",
        ),
    ),
];
