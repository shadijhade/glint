//! What stays between an agent's calls: which steps of the history are its own, what the person did meanwhile, and what
//! it has to be told when it calls again. The pictures that it judges its work by are made here too.

use super::changes::{Taken, drawings_in, taken};
use super::desk::{Desk, Hands, Make};
use super::names::named_by;
use super::said::{hard_then, listed, quoted_all, together};
use super::window::{OnSide, Shown, View, drawing_in, sheet_of, shown_in};
use crate::making::drawn::dressed::Side;
use crate::making::history::{History, Moment, here_in};
use crate::making::js;
use crate::making::moments::{Unread, When, all_unread, mended_everywhere, sides_then, unread};
use crate::making::record::Record;
use crate::making::theme::{Sides, Theme, drawings_of, is_same, plain};
use crate::sdk::agents::Told;
use crate::sdk::fault::Done;
use crate::sdk::run;
use crate::sdk::talk::Going;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// The most bytes of the pictures in one answer: Glint takes 5 MB.
const MOST_BYTES: usize = 4_800_000;

/// What an agent is to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sight {
    /// The look on one of its sides.
    Window(Side, View),
    /// One of its drawings by itself, by its name.
    Drawing(String),
}

/// The header over the files of a small window, and where there is little room for it.
#[must_use]
pub const fn head_on(side: Side) -> [Sight; 2] {
    [Sight::Window(side, View::Head), Sight::Window(side, View::Narrow)]
}

/// What becomes of some changes to a look, which can begin from nothing.
pub struct Wished {
    /// What can be done of them, and what can't.
    pub taken: Taken,
    /// What the look begins from, if not from what there is.
    from: Option<Theme>,
}

impl Wished {
    /// `theme` with all that can be done.
    #[must_use]
    pub fn on(&self, theme: &Theme) -> Theme {
        self.taken.on(self.from.as_ref().unwrap_or(theme))
    }
}

/// What the tools of one agent work on together.
pub struct Bench {
    /// What they have before them.
    pub desk: Rc<dyn Desk>,
    /// The moments of the history that the agent has made.
    own: RefCell<HashSet<u64>>,
    /// The moment that there was at the end of its last call.
    left: RefCell<Option<Rc<Moment>>>,
    /// What the person has said after a tool had stopped waiting for it.
    late: RefCell<Vec<String>>,
}

impl Bench {
    /// The one for this `desk`.
    #[must_use]
    pub fn new(desk: Rc<dyn Desk>) -> Self {
        Self {
            desk,
            own: RefCell::default(),
            left: RefCell::default(),
            late: RefCell::default(),
        }
    }

    /// The look that is being made.
    #[must_use]
    pub fn work(&self) -> Rc<dyn Hands> {
        self.desk.work()
    }

    /// The side that the person sees.
    #[must_use]
    pub fn side(&self) -> Side {
        Side::of_dark(self.work().is_dark())
    }

    /// Has the agent hear `text` with its next answer.
    pub fn tell(&self, text: String) {
        self.late.borrow_mut().push(text);
    }

    /// What happened since the agent's last call.
    pub async fn news(&self) -> Done<String> {
        self.work().catch_up().await?;
        let mut all = self.late.take();
        all.push(self.meanwhile());
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        Ok(together(&all))
    }

    /// What there is now is what the agent knows of from here on.
    pub fn leaves(&self) {
        let here = here_in(&self.work().history()).map(Rc::clone);
        *self.left.borrow_mut() = here;
    }

    fn meanwhile(&self) -> String {
        const KEEP: &str = "That is what they want: keep it, and go on from there.";
        let history = self.work().history();
        let left = self.left.borrow();
        let (Some(left), Some(here)) = (left.as_ref(), here_in(&history)) else {
            return String::new();
        };
        let mut steps = Vec::new();
        let mut at = Some(here);
        while let Some(moment) = at.filter(|moment| moment.id != left.id) {
            steps.push(moment.label.as_str());
            at = moment
                .from
                .and_then(|from| history.moments.iter().find(|one| one.id == from));
        }
        steps.reverse();
        if at.is_none() {
            return format!(
                "The person has gone back to {} meanwhile. {KEEP}",
                quoted_all(&[&here.label])
            );
        }
        if !steps.is_empty() {
            return format!(
                "The person has changed the look themselves meanwhile: {}. {KEEP}",
                quoted_all(&steps)
            );
        }
        if !is_same(&left.theme, &here.theme) {
            return format!("The person has changed something themselves meanwhile. {KEEP}");
        }
        if left.is_dark == here.is_dark {
            return String::new();
        }
        format!("The person looks at the {} side now.", self.side().name())
    }

