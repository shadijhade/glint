//! Asking about many paths at once.
//!
//! [`probe`] makes one job on the lane for every part of every ask (pictures' sizes are read together through
//! the I/O ring, as one job), and each job sends its answer the moment it has it. A part that can't be known
//! sends nothing: the window draws nothing for it (only what is known is said).

use super::{Answer, Ask, Lane, Media, Part, file, inside, pool, twins};
use crate::host::ipc::Channel;
use glint_model::aware::Kind;
use glint_win::files::ring;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The pictures whose size is read from their first 64 KB.
const PICTURES: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "webp", "tif", "tiff", "ico", "avif", "heic", "heif", "psd",
    "qoi",
];

/// How much of a picture's start tells its size.
const HEADER: u32 = 65_536;

/// Asks about every path at once and returns at once: each answer is sent as it is known, in no order. Setting
/// `stop` ends what hasn't started and makes walks and hashes give up. A part that can't be known sends nothing.
pub fn probe(asks: Vec<Ask>, lane: Lane, stop: &Arc<AtomicBool>, out: &Channel<Answer>) {
    // The marks of all the paths are queued before any slower part. A menu for many files waits only a moment
    // for them, and they would otherwise queue behind the signatures and media of earlier files.
    for ask in asks.iter().filter(|ask| ask.want.has(Kind::Origin)) {
        job(lane, stop, out, &ask.path, file::origin, Part::Origin);
    }
    let mut pictures: Vec<String> = Vec::new();
    let mut maybe_open: Vec<String> = Vec::new();
    for ask in asks {
        let Ask { path, size, want, .. } = ask;
        if want.has(Kind::Media) {
            if is_picture(&path) {
                pictures.push(path.clone());
            } else {
                job(lane, stop, out, &path, file::media, Part::Media);
            }
        }
        if want.has(Kind::LockedBy) {
            maybe_open.push(path.clone());
        }
        if want.has(Kind::Signer) {
            job(lane, stop, out, &path, file::signer, Part::Signer);
        }
        if want.has(Kind::Text) {
            let stopped = stop.clone();
            job(lane, stop, out, &path, move |p| file::text(p, &stopped), Part::Text);
        }
        if want.has(Kind::Pages) {
            job(lane, stop, out, &path, file::pages, Part::Pages);
        }
        if want.has(Kind::Target) {
            job(lane, stop, out, &path, file::target, Part::Target);
        }
        if want.has(Kind::OpensWith) {
            job(lane, stop, out, &path, file::opens_with, Part::OpensWith);
        }
        if !want.sums.is_empty() {
            // Quiet, and only up to the cap: a file is read for this because somebody pointed at it.
            let (stopped, sums) = (stop.clone(), want.sums);
            job(
                lane,
                stop,
                out,
                &path,
                move |p| file::sums(p, sums, glint_model::aware::HASH_CAP, &stopped),
                Part::Sums,
            );
        }
        if want.has(Kind::Extracted) {
            job(lane, stop, out, &path, file::extracted, Part::Extracted);
        }
        if want.has(Kind::Created) {
            job(lane, stop, out, &path, file::created, Part::Created);
        }
        if want.has(Kind::Inside) {
            let (stop, out, path) = (stop.clone(), out.clone(), path.clone());
            pool::spawn(lane, move || {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let mut send = |found| send(&out, &path, Part::Inside(found));
                inside::inside(Path::new(&path), lane, &stop, &mut send);
            });
        }
        if want.has(Kind::Twins) {
            let stopped = stop.clone();
            job(
                lane,
                stop,
                out,
                &path,
                move |p| twins::twins(p, size, &stopped),
                Part::Twins,
            );
        }
    }
    if !pictures.is_empty() {
        let (stop, out) = (stop.clone(), out.clone());
        pool::spawn(lane, move || {
            if !stop.load(Ordering::Relaxed) {
                picture_sizes(&pictures, &stop, &out);
            }
        });
    }
    if !maybe_open.is_empty() {
        let (stop, out) = (stop.clone(), out.clone());
        pool::spawn(lane, move || {
            if !stop.load(Ordering::Relaxed) {
                locked_by(&maybe_open, lane, &stop, &out);
            }
        });
    }
}

