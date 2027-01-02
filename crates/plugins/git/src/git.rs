//! Runs Git. Nothing that it does here waits for somebody at a terminal, and what goes wrong is said in plain words.

use glint_plugin::fault::Fault;
use glint_plugin::letters::trimmed;
use glint_plugin::programs::{Exited, Program, Ran, Running, program};
use glint_plugin::serve::Stay;
use glint_plugin::{run, say};
use std::collections::VecDeque;

/// Nobody sees the terminal that Git has here: neither it nor SSH may ask anything there, and no editor may open.
const ENVIRONMENT: [(&str, &str); 5] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("SSH_ASKPASS_REQUIRE", "force"),
    ("GIT_EDITOR", ":"),
    ("GIT_SEQUENCE_EDITOR", ":"),
    // Whoever only looks doesn't hinder a Git that the person runs at the same time.
    ("GIT_OPTIONAL_LOCKS", "0"),
];

/// For answers that code reads. Names and messages are in UTF-8 then, whatever the person has set, and a `*` in a name
/// stands for nothing else.
const PLAIN: [&str; 10] = [
    "--no-pager",
    "--literal-pathspecs",
    "-c",
    "color.ui=false",
    "-c",
    "core.quotepath=false",
    "-c",
    "i18n.commitencoding=utf-8",
    "-c",
    "i18n.logoutputencoding=utf-8",
];

/// The codes with which Git ends when it went well, when it refuses something, and when it can't do it.
const ENDS: [i64; 4] = [0, 1, 128, 255];

/// Arguments with which Git reads the paths from its input. There can be more of them than Windows takes as arguments.
pub const FROM_INPUT: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

/// So many paths fit into the arguments of a command, for which Windows has 32,767 characters.
const AT_ONCE: usize = 100;

/// Why Git did nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// It ended with a code that says so. This is the reason, for the person.
    Ended(String),
    /// Something else was in its way.
    Fault(Fault),
}

/// What comes of something that Git does.
pub type Came<T = ()> = Result<T, Trouble>;

impl From<Fault> for Trouble {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<Trouble> for Fault {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Ended(why) => Self::Said(why),
            Trouble::Fault(fault) => fault,
        }
    }
}

/// A command of Git's in a folder.
#[derive(Debug, Clone)]
pub struct Git {
    folder: String,
    args: Vec<String>,
    input: Option<Vec<u8>>,
    env: Vec<(&'static str, String)>,
    codes: Vec<i64>,
}

/// A command with these arguments, each as it is.
pub fn git<A: AsRef<str>>(folder: &str, args: impl IntoIterator<Item = A>) -> Git {
    Git {
        folder: folder.to_owned(),
        args: args.into_iter().map(|arg| arg.as_ref().to_owned()).collect(),
        input: None,
        env: Vec::new(),
        codes: vec![0],
    }
}

/// A question, whose answer code reads.
pub fn ask<A: AsRef<str>>(folder: &str, args: impl IntoIterator<Item = A>) -> Git {
    let mut asked = git(folder, PLAIN);
    asked.args.extend(args.into_iter().map(|arg| arg.as_ref().to_owned()));
    asked
}

impl Git {
    /// It gets more arguments behind those that it has.
    #[must_use]
    pub fn and<A: AsRef<str>>(mut self, args: impl IntoIterator<Item = A>) -> Self {
        self.args.extend(args.into_iter().map(|arg| arg.as_ref().to_owned()));
        self
    }