    /// Changes the look, as a step with a name that the person reads. Says whether anything is otherwise now.
    pub async fn change(&self, step: &str, make: Make, is_dark: Option<bool>) -> Done<bool> {
        let work = self.work();
        let before = work.history().here;
        work.change(step, make, is_dark).await?;
        let history = work.history();
        // What the person has pressed at the same moment is a step of theirs.
        let own = here_in(&history).filter(|here| here.id != before && here.label == step);
        if let Some(own) = own {
            self.own.borrow_mut().insert(own.id);
        }
        Ok(own.is_some())
    }

    /// Takes back so many steps of the agent's own, from the last one on. Gives their names.
    pub async fn undo(&self, steps: usize) -> Done<Vec<String>> {
        let work = self.work();
        let history = work.history();
        let mut undone = Vec::new();
        let mut at = here_in(&history).map(Rc::clone);
        while let Some(moment) = at.clone().filter(|_| undone.len() < steps) {
            let Some(from) = moment.from.filter(|_| self.own.borrow().contains(&moment.id)) else {
                break;
            };
            undone.push(moment.label.clone());
            let before = History {
                here: from,
                ..(*history).clone()
            };
            at = here_in(&before).map(Rc::clone);
        }
        if let Some(at) = at.filter(|_| !undone.is_empty()) {
            work.go_to(at.id).await?;
        }
        Ok(undone)
    }

    /// What becomes of `changes` to the look that there is, or to Glint as it comes if the look is to be made `anew`.
    /// Their drawings are as Glint reads them.
    pub async fn takes(&self, changes: &Map<String, Json>, anew: bool) -> Wished {
        let theme = self.work().theme();
        let from = anew.then(|| {
            let mut blank = plain("");
            // What is behind the window is the person's choice, as long as the look says nothing of it.
            if let Some(backdrop) = theme.get("backdrop") {
                blank.insert("backdrop".into(), backdrop.clone());
            }
            blank
        });
        let drawings = drawings_in(changes);
        let read = if drawings.is_empty() {
            Record::new()
        } else {
            self.drawn(&drawings).await
        };
        Wished {
            taken: taken(changes, from.as_ref().unwrap_or(&theme), &read),
            from,
        }
    }

    /// Those of `drawings` that Glint can draw, each as Glint has it once it has read it.
    pub async fn drawn(&self, drawings: &Record<String>) -> Record<String> {
        let drawings = drawings.to_json();
        let theme = json!({ "glint": "theme", "version": 1, "name": "Drawings", "style": { "drawings": drawings } });
        let read = self.desk.read(&js::stringify(&theme)).await;
        read.map_or_else(|_| Record::new(), |theme| Record::of_texts(drawings_of(&theme)))
    }

    /// An answer with pictures of what there is to see in the look that there is now.
    pub async fn shows(&self, text: &str, sights: &[Sight]) -> Told {
        let work = self.work();
        let (theme, sides) = (work.theme(), work.sides());
        let all: Vec<Shown> = sights.iter().map(|sight| picture_of(&theme, &sides, sight)).collect();
        let mut hinted: Vec<&str> = Vec::new();
        for hint in all.iter().flat_map(|one| &one.hinted) {
            if !hinted.contains(&hint.as_str()) {
                hinted.push(hint);
            }
        }
        let is_less = if hinted.is_empty() {
            String::new()
        } else {
            format!(
                "In the picture only, and not in Glint, this is just hinted at: {}.",
                hinted.join("; ")
            )
        };
        self.seen(together(&[text, &is_less]), &all).await
    }

