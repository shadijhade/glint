//! Russian.

use glint_plugin::words::Form::{Few, Many, One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("Проверить её на дыры нельзя: в ней больше {n} треугольников"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("Ни у одного её треугольника нет площади, поэтому печатать нечего"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("Файл слишком велик для памяти, которая есть у плагина"),
    ),
    ("There is no 3D model in it", Said("В нём нет 3D-модели")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Said("В ней {n} точек, и показана одна из каждых {step}"),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "Записано файлов: {done} из {n}"),
            (Few, "Записано файлов: {done} из {n}"),
            (Many, "Записано файлов: {done} из {n}"),
            (Other, "Записано файлов: {done} из {n}"),
        ]),
    ),
    ("File", Said("Файл")),
    ("What is wrong", Said("Что не так")),
    (
        "{n} files are written",
        Counted(&[
            (One, "Записан {n} файл"),
            (Few, "Записано {n} файла"),
            (Many, "Записано {n} файлов"),
            (Other, "Записано {n} файлов"),
        ]),
    ),
    (
        "Convert {n} models",
        Counted(&[
            (One, "Преобразовать {n} модель"),
            (Few, "Преобразовать {n} модели"),
            (Many, "Преобразовать {n} моделей"),
            (Other, "Преобразовать {n} моделей"),
        ]),
    ),
    (
        "Convert {n} files",
        Counted(&[
            (One, "Преобразовать {n} файл"),
            (Few, "Преобразовать {n} файла"),
            (Many, "Преобразовать {n} файлов"),
            (Other, "Преобразовать {n} файлов"),
        ]),
    ),
    ("New format", Said("Новый формат")),
    ("New unit", Said("Новая единица")),
    ("New up axis", Said("Новая вертикальная ось")),
    ("Old unit", Said("Старая единица")),
    ("Old up axis", Said("Старая вертикальная ось")),
    ("New file", Said("Новый файл")),
    ("Dimensions", Said("Размеры")),
    ("Triangles", Said("Треугольники")),
    ("Points", Said("Точки")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("В {format} нет места для цветов, поэтому они не сохранятся"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("В {format} нет места для изображений на модели, поэтому они не сохранятся"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("В {format} нет места для цветов, лежащих поверх изображения, поэтому они не сохранятся"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("В {format} нет места для нескольких частей, поэтому все {n} станут одной"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said("В {format} нет места для координат так далеко от нуля, поэтому модель сдвинется ближе к нему"),
    ),
    ("mm", Said("мм")),
    ("cm", Said("см")),
    ("m", Said("м")),
    ("in", Said("дюймы")),
    ("Up axis", Said("Вертикальная ось")),
    ("Looking for holes", Said("Поиск дыр")),
    ("Parts", Said("Части")),
    ("Materials", Said("Материалы")),
    ("Made with", Said("Создано в")),
    ("Title", Said("Название")),
    ("Author", Said("Автор")),
    ("Surface", Said("Площадь поверхности")),
    ("Volume", Said("Объём")),
    ("Closed", Said("Замкнута")),
    ("Yes", Said("Да")),
    (
        "{n} holes",
        Counted(&[
            (One, "{n} дыра"),
            (Few, "{n} дыры"),
            (Many, "{n} дыр"),
            (Other, "{n} дыр"),
        ]),
    ),
    ("{width} × {depth} × {height} m", Said("{width} × {depth} × {height} м")),
    (
        "{width} × {depth} × {height} mm",
        Said("{width} × {depth} × {height} мм"),
    ),
    ("{number} m²", Said("{number} м²")),
    ("{number} mm²", Said("{number} мм²")),
    ("{number} cm²", Said("{number} см²")),
    ("{number} m³", Said("{number} м³")),
    ("{number} mm³", Said("{number} мм³")),
    ("{number} cm³", Said("{number} см³")),
    (
        "{n} pictures on it can't be read",
        Counted(&[
            (One, "Не удаётся прочесть {n} изображение на модели"),
            (Few, "Не удаётся прочесть {n} изображения на модели"),
            (Many, "Не удаётся прочесть {n} изображений на модели"),
            (Other, "Не удаётся прочесть {n} изображений на модели"),
        ]),
    ),
    ("Model", Said("Модель")),
    ("Show it", Said("Показать")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "Пропущен {n} повреждённый треугольник"),
            (Few, "Пропущено {n} повреждённых треугольника"),
            (Many, "Пропущено {n} повреждённых треугольников"),
            (Other, "Пропущено {n} повреждённых треугольников"),
        ]),
    ),
    ("As it is", Said("Как есть")),
    ("Edges", Said("Рёбра")),
    ("Shape", Said("Форма")),
    ("Show", Said("Показать")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Сохранить изображения: {n} модель"),
            (Few, "Сохранить изображения: {n} модели"),
            (Many, "Сохранить изображения: {n} моделей"),
            (Other, "Сохранить изображения: {n} моделей"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[
            (One, "Сохранить {n} изображение"),
            (Few, "Сохранить {n} изображения"),
            (Many, "Сохранить {n} изображений"),
            (Other, "Сохранить {n} изображений"),
        ]),
    ),
    ("The picture is too large", Said("Изображение слишком велико")),
    ("Transparent", Said("Прозрачный")),
    ("White", Said("Белый")),
    ("Dark", Said("Тёмный")),
    ("Another color", Said("Другой цвет")),
    ("Width", Said("Ширина")),
    ("Height", Said("Высота")),
    ("Background", Said("Фон")),
    ("Color", Said("Цвет")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("Изображение слишком велико для модели с числом треугольников {n}"),
    ),
    ("Nylon", Said("Нейлон")),
    ("Printer width", Said("Ширина принтера")),
    ("Printer depth", Said("Глубина принтера")),
    ("Printer height", Said("Высота принтера")),
    ("Plastic", Said("Пластик")),
    ("Infill", Said("Заполнение")),
    ("On another side", Said("На другом боку")),
    ("Only at {n}%", Said("Только в масштабе {n}%")),
    ("About {grams} g, {meters} m", Said("Около {grams} г, {meters} м")),
    (
        "It has only points, and no surface that could be printed",
        Said("В ней только точки, поверхности для печати нет"),
    ),
    ("Looking for faults", Said("Поиск дефектов")),
    ("{name} repaired", Said("{name} исправлено")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Проверить для печати {n} модель"),
            (Few, "Проверить для печати {n} модели"),
            (Many, "Проверить для печати {n} моделей"),
            (Other, "Проверить для печати {n} моделей"),
        ]),
    ),
    ("Go on checking", Said("Продолжить проверку")),
    (
        "Repair {n} models",
        Counted(&[
            (One, "Исправить {n} модель"),
            (Few, "Исправить {n} модели"),
            (Many, "Исправить {n} моделей"),
            (Other, "Исправить {n} моделей"),
        ]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said(
            "Красный: дыры и треугольники, обращённые внутрь. Оранжевый: рёбра, общие более чем для двух треугольников.",
        ),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said("Она крошечная. Если её числа заданы не в миллиметрах, преобразуйте её и выберите там единицу"),
    ),
    ("Loose parts", Said("Отдельные части")),
    ("Fits the printer", Said("Помещается в принтер")),
    (
        "“{name}” is written, and a printer can make it",
        Said("Файл «{name}» записан, и принтер может его напечатать"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("Файл «{name}» записан, но исправить удалось не всё"),
    ),
    ("Result", Said("Результат")),
    ("Plastic for all of them", Said("Пластик на все")),
    ("Front", Said("Спереди")),
    ("Side", Said("Сбоку")),
    ("Above", Said("Сверху")),
    ("Corner", Said("С угла")),
    ("Turns it", Said("Поворачивает")),
    ("Moves it", Said("Двигает")),
    ("Dragging", Said("Перетаскивание")),
    (
        "A printer can make it as it is",
        Said("Принтер может напечатать её как есть"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("Принтер может её напечатать. Исправление уберёт лишние треугольники"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("У принтера будут с ней трудности. Исправление запишет рядом исправленную копию"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said(
            "Некоторые поверхности сходятся на одном ребре, поэтому слайсеру приходится угадывать, что внутри. Большинство угадывает верно",
        ),
    ),
    ("Ready", Said("Готова")),
    ("Nearly ready", Said("Почти готова")),
    ("Needs repair", Said("Нужно исправить")),
    ("Shared edges", Said("Общие рёбра")),
    ("Holes", Said("Дыры")),
    ("Triangles facing inwards", Said("Треугольники, обращённые внутрь")),
    ("Triangles there twice", Said("Повторяющиеся треугольники")),
    ("Triangles without an area", Said("Треугольники без площади")),
    ("Fault", Said("Дефект")),
    ("Before", Said("До")),
    ("After", Said("После")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("Изображения рельефа, блеска и свечения не сохранятся"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "Не хватает {n} изображения, например «{name}»"),
            (Few, "Не хватает {n} изображений, например «{name}»"),
            (Many, "Не хватает {n} изображений, например «{name}»"),
            (Other, "Не хватает {n} изображений, например «{name}»"),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("Файл повреждён: не хватает части, которая нужна другой"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("Это старая версия glTF, которую здесь прочесть нельзя"),
    ),
    ("It isn't a 3D model", Said("Это не 3D-модель")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("Не хватает «{name}», в котором её форма"),
    ),
    ("It is cut off", Said("Файл обрезан")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("В нём числа такого типа, которого нет в glTF"),
    ),
    ("Its animations stay behind", Said("Анимация не сохранится")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("Изображения сжаты в KTX2, который здесь показать нельзя"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("Файл сжат методом {packed}, который здесь прочесть нельзя"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("Точки и линии в ней не показаны"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("Этот файл создан компилятором, и в нём часть программы, а не 3D-модель"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("Цветов нет, так как не хватает «{name}»"),
    ),
    ("It is empty", Said("Он пуст")),
    (
        "It is broken and can't be read",
        Said("Файл повреждён, и прочесть его нельзя"),
    ),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("Числа в нём записаны неизвестным способом: «{word}»"),
    ),
    (
        "The file ends too early, so something is missing",
        Said("Файл обрывается слишком рано, поэтому чего-то не хватает"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("Это подписанный список Windows, а не 3D-модель"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("В нём субтитры, а не 3D-модель"),
    ),
    ("Filament {n}", Said("Филамент {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("Это не 3MF, или не хватает его конца"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("Файл сжат способом, который здесь прочесть нельзя"),
    ),
    ("“{name}” in it is broken", Said("«{name}» внутри него повреждён")),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("В ней только точки, а в {format} есть место только для поверхностей"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("Ни у одного её треугольника нет площади, а в 3MF для таких нет места"),
    ),
];
