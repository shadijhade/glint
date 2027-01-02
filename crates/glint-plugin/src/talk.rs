//! What Glint and this program say to each other: [`super::wire`] has the messages, and this is the program's side of the
//! conversation. It asks Glint for things and waits for the answers, and it has each thing done that Glint asks for, as a
//! work of its own.

use super::fault::{Done, Fault, Stop};
use super::files::Item;
use super::run::{self, Later};
use super::wire::{Failure, MOST_BYTES, MOST_LINE, Message, Said};
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

/// What came for something that was asked for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Answered {
    /// What was asked for.
    pub answer: Json,
    /// The bytes that came with it.
    pub bytes: Arc<[u8]>,
    /// The files in the answer, where they were read at once. `answer` has what there is beside them.
    pub items: Option<Vec<Item>>,
}

impl Answered {
    /// An answer without bytes.
    #[must_use]
    pub fn of(answer: Json) -> Self {
        Self::with_bytes(answer, Arc::from([]))
    }

    /// An answer with `bytes`.
    #[must_use]
    pub fn with_bytes(answer: Json, bytes: Arc<[u8]>) -> Self {
        Self {
            answer,
            bytes,
            items: None,
        }
    }
}

/// The numbers of the calls that ask for files and have no answer yet. Whoever reads the answers from the pipe knows by them
/// which to read at once.
#[derive(Debug, Clone, Default)]
pub struct Lists(Arc<Mutex<HashSet<u64>>>);

impl Lists {
    fn with<T>(&self, of: impl FnOnce(&mut HashSet<u64>) -> T) -> T {
        of(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Whether the call with this number asks for files.
    #[must_use]
    pub fn has(&self, id: u64) -> bool {
        self.with(|ids| ids.contains(&id))
    }
}

/// A call of Glint's that is being answered.
pub struct Asking {
    /// Its number.
    pub id: u64,
    /// The bytes that came with it.
    pub bytes: Arc<[u8]>,
    /// Stops when Glint doesn't wait for the answer any more.
    pub stop: Stop,
}

/// Something that goes on by itself and comes to a `T`.
pub type Going<T> = Pin<Box<dyn Future<Output = T>>>;

/// Does what the other side asks for, and hears what it tells.
pub trait Hears {
    /// Does what was asked for as `method`. `None` is an answer that says nothing but that it is done.
    fn asked(self: Rc<Self>, method: String, params: Json, asking: Asking) -> Going<Done<Option<Answered>>>;

    /// Hears what was told as `method`.
    fn told(&self, method: &str, params: &Json);
}

/// One side of the conversation.
pub struct Talk {
    /// Sends a message to the other side.
    write: RefCell<Box<dyn FnMut(Message)>>,
    /// The number of the last call.
    last: Cell<u64>,
    /// Who waits for the answers to the calls that have none yet, by their numbers.
    waiting: RefCell<HashMap<u64, Later<Result<Answered, Failure>>>>,
    lists: Lists,
    /// What stops the calls that are being answered, by their numbers.
    answering: RefCell<HashMap<u64, Stop>>,
    hears: RefCell<Option<Rc<dyn Hears>>>,
}

/// Forgets a call when nobody waits for its answer any more, however that came about.
struct Waits<'a> {
    talk: &'a Talk,
    id: u64,
}

impl Drop for Waits<'_> {
    fn drop(&mut self) {
        self.talk.waiting.borrow_mut().remove(&self.id);
        self.talk.lists.with(|ids| ids.remove(&self.id));
    }
}

impl Talk {
    /// A conversation that sends its messages with `write`.
    pub fn new(write: impl FnMut(Message) + 'static) -> Rc<Self> {
        Rc::new(Self {
            write: RefCell::new(Box::new(write)),
            last: Cell::new(0),
            waiting: RefCell::default(),
            lists: Lists::default(),
            answering: RefCell::default(),
            hears: RefCell::new(None),
        })
    }

    /// Which calls ask for files, for whoever reads the answers.
    #[must_use]
    pub fn lists(&self) -> Lists {
        self.lists.clone()
    }

    /// From now on `hears` does what the other side asks for.
    pub fn serve(&self, hears: Rc<dyn Hears>) {
        *self.hears.borrow_mut() = Some(hears);
    }

    /// Asks the other side for something. When `signal` stops, nobody waits for the answer any more, and this ends.
    ///
    /// # Errors
    ///
    /// Why it came to nothing there, or [`Fault::Stopped`].
    pub async fn ask(&self, method: &str, params: Json, bytes: Arc<[u8]>, signal: Option<Stop>) -> Done<Answered> {
        self.asks(method, params, bytes, signal, false).await
    }