/// Who has each of these files open. Windows looks through every open handle on the PC for each question, however
/// many files it is about (200 files: 1.6 s asked one by one, 32 ms asked together, measured), so they are asked
/// about together first: nobody having any of them open, the usual answer, is one question. Only when somebody has
/// one open is each asked about alone, to say whose it is.
fn locked_by(paths: &[String], lane: Lane, stop: &Arc<AtomicBool>, out: &Channel<Answer>) {
    if paths.len() > 1 && file::any_locked(&paths.iter().map(PathBuf::from).collect::<Vec<_>>()) == Some(false) {
        for path in paths {
            send(out, path, Part::LockedBy(Vec::new()));
        }
        return;
    }
    // Known limit: one open file among many has every one of them asked about alone. Halving the list and asking again
    // would be quicker, if selections with an open file in them turn out to be common.
    for path in paths {
        job(lane, stop, out, path, file::locked_by, Part::LockedBy);
    }
}

/// Whether the file's extension is a picture's.
fn is_picture(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()))
}

/// Sends one answer; a send that fails means the window is gone, and nobody is told.
fn send(out: &Channel<Answer>, path: &str, part: Part) {
    let _ = out.send(Answer {
        path: path.to_string(),
        part,
    });
}

/// One part of one path as a job: nothing when `stop` is set by the time it starts, nothing when `find` has no
/// answer.
fn job<T: Send + 'static>(
    lane: Lane,
    stop: &Arc<AtomicBool>,
    out: &Channel<Answer>,
    path: &str,
    find: impl FnOnce(&Path) -> Option<T> + Send + 'static,
    part: impl FnOnce(T) -> Part + Send + 'static,
) {
    let (stop, out, path) = (stop.clone(), out.clone(), path.to_string());
    pool::spawn(lane, move || {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(found) = find(Path::new(&path)) {
            send(&out, &path, part(found));
        }
    });
}

