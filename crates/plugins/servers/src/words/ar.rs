//! Arabic.

use glint_plugin::words::Form::{Few, Many, One, Other, Two};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("لم تسمح للمكوّن بالوصول إلى {host}"),
    ),
    (
        "The server doesn't take this user and password",
        Said("لا يقبل الخادم هذا المستخدم وكلمة المرور"),
    ),
    ("This address doesn't speak WebDAV", Said("هذا العنوان لا يدعم WebDAV")),
    (
        "The folder that it goes into isn't there",
        Said("المجلد الذي سيوضع فيه غير موجود"),
    ),
    (
        "It is locked on the server, as somebody has it open",
        Said("إنه مقفل على الخادم لأن أحدًا يفتحه"),
    ),
    (
        "The server wants a user and a password",
        Said("يطلب الخادم مستخدمًا وكلمة مرور"),
    ),
    ("This server can't do that", Said("لا يستطيع هذا الخادم القيام بذلك")),
    (
        "The server didn't rename all that is in it",
        Said("لم يُعد الخادم تسمية كل ما بداخله"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("لم يُزل الخادم كل ما بداخله"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("يطلب الخادم طريقة لتسجيل الدخول لا يملكها هذا المكوّن"),
    ),
    ("Servers", Said("الخوادم")),
    ("Download…", Said("تنزيل…")),
    ("Rename…", Said("إعادة التسمية…")),
    ("Copy a link…", Said("نسخ رابط…")),
    ("Delete…", Said("حذف…")),
    ("New folder…", Said("مجلد جديد…")),
    ("All servers", Said("كل الخوادم")),
    ("Delete from “{name}”?", Said("هل تريد الحذف من «{name}»؟")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("لا توجد سلة محذوفات في معظم الخوادم. ما يُحذف هناك يضيع نهائيًا"),
    ),
    ("Files", Said("الملفات")),
    ("Folders", Said("المجلدات")),
    ("Size", Said("الحجم")),
    ("Name", Said("الاسم")),
    ("Delete for good", Said("حذف نهائي")),
    ("Cancel", Said("إلغاء")),
    ("“{name}”: {reason}", Said("«{name}»: {reason}")),
    ("Download to", Said("التنزيل إلى")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "ملف واحد في «{folder}»"),
            (Two, "ملفان في «{folder}»"),
            (Few, "{n} ملفات في «{folder}»"),
            (Many, "{n} ملفًا في «{folder}»"),
            (Other, "{n} ملف في «{folder}»"),
        ]),
    ),
    ("Open the folder", Said("فتح المجلد")),
    (
        "Fill in the server's name or address",
        Said("أدخل اسم الخادم أو عنوانه"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("«{address}» ليس اسم خادم"),
    ),
    ("Fill in the address of the server", Said("أدخل عنوان الخادم")),
    (
        "“{address}” isn't the address of a server",
        Said("«{address}» ليس عنوان خادم"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("أدخل المستخدم وكلمة المرور في الأسفل، لا في العنوان"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "ملف أو مجلد واحد حتى الآن"),
            (Two, "ملفان أو مجلدان حتى الآن"),
            (Few, "{n} ملفات ومجلدات حتى الآن"),
            (Many, "{n} ملفًا ومجلدًا حتى الآن"),
            (Other, "{n} ملف ومجلد حتى الآن"),
        ]),
    ),
    ("There is nothing in it.", Said("لا يوجد شيء بداخله.")),
    ("Find", Said("بحث")),
    ("A part of the name", Said("جزء من الاسم")),
    ("Changed", Said("معدّلة")),
    ("Open", Said("فتح")),
    ("Shown: {n} of {all}", Said("المعروض: {n} من {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("أدخل كلمة المرور من جديد. كانت السابقة لخادم آخر"),
    ),
    ("Change “{name}”", Said("تغيير «{name}»")),
    ("Add a server", Said("إضافة خادم")),
    ("Kind", Said("النوع")),
    ("Name in the list", Said("الاسم في القائمة")),
    ("Empty: the one that it has itself", Said("فارغ: اسمه الأصلي")),
    ("Save", Said("حفظ")),
    ("Add", Said("إضافة")),
    ("Keep it anyway", Said("الاحتفاظ به على أي حال")),
    (
        "Stays as it is while this is empty",
        Said("يبقى كما هو ما دام هذا فارغًا"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("لخوادم Linux واستضافة الويب وأجهزة NAS. يسجّل ssh المدمج في Windows الدخول بمفتاحك."),
    ),
    ("Server", Said("الخادم")),
    ("User", Said("المستخدم")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("فارغ: حسب إعدادات SSH لديك، أو اسمك على هذا الكمبيوتر"),
    ),
    ("Port", Said("المنفذ")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("فارغ: 22، أو حسب إعدادات SSH لديك"),
    ),
    ("Key file", Said("ملف المفتاح")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("فارغ: المفاتيح في مجلدك .ssh، ومفاتيح ssh-agent"),
    ),
    ("Folder to begin in", Said("مجلد البداية")),
    ("Empty: your home folder", Said("فارغ: مجلدك الرئيسي")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "يلزم مفتاح لا كلمة مرور. إذا لم يكن لديك مفتاح بعد، فشغّل `ssh-keygen` في نافذة الأوامر. ثم أضف السطر الموجود في `.ssh\\id_ed25519.pub` إلى `~/.ssh/authorized_keys` على الخادم. ويجب أن يكون المفتاح المحمي بعبارة مرور في ssh-agent: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("لخدمات Nextcloud وownCloud وأجهزة NAS وخوادم الويب الأخرى."),
    ),
    ("Address", Said("العنوان")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("يعرضه Nextcloud في «الملفات»، ضمن الإعدادات في أسفل اليسار"),
    ),
    ("Password", Said("كلمة المرور")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("عند استخدام المصادقة الثنائية، أنشئ كلمة مرور للتطبيق في إعدادات حسابك هناك"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("لخدمات Amazon S3 وCloudflare R2 وBackblaze B2 وMinIO وكل ما يعمل مثلها."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("كثيرًا ما يسمى endpoint. في عنوان Amazon منطقتك، وفي عنوان Cloudflare حسابك"),
    ),
    ("Key ID", Said("معرّف المفتاح")),
    (
        "Empty: only what everybody may see",
        Said("فارغ: ما يمكن للجميع رؤيته فقط"),
    ),
    ("Secret key", Said("المفتاح السري")),
    ("Bucket", Said("الحاوية")),
    (
        "Empty: all that the key can list",
        Said("فارغ: كل ما يمكن للمفتاح عرضه"),
    ),
    (
        "The address is that of this bucket alone",
        Said("العنوان خاص بهذه الحاوية وحدها"),
    ),
    ("Region", Said("المنطقة")),
    (
        "Empty: the one in the address, or what the service says",
        Said("فارغ: المنطقة الموجودة في العنوان، أو ما تذكره الخدمة"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("مع http يمكن للآخرين على الشبكة نفسها قراءة ما يُرسل. استخدم https حيث يتيحه الخادم"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("نُسخ الرابط. على من يفتحه تسجيل الدخول"),
    ),
    ("1 hour", Said("ساعة واحدة")),
    ("1 day", Said("يوم واحد")),
    ("7 days", Said("7 أيام")),
    ("A link to “{name}”", Said("رابط إلى «{name}»")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("يمكن لمن يملكه تنزيل الملف بلا مفتاح حتى انتهاء المدة."),
    ),
    ("It holds for", Said("مدة صلاحيته")),
    ("Copy", Said("نسخ")),
    ("The link is copied", Said("نُسخ الرابط")),
    ("Your servers", Said("خوادمك")),
    ("In your SSH settings", Said("في إعدادات SSH لديك")),
    ("Change…", Said("تغيير…")),
    ("Remove…", Said("إزالة…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("لا يوجد خادم بعد. أضف خادمًا يعمل بـ SFTP أو WebDAV أو S3 لترى ملفاته هنا."),
    ),
    ("Add a server…", Said("إضافة خادم…")),
    ("Remove “{name}”?", Said("هل تريد إزالة «{name}»؟")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("سيُزال من هذه القائمة مع كلمة مروره أو مفتاحه. ولا يتغير شيء على الخادم نفسه."),
    ),
    ("Remove", Said("إزالة")),
    ("Back", Said("رجوع")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("لا يمكن عرض ملف كهذا هنا. نزّله لفتحه"),
    ),
    ("This is its beginning.", Said("هذه بدايته.")),
    ("New folder in “{folder}”", Said("مجلد جديد في «{folder}»")),
    ("Make it", Said("إنشاء")),
    ("Rename “{name}”", Said("إعادة تسمية «{name}»")),
    ("Rename", Said("إعادة التسمية")),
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
    ("Fill in a name", Said("أدخل اسمًا")),
    ("A name can't have a “/” in it", Said("لا يمكن أن يحتوي الاسم على «/»")),
    ("A name can't be only dots", Said("لا يمكن أن يتكون الاسم من نقاط فقط")),
    ("Send to a server", Said("الإرسال إلى خادم")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "أُرسل ملف واحد إلى «{server}»"),
            (Two, "أُرسل ملفان إلى «{server}»"),
            (Few, "أُرسلت {n} ملفات إلى «{server}»"),
            (Many, "أُرسل {n} ملفًا إلى «{server}»"),
            (Other, "أُرسل {n} ملف إلى «{server}»"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "كان ملف واحد موجودًا بالفعل"),
            (Two, "كان ملفان موجودين بالفعل"),
            (Few, "كانت {n} ملفات موجودة بالفعل"),
            (Many, "كان {n} ملفًا موجودًا بالفعل"),
            (Other, "كان {n} ملف موجودًا بالفعل"),
        ]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("سيوضع «{name}» في المجلد المفتوح هنا."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "سيوضع عنصر واحد في المجلد المفتوح هنا."),
            (Two, "سيوضع عنصران في المجلد المفتوح هنا."),
            (Few, "ستوضع {n} عناصر في المجلد المفتوح هنا."),
            (Many, "سيوضع {n} عنصرًا في المجلد المفتوح هنا."),
            (Other, "سيوضع {n} عنصر في المجلد المفتوح هنا."),
        ]),
    ),
    ("Keep both", Said("الاحتفاظ بكليهما")),
    ("Replace", Said("استبدال")),
    ("Skip", Said("تخطٍّ")),
    ("Send to “{name}”", Said("الإرسال إلى «{name}»")),
    ("When a name is taken", Said("عندما يكون الاسم مستخدمًا")),
    ("Send here", Said("الإرسال إلى هنا")),
    ("Not all is there yet", Said("لم يصل كل شيء بعد")),
    (
        "Files that are done: {n} of {all}.",
        Said("الملفات المنجزة: {n} من {all}."),
    ),
    ("What is wrong", Said("المشكلة")),
    ("Try the rest again", Said("إعادة محاولة الباقي")),
    ("Is it still the right server?", Said("أما زال هذا هو الخادم الصحيح؟")),
    ("Is it the right server?", Said("أهذا هو الخادم الصحيح؟")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "يعرض «{name}» مفتاحًا غير السابق. إما أنه أُعدّ من جديد، أو أن أحدًا آخر يجيب مكانه. اسأل من يديره قبل أن تتابع",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("يرى هذا الكمبيوتر «{name}» لأول مرة. المفتاح الذي يثبت به هويته:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "قارنه بما يخبرك به من يدير الخادم. على الخادم نفسه يعرض هذا الأمر مفاتيحه: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("قبول المفتاح الجديد")),
    ("It is the right one", Said("إنه الصحيح")),
    (
        "There is no such file or folder on the server",
        Said("لا يوجد ملف أو مجلد كهذا على الخادم"),
    ),
    ("The server doesn't allow you to do that", Said("لا يسمح لك الخادم بذلك")),
    (
        "There is something with this name already",
        Said("يوجد شيء بهذا الاسم بالفعل"),
    ),
    ("There is no room left on the server", Said("لم تبقَ مساحة على الخادم")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("لا يسمح Glint لمكوّن بكتابة ملفات من هذا النوع، لأنها قد تكون برامج"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("لا يمكن لأحد طلبه، لأن جزءًا من مساره نقاط فقط"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("لا يمكن إرسال ملفات أكبر من {size} إلى S3"),
    ),
    ("This key isn't allowed to do that", Said("لا يُسمح لهذا المفتاح بذلك")),
    ("There is no bucket with this name", Said("لا توجد حاوية بهذا الاسم")),
    (
        "The service doesn't know this key ID",
        Said("لا تعرف الخدمة معرّف المفتاح هذا"),
    ),
    ("The secret key is wrong", Said("المفتاح السري غير صحيح")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("ساعة هذا الكمبيوتر غير صحيحة. اضبطها، فالخدمة تقارنها بساعتها"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("إنه في أرشيف. اطلب من الخدمة استعادته أولًا"),
    ),
    ("The service didn't do it: {words}", Said("لم تنفّذ الخدمة ذلك: {words}")),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("هذه الحاوية في المنطقة {region}. استخدم عنوان تلك المنطقة"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("لا يستطيع هذا المفتاح عرض الحاويات. أدخل اسم حاويتك"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("هذا عنوان حاوية واحدة. أدخل اسمها أيضًا"),
    ),
    ("This address doesn't speak S3", Said("هذا العنوان لا يدعم S3")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("لا يغيّر S3 اسم ملف يزيد على 5 غيغابايت"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("تعذر وضع الملف الجديد هناك. اسم القديم الآن «{name}»"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("الملف الجديد موجود. تعذرت إزالة القديم، واسمه الآن «{name}»"),
    ),
    ("The server's answer is broken", Said("إجابة الخادم تالفة")),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said("يكتب الخادم «{text}» حيث ينبغي أن يستخدم SFTP. غالبًا ما يفعل ذلك أمر في ملفه .bashrc"),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("لم ينفّذ الخادم ذلك، ولا يذكر السبب"),
    ),
    ("The server didn't do it: {words}", Said("لم ينفّذ الخادم ذلك: {words}")),
    ("The server doesn't speak SFTP", Said("الخادم لا يدعم SFTP")),
    ("The server has hung up", Said("قطع الخادم الاتصال")),
    (
        "The server shows another key than before",
        Said("يعرض الخادم مفتاحًا غير السابق"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("لا يعرف هذا الكمبيوتر الخادم بعد"),
    ),
    ("There is no key at {path}", Said("لا يوجد مفتاح في {path}")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said("يمكن للآخرين قراءة ملف مفتاحك، لذا لا يستخدمه ssh. اجعل قراءته لك وحدك"),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "لا يقبل الخادم أيًا من مفاتيحك. يجب أن يكون المفتاح العام هناك في ~/.ssh/authorized_keys. وإذا كان لمفتاحك عبارة مرور، فأضفه إلى ssh-agent أولًا",
        ),
    ),
    ("There is no server called “{host}”", Said("لا يوجد خادم باسم «{host}»")),
    (
        "The server takes no SSH there. Is the port right?",
        Said("لا يقبل الخادم SSH هناك. هل المنفذ صحيح؟"),
    ),
    ("The server doesn't answer", Said("لا يجيب الخادم")),
    ("The server has no SFTP", Said("لا يوجد SFTP على الخادم")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "لا يمكن إخبار نسخة ssh هذه بمفتاح خادم. شغّل «{command}» مرة في نافذة الأوامر ووافق على المفتاح، ثم حاول هنا مرة أخرى",
        ),
    ),
    ("ssh can't connect: {words}", Said("تعذر على ssh الاتصال: {words}")),
    ("The server doesn't show its key", Said("لا يعرض الخادم مفتاحه")),
    (
        "It is a link to another folder. Choose that one itself",
        Said("إنه رابط إلى مجلد آخر. اختر ذلك المجلد نفسه"),
    ),
    ("{done} of {all}: {name}", Said("{done} من {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("لا يقبل الخادم ملفات بهذا الحجم"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("يحيلك الخادم إلى {address}. جرّب ذلك العنوان"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("لا يفهم الخادم ذلك. ربما لا يقبل هناك إلا https"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("لم ينفّذ الخادم ذلك. كانت إجابته {status}"),
    ),
    ("The server's answer can't be read", Said("تعذرت قراءة إجابة الخادم")),
];
