use super::*;
use crate::host::async_runtime::block_on;
use crate::testing::Scratch;
use flate2::Compression;
use flate2::write::GzEncoder;
use glint_model::plugins::Version;
use serde_json::{Value as Json, json};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::io::{Cursor, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use url::Url;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

/// A zip with these files.
pub(super) fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// How the list has the file with these `bytes`, which is `at` this place.
pub(super) fn listed(at: &str, bytes: &[u8]) -> Json {
    json!({"at": at, "size": bytes.len(), "sha256": crate::checksums::hex(&Sha256::digest(bytes))})
}

/// The list with one plugin, whose only release has this manifest and these files beside it, and the release's zip. The
/// zip is at `install.zip`, and at `update.zip` for an update.
pub(super) fn list_of(id: &str, manifest: &Json, files: &[(&str, &str)]) -> (Json, Vec<u8>) {
    let text = manifest.to_string();
    let files = [&[("plugin.json", text.as_str())], files].concat();
    let zip = zip_of(&files);
    let list = json!({
        "format": 1,
        "plugins": [{
            "id": id,
            "since": "2026-12-01T00:00:00Z",
            "releases": [{
                "manifest": manifest,
                "date": "2026-12-20T10:00:00Z",
                "file": listed("install.zip", &zip),
                "update": "update.zip",
            }],
        }],
    });
    (list, zip)
}

/// A website for one test, which is there until the test is over.
struct Site {
    address: Url,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// What was asked for, and whether by the tag of what was there.
    asked: Arc<Mutex<Vec<(String, bool)>>>,
    /// What was sent packed, which is all that may be.
    packed: Arc<Mutex<Vec<String>>>,
}

impl Site {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Self {
            address: Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap(),
            files: Arc::default(),
            asked: Arc::default(),
            packed: Arc::default(),
        };
        let (files, asked, packed) = (site.files.clone(), site.asked.clone(), site.packed.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                answer(stream, &files, &asked, &packed);
            }
        });
        site
    }

    /// What was sent packed since the last time, by name.
    fn packed(&self) -> Vec<String> {
        let mut packed = std::mem::take(&mut *self.packed.lock().unwrap());
        packed.sort();
        packed
    }

    fn has(&self, at: &str, bytes: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(at.into(), bytes.into());
    }

    /// What was asked for since the last time, by name: the list and its numbers are asked for at once.
    fn asked(&self) -> Vec<(String, bool)> {
        let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.sort();
        asked
    }

    /// The marketplace that it is, which has its folders in `scratch`.
    fn shop(&self, scratch: &Scratch) -> &'static Shop {
        Box::leak(Box::new(Shop {
            home: Home::at(self.address.clone()).unwrap(),
            plugins: scratch.path().join("plugins"),
            kept: scratch.path().join("kept"),
        }))
    }
}

/// Answers the one request that comes on `stream`. What may come packed does, as from GitHub's pages.
fn answer(
    mut stream: TcpStream,
    files: &Mutex<HashMap<String, Vec<u8>>>,
    asked: &Mutex<Vec<(String, bool)>>,
    packed: &Mutex<Vec<String>>,
) {
    let mut request = Vec::new();
    let mut part = [0; 1024];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut part) {
            Ok(0) | Err(_) => return,
            Ok(length) => request.extend_from_slice(&part[..length]),
        }
    }
    let request = String::from_utf8(request).unwrap();
    let at = request.split(' ').nth(1).unwrap().trim_start_matches('/').to_owned();
    let bytes = files.lock().unwrap().get(&at).cloned();
    let tag = |bytes: &[u8]| format!("\"{}\"", blake3::hash(bytes).to_hex());
    let is_same = bytes.as_deref().is_some_and(|bytes| {
        request
            .to_lowercase()
            .contains(&format!("if-none-match: {}", tag(bytes)))
    });
    asked.lock().unwrap().push((at.clone(), is_same));
    let _ = match bytes {
        None => stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        Some(_) if is_same => stream.write_all(b"HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n"),
        Some(bytes) => {
            let tag = tag(&bytes);
            let (bytes, packing) = if request.to_lowercase().contains("accept-encoding: gzip") {
                packed.lock().unwrap().push(at);
                let mut packs = GzEncoder::new(Vec::new(), Compression::default());
                packs.write_all(&bytes).unwrap();
                (packs.finish().unwrap(), "Content-Encoding: gzip\r\n")
            } else {
                (bytes, "")
            };
            let length = bytes.len();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nETag: {tag}\r\n{packing}Connection: close\r\n\r\n"
            );
            stream.write_all(&[head.as_bytes(), &bytes].concat())
        }
    };
}