/// The pictures' sizes: headers read in bounded chunks through the I/O ring (keeping peak memory small and
/// checking `stop` between chunks), the size told from each, and the slower way for any that the ring or header
/// didn't give.
fn picture_sizes(paths: &[String], stop: &AtomicBool, out: &Channel<Answer>) {
    let mut ring_ok = true;
    for chunk in paths.chunks(64) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let got = if ring_ok {
            let asks: Vec<ring::Ask<'_>> = chunk
                .iter()
                .map(|path| ring::Ask {
                    path: Path::new(path),
                    slices: vec![(0, HEADER)],
                })
                .collect();
            let res = ring::read_many(&asks);
            if res.is_none() {
                ring_ok = false;
            }
            res
        } else {
            None
        };
        for (n, path) in chunk.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let bytes = got
                .as_ref()
                .and_then(|all| all.get(n))
                .and_then(|one| one.as_ref())
                .and_then(|one| one.slices.first());
            let size = bytes
                .and_then(|bytes| imagesize::blob_size(bytes).ok())
                .or_else(|| imagesize::size(path).ok());
            if let Some(size) = size
                && let (Ok(width), Ok(height)) = (u32::try_from(size.width), u32::try_from(size.height))
            {
                send(
                    out,
                    path,
                    Part::Media(Media {
                        width,
                        height,
                        seconds: 0.0,
                        frame_rate: 0,
                    }),
                );
            }
        }
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use glint_model::aware::Want;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    fn collector() -> (Channel<Answer>, Arc<Mutex<Vec<Answer>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let into = seen.clone();
        let channel = Channel::new(move |answer| {
            into.lock().unwrap_or_else(PoisonError::into_inner).push(answer);
            Ok(())
        });
        (channel, seen)
    }

    fn wait_for(seen: &Mutex<Vec<Answer>>, count: usize) -> Vec<Answer> {
        let start = Instant::now();
        // Long enough for the quiet lane on a busy machine: its threads run at background priority, and beside
        // every other test of the crate an answer has taken more than five seconds. It returns as soon as the
        // answers are in, so a healthy run waits no longer for it.
        while start.elapsed() < Duration::from_secs(30) {
            let now = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if now.len() >= count {
                return now;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-aware-probe-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn ask(path: &Path, want: Want) -> Ask {
        Ask {
            path: path.to_string_lossy().into_owned(),
            dir: false,
            size: 0,
            want,
        }
    }

    #[test]
    fn three_text_files_asked_for_their_lines_send_three_answers_and_none_when_stopped() {
        let dir = scratch("text");
        let paths: Vec<_> = (0..3).map(|n| dir.join(format!("{n}.txt"))).collect();
        for (n, path) in paths.iter().enumerate() {
            let _ = std::fs::write(path, "line\n".repeat(n + 1));
        }
        let want = Want::of(Kind::Text);
        let asks = || paths.iter().map(|p| ask(p, want)).collect::<Vec<_>>();

        let (out, seen) = collector();
        probe(asks(), Lane::Now, &Arc::new(AtomicBool::new(false)), &out);
        let got = wait_for(&seen, 3);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|a| matches!(a.part, Part::Text(_))));
        for (n, path) in paths.iter().enumerate() {
            let answer = got.iter().find(|a| a.path == path.to_string_lossy());
            let lines = answer.map(|a| match a.part {
                Part::Text(t) => t.lines,
                _ => 0,
            });
            assert_eq!(lines, Some(n as u64 + 1));
        }

        let (out, seen) = collector();
        probe(asks(), Lane::Now, &Arc::new(AtomicBool::new(true)), &out);
        std::thread::sleep(Duration::from_millis(200));
        assert!(seen.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_asked_who_has_them_open_are_asked_about_together_and_each_gets_its_answer() {
        let dir = scratch("open");
        let paths: Vec<_> = (0..3).map(|n| dir.join(format!("{n}.txt"))).collect();
        for path in &paths {
            let _ = std::fs::write(path, "x");
        }
        let want = Want::of(Kind::LockedBy);
        let (out, seen) = collector();
        probe(
            paths.iter().map(|p| ask(p, want)).collect(),
            Lane::Now,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        let got = wait_for(&seen, 3);
        assert_eq!(got.len(), 3, "{got:?}");
        for path in &paths {
            let own: Vec<_> = got.iter().filter(|a| a.path == path.to_string_lossy()).collect();
            assert_eq!(own.len(), 1);
            assert_eq!(
                own[0].part,
                Part::LockedBy(Vec::new()),
                "nobody has a file just written open"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_asked_for_its_media_says_its_size() {
        let dir = scratch("png");
        let path = dir.join("one.png");
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let Ok(mut writer) = encoder.write_header() else { return };
            assert!(writer.write_image_data(&[255, 0, 0, 255]).is_ok());
        }
        let _ = std::fs::write(&path, &bytes);
        let (out, seen) = collector();
        let want = Want::of(Kind::Media);
        probe(
            vec![ask(&path, want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        let got = wait_for(&seen, 1);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].part,
            Part::Media(Media {
                width: 1,
                height: 1,
                seconds: 0.0,
                frame_rate: 0
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_archive_asked_for_its_folder_says_whether_it_was_extracted() {
        let dir = scratch("extracted");
        let zip = dir.join("pack.zip");
        let _ = std::fs::write(&zip, b"PK");
        let want = Want::of(Kind::Extracted);
        let (out, seen) = collector();
        probe(
            vec![ask(&zip, want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        assert_eq!(wait_for(&seen, 1)[0].part, Part::Extracted(None));
        let _ = std::fs::create_dir_all(dir.join("pack"));
        let (out, seen) = collector();
        probe(
            vec![ask(&zip, want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        let folder = dir.join("pack").to_string_lossy().into_owned();
        assert_eq!(wait_for(&seen, 1)[0].part, Part::Extracted(Some(folder)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_asked_for_its_checksums_sends_them_and_a_stopped_or_missing_one_sends_none() {
        use glint_model::aware::{Algo, Sums, SumsWant};
        let dir = scratch("sums");
        let file = dir.join("abc.txt");
        let _ = std::fs::write(&file, b"abc");
        let want = Want::of_sums(SumsWant::of(Algo::Sha256).with(Algo::Blake3));
        let (out, seen) = collector();
        probe(
            vec![ask(&file, want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        let got = wait_for(&seen, 1);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].part,
            Part::Sums(Sums {
                sha256: Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into()),
                blake3: Some("6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85".into()),
                ..Sums::default()
            })
        );
        let (out, seen) = collector();
        probe(
            vec![ask(&file, want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(true)),
            &out,
        );
        probe(
            vec![ask(&dir.join("gone.txt"), want)],
            Lane::Quiet,
            &Arc::new(AtomicBool::new(false)),
            &out_none(),
        );
        std::thread::sleep(Duration::from_millis(200));
        assert!(seen.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn out_none() -> Channel<Answer> {
        collector().0
    }

    #[test]
    fn a_part_that_cannot_be_known_sends_nothing() {
        let dir = scratch("none");
        let path = dir.join("missing.png");
        let (out, seen) = collector();
        let want = Want::of(Kind::Media).with(Kind::Text).with(Kind::Origin);
        probe(
            vec![ask(&path, want)],
            Lane::Now,
            &Arc::new(AtomicBool::new(false)),
            &out,
        );
        std::thread::sleep(Duration::from_millis(300));
        assert!(seen.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
