//! The programs that a plugin starts, those that its `plugin.json` names, and what they say.

use super::fault::{Done, Fault, Stop};
use super::files::{PIECE, forgets};
use super::now::{self, Call, ask, ask_with, begin, within};
use super::run::{self, Later};
use serde_json::{Map, Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt;
use std::mem;
use std::rc::Rc;
use std::sync::Arc;

/// How much is kept of what a program says of its errors: the end of it.
const MOST_ERRORS: usize = 64 << 10;

/// A program ended with a code that says it failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exited {
    /// What it is called.
    pub program: String,
    /// The code that it ended with.
    pub code: i64,
    /// What it said of its errors: the end of that.
    pub errors: String,
    /// What it wrote, where somebody has waited for all of it.
    pub text: String,
}

impl fmt::Display for Exited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Some say in their output what went wrong.
        let said = [self.errors.trim(), self.text.trim()];
        let last = said
            .into_iter()
            .find(|said| !said.is_empty())
            .and_then(|said| said.lines().last());
        match last {
            Some(last) => write!(f, "{}: {last}", self.program),
            None => write!(f, "{} ended with the code {}", self.program, self.code),
        }
    }
}

/// What a program has said once it has ended well.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ran {
    /// The code that it ended with.
    pub code: i64,
    /// What it wrote.
    pub bytes: Vec<u8>,
    /// That as a text.
    pub text: String,
    /// What it said of its errors: the end of that.
    pub errors: String,
}

/// What a program gets to read while it runs, as somebody who answers what it says. All copies of it are for that one.
#[derive(Clone, Default)]
pub struct Words(Rc<Spoken>);

#[derive(Default)]
struct Spoken {
    /// What was said since the last time that some of it went.
    bytes: RefCell<Vec<u8>>,
    is_over: Cell<bool>,
    /// Whether nobody is there any more to hear it.
    is_gone: Cell<bool>,
    more: Later<()>,
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Words({} bytes wait)", self.0.bytes.borrow().len())
    }
}

impl Words {
    /// Nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The program gets these `bytes` after all that were said before. What is said in the meantime goes together.
    pub fn say(&self, bytes: &[u8]) {
        if !self.0.is_over.get() {
            self.0.bytes.borrow_mut().extend_from_slice(bytes);
            self.0.more.give(());
        }
    }

    /// That was all.
    pub fn end(&self) {
        self.0.is_over.set(true);
        self.0.more.give(());
    }

    /// What was said since the last time, once there is something. `None` after all of it.
    async fn next(&self) -> Option<Vec<u8>> {
        loop {
            let bytes = mem::take(&mut *self.0.bytes.borrow_mut());
            if !bytes.is_empty() {
                return Some(bytes);
            }
            if self.0.is_over.get() {
                return None;
            }
            self.0.more.clone().await;
        }
    }
}

/// What a program gets to read.
#[derive(Debug, Clone)]
enum Input {
    Whole(Arc<[u8]>),
    Words(Words),
}

/// A program that is to run: [`program`] begins it.
#[derive(Debug, Clone)]
pub struct Program {
    name: String,
    args: Vec<String>,
    folder: Option<String>,
    input: Option<Input>,
    env: Map<String, Json>,
    is_to_end: bool,
    codes: Vec<i64>,
    signal: Option<Stop>,
}

/// The program that `plugin.json` names so, with these `args`, each as it is.
pub fn program<A: Into<String>>(name: &str, args: impl IntoIterator<Item = A>) -> Program {
    Program {
        name: name.to_owned(),
        args: args.into_iter().map(Into::into).collect(),
        folder: None,
        input: None,
        env: Map::new(),
        is_to_end: false,
        codes: vec![0],
        signal: None,
    }
}

/// Whether a program that `plugin.json` names is on this PC.
///
/// # Errors
///
/// When it doesn't name that one.
pub async fn is_here(name: &str) -> Done<bool> {
    let said = ask("run.find", json!({ "program": name })).await?.answer;
    Ok(said.as_bool().unwrap_or(false))
}

