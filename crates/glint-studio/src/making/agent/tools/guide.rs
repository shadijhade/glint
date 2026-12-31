//! The tool with which an agent reads how a theme is made that people love.

use super::schema::{one_of, takes};
use crate::making::agent::guide::GUIDE;
use crate::sdk::agents::Tool;
use crate::sdk::fault::Fault;
use serde_json::Value as Json;

const ABOUT: &str = "Read this before you do anything else: how Glint's window is made, and how one makes a theme for it \
     that people love. You can't know this from elsewhere. Begin with the topic \"start\", and read each of the others \
     before you do what it is about. A topic takes a minute and saves you many poor tries.";

/// `read_guide`.
#[must_use]
pub fn guiding() -> Tool {
    let when: Vec<String> = GUIDE
        .iter()
        .map(|topic| format!("\"{}\": {}", topic.name, topic.when))
        .collect();
    let topic = one_of(
        &format!("{}.", when.join(". ")),
        &GUIDE.each_ref().map(|topic| topic.name),
    );
    let takes = takes([("topic", topic)], &["topic"]);
    let does = |given: Json, _| async move {
        let topic = given.get("topic").and_then(Json::as_str);
        let topic = GUIDE.iter().find(|one| Some(one.name) == topic);
        let topic = topic.ok_or_else(|| Fault::broken("There is no such topic"))?;
        Ok(topic.text().into())
    };
    Tool::new("read_guide", ABOUT, Some(takes), does).reads()
}