fn once(at: &str) -> (String, bool) {
    (at.into(), false)
}

#[test]
fn the_list_is_kept_and_only_fetched_again_when_it_changed() {
    let (scratch, site) = (Scratch::new("market-list"), Site::new());
    let shop = site.shop(&scratch);
    assert_eq!(shop.kept_list(), None);
    let (list, _) = list_of("desk", &json!({"name": "Desk", "version": "1.0.0"}), &[]);
    site.has(INDEX, list.to_string());
    let first = block_on(shop.fetch()).unwrap();
    assert_eq!(first.index.offers[0].name(), "Desk");
    // The numbers aren't there yet.
    assert_eq!(first.counts.of("desk"), 0);
    assert_eq!(site.asked(), [once(COUNTS), once(INDEX)]);
    // The list is text that packs well, and the numbers are few.
    assert_eq!(site.packed(), [INDEX]);

    site.has(COUNTS, r#"{"desk": 7}"#);
    let second = block_on(shop.fetch()).unwrap();
    assert_eq!(site.asked(), [once(COUNTS), (INDEX.into(), true)]);
    assert_eq!(second.index, first.index);
    assert_eq!(second.counts.of("desk"), 7);
    assert!(second.at >= first.at);
    let kept = shop.kept_list().unwrap().read().unwrap();
    assert_eq!((kept.index, kept.counts), (second.index, second.counts));

    // What another marketplace had is no list of this one.
    let other = Site::new().shop(&scratch);
    assert_eq!(other.kept_list(), None);
}

#[test]
fn a_list_that_cannot_be_read_leaves_the_one_that_is_kept() {
    let (scratch, site) = (Scratch::new("market-broken"), Site::new());
    let shop = site.shop(&scratch);
    let missing = block_on(shop.fetch());
    assert!(
        matches!(missing, Err(Error::Refused(StatusCode::NOT_FOUND))),
        "{missing:?}"
    );
    let (list, _) = list_of("desk", &json!({"version": "1.0.0"}), &[]);
    site.has(INDEX, list.to_string());
    block_on(shop.fetch()).unwrap();
    let kept = shop.kept_list();
    site.has(INDEX, "<html>");
    assert!(matches!(block_on(shop.fetch()), Err(Error::NoList(_))));
    site.has(INDEX, r#"{"format": 2}"#);
    assert!(matches!(block_on(shop.fetch()), Err(Error::Later)));
    assert_eq!(shop.kept_list(), kept);
}

#[test]
fn a_file_is_fetched_once_and_is_the_one_in_the_list() {
    let (scratch, site) = (Scratch::new("market-file"), Site::new());
    let shop = site.shop(&scratch);
    let icon = |at: &str, bytes: &[u8]| -> Hosted {
        let listed = listed(at, bytes);
        Hosted {
            at: at.into(),
            size: bytes.len() as u64,
            sha256: listed["sha256"].as_str().unwrap().into(),
        }
    };
    site.has("a.svg", "<svg/>");
    let a = icon("a.svg", b"<svg/>");
    assert_eq!(block_on(shop.file(a.clone())).unwrap(), b"<svg/>");
    assert_eq!(block_on(shop.file(a.clone())).unwrap(), b"<svg/>");
    assert_eq!(site.asked(), [once("a.svg")]);
    assert_eq!(site.packed(), ["a.svg"]);
    // A copy that somebody changed is none.
    fs::write(shop.files().join(&a.sha256), "changed").unwrap();
    assert_eq!(block_on(shop.file(a)).unwrap(), b"<svg/>");
    assert_eq!(site.asked(), [once("a.svg")]);

    site.has("b.svg", "<svg>another</svg>");
    let another = block_on(shop.file(icon("b.svg", b"<svg>its own</svg>")));
    assert!(matches!(another, Err(Error::NotAsListed)), "{another:?}");
    assert_eq!(fs::read_dir(shop.files()).unwrap().count(), 1);

    // With the next list go the files that aren't in it.
    let mut list = list_of("desk", &json!({"version": "1.0.0"}), &[]).0;
    list["plugins"][0]["icon"] = listed("a.svg", b"<svg/>");
    site.has(INDEX, list.to_string());
    fs::write(shop.files().join("an-old-one"), "").unwrap();
    block_on(shop.fetch()).unwrap();
    let left: Vec<_> = fs::read_dir(shop.files())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 1);
    assert_ne!(left[0], "an-old-one");
}

#[test]
fn nothing_comes_from_where_somebody_on_the_way_can_change_it() {
    let shop = |address: &str| Home::at(Url::parse(address).unwrap()).unwrap();
    let home = shop(&Home::new().unwrap().address().replace("http://", "https://"));
    let got = |home: &Home, at: &str| {
        let how = How {
            most: 1,
            tag: None,
            packed: false,
            // It ends before it is asked for.
            stop: &AtomicBool::new(true),
            heard: &|_| {},
        };
        block_on(home.get(at, how)).unwrap_err().to_string()
    };
    let (allowed, refused) = (Error::Cancelled.to_string(), Error::NotAsListed.to_string());
    assert_eq!(got(&home, "icons/a.svg"), allowed);
    assert_eq!(got(&home, "https://github.com/a.zip"), allowed);
    for at in ["http://github.com/a.zip", "file:///C:/a.zip", "data:,a", "http://"] {
        assert_eq!(got(&home, at), refused, "{at}");
    }
    // The one on this PC, for who works on it.
    let local = shop("http://127.0.0.1:1/");
    assert_eq!(got(&local, "a.svg"), allowed);
    assert_eq!(got(&local, "http://127.0.0.1:2/a.svg"), refused);
}

#[test]
fn a_plugin_is_installed_and_then_updated_from_the_other_address() {
    let (scratch, site) = (Scratch::new("market-install"), Site::new());
    let shop = site.shop(&scratch);
    let heard = Mutex::new(0);
    let install = |version: &str, over: Over| {
        let manifest = json!({"name": "Desk", "version": version, "may": [{"read": "chosen", "why": "To read."}]});
        let (list, zip) = list_of("desk", &manifest, &[("main.js", version)]);
        site.has("install.zip", zip.clone());
        site.has("update.zip", zip);
        let release = Index::read(&list.to_string()).unwrap().offers.remove(0).release;
        let on = AtomicBool::new(false);
        block_on(shop.install(release, over, &on, &|bytes| *heard.lock().unwrap() = bytes))
    };
    let agreed = install("1.0.0", Over::Nothing).unwrap();
    assert_eq!(agreed.files, None);
    assert_eq!(agreed.may.len(), 1);
    assert!(*heard.lock().unwrap() > 0);
    assert_eq!(site.asked(), [once("install.zip")]);
    // A zip is packed already.
    assert_eq!(site.packed(), [] as [&str; 0]);
    let main = shop.plugins.join("desk").join("main.js");
    assert_eq!(fs::read_to_string(&main).unwrap(), "1.0.0");

    // It is there already, which is known before anything is fetched.
    assert!(matches!(install("1.1.0", Over::Nothing), Err(Error::Taken(id)) if id == "desk"));
    assert_eq!(site.asked(), []);
    install("1.1.0", Over::Unchanged).unwrap();
    assert_eq!(site.asked(), [once("update.zip")]);
    assert_eq!(fs::read_to_string(&main).unwrap(), "1.1.0");
    let version = Record::of(&shop.plugins, "desk").and_then(|record| record.version());
    assert_eq!(version, Version::read("1.1.0"));
}

#[test]
fn what_is_no_plugin_of_the_list_is_thrown_away() {
    let (scratch, site) = (Scratch::new("market-throw-away"), Site::new());
    let shop = site.shop(&scratch);
    let (list, zip) = list_of("desk", &json!({"version": "1.0.0"}), &[]);
    let release = Index::read(&list.to_string()).unwrap().offers.remove(0).release;
    let cancelled = AtomicBool::new(false);
    let install = |release: &Release| block_on(shop.install(release.clone(), Over::Nothing, &cancelled, &|_| {}));
    let is_not_as_listed = |ended| matches!(ended, Err(Error::NotAsListed));
    // As long as the one in the list, and longer.
    let mut other = zip.clone();
    *other.last_mut().unwrap() ^= 1;
    site.has("install.zip", other);
    assert!(is_not_as_listed(install(&release)));
    site.has("install.zip", [zip.as_slice(), b"more"].concat());
    assert!(is_not_as_listed(install(&release)));
    // One that nobody could want to have.
    let mut huge = release.clone();
    huge.file.size = 1 << 30;
    assert!(matches!(install(&huge), Err(Error::TooMuch)));
    assert!(!shop.plugins.join("desk").exists());

    site.has("install.zip", zip);
    cancelled.store(true, Ordering::SeqCst);
    assert!(matches!(install(&release), Err(Error::Cancelled)));
    assert!(!shop.plugins.join("desk").exists());
}