impl Program {
    /// It runs in the folder with this path.
    #[must_use]
    pub fn within(mut self, folder: impl Into<String>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    /// It gets this to read.
    #[must_use]
    pub fn reads(mut self, input: impl Into<Arc<[u8]>>) -> Self {
        self.input = Some(Input::Whole(input.into()));
        self
    }

    /// It gets to read what somebody says to it while it runs.
    #[must_use]
    pub fn hears(mut self, words: &Words) -> Self {
        self.input = Some(Input::Words(words.clone()));
        self
    }

    /// It finds `value` as `key` in its environment.
    #[must_use]
    pub fn env(mut self, key: &str, value: impl Into<String>) -> Self {
        self.env.insert(key.to_owned(), Json::String(value.into()));
        self
    }

    /// It goes on to its end, though nobody waits for that any more.
    #[must_use]
    pub fn to_end(mut self) -> Self {
        self.is_to_end = true;
        self
    }

    /// These codes say that all went well, and not only 0.
    #[must_use]
    pub fn codes(mut self, codes: &[i64]) -> Self {
        self.codes = codes.to_vec();
        self
    }

    /// It ends when `signal` stops, and not only with the call that it is for.
    #[must_use]
    pub fn until(mut self, signal: Stop) -> Self {
        self.signal = Some(signal);
        self
    }

    /// Runs it, and waits for its end.
    ///
    /// # Errors
    ///
    /// When it can't be started, or [`Fault::Exited`] when it ended with another code than it should.
    pub async fn run(self) -> Done<Ran> {
        let mut running = self.start().await?;
        let mut bytes = Vec::new();
        while let Some(said) = running.said().await? {
            bytes.extend_from_slice(&said.out);
        }
        let text = text_of(&bytes).await?;
        let errors = running.ends_well(&text).await?;
        Ok(Ran {
            code: running.code.unwrap_or(0),
            bytes,
            text,
            errors,
        })
    }

    /// Starts it, for who reads what it says while it goes on.
    ///
    /// # Errors
    ///
    /// When it can't be started.
    pub async fn start(self) -> Done<Running> {
        let call = now::call().map(|call| (*call).clone()).unwrap_or_default();
        let signals: Vec<Stop> = call.signal.iter().chain(&self.signal).cloned().collect();
        let call = Call {
            signal: (!signals.is_empty()).then(|| Stop::any(&signals)),
            ..call
        };
        let mut about = Map::new();
        about.insert("program".into(), json!(self.name));
        about.insert("args".into(), json!(self.args));
        about.insert("input".into(), json!(self.input.is_some()));
        about.insert("toEnd".into(), json!(self.is_to_end));
        if let Some(folder) = &self.folder {
            about.insert("folder".into(), json!(folder));
        }
        if !self.env.is_empty() {
            about.insert("env".into(), Json::Object(self.env));
        }
        let begins = async move { begin("run.start", Json::Object(about), Arc::from([])).await };
        let run = within(call.clone(), begins).await?.answer;
        let words = match &self.input {
            Some(Input::Words(words)) => Some(words.clone()),
            _ => None,
        };
        if let Some(input) = self.input {
            // Meanwhile, or both would wait for each other. A program needn't read all there is.
            let run = run.clone();
            let feeds = within(call.clone(), feed(run, input));
            run::spawn(async move {
                let _ = feeds.await;
            });
        }
        Ok(Running {
            run: Some(run),
            words,
            call,
            name: self.name,
            codes: self.codes,
            code: None,
            errors: VecDeque::new(),
            out: Lines::default(),
            ready: VecDeque::new(),
        })
    }
}

/// Gives the program with the number `run` all of its `input`, and says then that this was all.
async fn feed(run: Json, input: Input) -> Done {
    let writes = async |bytes: &[u8]| -> Done {
        for piece in bytes.chunks(PIECE) {
            ask_with("run.write", json!({ "run": run }), Arc::from(piece)).await?;
        }
        Ok(())
    };
    match &input {
        Input::Whole(bytes) => writes(bytes).await?,
        Input::Words(words) => {
            while let Some(bytes) = words.next().await {
                writes(&bytes).await?;
            }
            if words.0.is_gone.get() {
                return Ok(());
            }
        }
    }
    ask("run.end", json!({ "run": run })).await.map(|_| ())
}

/// What a program has said since the last time.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Said {
    /// Its output.
    pub out: Vec<u8>,
    /// What it says of its errors.
    pub errors: Vec<u8>,
}

/// A program that runs. It ends when nobody has this any more.
pub struct Running {
    /// Its number, until it has ended.
    run: Option<Json>,
    /// What it hears while it runs.
    words: Option<Words>,
    call: Call,
    name: String,
    codes: Vec<i64>,
    code: Option<i64>,
    errors: VecDeque<u8>,
    out: Lines,
    ready: VecDeque<String>,
}

impl Running {
    /// What it says, as it comes, and `None` once it has ended, however it did.
    ///
    /// # Errors
    ///
    /// When nobody waits for it any more.
    pub async fn said(&mut self) -> Done<Option<Said>> {
        let Some(run) = self.run.clone() else { return Ok(None) };
        let reads = async move { ask("run.read", json!({ "run": run })).await };
        let answered = within(self.call.clone(), reads).await?;
        let out = answered.answer.get("out").and_then(Json::as_u64).unwrap_or(0);
        let out = usize::try_from(out).unwrap_or(usize::MAX).min(answered.bytes.len());
        let (out, errors) = answered.bytes.split_at(out);
        self.errors.extend(errors);
        let more = self.errors.len().saturating_sub(2 * MOST_ERRORS);
        self.errors.drain(..more);
        self.code = answered.answer.get("code").and_then(Json::as_i64);
        if self.code.is_some() {
            self.run = None;
        }
        Ok(Some(Said {
            out: out.to_vec(),
            errors: errors.to_vec(),
        }))
    }

    /// The next part of its output, and `None` once it has ended well.
    ///
    /// # Errors
    ///
    /// When nobody waits for it any more, or [`Fault::Exited`] when it failed.
    pub async fn part(&mut self) -> Done<Option<Vec<u8>>> {
        while let Some(said) = self.said().await? {
            if !said.out.is_empty() {
                return Ok(Some(said.out));
            }
        }
        self.ends_well("").await?;
        Ok(None)
    }

