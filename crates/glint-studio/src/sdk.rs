//! What the studio has of Glint: the conversation with it, the pages that Glint draws for it, and what it can ask Glint
//! for. It is the part of a plugin that Glint's own module `glint` is for a plugin that is a script
//! (`crates/glint-core/plugin-sdk`), with the same conversation: `glint_model::plugins::wire`.

pub mod agents;
pub mod fault;
pub mod files;
pub mod looks;
pub mod now;
pub mod page;
pub mod picture;
pub mod run;
pub mod schema;
pub mod serve;
pub mod store;
pub mod talk;
#[cfg(test)]
pub mod test;
pub mod words;
