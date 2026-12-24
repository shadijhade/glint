//! Thumbnails that plugins draw. What was drawn once is kept on the disk, as Windows keeps its own, until its file or the
//! plugin is another: a model of a million triangles takes a second each time, and a folder is opened again and again.

use super::calls::{allowed, ask, thumbnails_of};
use super::pictures::{self, Frame, in_turn};
use super::running::Call;
use super::{Error, Part};
use crate::checksums::hex;
use crate::fsx::{Unreported, unreported, write_whole};
use crate::host::async_runtime::{spawn, spawn_blocking};
use crate::thumbs::{Pixels, Shows, ThumbFrom, Thumbnail};
use glint_model::custom::Target;
use glint_model::entries::attr::ONLINE_ONLY;
use glint_model::plugins::picture::{Picture, Size, Source};
use glint_model::plugins::{Agreed, Plugin};
use glint_win::text::exact_path;
use serde_json::json;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_ENCRYPTED;

/// How long the code of a plugin may take for one.
const PATIENCE: Duration = Duration::from_secs(20);

/// How many pixels each way plugins are asked for. Tiles have any size, and what is kept for one is made smaller for all
/// those up to the next of these.
const SIZES: [u32; 3] = [256, 512, 1024];

/// How many the code of a plugin is asked for at once. It does one thing after another, and reads the next file meanwhile.
const AT_ONCE: usize = 2;

/// How many bytes are kept of a plugin.
const MOST_KEPT: u64 = 128 << 20;

/// After how many new ones that is looked at.
const LOOKS: usize = 64;

/// How they are drawn. Once Glint does that in another way, this gets another number, and all are drawn anew.
const WAY: u32 = 1;

/// The plugins that have drawn something since Glint started, by their ids.
static DRAWERS: Mutex<BTreeMap<String, Arc<Drawer>>> = Mutex::new(BTreeMap::new());

/// How it is with the thumbnails of a plugin.
#[derive(Debug)]
pub(super) struct Drawer {
    /// Whoever asks its code waits for one of these.
    turns: Semaphore,
    /// Whoever keeps one, or gives all of them up, has this.
    kept: Mutex<Kept>,
}

/// How it is with those of a plugin that are kept on the disk, since Glint started.
#[derive(Debug, Default)]
struct Kept {
    /// How many were.
    count: usize,
    /// How often all of them were given up.
    times: u64,
}

/// Where a thumbnail is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    /// The folder of all that the plugin draws as it is now. Those beside it are of what it was before.
    folder: PathBuf,
    /// The file's name there.
    name: String,
}

/// What there is of a thumbnail before the plugin is asked.
#[derive(Debug)]
pub(super) struct There {
    /// Where to keep it, if it can be.
    place: Option<Place>,
    /// The file that is kept already.
    pub(super) kept: Option<Vec<u8>>,
}

/// The picture that the plugin in the folder called `id` has of the file at `path`, for a tile with `side` pixels each way.
/// `None` when it has none of this one, and when the person would have to be asked first ([`open`](super::open)): then
/// Windows' own is shown.
///
/// # Errors
///
/// As [`open`](super::open), and when its code can't say, or takes too long.
pub async fn thumbnail(
    id: String,
    path: PathBuf,
    side: u32,
    agreed: Option<Agreed>,
) -> Result<Option<Thumbnail>, Error> {
    let began = Instant::now();
    let asked = SIZES.into_iter().find(|asked| *asked >= side).unwrap_or(SIZES[2]);
    let finds = drawer_of(&path);
    let looked = {
        let (id, path, agreed, finds) = (id.clone(), path.clone(), agreed.clone(), finds.clone());
        spawn_blocking(move || -> Result<_, Error> {
            let Ok(ready) = allowed(&id, agreed, finds, |_| true)? else {
                return Ok(None);
            };
            Ok(There::of(&thumbnails_of(&id)?, &ready.parts, &path, asked))
        })
    };
    let Some(there) = looked.await?? else {
        return Ok(None);
    };
    let drawer = Drawer::of(&id);
    let asks = async move {
        let target = Target { path, is_folder: false };
        let params = move |name: &String, items: Vec<_>| json!({ "name": name, "item": items.first(), "size": asked });
        let call = ask(id, "thumbnail", Arc::new([target]), agreed, finds, params).await?;
        Ok(call.map(|(_, call)| call))
    };
    let drawn = there.thumbnail((asked, side), &drawer, asks).await?;
    Ok(drawn.map(|drawn| Thumbnail {
        ms: began.elapsed().as_secs_f32() * 1000.0,
        ..drawn
    }))
}

/// Finds the function of a plugin's that draws the file at `path`. The first that is for it has the word.
fn drawer_of(path: &Path) -> impl Fn(&Plugin) -> Option<String> + Clone + Send + 'static {
    let extension = path.extension().and_then(OsStr::to_str).unwrap_or_default();
    let extension = extension.to_lowercase();
    move |plugin| {
        let mut all = plugin.thumbnails.iter();
        let first = all.find(|thumbnails| thumbnails.are_for(&extension))?;
        Some(first.call.clone())
    }
}

