//! What the code asks Glint for, through the pipe and back, and what it is asked for without a page.

use super::*;
use crate::plugins::wish::{Deed, Picks};
use glint_model::plugins::Reach;
use glint_model::plugins::look::{LookAnswer, LookAsk};
use glint_model::plugins::picture::Size;
use std::fs::File;
use std::net::TcpListener;

impl Code {
    /// Does what the command `name` is there for, which asks Glint for something: on the page `page`, with the item at
    /// `path`.
    ///
    /// # Errors
    ///
    /// When that is to fail.
    pub(super) fn asks(&mut self, page: u64, name: &str, path: &Json) -> Result<Json, Failure> {
        match name {
            "finds" => {
                let find = json!({"find": self.ask("find.start", json!({"for": page, "path": path}))?});
                let mut names = String::new();
                loop {
                    let found = self.ask("find.next", find.clone())?;
                    for item in found["items"].as_array().expect("items") {
                        names.push_str(item["name"].as_str().expect("a name"));
                    }
                    if found["isDone"] == json!(true) {
                        break;
                    }
                }
                // That was all, so Glint has forgotten the search.
                let after = self.ask("find.next", find);
                Ok(json!(format!("{names} {}", after.is_err())))
            }
            "runs" => {
                let args = ["/d", "/c", "echo hi& exit 7"];
                let run = json!({"for": page, "program": "cmd", "args": args, "input": false});
                let run = self.ask("run.start", run)?;
                let mut said = Vec::new();
                loop {
                    let (answer, bytes) = self.ask_all("run.read", json!({ "run": run }))?;
                    said.extend_from_slice(&bytes);
                    if !answer["code"].is_null() {
                        let said = String::from_utf8_lossy(&said).trim().to_owned();
                        let after = self.ask("run.read", json!({ "run": run }));
                        return Ok(json!(format!("{said} {} {}", answer["code"], after.is_err())));
                    }
                }
            }
            "reaches" => self.reaches(page, path),
            "picks" => {
                let folder = self.ask("folders.pick", json!({"page": page, "title": "Photos"}))?;
                if folder.is_null() {
                    return Ok(json!("none"));
                }
                Ok(self.ask("fs.list", json!({"path": folder["path"]}))?[0]["name"].clone())
            }
            "picks a file" => self.picks_a_file(page),
            "picked" => Ok(json!(self.ask("folders.all", json!({}))?.to_string())),
            "leads" => self.leads(page, path),
            "renews" => Ok(json!(self.ask("renew", json!({"page": page}))?.to_string())),
            "wears" => {
                let theme = json!({"glint": "theme", "version": 1, "name": "Dusk", "style": {}});
                let params = json!({"page": page, "theme": theme, "dark": true});
                Ok(json!(match self.ask("look.wear", params) {
                    Ok(worn) => format!("worn {worn}"),
                    Err(Failure::Said(why)) => why,
                    Err(why) => format!("{why:?}"),
                }))
            }
            "looks around" => self.looks_around(page, path),
            "plans" => {
                let steps = json!([{ "recycle": path }, {"rename": path, "to": "b.txt"}]);
                let plan = json!({"page": page, "title": "Clean up", "steps": steps});
                Ok(json!(self.ask("plan", plan)?.to_string()))
            }
            "plans to run" => {
                let steps = json!([{"rename": path, "to": "b.exe"}]);
                self.ask("plan", json!({"page": page, "title": "Clean up", "steps": steps}))
            }
            "opens with" => {
                let open = json!({"page": page, "path": path, "with": "git", "args": []});
                self.ask("open", open)
            }
            "pictures" => self.has_pictures(page, path),
            "shows a picture" => {
                let missing = format!("{}x", path.as_str().expect("a path"));
                let [there, missing] =
                    [path, &json!(missing)].map(|file| json!({"file": file, "changed": 0, "alt": ""}));
                Ok(json!([{ "picture": there }, { "picture": missing }]))
            }
            "makes a look" => Ok(json!([{"surface": {"kind": "contrast"}}])),
            "asks late" => {
                self.say(Said::Answer {
                    id: page,
                    answer: Ok(json!("done")),
                });
                // Glint hears both at once, so the first of these may still be in time.
                let late = [10, 100, 1_000, 10_000].into_iter().find_map(|pause| {
                    std::thread::sleep(Duration::from_millis(pause));
                    self.ask("copy", json!({"page": page, "text": "a"})).err()
                });
                self.tell("notify", json!({"page": page, "text": format!("{late:?}")}));
                Ok(json!("never"))
            }
            other => panic!("no such command: {other}"),
        }
    }

