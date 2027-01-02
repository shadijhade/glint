//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Quitar de la lista")),
    ("Folders with projects", Said("Carpetas con proyectos")),
    ("Folder", Said("Carpeta")),
    ("Projects", Said("Proyectos")),
    ("Back", Said("Atrás")),
    ("Add a folder…", Said("Agregar una carpeta…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "¿En qué carpetas están tus proyectos? Se encuentra todo lo que hay debajo: cada repositorio de Git y cada carpeta con un archivo como package.json, Cargo.toml o App.csproj.",
        ),
    ),
    (
        "Pick a folder with projects in it",
        Said("Elegir una carpeta con proyectos"),
    ),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: {n} archivo hasta ahora"),
            (Other, "{folder}: {n} archivos hasta ahora"),
        ]),
    ),
    ("All", Said("Todos")),
    ("Not committed", Said("Sin commit")),
    ("Not pushed", Said("Sin push")),
    ("No server", Said("Sin servidor")),
    ("Name", Said("Nombre")),
    ("Show", Said("Mostrar")),
    (
        "None of your projects is like this.",
        Said("Ninguno de tus proyectos está así."),
    ),
    (
        "There are no projects in these folders.",
        Said("No hay proyectos en estas carpetas."),
    ),
    ("Folders…", Said("Carpetas…")),
    ("Look again", Said("Buscar de nuevo")),
    ("Free up space…", Said("Liberar espacio…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (
                One,
                "{n} de {all} proyectos tiene trabajo que aún no está en un servidor.",
            ),
            (
                Other,
                "{n} de {all} proyectos tienen trabajo que aún no está en un servidor.",
            ),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("Git no está en este equipo, así que no se sabe nada de los commits. Consíguelo en git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git no puede leer algunos de estos proyectos. “git status” en sus carpetas dice por qué"),
    ),
    ("Project", Said("Proyecto")),
    ("Kind", Said("Tipo")),
    ("Branch", Said("Rama")),
    ("Changes", Said("Cambios")),
    ("Stashes", Said("Stashes")),
    ("To push", Said("Para push")),
    ("To pull", Said("Para pull")),
    ("Last worked on", Said("Último trabajo")),
    ("Can be freed", Said("Se puede liberar")),
    ("not in Git", Said("no está en Git")),
    ("Git can't read it", Said("Git no puede leerlo")),
    ("no branch", Said("sin rama")),
    ("no server", Said("sin servidor")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} en la Papelera. El espacio queda libre cuando la vacíes"),
    ),
    ("Free up space", Said("Liberar espacio")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said(
            "Compilaciones, paquetes y cachés que las herramientas de un proyecto vuelven a crear cuando los necesitan.",
        ),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("Al principio están marcados los que nadie ha tocado en un mes."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Aquí no hay nada que las herramientas de un proyecto puedan volver a crear."),
    ),
    ("Move {size} to the Recycle Bin", Said("Mover {size} a la Papelera")),
    ("Folders", Said("Carpetas")),
    ("Made by", Said("Creado por")),
    ("Last changed", Said("Último cambio")),
    ("Size", Said("Tamaño")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "Git no está en este equipo. Solo Git sabe qué hay que conservar de un repositorio, así que los repositorios se omiten",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("Git no puede leer estos proyectos, así que se omiten. “git status” dice allí por qué: {paths}"),
    ),
];
