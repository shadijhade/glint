//! Texts that a Parquet file doesn't call so. Impala, `ClickHouse` and others have written such files, and what is in their
//! columns would be taken for mere bytes.

use super::meaning::physical;
use super::thrift::Struct;
use crate::data::bytes::{is_no_text, is_utf8};
use glint_plugin::fault::Done;

/// For each innermost column, whether it has texts that the file doesn't call so. Columns are the `elements` of the schema
/// with no others in them.
pub fn unmarked_texts(elements: &[Struct<'_>], file: &Struct<'_>, writer: &str) -> Done<Vec<bool>> {
    let mut unmarked = Vec::new();
    for element in elements {
        if element.number_in(5)?.is_none_or(|children| children <= 0) {
            unmarked.push(element.number_in(1)? == Some(physical::BYTES) && !element.has(6) && !element.has(10));
        }
    }
    if writer.starts_with("impala") || !unmarked.contains(&true) {
        return Ok(unmarked);
    }
    // Mere bytes have something at one of their ends that is no text. Where the file has no ends, nobody can tell.
    let mut looks: Vec<Look> = unmarked.iter().map(|_| Look::default()).collect();
    file.each_in(4, |group| {
        let mut columns = unmarked.iter().zip(&mut looks);
        group.each_in(1, |chunk| match columns.next() {
            Some((true, look)) if !look.is_other => look.add(&chunk),
            _ => Ok(()),
        })
    })?;
    Ok(looks.into_iter().map(|look| look.has_ends && !look.is_other).collect())
}

/// What the ends of a column in all groups of rows look like.
#[derive(Default)]
struct Look {
    has_ends: bool,
    is_other: bool,
}

impl Look {
    /// Looks at the least and the greatest value of a column in a group of rows, if the file has them. Old ones have other
    /// fields.
    fn add(&mut self, chunk: &Struct<'_>) -> Done {
        let Some(about) = chunk.struct_in(3)? else {
            return Ok(());
        };
        let Some(statistics) = about.struct_in(12)? else {
            return Ok(());
        };
        for field in [1, 2, 5, 6] {
            if let Some(end) = statistics.bytes_in(field)? {
                self.has_ends = true;
                self.is_other |= !is_text(end);
            }
        }
        Ok(())
    }
}

/// So many bytes tell what a value is.
const HEAD: usize = 1000;

fn is_text(bytes: &[u8]) -> bool {
    let head = bytes.get(..HEAD).unwrap_or(bytes);
    is_utf8(head) && !head.iter().any(|byte| is_no_text(char::from(*byte)))
}
