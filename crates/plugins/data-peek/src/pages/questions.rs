//! The questions that the person asked before, for each file.

use glint_plugin::fault::Done;
use glint_plugin::{js, store};
use serde_json::{Value as Json, json};

const KEY: &str = "questions";

/// Of how many files they are kept, and how many of each.
const MOST_FILES: usize = 100;
const MOST_QUESTIONS: usize = 20;

/// The most letters of one that is kept. A longer one is mostly a list of values.
pub const MOST_LETTERS: usize = 2000;

/// The questions for the files with these `paths`, which were chosen together. The newest ones come first.
pub async fn questions_for(paths: &str) -> Done<Vec<String>> {
    Ok(those_of(&store::get(KEY).await?, paths))
}

fn those_of(all: &Json, paths: &str) -> Vec<String> {
    let all = all.as_array().map(Vec::as_slice).unwrap_or_default();
    let asked = all.iter().find(|asked| is_for(asked, paths));
    let questions = asked.and_then(|asked| asked.get("questions")).and_then(Json::as_array);
    questions
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .map(str::to_owned)
        .collect()
}

fn is_for(asked: &Json, paths: &str) -> bool {
    asked.get("paths").and_then(Json::as_str) == Some(paths)
}

/// Keeps a question, and gives all that are kept now for these files. The newest ones come first, also among the files.
pub async fn keep_question(paths: &str, question: &str) -> Done<Vec<String>> {
    let all = store::get(KEY).await?;
    let before = those_of(&all, paths);
    if js::length(question) > MOST_LETTERS {
        return Ok(before);
    }
    let others = before.into_iter().filter(|other| other != question);
    let questions: Vec<String> = [question.to_owned()]
        .into_iter()
        .chain(others)
        .take(MOST_QUESTIONS)
        .collect();
    let others = all
        .as_array()
        .into_iter()
        .flatten()
        .filter(|asked| !is_for(asked, paths))
        .cloned();
    let now = [json!({ "paths": paths, "questions": questions })]
        .into_iter()
        .chain(others)
        .take(MOST_FILES);
    store::set(KEY, &now.collect()).await?;
    Ok(questions)
}
