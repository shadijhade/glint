//! Answers questions in SQL about the tables of files, as `SQLite` would.
//!
//! [`queries`] reads a question, and what it reads is its [`syntax`]. [`query`] understands that, and what it makes of it is a
//! [`plan`]. The expressions in it become functions of a row ([`compile`]). [`ask`] is the way in.

pub mod aggregates;
pub mod ask;
pub mod calls;
pub mod compile;
pub mod conditions;
pub mod cursor;
pub mod dates;
pub mod expressions;
pub mod formulas;
pub mod from;
pub mod functions;
pub mod gathers;
pub mod held;
pub mod index;
pub mod join;
pub mod json;
pub mod likeness;
pub mod maths;
pub mod mistake;
pub mod names;
pub mod numbers;
pub mod operators;
pub mod order;
pub mod outputs;
pub mod patterns;
pub mod plan;
pub mod printf;
pub mod queries;
pub mod query;
pub mod recursion;
pub mod scalar;
pub mod select;
pub mod subqueries;
pub mod syntax;
#[cfg(test)]
mod tests;
pub mod texts;
pub mod tokens;
