//! Reads the lists of files in Glint's answers at once. A folder can have hundreds of thousands, and to make a tree of JSON
//! values for each of them first took longer than all that a plugin does with them.
//!
//! It reads what is written as Glint writes it, and leaves all else to `serde_json`.

use super::files::Item;
use serde_json::{Map, Value as Json};
use std::str;

/// An answer with files in it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    /// The number of the call.
    pub id: u64,
    /// The files.
    pub items: Vec<Item>,
    /// What there is in the answer beside them.
    pub more: Json,
}

/// The answer in this `line` of the conversation, when it is for a call that `is_list` knows to ask for files. There is nothing
/// for all else, and for what isn't written as it should be.
pub(crate) fn read(line: &[u8], is_list: impl Fn(u64) -> bool) -> Option<Listed> {
    let mut reads = Reads { left: line };
    let (mut id, mut listed) = (None, None);
    reads.object(|reads, key| {
        match key {
            b"jsonrpc" => drop(reads.value()?),
            b"id" => {
                let number = str::from_utf8(reads.value()?).ok()?.parse().ok()?;
                id = Some(number).filter(|id| is_list(*id));
                id?;
            }
            // It comes after the number.
            b"result" => listed = Some((id?, reads.listing()?)),
            _ => return None,
        }
        Some(())
    })?;
    let (id, (items, more)) = listed?;
    reads.ends().then_some(Listed { id, items, more })
}

/// What there is still to read of a text in JSON.
struct Reads<'a> {
    left: &'a [u8],
}

impl<'a> Reads<'a> {
    fn passes_blanks(&mut self) {
        self.left = self.left.trim_ascii_start();
    }

    /// Whether `sign` comes next. It is read then.
    fn is(&mut self, sign: u8) -> bool {
        self.passes_blanks();
        match self.left.split_first() {
            Some((first, rest)) if *first == sign => {
                self.left = rest;
                true
            }
            _ => false,
        }
    }

    /// Whether nothing comes any more.
    fn ends(&mut self) -> bool {
        self.passes_blanks();
        self.left.is_empty()
    }

    /// Reads an object, of which `each` reads the value of every key.
    fn object(&mut self, mut each: impl FnMut(&mut Self, &[u8]) -> Option<()>) -> Option<()> {
        if !self.is(b'{') {
            return None;
        }
        if self.is(b'}') {
            return Some(());
        }
        loop {
            let key = self.raw_text()?;
            if !self.is(b':') {
                return None;
            }
            each(self, key)?;
            if !self.is(b',') {
                return self.is(b'}').then_some(());
            }
        }
    }

    /// Reads a list, of which `each` reads every value.
    fn list(&mut self, mut each: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        if !self.is(b'[') {
            return None;
        }
        if self.is(b']') {
            return Some(());
        }
        loop {
            each(self)?;
            if !self.is(b',') {
                return self.is(b']').then_some(());
            }
        }
    }

