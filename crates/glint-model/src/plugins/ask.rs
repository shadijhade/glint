//! What a plugin's code asks Glint for, as it can do nothing by itself, and what it tells. The method of a call says what
//! it is about before its dot: `fs.read` is a [`FileAsk`], `run.start` a [`RunAsk`].
//!
//! Whether the plugin may have it is for `glint_core::plugins` to say.

use super::agents::AgentAsk;
use super::look::LookAsk;
use super::page::Progress;
use super::picture::Written as Picture;
use super::wire::Failure;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;

/// An item as a plugin's code has it.
#[expect(clippy::struct_excessive_bools, reason = "each is one thing that Windows says of it")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Where it is.
    pub path: String,
    /// What it is called there.
    pub name: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// How many bytes a file has. 0 for a folder.
    pub size: u64,
    /// When it was changed, in milliseconds since 1970.
    pub modified: i64,
    /// Whether it leads elsewhere. What is there isn't among what was chosen.
    pub is_link: bool,
    /// Whether Windows hides it.
    pub is_hidden: bool,
    /// Whether what is in it is only online, so that to read it is to download it.
    pub is_online: bool,
}

/// What a plugin's code asks for: a call's method and its params.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Files and folders.
    File(FileAsk),
    /// What there is below a folder.
    Find(FindAsk),
    /// What is in a picture.
    Picture(PictureAsk),
    /// A program.
    Run(RunAsk),
    /// Another computer.
    Net(NetAsk),
    /// What the plugin keeps for the next time.
    Kept(KeptAsk),
    /// The same for passwords and keys.
    Secret(SecretAsk),
    /// The folders and files that the person picked for it.
    Picked(PickedAsk),
    /// The servers that the person lets it reach.
    Server(ServerAsk),
    /// What Glint looks like.
    Look(LookAsk),
    /// The person's own agents.
    Agent(AgentAsk),
    /// Something of the window that shows its page.
    Window(WindowAsk),
}

impl Ask {
    /// What is asked for by `method` with `params`.
    ///
    /// # Errors
    ///
    /// When there is no such method, or it needs other params.
    pub fn read(method: &str, params: Json) -> Result<Self, Failure> {
        Ok(match method.split_once('.').map(|(about, _)| about) {
            Some("fs") => Self::File(meant(method, params)?),
            Some("find") => Self::Find(meant(method, params)?),
            Some("picture") => Self::Picture(meant(method, params)?),
            Some("run") => Self::Run(meant(method, params)?),
            Some("net") => Self::Net(meant(method, params)?),
            Some("store") => Self::Kept(meant(method, params)?),
            Some("secret") => Self::Secret(meant(method, params)?),
            Some("folders" | "files") => Self::Picked(meant(method, params)?),
            Some("servers") => Self::Server(meant(method, params)?),
            Some("look") => Self::Look(meant(method, params)?),
            Some("agents") => Self::Agent(meant(method, params)?),
            _ => Self::Window(meant(method, params)?),
        })
    }
}

