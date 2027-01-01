//! What a plugin reaches beyond Glint in a test: programs and other computers. A test says what they answer.

use super::files::{Answer, Files};
use crate::wire::Failure;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

/// How a program was started.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Started {
    /// What it got, each as it is.
    pub args: Vec<String>,
    /// The folder that it runs in.
    pub folder: Option<String>,
    /// What it finds in its environment.
    pub env: BTreeMap<String, String>,
    /// What it got to read.
    pub input: Vec<u8>,
}

/// What a program says, and how it ends.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Played {
    /// Its output, which comes in these parts.
    pub out: Vec<Vec<u8>>,
    /// What it says of its errors.
    pub errors: Vec<u8>,
    /// The code that it ends with.
    pub code: i64,
}

impl From<&str> for Played {
    fn from(text: &str) -> Self {
        Self {
            out: vec![text.as_bytes().to_vec()],
            ..Self::default()
        }
    }
}

/// What does for a test what a program would. It can read and write whatever there is.
type Plays = Box<dyn FnMut(&Started, &RefCell<Files>) -> Played>;

/// A program that runs.
struct Runs {
    program: String,
    started: Started,
    /// Whether it has got all that there is to read.
    is_whole: bool,
    says: Option<(VecDeque<Vec<u8>>, Played)>,
}

/// The programs on the PC.
#[derive(Default)]
pub struct Programs {
    all: BTreeMap<String, Plays>,
    running: BTreeMap<u64, Runs>,
    last: u64,
    /// How each of them was started, in order, by its name.
    pub started: Vec<(String, Started)>,
}

impl Programs {
    /// From now on the program `name` is there, and `plays` says what it does.
    pub fn add(&mut self, name: &str, plays: impl FnMut(&Started, &RefCell<Files>) -> Played + 'static) {
        self.all.insert(name.to_owned(), Box::new(plays));
    }

    /// What the plugin asks for with `run.<what>`.
    pub(super) fn says(&mut self, what: &str, params: &Json, bytes: &[u8], files: &RefCell<Files>) -> Answer {
        let name = params["program"].as_str().unwrap_or_default();
        let run = params["run"].as_u64().unwrap_or(0);
        if matches!(what, "start" | "find") && !files.borrow().may("run", name) {
            return Err(Failure::Refused(format!(
                "{name}: nothing in \"may\" lets the plugin run it"
            )));
        }
        let plainly = |answer: Json| Ok((answer, Vec::new()));
        match what {
            "find" => plainly(json!(self.all.contains_key(name))),
            "start" => {
                if !self.all.contains_key(name) {
                    return Err(Failure::Said(format!("{name} isn't on this PC")));
                }
                let env = params["env"].as_object().into_iter().flatten();
                let env = env.map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_owned()));
                let args = params["args"].as_array().into_iter().flatten().filter_map(Json::as_str);
                let started = Started {
                    args: args.map(str::to_owned).collect(),
                    folder: params["folder"].as_str().map(str::to_owned),
                    env: env.collect(),
                    input: Vec::new(),
                };
                self.last += 1;
                let runs = Runs {
                    program: name.to_owned(),
                    started,
                    is_whole: params["input"] != true,
                    says: None,
                };
                self.running.insert(self.last, runs);
                plainly(json!(self.last))
            }
            "write" => {
                self.at(run).started.input.extend_from_slice(bytes);
                plainly(Json::Null)
            }
            "end" => {
                self.at(run).is_whole = true;
                plainly(Json::Null)
            }
            "read" => Ok(self.reads(run, files)),
            "stop" => {
                self.running.remove(&run);
                plainly(Json::Null)
            }
            // Text that isn't in UTF-8: what a console in Western Europe has for it.
            "text" => plainly(json!(bytes.iter().copied().map(char::from).collect::<String>())),
            _ => panic!("there is no `run.{what}`"),
        }
    }

    fn at(&mut self, run: u64) -> &mut Runs {
        self.running.get_mut(&run).expect("a program that runs")
    }

    fn reads(&mut self, run: u64, files: &RefCell<Files>) -> (Json, Vec<u8>) {
        let mut runs = self.running.remove(&run).expect("a program that runs");
        if !runs.is_whole {
            // It waits for what it has to read.
            self.running.insert(run, runs);
            return (json!({ "out": 0, "code": null }), Vec::new());
        }
        let (mut parts, played) = runs.says.take().unwrap_or_else(|| {
            self.started.push((runs.program.clone(), runs.started.clone()));
            let plays = self.all.get_mut(&runs.program).expect("a program that is there");
            let mut played = plays(&runs.started, files);
            (std::mem::take(&mut played.out).into(), played)
        });
        if let Some(part) = parts.pop_front() {
            let answer = json!({ "out": part.len(), "code": null });
            runs.says = Some((parts, played));
            self.running.insert(run, runs);
            return (answer, part);
        }
        (json!({ "out": 0, "code": played.code }), played.errors)
    }
}

/// What another computer is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Asked {
    /// The address.
    pub url: String,
    /// "GET", or what else is wanted.
    pub method: String,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// What came with it.
    pub body: Vec<u8>,
}