    /// Asks the server whose address is in the file at `path`, for the call `page`.
    ///
    /// # Errors
    ///
    /// When it can't.
    fn reaches(&mut self, page: u64, path: &Json) -> Result<Json, Failure> {
        let (_, address) = self.ask_all("fs.read", json!({"path": path, "at": 0, "length": 100}))?;
        let address = String::from_utf8_lossy(&address).into_owned();
        if self.ask("servers.add", json!({"page": page, "address": address}))? == json!(false) {
            return Ok(json!("no"));
        }
        let request = json!({
            "for": page, "url": address, "method": "GET", "redirect": "follow", "headers": [], "body": false,
        });
        let net = json!({"net": self.ask("net.begin", request)?});
        let status = self.ask("net.answer", net.clone())?["status"].clone();
        let (_, body) = self.ask_all("net.read", net.clone())?;
        let (_, end) = self.ask_all("net.read", net)?;
        Ok(json!(format!(
            "{status} {} {}",
            String::from_utf8_lossy(&body),
            end.len()
        )))
    }

    /// Has the person pick a file on the page `page`, and gives it back.
    ///
    /// # Errors
    ///
    /// When it can't.
    fn picks_a_file(&mut self, page: u64) -> Result<Json, Failure> {
        let pick = json!({"page": page, "title": "The logo", "types": [".SVG", "png"]});
        let file = self.ask("files.pick", pick)?;
        let all = self.ask("files.all", json!({}))?;
        assert_eq!(all[0], file);
        self.ask("files.forget", json!({"path": file["path"]}))?;
        let left = self.ask("files.all", json!({}))?;
        Ok(json!(format!("{} {left}", file["name"].as_str().expect("a name"))))
    }

    /// Shows where the item at `path` is, and opens web pages, for the page `page`.
    ///
    /// # Errors
    ///
    /// When it can't.
    fn leads(&mut self, page: u64, path: &Json) -> Result<Json, Failure> {
        self.ask("reveal", json!({"page": page, "path": path}))?;
        for address in ["https://a.example/x y", "https://b.example"] {
            self.ask("visit", json!({"page": page, "address": address}))?;
        }
        let odd = ["https://me:key@a.example/", "file:///C:/Windows", "a.example"].map(|address| {
            let visited = self.ask("visit", json!({"page": page, "address": address}));
            matches!(visited, Err(Failure::Broken(_)))
        });
        Ok(json!(format!("{odd:?}")))
    }

    /// Finds out what there is, for the call `page` with the item at `path`.
    ///
    /// # Errors
    ///
    /// When it can't.
    fn looks_around(&mut self, page: u64, path: &Json) -> Result<Json, Failure> {
        let has = |code: &mut Self, program: &str| code.ask("run.find", json!({ "program": program }));
        let programs = [has(self, "cmd")?, has(self, "no-such-program")?];
        let refused = matches!(has(self, "git"), Err(Failure::Refused(_)));
        self.asked += 1;
        let (id, method) = (self.asked, "run.text".to_owned());
        let call = Said::Call {
            id,
            method,
            params: json!({}),
        };
        let bytes: Arc<[u8]> = Arc::from(*b"plain");
        Message::with_bytes(call, bytes)
            .write(&mut self.to)
            .expect("Glint reads");
        let Some(Said::Answer { answer: Ok(text), .. }) = self.next().map(|message| message.said) else {
            panic!("no text");
        };
        let identity = self.ask("fs.identity", json!({ "path": path }))?;
        let folder = self.ask("fs.temporary", json!({ "for": page }))?;
        let inside = self.ask("fs.list", json!({"path": folder["path"]}))?;
        let links = &identity["links"];
        Ok(json!(format!("{programs:?} {refused} {text} {links} {inside}")))
    }