/// What the code asks for of files.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum FileAsk {
    /// The [`Item`] at a path, or null.
    #[serde(rename = "fs.stat")]
    Stat {
        /// The path.
        path: String,
    },
    /// The [`Item`]s in a folder.
    #[serde(rename = "fs.list")]
    List {
        /// The folder's path.
        path: String,
    },
    /// The [`Item`]s at a place that the plugin's `may` names (`super::permission::Read::At`), as it is written there.
    #[serde(rename = "fs.named")]
    Named {
        /// The place.
        place: String,
    },
    /// Bytes of a file. They come with the answer, which says how many there are in all: `{"size": 1024}`.
    #[serde(rename = "fs.read")]
    Read {
        /// The file's path.
        path: String,
        /// Where they begin.
        #[serde(default)]
        at: u64,
        /// How many there should be. There are fewer at the file's end, and when they are too many for one answer.
        length: Option<u64>,
    },
    /// How much there is in a folder: `{"size": 1024, "files": 2}`.
    #[serde(rename = "fs.total")]
    Total {
        /// The folder's path.
        path: String,
    },
    /// A text that only the same bytes have.
    #[serde(rename = "fs.hash")]
    Hash {
        /// The file's path.
        path: String,
        /// Where the bytes begin.
        #[serde(default)]
        at: u64,
        /// How many there are, if not all to the end.
        length: Option<u64>,
    },
    /// What tells a file or a folder from every other, whatever it is called: `{"id": "1a-2b", "links": 2}`. That many
    /// names it has.
    #[serde(rename = "fs.identity")]
    Identity {
        /// Its path.
        path: String,
    },
    /// A file to write: its number, and where it is until it is finished. Nobody sees it before that.
    #[serde(rename = "fs.create", rename_all = "camelCase")]
    Create {
        /// The path it will have. Where there is something, it gets a name that is free.
        path: String,
        /// Whether it takes the place of what is there.
        #[serde(default)]
        over: bool,
        /// Whether a program writes it, which Glint is in the way of while it has the file open.
        #[serde(default)]
        by_program: bool,
        /// When it was changed last, in milliseconds since 1970, if that isn't now.
        modified: Option<i64>,
        /// Whether a stranger sent it, so that it is marked as what comes from the internet.
        #[serde(default)]
        downloaded: bool,
    },
    /// Writes the bytes that come with this at the end of what was written so far.
    #[serde(rename = "fs.write")]
    Write {
        /// The file's number.
        file: u64,
    },
    /// The file is whole, and goes to its place. The answer is its [`Item`].
    #[serde(rename = "fs.finish")]
    Finish {
        /// Its number.
        file: u64,
    },
    /// Nothing comes of the file.
    #[serde(rename = "fs.drop")]
    Drop {
        /// Its number.
        file: u64,
    },
    /// Makes a folder. The answer is its [`Item`].
    #[serde(rename = "fs.make")]
    Make {
        /// Its path.
        path: String,
    },
    /// Makes a folder for what nobody needs any more once the call is over that it is for. The answer is its [`Item`].
    #[serde(rename = "fs.temporary")]
    Temporary {
        /// That call.
        #[serde(rename = "for")]
        owner: Option<u64>,
    },
}

/// What the code asks for to find what is below a folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum FindAsk {
    /// Begins to look, and gives a number for that.
    #[serde(rename = "find.start")]
    Start {
        /// The call whose end is that of this too.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// The folder's path.
        path: String,
        /// The names of what is looked for. A `*` in one stands for any text.
        names: Option<Vec<String>>,
        /// Its extensions, without the dot. What has one of the names or of these is found.
        types: Option<Vec<String>>,
        /// The names of the folders that nothing is looked for in.
        #[serde(default)]
        skip: Vec<String>,
    },
    /// What was found since the last time, and which folders couldn't be read:
    /// `{"items": [], "missed": [{"item": {}, "why": "Access is denied"}], "isDone": true}`.
    #[serde(rename = "find.next")]
    Next {
        /// The number.
        find: u64,
    },
    /// Nobody wants more of it.
    #[serde(rename = "find.drop")]
    Drop {
        /// The number.
        find: u64,
    },
}

/// What the code asks for of a picture. The bytes that come with it are those the picture is made of, if there are any.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum PictureAsk {
    /// How large it is: `{"width": 2, "height": 1}`.
    #[serde(rename = "picture.size")]
    Size {
        /// The call that it is for.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// The picture.
        picture: Picture,
    },
    /// Its pixels, which come with its size: row by row, each its red, green, blue and alpha.
    #[serde(rename = "picture.pixels")]
    Pixels {
        /// The call that it is for.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// The picture.
        picture: Picture,
    },
    /// The bytes of a file that has it, and how many there are: `{"size": 9000000, "rest": 7}`. The first of them come with
    /// that, and the others are asked for by the number of the `rest`, which is null when there are none.
    #[serde(rename = "picture.encode")]
    Encode {
        /// The call that it is for.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// The picture.
        picture: Picture,
        /// Which kind of file.
        #[serde(rename = "as")]
        format: Format,
        /// How good it is, from 1 to 100, where that makes the file smaller.
        #[serde(default = "good")]
        quality: f64,
    },
    /// The next bytes of a file. With the last of them it is forgotten.
    #[serde(rename = "picture.rest")]
    Rest {
        /// Its number.
        rest: u64,
    },
}

