//! A conversation in SFTP: any number of requests can wait for their answers, which come in any order.

use super::packets::{Packet, Packets, Reader, kind};
use crate::parallel::stoppable;
use crate::reasons::{Came, Code, No, Wrong, forbidden, missing};
use glint_plugin::js::from_utf8;
use glint_plugin::now::{self, even_so};
use glint_plugin::programs::Words;
use glint_plugin::run::{self, Later};
use glint_plugin::say;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::rc::{Rc, Weak};

/// What the server says: one part after another, and `None` once it has hung up.
pub trait Heard {
    /// The next part.
    fn next(&mut self) -> impl Future<Output = Came<Option<Vec<u8>>>>;
}

/// The code that says there is no more in a file or a folder.
pub const END: u32 = 1;

/// Why something wasn't done, by the code of it and by what the server says along with that.
fn failure(code: u32, words: &str) -> Wrong {
    let why = match code {
        2 => missing(),
        3 => forbidden(),
        8 => say!("This server can't do that"),
        // OpenSSH says "Failure" for a full disk, a name that is taken and all else.
        _ if words.is_empty() || words == "Failure" => say!("The server didn't do it, and doesn't say why"),
        _ => say!("The server didn't do it: {words}", words = words),
    };
    Wrong::No(No {
        why,
        code: Code::Sftp(code),
    })
}

fn hung_up() -> Wrong {
    Wrong::Gone(say!("The server has hung up"))
}

/// A conversation with a server.
pub struct Session {
    /// What the server hears.
    words: Words,
    waiting: RefCell<BTreeMap<u32, Later<Came<Reader>>>>,
    last: Cell<u32>,
    /// Why nothing can be asked any more.
    lost: RefCell<Option<Wrong>>,
    /// What the server can do beside version 3.
    extensions: Vec<String>,
}

impl Session {
    /// Begins a conversation, once the server has said that it speaks SFTP. It goes on for as long as the call lasts that this
    /// is for.
    ///
    /// # Errors
    ///
    /// When it doesn't speak SFTP, or doesn't answer.
    pub async fn with(words: Words, mut heard: impl Heard + 'static) -> Came<Rc<Self>> {
        words.say(&Packet::new().number(3).written(kind::INIT, None));
        let mut packets = Packets::default();
        let first = loop {
            if let Some(packet) = packets.take()? {
                break packet;
            }
            match heard.next().await? {
                Some(part) => packets.add(&part),
                None => break Vec::new(),
            }
        };
        if first.first() != Some(&kind::VERSION) {
            return Err(Wrong::said(say!("The server doesn't speak SFTP")));
        }
        let session = Rc::new(Self {
            words,
            waiting: RefCell::default(),
            last: Cell::new(0),
            lost: RefCell::new(None),
            extensions: extensions_in(Reader::of(first, 1))?,
        });
        let weak = Rc::downgrade(&session);
        let call = now::call().map(|call| (*call).clone()).unwrap_or_default();
        run::spawn(now::within(call, async move {
            let end = Self::hear(&weak, &mut heard, packets).await;
            if let Some(session) = weak.upgrade() {
                session.is_lost(end.err().map_or_else(hung_up, Wrong::in_place_of_an_answer));
            }
        }));
        Ok(session)
    }

    async fn hear(session: &Weak<Self>, heard: &mut impl Heard, mut packets: Packets) -> Came {
        loop {
            while let Some(answer) = packets.take()? {
                let Some(session) = session.upgrade() else {
                    return Ok(());
                };
                session.takes(answer)?;
            }
            match heard.next().await? {
                Some(part) => packets.add(&part),
                None => return Ok(()),
            }
        }
    }

    fn takes(&self, answer: Vec<u8>) -> Came {
        let is_status = answer.first() == Some(&kind::STATUS);
        let mut has = Reader::of(answer, 1);
        let id = has.number()?;
        let code = if is_status { has.number()? } else { 0 };
        // Old servers give no words with it.
        let words = if code != 0 && has.has() {
            from_utf8(has.bytes()?)
        } else {
            String::new()
        };
        let waits = self.waiting.borrow_mut().remove(&id);
        if let Some(waits) = waits {
            waits.give(if code == 0 { Ok(has) } else { Err(failure(code, &words)) });
        }
        Ok(())
    }

    /// Nothing can be asked any more, and whoever waits for an answer gets none.
    fn is_lost(&self, why: Wrong) {
        let why = self.lost.borrow_mut().get_or_insert(why).clone();
        for waits in self.waiting.take().into_values() {
            waits.give(Err(why.clone()));
        }
    }

    /// Asks for something, and gives what is in the answer. Once the person has stopped it, nobody waits for that any more.
    ///
    /// # Errors
    ///
    /// Why the server didn't do it, or that it is gone.
    pub async fn ask(&self, kind: u8, packet: Packet) -> Came<Reader> {
        if let Some(lost) = &*self.lost.borrow() {
            return Err(lost.clone());
        }
        now::check()?;
        let id = self.last.get().wrapping_add(1);
        self.last.set(id);
        let answer = Later::new();
        self.waiting.borrow_mut().insert(id, answer.clone());
        self.words.say(&packet.written(kind, Some(id)));
        stoppable(answer).await
    }

    /// The same for what has to be done though the person has stopped it.
    pub async fn ask_even_so(self: &Rc<Self>, kind: u8, packet: Packet) -> Came<Reader> {
        let this = Rc::clone(self);
        even_so(async move { this.ask(kind, packet).await }).await
    }

    /// Whether the server can do this beside version 3.
    #[must_use]
    pub fn can(&self, extension: &str) -> bool {
        self.extensions.iter().any(|own| own == extension)
    }

    /// Whether the server is still there.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.lost.borrow().is_none()
    }

    /// Ends the conversation.
    pub fn close(&self) {
        self.lost.borrow_mut().get_or_insert_with(hung_up);
        self.words.end();
    }
}

/// The names of the extensions. Each has a value behind it, mostly its version.
fn extensions_in(mut has: Reader) -> Came<Vec<String>> {
    let mut names = Vec::new();
    has.number()?;
    while has.has() {
        names.push(from_utf8(has.bytes()?));
        has.bytes()?;
    }
    Ok(names)
}