    /// The same for what has many files in its answer. They can be in [`Answered::items`] then.
    ///
    /// # Errors
    ///
    /// As [`Self::ask`].
    pub async fn ask_for_files(&self, method: &str, params: Json, signal: Option<Stop>) -> Done<Answered> {
        self.asks(method, params, Arc::from([]), signal, true).await
    }

    async fn asks(
        &self,
        method: &str,
        params: Json,
        bytes: Arc<[u8]>,
        signal: Option<Stop>,
        is_list: bool,
    ) -> Done<Answered> {
        if let Some(signal) = &signal {
            signal.check()?;
        }
        let id = self.last.get() + 1;
        self.last.set(id);
        if is_list {
            self.lists.with(|ids| ids.insert(id));
        }
        let answered = Later::new();
        self.waiting.borrow_mut().insert(id, answered.clone());
        let _waits = Waits { talk: self, id };
        let call = Said::Call {
            id,
            method: method.to_owned(),
            params,
        };
        self.send(Message::with_bytes(call, bytes))?;
        let came = match &signal {
            Some(signal) => {
                let stopped = async {
                    signal.stopped().await;
                    None
                };
                run::first_of(async { Some(answered.clone().await) }, stopped).await
            }
            None => Some(answered.await),
        };
        if let Some(signal) = &signal {
            signal.check()?;
        }
        match came {
            Some(Ok(answered)) => Ok(answered),
            Some(Err(failure)) => Err(failure.into()),
            None => Err(Fault::Stopped),
        }
    }

    /// Tells the other side something.
    ///
    /// # Errors
    ///
    /// When it is more than a message can have.
    pub fn tell(&self, method: &str, params: Json, bytes: Arc<[u8]>) -> Done {
        let tell = Said::Tell {
            method: method.to_owned(),
            params,
        };
        self.send(Message::with_bytes(tell, bytes))
    }

    /// Tells the other side something that is written already: `params` are JSON, in which a whole number has no fraction.
    ///
    /// # Errors
    ///
    /// As [`Self::tell`].
    pub fn tell_written(&self, method: &str, params: Vec<u8>, bytes: Arc<[u8]>) -> Done {
        let tell = Said::Written {
            method: method.to_owned(),
            params,
        };
        self.send(Message::with_bytes(tell, bytes))
    }

    /// Takes a message that came from the other side.
    pub fn hear(self: &Rc<Self>, message: Message) {
        let Message { said, bytes, items } = message;
        match said.read() {
            Said::Answer { id, answer } => {
                let waits = self.waiting.borrow().get(&id).cloned();
                if let Some(waits) = waits {
                    waits.give(answer.map(|answer| Answered { answer, bytes, items }));
                }
            }
            Said::Call { id, method, params } => self.answer(id, method, params, bytes),
            Said::Tell { method, params } if method == "cancel" => {
                let stop = params
                    .get("id")
                    .and_then(Json::as_u64)
                    .and_then(|id| self.answering.borrow().get(&id).cloned());
                if let Some(stop) = stop {
                    stop.stop();
                }
            }
            Said::Tell { method, params } => {
                let hears = self.hears.borrow().clone();
                if let Some(hears) = hears {
                    hears.told(&method, &params);
                }
            }
            Said::Written { .. } => {}
        }
    }

    /// Has what the other side asked for done, and sends what came of it.
    fn answer(self: &Rc<Self>, id: u64, method: String, params: Json, bytes: Arc<[u8]>) {
        let stop = Stop::new();
        self.answering.borrow_mut().insert(id, stop.clone());
        let hears = self.hears.borrow().clone();
        let talk = Rc::clone(self);
        run::spawn(async move {
            let asking = Asking {
                id,
                bytes,
                stop: stop.clone(),
            };
            // A fault in the code ends this call alone: whatever else goes on has nothing to do with it.
            let answered = match hears {
                Some(hears) => run::caught(hears.asked(method, params, asking))
                    .await
                    .unwrap_or_else(|why| Err(Fault::Broken(why))),
                None => Err(Fault::broken("nothing is served here")),
            };
            let said = |answer| Said::Answer { id, answer };
            let sent = match answered {
                Ok(answered) => {
                    let Answered { answer, bytes, .. } = answered.unwrap_or_default();
                    talk.send(Message::with_bytes(said(Ok(answer)), bytes))
                }
                Err(_) if stop.is_stopped() => talk.send(Message::new(said(Err(Failure::Cancelled)))),
                Err(fault) => talk.send(Message::new(said(Err(fault.into())))),
            };
            if let Err(fault) = sent {
                // The answer itself was too much. Glint still waits for one.
                let _ = talk.send(Message::new(said(Err(fault.into()))));
            }
            talk.answering.borrow_mut().remove(&id);
        });
    }

