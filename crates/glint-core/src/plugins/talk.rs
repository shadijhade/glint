//! The conversation with the process of a plugin's code (`glint_model::plugins::wire`): who waits for which answer, and
//! what goes out one after another.

use crate::host::async_runtime::{block_on, spawn, spawn_blocking};
use crate::named_thread;
use glint_model::plugins::ask::{Ask, Word};
use glint_model::plugins::wire::{Failure, Message, NoMessage, Said};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::fmt::Display;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};

/// How many things that the code asks for are worked at at once.
const MOST_WORKED: usize = 8;

/// How much room there is for what the code asks for and has no answer to yet, in pieces of [`PIECE`] bytes. What it asks
/// for once that is taken waits in the pipe, so that a plugin can't have Glint hold more. A message has room in it: one
/// has 72 MB at most.
const ROOM: usize = 2_048;
const PIECE: usize = 64 << 10;

/// What was asked for, and the bytes that come with it.
pub(super) type Answer = (Json, Arc<[u8]>);

/// How something that the code asks for is done.
pub(super) enum Doing {
    /// By work on a thread that may block. [`MOST_WORKED`] are done at once.
    Work(Box<dyn FnOnce() -> Result<Answer, Failure> + Send>),
    /// By waiting for something, which holds up nobody else.
    Wait(Pin<Box<dyn Future<Output = Result<Answer, Failure>> + Send>>),
}

impl Doing {
    pub(super) fn work(work: impl FnOnce() -> Result<Answer, Failure> + Send + 'static) -> Self {
        Self::Work(Box::new(work))
    }

    pub(super) fn wait(wait: impl Future<Output = Result<Answer, Failure>> + Send + 'static) -> Self {
        Self::Wait(Box::pin(wait))
    }

    /// The answer is there already.
    pub(super) fn done(answer: Result<Answer, Failure>) -> Self {
        Self::wait(async { answer })
    }
}

/// An answer without bytes.
pub(super) fn just(json: Json) -> Answer {
    (json, Arc::from([]))
}

/// The answer when there is nothing to say.
pub(super) fn nothing() -> Answer {
    just(Json::Null)
}

/// That something went wrong in Glint itself.
pub(super) fn broken(error: impl Display) -> Failure {
    Failure::Broken(error.to_string())
}

/// What comes of `work`, which takes its time, on a thread for that.
///
/// # Errors
///
/// Its own, or when it panics.
pub(super) async fn worked<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    spawn_blocking(work).await.map_err(broken)?
}

/// Why the code gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NoAnswer {
    /// For the reason it says.
    Failed(Failure),
    /// Its process ended.
    Ended,
}

/// Whoever looks after what the code asks and tells.
pub(super) trait Hears: Send + Sync + 'static {
    /// How what the code asks for is done. On the thread that reads, so this may not block.
    fn asked(self: Arc<Self>, ask: Ask, bytes: Arc<[u8]>) -> Doing;

    /// Hears what the code tells. On the thread that reads, so this may not block.
    fn told(self: Arc<Self>, word: Word, bytes: Arc<[u8]>);

    /// Something the code told is none of the words there are.
    fn misheard(&self, why: &Failure);

    /// The conversation is over: the code's process ended, or what came from it was no message.
    fn ended(self: Arc<Self>, how: Result<(), NoMessage>);
}

/// A conversation. The threads of its pipes end with the process that holds the other ends.
#[derive(Debug)]
pub(super) struct Talk {
    /// The number of Glint's last call.
    last: AtomicU64,
    /// `None` once the process has ended.
    open: Mutex<Option<Open>>,
}

/// What there is for as long as the process may answer.
#[derive(Debug)]
struct Open {
    out: mpsc::Sender<Out>,
    /// Those that wait for the answer to a call, by its number.
    waiting: HashMap<u64, oneshot::Sender<Result<Answer, Failure>>>,
}

/// What is to be written.
#[derive(Debug)]
struct Out {
    message: Message,
    /// The room and the turn of what it answers. Held until it is written, so that code that doesn't read its answers
    /// isn't given more.
    _held: Vec<OwnedSemaphorePermit>,
}

/// Counts the bytes that are read through it.
struct Counted<R> {
    from: R,
    count: usize,
}

