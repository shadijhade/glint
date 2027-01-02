//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Remover da lista")),
    ("Folders with projects", Said("Pastas com projetos")),
    ("Folder", Said("Pasta")),
    ("Projects", Said("Projetos")),
    ("Back", Said("Voltar")),
    ("Add a folder…", Said("Adicionar uma pasta…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "Em quais pastas estão os seus projetos? Tudo o que está abaixo delas é encontrado: cada repositório Git e cada pasta com um arquivo como package.json, Cargo.toml ou App.csproj.",
        ),
    ),
    (
        "Pick a folder with projects in it",
        Said("Escolher uma pasta com projetos"),
    ),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: {n} arquivo até agora"),
            (Other, "{folder}: {n} arquivos até agora"),
        ]),
    ),
    ("All", Said("Todos")),
    ("Not committed", Said("Sem commit")),
    ("Not pushed", Said("Sem push")),
    ("No server", Said("Sem servidor")),
    ("Name", Said("Nome")),
    ("Show", Said("Mostrar")),
    (
        "None of your projects is like this.",
        Said("Nenhum dos seus projetos está assim."),
    ),
    (
        "There are no projects in these folders.",
        Said("Não há projetos nestas pastas."),
    ),
    ("Folders…", Said("Pastas…")),
    ("Look again", Said("Procurar de novo")),
    ("Free up space…", Said("Liberar espaço…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (
                One,
                "{n} de {all} projetos tem trabalho que ainda não está em um servidor.",
            ),
            (
                Other,
                "{n} de {all} projetos têm trabalho que ainda não está em um servidor.",
            ),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("O Git não está neste computador, então nada se sabe dos commits. Baixe-o em git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("O Git não consegue ler alguns destes projetos. “git status” nas pastas deles diz por quê"),
    ),
    ("Project", Said("Projeto")),
    ("Kind", Said("Tipo")),
    ("Branch", Said("Ramificação")),
    ("Changes", Said("Alterações")),
    ("Stashes", Said("Stashes")),
    ("To push", Said("Para push")),
    ("To pull", Said("Para pull")),
    ("Last worked on", Said("Último trabalho")),
    ("Can be freed", Said("Pode ser liberado")),
    ("not in Git", Said("fora do Git")),
    ("Git can't read it", Said("o Git não consegue ler")),
    ("no branch", Said("sem ramificação")),
    ("no server", Said("sem servidor")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} na Lixeira. O espaço fica livre quando você a esvaziar"),
    ),
    ("Free up space", Said("Liberar espaço")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("Compilações, pacotes e caches que as ferramentas de um projeto criam de novo quando precisam."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("No início, estão marcados os que ninguém tocou há um mês."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Não há nada aqui que as ferramentas de um projeto possam criar de novo."),
    ),
    ("Move {size} to the Recycle Bin", Said("Mover {size} para a Lixeira")),
    ("Folders", Said("Pastas")),
    ("Made by", Said("Criado por")),
    ("Last changed", Said("Última alteração")),
    ("Size", Said("Tamanho")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "O Git não está neste computador. Só o Git sabe o que manter de um repositório, então os repositórios ficaram de fora",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("O Git não consegue ler estes projetos, então ficaram de fora. “git status” ali diz por quê: {paths}"),
    ),
];