    fn send(&self, mut message: Message) -> Done {
        if let Said::Call { params: said, .. }
        | Said::Tell { params: said, .. }
        | Said::Answer { answer: Ok(said), .. } = &mut message.said
        {
            whole(said);
        }
        let length = message.bytes.len() as u64;
        if length > MOST_BYTES {
            return Err(too_many(length, "beside it", MOST_BYTES));
        }
        if let Said::Written { params, .. } = &message.said
            && params.len() + 256 > MOST_LINE
        {
            return Err(too_many(params.len() as u64, "of JSON", MOST_LINE as u64));
        }
        // A text of megabytes is rare here. Its length is only known once it is written.
        if let Said::Call { params: said, .. } | Said::Tell { params: said, .. } | Said::Answer { answer: Ok(said), .. } =
            &message.said
            && is_long(said)
        {
            let line = serde_json::to_vec(said).map_or(0, |line| line.len());
            if line + 256 > MOST_LINE {
                return Err(too_many(line as u64, "of JSON", MOST_LINE as u64));
            }
        }
        (self.write.borrow_mut())(message);
        Ok(())
    }
}

/// `said` with every number that has no fraction written as one without: 20 and not 20.0. Glint reads a count or a
/// strength as a whole number, and a script writes every number so.
pub(crate) fn whole(said: &mut Json) {
    /// Up to here every whole number is one that a float holds exactly.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match said {
        Json::Number(number) if number.is_f64() => {
            if let Some(float) = number.as_f64()
                && float.fract() == 0.0
                && float.abs() < EXACT
            {
                *said = Json::from(glint_num::saturating_i64(float));
            }
        }
        Json::Array(list) => list.iter_mut().for_each(whole),
        Json::Object(map) => map.values_mut().for_each(whole),
        _ => {}
    }
}

/// Whether `said` may be a megabyte or more as a text. It is a guess that costs little: only texts and lists are large.
fn is_long(said: &Json) -> bool {
    const LONG: usize = 1 << 20;
    fn length(said: &Json, most: usize) -> usize {
        match said {
            Json::String(text) => text.len(),
            Json::Array(list) => {
                let mut sum = list.len();
                for one in list {
                    sum += length(one, most);
                    if sum > most {
                        break;
                    }
                }
                sum
            }
            Json::Object(map) => {
                let mut sum = map.len();
                for (key, one) in map {
                    sum += key.len() + length(one, most);
                    if sum > most {
                        break;
                    }
                }
                sum
            }
            _ => 1,
        }
    }
    length(said, LONG) > LONG
}

