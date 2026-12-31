//! A line to Everything: its pipe, opened so that the program behind it can't act as the person who asks, and never
//! waited on without a limit.

use super::Failure;
use super::wire::{self, Ask, Bytes, Found, HEAD, Hit, Property, Unread};
use glint_win::CallError;
use glint_win::pipes::server_of;
use glint_win::process::{image_path, session};
use glint_win::security::{has_medium_integrity, owner_of, user_sid};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::time::{sleep, timeout};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, WIN32_ERROR};

/// How long Everything may take.
#[derive(Clone, Copy, Debug)]
pub(super) struct Patience {
    /// Until there is a place on the pipe, while others have them all. It makes a new one at once.
    pub(super) place: Duration,
    /// For the answer to a small question, and for the way there.
    pub(super) answer: Duration,
    /// For the next piece of a search's answer. The first one comes once it has looked through all names.
    pub(super) piece: Duration,
}

const PATIENCE: Patience = Patience {
    place: Duration::from_millis(500),
    answer: Duration::from_secs(3),
    piece: Duration::from_secs(10),
};

/// The longest message that is read, and the most of an answer that waits to be understood.
const MOST: usize = 16 << 20;
/// How much of a message is read at once.
const STEP: usize = 64 << 10;

/// The accounts besides the person's own that Everything can run as: Windows itself and the administrators.
const TRUSTED: [&str; 2] = ["S-1-5-18", "S-1-5-32-544"];

/// The instance that the test versions of 1.5 run as.
const ALPHA: &str = " (1.5a)";

/// Where Everything is to be found, and how long it is waited for.
#[derive(Clone, Debug)]
pub(super) struct Door {
    pipes: Vec<String>,
    patience: Patience,
}

impl Door {
    /// The pipes of the Everything that runs for this person: the one of their session first.
    pub(super) fn of_this_session() -> Self {
        const PIPE: &str = r"\\.\PIPE\Everything IPC";
        let own = session().map(|session| format!("{PIPE} Session {session}"));
        let pipes = own.into_iter().chain([PIPE.to_owned()]);
        Self {
            pipes: pipes
                .flat_map(|pipe| [pipe.clone(), format!("{pipe}{ALPHA}")])
                .collect(),
            patience: PATIENCE,
        }
    }

    /// The pipe called `name` alone.
    #[cfg(test)]
    pub(super) fn at(name: &str, patience: Patience) -> Self {
        Self {
            pipes: vec![name.to_owned()],
            patience,
        }
    }

    /// Opens the first pipe there is.
    ///
    /// # Errors
    ///
    /// [`Failure::Away`] when there is none, and what the first one that there is fails with.
    pub(super) async fn open(&self) -> Result<Line, Failure> {
        for name in &self.pipes {
            match Line::open(name, self.patience).await {
                Err(Failure::Away) => {}
                other => return other,
            }
        }
        Err(Failure::Away)
    }
}

/// An open line to Everything. One question is asked at a time.
#[derive(Debug)]
pub(super) struct Line {
    pipe: NamedPipeClient,
    patience: Patience,
}

impl Line {
    /// Opens the pipe called `name`. Windows tells the program behind it who asks, and doesn't let it act as them (which is
    /// what tokio opens a pipe with).
    ///
    /// # Errors
    ///
    /// [`Failure::Away`] when there is no such pipe, [`Failure::NoAccess`] when this person may not open it,
    /// [`Failure::Stranger`] when it belongs to somebody else, and [`Failure::Silent`] when no place on it gets free.
    async fn open(name: &str, patience: Patience) -> Result<Self, Failure> {
        let began = Instant::now();
        let pipe = loop {
            let error = match ClientOptions::new().open(name) {
                Ok(pipe) => break pipe,
                Err(error) => error,
            };
            match error.raw_os_error().map(|code| WIN32_ERROR(code.cast_unsigned())) {
                Some(ERROR_FILE_NOT_FOUND) => return Err(Failure::Away),
                Some(ERROR_ACCESS_DENIED) => return Err(Failure::NoAccess),
                Some(ERROR_PIPE_BUSY) if began.elapsed() < patience.place => sleep(Duration::from_millis(20)).await,
                Some(ERROR_PIPE_BUSY) => return Err(Failure::Silent),
                _ => return Err(Failure::Broken(error)),
            }
        };
        let whose = |error: CallError| Failure::Broken(windows::core::Error::from(error).into());
        let owner = owner_of(&pipe).map_err(whose)?;
        let is_own = TRUSTED.contains(&owner.as_str()) || owner == user_sid().map_err(whose)?;
        if !is_own || !has_medium_integrity(&pipe).map_err(whose)? {
            return Err(Failure::Stranger);
        }
        Ok(Self { pipe, patience })
    }

