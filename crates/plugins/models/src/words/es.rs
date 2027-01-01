//! Spanish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("No se puede comprobar si tiene agujeros, porque tiene más de {n} triángulos"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("Ninguno de sus triángulos tiene área, así que no hay ninguna superficie que se pueda imprimir"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("Es demasiado grande para la memoria que tiene un complemento"),
    ),
    ("There is no 3D model in it", Said("No contiene ningún modelo 3D")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Said("Tiene {n} puntos, y se muestra uno de cada {step}"),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "El archivo no se ha guardado"),
            (Other, "{done} de {n} archivos guardados"),
        ]),
    ),
    ("File", Said("Archivo")),
    ("What is wrong", Said("Qué falla")),
    (
        "{n} files are written",
        Counted(&[(One, "El archivo está guardado"), (Other, "{n} archivos guardados")]),
    ),
    (
        "Convert {n} models",
        Counted(&[(One, "Convertir un modelo"), (Other, "Convertir {n} modelos")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "Convertir"), (Other, "Convertir {n} archivos")]),
    ),
    ("New format", Said("Formato nuevo")),
    ("New unit", Said("Unidad nueva")),
    ("New up axis", Said("Nuevo eje vertical")),
    ("Old unit", Said("Unidad antigua")),
    ("Old up axis", Said("Eje vertical antiguo")),
    ("New file", Said("Archivo nuevo")),
    ("Dimensions", Said("Dimensiones")),
    ("Triangles", Said("Triángulos")),
    ("Points", Said("Puntos")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("{format} no tiene sitio para los colores, así que se quedan fuera"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("{format} no tiene sitio para las imágenes que lleva, así que se quedan fuera"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("{format} no tiene sitio para los colores que van sobre una imagen, así que se quedan fuera"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("{format} no tiene sitio para {n} partes, así que se convierten en una"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said("{format} no tiene sitio para posiciones tan lejos del cero, así que el modelo se acerca a él"),
    ),
    ("mm", Said("mm")),
    ("cm", Said("cm")),
    ("m", Said("m")),
    ("in", Said("pulgadas")),
    ("Up axis", Said("Eje vertical")),
    ("Looking for holes", Said("Buscando agujeros")),
    ("Parts", Said("Partes")),
    ("Materials", Said("Materiales")),
    ("Made with", Said("Hecho con")),
    ("Title", Said("Título")),
    ("Author", Said("Autor")),
    ("Surface", Said("Superficie")),
    ("Volume", Said("Volumen")),
    ("Closed", Said("Cerrado")),
    ("Yes", Said("Sí")),
    ("{n} holes", Counted(&[(One, "{n} agujero"), (Other, "{n} agujeros")])),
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
            (One, "No se puede leer una imagen que lleva"),
            (Other, "No se pueden leer {n} imágenes que lleva"),
        ]),
    ),
    ("Model", Said("Modelo")),
    ("Show it", Said("Mostrarlo")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "Se omite {n} triángulo dañado"),
            (Other, "Se omiten {n} triángulos dañados"),
        ]),
    ),
    ("As it is", Said("Como está")),
    ("Edges", Said("Aristas")),
    ("Shape", Said("Forma")),
    ("Show", Said("Mostrar")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Guardar una imagen de un modelo"),
            (Other, "Guardar imágenes de {n} modelos"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[(One, "Guardar la imagen"), (Other, "Guardar {n} imágenes")]),
    ),
    ("The picture is too large", Said("La imagen es demasiado grande")),
    ("Transparent", Said("Transparente")),
    ("White", Said("Blanco")),
    ("Dark", Said("Oscuro")),
    ("Another color", Said("Otro color")),
    ("Width", Said("Ancho")),
    ("Height", Said("Alto")),
    ("Background", Said("Fondo")),
    ("Color", Said("Color")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("La imagen es demasiado grande para un modelo con {n} triángulos"),
    ),
    ("Nylon", Said("Nailon")),
    ("Printer width", Said("Ancho de la impresora")),
    ("Printer depth", Said("Profundidad de la impresora")),
    ("Printer height", Said("Alto de la impresora")),
    ("Plastic", Said("Plástico")),
    ("Infill", Said("Relleno")),
    ("On another side", Said("Sobre otro lado")),
    ("Only at {n}%", Said("Solo al {n} %")),
    ("About {grams} g, {meters} m", Said("Unos {grams} g, {meters} m")),
    (
        "It has only points, and no surface that could be printed",
        Said("Solo tiene puntos, y ninguna superficie que se pueda imprimir"),
    ),
    ("Looking for faults", Said("Buscando fallos")),
    ("{name} repaired", Said("{name} reparado")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Revisar un modelo para imprimir"),
            (Other, "Revisar {n} modelos para imprimir"),
        ]),
    ),
    ("Go on checking", Said("Seguir revisando")),
    (
        "Repair {n} models",
        Counted(&[(One, "Reparar"), (Other, "Reparar {n} modelos")]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said(
            "Rojo: agujeros y triángulos orientados hacia dentro. Naranja: aristas que comparten más de dos triángulos.",
        ),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said("Es diminuto. Si sus números no son milímetros, conviértelo y elige ahí su unidad"),
    ),
    ("Loose parts", Said("Partes sueltas")),
    ("Fits the printer", Said("Cabe en la impresora")),
    (
        "“{name}” is written, and a printer can make it",
        Said("“{name}” está guardado, y una impresora puede hacerlo"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("“{name}” está guardado, pero no se ha podido reparar todo"),
    ),
    ("Result", Said("Resultado")),
    ("Plastic for all of them", Said("Plástico para todos")),
    ("Front", Said("Frente")),
    ("Side", Said("Lado")),
    ("Above", Said("Arriba")),
    ("Corner", Said("Esquina")),
    ("Turns it", Said("Lo gira")),
    ("Moves it", Said("Lo mueve")),
    ("Dragging", Said("Arrastrar")),
    (
        "A printer can make it as it is",
        Said("Una impresora puede hacerlo tal como está"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("Una impresora puede hacerlo. Reparar quita los triángulos que no hacen falta"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("Una impresora tendrá problemas con él. Reparar guarda una copia arreglada a su lado"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said(
            "Algunas superficies se juntan en una sola arista, así que un laminador tiene que adivinar qué queda dentro. La mayoría acierta",
        ),
    ),
    ("Ready", Said("Listo")),
    ("Nearly ready", Said("Casi listo")),
    ("Needs repair", Said("Necesita reparación")),
    ("Shared edges", Said("Aristas compartidas")),
    ("Holes", Said("Agujeros")),
    ("Triangles facing inwards", Said("Triángulos orientados hacia dentro")),
    ("Triangles there twice", Said("Triángulos duplicados")),
    ("Triangles without an area", Said("Triángulos sin área")),
    ("Fault", Said("Fallo")),
    ("Before", Said("Antes")),
    ("After", Said("Después")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("Sus imágenes de relieve, brillo y luz se quedan fuera"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "Falta la imagen “{name}”"),
            (Other, "Faltan {n} imágenes, como “{name}”"),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("Está dañado, porque falta una parte que otra necesita"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("Es de una versión antigua de glTF, que aquí no se puede leer"),
    ),
    ("It isn't a 3D model", Said("No es un modelo 3D")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("Falta “{name}”, que contiene su forma"),
    ),
    ("It is cut off", Said("Está cortado")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("Tiene números de un tipo que no existe en glTF"),
    ),
    ("Its animations stay behind", Said("Sus animaciones se quedan fuera")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("Sus imágenes están comprimidas en KTX2, que aquí no se puede mostrar"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("Está comprimido con {packed}, que aquí no se puede leer"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("Los puntos y las líneas que contiene no se muestran"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("Viene de un compilador y contiene una parte de un programa, no un modelo 3D"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("Sus colores no están, porque falta “{name}”"),
    ),
    ("It is empty", Said("Está vacío")),
    ("It is broken and can't be read", Said("Está dañado y no se puede leer")),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("Sus números están escritos de una forma desconocida: “{word}”"),
    ),
    (
        "The file ends too early, so something is missing",
        Said("El archivo termina demasiado pronto, así que falta algo"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("Es una lista firmada de Windows, no un modelo 3D"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("Contiene subtítulos, no un modelo 3D"),
    ),
    ("Filament {n}", Said("Filamento {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("No es un 3MF, o le falta el final"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("Está comprimido de una forma que aquí no se puede leer"),
    ),
    ("“{name}” in it is broken", Said("“{name}”, dentro de él, está dañado")),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("Solo tiene puntos, y {format} solo tiene sitio para superficies"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("Ninguno de sus triángulos tiene área, y 3MF no tiene sitio para esos"),
    ),
];