    /// It gets this to read.
    #[must_use]
    pub fn reads(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// It finds `value` as `key` in its environment.
    #[must_use]
    pub fn env(mut self, key: &'static str, value: &str) -> Self {
        self.env.push((key, value.to_owned()));
        self
    }

    /// It works with this index, if it isn't the repository's own.
    #[must_use]
    pub fn index(self, index: Option<&str>) -> Self {
        match index {
            Some(index) => self.env("GIT_INDEX_FILE", index),
            None => self,
        }
    }

    /// These codes say that all went well, and not only 0.
    #[must_use]
    pub fn codes(mut self, codes: &[i64]) -> Self {
        self.codes = codes.to_vec();
        self
    }

    fn program(self) -> Program {
        let mut asked = program("git", self.args).within(self.folder).codes(&self.codes);
        for (key, value) in ENVIRONMENT {
            asked = asked.env(key, value);
        }
        for (key, value) in self.env {
            asked = asked.env(key, value);
        }
        match self.input {
            Some(input) => asked.reads(input),
            None => asked,
        }
    }

    /// Does it, and waits for its end.
    pub async fn run(self) -> Came<Ran> {
        match self.program().run().await {
            Ok(ran) => Ok(ran),
            Err(fault) => Err(explained(fault).await),
        }
    }

    /// What it answers.
    pub async fn text(self) -> Came<String> {
        Ok(self.run().await?.text)
    }

    /// The words that it answers with a NUL behind each.
    pub async fn words(self) -> Came<Vec<String>> {
        let text = self.text().await?;
        Ok(text.split('\0').map(str::to_owned).collect())
    }

    /// What it answers, as it comes. `longest` is for how many milliseconds.
    pub async fn stream(self, longest: Option<f64>) -> Came<Stream> {
        let end = longest.map(|longest| run::now() + longest);
        match self.program().start().await {
            Ok(running) => Ok(Stream { running, end }),
            Err(fault) => Err(explained(fault).await),
        }
    }

    /// The parts of a long answer as they come. A NUL ends each of them.
    pub async fn parts(self, longest: Option<f64>) -> Came<Parts> {
        Ok(Parts {
            stream: self.stream(longest).await?,
            begun: Vec::new(),
            ready: VecDeque::new(),
        })
    }

    /// Has Git do something that it may refuse, for a reason that the person has to read: what it said then, and nothing
    /// when it went well. What hooks say is among it.
    pub async fn attempt(self) -> Came<Option<String>> {
        let Ran { code, text, errors, .. } = self.codes(&ENDS).run().await?;
        Ok((code != 0).then(|| reason_in(&errors, &text)))
    }
}

/// What Git said when it refused something.
fn reason_in(errors: &str, text: &str) -> String {
    match [trimmed(errors), trimmed(text)]
        .into_iter()
        .find(|said| !said.is_empty())
    {
        Some(said) => said.to_owned(),
        None => say!("It gave no reason"),
    }
}

/// The names of files that Git answers to a question about `paths`, for a command that reads none from its input.
pub async fn ask_about(asked: Git, paths: &[String]) -> Came<Vec<String>> {
    let mut names = Vec::new();
    for some in paths.chunks(AT_ONCE) {
        let answer = asked.clone().and(["--"]).and(some).text().await?;
        names.extend(answer.split('\0').filter(|name| !name.is_empty()).map(str::to_owned));
    }
    Ok(names)
}

/// What Git answers, as it comes. It ends when nobody has this any more.
pub struct Stream {
    running: Running,
    /// When nobody waits for more of it. A Git that goes far back can be silent for longer than that.
    end: Option<f64>,
}

impl Stream {
    /// The next part, until there is none.
    pub async fn next(&mut self) -> Came<Option<Vec<u8>>> {
        let part = match self.end {
            None => self.running.part().await,
            Some(end) => {
                let late = async {
                    run::sleep((end - run::now()).max(0.0)).await;
                    Ok(None)
                };
                run::first_of(self.running.part(), late).await
            }
        };
        match part {
            Ok(part) => Ok(part),
            Err(fault) => Err(explained(fault).await),
        }
    }
}

/// The parts of a long answer.
pub struct Parts {
    stream: Stream,
    /// What there is of one that hasn't ended yet.
    begun: Vec<u8>,
    ready: VecDeque<String>,
}

impl Parts {
    /// The next one, until there is none. What nothing ends isn't one.
    pub async fn next(&mut self) -> Came<Option<String>> {
        loop {
            if let Some(part) = self.ready.pop_front() {
                return Ok(Some(part));
            }
            let Some(bytes) = self.stream.next().await? else {
                return Ok(None);
            };
            let mut pieces = bytes.split(|byte| *byte == 0);
            self.begun.extend_from_slice(pieces.next().unwrap_or_default());
            for piece in pieces {
                let whole = std::mem::replace(&mut self.begun, piece.to_vec());
                self.ready.push_back(String::from_utf8_lossy(&whole).into_owned());
            }
        }
    }
}

/// As [`Git::attempt`], for what takes long, and says how far it is. Git writes that among its errors, which would come only
/// at the end. So this has Git run itself in a shell that puts both into its output.
pub async fn attempt_aloud(stay: &Stay, folder: &str, args: &[&str]) -> Came<Option<String>> {
    let aloud = git(folder, ["-c", "alias.aloud=!git 2>&1", "aloud"]).and(args);
    let mut running = match aloud.program().start().await {
        Ok(running) => running,
        Err(fault) => return Err(explained(fault).await),
    };
    let mut said: Vec<String> = Vec::new();
    loop {
        match running.line().await {
            Ok(Some(line)) => match far_in(&line) {
                Some((what, done, of)) => stay.progress(Some((done, of)), Some(what)).await?,
                None => said.push(line),
            },
            Ok(None) => return Ok(None),
            Err(Fault::Exited(_)) => return Ok(Some(reason_in(&said.join("\n"), ""))),
            Err(fault) => return Err(explained(fault).await),
        }
    }
}

/// How far Git is with what: "remote: Counting objects:  45% (9/20)".
fn far_in(line: &str) -> Option<(&str, f64, f64)> {
    let far_behind = |line: &'_ str, at: usize| {
        let rest = line.get(at + 1..)?;
        let digits = |text: &str| text.len() - text.trim_start_matches(|digit: char| digit.is_ascii_digit()).len();
        let number = rest.trim_start_matches(' ');
        let rest = number.get(digits(number)..)?.strip_prefix("% (")?;
        let (done, rest) = rest.split_at(digits(rest));
        let rest = rest.strip_prefix('/')?;
        let (of, rest) = rest.split_at(digits(rest));
        let has_all = number.len() < line.get(at + 1..)?.len() && digits(number) > 0 && rest.starts_with(')');
        if has_all {
            Some((done.parse().ok()?, of.parse().ok()?))
        } else {
            None
        }
    };
    let found_in = |line: &'_ str| {
        let places = line.char_indices().rev().filter(|(at, sign)| *sign == ':' && *at > 0);
        places.into_iter().find_map(|(at, _)| Some((at, far_behind(line, at)?)))
    };
    let whole = line.strip_prefix("remote: ").into_iter().chain([line]);
    whole.into_iter().find_map(|line| {
        let (at, (done, of)) = found_in(line)?;
        Some((line.get(..at)?, done, of))
    })
}