impl Talk {
    /// Talks to the code over its standard input, `to`.
    pub(super) fn to(mut to: impl Write + Send + 'static) -> Arc<Self> {
        let (out, waiting) = mpsc::channel::<Out>();
        named_thread("plugin-writer", move || {
            for Out { message, _held } in waiting {
                if message.write(&mut to).is_err() {
                    break;
                }
            }
        });
        let open = Open {
            out,
            waiting: HashMap::new(),
        };
        Arc::new(Self {
            last: AtomicU64::new(0),
            open: Mutex::new(Some(open)),
        })
    }

    /// Listens to the code's standard output, `from`, for as long as there is any.
    pub(super) fn hear(self: &Arc<Self>, from: impl Read + Send + 'static, hears: Arc<dyn Hears>) {
        let this = self.clone();
        named_thread("plugin-reader", move || {
            let how = this.listen(BufReader::new(from), &hears);
            // First, so that whoever waits for an answer finds out why there is none.
            hears.ended(how);
            *this.open() = None;
        });
    }

    /// Reads what the code says for as long as it says something.
    ///
    /// # Errors
    ///
    /// When what came is no message.
    fn listen(self: &Arc<Self>, from: impl BufRead, hears: &Arc<dyn Hears>) -> Result<(), NoMessage> {
        let mut from = Counted { from, count: 0 };
        Message::begin(&mut from)?;
        let (room, turns) = (Arc::new(Semaphore::new(ROOM)), Arc::new(Semaphore::new(MOST_WORKED)));
        loop {
            from.count = 0;
            let Some(Message { said, bytes }) = Message::read(&mut from)? else {
                return Ok(());
            };
            match said {
                Said::Answer { id, answer } => {
                    // Whoever asked may have gone on meanwhile.
                    if let Some(waiting) = self.waiting(id) {
                        let _ = waiting.send(answer.map(|json| (json, bytes)));
                    }
                }
                Said::Tell { method, params } => match Word::read(&method, params) {
                    Ok(word) => hears.clone().told(word, bytes),
                    Err(why) => hears.misheard(&why),
                },
                Said::Call { id, method, params } => {
                    let pieces = u32::try_from(from.count / PIECE).unwrap_or(u32::MAX) + 1;
                    let room = block_on(room.clone().acquire_many_owned(pieces));
                    let doing = match Ask::read(&method, params) {
                        Ok(ask) => hears.clone().asked(ask, bytes),
                        Err(why) => Doing::done(Err(why)),
                    };
                    drop(spawn(self.clone().answer(id, doing, turns.clone(), room.ok())));
                }
            }
        }
    }

    /// Answers the call `id` of the code's with what comes of `doing`, for which there is `room`.
    async fn answer(self: Arc<Self>, id: u64, doing: Doing, turns: Arc<Semaphore>, room: Option<OwnedSemaphorePermit>) {
        let (answer, turn) = match doing {
            Doing::Work(work) => {
                let turn = turns.acquire_owned().await.ok();
                (spawn_blocking(work).await, turn)
            }
            // On its own, so that a fault of Glint's in it is an answer too.
            Doing::Wait(wait) => (spawn(wait).await, None),
        };
        let answer = answer.unwrap_or_else(|error| Err(Failure::Broken(error.to_string())));
        let (answer, bytes) = match answer {
            Ok((json, bytes)) => (Ok(json), bytes),
            Err(failure) => (Err(failure), Arc::from([])),
        };
        let held = room.into_iter().chain(turn).collect();
        self.send(Message::with_bytes(Said::Answer { id, answer }, bytes), held);
    }

    /// Tells the code something.
    pub(super) fn tell(&self, method: &str, params: Json) {
        let method = method.to_owned();
        self.send(Message::new(Said::Tell { method, params }), Vec::new());
    }

    /// A number for the next call, which no other has.
    pub(super) fn number(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Asks the code for something, as the call `id` ([`Self::number`]). That goes out at once, before anybody waits for
    /// the answer, so the code hears things in the order in which they are asked. When nobody waits any more, it is told
    /// so.
    ///
    /// # Errors
    ///
    /// When it says that it can't, or its process ends first.
    pub(super) fn call(
        self: &Arc<Self>,
        id: u64,
        method: &str,
        params: Json,
    ) -> impl Future<Output = Result<Answer, NoAnswer>> + Send + 'static + use<> {
        let (answer, answered) = oneshot::channel();
        // Once the process has ended, there is nobody to keep this, and so no answer.
        if let Some(open) = &mut *self.open() {
            open.waiting.insert(id, answer);
        }
        let asked = Asked { talk: self.clone(), id };
        let method = method.to_owned();
        self.send(Message::new(Said::Call { id, method, params }), Vec::new());
        async move {
            let _asked = asked;
            match answered.await {
                Ok(answer) => answer.map_err(NoAnswer::Failed),
                Err(_) => Err(NoAnswer::Ended),
            }
        }
    }

