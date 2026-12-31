//! The tools for what is between the agent and the person: looks to choose from, and the end, with a name for the theme.

use super::changing::{anew, changes_as, says_yes, side_in, too_many};
use super::schema::{list, one_of, takes, text_of};
use crate::does;
use crate::making::agent::bench::Bench;
use crate::making::agent::desk::{Look, Reply};
use crate::making::agent::reading::lost;
use crate::making::agent::said::{hard, listed, quoted_all, together};
use crate::making::drawn::dressed::{SIDES, Side};
use crate::making::fits::{MOST_TAGS, TAGS};
use crate::making::letters::trimmed;
use crate::sdk::agents::{Caller, Tool};
use crate::sdk::fault::{Done, Stop};
use crate::sdk::run;
use crate::sdk::talk::Going;
use serde_json::{Map, Value as Json, json};
use std::rc::Rc;

/// How long an agent waits for what the person says, in milliseconds: most of them give up after ten minutes.
const PATIENCE: f64 = 9.5 * 60_000.0;

/// How long the words of a theme can be, as Glint and its gallery have it: its name, the line about it, and a tag.
const NAME: usize = 40;
const ABOUT: usize = 160;
const TAG: usize = 16;

/// What the person said, for the agent.
fn heard(Reply { look, words }: &Reply) -> String {
    let words = words.as_deref().map(trimmed).filter(|words| !words.is_empty());
    let wrote = words.map(|words| format!("They wrote: “{words}”."));
    match (look, wrote) {
        (Some(look), wrote) => {
            let then = wrote.unwrap_or_else(|| "Go on from there.".to_owned());
            format!("They took {}, and it is on now. {then}", quoted_all(&[look]))
        }
        (None, Some(wrote)) => format!("They took none of them, and nothing is changed. {wrote}"),
        (None, None) => {
            "They took none of them, and nothing is changed. Think of something that is quite otherwise, or \
             ask them."
                .to_owned()
        }
    }
}

const LET_THEM_CHOOSE: &str = "Shows the person two to six looks side by side, each as a small window, with a question, and \
     waits until they press one, press “None of these” or write a few words. The one that they take is put on for you. \
     Use it once or twice, early, when there are really different ways to go: the direction of the colors, three ideas \
     for the same wish. Make the looks clearly different, and don't ask about details that you can decide.";

/// `let_them_choose`.
#[must_use]
pub fn asking(bench: &Rc<Bench>) -> Tool {
    let show = one_of(
        "The side that it is seen on, now and once they take it. Without it, the one they see.",
        &SIDES.map(Side::name),
    );
    let look = takes(
        [
            (
                "name",
                text_of(
                    "What it is called: two or three words in the person's language.",
                    None,
                    40,
                ),
            ),
            ("changes", changes_as("What is other than now, as in `change_theme`.")),
            ("anew", anew()),
            ("show", show),
        ],
        &["name", "changes"],
    );
    let takes = takes(
        [
            (
                "question",
                text_of("One short question in the person's language.", Some(1), 120),
            ),
            (
                "looks",
                list("The looks, each as the theme is now with some changes.", &look, 2, 6),
            ),
        ],
        &["question", "looks"],
    );
    let does = does!([bench] |given: Json, caller: Caller| {
        let question = given.get("question").and_then(Json::as_str).unwrap_or_default().to_owned();
        let theme = bench.work().theme();
        let none = Map::new();
        let mut wrong = Vec::new();
        let mut all = Vec::new();
        for look in given.get("looks").and_then(Json::as_array).into_iter().flatten() {
            let name = look.get("name").and_then(Json::as_str).unwrap_or_default();
            let changes = look.get("changes").and_then(Json::as_object).unwrap_or(&none);
            let wanted = bench.takes(changes, says_yes(look, "anew")).await;
            let made = wanted.on(&theme);
            let why = wanted.taken.refused.into_iter().chain(too_many(&made));
            wrong.extend(why.map(|why| format!("“{name}”: {why}")));
            all.push(Look {
                name: name.to_owned(),
                theme: made,
                is_dark: side_in(look, "show").map(Side::is_dark),
            });
        }
        if !wrong.is_empty() {
            let title = "The person hasn't seen them yet. Mend this, and ask again:";
            return Ok(listed(title, &wrong).into());
        }
        let mut answer = bench.desk.asks(&question, all);
        if let Some(reply) = in_time(&mut answer, &caller.signal).await? {
            return Ok(heard(&reply).into());
        }
        // They can still take one. Then the agent hears of it with what it does next.
        run::spawn(async move {
            if let Ok(reply) = answer.await {
                bench.tell(format!("The person has answered “{question}”. {}", heard(&reply)));
            }
        });
        let not_yet = "The person hasn't answered yet. The looks stay on their page, and you hear of it when they take \
             one. Decide yourself now, or end with a sentence that asks them to choose.";
        Ok(not_yet.to_owned().into())
    });
    Tool::new("let_them_choose", LET_THEM_CHOOSE, Some(takes), does)
}