    /// The colors that a look has in Glint.
    fn asks_sides(&self) -> impl Fn(Theme) -> Going<Done<Sides>> + use<> {
        let desk = Rc::clone(&self.desk);
        move |theme| desk.sides_of(&theme)
    }

    /// An answer with pictures of what there is to see at `when`, and what is hard to read then.
    pub async fn shows_then(&self, text: &str, when: When, sights: &[Sight]) -> Done<Told> {
        let theme = self.work().theme();
        let sides = sides_then(&theme, when, &self.asks_sides()).await?;
        let looks = [false, true].map(|is_dark| when.on(&theme, is_dark));
        let all: Vec<Shown> = sights
            .iter()
            .map(|sight| match sight {
                Sight::Window(side, _) => picture_of(&looks[usize::from(side.is_dark())], &sides, sight),
                Sight::Drawing(_) => picture_of(&theme, &sides, sight),
            })
            .collect();
        let hard = unread(&theme, &self.work().sides(), when, &sides);
        let hard = listed("Hard to read then, though it mostly isn't:", &hard_then(&hard));
        Ok(self.seen(together(&[text, &hard]), &all).await)
    }

    /// What can't be read at some times of the day or in some kinds of places alone.
    pub async fn unread_elsewhere(&self) -> Done<Vec<Unread>> {
        let work = self.work();
        all_unread(&work.theme(), &work.sides(), self.asks_sides()).await
    }

    /// `theme` with colors that can be read at all times and in all places.
    pub async fn readable_everywhere(&self, theme: &Theme) -> Done<Theme> {
        let mostly = self.desk.sides_of(theme).await?;
        mended_everywhere(theme, &mostly, self.asks_sides()).await
    }

    /// An answer with a few looks on one picture, each on one of its sides, with its number and its name.
    pub async fn compares(&self, text: String, looks: &[Theme], is_dark: bool) -> Done<Told> {
        let works = looks.iter().map(|theme| self.desk.sides_of(theme)).collect();
        let seen = run::all(works).await.into_iter().collect::<Done<Vec<Sides>>>()?;
        let all: Vec<OnSide> = looks
            .iter()
            .zip(&seen)
            .map(|(theme, sides)| OnSide {
                theme,
                is_dark,
                seen: sides.of(is_dark),
            })
            .collect();
        Ok(self.seen(text, &[sheet_of(&all)]).await)
    }

    /// `text` with its pictures. Without them it is still worth hearing, as what it tells of is done.
    async fn seen(&self, text: String, all: &[Shown]) -> Told {
        match self.pictured(all).await {
            Ok(pictures) => Told { text, pictures },
            Err(_) => together(&[&text, "There is no picture this time, as Glint couldn't make it."]).into(),
        }
    }

    /// Pictures as PNG, smaller where all of them would be too many bytes.
    async fn pictured(&self, all: &[Shown]) -> Done<Vec<Vec<u8>>> {
        let mut scale = 1.0;
        loop {
            let works = all.iter().map(|one| self.desk.png(&scaled(one, scale))).collect();
            let pictures = run::all(works).await.into_iter().collect::<Done<Vec<Vec<u8>>>>()?;
            let bytes: usize = pictures.iter().map(Vec::len).sum();
            if bytes <= MOST_BYTES || scale < 0.4 {
                return Ok(pictures);
            }
            scale *= 0.75;
        }
    }
}

fn picture_of(theme: &Theme, sides: &Sides, sight: &Sight) -> Shown {
    match sight {
        Sight::Drawing(name) => drawing_in(theme, sides, name, &named_by(name)),
        Sight::Window(side, view) => shown_in(theme, side.is_dark(), sides.of(side.is_dark()), *view),
    }
}

/// The same picture with fewer pixels, if `scale` is less than 1.
fn scaled(Shown { svg, wide, high, .. }: &Shown, scale: f64) -> String {
    let size = |scale: f64| {
        let [wide, high] = [wide, high].map(|size| js::text(js::round(size * scale)));
        format!("width=\"{wide}\" height=\"{high}\"")
    };
    svg.replacen(&size(1.0), &size(scale), 1)
}