/// What a picture is looked at in that is to have `side` pixels each way at most: shapes as many as that, and one of pixels
/// no more than it has.
const fn frame(side: u32) -> Frame {
    Frame {
        size: Size {
            width: side,
            height: side,
        },
        density: f64::INFINITY,
    }
}

/// Gives up all that the plugin called `id` has drawn, which is in the folder `all`, and what it draws at the moment.
///
/// # Errors
///
/// When Windows can't delete it.
pub(super) fn give_up(all: &Path, id: &str) -> io::Result<()> {
    let drawer = Drawer::of(id);
    let mut kept = drawer.kept();
    kept.times += 1;
    fs::remove_dir_all(all)
}

/// Keeps a thumbnail with these `pixels` at `place`, which `drawer` has drawn. It isn't kept when all were given up since
/// that began, which had been so `times` times then.
async fn keep(place: Place, pixels: Arc<Pixels>, drawer: Arc<Drawer>, times: u64) {
    let png = in_turn(move || pictures::png(Arc::unwrap_or_clone(pixels))).await;
    let kept = spawn_blocking(move || -> io::Result<()> {
        let png = png.map_err(|error| io::Error::other(error.to_string()))?;
        let mut kept = drawer.kept();
        if kept.times != times {
            return Ok(());
        }
        place.keep(&png)?;
        if kept.count.is_multiple_of(LOOKS) {
            tidy(&place.folder, MOST_KEPT)?;
        }
        kept.count += 1;
        Ok(())
    });
    if let Ok(kept) = kept.await {
        unreported(kept, Unreported::Cache);
    }
}

/// Deletes the oldest files in `folder` when all of them have more than `most` bytes, until there is some room again.
///
/// # Errors
///
/// When Windows can't list them or delete one.
fn tidy(folder: &Path, most: u64) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let found = entry.metadata()?;
        files.push((found.last_write_time(), found.len(), entry.path()));
    }
    let mut bytes: u64 = files.iter().map(|(_, length, _)| length).sum();
    if bytes <= most {
        return Ok(());
    }
    files.sort_unstable();
    for (_, length, path) in files {
        if bytes <= most / 4 * 3 {
            break;
        }
        fs::remove_file(path)?;
        bytes -= length;
    }
    Ok(())
}

impl There {
    /// What there is of the thumbnail with `asked` pixels of the file at `path`, when a plugin that is made of these `parts`
    /// draws it. All of that plugin's are in the folder `all`. `None` when there is no such file any more, or it would have
    /// to be fetched.
    pub(super) fn of(all: &Path, parts: &[Part], path: &Path, asked: u32) -> Option<Self> {
        let file = fs::metadata(exact_path(path)).ok()?;
        if file.is_dir() || file.file_attributes() & ONLINE_ONLY != 0 {
            return None;
        }
        // Whoever has a file encrypted doesn't want a picture of it that isn't.
        let is_open = file.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED.0 == 0;
        let place = is_open.then(|| Place::of(all, parts, (path, &file), asked));
        let kept = place.as_ref().and_then(|place| fs::read(place.file()).ok());
        Some(Self { place, kept })
    }

    /// The thumbnail, with `side` pixels each way at most. When it isn't kept, `asks` asks the code for one with `asked` of
    /// them, once it is this one's turn with the `drawer`. `None` when there is none.
    ///
    /// # Errors
    ///
    /// When the plugin can't be asked, can't say, or takes too long.
    pub(super) async fn thumbnail(
        self,
        (asked, side): (u32, u32),
        drawer: &Arc<Drawer>,
        asks: impl Future<Output = Result<Option<Call>, Error>>,
    ) -> Result<Option<Thumbnail>, Error> {
        let of = |pixels, from, lasting| Thumbnail {
            pixels: Some(pixels),
            shows: Shows::Contents,
            lasting,
            from,
            ms: 0.0,
        };
        if let Some(kept) = self.kept {
            let picture = Picture {
                from: Source::File(kept.into()),
                steps: vec![],
            };
            // One that something broke is drawn anew.
            if let Some(drawn) = pictures::draw(picture, frame(side)).await {
                return Ok(Some(of(drawn.pixels, ThumbFrom::Cache, true)));
            }
        }
        let turn = drawer.turns.acquire().await;
        let times = drawer.kept().times;
        let Some(mut call) = asks.await? else {
            return Ok(None);
        };
        let answer = call.answer_with_bytes(PATIENCE).await?;
        // Its code can do the next one while Glint makes something of this.
        drop(turn);
        let Some(drawn) = call.draw(answer, frame(asked)).await? else {
            return Ok(None);
        };
        // Another file can be in it too, such as the picture on a model, and nobody would see when that is another.
        let lasting = !call.has_looked_beside();
        if let Some(place) = self.place.filter(|_| lasting) {
            drop(spawn(keep(place, drawn.pixels.clone(), drawer.clone(), times)));
        }
        let pixels = spawn_blocking(move || pictures::within(drawn.pixels, side)).await?;
        Ok(Some(of(pixels, ThumbFrom::Made, lasting)))
    }
}

