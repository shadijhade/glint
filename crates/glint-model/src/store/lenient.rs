//! The macro that reads a saved object field by field, so one value this version can't read costs only its field.

/// Reads a saved object field by field, so one value this version does not understand (an unknown enum
/// value from a newer Glint, a field of the wrong type) costs only that field, which keeps its default,
/// and not the whole file. Missing fields keep their defaults too, and anything that isn't an object gives
/// the type's default. Each line is the JSON name and the Rust field it is read into, and optionally `with` a
/// function from the JSON value to the field's value, for a type whose own `Deserialize` reads another form. A line
/// can say `also` a second field that the same value is read into `by` a function that is lent it.
///
/// The type also gets `read_fields`, which lays an object's fields over a value that is already there the same way,
/// and says which didn't read, and `FIELDS`, the JSON names it reads.
macro_rules! lenient_deserialize {
    (@read $raw:ident) => {
        serde_json::from_value($raw)
    };
    (@read $raw:ident $read:expr) => {
        ($read)($raw)
    };
    ($ty:ty { $($json:literal => $($field:ident).+ $(also $($more:ident).+ by $second:ident)? $(with $read:expr)?),* $(,)? }) => {
        impl $ty {
            /// The JSON names of the fields, in the order they are read.
            pub const FIELDS: &'static [&'static str] = &[$($json),*];

            /// Lays the fields `map` has over these, each on its own: a field whose value doesn't read keeps what it
            /// had, and its JSON name is returned. Fields `map` doesn't have, and keys this version doesn't know, are
            /// left alone.
            pub fn read_fields(
                &mut self,
                mut map: serde_json::Map<String, serde_json::Value>,
            ) -> Vec<&'static str> {
                let mut unread = Vec::new();
                $(
                    if let Some(raw) = map.remove($json) {
                        $(if let Ok(parsed) = $second(&raw) {
                            self.$($more).+ = parsed;
                        })?
                        match lenient_deserialize!(@read raw $($read)?) {
                            Ok(parsed) => self.$($field).+ = parsed,
                            Err(_) => unread.push($json),
                        }
                    }
                )*
                unread
            }
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let mut out = <$ty>::default();
                if let serde_json::Value::Object(map) = serde_json::Value::deserialize(deserializer)? {
                    out.read_fields(map);
                }
                Ok(out)
            }
        }
    };
}
pub(crate) use lenient_deserialize;