    /// Takes back the call `id`, when it isn't answered yet: whoever waits hears that it is cancelled, and so does the
    /// code.
    pub(super) fn take_back(&self, id: u64) {
        if let Some(waiting) = self.waiting(id) {
            let _ = waiting.send(Err(Failure::Cancelled));
            self.tell("cancel", json!({ "id": id }));
        }
    }

    fn send(&self, message: Message, held: Vec<OwnedSemaphorePermit>) {
        if let Some(open) = &*self.open() {
            // There is nobody to read it once the process has ended, and the reader says so.
            let _ = open.out.send(Out { message, _held: held });
        }
    }

    /// Whoever waits for the answer to the call `id`. They are gone with this.
    fn waiting(&self, id: u64) -> Option<oneshot::Sender<Result<Answer, Failure>>> {
        self.open().as_mut()?.waiting.remove(&id)
    }

    fn open(&self) -> MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<R: BufRead> Read for Counted<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(bytes)?;
        self.count += read;
        Ok(read)
    }
}

impl<R: BufRead> BufRead for Counted<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.from.fill_buf()
    }

    fn consume(&mut self, bytes: usize) {
        self.count += bytes;
        self.from.consume(bytes);
    }
}

/// A call that somebody waits for.
struct Asked {
    talk: Arc<Talk>,
    id: u64,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.talk.take_back(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::plugins::ask::FileAsk;
    use glint_model::plugins::wire::GREETING;
    use std::io::{PipeReader, PipeWriter, pipe};
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    /// The process at the other end, which the test plays.
    struct Code {
        from: BufReader<PipeReader>,
        to: PipeWriter,
    }

    impl Code {
        fn hears(&mut self) -> Option<Message> {
            Message::read(&mut self.from).expect("a message")
        }

        fn says(&mut self, message: Message) {
            message.write(&mut self.to).expect("Glint reads");
        }
    }

    /// Answers what is asked with the path in it, and remembers what is told.
    #[derive(Default)]
    struct Notes {
        told: Mutex<Vec<Word>>,
        misheard: Mutex<Vec<Failure>>,
        ended: Mutex<Option<bool>>,
        asking: AtomicUsize,
        most_asking: AtomicUsize,
    }

    impl Hears for Notes {
        fn asked(self: Arc<Self>, ask: Ask, bytes: Arc<[u8]>) -> Doing {
            let is_waiting = matches!(&ask, Ask::File(FileAsk::Stat { path }) if path.ends_with("waits"));
            let answer = move || match ask {
                Ask::File(FileAsk::Stat { path }) if path.starts_with("panics") => panic!("a fault of Glint's"),
                Ask::File(FileAsk::Stat { path }) => Ok((json!(path), bytes)),
                _ => Err(Failure::Refused("read".into())),
            };
            if is_waiting {
                return Doing::wait(async { answer() });
            }
            Doing::work(move || {
                let asking = self.asking.fetch_add(1, Ordering::SeqCst) + 1;
                self.most_asking.fetch_max(asking, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(5));
                self.asking.fetch_sub(1, Ordering::SeqCst);
                answer()
            })
        }

        fn told(self: Arc<Self>, word: Word, _: Arc<[u8]>) {
            self.told.lock().expect("notes").push(word);
        }

        fn misheard(&self, why: &Failure) {
            self.misheard.lock().expect("notes").push(why.clone());
        }

        fn ended(self: Arc<Self>, how: Result<(), NoMessage>) {
            *self.ended.lock().expect("notes") = Some(how.is_ok());
        }
    }

    /// A conversation, whose other side the test plays.
    fn talk() -> (Arc<Talk>, Code, Arc<Notes>) {
        let (from, code_writes) = pipe().expect("a pipe");
        let (code_reads, to) = pipe().expect("a pipe");
        let (talk, notes) = (Talk::to(to), Arc::new(Notes::default()));
        talk.hear(from, notes.clone());
        let mut code = Code {
            from: BufReader::new(code_reads),
            to: code_writes,
        };
        writeln!(code.to, "{GREETING}").expect("Glint reads");
        (talk, code, notes)
    }

    fn answer(id: u64, answer: Result<Json, Failure>) -> Message {
        Message::new(Said::Answer { id, answer })
    }

    fn call(id: u64, method: &str, params: Json) -> Message {
        let method = method.to_owned();
        Message::new(Said::Call { id, method, params })
    }

    /// Asks the code for `method` from a task of its own.
    fn ask(talk: &Arc<Talk>, method: &'static str) -> crate::host::async_runtime::JoinHandle<Result<Answer, NoAnswer>> {
        let (talk, id) = (talk.clone(), talk.number());
        spawn(async move { talk.call(id, method, json!(null)).await })
    }

    #[test]
    fn each_call_gets_its_own_answer_in_whatever_order_they_come() {
        let (talk, mut code, _) = talk();
        let (first, second) = (ask(&talk, "first"), ask(&talk, "second"));
        let mut calls = HashMap::new();
        for _ in 0..2 {
            let Some(Said::Call { id, method, .. }) = code.hears().map(|message| message.said) else {
                panic!("no call")
            };
            calls.insert(method, id);
        }
        code.says(answer(calls["second"], Err(Failure::Said("No tables".into()))));
        code.says(answer(calls["first"], Ok(json!(1))));
        assert_eq!(block_on(first).expect("it ran"), Ok((json!(1), Arc::from([]))));
        let said = NoAnswer::Failed(Failure::Said("No tables".into()));
        assert_eq!(block_on(second).expect("it ran"), Err(said));
    }

    #[test]
    fn what_is_asked_first_is_heard_first_whoever_waits_first() {
        let (talk, mut code, _) = talk();
        let (first, second) = (talk.number(), talk.number());
        let start = talk.call(first, "start", json!(null));
        let place = talk.call(second, "place", json!(null));
        // Nobody waits for either yet.
        assert_eq!(code.hears(), Some(call(first, "start", json!(null))));
        assert_eq!(code.hears(), Some(call(second, "place", json!(null))));
        // Nor will anybody for this one.
        drop(place);
        let taken_back = Said::Tell {
            method: "cancel".into(),
            params: json!({ "id": second }),
        };
        assert_eq!(code.hears(), Some(Message::new(taken_back)));
        code.says(answer(first, Ok(json!(1))));
        assert_eq!(block_on(start), Ok((json!(1), Arc::from([]))));
    }

    #[test]
    fn whoever_waits_is_told_when_the_process_ends() {
        let (talk, mut code, notes) = talk();
        let asked = ask(&talk, "first");
        assert!(code.hears().is_some());
        drop(code);
        assert_eq!(block_on(asked).expect("it ran"), Err(NoAnswer::Ended));
        assert_eq!(block_on(ask(&talk, "second")).expect("it ran"), Err(NoAnswer::Ended));
        while notes.ended.lock().expect("notes").is_none() {
            std::thread::yield_now();
        }
        assert_eq!(*notes.ended.lock().expect("notes"), Some(true));
    }

    #[test]
    fn a_line_that_is_no_message_ends_the_conversation() {
        let (talk, mut code, notes) = talk();
        let asked = ask(&talk, "first");
        code.to.write_all(b"Hello\n").expect("Glint reads");
        assert_eq!(block_on(asked).expect("it ran"), Err(NoAnswer::Ended));
        while notes.ended.lock().expect("notes").is_none() {
            std::thread::yield_now();
        }
        assert_eq!(*notes.ended.lock().expect("notes"), Some(false));
    }

    #[test]
    fn a_call_that_nobody_waits_for_is_taken_back() {
        let (talk, mut code, _) = talk();
        let id = talk.number();
        let waited = block_on(async {
            tokio::time::timeout(Duration::from_millis(20), talk.call(id, "slow", json!(null))).await
        });
        assert!(waited.is_err());
        assert_eq!(code.hears(), Some(call(id, "slow", json!(null))));
        let taken_back = Said::Tell {
            method: "cancel".into(),
            params: json!({ "id": id }),
        };
        assert_eq!(code.hears(), Some(Message::new(taken_back)));
        // An answer that comes all the same is for nobody, and the next call isn't mixed up with it.
        code.says(answer(id, Ok(json!("late"))));
        let next = ask(&talk, "next");
        assert!(code.hears().is_some());
        code.says(answer(id + 1, Ok(json!("in time"))));
        assert_eq!(block_on(next).expect("it ran"), Ok((json!("in time"), Arc::from([]))));
    }

    #[test]
    fn whoever_waits_for_a_call_that_is_taken_back_hears_so() {
        let (talk, mut code, _) = talk();
        let id = talk.number();
        let waiting = {
            let talk = talk.clone();
            spawn(async move { talk.call(id, "slow", json!(null)).await })
        };
        assert!(code.hears().is_some());
        talk.take_back(id);
        assert_eq!(
            block_on(waiting).expect("it ran"),
            Err(NoAnswer::Failed(Failure::Cancelled))
        );
        let taken_back = Said::Tell {
            method: "cancel".into(),
            params: json!({ "id": id }),
        };
        assert_eq!(code.hears(), Some(Message::new(taken_back)));
        // Once is enough.
        talk.take_back(id);
        talk.tell("next", json!(null));
        let next = code.hears().map(|message| message.said);
        assert!(matches!(next, Some(Said::Tell { method, .. }) if method == "next"));
    }

    #[test]
    fn what_the_code_asks_for_is_answered_and_what_it_tells_is_heard() {
        let (_talk, mut code, notes) = talk();
        code.says(Message::new(Said::Tell {
            method: "close".into(),
            params: json!({"page": 3}),
        }));
        code.says(Message::new(Said::Tell {
            method: "dance".into(),
            params: json!(null),
        }));
        let with_bytes = Said::Call {
            id: 1,
            method: "fs.stat".into(),
            params: json!({"path": "C:\\a"}),
        };
        code.says(Message::with_bytes(with_bytes, Arc::from([1, 2, 3])));
        let echoed = Said::Answer {
            id: 1,
            answer: Ok(json!("C:\\a")),
        };
        assert_eq!(code.hears(), Some(Message::with_bytes(echoed, Arc::from([1, 2, 3]))));
        code.says(call(2, "copy", json!({"page": 3, "text": "a"})));
        assert_eq!(code.hears(), Some(answer(2, Err(Failure::Refused("read".into())))));
        let faults = [
            json!({}),
            json!({"path": "panics"}),
            json!({"path": "panics while it waits"}),
        ];
        for (id, params) in (3..).zip(faults) {
            code.says(call(id, "fs.stat", params));
            let said = code.hears().expect("an answer").said;
            assert!(matches!(said, Said::Answer { id: of, answer: Err(Failure::Broken(_)) } if of == id));
        }
        assert_eq!(*notes.told.lock().expect("notes"), [Word::Close { page: 3 }]);
        assert_eq!(notes.misheard.lock().expect("notes").len(), 1);
    }

    #[test]
    fn a_plugin_that_asks_for_much_at_once_waits() {
        let (_talk, mut code, notes) = talk();
        let mut asks = code.to.try_clone().expect("the pipe");
        named_thread("test-asks", move || {
            for id in 1..=100 {
                call(id, "fs.stat", json!({"path": "C:\\a"}))
                    .write(&mut asks)
                    .expect("Glint reads");
            }
        });
        for _ in 1..=100 {
            assert!(matches!(
                code.hears().map(|message| message.said),
                Some(Said::Answer { answer: Ok(_), .. })
            ));
        }
        assert!(notes.most_asking.load(Ordering::SeqCst) <= MOST_WORKED);
    }

    #[test]
    fn what_takes_long_holds_up_neither_what_is_told_nor_what_waits() {
        let (_talk, mut code, notes) = talk();
        // Longer than all the rest of this takes.
        let works = 200;
        for id in 1..=works {
            code.says(call(id, "fs.stat", json!({"path": "C:\\a"})));
        }
        code.says(call(works + 1, "fs.stat", json!({"path": "waits"})));
        code.says(Message::new(Said::Tell {
            method: "close".into(),
            params: json!({"page": 3}),
        }));
        let mut answered = 0;
        loop {
            match code.hears().map(|message| message.said) {
                Some(Said::Answer { id, .. }) if id == works + 1 => break,
                Some(Said::Answer { .. }) => answered += 1,
                other => panic!("{other:?}"),
            }
        }
        while notes.told.lock().expect("notes").is_empty() {
            std::thread::yield_now();
        }
        assert!(answered < works, "it waited for all of them");
    }

    #[test]
    fn what_is_read_is_counted() {
        let mut from = Counted {
            from: BufReader::with_capacity(4, &b"one\ntwo and three"[..]),
            count: 0,
        };
        let mut line = Vec::new();
        assert_eq!(from.read_until(b'\n', &mut line).expect("it is there"), 4);
        assert_eq!(from.count, 4);
        assert_eq!(from.read_to_end(&mut line).expect("it is there"), 13);
        assert_eq!(from.count, 17);
    }
}
