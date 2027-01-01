//! Reads the files that have tables in them, each format in its own way.

pub mod arrow;
pub mod open;
pub mod parquet;
pub mod sqlite;
#[cfg(test)]
mod tests;
pub mod text;
