//! A plugin's program: it greets Glint, and then does what Glint asks for until Glint hangs up.

use super::format;
use super::run;
use super::serve::{Plugin, Served, Times};
use super::talk::Talk;
use super::wire::{GREETING, Message};
use std::io::{self, BufReader, Write as _};
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;

/// What wakes the program while it waits.
enum Comes {
    /// Glint has said something.
    Message(Message),
    /// Another thread has done what it was given.
    Ring,
}

/// Serves `plugin` over the standard input and output until the input ends. It is all that a program does.
pub fn run(plugin: Plugin) -> ExitCode {
    match serve(plugin) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // The standard output is Glint's alone. What goes here is in the plugin's log.
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Serves `plugin` until Glint hangs up.
///
/// # Errors
///
/// When the greeting can't be written: nobody listens.
fn serve(plugin: Plugin) -> io::Result<()> {
    tell_faults();
    format::use_windows_numbers();
    {
        let mut out = io::stdout().lock();
        writeln!(out, "{GREETING}")?;
        out.flush()?;
    }
    let (reads, comes) = mpsc::channel();
    let rings = reads.clone();
    run::ring(move || {
        // The program ends when nobody hears it.
        let _ = rings.send(Comes::Ring);
    });
    let talk = Talk::new(|message: Message| {
        // Glint has gone when this fails, and the input ends with it.
        let _ = message.write(&mut io::stdout().lock());
    });
    let lists = talk.lists();
    thread::spawn(move || {
        let mut input = BufReader::with_capacity(1 << 16, io::stdin().lock());
        // Whatever is no message ends the conversation, as nobody can tell where the next one begins.
        while let Ok(Some(message)) = Message::read_with(&mut input, |id| lists.has(id)) {
            if reads.send(Comes::Message(message)).is_err() {
                return;
            }
        }
        // Glint has hung up. Whatever goes on is for nobody, also where a thread would go on for long.
        std::process::exit(0);
    });
    let _served = Served::new(&talk, plugin, Times::default(), |fault| eprintln!("{fault}"));
    loop {
        run::until_idle();
        let came = match run::until_due() {
            Some(wait) => match comes.recv_timeout(wait) {
                Ok(came) => Some(came),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            },
            None => match comes.recv() {
                Ok(came) => Some(came),
                Err(_) => return Ok(()),
            },
        };
        run::wake_due();
        if let Some(Comes::Message(message)) = came {
            talk.hear(message);
        }
    }
}

/// From now on a fault in the code stands in the log on one line, with where it is.
fn tell_faults() {
    std::panic::set_hook(Box::new(|fault| {
        let words = run::words_of(fault.payload());
        match fault.location() {
            Some(place) => eprintln!("{words} ({}, line {})", place.file(), place.line()),
            None => eprintln!("{words}"),
        }
    }));
}
