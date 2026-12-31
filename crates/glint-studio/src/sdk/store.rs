//! What the studio keeps from one time to the next. Glint holds it, by keys.

use super::fault::Done;
use super::now::ask;
use serde_json::{Value as Json, json};

/// What is kept as `key`, or null.
///
/// # Errors
///
/// When Glint can't read it.
pub async fn get(key: &str) -> Done<Json> {
    Ok(ask("store.get", json!({ "key": key })).await?.answer)
}

/// Keeps `value` as `key`. Null forgets it.
///
/// # Errors
///
/// When Glint can't write it.
pub async fn set(key: &str, value: &Json) -> Done {
    ask("store.set", json!({ "key": key, "value": value }))
        .await
        .map(|_| ())
}
