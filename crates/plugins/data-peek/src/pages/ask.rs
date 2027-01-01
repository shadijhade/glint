//! "Ask with SQL…": questions about the tables of one or more files, also in the person's own words.

use super::answer::{Answered, counting, mistake_in, read};
use super::cells::shortened;
use super::choices::{first_of, unwatched};
use super::files::{Failures, Opened, notes_of, open_files, says_opening};
use super::formats::{format_field, usual_format, write_rows};
use super::in_words::InWords;
use super::questions::{MOST_LETTERS, keep_question, questions_for};
use super::table_names::{Named, columns_of, names_in};
use super::{reason_of, says};
use crate::data::write::Format;
use crate::sql::ask::{Answer, Asked, answer_to};
use crate::sql::mistake::{Understood, Wrong};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Block, Cell as Value, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::{does, letters, say};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// Of how many tables the page has the columns, and the most letters of those of one table.
const MOST_TABLES: usize = 50;
const MOST_COLUMNS: usize = 2000;

/// The most letters of a question in the list of earlier ones.
const MOST_OF_QUESTION: usize = 100;

/// What was asked last, and what came of it.
#[derive(Default)]
struct Now {
    question: String,
    /// Whether nobody waits for it any more: the page has asked it by itself, and the person has asked something else.
    is_left: Cell<bool>,
    answered: RefCell<Option<Answered>>,
    wrong: RefCell<Option<Block>>,
    /// The name of the file with all rows.
    saved: RefCell<Option<String>>,
}

/// What is in the files, as the page says it.
struct Tables {
    files: Vec<Opened>,
    failures: Failures,
    names: Vec<Named>,
    /// The names of the first tables as they are written in a question, each with those of its columns.
    columns: Vec<(String, String)>,
    /// A question that makes sense at once: the first rows of a table that has some.
    first: String,
}

/// The page on which the person asks questions.
pub struct Ask {
    /// What Glint gives a page.
    pub stay: Stay,
    /// What a question in the person's own words needs.
    pub words: InWords,
    tables: Tables,
    /// The paths of the files, by which their questions are kept.
    paths: String,
    earlier: RefCell<Vec<String>>,
    format: Rc<Cell<Format>>,
    now: RefCell<Rc<Now>>,
    /// The SQL that stands in the field.
    typed: RefCell<String>,
    number: Cell<usize>,
}

/// Answers questions about the files that the person chose.
pub async fn ask(stay: Stay) -> Done<Option<View>> {
    let items = stay.items.clone();
    let tables = apart(&says_opening(&stay), move |home| Tables::of(&items, home)).await?;
    let paths: Vec<&str> = stay.items.iter().map(|item| &*item.path).collect();
    let paths = paths.join("\n");
    let first = tables.first.clone();
    let page = Rc::new(Ask {
        earlier: RefCell::new(questions_for(&paths).await?),
        format: Rc::new(Cell::new(usual_format("").await?)),
        words: InWords::find().await?,
        now: RefCell::default(),
        typed: RefCell::new(first.clone()),
        number: Cell::new(0),
        stay: stay.clone(),
        tables,
        paths,
    });
    let me = Rc::clone(&page);
    let view: View = Rc::new(move || me.page());
    stay.show(Rc::clone(&view))?;
    page.answer_now(first).await?;
    Ok(Some(view))
}

impl Tables {
    fn of(items: &[glint_plugin::files::Item], home: &Home) -> Done<Self> {
        let (files, asked, failures) = open_files(items, home)?;
        let names = names_in(&files);
        let choices: Vec<_> = names.iter().map(|named| Arc::clone(&named.choice)).collect();
        let filled = first_of(&choices, &asked, &unwatched())?;
        let first = names
            .iter()
            .find(|named| Arc::ptr_eq(&named.choice, &filled))
            .or_else(|| names.first());
        let name = first.map(|named| &*named.name).unwrap_or_default();
        let columns = names.iter().take(MOST_TABLES).map(|named| {
            let columns = columns_of(named, &asked)?;
            Ok((named.name.clone(), shortened(&columns, MOST_COLUMNS).into_owned()))
        });
        Ok(Self {
            first: format!("SELECT * FROM {name} LIMIT 100"),
            columns: columns.collect::<Done<_>>()?,
            files,
            failures,
            names,
        })
    }

