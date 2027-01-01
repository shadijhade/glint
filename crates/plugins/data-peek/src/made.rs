//! What the tests have in common: samples that lie packed in `gold`, and a place in which a work of the plugin's is done.

use crate::data::values::Cell;
use crate::words;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::serve::Plugin;
use glint_plugin::test::{File, Window};
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::unpack::{Wrapped, unpack};
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

/// What is in a packed sample.
pub(crate) fn unpacked(packed: &[u8]) -> Vec<u8> {
    let unpacked = unpack(packed, Wrapped::Zlib, 64 << 20);
    assert!(unpacked.is_whole);
    unpacked.bytes
}

/// A value of JSON for each line of a packed sample.
pub(crate) fn lines_in(packed: &[u8]) -> Vec<Json> {
    let text = String::from_utf8(unpacked(packed)).expect("it is a text");
    text.lines()
        .map(|line| serde_json::from_str(line).expect("it is JSON"))
        .collect()
}

/// A file of a person in some region.
pub(crate) struct Sample {
    /// What is known of it: its name, and the region.
    pub(crate) about: Json,
    /// What is in it.
    pub(crate) bytes: Vec<u8>,
}

/// The files in a packed sample. Before each stands the length of what is known of it, and that as JSON.
pub(crate) fn files_in(packed: &[u8]) -> Vec<Sample> {
    let all = unpacked(packed);
    let (mut files, mut left) = (Vec::new(), &*all);
    while let Some((length, rest)) = left.split_first_chunk::<4>() {
        let (about, rest) = rest.split_at(usize::try_from(u32::from_le_bytes(*length)).expect("it is small"));
        let about: Json = serde_json::from_slice(about).expect("it is JSON");
        let size = about["size"]
            .as_u64()
            .and_then(|size| usize::try_from(size).ok())
            .expect("it has a size");
        let (bytes, rest) = rest.split_at(size);
        files.push(Sample {
            about,
            bytes: bytes.to_vec(),
        });
        left = rest;
    }
    files
}

/// What `work` comes to on a thread of a plugin that has this file.
pub(crate) fn done_with<T: Send + 'static>(
    file: &Sample,
    work: impl FnOnce(&Item, &Home) -> Done<T> + Send + Clone + 'static,
) -> Done<T> {
    let end = Rc::new(RefCell::new(None));
    let ends = Rc::clone(&end);
    let plugin = Plugin::default().speaks(words::LANGUAGES).command("do", move |stay| {
        let (work, ends) = (work.clone(), Rc::clone(&ends));
        async move {
            let item = stay.item()?;
            let says: Says = Rc::new(|_, _| Box::pin(async { Ok(()) }));
            let done = apart(&says, move |home| work(&item, home)).await;
            ends.replace(Some(done));
            Ok(None)
        }
    });
    let about = json!({ "region": file.about["region"], "decimal": file.about["decimal"] });
    let window = Window::open(plugin, &json!([{ "read": "chosen" }]), about);
    let path = format!("C:\\{}", file.about["name"].as_str().unwrap_or_default());
    window
        .around
        .files
        .borrow_mut()
        .add(&path, File::of_bytes(&*file.bytes));
    window.run("do", &[&path]);
    let end = end.take();
    end.unwrap_or_else(|| Err(Fault::broken("it has not ended")))
}

/// A value as the samples have it: a letter tells its kind.
pub(crate) fn said_of(cell: &Cell) -> Json {
    match cell {
        Cell::Nothing => Json::Null,
        Cell::Bool(is) => json!(is),
        Cell::Whole(number) => json!(format!("i{number}")),
        Cell::Long(digits) => json!(format!("i{digits}")),
        Cell::Real(number) => json!(format!("r{}", js::text(*number))),
        Cell::Text(text) => json!(format!("t{text}")),
        Cell::Json(text) => json!(format!("j{text}")),
        Cell::Decimal(text) => json!(format!("d{text}")),
        Cell::Bytes(bytes) => {
            let mut digits = "x".to_owned();
            for byte in &**bytes {
                let _ = write!(digits, "{byte:02x}");
            }
            json!(digits)
        }
    }
}
