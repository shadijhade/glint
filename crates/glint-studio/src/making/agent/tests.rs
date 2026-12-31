//! What the person's own agent makes with its tools is what the tools say: Glint takes it, it can be read, each step can
//! be taken back, and what the person does meanwhile stays. No agent and no Glint is here, but what stands in for them.

pub(crate) mod calls;
mod larger;
mod told;
mod tools;

use super::desk::{Desk, Hands, Look, Make, Reply, Shown, Wanted};
use super::tools_for;
use crate::making::history::{Change, History, Otherwise, added, begun, here_in, went_to, with_here};
use crate::making::seen::seen_of;
use crate::making::theme::{Sides, Theme, is_same, theme_of};
use crate::sdk::agents::{Caller, Told, Tool};
use crate::sdk::fault::{Done, Stop};
use crate::sdk::picture::Pixels;
use crate::sdk::run::{self, Later};
use crate::sdk::talk::Going;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::future::ready;
use std::rc::Rc;

fn sides_of(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

/// The look that is made, as the studio's `Work` has it.
struct Held {
    theme: RefCell<Rc<Theme>>,
    is_dark: Cell<bool>,
    sides: RefCell<Rc<Sides>>,
    history: RefCell<Rc<History>>,
}

impl Held {
    fn new(theme: &Theme, is_dark: bool) -> Self {
        let theme = Rc::new(theme.clone());
        let first = Change {
            theme: Rc::clone(&theme),
            is_dark,
            label: "As it was".into(),
            at: 0.0,
            joins: None,
        };
        Self {
            is_dark: Cell::new(is_dark),
            sides: RefCell::new(Rc::new(sides_of(&theme))),
            theme: RefCell::new(theme),
            history: RefCell::new(Rc::new(begun(first))),
        }
    }

    fn wears(&self, theme: Rc<Theme>, is_dark: bool) {
        *self.sides.borrow_mut() = Rc::new(sides_of(&theme));
        *self.theme.borrow_mut() = theme;
        self.is_dark.set(is_dark);
    }

    fn keeps(&self, history: History) {
        *self.history.borrow_mut() = Rc::new(history);
    }

    fn turn(&self, is_dark: bool) {
        self.wears(self.theme(), is_dark);
        let otherwise = Otherwise {
            is_dark: Some(is_dark),
            ..Otherwise::default()
        };
        self.keeps(with_here(&self.history(), &otherwise));
    }

    fn style(&self, key: &str) -> Json {
        let theme = self.theme();
        super::super::theme::style_of(&theme)
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    /// The names of all steps.
    fn labels(&self) -> Vec<String> {
        self.history()
            .moments
            .iter()
            .map(|moment| moment.label.clone())
            .collect()
    }
}

impl Hands for Held {
    fn theme(&self) -> Rc<Theme> {
        Rc::clone(&self.theme.borrow())
    }

    fn is_dark(&self) -> bool {
        self.is_dark.get()
    }

    fn sides(&self) -> Rc<Sides> {
        Rc::clone(&self.sides.borrow())
    }

    fn history(&self) -> Rc<History> {
        Rc::clone(&self.history.borrow())
    }

    fn catch_up(&self) -> Going<Done> {
        Box::pin(ready(Ok(())))
    }

    fn change(&self, label: &str, make: Make, is_dark: Option<bool>) -> Going<Done> {
        let is_dark = is_dark.unwrap_or_else(|| self.is_dark());
        self.wears(Rc::new(make(&self.theme())), is_dark);
        let (theme, history) = (self.theme(), self.history());
        let here = here_in(&history).expect("a moment");
        if !is_same(&here.theme, &theme) || here.is_dark != is_dark {
            let change = Change {
                theme,
                is_dark,
                label: label.into(),
                at: 0.0,
                joins: None,
            };
            self.keeps(added(&history, change));
        }
        Box::pin(ready(Ok(())))
    }

    fn call(&self, words: Vec<(&'static str, Option<Json>)>) {
        let mut theme = (*self.theme()).clone();
        for (key, value) in words {
            match value {
                Some(value) => theme.insert(key.into(), value),
                None => theme.shift_remove(key),
            };
        }
        let theme = Rc::new(theme);
        let otherwise = Otherwise {
            theme: Some(Rc::clone(&theme)),
            ..Otherwise::default()
        };
        *self.theme.borrow_mut() = theme;
        self.keeps(with_here(&self.history(), &otherwise));
    }

    fn go_to(&self, id: u64) -> Going<Done> {
        self.keeps(went_to(&self.history(), id));
        let history = self.history();
        let here = here_in(&history).expect("a moment");
        self.wears(Rc::clone(&here.theme), here.is_dark);
        Box::pin(ready(Ok(())))
    }
}

/// What the person was asked, and where their answer goes.
struct Asked {
    looks: Vec<Look>,
    answer: Later<Done<Reply>>,
}

/// What stands in for Glint: a picture of a drawing, as it is and as bytes.
type Drawn = Box<dyn Fn(&str) -> Pixels>;
type Bytes = Box<dyn Fn(&str) -> Done<Vec<u8>>>;

/// What the tools work with, and what a test sees of it.
struct Table {
    work: Rc<Held>,
    pictures: RefCell<Vec<Shown>>,
    ideas: Box<dyn Fn(Wanted) -> Vec<Theme>>,
    png: Bytes,
    pixels: RefCell<Drawn>,
    asked: RefCell<Vec<Asked>>,
    /// What the person answers at once.
    reply: RefCell<Option<Reply>>,
    is_done: Cell<bool>,
}

impl Table {
    fn new(theme: &Theme, is_dark: bool) -> Self {
        Self {
            work: Rc::new(Held::new(theme, is_dark)),
            pictures: RefCell::default(),
            ideas: Box::new(|_| Vec::new()),
            png: Box::new(|_| Ok(vec![1])),
            pixels: RefCell::new(Box::new(|_| black(None))),
            asked: RefCell::default(),
            reply: RefCell::default(),
            is_done: Cell::default(),
        }
    }
}

impl Desk for Table {
    fn work(&self) -> Rc<dyn Hands> {
        Rc::<Held>::clone(&self.work)
    }

    fn pictures(&self) -> Vec<Shown> {
        self.pictures.borrow().clone()
    }

    fn sides_of(&self, theme: &Theme) -> Going<Done<Sides>> {
        Box::pin(ready(Ok(sides_of(theme))))
    }

    fn read(&self, text: &str) -> Going<Done<Theme>> {
        let read = serde_json::from_str(text).ok().as_ref().and_then(theme_of);
        Box::pin(ready(Ok(read.expect("a theme"))))
    }

    fn ideas(&self, wanted: Wanted) -> Going<Done<Vec<Theme>>> {
        Box::pin(ready(Ok((self.ideas)(wanted))))
    }

    fn png(&self, svg: &str) -> Going<Done<Vec<u8>>> {
        Box::pin(ready((self.png)(svg)))
    }

    fn pixels(&self, svg: &str) -> Going<Done<Pixels>> {
        Box::pin(ready(Ok((self.pixels.borrow())(svg))))
    }

    fn asks(&self, _question: &str, looks: Vec<Look>) -> Going<Done<Reply>> {
        let answer = Later::new();
        if let Some(reply) = self.reply.borrow().clone() {
            answer.give(Ok(reply));
        }
        self.asked.borrow_mut().push(Asked {
            looks,
            answer: answer.clone(),
        });
        Box::pin(answer)
    }

    fn done(&self) {
        self.is_done.set(true);
    }

    fn say(&self, text: &str) -> String {
        text.to_owned()
    }
}

/// A picture of a window that is black all over, but for a room, which is white: where it begins from the left and from
/// the top, how wide it is and how high.
fn black(white: Option<[usize; 4]>) -> Pixels {
    let (width, height) = (1040, 660);
    let mut data = vec![0; width * height * 4];
    if let Some([left, top, wide, high]) = white {
        for down in top..top + high {
            let at = down * width + left;
            data[at * 4..(at + wide) * 4].fill(255);
        }
    }
    Pixels {
        width,
        height,
        data: data.into(),
    }
}

/// An agent at its tools.
struct Agent {
    table: Rc<Table>,
    tools: Vec<Tool>,
}

impl Agent {
    fn at(table: Table) -> Self {
        let table = Rc::new(table);
        let tools = tools_for(Rc::<Table>::clone(&table));
        Self { table, tools }
    }

    /// Calls a tool, and gives what comes of it as soon as something does.
    fn calls(&self, name: &str, input: Json, signal: &Stop) -> Later<Done<Told>> {
        let tool = self.tools.iter().find(|tool| tool.name == name);
        let tool = tool.unwrap_or_else(|| panic!("there is no tool {name}"));
        let caller = Caller {
            agent: Json::Null,
            signal: signal.clone(),
        };
        let (end, call) = (Later::new(), tool.call(input, caller));
        let gives = end.clone();
        run::spawn(async move { gives.give(call.await) });
        run::until_idle();
        end
    }

    /// What a tool answers at once.
    fn uses(&self, name: &str, input: Json) -> Told {
        let end = self.calls(name, input, &Stop::new());
        assert!(end.is_there(), "{name} has no answer yet");
        now(end)
    }

    /// The text of that.
    fn says(&self, name: &str, input: Json) -> String {
        self.uses(name, input).text
    }
}

/// What is there already.
fn now(end: Later<Done<Told>>) -> Told {
    let told = Rc::new(RefCell::new(None));
    let takes = Rc::clone(&told);
    run::spawn(async move { *takes.borrow_mut() = Some(end.await) });
    run::until_idle();
    told.take().expect("an answer").expect("an answer")
}
