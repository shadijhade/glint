//! The tab "Save and share": the look gets a name and becomes a theme of its own, which others can have too.

use super::as_text::as_text;
use super::check::{check, count_of, faults_of, hard_to_read, is_made_for, unread_elsewhere};
use super::elsewhere::elsewhere;
use super::eyes::eyes;
use super::placard::placard;
use super::said::{MadeFor, Own, Said, Shown, Words};
use super::studio::{Side, Studio};
use super::work::name_of;
use crate::does;
use crate::making::check::{Point, ready};
use crate::making::fits::{MOST_TAGS, tags_for};
use crate::making::letters::trimmed;
use crate::making::moments::Unread;
use crate::making::theme::palette_of;
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, ui};
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// How many tags there are to press at most before the person asks for more.
const FEW: usize = 6;

/// The tab.
struct Finish {
    studio: Studio,
    said: Rc<Said>,
    has_all_tags: Cell<bool>,
    /// What can't be read at one time of the day or in one kind of place alone.
    elsewhere: RefCell<Vec<Unread>>,
}

/// The tab "Save and share".
#[must_use]
pub fn finish(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Finish {
        studio: studio.clone(),
        said: Rc::new(Said::new(studio.work().clone())),
        has_all_tags: Cell::new(false),
        elsewhere: RefCell::default(),
    })
}

impl Finish {
    /// A button to a page of its own, which `side` makes.
    fn door(&self, label: String, icon: &str, side: impl Fn(&Studio, &Rc<Said>) -> Rc<dyn Side> + 'static) -> Block {
        let (studio, said, side, title) = (&self.studio, &self.said, Rc::new(side), label.clone());
        let opens = does!([studio, said, side, title] || { studio.over(title, side(&studio, &said)).await });
        ui::button(label, opens).icon(icon).into()
    }

    /// The person says `own` of the look.
    async fn says(&self, own: Own) -> Done {
        self.said.say(own).await
    }

    /// The look as on a poster: both of its sides when it is made for both, with a line between them to drag.
    fn cover(&self) -> Block {
        let Words { name, side, .. } = self.said.words();
        let theme = self.said.theme();
        let on = |is_dark: bool| looks::picture(&theme, is_dark, Shows::Cover);
        if side == MadeFor::Both {
            ui::compare(on(false), on(true), name)
        } else {
            ui::picture(on(side == MadeFor::Dark), name).into()
        }
    }

    fn naming(self: &Rc<Self>) -> Block {
        let (me, said) = (self, &self.said);
        let (words, is_saved, namesake) = (said.words(), said.is_saved(), said.namesake());
        let is_nameless = trimmed(&words.name).is_empty();
        let hint = match &namesake {
            _ if is_nameless => t!("It needs a name"),
            _ if is_saved => t!("It is among your themes"),
            Some(namesake) => t!("It replaces your “{name}”", name = name_of(namesake)),
            None => t!("It becomes a new theme of yours"),
        };
        let (save, icon) = if is_saved {
            (t!("Saved"), "check")
        } else {
            (t!("Save"), "save")
        };
        let beside = || ui::button(t!("Keep both"), does!([said] || { said.save_beside().await })).icon("copy-plus");
        vec![
            ui::input("", words.name)
                .id(t!("Name"))
                .more("hint", hint)
                .on_text(does!([me] |name: String| {
                    me.says(Own {
                        name: Some(name),
                        ..Own::default()
                    })
                    .await
                }))
                .into(),
            ui::button(save, does!([said] || { said.save().await }))
                .main()
                .icon(icon)
                .off(is_saved || is_nameless)
                .into(),
            (!is_saved && namesake.is_some()).then(beside).into(),
            ui::button(t!("Think of another name"), does!([said] || { said.rename().await }))
                .icon("dices")
                .small()
                .into(),
        ]
        .into()
    }

    /// The tags to press: those of the theme and those that go with it, and all others once the person asks for them.
    fn tagging(self: &Rc<Self>) -> Block {
        let (me, has_all) = (self, self.has_all_tags.get());
        let chosen = self.said.words().tags;
        let Shown { is_dark, seen, .. } = self.said.shown();
        let tags = tags_for(&self.studio.work().theme(), is_dark, &seen);
        let is_on = |tag: &str| chosen.iter().any(|one| one == tag);
        let own = chosen.iter().filter(|tag| !tags.iter().any(|one| one.tag == **tag));
        let usual = tags.iter().enumerate();
        let usual = usual.filter(|(at, one)| has_all || (one.fits && *at < FEW) || is_on(one.tag));
        let all = own.cloned().chain(usual.map(|(_, one)| one.tag.to_owned()));
        let buttons = all.map(|tag| {
            let is_on = is_on(&tag);
            let mut next = chosen.clone();
            if is_on {
                next.retain(|one| *one != tag);
            } else {
                next.push(tag.clone());
            }
            let is_full = next.len() > MOST_TAGS;
            let press = does!(
                [me, next] || {
                    me.says(Own {
                        tags: Some(next),
                        ..Own::default()
                    })
                    .await
                }
            );
            let button = ui::button(say(&tag), press).icon(if is_on { "check" } else { "plus" });
            button.off(is_full).into()
        });
        let more = does!(
            [me] || {
                me.has_all_tags.set(true);
                Ok(())
            }
        );
        let more = || ui::button(t!("More tags"), more).icon("ellipsis").small();
        vec![
            ui::text(t!("Tags, up to {n}", n = MOST_TAGS)),
            buttons.collect::<Vec<Block>>().into(),
            (!has_all).then(more).into(),
        ]
        .into()
    }

