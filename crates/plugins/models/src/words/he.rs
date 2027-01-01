//! Hebrew.

use glint_plugin::words::Form::{One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "It can't be checked for holes, as it has more than {n} triangles",
        Said("אי אפשר לבדוק אם יש בו חורים, כי יש בו יותר מ-{n} משולשים"),
    ),
    (
        "None of its triangles has an area, so there is no surface that could be printed",
        Said("לאף אחד מהמשולשים שלו אין שטח, ולכן אין משטח שאפשר להדפיס"),
    ),
    (
        "It is too large for the memory that a plugin has",
        Said("הוא גדול מדי לזיכרון שיש לתוסף"),
    ),
    ("There is no 3D model in it", Said("אין בו מודל תלת-ממדי")),
    (
        "It has {n} points, and one in {step} of them is shown",
        Said("יש בו {n} נקודות, ומוצגת אחת מכל {step} מהן"),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "הקובץ לא נכתב"),
            (Two, "נכתבו {done} מתוך {n} קבצים"),
            (Other, "נכתבו {done} מתוך {n} קבצים"),
        ]),
    ),
    ("File", Said("קובץ")),
    ("What is wrong", Said("מה לא בסדר")),
    (
        "{n} files are written",
        Counted(&[
            (One, "הקובץ נכתב"),
            (Two, "{n} קבצים נכתבו"),
            (Other, "{n} קבצים נכתבו"),
        ]),
    ),
    (
        "Convert {n} models",
        Counted(&[(One, "המר מודל"), (Two, "המר {n} מודלים"), (Other, "המר {n} מודלים")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "המר"), (Two, "המר {n} קבצים"), (Other, "המר {n} קבצים")]),
    ),
    ("New format", Said("פורמט חדש")),
    ("New unit", Said("יחידה חדשה")),
    ("New up axis", Said("ציר אנכי חדש")),
    ("Old unit", Said("יחידה ישנה")),
    ("Old up axis", Said("ציר אנכי ישן")),
    ("New file", Said("קובץ חדש")),
    ("Dimensions", Said("ממדים")),
    ("Triangles", Said("משולשים")),
    ("Points", Said("נקודות")),
    (
        "{format} has no room for colors, so they stay behind",
        Said("ב-{format} אין מקום לצבעים, ולכן הם לא עוברים"),
    ),
    (
        "{format} has no room for the pictures on it, so they stay behind",
        Said("ב-{format} אין מקום לתמונות שעליו, ולכן הן לא עוברות"),
    ),
    (
        "{format} has no room for colors that lie over a picture, so they stay behind",
        Said("ב-{format} אין מקום לצבעים שמונחים על תמונה, ולכן הם לא עוברים"),
    ),
    (
        "{format} has no room for {n} parts, so they become one",
        Said("ב-{format} אין מקום ל-{n} חלקים, ולכן הם נעשים לאחד"),
    ),
    (
        "{format} has no room for places this far from zero, so the model moves closer to it",
        Said("ב-{format} אין מקום למיקומים כה רחוקים מאפס, ולכן המודל מתקרב אליו"),
    ),
    ("mm", Said("מ\"מ")),
    ("cm", Said("ס\"מ")),
    ("m", Said("מ'")),
    ("in", Said("אינץ'")),
    ("Up axis", Said("ציר אנכי")),
    ("Looking for holes", Said("חיפוש חורים")),
    ("Parts", Said("חלקים")),
    ("Materials", Said("חומרים")),
    ("Made with", Said("נוצר באמצעות")),
    ("Title", Said("כותרת")),
    ("Author", Said("מחבר")),
    ("Surface", Said("שטח פנים")),
    ("Volume", Said("נפח")),
    ("Closed", Said("סגור")),
    ("Yes", Said("כן")),
    (
        "{n} holes",
        Counted(&[(One, "חור אחד"), (Two, "{n} חורים"), (Other, "{n} חורים")]),
    ),
    (
        "{width} × {depth} × {height} m",
        Said("{width} × {depth} × {height} מ'"),
    ),
    (
        "{width} × {depth} × {height} mm",
        Said("{width} × {depth} × {height} מ\"מ"),
    ),
    ("{number} m²", Said("{number} מ\"ר")),
    ("{number} mm²", Said("{number} ממ\"ר")),
    ("{number} cm²", Said("{number} סמ\"ר")),
    ("{number} m³", Said("{number} מ\"ק")),
    ("{number} mm³", Said("{number} ממ\"ק")),
    ("{number} cm³", Said("{number} סמ\"ק")),
    (
        "{n} pictures on it can't be read",
        Counted(&[
            (One, "אי אפשר לקרוא תמונה אחת שעליו"),
            (Two, "אי אפשר לקרוא {n} תמונות שעליו"),
            (Other, "אי אפשר לקרוא {n} תמונות שעליו"),
        ]),
    ),
    ("Model", Said("מודל")),
    ("Show it", Said("הצג אותו")),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "משולש פגום אחד הושמט"),
            (Two, "{n} משולשים פגומים הושמטו"),
            (Other, "{n} משולשים פגומים הושמטו"),
        ]),
    ),
    ("As it is", Said("כפי שהוא")),
    ("Edges", Said("צלעות")),
    ("Shape", Said("צורה")),
    ("Show", Said("הצגה")),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "שמור תמונה של מודל"),
            (Two, "שמור תמונות של {n} מודלים"),
            (Other, "שמור תמונות של {n} מודלים"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[
            (One, "שמור את התמונה"),
            (Two, "שמור {n} תמונות"),
            (Other, "שמור {n} תמונות"),
        ]),
    ),
    ("The picture is too large", Said("התמונה גדולה מדי")),
    ("Transparent", Said("שקוף")),
    ("White", Said("לבן")),
    ("Dark", Said("כהה")),
    ("Another color", Said("צבע אחר")),
    ("Width", Said("רוחב")),
    ("Height", Said("גובה")),
    ("Background", Said("רקע")),
    ("Color", Said("צבע")),
    (
        "The picture is too large for a model with {n} triangles",
        Said("התמונה גדולה מדי למודל עם {n} משולשים"),
    ),
    ("Nylon", Said("ניילון")),
    ("Printer width", Said("רוחב המדפסת")),
    ("Printer depth", Said("עומק המדפסת")),
    ("Printer height", Said("גובה המדפסת")),
    ("Plastic", Said("פלסטיק")),
    ("Infill", Said("מילוי")),
    ("On another side", Said("על צד אחר")),
    ("Only at {n}%", Said("רק ב-{n}%")),
    ("About {grams} g, {meters} m", Said("בערך {grams} גרם, {meters} מ'")),
    (
        "It has only points, and no surface that could be printed",
        Said("יש בו רק נקודות, ואין משטח שאפשר להדפיס"),
    ),
    ("Looking for faults", Said("חיפוש פגמים")),
    ("{name} repaired", Said("{name} מתוקן")),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "בדוק מודל להדפסה"),
            (Two, "בדוק {n} מודלים להדפסה"),
            (Other, "בדוק {n} מודלים להדפסה"),
        ]),
    ),
    ("Go on checking", Said("המשך לבדוק")),
    (
        "Repair {n} models",
        Counted(&[(One, "תקן"), (Two, "תקן {n} מודלים"), (Other, "תקן {n} מודלים")]),
    ),
    (
        "Red: holes, and triangles that face inwards. Orange: edges that more than two triangles share.",
        Said("אדום: חורים ומשולשים שפונים פנימה. כתום: צלעות שיותר משני משולשים חולקים."),
    ),
    (
        "It is tiny. If its numbers aren't millimeters, convert it and choose its unit there",
        Said("הוא זעיר. אם המספרים שלו אינם מילימטרים, המר אותו ובחר שם את היחידה שלו"),
    ),
    ("Loose parts", Said("חלקים נפרדים")),
    ("Fits the printer", Said("נכנס למדפסת")),
    (
        "“{name}” is written, and a printer can make it",
        Said("\"{name}\" נכתב, ומדפסת יכולה להדפיס אותו"),
    ),
    (
        "“{name}” is written, but not everything could be mended",
        Said("\"{name}\" נכתב, אבל לא הכול ניתן לתיקון"),
    ),
    ("Result", Said("תוצאה")),
    ("Plastic for all of them", Said("פלסטיק לכולם")),
    ("Front", Said("חזית")),
    ("Side", Said("צד")),
    ("Above", Said("מלמעלה")),
    ("Corner", Said("פינה")),
    ("Turns it", Said("מסובבת אותו")),
    ("Moves it", Said("מזיזה אותו")),
    ("Dragging", Said("גרירה")),
    (
        "A printer can make it as it is",
        Said("מדפסת יכולה להדפיס אותו כפי שהוא"),
    ),
    (
        "A printer can make it. Repair takes out the triangles that aren't needed",
        Said("מדפסת יכולה להדפיס אותו. תיקון מוציא את המשולשים שאין בהם צורך"),
    ),
    (
        "A printer will have trouble with it. Repair writes a mended copy next to it",
        Said("למדפסת יהיו קשיים איתו. תיקון כותב עותק מתוקן לידו"),
    ),
    (
        "Some surfaces meet at one edge, so a slicer has to guess what is inside. Most get it right",
        Said("כמה משטחים נפגשים בצלע אחת, ולכן תוכנת פריסה צריכה לנחש מה בפנים. רובן צודקות"),
    ),
    ("Ready", Said("מוכן")),
    ("Nearly ready", Said("כמעט מוכן")),
    ("Needs repair", Said("דורש תיקון")),
    ("Shared edges", Said("צלעות משותפות")),
    ("Holes", Said("חורים")),
    ("Triangles facing inwards", Said("משולשים שפונים פנימה")),
    ("Triangles there twice", Said("משולשים כפולים")),
    ("Triangles without an area", Said("משולשים ללא שטח")),
    ("Fault", Said("פגם")),
    ("Before", Said("לפני")),
    ("After", Said("אחרי")),
    (
        "Its pictures for bumps, gloss and glow stay behind",
        Said("התמונות שלו לבליטות, לברק ולזוהר לא עוברות"),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "התמונה \"{name}\" חסרה"),
            (Two, "{n} תמונות חסרות, למשל \"{name}\""),
            (Other, "{n} תמונות חסרות, למשל \"{name}\""),
        ]),
    ),
    (
        "It is broken, as a part is missing that another one needs",
        Said("הוא פגום, כי חסר בו חלק שחלק אחר צריך"),
    ),
    (
        "It is of an old version of glTF, which can't be read here",
        Said("הוא בגרסה ישנה של glTF, שאי אפשר לקרוא כאן"),
    ),
    ("It isn't a 3D model", Said("זה לא מודל תלת-ממדי")),
    (
        "“{name}” is missing, which has the shape of it",
        Said("חסר \"{name}\", שבו הצורה שלו"),
    ),
    ("It is cut off", Said("הוא קטוע")),
    (
        "It has numbers of a kind that glTF doesn't have",
        Said("יש בו מספרים מסוג שלא קיים ב-glTF"),
    ),
    ("Its animations stay behind", Said("ההנפשות שלו לא עוברות")),
    (
        "Its pictures are packed as KTX2, which can't be shown here",
        Said("התמונות שלו דחוסות ב-KTX2, שאי אפשר להציג כאן"),
    ),
    (
        "It is packed with {packed}, which can't be read here",
        Said("הוא דחוס ב-{packed}, שאי אפשר לקרוא כאן"),
    ),
    (
        "The points and lines in it aren't shown",
        Said("הנקודות והקווים שבו לא מוצגים"),
    ),
    (
        "It comes from a compiler and has a part of a program in it, not a 3D model",
        Said("הוא מגיע ממהדר ויש בו חלק של תוכנה, לא מודל תלת-ממדי"),
    ),
    (
        "Its colors aren't there, as “{name}” is missing",
        Said("הצבעים שלו לא כאן, כי \"{name}\" חסר"),
    ),
    ("It is empty", Said("הוא ריק")),
    ("It is broken and can't be read", Said("הוא פגום ואי אפשר לקרוא אותו")),
    (
        "Its numbers are written in a way that nobody knows: “{word}”",
        Said("המספרים שלו כתובים בצורה לא מוכרת: \"{word}\""),
    ),
    (
        "The file ends too early, so something is missing",
        Said("הקובץ נגמר מוקדם מדי, ולכן חסר משהו"),
    ),
    (
        "It is a signed list of Windows, not a 3D model",
        Said("זו רשימה חתומה של Windows, לא מודל תלת-ממדי"),
    ),
    (
        "It has subtitles in it, not a 3D model",
        Said("יש בו כתוביות, לא מודל תלת-ממדי"),
    ),
    ("Filament {n}", Said("פילמנט {n}")),
    (
        "It isn't a 3MF, or its end is missing",
        Said("זה לא 3MF, או שהסוף שלו חסר"),
    ),
    (
        "It is packed in a way that can't be read here",
        Said("הוא דחוס בצורה שאי אפשר לקרוא כאן"),
    ),
    ("“{name}” in it is broken", Said("\"{name}\" שבתוכו פגום")),
    (
        "It has only points, and {format} has only room for surfaces",
        Said("יש בו רק נקודות, וב-{format} יש מקום רק למשטחים"),
    ),
    (
        "None of its triangles has an area, and 3MF has no room for those",
        Said("לאף אחד מהמשולשים שלו אין שטח, וב-3MF אין להם מקום"),
    ),
];
