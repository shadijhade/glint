//! The macro that reads a saved object field by field, so one value this version can't read costs only its field.

/// Reads a saved object field by field, so one value this version does not understand (an unknown enum
/// value from a newer Glint, a field of the wrong type) costs only that field, which keeps its default,
/// and not the whole file. Missing fields keep their defaults too, and anything that isn't an object gives
/// the type's default. Each line is the JSON name and the Rust field it is read into.
macro_rules! lenient_deserialize {
    ($ty:ty { $($json:literal => $($field:ident).+),* $(,)? }) => {
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = serde_json::Value::deserialize(deserializer)?;
                let mut out = <$ty>::default();
                if let serde_json::Value::Object(mut map) = value {
                    $(
                        if let Some(raw) = map.remove($json) {
                            if let Ok(parsed) = serde_json::from_value(raw) {
                                out.$($field).+ = parsed;
                            }
                        }
                    )*
                }
                Ok(out)
            }
        }
    };
}
