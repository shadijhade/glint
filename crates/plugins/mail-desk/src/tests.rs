//! Goes through the pages as the script was gone through: both have to say the same, and to write the same files.
//!
//! In `gold/walks.z` is mail of every kind, some of it damaged, with what somebody did with it and what came of that.

use crate::bytes::charsets::{text_in, text_in_page, web_page_in};
use crate::{plugin, words};
use glint_plugin::js;
use glint_plugin::test::walks::{self, Walk, bytes_of};
use glint_plugin::test::{File, Window};
use glint_plugin::unpack::{MOST, Wrapped, unpack};
use serde_json::{Value as Json, json};
use std::time::{Duration, Instant};

/// The walks, packed with zlib. The script went them by the clock of Greenwich.
const WALKS: &[u8] = include_bytes!("gold/walks.z");

/// The same few bytes as each character set reads them, by its name and by the number of its page, packed in the same way.
const CHARSETS: &[u8] = include_bytes!("gold/charsets.z");

/// What the plugin may do, as its `plugin.json` says it.
fn may() -> Json {
    json!([{ "read": "chosen" }, { "read": "shown" }, { "write": "beside" }, { "plan": true }])
}

#[test]
fn each_walk_goes_as_it_went_with_the_script() {
    let wrong = walks::wrong(WALKS, |walk| Walk::begin(plugin(), &may(), walk, bytes_of));
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n\n"));
}

#[test]
fn each_character_set_is_read_as_the_script_reads_it() {
    let unpacked = unpack(CHARSETS, Wrapped::Zlib, MOST);
    let gold: Json = serde_json::from_slice(&unpacked.bytes).expect("JSON");
    let samples = gold["samples"].as_array().expect("a list");
    let samples: Vec<Vec<u8>> = samples
        .iter()
        .map(|sample| js::from_base64(sample.as_str().unwrap_or_default()).expect("base64"))
        .collect();
    let mut wrong = Vec::new();
    for kind in ["texts", "webPages", "pages"] {
        for said in gold[kind].as_array().expect("a list") {
            let name = said[0].as_str().unwrap_or_default();
            let page = u32::try_from(said[0].as_u64().unwrap_or(0)).expect("a page");
            for (number, bytes) in samples.iter().enumerate() {
                let own = match kind {
                    "texts" => text_in(bytes, name),
                    "webPages" => web_page_in(bytes, name),
                    _ => text_in_page(bytes, page),
                };
                if said[number + 1] != own.as_str() {
                    wrong.push(format!(
                        "{kind} {} {number}: {own:?}, and the script {}",
                        said[0],
                        said[number + 1]
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} are wrong:\n{}", wrong.len(), wrong.join("\n"));
}

/// Mail that somebody has made to take long or to be too deep, by its name.
fn hostile() -> Vec<(&'static str, String)> {
    let head = "From: a@b.example\r\nSubject: x\r\nMIME-Version: 1.0\r\n";
    let html = |body: &str| format!("{head}Content-Type: text/html; charset=utf-8\r\n\r\n{body}");
    let many = |text: &str, times: usize| text.repeat(times);
    let boxes: Vec<String> = (0..20_000)
        .map(|number| format!("Content-Type: multipart/mixed; boundary=\"b{number}\"\r\n\r\n--b{number}\r\n"))
        .collect();
    vec![
        ("tags.eml", html(&many("<div><b><table><tr><td>", 60_000))),
        ("open.eml", html(&many("<", 1_000_000))),
        ("quotes.eml", html(&many("<a href=\"", 150_000))),
        ("signs.eml", html(&many("&", 1_000_000))),
        (
            "cells.eml",
            html(&format!("<table>{}", many("<td colspan=1000 rowspan=65000>x", 30_000))),
        ),
        (
            "words.eml",
            format!("{head}Subject: {}\r\n\r\nx", many("=?utf-8?B?", 100_000)),
        ),
        ("blanks.eml", format!("{head}\r\n{}x", many(" \t", 1_000_000))),
        ("arrows.eml", format!("{head}\r\n{}", many("> ", 1_000_000))),
        ("links.eml", format!("{head}\r\n{}", many("www.a.b.c.d.e.f/(", 100_000))),
        ("people.eml", format!("{head}To: {}\r\n\r\nx", many("(\"<,;:", 200_000))),
        ("fields.eml", format!("{}\r\nx", many("X-A: b\r\n", 200_000))),
        (
            "way.eml",
            format!("{}{head}\r\nx", many("Received: by by by from by\r\n", 20_000)),
        ),
        ("boxes.eml", format!("{head}{}", boxes.concat())),
        (
            "parts.eml",
            format!(
                "{head}Content-Type: multipart/mixed; boundary=b\r\n\r\n{}",
                many("--b\r\n", 300_000)
            ),
        ),
        ("files.eml", format!("{head}\r\n{}", many("begin 644 a\r\n", 150_000))),
        (
            "mails.mbox",
            many("From a@b.example Thu Dec 24 10:00:00 2026\n\n", 50_000),
        ),
        ("cards.vcf", many("BEGIN:VCARD\r\n", 200_000)),
        ("quotes.vcf", format!("BEGIN:VCARD\r\nN;{}", many("A=\"", 300_000))),
        (
            "signs.ics",
            format!("BEGIN:VCALENDAR\r\n{}", many("BEGIN:VEVENT\r\n", 200_000)),
        ),
        (
            "rules.ics",
            format!(
                "BEGIN:VCALENDAR\r\n{}END:VCALENDAR",
                many(
                    "BEGIN:VEVENT\r\nDTSTART;TZID=Europe/Berlin:19000101T000000\r\nRRULE:FREQ=SECONDLY;COUNT=999999999\r\nEND:VEVENT\r\n",
                    5_000
                )
            ),
        ),
    ]
}

#[test]
fn mail_that_is_made_to_take_long_is_read_as_fast_as_any_other() {
    let window = Window::open(plugin(), &may(), json!({}));
    let mut slow = Vec::new();
    for (name, text) in hostile() {
        let path = format!("C:\\Mail\\{name}");
        let preview = match name.rsplit_once('.') {
            Some((_, "mbox")) => "mailbox",
            Some((_, "vcf")) => "contacts",
            Some((_, "ics")) => "calendar",
            _ => "message",
        };
        window.around.files.borrow_mut().add(&path, File::from(text.as_str()));
        let began = Instant::now();
        window.begin_preview(preview, &path).close();
        window.columns(&["subject", "from", "to", "sent", "attachments"], &[&path]);
        window.begin("convert", &[&path]).close();
        let took = began.elapsed();
        if took > Duration::from_secs(20) {
            slow.push(format!("{name}: {took:?}"));
        }
    }
    assert!(slow.is_empty(), "{}", slow.join("\n"));
}

#[test]
fn every_language_has_every_sentence() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_eq!(glint_plugin::test::words::wrong(&source, words::LANGUAGES), [""; 0]);
}