    /// The next line of its output, and `None` once it has ended well.
    ///
    /// # Errors
    ///
    /// As [`Self::part`].
    pub async fn line(&mut self) -> Done<Option<String>> {
        loop {
            if let Some(line) = self.ready.pop_front() {
                return Ok(Some(line));
            }
            if let Some(part) = self.part().await? {
                let whole = self.out.takes(&part);
                self.ready.extend(lines_in(&text_of(&whole).await?));
                continue;
            }
            let last = self.out.last();
            if last.is_empty() {
                return Ok(None);
            }
            let text = text_of(&last).await?;
            self.ready
                .push_back(text.strip_suffix('\r').unwrap_or(&text).to_owned());
        }
    }

    /// What it said of its errors, once it has ended with a code that says all went well. It wrote this `text`.
    ///
    /// # Errors
    ///
    /// [`Fault::Exited`] when it ended with another code.
    pub async fn ends_well(&mut self, text: &str) -> Done<String> {
        let all: &[u8] = self.errors.make_contiguous();
        // From a whole line on, where that isn't all.
        let cut = all.len().saturating_sub(MOST_ERRORS);
        let (_, kept) = all.split_at(cut);
        let line = if cut > 0 {
            kept.iter().position(|byte| *byte == b'\n').map_or(0, |at| at + 1)
        } else {
            0
        };
        let kept = kept.get(line..).unwrap_or_default().to_vec();
        let errors = text_of(&kept).await?;
        let code = self.code.unwrap_or(-1);
        if self.codes.contains(&code) {
            return Ok(errors);
        }
        Err(Fault::Exited(Box::new(Exited {
            program: self.name.clone(),
            code,
            errors,
            text: text.to_owned(),
        })))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(words) = &self.words {
            words.0.is_gone.set(true);
            words.0.bytes.take();
            words.end();
        }
        if let Some(run) = self.run.take() {
            forgets("run.stop", json!({ "run": run }));
        }
    }
}

/// The lines in what comes bit by bit.
#[derive(Default)]
struct Lines {
    /// What there is of one that hasn't ended yet.
    begun: Vec<u8>,
}

impl Lines {
    /// The lines that are whole with these `bytes`, each with its end.
    fn takes(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.begun.extend_from_slice(bytes);
        // Some write one line over another: a `\r` alone ends one too, once it is certain that no `\n` follows.
        let last = self.begun.len().saturating_sub(1);
        let end = self
            .begun
            .iter()
            .enumerate()
            .rposition(|(at, byte)| *byte == b'\n' || (*byte == b'\r' && at < last));
        let rest = self.begun.split_off(end.map_or(0, |end| end + 1));
        mem::replace(&mut self.begun, rest)
    }

    /// The last line, when nothing ended it.
    fn last(&mut self) -> Vec<u8> {
        mem::take(&mut self.begun)
    }
}

/// The lines of `text`, each of which has ended with `\n`, `\r\n` or `\r`.
fn lines_in(text: &str) -> Vec<String> {
    let one = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = one.split('\n').map(str::to_owned).collect();
    // After the last break there is nothing.
    lines.pop();
    lines
}

/// The text that a program wrote as `bytes`: in UTF-8, or else with the letters of Windows' console.
///
/// # Errors
///
/// When nobody waits for it any more.
async fn text_of(bytes: &[u8]) -> Done<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    // A picture or the like is no text at all, and whoever wants it takes the bytes.
    if bytes.len() > PIECE || bytes.contains(&0) {
        return Ok(String::from_utf8_lossy(bytes).into_owned());
    }
    let said = ask_with("run.text", json!({}), Arc::from(bytes)).await?.answer;
    Ok(said.as_str().unwrap_or_default().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_whole_once_nothing_can_follow_its_end() {
        let mut lines = Lines::default();
        let mut takes = |bytes: &[u8]| lines_in(&String::from_utf8_lossy(&lines.takes(bytes)));
        assert_eq!(takes(b"one\r\ntwo"), ["one"]);
        assert_eq!(takes(b" goes on\r"), [""; 0]);
        assert_eq!(takes(b"\nthree\rfour"), ["two goes on", "three"]);
        assert_eq!(takes(b""), [""; 0]);
        assert_eq!(takes(b"\r"), [""; 0]);
        assert_eq!(takes(b"five\n\n"), ["four", "five", ""]);
        assert_eq!(takes(b"six"), [""; 0]);
        assert_eq!(lines.last(), b"six");
    }

    #[test]
    fn a_program_that_failed_says_so_in_its_last_line() {
        let exited = |errors: &str, text: &str| Exited {
            program: "git".into(),
            code: 128,
            errors: errors.into(),
            text: text.into(),
        };
        assert_eq!(
            exited("warning: a\nfatal: no such branch\n", "x").to_string(),
            "git: fatal: no such branch"
        );
        assert_eq!(exited(" \n", "nothing to do\n").to_string(), "git: nothing to do");
        assert_eq!(exited("", "").to_string(), "git ended with the code 128");
    }
}
