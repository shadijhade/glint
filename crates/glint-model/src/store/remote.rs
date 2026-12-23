//! A connection to a Windows share, as it is saved.

use serde::{Deserialize, Deserializer, Serialize};

/// A connection to a Windows share or a whole server (remote/smb.rs in glint-core): no password, which Windows Credential
/// Manager keeps.
/// `id` is made from the first name it's given, and kept through renames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteConnection {
    /// The identifier that other saved state refers to, made from the first name given.
    pub id: String,
    /// The name shown for the connection.
    pub name: String,
    /// The path of the share (`\\nas\photos`, or a folder in it) or of the server (`\\nas`), where its folders start.
    pub endpoint: String,
    /// The user name to sign in with: "" for this account, or what Windows keeps for the server.
    pub user: String,
}

/// The kind a saved connection says it is: a Windows share's. Older versions had other kinds too (S3, WebDAV, SFTP
/// and rclone's clouds, gone after 0.18; a paired PC's folders, gone in 0.12) and read the kind to tell them apart.
const SHARE: &str = "smb";

impl Serialize for RemoteConnection {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        let mut out = serializer.serialize_struct("RemoteConnection", 5)?;
        out.serialize_field("id", &self.id)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("kind", SHARE)?;
        out.serialize_field("endpoint", &self.endpoint)?;
        out.serialize_field("user", &self.user)?;
        out.end()
    }
}

impl<'de> Deserialize<'de> for RemoteConnection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut out = RemoteConnection::default();
        // A connection of another kind loads as nothing, which `parse_persisted` drops.
        if value.get("kind").and_then(serde_json::Value::as_str) != Some(SHARE) {
            return Ok(out);
        }
        if let serde_json::Value::Object(mut map) = value {
            macro_rules! field {
                ($($json:literal => $field:ident),*) => {$(
                    if let Some(raw) = map.remove($json) {
                        if let Ok(parsed) = serde_json::from_value(raw) {
                            out.$field = parsed;
                        }
                    }
                )*};
            }
            field!("id" => id, "name" => name, "endpoint" => endpoint, "user" => user);
        }
        Ok(out)
    }
}