    /// Has Glint make pictures of the file at `path` for the call `page`: how large one is, its pixels, a file of it.
    ///
    /// # Errors
    ///
    /// When it can't.
    fn has_pictures(&mut self, page: u64, path: &Json) -> Result<Json, Failure> {
        let large = json!({"file": path, "changed": 0, "steps": [{"resize": [1400, 1200]}]});
        let size = self.ask("picture.size", json!({"for": page, "picture": large}))?;
        let small = json!({"file": path, "changed": 0});
        let (_, pixels) = self.ask_all("picture.pixels", json!({"for": page, "picture": small}))?;
        let encode = json!({"for": page, "picture": large, "as": "bmp"});
        let (file, first) = self.ask_all("picture.encode", encode)?;
        let mut bytes = first.to_vec();
        let rest = json!({"rest": file["rest"]});
        let mut pieces = 1;
        while bytes.len() < usize::try_from(file["size"].as_u64().expect("a size")).expect("not that large") {
            bytes.extend_from_slice(&self.ask_all("picture.rest", rest.clone())?.1);
            pieces += 1;
        }
        let after = self.ask("picture.rest", rest);
        let kind = String::from_utf8_lossy(&bytes[..2]).into_owned();
        Ok(json!(format!("{size} {pixels:?} {kind} {pieces} {}", after.is_err())))
    }

    /// What the code says for one of Glint's lists.
    ///
    /// # Errors
    ///
    /// When that is to fail.
    pub(super) fn lists(&mut self, method: &str, params: &Json) -> Result<Json, Failure> {
        match method {
            "columns" => {
                let item = self.ask("fs.stat", json!({"path": params["items"][0]["path"]}))?;
                Ok(json!([[params["names"][0], item["size"]]]))
            }
            "marks" => {
                let inside = self.ask("fs.list", json!({"path": params["folder"]["path"]}))?;
                let name = inside[0]["name"].as_str().expect("a file").to_owned();
                Ok(json!({ name: "M" }))
            }
            "search" if params["name"] == "waits" => Ok(json!("never")),
            "search" if params["name"] == "runs" => Ok(json!([{"title": "Go", "runs": true}])),
            _ => Ok(json!([{"title": params["text"], "open": r"C:\Windows"}])),
        }
    }
}

/// A plugin that may do all that is asked for here.
fn played(id: &str) -> Played {
    let mut played = Played::new(id, "fine");
    played.may.extend([
        Grant::Read(Read::Picked),
        Grant::Plan,
        Grant::Looks,
        Grant::Reach(Reach::Added),
        Grant::Run("cmd".into()),
        Grant::Run("no-such-program".into()),
    ]);
    played
}

impl Begun {
    /// What the code asks the person next.
    fn wish(&self) -> Wish {
        assert_eq!(self.next(), Event::Wish);
        let wish = self.session.wish().expect("it asks something");
        assert!(self.session.wish().is_none(), "it is asked once");
        wish
    }

    /// What is on its page when it is done.
    pub(super) fn ends_with(&self) -> String {
        assert_eq!(self.next(), Event::News);
        let shown = self.shown();
        assert_eq!(self.next(), Event::Done);
        shown
    }
}

#[test]
fn a_preview_and_a_place_have_pages_too() {
    let played = Played::new("run-pages", "fine");
    for (shows, method) in [(Shows::Preview, "preview"), (Shows::Place, "place")] {
        let begun = played.shows(shows, "looks");
        assert_eq!(begun.ends_with(), format!("{method} looks a.txt"));
    }
}

#[test]
fn what_a_look_is_made_with_is_only_on_the_page_of_a_plugin_that_may_change_looks() {
    let with = played("run-surface");
    let begun = with.run("makes a look");
    assert_eq!(begun.next(), Event::News);
    let page = begun.session.news().page.expect("a page");
    assert!(page.makes_looks(), "{page:?}");
    // One that may not is told so in its place: the page would change the look under the person's hand.
    let without = Played::new("run-no-surface", "fine");
    let shown = without.page_of("makes a look");
    assert!(shown.contains("`looks`"), "{shown}");
    let log = log("run-no-surface").join(" ");
    assert!(log.contains("`looks`"), "{log}");
}

