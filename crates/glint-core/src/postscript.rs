//! EPS drawings, drawn by stet: a PostScript interpreter in Rust, an optional tool that is installed when somebody asks
//! for it. Without it an EPS file shows the small picture that may be saved in it, as the drawing itself is a program
//! that only an interpreter can run.
//!
//! Such a program can come from anywhere, do anything PostScript can and never end. So stet runs it in a process of its
//! own, where it reaches no file but stet's own and the PC's fonts (`--safer`), starts no other program, has a limit on
//! the memory it takes, and is stopped after a while, when nobody waits for the drawing any more, or with Glint.

use crate::proc;
use crate::thumbs::{self, Pixels, decoded_png};
use crate::tools;
use glint_model::num::{nearest_f64, saturating_u32};
use glint_win::job_objects::Job;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Once;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub(crate) mod file;

/// The tool that draws, by its id in [`tools::TOOLS`].
pub const TOOL: &str = "stet";

/// How often a drawing under way is looked at: whether it is done, and whether somebody still waits for it.
const LOOK: Duration = Duration::from_millis(10);
/// The longest side of a page that stet takes without being told to, in points.
const LARGEST_PAGE: f64 = 14_400.0;
/// The most pixels on the long side of the small picture in a file.
const SMALL: u32 = 1600;
/// How old a picture is that was left behind by a Glint that was ended while it was drawn.
const LEFT_BEHIND: Duration = Duration::from_hours(1);

/// Whether stet is on this PC.
#[must_use]
pub fn is_installed() -> bool {
    tools::get(TOOL).is_some_and(|tool| proc::locate(tool.exe).is_some())
}

/// Why there is no picture of a drawing.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// stet isn't installed.
    #[error(transparent)]
    Tool(#[from] tools::Error),
    /// The file couldn't be read, or stet not started.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// Windows couldn't hold stet to its limits, or read what it drew.
    #[error(transparent)]
    Windows(#[from] windows::core::Error),
    /// The drawing is broken, or asks for more than it may have.
    #[error("stet couldn't draw it")]
    Failed,
    /// It took longer than it may.
    #[error("stet took too long to draw it")]
    TooSlow,
    /// Nobody waits for it any more.
    #[error("{}", crate::cancel::CANCELLED)]
    Stopped,
}

/// What drawing may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    threads: usize,
    time: Duration,
    /// How much memory stet's process may have, in bytes.
    memory: usize,
}

impl Limits {
    /// For one of many thumbnails.
    pub const THUMBNAIL: Self = Self {
        threads: 1,
        time: Duration::from_secs(10),
        memory: 1 << 30,
    };
    /// For the one drawing that is looked at.
    pub const PREVIEW: Self = Self {
        threads: 4,
        time: Duration::from_secs(30),
        memory: 2 << 30,
    };
}

/// An EPS drawing that stet can draw at any size.
#[derive(Clone, Debug)]
pub struct Drawing {
    path: PathBuf,
    /// How wide and high it is, in points.
    size: (f64, f64),
}

impl Drawing {
    /// The drawing at `path`.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.to_path_buf(),
            size: file::size(&mut File::open(path)?)?,
        })
    }

    /// How wide and high it is, in points: 72 of them are an inch.
    #[must_use]
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// The small picture of it that may be saved in its file, which is what there is to show when stet can't draw it.
    #[must_use]
    pub fn small(&self) -> Option<Pixels> {
        thumbs::postscript(&self.path, SMALL).ok()
    }

    /// The drawing with `side` pixels on its long side. This waits for stet, for as long as `wanted` says that somebody
    /// waits for the drawing.
    ///
    /// # Errors
    ///
    /// When stet isn't installed, can't draw it within `limits`, or was stopped.
    pub fn fitted(&self, side: u32, limits: Limits, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
        self.drawn(nearest_f64(side) / self.longest(), limits, wanted)
    }

    /// The drawing with `scale` pixels to each of its points. This waits for stet, for as long as `wanted` says that
    /// somebody waits for the drawing.
    ///
    /// # Errors
    ///
    /// When stet isn't installed, can't draw it within `limits`, or was stopped.
    pub fn drawn(&self, scale: f64, limits: Limits, wanted: impl Fn() -> bool) -> Result<Pixels, Error> {
        self.drawn_by(tools::command(TOOL)?, &folder()?, scale, limits, wanted)
    }

    /// [`Self::drawn`], by the program `stet` at work in `folder`.
    ///
    /// # Errors
    ///
    /// When it can't draw it within `limits`, or was stopped.
    fn drawn_by(
        &self,
        mut stet: Command,
        folder: &Path,
        scale: f64,
        limits: Limits,
        wanted: impl Fn() -> bool,
    ) -> Result<Pixels, Error> {
        // stet keeps a list of the PC's fonts below this, which takes it a moment to make.
        stet.env("HOME", folder).args(self.arguments(scale, limits));
        let png = run(stet, folder, &self.path, limits, wanted)?;
        // It has as many pixels as were asked for, give or take one, unless the drawing is on another page than it says.
        let most = saturating_u32((self.longest() * scale).round()).saturating_add(1);
        Ok(decoded_png(&png, most)?)
    }

    fn longest(&self) -> f64 {
        self.size.0.max(self.size.1)
    }

    /// What stet is told, but for the two files.
    fn arguments(&self, scale: f64, limits: Limits) -> Vec<OsString> {
        let Limits { threads, memory, .. } = limits;
        let words = [
            ["--device", "png"].map(String::from),
            ["--pages", "1"].map(String::from),
            ["--dpi".to_owned(), (scale * 72.0).to_string()],
            [
                "--max-page-size".to_owned(),
                self.longest().max(LARGEST_PAGE).to_string(),
            ],
            ["--threads".to_owned(), threads.to_string()],
            // In megabytes, and half of the memory: what the drawing's program keeps, where running out is an error.
            ["--max-vm".to_owned(), ((memory / 2) >> 20).to_string()],
        ];
        let words = words.into_iter().flatten().map(OsString::from);
        std::iter::once("--safer".into()).chain(words).collect()
    }
}