/// What it answers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Replied {
    /// The code that says how it went.
    pub status: u16,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// What is in it.
    pub body: Vec<u8>,
}

/// A request that is under way.
struct Request {
    asked: Asked,
    is_sent: bool,
    rest: Option<Vec<u8>>,
}

/// What answers for all other computers.
type Replies = Box<dyn FnMut(&Asked) -> Result<Replied, String>>;

/// The other computers that there are, and those that the plugin may reach.
#[derive(Default)]
pub struct Others {
    replies: Option<Replies>,
    requests: BTreeMap<u64, Request>,
    last: u64,
    /// The servers that the person lets the plugin reach.
    pub servers: Vec<String>,
    /// The devices in the person's network.
    pub devices: Vec<String>,
}

impl Others {
    /// From now on `replies` answers for all of them.
    pub fn answer(&mut self, replies: impl FnMut(&Asked) -> Result<Replied, String> + 'static) {
        self.replies = Some(Box::new(replies));
    }

    /// What the plugin asks for with `net.<what>` and `servers.<what>`.
    pub(super) fn says(&mut self, part: &str, what: &str, params: &Json, bytes: &[u8], files: &Files) -> Answer {
        let net = params["net"].as_u64().unwrap_or(0);
        let plainly = |answer: Json| Ok((answer, Vec::new()));
        let address = params["address"].as_str().unwrap_or_default();
        match (part, what) {
            ("servers", "add") if !files.may("reach", "added") => {
                Err(Failure::Refused("nothing in \"may\" is about \"added\" servers".into()))
            }
            ("servers", "add") => {
                if !self.servers.iter().any(|server| server == address) {
                    self.servers.push(address.to_owned());
                }
                plainly(json!(true))
            }
            ("servers", "all") => plainly(json!(self.servers)),
            ("servers", _) => {
                self.servers.retain(|server| server != address);
                plainly(Json::Null)
            }
            (_, "nearby") if files.may("reach", "nearby") => plainly(json!(self.devices)),
            (_, "nearby") => Err(Failure::Refused(
                "nothing in \"may\" lets the plugin reach devices nearby".into(),
            )),
            (_, "begin") => self.begins(params, files),
            (_, "write") => {
                self.at(net).asked.body.extend_from_slice(bytes);
                plainly(Json::Null)
            }
            (_, "end") => {
                self.at(net).is_sent = true;
                plainly(Json::Null)
            }
            (_, "answer") => self.answers(net),
            (_, "read") => {
                let rest = self.at(net).rest.as_mut().expect("the head of the answer comes first");
                let part: Vec<u8> = rest.drain(..rest.len().min(1 << 20)).collect();
                if part.is_empty() {
                    self.requests.remove(&net);
                }
                Ok((Json::Null, part))
            }
            (_, "drop") => {
                self.requests.remove(&net);
                plainly(Json::Null)
            }
            _ => panic!("there is no `{part}.{what}`"),
        }
    }

    fn at(&mut self, net: u64) -> &mut Request {
        self.requests.get_mut(&net).expect("a request that is under way")
    }

    fn begins(&mut self, params: &Json, files: &Files) -> Answer {
        let url = params["url"].as_str().unwrap_or_default();
        let origin = crate::net::origin_of(url).unwrap_or_default();
        let host = origin.split_once("://").map_or("", |(_, host)| host);
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        let is_named = origin.starts_with("https:") && files.may("reach", host);
        let is_added = files.may("reach", "added") && self.servers.contains(&origin);
        let is_near = files.may("reach", "nearby") && self.devices.iter().any(|device| device == host);
        if !(is_named || is_added || is_near) {
            return Err(Failure::Refused(format!(
                "{host}: nothing in \"may\" lets the plugin reach it"
            )));
        }
        let header = |header: &Json| {
            let part = |at: usize| header[at].as_str().unwrap_or_default().to_owned();
            (part(0), part(1))
        };
        self.last += 1;
        let request = Request {
            asked: Asked {
                url: url.to_owned(),
                method: params["method"].as_str().unwrap_or_default().to_owned(),
                headers: params["headers"].as_array().into_iter().flatten().map(header).collect(),
                body: Vec::new(),
            },
            is_sent: params["body"] != true,
            rest: None,
        };
        self.requests.insert(self.last, request);
        Ok((json!(self.last), Vec::new()))
    }

    fn answers(&mut self, net: u64) -> Answer {
        let request = self.requests.get_mut(&net).expect("a request that is under way");
        assert!(
            request.is_sent,
            "the plugin says when it has sent all: {:?}",
            request.asked
        );
        let asked = request.asked.clone();
        let Some(replies) = &mut self.replies else {
            panic!("nobody answers at {} in this test", asked.url);
        };
        let Replied { status, headers, body } = replies(&asked).map_err(Failure::Said)?;
        self.at(net).rest = Some(body);
        let head = json!({ "status": status, "statusText": "", "headers": headers, "url": asked.url });
        Ok((head, Vec::new()))
    }
}