    /// The next text as it is written, without its quotes.
    fn raw_text(&mut self) -> Option<&'a [u8]> {
        if !self.is(b'"') {
            return None;
        }
        let mut at = 0;
        loop {
            at += self
                .left
                .get(at..)?
                .iter()
                .position(|byte| matches!(byte, b'"' | b'\\'))?;
            if self.left.get(at) == Some(&b'"') {
                let (text, rest) = self.left.split_at(at);
                self.left = rest.get(1..)?;
                return Some(text);
            }
            at += 2;
        }
    }

    /// The next text.
    fn text(&mut self) -> Option<String> {
        unescaped(self.raw_text()?)
    }

    /// The next value as it is written.
    fn value(&mut self) -> Option<&'a [u8]> {
        self.passes_blanks();
        let begin = self.left;
        match begin.first()? {
            b'"' => drop(self.raw_text()?),
            b'{' => self.object(|reads, _| reads.value().map(drop))?,
            b'[' => self.list(|reads| reads.value().map(drop))?,
            _ => {
                let is_end = |byte: &u8| matches!(byte, b',' | b'}' | b']') || byte.is_ascii_whitespace();
                let end = begin.iter().position(is_end).unwrap_or(begin.len());
                self.left = begin.get(end..)?;
            }
        }
        begin.get(..begin.len() - self.left.len())
    }

    /// A list of files, or an object that has one as its "items".
    fn listing(&mut self) -> Option<(Vec<Item>, Json)> {
        self.passes_blanks();
        if self.left.first() == Some(&b'[') {
            return Some((self.items()?, Json::Null));
        }
        let (mut items, mut more) = (Vec::new(), Map::new());
        self.object(|reads, key| {
            if key == b"items" {
                items = reads.items()?;
            } else {
                more.insert(unescaped(key)?, serde_json::from_slice(reads.value()?).ok()?);
            }
            Some(())
        })?;
        Some((items, Json::Object(more)))
    }

    fn items(&mut self) -> Option<Vec<Item>> {
        let mut items = Vec::new();
        self.list(|reads| {
            items.push(reads.item()?);
            Some(())
        })?;
        Some(items)
    }

    /// The same as [`Item::read`].
    fn item(&mut self) -> Option<Item> {
        let mut item = Item::default();
        self.object(|reads, key| {
            match key {
                b"path" => item.path = reads.text()?,
                b"name" => item.name = reads.text()?,
                b"isFolder" => item.is_folder = reads.flag()?,
                b"isLink" => item.is_link = reads.flag()?,
                b"isHidden" => item.is_hidden = reads.flag()?,
                b"isOnline" => item.is_online = reads.flag()?,
                b"size" => item.size = reads.number()?,
                b"modified" => item.modified = reads.number()?,
                _ => drop(reads.value()?),
            }
            Some(())
        })?;
        Some(item)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.value()? {
            b"true" => Some(true),
            b"false" => Some(false),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<f64> {
        let number = str::from_utf8(self.value()?).ok()?;
        number.parse().ok().filter(|number: &f64| number.is_finite())
    }
}

/// What a text in JSON says that is written like this.
fn unescaped(written: &[u8]) -> Option<String> {
    let mut left = written;
    let mut text = Vec::with_capacity(written.len());
    while let Some(at) = left.iter().position(|byte| *byte == b'\\') {
        let (plain, rest) = left.split_at(at);
        text.extend_from_slice(plain);
        let sign = match rest.get(1)? {
            sign @ (b'"' | b'\\' | b'/') => *sign,
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            // A sign by its number. They are rare: `serde_json` knows all about them.
            _ => return serde_json::from_slice(&[b"\"", written, b"\""].concat()).ok(),
        };
        text.push(sign);
        left = rest.get(2..)?;
    }
    text.extend_from_slice(left);
    String::from_utf8(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn gold(line: &Json) -> (Vec<Item>, Json) {
        let mut more = line["result"].clone();
        let items = match &mut more {
            Json::Object(result) => result.shift_remove("items").unwrap_or(Json::Null),
            list => list.take(),
        };
        (items.as_array().into_iter().flatten().map(Item::read).collect(), more)
    }

    fn files() -> Json {
        let names = [
            "a.txt",
            "größe (2)",
            "a\"b\\c/d",
            "tab\tand\nline\u{1}",
            "日本 💾",
            "",
            "]},{",
            "ends with \\",
        ];
        let files = names.iter().zip(0_u8..).map(|(name, number)| {
            json!({
                "path": format!("D:\\Code\\{name}"), "name": name, "isFolder": number % 2 == 0, "size": 1_234_567_890_123_u64,
                "modified": -1.5, "isLink": number == 3, "isHidden": false, "isOnline": true, "new": [{ "in": "it ]" }, null, -1e-3],
            })
        });
        files.collect()
    }

    #[test]
    fn files_are_read_as_from_the_values_of_json() {
        let found = json!({ "items": files(), "missed": [{ "item": {}, "why": "a \"}" }], "isDone": false });
        for result in [files(), found, json!([]), json!({ "isDone": true }), json!({})] {
            let line = json!({ "jsonrpc": "2.0", "id": 7, "result": result });
            for text in [line.to_string(), serde_json::to_string_pretty(&line).expect("a text")] {
                let Listed { id, items, more } = read(text.as_bytes(), |id| id == 7).expect("files");
                assert_eq!((id, (items, more)), (7, gold(&line)));
                assert_eq!(read(text.as_bytes(), |id| id == 8), None);
            }
        }
    }

    #[test]
    fn signs_that_are_written_by_their_numbers_are_read_too() {
        let line = br#"{"id":1,"result":[{"name":"\u00e9 \ud83d\udcbe \/","path":"C:\\x"}]}"#;
        let listed = read(line, |_| true).expect("files");
        assert_eq!(listed.items[0].name, "é 💾 /");
        // Half of a sign is none.
        assert_eq!(read(br#"{"id":1,"result":[{"name":"\ud83d"}]}"#, |_| true), None);
    }

    #[test]
    fn what_is_none_of_this_is_left_to_others() {
        let whole = json!({ "jsonrpc": "2.0", "id": 1, "result": { "items": files(), "isDone": true } }).to_string();
        for end in 0..whole.len() {
            assert_eq!(read(whole.as_bytes().split_at(end).0, |_| true), None, "{end}");
        }
        for text in [
            r#"{"id":1,"error":{"code":1,"message":"no"}}"#,
            r#"{"id":1,"result":[{"size":"12"}]}"#,
            r#"{"id":1,"result":[{"isFolder":1}]}"#,
            r#"{"id":1,"result":[{"name":null}]}"#,
            r#"{"id":1,"result":[1]}"#,
            r#"{"id":1,"result":null}"#,
            r#"{"result":[],"id":1}"#,
            r#"{"id":1,"result":[],"bytes":5}"#,
            r#"{"id":1,"result":[]} x"#,
            r#"{"id":1,"result":[],}"#,
            r#"{"id":-1,"result":[]}"#,
            r#"{"id":1,"method":"fs.list","params":{}}"#,
            "[]",
            "",
        ] {
            assert_eq!(read(text.as_bytes(), |_| true), None, "{text}");
        }
    }
}
