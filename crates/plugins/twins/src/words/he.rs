//! Hebrew.

use glint_plugin::words::Form::{One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("\"{name}\" רק מוביל לתיקייה אחרת. בחר בה במקומו"),
    ),
    ("Looking for pictures", Said("מחפש תמונות")),
    (
        "{n} pictures so far",
        Counted(&[
            (One, "תמונה אחת עד כה"),
            (Two, "{n} תמונות עד כה"),
            (Other, "{n} תמונות עד כה"),
        ]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("תמונות דומות ב-\"{name}\""),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("תמונות דומות ב-{n} תיקיות"),
    ),
    ("No two pictures look alike", Said("אין שתי תמונות דומות")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("רק {n} התמונות הראשונות הושוו. בחר תיקייה עם פחות תמונות"),
    ),
    ("Pictures", Said("תמונות")),
    ("Less good ones", Said("הפחות טובות")),
    ("Space they take", Said("המקום התפוס")),
    ("How alike", Said("מידת הדמיון")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said("מ-95% ומעלה זו לרוב אותה תמונה בגודל או באיכות אחרים. מתחת לזה מופיעות גם תמונות אחרות מאותו רצף"),
    ),
    ("Look again", Said("חפש שוב")),
    ("Best, {width} × {height}", Said("הטובה ביותר, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("{like}% דמיון, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. {n} תמונות")),
    ("Keep only this one", Said("השאר רק את זה")),
    ("Page {page} of {n}", Said("עמוד {page} מתוך {n}")),
    ("Back", Said("אחורה")),
    ("Next", Said("הבא")),
    ("Name", Said("שם")),
    ("Folder", Said("תיקייה")),
    ("Pixels", Said("פיקסלים")),
    ("Size", Said("גודל")),
    ("Changed", Said("שונה")),
    ("Recycle it", Said("העבר לסל המיחזור")),
    ("“{one}” and “{other}”", Said("\"{one}\" ו-\"{other}\"")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("\"{one}\" ו-\"{other}\", זו מעל זו"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("התיקייה להשוואה עם \"{name}\""),
    ),
    ("Compare “{name}”", Said("השווה את \"{name}\"")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("עם איזו תיקייה? היא יכולה להיות בכונן אחר, למשל גיבוי."),
    ),
    ("Pick the other folder…", Said("בחר את התיקייה האחרת…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("אחת התיקיות נמצאת בתוך האחרת. בחר שתיים נפרדות"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("שתיהן אותה תיקייה, בשתי דרכים"),
    ),
    (
        "{n} files so far",
        Counted(&[
            (One, "קובץ אחד עד כה"),
            (Two, "{n} קבצים עד כה"),
            (Other, "{n} קבצים עד כה"),
        ]),
    ),
    ("Only in “{name}”: {n}", Said("רק ב-\"{name}\": {n}")),
    ("Different: {n}", Said("שונים: {n}")),
    ("Elsewhere: {n}", Said("במקום אחר: {n}")),
    ("Both have the same files", Said("בשתיהן אותם קבצים")),
    ("Files that are the same", Said("קבצים זהים")),
    ("Show", Said("הצגה")),
    (
        "Files with the same name, size and date count as the same.",
        Said("קבצים עם אותו שם, גודל ותאריך נחשבים זהים."),
    ),
    ("Compare every byte", Said("השווה כל בית")),
    ("Of these elsewhere", Said("מתוכם במקום אחר")),
    ("Files", Said("קבצים")),
    ("In", Said("בתוך")),
    ("Age", Said("גיל")),
    ("Newer", Said("חדש יותר")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "העתק קובץ אחד ({size}) אל \"{name}\""),
            (Two, "העתק {n} קבצים ({size}) אל \"{name}\""),
            (Other, "העתק {n} קבצים ({size}) אל \"{name}\""),
        ]),
    ),
    ("All files", Said("כל הקבצים")),
    ("Videos", Said("סרטונים")),
    ("Sound", Said("שמע")),
    ("Documents", Said("מסמכים")),
    ("Other types", Said("סוגים אחרים")),
    ("Look for", Said("חפש")),
    ("Types", Said("סוגים")),
    ("Any size", Said("כל גודל")),
    ("At least", Said("לפחות")),
    ("Folders to skip", Said("תיקיות לדילוג")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (One, "כל העותקים של \"{name}\" מסומנים, כך שלא יישאר ממנו דבר"),
            (
                Two,
                "ב-{n} קבוצות כל הקבצים מסומנים, כך שלא יישאר דבר מ-\"{name}\" ומאחרים",
            ),
            (
                Other,
                "ב-{n} קבוצות כל הקבצים מסומנים, כך שלא יישאר דבר מ-\"{name}\" ומאחרים",
            ),
        ]),
    ),
    ("Recycle the last ones, too", Said("העבר לסל המיחזור גם את האחרונים")),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "העבר קובץ אחד לסל המיחזור ופנה {size}"),
            (Two, "העבר {n} קבצים לסל המיחזור ופנה {size}"),
            (Other, "העבר {n} קבצים לסל המיחזור ופנה {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "העבר קובץ אחד לסל המיחזור"),
            (Two, "העבר {n} קבצים לסל המיחזור"),
            (Other, "העבר {n} קבצים לסל המיחזור"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("{size} נמצאים בסל המיחזור, ויתפנו כשתרוקן אותו"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "\"{name}\" השתנה מאז ההשוואה, ולכן הוא נשאר"),
            (Two, "{n} קבצים השתנו מאז ההשוואה, למשל \"{name}\". הם נשארים"),
            (Other, "{n} קבצים השתנו מאז ההשוואה, למשל \"{name}\". הם נשארים"),
        ]),
    ),
    ("The oldest", Said("הישן ביותר")),
    ("The newest", Said("החדש ביותר")),
    ("The one with the shortest path", Said("זה עם הנתיב הקצר ביותר")),
    ("The one in a folder", Said("זה שבתיקייה מסוימת")),
    ("Keep", Said("השאר")),
    (
        "Where none is in it, the oldest is kept",
        Said("אם אף אחד לא נמצא בה, נשאר הישן ביותר"),
    ),
    ("Stop looking", Said("הפסק לחפש")),
    (
        "It was stopped before it had seen everything",
        Said("זה נעצר לפני שהכול נבדק"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (One, "\"{name}\" נמצא רק באינטרנט. שמור אותו במחשב הזה כדי שיושווה"),
            (
                Two,
                "{n} קבצים נמצאים רק באינטרנט, למשל \"{name}\". שמור אותם במחשב הזה כדי שיושוו",
            ),
            (
                Other,
                "{n} קבצים נמצאים רק באינטרנט, למשל \"{name}\". שמור אותם במחשב הזה כדי שיושוו",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "לא ניתן לקרוא את \"{name}\""),
            (Two, "לא ניתן לקרוא {n} פריטים, למשל \"{name}\""),
            (Other, "לא ניתן לקרוא {n} פריטים, למשל \"{name}\""),
        ]),
    ),
    ("Looking for files", Said("מחפש קבצים")),
    ("Twins in “{name}”", Said("קבצים כפולים ב-\"{name}\"")),
    ("Twins in {n} folders", Said("קבצים כפולים ב-{n} תיקיות")),
    ("No two files are the same", Said("אין שני קבצים זהים")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("רק {n} הקבצים הראשונים הושוו. חפש סוג אחד, או קבצים גדולים יותר"),
    ),
    ("Copies", Said("עותקים")),
    ("{number}. {n} files of {size}", Said("{number}. {n} קבצים של {size}")),
];
