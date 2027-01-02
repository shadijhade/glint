//! What the tests have in common: a window with made-up videos, and an ffmpeg that only notes what it is told.

use crate::plugin;
use glint_plugin::js;
use glint_plugin::test::{Page, Played, Started, Window};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;

/// What the plugin may do, as its `plugin.json` says it.
pub(crate) fn may() -> Json {
    json!([{ "run": ["ffmpeg", "ffprobe"] }, { "read": "chosen" }, { "write": "beside" }])
}

/// A picture and a sound, as ffprobe tells of them.
pub(crate) fn picture() -> Json {
    json!({
        "codec_type": "video",
        "codec_name": "h264",
        "width": 1920,
        "height": 1080,
        "pix_fmt": "yuv420p",
        "avg_frame_rate": "30/1",
    })
}

/// See [`picture`].
pub(crate) fn sound() -> Json {
    json!({
        "codec_type": "audio",
        "codec_name": "aac",
        "channels": 2,
        "sample_rate": "48000",
        "bit_rate": "192000",
    })
}

/// What ffprobe says of a made-up file that is so long. That is what stands in the file.
pub(crate) fn film(streams: &[Json], seconds: f64) -> Json {
    let streams = streams.iter().enumerate().map(|(index, stream)| {
        let mut stream = stream.clone();
        stream["index"] = json!(index);
        stream
    });
    json!({
        "streams": streams.collect::<Json>(),
        "chapters": [],
        "format": { "format_name": "mov,mp4,m4a,3gp,3g2,mj2", "duration": js::text(seconds), "start_time": "0" },
    })
}

/// What comes of it when ffmpeg is to write a file.
#[derive(Clone)]
pub(crate) enum Comes {
    /// A file of so many seconds.
    Seconds(f64),
    /// Nothing, and it says why.
    Fault(&'static str),
}

/// A window with Media Desk.
pub(crate) struct Desk {
    /// The window.
    pub(crate) window: Window,
    /// All that ffmpeg was told to write: the arguments of each time.
    pub(crate) asked: Rc<RefCell<Vec<Vec<String>>>>,
    /// The seconds at which videos have a key frame. Without any, ffprobe fails to list them.
    pub(crate) keys: Rc<RefCell<Vec<u32>>>,
}

impl Desk {
    /// One with these files. `comes` says what comes of each new one.
    pub(crate) fn with(files: &[(&str, Json)], comes: impl Fn(&[String]) -> Comes + 'static) -> Self {
        let window = Window::open(plugin(), &may(), json!({}));
        for (path, file) in files {
            let text = file.as_str().map_or_else(|| file.to_string(), str::to_owned);
            window.around.files.borrow_mut().add(path, text.as_str());
        }
        let (asked, keys) = (
            Rc::<RefCell<Vec<Vec<String>>>>::default(),
            Rc::new(RefCell::new(vec![0])),
        );
        let (notes, lists) = (Rc::clone(&asked), Rc::clone(&keys));
        let mut programs = window.around.programs.borrow_mut();
        programs.add("ffprobe", move |Started { args, .. }, files| {
            if args.iter().any(|arg| arg == "-version") {
                return "ffprobe version 9.1".into();
            }
            let text = files.borrow().text(args.last().expect("a file"));
            let keys = lists.borrow();
            let is_list = args.iter().any(|arg| arg == "-read_intervals");
            if !text.starts_with('{') || (is_list && keys.is_empty()) {
                return fault("Invalid data found when processing input");
            }
            if !is_list {
                return (&*text).into();
            }
            let from = value_of(args, "-read_intervals")
                .split('%')
                .next()
                .map_or(0.0, js::number);
            let first = keys.iter().rev().find(|key| f64::from(**key) <= from).copied();
            let lines = (first.unwrap_or(0)..60).map(|second| {
                let sign = if keys.contains(&second) { "K__" } else { "___" };
                format!("{second}.000000,{second}.000000,{sign}\n")
            });
            (&*lines.collect::<String>()).into()
        });
        programs.add("ffmpeg", move |Started { args, .. }, files| {
            let has = |word: &str| args.iter().any(|arg| arg == word);
            if has("-version") {
                return "ffmpeg version 9.1".into();
            }
            if has("lavfi") {
                let works = has("libx264") || has("libx265");
                return if works { "".into() } else { fault("Unknown encoder") };
            }
            notes.borrow_mut().push(args.clone());
            let seconds = match comes(args) {
                Comes::Seconds(seconds) => seconds,
                Comes::Fault(why) => return fault(why),
            };
            let path = args.last().expect("a file");
            if path.contains('\\') {
                let made = film(&[picture(), sound()], seconds).to_string();
                files.borrow_mut().writes(path, made.as_bytes());
            }
            let micros = js::text(seconds * 1e6);
            (&*format!(
                "out_time_us=N/A\nspeed=N/A\nprogress=continue\nout_time_us={micros}\nspeed=  30x\ntotal_size=1000\nprogress=end\n"
            ))
                .into()
        });
        drop(programs);
        Self { window, asked, keys }
    }

    /// The paths of the files that there are.
    pub(crate) fn paths(&self) -> Vec<String> {
        let paths = self.window.around.files.borrow().paths().into_iter();
        paths.filter(|path| path.contains('.')).collect()
    }
}

fn fault(why: &str) -> Played {
    Played {
        errors: why.as_bytes().to_vec(),
        code: 1,
        ..Played::default()
    }
}

/// What stands behind the option of this `name`.
pub(crate) fn value_of<'a>(args: &'a [String], name: &str) -> &'a str {
    let at = args.iter().position(|arg| arg == name);
    at.and_then(|at| args.get(at + 1)).map_or("", String::as_str)
}

/// The rows of the table with this number on a page.
pub(crate) fn rows(page: &Page, number: usize) -> Vec<Json> {
    let tables = page.blocks().into_iter().filter(|block| block["table"].is_object());
    let table = tables.into_iter().nth(number);
    table
        .map(|block| block["table"]["rows"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default()
}
