//! The columns of an Arrow file.

use super::flat::{Flat, number_at};
use super::layout::{Kind, Layout, kind_of, uuid, whole};
use crate::data::broken::broken;
use crate::data::table::Affinity;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// A column, or a part of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// What it is called.
    pub name: String,
    /// What its type does to comparisons.
    pub affinity: Affinity,
    /// How its values lie in the file.
    pub layout: Layout,
    /// The fields in it, if it is nested.
    pub fields: Vec<Arc<Self>>,
    /// Where its values are, if the rows have only their places in a dictionary: the number of that, and how the places lie
    /// in the file.
    pub dictionary: Option<(i64, Layout)>,
}

/// A field, what the person reads as its type, and as those of the fields in it.
struct Named {
    field: Arc<Field>,
    type_name: String,
    parts: Vec<String>,
}

/// The number of the type for whole numbers.
const WHOLE: i64 = 2;

/// How deep fields can stand in one another, and how many there can be. A broken file can lead back to where it came from.
const DEEPEST: usize = 64;
const MOST: usize = 1 << 20;

/// All columns, with what the person reads as their types.
pub fn fields_of(schema: &Flat) -> Done<Vec<(Arc<Field>, String)>> {
    let mut count = 0;
    let fields = schema.tables_in(1)?;
    let named = fields.iter().map(|table| field_of(table, 0, &mut count));
    named
        .map(|named| named.map(|named| (named.field, named.type_name)))
        .collect()
}

fn field_of(table: &Flat, depth: usize, count: &mut usize) -> Done<Named> {
    *count += 1;
    if depth > DEEPEST || *count > MOST {
        return Err(broken());
    }
    let name = table.text_in(0)?;
    let inside = table.tables_in(5)?;
    let inside = inside
        .iter()
        .map(|table| field_of(table, depth + 1, count))
        .collect::<Done<Vec<_>>>()?;
    let about = table.table_in(3)?;
    let about = about.as_ref().unwrap_or(table);
    let number = table.number_in(2, 1, 0)?;
    let mut is_uuid = false;
    for pair in table.tables_in(6)? {
        if pair.text_in(0)? == "ARROW:extension:name" {
            is_uuid = pair.text_in(1)? == "arrow.uuid";
            break;
        }
    }
    let (layout, type_name, affinity) = if is_uuid {
        uuid()
    } else if let Some(kind) = nested_kind_of(number, about, &inside)? {
        kind
    } else {
        kind_of(number, about)?
    };
    let dictionary = match table.table_in(4)? {
        None => None,
        Some(encoding) => {
            let (places, ..) = match encoding.table_in(1)? {
                Some(index) => kind_of(WHOLE, &index)?,
                None => whole(32, true)?,
            };
            Some((encoding.number_in(0, 8, 0)?, places))
        }
    };
    let (fields, parts) = inside
        .into_iter()
        .map(|inside| (inside.field, inside.type_name))
        .unzip();
    let field = Field {
        name,
        affinity,
        layout,
        fields,
        dictionary,
    };
    Ok(Named {
        field: Arc::new(field),
        type_name,
        parts,
    })
}

/// The types with other fields in them, by their numbers in the format.
fn nested_kind_of(number: i64, about: &Flat, inside: &[Named]) -> Done<Option<Kind>> {
    // Each of these has the same number of fields in it.
    let count = match number {
        12 | 16 | 17 | 21 | 25 | 26 => Some(1),
        22 => Some(2),
        _ => None,
    };
    if count.is_some_and(|count| count != inside.len()) {
        return Err(broken());
    }
    let nested = |name: &str, layout: Layout| {
        let types: Vec<&str> = inside.iter().map(|inside| &*inside.type_name).collect();
        (layout, format!("{name}<{}>", types.join(", ")), Affinity::Text)
    };
    Ok(Some(match number {
        12 => nested(
            "list",
            Layout::List {
                width: 4,
                is_map: false,
            },
        ),
        13 => {
            let parts = inside
                .iter()
                .map(|inside| format!("{}: {}", inside.field.name, inside.type_name));
            let type_name = format!("struct<{}>", parts.collect::<Vec<_>>().join(", "));
            (Layout::Struct, type_name, Affinity::Text)
        }
        14 => {
            let (length, start) = about.list_in(1)?;
            let numbers = (0..length).map(|index| number_at(about.bytes(), start + index * 4, 4));
            let mut numbers = numbers.collect::<Done<Vec<_>>>()?;
            if numbers.is_empty() {
                // Without a list, the numbers are the places.
                numbers = (0_i64..).take(inside.len()).collect();
            }
            let is_dense = about.number_in(0, 2, 0)? == 1;
            nested("union", Layout::Union { is_dense, numbers })
        }
        16 => {
            let length = u64::try_from(about.number_in(0, 4, 0)?).map_err(|_| broken())?;
            nested("list", Layout::FixedList(length))
        }
        17 => {
            // Its items have a key and a value.
            let pairs = inside
                .first()
                .filter(|item| item.parts.len() == 2 && item.field.dictionary.is_none())
                .ok_or_else(broken)?;
            let layout = Layout::List { width: 4, is_map: true };
            (layout, format!("map<{}>", pairs.parts.join(", ")), Affinity::Text)
        }
        21 => nested(
            "list",
            Layout::List {
                width: 8,
                is_map: false,
            },
        ),
        22 => {
            let values = inside.get(1).ok_or_else(broken)?;
            (Layout::Runs, values.type_name.clone(), values.field.affinity)
        }
        25 => nested("list", Layout::ListViews { width: 4 }),
        26 => nested("list", Layout::ListViews { width: 8 }),
        _ => return Ok(None),
    }))
}
