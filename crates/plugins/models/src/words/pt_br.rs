//! Brazilian Portuguese.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("Não dá para verificar se ele tem buracos, pois tem mais de {n} triângulos"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("Nenhum dos triângulos dele tem área, então não há superfície que possa ser impressa"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("Ele é grande demais para a memória que um plugin tem"),
    ),
    ("There is no 3D model in it", Said("Não há nenhum modelo 3D nele")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Said("Ele tem {n} pontos, e um em cada {step} é mostrado"),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "O arquivo não foi gravado"),
            (Other, "{done} de {n} arquivos gravados"),
        ]),
    ),
    ("File", Said("Arquivo")),
    ("What is wrong", Said("O que deu errado")),
    (
        "{n} files are written",
        Counted(&[(One, "O arquivo foi gravado"), (Other, "{n} arquivos gravados")]),
    ),
    (
        "Convert {n} models",
        Counted(&[(One, "Converter um modelo"), (Other, "Converter {n} modelos")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "Converter"), (Other, "Converter {n} arquivos")]),
    ),
    ("New format", Said("Novo formato")),
    ("New unit", Said("Nova unidade")),
    ("New up axis", Said("Novo eixo vertical")),
    ("Old unit", Said("Unidade antiga")),
    ("Old up axis", Said("Eixo vertical antigo")),
    ("New file", Said("Novo arquivo")),
    ("Dimensions", Said("Dimensões")),
    ("Triangles", Said("Triângulos")),
    ("Points", Said("Pontos")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("{format} não tem lugar para cores, então elas ficam de fora"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("{format} não tem lugar para as imagens nele, então elas ficam de fora"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("{format} não tem lugar para cores que ficam sobre uma imagem, então elas ficam de fora"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("{format} não tem lugar para {n} partes, então elas viram uma só"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said("{format} não tem lugar para posições tão longe do zero, então o modelo se aproxima dele"),
    ),
    ("mm", Said("mm")),
    ("cm", Said("cm")),
    ("m", Said("m")),
    ("in", Said("polegadas")),
    ("Up axis", Said("Eixo vertical")),
    ("Looking for holes", Said("Procurando buracos")),
    ("Parts", Said("Partes")),
    ("Materials", Said("Materiais")),
    ("Made with", Said("Feito com")),
    ("Title", Said("Título")),
    ("Author", Said("Autor")),
    ("Surface", Said("Superfície")),
    ("Volume", Said("Volume")),
    ("Closed", Said("Fechado")),
    ("Yes", Said("Sim")),
    ("{n} holes", Counted(&[(One, "{n} buraco"), (Other, "{n} buracos")])),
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
            (One, "Uma imagem nele não pode ser lida"),
            (Other, "{n} imagens nele não podem ser lidas"),
        ]),
    ),
    ("Model", Said("Modelo")),
    ("Show it", Said("Mostrar")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "{n} triângulo danificado ficou de fora"),
            (Other, "{n} triângulos danificados ficaram de fora"),
        ]),
    ),
    ("As it is", Said("Como está")),
    ("Edges", Said("Arestas")),
    ("Shape", Said("Forma")),
    ("Show", Said("Mostrar")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Salvar uma imagem de um modelo"),
            (Other, "Salvar imagens de {n} modelos"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[(One, "Salvar a imagem"), (Other, "Salvar {n} imagens")]),
    ),
    ("The picture is too large", Said("A imagem é grande demais")),
    ("Transparent", Said("Transparente")),
    ("White", Said("Branco")),
    ("Dark", Said("Escuro")),
    ("Another color", Said("Outra cor")),
    ("Width", Said("Largura")),
    ("Height", Said("Altura")),
    ("Background", Said("Fundo")),
    ("Color", Said("Cor")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("A imagem é grande demais para um modelo com {n} triângulos"),
    ),
    ("Nylon", Said("Nylon")),
    ("Printer width", Said("Largura da impressora")),
    ("Printer depth", Said("Profundidade da impressora")),
    ("Printer height", Said("Altura da impressora")),
    ("Plastic", Said("Plástico")),
    ("Infill", Said("Preenchimento")),
    ("On another side", Said("Sobre outro lado")),
    ("Only at {n}%", Said("Só a {n}%")),
    ("About {grams} g, {meters} m", Said("Cerca de {grams} g, {meters} m")),
    (
        "It has only points, and no surface that could be printed",
        Said("Ele tem só pontos, e nenhuma superfície que possa ser impressa"),
    ),
    ("Looking for faults", Said("Procurando defeitos")),
    ("{name} repaired", Said("{name} reparado")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Verificar um modelo para impressão"),
            (Other, "Verificar {n} modelos para impressão"),
        ]),
    ),
    ("Go on checking", Said("Continuar verificando")),
    (
        "Repair {n} models",
        Counted(&[(One, "Reparar"), (Other, "Reparar {n} modelos")]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said(
            "Vermelho: buracos e triângulos virados para dentro. Laranja: arestas que mais de dois triângulos compartilham.",
        ),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said("Ele é minúsculo. Se os números dele não forem milímetros, converta-o e escolha a unidade lá"),
    ),
    ("Loose parts", Said("Partes soltas")),
    ("Fits the printer", Said("Cabe na impressora")),
    (
        "“{name}” is written, and a printer can make it",
        Said("“{name}” foi gravado, e uma impressora consegue fazê-lo"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("“{name}” foi gravado, mas nem tudo pôde ser reparado"),
    ),
    ("Result", Said("Resultado")),
    ("Plastic for all of them", Said("Plástico para todos")),
    ("Front", Said("Frente")),
    ("Side", Said("Lado")),
    ("Above", Said("Cima")),
    ("Corner", Said("Canto")),
    ("Turns it", Said("Gira o modelo")),
    ("Moves it", Said("Move o modelo")),
    ("Dragging", Said("Arrastar")),
    (
        "A printer can make it as it is",
        Said("Uma impressora consegue fazê-lo como está"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("Uma impressora consegue fazê-lo. Reparar tira os triângulos que não são necessários"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("Uma impressora terá problemas com ele. Reparar grava uma cópia corrigida ao lado dele"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said(
            "Algumas superfícies se encontram em uma só aresta, então um fatiador precisa adivinhar o que fica dentro. A maioria acerta",
        ),
    ),
    ("Ready", Said("Pronto")),
    ("Nearly ready", Said("Quase pronto")),
    ("Needs repair", Said("Precisa de reparo")),
    ("Shared edges", Said("Arestas compartilhadas")),
    ("Holes", Said("Buracos")),
    ("Triangles facing inwards", Said("Triângulos virados para dentro")),
    ("Triangles there twice", Said("Triângulos duplicados")),
    ("Triangles without an area", Said("Triângulos sem área")),
    ("Fault", Said("Defeito")),
    ("Before", Said("Antes")),
    ("After", Said("Depois")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("As imagens de relevo, brilho e luz dele ficam de fora"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "Falta a imagem “{name}”"),
            (Other, "Faltam {n} imagens, como “{name}”"),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("Ele está danificado, pois falta uma parte de que outra precisa"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("Ele é de uma versão antiga do glTF, que não pode ser lida aqui"),
    ),
    ("It isn't a 3D model", Said("Não é um modelo 3D")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("Falta “{name}”, que tem a forma dele"),
    ),
    ("It is cut off", Said("Ele está cortado")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("Ele tem números de um tipo que não existe no glTF"),
    ),
    ("Its animations stay behind", Said("As animações dele ficam de fora")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("As imagens dele estão compactadas em KTX2, que não pode ser mostrado aqui"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("Ele está compactado com {packed}, que não pode ser lido aqui"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("Os pontos e as linhas nele não são mostrados"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("Ele vem de um compilador e contém uma parte de um programa, não um modelo 3D"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("As cores dele não estão aqui, pois falta “{name}”"),
    ),
    ("It is empty", Said("Está vazio")),
    (
        "It is broken and can't be read",
        Said("Ele está danificado e não pode ser lido"),
    ),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("Os números dele estão escritos de uma forma desconhecida: “{word}”"),
    ),
    (
        "The file ends too early, so something is missing",
        Said("O arquivo termina cedo demais, então falta algo"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("É uma lista assinada do Windows, não um modelo 3D"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("Ele contém legendas, não um modelo 3D"),
    ),
    ("Filament {n}", Said("Filamento {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("Não é um 3MF, ou falta o final dele"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("Ele está compactado de uma forma que não pode ser lida aqui"),
    ),
    (
        "“{name}” in it is broken",
        Said("“{name}”, dentro dele, está danificado"),
    ),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("Ele tem só pontos, e {format} só tem lugar para superfícies"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("Nenhum dos triângulos dele tem área, e o 3MF não tem lugar para esses"),
    ),
];
