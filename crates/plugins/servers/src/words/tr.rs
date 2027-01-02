//! Turkish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "You didn't let the plugin reach {host}",
        Said("Eklentinin {host} adresine erişmesine izin vermediniz"),
    ),
    (
        "The server doesn't take this user and password",
        Said("Sunucu bu kullanıcıyı ve parolayı kabul etmiyor"),
    ),
    (
        "This address doesn't speak WebDAV",
        Said("Bu adres WebDAV desteklemiyor"),
    ),
    ("The folder that it goes into isn't there", Said("Hedef klasör yok")),
    (
        "It is locked on the server, as somebody has it open",
        Said("Birisi açık tuttuğu için sunucuda kilitli"),
    ),
    (
        "The server wants a user and a password",
        Said("Sunucu kullanıcı ve parola istiyor"),
    ),
    ("This server can't do that", Said("Bu sunucu bunu yapamaz")),
    (
        "The server didn't rename all that is in it",
        Said("Sunucu içindekilerin hepsini yeniden adlandırmadı"),
    ),
    (
        "The server didn't remove all that is in it",
        Said("Sunucu içindekilerin hepsini silmedi"),
    ),
    (
        "The server wants a way to sign in that this plugin doesn't have",
        Said("Sunucu, bu eklentide olmayan bir oturum açma yöntemi istiyor"),
    ),
    ("Servers", Said("Sunucular")),
    ("Download…", Said("İndir…")),
    ("Rename…", Said("Yeniden adlandır…")),
    ("Copy a link…", Said("Bağlantı kopyala…")),
    ("Delete…", Said("Sil…")),
    ("New folder…", Said("Yeni klasör…")),
    ("All servers", Said("Tüm sunucular")),
    ("Delete from “{name}”?", Said("“{name}” sunucusundan silinsin mi?")),
    (
        "Most servers have no Recycle Bin. What is deleted there is gone",
        Said("Çoğu sunucuda Geri Dönüşüm Kutusu yoktur. Orada silinen geri gelmez"),
    ),
    ("Files", Said("Dosyalar")),
    ("Folders", Said("Klasörler")),
    ("Size", Said("Boyut")),
    ("Name", Said("Ad")),
    ("Delete for good", Said("Kalıcı olarak sil")),
    ("Cancel", Said("İptal")),
    ("“{name}”: {reason}", Said("“{name}”: {reason}")),
    ("Download to", Said("Şuraya indir")),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} dosya “{folder}” içinde"),
            (Other, "{n} dosya “{folder}” içinde"),
        ]),
    ),
    ("Open the folder", Said("Klasörü aç")),
    (
        "Fill in the server's name or address",
        Said("Sunucunun adını veya adresini girin"),
    ),
    (
        "“{address}” isn't the name of a server",
        Said("“{address}” bir sunucu adı değil"),
    ),
    ("Fill in the address of the server", Said("Sunucunun adresini girin")),
    (
        "“{address}” isn't the address of a server",
        Said("“{address}” bir sunucu adresi değil"),
    ),
    (
        "Fill in the user and the password below, not in the address",
        Said("Kullanıcıyı ve parolayı adrese değil, aşağıya girin"),
    ),
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "Şu ana kadar {n} dosya veya klasör"),
            (Other, "Şu ana kadar {n} dosya ve klasör"),
        ]),
    ),
    ("There is nothing in it.", Said("İçinde bir şey yok.")),
    ("Find", Said("Bul")),
    ("A part of the name", Said("Adın bir bölümü")),
    ("Changed", Said("Değiştirildi")),
    ("Open", Said("Aç")),
    ("Shown: {n} of {all}", Said("Gösterilen: {n} / {all}")),
    (
        "Fill in the password again. The one from before was for another server",
        Said("Parolayı yeniden girin. Önceki başka bir sunucu içindi"),
    ),
    ("Change “{name}”", Said("“{name}” sunucusunu değiştir")),
    ("Add a server", Said("Sunucu ekle")),
    ("Kind", Said("Tür")),
    ("Name in the list", Said("Listedeki adı")),
    ("Empty: the one that it has itself", Said("Boş: kendi adı")),
    ("Save", Said("Kaydet")),
    ("Add", Said("Ekle")),
    ("Keep it anyway", Said("Yine de sakla")),
    (
        "Stays as it is while this is empty",
        Said("Burası boş kaldıkça olduğu gibi kalır"),
    ),
    (
        "For Linux servers, web space and a NAS. Windows' own ssh signs in with your key.",
        Said("Linux sunucuları, web alanı ve NAS için. Windows'un kendi ssh programı anahtarınızla oturum açar."),
    ),
    ("Server", Said("Sunucu")),
    ("User", Said("Kullanıcı")),
    (
        "Empty: as your SSH settings say, or as you are called here",
        Said("Boş: SSH ayarlarınızdaki veya buradaki adınız"),
    ),
    ("Port", Said("Bağlantı noktası")),
    (
        "Empty: 22, or as your SSH settings say",
        Said("Boş: 22 veya SSH ayarlarınızdaki"),
    ),
    ("Key file", Said("Anahtar dosyası")),
    (
        "Empty: the keys in your folder .ssh, and those of ssh-agent",
        Said("Boş: .ssh klasörünüzdeki ve ssh-agent içindeki anahtarlar"),
    ),
    ("Folder to begin in", Said("Başlangıç klasörü")),
    ("Empty: your home folder", Said("Boş: ana klasörünüz")),
    (
        "It takes a key, not a password. If you have none yet, run `ssh-keygen` in a terminal. Then add the line in `.ssh\\id_ed25519.pub` to `~/.ssh/authorized_keys` on the server. A key with a passphrase has to be in ssh-agent: `ssh-add`.",
        Said(
            "Parola değil, anahtar gerekir. Henüz yoksa bir terminalde `ssh-keygen` komutunu çalıştırın. Ardından `.ssh\\id_ed25519.pub` içindeki satırı sunucudaki `~/.ssh/authorized_keys` dosyasına ekleyin. Parola cümlesi olan bir anahtar ssh-agent içinde olmalıdır: `ssh-add`.",
        ),
    ),
    (
        "For Nextcloud, ownCloud, a NAS and other web servers.",
        Said("Nextcloud, ownCloud, NAS ve diğer web sunucuları için."),
    ),
    ("Address", Said("Adres")),
    (
        "Nextcloud shows it in “Files”, under its settings at the bottom left",
        Said("Nextcloud bunu “Dosyalar”da, sol alttaki ayarların altında gösterir"),
    ),
    ("Password", Said("Parola")),
    (
        "With a second factor, make an app password in the settings of your account there",
        Said("İkinci faktör kullanıyorsanız oradaki hesap ayarlarınızda bir uygulama parolası oluşturun"),
    ),
    (
        "For Amazon S3, Cloudflare R2, Backblaze B2, MinIO and all that speak like them.",
        Said("Amazon S3, Cloudflare R2, Backblaze B2, MinIO ve onlar gibi çalışanlar için."),
    ),
    (
        "Often called the endpoint. Amazon's has your region in it, and Cloudflare's your account",
        Said("Çoğu zaman endpoint denir. Amazon'unkinde bölgeniz, Cloudflare'inkinde hesabınız vardır"),
    ),
    ("Key ID", Said("Anahtar kimliği")),
    (
        "Empty: only what everybody may see",
        Said("Boş: yalnızca herkesin görebildikleri"),
    ),
    ("Secret key", Said("Gizli anahtar")),
    ("Bucket", Said("Bucket")),
    (
        "Empty: all that the key can list",
        Said("Boş: anahtarın listeleyebildiklerinin tümü"),
    ),
    (
        "The address is that of this bucket alone",
        Said("Adres yalnızca bu bucket'a ait"),
    ),
    ("Region", Said("Bölge")),
    (
        "Empty: the one in the address, or what the service says",
        Said("Boş: adresteki veya hizmetin söylediği"),
    ),
    (
        "With http, others in the same network can read what is sent. Use https where the server has it",
        Said("http ile aynı ağdaki başkaları gönderilenleri okuyabilir. Sunucuda varsa https kullanın"),
    ),
    (
        "The link is copied. Whoever opens it has to sign in",
        Said("Bağlantı kopyalandı. Açan kişinin oturum açması gerekir"),
    ),
    ("1 hour", Said("1 saat")),
    ("1 day", Said("1 gün")),
    ("7 days", Said("7 gün")),
    ("A link to “{name}”", Said("“{name}” bağlantısı")),
    (
        "Whoever has it can download the file without a key, until the time is over.",
        Said("Bağlantıya sahip olan herkes, süre dolana kadar dosyayı anahtarsız indirebilir."),
    ),
    ("It holds for", Said("Geçerlilik süresi")),
    ("Copy", Said("Kopyala")),
    ("The link is copied", Said("Bağlantı kopyalandı")),
    ("Your servers", Said("Sunucularınız")),
    ("In your SSH settings", Said("SSH ayarlarınızda")),
    ("Change…", Said("Değiştir…")),
    ("Remove…", Said("Kaldır…")),
    (
        "There is no server yet. Add one with SFTP, WebDAV or S3 to see its files here.",
        Said("Henüz sunucu yok. Dosyalarını burada görmek için SFTP, WebDAV veya S3 kullanan bir sunucu ekleyin."),
    ),
    ("Add a server…", Said("Sunucu ekle…")),
    ("Remove “{name}”?", Said("“{name}” kaldırılsın mı?")),
    (
        "It goes from this list, with its password or key. On the server itself nothing changes.",
        Said("Parolası veya anahtarıyla birlikte bu listeden kalkar. Sunucunun kendisinde bir şey değişmez."),
    ),
    ("Remove", Said("Kaldır")),
    ("Back", Said("Geri")),
    (
        "There is nothing to see of such a file here. Download it to open it",
        Said("Böyle bir dosyanın burada görülecek bir şeyi yok. Açmak için indirin"),
    ),
    ("This is its beginning.", Said("Bu, dosyanın başı.")),
    ("New folder in “{folder}”", Said("“{folder}” içinde yeni klasör")),
    ("Make it", Said("Oluştur")),
    ("Rename “{name}”", Said("“{name}” öğesini yeniden adlandır")),
    ("Rename", Said("Yeniden adlandır")),
    (
        "{n} files so far",
        Counted(&[(One, "Şu ana kadar {n} dosya"), (Other, "Şu ana kadar {n} dosya")]),
    ),
    ("Fill in a name", Said("Bir ad girin")),
    ("A name can't have a “/” in it", Said("Adda “/” olamaz")),
    ("A name can't be only dots", Said("Ad yalnızca noktalardan oluşamaz")),
    ("Send to a server", Said("Sunucuya gönder")),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "“{server}” sunucusuna {n} dosya gönderildi"),
            (Other, "“{server}” sunucusuna {n} dosya gönderildi"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[(One, "{n} dosya zaten oradaydı"), (Other, "{n} dosya zaten oradaydı")]),
    ),
    (
        "“{name}” goes into the folder that is open here.",
        Said("“{name}” burada açık olan klasöre gider."),
    ),
    (
        "{n} items go into the folder that is open here.",
        Counted(&[
            (One, "{n} öğe burada açık olan klasöre gider."),
            (Other, "{n} öğe burada açık olan klasöre gider."),
        ]),
    ),
    ("Keep both", Said("İkisini de tut")),
    ("Replace", Said("Değiştir")),
    ("Skip", Said("Atla")),
    ("Send to “{name}”", Said("“{name}” sunucusuna gönder")),
    ("When a name is taken", Said("Ad zaten varsa")),
    ("Send here", Said("Buraya gönder")),
    ("Not all is there yet", Said("Henüz her şey orada değil")),
    (
        "Files that are done: {n} of {all}.",
        Said("Biten dosyalar: {n} / {all}."),
    ),
    ("What is wrong", Said("Sorun ne")),
    ("Try the rest again", Said("Kalanları tekrar dene")),
    ("Is it still the right server?", Said("Bu hâlâ doğru sunucu mu?")),
    ("Is it the right server?", Said("Bu doğru sunucu mu?")),
    (
        "“{name}” shows another key than before. Either it was set up anew, or somebody else answers in its place. Ask whoever runs it before you go on",
        Said(
            "“{name}” öncekinden farklı bir anahtar gösteriyor. Ya yeniden kuruldu ya da onun yerine başkası yanıt veriyor. Devam etmeden önce yöneten kişiye sorun",
        ),
    ),
    (
        "This PC sees “{name}” for the first time. The key by which it proves who it is:",
        Said("Bu bilgisayar “{name}” sunucusunu ilk kez görüyor. Kim olduğunu kanıtladığı anahtar:"),
    ),
    (
        "Compare it with what whoever runs the server tells you. On the server itself, this shows its keys: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        Said(
            "Bunu, sunucuyu yöneten kişinin size söylediğiyle karşılaştırın. Sunucunun kendisinde anahtarlarını şu komut gösterir: `for key in /etc/ssh/ssh_host_*.pub; do ssh-keygen -lf $key; done`",
        ),
    ),
    ("Take the new key", Said("Yeni anahtarı kabul et")),
    ("It is the right one", Said("Doğru sunucu")),
    (
        "There is no such file or folder on the server",
        Said("Sunucuda böyle bir dosya veya klasör yok"),
    ),
    (
        "The server doesn't allow you to do that",
        Said("Sunucu bunu yapmanıza izin vermiyor"),
    ),
    (
        "There is something with this name already",
        Said("Bu adda bir şey zaten var"),
    ),
    ("There is no room left on the server", Said("Sunucuda yer kalmadı")),
    (
        "Glint doesn't let a plugin write files of this type, as they can be programs",
        Said("Glint, program olabilecekleri için bir eklentinin bu türde dosya yazmasına izin vermez"),
    ),
    (
        "Nobody can ask for it, as a part of its path is nothing but dots",
        Said("Yolunun bir bölümü yalnızca noktalardan oluştuğu için kimse onu isteyemez"),
    ),
    (
        "Files of more than {size} can't be sent to S3",
        Said("{size} üzerindeki dosyalar S3'e gönderilemez"),
    ),
    ("This key isn't allowed to do that", Said("Bu anahtarın buna izni yok")),
    ("There is no bucket with this name", Said("Bu adda bir bucket yok")),
    (
        "The service doesn't know this key ID",
        Said("Hizmet bu anahtar kimliğini tanımıyor"),
    ),
    ("The secret key is wrong", Said("Gizli anahtar yanlış")),
    (
        "The clock of this PC is wrong. Set it right, as the service compares it with its own",
        Said("Bu bilgisayarın saati yanlış. Düzeltin, çünkü hizmet onu kendi saatiyle karşılaştırır"),
    ),
    (
        "It is in an archive. Have the service bring it back first",
        Said("Bir arşivde. Önce hizmetin onu geri getirmesini sağlayın"),
    ),
    (
        "The service didn't do it: {words}",
        Said("Hizmet bunu yapmadı: {words}"),
    ),
    (
        "This bucket is in the region {region}. Use the address of that one",
        Said("Bu bucket {region} bölgesinde. O bölgenin adresini kullanın"),
    ),
    (
        "This key can't list the buckets. Fill in the name of yours",
        Said("Bu anahtar bucket'ları listeleyemiyor. Kendinizinkinin adını girin"),
    ),
    (
        "This is the address of one bucket. Fill in its name, too",
        Said("Bu, tek bir bucket'ın adresi. Adını da girin"),
    ),
    ("This address doesn't speak S3", Said("Bu adres S3 desteklemiyor")),
    (
        "S3 gives no other name to a file of more than 5 GB",
        Said("S3, 5 GB'tan büyük bir dosyanın adını değiştirmez"),
    ),
    (
        "The new file can't be put there. The old one is called “{name}” now",
        Said("Yeni dosya oraya konulamıyor. Eskisinin adı artık “{name}”"),
    ),
    (
        "The new file is there. The old one can't be removed, and is called “{name}” now",
        Said("Yeni dosya orada. Eskisi kaldırılamıyor ve adı artık “{name}”"),
    ),
    ("The server's answer is broken", Said("Sunucunun yanıtı bozuk")),
    (
        "The server writes “{text}” where it should speak SFTP. Often a command in its .bashrc does that",
        Said(
            "Sunucu, SFTP kullanması gereken yerde “{text}” yazıyor. Bunu çoğu zaman .bashrc dosyasındaki bir komut yapar",
        ),
    ),
    (
        "The server didn't do it, and doesn't say why",
        Said("Sunucu bunu yapmadı ve nedenini söylemiyor"),
    ),
    ("The server didn't do it: {words}", Said("Sunucu bunu yapmadı: {words}")),
    ("The server doesn't speak SFTP", Said("Sunucu SFTP desteklemiyor")),
    ("The server has hung up", Said("Sunucu bağlantıyı kapattı")),
    (
        "The server shows another key than before",
        Said("Sunucu öncekinden farklı bir anahtar gösteriyor"),
    ),
    (
        "This PC doesn't know the server yet",
        Said("Bu bilgisayar sunucuyu henüz tanımıyor"),
    ),
    ("There is no key at {path}", Said("{path} konumunda anahtar yok")),
    (
        "Others can read your key file, so ssh doesn't use it. Let nobody read it but yourself",
        Said(
            "Anahtar dosyanızı başkaları da okuyabildiği için ssh onu kullanmıyor. Başkalarının okuma iznini kaldırın",
        ),
    ),
    (
        "The server takes none of your keys. The public one has to stand in ~/.ssh/authorized_keys there. If yours has a passphrase, add it to ssh-agent first",
        Said(
            "Sunucu anahtarlarınızın hiçbirini kabul etmiyor. Ortak anahtar orada ~/.ssh/authorized_keys içinde olmalı. Sizinkinin parola cümlesi varsa önce ssh-agent'a ekleyin",
        ),
    ),
    (
        "There is no server called “{host}”",
        Said("“{host}” adlı bir sunucu yok"),
    ),
    (
        "The server takes no SSH there. Is the port right?",
        Said("Sunucu orada SSH kabul etmiyor. Bağlantı noktası doğru mu?"),
    ),
    ("The server doesn't answer", Said("Sunucu yanıt vermiyor")),
    ("The server has no SFTP", Said("Sunucuda SFTP yok")),
    (
        "This ssh can't be told the key of a server. Run “{command}” in a terminal once and say yes to the key, then try again here",
        Said(
            "Bu ssh'a bir sunucunun anahtarı bildirilemiyor. Bir terminalde “{command}” komutunu bir kez çalıştırıp anahtarı onaylayın, sonra burada yeniden deneyin",
        ),
    ),
    ("ssh can't connect: {words}", Said("ssh bağlanamıyor: {words}")),
    ("The server doesn't show its key", Said("Sunucu anahtarını göstermiyor")),
    (
        "It is a link to another folder. Choose that one itself",
        Said("Bu, başka bir klasöre bağlantı. O klasörün kendisini seçin"),
    ),
    ("{done} of {all}: {name}", Said("{done} / {all}: {name}")),
    (
        "The server takes no files as large as this",
        Said("Sunucu bu kadar büyük dosya kabul etmiyor"),
    ),
    (
        "The server sends you on to {address}. Try that address",
        Said("Sunucu sizi {address} adresine yönlendiriyor. O adresi deneyin"),
    ),
    (
        "The server doesn't understand that. Maybe it takes only https there",
        Said("Sunucu bunu anlamıyor. Belki orada yalnızca https kabul ediyordur"),
    ),
    (
        "The server didn't do it. Its answer was {status}",
        Said("Sunucu bunu yapmadı. Yanıtı: {status}"),
    ),
    ("The server's answer can't be read", Said("Sunucunun yanıtı okunamıyor")),
];
