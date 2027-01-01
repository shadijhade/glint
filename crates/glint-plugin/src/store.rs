//! What a plugin keeps from one time to the next: a thousand values and 10 MB in all. Glint holds it, by keys. Passwords and
//! keys are kept by Windows: [`secret`].

use super::fault::Done;
use super::now::{self, ask};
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

/// Has Glint draw all thumbnails of the plugin's anew, once a setting has changed that they go by. That is for a function
/// that the person waits for.
///
/// # Errors
///
/// When nobody waits now.
pub async fn renew_thumbnails() -> Done {
    ask("renew", json!({ "page": now::page()? })).await.map(|_| ())
}

/// Passwords and keys, which Windows keeps for the plugin.
pub mod secret {
    use super::{Done, ask, json};

    /// What is kept as `key`, if anything is.
    ///
    /// # Errors
    ///
    /// When Windows doesn't give it.
    pub async fn get(key: &str) -> Done<Option<String>> {
        let said = ask("secret.get", json!({ "key": key })).await?.answer;
        Ok(said.as_str().map(str::to_owned))
    }

    /// Keeps `value` as `key`, or nothing any more.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take it.
    pub async fn set(key: &str, value: Option<&str>) -> Done {
        ask("secret.set", json!({ "key": key, "value": value }))
            .await
            .map(|_| ())
    }
}