    fn page(&self) -> Block {
        let facts = self
            .columns
            .iter()
            .map(|(name, columns)| (name.clone(), Value::from(columns)));
        let n = self.names.len() - self.columns.len();
        vec![
            notes_of(&self.files, &self.failures),
            ui::text(format!("#### {}", say!("Tables"))),
            ui::facts(facts.collect()),
            (n > 0).then(|| ui::text(say!("And {n} more.", n = n))).into(),
        ]
        .into()
    }
}

impl Ask {
    fn page(self: &Rc<Self>) -> Leaf {
        let (me, now) = (Rc::clone(self), self.now.borrow().clone());
        let question = ui::input(say!("Question in SQL"), &*self.typed.borrow())
            .id("question")
            .more("lines", 5)
            .more("code", true)
            .more("hint", say!("Ctrl+Enter asks it"))
            .on_text(does!([me] | to: String | {
                me.typed.replace(to);
                Ok(())
            }));
        let blocks = vec![
            self.in_words(),
            self.earlier_field(&now.question),
            question.into(),
            self.answer_of(&now),
            now.wrong.borrow().clone().into(),
            self.tables.page(),
            ui::button(say!("Ask"), does!([me] || { me.ask_new().await }))
                .main()
                .into(),
        ];
        Leaf { title: None, blocks }
    }

    fn answer_of(self: &Rc<Self>, now: &Now) -> Block {
        let answered = now.answered.borrow();
        let Some(answered) = &*answered else {
            return Block::Nothing;
        };
        let me = Rc::clone(self);
        let saved = now.saved.borrow();
        let saved = saved
            .as_ref()
            .map(|name| ui::note_in(say!("“{name}” is saved", name = name), "good"));
        vec![
            answered.page(),
            format_field(say!("Save as"), &self.format),
            ui::button(say!("Save"), does!([me] || { me.save().await })).into(),
            saved.into(),
        ]
        .into()
    }

    /// The field to choose one of the questions that were asked before.
    fn earlier_field(self: &Rc<Self>, now: &str) -> Block {
        let (me, earlier) = (Rc::clone(self), self.earlier.borrow());
        if earlier.is_empty() {
            return Block::Nothing;
        }
        // One that isn't among them stands before them. Glint shows the first one else, and what is shown can't be chosen.
        let now = shortened(now, MOST_LETTERS).into_owned();
        let other = Some(&now).filter(|now| !earlier.contains(now));
        let of = other.into_iter().chain(&*earlier).map(|question| {
            let label = shortened(&on_a_line(question), MOST_OF_QUESTION).into_owned();
            (question.clone(), label)
        });
        let field = ui::choices(say!("Earlier questions"), &now, of);
        field
            .on_change(does!([me] | question: String | { me.answer(question).await }))
            .into()
    }

    /// Asks what the person has said in their own words, unless the SQL is another one now, too.
    async fn ask_new(self: &Rc<Self>) -> Done {
        let typed = self.typed.borrow().clone();
        let is_asked = typed == self.now.borrow().question;
        if is_asked && self.words.is_new() {
            return self.ask_agent().await;
        }
        self.answer(typed).await
    }

    /// Answers a question of the person's, or says what is wrong with it.
    async fn answer(self: &Rc<Self>, question: String) -> Done {
        self.words.clear();
        self.now.borrow().is_left.set(true);
        self.answer_now(question).await
    }

    async fn answer_now(&self, question: String) -> Done {
        let now = Rc::new(Now {
            question,
            ..Now::default()
        });
        let wrong = match self.understood(&now).await {
            Ok(_) => None,
            Err(Wrong::Mistake(mistake)) => Some(mistake_in(&now.question, &mistake)),
            Err(Wrong::Fault(Fault::Stopped)) if now.is_left.get() => None,
            Err(Wrong::Fault(fault)) => Some(ui::note_in(reason_of(fault)?, "bad")),
        };
        now.wrong.replace(wrong);
        self.stay.renew()
    }

