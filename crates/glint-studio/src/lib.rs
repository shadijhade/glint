//! The Theme Studio, which makes themes for Glint: from a word, a picture or a wheel of colors, with scenes that it
//! draws, or by the person's own agent while they watch.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-theme-studio.exe`), which Glint starts
//! once it has checked their signature (`glint_core`'s `plugins/native.rs`). [`sdk`] is what it has of Glint, and
//! [`pages`] what it shows.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint says so or the person stops it: `sdk::fault::Fault`"
)]

pub mod making;
pub mod pages;
pub mod sdk;

use glint_model::plugins::wire::{GREETING, Message};
use pages::of_picture::of_picture;
use pages::studio::{Covers, Over, Tab, studio};
use sdk::files::Item;
use sdk::run;
use sdk::serve::{Plugin, Served, Times};
use sdk::talk::Talk;
use std::io::{self, Write as _};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .place("studio", |given| studio(given, None, None))
        .command("picture", |given| async move {
            let covers = given.items.first().map(Item::read).map(|item| -> Covers {
                Box::new(|studio| {
                    Box::pin(async move {
                        let title = item.name.clone();
                        let side = of_picture(&studio, item).await?;
                        Ok(Over { title, side })
                    })
                })
            });
            studio(given, Some(Tab::Start), covers).await
        })
}

/// Talks to Glint over the standard input and output until the input ends.
///
/// # Errors
///
/// When the greeting can't be written: nobody listens.
pub fn run() -> io::Result<()> {
    {
        let mut out = io::stdout().lock();
        writeln!(out, "{GREETING}")?;
        out.flush()?;
    }
    let (reads, heard) = mpsc::channel();
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        // Whatever is no message ends the conversation, as nobody can tell where the next one begins.
        while let Ok(Some(message)) = Message::read(&mut input) {
            if reads.send(message).is_err() {
                break;
            }
        }
    });
    let talk = Talk::new(|message: Message| {
        // Glint has gone when this fails, and the input ends with it.
        let _ = message.write(&mut io::stdout().lock());
    });
    let _served = Served::new(&talk, plugin(), Times::default(), |fault| eprintln!("{fault}"));
    loop {
        run::until_idle();
        let message = match run::until_due() {
            Some(wait) => match heard.recv_timeout(wait) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match heard.recv() {
                Ok(message) => Some(message),
                Err(_) => break,
            },
        };
        run::wake_due();
        if let Some(message) = message {
            talk.hear(message);
        }
    }
    Ok(())
}
