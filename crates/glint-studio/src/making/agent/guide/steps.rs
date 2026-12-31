//! How the guide tells of the calls that make a theme: what was thought before each one, and the call itself.

use crate::making::js;
use crate::making::letters::trimmed;
use serde_json::Value as Json;

/// One call of an example.
#[derive(Debug, Clone)]
pub struct Step {
    /// Why it was made, and what there is to learn from it.
    pub says: &'static str,
    /// The tool that was called.
    pub tool: &'static str,
    /// What it was given.
    pub input: Json,
}

/// A drawing that is written on many lines, on one: an agent reads it as the text of a call.
#[must_use]
pub fn svg(written: &str) -> String {
    let lines = written.lines().map(trimmed).filter(|line| !line.is_empty());
    lines.fold(String::new(), |mut drawing, line| {
        if !drawing.is_empty() && !drawing.ends_with('>') {
            drawing.push(' ');
        }
        drawing.push_str(line);
        drawing
    })
}

/// All steps of an example, one after another.
#[must_use]
pub fn written(steps: &[Step]) -> String {
    let all = steps.iter().zip(1..).map(|(Step { says, tool, input }, nth)| {
        format!("## {nth}. {tool}\n{says}\n```json\n{}\n```", js::stringify(input))
    });
    all.collect::<Vec<_>>().join("\n\n")
}