/// A `fault` of a program as the person can read it.
async fn explained(fault: Fault) -> Trouble {
    match fault {
        Fault::Exited(exited) => Trouble::Ended(reason(&exited)),
        Fault::Stopped => Trouble::Fault(Fault::Stopped),
        fault => {
            let is_there = program("git", ["--version"]).run().await.is_ok();
            Trouble::Fault(if is_there {
                fault
            } else {
                Fault::said(say!("Git isn't on this PC. Get it from git-scm.com"))
            })
        }
    }
}

/// Why Git failed, in a sentence.
fn reason(Exited { code, errors, .. }: &Exited) -> String {
    let lines = || errors.split('\n').map(|line| line.trim_end_matches('\r'));
    let trust = |line: &str| {
        const COMMAND: &str = "git config --global --add safe.directory ";
        let at = line.find(COMMAND)?;
        line.get(at..)
            .filter(|command| command.len() > COMMAND.len())
            .map(str::to_owned)
    };
    if let Some(command) = lines().find_map(trust) {
        return say!(
            "Git doesn't trust this folder, as it belongs to another account. If you do, run: {command}",
            command = command
        );
    }
    if errors.contains("not a git repository") {
        return say!("This is in no Git repository");
    }
    if let Some(path) = lines().find_map(lock_in) {
        return say!(
            "Another Git is at work in this repository. Try again when it is done. If there is none, delete “{path}”",
            path = path
        );
    }
    if errors.contains("git config --global user.email") {
        return say!(
            "Git doesn't know your name and address yet. Tell it in a terminal: {name}, and then {address}",
            name = "git config --global user.name \"Anna Berg\"",
            address = "git config --global user.email anna@example.com"
        );
    }
    // It didn't understand the arguments.
    if *code == 129 {
        return say!("This Git is too old. Get a new one from git-scm.com");
    }
    let after = |line: &'_ str| {
        let said = line.strip_prefix("fatal: ").or_else(|| line.strip_prefix("error: "))?;
        (!said.is_empty()).then(|| said.to_owned())
    };
    let said = lines().find_map(after);
    let last = || trimmed(errors).rsplit('\n').next().unwrap_or_default().to_owned();
    let said = said.unwrap_or_else(last);
    if said.is_empty() {
        return say!("Git ended with the code {code}", code = code.to_string());
    }
    said
}

