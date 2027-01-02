//! Hebrew.

use glint_plugin::words::Form::{One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("לא אפשרת לתוסף לגשת אל {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("השרת לא מקבל את המשתמש והסיסמה האלה"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("הכתובת הזו לא תומכת ב-WebDAV"),
    ),
    (
        "The folder that it goes into isn't there",
        Said("התיקייה שאליה הוא מיועד לא קיימת"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("הוא נעול בשרת, כי מישהו פתח אותו"),
    ),
    ("The server wants a user and a password", Said("השרת מבקש משתמש וסיסמה")),
    ("This server can't do that", Said("השרת הזה לא יכול לעשות את זה")),
    (
        "The server didn't rename all that is in it",
        Said("השרת לא שינה את השם של כל מה שבתוכה"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("השרת לא מחק את כל מה שבתוכה"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("השרת דורש דרך כניסה שאין לתוסף הזה"),
    ),
    ("Servers", Said("שרתים")),
    ("Download…", Said("הורד…")),
    ("Rename…", Said("שנה שם…")),
    ("Copy a link…", Said("העתק קישור…")),
    ("Delete…", Said("מחק…")),
    ("New folder…", Said("תיקייה חדשה…")),
    ("All servers", Said("כל השרתים")),
    ("Delete from “{name}”?", Said("למחוק מ-\"{name}\"?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("ברוב השרתים אין סל מיחזור. מה שנמחק שם אבד"),
    ),
    ("Files", Said("קבצים")),
    ("Folders", Said("תיקיות")),
    ("Size", Said("גודל")),
    ("Name", Said("שם")),
    ("Delete for good", Said("מחק לצמיתות")),
    ("Cancel", Said("ביטול")),
    ("“{name}”: {reason}", Said("\"{name}\": {reason}")),
    ("Download to", Said("הורד אל")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "קובץ אחד נמצא ב-\"{folder}\""),
            (Two, "{n} קבצים נמצאים ב-\"{folder}\""),
            (Other, "{n} קבצים נמצאים ב-\"{folder}\""),
        ]),
    ),
    ("Open the folder", Said("פתח את התיקייה")),
    (
        "Fill in the server's name or address",
        Said("מלא את שם השרת או את כתובתו"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("\"{address}\" אינו שם של שרת"),
    ),
    ("Fill in the address of the server", Said("מלא את כתובת השרת")),
    (
        "“{address}” isn't the address of a server",
        Said("\"{address}\" אינה כתובת של שרת"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("מלא את המשתמש והסיסמה למטה, לא בכתובת"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "קובץ או תיקייה אחת עד כה"),
            (Two, "{n} קבצים ותיקיות עד כה"),
            (Other, "{n} קבצים ותיקיות עד כה"),
        ]),
    ),
    ("There is nothing in it.", Said("אין בה כלום.")),
    ("Find", Said("חפש")),
    ("A part of the name", Said("חלק מהשם")),
    ("Changed", Said("שונה")),
    ("Open", Said("פתח")),
    ("Shown: {n} of {all}", Said("מוצגים: {n} מתוך {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("מלא שוב את הסיסמה. הקודמת הייתה של שרת אחר"),
    ),
    ("Change “{name}”", Said("שנה את \"{name}\"")),
    ("Add a server", Said("הוסף שרת")),
    ("Kind", Said("סוג")),
    ("Name in the list", Said("השם ברשימה")),
    ("Empty: the one that it has itself", Said("ריק: השם שיש לו עצמו")),
    ("Save", Said("שמור")),
    ("Add", Said("הוסף")),
    ("Keep it anyway", Said("שמור אותו בכל זאת")),
    (
        "Stays as it is while this is empty",
        Said("נשאר כפי שהוא כל עוד זה ריק"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("לשרתי Linux, אחסון אתרים ו-NAS. ה-ssh של Windows נכנס עם המפתח שלך."),
    ),
    ("Server", Said("שרת")),
    ("User", Said("משתמש")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("ריק: לפי הגדרות ה-SSH שלך, או השם שלך כאן"),
    ),
    ("Port", Said("יציאה")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("ריק: 22, או לפי הגדרות ה-SSH שלך"),
    ),
    ("Key file", Said("קובץ מפתח")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("ריק: המפתחות בתיקייה .ssh שלך, ואלה של ssh-agent"),
    ),
    ("Folder to begin in", Said("תיקיית ההתחלה")),
    ("Empty: your home folder", Said("ריק: תיקיית הבית שלך")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "נדרש מפתח, לא סיסמה. אם אין לך עדיין, הרץ `ssh-keygen` במסוף. אחר כך הוסף את השורה שב-`.ssh\\id_ed25519.pub` אל `~/.ssh/authorized_keys` בשרת. מפתח עם ביטוי סיסמה חייב להיות ב-ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("ל-Nextcloud, ownCloud, NAS ושרתי אינטרנט אחרים."),
    ),
    ("Address", Said("כתובת")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud מציג אותה ב\"קבצים\", בהגדרות שלמטה משמאל"),
    ),
    ("Password", Said("סיסמה")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("עם אימות דו-שלבי, צור סיסמת אפליקציה בהגדרות החשבון שלך שם"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("ל-Amazon S3, Cloudflare R2, Backblaze B2, MinIO וכל מה שעובד כמוהם."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("נקראת לעיתים קרובות endpoint. בזו של Amazon מופיע האזור שלך, ובזו של Cloudflare החשבון שלך"),
    ),
    ("Key ID", Said("מזהה מפתח")),
    (
        "Empty: only what everybody may see",
        Said("ריק: רק מה שכולם רשאים לראות"),
    ),
    ("Secret key", Said("מפתח סודי")),
    ("Bucket", Said("Bucket")),
    ("Empty: all that the key can list", Said("ריק: כל מה שהמפתח יכול להציג")),
    (
        "The address is that of this bucket alone",
        Said("הכתובת היא של ה-Bucket הזה בלבד"),
    ),
    ("Region", Said("אזור")),
    (
        "Empty: the one in the address, or what the service says",
        Said("ריק: זה שבכתובת, או מה שהשירות אומר"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("עם http, אחרים באותה רשת יכולים לקרוא את מה שנשלח. השתמש ב-https אם השרת תומך בו"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("הקישור הועתק. מי שיפתח אותו יצטרך להיכנס"),
    ),
    ("1 hour", Said("שעה אחת")),
    ("1 day", Said("יום אחד")),
    ("7 days", Said("7 ימים")),
    ("A link to “{name}”", Said("קישור אל \"{name}\"")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("מי שיש לו אותו יכול להוריד את הקובץ ללא מפתח, עד שיתום הזמן."),
    ),
    ("It holds for", Said("תקף למשך")),
    ("Copy", Said("העתק")),
    ("The link is copied", Said("הקישור הועתק")),
    ("Your servers", Said("השרתים שלך")),
    ("In your SSH settings", Said("בהגדרות ה-SSH שלך")),
    ("Change…", Said("שנה…")),
    ("Remove…", Said("הסר…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("אין עדיין שרת. הוסף שרת עם SFTP, WebDAV או S3 כדי לראות כאן את הקבצים שלו."),
    ),
    ("Add a server…", Said("הוסף שרת…")),
    ("Remove “{name}”?", Said("להסיר את \"{name}\"?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("הוא יוסר מהרשימה הזו, עם הסיסמה או המפתח שלו. בשרת עצמו לא משתנה דבר."),
    ),
    ("Remove", Said("הסר")),
    ("Back", Said("אחורה")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("אין מה לראות כאן מקובץ כזה. הורד אותו כדי לפתוח אותו"),
    ),
    ("This is its beginning.", Said("זוהי ההתחלה שלו.")),
    ("New folder in “{folder}”", Said("תיקייה חדשה ב-\"{folder}\"")),
    ("Make it", Said("צור")),
    ("Rename “{name}”", Said("שנה את השם של \"{name}\"")),
    ("Rename", Said("שנה שם")),
    (
        "{n} files so far",
        Counted(&[
            (One, "קובץ אחד עד כה"),
            (Two, "{n} קבצים עד כה"),
            (Other, "{n} קבצים עד כה"),
        ]),
    ),
    ("Fill in a name", Said("מלא שם")),
    ("A name can't have a “/” in it", Said("שם לא יכול לכלול \"/\"")),
    ("A name can't be only dots", Said("שם לא יכול להיות רק נקודות")),
    ("Send to a server", Said("שלח לשרת")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "קובץ אחד נשלח אל \"{server}\""),
            (Two, "{n} קבצים נשלחו אל \"{server}\""),
            (Other, "{n} קבצים נשלחו אל \"{server}\""),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "קובץ אחד כבר היה שם"),
            (Two, "{n} קבצים כבר היו שם"),
            (Other, "{n} קבצים כבר היו שם"),
        ]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("\"{name}\" יישלח לתיקייה שפתוחה כאן."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "פריט אחד יישלח לתיקייה שפתוחה כאן."),
            (Two, "{n} פריטים יישלחו לתיקייה שפתוחה כאן."),
            (Other, "{n} פריטים יישלחו לתיקייה שפתוחה כאן."),
        ]),
    ),
    ("Keep both", Said("שמור את שניהם")),
    ("Replace", Said("החלף")),
    ("Skip", Said("דלג")),
    ("Send to “{name}”", Said("שלח אל \"{name}\"")),
    ("When a name is taken", Said("כששם כבר תפוס")),
    ("Send here", Said("שלח לכאן")),
    ("Not all is there yet", Said("עדיין לא הכול שם")),
    (
        "Files that are done: {n} of {all}.",
        Said("קבצים שהושלמו: {n} מתוך {all}."),
    ),
    ("What is wrong", Said("מה לא בסדר")),
    ("Try the rest again", Said("נסה שוב את השאר")),
    ("Is it still the right server?", Said("האם זה עדיין השרת הנכון?")),
    ("Is it the right server?", Said("האם זה השרת הנכון?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "\"{name}\" מציג מפתח אחר מבעבר. או שהוא הוגדר מחדש, או שמישהו אחר עונה במקומו. שאל את מי שמנהל אותו לפני שתמשיך",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("המחשב הזה רואה את \"{name}\" בפעם הראשונה. המפתח שבו הוא מוכיח מי הוא:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "השווה אותו למה שמנהל השרת אומר לך. בשרת עצמו, הפקודה הזו מציגה את המפתחות שלו: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("קבל את המפתח החדש")),
    ("It is the right one", Said("זה הנכון")),
    (
        "There is no such file or folder on the server",
        Said("אין בשרת קובץ או תיקייה כאלה"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("השרת לא מרשה לך לעשות את זה"),
    ),
    ("There is something with this name already", Said("כבר יש משהו בשם הזה")),
    ("There is no room left on the server", Said("לא נשאר מקום בשרת")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint לא מרשה לתוסף לכתוב קבצים מהסוג הזה, כי הם עלולים להיות תוכנות"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("אף אחד לא יכול לבקש אותו, כי חלק מהנתיב שלו הוא רק נקודות"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("לא ניתן לשלוח ל-S3 קבצים גדולים מ-{size}"),
    ),
    ("This key isn't allowed to do that", Said("למפתח הזה אין הרשאה לכך")),
    ("There is no bucket with this name", Said("אין Bucket בשם הזה")),
    (
        "The service doesn't know this key ID",
        Said("השירות לא מכיר את מזהה המפתח הזה"),
    ),
    ("The secret key is wrong", Said("המפתח הסודי שגוי")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("השעון של המחשב הזה שגוי. כוון אותו, כי השירות משווה אותו לשלו"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("הוא בארכיון. בקש קודם מהשירות להחזיר אותו"),
    ),
    ("The service didn't do it: {words}", Said("השירות לא עשה זאת: {words}")),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("ה-Bucket הזה נמצא באזור {region}. השתמש בכתובת של האזור הזה"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("המפתח הזה לא יכול להציג את רשימת ה-Buckets. מלא את השם של שלך"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("זו כתובת של Bucket יחיד. מלא גם את השם שלו"),
    ),
    ("This address doesn't speak S3", Said("הכתובת הזו לא תומכת ב-S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3 לא משנה שם של קובץ גדול מ-5 GB"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("לא ניתן לשים שם את הקובץ החדש. הישן נקרא עכשיו \"{name}\""),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("הקובץ החדש שם. לא ניתן להסיר את הישן, והוא נקרא עכשיו \"{name}\""),
    ),
    ("The server's answer is broken", Said("התשובה של השרת פגומה")),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("השרת כותב \"{text}\" במקום להשתמש ב-SFTP. לעיתים קרובות פקודה ב-.bashrc שלו גורמת לזה"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("השרת לא עשה זאת, ולא אומר למה"),
    ),
    ("The server didn't do it: {words}", Said("השרת לא עשה זאת: {words}")),
    ("The server doesn't speak SFTP", Said("השרת לא תומך ב-SFTP")),
    ("The server has hung up", Said("השרת ניתק")),
    (
        "The server shows another key than before",
        Said("השרת מציג מפתח אחר מבעבר"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("המחשב הזה עוד לא מכיר את השרת"),
    ),
    ("There is no key at {path}", Said("אין מפתח ב-{path}")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("אחרים יכולים לקרוא את קובץ המפתח שלך, ולכן ssh לא משתמש בו. דאג שרק אתה תוכל לקרוא אותו"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "השרת לא מקבל אף אחד מהמפתחות שלך. המפתח הציבורי חייב להופיע שם ב-~/.ssh/authorized_keys. אם לשלך יש ביטוי סיסמה, הוסף אותו קודם ל-ssh-agent",
        ),
    ),
    ("There is no server called “{host}”", Said("אין שרת בשם \"{host}\"")),
    (
        "The server takes no SSH there. Is the port right?",
        Said("השרת לא מקבל שם SSH. האם היציאה נכונה?"),
    ),
    ("The server doesn't answer", Said("השרת לא עונה")),
    ("The server has no SFTP", Said("אין SFTP בשרת")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said("אי אפשר למסור ל-ssh הזה את המפתח של שרת. הרץ פעם אחת \"{command}\" במסוף ואשר את המפתח, ואז נסה כאן שוב"),
    ),
    ("ssh can't connect: {words}", Said("ssh לא מצליח להתחבר: {words}")),
    ("The server doesn't show its key", Said("השרת לא מציג את המפתח שלו")),
    (
        "It is a link to another folder. Choose that one itself",
        Said("זה קישור לתיקייה אחרת. בחר את התיקייה עצמה"),
    ),
    ("{done} of {all}: {name}", Said("{done} מתוך {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("השרת לא מקבל קבצים כל כך גדולים"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("השרת מפנה אותך אל {address}. נסה את הכתובת הזו"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("השרת לא מבין את זה. ייתכן שהוא מקבל שם רק https"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("השרת לא עשה זאת. התשובה שלו הייתה {status}"),
    ),
    (
        "The server's answer can't be read",
        Said("לא ניתן לקרוא את התשובה של השרת"),
    ),
];