impl Drawer {
    /// That of the plugin called `id`.
    pub(super) fn of(id: &str) -> Arc<Self> {
        let mut drawers = DRAWERS.lock().unwrap_or_else(PoisonError::into_inner);
        let drawer = drawers.entry(id.to_owned()).or_insert_with(|| {
            Arc::new(Self {
                turns: Semaphore::new(AT_ONCE),
                kept: Mutex::default(),
            })
        });
        drawer.clone()
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Place {
    /// That of the thumbnail with `asked` pixels of `file`, in the folder `all` of the plugin that is made of these `parts`.
    fn of(all: &Path, parts: &[Part], (path, file): (&Path, &Metadata), asked: u32) -> Self {
        let as_it_is = format!("{asked} {} {} ", file.len(), file.last_write_time());
        let named = [as_it_is.as_bytes(), path.as_os_str().as_encoded_bytes()].concat();
        Self {
            folder: all.join(name_of(format!("{WAY} {parts:?}").as_bytes())),
            name: format!("{}.png", name_of(&named)),
        }
    }

    fn file(&self) -> PathBuf {
        self.folder.join(&self.name)
    }

    /// Puts a thumbnail there. The first one of a plugin that has changed takes the place of all from before.
    ///
    /// # Errors
    ///
    /// When Windows can't write it.
    fn keep(&self, png: &[u8]) -> io::Result<()> {
        if !self.folder.is_dir() {
            if let Some(all) = self.folder.parent() {
                crate::fsx::tidy(fs::remove_dir_all(all));
            }
            fs::create_dir_all(&self.folder)?;
        }
        write_whole(&self.file(), png)
    }
}

/// A name for what is `said`, which nothing else has.
fn name_of(said: &[u8]) -> String {
    let hash = blake3::hash(said);
    let (half, _) = hash.as_bytes().split_at(16);
    hex(half)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::block_on;
    use crate::testing::Scratch;

    #[test]
    fn the_first_that_is_for_a_file_draws_it() {
        let written = r#"{
            "name": "Models",
            "version": "1.0.0",
            "main": "main.ts",
            "thumbnails": [
                { "call": "solids", "types": ["stl", "3mf"] },
                { "call": "all", "types": ["stl", "gcode"] }
            ]
        }"#;
        let plugin = Plugin::read("models", written).unwrap();
        let drawer = |name: &str| drawer_of(&Path::new(r"C:\Models").join(name))(&plugin);
        assert_eq!(drawer("Boat.STL").as_deref(), Some("solids"));
        assert_eq!(drawer("Boat.v2.gcode").as_deref(), Some("all"));
        for name in ["Boat.obj", "stl", ".stl", "Boat."] {
            assert_eq!(drawer(name), None, "{name}");
        }
    }

    #[test]
    fn what_was_begun_before_all_were_given_up_isnt_kept() {
        let id = "thumbnails-given-up";
        let scratch = Scratch::new(id);
        let all = scratch.path().join(id);
        let place = Place {
            folder: all.join("as it is"),
            name: "a.png".into(),
        };
        let pixels = Arc::new(Pixels {
            width: 1,
            height: 1,
            bgra: vec![255; 4],
        });
        let is_kept = |times| {
            block_on(keep(place.clone(), pixels.clone(), Drawer::of(id), times));
            place.file().exists()
        };
        assert!(is_kept(0));
        give_up(&all, id).unwrap();
        assert!(!all.exists());
        assert!(!is_kept(0));
        assert!(is_kept(1));
    }

    #[test]
    fn the_oldest_make_room() {
        let scratch = Scratch::new("thumbnails-room");
        let write = |name: &str, minutes: u64| {
            let path = scratch.path().join(name);
            fs::write(&path, [0; 100]).unwrap();
            let file = fs::File::options().write(true).open(path).unwrap();
            let when = std::time::SystemTime::UNIX_EPOCH + Duration::from_mins(minutes);
            file.set_modified(when).unwrap();
        };
        for (name, minutes) in [("b", 2), ("d", 4), ("a", 1), ("c", 3)] {
            write(name, minutes);
        }
        let left = || {
            let entries = fs::read_dir(scratch.path()).unwrap();
            let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };
        tidy(scratch.path(), 400).unwrap();
        assert_eq!(left(), ["a", "b", "c", "d"]);
        write("e", 5);
        tidy(scratch.path(), 400).unwrap();
        assert_eq!(left(), ["c", "d", "e"]);
    }
}
