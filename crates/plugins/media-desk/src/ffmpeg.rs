//! Runs ffmpeg and ffprobe, and says what went wrong with them in plain words.

use glint_plugin::fault::{Done, Fault};
use glint_plugin::letters::trimmed;
use glint_plugin::programs::program;
use glint_plugin::talk::Going;
use glint_plugin::{js, run, say, sentence};
use std::rc::Rc;

/// What ffmpeg gets each time: it asks nothing, writes how far it is, and says nothing else but what goes wrong.
const ALWAYS: [&str; 8] = [
    "-nostdin",
    "-hide_banner",
    "-loglevel",
    "error",
    "-y",
    "-progress",
    "pipe:1",
    "-nostats",
];

/// What ffmpeg is told of one stream, by the names of its options and in the order of these.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options(Vec<(&'static str, String)>);

impl Options {
    /// It is copied as it is.
    #[must_use]
    pub fn copy() -> Self {
        Self::default().with("c", "copy")
    }

    /// With this `value` for the option that is called `name`. What it had before, it has no more.
    #[must_use]
    #[expect(clippy::needless_pass_by_value, reason = "a number or a word stands there as it is")]
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        let value = value.to_string();
        match self.0.iter_mut().find(|(known, _)| *known == name) {
            Some((_, had)) => *had = value,
            None => self.0.push((name, value)),
        }
        self
    }

    /// With all of `others` too.
    #[must_use]
    pub fn and(self, others: Self) -> Self {
        let Self(others) = others;
        others
            .into_iter()
            .fold(self, |all, (name, value)| all.with(name, value))
    }

    /// The value of the option that is called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        let found = self.0.iter().find(|(known, _)| *known == name);
        found.map(|(_, value)| &**value)
    }

    /// Whether it is only copied.
    #[must_use]
    pub fn is_copy(&self) -> bool {
        self.get("c") == Some("copy")
    }

    /// The arguments that say so of the stream of the new file that ffmpeg knows by such a `name` as "a:0".
    #[must_use]
    pub fn args(&self, name: &str) -> Vec<String> {
        let args = self.0.iter();
        args.flat_map(|(option, value)| [format!("-{option}:{name}"), value.clone()])
            .collect()
    }
}

/// Texts of their own of `args`.
#[must_use]
pub fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

/// What ffmpeg is to do: its arguments but for the file that it writes, and what it reads besides other files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Command {
    /// All arguments but the last one.
    pub args: Vec<String>,
    /// What it reads from its standard input.
    pub input: Option<String>,
}

impl Command {
    /// One with only these arguments.
    #[must_use]
    pub const fn of(args: Vec<String>) -> Self {
        Self { args, input: None }
    }
}

/// Hears how many seconds of a new file are done, and how many of them ffmpeg does in one second.
pub type Tell = Rc<dyn Fn(f64, f64) -> Going<Done>>;

/// Nobody hears it.
#[must_use]
pub fn untold() -> Tell {
    Rc::new(|_, _| Box::pin(async { Ok(()) }))
}

/// Which ffmpeg there is.
///
/// # Errors
///
/// When there is none.
pub async fn version_of_ffmpeg() -> Done<String> {
    let said = program("ffmpeg", ["-version"]).run().await?;
    Ok(said.text.lines().next().unwrap_or_default().to_owned())
}

/// Makes sure that ffmpeg is there.
///
/// # Errors
///
/// When it isn't: how the person gets it.
pub async fn need_ffmpeg() -> Done {
    let (encodes, probes) = run::both(version_of_ffmpeg(), program("ffprobe", ["-version"]).run()).await;
    match encodes.and(probes) {
        Err(Fault::Said(_) | Fault::Refused(_)) => Err(Fault::said(say!(
            "This needs ffmpeg. Glint's Settings have it under Tools, with one click"
        ))),
        other => other.map(|_| ()),
    }
}

/// Has ffmpeg write the file at `path`, and gives how many bytes it has.
///
/// # Errors
///
/// [`Fault::Exited`] when ffmpeg can't.
pub async fn make(path: &str, command: Command, tell: &Tell) -> Done<f64> {
    let args = owned(&ALWAYS).into_iter().chain(command.args);
    // The AV1 encoder says much about itself, unless it is told not to.
    let mut program = program("ffmpeg", args.chain([path.to_owned()])).env("SVT_LOG", "1");
    if let Some(input) = command.input {
        program = program.reads(input.into_bytes());
    }
    let mut running = program.start().await?;
    let (mut bytes, mut seconds, mut speed) = (f64::NAN, f64::NAN, f64::NAN);
    while let Some(line) = running.line().await? {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim_start_matches(' ').split(' ').next().unwrap_or_default();
        match name {
            "total_size" => bytes = js::number(value),
            "out_time_us" => seconds = js::number(value) / 1e6,
            "speed" => speed = js::number(value.strip_suffix('x').unwrap_or(value)),
            // Each time it says how far it is, this comes last. At first it doesn't know that yet.
            "progress" if seconds >= 0.0 => tell(seconds, speed).await?,
            _ => {}
        }
    }
    Ok(bytes)
}

/// What is wrong with a file that ffmpeg can't read, or that has no length.
pub const BROKEN: &str = sentence!("It is broken, or only a part of it is there, as after a download that was cut off");

/// What ffmpeg says, and what that means.
const FAULTS: [(&str, &str); 3] = [
    ("No space left", sentence!("There is no room left on the drive")),
    ("Invalid data found", BROKEN),
    ("Permission denied", sentence!("Windows doesn't let anybody open it")),
];

/// What went wrong with a file, in words for the person.
///
/// # Errors
///
/// When the person has stopped it, or something is wrong in the plugin: that goes on its way.
pub fn reason_of(fault: Fault) -> Done<String> {
    match fault {
        Fault::Exited(exited) => {
            let known = FAULTS.iter().find(|(said, _)| exited.errors.contains(said));
            Ok(match known {
                Some((_, meant)) => say!(meant),
                None => say!("ffmpeg can't do it: {why}", why = first_line(&exited.errors)),
            })
        }
        Fault::Said(why) | Fault::Refused(why) => Ok(why),
        fault => Err(fault),
    }
}

/// The same `fault`, in words for the person where there are some.
#[must_use]
pub fn in_plain_words(fault: Fault) -> Fault {
    reason_of(fault).map_or_else(|fault| fault, Fault::Said)
}

/// The first thing that went wrong, from which all else comes, without what says it: `[mp4 @ 0000020c5a533f40]`.
fn first_line(errors: &str) -> &str {
    let mut line = trimmed(errors).lines().next().unwrap_or_default();
    while let Some((_, rest)) = line.strip_prefix('[').and_then(|line| line.split_once(']')) {
        line = rest.trim_start_matches(' ');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_that_is_said_again_keeps_its_place() {
        let options = Options::copy()
            .with("b", 5)
            .and(Options::default().with("c", "aac").with("q", 0.5));
        assert_eq!(options.args("a:1"), ["-c:a:1", "aac", "-b:a:1", "5", "-q:a:1", "0.5"]);
        assert!(!options.is_copy() && Options::copy().is_copy());
    }

    #[test]
    fn who_says_it_is_no_part_of_what_went_wrong() {
        for (errors, line) in [
            ("[mp4 @ 0a1b] [x] It rains\r\nThen more", "It rains"),
            ("\n  [a]   [b]c] d\n", "c] d"),
            ("[never closed", "[never closed"),
            ("", ""),
        ] {
            assert_eq!(first_line(errors), line);
        }
    }
}