/// The kinds of files that a picture can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Every pixel as it is.
    Png,
    /// Small, for photos. Nothing in it is transparent.
    Jpeg,
    /// Every pixel as it is, for print.
    Tiff,
    /// Every pixel as it is, and as large as that.
    Bmp,
    /// 256 colors.
    Gif,
    /// Smaller than JPEG, on a PC that can write it.
    Heic,
}

const fn good() -> f64 {
    85.0
}

/// What the code asks for of the programs it starts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum RunAsk {
    /// Starts one, and gives it a number.
    #[serde(rename = "run.start")]
    Start {
        /// The call whose end is that of the program too.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// Its name, as the plugin's `may` has it.
        program: String,
        /// What it gets, each as it is.
        #[serde(default)]
        args: Vec<String>,
        /// The path of the folder it runs in.
        folder: Option<String>,
        /// What it finds in its environment beside what Glint has there.
        env: Option<BTreeMap<String, String>>,
        /// Whether it gets something to read.
        #[serde(default)]
        input: bool,
        /// Whether it goes on to its end, though nobody waits for that any more.
        #[serde(default, rename = "toEnd")]
        to_end: bool,
    },
    /// Whether one is on this PC.
    #[serde(rename = "run.find")]
    Find {
        /// Its name, as the plugin's `may` has it.
        program: String,
    },
    /// The text that the bytes which come with this are in a console, whose programs don't all write Unicode.
    #[serde(rename = "run.text")]
    Text {},
    /// What it has written since the last time, once there is something: `{"out": 5, "code": null}`. The bytes that come
    /// with it begin with that many of its output, and the rest is what it says of errors. It has a `code` once it has
    /// ended, and there is nothing after that.
    #[serde(rename = "run.read")]
    Read {
        /// Its number.
        run: u64,
    },
    /// Gives it the bytes that come with this to read.
    #[serde(rename = "run.write")]
    Write {
        /// Its number.
        run: u64,
    },
    /// It has got all there is to read.
    #[serde(rename = "run.end")]
    End {
        /// Its number.
        run: u64,
    },
    /// Nobody wants more of it. It ends with that, unless it is one that goes on to its end.
    #[serde(rename = "run.stop")]
    Stop {
        /// Its number.
        run: u64,
    },
}

/// What the code asks for of other computers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum NetAsk {
    /// Begins a request, and gives it a number.
    #[serde(rename = "net.begin")]
    Begin {
        /// The call whose end is that of the request too.
        #[serde(rename = "for")]
        owner: Option<u64>,
        /// What it is.
        #[serde(flatten)]
        request: Request,
    },
    /// Sends the bytes that come with this, after those that were sent.
    #[serde(rename = "net.write")]
    Write {
        /// The request's number.
        net: u64,
    },
    /// These were all.
    #[serde(rename = "net.end")]
    End {
        /// The request's number.
        net: u64,
    },
    /// The answer's head, once it is there: `{"status": 200, "statusText": "OK", "headers": [], "url": ""}`.
    #[serde(rename = "net.answer")]
    Answer {
        /// The request's number.
        net: u64,
    },
    /// What has come of its body since the last time, once there is something. Without bytes it was all.
    #[serde(rename = "net.read")]
    Read {
        /// The request's number.
        net: u64,
    },
    /// Nobody wants more of it.
    #[serde(rename = "net.drop")]
    Drop {
        /// The request's number.
        net: u64,
    },
    /// Looks for the devices in the person's network that answer at a port: `["192.168.1.7"]`.
    #[serde(rename = "net.nearby")]
    Nearby {
        /// The port.
        port: u16,
    },
}

