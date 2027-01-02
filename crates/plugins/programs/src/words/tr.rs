//! Turkish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Elsewhere", Said("Başka yerden")),
    ("installed", Said("yüklü")),
    ("Install", Said("Yükle")),
    (
        "Install {n} programs",
        Counted(&[(One, "{n} programı yükle"), (Other, "{n} programı yükle")]),
    ),
    ("Where to save the list", Said("Listenin kaydedileceği yer")),
    ("Writing the list", Said("Liste yazılıyor")),
    ("“{file}” is in “{folder}”", Said("“{file}”, “{folder}” içinde")),
    ("The folder with the list", Said("Listenin bulunduğu klasör")),
    (
        "There is no list of programs in “{folder}”",
        Said("“{folder}” içinde program listesi yok"),
    ),
    (
        "Save the list of your programs, take it to another PC, and install them there from this page.",
        Said("Programlarınızın listesini kaydedin, başka bir bilgisayara götürün ve orada bu sayfadan yükleyin."),
    ),
    ("Save the list…", Said("Listeyi kaydet…")),
    ("Open a list…", Said("Liste aç…")),
    (
        "Some of them are from Scoop, which isn't on this PC. Get it at scoop.sh first",
        Said("Bazıları Scoop'tan, ancak Scoop bu bilgisayarda yok. Önce scoop.sh adresinden edinin"),
    ),
    ("Program", Said("Program")),
    ("From", Said("Kaynak")),
    ("Asking what is installed", Said("Nelerin yüklü olduğu soruluyor")),
    ("Find", Said("Bul")),
    ("A part of the name", Said("Adın bir bölümü")),
    ("Version", Said("Sürüm")),
    ("{n} of {all} programs", Said("{all} programdan {n} tanesi")),
    ("Show more", Said("Daha fazla göster")),
    ("Remove…", Said("Kaldır…")),
    ("Programs of winget.json", Said("winget programları.json")),
    ("Programs of Scoop.json", Said("Scoop programları.json")),
    (
        "Asking {manager} about “{name}”",
        Said("{manager} uygulamasına “{name}” soruluyor"),
    ),
    ("On this PC", Said("Bu bilgisayarda")),
    ("Folder", Said("Klasör")),
    ("What is new", Said("Yenilikler")),
    ("Back", Said("Geri")),
    ("Update", Said("Güncelle")),
    ("Don't skip it any more", Said("Artık atlama")),
    ("Skip this one", Said("Bu sürümü atla")),
    ("Remove “{name}”", Said("“{name}” programını kaldır")),
    (
        "Scoop deletes the program's folder. Its settings stay, for the next time you install it.",
        Said("Scoop, programın klasörünü siler. Ayarları, bir dahaki yüklemeniz için kalır."),
    ),
    ("Remove its settings, too", Said("Ayarlarını da kaldır")),
    (
        "Windows removes it with all that it has saved for itself.",
        Said("Windows onu, kendisi için kaydettiği her şeyle birlikte kaldırır."),
    ),
    (
        "Its own uninstaller does this, and can ask you something. What it saved often stays.",
        Said("Bunu kendi kaldırma programı yapar ve size bir şey sorabilir. Kaydettikleri çoğunlukla kalır."),
    ),
    ("Remove", Said("Kaldır")),
    ("Looking for “{words}”", Said("“{words}” aranıyor")),
    ("Scoop is still looking", Said("Scoop hâlâ arıyor")),
    (
        "Nothing was found for “{words}”",
        Said("“{words}” için bir şey bulunamadı"),
    ),
    (
        "There are more than these. Another word finds fewer.",
        Said("Bunlardan fazlası var. Bir kelime daha eklerseniz azalır."),
    ),
    (
        "Programs worth having. They are free, and so is their code.",
        Said("Sahip olmaya değer programlar. Ücretsizler ve kodları açık."),
    ),
    ("What it is for", Said("Ne işe yarar")),
    ("Look for", Said("Aranacak")),
    ("A name, or what it is for", Said("Bir ad veya ne işe yaradığı")),
    ("Search", Said("Ara")),
    ("Clear", Said("Temizle")),
    ("Updates", Said("Güncellemeler")),
    ("Installed", Said("Yüklü")),
    ("Get more", Said("Daha fazlasını al")),
    ("Take along", Said("Yanınızda götürün")),
    ("Programs", Said("Programlar")),
    ("Show", Said("Göster")),
    ("winget isn't on this PC", Said("winget bu bilgisayarda yok")),
    (
        "It comes with “App Installer” from the [Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1).",
        Said(
            "[Microsoft Store](https://apps.microsoft.com/detail/9nblggh4nns1)'daki “App Installer” ile birlikte gelir.",
        ),
    ),
    (
        "This winget is old and cuts long names, so programs are missing. Update “App Installer” in the Microsoft Store",
        Said(
            "Bu winget eski ve uzun adları kesiyor, bu yüzden bazı programlar eksik. Microsoft Store'da “App Installer” uygulamasını güncelleyin",
        ),
    ),
    (
        "The sources of winget have terms. It says nothing before you agree to them",
        Said("winget kaynaklarının koşulları var. Bunları kabul etmeden hiçbir şey söylemez"),
    ),
    ("I agree", Said("Kabul ediyorum")),
    (
        "Its own installer failed, with the code {code}",
        Said("Kendi yükleyicisi {code} koduyla başarısız oldu"),
    ),
    ("It didn't say why", Said("Nedenini söylemedi")),
    (
        "Scoop's lists of programs are old, so newer versions can be missing",
        Said("Scoop'un program listeleri eski, bu yüzden daha yeni sürümler eksik olabilir"),
    ),
    (
        "Scoop couldn't look for new lists of programs, so newer versions can be missing",
        Said("Scoop yeni program listelerini arayamadı, bu yüzden daha yeni sürümler eksik olabilir"),
    ),
    ("{name}: {what}", Said("{name}: {what}")),
    (
        "Scoop doesn't say what it has: {reason}",
        Said("Scoop elindekileri söylemiyor: {reason}"),
    ),
    ("Looking for newer versions", Said("Daha yeni sürümler aranıyor")),
    ("Get new lists", Said("Yeni listeleri al")),
    ("Newest", Said("En yeni")),
    (
        "Open one to see what is new in it, or to skip it.",
        Said("Neyin yeni olduğunu görmek veya atlamak için birini açın."),
    ),
    ("Everything is up to date", Said("Her şey güncel")),
    ("Look again", Said("Yeniden ara")),
    (
        "Update {n} programs",
        Counted(&[(One, "{n} programı güncelle"), (Other, "{n} programı güncelle")]),
    ),
    ("Update to {version}", Said("{version} sürümüne güncelle")),
    ("Add this bucket to Scoop", Said("Bu bucket'ı Scoop'a ekle")),
    ("All is done", Said("Her şey tamam")),
    ("{done} of {all} are done", Said("{all} işlemden {done} tanesi tamam")),
    ("What", Said("Ne")),
    ("State", Said("Durum")),
    ("What came of it", Said("Sonuç")),
    ("What was written for {name}", Said("{name} için yazılanlar")),
    (
        "Keep this page open until all is done. Windows can ask for your permission in between.",
        Said("Her şey bitene kadar bu sayfayı açık tutun. Bu sırada Windows izninizi isteyebilir."),
    ),
    ("waits", Said("bekliyor")),
    ("under way", Said("sürüyor")),
    ("done", Said("tamam")),
    ("failed", Said("başarısız")),
    ("not begun", Said("başlamadı")),
    ("Stop after this one", Said("Bundan sonra dur")),
    (
        "Agree to the terms and try again",
        Said("Koşulları kabul et ve tekrar dene"),
    ),
    ("Try the rest again", Said("Kalanları tekrar dene")),
    ("Newest version", Said("En yeni sürüm")),
    ("Publisher", Said("Yayımcı")),
    ("License", Said("Lisans")),
    ("Released", Said("Yayımlandı")),
    ("Home page", Said("Ana sayfa")),
    ("Help", Said("Yardım")),
    ("Privacy", Said("Gizlilik")),
    ("Newer versions", Said("Daha yeni sürümler")),
    (
        "The version on this PC isn't known",
        Said("Bu bilgisayardaki sürüm bilinmiyor"),
    ),
    ("These update themselves", Said("Bunlar kendini günceller")),
    ("Skipped", Said("Atlananlar")),
    (
        "Windows asked for permission, and the answer was no",
        Said("Windows izin istedi ve yanıt hayır oldu"),
    ),
    (
        "This winget is too old. Update “App Installer” in the Microsoft Store",
        Said("Bu winget çok eski. Microsoft Store'da “App Installer” uygulamasını güncelleyin"),
    ),
    ("It was stopped", Said("Durduruldu")),
    (
        "It couldn't be downloaded. Look at your connection, then try again",
        Said("İndirilemedi. Bağlantınızı denetleyin ve tekrar deneyin"),
    ),
    ("It has nothing for this PC", Said("Bu bilgisayar için bir şey yok")),
    (
        "What was downloaded isn't what its publisher announced, so it wasn't opened. Try again in a few days",
        Said(
            "İndirilen dosya, yayımcısının duyurduğu dosya değil, bu yüzden açılmadı. Birkaç gün sonra tekrar deneyin",
        ),
    ),
    ("winget doesn't know it any more", Said("winget artık onu tanımıyor")),
    (
        "winget knows more than one program by this name. Do it in Windows' settings, under “Installed apps”",
        Said(
            "winget bu adla birden fazla program biliyor. Bunu Windows ayarlarında, “Yüklü uygulamalar” altında yapın",
        ),
    ),
    (
        "It takes an administrator. Do it in a terminal that runs as one",
        Said("Yönetici gerekiyor. Bunu yönetici olarak çalışan bir terminalde yapın"),
    ),
    (
        "This PC allows no programs from the Microsoft Store",
        Said("Bu bilgisayar Microsoft Store programlarına izin vermiyor"),
    ),
    (
        "The Microsoft Store couldn't install it",
        Said("Microsoft Store onu yükleyemedi"),
    ),
    (
        "Nothing newer fits this PC",
        Said("Bu bilgisayara uygun daha yeni bir sürüm yok"),
    ),
    (
        "Windows' check for harmful files refused it",
        Said("Windows'un zararlı dosya denetimi onu reddetti"),
    ),
    (
        "The download was cut off. Try again",
        Said("İndirme kesildi. Tekrar deneyin"),
    ),
    (
        "It doesn't say how it is removed. Do it in Windows' settings, under “Installed apps”",
        Said("Nasıl kaldırılacağını söylemiyor. Bunu Windows ayarlarında, “Yüklü uygulamalar” altında yapın"),
    ),
    (
        "This PC doesn't allow it. Ask whoever looks after it",
        Said("Bu bilgisayar buna izin vermiyor. Bilgisayardan sorumlu kişiye sorun"),
    ),
    (
        "It has terms that you have to agree to first",
        Said("Önce kabul etmeniz gereken koşulları var"),
    ),
    (
        "winget can't reach its sources. Look at your connection, then try again",
        Said("winget kaynaklarına ulaşamıyor. Bağlantınızı denetleyin ve tekrar deneyin"),
    ),
    (
        "What there is isn't newer than what is here",
        Said("Mevcut olan, buradakinden daha yeni değil"),
    ),
    (
        "Nobody knows which version is here",
        Said("Burada hangi sürümün olduğu bilinmiyor"),
    ),
    (
        "Its files couldn't be put in their place",
        Said("Dosyaları yerlerine konamadı"),
    ),
    (
        "It can't be installed by an administrator. Start Glint as you are, then try again",
        Said("Yönetici olarak yüklenemez. Glint'i normal şekilde başlatın ve tekrar deneyin"),
    ),
    (
        "Its files couldn't be removed. Close what uses them, then try again",
        Said("Dosyaları kaldırılamadı. Onları kullananı kapatın ve tekrar deneyin"),
    ),
    ("It is installed already", Said("Zaten yüklü")),
    (
        "winget was told to keep this version. In a terminal, “winget pin remove” ends that",
        Said("winget'e bu sürümü tutması söylenmiş. Bir terminalde “winget pin remove” bunu sona erdirir"),
    ),
    (
        "The Microsoft Store is busy. Try again later",
        Said("Microsoft Store meşgul. Daha sonra tekrar deneyin"),
    ),
    (
        "The download was empty. Try again later",
        Said("İndirilen dosya boştu. Daha sonra tekrar deneyin"),
    ),
    (
        "The new version installs in another way. Remove the old one first, then install the new one",
        Said("Yeni sürüm başka bir yolla yükleniyor. Önce eskisini kaldırın, sonra yenisini yükleyin"),
    ),
    (
        "It is running. Close it, then try again",
        Said("Şu anda çalışıyor. Kapatın ve tekrar deneyin"),
    ),
    (
        "Another installation is under way. Try again when that is done",
        Said("Başka bir yükleme sürüyor. O bitince tekrar deneyin"),
    ),
    (
        "One of its files is in use. Close what uses it, then try again",
        Said("Dosyalarından biri kullanımda. Onu kullananı kapatın ve tekrar deneyin"),
    ),
    (
        "It needs another program that isn't here",
        Said("Burada olmayan başka bir programa ihtiyacı var"),
    ),
    ("The disk is full", Said("Disk dolu")),
    (
        "There isn't enough memory. Close a few programs, then try again",
        Said("Yeterli bellek yok. Birkaç program kapatın ve tekrar deneyin"),
    ),
    (
        "Its installer needs the internet. Look at your connection, then try again",
        Said("Yükleyicisi internete ihtiyaç duyuyor. Bağlantınızı denetleyin ve tekrar deneyin"),
    ),
    (
        "Restart Windows to finish it",
        Said("Tamamlamak için Windows'u yeniden başlatın"),
    ),
    (
        "Restart Windows first, then try again",
        Said("Önce Windows'u yeniden başlatın, sonra tekrar deneyin"),
    ),
    (
        "Windows restarts to finish it",
        Said("Tamamlamak için Windows yeniden başlatılıyor"),
    ),
    ("It was cancelled", Said("İptal edildi")),
    (
        "Another version of it is here already",
        Said("Burada zaten başka bir sürümü var"),
    ),
    (
        "A newer version of it is here already",
        Said("Burada zaten daha yeni bir sürümü var"),
    ),
    (
        "Something that it needs couldn't be installed",
        Said("İhtiyaç duyduğu bir şey yüklenemedi"),
    ),
    (
        "Another program uses it. Close that, then try again",
        Said("Başka bir program onu kullanıyor. O programı kapatın ve tekrar deneyin"),
    ),
    ("It doesn't run on this Windows", Said("Bu Windows'ta çalışmıyor")),
    (
        "It can't be updated. Remove it first, then install it anew",
        Said("Güncellenemiyor. Önce kaldırın, sonra yeniden yükleyin"),
    ),
    (
        "It was installed for all users, so it takes an administrator. Do it in a terminal that runs as one",
        Said(
            "Tüm kullanıcılar için yüklenmiş, bu yüzden yönetici gerekiyor. Bunu yönetici olarak çalışan bir terminalde yapın",
        ),
    ),
    ("Scoop doesn't know it any more", Said("Scoop artık onu tanımıyor")),
    (
        "Scoop needs Git for that. Install Git with it first",
        Said("Scoop bunun için Git'e ihtiyaç duyuyor. Önce onunla Git'i yükleyin"),
    ),
    ("It isn't installed any more", Said("Artık yüklü değil")),
    ("Web and mail", Said("Web ve posta")),
    ("Reading and writing", Said("Okuma ve yazma")),
    ("Pictures", Said("Resimler")),
    ("Music and video", Said("Müzik ve video")),
    ("Files and disks", Said("Dosyalar ve diskler")),
    ("Passwords and privacy", Said("Parolalar ve gizlilik")),
    ("Windows itself", Said("Windows'un kendisi")),
    ("Learning and code", Said("Öğrenme ve kod")),
    ("Browser", Said("Tarayıcı")),
    ("Mail, calendar and contacts", Said("Posta, takvim ve kişiler")),
    (
        "Private messages, with your phone",
        Said("Telefonunuzla birlikte özel mesajlar"),
    ),
    ("Documents, tables and slides", Said("Belgeler, tablolar ve sunular")),
    (
        "Small and fast reader for PDF and e-books",
        Said("PDF ve e-kitaplar için küçük ve hızlı okuyucu"),
    ),
    (
        "Library for e-books, which it also converts",
        Said("E-kitaplar için kitaplık, onları dönüştürür de"),
    ),
    ("Notes, on the phone too", Said("Notlar, telefonda da")),
    (
        "Text editor for code and very long files",
        Said("Kod ve çok uzun dosyalar için metin düzenleyici"),
    ),
    (
        "Edits photos and other pictures",
        Said("Fotoğrafları ve diğer resimleri düzenler"),
    ),
    ("Develops raw photos", Said("RAW fotoğrafları işler")),
    ("Painting", Said("Dijital boyama")),
    (
        "Drawings and logos that can have any size",
        Said("Her boyutta olabilen çizimler ve logolar"),
    ),
    ("Models and films in 3D", Said("3B modeller ve filmler")),
    (
        "Takes pictures and films of the screen",
        Said("Ekranın görüntüsünü ve videosunu alır"),
    ),
    (
        "Plays nearly every video and sound",
        Said("Neredeyse her videoyu ve sesi oynatır"),
    ),
    ("Makes videos smaller", Said("Videoları küçültür")),
    ("Cuts videos", Said("Video kurgular")),
    (
        "Records and streams the screen and cameras",
        Said("Ekranı ve kameraları kaydeder ve yayınlar"),
    ),
    ("Records and cuts sound", Said("Ses kaydeder ve düzenler")),
    (
        "Packs and unpacks archives of all kinds",
        Said("Her türden arşivi paketler ve açar"),
    ),
    (
        "Sends files to phones and PCs nearby",
        Said("Yakındaki telefonlara ve bilgisayarlara dosya gönderir"),
    ),
    ("Downloads torrents", Said("Torrent indirir")),
    ("Shows what fills a disk", Said("Diski neyin doldurduğunu gösterir")),
    (
        "Tells how healthy a disk is",
        Said("Diskin ne kadar sağlıklı olduğunu söyler"),
    ),
    (
        "Makes USB sticks that a PC can start from",
        Said("Bilgisayarın başlatılabileceği USB bellekler hazırlar"),
    ),
    (
        "Keeps passwords in a file of your own",
        Said("Parolaları size ait bir dosyada tutar"),
    ),
    (
        "Keeps passwords for all your devices",
        Said("Parolaları tüm cihazlarınız için tutar"),
    ),
    (
        "Locks disks and folders with a password",
        Said("Diskleri ve klasörleri parolayla kilitler"),
    ),
    (
        "Small helpers: window layouts, a color picker, other keys",
        Said("Küçük yardımcılar: pencere düzenleri, renk seçici, farklı tuşlar"),
    ),
    ("Keys and scripts of your own", Said("Size özel tuşlar ve betikler")),
    (
        "Remembers all that you copied",
        Said("Kopyaladığınız her şeyi hatırlar"),
    ),
    (
        "Learns with cards, a few each day",
        Said("Kartlarla öğrenme, her gün birkaç tane"),
    ),
    (
        "Keeps every version of your code",
        Said("Kodunuzun her sürümünü saklar"),
    ),
    (
        "Code editor, as VS Code without what reports to Microsoft",
        Said("Kod düzenleyici, Microsoft'a bilgi göndermeyen VS Code"),
    ),
];
