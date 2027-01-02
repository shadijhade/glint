//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("“{name}” só leva a outra pasta. Escolha aquela"),
    ),
    ("Looking for pictures", Said("Procurando imagens")),
    (
        "{n} pictures so far",
        Counted(&[(One, "{n} imagem até agora"), (Other, "{n} imagens até agora")]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("Imagens parecidas em “{name}”"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("Imagens parecidas em {n} pastas"),
    ),
    ("No two pictures look alike", Said("Não há duas imagens parecidas")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Só as primeiras {n} imagens foram comparadas. Escolha uma pasta com menos"),
    ),
    ("Pictures", Said("Imagens")),
    ("Less good ones", Said("As menos boas")),
    ("Space they take", Said("Espaço que ocupam")),
    ("How alike", Said("Quanto se parecem")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said(
            "A partir de 95%, quase sempre é a mesma foto em outro tamanho ou qualidade. Abaixo disso, entram outras de uma sequência",
        ),
    ),
    ("Look again", Said("Procurar de novo")),
    ("Best, {width} × {height}", Said("A melhor, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("{like}% parecida, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. {n} imagens")),
    ("Keep only this one", Said("Manter só este arquivo")),
    ("Page {page} of {n}", Said("Página {page} de {n}")),
    ("Back", Said("Voltar")),
    ("Next", Said("Próxima")),
    ("Name", Said("Nome")),
    ("Folder", Said("Pasta")),
    ("Pixels", Said("Pixels")),
    ("Size", Said("Tamanho")),
    ("Changed", Said("Alterado")),
    ("Recycle it", Said("Mover para a Lixeira")),
    ("“{one}” and “{other}”", Said("“{one}” e “{other}”")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("“{one}” e “{other}”, uma sobre a outra"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("A pasta a comparar com “{name}”"),
    ),
    ("Compare “{name}”", Said("Comparar “{name}”")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("Com qual pasta? Ela pode estar em outra unidade, como um backup."),
    ),
    ("Pick the other folder…", Said("Escolher a outra pasta…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Uma destas pastas está dentro da outra. Escolha duas separadas"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("As duas são a mesma pasta, por dois caminhos"),
    ),
    (
        "{n} files so far",
        Counted(&[(One, "{n} arquivo até agora"), (Other, "{n} arquivos até agora")]),
    ),
    ("Only in “{name}”: {n}", Said("Só em “{name}”: {n}")),
    ("Different: {n}", Said("Diferentes: {n}")),
    ("Elsewhere: {n}", Said("Em outro lugar: {n}")),
    ("Both have the same files", Said("As duas têm os mesmos arquivos")),
    ("Files that are the same", Said("Arquivos iguais")),
    ("Show", Said("Mostrar")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Arquivos com o mesmo nome, tamanho e data são considerados iguais."),
    ),
    ("Compare every byte", Said("Comparar cada byte")),
    ("Of these elsewhere", Said("Destes, em outro lugar")),
    ("Files", Said("Arquivos")),
    ("In", Said("Em")),
    ("Age", Said("Idade")),
    ("Newer", Said("Mais recente")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "Copiar {n} arquivo ({size}) para “{name}”"),
            (Other, "Copiar {n} arquivos ({size}) para “{name}”"),
        ]),
    ),
    ("All files", Said("Todos os arquivos")),
    ("Videos", Said("Vídeos")),
    ("Sound", Said("Som")),
    ("Documents", Said("Documentos")),
    ("Other types", Said("Outros tipos")),
    ("Look for", Said("Procurar")),
    ("Types", Said("Tipos")),
    ("Any size", Said("Qualquer tamanho")),
    ("At least", Said("Pelo menos")),
    ("Folders to skip", Said("Pastas a ignorar")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (
                One,
                "Todas as cópias de “{name}” estão marcadas, então não sobraria nenhuma",
            ),
            (
                Other,
                "Em {n} grupos, todos os arquivos estão marcados, então não sobraria nada de “{name}” e de outros",
            ),
        ]),
    ),
    (
        "Recycle the last ones, too",
        Said("Mover também as últimas cópias para a Lixeira"),
    ),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "Mover {n} arquivo para a Lixeira e liberar {size}"),
            (Other, "Mover {n} arquivos para a Lixeira e liberar {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "Mover {n} arquivo para a Lixeira"),
            (Other, "Mover {n} arquivos para a Lixeira"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("{size} estão na Lixeira e ficarão livres quando ela for esvaziada"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "“{name}” mudou depois da comparação, então fica"),
            (
                Other,
                "{n} arquivos mudaram depois da comparação, como “{name}”. Eles ficam",
            ),
        ]),
    ),
    ("The oldest", Said("O mais antigo")),
    ("The newest", Said("O mais recente")),
    ("The one with the shortest path", Said("O que tem o caminho mais curto")),
    ("The one in a folder", Said("O que está em uma pasta")),
    ("Keep", Said("Manter")),
    (
        "Where none is in it, the oldest is kept",
        Said("Se nenhum estiver nela, fica o mais antigo"),
    ),
    ("Stop looking", Said("Parar de procurar")),
    (
        "It was stopped before it had seen everything",
        Said("Foi interrompido antes de ver tudo"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "“{name}” está só online. Mantenha-o neste computador para que seja comparado",
            ),
            (
                Other,
                "{n} arquivos estão só online, como “{name}”. Mantenha-os neste computador para que sejam comparados",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "Não é possível ler “{name}”"),
            (Other, "Não é possível ler {n} itens, como “{name}”"),
        ]),
    ),
    ("Looking for files", Said("Procurando arquivos")),
    ("Twins in “{name}”", Said("Arquivos repetidos em “{name}”")),
    ("Twins in {n} folders", Said("Arquivos repetidos em {n} pastas")),
    ("No two files are the same", Said("Não há dois arquivos iguais")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Só os primeiros {n} arquivos foram comparados. Procure um tipo só ou os maiores"),
    ),
    ("Copies", Said("Cópias")),
    (
        "{number}. {n} files of {size}",
        Said("{number}. {n} arquivos de {size}"),
    ),
];
