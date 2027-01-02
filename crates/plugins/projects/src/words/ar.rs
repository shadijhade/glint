//! Arabic.

use glint_plugin::words::Form::{Few, Many, One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("إزالة من القائمة")),
    ("Folders with projects", Said("مجلدات المشاريع")),
    ("Folder", Said("المجلد")),
    ("Projects", Said("المشاريع")),
    ("Back", Said("رجوع")),
    ("Add a folder…", Said("إضافة مجلد…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "في أي مجلدات توجد مشاريعك؟ يُعثر على كل ما تحتها: كل مستودع Git، وكل مجلد فيه ملف مثل package.json أو Cargo.toml أو App.csproj.",
        ),
    ),
    ("Pick a folder with projects in it", Said("اختيار مجلد فيه مشاريع")),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: ملف واحد حتى الآن"),
            (Two, "{folder}: ملفان حتى الآن"),
            (Few, "{folder}: {n} ملفات حتى الآن"),
            (Many, "{folder}: {n} ملفًا حتى الآن"),
            (Other, "{folder}: {n} ملف حتى الآن"),
        ]),
    ),
    ("All", Said("الكل")),
    ("Not committed", Said("غير مودَعة")),
    ("Not pushed", Said("غير مدفوعة")),
    ("No server", Said("بلا خادم")),
    ("Name", Said("الاسم")),
    ("Show", Said("إظهار")),
    (
        "None of your projects is like this.",
        Said("لا يوجد بين مشاريعك ما هو كذلك."),
    ),
    (
        "There are no projects in these folders.",
        Said("لا توجد مشاريع في هذه المجلدات."),
    ),
    ("Folders…", Said("المجلدات…")),
    ("Look again", Said("البحث من جديد")),
    ("Free up space…", Said("تحرير مساحة…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (One, "في مشروع واحد من أصل {all} عمل ليس على أي خادم بعد."),
            (Two, "في مشروعين من أصل {all} عمل ليس على أي خادم بعد."),
            (Few, "في {n} مشاريع من أصل {all} عمل ليس على أي خادم بعد."),
            (Many, "في {n} مشروعًا من أصل {all} عمل ليس على أي خادم بعد."),
            (Other, "في {n} مشروع من أصل {all} عمل ليس على أي خادم بعد."),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said("Git غير موجود على هذا الكمبيوتر، لذا لا يُعرف شيء عن الإيداعات. احصل عليه من git-scm.com"),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("لا يستطيع Git قراءة بعض هذه المشاريع. يوضح الأمر «git status» في مجلداتها السبب"),
    ),
    ("Project", Said("المشروع")),
    ("Kind", Said("النوع")),
    ("Branch", Said("الفرع")),
    ("Changes", Said("التغييرات")),
    ("Stashes", Said("Stash")),
    ("To push", Said("للدفع")),
    ("To pull", Said("للسحب")),
    ("Last worked on", Said("آخر عمل عليه")),
    ("Can be freed", Said("يمكن تحريره")),
    ("not in Git", Said("ليس في Git")),
    ("Git can't read it", Said("لا يستطيع Git قراءته")),
    ("no branch", Said("بلا فرع")),
    ("no server", Said("بلا خادم")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} الآن في سلة المحذوفات. ستتحرر المساحة عند إفراغها"),
    ),
    ("Free up space", Said("تحرير مساحة")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("ملفات البناء والحزم وذاكرات التخزين المؤقت التي تعيد أدوات المشروع إنشاءها عند الحاجة."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("تُحدَّد في البداية تلك التي لم يلمسها أحد منذ شهر."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("لا يوجد هنا ما يمكن لأدوات المشروع إعادة إنشائه."),
    ),
    ("Move {size} to the Recycle Bin", Said("نقل {size} إلى سلة المحذوفات")),
    ("Folders", Said("المجلدات")),
    ("Made by", Said("أنشأه")),
    ("Last changed", Said("آخر تغيير")),
    ("Size", Said("الحجم")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said("Git غير موجود على هذا الكمبيوتر. وهو وحده يعرف ما يجب الاحتفاظ به من المستودع، لذا استُبعدت المستودعات"),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said("لا يستطيع Git قراءة هذه المشاريع، لذا استُبعدت. يوضح الأمر «git status» فيها السبب: {paths}"),
    ),
];
