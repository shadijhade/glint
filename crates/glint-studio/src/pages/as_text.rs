//! The look as the text of its file. What is typed there is worn as soon as it can be read.

use super::said::{MadeFor, Own, Said};
use super::studio::{Side, Studio};
use super::work::{How, Work, for_both, name_of};
use crate::does;
use crate::making::theme::is_same;
use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::page::{Block, ui};
use crate::sdk::talk::Going;
use crate::t;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::rc::Rc;

/// The page of it.
pub struct AsText {
    work: Work,
    said: Rc<Said>,
    text: RefCell<String>,
    wrong: RefCell<Option<String>>,
}

/// The theme that `said` speaks of as the text of its file.
#[must_use]
pub fn as_text(studio: &Studio, said: &Rc<Said>) -> Rc<AsText> {
    Rc::new(AsText {
        work: studio.work().clone(),
        said: Rc::clone(said),
        text: RefCell::default(),
        wrong: RefCell::default(),
    })
}

impl AsText {
    async fn typed(&self, now: String) -> Done {
        self.text.borrow_mut().clone_from(&now);
        match self.wears(&now).await {
            Err(fault) if fault.is_for_person() => {
                *self.wrong.borrow_mut() = Some(fault.to_string());
                Ok(())
            }
            other => other,
        }
    }

    async fn wears(&self, text: &str) -> Done {
        let theme = looks::read(text, None).await?;
        *self.wrong.borrow_mut() = None;
        let words = Own {
            name: Some(name_of(&theme).to_owned()),
            author: Some(text_in(&theme, "author")),
            about: Some(text_in(&theme, "about")),
            tags: Some(texts_in(&theme, "tags")),
            side: Some(MadeFor::by(&theme)),
        };
        if !is_same(&for_both(&theme), &self.work.theme()) {
            self.work.change(t!("Its text"), |_| theme, How::joins("text")).await?;
        }
        self.said.opens().await?;
        self.said.say(words).await
    }
}

fn text_in(theme: &crate::making::theme::Theme, key: &str) -> String {
    theme.get(key).and_then(Json::as_str).unwrap_or_default().to_owned()
}

fn texts_in(theme: &crate::making::theme::Theme, key: &str) -> Vec<String> {
    let texts = theme.get(key).and_then(Json::as_array).into_iter().flatten();
    texts.filter_map(Json::as_str).map(str::to_owned).collect()
}

impl Side for AsText {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move {
            self.said.opens().await?;
            let text = looks::write(&self.said.theme()).await?;
            *self.text.borrow_mut() = text;
            *self.wrong.borrow_mut() = None;
            Ok(())
        })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let me = &self;
        vec![
            ui::input("", self.text.borrow().clone())
                .id(t!("The text of the theme"))
                .more("lines", 28)
                .more("code", true)
                .wrong(self.wrong.borrow().clone())
                .on_text(does!([me] |now: String| { me.typed(now).await }))
                .into(),
        ]
    }
}
