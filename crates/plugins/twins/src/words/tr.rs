//! Turkish.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted, Said};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "“{name}” only leads to another folder. Choose that one instead",
        Said("“{name}” yalnızca başka bir klasöre götürüyor. Onun yerine o klasörü seçin"),
    ),
    ("Looking for pictures", Said("Resimler aranıyor")),
    (
        "{n} pictures so far",
        Counted(&[(One, "Şu ana kadar {n} resim"), (Other, "Şu ana kadar {n} resim")]),
    ),
    (
        "Pictures that look alike in “{name}”",
        Said("“{name}” içindeki benzer resimler"),
    ),
    (
        "Pictures that look alike in {n} folders",
        Said("{n} klasördeki benzer resimler"),
    ),
    ("No two pictures look alike", Said("Birbirine benzeyen resim yok")),
    (
        "Only the first {n} pictures were compared. Choose a folder with fewer",
        Said("Yalnızca ilk {n} resim karşılaştırıldı. Daha az resim olan bir klasör seçin"),
    ),
    ("Pictures", Said("Resimler")),
    ("Less good ones", Said("Daha düşük kaliteliler")),
    ("Space they take", Said("Kapladıkları alan")),
    ("How alike", Said("Ne kadar benzer")),
    (
        "From 95% on it mostly is the same photo in another size or quality. Below, others of a burst come in",
        Said(
            "%95 ve üstü çoğunlukla aynı fotoğrafın başka boyut veya kalitedeki hâlidir. Altında, seri çekimin diğer kareleri de gelir",
        ),
    ),
    ("Look again", Said("Yeniden ara")),
    ("Best, {width} × {height}", Said("En iyisi, {width} × {height}")),
    (
        "{like}% alike, {width} × {height}",
        Said("%{like} benzer, {width} × {height}"),
    ),
    ("{number}. {n} pictures", Said("{number}. {n} resim")),
    ("Keep only this one", Said("Yalnızca bunu sakla")),
    ("Page {page} of {n}", Said("Sayfa {page} / {n}")),
    ("Back", Said("Geri")),
    ("Next", Said("Sonraki")),
    ("Name", Said("Ad")),
    ("Folder", Said("Klasör")),
    ("Pixels", Said("Pikseller")),
    ("Size", Said("Boyut")),
    ("Changed", Said("Değiştirildi")),
    ("Recycle it", Said("Geri Dönüşüm Kutusu'na taşı")),
    ("“{one}” and “{other}”", Said("“{one}” ve “{other}”")),
    (
        "“{one}” and “{other}”, one over the other",
        Said("“{one}” ve “{other}”, üst üste"),
    ),
    (
        "The folder to compare with “{name}”",
        Said("“{name}” ile karşılaştırılacak klasör"),
    ),
    ("Compare “{name}”", Said("“{name}” klasörünü karşılaştır")),
    (
        "With which folder? It can be on another drive, such as a backup.",
        Said("Hangi klasörle? Yedek gibi başka bir sürücüde olabilir."),
    ),
    ("Pick the other folder…", Said("Diğer klasörü seç…")),
    (
        "One of these folders is in the other. Choose two that are apart",
        Said("Bu klasörlerden biri diğerinin içinde. Birbirinden ayrı iki klasör seçin"),
    ),
    (
        "Both are the same folder, reached in two ways",
        Said("İkisi de aynı klasör, yalnızca iki farklı yoldan ulaşılıyor"),
    ),
    (
        "{n} files so far",
        Counted(&[(One, "Şu ana kadar {n} dosya"), (Other, "Şu ana kadar {n} dosya")]),
    ),
    ("Only in “{name}”: {n}", Said("Yalnızca “{name}” içinde: {n}")),
    ("Different: {n}", Said("Farklı: {n}")),
    ("Elsewhere: {n}", Said("Başka yerde: {n}")),
    ("Both have the same files", Said("İkisinde de aynı dosyalar var")),
    ("Files that are the same", Said("Aynı olan dosyalar")),
    ("Show", Said("Göster")),
    (
        "Files with the same name, size and date count as the same.",
        Said("Adı, boyutu ve tarihi aynı olan dosyalar aynı sayılır."),
    ),
    ("Compare every byte", Said("Her baytı karşılaştır")),
    ("Of these elsewhere", Said("Bunlardan başka yerde olan")),
    ("Files", Said("Dosyalar")),
    ("In", Said("Yeri")),
    ("Age", Said("Yaş")),
    ("Newer", Said("Daha yeni")),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "{n} dosyayı ({size}) “{name}” klasörüne kopyala"),
            (Other, "{n} dosyayı ({size}) “{name}” klasörüne kopyala"),
        ]),
    ),
    ("All files", Said("Tüm dosyalar")),
    ("Videos", Said("Videolar")),
    ("Sound", Said("Ses")),
    ("Documents", Said("Belgeler")),
    ("Other types", Said("Diğer türler")),
    ("Look for", Said("Aranacak")),
    ("Types", Said("Türler")),
    ("Any size", Said("Herhangi bir boyut")),
    ("At least", Said("En az")),
    ("Folders to skip", Said("Atlanacak klasörler")),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (One, "“{name}” dosyasının tüm kopyaları işaretli, geriye hiçbiri kalmaz"),
            (
                Other,
                "{n} grupta tüm dosyalar işaretli, “{name}” ve diğerlerinden geriye bir şey kalmaz",
            ),
        ]),
    ),
    (
        "Recycle the last ones, too",
        Said("Sonuncuları da Geri Dönüşüm Kutusu'na taşı"),
    ),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "{n} dosyayı Geri Dönüşüm Kutusu'na taşı, {size} yer aç"),
            (Other, "{n} dosyayı Geri Dönüşüm Kutusu'na taşı, {size} yer aç"),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[
            (One, "{n} dosyayı Geri Dönüşüm Kutusu'na taşı"),
            (Other, "{n} dosyayı Geri Dönüşüm Kutusu'na taşı"),
        ]),
    ),
    (
        "{size} are in the Recycle Bin, and free once it is emptied",
        Said("{size} Geri Dönüşüm Kutusu'nda, kutu boşaltılınca yer açılır"),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "“{name}” karşılaştırmadan sonra değişti, bu yüzden kalıyor"),
            (
                Other,
                "“{name}” gibi {n} dosya karşılaştırmadan sonra değişti. Bunlar kalıyor",
            ),
        ]),
    ),
    ("The oldest", Said("En eskisi")),
    ("The newest", Said("En yenisi")),
    ("The one with the shortest path", Said("Yolu en kısa olan")),
    ("The one in a folder", Said("Belirli bir klasörde olan")),
    ("Keep", Said("Sakla")),
    (
        "Where none is in it, the oldest is kept",
        Said("İçinde hiçbiri yoksa en eskisi saklanır"),
    ),
    ("Stop looking", Said("Aramayı durdur")),
    (
        "It was stopped before it had seen everything",
        Said("Her şeye bakılmadan durduruldu"),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (
                One,
                "“{name}” yalnızca çevrimiçi. Karşılaştırılması için bu bilgisayarda tutun",
            ),
            (
                Other,
                "“{name}” gibi {n} dosya yalnızca çevrimiçi. Karşılaştırılmaları için bu bilgisayarda tutun",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "“{name}” okunamıyor"),
            (Other, "“{name}” gibi {n} öğe okunamıyor"),
        ]),
    ),
    ("Looking for files", Said("Dosyalar aranıyor")),
    ("Twins in “{name}”", Said("“{name}” içindeki aynı dosyalar")),
    ("Twins in {n} folders", Said("{n} klasördeki aynı dosyalar")),
    ("No two files are the same", Said("Birbirinin aynı olan dosya yok")),
    (
        "Only the first {n} files were compared. Look for one kind, or for larger ones",
        Said("Yalnızca ilk {n} dosya karşılaştırıldı. Tek bir türü veya daha büyükleri arayın"),
    ),
    ("Copies", Said("Kopyalar")),
    (
        "{number}. {n} files of {size}",
        Said("{number}. Her biri {size} olan {n} dosya"),
    ),
];