    /// The program at the other end, if Windows says which it is.
    pub(super) fn program(&self) -> Option<PathBuf> {
        image_path(server_of(&self.pipe).ok()?)
    }

    /// Asks `ask` about `data`.
    ///
    /// # Errors
    ///
    /// When Everything doesn't take it in time, or is gone.
    async fn send(&mut self, ask: Ask, data: &[u8]) -> Result<(), Failure> {
        let message = wire::message(ask, data).ok_or(Failure::Garbled)?;
        timeout(self.patience.answer, self.pipe.write_all(&message))
            .await
            .map_err(|_| Failure::Silent)?
            .map_err(Failure::Broken)
    }

    /// Reads the next message of an answer to the end of `into`. Whether it is the last one.
    ///
    /// # Errors
    ///
    /// [`Failure::Refused`] when it is a refusal, [`Failure::Garbled`] when it is too long, and as [`Line::send`].
    async fn receive(&mut self, into: &mut Vec<u8>, patience: Duration) -> Result<bool, Failure> {
        let mut head = [0; HEAD];
        self.fill(&mut head, patience).await?;
        let (code, length) = wire::head(head);
        let mut left = length as usize;
        if left > MOST - into.len().min(MOST) {
            return Err(Failure::Garbled);
        }
        while left > 0 {
            let (start, step) = (into.len(), left.min(STEP));
            into.resize(start + step, 0);
            self.fill(into.get_mut(start..).unwrap_or_default(), patience).await?;
            left -= step;
        }
        match code {
            wire::MORE => Ok(false),
            wire::DONE => Ok(true),
            code => Err(Failure::Refused(code)),
        }
    }

    /// Fills `buffer` with what comes.
    ///
    /// # Errors
    ///
    /// When it doesn't come in time, or Everything is gone.
    async fn fill(&mut self, buffer: &mut [u8], patience: Duration) -> Result<(), Failure> {
        timeout(patience, self.pipe.read_exact(buffer))
            .await
            .map_err(|_| Failure::Silent)?
            .map(|_| ())
            .map_err(Failure::Broken)
    }

    /// The whole answer to a small question. `None` when Everything doesn't know what it was asked about.
    ///
    /// # Errors
    ///
    /// As [`Line::send`] and [`Line::receive`].
    async fn ask(&mut self, ask: Ask, data: &[u8]) -> Result<Option<Vec<u8>>, Failure> {
        self.send(ask, data).await?;
        let mut answer = Vec::new();
        loop {
            match self.receive(&mut answer, self.patience.answer).await {
                Ok(true) => return Ok(Some(answer)),
                Ok(false) => {}
                Err(Failure::Refused(wire::NOT_FOUND)) => return Ok(None),
                Err(failure) => return Err(failure),
            }
        }
    }

    /// The number that answers `ask`, asked about `data`. `None` when Everything doesn't know.
    ///
    /// # Errors
    ///
    /// As [`Line::ask`], and [`Failure::Garbled`] when the answer isn't a number.
    pub(super) async fn number(&mut self, ask: Ask, data: &[u8]) -> Result<Option<u32>, Failure> {
        let Some(answer) = self.ask(ask, data).await? else {
            return Ok(None);
        };
        let bytes = <[u8; 4]>::try_from(answer).map_err(|_| Failure::Garbled)?;
        Ok(Some(u32::from_le_bytes(bytes)).filter(|&number| number != u32::MAX))
    }

    /// Whether Everything has `property` of every file in its index, so that it needn't read the disk for it.
    ///
    /// # Errors
    ///
    /// As [`Line::number`].
    pub(super) async fn has(&mut self, property: Property) -> Result<bool, Failure> {
        let data = (property as u32).to_le_bytes();
        Ok(self
            .number(Ask::IsIndexed, &data)
            .await?
            .is_some_and(|answer| answer != 0))
    }