#[test]
fn what_is_begun_for_the_code_ends_when_it_has_all_of_it() {
    let mut played = played("run-begins");
    std::fs::create_dir(played.scratch.path().join("folder")).unwrap();
    std::fs::write(played.scratch.path().join("folder/b.txt"), "").unwrap();
    played.chosen = "folder";
    assert_eq!(played.page_of("finds"), "b.txt true");
    assert_eq!(played.page_of("runs"), "hi 7 true");
}

/// A plugin for which a picture was chosen: a red pixel, and a blue one at its right.
pub(super) fn played_with_a_picture(id: &str) -> Played {
    let mut played = Played::new(id, "fine");
    let file = File::create(played.scratch.path().join("a.png")).unwrap();
    let mut encoder = png::Encoder::new(file, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    writer.finish().unwrap();
    played.chosen = "a.png";
    played
}

#[test]
fn the_code_has_pictures_made_for_it() {
    let played = played_with_a_picture("run-pictures");
    let expected = r#"{"width":1400,"height":1200,"pages":1} [255, 0, 0, 255, 0, 0, 255, 255] BM 2 true"#;
    assert_eq!(played.page_of("pictures"), expected);
}

#[test]
fn a_picture_on_a_page_is_drawn_for_its_place() {
    let played = played_with_a_picture("run-draws");
    let begun = played.run("shows a picture");
    assert_eq!(begun.next(), Event::News);
    let page = begun.session.news().page.expect("a page");
    let [there, missing] = page.pictures().collect::<Vec<_>>()[..] else {
        panic!("two pictures");
    };
    let draw = |picture: &Picture| {
        let frame = Frame {
            size: Size { width: 1, height: 1 },
            density: 1.0,
        };
        block_on(begun.session.draw(picture.clone(), frame))
    };
    let drawn = draw(there).expect("it can be drawn");
    assert_eq!((drawn.pixels.width, drawn.pixels.height), (1, 1));
    assert_eq!(drawn.size, Size { width: 2, height: 1 });
    assert_eq!(draw(missing), None);
    let log = log("run-draws").join(" ");
    assert!(log.contains("a.pngx"), "{log}");
}

#[test]
fn the_person_is_asked_for_a_folder_and_can_take_it_back() {
    let played = played("run-picks");
    let folder = Scratch::new("run-picks-folder");
    std::fs::write(folder.path().join("inside.txt"), "").unwrap();
    let begun = played.run("picks");
    let Wish::Pick { what, title, answer } = begun.wish() else {
        panic!("another wish");
    };
    assert_eq!((what, title.as_deref()), (Picks::Folder, Some("Photos")));
    answer.give(Some(folder.path().to_owned()));
    assert_eq!(begun.ends_with(), "inside.txt");
    // It has the folder from then on, and another process of its code has too.
    assert!(played.page_of("picked").contains("run-picks-folder"));
    let given = played.code().given;
    assert_eq!(Record::at(given.clone()).picked(), [(folder.path().to_owned(), true)]);
    take_back("run-picks", given, Kind::Folder, &into_text(folder.path())).expect("it is written down");
    assert_eq!(played.page_of("picked"), "[]");

    let begun = played.run("picks");
    let Wish::Pick { answer, .. } = begun.wish() else {
        panic!("another wish");
    };
    answer.give(None);
    assert_eq!(begun.ends_with(), "none");
    // Whoever closes the question without an answer doesn't want to either.
    let begun = played.run("picks");
    drop(begun.wish());
    assert_eq!(begun.ends_with(), "none");
}

#[test]
fn the_window_answers_what_the_code_asks_of_the_look() {
    let allowed = played("run-looks");
    let answers = |answer: Option<Result<LookAnswer, String>>| {
        let begun = allowed.run("wears");
        assert_eq!(begun.next(), Event::Look);
        let asked = begun.session.look().expect("it asks something");
        assert!(begun.session.look().is_none(), "it is asked once");
        let LookAsk::Wear { theme, dark, .. } = &asked.ask else {
            panic!("{:?}", asked.ask);
        };
        assert_eq!((theme.name.as_str(), *dark), ("Dusk", Some(true)));
        if let Some(answer) = answer {
            asked.answer.give(answer);
        } else {
            drop(asked);
        }
        begun.ends_with()
    };
    assert_eq!(answers(Some(Ok(LookAnswer::Nothing))), "worn null");
    assert_eq!(answers(Some(Err("Not now".into()))), "Not now");
    assert_eq!(answers(None), "Cancelled");
    // A look at a file is no reason to change the look of Glint, and who didn't ask for that may not at all.
    let looked = allowed.shows(Shows::Preview, "wears").ends_with();
    assert!(looked.contains("a preview changes nothing by itself"), "{looked}");
    let refused = Played::new("run-no-looks", "fine").page_of("wears");
    assert!(refused.contains("`looks` of Glint"), "{refused}");
}

#[test]
fn a_file_is_picked_among_those_of_its_types() {
    let played = played("run-picks-file");
    let logo = played.scratch.path().join("Logo.svg");
    std::fs::write(&logo, "").unwrap();
    let begun = played.run("picks a file");
    let Wish::Pick { what, title, answer } = begun.wish() else {
        panic!("another wish");
    };
    let types = ["svg", "png"].map(String::from).into();
    assert_eq!((what, title.as_deref()), (Picks::File(types), Some("The logo")));
    // Whoever picks it can write it otherwise.
    answer.give(Some(logo.with_file_name("logo.SVG")));
    assert_eq!(begun.ends_with(), "logo.SVG []");
}

#[test]
fn where_something_is_can_be_shown_and_a_web_page_opened() {
    let mut played = played("run-leads");
    played.may.push(Grant::Reach(Reach::Host("a.example".into())));
    let begun = played.run("leads");
    assert_eq!(begun.next(), Event::Reveal(played.target().path));
    // The plugin can tell this server whatever it likes, and any other only what the person has seen.
    assert_eq!(begun.next(), Event::Visit("https://a.example/x%20y".into()));
    let Wish::Visit { address, answer } = begun.wish() else {
        panic!("another wish");
    };
    assert_eq!(address, "https://b.example/");
    answer.give(true);
    assert_eq!(begun.next(), Event::Visit(address));
    assert_eq!(begun.ends_with(), "[true, true, true]");
}

#[test]
fn the_code_finds_out_what_there_is() {
    let played = played("run-around");
    let expected = "[Bool(true), Bool(false)] true \"plain\" 1 []";
    assert_eq!(played.page_of("looks around"), expected);
}

#[test]
fn a_server_is_reached_once_the_person_lets_it() {
    let played = played("run-reaches");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::fs::write(played.scratch.path().join("a.txt"), &address).unwrap();
    std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            let mut request = BufReader::new(stream.try_clone().unwrap());
            while line != "\r\n" {
                line.clear();
                request.read_line(&mut line).unwrap();
            }
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello";
            stream.write_all(answer).unwrap();
        }
    });
    let asked = |lets: bool| {
        let begun = played.run("reaches");
        let Wish::Server {
            address: wanted,
            answer,
        } = begun.wish()
        else {
            panic!("another wish");
        };
        assert_eq!(wanted, address);
        answer.give(lets);
        begun.ends_with()
    };
    assert_eq!(asked(false), "no");
    assert_eq!(asked(true), "200 hello 0");
    // Nobody is asked twice.
    assert_eq!(played.page_of("reaches"), "200 hello 0");
}

