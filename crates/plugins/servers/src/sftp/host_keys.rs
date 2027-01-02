//! The keys by which servers prove who they are, once the person has agreed to them. Only their fingerprints are kept.

use crate::server::Sftp;
use glint_plugin::fault::Done;
use glint_plugin::{js, store};
use serde_json::{Map, Value as Json};

const KEPT: &str = "host keys";

fn name_of(Sftp { host, port, .. }: &Sftp) -> String {
    port.map_or_else(|| host.clone(), |port| format!("{host}:{}", js::text(port)))
}

async fn agreed() -> Done<Map<String, Json>> {
    Ok(match store::get(KEPT).await? {
        Json::Object(all) => all,
        _ => Map::new(),
    })
}

/// The key that the person has agreed to for a server: `SHA256:…`.
///
/// # Errors
///
/// When Glint can't say.
pub async fn agreed_key_of(server: &Sftp) -> Done<Option<String>> {
    let all = agreed().await?;
    Ok(all.get(&name_of(server)).and_then(Json::as_str).map(str::to_owned))
}

/// Keeps the `key` of a server, or forgets the one that was kept.
pub async fn agree_to(server: &Sftp, key: Option<&str>) -> Done {
    let mut all = agreed().await?;
    let name = name_of(server);
    all.shift_remove(&name);
    if let Some(key) = key {
        all.insert(name, key.into());
    }
    store::set(KEPT, &Json::Object(all)).await
}