/// What the person says, or nothing when the agent has waited long enough or has given up.
async fn in_time(answer: &mut Going<Done<Reply>>, signal: &Stop) -> Done<Option<Reply>> {
    let gives_up = async {
        run::first_of(run::sleep(PATIENCE), signal.stopped()).await;
        Ok(None)
    };
    run::first_of(async { answer.await.map(Some) }, gives_up).await
}

/// What is wrong with the words of a theme.
fn wrong_in(name: &str, about: &str, tags: &[&str]) -> Vec<String> {
    let is_long = |text: &str, most: usize| text.chars().count() > most;
    let all = [name, about].concat().to_ascii_lowercase();
    let has_address = ["http:", "https:", "www.", "@"].iter().any(|sign| all.contains(sign));
    let points = [
        (trimmed(name).is_empty(), "it needs a name".to_owned()),
        (is_long(name, NAME), format!("the name has more than {NAME} letters")),
        (
            is_long(about, ABOUT),
            format!("the line about it has more than {ABOUT} letters"),
        ),
        (has_address, "there can be no address in it".to_owned()),
        (tags.len() > MOST_TAGS, format!("there can be {MOST_TAGS} tags")),
        (
            tags.iter().any(|tag| is_long(tag, TAG)),
            format!("a tag can have {TAG} letters"),
        ),
    ];
    let wrong = points.into_iter().filter(|(is_wrong, _)| *is_wrong);
    wrong.map(|(_, why)| why).collect()
}

const FINISH: &str = "Gives the theme its name and a line about it, and tells the person that it is done. Call it last, \
     when you have looked at both sides and everything can be read. It doesn't save or share anything: the person does \
     that themselves, with a button beside your last words. After it, say goodbye in one or two sentences, and what \
     they could ask for next. When they ask for something else later, change it and finish again.";

/// `finish`.
#[must_use]
pub fn finishing(bench: &Rc<Bench>) -> Tool {
    let name = "The theme's name, up to 40 letters: short and evocative, in the person's language, such as “Harbor \
         Lights”. No brands, no known characters.";
    let about = "One line about it, up to 160 letters, in the same language: what one sees.";
    let tags = format!(
        "Up to {MOST_TAGS} words by which others would find it, in English and in small letters. The usual ones are {}.",
        TAGS.join(", ")
    );
    let takes = takes(
        [
            ("name", text_of(name, None, 80)),
            ("about", text_of(about, None, 400)),
            ("tags", list(&tags, &json!({ "type": "string" }), 0, 10)),
        ],
        &["name", "about"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let text_in = |key: &str| given.get(key).and_then(Json::as_str).unwrap_or_default();
        let tags = given.get("tags").and_then(Json::as_array).into_iter().flatten();
        let tags: Vec<&str> = tags.filter_map(Json::as_str).collect();
        let wrong = wrong_in(text_in("name"), text_in("about"), &tags);
        if !wrong.is_empty() {
            return Ok(listed("It isn't finished. Mend this:", &wrong).into());
        }
        let work = bench.work();
        let theme = work.theme();
        let was = |key: &str| theme.get(key).and_then(Json::as_str).filter(|text| !text.is_empty());
        // Who made what it began as isn't who made this.
        let from = match (was("name"), was("author")) {
            (Some(before), Some(author)) => format!(
                "It began as “{before}” by {author}. If much of that is still in it, call this again with a line that \
                 says so."
            ),
            _ => String::new(),
        };
        let name = trimmed(text_in("name"));
        let tags: Vec<String> = tags.iter().map(|tag| trimmed(tag).to_lowercase()).collect();
        work.call(vec![
            ("name", Some(json!(name))),
            ("about", Some(json!(trimmed(text_in("about"))))),
            ("tags", Some(json!(tags))),
            ("author", None),
        ]);
        bench.desk.done();
        let mut weak = hard(&work.theme(), &work.sides());
        weak.extend(lost(&*bench.desk).await);
        let is_called = format!(
            "The theme is called {} now, and the person can save it with one press. Nothing is saved by you.",
            quoted_all(&[name])
        );
        let mend = listed("Something is still hard to read, so mend it and finish again:", &weak);
        Ok(together(&[&is_called, &from, &mend]).into())
    });
    Tool::new("finish", FINISH, Some(takes), does)
}