#[test]
fn what_a_plugin_plans_is_for_the_person_to_do() {
    let played = played("run-plans");
    let begun = played.run("plans");
    let Wish::Plan { title, steps, answer } = begun.wish() else {
        panic!("another wish");
    };
    assert_eq!(title, "Clean up");
    let path = played.scratch.path().join("a.txt");
    let deeds: Vec<_> = steps.iter().map(|step| (&step.path, step.what.clone())).collect();
    assert_eq!(deeds, [(&path, Deed::Recycle), (&path, Deed::Rename("b.txt".into()))]);
    answer.give(vec![1]);
    assert_eq!(begun.ends_with(), "[1]");
    // A text can't become a program, and nobody is asked about that.
    let refused = played.run("plans to run").stopped();
    assert!(matches!(refused, Stopped::Broken(_)), "{refused:?}");
}

#[test]
fn a_plugin_gets_nothing_that_it_may_not_have() {
    let played = Played::new("run-refused", "fine");
    std::fs::write(played.scratch.path().join("a.txt"), "http://127.0.0.1").unwrap();
    for function in ["runs", "reaches", "picks", "plans", "opens with"] {
        let stopped = played.run(function).stopped();
        assert!(matches!(stopped, Stopped::Broken(_)), "{function}: {stopped:?}");
    }
}

