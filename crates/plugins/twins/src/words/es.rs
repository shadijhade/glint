//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("“{name}” solo lleva a otra carpeta. Elige esa en su lugar"),
    ),
    ("Looking for pictures", Said("Buscando imágenes")),
    (
        "{n} pictures so far",
        Counted(&[(One, "{n} imagen hasta ahora"), (Other, "{n} imágenes hasta ahora")]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("Imágenes parecidas en “{name}”"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("Imágenes parecidas en {n} carpetas"),
    ),
    (
        "No two pictures look alike",
        Said("No hay dos imágenes que se parezcan"),
    ),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Solo se compararon las primeras {n} imágenes. Elige una carpeta con menos"),
    ),
    ("Pictures", Said("Imágenes")),
    ("Less good ones", Said("Las menos buenas")),
    ("Space they take", Said("Espacio que ocupan")),
    ("How alike", Said("Cuánto se parecen")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said(
            "A partir del 95 % suele ser la misma foto en otro tamaño o calidad. Por debajo aparecen otras de una ráfaga",
        ),
    ),
    ("Look again", Said("Buscar de nuevo")),
    ("Best, {width} × {height}", Said("La mejor, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("{like} % similar, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. {n} imágenes")),
    ("Keep only this one", Said("Conservar solo este archivo")),
    ("Page {page} of {n}", Said("Página {page} de {n}")),
    ("Back", Said("Atrás")),
    ("Next", Said("Siguiente")),
    ("Name", Said("Nombre")),
    ("Folder", Said("Carpeta")),
    ("Pixels", Said("Píxeles")),
    ("Size", Said("Tamaño")),
    ("Changed", Said("Modificado")),
    ("Recycle it", Said("Enviarla a la Papelera")),
    ("“{one}” and “{other}”", Said("“{one}” y “{other}”")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("“{one}” y “{other}”, una sobre la otra"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("La carpeta que se compara con “{name}”"),
    ),
    ("Compare “{name}”", Said("Comparar “{name}”")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("¿Con qué carpeta? Puede estar en otra unidad, como una copia de seguridad."),
    ),
    ("Pick the other folder…", Said("Elegir la otra carpeta…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Una de estas carpetas está dentro de la otra. Elige dos que estén separadas"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("Ambas son la misma carpeta, por dos caminos"),
    ),
    (
        "{n} files so far",
        Counted(&[(One, "{n} archivo hasta ahora"), (Other, "{n} archivos hasta ahora")]),
    ),
    ("Only in “{name}”: {n}", Said("Solo en “{name}”: {n}")),
    ("Different: {n}", Said("Diferentes: {n}")),
    ("Elsewhere: {n}", Said("En otro lugar: {n}")),
    ("Both have the same files", Said("Ambas tienen los mismos archivos")),
    ("Files that are the same", Said("Archivos iguales")),
    ("Show", Said("Mostrar")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Los archivos con el mismo nombre, tamaño y fecha se consideran iguales."),
    ),
    ("Compare every byte", Said("Comparar cada byte")),
    ("Of these elsewhere", Said("De estos, en otro lugar")),
    ("Files", Said("Archivos")),
    ("In", Said("En")),
    ("Age", Said("Antigüedad")),
    ("Newer", Said("Más reciente")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "Copiar {n} archivo ({size}) a “{name}”"),
            (Other, "Copiar {n} archivos ({size}) a “{name}”"),
        ]),
    ),
    ("All files", Said("Todos los archivos")),
    ("Videos", Said("Videos")),
    ("Sound", Said("Sonido")),
    ("Documents", Said("Documentos")),
    ("Other types", Said("Otros tipos")),
    ("Look for", Said("Buscar")),
    ("Types", Said("Tipos")),
    ("Any size", Said("Cualquier tamaño")),
    ("At least", Said("Al menos")),
    ("Folders to skip", Said("Carpetas que se omiten")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (
                One,
                "Todas las copias de “{name}” están marcadas, así que no quedaría ninguna",
            ),
            (
                Other,
                "En {n} grupos están marcados todos los archivos, así que no quedaría nada de “{name}” ni de otros",
            ),
        ]),
    ),
    (
        "Recycle the last ones, too",
        Said("Enviar también las últimas copias a la Papelera"),
    ),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "Enviar {n} archivo a la Papelera y liberar {size}"),
            (Other, "Enviar {n} archivos a la Papelera y liberar {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "Enviar {n} archivo a la Papelera"),
            (Other, "Enviar {n} archivos a la Papelera"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("Hay {size} en la Papelera de reciclaje; se liberarán cuando se vacíe"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "“{name}” ha cambiado desde que se comparó, así que se queda"),
            (
                Other,
                "{n} archivos han cambiado desde que se compararon, como “{name}”. Se quedan",
            ),
        ]),
    ),
    ("The oldest", Said("El más antiguo")),
    ("The newest", Said("El más reciente")),
    ("The one with the shortest path", Said("El de la ruta más corta")),
    ("The one in a folder", Said("El que está en una carpeta")),
    ("Keep", Said("Conservar")),
    (
        "Where none is in it, the oldest is kept",
        Said("Si no hay ninguno en ella, se conserva el más antiguo"),
    ),
    ("Stop looking", Said("Dejar de buscar")),
    (
        "It was stopped before it had seen everything",
        Said("Se detuvo antes de verlo todo"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "“{name}” solo está en línea. Consérvalo en este equipo para que se compare",
            ),
            (
                Other,
                "{n} archivos solo están en línea, como “{name}”. Consérvalos en este equipo para que se comparen",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "No se puede leer “{name}”"),
            (Other, "No se pueden leer {n} elementos, como “{name}”"),
        ]),
    ),
    ("Looking for files", Said("Buscando archivos")),
    ("Twins in “{name}”", Said("Archivos repetidos en “{name}”")),
    ("Twins in {n} folders", Said("Archivos repetidos en {n} carpetas")),
    ("No two files are the same", Said("No hay dos archivos iguales")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Solo se compararon los primeros {n} archivos. Busca un solo tipo, o los más grandes"),
    ),
    ("Copies", Said("Copias")),
    (
        "{number}. {n} files of {size}",
        Said("{number}. {n} archivos de {size}"),
    ),
];