/// Where stet works: each picture it draws is written here, and goes once it is read.
///
/// # Errors
///
/// When the folder can't be made.
fn folder() -> io::Result<PathBuf> {
    // Once in this process, as another Glint's pictures may be here too.
    static SWEPT: Once = Once::new();
    let folder = crate::host::PathResolver.temp_dir().join("eps");
    fs::create_dir_all(&folder)?;
    SWEPT.call_once(|| sweep(&folder, LEFT_BEHIND));
    Ok(folder)
}

/// Removes the pictures in `folder` that are older than `age`.
fn sweep(folder: &Path, age: Duration) {
    let Ok(files) = fs::read_dir(folder) else { return };
    for file in files.flatten().filter(|file| is_picture(&file.path())) {
        let written = file.metadata().and_then(|meta| meta.modified());
        let old = written.is_ok_and(|written| written.elapsed().is_ok_and(|since| since >= age));
        if old {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "png")
}

/// A file that goes when this is dropped.
struct Passing(PathBuf);

impl Drop for Passing {
    fn drop(&mut self) {
        // Nothing was drawn when it isn't there. One that can't be removed goes with the next start's sweep.
        let _ = fs::remove_file(&self.0);
    }
}

/// Runs `program` in `folder` with the name of the PNG it is to write there (after `-o`) and then `file`, until it ends,
/// its time is up or `wanted` says no: the PNG.
///
/// # Errors
///
/// When it can't be started or held to its `limits`, was stopped, or ended without the picture.
fn run(
    mut program: Command,
    folder: &Path,
    file: &Path,
    limits: Limits,
    wanted: impl Fn() -> bool,
) -> Result<Vec<u8>, Error> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    // Process-wide, for no two of a process's pictures to have one name.
    static DRAWN: AtomicU32 = AtomicU32::new(0);
    if !wanted() {
        return Err(Error::Stopped);
    }
    // A name alone, as stet reads a `%` in what comes after `-o` as the place for a page's number.
    let name = format!("{}-{}.png", std::process::id(), DRAWN.fetch_add(1, Ordering::Relaxed));
    let picture = Passing(folder.join(&name));
    let mut child = program
        .arg("-o")
        .arg(name)
        .arg(file)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()?;
    let held = Job::limited(limits.memory).and_then(|job| job.assign(&child).map(|()| job));
    let ended = match held {
        // The job ends with this, and what is still in it too.
        Ok(_job) => wait(&mut child, limits.time, wanted),
        Err(error) => Err(windows::core::Error::from(error).into()),
    };
    if ended.is_err() {
        // Until it has ended it holds the picture's file.
        let _ = child.kill();
        let _ = child.wait();
    }
    ended?;
    fs::read(&picture.0).map_err(|_| Error::Failed)
}

/// Waits until `child` ends, which is to be within `time` and while `wanted` says so.
///
/// # Errors
///
/// When it ended with an error, or didn't end by then.
fn wait(child: &mut Child, time: Duration, wanted: impl Fn() -> bool) -> Result<(), Error> {
    let until = Instant::now() + time;
    loop {
        match child.try_wait()? {
            Some(ended) if ended.success() => return Ok(()),
            Some(_) => return Err(Error::Failed),
            None if !wanted() => return Err(Error::Stopped),
            None if Instant::now() >= until => return Err(Error::TooSlow),
            None => std::thread::sleep(LOOK),
        }
    }
}

#[cfg(test)]
mod tests;
