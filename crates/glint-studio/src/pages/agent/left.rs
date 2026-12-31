//! What there was of the last talk with an agent, from one time that the studio is open to the next.

use super::talk::Kept;
use crate::making::js;
use crate::sdk::fault::Done;
use crate::sdk::now::tidy;
use crate::sdk::run::{self, Turns};
use crate::sdk::store;
use serde_json::Value as Json;
use std::rc::Rc;

/// The key of it.
const KEY: &str = "talk";

/// For how long it is there, in milliseconds. After some weeks an agent knows nothing more of what was said.
const LASTS: f64 = 14.0 * 24.0 * 60.0 * 60_000.0;

/// What there was as the studio closed.
pub struct Left {
    /// What the person was writing.
    pub wish: String,
    /// The talk.
    pub talk: Option<Kept>,
}

thread_local! {
    /// What is being written. A studio that was closed just now may not be done when the next one is opened.
    static WRITES: Rc<Turns> = Rc::default();
}

/// Keeps this until the studio is opened the next time.
pub fn leave(left: &Left) {
    let Left { wish, talk } = left;
    let left = if wish.is_empty() && talk.is_none() {
        Json::Null
    } else {
        Json::Object(js::object([
            ("wish", Some(Json::from(wish.as_str()))),
            ("talk", talk.as_ref().map(Kept::to_json)),
            ("at", Some(js::num(run::date()))),
        ]))
    };
    // Nobody stops it. Where it can't be written, the next time begins without it.
    run::spawn(async move {
        let writes = WRITES.with(Rc::clone);
        let _turn = writes.turn().await;
        let _ = tidy(async move { store::set(KEY, &left).await }).await;
    });
}

/// What there was the last time.
pub async fn left() -> Done<Option<Left>> {
    let writes = WRITES.with(Rc::clone);
    drop(writes.turn().await);
    let kept = store::get(KEY).await?;
    let at = kept.get("at").and_then(Json::as_f64);
    if at.is_none_or(|at| run::date() - at >= LASTS) {
        return Ok(None);
    }
    Ok(Some(Left {
        wish: kept.get("wish").and_then(Json::as_str).unwrap_or_default().to_owned(),
        talk: kept.get("talk").and_then(Kept::of_json),
    }))
}