#[test]
fn nothing_is_opened_or_asked_once_nobody_waits() {
    let played = Played::new("run-late", "fine");
    let begun = played.run("asks late");
    let notice = loop {
        match begun.next() {
            Event::News => {
                if let Some(notice) = begun.session.news().notice {
                    break notice;
                }
            }
            Event::Done | Event::Copy(_) => {}
            other => panic!("{other:?}"),
        }
    };
    assert!(notice.starts_with("Some(Refused"), "{notice}");
}

#[test]
fn what_a_list_shows_is_asked_for_without_a_page() {
    let mut played = Played::new("run-lists", "fine");
    let columns = |played: &Played| played.asks("columns", |items| json!({"names": ["size"], "items": items}));
    // It may read what was chosen, and this only is in front of somebody.
    let refused = block_on(columns(&played).answer(Duration::from_secs(60)));
    assert!(matches!(refused, Err(Stopped::Broken(_))), "{refused:?}");
    played.id = "run-lists-shown".into();
    played.may.push(Grant::Read(Read::Shown));
    let answer = block_on(columns(&played).answer(Duration::from_secs(60)));
    assert_eq!(answer, Ok(json!([["size", 4]])));

    let search = |name: &'static str| played.asks("search", move |_| json!({"name": name, "text": "win"}));
    let mut found = search("finds");
    let answer = block_on(found.answer(Duration::from_secs(60)));
    assert_eq!(answer, Ok(json!([{"title": "win", "open": r"C:\Windows"}])));
    assert_eq!(found.opens(r"C:\Windows"), None, "it may not read that");
    let mut waits = search("waits");
    let process = waits.process.clone();
    assert_eq!(block_on(waits.answer(Duration::from_millis(50))), Err(Stopped::Late));
    drop((found, waits));
    until(|| process.now().is_idle());
    assert_eq!(process.now().stage, Stage::Serving);
}

/// The function that belongs to something is in the process that found it, which stays for that.
#[test]
fn what_a_search_finds_can_do_something() {
    let mut played = Played::new("run-found", "fine");
    played.engine.patience.rest = Duration::ZERO;
    let mut search = played.asks("search", |_| json!({"name": "runs", "text": "a"}));
    assert!(block_on(search.answer(Duration::from_secs(60))).is_ok());
    let (function, number) = (search.function(3), search.number);
    let process = search.process.clone();
    drop(search);
    until(|| process.now().calls.is_empty());
    std::thread::sleep(Duration::from_millis(100));
    let begun = Begun::by(|events| function.open(events));
    assert_eq!(begun.ends_with(), format!("found by {number} at 3"));
    drop(begun);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(process.now().stage, Stage::Serving, "it can be chosen again");
    drop(function);
    until(|| process.now().stage == Stage::Ended);
}

#[test]
fn a_folder_that_is_shown_can_be_looked_into() {
    let mut played = Played::new("run-marks", "fine");
    played.may = vec![Grant::Read(Read::Shown)];
    played.chosen = "";
    let mut call = played.asks("marks", |items| json!({"name": "marks", "folder": items[0]}));
    let answer = block_on(call.answer(Duration::from_secs(60)));
    assert_eq!(answer, Ok(json!({"a.txt": "M"})));
}