    /// Answers one for an agent, and says how many rows there are. What is wrong with it is for that alone, and the page
    /// stays as it was.
    pub async fn answer_for_agent(&self, question: String) -> Understood<u64> {
        let (before, typed) = (self.now.borrow().clone(), self.typed.borrow().clone());
        let now = Rc::new(Now {
            question,
            ..Now::default()
        });
        let end = self.understood(&now).await;
        // The person can have asked something else since.
        let is_last = Rc::ptr_eq(&now, &self.now.borrow());
        if end.is_err() && is_last {
            self.now.replace(before);
            self.typed.replace(typed);
        }
        end
    }

    /// Answers a question on the page, and says how many rows there are.
    async fn understood(&self, now: &Rc<Now>) -> Understood<u64> {
        self.now.replace(Rc::clone(now));
        self.typed.replace(now.question.clone());
        self.number.set(self.number.get() + 1);
        let answered = Answered::new(format!("answer {}", self.number.get()));
        let (files, question, grown) = (
            self.tables.files.clone(),
            now.question.clone(),
            Arc::clone(&answered.grown),
        );
        let work = move |home: &Home| match read(&question, &asked_of(&files, home), home, &grown) {
            Err(Wrong::Fault(fault)) => Err(fault),
            Err(Wrong::Mistake(mistake)) => Ok(Err(mistake)),
            Ok(()) => Ok(Ok(())),
        };
        apart(&self.says_reading(now, &answered), work).await??;
        let count = answered.grown.held().count;
        now.answered.replace(Some(answered));
        self.stay.renew()?;
        if now.question != self.tables.first {
            let earlier = keep_question(&self.paths, &now.question).await?;
            self.earlier.replace(earlier);
        }
        Ok(count)
    }

    /// Says how many rows are read for an answer, and shows what is there of it.
    fn says_reading(&self, now: &Rc<Now>, answered: &Answered) -> Says {
        let (stay, now, answered) = (self.stay.clone(), Rc::clone(now), answered.clone());
        let tells = says_rows(&stay);
        Rc::new(move |read, _| {
            if now.is_left.get() {
                return Box::pin(async { Err(Fault::Stopped) });
            }
            if answered.grown.is_new() {
                now.answered.replace(Some(answered.clone()));
                if let Err(fault) = stay.renew() {
                    return Box::pin(async { Err(fault) });
                }
            }
            tells(read, 0.0)
        })
    }

    async fn save(&self) -> Done {
        let (now, item, format) = (self.now.borrow().clone(), self.stay.item()?, self.format.get());
        let name = say!("{name} answer", name = item.stem());
        let place = item.beside(&format!("{name}.{}", format.ending()))?;
        let (files, question) = (self.tables.files.clone(), now.question.clone());
        // It is asked once more, as the page has only the first rows of the answer.
        let work = move |home: &Home| {
            let Answer { columns, rows } =
                answer_to(&question, &asked_of(&files, home), &counting(home)).map_err(Fault::from)?;
            write_rows(home, &place, format, &columns, rows)
        };
        let made = apart(&says_rows(&self.stay), work).await?;
        self.now.borrow().saved.replace(Some(made.name));
        Ok(())
    }

    /// The files.
    pub fn files(&self) -> &[Opened] {
        &self.tables.files
    }

    /// Their tables and views as they are written in a question.
    pub fn names(&self) -> &[Named] {
        &self.tables.names
    }

    /// The SQL that stands on the page now.
    pub fn question(&self) -> String {
        self.typed.borrow().clone()
    }
}

/// The files for a work on another thread.
#[must_use]
pub fn asked_of(files: &[Opened], home: &Home) -> Vec<Rc<Asked>> {
    files.iter().map(|file| file.asked(home)).collect()
}

fn says_rows(stay: &Stay) -> Says {
    says(stay, |read, _| say!("{n} rows read", n = read))
}

/// A question with each run of blanks as one space.
#[must_use]
pub fn on_a_line(question: &str) -> String {
    let mut line = String::with_capacity(question.len());
    let mut is_blank = false;
    for letter in question.chars() {
        let was_blank = std::mem::replace(&mut is_blank, letters::is_space(letter));
        if !is_blank {
            line.push(letter);
        } else if !was_blank {
            line.push(' ');
        }
    }
    line
}