/// What another computer is asked for, as a `Request` of the Fetch standard has it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Request {
    /// The address.
    pub url: String,
    /// `GET`, or what else is wanted.
    pub method: String,
    /// What to do when the answer is somewhere else.
    #[serde(default)]
    pub redirect: Redirect,
    /// Its headers, each its name and what it says.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// How many bytes are sent with it, if that is known.
    pub length: Option<u64>,
    /// Whether any are.
    #[serde(default)]
    pub body: bool,
}

/// What a request does when it is sent elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Redirect {
    /// It goes there.
    #[default]
    Follow,
    /// It fails.
    Error,
    /// The code gets the answer that says so.
    Manual,
}

/// What the code asks for of what it keeps.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum KeptAsk {
    /// What was kept under a name, or null.
    #[serde(rename = "store.get")]
    Get {
        /// The name.
        key: String,
    },
    /// Keeps something under a name, or nothing any more.
    #[serde(rename = "store.set")]
    Set {
        /// The name.
        key: String,
        /// What to keep. Null takes away what was there.
        #[serde(default)]
        value: Json,
    },
}

/// What the code asks for of the passwords and keys it keeps.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum SecretAsk {
    /// What was kept under a name, or null.
    #[serde(rename = "secret.get")]
    Get {
        /// The name.
        key: String,
    },
    /// Keeps something under a name, or nothing any more.
    #[serde(rename = "secret.set")]
    Set {
        /// The name.
        key: String,
        /// What to keep. Null takes away what was there.
        value: Option<String>,
    },
}

/// Without what is kept, which no log should have.
impl std::fmt::Debug for SecretAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (what, key) = match self {
            Self::Get { key } => ("Get", key),
            Self::Set { key, .. } => ("Set", key),
        };
        f.debug_tuple(what).field(key).finish()
    }
}

/// What the code asks for of the folders and files that the person picked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum PickedAsk {
    /// Has the person pick a folder. The answer is its [`Item`], or null when they don't want to.
    #[serde(rename = "folders.pick")]
    Folder {
        /// The number of the page that this is for.
        page: u64,
        /// What the folder is wanted for.
        title: Option<String>,
    },
    /// The same for a file.
    #[serde(rename = "files.pick")]
    File {
        /// The number of the page that this is for.
        page: u64,
        /// What the file is wanted for.
        title: Option<String>,
        /// The extensions of those that it can be, without the dot. None are all.
        types: Option<Vec<String>>,
    },
    /// All folders there are, as [`Item`]s.
    #[serde(rename = "folders.all")]
    Folders {},
    /// All files there are, likewise.
    #[serde(rename = "files.all")]
    Files {},
    /// The plugin doesn't need one of them any more.
    #[serde(rename = "folders.forget", alias = "files.forget")]
    Forget {
        /// Its path.
        path: String,
    },
}

/// What the code asks for of the servers that the person added.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ServerAsk {
    /// Asks the person whether the plugin may reach this one. The answer is yes or no.
    #[serde(rename = "servers.add")]
    Add {
        /// The number of the page that this is for.
        page: u64,
        /// Its address up to the first `/`: `https://files.example.com:8443`.
        address: String,
    },
    /// The addresses of all there are.
    #[serde(rename = "servers.all")]
    All {},
    /// The plugin doesn't need one any more.
    #[serde(rename = "servers.forget")]
    Forget {
        /// Its address.
        address: String,
    },
}