/// The file between quotes in a line that keeps others from changing something.
fn lock_in(line: &str) -> Option<&str> {
    let begin = line.find('\'')? + 1;
    let rest = line.get(begin..)?;
    let end = rest.rfind(".lock'").filter(|end| *end > 0)?;
    rest.get(..end + ".lock".len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_says_how_far_it_is() {
        for (line, far) in [
            (
                "remote: Counting objects:  45% (9/20)",
                Some(("Counting objects", 9.0, 20.0)),
            ),
            (
                "Receiving objects: 100% (20/20), 3.1 KiB | 1.00 MiB/s, done.",
                Some(("Receiving objects", 20.0, 20.0)),
            ),
            ("remote: Enumerating objects: 20, done.", None),
            ("a: b:  7% (1/14)", Some(("a: b", 1.0, 14.0))),
            ("Counting: 5% (1/x)", None),
            ("Counting:5% (1/2)", None),
            (": 5% (1/2)", None),
            ("To D:/server.git", None),
        ] {
            assert_eq!(far_in(line), far, "{line}");
        }
    }

    #[test]
    fn the_reason_is_a_sentence() {
        let said = |code: i64, errors: &str| {
            reason(&Exited {
                program: "git".into(),
                code,
                errors: errors.into(),
                text: String::new(),
            })
        };
        let trust = "fatal: detected dubious ownership in repository at 'D:/a'\nTo add an exception for this directory, call:\n\n\tgit config --global --add safe.directory D:/a\n";
        assert!(said(128, trust).ends_with("run: git config --global --add safe.directory D:/a"));
        assert_eq!(
            said(
                128,
                "fatal: not a git repository (or any of the parent directories): .git\n"
            ),
            "This is in no Git repository"
        );
        let lock =
            "fatal: Unable to create 'D:/a's/.git/index.lock': File exists.\n\nAnother git process seems to be running";
        assert!(said(128, lock).ends_with("delete “D:/a's/.git/index.lock”"));
        assert!(said(129, "error: unknown option `x'\nusage: git").contains("too old"));
        assert_eq!(
            said(1, "warning: a\nerror: pathspec 'b' did not match\n"),
            "pathspec 'b' did not match"
        );
        assert_eq!(said(1, "one\ntwo\n"), "two");
        assert_eq!(said(3, " \n"), "Git ended with the code 3");
        let who = "*** Please tell me who you are.\n\nRun\n\n  git config --global user.email \"you@example.com\"\n";
        assert!(said(128, who).starts_with("Git doesn't know your name"));
    }
}