fn too_many(count: u64, what: &str, most: u64) -> Fault {
    Fault::broken(format!("{count} bytes {what} in one message: there can be {most}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Answers "double" with twice the number, after a moment, and fails at anything else.
    struct Doubles {
        told: RefCell<Vec<String>>,
    }

    impl Hears for Doubles {
        fn asked(self: Rc<Self>, method: String, params: Json, asking: Asking) -> Going<Done<Option<Answered>>> {
            Box::pin(async move {
                match method.as_str() {
                    "double" => {
                        run::sleep(10.0).await;
                        asking.stop.check()?;
                        let twice = params.as_i64().unwrap_or(0) * 2;
                        Ok(Some(Answered::with_bytes(json!(twice), asking.bytes)))
                    }
                    "done" => Ok(None),
                    "breaks" => panic!("it broke"),
                    _ => Err(Fault::Said("No such thing".into())),
                }
            })
        }

        fn told(&self, method: &str, params: &Json) {
            self.told.borrow_mut().push(format!("{method} {params}"));
        }
    }

    /// A conversation, and what it has sent.
    fn talk() -> (Rc<Talk>, Rc<RefCell<Vec<Message>>>) {
        run::stand_still(0.0);
        let sent = Rc::new(RefCell::new(Vec::new()));
        let goes = Rc::clone(&sent);
        (Talk::new(move |message| goes.borrow_mut().push(message)), sent)
    }

    fn call(id: u64, method: &str, params: Json) -> Message {
        Message::new(Said::Call {
            id,
            method: method.into(),
            params,
        })
    }

    #[test]
    fn what_is_asked_for_is_done_and_answered_or_stopped() {
        let (talk, sent) = talk();
        let hears = Rc::new(Doubles {
            told: RefCell::default(),
        });
        talk.serve(Rc::clone(&hears) as Rc<dyn Hears>);
        talk.hear(Message::with_bytes(
            Said::Call {
                id: 1,
                method: "double".into(),
                params: json!(21),
            },
            Arc::from(*b"abc"),
        ));
        talk.hear(call(2, "done", json!(null)));
        talk.hear(call(3, "other", json!(null)));
        talk.hear(call(5, "breaks", json!(null)));
        talk.hear(call(4, "double", json!(4)));
        talk.hear(Message::new(Said::Tell {
            method: "sight".into(),
            params: json!({"page": 1}),
        }));
        talk.hear(Message::new(Said::Tell {
            method: "cancel".into(),
            params: json!({"id": 4}),
        }));
        run::pass(10.0);
        let answers: Vec<Message> = sent.borrow().clone();
        let answer = |id, answer| Message::new(Said::Answer { id, answer });
        assert_eq!(
            answers,
            [
                answer(2, Ok(json!(null))),
                answer(3, Err(Failure::Said("No such thing".into()))),
                answer(5, Err(Failure::Broken("it broke".into()))),
                Message::with_bytes(
                    Said::Answer {
                        id: 1,
                        answer: Ok(json!(42))
                    },
                    Arc::from(*b"abc")
                ),
                answer(4, Err(Failure::Cancelled)),
            ]
        );
        assert_eq!(*hears.told.borrow(), ["sight {\"page\":1}"]);
        assert!(talk.answering.borrow().is_empty());
    }

    #[test]
    fn an_answer_comes_to_who_asked_unless_they_stopped_waiting() {
        let (talk, sent) = talk();
        let ends = Rc::new(RefCell::new(Vec::new()));
        let stop = Stop::new();
        for (name, signal) in [("first", None), ("second", Some(stop.clone())), ("third", None)] {
            let (talk, ends) = (Rc::clone(&talk), Rc::clone(&ends));
            run::spawn(async move {
                let came = talk.ask("store.get", json!({"key": name}), Arc::from([]), signal).await;
                ends.borrow_mut().push((name, came.map(|answered| answered.answer)));
            });
        }
        run::until_idle();
        assert_eq!(sent.borrow().len(), 3);
        assert_eq!(sent.borrow()[1], call(2, "store.get", json!({"key": "second"})));
        stop.stop();
        talk.hear(Message::new(Said::Answer {
            id: 3,
            answer: Err(Failure::Refused("looks".into())),
        }));
        talk.hear(Message::new(Said::Answer {
            id: 1,
            answer: Ok(json!("blue")),
        }));
        // Nobody waits for this one any more.
        talk.hear(Message::new(Said::Answer {
            id: 2,
            answer: Ok(json!("late")),
        }));
        run::until_idle();
        assert_eq!(
            *ends.borrow(),
            [
                ("second", Err(Fault::Stopped)),
                ("third", Err(Fault::Refused("looks".into()))),
                ("first", Ok(json!("blue"))),
            ]
        );
        assert!(talk.waiting.borrow().is_empty());
    }

    #[test]
    fn a_number_without_a_fraction_is_sent_as_a_whole_one() {
        let (talk, sent) = talk();
        let said = json!({"tint": 20.0, "sizes": [1.5, -0.0, 3.0, 2.5e30], "name": "2.0", "count": 7});
        assert!(talk.tell("show", said, Arc::from([])).is_ok());
        let Said::Tell { params, .. } = &sent.borrow()[0].said else {
            panic!("a tell was sent");
        };
        assert_eq!(
            params.to_string(),
            r#"{"tint":20,"sizes":[1.5,0,3,2.5e+30],"name":"2.0","count":7}"#
        );
    }

    #[test]
    fn more_than_a_message_can_have_is_not_sent() {
        let (talk, sent) = talk();
        let long = "x".repeat(MOST_LINE);
        assert!(matches!(
            talk.tell("show", json!({"text": long}), Arc::from([])),
            Err(Fault::Broken(_))
        ));
        assert!(talk.tell("show", json!({"text": "short"}), Arc::from([])).is_ok());
        assert_eq!(sent.borrow().len(), 1);
    }
}