/// What the code asks for of the window that shows its page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum WindowAsk {
    /// Opens a file with its program, or a folder in a tab.
    #[serde(rename = "open")]
    Open {
        /// The number of the page that this is for.
        page: u64,
        /// The path.
        path: String,
        /// The name of a program, as the plugin's `may` has it, that opens it instead. That is for the person to go on
        /// with, and has nothing more to do with the plugin.
        with: Option<String>,
        /// What the program gets before the path, each as it is.
        #[serde(default)]
        args: Vec<String>,
    },
    /// Shows a file or a folder where it is.
    #[serde(rename = "reveal")]
    Reveal {
        /// The number of the page that this is for.
        page: u64,
        /// Its path.
        path: String,
    },
    /// Opens a web address in the browser.
    #[serde(rename = "visit")]
    Visit {
        /// The number of the page that this is for.
        page: u64,
        /// The address, with all that is in it.
        address: String,
    },
    /// Puts a text on the clipboard.
    #[serde(rename = "copy")]
    Copy {
        /// The number of the page that this is for.
        page: u64,
        /// The text.
        text: String,
    },
    /// Shows the person what is to be done with their files, and does it once they agree. The answer is the numbers of
    /// the steps that were done.
    #[serde(rename = "plan")]
    Plan {
        /// The number of the page that this is for.
        page: u64,
        /// What it is all for.
        title: String,
        /// One thing after another.
        steps: Vec<Step>,
    },
    /// Has all thumbnails of the plugin's drawn anew, as it draws them in another way from now on.
    #[serde(rename = "renew")]
    Renew {
        /// The number of the page that this is for.
        page: u64,
    },
}

/// One thing that is to be done with an item, by its path.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// It goes to the recycle bin.
    Recycle {
        /// The item.
        #[serde(rename = "recycle")]
        path: String,
    },
    /// It gets another name.
    Rename {
        /// The item.
        #[serde(rename = "rename")]
        path: String,
        /// The name.
        to: String,
    },
    /// It goes to another folder.
    Move {
        /// The item.
        #[serde(rename = "move")]
        path: String,
        /// The folder's path. It needn't be there yet.
        to: String,
    },
    /// There is one like it in another folder.
    Copy {
        /// The item.
        #[serde(rename = "copy")]
        path: String,
        /// The folder's path. It needn't be there yet.
        to: String,
    },
}

/// What a plugin's code tells without an answer.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum Word {
    /// This is on its page now. The page's pictures are in the bytes that come with it.
    #[serde(rename = "show")]
    Show {
        /// The number of the page.
        page: u64,
        /// [`super::page::Page::version`].
        #[serde(default)]
        version: u64,
        /// What [`super::page::Page::read`] reads.
        shown: Json,
    },
    /// How far a command or what was pressed on its page is.
    #[serde(rename = "progress")]
    Progress {
        /// The number of the page.
        page: u64,
        /// How far.
        #[serde(flatten)]
        far: Progress,
    },
    /// The page is done with.
    #[serde(rename = "close")]
    Close {
        /// Its number.
        page: u64,
    },
    /// The person should know this. It is shown for a moment.
    #[serde(rename = "notify")]
    Notify {
        /// The number of the page that says so.
        page: u64,
        /// A line or two.
        text: String,
    },
}

impl Word {
    /// What is told by `method` with `params`.
    ///
    /// # Errors
    ///
    /// When there is no such method, or it needs other params.
    pub fn read(method: &str, params: Json) -> Result<Self, Failure> {
        meant(method, params)
    }
}