    /// What is wrong with the light or the dark side, if anything is.
    fn wrong_in(&self, side: MadeFor) -> Option<String> {
        let (work, is_dark) = (self.studio.work(), side == MadeFor::Dark);
        let theme = work.theme();
        if palette_of(&theme, is_dark).is_empty() && !palette_of(&theme, !is_dark).is_empty() {
            return Some(if is_dark {
                t!("The dark has no colors of its own")
            } else {
                t!("The light has no colors of its own")
            });
        }
        (count_of(&faults_of(work, side)) > 0).then(|| {
            if is_dark {
                t!("Some of it is hard to read in the dark")
            } else {
                t!("Some of it is hard to read in the light")
            }
        })
    }

    /// Why it can be better to make it for one side only, or was: what is wrong with the other.
    fn why_one(&self) -> Option<String> {
        let now = self.said.words().side;
        let wrong = |side: MadeFor| (now != side).then(|| self.wrong_in(side)).flatten();
        match (wrong(MadeFor::Light), wrong(MadeFor::Dark)) {
            (Some(_), Some(_)) => None,
            (light, dark) => light.or(dark),
        }
    }

    fn sides(self: &Rc<Self>) -> Block {
        let me = self;
        let of = [
            (MadeFor::Light, t!("The light")),
            (MadeFor::Dark, t!("The dark")),
            (MadeFor::Both, t!("Both")),
        ];
        let of = of.map(|(side, label)| (side.name().to_owned(), label));
        let choice = ui::choice(t!("Made for"), self.said.words().side.name(), of.to_vec());
        let choice = match self.why_one() {
            Some(why) => choice.more("hint", why),
            None => choice,
        };
        choice
            .on_text(does!([me] |side: String| {
                me.says(Own {
                    side: Some(MadeFor::of(Some(&side))),
                    ..Own::default()
                })
                .await
            }))
            .into()
    }

    /// Whether all of it can be read, and the way to what can't be.
    fn reading(&self) -> Block {
        let side = self.said.words().side;
        let elsewhere = self.elsewhere.borrow();
        let elsewhere = elsewhere.iter().filter(|one| is_made_for(one, side)).count();
        let count = count_of(&faults_of(self.studio.work(), side)) + elsewhere;
        if count == 0 {
            return ui::note_in(t!("Everything is easy to read"), "good");
        }
        let (studio, said) = (&self.studio, &self.said);
        let opens = does!([studio, said] || { studio.over(t!("How well it reads"), check(&studio, &said)).await });
        ui::button(hard_to_read(count), opens).icon("triangle-alert").into()
    }

    fn sharing(&self) -> Block {
        let (said, given) = (&self.said, self.studio.given());
        let sides = self.studio.work().sides();
        let points = ready(&said.theme(), &sides.light, &sides.dark, &said.taken());
        let missing: Vec<Point> = points.into_iter().filter(|point| !point.is_done).collect();
        let needed: Vec<Point> = missing.iter().filter(|point| point.is_needed).cloned().collect();
        let is_ready = needed.is_empty();
        let (lead, points) = if is_ready {
            (t!("These help others find it and like it:"), missing)
        } else {
            (t!("The theme gallery takes it once it has:"), needed)
        };
        let points: Vec<String> = points.iter().map(|point| format!("- {}", say(point.label))).collect();
        let is_nameless = trimmed(&said.words().name).is_empty();
        let copies = does!([said, given] || { given.copy(&looks::write(&said.theme()).await?).await });
        vec![
            ui::text(format!("### {}", t!("Share it"))),
            ui::button(
                t!("Offer it to everyone"),
                does!([said] || { looks::share(&said.theme()).await }),
            )
            .icon("globe")
            .off(!is_ready)
            .into(),
            ui::button(
                t!("Save its file"),
                does!([said] || { looks::export(&said.theme()).await }),
            )
            .icon("file-down")
            .into(),
            ui::button(t!("Copy its text"), copies)
                .icon("copy")
                .off(is_nameless)
                .into(),
            self.door(t!("A poster of it"), "image", |studio, said| placard(studio, said)),
            self.door(t!("For other programs"), "app-window", elsewhere),
            if points.is_empty() {
                ui::text(t!("It has all that others look for in a theme"))
            } else {
                ui::text([&[lead, String::new()], &*points].concat().join("\n"))
            },
        ]
        .into()
    }
}

impl Side for Finish {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            self.said.opens().await?;
            let elsewhere = unread_elsewhere(self.studio.work()).await?;
            *self.elsewhere.borrow_mut() = elsewhere;
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        let (words, origin) = (self.said.words(), self.said.origin());
        let author = ui::input(t!("Made by"), words.author).more("placeholder", t!("Your name"));
        let author = match origin {
            Some(origin) => author.more(
                "hint",
                t!(
                    "It began as “{name}” by {author}",
                    name = origin.name,
                    author = origin.author
                ),
            ),
            None => author,
        };
        vec![
            self.cover(),
            self.naming(),
            author
                .on_text(does!([me] |author: String| {
                    me.says(Own {
                        author: Some(author),
                        ..Own::default()
                    })
                    .await
                }))
                .into(),
            ui::input(t!("About it"), words.about)
                .on_text(does!([me] |about: String| {
                    me.says(Own {
                        about: Some(about),
                        ..Own::default()
                    })
                    .await
                }))
                .into(),
            self.tagging(),
            self.sides(),
            ui::text(format!("### {}", t!("Look closer"))),
            self.reading(),
            self.door(t!("Through other eyes"), "eye", |studio, _| eyes(studio)),
            self.door(t!("As a text"), "braces", |studio, said| as_text(studio, said)),
            self.sharing(),
        ]
    }
}

#[cfg(test)]
mod tests;
