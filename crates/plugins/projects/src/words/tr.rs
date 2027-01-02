//! Turkish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("Remove from the list", Said("Listeden kaldır")),
    ("Folders with projects", Said("Proje klasörleri")),
    ("Folder", Said("Klasör")),
    ("Projects", Said("Projeler")),
    ("Back", Said("Geri")),
    ("Add a folder…", Said("Klasör ekle…")),
    (
        "In which folders are your projects? All that is below them is found: each Git repository, and each folder with a file such as package.json, Cargo.toml or App.csproj.",
        Said(
            "Projeleriniz hangi klasörlerde? Altlarındaki her şey bulunur: her Git deposu ve package.json, Cargo.toml veya App.csproj gibi bir dosya içeren her klasör.",
        ),
    ),
    (
        "Pick a folder with projects in it",
        Said("İçinde projeler olan bir klasör seçin"),
    ),
    (
        "{folder}: {n} files so far",
        Counted(&[
            (One, "{folder}: şu ana kadar {n} dosya"),
            (Other, "{folder}: şu ana kadar {n} dosya"),
        ]),
    ),
    ("All", Said("Tümü")),
    ("Not committed", Said("Commit edilmemiş")),
    ("Not pushed", Said("Push edilmemiş")),
    ("No server", Said("Sunucusuz")),
    ("Name", Said("Ad")),
    ("Show", Said("Göster")),
    (
        "None of your projects is like this.",
        Said("Projelerinizin hiçbiri buna uymuyor."),
    ),
    (
        "There are no projects in these folders.",
        Said("Bu klasörlerde proje yok."),
    ),
    ("Folders…", Said("Klasörler…")),
    ("Look again", Said("Yeniden ara")),
    ("Free up space…", Said("Yer aç…")),
    (
        "{n} of {all} projects have work that isn't on a server yet.",
        Counted(&[
            (One, "{all} projeden {n} tanesinde henüz sunucuda olmayan çalışma var."),
            (
                Other,
                "{all} projeden {n} tanesinde henüz sunucuda olmayan çalışma var.",
            ),
        ]),
    ),
    (
        "Git isn't on this PC, so nothing is known of commits. Get it from git-scm.com",
        Said(
            "Git bu bilgisayarda yok, bu yüzden commit'ler hakkında bir şey bilinmiyor. git-scm.com adresinden edinin",
        ),
    ),
    (
        "Git can't read some of these projects. “git status” in their folders says why",
        Said("Git bu projelerin bazılarını okuyamıyor. Klasörlerinde “git status” nedenini söyler"),
    ),
    ("Project", Said("Proje")),
    ("Kind", Said("Tür")),
    ("Branch", Said("Dal")),
    ("Changes", Said("Değişiklikler")),
    ("Stashes", Said("Stash")),
    ("To push", Said("Push edilecek")),
    ("To pull", Said("Pull edilecek")),
    ("Last worked on", Said("Son çalışma")),
    ("Can be freed", Said("Açılabilecek yer")),
    ("not in Git", Said("Git'te değil")),
    ("Git can't read it", Said("Git okuyamıyor")),
    ("no branch", Said("dal yok")),
    ("no server", Said("sunucu yok")),
    (
        "{size} is in the Recycle Bin. It is free once you empty that",
        Said("{size} Geri Dönüşüm Kutusu'nda. Onu boşaltınca yer açılır"),
    ),
    ("Free up space", Said("Yer aç")),
    (
        "Builds, packages and caches, which the tools of a project make again when they need them.",
        Said("Projenin araçlarının gerektiğinde yeniden oluşturduğu derlemeler, paketler ve önbellekler."),
    ),
    (
        "At first, those are ticked that nobody has touched for a month.",
        Said("Başlangıçta bir aydır kimsenin dokunmadıkları işaretlidir."),
    ),
    (
        "There is nothing here that the tools of a project could make again.",
        Said("Burada bir projenin araçlarının yeniden oluşturabileceği bir şey yok."),
    ),
    (
        "Move {size} to the Recycle Bin",
        Said("{size} veriyi Geri Dönüşüm Kutusu'na taşı"),
    ),
    ("Folders", Said("Klasörler")),
    ("Made by", Said("Oluşturan")),
    ("Last changed", Said("Son değişiklik")),
    ("Size", Said("Boyut")),
    (
        "Git isn't on this PC. Only Git can tell what to keep of a repository, so those are left out",
        Said(
            "Git bu bilgisayarda yok. Bir depodan nelerin saklanacağını yalnızca Git bilir, bu yüzden depolar dışarıda bırakıldı",
        ),
    ),
    (
        "Git can't read these projects, so they are left out. “git status” there says why: {paths}",
        Said(
            "Git bu projeleri okuyamıyor, bu yüzden dışarıda bırakıldılar. Orada “git status” nedenini söyler: {paths}",
        ),
    ),
];