    /// The size of the folder at `path`, if Everything knows it.
    ///
    /// # Errors
    ///
    /// As [`Line::number`].
    pub(super) async fn size_of(&mut self, path: &str) -> Result<Option<u64>, Failure> {
        for path in ways_to_write(path) {
            if let Some(answer) = self.ask(Ask::FolderSize, path.as_bytes()).await? {
                let bytes = <[u8; 8]>::try_from(answer).map_err(|_| Failure::Garbled)?;
                let size = u64::from_le_bytes(bytes);
                if size != u64::MAX {
                    return Ok(Some(size));
                }
            }
        }
        Ok(None)
    }

    /// The attributes that Everything has of what is at `path`. `None` when it knows nothing there.
    ///
    /// # Errors
    ///
    /// As [`Line::number`].
    pub(super) async fn attributes_of(&mut self, path: &str) -> Result<Option<u32>, Failure> {
        for path in ways_to_write(path) {
            let attributes = self.number(Ask::Attributes, path.as_bytes()).await?;
            if attributes.is_some() {
                return Ok(attributes);
            }
        }
        Ok(None)
    }

    /// Searches for `text`, as Everything reads one. Of each result it says the `properties`.
    ///
    /// # Errors
    ///
    /// As [`Line::send`].
    pub(super) async fn search(mut self, text: &str, properties: Vec<Property>) -> Result<Results, Failure> {
        self.send(Ask::Search, &wire::search(text, &properties)).await?;
        Ok(Results {
            line: self,
            properties,
            found: None,
            unread: Vec::new(),
            is_all: false,
        })
    }
}

/// `path` as Everything may have it: a drive with the separator behind it, and without.
fn ways_to_write(path: &str) -> impl Iterator<Item = &str> {
    let bare = path.trim_end_matches('\\');
    let is_drive = bare.len() == 2 && bare.ends_with(':');
    let whole = (is_drive && path.len() > bare.len()).then_some(path);
    [Some(bare), whole].into_iter().flatten()
}

/// The answer to a search as it comes.
#[derive(Debug)]
pub(super) struct Results {
    line: Line,
    properties: Vec<Property>,
    /// What the results say, and how many are to come. `None` until the head of the answer is there.
    found: Option<(Found, u64)>,
    /// What has come and isn't understood yet: the beginning of the next result.
    unread: Vec<u8>,
    /// The last message of the answer has come.
    is_all: bool,
}

impl Results {
    /// The next results. `None` after the last ones.
    ///
    /// # Errors
    ///
    /// When Everything stops in the middle, or says something that isn't an answer.
    pub(super) async fn next(&mut self) -> Result<Option<Vec<Hit>>, Failure> {
        loop {
            if matches!(self.found, Some((_, 0))) {
                return Ok(None);
            }
            if self.is_all {
                // There were to be more.
                return Err(Failure::Garbled);
            }
            let patience = self.line.patience.piece;
            self.is_all = self.line.receive(&mut self.unread, patience).await?;
            let hits = self.read()?;
            if !hits.is_empty() {
                return Ok(Some(hits));
            }
        }
    }

    /// Understands as much as has come.
    ///
    /// # Errors
    ///
    /// [`Failure::Garbled`] when it isn't an answer to what was asked.
    fn read(&mut self) -> Result<Vec<Hit>, Failure> {
        let mut bytes = Bytes(&self.unread);
        let mut hits = Vec::new();
        loop {
            // What is only there in part stays for the next time.
            let mut ahead = bytes;
            let read = match &mut self.found {
                Some((_, 0)) => break,
                Some((found, left)) => found.next(&mut ahead).map(|hit| {
                    hits.push(hit);
                    *left -= 1;
                }),
                None => Found::read(&mut ahead, &self.properties).map(|found| {
                    let count = found.count;
                    self.found = Some((found, count));
                }),
            };
            match read {
                Ok(()) => bytes = ahead,
                Err(Unread::Short) => break,
                Err(Unread::Wrong) => return Err(Failure::Garbled),
            }
        }
        let understood = self.unread.len() - bytes.0.len();
        self.unread.drain(..understood);
        Ok(hits)
    }
}
