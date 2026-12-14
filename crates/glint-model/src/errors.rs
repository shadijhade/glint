//! What an error says, with what caused it.

use std::error::Error;
use std::fmt;

/// An error and each of its sources, as `error: source: source`, which keeps the call that failed and Windows'
/// description of why together.
#[derive(Clone, Copy, Debug)]
pub struct WithSources<'a>(pub &'a (dyn Error + 'static));

impl fmt::Display for WithSources<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)?;
        let mut source = self.0.source();
        while let Some(error) = source {
            write!(f, ": {error}")?;
            source = error.source();
        }
        Ok(())
    }
}
