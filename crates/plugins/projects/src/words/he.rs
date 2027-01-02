//! Hebrew.

use glint_plugin::words::Form::{One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("הסר מהרשימה")),
    ("Folders with projects", Said("תיקיות עם פרויקטים")),
    ("Folder", Said("תיקייה")),
    ("Projects", Said("פרויקטים")),
    ("Back", Said("אחורה")),
    ("Add a folder…", Said("הוסף תיקייה…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "באילו תיקיות נמצאים הפרויקטים שלך? כל מה שתחתיהן נמצא: כל מאגר Git, וכל תיקייה עם קובץ כמו package.json, Cargo.toml או App.csproj.",
        ),
    ),
    ("Pick a folder with projects in it", Said("בחר תיקייה עם פרויקטים")),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: קובץ אחד עד כה"),
            (Two, "{folder}: {n} קבצים עד כה"),
            (Other, "{folder}: {n} קבצים עד כה"),
        ]),
    ),
    ("All", Said("הכול")),
    ("Not committed", Said("ללא קומיט")),
    ("Not pushed", Said("ללא push")),
    ("No server", Said("ללא שרת")),
    ("Name", Said("שם")),
    ("Show", Said("הצגה")),
    (
        "None of your projects is like this.",
        Said("אף אחד מהפרויקטים שלך אינו כזה."),
    ),
    (
        "There are no projects in these folders.",
        Said("אין פרויקטים בתיקיות האלה."),
    ),
    ("Folders…", Said("תיקיות…")),
    ("Look again", Said("חפש שוב")),
    ("Free up space…", Said("פנה מקום…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (One, "בפרויקט אחד מתוך {all} יש עבודה שעדיין אינה על שרת."),
            (Two, "ב-{n} מתוך {all} פרויקטים יש עבודה שעדיין אינה על שרת."),
            (Other, "ב-{n} מתוך {all} פרויקטים יש עבודה שעדיין אינה על שרת."),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("Git לא נמצא במחשב הזה, ולכן לא ידוע דבר על קומיטים. הורד אותו מ-git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git לא יכול לקרוא חלק מהפרויקטים האלה. הפקודה \"git status\" בתיקיות שלהם מסבירה למה"),
    ),
    ("Project", Said("פרויקט")),
    ("Kind", Said("סוג")),
    ("Branch", Said("ענף")),
    ("Changes", Said("שינויים")),
    ("Stashes", Said("Stash")),
    ("To push", Said("ל-push")),
    ("To pull", Said("ל-pull")),
    ("Last worked on", Said("עבודה אחרונה")),
    ("Can be freed", Said("ניתן לפנות")),
    ("not in Git", Said("לא ב-Git")),
    ("Git can't read it", Said("Git לא יכול לקרוא אותו")),
    ("no branch", Said("ללא ענף")),
    ("no server", Said("ללא שרת")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} בסל המיחזור. המקום יתפנה ברגע שתרוקן אותו"),
    ),
    ("Free up space", Said("פנה מקום")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("תוצרי בנייה, חבילות ומטמונים, שכלי הפרויקט יוצרים מחדש כשהם נחוצים."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("בהתחלה מסומנים אלה שאיש לא נגע בהם חודש."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("אין כאן דבר שכלי פרויקט יכולים ליצור מחדש."),
    ),
    ("Move {size} to the Recycle Bin", Said("העבר {size} לסל המיחזור")),
    ("Folders", Said("תיקיות")),
    ("Made by", Said("נוצר על ידי")),
    ("Last changed", Said("שינוי אחרון")),
    ("Size", Said("גודל")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said("Git לא נמצא במחשב הזה. רק Git יודע מה צריך לשמור במאגר, ולכן המאגרים הושמטו"),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("Git לא יכול לקרוא את הפרויקטים האלה, ולכן הם הושמטו. הפקודה \"git status\" שם מסבירה למה: {paths}"),
    ),
];