/// What `method` with `params` is as a `T`, which is written with both of them.
///
/// # Errors
///
/// When it is none.
fn meant<T: DeserializeOwned>(method: &str, params: Json) -> Result<T, Failure> {
    let whole = Map::from_iter([("method".to_owned(), method.into()), ("params".to_owned(), params)]);
    serde_json::from_value(whole.into()).map_err(|error| Failure::Broken(format!("{method}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_asked_and_told_has_a_name_and_what_it_needs() {
        assert_eq!(
            Ask::read("fs.read", json!({"path": "C:\\a.txt", "at": 5})),
            Ok(Ask::File(FileAsk::Read {
                path: "C:\\a.txt".into(),
                at: 5,
                length: None
            }))
        );
        assert_eq!(
            Ask::read("store.set", json!({"key": "last"})),
            Ok(Ask::Kept(KeptAsk::Set {
                key: "last".into(),
                value: Json::Null
            }))
        );
        assert_eq!(
            Word::read("progress", json!({"page": 3, "done": 1, "of": 4})),
            Ok(Word::Progress {
                page: 3,
                far: Progress {
                    done: 1.0,
                    of: Some(4.0),
                    text: None
                }
            })
        );
        for (method, params) in [
            ("fs.read", json!({})),
            ("fs.read", json!(null)),
            ("fs.format", json!({"path": "C:\\"})),
            ("format", json!({"path": "C:\\"})),
            ("format.c", json!({})),
        ] {
            let asked = Ask::read(method, params);
            assert!(
                matches!(&asked, Err(Failure::Broken(why)) if why.starts_with(method)),
                "{asked:?}"
            );
        }
        assert!(Word::read("show", json!({"page": 1, "shown": []})).is_ok());
        assert!(Word::read("show", json!({"shown": []})).is_err());
    }

    /// As the module `glint` writes them (`plugin-sdk/files.js`, `run.js`, `net.js`, `person.js`, `picture.js` and
    /// `serve.js`), where what isn't given is left out.
    #[test]
    fn the_module_glint_is_understood() {
        let run =
            json!({"for": 3, "program": "git", "args": ["status"], "folder": "C:\\a", "input": false, "toEnd": true});
        assert_eq!(
            Ask::read("run.start", run),
            Ok(Ask::Run(RunAsk::Start {
                owner: Some(3),
                program: "git".into(),
                args: vec!["status".into()],
                folder: Some("C:\\a".into()),
                env: None,
                input: false,
                to_end: true
            }))
        );
        assert_eq!(Ask::read("run.text", json!({})), Ok(Ask::Run(RunAsk::Text {})));
        let request = json!({
            "for": 3, "url": "https://example.com/a", "method": "PUT", "redirect": "manual",
            "headers": [["accept", "*/*"]], "length": 5, "body": true
        });
        assert_eq!(
            Ask::read("net.begin", request),
            Ok(Ask::Net(NetAsk::Begin {
                owner: Some(3),
                request: Request {
                    url: "https://example.com/a".into(),
                    method: "PUT".into(),
                    redirect: Redirect::Manual,
                    headers: vec![("accept".into(), "*/*".into())],
                    length: Some(5),
                    body: true
                }
            }))
        );
        assert_eq!(
            Ask::read("net.nearby", json!({"port": 53317})),
            Ok(Ask::Net(NetAsk::Nearby { port: 53317 }))
        );
        let create = json!({"path": "C:\\a.mp3", "over": false, "byProgram": true, "modified": 5, "downloaded": true});
        assert_eq!(
            Ask::read("fs.create", create),
            Ok(Ask::File(FileAsk::Create {
                path: "C:\\a.mp3".into(),
                over: false,
                by_program: true,
                modified: Some(5),
                downloaded: true
            }))
        );
        assert_eq!(
            Ask::read("fs.temporary", json!({"for": 3})),
            Ok(Ask::File(FileAsk::Temporary { owner: Some(3) }))
        );
        let picture = json!({"file": "C:\\a.png", "changed": 5});
        assert_eq!(
            Ask::read("picture.encode", json!({"for": 4, "picture": picture, "as": "jpeg"})),
            Ok(Ask::Picture(PictureAsk::Encode {
                owner: Some(4),
                picture: serde_json::from_value(picture).expect("a picture"),
                format: Format::Jpeg,
                quality: 85.0
            }))
        );
        let find = json!({"path": "C:\\a", "names": ["*.sln"], "skip": ["node_modules"]});
        assert_eq!(
            Ask::read("find.start", find),
            Ok(Ask::Find(FindAsk::Start {
                owner: None,
                path: "C:\\a".into(),
                names: Some(vec!["*.sln".into()]),
                types: None,
                skip: vec!["node_modules".into()]
            }))
        );
        assert_eq!(
            Ask::read("folders.all", json!({})),
            Ok(Ask::Picked(PickedAsk::Folders {}))
        );
        assert_eq!(
            Ask::read("folders.pick", json!({"page": 3})),
            Ok(Ask::Picked(PickedAsk::Folder { page: 3, title: None }))
        );
        assert_eq!(
            Ask::read("files.pick", json!({"page": 3, "title": "A logo", "types": ["png"]})),
            Ok(Ask::Picked(PickedAsk::File {
                page: 3,
                title: Some("A logo".into()),
                types: Some(vec!["png".into()])
            }))
        );
        for forget in ["folders.forget", "files.forget"] {
            assert_eq!(
                Ask::read(forget, json!({"path": "C:\\a"})),
                Ok(Ask::Picked(PickedAsk::Forget { path: "C:\\a".into() }))
            );
        }
        assert_eq!(
            Ask::read("visit", json!({"page": 3, "address": "https://example.com/"})),
            Ok(Ask::Window(WindowAsk::Visit {
                page: 3,
                address: "https://example.com/".into()
            }))
        );
        assert_eq!(
            Ask::read("servers.add", json!({"page": 3, "address": "https://a.example.com"})),
            Ok(Ask::Server(ServerAsk::Add {
                page: 3,
                address: "https://a.example.com".into()
            }))
        );
    }

    #[test]
    fn a_plan_has_one_thing_after_another() {
        let steps = json!([
            {"recycle": "C:\\a"}, {"rename": "C:\\b", "to": "c"}, {"move": "C:\\d", "to": "C:\\e"},
            {"copy": "C:\\d", "to": "C:\\e"}
        ]);
        let path = |path: &str| path.to_owned();
        assert_eq!(
            Ask::read("plan", json!({"page": 3, "title": "Tidy up", "steps": steps})),
            Ok(Ask::Window(WindowAsk::Plan {
                page: 3,
                title: "Tidy up".into(),
                steps: vec![
                    Step::Recycle { path: path("C:\\a") },
                    Step::Rename {
                        path: path("C:\\b"),
                        to: path("c")
                    },
                    Step::Move {
                        path: path("C:\\d"),
                        to: path("C:\\e")
                    },
                    Step::Copy {
                        path: path("C:\\d"),
                        to: path("C:\\e")
                    },
                ]
            }))
        );
        for wrong in [json!([{"delete": "C:\\a"}]), json!([{"rename": "C:\\a"}])] {
            assert!(Ask::read("plan", json!({"page": 3, "title": "Tidy up", "steps": wrong})).is_err());
        }
    }

    #[test]
    fn a_program_can_open_something_for_the_person() {
        let by_itself = json!({"page": 3, "path": "C:\\a"});
        let open = |with: Option<&str>, args: &[&str]| {
            Ok(Ask::Window(WindowAsk::Open {
                page: 3,
                path: "C:\\a".into(),
                with: with.map(Into::into),
                args: args.iter().copied().map(Into::into).collect(),
            }))
        };
        assert_eq!(Ask::read("open", by_itself), open(None, &[]));
        let with = json!({"page": 3, "path": "C:\\a", "with": "code", "args": ["--new-window"]});
        assert_eq!(Ask::read("open", with), open(Some("code"), &["--new-window"]));
    }

    #[test]
    fn thumbnails_are_drawn_anew_for_a_page() {
        let renews = Ask::read("renew", json!({"page": 3}));
        assert_eq!(renews, Ok(Ask::Window(WindowAsk::Renew { page: 3 })));
        assert!(Ask::read("renew", json!({})).is_err());
    }

    #[test]
    fn no_log_has_a_password() {
        let ask = Ask::read("secret.set", json!({"key": "server", "value": "1234"}));
        assert_eq!(format!("{ask:?}"), r#"Ok(Secret(Set("server")))"#);
    }

    #[test]
    fn an_item_is_named_as_code_names_things() {
        let item = Item {
            path: "C:\\a".into(),
            name: "a".into(),
            is_folder: true,
            size: 0,
            modified: 5,
            is_link: false,
            is_hidden: true,
            is_online: false,
        };
        assert_eq!(
            serde_json::to_value(item).expect("json"),
            json!({
                "path": "C:\\a", "name": "a", "isFolder": true, "size": 0, "modified": 5, "isLink": false,
                "isHidden": true, "isOnline": false
            })
        );
    }
}
