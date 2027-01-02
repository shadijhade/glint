//! Arabic.

use glint_plugin::words::Form::{Few, Many, One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("«{name}» مجرد رابط إلى مجلد آخر. اختر ذلك المجلد بدلًا منه"),
    ),
    ("Looking for pictures", Said("جارٍ البحث عن الصور")),
    (
        "{n} pictures so far",
        Counted(&[
            (One, "صورة واحدة حتى الآن"),
            (Two, "صورتان حتى الآن"),
            (Few, "{n} صور حتى الآن"),
            (Many, "{n} صورة حتى الآن"),
            (Other, "{n} صورة حتى الآن"),
        ]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("الصور المتشابهة في «{name}»"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("الصور المتشابهة في المجلدات ({n})"),
    ),
    ("No two pictures look alike", Said("لا توجد صورتان متشابهتان")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("قورنت أول {n} من الصور فقط. اختر مجلدًا فيه صور أقل"),
    ),
    ("Pictures", Said("الصور")),
    ("Less good ones", Said("الأقل جودة")),
    ("Space they take", Said("المساحة التي تشغلها")),
    ("How alike", Said("درجة التشابه")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said("ابتداءً من 95% تكون غالبًا الصورة نفسها بحجم أو جودة مختلفة. ودون ذلك تظهر صور أخرى من التقاط متتابع"),
    ),
    ("Look again", Said("البحث من جديد")),
    ("Best, {width} × {height}", Said("الأفضل، {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("تشابه {like}%، {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. الصور: {n}")),
    ("Keep only this one", Said("الاحتفاظ بهذا فقط")),
    ("Page {page} of {n}", Said("الصفحة {page} من {n}")),
    ("Back", Said("رجوع")),
    ("Next", Said("التالي")),
    ("Name", Said("الاسم")),
    ("Folder", Said("المجلد")),
    ("Pixels", Said("البكسلات")),
    ("Size", Said("الحجم")),
    ("Changed", Said("آخر تغيير")),
    ("Recycle it", Said("نقلها إلى سلة المحذوفات")),
    ("“{one}” and “{other}”", Said("«{one}» و«{other}»")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("«{one}» و«{other}»، إحداهما فوق الأخرى"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("المجلد المراد مقارنته مع «{name}»"),
    ),
    ("Compare “{name}”", Said("مقارنة «{name}»")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("مع أي مجلد؟ يمكن أن يكون على محرك أقراص آخر، كنسخة احتياطية."),
    ),
    ("Pick the other folder…", Said("اختيار المجلد الآخر…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("أحد هذين المجلدين داخل الآخر. اختر مجلدين منفصلين"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("كلاهما المجلد نفسه، بمسارين مختلفين"),
    ),
    (
        "{n} files so far",
        Counted(&[
            (One, "ملف واحد حتى الآن"),
            (Two, "ملفان حتى الآن"),
            (Few, "{n} ملفات حتى الآن"),
            (Many, "{n} ملفًا حتى الآن"),
            (Other, "{n} ملف حتى الآن"),
        ]),
    ),
    ("Only in “{name}”: {n}", Said("في «{name}» فقط: {n}")),
    ("Different: {n}", Said("مختلفة: {n}")),
    ("Elsewhere: {n}", Said("في مكان آخر: {n}")),
    ("Both have the same files", Said("الملفات نفسها في كليهما")),
    ("Files that are the same", Said("الملفات المتطابقة")),
    ("Show", Said("إظهار")),
    (
        "Files with the same name, size and date count as the same.",
        Said("تُعد الملفات متطابقة إذا اتفق اسمها وحجمها وتاريخها."),
    ),
    ("Compare every byte", Said("مقارنة كل بايت")),
    ("Of these elsewhere", Said("منها في مكان آخر")),
    ("Files", Said("الملفات")),
    ("In", Said("في")),
    ("Age", Said("العمر")),
    ("Newer", Said("أحدث")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "نسخ ملف واحد ({size}) إلى «{name}»"),
            (Two, "نسخ ملفين ({size}) إلى «{name}»"),
            (Few, "نسخ {n} ملفات ({size}) إلى «{name}»"),
            (Many, "نسخ {n} ملفًا ({size}) إلى «{name}»"),
            (Other, "نسخ {n} ملف ({size}) إلى «{name}»"),
        ]),
    ),
    ("All files", Said("كل الملفات")),
    ("Videos", Said("مقاطع الفيديو")),
    ("Sound", Said("الصوت")),
    ("Documents", Said("المستندات")),
    ("Other types", Said("أنواع أخرى")),
    ("Look for", Said("البحث عن")),
    ("Types", Said("الأنواع")),
    ("Any size", Said("أي حجم")),
    ("At least", Said("على الأقل")),
    ("Folders to skip", Said("المجلدات المستثناة")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (One, "جميع نسخ «{name}» محددة، فلن يبقى منها شيء"),
            (Two, "في مجموعتين حُددت جميع الملفات، فلن يبقى شيء من «{name}» وغيره"),
            (Few, "في {n} مجموعات حُددت جميع الملفات، فلن يبقى شيء من «{name}» وغيره"),
            (Many, "في {n} مجموعة حُددت جميع الملفات، فلن يبقى شيء من «{name}» وغيره"),
            (Other, "في {n} مجموعة حُددت جميع الملفات، فلن يبقى شيء من «{name}» وغيره"),
        ]),
    ),
    (
        "Recycle the last ones, too",
        Said("نقل النسخ الأخيرة أيضًا إلى سلة المحذوفات"),
    ),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "نقل ملف واحد إلى سلة المحذوفات وتحرير {size}"),
            (Two, "نقل ملفين إلى سلة المحذوفات وتحرير {size}"),
            (Few, "نقل {n} ملفات إلى سلة المحذوفات وتحرير {size}"),
            (Many, "نقل {n} ملفًا إلى سلة المحذوفات وتحرير {size}"),
            (Other, "نقل {n} ملف إلى سلة المحذوفات وتحرير {size}"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "نقل ملف واحد إلى سلة المحذوفات"),
            (Two, "نقل ملفين إلى سلة المحذوفات"),
            (Few, "نقل {n} ملفات إلى سلة المحذوفات"),
            (Many, "نقل {n} ملفًا إلى سلة المحذوفات"),
            (Other, "نقل {n} ملف إلى سلة المحذوفات"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("{size} في سلة المحذوفات، وتتحرر عند إفراغها"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "تغيّر «{name}» بعد مقارنته، لذا سيبقى"),
            (Two, "تغيّر ملفان بعد مقارنتهما، مثل «{name}»، لذا سيبقيان"),
            (Few, "تغيّرت {n} ملفات بعد مقارنتها، مثل «{name}»، لذا ستبقى"),
            (Many, "تغيّر {n} ملفًا بعد المقارنة، مثل «{name}»، لذا ستبقى"),
            (Other, "تغيّر {n} ملف بعد المقارنة، مثل «{name}»، لذا ستبقى"),
        ]),
    ),
    ("The oldest", Said("الأقدم")),
    ("The newest", Said("الأحدث")),
    ("The one with the shortest path", Said("صاحب أقصر مسار")),
    ("The one in a folder", Said("الموجود في مجلد معين")),
    ("Keep", Said("الاحتفاظ بـ")),
    (
        "Where none is in it, the oldest is kept",
        Said("إذا لم يكن فيه أي منها، يُحتفظ بالأقدم"),
    ),
    ("Stop looking", Said("إيقاف البحث")),
    (
        "It was stopped before it had seen everything",
        Said("أُوقف قبل أن يفحص كل شيء"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "«{name}» متاح عبر الإنترنت فقط. احتفظ به على هذا الكمبيوتر لمقارنته",
            ),
            (
                Two,
                "ملفان متاحان عبر الإنترنت فقط، مثل «{name}». احتفظ بهما على هذا الكمبيوتر لمقارنتهما",
            ),
            (
                Few,
                "{n} ملفات متاحة عبر الإنترنت فقط، مثل «{name}». احتفظ بها على هذا الكمبيوتر لمقارنتها",
            ),
            (
                Many,
                "{n} ملفًا متاحًا عبر الإنترنت فقط، مثل «{name}». احتفظ بها على هذا الكمبيوتر لمقارنتها",
            ),
            (
                Other,
                "{n} ملف متاح عبر الإنترنت فقط، مثل «{name}». احتفظ بها على هذا الكمبيوتر لمقارنتها",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "تتعذر قراءة «{name}»"),
            (Two, "تتعذر قراءة عنصرين، مثل «{name}»"),
            (Few, "تتعذر قراءة {n} عناصر، مثل «{name}»"),
            (Many, "تتعذر قراءة {n} عنصرًا، مثل «{name}»"),
            (Other, "تتعذر قراءة {n} عنصر، مثل «{name}»"),
        ]),
    ),
    ("Looking for files", Said("جارٍ البحث عن الملفات")),
    ("Twins in “{name}”", Said("الملفات المكررة في «{name}»")),
    ("Twins in {n} folders", Said("الملفات المكررة في المجلدات ({n})")),
    ("No two files are the same", Said("لا يوجد ملفان متطابقان")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("قورنت أول {n} من الملفات فقط. ابحث عن نوع واحد أو عن ملفات أكبر"),
    ),
    ("Copies", Said("النسخ")),
    (
        "{number}. {n} files of {size}",
        Said("{number}. الملفات: {n}، حجم كل منها {size}"),
    ),
];
